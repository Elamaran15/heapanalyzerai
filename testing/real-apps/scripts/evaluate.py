"""Runs heapai on real-app dumps and checks it against the jcmd oracles.

    py -I testing\\real-apps\\scripts\\evaluate.py [DUMP.hprof ...]   (default: testing/dumps/real/*.hprof)

Per dump: `heapai analyze --json` (wall time, index_ms, peak working set sampled every
50 ms), histogram vs NAME.histo.txt, threads vs NAME.threads.txt (via the MCP
get_threads tool), crash site. Writes results/<name>.eval.json and results/summary.json
and prints a markdown table.
"""

import glob
import json
import os
import subprocess
import sys
import time

HERE = os.path.dirname(os.path.abspath(__file__))
RA = os.path.dirname(HERE)
T = os.path.dirname(RA)
ROOT = os.path.dirname(T)
sys.path.insert(0, os.path.join(T, "harness"))
sys.path.insert(0, HERE)
import winmem  # noqa: E402
from mcp_client import Client  # noqa: E402

EXE = os.environ.get("HEAPAI_EXE") or os.path.join(ROOT, "target", "release", "heapai.exe")
RESULTS = os.path.join(RA, "results")


def run_analyze(dump):
    out = os.path.join(RESULTS, os.path.basename(dump)[:-6] + ".heapai.json")
    t = time.time()
    with open(out, "w", encoding="utf-8") as fh:
        p = subprocess.Popen([EXE, "analyze", dump, "--json", "--top", "1000000"], stdout=fh, stderr=subprocess.PIPE)
        _o, err = p.communicate(timeout=3600)
        # Popen still holds the process handle, so the exited process's peak counters are readable.
        peak_ws, peak_priv = winmem.peak_ws_mb(p.pid), winmem.peak_private_mb(p.pid)
    wall = time.time() - t
    idx = None
    if p.returncode == 0:
        with open(out, encoding="utf-8") as fh:
            idx = json.load(fh)["summary"]["index_ms"]
    return p.returncode, out, wall, (peak_ws, peak_priv), err.decode(errors="replace"), idx


def py(script, *args):
    p = subprocess.run([sys.executable, "-I", os.path.join(HERE, script)] + list(args), capture_output=True, text=True)
    return p.stdout + p.stderr


def evaluate(dump):
    name = os.path.basename(dump)[:-6]
    base = dump[:-6]
    # Best of three: this shared 8 GB machine pages heavily, so single timings are noisy.
    runs = [run_analyze(dump) for _ in range(3)]
    rc, out, _w, peak, err, _i = runs[-1]
    wall = min(r[2] for r in runs)
    index_ms_runs = [r[5] for r in runs if r[5] is not None]
    rec = {"name": name, "file_mb": round(os.path.getsize(dump) / 2**20, 1), "exit": rc, "stderr": err[-300:],
           "wall_s": round(wall, 2), "peak_ws_mb": peak[0], "peak_private_mb": peak[1]}
    if rc != 0:
        return rec
    with open(out, encoding="utf-8") as fh:
        rep = json.load(fh)
    s = rep["summary"]
    s["index_ms"] = min(index_ms_runs)
    rec["index_ms_runs"] = index_ms_runs
    rec.update(objects=s["objects"], index_ms=s["index_ms"], truncated=s["truncated"], size_model=s["size_model"]["name"],
               s_per_million=round(s["index_ms"] / 1000 / max(1, s["objects"] / 1e6), 3),
               # Private bytes = the index and tables; the working set also counts the mapped dump file.
               bytes_per_object=round(peak[1] * 2**20 / max(1, s["objects"]), 1) if peak[1] else None,
               crash_site=None if not rep["crash_site"] else {
                   "thread": rep["crash_site"]["thread"], "certainty": rep["crash_site"]["certainty"],
                   "frame": "%s.%s" % (rep["crash_site"]["frames"][rep["crash_site"]["frame_index"]]["class_name"],
                                       rep["crash_site"]["frames"][rep["crash_site"]["frame_index"]]["method"])})
    if os.path.exists(base + ".histo.txt"):
        hres = os.path.join(RESULTS, name + ".histo-compare.json")
        rec["histo_compare_text"] = py("compare_histo.py", base + ".histo.txt", out, "--out", hres, "--show", "12")
        with open(hres, encoding="utf-8") as fh:
            h = json.load(fh)
        rec.update(count_match_pct=h["count_match_pct"], bytes_ratio=h["bytes_ratio"])
    if os.path.exists(base + ".threads.txt"):
        c = Client(EXE, [os.path.dirname(dump)])
        try:
            c.initialize()
            _r, th, _s = c.call("get_threads", {"path": dump, "app_threads_only": False})
        finally:
            c.close()
        tj = os.path.join(RESULTS, name + ".threads.json")
        with open(tj, "w", encoding="utf-8") as fh:
            json.dump(th, fh, indent=2)
        tres = os.path.join(RESULTS, name + ".threads-compare.json")
        rec["threads_compare_text"] = py("compare_threads.py", base + ".threads.txt", tj, "--out", tres)
        with open(tres, encoding="utf-8") as fh:
            tc = json.load(fh)
        rec.update(threads_heapai=tc["heapai_threads"], threads_names_found=tc["names_found"],
                   threads_identical=tc["frames_equal"])
    with open(os.path.join(RESULTS, name + ".eval.json"), "w", encoding="utf-8") as fh:
        json.dump(rec, fh, indent=2)
    return rec


def main():
    dumps = sys.argv[1:] or sorted(glob.glob(os.path.join(T, "dumps", "real", "*.hprof")))
    recs = [evaluate(os.path.abspath(d)) for d in dumps]
    with open(os.path.join(RESULTS, "summary.json"), "w", encoding="utf-8") as fh:
        json.dump(recs, fh, indent=2)
    print("| dump | size MB | objects | index ms | s/M obj | peak WS MB | peak private MB | private B/obj | histo count match % | bytes ratio | threads (found/identical/total) | crash site |")
    print("|---|---|---|---|---|---|---|---|---|---|---|---|")
    for r in recs:
        cs = r.get("crash_site")
        print("| %s | %s | %s | %s | %s | %s | %s | %s | %s | %s | %s | %s |" % (
            r["name"], r["file_mb"], r.get("objects"), r.get("index_ms"), r.get("s_per_million"), r.get("peak_ws_mb"),
            r.get("peak_private_mb"),
            r.get("bytes_per_object"), r.get("count_match_pct", "-"), r.get("bytes_ratio", "-"),
            "%s/%s/%s" % (r.get("threads_names_found"), r.get("threads_identical"), r.get("threads_heapai")) if "threads_heapai" in r else "-",
            "none" if not cs else "%s: %s @ %s" % (cs["certainty"], cs["thread"][:40], cs["frame"])))
    return 0


if __name__ == "__main__":
    sys.exit(main())
