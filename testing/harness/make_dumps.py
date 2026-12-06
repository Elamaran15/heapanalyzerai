"""Generates golden-set heap dumps from the LeakLab fixtures.

    py testing\\harness\\make_dumps.py SPEC [SPEC ...]

SPEC names are keys of SPECS below. For hold-style scenarios the JVM builds
its heap, then this script captures `jcmd PID GC.class_histogram` (the oracle)
and `jcmd PID GC.heap_dump` back-to-back (both force a full GC, so live-object
counts are directly comparable), then kills the JVM. For the download
scenario the JVM writes the dump itself via -XX:+HeapDumpOnOutOfMemoryError.

Refuses to start a JVM whose -Xmx exceeds the machine's current commit
headroom minus a safety margin (this machine has ~8 GB RAM and very little
free) -- the refusal is recorded in results\\dumpgen.json.
"""

import gzip
import json
import os
import shutil
import subprocess
import sys
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import winmem  # noqa: E402

T = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
DUMPS = os.path.join(T, "dumps")
CLASSES = os.path.join(T, "fixtures", "java", "classes")
RESULTS = os.path.join(T, "results")

COMMON = ["-XX:+UseSerialGC", "-Xss512k", "-XX:TieredStopAtLevel=1"]

SPECS = {
    # name: (scenario, size_mb, xmx_mb, extra jvm flags)
    "xs-mixed": ("mixed", 40, 128, []),
    "xs-mixed-nocoops": ("mixed", 40, 160, ["-XX:-UseCompressedOops"]),
    "xs-healthy": ("healthy", 30, 96, []),
    "xs-download-oom": ("download", 64, 64, []),
    "s-mixed": ("mixed", 220, 400, []),
    "s-download-oom": ("download", 200, 200, []),
    "m-mixed": ("mixed", 850, 1400, []),
}

SAFETY_MB = 600


def log(rec):
    path = os.path.join(RESULTS, "dumpgen.json")
    data = []
    if os.path.exists(path):
        with open(path, encoding="utf-8") as fh:
            data = json.load(fh)
    data.append(rec)
    with open(path, "w", encoding="utf-8") as fh:
        json.dump(data, fh, indent=2)


def jcmd(pid, *args, out=None, timeout=600):
    p = subprocess.run(["jcmd", str(pid)] + list(args), capture_output=True,
                       text=True, timeout=timeout)
    if out:
        with open(out, "w", encoding="utf-8") as fh:
            fh.write(p.stdout)
    return p


def make(name):
    scenario, size_mb, xmx, extra = SPECS[name]
    rec = {"name": name, "scenario": scenario, "size_mb": size_mb, "xmx_mb": xmx,
           "flags": extra, "free_ram_mb_before": winmem.free_ram_mb(),
           "commit_free_mb_before": winmem.commit_free_mb()}
    if rec["commit_free_mb_before"] - SAFETY_MB < xmx:
        rec["status"] = "SKIPPED-LOW-MEMORY"
        print(name, rec["status"], rec)
        log(rec)
        return rec
    dump = os.path.join(DUMPS, name + ".hprof")
    ready = os.path.join(DUMPS, name + ".ready")
    expected = os.path.join(DUMPS, name + ".expected.json")
    for p in (dump, ready):
        if os.path.exists(p):
            os.remove(p)
    cmd = ["java", "-Xmx%dm" % xmx] + COMMON + extra
    if scenario == "download":
        cmd += ["-XX:+HeapDumpOnOutOfMemoryError", "-XX:HeapDumpPath=" + dump]
    cmd += ["-cp", CLASSES, "com.example.leaks.LeakLab", scenario, str(size_mb), ready, expected]
    rec["cmd"] = " ".join(cmd)
    t0 = time.time()
    proc = subprocess.Popen(cmd, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
    sampler = winmem.PeakSampler(proc.pid)
    try:
        if scenario == "download":
            out, _ = proc.communicate(timeout=600)
            rec["jvm_output"] = out[-2000:]
        else:
            deadline = time.time() + 600
            while not os.path.exists(ready):
                if proc.poll() is not None:
                    rec["status"] = "JVM-EXITED"
                    rec["jvm_output"] = proc.stdout.read()[-2000:]
                    log(rec)
                    return rec
                if time.time() > deadline:
                    raise TimeoutError("JVM never became ready")
                time.sleep(0.5)
            time.sleep(1.0)
            rec["build_s"] = round(time.time() - t0, 1)
            th = time.time()
            jcmd(proc.pid, "GC.class_histogram", out=os.path.join(DUMPS, name + ".histo.txt"))
            rec["histo_s"] = round(time.time() - th, 1)
            td = time.time()
            r = jcmd(proc.pid, "GC.heap_dump", dump)
            rec["heap_dump_s"] = round(time.time() - td, 1)
            rec["jcmd_dump_output"] = r.stdout.strip()[-500:]
    finally:
        rec["jvm_peak_ws_mb"] = sampler.stop()
        if proc.poll() is None:
            proc.kill()
            proc.wait()
    rec["dump_bytes"] = os.path.getsize(dump) if os.path.exists(dump) else None
    rec["status"] = "OK" if rec["dump_bytes"] else "NO-DUMP"
    rec["free_ram_mb_after"] = winmem.free_ram_mb()
    print(name, rec["status"], rec.get("dump_bytes"))
    log(rec)
    return rec


def gzip_copy(name):
    src = os.path.join(DUMPS, name + ".hprof")
    dst = src + ".gz"
    with open(src, "rb") as fi, gzip.open(dst, "wb", compresslevel=6) as fo:
        shutil.copyfileobj(fi, fo, 4 * 1024 * 1024)
    rec = {"name": name + ".hprof.gz", "status": "OK", "dump_bytes": os.path.getsize(dst)}
    log(rec)
    print("gzipped", dst, rec["dump_bytes"])


if __name__ == "__main__":
    os.makedirs(DUMPS, exist_ok=True)
    for arg in sys.argv[1:]:
        if arg.startswith("gzip:"):
            gzip_copy(arg[5:])
        else:
            make(arg)
