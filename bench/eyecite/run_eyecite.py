#!/usr/bin/env python3
"""Run eyecite over the corpus and write what it finds as JSON lines.

One line per document: every citation `eyecite.get_citations` returns for the document's
text, as given — no cleaning, because both tools are handed the same plain text — with
its class, span, parts and metadata, the resource `eyecite.resolve_citations` assigns it
to, and how long each of the two calls took.

With `--clean`, the text is first put through `eyecite.clean.clean_text` with the
`all_whitespace` step, which is what eyecite's documentation recommends for text that
came out of a PDF, and every span is mapped back onto the original text. The cleaning is
timed as part of extraction.

Usage:  run_eyecite.py CORPUS_DIR OUT.jsonl [--clean] [--tokenizer default|hyperscan]
"""

import argparse
import bisect
import json
import re
import logging
import sys
import time
from pathlib import Path

T_START = time.perf_counter()
from eyecite import clean_text, get_citations, resolve_citations  # noqa: E402
from eyecite.tokenizers import default_tokenizer  # noqa: E402

T_IMPORT = time.perf_counter() - T_START

# eyecite logs an "Unknown overlap case" for some neighbouring citations; it is noise
# here, and printing it would be timed.
logging.disable(logging.WARNING)


def whitespace_map(text):
    """Offsets of `all_whitespace(text)` back onto `text`.

    The cleaner replaces each run of white space with one space, so a cleaned offset
    maps to the original by adding up what the runs before it lost.
    """
    clean_starts, shift = [0], [0]
    lost = 0
    for m in re.finditer(r"[\u200b\s]+", text):
        lost += (m.end() - m.start()) - 1
        clean_starts.append(m.end() - lost)
        shift.append(lost)

    def back(i):
        return i + shift[bisect.bisect_right(clean_starts, i) - 1]

    return back


def as_dict(c, resource_of, back=None):
    span = list(c.span())
    full = list(c.full_span()) if hasattr(c, "full_span") else list(span)
    if back:
        # An end offset is exclusive: map the last character, and step past it.
        span = [back(span[0]), back(span[1] - 1) + 1]
        full = [back(full[0]), back(full[1] - 1) + 1]
    d = {
        "type": type(c).__name__,
        "span": span,
        "full_span": full,
        "text": c.matched_text(),
        "groups": dict(c.groups or {}),
        "resource": resource_of.get(id(c)),
    }
    md = getattr(c, "metadata", None)
    if md is not None:
        for k in ("pin_cite", "year", "court", "plaintiff", "defendant", "parenthetical",
                  "antecedent_guess", "publisher"):
            v = getattr(md, k, None)
            if v is not None:
                d[k] = v
    if hasattr(c, "corrected_reporter"):
        try:
            d["corrected_reporter"] = c.corrected_reporter()
        except Exception:  # noqa: BLE001 - a citation with no edition
            pass
    return d


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("corpus", type=Path)
    ap.add_argument("out", type=Path)
    ap.add_argument("--tokenizer", default="default", choices=["default", "hyperscan"])
    ap.add_argument("--no-resolve", action="store_true")
    ap.add_argument("--clean", action="store_true")
    a = ap.parse_args()

    tokenizer = default_tokenizer
    if a.tokenizer == "hyperscan":
        from eyecite.tokenizers import HyperscanTokenizer

        tokenizer = HyperscanTokenizer(cache_dir=str(a.out.parent / ".hyperscan"))

    docs = [json.loads(line) for line in open(a.corpus / "manifest.jsonl")]
    # Warm the tokenizer outside the timings: eyecite builds its extractors on first use,
    # and that one-off cost is reported as start-up, not charged to the first document.
    t = time.perf_counter()
    get_citations("Roe v. Wade, 410 U.S. 113 (1973).", tokenizer=tokenizer)
    t_warm = time.perf_counter() - t

    total_extract = total_resolve = 0.0
    with open(a.out, "w") as out:
        for doc in docs:
            text = (a.corpus / doc["path"]).read_text(encoding="utf-8")
            t0 = time.perf_counter()
            back = None
            if a.clean:
                cleaned = clean_text(text, ["all_whitespace"])
                back = whitespace_map(text)
                cites = get_citations(cleaned, tokenizer=tokenizer)
            else:
                cites = get_citations(text, tokenizer=tokenizer)
            t1 = time.perf_counter()
            resource_of = {}
            if not a.no_resolve:
                resolved = resolve_citations(cites)
                for n, (_, members) in enumerate(resolved.items()):
                    for m in members:
                        resource_of[id(m)] = n
            t2 = time.perf_counter()
            total_extract += t1 - t0
            total_resolve += t2 - t1
            out.write(json.dumps({
                "id": doc["id"],
                "extract_s": t1 - t0,
                "resolve_s": t2 - t1,
                "citations": [as_dict(c, resource_of, back) for c in cites],
            }) + "\n")
    import resource

    print(json.dumps({
        "tool": "eyecite",
        "tokenizer": a.tokenizer,
        "clean": a.clean,
        "import_s": T_IMPORT,
        "warm_s": t_warm,
        "extract_s": total_extract,
        "resolve_s": total_resolve,
        "wall_s": time.perf_counter() - T_START,
        "max_rss_kb": resource.getrusage(resource.RUSAGE_SELF).ru_maxrss,
    }), file=sys.stderr)


if __name__ == "__main__":
    main()
