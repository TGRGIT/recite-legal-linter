"""The gold standard's JSON-lines files, read whether they are kept plain or packed.

A file `X.jsonl` is written plain by the scripts that make it, and kept in git packed by
`pack.py`: as `X.jsonl.gz`, or, where that would be larger than a file in the repository
should be, as numbered shards `X.1.jsonl.gz`, `X.2.jsonl.gz`, …. Every script that reads
the gold standard goes through `lines` and `jsonl_files`, so it reads the same records
from a fresh checkout as from the working files.
"""

import gzip
import json
from pathlib import Path

SUFFIX = ".jsonl"


def _base(name):
    """`X` for `X.jsonl`, `X.jsonl.gz` and `X.N.jsonl.gz`; None for anything else."""
    if name.endswith(SUFFIX):
        return name[: -len(SUFFIX)]
    if name.endswith(SUFFIX + ".gz"):
        stem = name[: -len(SUFFIX + ".gz")]
        head, _, tail = stem.rpartition(".")
        return head if head and tail.isdigit() else stem
    return None


def parts(path):
    """The files that hold `path` (an `X.jsonl`): itself, its gzip, or its gzip shards."""
    path = Path(path)
    if path.exists():
        return [path]
    base = _base(path.name)
    packed = path.with_name(base + SUFFIX + ".gz")
    if packed.exists():
        return [packed]
    shards = [p for p in path.parent.glob(base + ".*" + SUFFIX + ".gz") if _base(p.name) == base]
    return sorted(shards, key=lambda p: int(p.name[len(base) + 1:].split(".")[0]))


def exists(path):
    return bool(parts(path))


def lines(path):
    """The lines of `path`, in order, from whichever form it is kept in."""
    for p in parts(path):
        with (gzip.open(p, "rt", encoding="utf-8") if p.suffix == ".gz"
              else open(p, encoding="utf-8")) as f:
            yield from f


def records(path):
    """The JSON objects of `path`, one a non-blank line."""
    for line in lines(path):
        if line.strip():
            yield json.loads(line)


def jsonl_files(directory):
    """Every `X.jsonl` in `directory`, as the path it would have plain, in name order."""
    directory = Path(directory)
    bases = {_base(p.name) for p in directory.glob("*" + SUFFIX + "*")} - {None}
    return [directory / (b + SUFFIX) for b in sorted(bases)]
