#!/usr/bin/env python3
"""Build the recite-vs-eyecite corpus: opinions, briefs and memos, as plain text.

Three genres, all public and all fetched from where they are published:

* opinions  -- Free Law Project's own eyecite benchmark sample of CourtListener
               (`one-percent.csv.bz2`, the file eyecite's CI benchmarks every pull
               request against). eyecite's home ground, deliberately.
* briefs    -- Supreme Court merits and amicus briefs from supremecourt.gov dockets,
               and district-court briefs and memoranda of law from RECAP.
* memos     -- Office of Legal Counsel opinions from justice.gov: memoranda of law
               written for the executive branch.

Every document is reduced to plain text once, here, by a converter that belongs to
neither tool, and both tools are then given the same bytes. HTML and XML lose their
markup with block elements becoming blank lines; PDFs go through `pdftotext` with its
reading order and hard line breaks left alone, which is what a PDF pasted into a
linter looks like.

Two versions. v1 is the corpus the first poster was drawn from. v2 has none of its
documents: opinions from the same sample under another seed, excluding every one v1
took; briefs from other Supreme Court dockets and other RECAP filings; memoranda from
other bound volumes of OLC opinions. recite was tuned on v1's development split, so v2 is
text it has never been changed against.

Usage:  build_corpus.py OUT_DIR [--version 1|2] [--opinions N] [--seed S]
"""

import argparse
import bz2
import csv
import hashlib
import html
import io
import json
import random
import re
import subprocess
import sys
import time
import urllib.request
from html.parser import HTMLParser
from pathlib import Path

HERE = Path(__file__).resolve().parent
UA = "recite-eyecite-benchmark/1.0 (research; contact via github.com/TGRGIT/recite-legal-linter)"
FLP_SAMPLE = "https://storage.courtlistener.com/bulk-data/eyecite/tests/one-percent.csv.bz2"
RECAP = "https://storage.courtlistener.com/"

# Supreme Court dockets, October Terms 2021-2023, across the subjects briefs are
# written in: administrative law, speech, religion, employment, the internet, guns,
# securities, wages, criminal law, tax.
DOCKETS = [
    "22-451", "21-476", "22-174", "21-1333", "22-915",
    "22-859", "21-1086", "22-10", "23-411", "22-800",
]

# v2's dockets: October Terms 2023-2025, none of v1's.
DOCKETS_V2 = [
    "23-477", "23-1122", "24-297", "23-852", "24-656", "24-154",
    "24-316", "23-1275", "24-394", "24-7", "24-539", "24-354",
]

V1_SEED = 20261021
V1_OPINIONS = 400

BLOCK_TAGS = {
    "p", "div", "br", "li", "ul", "ol", "h1", "h2", "h3", "h4", "h5", "h6",
    "blockquote", "tr", "table", "center", "pre", "footnote", "footnotemark",
    "opinion", "author", "parties", "docketnumber", "court", "decisiondate",
    "attorneys", "headnotes", "summary", "syllabus", "disposition", "otherdate",
    "judges", "casebody", "section", "article", "dd", "dt", "hr", "seealso",
}


class _Text(HTMLParser):
    def __init__(self):
        super().__init__(convert_charrefs=True)
        self.parts = []
        self.skip = 0

    def handle_starttag(self, tag, attrs):
        if tag in ("script", "style", "head"):
            self.skip += 1
        if tag in BLOCK_TAGS:
            self.parts.append("\n\n" if tag != "br" else "\n")

    def handle_endtag(self, tag):
        if tag in ("script", "style", "head") and self.skip:
            self.skip -= 1
        if tag in BLOCK_TAGS:
            self.parts.append("\n\n")

    def handle_data(self, data):
        if not self.skip:
            self.parts.append(data)


def markup_to_text(markup: str) -> str:
    markup = re.sub(r"^<\?xml.*?\?>", "", markup, count=1)
    p = _Text()
    p.feed(markup)
    p.close()
    text = html.unescape("".join(p.parts))
    paras = []
    for para in re.split(r"\n\s*\n", text):
        para = re.sub(r"[ \t\r\f\v ]+", " ", para)
        para = re.sub(r" ?\n ?", "\n", para).strip()
        if para:
            paras.append(para)
    return "\n\n".join(paras) + "\n"


def fetch(url: str, tries: int = 4) -> bytes:
    for i in range(tries):
        try:
            req = urllib.request.Request(url, headers={"User-Agent": UA})
            with urllib.request.urlopen(req, timeout=90) as r:
                return r.read()
        except Exception as e:  # noqa: BLE001 - network, retried
            if i == tries - 1:
                raise
            print(f"  retry {url}: {e}", file=sys.stderr)
            time.sleep(2 ** (i + 1))
    raise AssertionError


def pdf_to_text(pdf: bytes) -> str:
    out = subprocess.run(
        ["pdftotext", "-enc", "UTF-8", "-", "-"], input=pdf, capture_output=True, check=True
    ).stdout.decode("utf-8", "replace")
    # Form feeds mark page boundaries; they are a blank line to a reader.
    return out.replace("\f", "\n\n")


def write_doc(out: Path, manifest: list, doc_id: str, genre: str, source: str, text: str, **meta):
    text = text.replace("\r\n", "\n")
    d = out / "docs" / genre
    d.mkdir(parents=True, exist_ok=True)
    path = d / f"{doc_id}.txt"
    path.write_text(text, encoding="utf-8")
    manifest.append(
        {
            "id": doc_id,
            "genre": genre,
            "path": str(path.relative_to(out)),
            "source": source,
            "bytes": len(text.encode("utf-8")),
            "sha256": hashlib.sha256(text.encode("utf-8")).hexdigest(),
            **meta,
        }
    )


def opinion_text(row):
    field = next(
        (f for f in ("xml_harvard", "html_lawbox", "html_columbia", "html_anon_2020", "html")
         if row[f].strip()),
        None,
    )
    return field, (markup_to_text(row[field]) if field else row["plain_text"])


def pick_opinions(rows, n: int, seed: int, exclude=frozenset()):
    """The first `n` long-enough opinions in the order `seed` shuffles `rows` into."""
    order = list(rows)
    random.Random(seed).shuffle(order)
    taken = []
    for row in order:
        if len(taken) >= n:
            break
        if row["id"] in exclude:
            continue
        field, text = opinion_text(row)
        if len(text) < 1500:
            continue
        taken.append((row, field, text))
    return taken


def opinions(out: Path, manifest: list, n: int, seed: int, exclude_v1: bool = False):
    cache = out / "raw" / "one-percent.csv.bz2"
    cache.parent.mkdir(parents=True, exist_ok=True)
    if not cache.exists():
        cache.write_bytes(fetch(FLP_SAMPLE))
    csv.field_size_limit(sys.maxsize)
    rows = list(csv.DictReader(io.StringIO(bz2.open(cache).read().decode("utf-8"))))
    # v1's choice is recomputed rather than read from its manifest, which was not kept:
    # the same file, seed and rule give the same opinions.
    exclude = (
        {row["id"] for row, _, _ in pick_opinions(rows, V1_OPINIONS, V1_SEED)}
        if exclude_v1 else frozenset()
    )
    for row, field, text in pick_opinions(rows, n, seed, exclude):
        write_doc(out, manifest, f"op-{row['id']}", "opinion",
                  f"courtlistener opinion {row['id']} ({field or 'plain_text'})", text,
                  source_format=field or "plain_text")


def docket_briefs(out: Path, manifest: list, dockets=DOCKETS):
    for docket in dockets:
        url = f"https://www.supremecourt.gov/search.aspx?filename=/docket/docketfiles/html/public/{docket}.html"
        try:
            page = fetch(url).decode("utf-8", "replace")
        except Exception as e:  # noqa: BLE001
            print(f"skip docket {docket}: {e}", file=sys.stderr)
            continue
        items = re.findall(r'<table class="ProceedingItem">(.*?)</table>', page, re.S)
        wanted = {"petitioner": None, "respondent": None, "reply": None, "amicus": None}
        merits_started = False
        for item in items:
            cells = re.findall(r"<td[^>]*>(.*?)</td>", item, re.S)
            if len(cells) < 2:
                continue
            desc = html.unescape(re.sub(r"<[^>]+>", " ", cells[1]))
            desc = re.sub(r"\s+", " ", desc).strip()
            main = re.search(r'href=\s*"?(https://www\.supremecourt\.gov/DocketPDF/[^\s"]+)\s*"?\s*class="documentanchor"[^>]*>Main Document', item)
            if not main:
                continue
            low = desc.lower()
            kind = None
            if low.startswith("brief of petitioner") or low.startswith("brief for petitioner"):
                kind = "petitioner"
                merits_started = True
            elif (low.startswith("brief of respondent") or low.startswith("brief for respondent")
                  or low.startswith("brief of federal respondent")) and merits_started:
                kind = "respondent"
            elif low.startswith("reply of petitioner") and merits_started:
                kind = "reply"
            elif low.startswith("brief amicus curiae") and merits_started:
                kind = "amicus"
            if kind and wanted[kind] is None:
                wanted[kind] = (main.group(1), desc)
        for kind, hit in wanted.items():
            if not hit:
                continue
            pdf_url, desc = hit
            try:
                text = pdf_to_text(fetch(pdf_url))
            except Exception as e:  # noqa: BLE001
                print(f"skip {pdf_url}: {e}", file=sys.stderr)
                continue
            if len(text) < 5000:
                continue
            write_doc(out, manifest, f"scotus-{docket}-{kind}", "brief", pdf_url, text,
                      court="scotus", description=desc[:200])


def recap_briefs(out: Path, manifest: list, listing: str = "recap_briefs.txt"):
    for line in (HERE / listing).read_text().splitlines():
        line = line.strip()
        if not line or line.startswith("#"):
            continue
        url = RECAP + line
        try:
            text = pdf_to_text(fetch(url))
        except Exception as e:  # noqa: BLE001
            print(f"skip {url}: {e}", file=sys.stderr)
            continue
        # A scanned filing has no text layer; there is nothing in it for either tool.
        if len(re.findall(r"[A-Za-z]{3,}", text)) < 800:
            print(f"skip (no text layer) {url}", file=sys.stderr)
            continue
        doc_id = "recap-" + Path(line).stem.replace("gov.uscourts.", "")
        court = Path(line).stem.split(".")[2]
        write_doc(out, manifest, doc_id, "brief", url, text, court=court)


def follow_refresh(url: str) -> bytes:
    """justice.gov answers a media link with an HTML page that meta-refreshes to the file."""
    body = fetch(url)
    for _ in range(3):
        if body.startswith(b"%PDF"):
            return body
        m = re.search(rb"http-equiv=\"refresh\" content=\"0;url='([^']+)'", body)
        if not m:
            break
        body = fetch(m.group(1).decode())
    return body


# A bound volume of OLC opinions, split at each opinion's own heading.
OLC_VOLUMES = {
    "8": "/media/631291/dl?inline",
    "20": "/media/631351/dl?inline",
    "30": "/media/519546/dl?inline",
    "42": "/media/1385431/dl?inline",
}
# v2's: none of v1's, from the first decade to the most recent.
OLC_VOLUMES_V2 = {
    "3": "/media/631256/dl?inline",
    "14": "/media/631321/dl?inline",
    "25": "/media/519521/dl?inline",
    "40": "/media/1116096/dl?inline",
    "44": "/media/1385446/dl?inline",
}
OLC_PER_VOLUME = 6
OLC_HEADING = re.compile(r"^(?:MEMORANDUM|LETTER) OPINION FOR\b", re.M | re.I)


def olc_memos(out: Path, manifest: list, volumes=OLC_VOLUMES, newest: bool = True):
    # The newest individual opinions, one PDF each. Only v1 takes these: the listing has
    # one page, so they are the opinions v1 has already read.
    seen = []
    if newest:
        listing = fetch("https://www.justice.gov/olc/opinions").decode("utf-8", "replace")
        for m in re.findall(r'href="(/olc/media/\d+/dl)[^"]*"', listing):
            if m not in seen:
                seen.append(m)
    for link in seen:
        url = "https://www.justice.gov" + link
        try:
            pdf = follow_refresh(url)
            if not pdf.startswith(b"%PDF"):
                continue
            text = pdf_to_text(pdf)
        except Exception as e:  # noqa: BLE001
            print(f"skip {url}: {e}", file=sys.stderr)
            continue
        if len(re.findall(r"[A-Za-z]{3,}", text)) < 600:
            continue
        write_doc(out, manifest, "olc-" + link.split("/")[3], "memo", url, text)
    # And a spread back through four decades, from the bound volumes.
    for vol, link in volumes.items():
        url = "https://www.justice.gov" + link
        try:
            text = pdf_to_text(follow_refresh(url))
        except Exception as e:  # noqa: BLE001
            print(f"skip volume {vol}: {e}", file=sys.stderr)
            continue
        cuts = [m.start() for m in OLC_HEADING.finditer(text)]
        if len(cuts) < 3:
            # An older volume is a scan, OCR'd, and its opinions carry no such heading.
            # It is cut into pieces of about 40 KB instead, at a paragraph break after a
            # full stop, which no citation spans.
            cuts = [0]
            for m in re.finditer(r"\.\n\n", text):
                if m.end() - cuts[-1] >= 40_000:
                    cuts.append(m.end())
        pieces = [text[a:b] for a, b in zip(cuts, cuts[1:] + [len(text)])]
        pieces = [p for p in pieces if len(re.findall(r"[A-Za-z]{3,}", p)) >= 600]
        if not pieces:
            continue
        step = max(1, len(pieces) // OLC_PER_VOLUME)
        for i, piece in enumerate(pieces[::step][:OLC_PER_VOLUME]):
            write_doc(out, manifest, f"olc-v{vol}-{i + 1}", "memo", url, piece, volume=vol)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("out", type=Path)
    ap.add_argument("--version", type=int, choices=[1, 2], default=1)
    ap.add_argument("--opinions", type=int)
    ap.add_argument("--seed", type=int)
    ap.add_argument("--only", choices=["opinions", "scotus", "recap", "olc"])
    a = ap.parse_args()
    a.out.mkdir(parents=True, exist_ok=True)
    manifest = []
    v2 = a.version == 2
    n = a.opinions or (240 if v2 else V1_OPINIONS)
    seed = a.seed or (20261027 if v2 else V1_SEED)
    steps = {
        "opinions": lambda: opinions(a.out, manifest, n, seed, exclude_v1=v2),
        "scotus": lambda: docket_briefs(a.out, manifest, DOCKETS_V2 if v2 else DOCKETS),
        "recap": lambda: recap_briefs(
            a.out, manifest, "recap_briefs_v2.txt" if v2 else "recap_briefs.txt"),
        "olc": lambda: olc_memos(
            a.out, manifest, OLC_VOLUMES_V2 if v2 else OLC_VOLUMES, newest=not v2),
    }
    for name, step in steps.items():
        if a.only and a.only != name:
            continue
        print(f"== {name}", file=sys.stderr)
        step()
    suffix = f".{a.only}" if a.only else ""
    with open(a.out / f"manifest{suffix}.jsonl", "w") as f:
        for m in manifest:
            f.write(json.dumps(m) + "\n")
    by = {}
    for m in manifest:
        by.setdefault(m["genre"], [0, 0])
        by[m["genre"]][0] += 1
        by[m["genre"]][1] += m["bytes"]
    for g, (n, b) in by.items():
        print(f"{g}: {n} documents, {b / 1e6:.2f} MB", file=sys.stderr)


if __name__ == "__main__":
    main()
