#!/usr/bin/env python3
"""v3's gold standard from its readings: two blind passes over every item, and a third
over the items the two disagree on.

    merge_passes.py GOLD_DIR

GOLD_DIR is gold-v3/. Its `passes/a/`, `passes/b/` and `passes/c/` hold the readers'
answers, one JSON line an item, in the form GUIDELINES.md asks for. An item's answer is

  * the one A and B gave, where they agree;
  * otherwise the one the third reader, C, shares with A or with B;
  * otherwise C's own, and the item is counted as three-way.

Two answers agree when they list the same citations with the same category, core text
and identifying parts (volume, reporter, page; title, code, section): the parts the
scores turn on. A difference in a case name's spelling or a year alone is not a
disagreement about which citations are there; the fields score reads them from the
answer that stands.

Writes `results/merge.json` (how many items were settled each way), `out/b00.jsonl` (the gold, one line an item, which score.py reads first) and
`out/s00.jsonl` (A's and B's own readings of every item, as `ITEM~1` and `ITEM~2`,
which score.py measures the readers' agreement on), and `pending-c.txt`, the items still waiting for a third reading,
for `make_batches.py --only`. The short-form items (`resolve/`) are merged the same way
from `passes/ra`, `rb` and `rc`, into `out/r00.jsonl` and `pending-rc.txt`: two readers
agree when they name the same referent.
"""

import json
import re
import sys
from collections import Counter
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))

import goldfiles  # noqa: E402

PARTS = ("volume", "reporter", "page", "title", "code", "section")


def norm(v):
    return re.sub(r"[\s.]", "", str(v)).lower() if v is not None else ""


def key(answer):
    """What two readings must share to agree, as a sorted tuple."""
    out = []
    for c in answer.get("citations") or []:
        out.append((c.get("category"), " ".join(str(c.get("text", "")).split()),
                    *(norm(c.get(p)) for p in PARTS)))
    return tuple(sorted(out))


def read_pass(d):
    """A pass's answers by item, the first for each item kept."""
    out = {}
    for f in goldfiles.jsonl_files(d):
        for line in goldfiles.lines(f):
            line = line.strip()
            if not line:
                continue
            try:
                a = json.loads(line)
            except json.JSONDecodeError:
                continue
            out.setdefault(a.get("item"), a)
    return out


def merge_resolve(gold):
    """The same for the short-form items: readers agree when they name the same referent."""
    items = [it["item"] for it in goldfiles.records(gold / "resolve" / "items.jsonl")]
    a, b, c = (read_pass(gold / "passes" / p) for p in ("ra", "rb", "rc"))
    ref = lambda r: " ".join(str(r.get("referent") or "").split())  # noqa: E731
    counts = Counter()
    pending = []
    with open(gold / "out" / "r00.jsonl", "w", encoding="utf-8") as g:
        for item in items:
            ra, rb = a.get(item), b.get(item)
            if ra is None or rb is None:
                counts["unread"] += 1
                continue
            if ref(ra) == ref(rb):
                counts["agree"] += 1
                g.write(json.dumps(ra, ensure_ascii=False) + "\n")
                continue
            rc = c.get(item)
            if rc is None:
                counts["pending"] += 1
                pending.append(item)
            elif ref(rc) in (ref(ra), ref(rb)):
                counts["c decides"] += 1
                g.write(json.dumps(rc, ensure_ascii=False) + "\n")
            else:
                counts["three-way"] += 1
                g.write(json.dumps({**rc, "three_way": True}, ensure_ascii=False) + "\n")
    (gold / "pending-rc.txt").write_text("\n".join(pending) + ("\n" if pending else ""))
    print(f"{len(items)} short-form items: " + ", ".join(f"{k} {v}" for k, v in sorted(counts.items())))
    return {"items": len(items), **dict(sorted(counts.items()))}


def main(argv):
    gold = Path(argv[1])
    items = []
    for f in goldfiles.jsonl_files(gold / "items"):
        items += [it["item"] for it in goldfiles.records(f)]
    a, b, c = (read_pass(gold / "passes" / p) for p in "abc")
    counts = Counter()
    out = gold / "out"
    out.mkdir(parents=True, exist_ok=True)
    pending = []
    with open(out / "b00.jsonl", "w", encoding="utf-8") as g, \
            open(out / "s00.jsonl", "w", encoding="utf-8") as s:
        for item in items:
            ra, rb = a.get(item), b.get(item)
            if ra is not None:
                s.write(json.dumps({**ra, "item": item + "~1"}, ensure_ascii=False) + "\n")
            if rb is not None:
                s.write(json.dumps({**rb, "item": item + "~2"}, ensure_ascii=False) + "\n")
            if ra is None or rb is None:
                counts["unread"] += 1
                continue
            if key(ra) == key(rb):
                counts["agree"] += 1
                g.write(json.dumps(ra, ensure_ascii=False) + "\n")
                continue
            rc = c.get(item)
            if rc is None:
                counts["pending"] += 1
                pending.append(item)
                continue
            if key(rc) == key(ra):
                counts["c sides with a"] += 1
                g.write(json.dumps(ra, ensure_ascii=False) + "\n")
            elif key(rc) == key(rb):
                counts["c sides with b"] += 1
                g.write(json.dumps(rb, ensure_ascii=False) + "\n")
            else:
                counts["three-way"] += 1
                g.write(json.dumps({**rc, "three_way": True}, ensure_ascii=False) + "\n")
    (gold / "pending-c.txt").write_text("\n".join(pending) + ("\n" if pending else ""))
    print(f"{len(items)} items: " + ", ".join(f"{k} {v}" for k, v in sorted(counts.items())))
    summary = {"citations": {"items": len(items), **dict(sorted(counts.items()))}}
    if goldfiles.exists(gold / "resolve" / "items.jsonl"):
        summary["short_forms"] = merge_resolve(gold)
    # How each item was settled, for the README and the poster to quote.
    (gold / "results").mkdir(exist_ok=True)
    (gold / "results" / "merge.json").write_text(json.dumps(summary, indent=1) + "\n")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
