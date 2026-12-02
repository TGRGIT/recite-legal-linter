#!/usr/bin/env python3
"""Build the v3 corpus: at least 5 GB of public-domain legal writing, as plain text.

Every document is either a judicial opinion or a work of the United States government,
which 17 U.S.C. § 105 puts in the public domain, so the corpus, the excerpts the gold
standard is made of and the snapshot published beside them can all be redistributed.

  opinion  CourtListener's bulk opinions dump, sampled by a hash of each opinion's id
           across the whole file, with each one's court and date from the clusters and
           dockets dumps of the same day.
  rule     Federal Register documents (rules, proposed rules, notices, presidential
           documents) from govinfo's bulk XML, sampled by a hash of each issue's date.
  brief    Briefs and memoranda the United States files in the Supreme Court — the
           Solicitor General's merits, amicus and opposition briefs — from the dockets on
           supremecourt.gov, sampled by a hash of the docket number.
  report   Congressional Research Service reports, from EveryCRSReport's mirror of them.
  memo     Office of Legal Counsel opinions from justice.gov: its bound volumes, split at
           each opinion's heading (but not the nine v1 and v2 read), and the newest
           opinions, as far as justice.gov will serve its listing.

Each source is a step of its own and can be stopped and run again: a document already
fetched is skipped. Fetched documents land in OUT/pool/; `finalize` takes, from each
genre, the documents whose hash is lowest until the genre's budget is met, links them
into OUT/docs/, and writes the manifest, a checksum of the whole corpus, and the split
(a hash of the id: 40% test, as in v2). The budgets keep opinions to about three bytes in
four, so the text a brief-writer's linter meets is not drowned out.

    build_corpus_v3.py OUT opinions --raw DIR     # the three CourtListener dumps in DIR
    build_corpus_v3.py OUT rules
    build_corpus_v3.py OUT briefs
    build_corpus_v3.py OUT reports
    build_corpus_v3.py OUT memos
    build_corpus_v3.py OUT memo-volumes
    build_corpus_v3.py OUT finalize [--exclude FILE]   # choose, link, OUT/manifest.jsonl.gz
    build_corpus_v3.py OUT verify                      # every document against the manifest
    build_corpus_v3.py OUT publish                     # the manifest as gold-v3/manifest/
    build_corpus_v3.py OUT snapshot                    # the text as OUT/snapshot/, to publish
    build_corpus_v3.py OUT rebuild --snapshot DIR      # OUT/ from gold-v3/manifest/ and a snapshot

Fetching is polite: one request a second to a host at most (supremecourt.gov asks for
that in robots.txt), and a User-Agent that names this project. static.case.law's
robots.txt disallows every crawler, so CAP is not fetched here; its opinions reach the
corpus through CourtListener, which carries them.
"""

import argparse
import bz2
import csv
import gzip
import hashlib
import html
import io
import json
import re
import sys
import time
import urllib.error
import urllib.request
import xml.etree.ElementTree as ET
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
from build_corpus import markup_to_text, opinion_text, pdf_to_text  # noqa: E402

UA = "recite-benchmark/3.0 (research; https://github.com/TGRGIT/recite-legal-linter)"
DUMP_DATE = "2026-09-30"
SALT = "recite-bench-v3:"
TEST_SHARE = 4  # of ten: sha256(id) % 10 < 4 is the test split

# Bytes of text per genre that `finalize` takes, lowest hash first. Opinions are capped
# at three bytes in four of the whole; the others are what their sources can give.
BUDGET = {
    "opinion": 3_900_000_000,
    "rule": 750_000_000,
    "brief": 250_000_000,
    "report": 550_000_000,
    "memo": 100_000_000,
}
# How much of each source a fetch step takes, as a fraction of hash space. Each is set
# above what its budget needs, so `finalize` has room to choose.
RATE = {"opinion": 0.045, "rule_issue": 0.08, "docket": 1.0, "report": 0.85}
MIN_CHARS = {"opinion": 1500, "rule": 3000, "brief": 5000, "report": 5000, "memo": 3000}
MAX_CHARS = 3_000_000


def frac(key):
    """`key`'s place in hash space, in [0, 1): the sample every step draws on."""
    return int.from_bytes(hashlib.sha256((SALT + key).encode()).digest()[:8], "big") / 2**64


def split_of(doc_id):
    """`test` for 40% of ids by hash, `dev` for the rest, as v2 split its documents."""
    return "test" if int(hashlib.sha256(doc_id.encode()).hexdigest(), 16) % 10 < TEST_SHARE else "dev"


# CourtListener's dumps are PostgreSQL's CSV: backslash escapes, quotes not doubled.
PG_CSV = {"escapechar": "\\", "doublequote": False}

_last = {}


def fetch(url, tries=5, delay=1.0):
    """`url`'s body, no sooner than `delay` seconds after the last request to its host."""
    host = url.split("/")[2]
    for i in range(tries):
        wait = _last.get(host, 0) + delay - time.monotonic()
        if wait > 0:
            time.sleep(wait)
        _last[host] = time.monotonic()
        try:
            req = urllib.request.Request(url, headers={"User-Agent": UA})
            with urllib.request.urlopen(req, timeout=120) as r:
                return r.read()
        except urllib.error.HTTPError as e:
            if e.code in (403, 404, 410):
                raise
            err = e
        except Exception as e:  # noqa: BLE001 - network, retried
            err = e
        time.sleep(2 ** (i + 2))
    raise err


class Pool:
    """OUT/pool/ and OUT/parts/<step>.jsonl: what a step has fetched, kept across runs."""

    def __init__(self, out, step):
        self.out = out
        self.part = out / "parts" / f"{step}.jsonl"
        self.part.parent.mkdir(parents=True, exist_ok=True)
        self.done = set()
        if self.part.exists():
            for line in self.part.open():
                if line.strip():
                    self.done.add(json.loads(line)["id"])
        self.fh = self.part.open("a")

    def has(self, doc_id):
        return doc_id in self.done

    def add(self, doc_id, genre, source, text, h, **meta):
        """Write one document to the pool and its record to the step's part file."""
        text = text.replace("\r\n", "\n")
        if not (MIN_CHARS[genre] <= len(text) <= MAX_CHARS):
            return False
        data = text.encode("utf-8")
        sub = hashlib.sha256(doc_id.encode()).hexdigest()[:2]
        path = self.out / "pool" / genre / sub / f"{doc_id}.txt"
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(data)
        rec = {"id": doc_id, "genre": genre, "path": str(path.relative_to(self.out / "pool")),
               "source": source, "bytes": len(data), "sha256": hashlib.sha256(data).hexdigest(),
               "h": h, **meta}
        self.fh.write(json.dumps(rec) + "\n")
        self.fh.flush()
        self.done.add(doc_id)
        return True

    def mark(self, key):
        """Record that `key` (a docket, an issue) was looked at and held nothing to take."""
        self.fh.write(json.dumps({"id": key, "genre": None}) + "\n")
        self.fh.flush()
        self.done.add(key)


def text_layer_ok(text, words=600):
    """A PDF with a text layer, not a scan: enough real words in it."""
    return len(re.findall(r"[A-Za-z]{3,}", text)) >= words


# ---------------------------------------------------------------------------
# Opinions: the CourtListener dumps, read from disk
# ---------------------------------------------------------------------------


def opinions(out, raw):
    pool = Pool(out, "opinions")
    csv.field_size_limit(sys.maxsize)
    taken = {}
    path = raw / f"opinions-{DUMP_DATE}.csv.bz2"
    seen = 0
    with bz2.open(path, "rt", encoding="utf-8", newline="") as f:
        for row in csv.DictReader(f, **PG_CSV):
            seen += 1
            # A short row (the dump has a few) leaves its missing columns None.
            row = {k: (v or "") for k, v in row.items() if k is not None}
            if not row.get("id"):
                continue
            if seen % 200_000 == 0:
                print(f"  opinions: {seen} read, {len(pool.done)} taken", file=sys.stderr, flush=True)
            h = frac("opinion:" + row["id"])
            if h >= RATE["opinion"]:
                continue
            doc_id = f"op-{row['id']}"
            if pool.has(doc_id):
                taken[row["cluster_id"]] = doc_id
                continue
            field, text = opinion_text(row)
            if pool.add(doc_id, "opinion", f"courtlistener opinion {row['id']} ({field or 'plain_text'})",
                        text, h, opinion_type=row["type"], cluster_id=row["cluster_id"]):
                taken[row["cluster_id"]] = doc_id
    print(f"opinions: {seen} read, {len(taken)} taken", file=sys.stderr)
    opinion_meta(out, raw)


def opinion_meta(out, raw):
    """Each taken opinion's court, date and case name, from the clusters and dockets dumps."""
    recs = [json.loads(l) for l in (out / "parts" / "opinions.jsonl").open() if l.strip()]
    clusters = {r["cluster_id"] for r in recs if r.get("cluster_id")}
    csv.field_size_limit(sys.maxsize)
    cl = {}
    with bz2.open(raw / f"opinion-clusters-{DUMP_DATE}.csv.bz2", "rt", encoding="utf-8", newline="") as f:
        for row in csv.DictReader(f, **PG_CSV):
            if row["id"] in clusters:
                cl[row["id"]] = (row["docket_id"], row["date_filed"], row["precedential_status"],
                                 row["case_name"][:200])
    dockets = {v[0] for v in cl.values()}
    court = {}
    with bz2.open(raw / f"dockets-{DUMP_DATE}.csv.bz2", "rt", encoding="utf-8", newline="") as f:
        for row in csv.DictReader(f, **PG_CSV):
            if row["id"] in dockets:
                court[row["id"]] = row["court_id"]
    with (out / "parts" / "opinions-meta.jsonl").open("w") as fh:
        for r in recs:
            c = cl.get(r.get("cluster_id"))
            if c:
                fh.write(json.dumps({"id": r["id"], "court": court.get(c[0], ""), "date": c[1],
                                     "status": c[2], "case_name": c[3]}) + "\n")
    print(f"opinion metadata: {len(cl)} clusters, {len(court)} dockets", file=sys.stderr)


# ---------------------------------------------------------------------------
# The Federal Register, from govinfo's bulk XML
# ---------------------------------------------------------------------------

FR_KINDS = {"RULE": "rule", "PRORULE": "proposed rule", "NOTICE": "notice", "PRESDOCU": "presidential document"}


def rules(out, first_year=2000, last_year=2025):
    pool = Pool(out, "rules")
    for year in range(first_year, last_year + 1):
        for month in range(1, 13):
            listing = f"https://www.govinfo.gov/bulkdata/json/FR/{year}/{month:02d}"
            try:
                req = urllib.request.Request(listing, headers={"User-Agent": UA, "Accept": "application/json"})
                with urllib.request.urlopen(req, timeout=120) as r:
                    files = json.load(r).get("files", [])
            except Exception as e:  # noqa: BLE001
                print(f"  skip {listing}: {e}", file=sys.stderr)
                continue
            for f in files:
                name = f.get("name", "")
                if not name.endswith(".xml"):
                    continue
                issue = name[:-4]
                h = frac("fr-issue:" + issue)
                if h >= RATE["rule_issue"] or pool.has(issue):
                    continue
                try:
                    root = ET.fromstring(fetch(f["link"]))
                except Exception as e:  # noqa: BLE001
                    print(f"  skip {issue}: {e}", file=sys.stderr)
                    continue
                n = 0
                for kind, label in FR_KINDS.items():
                    for el in root.iter(kind):
                        frdoc = " ".join(el.findtext(".//FRDOC", "").split())
                        m = re.search(r"FR Doc\.?\s*([\w-]+)", frdoc)
                        if not m:
                            continue
                        doc_id = "fr-" + m.group(1).strip("-.")
                        if pool.has(doc_id):
                            continue
                        text = markup_to_text(ET.tostring(el, encoding="unicode"))
                        if pool.add(doc_id, "rule", f"federal register {issue} ({label}) {m.group(1)}",
                                    text, frac("fr:" + doc_id), kind=label, issue=issue):
                            n += 1
                pool.mark(issue)
                print(f"  {issue}: {n} documents", file=sys.stderr, flush=True)


# ---------------------------------------------------------------------------
# The United States' Supreme Court briefs, from the dockets
# ---------------------------------------------------------------------------

US_FILER = re.compile(
    r"^(brief|memorandum|reply|supplemental brief)\b.{0,120}?\b(united states|federal respondents?|"
    r"federal petitioners?|federal parties|solicitor general)\b", re.I)


def docket_numbers(first_term=17, last_term=25):
    """Every docket number of the electronic-filing terms, paid and in forma pauperis."""
    for term in range(first_term, last_term + 1):
        for n in range(1, 2200):
            yield f"{term}-{n}"
        for n in range(5001, 9700):
            yield f"{term}-{n}"


def briefs(out):
    pool = Pool(out, "briefs")
    for docket in docket_numbers():
        h = frac("docket:" + docket)
        if h >= RATE["docket"] or pool.has(docket):
            continue
        url = f"https://www.supremecourt.gov/search.aspx?filename=/docket/docketfiles/html/public/{docket}.html"
        try:
            page = fetch(url).decode("utf-8", "replace")
        except Exception as e:  # noqa: BLE001
            print(f"  skip docket {docket}: {e}", file=sys.stderr)
            # Only a docket that is not there is done with; anything else, a timeout or a
            # refusal, is tried again on the next run.
            if isinstance(e, urllib.error.HTTPError) and e.code in (404, 410):
                pool.mark(docket)
            continue
        n = 0
        failed = False
        for item in re.findall(r'<table class="ProceedingItem">(.*?)</table>', page, re.S):
            cells = re.findall(r"<td[^>]*>(.*?)</td>", item, re.S)
            if len(cells) < 2:
                continue
            desc = re.sub(r"\s+", " ", html.unescape(re.sub(r"<[^>]+>", " ", cells[1]))).strip()
            if not US_FILER.search(desc):
                continue
            main = re.search(r'href=\s*"?(https://www\.supremecourt\.gov/DocketPDF/[^\s"]+)\s*"?\s*'
                             r'class="documentanchor"[^>]*>Main Document', item)
            if not main:
                continue
            doc_id = "scotus-" + Path(main.group(1)).stem
            if pool.has(doc_id):
                continue
            try:
                text = pdf_to_text(fetch(main.group(1)))
            except Exception as e:  # noqa: BLE001
                print(f"  skip {main.group(1)}: {e}", file=sys.stderr)
                failed = failed or not (isinstance(e, urllib.error.HTTPError) and e.code in (404, 410))
                continue
            if not text_layer_ok(text, 800):
                continue
            if pool.add(doc_id, "brief", main.group(1), text, frac("brief:" + doc_id),
                        docket=docket, description=desc[:200]):
                n += 1
        if not failed:  # a brief that could not be fetched this time keeps the docket open
            pool.mark(docket)
        if n:
            print(f"  {docket}: {n} briefs", file=sys.stderr, flush=True)


# ---------------------------------------------------------------------------
# CRS reports, from EveryCRSReport
# ---------------------------------------------------------------------------


def reports(out):
    pool = Pool(out, "reports")
    base = "https://www.everycrsreport.com/"
    rows = list(csv.DictReader(io.StringIO(fetch(base + "reports.csv").decode("utf-8"))))
    for row in rows:
        h = frac("crs:" + row["number"])
        doc_id = "crs-" + row["number"]
        if h >= RATE["report"] or pool.has(doc_id) or not row.get("latestHTML"):
            continue
        try:
            text = markup_to_text(fetch(base + row["latestHTML"]).decode("utf-8", "replace"))
        except Exception as e:  # noqa: BLE001
            print(f"  skip {row['number']}: {e}", file=sys.stderr)
            continue
        pool.add(doc_id, "report", base + row["latestHTML"], text, h,
                 title=row["title"][:200], date=row["latestPubDate"])


# ---------------------------------------------------------------------------
# OLC opinions, as far as justice.gov serves them
# ---------------------------------------------------------------------------


# The bound volumes v1 and v2 took their memoranda from. recite was tuned on v2's
# development half, so none of them is read again here.
OLC_VOLUMES_USED = {"3", "8", "14", "20", "25", "30", "40", "42", "44"}
OLC_HEADING = re.compile(r"^(?:MEMORANDUM|LETTER) OPINION FOR\b", re.M | re.I)


def memo_volumes(out):
    """OLC's bound volumes, each split at its opinions' headings, as v2 split its five."""
    pool = Pool(out, "memo-volumes")
    page = fetch("https://www.justice.gov/olc/op-by-vol.html", delay=3.0).decode("utf-8", "replace")
    vols = re.findall(r'href="(/media/\d+/dl)\?inline"[^>]*>\s*Volume\s+(\w+)', page)
    for link, vol in vols:
        key = f"olc-volume-{vol}"
        if vol in OLC_VOLUMES_USED or pool.has(key):
            continue
        try:
            text = pdf_to_text(fetch("https://www.justice.gov" + link + "?inline", delay=3.0))
        except Exception as e:  # noqa: BLE001
            print(f"  skip volume {vol}: {e}", file=sys.stderr)
            continue
        cuts = [m.start() for m in OLC_HEADING.finditer(text)]
        if len(cuts) < 3:
            # A scanned volume, OCR'd: its opinions carry no such heading, so it is cut
            # into pieces of about 40 KB at a paragraph break after a full stop.
            cuts = [0]
            for m in re.finditer(r"\.\n\n", text):
                if m.end() - cuts[-1] >= 40_000:
                    cuts.append(m.end())
        pieces = [text[a:b] for a, b in zip(cuts, cuts[1:] + [len(text)])]
        n = 0
        for i, piece in enumerate(pieces):
            if text_layer_ok(piece):
                doc_id = f"olc-v{vol}-{i + 1:03d}"
                if pool.add(doc_id, "memo", "https://www.justice.gov" + link, piece,
                            frac("olc:" + doc_id), volume=vol):
                    n += 1
        pool.mark(key)
        print(f"  volume {vol}: {n} opinions", file=sys.stderr, flush=True)


def memos(out, pages=80):
    pool = Pool(out, "memos")
    for page in range(pages):
        url = "https://www.justice.gov/olc/opinions" + (f"?page={page}" if page else "")
        try:
            listing = fetch(url, delay=3.0).decode("utf-8", "replace")
        except Exception as e:  # noqa: BLE001
            print(f"  justice.gov stopped serving the listing at page {page}: {e}", file=sys.stderr)
            return
        links = sorted(set(re.findall(r'href="(/olc/media/\d+/dl)[^"]*"', listing)))
        if not links:
            return
        for link in links:
            doc_id = "olc-" + link.split("/")[3]
            if pool.has(doc_id):
                continue
            try:
                body = fetch("https://www.justice.gov" + link, delay=3.0)
                m = re.search(rb"http-equiv=\"refresh\" content=\"0;url='([^']+)'", body)
                if m and not body.startswith(b"%PDF"):
                    body = fetch(m.group(1).decode(), delay=3.0)
                if not body.startswith(b"%PDF"):
                    continue
                text = pdf_to_text(body)
            except Exception as e:  # noqa: BLE001
                print(f"  skip {link}: {e}", file=sys.stderr)
                continue
            if text_layer_ok(text):
                pool.add(doc_id, "memo", "https://www.justice.gov" + link, text, frac("olc:" + doc_id))


# ---------------------------------------------------------------------------
# Choosing, linking and recording the corpus
# ---------------------------------------------------------------------------


def records(out):
    """Every pooled document's record, metadata joined, from the part files."""
    recs = {}
    for part in sorted((out / "parts").glob("*.jsonl")):
        if part.name == "opinions-meta.jsonl":
            continue
        for line in part.open():
            if line.strip():
                r = json.loads(line)
                if r.get("genre"):
                    r["_part"] = part.stem
                    recs[r["id"]] = r
    meta = out / "parts" / "opinions-meta.jsonl"
    if meta.exists():
        for line in meta.open():
            m = json.loads(line)
            if m["id"] in recs:
                recs[m["id"]].update({k: v for k, v in m.items() if k != "id"})
    return recs


def finalize(out, manifest_path, exclude=None):
    recs = records(out)
    if exclude:
        # Documents an earlier, unpublished version of this benchmark read, which recite
        # was tuned on: a document, or every document from a docket, named in the file.
        drop = {line.strip() for line in exclude.read_text().splitlines() if line.strip()}
        before = len(recs)
        recs = {k: r for k, r in recs.items()
                if k not in drop and f"docket:{r.get('docket', '')}" not in drop
                and f"part:{r.get('_part', '')}" not in drop}
        print(f"excluded {before - len(recs)} documents an earlier benchmark read", file=sys.stderr)
    chosen = []
    for genre, budget in BUDGET.items():
        total = 0
        for r in sorted((r for r in recs.values() if r["genre"] == genre), key=lambda r: r["h"]):
            if total >= budget:
                break
            chosen.append(r)
            total += r["bytes"]
        print(f"{genre}: {sum(1 for r in chosen if r['genre'] == genre)} documents, "
              f"{total / 1e9:.3f} GB of {budget / 1e9:.2f}", file=sys.stderr)
    docs = out / "docs"
    for r in chosen:
        src = out / "pool" / r["path"]
        dst = docs / r["path"]
        dst.parent.mkdir(parents=True, exist_ok=True)
        if not dst.exists():
            dst.hardlink_to(src)
        r["path"] = "docs/" + r["path"]
        r["split"] = split_of(r["id"])
        r.pop("h", None)
        r.pop("_part", None)
    chosen.sort(key=lambda r: r["id"])
    manifest_path.parent.mkdir(parents=True, exist_ok=True)
    with gzip.open(manifest_path, "wt", encoding="utf-8", compresslevel=9) as f:
        for r in chosen:
            f.write(json.dumps(r, sort_keys=True) + "\n")
    whole = hashlib.sha256("".join(f"{r['id']} {r['sha256']}\n" for r in chosen).encode()).hexdigest()
    total = sum(r["bytes"] for r in chosen)
    opin = sum(r["bytes"] for r in chosen if r["genre"] == "opinion")
    print(f"corpus: {len(chosen)} documents, {total / 1e9:.3f} GB, opinions {opin / total:.1%}; "
          f"sha256 of the listing {whole}", file=sys.stderr)
    (manifest_path.parent / "corpus.sha256").write_text(f"{whole}  {len(chosen)} documents, {total} bytes\n")


# The manifest as committed: sixteen gzip shards by the first hex digit of each id's
# hash, each small enough to read in a diff tool, holding what identifies and checks a
# document and nothing derivable — a document's path is docs/<genre>/<hh>/<id>.txt, and
# an opinion's source is its CourtListener id.
SHARDS = HERE / "gold-v3" / "manifest"
KEEP = {
    "opinion": ("court", "date", "status", "opinion_type", "cluster_id"),
    "rule": ("issue", "kind"),
    "brief": ("docket", "source"),
    "report": ("source", "date"),
    "memo": ("volume", "source"),
}


def doc_path(rec):
    """Where a document lives under OUT, from its genre and id."""
    return f"docs/{rec['genre']}/{hashlib.sha256(rec['id'].encode()).hexdigest()[:2]}/{rec['id']}.txt"


def publish(manifest_path, shards):
    """The full manifest, slimmed and split into the committed shards."""
    shards.mkdir(parents=True, exist_ok=True)
    for old in shards.glob("*.jsonl.gz"):
        old.unlink()
    buckets = {f"{i:x}": [] for i in range(16)}
    with gzip.open(manifest_path, "rt", encoding="utf-8") as f:
        for line in f:
            r = json.loads(line)
            slim = {k: r[k] for k in ("id", "genre", "sha256", "bytes", "split")}
            slim.update({k: r[k] for k in KEEP[r["genre"]] if r.get(k) not in (None, "")})
            buckets[hashlib.sha256(r["id"].encode()).hexdigest()[0]].append(slim)
    for b, recs in buckets.items():
        # mtime=0: the same manifest makes the same bytes, so an unchanged shard is no diff.
        with open(shards / f"{b}.jsonl.gz", "wb") as raw:
            with gzip.GzipFile(fileobj=raw, mode="wb", compresslevel=9, mtime=0) as gz:
                for r in sorted(recs, key=lambda r: r["id"]):
                    gz.write((json.dumps(r, sort_keys=True) + "\n").encode("utf-8"))
    (shards.parent / "corpus.sha256").write_text((manifest_path.parent / "corpus.sha256").read_text()
                                                 if (manifest_path.parent / "corpus.sha256").exists() else "")
    sizes = sorted(p.stat().st_size for p in shards.glob("*.jsonl.gz"))
    print(f"publish: 16 shards in {shards}, {sizes[0] // 1024}-{sizes[-1] // 1024} KB", file=sys.stderr)


def snapshot(out, manifest_path, dest):
    """The corpus's text as the published snapshot: the manifest's sixteen buckets, each a
    gzip of {id, genre, text} lines, so that `rebuild --snapshot` can check every byte."""
    dest.mkdir(parents=True, exist_ok=True)
    handles = {}
    try:
        for i in range(16):
            raw = open(dest / f"{i:x}.jsonl.gz", "wb")
            handles[f"{i:x}"] = (raw, gzip.GzipFile(fileobj=raw, mode="wb", compresslevel=9, mtime=0))
        n = 0
        with gzip.open(manifest_path, "rt", encoding="utf-8") as f:
            for line in sorted(f, key=lambda l: json.loads(l)["id"]):
                r = json.loads(line)
                # Bytes, decoded: read_text would turn a carriage return into a newline,
                # and the document would no longer match its checksum.
                text = (out / r["path"]).read_bytes().decode("utf-8")
                b = hashlib.sha256(r["id"].encode()).hexdigest()[0]
                handles[b][1].write((json.dumps({"id": r["id"], "genre": r["genre"], "text": text},
                                                ensure_ascii=False) + "\n").encode("utf-8"))
                n += 1
    finally:
        for raw, gz in handles.values():
            gz.close()
            raw.close()
    size = sum(p.stat().st_size for p in dest.glob("*.jsonl.gz"))
    print(f"snapshot: {n} documents in 16 shards, {size / 1e9:.2f} GB compressed, in {dest}", file=sys.stderr)


def rebuild(out, shards, snapshot=None):
    """OUT/docs and OUT/manifest.jsonl.gz from the committed shards and a snapshot's text."""
    recs = []
    for p in sorted(shards.glob("*.jsonl.gz")):
        with gzip.open(p, "rt", encoding="utf-8") as f:
            recs += [json.loads(line) for line in f]
    if snapshot is None:
        print("rebuild: pass --snapshot DIR, a local copy of the published snapshot's shards;"
              " rebuilding from the original sources is the fetch steps above, then finalize", file=sys.stderr)
        return 2
    # Shard by shard, so that the text is never all in memory at once.
    by_id = {r["id"]: r for r in recs}
    written = []
    for p in sorted(Path(snapshot).glob("*.jsonl.gz")):
        with gzip.open(p, "rt", encoding="utf-8") as f:
            for line in f:
                d = json.loads(line)
                r = by_id.get(d["id"])
                data = d["text"].encode("utf-8")
                if r is None or hashlib.sha256(data).hexdigest() != r["sha256"]:
                    continue
                r["path"] = doc_path(r)
                dst = out / r["path"]
                dst.parent.mkdir(parents=True, exist_ok=True)
                dst.write_bytes(data)
                written.append(r)
    with gzip.open(out / "manifest.jsonl.gz", "wt", encoding="utf-8") as m:
        for r in sorted(written, key=lambda r: r["id"]):
            m.write(json.dumps(r, sort_keys=True) + "\n")
    bad = len(recs) - len(written)
    print(f"rebuild: {len(recs) - bad} of {len(recs)} documents written and checked", file=sys.stderr)
    return 1 if bad else 0


def verify(out, manifest_path):
    bad = 0
    n = 0
    with gzip.open(manifest_path, "rt", encoding="utf-8") as f:
        for line in f:
            r = json.loads(line)
            n += 1
            p = out / r["path"]
            if not p.exists() or hashlib.sha256(p.read_bytes()).hexdigest() != r["sha256"]:
                bad += 1
                print(f"  wrong or missing: {r['path']}", file=sys.stderr)
    print(f"verify: {n - bad} of {n} documents match the manifest", file=sys.stderr)
    return 1 if bad else 0


def main():
    ap = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    ap.add_argument("out", type=Path)
    ap.add_argument("step", choices=["opinions", "opinion-meta", "rules", "briefs", "reports", "memos",
                                     "memo-volumes", "publish", "snapshot", "rebuild",
                                     "finalize", "verify"])
    ap.add_argument("--raw", type=Path, help="the directory holding the CourtListener dumps")
    ap.add_argument("--snapshot", type=Path,
                    help="rebuild: a local copy of the published snapshot's shards, instead of the sources")
    ap.add_argument("--manifest", type=Path,
                    help="the full manifest (default OUT/manifest.jsonl.gz, which the other tools read)")
    ap.add_argument("--exclude", type=Path,
                    help="finalize: ids to leave out, one a line (`docket:N` for a docket, `part:P` for a step)")
    a = ap.parse_args()
    a.out.mkdir(parents=True, exist_ok=True)
    manifest = a.manifest or a.out / "manifest.jsonl.gz"
    if a.step in ("opinions", "opinion-meta") and not a.raw:
        ap.error("opinions needs --raw DIR, where the dumps of " + DUMP_DATE + " are")
    step = {
        "opinions": lambda: opinions(a.out, a.raw),
        "opinion-meta": lambda: opinion_meta(a.out, a.raw),
        "rules": lambda: rules(a.out),
        "briefs": lambda: briefs(a.out),
        "reports": lambda: reports(a.out),
        "memos": lambda: memos(a.out),
        "memo-volumes": lambda: memo_volumes(a.out),
        "finalize": lambda: finalize(a.out, manifest, a.exclude),
        "verify": lambda: verify(a.out, manifest),
        "publish": lambda: publish(manifest, SHARDS),
        "snapshot": lambda: snapshot(a.out, manifest, a.out / "snapshot"),
        "rebuild": lambda: rebuild(a.out, SHARDS, a.snapshot),
    }[a.step]
    return step() or 0


if __name__ == "__main__":
    sys.exit(main())
