#!/usr/bin/env python3
"""Both tools over the whole v3 corpus, shard by shard: robustness, speed, agreement.

    run_all.py CORPUS OUT --recite BIN [--workers N] [--genre G]

CORPUS is what build_corpus_v3.py finalized; its documents are under docs/<genre>/<hh>/,
256 shards a genre. For each shard this

  * runs recite once over the shard's directory (`--citations -f json`, one thread),
    timed, and — when the run fails or hangs — once over each file, so that every panic
    and every timeout is pinned to the document that caused it;
  * runs eyecite over each document in a pool of worker processes, given text cleaned
    with `all_whitespace` and its hyperscan tokenizer, as the accuracy run does;
  * aligns the two document by document (align.py) and writes one line per document to
    OUT/shards/<genre>-<hh>.jsonl: how many citations of each kind each tool found, how
    many the two agree on to the identity (make_items.py's test), and what failed.

A shard already written is skipped, so the run can be stopped and started again.
`summarize` adds the lines up: documents, bytes, failures, both tools' throughput, and
agreement by genre and kind, as OUT/summary.json.

Run it with the Python that has eyecite 2.7.8 and hyperscan installed, and `-I`.
"""

import argparse
import json
import os
import subprocess
import sys
import time
from collections import Counter, defaultdict
from concurrent.futures import ProcessPoolExecutor
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))

SHARD_TIMEOUT = 1800
FILE_TIMEOUT = 120
SCORED = {"full", "short", "id", "supra", "statute", "journal", "url"}

_tokenizer = None


def _eyecite_init(cache):
    global _tokenizer
    from eyecite.tokenizers import HyperscanTokenizer

    _tokenizer = HyperscanTokenizer(cache_dir=cache)


def _eyecite_one(path):
    """eyecite's citations in one document, as run_eyecite.py records them, and its time."""
    from eyecite import clean_text, get_citations, resolve_citations

    import run_eyecite

    text = Path(path).read_text(encoding="utf-8")
    t0 = time.perf_counter()
    try:
        cleaned = clean_text(text, ["all_whitespace"])
        back = run_eyecite.whitespace_map(text)
        cites = get_citations(cleaned, tokenizer=_tokenizer)
        t1 = time.perf_counter()
        resource_of = {}
        try:
            for n, (_, members) in enumerate(resolve_citations(cites).items()):
                for m in members:
                    resource_of[id(m)] = n
            error = None
        except Exception as e:  # noqa: BLE001 - eyecite 2.7.8 raises on some real opinions
            error = f"resolve: {type(e).__name__}: {e}"[:300]
        return path, [run_eyecite.as_dict(c, resource_of, back) for c in cites], t1 - t0, error
    except Exception as e:  # noqa: BLE001
        return path, [], time.perf_counter() - t0, f"extract: {type(e).__name__}: {e}"[:300]


def run_recite(binary, target, timeout):
    """recite's JSON over `target` (a file or a directory), its wall time, and a failure."""
    cmd = [binary, "--citations", "-f", "json", "--no-config", "--offline", "-j", "1", str(target)]
    t0 = time.perf_counter()
    try:
        p = subprocess.run(cmd, capture_output=True, timeout=timeout)
    except subprocess.TimeoutExpired:
        return None, time.perf_counter() - t0, f"timed out after {timeout} s"
    wall = time.perf_counter() - t0
    if p.returncode not in (0, 1):
        return None, wall, f"exit {p.returncode}: {p.stderr.decode('utf-8', 'replace')[-300:]}"
    try:
        return json.loads(p.stdout), wall, None
    except json.JSONDecodeError as e:
        return None, wall, f"unreadable output: {e}"


def shard(binary, corpus, out, genre, hh, pool, manifest):
    import align
    import make_items

    dest = out / "shards" / f"{genre}-{hh}.jsonl"
    if dest.exists():
        return
    d = corpus / "docs" / genre / hh
    files = sorted(d.glob("*.txt"))
    if not files:
        return
    by_id = {}
    data, wall, failure = run_recite(binary, d, SHARD_TIMEOUT)
    failures = {}
    if data is not None:
        for f in data.get("files", []):
            by_id[Path(f["path"]).stem] = f.get("citations", [])
    else:
        # Find the document: one run a file.
        wall = 0.0
        for f in files:
            one, w, fail = run_recite(binary, f, FILE_TIMEOUT)
            wall += w
            if one is None:
                failures[f.stem] = fail
            else:
                for g in one.get("files", []):
                    by_id[Path(g["path"]).stem] = g.get("citations", [])
    ey = {}
    for path, cites, secs, err in pool.map(_eyecite_one, [str(f) for f in files], chunksize=8):
        ey[Path(path).stem] = (cites, secs, err)
    lines = []
    for f in files:
        doc_id = f.stem
        text = f.read_text(encoding="utf-8")
        r_cites = by_id.get(doc_id, [])
        r = align.recite_units(r_cites, text)
        e_cites, e_secs, e_err = ey.get(doc_id, ([], 0.0, "missing"))
        e = align.eyecite_units(e_cites, text)
        # Agreement is on the reporter each tool resolved, not the spelling in the text:
        # recite reports `Sup.Ct.` and eyecite the edition it matched, `S. Ct.`.
        for u in r:
            u["reporter"] = r_cites[u["i"]].get("reporter_canonical") or u["reporter"]
        for u in e:
            u["reporter"] = e_cites[u["i"]].get("corrected_reporter") or u["reporter"]
        counts = {"recite": Counter(), "eyecite": Counter(), "agree": Counter(), "differ": Counter()}
        for a, b in align.align(r, e):
            if a and a["kind"] in SCORED:
                counts["recite"][a["kind"]] += 1
            if b and b["kind"] in SCORED:
                counts["eyecite"][b["kind"]] += 1
            if a and b and a["kind"] in SCORED and b["kind"] in SCORED:
                counts["agree" if make_items.same_identity(a, b) else "differ"][a["kind"]] += 1
        m = manifest.get(doc_id, {})
        lines.append({"id": doc_id, "genre": genre, "split": m.get("split"), "bytes": m.get("bytes"),
                      "court": m.get("court"), "date": m.get("date"),
                      "recite_failure": failures.get(doc_id), "eyecite_error": e_err,
                      "eyecite_s": round(e_secs, 4),
                      **{k: dict(v) for k, v in counts.items()}})
    tmp = dest.with_suffix(".tmp")
    with tmp.open("w") as fh:
        fh.write(json.dumps({"shard": f"{genre}/{hh}", "files": len(files),
                             "bytes": sum(f.stat().st_size for f in files),
                             "recite_wall_s": round(wall, 3), "recite_failure": failure}) + "\n")
        for line in lines:
            fh.write(json.dumps(line) + "\n")
    tmp.rename(dest)
    print(f"  {genre}/{hh}: {len(files)} documents, recite {wall:.1f} s"
          + (f", {len(failures)} failed" if failures else ""), file=sys.stderr, flush=True)


def summarize(out):
    totals = defaultdict(Counter)
    failures = []
    shards = 0
    recite_s = 0.0
    bytes_ = 0
    eyecite_s = 0.0
    for p in sorted((out / "shards").glob("*.jsonl")):
        with p.open() as fh:
            head = json.loads(fh.readline())
            shards += 1
            recite_s += head["recite_wall_s"]
            bytes_ += head["bytes"]
            for line in fh:
                d = json.loads(line)
                g = d["genre"]
                totals[g]["documents"] += 1
                totals[g]["bytes"] += d["bytes"] or 0
                eyecite_s += d["eyecite_s"]
                if d["recite_failure"]:
                    failures.append({"id": d["id"], "tool": "recite", "what": d["recite_failure"]})
                if d["eyecite_error"]:
                    failures.append({"id": d["id"], "tool": "eyecite", "what": d["eyecite_error"]})
                for side in ("recite", "eyecite", "agree", "differ"):
                    for kind, n in d[side].items():
                        totals[g][f"{side}:{kind}"] += n
    run = json.loads((out / "run.json").read_text()) if (out / "run.json").exists() else {}
    summary = {
        **run,
        "shards": shards, "bytes": bytes_, "documents": sum(t["documents"] for t in totals.values()),
        "recite_s_one_thread": round(recite_s, 1), "recite_mb_s": round(bytes_ / 1e6 / recite_s, 2) if recite_s else None,
        "eyecite_s_one_core": round(eyecite_s, 1), "eyecite_mb_s": round(bytes_ / 1e6 / eyecite_s, 3) if eyecite_s else None,
        "recite_failures": sum(1 for f in failures if f["tool"] == "recite"),
        "eyecite_errors": sum(1 for f in failures if f["tool"] == "eyecite"),
        "by_genre": {g: dict(t) for g, t in sorted(totals.items())},
        "failures": failures[:500],
    }
    (out / "summary.json").write_text(json.dumps(summary, indent=1))
    print(json.dumps({k: v for k, v in summary.items() if k not in ("by_genre", "failures")}, indent=1))


def main():
    ap = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    ap.add_argument("corpus", type=Path)
    ap.add_argument("out", type=Path)
    ap.add_argument("--recite", help="the recite binary to run")
    ap.add_argument("--workers", type=int, default=max(1, (os.cpu_count() or 2) - 2))
    ap.add_argument("--genre", action="append", help="only these genres (repeatable)")
    ap.add_argument("--summarize", action="store_true", help="add up what has been written")
    ap.add_argument("--machine", help="what it ran on, for the summary (default: the platform's own name)")
    a = ap.parse_args()
    if a.summarize:
        summarize(a.out)
        return 0
    if not a.recite:
        ap.error("--recite BIN is needed to run")
    import gzip

    manifest = {}
    mpath = a.corpus / "manifest.jsonl.gz"
    if not mpath.exists():
        ap.error(f"{mpath} is missing: run build_corpus_v3.py's finalize, or its rebuild, first")
    (a.out / "shards").mkdir(parents=True, exist_ok=True)
    # What ran, and where, so that the summary says it and the poster can quote it.
    import importlib.metadata
    import platform

    version = subprocess.run([a.recite, "--version"], capture_output=True, text=True).stdout.strip()
    (a.out / "run.json").write_text(json.dumps({
        "recite": f"{version or 'recite'} ({Path(a.recite).name}), `--citations -f json`, one thread",
        "eyecite": f"eyecite {importlib.metadata.version('eyecite')}, hyperscan tokenizer, "
                   "text cleaned with all_whitespace",
        "machine": a.machine or f"{platform.system()} {platform.machine()}, {os.cpu_count()} cores; "
                                f"eyecite in {a.workers} worker processes, its time summed per core",
    }, indent=1) + "\n")
    with gzip.open(mpath, "rt", encoding="utf-8") as f:
        for line in f:
            r = json.loads(line)
            manifest[r["id"]] = r
    (a.out / "shards").mkdir(parents=True, exist_ok=True)
    genres = a.genre or sorted(p.name for p in (a.corpus / "docs").iterdir() if p.is_dir())
    cache = str(a.out / ".hyperscan")
    with ProcessPoolExecutor(max_workers=a.workers, initializer=_eyecite_init, initargs=(cache,)) as pool:
        for genre in genres:
            for d in sorted((a.corpus / "docs" / genre).iterdir()):
                if d.is_dir():
                    shard(a.recite, a.corpus, a.out, genre, d.name, pool, manifest)
    summarize(a.out)
    return 0


if __name__ == "__main__":
    sys.exit(main())
