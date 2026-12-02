#!/usr/bin/env python3
"""Choose the documents the v3 gold standard is made from, stratum by stratum.

    select_gold.py CORPUS RUN_ALL_OUT GOLD_CORPUS [--courts courts.csv.bz2]
                   [--disputes-per-stratum N] [--write-list FILE]
    select_gold.py CORPUS - GOLD_CORPUS --list gold-v3/documents.jsonl

The whole corpus is five gigabytes and more; the gold standard is about twenty thousand
annotated items, so it is made from a sample of the documents. A plain random sample
would be nine parts opinions and leave the briefs, the reports and the old opinions with
too few items to say anything about, so the sample is stratified:

  opinion  by court (the Supreme Court; federal appellate; federal trial and bankruptcy;
           state highest; other state courts) and by era (before 1950, 1950-1999,
           2000-2014, 2015 on);
  rule     by era of the Federal Register issue (2000-2009, 2010-2019, 2020 on);
  brief, report, memo   one stratum each.

Within a stratum documents are taken in the order of a hash of each id, salted for this
choice alone (`recite-bench-v3-gold:`), until the disputes `run_all.py` counted in them
(every place the two tools disagree, which `make_items.py` turns into an item each)
reach the stratum's share, and at least --min-docs documents are in: a document's
disputes are adjudicated all together or not at all, so a dense stratum still gets
breadth. Each stratum gets the same share, so that each one's precision and recall are
measured to about the same width; a stratum with fewer disputes than its share gives all
it has.

With --list, the documents are not chosen but read from a list of {id, stratum} lines —
the committed `gold-v3/documents.jsonl`, which this script wrote — and RUN_ALL_OUT is not
read: the gold corpus is rebuilt from the corpus alone, without running either tool.

GOLD_CORPUS is written as v2's corpus was — docs/ (hard links into CORPUS) and
manifest.jsonl, with each document's stratum — so align.py, make_items.py,
make_resolve.py and score.py read it unchanged.
"""

import argparse
import bz2
import csv
import gzip
import json
import sys
from collections import defaultdict
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))

import goldfiles  # noqa: E402

LEVEL = {"F": "federal-appellate", "FD": "federal-trial", "FB": "federal-trial", "FBP": "federal-trial",
         "S": "state-highest", "SA": "state-other", "ST": "state-other", "SS": "state-other"}


def era(year, cuts):
    for label, lo, hi in cuts:
        if lo <= year < hi:
            return label
    return "unknown"


OPINION_ERAS = [("before-1950", 0, 1950), ("1950-1999", 1950, 2000), ("2000-2014", 2000, 2015),
                ("2015-on", 2015, 3000)]
RULE_ERAS = [("2000-2009", 2000, 2010), ("2010-2019", 2010, 2020), ("2020-on", 2020, 3000)]


def stratum(rec, courts):
    g = rec["genre"]
    if g == "opinion":
        court = rec.get("court") or ""
        level = "scotus" if court == "scotus" else LEVEL.get(courts.get(court, ""), "other")
        year = int((rec.get("date") or "0")[:4] or 0)
        return f"opinion/{level}/{era(year, OPINION_ERAS)}"
    if g == "rule":
        year = int((rec.get("issue") or "FR-0")[3:7] or 0)
        return f"rule/{era(year, RULE_ERAS)}"
    return g


def disputes(line):
    """The disagreements run_all.py counted in one document: an item each, in make_items.py."""
    r = sum(line["recite"].values())
    e = sum(line["eyecite"].values())
    agree = sum(line["agree"].values())
    differ = sum(line["differ"].values())
    return (r - agree - differ) + (e - agree - differ) + differ


def write(out, corpus, manifest, chosen):
    """GOLD_CORPUS/docs as hard links into CORPUS, and its manifest with each stratum."""
    (out / "docs").mkdir(parents=True, exist_ok=True)
    with (out / "manifest.jsonl").open("w") as fh:
        for doc_id, s in sorted(chosen):
            rec = dict(manifest[doc_id], stratum=s)
            src = corpus / rec["path"]
            dst = out / rec["path"]
            dst.parent.mkdir(parents=True, exist_ok=True)
            if not dst.exists():
                dst.hardlink_to(src)
            fh.write(json.dumps(rec, sort_keys=True) + "\n")


def main():
    ap = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    ap.add_argument("corpus", type=Path)
    ap.add_argument("run_all", type=Path)
    ap.add_argument("gold_corpus", type=Path)
    ap.add_argument("--courts", type=Path, help="CourtListener's courts dump, for each court's jurisdiction")
    ap.add_argument("--disputes-per-stratum", type=int, default=480)
    # A dense stratum would otherwise give its share from a couple of dozen documents; a
    # document's disputes are all adjudicated or none are, so the floor is in documents.
    ap.add_argument("--min-docs", type=int, default=40)
    ap.add_argument("--list", type=Path, help="take the documents from this {id, stratum} list")
    ap.add_argument("--write-list", type=Path, help="also write the documents chosen as such a list")
    a = ap.parse_args()

    courts = {}
    if a.courts:
        csv.field_size_limit(sys.maxsize)
        with bz2.open(a.courts, "rt", encoding="utf-8", newline="") as f:
            for row in csv.DictReader(f):
                courts[row["id"]] = row["jurisdiction"]
    manifest = {}
    with gzip.open(a.corpus / "manifest.jsonl.gz", "rt", encoding="utf-8") as f:
        for line in f:
            r = json.loads(line)
            manifest[r["id"]] = r
    if a.list:
        chosen = [(r["id"], r["stratum"]) for r in goldfiles.records(a.list)]
        missing = [d for d, _ in chosen if d not in manifest]
        if missing:
            raise SystemExit(f"select_gold: {len(missing)} listed documents are not in the corpus, e.g. {missing[0]}")
        write(a.gold_corpus, a.corpus, manifest, chosen)
        print(f"gold corpus: {len(chosen)} documents, from {a.list}", file=sys.stderr)
        return
    counted = {}
    for p in sorted((a.run_all / "shards").glob("*.jsonl")):
        with p.open() as fh:
            fh.readline()
            for line in fh:
                d = json.loads(line)
                if not d["recite_failure"] and not d["eyecite_error"]:
                    counted[d["id"]] = disputes(d)

    import hashlib

    def order(doc_id):
        return hashlib.sha256(("recite-bench-v3-gold:" + doc_id).encode()).hexdigest()

    by = defaultdict(list)
    for doc_id, rec in manifest.items():
        if doc_id in counted:
            by[stratum(rec, courts)].append(doc_id)
    chosen = []
    report = []
    for s, ids in sorted(by.items()):
        got = 0
        n = 0
        for doc_id in sorted(ids, key=order):
            if got >= a.disputes_per_stratum and n >= a.min_docs:
                break
            got += counted[doc_id]
            n += 1
            chosen.append((doc_id, s))
        report.append((s, n, len(ids), got))
    write(a.gold_corpus, a.corpus, manifest, chosen)
    if a.write_list:
        with a.write_list.open("w") as fh:
            for doc_id, s in sorted(chosen):
                fh.write(json.dumps({"id": doc_id, "stratum": s}) + "\n")
    for s, n, total, got in report:
        print(f"{s:34} {n:6} of {total:7} documents, {got:6} disputes", file=sys.stderr)
    print(f"gold corpus: {len(chosen)} documents, "
          f"{sum(r[3] for r in report)} disputes expected", file=sys.stderr)


if __name__ == "__main__":
    main()
