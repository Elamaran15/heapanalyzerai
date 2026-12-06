"""Makes heap dumps from real Java applications for the real-app test round.

    py -I testing\\real-apps\\scripts\\real_dumps.py SCENARIO [SCENARIO ...]

SCENARIOS
  petclinic          Spring PetClinic (-Xmx512m, virtual threads on), ~400 HTTP requests, jcmd dump
  petclinic-nocoops  same with -XX:-UseCompressedOops
  tomcat             Apache Tomcat + bundled examples webapp, ~400 requests, jcmd dump
  tomcat-live        same, dumped with `jmap -dump:live,format=b`
  h2                 H2 TCP server with an in-memory DB holding 5000 rows, jcmd dump
  vthreads           own 40-line demo: 2 mounted + 3 parked virtual threads, a Thread subclass
                     with a shadowing `name` field (testing/real-apps/vthreads)
  h2-oom             H2 TCP server at -Xmx48m filled until HotSpot throws OutOfMemoryError
                     (-XX:+HeapDumpOnOutOfMemoryError)

Before each jcmd dump: `jcmd PID GC.class_histogram` and `jcmd PID Thread.print`, saved
next to the dump as NAME.histo.txt / NAME.threads.txt. Every server binds 127.0.0.1.
Every JVM started here is killed in a finally block (process tree on Windows).
Downloads are expected under testing/real-apps/downloads (see get_apps.sh).
"""

import json
import os
import re
import shutil
import socket
import subprocess
import sys
import time
import urllib.parse
import urllib.request

HERE = os.path.dirname(os.path.abspath(__file__))
RA = os.path.dirname(HERE)                       # testing/real-apps
T = os.path.dirname(RA)                          # testing
sys.path.insert(0, os.path.join(T, "harness"))
import winmem  # noqa: E402

DL = os.path.join(RA, "downloads")
WORK = os.path.join(RA, "work")
DUMPS = os.path.join(T, "dumps", "real")
RESULTS = os.path.join(RA, "results")

PETCLINIC_JAR = os.path.join(DL, "petclinic", "src", "target", "spring-petclinic-4.0.0-SNAPSHOT.jar")
TOMCAT = os.path.join(DL, "tomcat", "apache-tomcat-10.1.61")
H2_JAR = os.path.join(DL, "h2", "h2-2.5.252.jar")

PET_PORT, TOMCAT_PORT, H2_PORT = 18081, 18080, 19092
MIN_FREE_MB = 400      # physical RAM free
MIN_COMMIT_MB = 600    # commit headroom (RAM + page file) the JVM may grow into
OPENER = urllib.request.build_opener(urllib.request.ProxyHandler({}))  # never use a proxy for 127.0.0.1


def log(rec):
    path = os.path.join(RESULTS, "dumps.json")
    data = []
    if os.path.exists(path):
        with open(path, encoding="utf-8") as fh:
            data = json.load(fh)
    data = [d for d in data if d.get("name") != rec["name"]] + [rec]
    with open(path, "w", encoding="utf-8") as fh:
        json.dump(data, fh, indent=2)


def wait_port(port, proc, timeout=180):
    deadline = time.time() + timeout
    while time.time() < deadline:
        if proc.poll() is not None:
            raise RuntimeError("JVM exited early with %s" % proc.returncode)
        try:
            with socket.create_connection(("127.0.0.1", port), timeout=1):
                return
        except OSError:
            time.sleep(0.5)
    raise TimeoutError("port %d never opened" % port)


def http(method, path, port, data=None):
    url = "http://127.0.0.1:%d%s" % (port, path)
    body = urllib.parse.urlencode(data).encode() if data is not None else None
    req = urllib.request.Request(url, data=body, method=method)
    try:
        with OPENER.open(req, timeout=30) as r:
            return r.status, r.geturl(), r.read().decode("utf-8", "replace")
    except urllib.error.HTTPError as e:
        return e.code, url, e.read().decode("utf-8", "replace")


def jcmd(pid, *args, out=None, timeout=600):
    p = subprocess.run(["jcmd", str(pid)] + list(args), capture_output=True, text=True, timeout=timeout)
    if out:
        with open(out, "w", encoding="utf-8") as fh:
            fh.write(p.stdout)
    return p


def kill_tree(proc):
    if proc.poll() is None:
        subprocess.run(["taskkill", "/PID", str(proc.pid), "/T", "/F"], capture_output=True)
        try:
            proc.wait(timeout=30)
        except subprocess.TimeoutExpired:
            proc.kill()


def capture(pid, name, live_jmap=False):
    base = os.path.join(DUMPS, name)
    dump = base + ".hprof"
    if os.path.exists(dump):
        os.remove(dump)
    rec = {}
    t = time.time()
    jcmd(pid, "GC.class_histogram", out=base + ".histo.txt")
    rec["histo_s"] = round(time.time() - t, 1)
    jcmd(pid, "Thread.print", out=base + ".threads.txt")
    t = time.time()
    if live_jmap:
        p = subprocess.run(["jmap", "-dump:live,format=b,file=" + dump, str(pid)], capture_output=True, text=True, timeout=600)
        rec["dump_tool"] = "jmap -dump:live,format=b"
    else:
        p = jcmd(pid, "GC.heap_dump", dump)
        rec["dump_tool"] = "jcmd GC.heap_dump"
    rec["dump_s"] = round(time.time() - t, 1)
    rec["dump_output"] = (p.stdout + p.stderr).strip()[-300:]
    return dump, rec


def start(name, cmd, cwd, port):
    free = winmem.free_ram_mb()
    commit = winmem.commit_free_mb()
    if free < MIN_FREE_MB or commit < MIN_COMMIT_MB:
        raise RuntimeError("only %d MB RAM / %d MB commit free: not starting %s" % (free, commit, name))
    os.makedirs(cwd, exist_ok=True)
    logf = open(os.path.join(RESULTS, name + ".jvm.log"), "w", encoding="utf-8")
    proc = subprocess.Popen(cmd, cwd=cwd, stdout=logf, stderr=subprocess.STDOUT)
    proc._logf = logf
    if port:
        wait_port(port, proc)
    return proc, free


# ---- drivers ---------------------------------------------------------------

def drive_petclinic(port):
    n = 0
    for i in range(60):
        s, url, _ = http("POST", "/owners/new", port, {
            "firstName": "Test%d" % i, "lastName": "Owner%03d" % i, "address": "%d Example Street" % i,
            "city": "Sampleton", "telephone": "%010d" % (6085550000 + i)})
        n += 1
        m = re.search(r"/owners/(\d+)", url)
        if not m:
            continue
        oid = m.group(1)
        for k in range(2):
            http("POST", "/owners/%s/pets/new" % oid, port, {
                "name": "pet-%d-%d" % (i, k), "birthDate": "2020-01-%02d" % (k + 1), "type": "dog" if k else "cat"})
            n += 1
        s, _u, page = http("GET", "/owners/%s" % oid, port)
        n += 1
        for pid in re.findall(r"/pets/(\d+)/visits/new", page)[:2]:
            http("POST", "/owners/%s/pets/%s/visits/new" % (oid, pid), port, {
                "date": "2024-05-01", "description": "checkup for owner %s pet %s" % (oid, pid)})
            n += 1
    for i in range(60):
        http("GET", "/owners?lastName=Owner%03d" % (i % 60), port)
        http("GET", "/vets.html?page=%d" % (i % 2 + 1), port)
        http("GET", "/vets", port)
        n += 3
    http("GET", "/oups", port)  # the app's own demo exception page
    return n + 1


def drive_tomcat(port):
    n = 0
    paths = ["/", "/examples/", "/examples/servlets/servlet/HelloWorldExample",
             "/examples/servlets/servlet/RequestInfoExample", "/examples/servlets/servlet/RequestHeaderExample",
             "/examples/jsp/jsp2/el/basic-arithmetic.jsp", "/examples/jsp/num/numguess.jsp",
             "/examples/jsp/dates/date.jsp", "/docs/"]
    for i in range(30):
        for p in paths:
            http("GET", p, port)
            n += 1
    # Session attributes: each request without a cookie creates a new HttpSession.
    for i in range(150):
        http("POST", "/examples/servlets/servlet/SessionExample", port,
             {"dataname": "attr-%d" % i, "datavalue": "value-%d-" % i + "x" * 200})
        n += 1
    return n


# ---- scenarios -------------------------------------------------------------

def scenario_petclinic(name, extra):
    cmd = ["java", "-Xmx512m", "-Xms64m", "-Xss512k"] + extra + [
        "-jar", PETCLINIC_JAR, "--server.port=%d" % PET_PORT, "--server.address=127.0.0.1",
        "--spring.threads.virtual.enabled=true", "--spring.main.banner-mode=off"]
    return run_server(name, cmd, os.path.join(WORK, "petclinic"), PET_PORT, drive_petclinic)


def tomcat_base():
    base = os.path.join(WORK, "tomcat-base")
    if not os.path.isdir(base):
        os.makedirs(base)
        for d in ("conf", "webapps"):
            shutil.copytree(os.path.join(TOMCAT, d), os.path.join(base, d))
        for d in ("logs", "temp", "work"):
            os.makedirs(os.path.join(base, d), exist_ok=True)
        sx = os.path.join(base, "conf", "server.xml")
        with open(sx, encoding="utf-8") as fh:
            x = fh.read()
        x = x.replace('<Server port="8005"', '<Server port="-1"')
        x = x.replace('<Connector port="8080" protocol="HTTP/1.1"',
                      '<Connector port="%d" address="127.0.0.1" protocol="HTTP/1.1"' % TOMCAT_PORT)
        with open(sx, "w", encoding="utf-8") as fh:
            fh.write(x)
    return base


def scenario_tomcat(name, live):
    base = tomcat_base()
    cp = os.pathsep.join([os.path.join(TOMCAT, "bin", "bootstrap.jar"), os.path.join(TOMCAT, "bin", "tomcat-juli.jar")])
    cmd = ["java", "-Xmx512m", "-Xms64m", "-Xss512k",
           "-Dcatalina.home=" + TOMCAT, "-Dcatalina.base=" + base, "-Djava.io.tmpdir=" + os.path.join(base, "temp"),
           "-Djava.util.logging.manager=org.apache.juli.ClassLoaderLogManager",
           "-Djava.util.logging.config.file=" + os.path.join(base, "conf", "logging.properties"),
           "-cp", cp, "org.apache.catalina.startup.Bootstrap", "start"]
    return run_server(name, cmd, base, TOMCAT_PORT, drive_tomcat, live_jmap=live)


def h2_server_cmd(xmx, extra=()):
    return ["java", "-Xmx%dm" % xmx, "-Xss512k", "-Dh2.bindAddress=127.0.0.1"] + list(extra) + [
        "-cp", H2_JAR, "org.h2.tools.Server", "-tcp", "-tcpPort", str(H2_PORT), "-ifNotExists",
        "-baseDir", os.path.join(WORK, "h2db")]


def h2_shell(sql, timeout=600):
    url = "jdbc:h2:tcp://127.0.0.1:%d/mem:demo;DB_CLOSE_DELAY=-1" % H2_PORT
    return subprocess.run(["java", "-Xmx64m", "-cp", H2_JAR, "org.h2.tools.Shell", "-url", url,
                           "-user", "sa", "-password", "", "-sql", sql],
                          capture_output=True, text=True, timeout=timeout)


def drive_h2(port):
    sql = ("CREATE TABLE IF NOT EXISTS customer(id INT PRIMARY KEY, name VARCHAR(100), email VARCHAR(200), note VARCHAR(2000));"
           "INSERT INTO customer SELECT X, 'customer-' || X, 'c' || X || '@example.test', REPEAT('n', 400) FROM SYSTEM_RANGE(1, 5000);"
           "CREATE INDEX IF NOT EXISTS customer_name ON customer(name);"
           "SELECT COUNT(*), SUM(LENGTH(note)) FROM customer;")
    p = h2_shell(sql)
    if p.returncode != 0:
        raise RuntimeError("h2 shell failed: " + (p.stdout + p.stderr)[-500:])
    return 4


def run_server(name, cmd, cwd, port, driver, live_jmap=False):
    rec = {"name": name, "cmd": " ".join(cmd)}
    proc = None
    try:
        proc, rec["free_ram_mb_before"] = start(name, cmd, cwd, port)
        t = time.time()
        rec["requests"] = driver(port)
        rec["drive_s"] = round(time.time() - t, 1)
        time.sleep(2)
        dump, crec = capture(proc.pid, name, live_jmap=live_jmap)
        rec.update(crec)
        rec["jvm_pid"] = proc.pid
    finally:
        if proc is not None:
            kill_tree(proc)
            proc._logf.close()
    rec["dump"] = os.path.relpath(dump, T)
    rec["dump_bytes"] = os.path.getsize(dump) if os.path.exists(dump) else None
    rec["status"] = "OK" if rec["dump_bytes"] else "NO-DUMP"
    log(rec)
    print(name, rec["status"], rec["dump_bytes"])
    return rec


def scenario_h2_oom(name):
    dump = os.path.join(DUMPS, name + ".hprof")
    if os.path.exists(dump):
        os.remove(dump)
    cmd = h2_server_cmd(48, ["-XX:+HeapDumpOnOutOfMemoryError", "-XX:HeapDumpPath=" + dump])
    rec = {"name": name, "cmd": " ".join(cmd)}
    proc = None
    try:
        proc, rec["free_ram_mb_before"] = start(name, cmd, os.path.join(WORK, "h2"), H2_PORT)
        h2_shell("CREATE TABLE big(id BIGINT AUTO_INCREMENT PRIMARY KEY, payload VARCHAR(100000));")
        rounds = 0
        while rounds < 200 and not os.path.exists(dump):
            # Each round adds ~10 MB of row data to the in-memory database.
            p = h2_shell("INSERT INTO big(payload) SELECT REPEAT('oom-row-' || X, 1000) FROM SYSTEM_RANGE(1, 1000);")
            rounds += 1
            if "OutOfMemory" in (p.stdout + p.stderr) or proc.poll() is not None:
                break
        deadline = time.time() + 120
        while time.time() < deadline:  # wait until HotSpot has finished writing the dump
            log_txt = open(os.path.join(RESULTS, name + ".jvm.log"), encoding="utf-8", errors="replace").read()
            if "Heap dump file created" in log_txt:
                break
            time.sleep(1)
        rec["insert_rounds"] = rounds
        rec["jvm_log_tail"] = log_txt[-600:]
        rec["dump_tool"] = "-XX:+HeapDumpOnOutOfMemoryError"
    finally:
        if proc is not None:
            kill_tree(proc)
            proc._logf.close()
    rec["dump"] = os.path.relpath(dump, T)
    rec["dump_bytes"] = os.path.getsize(dump) if os.path.exists(dump) else None
    rec["status"] = "OK" if rec["dump_bytes"] else "NO-DUMP"
    log(rec)
    print(name, rec["status"], rec["dump_bytes"])
    return rec


def scenario_vthreads(name):
    src = os.path.join(RA, "vthreads", "VThreadsDemo.java")
    classes = os.path.join(WORK, "vthreads-classes")
    os.makedirs(classes, exist_ok=True)
    subprocess.run(["javac", "-d", classes, src], check=True)
    ready = os.path.join(WORK, "vthreads.ready")
    if os.path.exists(ready):
        os.remove(ready)
    cmd = ["java", "-Xmx128m", "-XX:ActiveProcessorCount=2", "-cp", classes, "VThreadsDemo", ready]
    rec = {"name": name, "cmd": " ".join(cmd)}
    proc = None
    try:
        proc, rec["free_ram_mb_before"] = start(name, cmd, WORK, None)
        deadline = time.time() + 60
        while not os.path.exists(ready) and time.time() < deadline:
            time.sleep(0.2)
        dump, crec = capture(proc.pid, name)
        rec.update(crec)
    finally:
        if proc is not None:
            kill_tree(proc)
            proc._logf.close()
    rec["dump"] = os.path.relpath(dump, T)
    rec["dump_bytes"] = os.path.getsize(dump) if os.path.exists(dump) else None
    rec["status"] = "OK" if rec["dump_bytes"] else "NO-DUMP"
    log(rec)
    print(name, rec["status"], rec["dump_bytes"])
    return rec


SCENARIOS = {
    "vthreads": lambda: scenario_vthreads("vthreads"),
    "petclinic": lambda: scenario_petclinic("petclinic", []),
    "petclinic-nocoops": lambda: scenario_petclinic("petclinic-nocoops", ["-XX:-UseCompressedOops"]),
    "tomcat": lambda: scenario_tomcat("tomcat", False),
    "tomcat-live": lambda: scenario_tomcat("tomcat-live", True),
    "h2": lambda: run_server("h2", h2_server_cmd(256), os.path.join(WORK, "h2"), H2_PORT, drive_h2),
    "h2-oom": lambda: scenario_h2_oom("h2-oom"),
}

if __name__ == "__main__":
    for d in (WORK, DUMPS, RESULTS):
        os.makedirs(d, exist_ok=True)
    for s in sys.argv[1:]:
        SCENARIOS[s]()
