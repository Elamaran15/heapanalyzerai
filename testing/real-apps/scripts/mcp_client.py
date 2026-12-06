"""Minimal MCP stdio client for testing `heapai mcp`.

    py -I mcp_client.py HEAPAI_EXE --allow-dir DIR call TOOL '{"path": "..."}'
    py -I mcp_client.py HEAPAI_EXE --allow-dir DIR list
    py -I mcp_client.py HEAPAI_EXE --allow-dir DIR suite DUMP NON_HPROF OUTSIDE_FILE   # full check list

Speaks newline-delimited JSON-RPC 2.0: initialize -> notifications/initialized ->
tools/list / tools/call. The server process is always terminated on exit.
"""

import json
import os
import subprocess
import sys
import time


class Client:
    def __init__(self, exe, allow_dirs):
        args = [exe, "mcp"]
        for d in allow_dirs:
            args += ["--allow-dir", d]
        self.p = subprocess.Popen(args, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE)
        self.n = 0

    def send(self, msg):
        self.p.stdin.write((json.dumps(msg) + "\n").encode())
        self.p.stdin.flush()

    def request(self, method, params=None):
        self.n += 1
        self.send({"jsonrpc": "2.0", "id": self.n, "method": method, "params": params or {}})
        while True:
            line = self.p.stdout.readline()
            if not line:
                raise RuntimeError("server closed stdout; stderr: " + self.p.stderr.read().decode(errors="replace")[-500:])
            msg = json.loads(line)
            if msg.get("id") == self.n:
                return msg

    def initialize(self):
        r = self.request("initialize", {"protocolVersion": "2024-11-05", "capabilities": {},
                                        "clientInfo": {"name": "real-app-test", "version": "0"}})
        self.send({"jsonrpc": "2.0", "method": "notifications/initialized"})
        return r

    def call(self, tool, args):
        t = time.time()
        r = self.request("tools/call", {"name": tool, "arguments": args})
        text = "".join(c.get("text", "") for c in r.get("result", {}).get("content", []))
        try:
            body = json.loads(text)
        except ValueError:
            body = text
        return r, body, round(time.time() - t, 2)

    def close(self):
        try:
            self.p.stdin.close()
            self.p.wait(timeout=10)
        except Exception:
            self.p.kill()
            self.p.wait()


def suite(c, dump, non_hprof, outside):
    allowed = os.path.dirname(os.path.abspath(dump))
    checks = []

    def check(cid, ok, detail):
        checks.append({"id": cid, "ok": bool(ok), "detail": detail})
        print("%-4s %-34s %s" % ("PASS" if ok else "FAIL", cid, str(detail)[:150]))

    init = c.initialize()
    check("initialize", init.get("result", {}).get("serverInfo", {}).get("name") == "heap-analyzer-ai",
          init.get("result", {}).get("serverInfo"))
    tl = c.request("tools/list")
    names = sorted(t["name"] for t in tl["result"]["tools"])
    check("tools/list = 4 tools", names == ["analyze_dump", "get_crash_site", "get_histogram", "get_threads"], names)
    _r, a, s = c.call("analyze_dump", {"path": dump})
    check("analyze_dump", isinstance(a, dict) and a.get("summary", {}).get("objects", 0) > 0,
          "objects=%s crash=%s %ss" % (isinstance(a, dict) and a.get("summary", {}).get("objects"),
                                         isinstance(a, dict) and (a.get("crash_site") or {}).get("certainty"), s))
    _r, h, s = c.call("get_histogram", {"path": dump, "top": 5, "filter": "String"})
    check("get_histogram top/filter", isinstance(h, list) and 0 < len(h) <= 5 and all("String" in x["class_name"] for x in h),
          [x["class_name"] for x in h] if isinstance(h, list) else h)
    _r, h, s = c.call("get_histogram", {"path": dump, "top": 100000})
    check("get_histogram top capped at 500", isinstance(h, list) and len(h) <= 500, len(h) if isinstance(h, list) else h)
    _r, cs, s = c.call("get_crash_site", {"path": dump})
    check("get_crash_site", "error" not in (cs if isinstance(cs, dict) else {}), (cs or {}).get("thread") if isinstance(cs, dict) else cs)
    _r, th, s = c.call("get_threads", {"path": dump, "app_threads_only": False})
    check("get_threads", isinstance(th, list) and len(th) > 0 and all("name_untrusted" in t for t in th),
          "%d threads" % (len(th) if isinstance(th, list) else -1))
    _r, e, s = c.call("analyze_dump", {"path": outside})
    check("outside --allow-dir refused", isinstance(e, dict) and "outside the allowed folders" in e.get("error", ""), e)
    # Same file reached through the allowed folder with '..' (OUTSIDE_FILE must sit in its parent).
    esc = allowed + os.sep + ".." + os.sep + os.path.basename(outside)
    _r, e, s = c.call("analyze_dump", {"path": esc})
    check("'..' escape refused", isinstance(e, dict) and "outside the allowed folders" in e.get("error", ""), {"path": esc, "resp": e})
    _r, e, s = c.call("analyze_dump", {"path": non_hprof})
    check("non-HPROF file -> clear error", isinstance(e, dict) and "error" in e, e)
    _r, e, s = c.call("analyze_dump", {"path": os.path.join(allowed, "does-not-exist.hprof")})
    check("missing file -> clear error", isinstance(e, dict) and "error" in e, e)
    _r, e, s = c.call("get_threads", {"path": dump, "app_threads_only": True})
    check("server still alive after errors", isinstance(e, list), "%s app threads" % (len(e) if isinstance(e, list) else e))
    return checks


def main():
    exe = sys.argv[1]
    rest = sys.argv[2:]
    allow = []
    while rest and rest[0] == "--allow-dir":
        allow.append(rest[1])
        rest = rest[2:]
    c = Client(exe, allow)
    try:
        if rest[0] == "list":
            c.initialize()
            print(json.dumps(c.request("tools/list"), indent=2))
        elif rest[0] == "call":
            c.initialize()
            _r, body, _s = c.call(rest[1], json.loads(rest[2]))
            print(json.dumps(body, indent=2) if not isinstance(body, str) else body)
        elif rest[0] == "suite":
            checks = suite(c, *rest[1:4])
            if len(rest) > 4:
                with open(rest[4], "w", encoding="utf-8") as fh:
                    json.dump(checks, fh, indent=2)
            return 0 if all(x["ok"] for x in checks) else 1
    finally:
        c.close()
    return 0


if __name__ == "__main__":
    sys.exit(main())
