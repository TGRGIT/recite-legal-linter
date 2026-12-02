# Reporters

Thirteen rules. They read the reporter in a case citation: its abbreviation, its series,
its volume, and the choice of reporter itself.

Read [the index](README.md) first. It gives the glossary, the four manuals, and the five
steps that validate any rule.

**Warning.** The Indigo Book numbers below are second-edition numbers. The copy at
`law.resource.org` is the first edition, which numbers its rules R1 to R21. None of the
numbers below exist in it. The index explains this.

---

## `reporter-unknown`

**Severity: warning.** Topic: cases — reporter abbreviation.

| Manual | Rule number |
|---|---|
| ALWD (8th ed.) | 19.4(a) |
| Bluebook (21st ed.) | R10.3.2, T1 |
| Indigo Book (2d ed.) | R11.6.2, T1, T3 |
| McGill Guide (9th ed.) | 3.7.2, App C |

**What it reports.** recite reads the reporter abbreviation in a case citation. No reporter
table that recite ships for this manual holds that abbreviation. Correct the spelling, or
add the reporter under `[[reporters]]` in `recite.toml`. A reporter that recite knows under
another name gets `reporter-nonstandard-name` instead.

**Why the rule is correct.** A reporter abbreviation is not free text. ALWD 19.4(a) sends
the writer to the guide's own tables: Chart 19.2 for the reporters cited most often, and,
for any other reporter, the listing for its jurisdiction in Appendix 1(A) or 1(B).

The head note of Appendix 1 says what those tables hold. Under each court they list the
reporters that usually publish its opinions, with each reporter's abbreviation and the
years it covers. An abbreviation in no table is an abbreviation the
manual does not give. The Indigo Book states the same thing at R11.6.2: "Federal and state
jurisdictions are listed in Table T1 (federal cases) and Table T3 (state cases), including
the reporters where their cases are published."

This project has no copy of the Bluebook, and the numbers R10.3.2 and T1 are not verified
against the 21st edition. The Bluebook guide of the Moakley Law Library at Suffolk
University names Rule 10.3.2 for reporter abbreviations. It adds that the Bluebook holds no
separate table of abbreviations, so the reader consults Table 1.

This project has no copy of the McGill Guide either. Thomson Reuters publishes the ninth
edition's table of contents, which gives 3.7.2 the heading "Reporter". A University of New
Brunswick law library handout names Appendix C as the McGill list of reporter
abbreviations. That handout is for the eighth edition. Both sources confirm the heading at
the number, not the words of the rule.

**A limit you must know.** recite ships two American reporter tables: a curated one from
ALWD Appendix 1, and the Free Law Project's `reporters-db` beside it. Under the Canadian
schema the scanner reads only the known-reporter table. An unrecognised Canadian reporter
therefore yields no citation at all, and no finding. Every gap in the Canadian table is a
silent gap, not a warning.

**How to validate it.**

1. Read ALWD 19.4(a) and the head note of Appendix 1. Confirm that the appendix holds the
   abbreviations and their coverage dates.
2. Read Indigo R11.6.2. Confirm that it sends the reader to Table T1 and Table T3.
3. Run the counter-example. recite reports the reporter.
4. Run the positive example. recite reports nothing.
5. Put an invented Canadian reporter under `--schema mcgill`. recite reports nothing, and
   the summary line says that it checked no citations.

```bash
printf 'Roe v. Wade, 410 Zq. Rptr. 113 (1973)\n' | recite --stdin --only reporter-unknown
printf 'Roe v. Wade, 410 U.S. 113 (1973)\n' | recite --stdin --only reporter-unknown
```

The rule code is in [`crates/recite-core/src/rules/reporter.rs`](../../crates/recite-core/src/rules/reporter.rs)
and [`crates/recite-core/src/lint.rs`](../../crates/recite-core/src/lint.rs).

---

## `reporter-spacing`

**Severity: warning.** Topic: abbreviations — spacing.

| Manual | Rule number |
|---|---|
| ALWD (8th ed.) | 9.2(a)-(c), 9.2(e) |
| Bluebook (21st ed.) | R6.1(a), B6 |
| Indigo Book (2d ed.) | — |
| McGill Guide (9th ed.) | 3.7, App C |

**What it reports.** The reporter abbreviation carries a space that the table does not give
it, or omits a space that the table gives it. recite offers the table's own spelling as a
suggestion. Write the abbreviation as the table gives it.

**Why the rule is correct.** Three ALWD rules together fix the spaces. Rule 9.2(a) states
the general form: a space separates two abbreviations that stand side by side, except where
both abbreviate their words to a single letter.

Rule 9.2(b) closes up consecutive single letters. Rule 9.2(c) treats an ordinal contraction
as a single letter, and its examples are `S.W.2d`, `L. Ed. 2d` and `A.L.R.3d`. The three
rules produce the forms recite enforces: `S. Ct.`, `F. Supp. 2d`, `N.E.2d`.

Rule 9.2(e) is the exception. In a document filed with a court, it lets the writer close
up the spaces in a reporter's abbreviation to save room. recite switches the
rule off when `[general] document_type = "court"` stands in the configuration file.

This project has no copy of the Bluebook. Dionne E. Anthon's *The Bluebook Uncovered*
(2020), written for the 21st edition, states that Rule 6.1(a) forbids a space between
adjacent single capitals, and that it counts a numeral or an ordinal as a single capital.
The same book states that Bluepages Rule B6 "allows, but does not require" the closing of
those spaces in reporter names. The Indigo Book records the same change, and dates it to
2020.

The Indigo Book row holds an em dash. The second edition states no abbreviation-spacing
rule of its own, so recite does not report the rule under that schema.

**A limit you must know.** Under the Canadian schema this rule also reports a period that
Appendix C does not give. recite reports `S.C.R.` and offers `SCR`. The note it prints with
that finding names American examples, `S.W.2d` and `F. Supp.`, which do not apply in
Canada. The McGill rule number 3.7 is the chapter heading "Printed Reporter". Whether the
spacing rule sits at 3.7 or at 3.9 is an open question.

**How to validate it.**

1. Read ALWD 9.2(a), 9.2(b) and 9.2(c). Confirm the three parts of the form.
2. Read ALWD 9.2(e). Confirm that it permits the closed form in a court filing only.
3. Run the counter-examples. recite reports both.
4. Run the positive examples. recite reports nothing.
5. Put `[general] document_type = "court"` in a `recite.toml` beside the file. recite
   reports nothing.
6. Ask for the rule under `--schema indigo`. recite refuses, because the Indigo Book does
   not state it.

```bash
printf "Doe v. Roe, 300 F.App'x 1 (9th Cir. 2008)\n" | recite --stdin --only reporter-spacing
printf 'Smith v. Jones, 100 F. Supp. 2d 1 (D. Mass. 2000)\n' | recite --stdin --only reporter-spacing
```

The rule code is in [`crates/recite-core/src/rules/reporter.rs`](../../crates/recite-core/src/rules/reporter.rs).

---

## `reporter-nonstandard-name`

**Severity: warning.** Topic: cases — reporter abbreviation.

| Manual | Rule number |
|---|---|
| ALWD (8th ed.) | 9.1(a), App 1 |
| Bluebook (21st ed.) | R10.3.2, T1 |
| Indigo Book (2d ed.) | R11.6.2, T1, T3 |
| McGill Guide (9th ed.) | 3.7.2, App C |

**What it reports.** The abbreviation names a reporter that recite knows, but it is not the
abbreviation the manual's table gives. `Atl. Rep.` and `A.` are the same reporter. recite
offers the table's abbreviation. Write that one.

**Why the rule is correct.** ALWD 9.1(a) states the action in terms. A writer who meets an
old or non-standard abbreviation in a source finds the abbreviation the appendices give
today for the same thing, and writes that one instead.

The other names are a fact about the world, not a rule of a manual. The Atlantic Reporter
was printed as `Atl. Rep.` and as `At. Rep.`. The Supreme Court Reporter was printed as
`Sup. Ct. Rep.`. recite's own reporter table records each old name against the modern
abbreviation, so recite can name the substitute that ALWD 9.1(a) asks for.

The Indigo Book, the Bluebook and the McGill Guide each give one abbreviation for each
reporter in a table. The sources for those table numbers are the ones named under
`reporter-unknown` above. None of the three states the substitution in the words ALWD uses,
and this project has read neither the Bluebook nor the McGill Guide.

**A limit you must know.** recite reports the old name only for a curated reporter, which
means an entry taken from ALWD Appendix 1. For a reporter imported from `reporters-db`,
recite recognises the citation but prescribes no spelling. Nobody has checked that table's
names against the appendix.

**How to validate it.**

1. Read ALWD 9.1(a). Confirm that it asks for the substitution.
2. Open Appendix 1(A) at the United States Supreme Court. Confirm that the table gives
   `S. Ct.` and does not give `Sup. Ct. Rep.`.
3. Run the counter-examples. recite reports both and offers the modern form.
4. Run a positive example. recite reports nothing.

```bash
printf 'Smith v. Jones, 10 Atl. Rep. 39 (Pa. 1887)\n' | recite --stdin --only reporter-nonstandard-name
printf 'Doe v. Roe, 42 Sup. Ct. Rep. 483 (1922)\n' | recite --stdin --only reporter-nonstandard-name
```

The rule code is in [`crates/recite-core/src/rules/reporter.rs`](../../crates/recite-core/src/rules/reporter.rs).

---

## `reporter-abbreviation-form`

**Severity: warning.** Topic: cases — reporter abbreviation.

| Manual | Rule number |
|---|---|
| ALWD (8th ed.) | 9.1(a), 11.3(b) |
| Bluebook (21st ed.) | R6.1(b), R6.2(b), T1 |
| Indigo Book (2d ed.) | — |
| McGill Guide (9th ed.) | 3.7.2, App C |

**What it reports.** The reporter abbreviation ends in a period that the table does not
give it, such as `A.3d.` for `A.3d`. Delete that period.

**Why the rule is correct.** ALWD 9.1(a) states the punctuation of an abbreviation, and
sends the ordinal case to Rule 11.3(b): an ordinal takes no period and no apostrophe. Rule
11.3(b) then states the action. An ordinal contraction such as `3d` does not end in a
period.

The reporter tables carry the rest. ALWD Appendix 1 prints `A.3d`, `F. Supp. 2d` and
`U.S.`, each with exactly the periods it takes. An abbreviation with one period more is an
abbreviation the table does not give.

This project has no copy of the Bluebook, and R6.1(b) and T1 are not verified against the
21st edition. Anthon's *The Bluebook Uncovered* names Rule 6.2(b) for the form of an
ordinal, and records that a citation ordinal takes no superscript. The McGill numbers rest
on the third-party sources named under `reporter-unknown`.

The Indigo Book row holds an em dash. The second edition states no abbreviation-punctuation
rule of its own.

**A limit you must know.** recite reports a trailing period and nothing else. A period
missing inside the abbreviation, such as `A3d` for `A.3d`, is reported by
`reporter-spacing`, not by this rule.

**How to validate it.**

1. Read ALWD 9.1(a) and 11.3(b). Confirm that an ordinal contraction takes no period.
2. Run the counter-example. recite reports the period and offers to delete it.
3. Run the positive example. recite reports nothing.
4. Lint `Caron, 294 A3d at 243`. Confirm that `reporter-spacing` reports it, and that this
   rule does not.

```bash
printf 'Caron, 294 A.3d. at 243\n' | recite --stdin --only reporter-abbreviation-form
printf 'Caron, 294 A.3d at 243\n' | recite --stdin --only reporter-abbreviation-form
```

The rule code is in [`crates/recite-core/src/rules/reporter.rs`](../../crates/recite-core/src/rules/reporter.rs).

---

## `reporter-ordinal-form`

**Severity: error.** Topic: numbers — ordinal contractions.

| Manual | Rule number |
|---|---|
| ALWD (8th ed.) | 11.3(b) |
| Bluebook (21st ed.) | R6.2(b)(i) |
| Indigo Book (2d ed.) | R7.2 |
| McGill Guide (9th ed.) | 3.7.3 |

**What it reports.** The reporter series ordinal is written `2nd`, `3rd`, or with an
upper-case `D`. Write `2d`, `3d` or `4th`. The severity is error, because no manual permits
the other forms in a citation.

**Why the rule is correct.** ALWD 11.3(b) states the contraction. In a citation, the
ordinals for second and third end in a bare `d` rather than `nd` or `rd`: `2d`, `3d`,
`22d`.

The same rule gives `F.3d` as an example of a publication series. The Indigo Book states
the same form at R7.2: "In citations, abbreviations for 'second' and 'third' use ordinal
style references 2d and 3d, respectively." R7.2 marks `2nd` and `3rd` incorrect, and lists
`F. Supp. 2d`, `F.3d` and `F.4th` as citation ordinals.

This project has no copy of the Bluebook. Anthon's *The Bluebook Uncovered* names Rule
6.2(b), and states that a citation uses `2d` or `3d`, not `2nd` or `3rd`. The catalogue's
number adds the subdivision `(i)`, and that subdivision is not verified against the 21st
edition. The McGill number 3.7.3 carries the heading "Series" in the ninth edition's table
of contents, which Thomson Reuters publishes.

**A limit you must know.** recite corrects the ordinal only for a curated reporter. For a
reporter imported from `reporters-db`, recite reports nothing, because the imported name
has not been checked against the appendix.

**How to validate it.**

1. Read ALWD 11.3(b) and Indigo R7.2. Confirm that both give `2d` and `3d`.
2. Run the counter-examples. recite reports both as errors.
3. Run a positive example. recite reports nothing.
4. Repeat step 2 under `--schema indigo`. recite reports the same error at Indigo R7.2.

```bash
printf 'Doe v. Roe, 12 F.3rd 45 (2d Cir. 1993)\n' | recite --stdin --only reporter-ordinal-form
printf 'State v. Lee, 5 P.2D 9 (Cal. 1931)\n' | recite --stdin --schema indigo --only reporter-ordinal-form
```

The rule code is in [`crates/recite-core/src/rules/reporter.rs`](../../crates/recite-core/src/rules/reporter.rs).

---

## `reporter-series-year`

**Severity: warning.** Topic: cases — reporter series.

| Manual | Rule number |
|---|---|
| ALWD (8th ed.) | 19.4(a); App. 1 |
| Bluebook (21st ed.) | R10.3.2, T1 |
| Indigo Book (2d ed.) | R11.6.2, T1, T3 |
| McGill Guide (9th ed.) | 3.7.3 |

**What it reports.** The year in the court-and-date parenthetical falls outside the years
the cited series was published. A sibling series covers that year. recite names the sibling
series and offers it as a suggestion. Check the series, and check the volume number as
well.

**Why the rule is correct.** The coverage dates are a fact about the world, and the manuals
record them in their tables. ALWD 19.4(a) sends the writer to Appendix 1 for the reporter
name and series. Appendix 1(A) then prints the dates: Federal Reporter 1880–1924, Second
Series 1924–1993, Third Series 1993–2021, Fourth Series 2021–present. A 2005 decision
cannot stand in a series that closed in 1993.

The Indigo Book carries the same dates in Table T1 and Table T3, and R11.6.2 sends the
reader to them. This project has no copy of the Bluebook. Anthon's *The Bluebook Uncovered*
reproduces a Table T1.3 entry that pairs each reporter with its years, which shows that
Table T1 carries the dates the rule needs. The McGill number 3.7.3 carries the heading
"Series".

**A limit you must know.** recite compares the year against the series, and nothing else.
It cannot tell whether the volume number belongs to the series it suggests. Check the
volume before you accept the suggestion. The default tolerance is one year, and
`series_year_tolerance` in `recite.toml` changes it. recite also reports nothing for a
reporter imported from `reporters-db`, because that table records a start of 1750 wherever
it does not know the true date.

**How to validate it.**

1. Read ALWD 19.4(a). Confirm that it sends the writer to Appendix 1 for the series.
2. Open Appendix 1(A) at the United States Circuit Courts of Appeals. Confirm the four date
   ranges of the Federal Reporter.
3. Run the counter-example. recite names the years of `F.2d` and suggests `F.3d`.
4. Run the positive example. recite reports nothing.
5. Lint `Doe v. Roe, 900 F.2d 1 (7th Cir. 1994)`. recite reports nothing, because one year
   is within the tolerance.

```bash
printf 'Doe v. Roe, 400 F.2d 100 (7th Cir. 2005)\n' | recite --stdin --only reporter-series-year
printf 'Doe v. Roe, 400 F.3d 100 (7th Cir. 2005)\n' | recite --stdin --only reporter-series-year
```

The rule code is in [`crates/recite-core/src/rules/reporter.rs`](../../crates/recite-core/src/rules/reporter.rs).

---

## `reporter-year-before-series`

**Severity: error.** Topic: cases — reporter series.

| Manual | Rule number |
|---|---|
| ALWD (8th ed.) | 19.4(a); App. 1 |
| Bluebook (21st ed.) | R10.3.2, T1 |
| Indigo Book (2d ed.) | R11.6.2, T1, T3 |
| McGill Guide (9th ed.) | 3.7.3 |

**What it reports.** The year of decision falls before the cited series began publication,
and no sibling series covers that year. The citation cannot be correct as written. Correct
the year, or correct the reporter. The severity is error for that reason.

**Why the rule is correct.** The rule rests on the same fact and the same tables as
`reporter-series-year` above. ALWD Appendix 1(A) gives the Federal Reporter, Fourth Series
the dates 2021–present. A court cannot publish an 1850 decision in a book first printed in
2021. No manual states this in words, because no manual needs to. The date range in the
table settles it.

recite separates this rule from `reporter-series-year` for one reason. Where a sibling
series covers the year, the citation holds a probable transcription slip, and recite offers
the sibling. Where no sibling covers the year, the citation is wrong in a way recite cannot
repair.

The Indigo Book, the Bluebook and the McGill Guide each carry the dates in a table. The
sources for those table numbers are the ones named under `reporter-series-year`.

**A limit you must know.** The tolerance and the curated-table restriction are the same as
for `reporter-series-year`. recite reports nothing for a reporter imported from
`reporters-db`.

**How to validate it.**

1. Open ALWD Appendix 1(A). Confirm the start year of the Federal Reporter, Fourth Series.
2. Run the counter-example. recite reports an error and names the start year.
3. Run the positive example. recite reports nothing.
4. Change the year to 1990 and lint again. recite reports `reporter-series-year` instead,
   because `F.2d` covers that year.

```bash
printf 'Doe v. Roe, 10 F.4th 1 (9th Cir. 1850)\n' | recite --stdin --only reporter-year-before-series
printf 'Doe v. Roe, 10 F.4th 1 (9th Cir. 2021)\n' | recite --stdin --only reporter-year-before-series
```

The rule code is in [`crates/recite-core/src/rules/reporter.rs`](../../crates/recite-core/src/rules/reporter.rs).

---

## `reporter-series-volume`

**Severity: error.** Topic: cases — reporter volume.

| Manual | Rule number |
|---|---|
| ALWD (8th ed.) | 19.4(a) |
| Bluebook (21st ed.) | R10.3.2, T1 |
| Indigo Book (2d ed.) | R11.6, T1, T3 |
| McGill Guide (9th ed.) | 3.7.3 |

**What it reports.** The cited series stopped at a known final volume, and the cited volume
is above it. The volume does not exist. recite names the final volume and the series that
holds the later volumes.

**Why the rule is correct.** ALWD 19.4(a) explains why a series ends. Each series runs to a
fixed length, 999 volumes in most cases and fewer in some. The publisher then closes it, and
the next book is volume 1 of a new series.

The final volume of each closed series is a fact about the world, not a rule of a manual.
The Federal Reporter, Second Series ends at volume 999, and volume 1000 of that series was
never printed. recite's curated reporter table records the final volume for each closed
series, in `crates/recite-core/src/data/reporters.toml`.

The Indigo Book requires the volume number at R11.6: "The citation should include the
volume number of the reporter, the abbreviated name of the reporter, and the first page of
the case in that reporter." Tables T1 and T3 hold the reporters. This project has read
neither the Bluebook nor the McGill Guide, and R10.3.2, T1 and 3.7.3 rest on the
third-party sources named above.

**A limit you must know.** recite reports the volume only where the curated table records a
final volume. An open series has no final volume, so no volume number is too high for it. A
reporter imported from `reporters-db` records no final volume at all, so this rule never
reports one.

**How to validate it.**

1. Read ALWD 19.4(a). Confirm the sentence about how many volumes a series runs to.
2. Find the final volume of the Federal Reporter, Second Series in a library catalogue or
   in CourtListener. Confirm that it is 999.
3. Run the counter-example. recite reports an error and names `F.3d` as the successor.
4. Run the positive example. recite reports nothing.

```bash
printf 'Doe v. Roe, 1200 F.2d 1 (7th Cir. 1993)\n' | recite --stdin --only reporter-series-volume
printf 'Doe v. Roe, 12 F.3d 1 (7th Cir. 1993)\n' | recite --stdin --only reporter-series-volume
```

The rule code is in [`crates/recite-core/src/rules/reporter.rs`](../../crates/recite-core/src/rules/reporter.rs).

---

## `reporter-court-mismatch`

**Severity: error.** Topic: cases — court and date parenthetical.

| Manual | Rule number |
|---|---|
| ALWD (8th ed.) | 19.4(b); App. 1 |
| Bluebook (21st ed.) | R10.4, T1 |
| Indigo Book (2d ed.) | R11.6.2, T1, T3 |
| McGill Guide (9th ed.) | 3.9, App B |

**What it reports.** The court in the parenthetical does not publish in the cited reporter.
A district court cited to `F.3d` is the common case. recite names the reporters that court
does publish in. Correct the reporter, or correct the court.

**Why the rule is correct.** ALWD Appendix 1 pairs each court with its reporters. Its head
note states the arrangement: each jurisdiction lists its courts in hierarchical order, and
beneath each court's name stands a table of the reporters that publish it. Appendix 1(A)
gives the United States District Courts the Federal Supplement, its Second and Third
Series, Federal Rules Decisions, the Bankruptcy Reporter, the Federal Rules Service and
Federal Cases. It gives the United States Circuit Courts of Appeals the Federal Reporter,
its three later series and the Federal Appendix. The two lists overlap in one place: the
district-court list also gives the Federal Reporter for 1880 to 1924 and its Second Series
for 1924 to 1932. recite accepts a district court in `F.` and `F.2d` until 1932 for that
reason.

ALWD 19.4(b)(3) sets the Supreme Court apart and treats every other federal court as one
group. Courts of appeals, district courts and specialised courts get no reporters of their
own under that rule: each is sent to a West federal reporter, general or specialty, and
which West reporter belongs to which court is left to Appendix 1. Decisions that were never
published are left to 19.14 and Sidebar 19.9.

The Indigo Book states no rule that forbids the mismatch in terms. R11.6.2 sends the reader
to Table T1 and Table T3, and those tables pair each court with its reporters. That pairing
is what makes the citation wrong.

This project has no copy of the Bluebook. The Suffolk University library guide names Rule
10.4 for the court parenthetical, and Table 1 for the reporter of each jurisdiction. The
McGill number 3.9 carries the heading "Jurisdiction and Court" in the ninth edition's table
of contents. The University of New Brunswick handout names Appendix B for court
abbreviations, and that handout is for the eighth edition.

**A limit you must know.** recite reports the mismatch only where both the reporter and the
court are curated entries. A court imported from `courts-db` carries a class from that
project's taxonomy, which nobody has checked against Appendix 1. A generic court
abbreviation also passes, because one abbreviation can serve several courts. A state
court is compared with the states a regional reporter carries — Chart 19.2's lists, with
Maryland added to the Atlantic Reporter and Oklahoma to the South Western, as Appendix 1(B)
has them — and with the one state of Cal. Rptr. and N.Y.S.; the comparison is by state,
not by court, so `N.E.2d` for the Appellate Division passes.

**How to validate it.**

1. Open ALWD Appendix 1(A). Compare the reporter list under the district courts with the
   list under the courts of appeals.
2. Run the counter-example. recite reports an error and names `F. Supp. 2d` and `F.R.D.`,
   the district court reporters that cover 2005.
3. Run the positive example. recite reports nothing.
4. Repeat step 2 under `--schema bluebook`. recite reports the same error at Bluebook
   R10.4, T1.

```bash
printf 'Doe v. Roe, 400 F.3d 100 (S.D.N.Y. 2005)\n' | recite --stdin --only reporter-court-mismatch
printf 'Doe v. Roe, 400 F. Supp. 2d 100 (S.D.N.Y. 2005)\n' | recite --stdin --schema bluebook --only reporter-court-mismatch
```

The rule code is in [`crates/recite-core/src/rules/court_date.rs`](../../crates/recite-core/src/rules/court_date.rs).

---

## `reporter-prefer-official`

**Severity: warning.** Topic: cases — choosing a reporter.

| Manual | Rule number |
|---|---|
| ALWD (8th ed.) | 19.4(b)(3) |
| Bluebook (21st ed.) | R10.3.1, T1.1 |
| Indigo Book (2d ed.) | R11.6.2, T1.1 |
| McGill Guide (9th ed.) | — |

**What it reports.** A Supreme Court case decided after 1874 is cited to the Supreme Court
Reporter or to Lawyers' Edition, and no citation to United States Reports stands beside it.
Cite the case to United States Reports.

**Why the rule is correct.** ALWD 19.4(b)(3) gives the order of preference. A Supreme Court
case decided after 1874 is cited to one reporter only, and the rule ranks the choices:
United States Reports first, then the Supreme Court Reporter, then Lawyers' Edition, and
United States Law Week last.

The Indigo Book states the same order in the heading of Table T1.1: "Cite to U.S., if
possible. If not, cite to S. Ct. If that's not possible, cite to L. Ed. If you can cite to
none of the above, cite to U.S.L.W."

This project has no copy of the Bluebook. The Bluebook guide of the UIC School of Law
library states that United States Reports is the preferred reporter for a Supreme Court
case, and that the Bluebook prefers the Supreme Court Reporter over Lawyers' Edition. It
places both statements at T1.1, and names Rule 10.3.1 for the choice of reporter.

The McGill row holds an em dash. The McGill Guide covers Canadian courts, and this order of
preference has no Canadian equivalent.

**A limit you must know.** recite stays silent in five cases. It says nothing for a
decision of the last three years, because the official citation can be unpublished;
`official_reporter_lag_years` sets that window. It says nothing for a decision of 1874 or
earlier, which ALWD 19.4(b)(4) governs instead. It says nothing where a parallel citation
to United States Reports stands beside the citation, or a citation of the same decision
to it stands elsewhere in the string. It says nothing for an in-chambers opinion of 1969 or
earlier, which ALWD 19.10(b) cites to S. Ct. when United States Reports did not print it.
It says nothing about a citation to
United States Law Week, because recite's table records no preferred reporter for that
entry.

**How to validate it.**

1. Read ALWD 19.4(b)(3). Confirm the four reporters and their order.
2. Read the heading of Indigo Table T1.1. Confirm the same order.
3. Run the counter-example. recite reports it and names United States Reports.
4. Run the positive example. recite reports nothing.
5. Lint `Miranda v. Arizona, 384 U.S. 436, 86 S. Ct. 1602 (1966)`. recite reports nothing,
   because the parallel citation gives the preferred reporter.

```bash
printf 'Miranda v. Arizona, 86 S. Ct. 1602 (1966)\n' | recite --stdin --only reporter-prefer-official
printf 'Miranda v. Arizona, 384 U.S. 436 (1966)\n' | recite --stdin --only reporter-prefer-official
```

The rule code is in [`crates/recite-core/src/rules/reporter.rs`](../../crates/recite-core/src/rules/reporter.rs).

---

## `nominative-reporter-missing`

**Severity: warning.** Topic: cases — nominative reporters.

| Manual | Rule number |
|---|---|
| ALWD (8th ed.) | 19.4(b)(4) |
| Bluebook (21st ed.) | R10.3.2, T1.1 |
| Indigo Book (2d ed.) | T1.1 |
| McGill Guide (9th ed.) | — |

**What it reports.** The citation names a volume of United States Reports between 1 and 90,
and carries no nominative reporter. Add the nominative reporter's volume and abbreviation
in a parenthetical immediately after `U.S.`: `5 U.S. (1 Cranch) 137`.

**Why the rule is correct.** ALWD 19.4(b)(4) states the history and the action. Volumes 1
to 90 of United States Reports, which hold the cases decided in 1874 or earlier, first
appeared under the names of the reporters who edited them. A citation to one of those
volumes adds, in a parenthetical straight after `U.S.`, the nominative reporter's own volume
number and its abbreviation, such as `1 Cranch`. Where the nominative volume is paged
differently from United States Reports, the rule calls for the two to be cited in parallel,
under 19.4(c).

Sidebar 19.4 holds the table of the seven nominative reporters. Two citations in this form
are `Stuart v. Laird, 5 U.S. (1 Cranch) 299, 309 (1803)` and
`Little v. Barreme, 6 U.S. (2 Cranch) 170, 179 (1804)`.

The Indigo Book carries the same table at T1.1. It lists United States Reports as `91 U.S.
to date`, and gives each earlier run its nominative form, such as `e.g., 5 U.S. (1 Cranch)`
and `e.g., 14 U.S. (1 Wheat.)`.

This project has no copy of the Bluebook, and R10.3.2 and T1.1 are not verified against the
21st edition. The Indigo Book states that it implements the same system, and its T1.1
carries the nominative reporters, which supports the number. The McGill row holds an em
dash, because these are United States reporters.

**A limit you must know.** recite reports this rule for United States Reports only. No
other nominative reporter is checked.

**How to validate it.**

1. Read ALWD 19.4(b)(4) and Sidebar 19.4. Confirm the ninety volumes and the placement of
   the parenthetical.
2. Read Indigo Table T1.1. Confirm that United States Reports proper starts at volume 91.
3. Look the case up in CourtListener. Confirm that the reported citation carries the
   nominative reporter.
4. Run the counter-example. recite reports it and offers `U.S. (1 Cranch)`.
5. Run the positive example. recite reports nothing.

```bash
printf 'Marbury v. Madison, 5 U.S. 137, 177 (1803)\n' | recite --stdin --only nominative-reporter-missing
printf 'Marbury v. Madison, 5 U.S. (1 Cranch) 137, 177 (1803)\n' | recite --stdin --only nominative-reporter-missing
```

The rule code is in [`crates/recite-core/src/rules/reporter.rs`](../../crates/recite-core/src/rules/reporter.rs).

---

## `nominative-reporter-mismatch`

**Severity: error.** Topic: cases — nominative reporters.

| Manual | Rule number |
|---|---|
| ALWD (8th ed.) | 19.4(b)(4) |
| Bluebook (21st ed.) | R10.3.2, T1.1 |
| Indigo Book (2d ed.) | T1.1 |
| McGill Guide (9th ed.) | — |

**What it reports.** The nominative parenthetical names the wrong reporter, or the wrong
volume of the right reporter, or it stands on a volume above 90. recite gives the correct
parenthetical, or asks you to delete it. The severity is error, because the table settles
the answer.

**Why the rule is correct.** Each nominative reporter covers a fixed run of United States
Reports volumes. That is a fact about the world, and ALWD Sidebar 19.4 prints it: Dallas
1–4, Cranch 5–13, Wheaton 14–25, Peters 26–41, Howard 42–65, Black 66–67, Wallace 68–90.
Volume 5 of United States Reports is therefore volume 1 of Cranch, and it cannot be volume
1 of Wheaton.

recite computes the nominative volume from the same table. It subtracts the first United
States Reports volume of the run, and adds one. Volume 90 is the last nominative volume, so
a parenthetical on volume 410 is wrong whatever it names.

The Indigo Book prints the same runs at T1.1, with the years of each and one worked example
for each. The years in the two books differ by one for Dallas: ALWD gives 1789–1800, and
the Indigo Book gives 1790–1800. The volume runs agree.

This project has no copy of the Bluebook. R10.3.2 and T1.1 are not verified against the
21st edition, and rest on the Indigo Book's parallel table.

**A limit you must know.** recite reads the parenthetical as a volume number followed by an
abbreviation. It compares the abbreviation after normalisation, so `Cranch` and `cranch`
match. It reports nothing on a short-form citation.

**How to validate it.**

1. Read ALWD Sidebar 19.4. Copy out the seven volume runs.
2. Read Indigo Table T1.1. Confirm the same runs.
3. Run the first counter-example. recite says that volume 5 is volume 1 of Cranch.
4. Run the second counter-example. recite says that the nominative reporters end at volume
   90, and asks you to delete the parenthetical.
5. Run the positive example. recite reports nothing.

```bash
printf 'Marbury v. Madison, 5 U.S. (1 Wheat.) 137, 177 (1803)\n' | recite --stdin --only nominative-reporter-mismatch
printf 'Roe v. Wade, 410 U.S. (1 Wall.) 113 (1973)\n' | recite --stdin --only nominative-reporter-mismatch
```

The rule code is in [`crates/recite-core/src/rules/reporter.rs`](../../crates/recite-core/src/rules/reporter.rs).

---

## `reporter-volume-year-anchor`

**Severity: warning.** Topic: cases — reporter volume.

| Manual | Rule number |
|---|---|
| ALWD (8th ed.) | 19.3; 19.4(b)(4), Sidebar 19.4 |
| Bluebook (21st ed.) | R10.3.2, T1.1 |
| Indigo Book (2d ed.) | R11.6, T1.1 |
| McGill Guide (9th ed.) | — |

**What it reports.** The volume of United States Reports and the year in the parenthetical
are further apart than the tolerance allows. recite names the year the volume covers.
Correct the volume, or correct the year.

**Why the rule is correct.** ALWD 19.3 is the rule that requires the volume number. In a
case citation, the first thing after the name is the number of the reporter volume. The
pairing of a volume with a year is a fact about the world, not a rule of a manual. United
States Reports volumes advance at a steady rate, so the volume number and the year of
decision constrain each other.

ALWD Sidebar 19.4, under 19.4(b)(4), supplies that pairing for volumes 1 to 90, through the
years of each nominative reporter. For the volumes after 90, recite carries its own anchor points in
`crates/recite-core/src/data/reporters.toml`. The anchors run from volume 1 in 1790 to
volume 600 in 2023, and recite interpolates linearly between two anchors. Volume 410
therefore estimates to 1972, and the true year of *Roe v. Wade* is 1973.

The Indigo Book requires the volume at R11.6 and dates United States Reports at T1.1. This
project has no copy of the Bluebook, and R10.3.2 and T1.1 are not verified against the 21st
edition. The McGill row holds an em dash, because United States Reports is not a Canadian
reporter.

**A limit you must know.** The estimate is an interpolation, not a fact about one volume.
The default tolerance is six years, and `us_volume_year_tolerance` in `recite.toml` changes
it. recite reports nothing for a volume below 1 or above 600, because the anchors do not
reach there. recite reports nothing for any reporter other than United States Reports.

**How to validate it.**

1. Read ALWD 19.3. Confirm that it is the rule for the reporter volume.
2. Read ALWD 19.4(b)(4) and its Sidebar 19.4. Confirm the years for volumes 1 to 90.
3. Look a Supreme Court case up in CourtListener. Compare its volume with its year of
   decision, and repeat for several volumes.
4. Run the counter-example. recite names the estimate, the tolerance and the gap.
5. Run the positive example. recite reports nothing.

```bash
printf 'Roe v. Wade, 410 U.S. 113 (1873)\n' | recite --stdin --only reporter-volume-year-anchor
printf 'Roe v. Wade, 410 U.S. 113 (1973)\n' | recite --stdin --only reporter-volume-year-anchor
```

The rule code is in [`crates/recite-core/src/rules/reporter.rs`](../../crates/recite-core/src/rules/reporter.rs).
