#!/usr/bin/env python3
"""Cut the adjudication items into blind batches, one per annotator.

Every pool is shuffled together under a fixed seed, so that no annotator reads a run of
agreements (where the answer is nearly always yes) or a run of disputes (where it often
is not), and a batch carries only what the annotator needs: the item's id, its genre and
its excerpt. Which pool an item came from, which split its document is in and which tool
found what are left out.

A random sample of the marked items is copied once more, keyed `ITEM~2`, into batches of
their own, for a second annotator who never sees the first one's answers; `score.py`
measures agreement on those pairs.

Usage:  make_batches.py ITEMS_DIR OUT_DIR [--chars N] [--double N] [--seed N]
                       [--only ITEM_IDS_FILE] [--exclude ANNOTATED.jsonl ...]

With `--only`, just those items are batched (the new disputes a changed tool produces).
With `--exclude`, items already annotated in those files are left out (the pilot). Either
way new batches are numbered after any already in OUT_DIR.

An annotator re-reads everything it has read so far on every step, so the cost of a batch
grows with the square of its size. About 75,000 characters — two to three hundred items —
is where the cost per item stops falling, and it is a sitting a reader stays careful for.
"""

import argparse
import json
import random
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))

import goldfiles  # noqa: E402

SEED = 20261027


def write(out: Path, prefix: str, start: int, items: list, budget: int) -> int:
    n, batch, size = start, [], 0
    for it in items:
        if batch and size + len(it["context"]) > budget:
            n = flush(out, prefix, n, batch)
            batch, size = [], 0
        batch.append(it)
        size += len(it["context"])
    if batch:
        n = flush(out, prefix, n, batch)
    return n


def flush(out: Path, prefix: str, n: int, batch: list) -> int:
    with open(out / f"{prefix}{n:02d}.jsonl", "w") as f:
        for it in batch:
            f.write(json.dumps({"item": it["item"], "genre": it["genre"],
                                "context": it["context"]}, ensure_ascii=False) + "\n")
    print(f"{prefix}{n:02d}: {len(batch)} items, {sum(len(i['context']) for i in batch)} chars")
    return n + 1


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("items", type=Path)
    ap.add_argument("out", type=Path)
    ap.add_argument("--chars", type=int, default=75_000)
    ap.add_argument("--double", type=int, default=220)
    ap.add_argument("--only", type=Path)
    ap.add_argument("--exclude", type=Path, nargs="*", default=[])
    # v3 reads every item twice: a second pass under another seed groups and orders the
    # items differently, so neither reader's batch is the other's.
    ap.add_argument("--seed", type=int, default=SEED)
    a = ap.parse_args()
    a.out.mkdir(parents=True, exist_ok=True)
    rng = random.Random(a.seed)

    items = []
    for f in goldfiles.jsonl_files(a.items):
        items += list(goldfiles.records(f))
    if a.only:
        wanted = set(a.only.read_text().split())
        items = [i for i in items if i["item"] in wanted]
        double = []
    else:
        marked = [i for i in items if "⟦" in i["context"]]
        double = [{**i, "item": i["item"] + "~2"} for i in rng.sample(marked, min(a.double, len(marked)))]
    done = {json.loads(line)["item"] for f in a.exclude for line in open(f) if line.strip()}
    items = [i for i in items if i["item"] not in done]
    rng.shuffle(items)

    def after(prefix):
        nums = [int(f.stem[1:]) for f in a.out.glob(f"{prefix}*.jsonl")]
        return max(nums) + 1 if nums else 0

    start = after("b")
    n = write(a.out, "b", start, items, a.chars)
    if double:
        write(a.out, "s", after("s"), double, a.chars)
    print(f"{len(items)} items in batches b{start:02d}-b{n - 1:02d}; {len(double)} copied for a second reading")


if __name__ == "__main__":
    main()
