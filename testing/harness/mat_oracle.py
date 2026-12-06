"""Eclipse MAT as a test oracle for the engine (phase 3).

    python -I testing/harness/mat_oracle.py capture --mat D:/software/mat --dumps testing/dumps [names...]
    python -I testing/harness/mat_oracle.py bench   --dumps testing/dumps --heapai target/release/heapai.exe

MAT is only *run* here; nothing from it enters the product. Reference files keep object ids, class names and
numbers only: heap text (thread names, strings) never reaches them, because the synthetic dumps plant hostile text.
"""
import argparse
import csv
import io
import json
import os
import re
import subprocess
import sys
import zipfile
from html.parser import HTMLParser
from pathlib import Path

REPO = Path(__file__).resolve().parents[2]
OUT = REPO / "testing" / "oracles" / "mat"

_CLASS = r"[A-Za-z_$][\w$]*(?:\.[A-Za-z_$][\w$]*)*(?:\[\])*"
# What may be written to a reference file: a dotted class name or a primitive array. A one-word heap string
# ("IGNORE") is identifier-shaped too, so a bare word never counts as a class.
_SAFE_CLASS = (r"(?:[A-Za-z_$][\w$]*(?:\.[A-Za-z_$][\w$]*)+"
               r"|(?:boolean|byte|char|short|int|long|float|double))(?:\[\])*")
_SAFE = [
    re.compile(rf"^{_SAFE_CLASS}$"),
    re.compile(r"^[\w$.<>]+\([\w/$;\[]*\)[\w/$;\[]+$"),  # JVM method signature
    re.compile(r"^[\w$]+\.java:\d+$"),
]


def _csv_rows(text: str) -> list[list[str]]:
    rows = list(csv.reader(io.StringIO(text)))
    return [r for r in rows[1:] if r and r[0]]


def parse_histogram_csv(text: str) -> list[dict]:
    return [{"class": r[0], "objects": int(r[1]), "shallow": int(r[2])} for r in _csv_rows(text)]


def _split_label(label: str) -> tuple[str, str, bool]:
    """'java.lang.Thread @ 0xfce4a720  report-job' -> class, id, mirror; the thread name is dropped."""
    m = re.match(r"^(class )?(\S+) @ (0x[0-9a-fA-F]+)", label)
    if not m:
        raise ValueError(f"unexpected dominator label shape: {label[:60]!r}")
    return m.group(2), m.group(3).lower(), bool(m.group(1))


def parse_dominator_csv(text: str) -> list[dict]:
    out = []
    for r in _csv_rows(text):
        cls, oid, mirror = _split_label(r[0])
        out.append({"id": oid, "class": cls, "shallow": int(r[1]), "retained": int(r[2]), "mirror": mirror})
    return out


def dominator_percents(text: str) -> list[float]:
    return [float(r[3]) for r in _csv_rows(text)]


def reachable_bytes(rows: list[dict]) -> int:
    """Total from the largest row's share; MAT prints retained / reachable as a fraction."""
    r = rows[0]
    return round(r["retained"] / r["percent"])


def safe_keywords(words: list[str]) -> list[str]:
    return [w for w in words if any(p.match(w) for p in _SAFE)]


class _Text(HTMLParser):
    """Text nodes only, with each <q>…</q> and <li>…</li> also kept as one unit."""

    def __init__(self):
        super().__init__(convert_charrefs=True)
        self.parts: list[tuple[str, str]] = []  # (tag, text): tag is 'q', 'li' or ''
        self._in: list[str] = []

    def handle_starttag(self, tag, attrs):
        if tag in ("q", "li"):
            self._in.append(tag)
            self.parts.append((tag, ""))

    def handle_endtag(self, tag):
        if tag in ("q", "li") and self._in:
            self._in.pop()

    def handle_data(self, data):
        if self._in:
            t, s = self.parts[-1]
            self.parts[-1] = (t, s + data)
        else:
            self.parts.append(("", data))


def _mentions(text: str, quoted: list[str]) -> list[str]:
    """Class names the suspect's text points at: `<class> @ 0x…` objects and quoted class names, never other text."""
    found = re.findall(rf"({_CLASS}) @ 0x[0-9a-fA-F]+", text)
    found += [q.split(" @ ")[0].strip() for q in quoted]
    out: list[str] = []
    for c in found:
        if re.fullmatch(_SAFE_CLASS, c) and c not in out:
            out.append(c)
    return out


def parse_suspects_html(html: str) -> list[dict]:
    p = _Text()
    p.feed(html)
    # Split the stream into one chunk per "Problem Suspect N" heading.
    chunks: list[tuple[int, list[tuple[str, str]]]] = []
    for tag, s in p.parts:
        h = re.fullmatch(r"\s*Problem Suspect (\d+)\s*", s) if not tag else None
        if h:
            chunks.append((int(h.group(1)), []))
        elif chunks:
            chunks[-1][1].append((tag, s.strip()))
    out = []
    for rank, parts in chunks:
        text = " ".join(s for _, s in parts)
        quoted = [s for t, s in parts if t == "q"]
        if "The classloader/component" in text:
            kind = "classloader"
        elif "The thread" in text:
            kind = "thread"
        elif re.search(r"\binstances of\b", text):
            kind = "instances"
        else:
            kind = "object"
        # The subject follows the kind phrase; a thread's subject is not in a <q>, so read it from the text.
        subj = re.search(r"(?:classloader/component|The thread|instances of)\s+(\S+)", text)
        first = subj.group(1) if subj else (quoted[0].split(" @ ")[0].strip() if quoted else "")
        pct = re.search(r"\(([\d.]+)%\)", text)
        acc = re.search(r"accumulated in one instance of\s+(\S+?),?\s", text + " ")
        kw_at = text.find("Keywords")
        keywords = [s for t, s in parts if t == "li"] if kw_at >= 0 else []
        out.append({
            "rank": rank,
            "kind": kind,
            "class": first if re.fullmatch(_SAFE_CLASS, first) else None,
            "accumulation_class": acc.group(1) if acc and re.fullmatch(_SAFE_CLASS, acc.group(1)) else None,
            "percent": float(pct.group(1)) if pct else None,
            "keywords": safe_keywords(keywords),
            "mentions": _mentions(text, quoted),
        })
    return out


def _cleanup(dump: Path) -> None:
    stem = dump.stem
    for f in dump.parent.iterdir():
        n = f.name
        if n.startswith(stem + ".") and (n.endswith(".index") or n.endswith(".threads")) or \
                n.startswith(stem + "_") and n.endswith(".zip"):
            try:
                f.unlink()
            except OSError as e:  # a killed MAT can still hold a file on Windows
                print(f"  could not remove {n}: {e}", file=sys.stderr)


def _xmx_mb(dump: Path) -> int:
    return max(1024, min(12288, 4 * dump.stat().st_size // (1024 * 1024)))


def run_mat(mat_dir: Path, dump: Path, args: list[str], timeout_s: int | None = None) -> Path | None:
    """One MAT batch run; returns the report zip, or None when MAT failed, hung or produced nothing."""
    if timeout_s is None:
        # MAT hangs on some inputs (an Android dump never finishes), so the limit scales with size.
        timeout_s = 300 + 2 * dump.stat().st_size // (1024 * 1024)
    exe = mat_dir / "MemoryAnalyzerc.exe"
    report = args[-1]
    zip_name = {"org.eclipse.mat.api:query": "Query", "org.eclipse.mat.api:suspects": "Leak_Suspects"}[report]
    z = dump.parent / f"{dump.stem}_{zip_name}.zip"
    z.unlink(missing_ok=True)
    cmd = [str(exe), "-consolelog", "-nosplash", "-application", "org.eclipse.mat.api.parse", str(dump), *args,
           "-vmargs", f"-Xmx{_xmx_mb(dump)}m"]
    try:
        r = subprocess.run(cmd, cwd=dump.parent, capture_output=True, text=True, timeout=timeout_s)
    except subprocess.TimeoutExpired:
        print(f"  MAT timed out after {timeout_s}s", file=sys.stderr)
        return None
    if r.returncode != 0 or not z.exists():
        tail = (r.stdout + r.stderr).strip().splitlines()[-3:]
        print(f"  MAT failed (exit {r.returncode}): {' | '.join(tail)[:300]}", file=sys.stderr)
        return None
    return z


def _zip_text(z: Path, suffix: str, name: str | None = None) -> str:
    with zipfile.ZipFile(z) as f:
        names = [n for n in f.namelist() if n.replace("\\", "/").endswith(suffix)]
        if name:
            names = [n for n in names if n.replace("\\", "/") == name]
        return f.read(names[0]).decode("utf-8")


def _mat_version(mat_dir: Path) -> str:
    jars = sorted((mat_dir / "plugins").glob("org.eclipse.mat.api_*.jar"))
    return jars[-1].stem.split("_", 1)[1] if jars else "unknown"


def capture(dump: Path, mat_dir: Path, out_dir: Path) -> Path | None:
    try:
        z = run_mat(mat_dir, dump, ["-format=csv", "-command=histogram", "-limit=1000000",
                                    "org.eclipse.mat.api:query"])
        if not z:
            return None
        histogram = parse_histogram_csv(_zip_text(z, ".csv"))
        z = run_mat(mat_dir, dump, ["-format=csv", "-command=dominator_tree", "-limit=50",
                                    "org.eclipse.mat.api:query"])
        if not z:
            return None
        dom_csv = _zip_text(z, ".csv")
        dominators = parse_dominator_csv(dom_csv)[:50]
        z = run_mat(mat_dir, dump, ["org.eclipse.mat.api:suspects"])
        if not z:
            return None
        suspects = parse_suspects_html(_zip_text(z, "index.html", "index.html"))
        total = reachable_bytes([{"retained": dominators[0]["retained"],
                                  "percent": dominator_percents(dom_csv)[0]}])
        ref = {
            "mat_version": _mat_version(mat_dir),
            "dump": {"name": dump.stem, "bytes": dump.stat().st_size},
            "reachable_bytes": total,
            "histogram": histogram,
            "dominators": dominators,
            "suspects": suspects,
        }
        out_dir.mkdir(parents=True, exist_ok=True)
        path = out_dir / f"{dump.stem}.json"
        path.write_text(json.dumps(ref, indent=1) + "\n", encoding="utf-8")
        return path
    except Exception as e:  # one unexpected MAT output must not stop the other dumps
        print(f"  unexpected MAT output ({type(e).__name__}: {str(e)[:120]})", file=sys.stderr)
        return None
    finally:
        _cleanup(dump)


def _dumps(folder: Path, names: list[str]) -> list[Path]:
    if names:
        return [folder / (n if n.endswith(".hprof") else n + ".hprof") for n in names]
    return sorted(folder.glob("*.hprof"))


def main(argv: list[str]) -> int:
    ap = argparse.ArgumentParser()
    sub = ap.add_subparsers(dest="cmd", required=True)
    c = sub.add_parser("capture")
    c.add_argument("--mat", default=os.environ.get("HEAPAI_MAT"), help="MAT folder (or HEAPAI_MAT)")
    c.add_argument("--dumps", default=str(REPO / "testing" / "dumps"))
    c.add_argument("--out", default=str(OUT))
    c.add_argument("names", nargs="*")
    a = ap.parse_args(argv)
    if a.cmd == "capture":
        if not a.mat:
            ap.error("--mat or HEAPAI_MAT is required")
        for d in _dumps(Path(a.dumps), a.names):
            print(f"{d.name}: ", end="", flush=True)
            p = capture(d, Path(a.mat), Path(a.out))
            print(p.name if p else "skipped (MAT could not analyse it)")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
