#!/usr/bin/env python3
"""Time recite and eyecite over the bulk corpus that `build_bulk.py` writes.

Each tool is timed end to end on the same opinions, at several degrees of parallelism,
and every run appends one JSON line to the results file: the configuration, the bytes and
documents it read, wall-clock, user and system CPU, the peak resident memory of the
largest process, and how many citations came out.

    throughput.py recite  BULK_DIR RESULTS.jsonl --shards 0-1 --jobs 1,2,4 --modes citations,lint
    throughput.py eyecite BULK_DIR RESULTS.jsonl --shards 0-1 --workers 4 --tokenizer hyperscan

recite reads files, so each shard is expanded to one file per opinion (a thousand to a
directory), read once so that the timings start from a warm page cache, timed, and
deleted before the next: twenty gigabytes of text never need more than one on disk.
eyecite is a library, so it is handed the text straight from the shard and spends nothing
on files at all; that favours it, slightly.

eyecite runs in a `multiprocessing` pool of `--workers` processes — the way to use more
than one core from Python — with `get_citations` and `resolve_citations` per opinion,
which is what `recite --citations` does. A worker's start-up (importing eyecite and
building its tokenizer) is timed with the run, once per worker, as it would be in use.
"""

import argparse
import gzip
import json
import os
import shutil
import subprocess
import sys
import tempfile
import time
from pathlib import Path


def boot_id():
    """Which boot of which machine a row was measured on, so that rows from two hosts are
    never taken for one series."""
    try:
        with open("/proc/sys/kernel/random/boot_id") as f:
            return f.read().strip()
    except OSError:
        return ""


def shard_list(spec):
    out = []
    for part in spec.split(","):
        if "-" in part:
            a, b = part.split("-")
            out.extend(range(int(a), int(b) + 1))
        else:
            out.append(int(part))
    return out


def shard_docs(bulk, n):
    with gzip.open(bulk / f"shard-{n:03d}.jsonl.gz", "rt", encoding="utf-8") as f:
        for line in f:
            yield json.loads(line)


def expand(bulk, n, dest):
    """Write shard `n` to `dest` as one file per opinion; return (documents, bytes)."""
    if dest.exists():
        shutil.rmtree(dest)
    docs = size = 0
    for i, d in enumerate(shard_docs(bulk, n)):
        sub = dest / f"{i // 1000:04d}"
        if i % 1000 == 0:
            sub.mkdir(parents=True)
        data = d["text"].encode("utf-8")
        (sub / f"{d['id']}.txt").write_bytes(data)
        docs += 1
        size += len(data)
    return docs, size


def warm(dest):
    for root, _, files in os.walk(dest):
        for f in files:
            with open(os.path.join(root, f), "rb") as fh:
                while fh.read(1 << 20):
                    pass


def vm_hwm(pid):
    """The peak resident memory of `pid`'s own address space, in KiB."""
    try:
        with open(f"/proc/{pid}/status") as f:
            for line in f:
                if line.startswith("VmHWM:"):
                    return int(line.split()[1])
    except OSError:
        pass
    return 0


def timed(cmd, stdout):
    """Run `cmd`, returning (wall seconds, user, system, peak RSS in KiB, exit code).

    The peak is read from the child's own `VmHWM` while it runs. `ru_maxrss` from
    `wait4` will not do: at `exec` Linux folds the spawning process's high-water mark
    into the child's, so a child of a large Python process reports the parent's peak."""
    t = time.perf_counter()
    p = subprocess.Popen(cmd, stdout=stdout, stderr=subprocess.DEVNULL)
    peak = 0
    while True:
        pid, status, ru = os.wait4(p.pid, os.WNOHANG)
        if pid:
            break
        peak = max(peak, vm_hwm(p.pid))
        time.sleep(0.05)
    wall = time.perf_counter() - t
    return wall, ru.ru_utime, ru.ru_stime, peak, os.waitstatus_to_exitcode(status)


def run_recite(a):
    results = open(a.results, "a")
    work = a.work
    for n in shard_list(a.shards):
        dest = work / f"shard-{n:03d}"
        t = time.perf_counter()
        docs, size = expand(a.bulk, n, dest)
        warm(dest)
        print(f"shard {n}: {docs} docs, {size / 1e9:.2f} GB expanded in "
              f"{time.perf_counter() - t:.0f}s", file=sys.stderr, flush=True)
        for mode in a.modes.split(","):
            for jobs in (int(j) for j in a.jobs.split(",")):
                cmd = [a.binary, "--no-config", "--offline", "-f", "json", "-j", str(jobs)]
                if mode == "citations":
                    cmd.append("--citations")
                cmd.append(str(dest))
                wall, user, sys_, rss, code = timed(cmd, subprocess.DEVNULL)
                row = {
                    "tool": "recite", "mode": mode, "jobs": jobs, "shard": n, "docs": docs,
                    "bytes": size, "wall_s": wall, "user_s": user, "sys_s": sys_,
                    "max_rss_kb": rss, "rss_method": "vmhwm", "exit": code, "label": a.label,
                    "boot": boot_id(),
                }
                results.write(json.dumps(row) + "\n")
                results.flush()
                # 0 is clean and 1 is findings; anything else is a run that did not finish,
                # and its time is not a throughput.
                crashed = "" if code in (0, 1) else f"  EXIT {code}: NOT A VALID RUN"
                print(f"  {mode:9} -j{jobs}: {wall:7.1f}s  {size / wall / 1e6:6.1f} MB/s  "
                      f"rss {rss / 1024:.0f} MiB{crashed}", file=sys.stderr, flush=True)
        if a.count:
            # One untimed pass in the human format, one line per citation, to count them.
            # Streamed, so that this process stays small: see `timed`.
            p = subprocess.Popen([a.binary, "--no-config", "--offline", "--citations", "-j", "2",
                                  str(dest)], stdout=subprocess.PIPE, stderr=subprocess.DEVNULL,
                                 text=True)
            kinds = {}
            for line in p.stdout:
                parts = line.split(" ", 2)
                if len(parts) >= 2 and "/" in parts[1]:
                    k = parts[1].split("/")[0]
                    kinds[k] = kinds.get(k, 0) + 1
            p.wait()
            results.write(json.dumps({"tool": "recite", "mode": "count", "shard": n,
                                      "docs": docs, "bytes": size, "kinds": kinds,
                                      "label": a.label}) + "\n")
            results.flush()
        if not a.keep:
            shutil.rmtree(dest)


# ---------------------------------------------------------------------------
# eyecite
# ---------------------------------------------------------------------------

_TOKENIZER = None


def _init(tokenizer, cache):
    global _TOKENIZER
    import logging

    logging.disable(logging.WARNING)
    from eyecite import get_citations
    from eyecite.tokenizers import default_tokenizer

    if tokenizer == "hyperscan":
        from eyecite.tokenizers import HyperscanTokenizer

        _TOKENIZER = HyperscanTokenizer(cache_dir=cache)
    else:
        _TOKENIZER = default_tokenizer
    get_citations("Roe v. Wade, 410 U.S. 113 (1973).", tokenizer=_TOKENIZER)


def _work(item):
    """Extract and resolve one opinion. eyecite 2.7.8 can raise on real opinions — when an
    `Id.` follows a citation it read with no page, a forthcoming article such as `33
    Cardozo L.Rev. _(forthcoming 2011)`, `resolve_citations` calls `.isdigit()` on that
    missing page — and a run that stopped there would time nothing, so an opinion it
    raises on is counted and named, and what it extracted before raising is kept."""
    from eyecite import get_citations, resolve_citations

    doc_id, text = item
    error = None
    cites = []
    t0 = time.perf_counter()
    try:
        cites = get_citations(text, tokenizer=_TOKENIZER)
    except Exception as e:  # noqa: BLE001
        error = f"{doc_id}: get_citations: {type(e).__name__}: {e}"
    t1 = time.perf_counter()
    if error is None:
        try:
            resolve_citations(cites)
        except Exception as e:  # noqa: BLE001
            error = f"{doc_id}: resolve_citations: {type(e).__name__}: {e}"
    t2 = time.perf_counter()
    kinds = {}
    for c in cites:
        k = type(c).__name__
        kinds[k] = kinds.get(k, 0) + 1
    return t1 - t0, t2 - t1, kinds, error


def reset_peak():
    """Start this process's `VmHWM` again from its current size (Linux 4.0 and later)."""
    try:
        with open("/proc/self/clear_refs", "w") as f:
            f.write("5")
    except OSError:
        pass


def run_eyecite(a):
    import multiprocessing as mp

    results = open(a.results, "a")
    cache = str(a.results.parent / ".hyperscan")
    for n in shard_list(a.shards):
        docs = size = 0
        extract = resolve = 0.0
        kinds = {}
        errors = []

        def texts():
            nonlocal docs, size
            for i, d in enumerate(shard_docs(a.bulk, n)):
                if i < a.skip:
                    continue
                if a.limit and i >= a.skip + a.limit:
                    break
                docs += 1
                size += len(d["text"].encode("utf-8"))
                yield d["id"], d["text"]

        # Peak memory per shard, from each process's own `VmHWM`. `getrusage` will not
        # do: `RUSAGE_CHILDREN` is the largest child of the whole run so far, not of this
        # shard, and `RUSAGE_SELF` never comes down. A pool's workers are new for each
        # shard and are read while they live; the process that runs the work itself, with
        # one worker, starts its peak again.
        reset_peak()
        peaks = {}

        def sample(pool):
            for p in pool._pool if pool else ():
                peaks[p.pid] = max(peaks.get(p.pid, 0), vm_hwm(p.pid))

        t = time.perf_counter()
        if a.workers == 1:
            _init(a.tokenizer, cache)
            outs = map(_work, texts())
            pool = None
        else:
            pool = mp.Pool(a.workers, initializer=_init, initargs=(a.tokenizer, cache))
            outs = pool.imap_unordered(_work, texts(), chunksize=8)
        last = sampled = time.perf_counter()
        for e, r, k, err in outs:
            extract += e
            resolve += r
            if err:
                errors.append(err)
            for key, v in k.items():
                kinds[key] = kinds.get(key, 0) + v
            now = time.perf_counter()
            if now - sampled > 1:
                sampled = now
                sample(pool)
            if now - last > 300:
                last = now
                print(f"  ... {docs} docs read, {size / 1e6:.0f} MB, {last - t:.0f}s",
                      file=sys.stderr, flush=True)
        sample(pool)
        if pool:
            pool.close()
            pool.join()
        wall = time.perf_counter() - t
        parent = vm_hwm(os.getpid())
        if a.workers == 1:
            peaks = {os.getpid(): parent}
        row = {
            "tool": "eyecite", "tokenizer": a.tokenizer, "workers": a.workers, "shard": n,
            "docs": docs, "bytes": size, "wall_s": wall, "extract_s": extract,
            "resolve_s": resolve, "rss_method": "vmhwm",
            # The largest process, as recite's one process is measured; and every
            # worker's peak together, which is what the run needed of the machine.
            "max_rss_kb": max(peaks.values(), default=0),
            "total_rss_kb": sum(peaks.values()), "parent_rss_kb": parent,
            "kinds": kinds, "label": a.label, "skip": a.skip, "limit": a.limit, "boot": boot_id(),
            "errors": len(errors), "error_samples": errors[:5],
        }
        results.write(json.dumps(row) + "\n")
        results.flush()
        print(f"eyecite {a.tokenizer} x{a.workers} shard {n}: {docs} docs "
              f"{size / 1e9:.2f} GB {wall:.0f}s {size / wall / 1e6:.2f} MB/s", file=sys.stderr,
              flush=True)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("tool", choices=["recite", "eyecite"])
    ap.add_argument("bulk", type=Path)
    ap.add_argument("results", type=Path)
    ap.add_argument("--shards", default="0")
    ap.add_argument("--label", default="")
    ap.add_argument("--binary", default="recite")
    ap.add_argument("--jobs", default="1,2,4")
    ap.add_argument("--modes", default="citations,lint")
    ap.add_argument("--work", type=Path, default=Path(tempfile.gettempdir()) / "recite-bulkx")
    ap.add_argument("--keep", action="store_true")
    ap.add_argument("--count", action="store_true")
    ap.add_argument("--workers", type=int, default=4)
    ap.add_argument("--tokenizer", default="default", choices=["default", "hyperscan"])
    ap.add_argument("--limit", type=int, default=0, help="documents per shard (eyecite)")
    ap.add_argument("--skip", type=int, default=0,
                    help="documents to pass over at the start of each shard (eyecite), so that "
                         "one shard can be timed in two parts")
    a = ap.parse_args()
    run_recite(a) if a.tool == "recite" else run_eyecite(a)


if __name__ == "__main__":
    main()
