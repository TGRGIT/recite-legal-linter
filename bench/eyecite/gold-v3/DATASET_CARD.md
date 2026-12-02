---
pretty_name: recite benchmark v3
language:
- en
license: other
license_name: public-domain
license_link: https://www.law.cornell.edu/uscode/text/17/105
size_categories:
- 100K<n<1M
task_categories:
- token-classification
tags:
- legal
- citations
- court-opinions
- public-domain
configs:
- config_name: default
  data_files: "*.jsonl.gz"
---

# recite benchmark v3

The text of the corpus behind the third benchmark of
[recite](https://github.com/TGRGIT/recite-legal-linter), a linter for legal citations,
against [eyecite](https://github.com/freelawproject/eyecite): 302,018 documents and
5.35 GB of plain text, every one a judicial opinion or a work of the United States
government. It is published so that the benchmark can be run again on exactly the same
text; the gold standard, the scores and the scripts are in the recite repository, under
`bench/eyecite/`.

## What is in it

| genre | source | documents | text |
|---|---|---:|---:|
| `opinion` | CourtListener's bulk opinions dump of 2026-09-30, sampled by a hash of each opinion's id | 250,282 | 3.90 GB |
| `rule` | Federal Register documents, 2000–2025, from govinfo's bulk XML | 36,993 | 750 MB |
| `report` | Congressional Research Service reports, from EveryCRSReport's mirror | 10,845 | 550 MB |
| `brief` | the Solicitor General's filings in the Supreme Court, October Terms 2017–2025 | 3,286 | 130 MB |
| `memo` | opinions of the Office of Legal Counsel, from justice.gov | 612 | 24 MB |

Sixteen gzip files, `0.jsonl.gz` to `f.jsonl.gz`, each a document a line:

```json
{"id": "...", "genre": "opinion", "text": "..."}
```

A document is in the file named by the first hex digit of the sha256 of its id. Its text
is exactly what the benchmark read: extracted from the source's HTML, XML or PDF, as
UTF-8, and not otherwise cleaned. Some documents carry the faults of their sources, such
as text a PDF extractor ran together or a character mis-decoded at the source.

The manifest, in the recite repository at `bench/eyecite/gold-v3/manifest/`, gives every
document's size, sha256, split (development or test, by a hash of its id: 40% test) and
where it came from — an opinion's court, date and CourtListener cluster, a Federal
Register document's issue, a brief's docket and URL, a report's or an OLC opinion's URL —
and `bench/eyecite/gold-v3/corpus.sha256` is a checksum of the whole:

```
1713aef38acbd2308bce44199b622f43684f7b3d974c627259b2d992582c9ed4  302018 documents, 5354653141 bytes
```

`build_corpus_v3.py OUT rebuild --snapshot DIR` rebuilds the corpus from a download of
this dataset and checks every document against the manifest.

## Why it can be shared

Judicial opinions are not subject to copyright, and works of the United States
government are in the public domain under 17 U.S.C. § 105. The briefs are the Solicitor
General's, the reports the Congressional Research Service's and the memoranda the Office
of Legal Counsel's, all prepared by federal officers and employees in their official
duties; the Federal Register documents are the agencies' own rules, proposed rules and
notices, and presidential documents. The opinions reach this corpus through
CourtListener, a project of the Free Law Project, which publishes them in bulk.
Documents are as their sources published them: court opinions and briefs name parties,
judges and lawyers, as the public record does.

## Using it

It was made to measure citation extraction, and its gold standard is in the recite
repository: 20,874 regions of 5,527 of these documents, each read twice — and a third
time where the two readings differed — by Claude agents working blind, plus 1,000 short
forms tied to their authority. Nothing in recite was tuned on the test split.

```sh
huggingface-cli download ferguscooney/recite-bench-v3 --repo-type dataset --local-dir snapshot
```

```python
from datasets import load_dataset
ds = load_dataset("ferguscooney/recite-bench-v3", split="train")
```
