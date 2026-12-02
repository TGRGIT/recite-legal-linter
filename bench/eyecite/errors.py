#!/usr/bin/env python3
"""Show a tool's errors against the gold standard: what it reported that is not there,
and what is there that it did not report, with the text around each.

Usage:  errors.py CORPUS GOLD RECITE.json EYECITE.jsonl ALIGNED.json TOOL
                  [--split dev|test|all] [--kind fp|fn] [--category C] [-n N] [--seed S]
"""

import argparse
import importlib.util
import json
import random
from collections import Counter
from pathlib import Path

_spec = importlib.util.spec_from_file_location("score", Path(__file__).with_name("score.py"))
sc = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(sc)


def main():
    ap = argparse.ArgumentParser()
    for p in ("corpus", "gold", "recite", "eyecite", "aligned"):
        ap.add_argument(p, type=Path)
    ap.add_argument("tool", choices=["recite", "eyecite"])
    ap.add_argument("--split", default="dev", choices=["dev", "test", "all"])
    ap.add_argument("--kind", default="fp", choices=["fp", "fn"])
    ap.add_argument("--category")
    ap.add_argument("-n", type=int, default=30)
    ap.add_argument("--seed", type=int, default=1)
    a = ap.parse_args()

    manifest = {d["id"]: d for d in map(json.loads, open(a.corpus / "manifest.jsonl"))}
    texts = {k: (a.corpus / d["path"]).read_text(encoding="utf-8") for k, d in manifest.items()}
    items, annotations = sc.load_gold(a.gold)
    gold, covered, excluded, _ = sc.gold_records(items, annotations)
    sc.auto_gold(json.load(open(a.aligned)), gold, covered)
    # As in score.py: a sampled address is known by where it is.
    url_sampled = {(it["doc"], it["start"]) for it in items.values() if it["pool"] == "url"}
    for d in json.load(open(a.aligned)):
        for x, y in d["pairs"]:
            u = x or y
            if u and u["kind"] == "url" and not (x and y) and (d["id"], u["start"]) not in url_sampled:
                excluded[d["id"]].append((u["start"], u["end"]))

    units = {}
    if a.tool == "recite":
        by_path = {str((a.corpus / d["path"]).resolve()): d["id"] for d in manifest.values()}
        for f in json.load(open(a.recite))["files"]:
            k = by_path[str(Path(f["path"]).resolve())]
            units[k] = sc.align.recite_units(f["citations"], texts[k])
    else:
        for line in open(a.eyecite):
            d = json.loads(line)
            units[d["id"]] = sc.align.eyecite_units(d["citations"], texts[d["id"]])

    out = []
    for doc in manifest:
        if a.split != "all" and sc.split_of(doc) != a.split:
            continue
        golds = gold.get(doc, [])
        preds = [p for p in units.get(doc, []) if p["kind"] in sc.TOOL_CATEGORY
                 and not sc.in_excluded(p, excluded.get(doc, []))]
        pairs = sc.match(preds, golds)
        t = texts[doc]
        if a.kind == "fp":
            got = {i for i, _ in pairs}
            for i, p in enumerate(preds):
                cat = sc.TOOL_CATEGORY[p["kind"]][0]
                if i not in got and (not a.category or cat == a.category):
                    out.append((doc, cat, t[max(0, p["start"] - 60):p["start"]],
                                t[p["start"]:p["end"]], t[p["end"]:p["end"] + 30]))
        else:
            got = {j for _, j in pairs}
            for j, g in enumerate(golds):
                if j not in got and (not a.category or g["category"] == a.category):
                    out.append((doc, g["category"], t[max(0, g["start"] - 60):g["start"]],
                                t[g["start"]:g["end"]], t[g["end"]:g["end"] + 30]))
    print(Counter(c for _, c, *_ in out))
    random.Random(a.seed).shuffle(out)
    flat = lambda s: s.replace("\n", "⏎")
    for doc, cat, before, it, after in out[: a.n]:
        print(f"[{doc}] {cat}: …{flat(before)}⟦{flat(it[:160])}⟧{flat(after)}…")


if __name__ == "__main__":
    main()
