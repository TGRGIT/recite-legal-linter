# Verification against CourtListener

Five rules. They do not read the form of a citation. They ask a database whether the
citation points at an opinion, and whether that opinion is the case the document names.

Read [the index](README.md) first. It gives the glossary, the four manuals, and the five
steps that validate any rule.

## What these five rules have in common

**No manual states any of them.** Every rule-number table below is four em dashes.
`--list-rules` prints "CourtListener" where a rule number would go, because the authority is
a database rather than a book.

**They are off unless you supply a key.** recite sends nothing anywhere until you set
`COURT_LISTENER_API_KEY`. `--offline` skips the lookup for one run even with the key set.

```bash
export COURT_LISTENER_API_KEY=…
recite brief.docx
```

**They do not apply to the McGill schema.** CourtListener's corpus is American. It holds no
Canadian court, and the Free Law Project's reporter table reads `S.C.R.` as a variant of
South Carolina Reports, so a Canadian citation would not merely fail to verify — it would
verify against the wrong thing.

**What is sent is not your document.** recite sends one line per distinct citation, in the
form `volume reporter page`, separated by blank lines. The README's "What is sent" section
gives the whole of it. The blank line matters: CourtListener runs the eyecite library over
the text, and eyecite reads two citations to the same reporter on adjacent lines as one.

---

## `lookup-not-found`

**Severity: warning.** Topic: verification — citation not found.

| Manual | Rule number |
|---|---|
| ALWD (8th ed.) | — |
| Bluebook (21st ed.) | — |
| Indigo Book (2d ed.) | — |
| McGill Guide (9th ed.) | — |

**What it reports.** CourtListener knows the reporter and holds no opinion at that volume
and page. Check the volume and the page against the reporter.

**Why the rule is correct.** The rule reports what the database answered. CourtListener
returns status 404 for a citation whose reporter it carries and whose volume and page it
cannot match, and recite reports that answer and nothing more.

**Why this is a warning and not an error.** The database is not complete. An opinion absent
from CourtListener is not proof of a wrong citation. The finding is a prompt to check the
reporter itself.

**How to validate it.**

1. Set the key and lint a citation you know is wrong in the page. recite reports it.

```bash
printf 'Roe v. Wade, 410 U.S. 999 (1973).\n' | recite --stdin
```

2. Lint the correct citation. recite reports nothing.

```bash
printf 'Roe v. Wade, 410 U.S. 113 (1973).\n' | recite --stdin
```

3. Run either command with `--offline`. recite reports nothing, because no lookup runs.
4. Look the citation up on courtlistener.com yourself and compare the answer.

The rule code is in [`crates/recite-core/src/lint.rs`](../../crates/recite-core/src/lint.rs),
and the protocol is in [`crates/recite-core/src/lookup/`](../../crates/recite-core/src/lookup/mod.rs).

---

## `lookup-ambiguous`

**Severity: warning.** Topic: verification — citation ambiguous.

| Manual | Rule number |
|---|---|
| ALWD (8th ed.) | — |
| Bluebook (21st ed.) | — |
| Indigo Book (2d ed.) | — |
| McGill Guide (9th ed.) | — |

**What it reports.** CourtListener matched more than one opinion to the citation. The
finding lists the candidates so that you can confirm which one you mean.

**Why the rule is correct.** The rule reports what the database answered. CourtListener
returns status 300 with several clusters, and recite prints them.

Two things produce that answer. The reporter abbreviation can be ambiguous, so the database
expands it to several reporters and finds a case under more than one. A page can also carry
the end of one opinion and the start of another.

**How to validate it.**

1. Set the key and lint a citation whose reporter abbreviation is shared by two reporters.
   recite lists the candidates.
2. Open each candidate on courtlistener.com. Decide which one your proposition rests on.
3. Correct the citation, or make the reporter abbreviation unambiguous.

```bash
printf 'Smith v. Jones, 1 P. 1 (1883).\n' | recite --stdin
```

The rule code is in [`crates/recite-core/src/lint.rs`](../../crates/recite-core/src/lint.rs).

---

## `lookup-reporter-unknown`

**Severity: warning.** Topic: verification — reporter not carried.

| Manual | Rule number |
|---|---|
| ALWD (8th ed.) | — |
| Bluebook (21st ed.) | — |
| Indigo Book (2d ed.) | — |
| McGill Guide (9th ed.) | — |

**What it reports.** CourtListener does not carry the reporter, so it could not verify the
citation. The citation may still be right.

**Why the rule is correct.** The rule reports what the database answered. CourtListener
returns status 400 with an explanation for a reporter it does not carry, and recite prints
the explanation.

**When it stays silent, and when it does not.** recite suppresses this finding wherever its
own `reporter-unknown` rule has **actually reported** the same citation, so the two do not
say the same thing twice. That is not the same as suppressing it wherever recite knows the
reporter. The finding therefore also appears for a reporter recite does not know, whenever
`reporter-unknown` is switched off, excluded by `--only`, or withheld because the citation
lacks the context that rule needs.

**How to validate it.**

1. Add a reporter to your own `recite.toml` under `[[reporters]]`, one that CourtListener
   does not carry. Lint a citation to it with the key set. recite reports this rule and not
   `reporter-unknown`.
2. Switch `reporter-unknown` off and lint a reporter neither knows. recite reports this rule
   alone.

```toml
[severity]
"reporter-unknown" = "off"
```

The rule code is in [`crates/recite-core/src/lint.rs`](../../crates/recite-core/src/lint.rs).

---

## `lookup-year-mismatch`

**Severity: warning.** Topic: verification — year of decision.

| Manual | Rule number |
|---|---|
| ALWD (8th ed.) | — |
| Bluebook (21st ed.) | — |
| Indigo Book (2d ed.) | — |
| McGill Guide (9th ed.) | — |

**What it reports.** CourtListener matched exactly one opinion, and the year it records is
not the year in your parenthetical. The finding names the opinion and gives its filing date,
so that you can correct the parenthetical — or the citation, if it points at the wrong case.

**Why the rule is correct.** The rule compares two dates and reports a difference. It makes
no claim about which is right.

**A limit you must know.** A case is sometimes argued in one year and decided in the next,
and a reported opinion is sometimes amended. The date CourtListener records is the filing
date of the opinion it matched. Read the finding's link before you change a parenthetical.

**How to validate it.**

1. Set the key and lint a citation with a year you know is wrong. recite reports the
   difference and offers the database's year.

```bash
printf 'Roe v. Wade, 410 U.S. 113 (1975).\n' | recite --stdin
```

2. Open the link in the finding. Confirm the filing date on CourtListener.
3. Lint the same citation with the right year. recite reports nothing.

The rule code is in [`crates/recite-core/src/lint.rs`](../../crates/recite-core/src/lint.rs).

---

## `lookup-case-name-mismatch`

**Severity: warning.** Topic: verification — case name.

| Manual | Rule number |
|---|---|
| ALWD (8th ed.) | — |
| Bluebook (21st ed.) | — |
| Indigo Book (2d ed.) | — |
| McGill Guide (9th ed.) | — |

**What it reports.** CourtListener matched exactly one opinion, and the name it records for
that opinion is not the name written before the citation: after the allowances below, one
of the written parties is not found in the record. The finding gives the recorded name and
a link to the opinion.

**Why the rule matters.** `lookup-not-found` reports a citation with nothing at it. It
cannot report the other failure, which is the one that has drawn sanctions: a citation whose
volume and page are real and belong to a different case from the one named. That is what an
invented or misremembered citation usually looks like. Courts have sanctioned filings that
cited cases that do not exist under citations that do; see *Mata v. Avianca, Inc.*, 678
F. Supp. 3d 443 (S.D.N.Y. 2023).

**Why the rule is correct.** The rule compares two names and reports that they differ. It
makes no claim about which is right. The comparison is done on your machine,
from the name the lookup already returned. Nothing more is sent than the citation.

**What the comparison allows for.** The two names follow different conventions, so the rule
allows for all of these before it reports a difference:

* abbreviations: `Bd. of Educ.` is `Board of Education`, and `Comm'n` is `Commission`;
* given names, `et al.`, and any party after the first on each side;
* an acronym for the words it stands for: `NRDC` is `Natural Resources Defense Council`;
* `State`, `People`, `Commonwealth` and the name of a state, which are one public party
  however the manual or the reporter styles it;
* `United States`, `U.S.` and `United States of America`;
* the two parties in either order, because an appeal reverses them;
* a name with one party, such as `In re Smith`, which is looked for on either side.

A word that only says what kind of party this is — `Inc.`, `Corp.`, `Board` — does not make
two names agree on its own.

**A limit you must know.** One party in common is not agreement. `Doe v. Roe` cited to the
page that is `Roe v. Wade` is the case the rule exists for, and `State v. Smith` shares its
first party with every other prosecution in the state, so both parties have to be found.
The cost is that a caption which changed between stages is reported when the decision is
cited under the earlier name — an official substituted in office, so that `Sebelius v.
Hobby Lobby` is `Burwell v. Hobby Lobby Stores` by the time of the decision — and that is
a finding worth reading: the name at the citation is the record's. A name the reporter
prints in a form the comparison cannot read is reported too. Read the finding's link before
you change a name.

**How to validate it.**

1. Set the key and lint a citation whose page belongs to another case. recite reports the
   recorded name.

```bash
printf 'Doe v. Roe, 410 U.S. 113 (1973).\n' | recite --stdin
```

2. Open the link in the finding. Confirm the name on CourtListener.
3. Lint the same citation under its own name, abbreviated as the manual requires. recite
   reports nothing.

```bash
printf 'Roe v. Wade, 410 U.S. 113 (1973).\n' | recite --stdin
```

The rule code is in [`crates/recite-core/src/lint.rs`](../../crates/recite-core/src/lint.rs),
and the comparison is in
[`crates/recite-core/src/lookup/name_matcher.rs`](../../crates/recite-core/src/lookup/name_matcher.rs).
