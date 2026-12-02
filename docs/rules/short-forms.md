# Short forms

Eight rules. They read the whole document, because a short form is correct only in
relation to the citations before it.

Read [the index](README.md) first. It gives the glossary, the four manuals, and the five
steps that validate any rule.

One of the four manuals is free to read, and three are not. This page quotes the Indigo
Book from its own text. It states the ALWD Guide's rules in recite's own words and gives
each rule number, which you can check in your own copy. For the Bluebook and the McGill
Guide it names a third-party source and quotes that source, never the book.

---

## `id-no-antecedent`

**Severity: error.** Topic: short citations — id.

| Manual | Rule number |
|---|---|
| ALWD (8th ed.) | 18.3(c) |
| Bluebook (21st ed.) | R4.1, B4 |
| Indigo Book (2d ed.) | R6.2.2 |
| McGill Guide (9th ed.) | 1.4.2 |

**What it reports.** The document holds `Id.` and no citation comes before it, or only an
internal cross-reference does (`See supra Part III.`), which 18.3(c) says id. may not stand
for. recite finds no authority for the word to point at. Cite the authority in full first.
Write `Id.` after that full citation. Text that has the shape of a citation recite does not
read — a constitution, a court rule, a book, a film — counts as an authority, and the rule
stays silent after it.

**Why the rule is correct.** ALWD 18.3(c) ties the word to the citation in front of it:
`id.` cites the source that the citation just before it cited.

The Indigo Book states the same tie at R6.2.2. It uses the short form to support a
statement that "refers to the same exact source cited in the immediately preceding
citation". A word that points at the preceding citation carries no meaning when no citation
precedes it. That is the whole of this rule.

The Bluebook is not free to read, and this page does not quote it. Dionne E. Anthon, *The
Bluebook Uncovered* (2020), written for the twenty-first edition, names "BP Rule B4 ... Rule
4.1" as the rules for the `id.` short form. The McGill Guide is also not free to read. The
University of Calgary Law Library's McGill Guide quick reference names Rule 1.4.2 as the
`Ibid` rule, and describes `Ibid` as a reference "to a source in the immediately preceding
footnote". Neither number is verified against the book itself.

**How to validate it.**

1. Read ALWD 18.3(c) and Indigo R6.2.2. Confirm that each ties the short form to the
   citation immediately before it.
2. Run the first command below. recite reports the error, because nothing precedes `Id.`
3. Run the second command. recite reports nothing, because the citation is full.
4. Add `--schema bluebook`, `--schema indigo` or `--schema mcgill` and repeat. Each schema
   reports the same error under its own rule number.

```bash
printf 'Id. at 164.\n' | recite --stdin --only id-no-antecedent
printf 'Roe v. Wade, 410 U.S. 113, 164 (1973).\n' | recite --stdin --only id-no-antecedent
```

The rule code is in [`crates/recite-core/src/rules/shortform.rs`](../../crates/recite-core/src/rules/shortform.rs).

---

## `id-after-string-cite`

**Severity: error.** Topic: short citations — id.

| Manual | Rule number |
|---|---|
| ALWD (8th ed.) | 18.3(c) |
| Bluebook (21st ed.) | R4.1 |
| Indigo Book (2d ed.) | R15.3.3 |
| McGill Guide (9th ed.) | 1.4.2 |

**What it reports.** The citation before `Id.` names two or more authorities. A reader
cannot tell which authority `Id.` means. Replace `Id.` with the short form of the one
authority you intend.

**Why the rule is correct.** ALWD 18.3(c) forbids the form after a string citation: where
the citation before it belongs to a string of several authorities, the writer may not use
`id.`

The Indigo Book gives the rule its own heading at R15.3.3, "Id. forbidden with string
citations and ambiguous references", and states that the preceding citation must cite one
source. Indigo R15.3.3 then prints the same passage twice, once correct and once incorrect.
The two manuals agree, so recite reports the error for both.

recite counts the authorities in the citation group before `Id.` It reports the error when
that group holds two or more. It ignores a citation inside an explanatory parenthetical,
which Indigo R15.3.3 treats as a citation within a citation rather than as a string.

This page does not quote the Bluebook. Anthon, *The Bluebook Uncovered* (2020), makes the
count the first test for the short form: "Does the immediately preceding citation in the
document cite only one authority?" That book names Rule 4.1 among the rules that answer it.
For the McGill Guide, the Canadian library guides read for this page describe `Ibid` as a
reference to the immediately preceding footnote. They do not state the string-citation case.
The McGill row therefore rests on the single-source premise, not on a rule text read at
1.4.2.

**How to validate it.**

1. Read ALWD 18.3(c) and Indigo R15.3.3. Confirm that each forbids the short form after a
   citation to more than one authority.
2. Run the first command below. recite reports the error and counts the two authorities.
3. Run the second command. recite reports nothing, because the writer names the case.
4. Add `--schema bluebook`, `--schema indigo` or `--schema mcgill` and repeat step 2.

```bash
printf 'See Roe, 410 U.S. at 164; Casey, 505 U.S. at 846. Id. at 850.\n' | recite --stdin --only id-after-string-cite
printf 'See Roe, 410 U.S. at 164; Casey, 505 U.S. at 846. Casey, 505 U.S. at 850.\n' | recite --stdin --only id-after-string-cite
```

The rule code is in [`crates/recite-core/src/rules/shortform.rs`](../../crates/recite-core/src/rules/shortform.rs).

---

## `id-stale`

**Severity: warning.** Topic: short citations — id.

| Manual | Rule number |
|---|---|
| ALWD (8th ed.) | 18.2 |
| Bluebook (21st ed.) | R4.1 |
| Indigo Book (2d ed.) | R6.2.2 |
| McGill Guide (9th ed.) | 1.4.2 |

**What it reports.** recite counts the blocks between `Id.` and the citation before it. A
block is one paragraph. The rule reports `Id.` when that count passes five. Replace `Id.`
with the short form of the authority.

**Why the rule is correct.** No manual states a number of paragraphs. ALWD 18.2 sets the
test by the reader instead. A short citation is right when the reader can tell which source
it means and can find that source's full citation fast.

The Indigo Book states the same test at R6.2.2: "do not use id. if it causes confusion or
does not save space". Distance across a page creates that confusion, so recite turns the
reader's test into a distance. The Bluebook and the McGill Guide are not free to read.
Anthon, *The Bluebook Uncovered* (2020), names Rule 4.1 for the `id.` short form, and the
University of Calgary quick reference names Rule 1.4.2 for `Ibid`. Neither source states a
distance either.

**Two limits you must know.** The distance of five blocks is recite's convention, not a rule
number from any manual. `id_max_block_gap` in `recite.toml` holds the number, and you can
change it. The count also runs from the last citation of any kind, including another `Id.`
A chain of `Id.`, one in each paragraph, therefore never goes stale, however long the chain
runs.

**How to validate it.**

1. Read ALWD 18.2 and Indigo R6.2.2. Confirm that each states a reader's test and no
   number.
2. Run the first command below. recite reports the warning and names the gap of seven
   blocks.
3. Run the second command. recite reports nothing, because the writer repeats the short
   form.
4. Write `id_max_block_gap = 2` under `[options]` in a `recite.toml` file. Lint the same
   document again. The gap recite accepts changes with the setting.

```bash
printf 'Roe v. Wade, 410 U.S. 113 (1973).\n\nOne.\n\nTwo.\n\nThree.\n\nFour.\n\nFive.\n\nSix.\n\nId. at 164.\n' | recite --stdin --only id-stale
printf 'Roe v. Wade, 410 U.S. 113 (1973).\n\nOne.\n\nTwo.\n\nThree.\n\nFour.\n\nFive.\n\nSix.\n\nRoe, 410 U.S. at 164.\n' | recite --stdin --only id-stale
```

The rule code is in [`crates/recite-core/src/rules/shortform.rs`](../../crates/recite-core/src/rules/shortform.rs).

---

## `id-form`

**Severity: error.** Topic: short citations — id.

| Manual | Rule number |
|---|---|
| ALWD (8th ed.) | 18.3(b), 18.3(d) |
| Bluebook (21st ed.) | R4.1 |
| Indigo Book (2d ed.) | R6.2.2 |
| McGill Guide (9th ed.) | 1.4.2 |

**What it reports.** The keyword carries the wrong word, the wrong case, the wrong period,
or a comma before `at`. The American manuals take `Id.`, and the McGill Guide takes `ibid`
with no period. recite reports `Ibid.`, `ID.`, `Id`, `Id..` and `Id., at` under the American
schemas. Write the keyword the way your manual writes it.

**Why the rule is correct.** ALWD 18.3(b) fixes the case, and 18.3(d) fixes what follows.
At the start of a short citation the word is `Id.`, with a capital. Anywhere else in a short
citation it is `id.`, in lower case.

Under ALWD 18.3(d), when a source with page numbers is cited again at a different page,
`id.` is followed by `at` and then the new page. Nothing stands between the keyword and
`at`, so the comma in `Id., at 164.` is wrong. ALWD 18.3(a) also separates the legal word
from the non-legal one: it records that `id.` does the work that `ibid.` does in nonlegal
citation systems. The Indigo Book states the same capitalisation at R6.2.2, and prints
`Id.` at the start of a citation sentence and `id.` inside one.

The McGill Guide is Canadian, and it uses a different word. This page does not quote it. The
Carleton University Library legal citation handout, which names the ninth edition of 2018,
prints the footnote `Ibid at para 26` and calls `ibid` the abbreviation of *ibidem*. That
handout shows both facts recite relies on: the word is `ibid`, and it carries no period.
The Bluebook is not free to read. Anthon, *The Bluebook Uncovered* (2020), states that
`ibid.` "is not a proper substitute for 'id.' under Bluebook rules".

**A limit you must know.** This rule reads the letters and the punctuation only. It does not
check the italics. ALWD 18.3(b) asks you to italicise `id.` and its period, and a separate
rule, `id-not-italic`, checks that. The separate rule works only on an input that carries
character formatting, such as a `.docx` file. Read [the typeface page](typeface.md) for it.

**How to validate it.**

1. Read ALWD 18.3(b) and 18.3(d), and Indigo R6.2.2. Confirm the capital letter, the
   period, and the bare `at`.
2. Run the first two commands below. recite reports the wrong word and then the comma.
3. Run the third command. recite reports `Id.` under the McGill schema, because that manual
   writes `Ibid`.
4. Send `Ibid at 164.` to the McGill schema. recite reports nothing.

```bash
printf 'Ibid. at 164.\n' | recite --stdin --only id-form
printf 'Id., at 164.\n' | recite --stdin --only id-form
printf 'Id. at 164.\n' | recite --stdin --schema mcgill --only id-form
```

The rule code is in [`crates/recite-core/src/rules/shortform.rs`](../../crates/recite-core/src/rules/shortform.rs).

---

## `supra-no-antecedent`

**Severity: error.** Topic: short citations — supra

| Manual | Rule number |
|---|---|
| ALWD (8th ed.) | 18.4(b) |
| Bluebook (21st ed.) | R4.2 |
| Indigo Book (2d ed.) | R6.2.3 |
| McGill Guide (9th ed.) | 1.4.3 |

**What it reports.** A citation uses `supra` with a name, and that name appears nowhere
earlier in the document. recite finds no earlier reference for `supra` to point back to.
Cite the source in full first, then use `supra`.

**Why the rule is correct.** ALWD 18.4(a) defines the word by the earlier citation, and
18.4(b) makes the order a requirement. `supra` may appear only after one full citation of
the source, and not where `id.` would do.

The Indigo Book states the same order at R6.2.3, which prints a full citation and then the
short citation `Vats, supra, at 100`. The Bluebook is not free to read. Anthon, *The
Bluebook Uncovered* (2020), states that the `supra` short form is right "when you have
previously provided the full citation to the authority", and names Rule 4.2(a). For the
McGill Guide, the University of Calgary quick reference names Rule 1.4.3 for `Supra` and
describes it as a reference "to a previously cited source". Neither number is verified
against the book itself.

**A limit you must know.** recite searches the earlier text for the name, not for a full
citation of that name. A name that appears only in a sentence of prose satisfies the check.
`Tribe wrote about this at length. Tribe, supra, at 42.` therefore passes, although the
document holds no full citation to Tribe. The rule catches the plainly missing antecedent,
and it misses the half-present one. A `supra` with a note number — `Tribe, supra note 5, at
42`, the academic form — names its antecedent's footnote itself, and is not checked: a
document exported without its notes, or with them after the text, would report every one.

**How to validate it.**

1. Read ALWD 18.4(b) and Indigo R6.2.3. Confirm that each requires an earlier full
   citation.
2. Run the first command below. recite reports the error and names the source it cannot
   find.
3. Run the second command. recite reports nothing, because the full citation comes first.
4. Add `--schema bluebook`, `--schema indigo` or `--schema mcgill` and repeat step 2.

```bash
printf 'Tribe, supra, at 42.\n' | recite --stdin --only supra-no-antecedent
printf 'Laurence H. Tribe, American Constitutional Law 42 (3d ed. 2000). Tribe, supra, at 55.\n' | recite --stdin --only supra-no-antecedent
```

The rule code is in [`crates/recite-core/src/rules/shortform.rs`](../../crates/recite-core/src/rules/shortform.rs).

---

## `supra-for-case`

**Severity: error.** Topic: short citations — supra

| Manual | Rule number |
|---|---|
| ALWD (8th ed.) | 18.4(b) |
| Bluebook (21st ed.) | R4.2(a) |
| Indigo Book (2d ed.) | R6.2.3 |
| McGill Guide (9th ed.) | — |

**What it reports.** A citation uses `supra` for a case, a statute, a constitution or a
regulation. Those sources carry short forms of their own. Replace `supra` with the short
form the manual gives that source, such as `Roe, 410 U.S. at 164`.

**Why the rule is correct.** ALWD 18.4(b) lists the sources the word cannot stand for.
`supra` does not point back to primary law: cases, enacted law, and legislative materials
among them.

ALWD 18.4(b) then permits the word for secondary sources, and it permits it for a
legislative hearing. The Indigo Book draws the same line at R6.2.3: it permits `supra` for
books, periodicals and internet sources, permits it for legislative hearings, and refuses it
for cases, statutes, constitutions, Restatements, model codes and regulations. The Bluebook
is not free to read. A Georgetown University Law Center Writing Center handout of 2021,
which cites Rule B4 and Rule 4.2, states that the two forms "should not be used for cases,
statutes, constitutions, legislative materials (except hearings), restatements, model codes,
or regulations". The subdivision letter in the table, `R4.2(a)`, is not verified against the
twenty-first edition.

The McGill Guide row holds an em dash because the Canadian system runs the other way. The
University of Calgary quick reference prints the footnote `Carter, supra note 1 at paras
123, 127, 147` for a Supreme Court of Canada decision. The McGill Guide therefore uses
`supra` for a case, and recite turns this rule off under the McGill schema.

**A limit you must know.** recite reports a case only when an earlier full citation in the
same document carries a matching party name. It reports a statute by the text of the name,
through `U.S.C.`, `C.F.R.` or `Const.` A bare `Roe, supra, at 164.` in a document that never
cites *Roe* in full produces no finding from this rule. recite also does not detect a
Restatement, a model code or a uniform law by name.

**How to validate it.**

1. Read ALWD 18.4(b) and Indigo R6.2.3. Confirm the list of sources each refuses, and the
   hearing each permits.
2. Run the first command below. recite reports the error, because the document cites *Roe*
   in full above.
3. Run the second command. recite reports nothing, because the writer uses the case short
   form.
4. Run the third command. recite refuses the rule under the McGill schema and names the
   three manuals that state it.

```bash
printf 'Roe v. Wade, 410 U.S. 113 (1973). Roe, supra, at 164.\n' | recite --stdin --only supra-for-case
printf 'Roe v. Wade, 410 U.S. 113 (1973). Roe, 410 U.S. at 164.\n' | recite --stdin --only supra-for-case
printf 'Roe v. Wade, 410 U.S. 113 (1973). Roe, supra, at 164.\n' | recite --stdin --schema mcgill --only supra-for-case
```

The rule code is in [`crates/recite-core/src/rules/shortform.rs`](../../crates/recite-core/src/rules/shortform.rs).

---

## `shortform-before-full`

**Severity: error.** Topic: short citations — cases

| Manual | Rule number |
|---|---|
| ALWD (8th ed.) | 18.2 |
| Bluebook (21st ed.) | R10.9, B10.2 |
| Indigo Book (2d ed.) | R15.2.1 |
| McGill Guide (9th ed.) | 1.4.1 |

**What it reports.** A short-form case citation stands before the full citation of that
case. recite finds the full citation later in the same document. Move the full citation
above the short form.

**Why the rule is correct.** ALWD 18.2 states the order in its first sentence: the full
citation comes first, and later references to the source take a short citation.

The Indigo Book states the same order at R15.2.1: "Once a case has been cited in full, you
may refer to the case by a short-citation form." Indigo R15.2.1 adds that the full citation
must stay easy to reach earlier in the text. A short form that runs first gives the reader a
name and a volume, and no court, no year and no first page.

The Bluebook is not free to read. The Georgetown Law Library Bluebook Guide states that "The
main rule that describes the short form for cases is Rule 10.9", and directs the writer to
Bluepages Rule B10.2 for briefs and memoranda. For the McGill Guide, the University of
Calgary quick reference names Rule 1.4.1 "Prior and Subsequent References to a Citation" and
places the short form after the first full citation. That source names the subject of Rule
1.4.1. It does not state the prohibition in those words.

**How to validate it.**

1. Read ALWD 18.2 and Indigo R15.2.1. Confirm that the full citation comes first.
2. Run the first command below. recite reports the error on the short form.
3. Run the second command. The same two citations in the other order produce nothing.
4. Add `--schema bluebook`, `--schema indigo` or `--schema mcgill` and repeat step 2.

```bash
printf 'Roe, 410 U.S. at 164. Roe v. Wade, 410 U.S. 113 (1973).\n' | recite --stdin --only shortform-before-full
printf 'Roe v. Wade, 410 U.S. 113 (1973). Roe, 410 U.S. at 164.\n' | recite --stdin --only shortform-before-full
```

The rule code is in [`crates/recite-core/src/rules/shortform.rs`](../../crates/recite-core/src/rules/shortform.rs).

---

## `shortform-unknown-antecedent`

**Severity: warning.** Topic: short citations — cases

| Manual | Rule number |
|---|---|
| ALWD (8th ed.) | 18.1(c), 18.2, 19.16(b) |
| Bluebook (21st ed.) | R10.9 |
| Indigo Book (2d ed.) | R15.2.1 |
| McGill Guide (9th ed.) | 1.4.1 |

**What it reports.** A short-form case citation names a reporter volume that no full
citation in the document names. The reader cannot reach the full citation from the short
one. Add the full citation, or correct the volume and the reporter in the short form.

**Why the rule is correct.** ALWD 18.1(c) asks for the full citation the first time a
source is cited. ALWD 18.2 then allows the short form only in later references, and asks
that it carry enough to tell the reader which source it is and to lead back to its full
citation.

ALWD 19.16(b) gives the case short form its components, and every one of them comes from
the earlier full citation: one party's name, with any procedural phrase; the volume; the
reporter; `at`; and the pinpoint.

Because the volume and the reporter are among those required components, a short form
such as `Casey, at 850.` falls short of ALWD 19.16(b): those two are what carry the reader
back to the case. The Indigo Book states the same condition at R15.2.1: the reference
must stay unambiguous, and the full citation must stay easy to reach earlier in the text. A
volume that appears nowhere in full leaves the reader with nothing to reach.

The Bluebook is not free to read. The Georgetown Law Library Bluebook Guide names Rule 10.9
as the case short-form rule, and lists the volume and the reporter among the elements of the
short form. For the McGill Guide, the University of Calgary quick reference names Rule 1.4.1
for prior and subsequent references. Neither number is verified against the book itself.

**A limit you must know.** recite matches the short form to a full citation on the reporter
volume and the reporter abbreviation only. It does not compare the party name. `Planned
Parenthood of Se. Pa. v. Casey, 505 U.S. 833, 846 (1992). Smith, 505 U.S. at 850.` therefore
passes, because a full citation to 505 U.S. exists. The severity is `warning` for this
reason. The rule is a heuristic, and it misses a wrong name in a right volume.

**How to validate it.**

1. Read ALWD 18.1(c), 18.2 and 19.16(b), and Indigo R15.2.1. Confirm that the full
   citation comes first, and that the volume and the reporter belong to the short form.
2. Run the first command below. recite reports the warning and names the volume it cannot
   find.
3. Run the second command. recite reports nothing, because the document cites *Casey* in
   full.
4. Run the third command. recite reports nothing, which shows the limit above.

```bash
printf 'Casey, 505 U.S. at 846.\n' | recite --stdin --only shortform-unknown-antecedent
printf 'Planned Parenthood of Se. Pa. v. Casey, 505 U.S. 833, 846 (1992). Casey, 505 U.S. at 850.\n' | recite --stdin --only shortform-unknown-antecedent
printf 'Planned Parenthood of Se. Pa. v. Casey, 505 U.S. 833, 846 (1992). Smith, 505 U.S. at 850.\n' | recite --stdin --only shortform-unknown-antecedent
```

The rule code is in [`crates/recite-core/src/rules/shortform.rs`](../../crates/recite-core/src/rules/shortform.rs).
