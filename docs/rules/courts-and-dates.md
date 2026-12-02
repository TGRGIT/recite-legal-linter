# Courts and dates

Twelve rules. Ten read the parenthetical at the end of a full case citation. That
parenthetical holds two things: the court that decided the case, and the year of decision.
Two more read the prior or subsequent history that follows a citation, against the
parenthetical of the citation it follows.

Read [the index](README.md) first. It gives the glossary, the four manuals, and the five
steps that validate any rule.

One of the four manuals is free to read. The Indigo Book is quoted below from its own
text. The ALWD Guide is not free, so this page states each of its rules in recite's own
words and gives the rule number, which you can check in your own copy. The Bluebook and
the McGill Guide are not free either, and this project holds no copy of either. Every
Bluebook and McGill statement below names the third-party source it rests on.

---

## `court-parenthetical-missing`

**Severity: error.** Topic: cases — court and date parenthetical.

| Manual | Rule number |
|---|---|
| ALWD (8th ed.) | 19.6(a) |
| Bluebook (21st ed.) | R10.4 |
| Indigo Book (2d ed.) | R12.1 |
| McGill Guide (9th ed.) | 3.9, App B |

**What it reports.** The citation names a reporter that carries more than one court, and
the parenthetical names no court. recite reads its reporter table to decide this. Write the
court's abbreviation in the parenthetical, before the year.

**Why the rule is correct.** ALWD 19.6(a) requires every case citation to tell the reader
which court decided the case. The usual place is the court-and-date parenthetical, after
the first page and any pinpoint.

The Indigo Book states the same thing at R12.1: "Citations should include both the deciding
court and the year of decision in parentheses."

This project holds no copy of the Bluebook. Dionne E. Anthon, *The Bluebook Uncovered*
(2020), a guide written for the twenty-first edition, places the requirement at Rule 10.4:
"The first piece of information in the court-and-date parenthetical is the court that
decided the case". The number R10.4 comes from that guide. It is not verified against the
book itself.

This project holds no copy of the McGill Guide either. The publisher's own table of
contents for the ninth edition numbers 3.9 "Jurisdiction and Court". The Douglas College
Library *Guide to Legal Citation* (January 2019), which follows the ninth edition, lists
the "court abbreviation in round brackets, only if not included in the reporter name". The
University of Calgary law library guide identifies Appendix B as the courts and tribunals
table. These sources give the number and the substance. They are not the book.

One half of this rule is a fact about the reporters, not a rule in any manual. Whether a
reporter identifies its court on its own depends on the reporter. recite holds that fact in
`reporters.toml` and `reporters_ca.toml`, and reports nothing for a reporter it does not
recognise.

**How to validate it.**

**Warning.** Three conditions stop this rule before it reports. recite reports nothing when
it does not recognise the reporter; it reports `reporter-unknown` instead. It reports
nothing when a parallel citation follows and that citation names the court. It reports
nothing when subsequent history follows, because the history citation carries the court.

1. Read ALWD 19.6(a) and Indigo R12.1. Confirm that each requires the court.
2. Run the counter-example. recite reports one error.
3. Run the positive example. recite reports nothing.
4. Repeat both runs under `--schema mcgill` with a Canadian citation.

```bash
printf 'Doe v. Roe, 400 F.3d 100 (2005)\n' | recite --stdin --only court-parenthetical-missing
printf 'Doe v. Roe, 400 F.3d 100 (7th Cir. 2005)\n' | recite --stdin --only court-parenthetical-missing
printf 'R v Latimer (1995), 126 DLR (4th) 203.\n' | recite --stdin --only court-parenthetical-missing --schema mcgill
```

The rule code is in [`crates/recite-core/src/rules/court_date.rs`](../../crates/recite-core/src/rules/court_date.rs).

---

## `court-parenthetical-redundant`

**Severity: error.** Topic: cases — court and date parenthetical.

| Manual | Rule number |
|---|---|
| ALWD (8th ed.) | 19.6(b) |
| Bluebook (21st ed.) | R10.4 |
| Indigo Book (2d ed.) | R12.3.1 |
| McGill Guide (9th ed.) | — |

**What it reports.** The citation names a reporter that publishes only Supreme Court
decisions, and the parenthetical still names that court. Delete the court abbreviation.
Keep the year.

**Why the rule is correct.** ALWD 19.6(b) states it, and prints the offending form as
Incorrect. A reporter that carries only Supreme Court decisions already tells the reader
the court, so the rule leaves the court abbreviation out of the parenthetical.

The guide shows one Supreme Court citation both ways. It marks the form with the year alone
Correct, and the form with `U.S.` before the year Incorrect. That printed verdict is the
reason recite sets the severity to `error` here, and to `warning` in
[`court-parenthetical-unnecessary`](#court-parenthetical-unnecessary).

The Indigo Book states the general form of the rule at R12.3.1: "If the identity of the
court is clearly and unambiguously indicated by the reporter's name, do not include the
court in the parenthetical information with the year."

**Warning.** The Indigo Book's second edition numbers two different rules R12.3, and each
one has its own R12.3.1. The first is "General rule of omission", about appellate divisions.
The second is "Court indicated by reporter". The number in the table above means the second.

This project holds no copy of the Bluebook. Anthon's *The Bluebook Uncovered* (2020) places
the omission at Rule 10.4: "Omit the name of the court if the reporter abbreviation in the
case location information unambiguously conveys the court or when the court is the highest
court of the jurisdiction". The number R10.4 comes from that guide, not from the book.

The McGill Guide gets an em dash because the hard-and-soft split is ALWD's, not McGill's.
ALWD prints the Supreme Court form as Incorrect at 19.6(b), and calls every other case
merely "unnecessary" at 19.6(a). No free McGill source draws that line at 3.9.
`court-parenthetical-unnecessary` does the whole job under `mcgill`.

**How to validate it.**

1. Read ALWD 19.6(b). Compare its Correct and Incorrect pair with the examples below.
2. Read Indigo R12.3.1, the one headed "Court indicated by reporter".
3. Run the counter-example. recite reports one error and offers to delete the court.
4. Run the positive example. recite reports nothing.
5. Run the counter-example under `--schema indigo`. recite reports the same error at
   Indigo R12.3.1.
6. Run the counter-example under `--schema mcgill`. recite refuses the selection, because
   the rule does not exist for that manual.

```bash
printf 'Roe v. Wade, 410 U.S. 113 (U.S. 1973)\n' | recite --stdin --only court-parenthetical-redundant
printf 'Roe v. Wade, 410 U.S. 113 (1973)\n' | recite --stdin --only court-parenthetical-redundant
printf 'Roe v. Wade, 410 U.S. 113 (U.S. 1973)\n' | recite --stdin --only court-parenthetical-redundant --schema indigo
```

The rule code is in [`crates/recite-core/src/rules/court_date.rs`](../../crates/recite-core/src/rules/court_date.rs).

---

## `court-parenthetical-unnecessary`

**Severity: warning.** Topic: cases — court and date parenthetical.

| Manual | Rule number |
|---|---|
| ALWD (8th ed.) | 19.6(a), 19.6(c)(5) |
| Bluebook (21st ed.) | R10.4(b) |
| Indigo Book (2d ed.) | R12.3.1 |
| McGill Guide (9th ed.) | 3.9, App B |

**What it reports.** The reporter names its court on its own, and the parenthetical repeats
it. The reporter here is not a Supreme Court reporter. Delete the court abbreviation, or the
part of it the reporter already carries.

**Why the rule is correct.** ALWD 19.6(a) states the condition, and uses a weaker word than
19.6(b) does. Where something else in the citation, such as an official reporter's name,
already shows the court, the guide calls the court abbreviation, or the part of it the
reporter shows, "unnecessary" in the parenthetical.

ALWD 19.6(c)(5) turns that into an instruction, and puts a condition on it. The court
abbreviation comes out of the parenthetical, wholly or in part, only where at least one
reporter in the citation names the court of decision by itself. That holds for a parallel
citation as much as for a citation to one reporter: a parallel citation whose reporters
leave the court in doubt keeps the abbreviation.

The guide prints no Incorrect example here. It says only that the abbreviation is
unnecessary. recite therefore sets the severity to `warning`, one step below
`court-parenthetical-redundant`.

The Indigo Book states the same rule at R12.3.1, "Court indicated by reporter". The warning
above about the Indigo Book's duplicate R12.3 numbering applies to this row too.

This project holds no copy of the Bluebook. Anthon's *The Bluebook Uncovered* (2020) treats
the state-reporter case under Rule 10.4(b): a state's official reporter conveys the
jurisdiction, so "a case citation to that reporter should not include the jurisdiction".
The number R10.4(b) comes from that guide. It is not verified against the book.

For the McGill Guide, the Douglas College Library *Guide to Legal Citation* (January 2019)
states the rule and works an example. Of `R v Chaisson, [2006] 1 SCR 415.` it writes: "Do
not put the (SCC) court abbreviation at the end of the citation, as the name of the court
has been included in the reporter name." That is a third-party source, not the book.

**How to validate it.**

1. Read ALWD 19.6(a) and 19.6(c)(5). Confirm that neither prints an Incorrect example.
2. Read ALWD 19.6(b) beside them. Confirm that it does print one. The difference sets the
   two severities.
3. Run the counter-example. recite reports one warning.
4. Run the positive example. recite reports nothing.
5. Run the McGill pair. recite reports the Supreme Court Reports case and passes the
   corrected one.

```bash
printf 'Lopez v. Tarana, 270 A.D.2d 397 (N.Y. App. Div. 2000)\n' | recite --stdin --only court-parenthetical-unnecessary
printf 'Lopez v. Tarana, 270 A.D.2d 397 (2000)\n' | recite --stdin --only court-parenthetical-unnecessary
printf 'R v Chaisson, [2006] 1 SCR 415 (SCC).\n' | recite --stdin --only court-parenthetical-unnecessary --schema mcgill
```

The rule code is in [`crates/recite-core/src/rules/court_date.rs`](../../crates/recite-core/src/rules/court_date.rs).

---

## `court-unknown`

**Severity: warning.** Topic: cases — court abbreviation.

| Manual | Rule number |
|---|---|
| ALWD (8th ed.) | 19.6(a), 19.6(c)(4) |
| Bluebook (21st ed.) | R10.4, T1, T7 |
| Indigo Book (2d ed.) | R12.2, T9 |
| McGill Guide (9th ed.) | 3.9, App B |

**What it reports.** The parenthetical holds a court that recite cannot find in its court
table. The text is neither a table abbreviation nor a court name the table abbreviates.
Check the abbreviation against your manual's appendix. Add the court under `[[courts]]` in
`recite.toml` if your jurisdiction uses it.

**Why the rule is correct.** Every manual sends the writer to a table for the court
abbreviation. ALWD 19.6(a) sends you to the appendices, and 19.6(c)(4) says it again for
state courts: look the state up in Appendix 1(B) or 4(B), and write the court the way that
listing abbreviates it.

The Indigo Book states it at R12.2: "See Table T1 for how to abbreviate the names of all
U.S. federal courts. See Table T3 for how to abbreviate the names of U.S. state courts."
R12.1 adds Table T9 for a court the other tables miss.

This project holds no copy of the Bluebook. Anthon's *The Bluebook Uncovered* (2020) states
the same path under Rule 10.4: "Table T1 provides these abbreviations for all major U.S.
jurisdictions ... If you cannot find such abbreviations in Table T1, use Table T7 and Table
T10". The numbers R10.4, T1 and T7 come from that guide, not from the book.

For the McGill Guide, the University of Calgary law library guide identifies the table:
"Appendix B -- Courts and tribunals from Canada, U.K., U.S., Australia, and other
countries". The publisher's ninth-edition table of contents numbers the rule 3.9,
"Jurisdiction and Court". Neither source is the book.

The rule itself is a table lookup, not a rule of prose. No manual can say that
`Cleveland Mun. Ct.` is wrong. The appendix decides it, and recite's copy of the appendix
decides what recite reports.

**How to validate it.**

**Warning.** Two conditions stop this rule. recite reports nothing when the reporter is
also unrecognised, because one finding for the pair is enough. Under `--schema mcgill`,
recite does not read an unrecognised abbreviation as a court at all; it reports
`court-parenthetical-missing` instead. Canadian court coverage is therefore weaker than
American coverage.

1. Read ALWD Appendix 4, or the table your manual names in the row above.
2. Run the counter-example. recite reports one warning and names the remedy.
3. Run the positive example. recite reports nothing.
4. Repeat both runs under `--schema bluebook` and `--schema indigo`. The rule number in the
   output changes. The finding does not.

```bash
printf 'Doe v. Roe, 800 N.E.2d 100 (Cleveland Mun. Ct. 2005)\n' | recite --stdin --only court-unknown
printf 'Doe v. Roe, 800 N.E.2d 100 (Ohio Ct. App. 2005)\n' | recite --stdin --only court-unknown
printf 'Doe v. Roe, 800 N.E.2d 100 (Cleveland Mun. Ct. 2005)\n' | recite --stdin --only court-unknown --schema indigo
```

The rule code is in [`crates/recite-core/src/rules/court_date.rs`](../../crates/recite-core/src/rules/court_date.rs).

---

## `court-abbreviation-form`

**Severity: warning.** Topic: cases — court abbreviation.

| Manual | Rule number |
|---|---|
| ALWD (8th ed.) | 19.6(a), 19.6(c) |
| Bluebook (21st ed.) | R10.4, T1 |
| Indigo Book (2d ed.) | R12.2, T9 |
| McGill Guide (9th ed.) | 3.9, App B |

**What it reports.** recite recognises the court, but not in the form the appendix gives.
Three conditions produce a finding. The abbreviation carries the wrong punctuation or is
written out in full. A federal district court carries its division. The parenthetical holds
a second, nested group such as `(Ind.)`. Write the court exactly as the appendix writes it.

**Why the rule is correct.** ALWD 19.6(c)(1) states the two federal cases and prints both
offending forms as Incorrect. A federal citation leaves out the division or unit of a
district court or of a court of appeals, with the two exceptions the rule itself points to.
A Fifth Circuit case from before the split whose caption puts it in Unit A or Unit B names
that unit after `5th Cir.`, and gives the month of decision too, abbreviated, under
19.6(c)(2). And 19.6(c)(3) sets its own forms for the historic federal courts. A case from
one of the old circuit courts takes `C.C.` where a modern one has `Cir.`, and a case from an
early district court that heard appeals puts `C.C.` ahead of the district's abbreviation.
Either way the docket number follows in a parenthetical of its own (for the district court,
when the caption gives one). Separately, a citation to a United States court of appeals never
names the state the appeal came from.

So a parenthetical that names a division, `(S.D. Fla. Miami Div. 2005)`, or the state a
circuit case came from, `(7th Cir. (Ind.) 2017)`, is wrong. Both appear in the examples below.

The punctuation case is the appendix itself. ALWD 19.6(c)(4) and Indigo R12.2 both send the
writer to a table. The table holds the periods and the internal spacing.

The McGill Guide writes its court abbreviations with no periods at all. The Douglas College
Library guide (January 2019) cites `R v Latimer (1995), 126 DLR (4th) 203 (Sask CA).` It
names `Sask CA` as the abbreviation for the Saskatchewan Court of Appeal. That source is not
the book.

This project holds no copy of the Bluebook. The numbers R10.4 and T1 rest on Anthon's *The
Bluebook Uncovered* (2020), which states that Table T1 gives the court abbreviations. They
are not verified against the book.

**How to validate it.**

**Warning.** recite prescribes a form only for a court its own curated table vouches for.
Many court entries are imported from the courts-db project, and their abbreviations are that
project's, not the manual's appendix. recite leaves an imported entry alone rather than
prescribe a form the appendix never gave.

1. Read ALWD 19.6(c)(1). Find the two Incorrect examples. Read 19.6(c)(2) and 19.6(c)(3)
   for the two exceptions.
2. Run the four counter-examples. recite reports one warning for each, with the corrected
   form as a suggestion.
3. Run the two positive examples. recite reports nothing.
4. Run the McGill pair. recite rewrites `Sask. C.A.` and passes `Sask CA`.

```bash
printf 'United States v. Doe, 100 F. Supp. 2d 1 (S.D.N.Y 2000)\n' | recite --stdin --only court-abbreviation-form
printf 'Doe v. Roe, 100 N.E.3d 1 (Ohio Court of Appeals 2018)\n' | recite --stdin --only court-abbreviation-form
printf 'Morse, LLC v. United Wis. Life Ins. Co., 356 F. Supp. 2d 1296 (S.D. Fla. Miami Div. 2005)\n' | recite --stdin --only court-abbreviation-form
printf 'Telamon Corp. v. Charter Oak Fire Ins. Co., 850 F.3d 866 (7th Cir. (Ind.) 2017)\n' | recite --stdin --only court-abbreviation-form
printf 'United States v. Doe, 100 F. Supp. 2d 1 (S.D.N.Y. 2000)\n' | recite --stdin --only court-abbreviation-form
printf 'Telamon Corp. v. Charter Oak Fire Ins. Co., 850 F.3d 866 (7th Cir. 2017)\n' | recite --stdin --only court-abbreviation-form
printf 'R v Latimer (1995), 126 DLR (4th) 203 (Sask. C.A.).\n' | recite --stdin --only court-abbreviation-form --schema mcgill
printf 'R v Latimer (1995), 126 DLR (4th) 203 (Sask CA).\n' | recite --stdin --only court-abbreviation-form --schema mcgill
```

The rule code is in [`crates/recite-core/src/rules/court_date.rs`](../../crates/recite-core/src/rules/court_date.rs).

---

## `date-missing`

**Severity: error.** Topic: cases — court and date parenthetical.

| Manual | Rule number |
|---|---|
| ALWD (8th ed.) | 19.7 |
| Bluebook (21st ed.) | R10.5 |
| Indigo Book (2d ed.) | R12.1 |
| McGill Guide (9th ed.) | 3.4 |

**What it reports.** The full case citation carries no year of decision. The parenthetical
holds a court and no year, or the citation has no parenthetical at all. Add the year.

**Why the rule is correct.** ALWD 19.7 states it in its first sentence: the date of
decision goes in the parenthetical that holds the court abbreviation, or in a parenthetical
of its own where there is no court to name.

The Indigo Book states it at R12.1: "Citations should include both the deciding court and
the year of decision in parentheses."

This project holds no copy of the Bluebook. Anthon's *The Bluebook Uncovered* (2020) places
the year at Rule 10.5(a): "For cases that are published in reporters, you should use the
year that the case was decided, if it is available". The catalogue records the parent
number R10.5. That number rests on the guide, not on the book.

For the McGill Guide, the publisher's ninth-edition table of contents numbers 3.4 "Year of
Decision". The Douglas College Library guide (January 2019) shows where the year goes. A
volume-numbered reporter takes the year in round brackets, after the style of cause. A
year-organised reporter takes it in square brackets, as the reporter's own year. Both are
third-party sources.

**How to validate it.**

**Warning.** These conditions stop this rule. In each of them something else carries the
year, or the citation is not a case. recite reports nothing when:

* a parallel citation follows;
* subsequent history follows (prior history, `rev'g` or `aff'g`, does not count under ALWD);
* a public domain citation in the same chain already gives the year;
* the citation sits inside another citation's parentheses with no case name of its own;
* it is a Westlaw or Lexis identifier with no case name, set after a comma straight after
  another authority: the parallel Chapters 22 and 25 add to a bill, a report, the Federal
  Register or an agency reporter, `H.R. Rep. No. 110-240 (2007), 2007 WL 2075231`;
* it is the Southern Reporter parallel of Louisiana's public domain form, `94-2301, p. 3
  (La. App. 1 Cir. 6/23/95), 657 So. 2d 697`;
* it is an A.L.R. annotation (the word `Annotation` in its lead), whose section pinpoint
  sits between the page and the date.

The fourth form is the Georgia parallel citation, `265 Ga. 762 (452 SE2d 756) (1995)`.

The public domain citations of Appendix 1 carry their own year, whether named by a postal
code (`2019 OK 39`), a hyphenated name (`2021-Ohio-4465`) or an identifier spelled like a
reporter (`2009 S.D. 78`, `2011 Ark. 474`, `2022 Guam 17`, `2020 V.I. 15`), with or without
a pincite: the Indigo Book's R12.3.2 example, `Water & Energy Sys. Tech., Inc. v. Keil, 1999
UT 16, 979 P.2d 829.`, is clean.

1. Read ALWD 19.7 and Indigo R12.1.
2. Run the counter-example. recite reports one error.
3. Run the positive example. recite reports nothing.
4. Repeat both runs under `--schema indigo` and `--schema mcgill`.
5. Run the fourth command. It is the Indigo Book's own correct example, a public domain
   citation with no pincite and a print citation beside it. recite reports nothing.

```bash
printf 'Doe v. Roe, 400 F.3d 100 (7th Cir.)\n' | recite --stdin --only date-missing
printf 'Doe v. Roe, 400 F.3d 100 (7th Cir. 2005)\n' | recite --stdin --only date-missing
printf 'R v Latimer, 126 DLR (4th) 203 (Sask CA).\n' | recite --stdin --only date-missing --schema mcgill
printf 'Water & Energy Sys. Tech., Inc. v. Keil, 1999 UT 16, 979 P.2d 829.\n' | recite --stdin --only date-missing
```

The rule code is in [`crates/recite-core/src/rules/court_date.rs`](../../crates/recite-core/src/rules/court_date.rs).

---

## `date-future`

**Severity: error.** Topic: cases — court and date parenthetical.

| Manual | Rule number |
|---|---|
| ALWD (8th ed.) | 19.7 |
| Bluebook (21st ed.) | R10.5 |
| Indigo Book (2d ed.) | R12.1 |
| McGill Guide (9th ed.) | 3.4 |

**What it reports.** The parenthetical year is later than the current year. Correct the
year against the opinion.

**Why the rule is correct.** No manual states that a year of decision is not in the future.
This rule rests on a fact about time, not on a rule of prose. The manual supplies only the
first half: under ALWD 19.7 the parenthetical carries the date of decision,
and a court decides a case in the past. A year after the current year is not a year of
decision. It is a typing error.

The rule numbers in the table above are the same numbers as
[`date-missing`](#date-missing), and they rest on the same sources. The ALWD and Indigo
numbers come from the manuals' own text. The Bluebook number rests on Anthon's *The Bluebook
Uncovered* (2020). The McGill number rests on the publisher's ninth-edition table of
contents.

recite reads the current year from the system clock. You can fix it, which makes the rule
repeatable in a test:

```toml
[options]
current_year = 2004
```

**How to validate it.**

1. Run the counter-example. recite reports one error and names the year.
2. Run the positive example. recite reports nothing.
3. Write the `[options]` block above into a file named `cy.toml`.
4. Run the positive example again with that file. recite now reports 2005 as a future year.

```bash
printf 'Doe v. Roe, 400 F.3d 100 (7th Cir. 2205)\n' | recite --stdin --only date-future
printf 'Doe v. Roe, 400 F.3d 100 (7th Cir. 2005)\n' | recite --stdin --only date-future
printf '[options]\ncurrent_year = 2004\n' > cy.toml
printf 'Doe v. Roe, 400 F.3d 100 (7th Cir. 2005)\n' | recite --stdin --only date-future --config cy.toml
```

The rule code is in [`crates/recite-core/src/rules/court_date.rs`](../../crates/recite-core/src/rules/court_date.rs).

---

## `date-implausible`

**Severity: error.** Topic: cases — court and date parenthetical.

| Manual | Rule number |
|---|---|
| ALWD (8th ed.) | 19.7 |
| Bluebook (21st ed.) | R10.5 |
| Indigo Book (2d ed.) | R12.1 |
| McGill Guide (9th ed.) | 3.4 |

**What it reports.** The parenthetical year is before 1600. Count the digits. A year such as
`205` is almost always `2005` with a digit dropped.

**Why the rule is correct.** The floor of 1600 is recite's own number. No manual states it.
The rule rests on a fact about the reporters recite knows. The earliest American reporter in
recite's tables begins in 1600, and Virginia Colonial Decisions is one of them. Below that
floor, a dropped digit is a far more likely explanation than a real year of decision.

The rule numbers in the table above are the numbers for the year of decision itself. They
are the same numbers as [`date-missing`](#date-missing). They rest on the same four sources:
the ALWD text, the Indigo text, Anthon's *The Bluebook Uncovered* (2020), and the
publisher's ninth-edition table of contents for the McGill Guide.

**How to validate it.**

**Warning.** Two limits apply. The floor is a constant in the rule code. It is not a value
in `catalog.toml`, and no `recite.toml` setting changes it. The floor is also wrong for
early English case law. recite's Canadian reporter table holds the English Reports from
1220, and recite reports a correct medieval citation as an error. Turn the rule off in a
document that cites the English Reports before 1600.

1. Run the counter-example. recite reports one error and names the missing digit.
2. Run the positive example. recite reports nothing.
3. Run the third command. It is a correct citation to the English Reports, and recite
   reports it. Confirm the limit for yourself.
4. Read `check_dates` in `crates/recite-core/src/rules/court_date.rs`. Confirm that the
   comparison is `year.value < 1600`.

```bash
printf 'Doe v. Roe, 400 F.3d 100 (7th Cir. 205)\n' | recite --stdin --only date-implausible
printf 'Doe v. Roe, 400 F.3d 100 (7th Cir. 2005)\n' | recite --stdin --only date-implausible
printf 'Doe v Roe (1300), 1 ER 1 (KB).\n' | recite --stdin --only date-implausible --schema mcgill
```

The rule code is in [`crates/recite-core/src/rules/court_date.rs`](../../crates/recite-core/src/rules/court_date.rs).

---

## `date-form`

**Severity: warning.** Topic: cases — court and date parenthetical.

| Manual | Rule number |
|---|---|
| ALWD (8th ed.) | 19.7, 31.1(h) |
| Bluebook (21st ed.) | R10.5(a), R10.5(b), R10.8.1 |
| Indigo Book (2d ed.) | R12.1, R12.4.1 |
| McGill Guide (9th ed.) | — |

**What it reports.** The parenthetical gives the wrong one of the two date forms. A case
cited to a print reporter carries a month or a day. A case cited to a commercial database
carries the year alone. Write the year alone for a print reporter. Write Month Day, Year for
a database, and abbreviate the month.

**Why the rule is correct.** ALWD 19.7 states both halves in two consecutive sentences.
Where the citation is to a print reporter, the parenthetical gives only the year the case
was decided. An opinion labelled "unpublished" is no exception: the Federal Appendix, like
any print reporter that carries such opinions, still takes the year alone. Where no
reporter carries the case, the parenthetical gives the exact day of decision, written Month
Day, Year with the month abbreviated.

ALWD 31.1(h) adds the looseleaf service, which is why the catalogue carries a second number.
It applies 19.7 to a case in a service, with one change: a decision in a looseleaf service
takes the full date, and one in a bound service takes the year alone. A service's decisions move from its looseleaf pages into a bound transfer binder, and the
guide's own transfer-binder example ends `(S.D.N.Y. 2003)`. The reporter's abbreviation
alone does not tell recite which date the citation needs.

The Indigo Book states the database half at R12.4.1: a pending-case citation must "include
the full calendar date of the decision in the following parenthetical, not just the year".

This project holds no copy of the Bluebook. Anthon's *The Bluebook Uncovered* (2020) gives
all three numbers in the row above. Rule 10.5(a) takes the year for a reported case. Rule
10.5(b) takes "the exact date (i.e., month, day, and year) of the decision, not just the
year" where the case is not in a reporter. Rule 10.8.1(a) repeats it for a commercial
database: "The date is the full date, not just the year". These numbers rest on that guide.
They are not verified against the book.

The McGill Guide gets an em dash. The rule does not exist under `mcgill`, and `--only
date-form --schema mcgill` is refused. The ninth edition treats unreported decisions at
3.12, and recite does not check the Canadian date form.

**How to validate it.**

**Warning.** Four conditions stop this rule. recite reports nothing for:

* a public domain citation, which carries its year at the front;
* a reporter its curated table has not vouched for, because nothing tells recite whether an
  imported reporter is print or looseleaf;
* a looseleaf reporter, which takes the exact date;
* a pre-split Fifth Circuit unit, which adds the month under ALWD 19.6(c)(2).

1. Read ALWD 19.7. Confirm that the two sentences cover the two forms.
2. Run the two counter-examples. recite reports one warning for each, in opposite
   directions.
3. Run the two positive examples. recite reports nothing.
4. Repeat the first counter-example under `--schema indigo`.

```bash
printf 'Doe v. Roe, 400 F.3d 100 (7th Cir. Jan. 5, 2005)\n' | recite --stdin --only date-form
printf 'Doe v. Roe, No. 04-1234, 2005 WL 123456, at *3 (N.D. Ill. 2005)\n' | recite --stdin --only date-form
printf 'Doe v. Roe, 400 F.3d 100 (7th Cir. 2005)\n' | recite --stdin --only date-form
printf 'Doe v. Roe, No. 04-1234, 2005 WL 123456, at *3 (N.D. Ill. Jan. 5, 2005)\n' | recite --stdin --only date-form
```

The rule code is in [`crates/recite-core/src/rules/court_date.rs`](../../crates/recite-core/src/rules/court_date.rs).

---

## `history-same-year`

**Severity: warning.** Topic: cases — subsequent history.

| Manual | Rule number |
|---|---|
| ALWD (8th ed.) | 19.8(d) |
| Bluebook (21st ed.) | R10.5(d) |
| Indigo Book (2d ed.) | — |
| McGill Guide (9th ed.) | — |

**What it reports.** The citation carries subsequent history, and both parentheticals give
the same year. Delete the year from the first parenthetical. Keep the court. The history
citation's parenthetical carries the year for both. A parenthetical that held only the year
goes with it, so `410 U.S. 113 (1973), reh'g denied` becomes `410 U.S. 113, reh'g denied`.
Under ALWD the rule reads subsequent history only, as 19.8(d) is worded: prior history
(`rev'g`, `aff'g`) keeps both years, and a citation before it that gives no year draws
`date-missing`. Under the Bluebook prior history is read too, as the example below shows.

**Why the rule is correct.** ALWD 19.8(d) states it. When the subsequent history comes in
the year the case was first reported, the full citation gives that year once only: in the
parenthetical of the history citation, not in the parenthetical of the cited decision.

The commands below use a decision of that kind. The Third Circuit decided
`Carman v. Carroll, 749 F.3d 192 (3d Cir.), rev'd, 574 U.S. 13 (2014).` in May 2014, and the
Supreme Court reversed it that November.

This project holds no copy of the Bluebook. Two third-party sources place the rule at Rule
10.5(d). Anthon's *The Bluebook Uncovered* (2020) states that where "the years of the
decisions are the same, you should omit the year from the parenthetical of the primary case
citation". It works the example
`Sharpe v. Laettner, 692 F.3d 32, 37 (4th Cir.), aff'g 800 F. Supp. 56 (M.D.N.C. 1992).` The
*New Jersey Manual on Style for Judicial Opinions* (2017) states the same rule. It cites
10.5(d) for it. The number rests on those two sources, not on the book.

The Indigo Book and the McGill Guide get em dashes. The rule does not exist under `indigo`
or `mcgill`, and `--only history-same-year` is refused under either schema.

**How to validate it.**

**Warning.** Anthon records an exception that recite does not apply. Keep the year where
either citation carries an exact date rather than a year alone. recite compares the two
years and reports the finding in that case too, but offers no edit when the cited
decision's parenthetical holds an exact date. Check a database citation with history by
hand. recite also finds the history through its own table of history phrases. The rule is
silent unless the words after the citation start with one, such as `rev'd` or `aff'd`.

1. Read ALWD 19.8(d) and its example.
2. Run the counter-example. recite reports one warning and offers to delete the year.
3. Run the positive example, which gives the year once. recite reports nothing.
4. Run the counter-example under `--schema bluebook`. recite reports the same warning at
   Bluebook R10.5(d).

```bash
printf "Carman v. Carroll, 749 F.3d 192 (3d Cir. 2014), rev'd, 574 U.S. 13 (2014)\n" | recite --stdin --only history-same-year
printf "Carman v. Carroll, 749 F.3d 192 (3d Cir.), rev'd, 574 U.S. 13 (2014)\n" | recite --stdin --only history-same-year
printf "Carman v. Carroll, 749 F.3d 192 (3d Cir. 2014), rev'd, 574 U.S. 13 (2014)\n" | recite --stdin --only history-same-year --schema bluebook
```

The rule code is in [`crates/recite-core/src/rules/court_date.rs`](../../crates/recite-core/src/rules/court_date.rs).

---

## `history-year-order`

**Severity: error.** Topic: cases — subsequent history.

| Manual | Rule number |
|---|---|
| ALWD (8th ed.) | 19.8, 19.9 |
| Bluebook (21st ed.) | R10.7 |
| Indigo Book (2d ed.) | — |
| McGill Guide (9th ed.) | — |

**What it reports.** A citation carries subsequent history, and the history citation's year
is earlier than the decision's. Or it carries prior history, and the history citation's year
is later. One of the two years is wrong.

**Why the rule is correct.** ALWD 19.8 is about what happened to the decision afterwards:
it asks the writer to check whether a later event has changed the weight the case carries
as precedent or as persuasion. Subsequent history happens after the decision, so it cannot
be dated before it. ALWD 19.9 defines prior history the other way, as the rulings that came
before the cited opinion was reported. Chart 19.4 gives the phrases in the present participle:
`aff'g`, `rev'g`. That earlier decision cannot be dated after the one that reversed it. The rule reads the years only, so
history from the same year is never reported.

This project holds no copy of the Bluebook. Rule 10.7 is the Bluebook's rule on prior and
subsequent history; the number rests on the Bluebook's own published table of contents,
which is free to read, and on the same third-party sources the `history-same-year` page
names.

**Why this is an error.** The two years contradict each other. Whichever is right, the
citation cannot be correct as written.

**A limit you must know.** recite finds the history through its own table of history
phrases. The rule is silent unless the words after the citation start with one, such as
`aff'd` or `cert. denied`. It is silent where either citation gives no year.

**How to validate it.**

1. Read ALWD 19.8 and 19.9.
2. Run the counter-example. recite reports one error on the history citation.
3. Run the positive example. recite reports nothing.

```bash
printf "Doe v. Roe, 400 F.3d 100 (7th Cir. 2005), aff'd, 550 U.S. 1 (2003).\n" | recite --stdin --only history-year-order
printf "Doe v. Roe, 400 F.3d 100 (7th Cir. 2005), aff'd, 550 U.S. 1 (2007).\n" | recite --stdin --only history-year-order
```

The rule code is in [`crates/recite-core/src/rules/history.rs`](../../crates/recite-core/src/rules/history.rs).

---

## `history-court-mismatch`

**Severity: warning.** Topic: cases — subsequent history.

| Manual | Rule number |
|---|---|
| ALWD (8th ed.) | 19.8, 19.9 |
| Bluebook (21st ed.) | R10.7 |
| Indigo Book (2d ed.) | — |
| McGill Guide (9th ed.) | — |

**What it reports.** A citation says a decision was affirmed, reversed or vacated, or that
certiorari, review or an appeal was granted, denied or dismissed, and the history citation
names a court that does not hear appeals from the court that decided the case. A district
court affirming a court of appeals. The Seventh Circuit affirming a Ninth Circuit decision.
Certiorari denied by a district court. For prior history the test runs the other way: the
cited court must be one that reviews the court of the earlier decision.

**Why the rule is correct.** ALWD 19.8 does not define subsequent history by the court
that acts, and 19.8(f) also counts an overruling by the same court and a later statute. But
the phrases this rule reads say that one court reviewed another's decision. Sidebar 19.6
treats certiorari that way. A pending appeal casts doubt on the decision below, so while
the review lasts, the citation of that decision has to tell the reader about it:
`cert. pending` while the petition awaits an answer, and `cert. granted` once the court
above has agreed to hear the case. recite holds that `aff'd`,
`rev'd` and their kin, and `aff'g` and `rev'g` in prior history under 19.9, name a higher
court in the same way, and a higher court is one that hears appeals from the lower. Which court
hears appeals from which is the judicial hierarchy the [authority](authority.md) rule
already encodes: the Supreme Court from every court, a court of appeals from the district
and bankruptcy courts of its circuit and from the specialised courts a statute puts under it
(the Federal Circuit, and the two emergency courts of appeals, from every district court; the
Fifth Circuit, before the split of 1 October 1981, from the districts now in the Eleventh),
a district court from its bankruptcy court, a state's court of last resort from the courts of
that state, and an intermediate court from the trial courts of its state. A court also acts
on its own decisions, on rehearing, so the same court is never reported.

The rule reads the phrase. `aff'd`, `rev'd`, `vacated`, `cert. denied`, `cert. granted`,
`appeal dismissed`, `perm. app. denied` and their kin say that one court reviewed another's
decision. `reh'g denied`, `modified`, `amended by`, `withdrawn`, `overruled by`,
`superseded by statute` and `as recognized in` do not: those may be the same court, an
agency, or an unrelated later case, and they are not put to the test.

**Why this is a warning and not an error.** The hierarchy is a table, and a court the table
places wrongly would draw the same finding as a citation that is wrong. The rule is silent
where either court is one recite cannot place: a court with no parenthetical whose reporter
does not identify it, a court abbreviation recite does not know, or a court imported from
courts-db rather than checked against Appendix 4.

**How to validate it.**

1. Read ALWD 19.8, Sidebar 19.6 and 19.9, and the "What binds what" table in the README.
2. Run the counter-example. recite reports one warning on the history citation and names
   both courts.
3. Run the positive example. recite reports nothing.
4. Run the counter-example with `reh'g denied` in place of `aff'd`. recite reports nothing,
   because the phrase does not say which court.

```bash
printf "Doe v. Roe, 400 F.3d 100 (9th Cir. 2005), aff'd, 500 F.3d 1 (7th Cir. 2007).\n" | recite --stdin --only history-court-mismatch
printf "Doe v. Roe, 400 F.3d 100 (7th Cir. 2005), aff'd, 550 U.S. 1 (2007).\n" | recite --stdin --only history-court-mismatch
printf "Doe v. Roe, 400 F.3d 100 (9th Cir. 2005), reh'g denied, 500 F.3d 1 (7th Cir. 2007).\n" | recite --stdin --only history-court-mismatch
```

The rule code is in [`crates/recite-core/src/rules/history.rs`](../../crates/recite-core/src/rules/history.rs),
and the hierarchy in [`crates/recite-core/src/authority.rs`](../../crates/recite-core/src/authority.rs).
