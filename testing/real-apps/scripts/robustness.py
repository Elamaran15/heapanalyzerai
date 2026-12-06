"""Truncates and corrupts a real dump and checks heapai never panics or hangs.

    py -I robustness.py HEAPAI_EXE SOURCE.hprof [--out RESULT.json]

Cases: truncation at 3 points (inside the header records, mid heap segment, just
before the end); single-byte and block corruption at fixed seeds (sub-record tags,
record lengths, array lengths); MCP-free, CLI only (`analyze --json`). PASS means exit
0 with `truncated`/warnings or a non-zero exit with a one-line error, within 120 s,
and never the Rust panic exit code 101.
"""

import json
import os
import random
import subprocess
import sys
import time


def run(exe, path):
    t = time.time()
    try:
        p = subprocess.run([exe, "analyze", path, "--json", "--top", "5"], capture_output=True, timeout=120)
    except subprocess.TimeoutExpired:
        return {"verdict": "HANG", "secs": 120}
    out = p.stdout.decode(errors="replace")
    err = p.stderr.decode(errors="replace").strip()
    rec = {"exit": p.returncode, "secs": round(time.time() - t, 2), "stderr": err[-240:]}
    if p.returncode == 101 or "panicked" in err:
        rec["verdict"] = "PANIC"
    elif p.returncode == 0:
        s = json.loads(out)["summary"]
        rec.update(objects=s["objects"], truncated=s["truncated"], warnings=s["warnings"][:3])
        rec["verdict"] = "PARTIAL" if s["truncated"] else "OK"
    else:
        rec["verdict"] = "ERROR" if err and len(err.splitlines()) <= 3 else "UNCLEAR-ERROR"
    return rec


def main():
    exe, src = sys.argv[1], sys.argv[2]
    out = sys.argv[4] if len(sys.argv) > 4 and sys.argv[3] == "--out" else None
    data = open(src, "rb").read()
    work = os.path.join(os.path.dirname(os.path.abspath(src)), "robust")
    os.makedirs(work, exist_ok=True)
    n = len(data)
    cases = []
    for label, cut in [("trunc-2pct", n * 2 // 100), ("trunc-50pct", n // 2), ("trunc-end-7", n - 7)]:
        cases.append((label, data[:cut]))
    rnd = random.Random(1234)
    for k in range(6):
        b = bytearray(data)
        for _ in range(1 + k * 4):
            pos = rnd.randrange(64, n)
            b[pos] = rnd.randrange(256)
        cases.append(("flip-%d-bytes-seed1234-%d" % (1 + k * 4, k), bytes(b)))
    b = bytearray(data)
    start = n // 3
    b[start:start + 4096] = bytes(rnd.randrange(256) for _ in range(4096))
    cases.append(("random-4KiB-block-at-third", bytes(b)))
    b = bytearray(data)
    b[n // 2:n // 2 + 65536] = b"\xff" * 65536
    cases.append(("0xFF-64KiB-block-at-half", bytes(b)))
    b = bytearray(data)
    b[19:23] = (2).to_bytes(4, "big")
    cases.append(("id-size-2", bytes(b)))
    results = []
    for label, blob in cases:
        p = os.path.join(work, label + ".hprof")
        with open(p, "wb") as fh:
            fh.write(blob)
        r = run(exe, p)
        r["case"] = label
        results.append(r)
        print("%-30s %-13s exit=%s %5ss objects=%s %s" % (label, r["verdict"], r.get("exit"), r.get("secs"),
                                                          r.get("objects"), r.get("stderr", "")[:110]))
        os.remove(p)
    if out:
        with open(out, "w", encoding="utf-8") as fh:
            json.dump(results, fh, indent=2)
    return 1 if any(r["verdict"] in ("PANIC", "HANG", "UNCLEAR-ERROR") for r in results) else 0


if __name__ == "__main__":
    sys.exit(main())
