"""Compares heapai's thread stacks with `jcmd <pid> Thread.print`.

    py -I compare_threads.py THREAD_PRINT.txt HEAPAI_THREADS.json [--out RESULT.json]

HEAPAI_THREADS.json is the get_threads MCP result (app_threads_only=false), i.e. a list
of {name_untrusted, frames: ["cls.method:line"|"cls.method"], locals_per_frame}.
A thread matches when its name is found and its frames (class.method:line) equal the
Thread.print frames. Thread.print is taken a moment before the dump, so a thread that
was running (not parked/waiting) may legitimately differ.
"""

import argparse
import json
import re
import sys


def parse_thread_print(path):
    threads = {}
    cur = None
    with open(path, encoding="utf-8", errors="replace") as fh:
        for line in fh:
            m = re.match(r'^"(.*)" (#\d+ )?(\[\d+\] )?(daemon )?(virtual )?', line)
            if m and ("tid=" in line or "#" in line):
                cur = {"name": m.group(1), "frames": [], "virtual": "virtual" in line[:200], "header": line.strip()[:160]}
                threads.setdefault(cur["name"], []).append(cur)
                continue
            m = re.match(r"^\s+at (\S+)\.([^.(]+)\((.*)\)", line)
            if m and cur is not None:
                cls, meth, loc = m.group(1), m.group(2), m.group(3)
                cls = cls.replace("/0x", "+0x")  # hidden classes: Thread.print 'X/0x..', HPROF 'X+0x..'
                lm = re.search(r":(\d+)$", loc)
                cur["frames"].append("%s.%s%s" % (cls, meth, (":" + lm.group(1)) if lm else ""))
            elif line.strip() == "" and cur is not None:
                cur = None
    return threads


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("tp")
    ap.add_argument("heapai")
    ap.add_argument("--out")
    a = ap.parse_args()
    tp = parse_thread_print(a.tp)
    with open(a.heapai, encoding="utf-8") as fh:
        hj = json.load(fh)
    rows = []
    for t in hj:
        # heapai appends the mounted virtual thread to a carrier's name; Thread.print uses the carrier's.
        name = re.sub(r' \(carrying virtual thread ".*"\)$', "", t["name_untrusted"])
        cand = tp.get(name, [])
        best = None
        for c in cand:
            same = c["frames"] == t["frames"]
            prefix = sum(1 for x, y in zip(c["frames"][::-1], t["frames"][::-1]) if x == y)
            score = (same, prefix)
            if best is None or score > best[0]:
                best = (score, c)
        rows.append({
            "name": name,
            "in_thread_print": bool(cand),
            "frames_heapai": len(t["frames"]),
            "frames_jcmd": len(best[1]["frames"]) if best else None,
            "frames_equal": bool(best and best[0][0]),
            "common_bottom_frames": best[0][1] if best else 0,
            "locals_total": sum(t.get("locals_per_frame", [])),
            "with_line": sum(1 for f in t["frames"] if re.search(r":\d+$", f)),
            "first_diff": None if not best or best[0][0] else next(
                ((x, y) for x, y in zip(t["frames"], best[1]["frames"]) if x != y), ("<len>", "<len>")),
        })
    platform_tp = {n for n, v in tp.items() for c in v if not c["virtual"]}
    missing = sorted(platform_tp - {r["name"] for r in rows})
    res = {
        "heapai_threads": len(rows),
        "thread_print_threads": sum(len(v) for v in tp.values()),
        "names_found": sum(1 for r in rows if r["in_thread_print"]),
        "frames_equal": sum(1 for r in rows if r["frames_equal"]),
        "frames_with_line": sum(r["with_line"] for r in rows),
        "frames_total": sum(r["frames_heapai"] for r in rows),
        "thread_print_only": missing,
        "rows": rows,
    }
    print("heapai threads=%d  Thread.print=%d  names found=%d  identical stacks=%d  frames with file:line=%d/%d" % (
        res["heapai_threads"], res["thread_print_threads"], res["names_found"], res["frames_equal"],
        res["frames_with_line"], res["frames_total"]))
    for r in rows:
        if not r["in_thread_print"] or not r["frames_equal"]:
            print("  DIFF %-50s found=%s heapai=%s jcmd=%s first_diff=%s" % (
                r["name"][:50], r["in_thread_print"], r["frames_heapai"], r["frames_jcmd"], r["first_diff"]))
    print("  only in Thread.print (platform, not in dump):", missing[:30])
    if a.out:
        with open(a.out, "w", encoding="utf-8") as fh:
            json.dump(res, fh, indent=2)
    return 0


if __name__ == "__main__":
    sys.exit(main())
