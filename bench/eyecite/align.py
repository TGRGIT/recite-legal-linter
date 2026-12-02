#!/usr/bin/env python3
"""Put recite's and eyecite's citations side by side, document by document.

Both tools are reduced to one record shape — a *unit* — with a kind, a character span in
the document's text and the parts that identify the authority, and then aligned: two
units are the same citation when their spans overlap and their kinds are compatible.

recite reports UTF-8 byte offsets into the file and eyecite character offsets into the
string it was given; both are mapped to character offsets here.

The kinds:

    full     a full case citation: volume, reporter, page (recite `case/full` and
             `case/parallel`; eyecite `FullCaseCitation`)
    short    a short-form case citation, `410 U.S. at 164`
    id       `Id.`, `Ibid.`
    supra    `supra`
    statute  a statute or regulation (recite `statute`; eyecite `FullLawCitation`)
    journal  a periodical or book (recite `secondary`; eyecite `FullJournalCitation`)
    url      a web address (recite only)
    unknown  eyecite's `UnknownCitation`: a section symbol or paragraph with nothing
             else, which names no authority
    reference eyecite's `ReferenceCitation`: a bare party name after a full citation

Usage:  align.py CORPUS RECITE.json EYECITE.jsonl OUT.json
"""

import bisect
import json
import re
import sys
from pathlib import Path

RECITE_KIND = {
    ("case", "full"): "full",
    ("case", "parallel"): "full",
    ("case", "short"): "short",
    ("id", "id"): "id",
    ("supra", "supra"): "supra",
    ("statute", "full"): "statute",
    ("secondary", "full"): "journal",
    ("secondary", "short"): "journal",
    ("url", "full"): "url",
}
EYECITE_KIND = {
    "FullCaseCitation": "full",
    "ShortCaseCitation": "short",
    "IdCitation": "id",
    "SupraCitation": "supra",
    "FullLawCitation": "statute",
    "FullJournalCitation": "journal",
    "UnknownCitation": "unknown",
    "ReferenceCitation": "reference",
}


def norm_reporter(r):
    return re.sub(r"[\s.]", "", r or "").lower()


def byte_to_char(text):
    """A function from a UTF-8 byte offset to a character offset."""
    starts = []
    pos = 0
    for i, ch in enumerate(text):
        starts.append(pos)
        pos += len(ch.encode("utf-8"))
    starts.append(pos)

    def conv(b):
        if b is None:
            return None
        return bisect.bisect_left(starts, b)

    return conv


def recite_units(doc_cites, text):
    conv = byte_to_char(text)
    out = []
    for i, c in enumerate(doc_cites):
        kind = RECITE_KIND.get((c["kind"], c["form"]))
        if kind is None:
            # A case form the table did not trace (an untraced short form, say) keeps its
            # parse's own reading.
            kind = {"case": "short" if c.get("page") is None and not c.get("flags") else "full"}.get(
                c["kind"], c["kind"])
        s, e = conv(c.get("file_start")), conv(c.get("file_end"))
        if s is None or e is None:
            continue
        u = {
            "tool": "recite", "i": i, "kind": kind, "start": s, "end": e,
            "text": text[s:e],
            "volume": c.get("volume"), "reporter": c.get("reporter"),
            "page": c.get("page"), "pin": c.get("pin_first", c.get("pin_page")),
            "year": c.get("year"),
            "court": c.get("court"), "name": c.get("name"),
            "title": c.get("title"), "code": c.get("code"), "section": c.get("section"),
            "authority": c.get("authority"), "flags": c.get("flags", []),
        }
        # The core span: volume, reporter and page, which is what eyecite's `span()` is.
        if kind in ("full", "short") and c.get("reporter"):
            m = re.search(r"\b%d\s*%s" % (c["volume"], re.escape(c["reporter"])), u["text"])
            if m:
                u["core_start"], u["core_end"] = s + m.start(), s + m.end()
        out.append(u)
    return out


def eyecite_units(doc_cites, text):
    out = []
    for i, c in enumerate(doc_cites):
        kind = EYECITE_KIND.get(c["type"], c["type"])
        s, e = c["span"]
        fs, fe = c["full_span"]
        g = c.get("groups", {})
        u = {
            "tool": "eyecite", "i": i, "kind": kind, "start": min(s, fs), "end": max(e, fe),
            "core_start": s, "core_end": e,
            "text": text[min(s, fs):max(e, fe)],
            "volume": int(g["volume"]) if str(g.get("volume", "")).isdigit() else g.get("volume"),
            "reporter": g.get("reporter"),
            "page": int(g["page"]) if str(g.get("page", "")).isdigit() else g.get("page"),
            "pin": c.get("pin_cite"), "year": c.get("year"), "court": c.get("court"),
            "name": " v. ".join(x for x in (c.get("plaintiff"), c.get("defendant")) if x) or c.get("antecedent_guess"),
            # eyecite names these parts by the law's own vocabulary: the C.F.R. title is
            # its `chapter`, the Statutes at Large and the Federal Register have a
            # `volume` and `page`, a public law a `number`.
            "title": g.get("title") or g.get("chapter") or g.get("volume") if kind == "statute" else g.get("title"),
            "code": g.get("reporter") if kind == "statute" else None,
            "section": (g.get("section") or g.get("page") or g.get("number")) if kind == "statute" else g.get("section"),
            "authority": c.get("resource"),
        }
        out.append(u)
    return out


COMPATIBLE = {
    ("full", "full"), ("short", "short"), ("id", "id"), ("supra", "supra"),
    ("statute", "statute"), ("journal", "journal"),
    # A short form one tool reads as full, or the reverse, is still the same citation;
    # the kind disagreement is scored separately.
    ("full", "short"), ("short", "full"),
}


def overlap(a, b):
    a0, a1 = a.get("core_start", a["start"]), a.get("core_end", a["end"])
    b0, b1 = b.get("core_start", b["start"]), b.get("core_end", b["end"])
    return max(0, min(a1, b1) - max(a0, b0))


def align(r_units, e_units):
    """Greedy one-to-one matching on core-span overlap, compatible kinds first."""
    pairs = []
    used_e = set()
    for r in r_units:
        best, best_ov = None, 0
        for j, e in enumerate(e_units):
            if j in used_e or e["start"] > r["end"] or e["end"] < r["start"]:
                continue
            if (r["kind"], e["kind"]) not in COMPATIBLE:
                continue
            ov = overlap(r, e)
            if ov > best_ov:
                best, best_ov = j, ov
        if best is not None:
            used_e.add(best)
            pairs.append((r, e_units[best]))
        else:
            pairs.append((r, None))
    for j, e in enumerate(e_units):
        if j not in used_e:
            pairs.append((None, e))
    return pairs


def main():
    corpus, recite_path, eyecite_path, out_path = map(Path, sys.argv[1:5])
    manifest = {d["id"]: d for d in map(json.loads, open(corpus / "manifest.jsonl"))}
    by_path = {str((corpus / d["path"]).resolve()): d["id"] for d in manifest.values()}
    recite = {}
    for f in json.load(open(recite_path))["files"]:
        recite[by_path[str(Path(f["path"]).resolve())]] = f["citations"]
    eyecite = {d["id"]: d["citations"] for d in map(json.loads, open(eyecite_path))}

    docs = []
    for doc_id, d in manifest.items():
        text = (corpus / d["path"]).read_text(encoding="utf-8")
        r = recite_units(recite.get(doc_id, []), text)
        e = eyecite_units(eyecite.get(doc_id, []), text)
        pairs = align(r, e)
        docs.append({"id": doc_id, "genre": d["genre"], "pairs": [[a, b] for a, b in pairs]})
    json.dump(docs, open(out_path, "w"))

    from collections import Counter
    c = Counter()
    for d in docs:
        for a, b in d["pairs"]:
            c[(a["kind"] if a else "-", b["kind"] if b else "-")] += 1
    for k, v in sorted(c.items(), key=lambda kv: -kv[1]):
        print(f"{k[0]:>10} {k[1]:>10} {v}")


if __name__ == "__main__":
    main()
