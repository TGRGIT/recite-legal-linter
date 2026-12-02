#!/usr/bin/env python3
"""Pack the gold standard's JSON-lines files for the repository, or unpack them.

    pack.py DIR [--limit BYTES]
    pack.py DIR --unpack

Every `X.jsonl` under DIR becomes `X.jsonl.gz`, or numbered shards `X.1.jsonl.gz`, … when
one file would be over --limit (default 1.5 MB; the release's leak gate refuses a file
over two). The gzip is written without a name or a time in its header, so packing the
same lines twice gives the same bytes and git sees no change. `--unpack` reverses it.
goldfiles.py reads either form, so no script needs the files unpacked.
"""

import argparse
import gzip
from pathlib import Path

import importlib.util

_spec = importlib.util.spec_from_file_location("goldfiles", Path(__file__).with_name("goldfiles.py"))
goldfiles = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(goldfiles)


def compress(data):
    return gzip.compress(data, compresslevel=9, mtime=0)


def pack(path, limit):
    """Write `path`'s lines as one gzip, or as as few shards as keep each under `limit`."""
    data = path.read_bytes()
    whole = compress(data)
    base = path.name[: -len(goldfiles.SUFFIX)]
    # Whatever packed form an earlier pack left is replaced, not added to.
    path.with_name(base + goldfiles.SUFFIX + ".gz").unlink(missing_ok=True)
    for old in path.parent.glob(base + ".*" + goldfiles.SUFFIX + ".gz"):
        if goldfiles._base(old.name) == base:
            old.unlink()
    if len(whole) <= limit:
        path.with_name(base + goldfiles.SUFFIX + ".gz").write_bytes(whole)
        path.unlink()
        return 1
    lines = data.splitlines(keepends=True)
    n = -(-len(whole) // limit)
    while True:
        size = -(-len(lines) // n)
        chunks = [compress(b"".join(lines[i:i + size])) for i in range(0, len(lines), size)]
        if all(len(c) <= limit for c in chunks):
            break
        if size == 1:
            # One line a shard and still too large: no split can help.
            worst = max(range(len(chunks)), key=lambda i: len(chunks[i]))
            raise SystemExit(f"pack: {path}: line {worst + 1} alone compresses to "
                             f"{len(chunks[worst])} bytes, over the {limit}-byte limit")
        n += 1
    for k, c in enumerate(chunks, 1):
        path.with_name(f"{base}.{k}{goldfiles.SUFFIX}.gz").write_bytes(c)
    path.unlink()
    return len(chunks)


def unpack(path):
    """Write the plain `X.jsonl` from its packed form and remove the packed files."""
    held = goldfiles.parts(path)
    if held == [path] or not held:
        return 0
    path.write_bytes(b"".join(gzip.decompress(p.read_bytes()) for p in held))
    for p in held:
        p.unlink()
    return len(held)


def main():
    ap = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    ap.add_argument("dir", type=Path)
    ap.add_argument("--limit", type=int, default=1_500_000)
    ap.add_argument("--unpack", action="store_true")
    a = ap.parse_args()
    dirs = [a.dir] + sorted(p for p in a.dir.rglob("*") if p.is_dir())
    for d in dirs:
        for path in goldfiles.jsonl_files(d):
            if a.unpack:
                n = unpack(path)
                if n:
                    print(f"{path}: from {n} packed file(s)")
            elif path.exists():
                n = pack(path, a.limit)
                print(f"{path}: {n} gzip file(s)")


if __name__ == "__main__":
    main()
