#!/usr/bin/env python3
"""The disputes a changed tool produces that no annotation has adjudicated.

The gold standard was annotated from one run of each tool. Change a tool and it finds
citations, or reads them differently, in places nobody was asked about: where the old
run and eyecite agreed, the gold there is the agreement ("auto"), and where neither
found anything there is no gold at all. Scoring the new run against that would charge
it for every correct change. So every region where the new run and eyecite disagree is
checked against the regions already annotated — each marked item's region, and the whole
of each sweep excerpt — and the ones left over are written out to be annotated, blind,
like the rest.

An item's number counts the aligned pairs before it, and so moves when either tool's
output does: the new items are keyed by where they are, `DOC!START`, so that they can
never be confused with the annotated items they sit beside.

Usage:  new_disputes.py GOLD_DIR NEW_ITEMS_DIR OUT.jsonl IDS.txt
"""

import json
import sys
from collections import defaultdict
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))

import goldfiles  # noqa: E402


def main():
    gold, new, out, ids = map(Path, sys.argv[1:5])
    covered = defaultdict(list)
    for f in goldfiles.jsonl_files(gold / "items"):
        for it in goldfiles.records(f):
            if f.stem == "sweep":
                raw = it["context"].replace("⟦", "").replace("⟧", "")
                covered[it["doc"]].append((it["context_offset"], it["context_offset"] + len(raw)))
            else:
                covered[it["doc"]].append((it["start"], it["end"]))
    fresh = []
    for line in open(new / "dispute.jsonl"):
        it = json.loads(line)
        if any(s < it["end"] and e > it["start"] for s, e in covered[it["doc"]]):
            continue
        fresh.append({**it, "item": f"{it['doc']}!{it['start']}"})
    with open(out, "w") as f:
        for it in fresh:
            f.write(json.dumps(it, ensure_ascii=False) + "\n")
    ids.write_text("".join(it["item"] + "\n" for it in fresh))
    by = defaultdict(int)
    for it in fresh:
        by[it["split"]] += 1
    print(f"{len(fresh)} new disputes ({dict(by)})")


if __name__ == "__main__":
    main()
