"""Compares heapai's class histogram with `jcmd <pid> GC.class_histogram` output.

    py -I compare_histo.py JCMD_HISTO.txt HEAPAI.json [--out RESULT.json]

HEAPAI.json is `heapai analyze DUMP --json --top 1000000`. Prints the count match rate
(classes whose object count is identical), the total-bytes ratio, and every class whose
count or bytes differ, so each mismatch can be explained.
"""

import argparse
import json
import re
import sys

PRIM = {"Z": "boolean", "C": "char", "F": "float", "D": "double", "B": "byte",
        "S": "short", "I": "int", "J": "long"}


def norm(name):
    """jcmd/JVM descriptor name -> heapai display name."""
    name = re.sub(r"\s*\((java\.|jdk\.)?[^()]*\)\s*$", "", name.strip())  # module suffix
    name = name.replace("/0x", "+0x")  # hidden classes: jcmd 'X/0x..', HPROF 'X+0x..'
    dims = len(name) - len(name.lstrip("["))
    if dims:
        elem = name[dims:]
        if elem in PRIM:
            base = PRIM[elem]
        elif elem.startswith("L") and elem.endswith(";"):
            base = elem[1:-1]
        else:
            base = elem
        name = base + "[]" * dims
    return name


def parse_jcmd(path):
    rows = {}
    with open(path, encoding="utf-8", errors="replace") as fh:
        for line in fh:
            m = re.match(r"\s*\d+:\s+(\d+)\s+(\d+)\s+(.+)$", line)
            if m:
                n = norm(m.group(3))
                c, b = rows.get(n, (0, 0))
                rows[n] = (c + int(m.group(1)), b + int(m.group(2)))
    return rows


def parse_heapai(path):
    with open(path, encoding="utf-8") as fh:
        rep = json.load(fh)
    rows = {}
    for r in rep["top_classes"]:
        c, b = rows.get(r["class_name"], (0, 0))
        rows[r["class_name"]] = (c + r["objects"], b + r["shallow_bytes"])
    return rep, rows


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("jcmd")
    ap.add_argument("heapai")
    ap.add_argument("--out")
    ap.add_argument("--show", type=int, default=40)
    a = ap.parse_args()
    j = parse_jcmd(a.jcmd)
    rep, h = parse_heapai(a.heapai)
    names = sorted(set(j) | set(h))
    exact = 0
    mism = []
    # java.lang.Class mirrors are CLASS_DUMP records, not instances, in HPROF: reported separately.
    for n in names:
        jc, jb = j.get(n, (0, 0))
        hc, hb = h.get(n, (0, 0))
        if jc == hc:
            exact += 1
        if jc != hc or jb != hb:
            mism.append({"class": n, "jcmd_count": jc, "heapai_count": hc, "jcmd_bytes": jb, "heapai_bytes": hb})
    jtot_c = sum(c for c, _ in j.values())
    jtot_b = sum(b for _, b in j.values())
    htot_c = sum(c for c, _ in h.values())
    htot_b = sum(b for _, b in h.values())
    count_mism = [m for m in mism if m["jcmd_count"] != m["heapai_count"]]
    bytes_only = [m for m in mism if m["jcmd_count"] == m["heapai_count"]]
    res = {
        "classes_union": len(names),
        "classes_count_exact": exact,
        "count_match_pct": round(100.0 * exact / max(1, len(names)), 2),
        "objects_jcmd": jtot_c, "objects_heapai": htot_c,
        "bytes_jcmd": jtot_b, "bytes_heapai": htot_b,
        "bytes_ratio": round(htot_b / max(1, jtot_b), 4),
        "classes_bytes_exact_given_count_exact": exact - len(bytes_only),
        "count_mismatches": sorted(count_mism, key=lambda m: -abs(m["jcmd_count"] - m["heapai_count"])),
        "bytes_only_mismatches": sorted(bytes_only, key=lambda m: -abs(m["jcmd_bytes"] - m["heapai_bytes"])),
    }
    print("classes=%d count-exact=%d (%.2f%%) objects jcmd=%d heapai=%d bytes jcmd=%d heapai=%d ratio=%.4f" % (
        len(names), exact, res["count_match_pct"], jtot_c, htot_c, jtot_b, htot_b, res["bytes_ratio"]))
    print("-- count mismatches (%d)" % len(count_mism))
    for m in res["count_mismatches"][:a.show]:
        print("  %-70s jcmd %8d/%10d  heapai %8d/%10d" % (m["class"][:70], m["jcmd_count"], m["jcmd_bytes"], m["heapai_count"], m["heapai_bytes"]))
    print("-- byte-only mismatches (%d)" % len(bytes_only))
    for m in res["bytes_only_mismatches"][:a.show]:
        print("  %-70s n=%d jcmd %10d heapai %10d (%+d B/obj)" % (m["class"][:70], m["jcmd_count"], m["jcmd_bytes"], m["heapai_bytes"],
                                                            (m["heapai_bytes"] - m["jcmd_bytes"]) // max(1, m["jcmd_count"])))
    if a.out:
        with open(a.out, "w", encoding="utf-8") as fh:
            json.dump(res, fh, indent=2)
    return 0


if __name__ == "__main__":
    sys.exit(main())
