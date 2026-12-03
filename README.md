# recite

A linter for legal citations. It reads `.docx`, Markdown and plain text, finds the
citations, and checks them against a citation manual, reporting every finding with the
rule it comes from. Four manuals are supported: the **ALWD Guide to Legal Citation**, the
**Bluebook**, the **Indigo Book**, and the **Canadian Guide to Uniform Legal Citation**
(the McGill Guide).

It runs in two places. On the command line, over a directory of briefs. And in a browser
tab, compiled to WebAssembly — the same linter, the same rules, the same findings — so
that a document can be checked without being uploaded anywhere. `web/` is that
application, live at [recite.cooney.be](https://recite.cooney.be);
`docs/ARCHITECTURE.md` is how one linter serves both, and
`docs/rules/` explains every rule it applies.

## Quick start

Get the binary from a
[release](https://github.com/TGRGIT/recite-legal-linter/releases/latest), with cargo, or
from a checkout. [Install](#install) has the other systems and the details.

```bash
# a release, here for Linux on x86_64; aarch64, macOS and Windows are beside it
curl -sSfL https://github.com/TGRGIT/recite-legal-linter/releases/latest/download/recite-x86_64-unknown-linux-musl.tar.gz | tar -xz
# or with a Rust toolchain
cargo install --locked --git https://github.com/TGRGIT/recite-legal-linter recite-cli
# or in a checkout of this repository
make build
```

Then give it a document, or a directory of them:

```
$ recite brief.docx
brief.docx:footnote 1 error[reporter-court-mismatch]  ALWD 19.6(a) — cases — court and date parenthetical
  F.3d does not report decisions of S.D.N.Y. (federal district court)
  | Doe v. Roe, 400 F.3d 100, 105 (S.D.N.Y. 2005)
  note: Decisions of that court appear in F. Supp. 3d, F.R.D., B.R.

brief.docx:footnote 2 warning[reporter-series-year]  ALWD 19.4(a) — cases — reporter series
  F.2d covers 1924–1993; a 2005 decision belongs in F.3d
  | F.2d
  suggestion: "F.3d"

error 1 error, 1 warning in 1 file — 214 citations checked against ALWD Guide to Legal Citation in 31 ms
```

In a GitHub workflow the same findings are annotations on the lines they are about, and
an error fails the check ([Continuous integration](#continuous-integration)):

```yaml
- uses: TGRGIT/recite-legal-linter@v0.1.0
  with:
    paths: briefs
```

## Errors and warnings

The distinction is the point of the tool, so it is drawn narrowly.

**Errors** are citations that cannot be correct as written. A pinpoint page before the
first page of the opinion. A `U.S.C.` title that does not exist. `Id.` with no antecedent.
A district court cited to `F.3d`, which only carries courts of appeals. `vs.` where the
citation form is `v.` These are reported without hedging because there is nothing to
weigh: the citation is wrong.

**Warnings** are deviations from convention, and heuristics that can misfire. A reporter
that is not in the table. `S.Ct.` where the spacing rule gives `S. Ct.` A reporter series
that does not match the year of decision — `F.2d` for a 2005 decision, where `F.3d` is
almost certainly meant, but which of the two the author mistyped is a guess.

Every rule's severity is configurable, so a house style that treats spacing as
non-negotiable can promote it, and one that does not care can switch it off.

## Install

**A release.** Each [release](https://github.com/TGRGIT/recite-legal-linter/releases) carries
`recite` built for five systems:

| System | Archive |
|---|---|
| Linux, x86_64 | `recite-x86_64-unknown-linux-musl.tar.gz` |
| Linux, aarch64 | `recite-aarch64-unknown-linux-musl.tar.gz` |
| macOS, Apple silicon | `recite-aarch64-apple-darwin.tar.gz` |
| macOS, Intel | `recite-x86_64-apple-darwin.tar.gz` |
| Windows, x86_64 | `recite-x86_64-pc-windows-msvc.zip` |

An archive unpacks to one directory, `recite-VERSION-TARGET/`, holding the binary, this
README, `recite.example.toml`, both licences and the third-party notices; put the binary
somewhere on your `PATH`. The Linux binaries are linked statically, so one runs on any
distribution and in any container. The macOS binaries are not notarised: one downloaded
by a browser is quarantined until `xattr -d com.apple.quarantine recite` releases it, and
one fetched with `curl` is not. `SHA256SUMS`, published beside the archives, has the
checksum of each:

```bash
base=https://github.com/TGRGIT/recite-legal-linter/releases/latest/download
curl -sSfLO "$base/recite-x86_64-unknown-linux-musl.tar.gz" -O "$base/SHA256SUMS"
sha256sum --check --ignore-missing SHA256SUMS
```

**With cargo.** The `cargo install --git` line above builds the same binary from this
repository, with Rust 1.85 or later. recite is not published on crates.io, so
`cargo install recite-cli`, without `--git`, does not find it.

**From a checkout.**

```bash
make build      # release binary at target/release/recite
make test       # full suite, including the performance guards
make install    # to /usr/local/bin; PREFIX=$HOME/.local for a user install
make uninstall
```

`make check` runs rustfmt, the docs' link check, clippy, rustdoc, the browser build, the
boundary guard and a compile of the fuzz targets;
[docs/CI.md](docs/CI.md) lists everything CI gates `main` on, and
[docs/ENGINEERING.md](docs/ENGINEERING.md) says which tool holds each rule of the
project and which it still leaves to a reviewer. There are no
runtime dependencies and the reporter, court and rule tables are compiled in. Nothing
leaves the machine unless you set `COURT_LISTENER_API_KEY`, which switches on the
[CourtListener lookup](#verifying-citations-against-courtlistener).

## Usage

```bash
recite brief.docx                      # one file
recite briefs/                         # a directory, recursively
recite --stdin < draft.txt             # a pipe
recite --format json briefs/           # machine-readable
recite --format github briefs/         # CI annotations
recite --schema bluebook brief.docx    # Bluebook rule numbers and defaults
recite --schema indigo brief.docx      # The Indigo Book
recite --schema mcgill factum.docx     # the McGill Guide, for Canadian citations
recite -W brief.docx                   # warnings are failures too
recite --only reporter-court-mismatch briefs/
recite --ignore case-name-abbreviation,court-unknown briefs/
recite --table-of-authorities brief.docx   # the TOA, graded against your forum
recite --citations --format json brief.docx  # every citation, its parts, and what each Id. means
recite --list-rules                    # the whole rule table
recite --explain reporter-series-year  # one rule, with examples
COURT_LISTENER_API_KEY=… recite brief.docx   # also verify each citation exists
COURT_LISTENER_URL=… recite brief.docx # a self-hosted CourtListener
recite --offline brief.docx            # never, even with the key set
RECITE_GOOGLE_TOKEN=… recite 'https://docs.google.com/document/d/…/edit'   # a Google Doc, where it lives ([connect] google = true)
RECITE_MS_TOKEN=… recite 'https://contoso.sharepoint.com/:w:/r/sites/…'     # a Word file in SharePoint ([connect] microsoft = true)
```

Exit codes: `0` no errors, `1` at least one error (or, with `-W`, any warning), `2` the
tool itself failed — a file it could not read, a bad configuration, an unknown rule name,
or a [CourtListener lookup](#verifying-citations-against-courtlistener) that could not
finish. A file that could not be read is named on stderr, counted in the summary line, and
listed under `failures` in JSON output and as an annotation in GitHub output, so a lost
file never reads as a clean one; a lookup that stopped is reported the same way. When the
reader of standard output closes it early, as `recite --list-rules | head` does, recite
stops without a message and exits `141`, the status a shell gives a process a closed pipe
ended. `--only <rule>` switches the rule on even if a schema profile or the
config file had turned it off. Colour follows `NO_COLOR` as well as the terminal.

## Manuals

`--schema` selects the manual. It decides more than which rule numbers are printed: it
selects the reporter and court tables, the conventions the rules read, and which rules
exist at all.

| Schema | Manual | System |
|---|---|---|
| `alwd` (default) | ALWD Guide to Legal Citation (8th ed.) | United States |
| `bluebook` | The Bluebook (21st ed.) | United States |
| `indigo` | The Indigo Book (2d ed.) | United States |
| `mcgill` | Canadian Guide to Uniform Legal Citation (9th ed.) | Canada |

### The manuals disagree, and the rules follow them

The McGill Guide describes a different citation system, not a dialect of the American one,
and recite follows it rather than translating it:

| | United States | Canada |
|---|---|---|
| versus separator | `v.` | `v` |
| the same source again | `Id.` | `ibid` |
| `supra` for a case | forbidden (ALWD 18.4(b)) | correct (McGill 1.4.3) |
| a statutory section | `§ 1983` | `s 745` |
| signal punctuation | `See, e.g.,` | `See e.g.` |
| abbreviations | `S. Ct.`, `Ltd.` | `SCR`, `Ltd` |
| the year of a decision | in the closing parenthetical | at the front, `[2001]` or `(1990)` |
| reporter series | `F.4th` | `DLR (4th)` |

So `Ibid.` is an error under ALWD and correct under McGill, `Id.` is the reverse, and
neither manual's form is ever suggested as a correction under the other.

The Indigo Book implements the same system as the Bluebook, and differs from it where it
says it does: R4.4 makes the order of authorities within a signal discretionary, so
`string-cite-order` is not an Indigo rule; the Indigo Inkling opening R16 blesses closing
up the space R5.2.1 requires after a section symbol, "for writers facing word-count
pressure", so `section-symbol-spacing` is a warning rather than an error; R5.2.3 forbids `et seq.` outright; and R19.1.1 requires the
year of a C.F.R. edition where R16.1.2 makes the U.S.C. year optional.

It also differs by silence. The Indigo Book states no rule on the versus separator and
none on spacing an abbreviation, so those are not Indigo rules either — a rule number was
not invented to cover the gap. Its numbering here is the second edition's, which release
2.0 and its 2023 update share. The 2016 first edition numbers its rules differently, and
seventeen of the numbers used here also exist there meaning something else, so reading
them against it gives a wrong answer rather than no answer.

### The schemas do not contaminate one another

A rule of one manual firing on a document written to another would be worse than no rule
at all, so the separation is enforced in three places and tested in `crates/recite-core/tests/schemas.rs`:

* **the tables.** A schema names a citation *system*, and the system selects the reporter
  and court tables. `S. Ct.` is not in the Canadian table and `DLR (4th)` is not in the
  American one, so neither system can read the other's citations as its own. The court
  classes are disjoint too, so a rule that compares them cannot put a Canadian court in an
  American reporter.
* **the rule set.** Every rule declares which manuals state it. A rule outside that list
  does not exist for the schema: it is absent from `--list-rules`, it cannot fire, `--only`
  cannot resurrect it, and a `[severity]` line that tries to enable it is a configuration
  error naming the manual. `recite --list-rules --schema mcgill` prints 42 rules where
  `--schema alwd` prints 92, and `--explain` declines a rule the named manual is silent
  on rather than printing it under that manual's name.
* **the conventions.** The differences small enough to be a parameter — the versus
  separator, whether abbreviations take periods, which word means "the same source again",
  whether a signal carries commas, whether `supra` may cite a case — are data on the
  schema, read by one rule each, rather than four copies of the rule.

Every corpus in the repository is run under every schema, and no schema may emit a rule
its own manual does not state. That test is a backstop rather than the load-bearing one:
a rule outside a schema's list is set to `off`, and findings that are off are dropped
before they could reach it. The checks that do constrain behaviour are narrower — that
each convention separates, that the two table sets are disjoint, that no finding puts one
manual's vocabulary in another's mouth, and that every rule is exercised by some corpus
under a manual that states it.

## What it checks

95 rules across twelve areas. Eighty-nine are stated by a manual — 86 by the ALWD
Guide, 86 by the Bluebook, 79 by the Indigo Book, 42 by the McGill Guide, and 3 by
McGill alone. The
Canadian set is the smaller partly because the two systems genuinely differ and partly
because coverage is still short: quotations, ellipses and the dates of online sources
are all things the McGill Guide states and recite does not yet check for it. The other
six are not manual rules at all. Five report what CourtListener says about a citation,
and run only when the [lookup](#verifying-citations-against-courtlistener) is switched
on; the sixth reports what the [judicial
hierarchy](#mandatory-or-persuasive-authority) says about it, and runs only once you
name the court you are filing in. `recite --list-rules` prints the table with each rule's
severity and manual reference — as your configuration leaves it, not as shipped;
`--explain <rule>` prints one rule in full, with correct and incorrect examples.

**[`docs/rules/`](docs/rules/README.md) explains every one of the 95 rules**: what it
reports, the rule number under each of the four manuals, why the rule is correct — with
the manual's own words where the manual is free to read, and a named third-party source
where it is not — and the steps that let you check it for yourself.

| Area | Examples |
|---|---|
| Reporters | series against year of decision, volume beyond a closed series, spacing (`S.Ct.` → `S. Ct.`), ordinals (`F.3rd` → `F.3d`), unrecognised reporters, official reporter preferred over `S. Ct.`, U.S. Reports volume against year, nominative reporters for the first ninety U.S. volumes (`5 U.S. (1 Cranch) 137`) |
| Case names | `v.` and its misspellings, missing names, `et al.`, words ALWD abbreviates (plurals included), `U.S.` or `United States of America` as a party, a leading `The`, surname suffixes, local governments abbreviated, italics |
| Pincites | page before the first page of the opinion, spans that run backwards, repetitious digits not dropped from a span, `and` or `&` between non-consecutive pages, `at` in the wrong kind of citation, `p.` before a page, star pages written wrongly, quotations cited without a page |
| Court and date | court omitted where the reporter does not identify it, court named where it does, courts that cannot publish in the cited reporter, unrecognised or misspelled court abbreviations, divisions of federal courts, missing, future and implausible years, exact dates on reported cases and years alone on database citations, a year repeated where the history is from the same year, subsequent history dated before the decision or attributed to a court that does not review the cited one |
| Short forms | `Id.` with no antecedent, `Id.` after a string citation, stale `Id.`, `Ibid.`, `ID.`, `Id., at`, capitalisation, short forms before the full citation, a short form that keeps the case's first page (`617 at 629` → `at 629`), `supra` for a case or statute |
| Signals | punctuation (`See e.g.` → `See, e.g.,`; `E.g.` without its comma), capitalisation at the start of a citation sentence and after a semicolon, unrecognised signals, signal order, order of authorities by court and date |
| Statutes | missing or mis-spaced `§`, `§` where `§§` is needed and `§§` for subdivisions of one section, `et seq.` in place of the actual span, `at` before a section symbol, `U.S.C.` titles that do not exist, code abbreviation form |
| Quotations | fifty-word quotations that must be blocked, unspaced ellipses |
| Structure and typeface | unbalanced parentheses, doubled punctuation, italics for case names, signals, `Id.` and `supra` |
| Canadian citations | the year in square or round brackets according to the reporter, the comma that moves with it, the section symbol where McGill writes `s` |
| Authority (opt-in) | which of your authorities bind the court you are filing in, and which only persuade it |
| Verification (opt-in) | citations that resolve to no opinion in CourtListener, to more than one, to a reporter it does not carry, or to a decision of a different year |

### What counts as a citation

Cases (reported and unreported — `2005 WL 123456, at *3`), statutes and regulations,
`Id.`, `supra`, and internet sources are extracted and checked. Books and law review
articles are recognised so that an `Id.` or `supra` after one has an antecedent, but
nothing about them is checked.

### Rules that need character formatting

`case-name-not-italic`, `signal-not-italic`, `id-not-italic` and `supra-not-italic` are
real ALWD requirements that a plain-text pipeline cannot see. recite reads `.docx`
formatting directly and Markdown emphasis, so these rules work on both. On a `.txt` file
the question is unanswerable and nothing is reported — a draft in plain text never
collects a wall of spurious typeface findings.

## Mandatory or persuasive authority

Every other check in recite asks whether a citation is written correctly. This one asks a
different question: does the cited decision *bind* the court you are filing in, or merely
persuade it? Name your forum and recite answers it for every authority in the document.

```toml
[authority]
court = "9th Cir."
```

```
brief.docx:12:31 warning[authority-persuasive]  judicial hierarchy — authority — precedential weight
  7th Cir. does not bind 9th Cir., so this authority is persuasive only
  | Doe v. Roe, 400 F.3d 100, 105 (7th Cir. 2005)
  note: 7th Cir. is a different circuit from 9th Cir., which it does not bind
```

Citing persuasive authority is perfectly proper — the rule exists so that you know which
of your authorities are which. It is silent until you name a court, because "persuasive"
has no meaning until you say persuasive to whom, and a court recite cannot place in the
hierarchy is a configuration error rather than a silent misreading of the whole document.

### What binds what

| Forum | Bound by |
|---|---|
| Supreme Court of the United States | its own decisions |
| a federal court of appeals | the Supreme Court, and its own circuit |
| a federal district or bankruptcy court | the Supreme Court, and the circuit it sits in |
| a specialised federal court | the Supreme Court, and the court a statute puts over it — the Federal Circuit over the Court of Federal Claims and the Court of International Trade, the Court of Appeals for the Armed Forces over the service criminal-appeals courts |
| a state court of last resort | the Supreme Court on federal questions, and itself |
| a state intermediate appellate court | the Supreme Court on federal questions, and its own state's court of last resort |
| a state trial court | the above, and its own state's intermediate appellate courts |

Three consequences are worth stating because they surprise people. A federal court of
appeals does not bind a state court, **even a state court inside that circuit**: a state
court answers to the Supreme Court and to no other federal court. A federal district court
binds nobody, not even itself. And a decision of one circuit is only persuasive in
another — except where a circuit has adopted another court's decisions as its own, as the
Fifth and Eleventh both did with the former Fifth Circuit, and as the Federal Circuit did
with the Court of Claims and the C.C.P.A.

### Where it depends on the question

Some relationships bind on one class of question and not another, and a linter cannot read
a proposition to tell which. Those are reported as **conditional** rather than forced into
one of the other two:

* **The Supreme Court binds a state court on questions of federal law.** On that state's
  own law the state's court of last resort is final.
* **Under *Erie*, a federal court is bound by the court of last resort of the state whose
  law it applies** — and which state that is comes from the forum's choice-of-law rules,
  not from geography, so a federal court in California routinely applies New York or
  Delaware law. Every state's high court is therefore conditional authority in every
  federal court. An intermediate state decision is conditional too, on the weaker footing
  that a federal court follows it unless convinced the high court would hold otherwise.
* **The Federal Circuit's exclusive subjects, chiefly patent, reach every district
  court**, whatever circuit it sits in.
* **Texas and Oklahoma each have two courts of last resort**, split between civil and
  criminal. Neither reviews the other, so neither binds the other.
* **In Texas, Ohio and Louisiana an intermediate court binds only the trial courts of its
  own appellate district.** Most states make it statewide.

### Where states differ, the table says so

Two questions have no national answer, so they are data rather than code, in
[`crates/recite-core/src/data/courts.toml`](crates/recite-core/src/data/courts.toml) alongside everything else:

| Key | What it settles |
|---|---|
| `prior_panels_bind` | whether a published intermediate decision binds that court's later panels. Michigan, Wisconsin and North Carolina say yes; California, Illinois and New York say no |
| `inter_binds_statewide` | whether an intermediate court binds every trial court in the state, or only its own appellate district |
| `appeals_to` | the court a statute puts over a specialised federal court |
| `adopted_by` | a court that took this one's decisions over as its own binding precedent |
| `subject` | which half of a split court of last resort this is |

If your jurisdiction answers one of these differently, correct it with `[[courts]]` the
same way you correct anything else.

### The table of authorities

```bash
recite --table-of-authorities brief.docx     # or --toa
```

```
TABLE OF AUTHORITIES
brief.docx — authority as it stands in 9th Cir.

Cases
  Alpha v. Beta, 100 F. Supp. 2d 1 (N.D. Cal. 2000)  Persuasive   paragraph 3
  Doe v. Roe, 400 F.3d 100 (7th Cir. 2005)           Persuasive   paragraph 2
  Gamma v. Delta, 5 Cal. 5th 1 (Cal. 2018)           Conditional  paragraph 3
  Roe v. Wade, 410 U.S. 113 (1973)                   Mandatory    paragraph 1
  Smith v. Jones, 300 F.3d 1 (9th Cir. 2002)         Mandatory    paragraph 2

Statutes and Regulations
  17 C.F.R. § 240.10b-5                                           paragraph 4
  42 U.S.C. § 1983                                                paragraph 4

7 authorities. Of the 5 whose court is known: 2 bind 9th Cir., 1 binds it on some questions, 2 are persuasive only.
```

Cases are alphabetised by name, statutes by code and section. An entry is rebuilt from the
citation's parts rather than quoted, so it carries no pincite and no signal, and every
citation of one authority — including its short forms — folds into a single row. The one
part quoted is a code's publication parenthetical, which is printed as written:
`Mass. Gen. Laws Ann. ch. 272, § 53 (West 2026)`, not the year alone. A section cited to
two publications, `(West 2026)` and `(LexisNexis 2026)`, is two rows, as one cited to
two years always was. Without `[authority] court` the table prints without the middle
column. `--format json` gives the same table as data.

The web application shows the same table beside the document, under **Authorities**.
There, each `Id.` and `supra` is also listed under the authority it refers to: an `Id.`
under whatever the citation before it names, and a `supra` under the earlier source whose
name it repeats. Pick any place in the table and the document highlights every citation
of that authority. Where the reference is ambiguous, such as an `Id.` after a string
citation, it is not listed under any authority.

Pick the court under **Settings → Court the document is going to** and the page grades
each authority as the command line does with `[authority] court`. Every mandatory entry
also shows the chain of courts that makes it binding, running from the court that decided
the case down to yours: `U.S.` hears appeals from `9th Cir.`, which hears appeals from
`N.D. Cal.`. The JSON table carries the same chain as `chain`. Each court is marked with a
generated monogram, not its seal. A seal is the court's own insignia, and next to a
claim about that court's authority it would look like the court endorsing the claim.

**The locations are not page numbers.** recite never paginates anything: a `.docx` has no
page breaks until something lays it out, and Markdown has no pages at all. The column
names what recite can actually see — the paragraph, the footnote, the line. That is enough
to find the citation again, and it is not a substitute for the page numbers a court rule
asks for.

### What it cannot know

Whether a decision is still good law, whether the proposition is holding or dictum,
whether an intermediate decision has been depublished, and which body of law a sentence
rests on. The classification is of *courts*, and it is only as good as the court the
citation names: where the reporter alone identifies the court recite uses that, but a
citation naming a court it cannot place is left ungraded rather than guessed at. The
hierarchy encoded is the American one, so these checks do not exist under the McGill
Guide.

The place each court occupies — the state it belongs to, the circuit a district sits in —
is in [`crates/recite-core/src/data/courts.toml`](crates/recite-core/src/data/courts.toml) like everything else, cross-checked
against [courts-db](https://github.com/freelawproject/courts-db); the circuits themselves
are the composition 28 U.S.C. § 41 fixes. The pre-1912 circuit courts — `C.C.D. Mass.` and
its like — were trial courts, not the courts of appeals their abbreviations resemble, and
are deliberately left unplaced rather than graded as binding.

## Verifying citations against CourtListener

Everything above checks a citation's *form*. With an API key from
[CourtListener](https://www.courtlistener.com/help/api/rest/citation-lookup/), recite
also checks that each citation points at an opinion. Set the key in the environment and
run as usual:

```bash
export COURT_LISTENER_API_KEY=…
recite brief.docx
```

```
brief.docx:footnote 7 warning[lookup-not-found]  CourtListener — verification — citation not found
  CourtListener has no opinion at 410 U.S. 999
  | Doe v. Roe, 410 U.S. 999 (1973)
  note: Either the volume or the page is mistyped, or the opinion is not in CourtListener's database; check it against the reporter.

brief.docx:footnote 9 warning[lookup-year-mismatch]  CourtListener — verification — year of decision
  400 F.3d 100 was decided in 2004 according to CourtListener, not 2005
  | 2005
  suggestion: "2004"
  note: Doe v. Roe, decided 2004-12-30: https://www.courtlistener.com/opinion/…/doe-v-roe/

warning 0 errors, 2 warnings in 1 file — 214 citations checked against ALWD Guide to Legal Citation in 1841 ms
note: CourtListener: verified 37 citations in 1620 ms — 34 found, 2 not found, 1 ambiguous, 0 unverifiable
```

### What is sent

Each distinct full case citation — volume, reporter and page, with the reporter in the
table's own spelling — once. A case cited ten times is one entry. Nothing else leaves the
machine: not the document, not the case names, not the surrounding text.

These are **not** sent, because CourtListener answers for American reported decisions and
would answer misleadingly for the rest:

| Not sent | Why |
|---|---|
| `Id.`, `supra`, and short forms (`410 U.S. at 166`) | no first page to look up |
| unpublished decisions cited to a database (`2005 WL 123456`, `2010 U.S. Dist. LEXIS 4321`) | CourtListener's table carries `WL` and `LEXIS`, so a decision it lacks comes back as "not found" — reporting every correctly cited unpublished decision as missing |
| public domain citations (`2019 OK 39`) and Canadian neutral citations (`2001 SCC 1`) | these name a court, not a reporter |
| statutes, regulations, and secondary sources | the endpoint is for case law |

### What comes back

Five rules, with the usual configurable severities:

| Rule | CourtListener said |
|---|---|
| `lookup-not-found` | the reporter is known, but nothing is at that volume and page |
| `lookup-ambiguous` | more than one opinion is at that citation; the candidates are listed |
| `lookup-reporter-unknown` | it does not carry the reporter. Silent where recite's own `reporter-unknown` has already said so, which leaves the case that matters: a reporter *your* `[[reporters]]` adds and CourtListener has never heard of |
| `lookup-year-mismatch` | one opinion, decided in a different year from the parenthetical. The finding points at the year as the document writes it and suggests the recorded one. A filing date CourtListener marks as approximate is never used to contradict an author |
| `lookup-case-name-mismatch` | one opinion, and the name it records is not the name written before the citation. This is what an invented citation looks like: the volume and page are real and belong to another case, so `lookup-not-found` cannot see it. The comparison is done on the machine from the name the lookup already returned, so nothing more is sent; it allows for abbreviations, given names, `et al.`, acronyms, the parties in either order, and `State`, `People` or `Ohio` for the same public party, and reports a name only when one of its parties is not found in the record |

These are not manual rules, so they print `CourtListener` where the ALWD, Bluebook or
Indigo number would go, and they do not exist under the McGill Guide at all — a Canadian
document is not checked against an American database. All four default to warnings: the
database is large but not complete, so a miss is a reason to check the reporter, not
proof.

### Throttling, and what happens when it fails

CourtListener limits both the citations it will check and the requests it will accept, so
citations go out in batches of up to 200 rather than one request each. When it refuses a
request it says how long to wait, in a `Retry-After` header, a `wait_until` timestamp, or
the prose of its own message; recite reads all three, says on stderr that it is waiting,
and gives up once the waits reach `max_wait_ms` (three minutes by default). A refusal
that does not say how long to wait stops the run rather than starting a sequence of blind
sleeps.

A lookup that stops — a rejected key, a network error, a wait longer than the budget — is
a tool error. The offline findings are still printed, **the answers that did arrive are
still applied**, the summary line says how far it got, and the exit code is 2, so a run
that verified half its citations can never read as a clean one.

### Where the key may be sent

The key is read only from the environment, never from a config file, and never appears in
output. `[lookup] url` may only name CourtListener itself; to point recite at a
self-hosted instance, set `COURT_LISTENER_URL`, which reaches it through the same trusted
channel as the key. A `recite.toml` naming another host is refused rather than obeyed,
because [config discovery](#configuration) walks *up* from each input file, so that file
can arrive inside a repository you are merely linting. Plain HTTP is refused for anywhere
but loopback, and a redirect is never followed with the credential attached.

`--offline` skips the lookup for one run; `[lookup] enabled = false` keeps a project
offline on a machine that has the key, and is honoured per file, so one project's opt-out
survives a run that also covers a project which wants the lookup.

## Reading from Google Drive and Microsoft 365

**Both sources are off by default**, each behind its own flag in `recite.toml`:

```toml
[connect]
google = true       # Google Drive and Google Docs links
microsoft = true    # OneDrive and SharePoint links
```

With a source off, a link to it is a failure that names the setting, and nothing is
contacted. Reaching a document store is something a project opts into, not something
recite does because a token happens to be in the environment.

Once switched on, a `PATH` may be a link to a document or a folder in Google Drive, OneDrive or SharePoint,
in any of the shapes those sites hand out — a Google Docs link, a Drive `file/d/…` or
`folders/…` link, a SharePoint `:w:/r/sites/…` sharing link, a OneDrive personal-site
path, a `1drv.ms` short link. recite fetches the document and lints it here, exactly as
it would a file; a folder is walked like a directory, `.docx`, `.md` and `.txt` inside it
and nothing else. A Google Doc is fetched as the Word document Google exports — footnotes,
italics and suggested edits (as tracked changes) intact — so the same rules see the same
things.

```bash
export RECITE_GOOGLE_TOKEN="$(gcloud auth print-access-token)"
recite 'https://drive.google.com/drive/folders/0AB…' --format github

export RECITE_MS_TOKEN="$(az account get-access-token --resource https://graph.microsoft.com --query accessToken -o tsv)"
recite 'https://contoso.sharepoint.com/sites/Litigation/Shared Documents/Matter 123/Brief.docx' -W
```

**Tokens come from the environment and nowhere else.** `RECITE_GOOGLE_TOKEN` and
`RECITE_MS_TOKEN` hold an access token from the tools an organisation already runs and
audits — `gcloud`, `az` — and recite does not implement a sign-in of its own. A token is
never read from `recite.toml`, for the reason the CourtListener key never is: a config
file can arrive inside a repository you are merely linting. The token goes to the
provider's own API host and nowhere else — never to the `*.sharepoint.com` host a Graph
download redirects to (that URL is pre-authenticated and needs nothing), never across a
redirect, never to another host a link or an answer names — and that rule is decided in
`crates/recite-connect` and tested there, without a socket, once for both hosts.

A document that could not be fetched — no access, not found, a token that has expired, a
Google Sheet where a document was expected, a file over `[general] max_file_size` (checked
against the listing, before a byte is downloaded) — is a `Failure` beside the reports,
named in the summary, listed under `failures` in JSON, and exits `2`, exactly as an
unreadable file does. A run that fetched half a folder never reads as a clean run over
all of it. Each fetched document's report carries a `provenance`: the source, a link back,
the revision fetched, when it was last changed and when it was fetched, so a report can be
tied to the version of the brief it is a report of.

A remote document is governed by the configuration `--config` names or the nearest
`recite.toml` above the working directory, as standard input is. `[connect]` may choose
among the providers' own clouds and nothing else — `microsoft_graph =
"https://graph.microsoft.us"` for GCC High, say — because the host it names is where your
token goes, and a `recite.toml` can arrive with a repository you are merely linting. Any
other host, a test double included, is named with `RECITE_GOOGLE_API_URL` or
`RECITE_MS_GRAPH_URL` beside the token; those must be `https`, or plain `http` on
loopback. An error never prints a URL's query, which is where a SharePoint download URL
carries its credential.

The browser application offers the same three sources through one picker — one search
across all of them, one browse view — where a deployment has switched a provider on with
`CONNECT_GOOGLE` or `CONNECT_MICROSOFT` and bound its OAuth client;
see `web/README.md`. There the document travels from the provider's API straight into the
tab, and recite's server sees the sign-in exchange and never the document.

## `.docx`

The WordprocessingML parts are read directly; there is no conversion step, so character
formatting survives.

* **Footnotes are read in reference order**, immediately after the paragraph that cites
  them — notes cited from inside other notes included — because that is the order a reader
  meets them, which is what the `Id.` and `supra` proximity rules depend on. They are
  numbered as the reader sees them, not by the file's internal ids. The notes part is
  parsed as XML, so quoting style, attribute spacing and comments cannot lose a note.
* Body paragraphs, footnotes, endnotes and tables are read by default; headers, footers
  and comments are off, because they repeat.
* Italic, underline, bold and small caps are resolved through `w:rStyle` and `w:pStyle`
  chains in `styles.xml`, including the default paragraph style, with toggle properties
  combined the way Word combines them (an italic character style inside an italic
  paragraph style prints upright). Revision history inside a style is ignored.
* Tracked changes — insertions, deletions and moves, of runs, paragraph marks, table
  rows and cells — are read as accepted by default, or as rejected on request; the choice
  applies to footnote references and to the notes they point at. Hidden text, whether
  formatted directly or through a style, is not read.
* Field instruction text is ignored; tabs and breaks become spaces; symbol-font characters
  such as `§` are mapped; text boxes and drawings are skipped rather than spliced into the
  prose. Elements are matched by local name, so a part that binds the WordprocessingML
  namespace to another prefix reads the same, and UTF-16 parts are decoded.
* Malformed archives, missing parts, XML that never closes, invalid UTF-8 and compression
  bombs produce an error, never a panic. The uncompressed size is checked before anything
  is read.

## Configuration

Everything is TOML. `recite` uses `--config <file>` for every input if given; otherwise
each input file uses the nearest `recite.toml` or `.recite.toml` walking up from that
file, so one run over several directories checks each under its own house style.

`document_type` matters more than it looks. The manuals give court filings and academic
footnotes their own conventions — ALWD 9.2(e) lets a brief close up reporter abbreviations
(`F.Supp.3d`), and 19.2(a)(2) sets a full citation's case name in ordinary type in an
academic footnote — so the wrong setting makes the spacing and typeface rules fire on
every citation in the document.
[`recite.example.toml`](recite.example.toml) documents every option; the common ones:

```toml
[general]
schema = "alwd"                 # or "bluebook"
document_type = "practice"      # or "court", "academic"

[docx]
include_footnotes = true
tracked_changes = "accept"      # or "reject"

[options]
series_year_tolerance = 1       # reporters publish behind the decisions they carry
id_max_block_gap = 5            # how far Id. may reach back
block_quote_word_threshold = 50

[lookup]
enabled = true                  # CourtListener, when COURT_LISTENER_API_KEY is set
max_wait_ms = 180000            # how long to wait out its sixty-a-minute throttle

[severity]
"reporter-series-year" = "error"    # promote a warning
"case-name-abbreviation" = "off"    # or switch a rule off entirely
```

### Where the reporter, court and code tables come from

Three kinds of table, kept apart on purpose.

[`crates/recite-core/src/data/reporters.toml`](crates/recite-core/src/data/reporters.toml) and
[`crates/recite-core/src/data/courts.toml`](crates/recite-core/src/data/courts.toml) are written by hand against ALWD Appendix 1
and Appendix 4. Every entry carries the metadata the rules reason over — which classes of
court report to a reporter, which of two parallel reporters the guide prefers, what the
final volume of a closed series is, whether an intermediate court's published decisions
bind its own later panels. 201 reporter series and 327 courts, and the rules trust all of
it.

[`crates/recite-core/src/data/codes.toml`](crates/recite-core/src/data/codes.toml) is
ALWD Appendix 1's "Statutory compilations" tables and Chapter 30's model codes: 106
abbreviations across 60 jurisdictions, each carrying whether the code addresses its
sections through a chapter, title or article, which publishers the appendix names for it,
and which source the appendix stars as official. It is what lets recite read
`Mass. Gen. Laws Ann. ch. 272, § 53 (West 2026)` and `Model Penal Code § 250.2(1)(a)
(A.L.I. 1962)` at all — before it, only the two federal codes were recognised.

The appendix marks a required space inside an abbreviation with a red triangle, a mark of
typography rather than a character, so the spacing of every abbreviation was set under
ALWD 9.2(b) and checked against the printed page: `Mass. Gen. Laws Ann.`, never
`Mass.Gen.LawsAnn.` **A code missing or misspelt in that table makes recite quieter, never wronger**:
the citation is left unparsed and no rule fires on it, exactly as every state citation was
before the table existed.

[`crates/recite-core/src/data/reporters_flp.toml`](crates/recite-core/src/data/reporters_flp.toml) and
[`crates/recite-core/src/data/courts_flp.toml`](crates/recite-core/src/data/courts_flp.toml) are generated by
[`tools/flp_import.py`](tools/flp_import.py) from the Free Law Project's
[reporters-db](https://github.com/freelawproject/reporters-db) and
[courts-db](https://github.com/freelawproject/courts-db). They add 850 reporters and 62
courts the appendices do not carry, plus 1,484 variant spellings — 324 of them for
reporters the curated table already has: `Atl. Rep.` for `A.`, `Sup. Ct. Rep.` for
`S. Ct.`, `U.S.R.` for `U.S.`, the names a reporter picked up over a century of being
cited. Spellings that differ only in punctuation need no table at all; `AD2d` and `A.D.2d`
already reduce to the same key. A spelling two reporters share is admitted for neither:
`Pac.` is the Pacific Reporter and `Pa.C.` is Pennsylvania Commonwealth, and once the
periods are folded away recite cannot tell them apart.

Every imported entry is marked `curated = false`, and that flag is load-bearing.
reporters-db records that a reporter exists and how it is spelled; it does not record
which courts report to it, which manual prefers it, or when it really began — the start
date is a placeholder on a great many entries. So an imported reporter is **recognised but
not judged**: the citation becomes visible to the scanner, which is what stops
`126 A.L.R. 1121` being reported as an unknown reporter and what lets the typeface, short
form and case name rules run over the line at all, while every rule that would have to
guess at appendix metadata stays silent. recite does not tell you how to spell a reporter
nobody has checked against the appendix.

A handful of very short abbreviations are admitted by name against measured evidence —
`C.B.`, `O.O.` and its second and third series — each counted across the same 43,865
opinions and each a citation essentially every time it appears. `tools/flp_import.py`
records the count and the precision beside each one, and records why `O.S.` is not among
them: it is the Ohio State Reports and also the Oklahoma Statutes, and `68 O.S. 2358` is
shaped exactly like a volume and a page. The rest of the import is deliberately narrower
than the databases. Lexis and Westlaw identifiers are
not reporters — `2009 Mich. App. LEXIS 1229` is an unreported decision, which recite already
scans as one. Bankruptcy courts are left out because recite derives them from the court
the `Bankr.` prefix names. State trial courts are left out because a brief does not cite
them: importing all 431 resolved seven more parentheticals across 6,187 opinions and more
than doubled the court alternation. And an abbreviation that is an ordinary English word,
or that folds onto a spelling of a curated reporter — `Pa. C.` collides with `Pac.`, which
a hundred times more opinions use for the Pacific Reporter — is refused outright.

To bring an imported reporter under the full rule set, move it into `reporters.toml` with
its Appendix 1 metadata filled in.

The import is reproducible:

```bash
python3 tools/flp_import.py \
    --reporters-db path/to/reporters_db/data --reporters-db-version 3.2.66 \
    --courts-db    path/to/courts_db/data    --courts-db-version    0.10.27
```

The versions are recorded in the generated files, and CI checks that a fresh run
reproduces what is checked in, so the data and the generator cannot drift apart.

Both databases are BSD-2-Clause; see [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md),
which `recite --licenses` also prints.

### Extending the reporter and court tables

Neither table will have everything. Add whatever your jurisdiction uses:

```toml
[[reporters]]
abbrev = "Wn.2d"
name = "Washington Reports, Second Series"
family = "wn"                   # groups series, so recite can suggest the next one
series = 2
start = 1939
court_classes = ["state-high"]
implies_court = "Wash."         # naming this court in the parenthetical is redundant

[[courts]]
abbrev = "Wash. Ct. App. Div. 1"
name = "Washington Court of Appeals, Division One"
class = "state-inter"
```

An entry with the same abbreviation as a built-in replaces it. Entries are validated when
the config is read — an unknown court class, a series whose end precedes its start, or an
`[options]` value outside its permitted range is a configuration error, not a silent
source of wrong findings.

### Tested against each manual's own examples

`crates/recite-core/tests/data/indigo.toml` and `crates/recite-core/tests/data/mcgill.toml` hold citations for the Indigo
Book and the McGill Guide, from the manual or from the court and law-library guides that
follow it, each pinned to the exact set of rules it must produce, and each carrying the
verdict its manual gives it. That verdict is what makes a `gap` note mean anything:
without it there is nothing for the expectation to be measured against, and a note can
neither be earned nor go stale. `crates/recite-core/tests/schemas.rs` runs them, and adds the
cross-contamination suite described above.

Where a manual's own printed example breaks the manual's own rule — the Indigo Book prints
`U.S. v. Murphy` against its R11.5.8, and `Playboy Enterprises` unabbreviated against its
R11.3.1 — the entry carries a `gap` note saying so.

### Tested against an original suite of ALWD rule examples

`crates/recite-core/tests/data/rule_examples.toml` is an original suite, written for recite from
public sources — decisions on CourtListener, the United States Code and the Code of
Federal Regulations, the Free Law Project's reporter and court tables, and the Indigo
Book. Each entry names the ALWD rule it exercises and the verdict that rule gives it — the
form to follow, or the form to avoid — and none is a manual's own example.
`crates/recite-core/tests/rule_examples.rs` asserts recite's exact output on every one, in both
directions:

```
verdict = "correct"   expect = []    recite agrees with the rule
verdict = "correct"   expect != []   a false positive recite still has; `gap` says why
verdict = "incorrect" expect != []   recite catches what the rule rejects
verdict = "incorrect" expect = []    a false negative; `gap` says why
```

Pinning both directions means a gap that closes silently fails the build too. A gap
nobody has to update the note for is a gap nobody has read. `crates/recite-core/tests/data/corpus.toml`
carries the same contract for hand-written cases, about half of them correct citations
that must stay silent.

A court's `name` is not decoration. ALWD 19.6(a) wants the abbreviation from Appendix 1
or 4 in the parenthetical, so a writer who spells the court out has made a citation
error, not used an unknown court. recite abbreviates what it finds — with the
Appendix 4(C) word list in `crates/recite-core/src/data/courts.toml`, and against the `name` of every table
entry — and reports `court-abbreviation-form` with the abbreviation to use:

```
(Ohio Court of Appeals 2019)   ->  "Ohio Court of Appeals" should be written "Ohio Ct. App."
(Supreme Court of Ohio 2019)   ->  "Supreme Court of Ohio" should be written "Ohio"
```

Rewriting only ever produces a suggestion: the result has to land on an abbreviation
already in the table, so a phrase that merely looks court-shaped resolves to nothing.
Should two entries share a `name`, recite reports the court as unrecognised rather than
choosing between them.

### Correcting the rule mapping

Every finding names a rule in the manual. The ALWD numbers were checked against the text
of the guide. The chapters that govern these rules are:

| | |
|---|---|
| Ch. 2 citation placement | Ch. 12 page numbers |
| Ch. 3 signals | Ch. 13 sections and paragraphs |
| Ch. 4 order of cited authorities | Ch. 18 full and short citation formats |
| Ch. 6 quotations | Ch. 19 cases |
| Ch. 7 omissions and alterations | Ch. 21 statutory codes and session laws |
| Ch. 8 typeface | Ch. 25 administrative and executive materials |
| Ch. 9 abbreviations | Ch. 38 internet sites and social media |
| Ch. 11 numbers | |

Every number, and every entry in the reporter, court and case-name tables, was checked
against the text of the **eighth** edition (Chapters 2–39 and Appendices 1–7). The eighth
edition renumbers the guide from end to end, so none of these numbers hold for the
seventh — which, on Case Western Reserve's ALWD guide for that edition, calls cases
Rule 12, statutes Rule 14, short forms Rule 11, typeface Rule 1 and signals Rules 35–36.

Where the guide contradicts itself — a county party it abbreviates against its own
19.2(j), say — recite takes one side, and the rule's page under `docs/rules/` says which
and why.
Editions renumber, so **check any number against the edition you use before relying on
it in correspondence**, and correct what differs:

```toml
[schema_rules]
"reporter-series-year" = "R12.4(c)"
```

Two things make this cheap. `recite --list-rules --format json` dumps the whole
mapping in one pass for review. And every finding also prints an edition-independent
topic — `cases — reporter series`, `statutes — section symbol` — which identifies the rule
even if the number is off. The Bluebook numbers are given for the 21st edition.

## Continuous integration

On GitHub, the Action at the root of this repository is a step. It fetches the release
of recite it was published with, built for the runner it is on, checks the download
against that release's `SHA256SUMS`, and runs `recite --format github`:

```yaml
- uses: actions/checkout@v7
- uses: TGRGIT/recite-legal-linter@v0.1.0
  with:
    paths: |
      briefs
      memos/Opening Brief.docx
    schema: bluebook
    warnings-as-errors: true
    args: --ignore court-unknown
```

| Input | Default | |
|---|---|---|
| `paths` | `.` | Files and directories, one to a line, so a name may have a space in it |
| `schema` | | `alwd`, `bluebook`, `indigo` or `mcgill`. Empty leaves it to each file's `recite.toml` |
| `warnings-as-errors` | `false` | `true` is `recite -W`: a warning fails the step too |
| `args` | | Anything else `recite` takes, split on white space |
| `version` | | Empty is the release the Action was published with. `latest` is the newest; `0.1.0` is that one; `source` builds the Action's own checkout with cargo, on a runner that has a Rust toolchain |

The step's result is recite's [exit status](#usage), which it also gives as the output
`status`: it passes at `0` and fails at `1` or `2`, so an error in a brief stops the
merge and so does a brief that could not be read. Releases are built for Linux and macOS
runners on x86_64 and aarch64, and for Windows on x86_64; anywhere else, `version:
source`. Set `COURT_LISTENER_API_KEY` in the job's `env` to switch on the
[lookup](#verifying-citations-against-courtlistener); nothing leaves the runner without
it.

Anywhere else it is one command:

```yaml
- run: recite --format github --schema alwd briefs/
```

`--format github` emits `::error file=…,line=…,col=…` annotations, with property values
escaped the way the runner requires. `--format json` gives the full report — findings,
per-file statistics and timings, and any files that could not be read — for anything else.

## Architecture

One core, which is the whole linter, and the adapters that give it a world to run in.

```
crates/recite-core     the linter: no clock, no filesystem, no sockets, no threads
  catalog.rs           rule identity, default severity, manual rule numbers
  config/              TOML configuration: the file's shape, and its validation
  data/                reporter and court tables (TOML), and the patterns derived from them
  source/              document readers: docx, markdown, plain — all producing one model
  parse/               citation extraction: patterns, then bounded expansion
  rules/               one module per area, each emitting findings tagged with a rule id
  authority.rs         mandatory and persuasive authority: the judicial hierarchy
  table_of_authorities.rs  the table of authorities
  apply.rs             turning suggestions into edits, and edits into a rewritten document
  lookup/              the CourtListener protocol, and the two ports that send it
  report.rs            human, JSON and GitHub output
crates/recite-connect  Google Drive and Microsoft 365: which link is which document, what
                       to ask and in what order, what came back, where a token may go —
                       the protocol, shared by both hosts, with the socket left to each
crates/recite-cli      the terminal: files, the clock, a thread pool, an HTTP client
crates/recite-wasm     the browser: the same linter, in the visitor's tab
crates/recite-pdf      a PDF reader, its own module so a .docx visitor never fetches it
crates/recite-reading  the JSON between those two
web/                   the site, and the Cloudflare Worker that serves it
```

The core runs in a browser tab, which is what shapes the boundary: it may not read a
clock, open a file, open a socket or start a thread, because on
`wasm32-unknown-unknown` all four **compile** and then panic when called. What it needs
from the world it is given — the year as a value, bytes as `&[u8]`, somewhere to send a
citation as a trait. `docs/ARCHITECTURE.md` is the full account, including what was
deliberately not built.

Detection is regex-first, as recommended. An alternation built from the reporter table
finds `volume reporter page` triples precisely — it knows `F. Supp. 2d` from `F. Supp.`
from `F.`, and tolerates the spacing and ordinal variants writers actually produce, which
is how the spacing and ordinal rules can report what was written *and* what it should be.
Everything around the anchor — case name, pincite, court-and-date parenthetical, trailing
parentheticals — is recovered by bounded expansion rather than one enormous pattern, which
keeps each step testable in isolation.

The rule catalog, the reporter table and the court table are all data. Adding a rule is a
catalog entry, an id constant, and a function; correcting a reporter's dates is a one-line
edit that a law librarian can make without touching Rust.

## Testing

```bash
make test        # the whole workspace, release — the performance guards need it
make check       # rustfmt, the docs' links, clippy, rustdoc, the browser target, the
                 # boundary guard, and the fuzz targets compiling
make bench       # criterion throughput benchmarks
make perf        # the same shapes, timed in headless Chromium — the browser's own numbers
```

CI runs the same and more — the benchmarks against the base commit, `cargo deny`, the
compiled module's import list — behind one `gate` check that `main` requires;
[docs/CI.md](docs/CI.md) has the whole list.

* **`crates/recite-core/tests/data/corpus.toml`** is the behavioural contract: 463 inputs, each with the
  *exact* set of rules it must produce. Roughly half are correct ALWD citations that must
  stay silent — parallel citations with pincites, subsequent history, Delaware Chancery
  opinions, law review footnotes, unreported decisions with star pages, `As noted supra`
  — so a rule that grows a false positive fails the build. Every numeric threshold is
  pinned from both sides. Companion tests assert that every rule in the catalog is
  exercised by the corpus, and that each rule's own `--explain` examples behave the way
  they are documented to: the counter-example must trigger it, the positive example must
  not.
* **Property tests** (`proptest`) assert the invariants over generated citation soup and
  arbitrary Unicode: linting never panics, every diagnostic span is a valid in-bounds
  slice that matches its reported snippet, output is sorted and deterministic, surrounding
  prose does not change what is found, and plain text never produces a typeface finding.
  The docx reader is fuzzed with arbitrary bytes and, separately, with arbitrary
  WordprocessingML inside a valid archive, so the parser and the tracked-change state
  machine are actually reached.
* **The CourtListener lookup** is tested twice. The protocol — batching, throttle
  arithmetic, keeping the answers that arrived before a failure, refusing to follow a
  redirect — is unit-tested against a scripted `CitationSource` and a `Clock` that
  records being asked to wait instead of waiting, so a rate-limit test costs microseconds
  rather than a real second. The command line end to end is tested in
  `crates/recite-cli/tests/cli.rs` against a stand-in HTTP server on a loopback port that answers as the real API does: the wire format and
  batching, deduplication, the key header, which citations are withheld, both throttle
  shapes and a refusal that explains nothing, a rejected key, a partial run, a config
  file trying to redirect the credential, a dead server and one that never answers —
  none of it touching the network. The shared test helpers strip
  `COURT_LISTENER_API_KEY` and the proxy variables from every run, so the suite cannot
  go online on a machine that has followed the instructions above. The catalog marks the
  five lookup rules with `source = "courtlistener"`, and the offline corpus and
  catalog-example suites skip them.
* **`crates/recite-core/tests/docx.rs`** builds its fixtures programmatically rather than checking in opaque
  binaries, and includes truncated XML, unbalanced XML, 5,000-deep nesting, an entity-bomb
  declaration, invalid UTF-8, a non-zip, a missing `document.xml`, and an archive over the
  size limit.
* **`crates/recite-core/tests/performance.rs`** asserts throughput floors set at roughly ten times measured
  cost — close enough to notice an order-of-magnitude regression — and, more importantly,
  *scaling*: eight times the input must not take twenty times as long, for citation-dense
  text, for one enormous paragraph, for Markdown delimiters, and for a document whose every
  line carries a finding. These caught three real quadratic bugs — every citation re-scanning its paragraph to find the clause boundary,
  overlap resolution comparing each candidate against every hit kept so far, and Markdown
  emphasis pairing scanning every earlier delimiter for each closer. The first two made
  one long paragraph roughly a thousand times slower than the same text split up; the
  third made 480 KB of stray asterisks take seven seconds. All three are now linear, and
  the tests fail if any comes back.

Measured on an M-series laptop, release build: ~250 MiB/s on prose, ~10 MiB/s on
synthetic text where every paragraph carries a citation (denser than any real brief), and
a 4,000-paragraph `.docx` in about 50 ms. The CLI lints files in parallel.

## Limitations

Worth knowing before you rely on it:

* **Verification is opt-in and shallow.** Without `COURT_LISTENER_API_KEY`, recite checks
  a citation's *form* and its internal consistency only. With it, CourtListener says
  whether an opinion sits at that citation, when it was decided and what it is called —
  not that the pincite says what you claim, or that the decision has not been
  overruled. Unpublished decisions cited to Westlaw or Lexis are not checked
  at all.
* **Secondary sources are recognised, not checked.** Books and articles are extracted only
  far enough to serve as antecedents for `Id.` and `supra`; their own form is not
  reviewed.
* **Prior and subsequent history is checked for its shape, not its truth.** recite
  reports history that runs backwards in time and history attributed to a court that
  does not review the cited one; it cannot tell you that a decision *has* been reversed,
  or that the history given is complete.
* **State practice varies.** The court and reporter tables encode the general rules; local
  rules that differ are handled by extending the tables in configuration.
* **An imported reporter is recognised, not judged.** The 850 reporters and 62 courts
  taken from the Free Law Project databases make their citations visible to every rule
  that reads the text, but the rules that read appendix metadata — reporter-court
  mismatch, reporter series and year, the spelling of the abbreviation, the form of the
  date — say nothing about them. A citation to one of those reporters gets less checking
  than a citation to `F.3d`, not more.
* **`case-name-missing` and the short-form rules are heuristics.** They read the text
  before a citation to find a case name, and unusual party names can defeat that.
* **A search result from Google Drive shows no folder path.** Drive names a file's
  parents by id alone, and resolving each would be a request per row; the picker shows
  the source and the file, and the path once you browse to it. Graph's results carry
  their path. Recite's own `Entry` shape allows for both.
* **A citation in prose can still be read as one.** `The 3 Ill. 4 defendants were
  unavailable` is a volume, a reporter and a page as far as the scanner is concerned.
  A citation whose reporter is not in the tables has to show a case name or a year before
  it is believed; one whose reporter is curated does not, because the abbreviation is
  evidence enough nearly everywhere else.
* **The Canadian coverage is thinner than the rule count suggests**, and in four places
  thin enough to report a correct citation as wrong. `reporters_ca.toml` gives each
  reporter one bracket form for the whole of its life, but the Supreme Court Reports, the
  Exchequer Court Reports, the Dominion Law Reports, the Western Weekly Reports, the
  Ontario Reports and the Canadian Criminal Cases each changed from volume-numbered to
  year-organised part-way through — so `(1910) 12 Ex CR 1` is reported and the offered
  rewrite would make it wrong. A reporter the Canadian table does not hold yields no
  citation at all rather than `reporter-unknown`, because the Canadian scanner has no
  generic volume-reporter-page fallback, and the table is missing several live series. A
  round-bracketed leading year hides the case name, so the case-name rules are silent on
  `Name (1990), 74 DLR (4th) 321 (Ont CA)` — the standard form for every volume-numbered
  reporter. An unrecognised neutral-citation court identifier is reported as an unknown
  reporter rather than an unknown court. Until those are fixed, read a Canadian run with
  more suspicion than an American one.

## Licence

Licensed under either of [Apache License 2.0](LICENSE-APACHE) or
[MIT licence](LICENSE-MIT) at your option.

Two of the reference tables are generated from the Free Law Project's reporters-db and
courts-db, which are BSD-2-Clause; their notices are reproduced in
[THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md) and printed by `recite --licenses`.

Unless you explicitly state otherwise, any contribution intentionally submitted for
inclusion in the work by you, as defined in the Apache-2.0 licence, shall be dual licensed
as above, without any additional terms or conditions.
