#!/usr/bin/env python3
"""Build the throughput corpus: tens of gigabytes of court opinions, as plain text.

The accuracy corpus (`build_corpus.py`) is small enough to adjudicate by hand. This one
is for speed and memory, at the scale a citator or a firm's document store runs at: it
streams CourtListener's bulk opinion dump, takes each opinion's text the way eyecite's own
benchmark does (`xml_harvard`, then the HTML columns, then `plain_text`), reduces the
markup to plain text, and writes gzip-compressed shards of about a gigabyte each until
the target size is reached. A shard is expanded to one file per opinion only while it is
being timed, so 20 GB of text needs about 7 GB of disk.

    curl -s https://com-courtlistener-storage.s3-us-west-2.amazonaws.com/bulk-data/opinions-2026-09-30.csv.bz2 \\
      | lbzip2 -dc | build_bulk.py OUT_DIR --target-gb 20

The dump is PostgreSQL's CSV with backslash escapes, and its rows are in the order the
database stores them, which mixes every court and every century.
"""

import argparse
import csv
import gzip
import html
import io
import json
import multiprocessing as mp
import re
import sys
from pathlib import Path

FIELDS = ("xml_harvard", "html_lawbox", "html_columbia", "html_anon_2020", "html")
BLOCK = re.compile(
    r"<(?:/?(?:p|div|li|ul|ol|h[1-6]|blockquote|tr|table|center|pre|footnote|opinion|author"
    r"|parties|docketnumber|court|decisiondate|attorneys|headnotes|summary|syllabus"
    r"|disposition|otherdate|judges|casebody|section|article|dd|dt)\b[^>]*|br\s*/?|hr\s*/?)>",
    re.I,
)
TAG = re.compile(r"<[^>]*>")
SPACES = re.compile(r"[ \t\r\f\v ]+")


def to_text(row):
    for f in FIELDS:
        markup = row.get(f) or ""
        if markup.strip():
            text = BLOCK.sub("\n\n", re.sub(r"^<\?xml.*?\?>", "", markup, count=1))
            text = html.unescape(TAG.sub("", text))
            paras = (SPACES.sub(" ", p).strip() for p in re.split(r"\n\s*\n", text))
            return "\n\n".join(p for p in paras if p) + "\n"
    return (row.get("plain_text") or "").replace("\r\n", "\n")


def convert(batch):
    out = []
    for row in batch:
        t = to_text(row)
        if len(t) >= 200:
            out.append((row["id"], t))
    return out


def rows(stream):
    reader = csv.DictReader(stream, escapechar="\\", doublequote=False)
    keep = ("id", "plain_text") + FIELDS
    for r in reader:
        yield {k: r.get(k, "") for k in keep}


def batches(it, n):
    b = []
    for x in it:
        b.append(x)
        if len(b) == n:
            yield b
            b = []
    if b:
        yield b


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("out", type=Path)
    ap.add_argument("--target-gb", type=float, default=20.0)
    ap.add_argument("--shard-gb", type=float, default=1.0)
    ap.add_argument("--workers", type=int, default=3)
    a = ap.parse_args()
    a.out.mkdir(parents=True, exist_ok=True)
    csv.field_size_limit(sys.maxsize)
    stdin = io.TextIOWrapper(sys.stdin.buffer, encoding="utf-8", errors="replace", newline="")

    target, shard_size = a.target_gb * 1e9, a.shard_gb * 1e9
    total = shard_bytes = docs = 0
    shard_no = 0
    manifest = open(a.out / "shards.jsonl", "a")

    def open_shard(n):
        return gzip.open(a.out / f"shard-{n:03d}.jsonl.gz", "wt", encoding="utf-8", compresslevel=1)

    shard = open_shard(shard_no)
    shard_docs = 0
    with mp.Pool(a.workers) as pool:
        for converted in pool.imap(convert, batches(rows(stdin), 200), chunksize=1):
            for doc_id, text in converted:
                n = len(text.encode("utf-8"))
                shard.write(json.dumps({"id": doc_id, "text": text}, ensure_ascii=False) + "\n")
                shard_bytes += n
                total += n
                docs += 1
                shard_docs += 1
                if shard_bytes >= shard_size:
                    shard.close()
                    manifest.write(json.dumps({"shard": shard_no, "docs": shard_docs, "bytes": shard_bytes}) + "\n")
                    manifest.flush()
                    print(f"shard {shard_no}: {shard_docs} docs, {shard_bytes / 1e9:.2f} GB "
                          f"(total {total / 1e9:.2f} GB)", file=sys.stderr, flush=True)
                    shard_no += 1
                    shard_bytes = shard_docs = 0
                    if total >= target:
                        pool.terminate()
                        break
                    shard = open_shard(shard_no)
            if total >= target:
                break
    if shard_docs and not shard.closed:
        shard.close()
        manifest.write(json.dumps({"shard": shard_no, "docs": shard_docs, "bytes": shard_bytes}) + "\n")
    manifest.close()
    print(f"done: {docs} documents, {total / 1e9:.2f} GB", file=sys.stderr)
    # Stop reading the pipe; curl and lbzip2 upstream end on SIGPIPE.
    sys.stdout.flush()
    import os
    os._exit(0)


if __name__ == "__main__":
    main()
