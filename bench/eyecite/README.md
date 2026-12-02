# recite against eyecite

A benchmark of recite's citation extraction (`recite --citations`) against
[eyecite](https://github.com/freelawproject/eyecite) 2.7.8: how many citations each tool
finds, how well it reads them, how it ties short forms to their authority, and how fast it
runs. It is built entirely from public-domain text, so the corpus, the gold standard and
the excerpts it is made of can all be redistributed. The results are drawn as a poster,
`poster-v3.html`, by `make_poster_v3.py`.

## The corpus

302,018 documents and 5.35 GB of plain text. Every document is either a judicial opinion
or a work of the United States government, which 17 U.S.C. § 105 puts in the public
domain:

| genre | source | documents | text |
|---|---|---:|---:|
| court opinions | CourtListener's bulk opinions dump of 2026-09-30, sampled by a hash of each opinion's id | 250,282 | 3.90 GB |
| Federal Register documents | govinfo's bulk XML, 2000–2025, sampled by a hash of each issue's date | 36,993 | 750 MB |
| CRS reports | EveryCRSReport's mirror of the Congressional Research Service's reports | 10,845 | 550 MB |
| briefs of the United States | the Solicitor General's filings on supremecourt.gov dockets, October Terms 2017–2025 | 3,286 | 130 MB |
| OLC opinions | the Office of Legal Counsel's opinions on justice.gov | 612 | 24 MB |

Opinions are held to about three bytes in four, so that the kinds of writing a brief-writer's
linter meets are not drowned out. `build_corpus_v3.py` fetches and chooses the documents
(its docstring says how each source is sampled), politely: one request a second to a host
at most, with a User-Agent that names this project.

`gold-v3/manifest/` lists every document in sixteen gzip shards — its id, genre, size,
sha256 and split, and where it came from: an opinion's court, date and CourtListener
cluster, a Federal Register document's issue, a brief's docket and URL, a report's or an
OLC opinion's URL — and `gold-v3/corpus.sha256` is a checksum of the whole. The text itself is published as a frozen snapshot, the Hugging Face dataset
[`ferguscooney/recite-bench-v3`](https://huggingface.co/datasets/ferguscooney/recite-bench-v3);
`build_corpus_v3.py OUT rebuild --snapshot DIR` rebuilds the corpus from it and checks
every document against the manifest.

Every document is in the development split or the test split by a hash of its id (40%
test). Nothing was tuned on the test split, and its errors were not read.

## What is measured

**Against a gold standard**, on 5,527 documents drawn from the corpus in 30 strata —
opinions by court (the Supreme Court, federal appellate, federal trial, state highest,
other state) and era (before 1950, 1950–1999, 2000–2014, 2015 on), Federal Register
documents by decade, and one stratum each for briefs, reports and OLC opinions — so that
the smaller genres and the older opinions have enough citations to say something about.
The test split holds 2,315 of them and 62,153 gold citations:

| | recite P | R | F1 | eyecite P | R | F1 | gold |
|---|---:|---:|---:|---:|---:|---:|---:|
| all citations | 0.997 | 0.964 | **0.980** | 0.987 | 0.933 | 0.959 | 62,153 |
| cases | 1.000 | 0.974 | 0.987 | 0.999 | 0.980 | **0.989** | 45,529 |
| statutes & regulations | 0.998 | 0.908 | **0.951** | 0.985 | 0.714 | 0.828 | 6,384 |
| books & journals | 0.969 | 0.772 | **0.859** | 0.995 | 0.342 | 0.509 | 754 |
| Id. | 0.991 | 0.983 | **0.987** | 0.996 | 0.893 | 0.942 | 7,523 |
| supra | 0.955 | 0.910 | **0.932** | 0.753 | 0.994 | 0.856 | 1,853 |
| web addresses | 0.944 | 0.927 | **0.936** | – | 0 | – | 110 |

By genre, F1 over every citation: court opinions 0.983 against 0.972; briefs 0.979
against 0.829; OLC opinions 0.951 against 0.854; CRS reports 0.909 against 0.778; Federal
Register documents 0.832 against 0.566. Federal Register documents are where both tools
miss most: recite finds 72% of their citations. The poster has the parts of each citation
(volume, reporter, page, pinpoint, year, name; title and section) and short-form
resolution: recite ties 73.1% of short forms to the right authority, eyecite 53.7%.

**Over the whole corpus**, without a gold standard: whether either tool fails on any
document (neither did: recite never panicked or timed out, and eyecite raised on none),
how often the two read the same citation as the same authority, and how fast each runs.
recite took 316 seconds on one thread for all 5.35 GB, 16.9 MB/s; eyecite took 15,700
core-seconds, 0.34 MB/s a core. That was one laptop, and indicative only: recite's time
includes starting, reading every file and writing its JSON, and eyecite's is the time
inside the library, handed text already in memory. `throughput.py` (below) is the
controlled comparison.

A third measure was planned — recall against the Caselaw Access Project's own `cites_to`
links, as a reference from outside — and is not in this release.

## How the gold standard was made

The gold standard is pooled and blind. Both tools were run over the 5,527 documents and
aligned (`align.py`), and `make_items.py` turned the result into 20,874 regions to
adjudicate: every place the two disagreed (15,174), a random sample of the places they
agreed (2,500) and of the parts they read there (2,500), web addresses only one tool
found (300), and 400 passages to be read whole, which is what measures the citations
neither tool found. `make_resolve.py` drew 1,000 short forms — `Id.`, short case
citations and `supra` — to be tied to their authority. Each excerpt was annotated with
the region marked and nothing else: never either tool's output.

**The annotators were Claude agents**, not people, each given `GUIDELINES.md`, a batch
of about a hundred excerpts, and the brief in `gold-v3/BRIEFS.md`. No person checked the
annotations item by item. Every region was read twice, by two readers working
independently on batches cut in different orders:

* The two readings named the same citations, of the same kinds, in 93.6% of regions, and
  agreed on whether a region held a citation at all with Cohen's κ = 0.949. Counting the
  parts too — volume, reporter and page; title, code and section — they agreed on 19,023
  regions (91.1%).
* The other 1,851 went to a third reader, as blind as the first two. It sided with the
  first reading on 757 and with the second on 704; on 390 it gave an answer of its own,
  which stands.
* The short forms were read the same way: 907 of 1,000 agreed, the third reader settled
  79, and 14 were three-way.

The rest of the gold is the 124,111 places where both tools found the same citation, as
the same authority, and no region was annotated; the sample of agreements says how often
that is wrong. Three choices touch the scoring:

* 71 disputes sat in excerpts with a phone number or an email address outside `.gov`, and
  were not annotated (`items/withheld.json`); neither tool is credited or charged there.
* A citation an annotator found but whose text cannot be placed in the excerpt is left out
  of the gold. Three are, each holding a stray control character (a mis-decoded dash
  inside a U.S. Code section) that its readers left out.
* A region annotated as a running header is excluded, and so are web addresses one tool
  alone found outside the sample.

`gold-v3/` holds all of it:

| path | holds |
|---|---|
| `manifest/`, `corpus.sha256` | the whole corpus: every document, and a checksum of all of them |
| `documents.jsonl` | the 5,527 gold documents and the stratum of each |
| `items/`, `resolve/` | the regions annotated and the short forms tied, with their excerpts |
| `passes/{a,b,c}/`, `passes/{ra,rb,rc}/` | every reader's answers, batch by batch |
| `out/` | the gold, merged from the readings by `merge_passes.py`, and each reader's own answers (`~1`, `~2`) |
| `BRIEFS.md` | what the readers were told |
| `results/` | `score.py --json` on each split, how each item was settled, the whole-corpus run |

The JSON-lines files are kept gzipped, and split into numbered shards where one would be
large, by `pack.py`; `goldfiles.py` reads them packed or plain, and every script here reads
through it.

## Files

| file | does |
|---|---|
| `build_corpus_v3.py` | fetches, chooses, verifies and publishes the corpus, and rebuilds it from the snapshot |
| `build_corpus.py` | the text extraction `build_corpus_v3.py` uses |
| `run_all.py` | both tools over the whole corpus, shard by shard: failures, throughput, agreement |
| `select_gold.py` | chooses the gold documents, stratum by stratum, or rebuilds them from `documents.jsonl` |
| `run_eyecite.py` | runs eyecite over a corpus, with `--clean` and `--tokenizer hyperscan` |
| `align.py` | reduces both tools' output to one record shape and aligns them |
| `make_items.py`, `make_resolve.py` | the items to adjudicate and the short forms to tie |
| `make_batches.py` | cuts the items into blind batches, one per reader |
| `GUIDELINES.md` | the annotators' definition of a citation |
| `merge_passes.py` | the gold from the readings, and what is left for a third reader |
| `score.py` | scores both tools against the gold; `--split dev\|test\|all`, `--json` |
| `new_disputes.py` | the regions a changed tool disagrees on that no annotation covers |
| `errors.py` | samples a tool's false positives or misses, with their context; the development split unless told otherwise, and the test split's are not for reading |
| `make_poster_v3.py` | draws `poster-v3.html` from `gold-v3/results/` |
| `build_gold_v3.sh` | the steps from a fetched corpus to the batches, in order |
| `build_bulk.py`, `throughput.py`, `calibrate.sh` | the controlled throughput comparison |

## Running it

```sh
pip install eyecite==2.7.8 hyperscan huggingface_hub
cargo build --release -p recite-cli        # recite, at the commit to be measured

# The corpus, from the snapshot (or fetch it from the sources: build_corpus_v3.py --help).
huggingface-cli download ferguscooney/recite-bench-v3 --repo-type dataset --local-dir /data/snapshot
python3 -I build_corpus_v3.py /data/corpus rebuild --snapshot /data/snapshot

# The gold documents, both tools over them, and the score.
python3 -I select_gold.py /data/corpus - /data/gold-corpus --list gold-v3/documents.jsonl
recite --citations -f json --no-config --offline /data/gold-corpus/docs > recite.json
python3 -I run_eyecite.py /data/gold-corpus eyecite.jsonl --clean --tokenizer hyperscan
python3 -I align.py /data/gold-corpus recite.json eyecite.jsonl aligned.json
python3 -I score.py /data/gold-corpus gold-v3 recite.json eyecite.jsonl --aligned aligned.json --split test

# The whole corpus, and the poster.
python3 -I run_all.py /data/corpus /data/whole --recite "$(which recite)" --workers 6 --machine "..."
cp /data/whole/summary.json gold-v3/results/whole.json
python3 -I make_poster_v3.py gold-v3 poster-v3.html
```

Run anything that reads downloaded data with `python3 -I`. With the recite the benchmark
was released with, `score.py` reproduces `gold-v3/results/score-test.json` byte for byte.

**Scoring a changed tool.** The gold was annotated from one run of each tool. A changed
recite finds citations, or reads them differently, in places nobody annotated, and
scoring it against the old agreements would charge it for every correct change. Run
`new_disputes.py` on the new run's items, annotate what it lists the same way (blind, two
readers, a third where they differ), and only then score. Look for what to fix on the
development split alone.

## Throughput

The whole-corpus run says how fast each tool is on one machine as it happens to be
loaded. The controlled comparison streams CourtListener's bulk opinions into gzip shards
of a gigabyte each and times both tools on them, one boot at a time:

```sh
curl -s https://com-courtlistener-storage.s3-us-west-2.amazonaws.com/bulk-data/opinions-2026-09-30.csv.bz2 \
  | lbzip2 -dc | python3 build_bulk.py /data/bulk --target-gb 20
./calibrate.sh /data/bulk RUNS_DIR "$(which recite)" "$(which python3)"   # on every new boot
python3 throughput.py recite  /data/bulk RUNS_DIR/throughput.jsonl --shards 0 --jobs 1,2,4 --modes citations,lint
python3 throughput.py eyecite /data/bulk RUNS_DIR/throughput.jsonl --shards 0 --workers 1 --tokenizer hyperscan
```

## Notes on fairness

* eyecite is scored with `clean_text(..., ["all_whitespace"])`, which its documentation
  recommends for text extracted from PDFs and which scores better here than raw text, and
  with its hyperscan tokenizer.
* eyecite's law citations name their parts after the law: a C.F.R. title is `chapter`,
  the Statutes at Large and the Federal Register have `volume` and `page`, a public law
  has `number`. `align.py` reads them all; reading only `title` and `section` made
  eyecite look far worse on statute fields than it is.
* Two tools agree on a case citation when they resolve it to the same reporter, not when
  they spell it the same: recite reports `Sup.Ct.` and eyecite the edition it matched,
  `S. Ct.`.
* Field accuracy for statutes, case names, years and pinpoints is counted only on
  adjudicated gold, never on agreements whose fields were copied from one tool.
* Web addresses: eyecite does not look for them, and is scored as finding none.
* `throughput.py` reads a child's peak memory from `/proc/PID/status` (`VmHWM`) while it
  runs. `ru_maxrss` from `wait4` folds the spawning process's own peak into the child's
  at `exec`, so a child of a large Python process reports the parent's memory. eyecite's
  is each worker's own `VmHWM`, summed: each holds its own copy of the library.
* eyecite 2.7.8 raises on some real opinions: when an `Id.` follows a citation it read
  with no page, such as a forthcoming article, `resolve_citations` calls `.isdigit()` on
  `None`. `throughput.py` and `run_all.py` count and name such a document and keep what
  eyecite extracted, as a caller of the library would have to. No document in the v3
  corpus did it.

