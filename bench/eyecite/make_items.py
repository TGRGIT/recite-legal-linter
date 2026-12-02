#!/usr/bin/env python3
"""Turn the aligned output of the two tools into blind adjudication items.

An item is a region of one document — the union of whatever the two tools found there —
shown with its surroundings and marked with ⟦ ⟧. The annotator is told nothing about
which tool found what, or that there are tools at all: they are asked what citations the
marked region contains, and that answer is the gold standard both tools are scored on.

Four kinds of item, each written to its own pool:

  dispute   every region where the tools disagree: one found a citation the other did
            not, or both found one and read its kind or its identity (volume, reporter,
            page; title, code, section) differently.
  agree     a random sample of regions where they agree, to measure how often an
            agreement is itself wrong.
  fields    a random sample of full case citations both found, to score the parts
            neither identity check looks at: year, pinpoint, court, case name.
  sweep     random passages of every genre, with nothing marked, to find what both
            tools missed.

An excerpt that carries a telephone number or an email address outside `.gov` is left
out of every pool, here and in make_resolve.py: the documents are public, but the items
are published as excerpts, and a Federal Register notice's contact line or a brief's
signature block is nobody's citation. Where the disputes so left out are is written to
OUT_DIR/withheld.json, and score.py scores neither tool there.

Usage:  make_items.py CORPUS ALIGNED.json OUT_DIR [--agree N --fields N --url N --sweep N]
"""

import hashlib
import json
import random
import re
import sys
from pathlib import Path

SEED = 20261021
SCORED = {"full", "short", "id", "supra", "statute", "journal", "url"}
AGREE_SAMPLE = 400
FIELDS_SAMPLE = 600
URL_SAMPLE = 80
SWEEP_PASSAGES = 60
SWEEP_LEN = 2500
CONTEXT = 280

EMAIL = re.compile(r"[A-Za-z0-9._%+-]+@([A-Za-z0-9-]+(?:\.[A-Za-z0-9-]+)*\.[A-Za-z]{2,})")
PHONE = re.compile(r"\(?\b\d{3}\)?[-. ]\d{3}[-.]\d{4}\b")


def has_contact(text):
    """Whether an excerpt carries a telephone number or an email address outside `.gov`."""
    if PHONE.search(text):
        return True
    return "@" in text and any(not m.group(1).lower().endswith(".gov") for m in EMAIL.finditer(text))


def split_of(doc_id):
    return "test" if int(hashlib.sha256(doc_id.encode()).hexdigest(), 16) % 10 < 4 else "dev"


def norm_reporter(r):
    return re.sub(r"[\s.']", "", str(r or "")).lower()


def norm_section(s):
    return re.sub(r"[^0-9a-z]", "", str(s or "").lower())


def same_identity(a, b):
    if a["kind"] != b["kind"]:
        return False
    k = a["kind"]
    if k == "full":
        return (a["volume"] == b["volume"] and str(a["page"]) == str(b["page"])
                and norm_reporter(a["reporter"]) == norm_reporter(b["reporter"]))
    if k == "short":
        return (a["volume"] == b["volume"]
                and norm_reporter(a["reporter"]) == norm_reporter(b["reporter"]))
    if k == "statute":
        return (str(a.get("title") or "") == str(b.get("title") or "")
                and norm_section(a.get("section")).startswith(norm_section(b.get("section"))[:4]))
    return True


def snap_left(text, i):
    j = text.rfind(" ", 0, i)
    return 0 if j < 0 else j + 1


def snap_right(text, i):
    j = text.find(" ", i)
    return len(text) if j < 0 else j


def render(text, start, end):
    lo = snap_left(text, max(0, start - CONTEXT))
    hi = snap_right(text, min(len(text), end + CONTEXT))
    return text[lo:start] + "⟦" + text[start:end] + "⟧" + text[end:hi], lo


def main():
    import argparse

    ap = argparse.ArgumentParser()
    ap.add_argument("corpus", type=Path)
    ap.add_argument("aligned", type=Path)
    ap.add_argument("out", type=Path)
    # v2's sizes are the defaults; v3, a larger gold standard, passes its own.
    ap.add_argument("--agree", type=int, default=AGREE_SAMPLE)
    ap.add_argument("--fields", type=int, default=FIELDS_SAMPLE)
    ap.add_argument("--url", type=int, default=URL_SAMPLE)
    ap.add_argument("--sweep", type=int, default=SWEEP_PASSAGES)
    ap.add_argument("--seed", type=int, default=SEED)
    opts = ap.parse_args()
    corpus, aligned_path, out = opts.corpus, opts.aligned, opts.out
    out.mkdir(parents=True, exist_ok=True)
    rng = random.Random(opts.seed)
    manifest = {d["id"]: d for d in map(json.loads, open(corpus / "manifest.jsonl"))}
    docs = json.load(open(aligned_path))

    pools = {"dispute": [], "agree": [], "fields": [], "sweep": [], "url": []}
    withheld = []
    for d in docs:
        text = (corpus / manifest[d["id"]]["path"]).read_text(encoding="utf-8")
        for n, (a, b) in enumerate(d["pairs"]):
            units = [u for u in (a, b) if u and u["kind"] in SCORED]
            if not units:
                continue
            start = min(u["start"] for u in units)
            end = max(u["end"] for u in units)
            # A region that runs on for paragraphs is a misparse; mark its head, which
            # is where the citation (if any) is.
            end = min(end, start + 400)
            ctx, lo = render(text, start, end)
            if a and b and a["kind"] in SCORED and b["kind"] in SCORED and same_identity(a, b):
                pool = "agree"
            elif units[0]["kind"] == "url" and len(units) == 1:
                pool = "url"
            else:
                pool = "dispute"
            if has_contact(ctx):
                # An agreement left out is taken as gold as both tools read it, and an
                # address left out of the sample is not scored; a dispute left out has
                # no gold, so score.py leaves its region out of the scoring.
                if pool == "dispute":
                    withheld.append([d["id"], start, end])
                continue
            item = {"item": f"{d['id']}#{n}", "doc": d["id"], "genre": d["genre"],
                    "split": split_of(d["id"]), "start": start, "end": end,
                    "context_offset": lo, "context": ctx}
            pools[pool].append(item)
            if pool == "agree" and a["kind"] == "full":
                pools["fields"].append(item)
        # Sweep passages: unmarked, nothing to anchor on.
        d["_len"] = len(text)

    rng.shuffle(pools["agree"])
    rng.shuffle(pools["fields"])
    rng.shuffle(pools["url"])
    agree = pools["agree"][:opts.agree]
    taken = {i["item"] for i in agree}
    fields = [i for i in pools["fields"] if i["item"] not in taken][:opts.fields]
    urls = pools["url"][:opts.url]

    sweep = []
    by_genre = {}
    for d in docs:
        by_genre.setdefault(d["genre"], []).append(d)
    for genre, ds in by_genre.items():
        want = len(sweep) + opts.sweep // len(by_genre)
        for _ in range(20 * opts.sweep):
            if len(sweep) >= want:
                break
            d = rng.choice(ds)
            text = (corpus / manifest[d["id"]]["path"]).read_text(encoding="utf-8")
            if len(text) <= SWEEP_LEN:
                lo = 0
            else:
                lo = snap_left(text, rng.randrange(0, len(text) - SWEEP_LEN))
            hi = snap_right(text, min(len(text), lo + SWEEP_LEN))
            if has_contact(text[lo:hi]) or any(i["item"] == f"{d['id']}@{lo}" for i in sweep):
                continue
            sweep.append({"item": f"{d['id']}@{lo}", "doc": d["id"], "genre": genre,
                          "split": split_of(d["id"]), "start": lo, "end": hi,
                          "context_offset": lo, "context": text[lo:hi]})

    for name, items in (("dispute", pools["dispute"]), ("agree", agree), ("fields", fields),
                        ("url", urls), ("sweep", sweep)):
        with open(out / f"{name}.jsonl", "w") as f:
            for i in items:
                f.write(json.dumps(i, ensure_ascii=False) + "\n")
        print(f"{name}: {len(items)}", file=sys.stderr)
    # Where the disputes left out for their contact details are: positions only.
    (out / "withheld.json").write_text(json.dumps(withheld) + "\n")
    print(f"withheld: {len(withheld)} disputes", file=sys.stderr)
    print(f"(unsampled: agree {len(pools['agree'])}, url {len(pools['url'])})", file=sys.stderr)


if __name__ == "__main__":
    main()
