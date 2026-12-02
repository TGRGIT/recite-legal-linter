# Statutes and regulations

Fifteen rules. They read a citation to a code: the section symbol and its subdivisions, the
title number, the chapter or article, the code abbreviation, and the publication
parenthetical.

Three kinds of code are read. The **federal** ones, `U.S.C.` and `C.F.R.`, whose title
numbers recite knows; the **state, territorial and District of Columbia** compilations of
ALWD Appendix 1; and the **model codes, uniform laws and sentencing guidelines** of ALWD
Chapter 30. The last two arrive through
[`crates/recite-core/src/data/codes.toml`](../../crates/recite-core/src/data/codes.toml),
which carries 106 abbreviations across 60 jurisdictions and explains, at
its head, exactly what recite does and does not claim with them. **A code missing from that
table is not extracted and no rule fires on it** — the table can make recite quieter, never
wronger.

Read [the index](README.md) first. It gives the glossary, the four manuals, and the five
steps that validate any rule.

The McGill Guide states none of these rules, so every table below carries an em dash in its
row. The Canadian forms are separate rules: see [Canadian citations](canadian.md).

The Indigo Book is free to read, and this page quotes it. The ALWD Guide is not free, so
this page states its rules in recite's own words and gives each rule number, for you to read
the rule in your own copy. The Bluebook is not free either, and this project holds no copy.
Every Bluebook number below comes from the catalogue and is not verified against the
twenty-first edition.

---

## `section-symbol-missing`

**Severity: error.** Topic: statutes — section symbol.

| Manual | Rule number |
|---|---|
| ALWD (8th ed.) | 13.1 |
| Bluebook (21st ed.) | R12.3, R3.3 |
| Indigo Book (2d ed.) | R5.2.1 |
| McGill Guide (9th ed.) | — |

**What it reports.** The citation names a code and a section number, and the section symbol
is absent. Write `§` before the number.

**Why the rule is correct.** ALWD 13.1 gives the form. In a work whose only divisions are
sections, or only paragraphs, a pinpoint is written as `§` or `¶`, one space, and the
number or letter of the part cited.

The Indigo Book states the same form at R5.2.1: "Cite a section with the section symbol (§)
followed by a space and the section number."

**How to validate it.**

1. Read ALWD 13.1 and Indigo R5.2.1. Both name the symbol, the space and the number.
2. Run the counter-example. recite reports it and offers the symbol.

```bash
printf '42 U.S.C. 1983\n' | recite --stdin --only section-symbol-missing
```

3. Run the positive example. recite reports nothing.

```bash
printf '42 U.S.C. § 1983\n' | recite --stdin --only section-symbol-missing
```

The rule code is in [`crates/recite-core/src/rules/statute.rs`](../../crates/recite-core/src/rules/statute.rs).

---

## `section-symbol-spacing`

**Severity: error.** Topic: sections and paragraphs — symbol spacing.

| Manual | Rule number |
|---|---|
| ALWD (8th ed.) | 13.1(b) |
| Bluebook (21st ed.) | R6.2(c) |
| Indigo Book (2d ed.) | R5.2.1 |
| McGill Guide (9th ed.) | — |

**What it reports.** The section symbol touches the number that follows it. Put one space
between them.

**Why the rule is correct.** ALWD 13.1(b) gives three spacing commands, and this rule is the
first: a space after the symbol. The other two attach a subdivision to its section number
with nothing between them and close up a doubled symbol, `§§`.

**The Indigo Book softens this rule, and recite follows it.** The Indigo Inkling that opens
R16 accepts the closed-up form "for writers facing word-count pressure". recite therefore
makes the rule a warning under `--schema indigo` and an error under the other two manuals.
The catalogue records this in `[schema.indigo.severity]`.

**How to validate it.**

1. Read ALWD 13.1(b) and Indigo R5.2.1. Read the Indigo Inkling above R16.1 as well.
2. Run the counter-example under ALWD. recite reports an error.

```bash
printf '42 U.S.C. §1983\n' | recite --stdin --only section-symbol-spacing
```

3. Run the same text under `--schema indigo`. recite reports a warning, not an error.

```bash
printf '42 U.S.C. §1983\n' | recite --stdin --schema indigo --only section-symbol-spacing
```

The rule code is in [`crates/recite-core/src/rules/statute.rs`](../../crates/recite-core/src/rules/statute.rs).

---

## `section-symbol-plural`

**Severity: error.** Topic: sections and paragraphs — one symbol or two.

| Manual | Rule number |
|---|---|
| ALWD (8th ed.) | 13.1, 13.2(a), 13.2(c), 13.3(b) |
| Bluebook (21st ed.) | R3.3(b) |
| Indigo Book (2d ed.) | R5.2.1 |
| McGill Guide (9th ed.) | — |

**What it reports.** The citation uses one symbol for a span or a list of sections, or two
symbols for a single section. The rule reports both directions. It also reports two symbols
on subdivisions that sit inside one section.

**Why the rule is correct.** ALWD 13.1 doubles the symbol when a citation points at more
than one section or paragraph: `§§` or `¶¶`.

ALWD 13.2(c) and 13.3(b) state the exception for subdivisions of one section. 13.2(c) applies
the span rule, 13.2(a), and 13.3(b) applies the scattered-sections rule, 13.3(a). Each then
keeps the symbol single. So `17 U.S.C. § 107(1)–(4)` takes one symbol, because `(1)` to
`(4)` are parts of section 107.

**How to validate it.**

1. Read ALWD 13.1, then 13.2(c) and 13.3(b) for the exception.
2. Run each counter-example. recite reports all three.

```bash
printf '42 U.S.C. § 1981-1983\n' | recite --stdin --only section-symbol-plural
printf '42 U.S.C. §§ 1983\n' | recite --stdin --only section-symbol-plural
printf 'See 17 U.S.C. §§ 107(1)–(4).\n' | recite --stdin --only section-symbol-plural
```

3. Run the matching positive examples. recite reports nothing for `42 U.S.C. §§ 1981-1983`,
   `42 U.S.C. § 1983` or `See 17 U.S.C. § 107(1)–(4).`

The rule code is in [`crates/recite-core/src/rules/statute.rs`](../../crates/recite-core/src/rules/statute.rs).

---

## `section-et-seq`

**Severity: warning.** Topic: sections and paragraphs — spans.

| Manual | Rule number |
|---|---|
| ALWD (8th ed.) | 13.2(b) |
| Bluebook (21st ed.) | R3.3(b) |
| Indigo Book (2d ed.) | R5.2.3 |
| McGill Guide (9th ed.) | — |

**What it reports.** The citation ends a span with `et seq.` Write the last section instead.

**Why the rule is correct.** ALWD 13.2(b) discourages `et seq.`, which says no more than
that other sections come after the first, and wants the last section of the span written
out.

The Indigo Book is firmer at R5.2.3: "Do not use 'et seq.' for a span of sources."

**Why this is a warning and not an error.** ALWD writes "avoid", not "never". The Indigo
Book writes "do not". recite takes the softer of the two for all three manuals.

**How to validate it.**

1. Read ALWD 13.2(b) and Indigo R5.2.3. Compare the two verbs.
2. Run the counter-example. recite reports it.

```bash
printf 'See 29 U.S.C. §§ 201 et seq.\n' | recite --stdin --only section-et-seq
```

3. Run the positive example, `See 29 U.S.C. §§ 201-219.` recite reports nothing.

The rule code is in [`crates/recite-core/src/rules/statute.rs`](../../crates/recite-core/src/rules/statute.rs).

---

## `section-at-before-symbol`

**Severity: error.** Topic: sections and paragraphs — short citations.

| Manual | Rule number |
|---|---|
| ALWD (8th ed.) | 13.1(c) |
| Bluebook (21st ed.) | R3.3, R4.1 |
| Indigo Book (2d ed.) | R6.2.2, R5.3 |
| McGill Guide (9th ed.) | — |

**What it reports.** The word `at` stands before a section or paragraph symbol. Delete the
`at`. The preposition belongs before a page number only.

**Why the rule is correct.** ALWD 13.1(c) states it in one sentence. It bars `at` in front
of a section or paragraph symbol, and it names short citations as the place where this
matters most.

The Indigo Book states it twice. R6.2.2 says: "Use 'at' to indicate a pincite to a page. Do
not use 'at' with *Id.* followed by a section or paragraph pincite." Its examples are
`Id. at 1512`, `Id. § 9` and `Id. ¶ 12`. R5.3 states the paragraph half alone: "Do not use
'at' with ¶ citations."

**The catalogue used to say the Indigo Book was silent here.** That was wrong, and the
entry now carries `R6.2.2, R5.3`. If you hold a first-edition Indigo Book, those numbers
mean something else; read the warning in [the index](README.md).

**How to validate it.**

1. Read ALWD 13.1(c), then Indigo R6.2.2 and R5.3.
2. Run the counter-example. recite reports it and offers the symbol alone.

```bash
printf 'See 42 U.S.C. § 1983. A court may award the prevailing party a fee. Id. at § 1988(b).\n' | recite --stdin --only section-at-before-symbol
```

3. Repeat under `--schema indigo`. recite reports it there too, because the Indigo Book
   states the rule.

The rule code is in [`crates/recite-core/src/rules/statute.rs`](../../crates/recite-core/src/rules/statute.rs).

---

## `usc-title-invalid`

**Severity: error.** Topic: statutes — United States Code.

| Manual | Rule number |
|---|---|
| ALWD (8th ed.) | 21.2(b) |
| Bluebook (21st ed.) | R12.3 |
| Indigo Book (2d ed.) | R16.1.1 |
| McGill Guide (9th ed.) | — |

**What it reports.** The title number in front of `U.S.C.` is outside the range of titles
that exist. The citation cannot be correct.

**Why the rule is correct.** This rule rests on a fact about the Code, not on a manual. No
manual lists the titles. ALWD 21.2(b) gives the count, fifty-three titles in the Code as it
now stands, and records that Title 53 is reserved.

The Code numbers its titles 1 to 54. Title 53 is reserved and holds nothing, which is why
the count in use is fifty-three. recite reports a number above 54, and reports 53.

**How to validate it.**

1. Read ALWD 21.2(b). Compare its count with the highest title number in force.
2. Run both counter-examples. recite reports both.

```bash
printf '87 U.S.C. § 1983\n' | recite --stdin --only usc-title-invalid
printf '53 U.S.C. § 1\n' | recite --stdin --only usc-title-invalid
```

3. Run the positive examples, `42 U.S.C. § 1983` and `34 U.S.C. § 12601`. recite reports
   nothing for either.

The rule code is in [`crates/recite-core/src/rules/statute.rs`](../../crates/recite-core/src/rules/statute.rs).

---

## `usc-date-parenthetical`

**Severity: warning.** Topic: statutes — United States Code.

| Manual | Rule number |
|---|---|
| ALWD (8th ed.) | 21.2(f) |
| Bluebook (21st ed.) | R12.3.2 |
| Indigo Book (2d ed.) | R16.1.2 |
| McGill Guide (9th ed.) | — |

**What it reports.** A citation to a section of the current Code carries a year
parenthetical. The rule is **off by default under ALWD and the Indigo Book**, because both
make the year optional. It is on under the Bluebook.

**Why the rule is correct.** ALWD 21.2(f) makes the year optional. A statute in force,
cited to the official Code or to an unofficial edition of it, may carry the date of
publication, and need not.

The Indigo Book says the same at R16.1.2: "The year in a United States Code citation is
optional if the citation refers to the current codified statute."

So the rule cannot be a defect under those two manuals, and the catalogue switches it off
for them. It stays on under the Bluebook, whose R12.3.2 the catalogue records as requiring
the year. **This project holds no copy of the Bluebook, and that reading is not verified
against the twenty-first edition.** One validator reported that the twenty-first edition
made the year optional as well. No source that this project could reach settles it. If your
Bluebook makes the year optional, switch the rule off:

```toml
[severity]
"usc-date-parenthetical" = "off"
```

**How to validate it.**

1. Read ALWD 21.2(f) and Indigo R16.1.2. Both make the year optional.
2. Read your own Bluebook at R12.3.2. Decide whether it requires the year.
3. Run the counter-example under the Bluebook. recite reports it.

```bash
printf '42 U.S.C. § 1983 (2018)\n' | recite --stdin --schema bluebook --only usc-date-parenthetical
```

4. Run the same text under ALWD with no `--only`. recite reports nothing, because the rule
   is off. `--only` switches a rule back on, so `--only usc-date-parenthetical` reports it
   under ALWD as well.

The rule code is in [`crates/recite-core/src/rules/statute.rs`](../../crates/recite-core/src/rules/statute.rs).

---

## `code-abbreviation-form`

**Severity: warning.** Topic: statutes — code abbreviation.

| Manual | Rule number |
|---|---|
| ALWD (8th ed.) | 21.2(c), 25.1(b), 9.2(b) |
| Bluebook (21st ed.) | R12.3, T1 |
| Indigo Book (2d ed.) | R16.1.1 |
| McGill Guide (9th ed.) | — |

**What it reports.** The code abbreviation carries the wrong punctuation or the wrong
spacing. `USC` has no periods. `U. S. C.` has spaces inside it. Write `U.S.C.` The rule
reads `U.S.C.A.`, `U.S.C.S.` and `C.F.R.` the same way.

**Why the rule is correct.** ALWD rules give the form. 21.2(c) names the United States Code
as the official federal code and abbreviates it `U.S.C.` `C.F.R.`, in ordinary type, is how
25.1(b) abbreviates the Code of Federal Regulations. 9.2(b) closes the spaces inside each:
single letters that stand side by side in an abbreviation take no space between them. The
rule has two exceptions, a single capital that stands for an institutional entity and some
periodical names, and neither reaches these codes; 9.2(b) prints `U.S.C.` closed up.

The Indigo Book prints `U.S.C.` in every example under R16.1.1.

**How to validate it.**

1. Read ALWD 21.2(c) and 25.1(b) for the abbreviations and 9.2(b) for the spacing.
2. Run each counter-example. recite reports both and offers `U.S.C.`

```bash
printf '42 USC § 1983\n' | recite --stdin --only code-abbreviation-form
printf '42 U. S. C. § 1983\n' | recite --stdin --only code-abbreviation-form
```

3. Run the positive example, `42 U.S.C. § 1983`. recite reports nothing.

The rule code is in [`crates/recite-core/src/rules/statute.rs`](../../crates/recite-core/src/rules/statute.rs).

---

## `cfr-title-invalid`

**Severity: error.** Topic: regulations — Code of Federal Regulations.

| Manual | Rule number |
|---|---|
| ALWD (8th ed.) | 25.1(b), Sidebar 25.1 |
| Bluebook (21st ed.) | R14.2 |
| Indigo Book (2d ed.) | R19.1.1 |
| McGill Guide (9th ed.) | — |

**What it reports.** The title number in front of `C.F.R.` is outside the range 1 to 50.
The citation cannot be correct.

**Why the rule is correct.** This rule also rests on a fact about the source, not on a
manual rule. ALWD 25.1(b) requires a title number but does not list the titles. ALWD's
Sidebar 25.1 gives the count: the C.F.R. has fifty titles, and each title covers one broad
area of federal regulation.

**How to validate it.**

1. Read ALWD 25.1(b) and its Sidebar 25.1. Confirm the count of fifty.
2. Run the counter-example. recite reports it.

```bash
printf '87 C.F.R. § 1.1\n' | recite --stdin --only cfr-title-invalid
```

3. Run the positive example, `17 C.F.R. § 240.10b-5 (2025)`. recite reports nothing.

The rule code is in [`crates/recite-core/src/rules/statute.rs`](../../crates/recite-core/src/rules/statute.rs).

---

## `cfr-date-missing`

**Severity: warning.** Topic: regulations — Code of Federal Regulations.

| Manual | Rule number |
|---|---|
| ALWD (8th ed.) | 25.1(d) |
| Bluebook (21st ed.) | R14.2 |
| Indigo Book (2d ed.) | R19.1.1 |
| McGill Guide (9th ed.) | — |

**What it reports.** A citation to the Code of Federal Regulations carries no year. Add the
year of the edition you read, in parentheses at the end.

**Why the rule is correct.** The C.F.R. is the opposite case from the United States Code.
ALWD 25.1(d) requires the year. Cite the current edition unless you mean an earlier one,
and give the year the volume was published, in parentheses.

The Indigo Book gives the year in its template at R19.1.1 —
`<title number of C.F.R. provision> C.F.R. § <section number> <(year published)>` — and in
both of its examples, `36 C.F.R. § 272.1 (2020)` and `21 C.F.R. § 133.113 (2020)`.

**How to validate it.**

1. Read ALWD 25.1(d) and Indigo R19.1.1. Compare them with ALWD 21.2(f), which makes the
   U.S.C. year optional. The two sources differ, and recite follows the difference.
2. Run the counter-example. recite reports it.

```bash
printf 'See 17 C.F.R. § 240.10b-5.\n' | recite --stdin --only cfr-date-missing
```

3. Run the positive example, `See 17 C.F.R. § 240.10b-5 (2025).` recite reports nothing.

The rule code is in [`crates/recite-core/src/rules/statute.rs`](../../crates/recite-core/src/rules/statute.rs).

---

## `section-subdivision-spacing`

**Severity: error** (warning under the Indigo Book). Topic: sections and paragraphs — symbol
spacing.

| Manual | Rule number |
|---|---|
| ALWD (8th ed.) | 13.1(b) |
| Bluebook (21st ed.) | R3.3, R6.2(c) |
| Indigo Book (2d ed.) | R5.2.1 |
| McGill Guide (9th ed.) | — |

**What it reports.** A space stands between a section number and its own subdivision:
`§ 250.2 (a)` for `§ 250.2(a)`, `17 U.S.C. § 107 (a)` for `17 U.S.C. § 107(a)`.

**Why the rule is correct.** This rule is the second of the three spacing commands that
ALWD 13.1(b) gives, one to a sentence, and that `section-symbol-spacing` lists: a
subdivision attaches to its section number with no space between.

`section-symbol-spacing` above checks the first command; this rule checks the second. No
rule checks the third: recite does not report `§ §` or `¶ ¶`. A fourth sentence of 13.1(b)
puts subdivisions in parentheses when the source does not punctuate them; no rule checks
that either.

**The hard part is not the space.** It is telling a subdivision from the other parentheticals
a citation ends in, because they all wear the same brackets:

| | |
|---|---|
| `17 U.S.C. § 107 (a)` | subdivision — reported |
| `42 U.S.C. § 1983 (2018)` | publication year — correct |
| `5 U.S.C.A. § 572 (West)` | publisher — correct |
| `Mass. Gen. Laws Ann. ch. 272, § 53 (West 2026)` | publisher and year — correct |

recite reads the contents: a subdivision is short and is not capitalised the way a name is —
digits, lower-case letters, a single capital, or upper-case Roman numerals. **The first
version of this test asked only for length and alphanumerics, and `West` is four letters**,
so the Indigo Book's own `5 U.S.C.A. § 572 (West)` — which it prints as correct — was
reported. The golden suite caught it; `clean-publisher-alone-is-not-a-subdivision` in the
corpus keeps it caught.

**The Indigo Book softens this rule, as it softens `section-symbol-spacing`.** Same Inkling,
same reasoning, same `[schema.indigo.severity]` entry.

**How to validate it.**

1. Read ALWD 13.1(b). Count the spacing commands in it: there are three. recite has a rule
   for the first two.
2. Run the counter-examples. recite reports both.

```bash
printf 'It requires tumultuous behavior. Model Penal Code § 250.2 (1)(a) (A.L.I. 1962).\n' | recite --stdin --only section-subdivision-spacing
printf 'The exception is at 17 U.S.C. § 107 (a).\n' | recite --stdin --only section-subdivision-spacing
```

3. Run the four rows of the table above. recite reports the first and nothing else.

The rule code is in [`crates/recite-core/src/rules/statute.rs`](../../crates/recite-core/src/rules/statute.rs);
the predicate it turns on is `is_subdivision` in
[`crates/recite-core/src/parse/scanner/statute.rs`](../../crates/recite-core/src/parse/scanner/statute.rs), shared
with the scanner so the two cannot disagree.

---

## `code-divider-comma`

**Severity: error.** Topic: statutes — state codes.

| Manual | Rule number |
|---|---|
| ALWD (8th ed.) | App. 1 |
| Bluebook (21st ed.) | T1 |
| Indigo Book (2d ed.) | R16.2 |
| McGill Guide (9th ed.) | — |

**What it reports.** A state code addresses its section through a chapter, title or article,
and there is no comma between that subdivision and the section symbol:
`Mass. Gen. Laws Ann. ch. 272 § 53` for `Mass. Gen. Laws Ann. ch. 272, § 53`.

**Why the rule is correct.** Not from a numbered rule — from Appendix 1's templates, which
are the form. The Massachusetts template gives the chapter, then a comma, then the section
symbol and the section, then the publisher and the year.

**This rule rests on a count, and the count is exact.** Fifteen of Appendix 1's statutory
templates give both a subdivision and a section. All fifteen print the comma; none omits it.
They are Delaware (two), Maine (three), Massachusetts (three), Oklahoma (two), Puerto Rico,
Texas (one — `Tex. Rev. Civ. Stat. Ann.`), Vermont (two) and the Virgin Islands.

**Louisiana is not among them, and this page said it was.** Eight further templates STOP at
the subdivision and give no section — all five Louisiana codes (`La. Civ. Code Ann. art.
2315`) and three of the Texas ones (`Tex. Code Crim. Proc. Ann. art. 38.23`). They have
nothing for a comma to separate them from, so the rule is silent on them. The table records
which is which in `divider_terminal`, and the parser needs it for more than this rule:
without it there is no way to tell a complete article citation from a Massachusetts one that
has lost its section symbol, and recite reported both or neither.

**The divider itself is checked against the table.** ALWD gives Connecticut no chapter
element at all, and `Conn. Gen. Stat. ch. 926 § 52-577` used to draw this rule — a rule
whose whole basis is the fifteen templates above. The pattern accepts `ch.`, `tit.`, `art.`
and `pt.` after any code name, so the table is what says which of them that code really
has.

**How to validate it.**

1. Open ALWD Appendix 1 at Massachusetts and read the statutory compilation templates. Then
   Vermont, then Delaware. Look for one that omits the comma.
2. Run the counter-examples. recite reports both and offers the comma.

```bash
printf 'The offence is defined in Mass. Gen. Laws Ann. ch. 272 § 53 (West 2026).\n' | recite --stdin --only code-divider-comma
printf 'See Vt. Stat. Ann. tit. 13 § 1026 (2024).\n' | recite --stdin --only code-divider-comma
```

3. Run the positive examples. recite reports nothing for either.

```bash
printf 'The offence is defined in Mass. Gen. Laws Ann. ch. 272, § 53 (West 2026).\n' | recite --stdin --only code-divider-comma
printf 'See Tex. Code Crim. Proc. Ann. art. 38.23 (West 2005).\n' | recite --stdin --only code-divider-comma
```

The rule code is in [`crates/recite-core/src/rules/statute.rs`](../../crates/recite-core/src/rules/statute.rs).

---

## `code-publisher-comma`

**Severity: error.** Topic: statutes — publication parenthetical.

| Manual | Rule number |
|---|---|
| ALWD (8th ed.) | 21.2(f) |
| Bluebook (21st ed.) | R12.3.1(d) |
| Indigo Book (2d ed.) | R16.1.2 |
| McGill Guide (9th ed.) | — |

**What it reports.** A comma stands between the publisher and the year of a statute's
publication parenthetical: `(West, 2026)` for `(West 2026)`.

**Why the rule is correct.** ALWD 21.2(f) puts one space there. The parenthetical of an
unofficial edition of the Code, in print or online, opens with the publisher's name. A writer
who gives the date puts the year after the name, with one space between them.

The comma is not wrong in general. The same rule gives it to a commercial database, and
what follows it there is the database's currency rather than a year. For an unofficial code
on a database, the publisher's name takes a comma, and the database's name and the currency
date that the database itself shows stand where the year would be.

So `(West, Westlaw through 2025)` is correct and `(West, 2026)` takes the punctuation of the
database form with the contents of the year form. **recite reads what follows the comma
before it reports anything**: a bare four-digit year is the year form with the database
form's punctuation; anything else is a database and is left alone.

**A note on how this one is parsed, because it is not obvious.** The publisher is read
straight out of the document rather than from the parenthetical the scanner classified.
recite decides a parenthetical is the court-and-date one by whether the text before its year
has a court's shape — and `West, ` does not, because of the comma. So `(West 2026)` arrives
classified and `(West, 2026)` arrives as an explanatory aside. Keying this rule off that
classification would have made it blind to exactly the form it exists to report.

**How to validate it.**

1. Read ALWD 21.2(f): the last sentence of its first paragraph, then its paragraph on
   commercial databases. The difference between them is one comma.
2. Run the counter-example. recite reports it and offers the space.

```bash
printf 'The offence is defined in Mass. Gen. Laws Ann. ch. 272, § 53 (West, 2026).\n' | recite --stdin --only code-publisher-comma
```

3. Run both positive examples — the year form and the database form. recite reports nothing
   for either.

```bash
printf 'The offence is defined in Mass. Gen. Laws Ann. ch. 272, § 53 (West 2026).\n' | recite --stdin --only code-publisher-comma
printf 'See U.C.C. § 9-109 (A.L.I. & Unif. L. Comm’n, Westlaw through 2025).\n' | recite --stdin --only code-publisher-comma
```

The rule code is in [`crates/recite-core/src/rules/statute.rs`](../../crates/recite-core/src/rules/statute.rs).

---

## `model-code-parenthetical`

**Severity: error.** Topic: model codes — publication parenthetical.

| Manual | Rule number |
|---|---|
| ALWD (8th ed.) | 30.3(a), 30.5(a), 30.6(a) |
| Bluebook (21st ed.) | R12.9.5 |
| Indigo Book (2d ed.) | R18 |
| McGill Guide (9th ed.) | — |

**What it reports.** A model code, uniform law or sentencing guideline is cited in full with
no publication parenthetical: `Model Penal Code § 250.2(1)(a)` for
`Model Penal Code § 250.2(1)(a) (A.L.I. 1962)`.

**Why the rule is correct.** ALWD 30.3(a) requires it and fixes its contents. Two things go
in the parentheses after the pinpoint: the promulgator's abbreviation, built from Appendices
3(B) and 3(E), and the year of adoption.

30.5(a) requires the parenthetical too, for the A.B.A.'s Model Rules and Model Code of
Professional Responsibility, and 30.6(a) for uniform laws, which it cites the way 21.2 cites
federal statutes. Both name the promulgator. But both ask for a different year: the year of
publication. Only 30.3(a) asks for the year of adoption. Complete citations look like
`Model Penal Code § 210.3 cmt. 5 (A.L.I. 1962)`, `Model Rules of Pro. Conduct r. 1.7
(A.B.A. 1983)` and `U.C.C. § 2-314(2)(c) (A.L.I. & Unif. L. Comm'n 2022)`. recite takes the
promulgator from `codes.toml`, so the message names the right one.

**recite does not guess the year.** The message leaves it as `<year>`. Under 30.3(a) — model
codes and the sentencing guidelines — it is the year of adoption; under 30.5(a) and 30.6(a)
— the A.B.A.'s codes and uniform laws — the year of publication, and the note says which.
30.3(a) is explicit that it is not the year of publication, and that an amended code takes
the year of its latest amendment, whether or not the provision cited changed then. That is a
fact about the code's history, not about the document, and nothing in recite's tables knows
it. This page dates the Model Penal Code 1962, the year the A.L.I. adopted it. The A.L.I.
has since approved revised articles, among them a new sexual assault article whose drafts
its members approved at the 2021 and 2022 Annual Meetings, and if those count as amendments
of the version cited, 30.3(a) would date every citation to the current code by the latest
of them, the section cited unchanged or not.

**Reported on the first reference only.** 30.4(a) makes every short citation after the first
drop the parenthetical. The full citation `Model Penal Code § 2.06(3)(a)(ii) (A.L.I. 1962)`
has the short form `Model Penal Code § 2.06(3)(a)(ii)`.

So asking for the parenthetical again on a later mention would be asking for the full
citation back. recite decides which reference is the first by the code, not by the provision
cited: after `Model Penal Code § 2.06(3)(a)(ii) (A.L.I. 1962)`, a citation to another
subdivision, `Model Penal Code § 2.06(3)(a)(i)`, takes no parenthetical. That much follows
30.4(b)FN, which asks whether the code itself has been cited, not the section. But its test
also has a time limit. In academic footnotes, a footnote repeats the full citation unless
that footnote, or one of the five before it, already cites the code in some form, id.
included. recite does not know footnote numbers, so it counts per document instead: a code
cited in full once is not reported again anywhere in the document, even after a gap of more
than five footnotes, where 30.4(b)FN would want the full citation, parenthetical and all,
back.

**The parenthetical follows the comment.** 30.3(a) puts comments, illustrations and other
subdivisions of that kind in the pinpoint, abbreviated by Appendix 3(C), so
`Model Penal Code § 210.3 cmt. 5 (A.L.I. 1962)` is complete, and the message keeps the
`cmt. 5` when it asks. The comment is dated as the code is, by 30.3(a)'s year of adoption
or of latest amendment, never by the year its volume of commentary was printed. The guide's
own comment example is dated by a publication year instead; where its examples and its rule
text part ways, this page follows the rule text.

**The parenthetical follows the whole pinpoint, a list or a span of subdivisions
included.** ALWD 13.3(b) cites scattered subdivisions within one section with one symbol
and commas — `28 U.S.C. § 1332(a), (c), (d)` — and 13.2(c) spans them with a dash or
`to` — `42 U.S.C. § 1988(a) to (c)`. So
`Model Penal Code § 250.2(1)(a), (c) (A.L.I. 1962)` and
`Model Penal Code § 250.2(1)(a) to (c) (A.L.I. 1962)` are complete, and recite looks for the
parenthetical after all of it. The section number itself takes in a list only while a
comma is followed by a parenthesised subdivision, because 13.3(a) separates a list with
commas alone: `§ 250.2(1)(a), (c) and (d) of which` ends at `(c)`, a comma after the
parenthetical the citation sits in — `(see § 1983(a)), (b) its history` — ends it at
`(a)`, and a following citation in a string is never taken in.

**How to validate it.**

1. Read ALWD 30.3(a) for the requirement and 30.4(a) for the exception.
2. Run the counter-example. recite reports it and names the promulgator.

```bash
printf 'The behaviour must be tumultuous. Model Penal Code § 250.2(1)(a).\n' | recite --stdin --only model-code-parenthetical
```

3. Run the positive examples. recite reports nothing for any of them — the second because the
   Model Rules pinpoint with `r.` rather than a section symbol, which 30.5(a) prescribes, and
   the last two because their parenthetical follows a list or a span of subdivisions, which
   13.3(b) and 13.2(c) prescribe.

```bash
printf 'The behaviour must be tumultuous. Model Penal Code § 250.2(1)(a) (A.L.I. 1962).\n' | recite --stdin --only model-code-parenthetical
printf 'See Model Rules of Pro. Conduct r. 1.7 (A.B.A. 1983).\n' | recite --stdin --only model-code-parenthetical
printf 'Model Penal Code § 250.2(1)(a), (c) (A.L.I. 1962).\n' | recite --stdin --only model-code-parenthetical
printf 'Model Penal Code § 250.2(1)(a) to (c) (A.L.I. 1962).\n' | recite --stdin --only model-code-parenthetical
```

4. Run a document that cites the code twice. recite reports the first and not the second.

```bash
printf 'Model Penal Code § 250.2(1)(a). The court disagreed. Alegata v. Commonwealth, 231 N.E.2d 201, 211 (Mass. 1967). But see Model Penal Code § 250.2(1)(a).\n' | recite --stdin --only model-code-parenthetical
```

The rule code is in [`crates/recite-core/src/rules/statute.rs`](../../crates/recite-core/src/rules/statute.rs).

---

## `code-prefer-official`

**Severity: warning. Off by default under ALWD and the Indigo Book; on under the Bluebook.**
Topic: statutes — choosing a code.

| Manual | Rule number |
|---|---|
| ALWD (8th ed.) | 21.1, App. 1 |
| Bluebook (21st ed.) | R12.2.1 |
| Indigo Book (2d ed.) | R16.2 |
| McGill Guide (9th ed.) | — |

**What it reports.** An unofficial statutory compilation is cited where Appendix 1 stars an
official one for the same jurisdiction: `Mass. Gen. Laws Ann.` (West's) where
`Mass. Gen. Laws` carries the red star.

**Why the rule is off under ALWD.** Because ALWD 21.1 states the preference and then
declines to require it. It prefers the official code, but it does not demand one, least of
all where the official code is hard to reach.

A preference a guide states and then declines to require is not a defect, and the annotated
code is what most writers can actually reach — a student on Westlaw has `Mass. Gen. Laws
Ann.` in front of them and the official compilation nowhere. So the check cannot be a
finding under ALWD, and the catalogue switches it off in the ALWD conventions, exactly as it
does `usc-date-parenthetical`. Turn it on where a house style asks for the official code:

```toml
[severity]
"code-prefer-official" = "warning"
```

**Why it is on under the Bluebook.** The catalogue records R12.2.1 as preferring the official
code. **This project holds no copy of the Bluebook and that reading is not verified against
the twenty-first edition.** If your Bluebook makes it optional, switch it off with the same
`[severity]` key.

**Where "official" comes from.** The red star (★) in ALWD Appendix 1, read row by row into
`codes.toml`, together with the red asterisk (*) that marks a source preferred for a national
audience. Appendix 1's own note warns that the star marks a source as official without
saying it is the one to prefer — which is why the table records both marks separately, and
why the message names the starred source rather than asserting it is better.

**How to validate it.**

1. Read ALWD 21.1, then Appendix 1 at Massachusetts. Note which compilation carries ★ and
   which carries ★*.
2. Run the counter-example under the Bluebook, where the rule is on. recite reports it.

```bash
printf 'The offence is defined in Mass. Gen. Laws Ann. ch. 272, § 53 (West 2026).\n' | recite --stdin --schema bluebook --only code-prefer-official
```

3. Run the same text under ALWD with no `--only`. recite reports nothing, because the rule
   is off. `--only` switches a rule back on, so `--only code-prefer-official` reports it
   under ALWD as well.
4. Run the positive example. recite reports nothing under either manual.

```bash
printf 'The offence is defined in Mass. Gen. Laws ch. 272, § 53 (2026).\n' | recite --stdin --schema bluebook --only code-prefer-official
```

The rule code is in [`crates/recite-core/src/rules/statute.rs`](../../crates/recite-core/src/rules/statute.rs).
