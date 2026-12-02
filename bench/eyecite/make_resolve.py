#!/usr/bin/env python3
"""Blind items for scoring how each tool resolves a short form to its authority.

A random sample of `Id.`, short-form case citations and `supra`s that both tools found,
each shown with up to 2,500 characters of what precedes it and the short form marked.
The annotator says which earlier citation it refers to, by quoting that citation's core
text; scoring then asks whether each tool put the short form in the same group as that
earlier citation.

Usage:  make_resolve.py CORPUS ALIGNED.json OUT.jsonl [--id N --short N --supra N]

v1 took 150, 150 and 60; v2 takes 80, 80 and 40, because each item carries 2,500
characters of what precedes it and these were a third of the reading.
"""

import json
import random
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))

import make_items  # noqa: E402

N = {"id": 150, "short": 150, "supra": 60}
BEFORE = 2500


def main():
    import argparse
    ap = argparse.ArgumentParser()
    ap.add_argument("corpus", type=Path)
    ap.add_argument("aligned", type=Path)
    ap.add_argument("out", type=Path)
    for kind, n in N.items():
        ap.add_argument(f"--{kind}", type=int, default=n)
    a = ap.parse_args()
    corpus, aligned, out = a.corpus, a.aligned, a.out
    want_of = {kind: getattr(a, kind) for kind in N}
    rng = random.Random(4242)
    manifest = {d["id"]: d for d in map(json.loads, open(corpus / "manifest.jsonl"))}
    pools = {k: [] for k in N}
    for d in json.load(open(aligned)):
        for n, (a, b) in enumerate(d["pairs"]):
            if a and b and a["kind"] == b["kind"] and a["kind"] in N:
                pools[a["kind"]].append((d["id"], n, a, b))
    items = []
    for kind, want in want_of.items():
        # Drawn in a random order until `want` are in, passing over the excerpts that
        # carry contact details (make_items.has_contact), so the sample keeps its size.
        got = 0
        for doc, n, a, b in rng.sample(pools[kind], len(pools[kind])):
            if got >= want:
                break
            text = (corpus / manifest[doc]["path"]).read_text(encoding="utf-8")
            s, e = a["start"], a["end"]
            lo = max(0, s - BEFORE)
            lo = text.rfind(" ", 0, lo) + 1 if lo else 0
            hi = min(len(text), e + 60)
            ctx = text[lo:s] + "⟦" + text[s:e] + "⟧" + text[e:hi]
            if make_items.has_contact(ctx):
                continue
            got += 1
            items.append({"item": f"{doc}#{n}", "doc": doc, "kind": kind, "genre": manifest[doc]["genre"],
                          "start": s, "end": e, "context_offset": lo, "context": ctx})
    rng.shuffle(items)
    with open(out, "w") as f:
        for it in items:
            f.write(json.dumps(it, ensure_ascii=False) + "\n")
    print(len(items), file=sys.stderr)


if __name__ == "__main__":
    main()
