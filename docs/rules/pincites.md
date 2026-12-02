# Pincites and page spans

Thirteen rules. They read the page numbers of a citation: the pinpoint page, the span, and
the star page.

Read [the index](README.md) first. It gives the glossary, the four manuals, and the five
steps that validate any rule.

This page quotes the Indigo Book, which is free to read. The ALWD Guide is not free, so this
page states its rules in recite's own words and gives each rule number, for you to read the
rule in your own copy. The Bluebook and the McGill Guide are not free to read either. Every
Bluebook number and every McGill number below therefore names the third-party source it
rests on.

Three sources outside the four manuals carry the numbers this page cannot read directly.

* **Anthon.** Dionne E. Anthon, *The Bluebook Uncovered: A Practical Guide to Mastering
  Legal Citation* (2020). The book is written for the twenty-first edition of the Bluebook.
* **Kirwin.** Kenneth F. Kirwin, *Bluebook Citation* (William Mitchell College of Law).
  The guide reproduces the headings and the text of the Bluepages. It does not name the
  Bluebook edition it follows.
* **The McGill table of contents.** Thomson Reuters publishes the ninth edition's own table
  of contents as a product file. It gives section 3.6 the heading "Pinpoint", with 3.6.1
  "General Form" and 3.6.2 "Cited Reporter". It gives no rule text.

The ALWD Guide footnotes many of its rules with a bare number in the Bluebook's own
notation, such as `3.2(a)` or `B10.1.2`. No chapter read for this page states that
convention. This page therefore treats such a footnote as a pointer to a Bluebook rule, and
never as the Bluebook's text.

---

## `pincite-before-first-page`

**Severity: error.** Topic: cases — pinpoint citation.

| Manual | Rule number |
|---|---|
| ALWD (8th ed.) | 12.2(b) |
| Bluebook (21st ed.) | R3.2(a) |
| Indigo Book (2d ed.) | R11.7 |
| McGill Guide (9th ed.) | 3.6 |

**What it reports.** The citation gives a first page and a pinpoint page. The pinpoint page
is lower than the first page. Correct the pinpoint page, or correct the first page. One of
the two numbers is wrong.

**Why the rule is correct.** No manual states this rule in these words. The rule follows
from two definitions and from arithmetic. ALWD 12.1(a) calls the first page the initial
page: the page that a paginated source starts on. ALWD 12.2(a) then defines the pinpoint
page as a page within the cited source. The Indigo Book states the order at R11.7:

> In a full citation to a case, include a pincite after the first page where the case is
> found in the reporter.

An opinion occupies its first page and the pages after it. A page below the first page
belongs to the opinion before it in the volume. The pinpoint page then names a different
case. The arithmetic, not a manual, is what makes the citation wrong.

The Bluebook number R3.2(a) comes from the ALWD Guide's own footnote at 12.2(b), which
reads `3.2(a), B10.1.2`. Anthon gives the same pair for a case pincite. The Bluebook's text
is not verified against the 21st edition. The McGill number 3.6 comes from the McGill table
of contents, which shows that 3.6 is the pinpoint section. The text of McGill 3.6 is not
read.

**A limit you must know.** recite skips three kinds of citation: a database citation, a
public domain citation and a neutral citation. The number after the database code or the
court identifier is a document number, not a page. No pinpoint page can precede it. recite
skips a public domain citation only where it recognises one. Arkansas's form,
`2011 Ark. 474`, has the shape of a reporter citation, and recite can read it as one.

**How to validate it.**

1. Read ALWD 12.1(a) and 12.2(a). Confirm that the first page starts the opinion and that
   the pinpoint page is a page of the same opinion.
2. Read Indigo R11.7. Confirm that the pincite follows the first page.
3. Open the opinion in a free database such as CourtListener. Read the first page from the
   reporter citation, then confirm that the pinpoint page is higher.
4. Run the counter-example. recite reports it and names both numbers.
5. Run the positive example. recite reports nothing.
6. Run the counter-example again under `--schema mcgill`. The rule exists for all four
   manuals, so recite reports it and prints McGill 3.6.

```bash
printf 'United States v. Nixon, 418 U.S. 683, 68 (1974)\n' | recite --stdin --only pincite-before-first-page
printf 'United States v. Nixon, 418 U.S. 683, 707 (1974)\n' | recite --stdin --only pincite-before-first-page
printf 'United States v. Nixon, 418 U.S. 683, 68 (1974)\n' | recite --stdin --only pincite-before-first-page --schema mcgill
```

The rule code is in [`crates/recite-core/src/rules/pincite.rs`](../../crates/recite-core/src/rules/pincite.rs).

---

## `pincite-inverted-range`

**Severity: error.** Topic: page numbers — spans.

| Manual | Rule number |
|---|---|
| ALWD (8th ed.) | 12.3 |
| Bluebook (21st ed.) | R3.2(a) |
| Indigo Book (2d ed.) | R5.1.2 |
| McGill Guide (9th ed.) | 3.6 |

**What it reports.** A pinpoint span gives two page numbers. The second number is lower
than the first. Reverse the two numbers, or correct the digits. recite expands an elided
concluding number first, so it reports `715-11` as well as `715-711`.

**Why the rule is correct.** ALWD 12.3 tells you what a span is: the citation gives the page
the span begins on and the page it ends on.

The Indigo Book says the same at R5.1.2, where a span of pages is joined by a hyphen or an
en dash, or by `to` when clarity calls for it.

Neither manual states the direction of a span, because a beginning and an ending carry
it. A span whose end precedes its beginning names no pages at all. The rule therefore
rests on arithmetic, and the rule number points at the rule that defines the span.

The Bluebook number R3.2(a) comes from the ALWD Guide's footnote at 12.3. Anthon states
the span form at B10.1.2 and Rule 3.2(a). The Bluebook's text is not verified against the
21st edition. The McGill number 3.6 comes from the McGill table of contents.
The text of McGill 3.6 is not read.

**How to validate it.**

1. Read ALWD 12.3 and Indigo R5.1.2. Confirm that a span runs from a beginning page to an
   ending page.
2. Run the counter-example. recite reports it and prints the expanded span.
3. Run the elided counter-example `715-11`. recite expands `11` to `711` and reports it.
4. Run the positive example. recite reports nothing.
5. Run the counter-example under `--schema mcgill`. recite reports it and prints McGill 3.6.

```bash
printf 'United States v. Nixon, 418 U.S. 683, 715-711 (1974)\n' | recite --stdin --only pincite-inverted-range
printf 'United States v. Nixon, 418 U.S. 683, 715-11 (1974)\n' | recite --stdin --only pincite-inverted-range
printf 'United States v. Nixon, 418 U.S. 683, 711-15 (1974)\n' | recite --stdin --only pincite-inverted-range
printf 'United States v. Nixon, 418 U.S. 683, 715-711 (1974)\n' | recite --stdin --only pincite-inverted-range --schema mcgill
```

The rule code is in [`crates/recite-core/src/rules/pincite.rs`](../../crates/recite-core/src/rules/pincite.rs).

---

## `page-range-abbreviated`

**Severity: warning.** Topic: page numbers — elision in a span.

| Manual | Rule number |
|---|---|
| ALWD (8th ed.) | 12.3 |
| Bluebook (21st ed.) | R3.2(a) |
| Indigo Book (2d ed.) | R5.1.2 |
| McGill Guide (9th ed.) | — |

**What it reports.** A span of pages writes the concluding number in full. Both numbers are
100 or higher, and they agree on every digit except the last two. Drop the repetitious
digits and keep the last two: write `711-15`, not `711-715`.

**Why the rule is correct.** ALWD 12.3 states the contraction and its threshold. When the
page numbers in a span are 100 or higher, the concluding number loses its repeated digits
and keeps its last two.

The Indigo Book states the contraction at R5.1.2 with no threshold and with an escape:
"Drop all digits except the last two, unless needed for clarity." The two manuals differ on
the threshold. recite follows the ALWD threshold for all three American schemas, because a
span below page 100 has no repetitious digits to drop.

Anthon states the same contraction for the Bluebook at B10.1.2 and Rule 3.2(a). Drop the
repetitive digits except the last two, where the concluding page number runs to more than
two digits. The ALWD Guide's footnote at this sentence of 12.3 also reads `3.2(a)`. The
Bluebook's own text is not verified against the 21st edition.

The McGill Guide gets an em dash. The catalogue does not list this rule for McGill, so the
rule does not exist for that schema. `--only page-range-abbreviated --schema mcgill` fails
with an explanatory message.

**A limit you must know.** recite reports the contraction only where it is unambiguous.
The two numbers must agree on every digit but the last two. A span that crosses a hundred
boundary, such as `698-702`, is left alone. recite does not decide whether the
contracted form stays clear there.

**How to validate it.**

1. Read ALWD 12.3 and Indigo R5.1.2. Note the threshold in ALWD and its absence in Indigo.
2. Run the counter-example. recite reports it and offers the contracted span.
3. Run the positive example. recite reports nothing.
4. Run the counter-example under `--schema bluebook` and `--schema indigo`. recite reports
   it under both and prints the manual's own number.
5. Run the span `698-702`. recite reports nothing, because the span crosses a hundred
   boundary.

```bash
printf 'United States v. Nixon, 418 U.S. 683, 711-715 (1974)\n' | recite --stdin --only page-range-abbreviated
printf 'United States v. Nixon, 418 U.S. 683, 711-15 (1974)\n' | recite --stdin --only page-range-abbreviated
printf 'United States v. Nixon, 418 U.S. 683, 711-715 (1974)\n' | recite --stdin --only page-range-abbreviated --schema bluebook
printf 'United States v. Nixon, 418 U.S. 683, 698-702 (1974)\n' | recite --stdin --only page-range-abbreviated
```

The rule code is in [`crates/recite-core/src/rules/pincite.rs`](../../crates/recite-core/src/rules/pincite.rs).

---

## `page-range-over-elided`

**Severity: warning.** Topic: page numbers — elision in a span.

| Manual | Rule number |
|---|---|
| ALWD (8th ed.) | 12.3 |
| Bluebook (21st ed.) | R3.2(a) |
| Indigo Book (2d ed.) | R5.1.2 |
| McGill Guide (9th ed.) | — |

**What it reports.** A span contracts its concluding number to one digit. Restore the
second digit: write `711-15`, not `711-5`.

**Why the rule is correct.** This rule is ALWD 12.3 read the other way. The guide keeps the
last two digits of the concluding number. The number two sets a floor as well as a
ceiling. A
concluding number of one digit drops a digit the rule keeps. The reader cannot tell whether
`711-5` means page 715 or page 5.

The Indigo Book states the same count at R5.1.2: "Drop all digits except the last two."
Anthon states it for the Bluebook at B10.1.2 and Rule 3.2(a). The ALWD Guide's footnote at
this sentence of 12.3 reads `3.2(a)`. The Bluebook's own text is not verified against the
21st edition.

The McGill Guide gets an em dash. The catalogue does not list this rule for McGill, so the
rule does not exist for that schema.

**A limit you must know.** recite reports this only where the first number is 100 or higher
and the concluding number carries one digit. A span below page 100, such as `64-5`, holds
no repetitious digits, so the check does not apply to it.

**How to validate it.**

1. Read ALWD 12.3 and Indigo R5.1.2. Confirm that both keep exactly two digits.
2. Run the counter-example. recite reports it and offers the two-digit form.
3. Run the positive example. recite reports nothing.
4. Run the counter-example under `--schema indigo`. recite reports it and prints Indigo
   R5.1.2.

```bash
printf 'United States v. Nixon, 418 U.S. 683, 711-5 (1974)\n' | recite --stdin --only page-range-over-elided
printf 'United States v. Nixon, 418 U.S. 683, 711-15 (1974)\n' | recite --stdin --only page-range-over-elided
printf 'United States v. Nixon, 418 U.S. 683, 711-5 (1974)\n' | recite --stdin --only page-range-over-elided --schema indigo
```

The rule code is in [`crates/recite-core/src/rules/pincite.rs`](../../crates/recite-core/src/rules/pincite.rs).

---

## `page-span-em-dash`

**Severity: warning.** Topic: page numbers — spans.

| Manual | Rule number |
|---|---|
| ALWD (8th ed.) | 12.3 |
| Bluebook (21st ed.) | R3.2(a) |
| Indigo Book (2d ed.) | R5.1.2 |
| McGill Guide (9th ed.) | — |

**What it reports.** A span of pages uses an em dash (—) to join its two numbers. Replace
the em dash with a hyphen (-) or an en dash (–).

**Why the rule is correct.** ALWD 12.3 allows three joiners in a span: the hyphen, the en
dash and, only where a dash would leave the reader unsure, `to`. The guide's Sidebar 12.2
then names the em dash and rules it out for a span of numbers.

The Indigo Book states the same list at R5.1.2 and explains the three marks in its "Indigo
Inkling" below that rule. There the em dash belongs to prose. It breaks a thought, it
isolates a concluding phrase, or it sets off a parenthetical explanation. Neither manual
gives the em dash a role between two numbers.

Anthon states the span joiner for the Bluebook at B10.1.2 and Rule 3.2(a): a hyphen or an
en dash. The ALWD Guide's footnote at the joiner sentence of 12.3 reads `3.2(a)`. The
Bluebook's own text is not verified against the 21st edition.

The McGill Guide gets an em dash in the table. The catalogue does not list this rule for
McGill, so the rule does not exist for that schema.

**A limit you must know.** recite reads the character in the file. It cannot tell an em
dash the writer typed from one a word processor produced by autocorrect. A hyphen and an en
dash both pass. The check tells you nothing about which of the two your house style
wants.

**How to validate it.**

1. Read ALWD 12.3 and its Sidebar 12.2. Confirm the three joiners and the bar on the em
   dash.
2. Read Indigo R5.1.2 and the Indigo Inkling after it. Confirm the same three marks.
3. Run the counter-example. recite reports it and offers the hyphen form.
4. Run the positive example. recite reports nothing.
5. Replace the em dash with an en dash (–) and run it again. recite reports nothing.

```bash
printf 'United States v. Nixon, 418 U.S. 683, 711—15 (1974)\n' | recite --stdin --only page-span-em-dash
printf 'United States v. Nixon, 418 U.S. 683, 711-15 (1974)\n' | recite --stdin --only page-span-em-dash
printf 'United States v. Nixon, 418 U.S. 683, 711—15 (1974)\n' | recite --stdin --only page-span-em-dash --schema indigo
```

The rule code is in [`crates/recite-core/src/rules/pincite.rs`](../../crates/recite-core/src/rules/pincite.rs).

---

## `consecutive-pages-listed`

**Severity: warning.** Topic: page numbers — spans.

| Manual | Rule number |
|---|---|
| ALWD (8th ed.) | 12.3 |
| Bluebook (21st ed.) | R3.2(a) |
| Indigo Book (2d ed.) | R11.7.1, R11.7.2 |
| McGill Guide (9th ed.) | — |

**What it reports.** A pinpoint lists two pages that run consecutively, separated by a
comma. Join them into a span: write `707-08`, not `707, 708`.

**Why the rule is correct.** The manuals give the two forms separate jobs. ALWD 12.3 covers
consecutive pages. A pinpoint to material on pages that follow one another, which it calls
a page span, gives the first and the last page of the span.

ALWD 12.4 then covers pages that do not run consecutively, and tells you to separate those
with a comma. The Indigo Book draws the same line across two rules. R11.7.1 reads: "Use a
comma or commas to indicate a pincite to multiple non-sequential pages." R11.7.2 reads:
"Use a hyphen or en dash to indicate a pincite to a span of pages." A comma between
consecutive pages therefore uses the form the manuals reserve for the other case.

Anthon states both forms for the Bluebook at B10.1.2 and Rule 3.2(a). Commas and spaces
separate non-consecutive pages. A hyphen or an en dash joins consecutive pages. The
Bluebook's own text is not verified against the 21st edition.

The McGill Guide gets an em dash. The catalogue does not list this rule for McGill, so the
rule does not exist for that schema.

**A limit you must know.** recite compares only parts of the pinpoint that stand next to
each other. A footnote reference between the two pages stops the comparison, so
`712 n.19, 713` produces no finding. recite also compares pages two at a time. A run of
three consecutive pages produces two findings, and each suggestion covers one pair. Join
the whole run yourself.

**How to validate it.**

1. Read ALWD 12.3 and 12.4 together. Confirm that the span covers consecutive pages and the
   comma covers the rest.
2. Read Indigo R11.7.1 and R11.7.2. Confirm the same division.
3. Run the counter-example. recite reports it and offers the span.
4. Run the positive example. recite reports nothing.
5. Put a footnote reference between the two pages and run it again. recite reports nothing.

```bash
printf 'United States v. Nixon, 418 U.S. 683, 707, 708 (1974)\n' | recite --stdin --only consecutive-pages-listed
printf 'United States v. Nixon, 418 U.S. 683, 707-08 (1974)\n' | recite --stdin --only consecutive-pages-listed
printf 'United States v. Nixon, 418 U.S. 683, 712 n.19, 713 (1974)\n' | recite --stdin --only consecutive-pages-listed
```

The rule code is in [`crates/recite-core/src/rules/pincite.rs`](../../crates/recite-core/src/rules/pincite.rs).

---

## `nonconsecutive-pages-conjunction`

**Severity: error.** Topic: page numbers — non-consecutive pages.

| Manual | Rule number |
|---|---|
| ALWD (8th ed.) | 12.4 |
| Bluebook (21st ed.) | R3.2(a) |
| Indigo Book (2d ed.) | R11.7.1 |
| McGill Guide (9th ed.) | — |

**What it reports.** A list of non-consecutive pinpoint pages joins its last page to the
rest with `&` or `and`. Replace that conjunction with a comma and one space.

**Why the rule is correct.** ALWD 12.4 states both halves of the rule. It separates the
pages with a comma and one space. It then bars the two other joiners: neither an ampersand
(&) nor the word "and" goes before the last page of the list. The guide's examples mark both
forms as incorrect. The rule is therefore stated in terms, not inferred.

The Indigo Book states the comma form at R11.7.1: "Use a comma or commas to indicate a
pincite to multiple non-sequential pages." The Indigo Book does not forbid the conjunction
in words. Its example carries commas alone.

Anthon states the comma form for the Bluebook at B10.1.2 and Rule 3.2(a): separate
non-consecutive pinpoint pages by commas and spaces. The ALWD Guide's footnote at this
sentence of 12.4 reads `See 3.2(a)`. The Bluebook's own text is not verified against the
21st edition.

The McGill Guide gets an em dash. The catalogue does not list this rule for McGill, so the
rule does not exist for that schema.

**How to validate it.**

1. Read ALWD 12.4, including its "Incorrect" examples. Confirm that both the ampersand and
   the word "and" are excluded.
2. Read Indigo R11.7.1. Confirm that it gives the comma and that it states no bar on a
   conjunction.
3. Run the counter-example with an ampersand. recite reports it and offers the comma form.
4. Run the same citation with the word "and". recite reports it in the same way.
5. Run the positive example. recite reports nothing.

```bash
printf 'United States v. Nixon, 418 U.S. 683, 705, 707 & 713 (1974)\n' | recite --stdin --only nonconsecutive-pages-conjunction
printf 'United States v. Nixon, 418 U.S. 683, 705, 707 and 713 (1974)\n' | recite --stdin --only nonconsecutive-pages-conjunction
printf 'United States v. Nixon, 418 U.S. 683, 705, 707, 713 (1974)\n' | recite --stdin --only nonconsecutive-pages-conjunction
```

The rule code is in [`crates/recite-core/src/rules/pincite.rs`](../../crates/recite-core/src/rules/pincite.rs).

---

## `pincite-missing-at`

**Severity: error.** Topic: cases — short form.

| Manual | Rule number |
|---|---|
| ALWD (8th ed.) | 19.16(b) |
| Bluebook (21st ed.) | R10.9(a) |
| Indigo Book (2d ed.) | R15.2.2 |
| McGill Guide (9th ed.) | — |

**What it reports.** A short-form case citation puts the pinpoint page straight after the
reporter abbreviation. Insert the word `at` before the page: write `Nixon, 418 U.S. at 707`,
not `Nixon, 418 U.S. 707`.

**Why the rule is correct.** ALWD 19.16(b) lists the components of the short form in order,
and `at` is one of them: the name of one party, with its procedural phrase if it has one;
the volume; the reporter's abbreviation; `at`; and the pinpoint.

The Indigo Book gives the reason at R15.2.2:

> The shortened citation form also omits the first page of the case as found in the
> reporter, and simply provides an "at" with the pincite.

The word `at` does real work. A full citation carries two numbers after the reporter, the
first page and the pinpoint page. A short form carries one. Without `at`, the reader cannot
tell whether that single number is a first page or a pinpoint page.

The Bluebook number R10.9(a) comes from the ALWD Guide's footnote at 19.16(b), which reads
`See 10.9(a)(i)`. Anthon cites Rule 10.9(a)(i) and Bluepages B10.2 for the same short form.
The Bluebook's own text is not verified against the 21st edition.

The McGill Guide gets an em dash. The catalogue does not list this rule for McGill, so the
rule does not exist for that schema. recite's own McGill conventions give the Canadian
schema `ibid` as its repeat keyword, and they let `supra` cite a case. The Canadian short
form is a different pattern. No McGill text was read on this point.

**A limit you must know.** recite needs the antecedent before it reports anything. It reads
a citation as a short form only where an earlier full citation in the same document does
three things:

* it names the same reporter volume;
* it begins at a different page;
* it carries a matching short name.

`Nixon, 418 U.S. 707` on its own reads as a full citation to page 707 of volume 418. recite
stays silent there. Put the full citation in the document first, then test the short form.

**How to validate it.**

1. Read ALWD 19.16(b). Confirm that `at` appears in the component list.
2. Read Indigo R15.2.2. Confirm that the short form drops the first page and supplies `at`.
3. Write a full citation, a citation to another authority, then the short form. Under
   ALWD 18.3 a short form straight after the full citation of the same case would be
   `Id.`, so the statute between them keeps the example correct in every part but the
   one under test. Run the counter-example. recite reports the short form and offers the
   corrected text.
4. Run the positive example in the same shape. recite reports nothing.
5. Run the short form alone, with no antecedent. recite reports nothing. This result is the
   limit above, not a defect.

```bash
printf 'United States v. Nixon, 418 U.S. 683, 705 (1974). See also 18 U.S.C. § 1503. Nixon, 418 U.S. 707.\n' | recite --stdin --only pincite-missing-at
printf 'United States v. Nixon, 418 U.S. 683, 705 (1974). See also 18 U.S.C. § 1503. Nixon, 418 U.S. at 707.\n' | recite --stdin --only pincite-missing-at
printf 'Nixon, 418 U.S. 707\n' | recite --stdin --only pincite-missing-at
printf 'United States v. Nixon, 418 U.S. 683, 705 (1974). See also 18 U.S.C. § 1503. Nixon, 418 U.S. 707.\n' | recite --stdin --only pincite-missing-at --schema indigo
```

The rule code is in [`crates/recite-core/src/rules/shortform.rs`](../../crates/recite-core/src/rules/shortform.rs).

---

## `pincite-at-in-full-cite`

**Severity: error.** Topic: cases — pinpoint citation.

| Manual | Rule number |
|---|---|
| ALWD (8th ed.) | 19.5(b) |
| Bluebook (21st ed.) | R3.2(a) |
| Indigo Book (2d ed.) | R11.7 |
| McGill Guide (9th ed.) | — |

**What it reports.** A full case citation puts `at` between the first page and the pinpoint
page. Delete the `at`: write `418 U.S. 683, 707`, not `418 U.S. 683, at 707`.

Where the writer left out the comma as well — `418 U.S. 683 at 707` — recite offers the
comma in place of the `at`. Deleting the word alone would leave `683 707`, which no longer
reads as a first page and a pinpoint.

A short form that recite recognises is not reported here. `Nixon, 418 U.S. 683 at 707`, with
a bare party name and no court-and-date parenthetical, is a short form that kept its first
page, and its `at` is right. That is [`shortform-initial-page`](#shortform-initial-page).
Two kinds of short form are not recognised, and are reported here; see the limit below.

**Why the rule is correct.** ALWD 19.5(b) states the punctuation of a full case citation,
and it names no `at`: after the first page come a comma, a space and the pinpoint.

The Indigo Book states the same order at R11.7: the pincite follows the first page. The
comma alone separates the two numbers, because the reader already knows that the first of
the two is the first page.

The ALWD Guide's footnote at 19.5(b) reads `B10.1.2`. Its footnote at 12.2(b) reads
`3.2(a), B10.1.2`. The Bluebook number R3.2(a) comes from that pair. Anthon gives the same
form under both numbers: the first page, a comma and a space, then the pincite. The
Bluebook's own text is not verified against the 21st edition.

The McGill Guide gets an em dash. The catalogue does not list this rule for McGill, so the
rule does not exist for that schema.

**A limit you must know.** Two manuals keep an exception, and recite does not test for it.
ALWD 12.2(c) requires `at` where a reader could take the pinpoint for some other part of
the citation. Two examples are a title that ends with a number and a source paginated in
Roman numerals. Indigo R5.1.1 adds: "Use 'at' if needed for clarity."

The exception reaches case citations too. 12.2(c) applies it wherever that confusion can
arise, not only in its two examples. ALWD 19.11 applies it to a public domain citation:
where the opinion shows page numbers, `at` goes before the pinpoint. A database citation
takes `at` (12.5(d)), and so does a separately paginated slip opinion (19.12): the number
before the pinpoint is not a first page. recite reports `at` only in a full case citation
that carries a reporter volume and a first page. There, the first page already tells the
reader which number is the pinpoint. recite parses no book citations, so a title such as
`Fahrenheit 451, at 34-35` produces no citation and no finding. The Arkansas limit under
`pincite-before-first-page` applies here too: recite can read `2011 Ark. 474, at 3` as a
reporter citation and report its `at`.

recite reads two kinds of short form as full citations, and reports their `at` here. Both
also draw `date-missing`, and the comma this rule offers is wrong for either: a short form
drops the first page instead.

* A short form that keeps its procedural phrase, `In re Gault, 387 U.S. 1 at 30`. recite
  reads `In re Gault` as a full case name and offers `387 U.S. 1, 30`. ALWD 19.16(b) keeps
  the phrase in the short form and drops the first page: `In re Gault, 387 U.S. at 30`.
* The second member of a parallel short form, the `805 N.E.2d 522 at 525` in
  `Lopiano, 60 Mass. App. Ct. 723 at 726, 805 N.E.2d 522 at 525`. It has no party name of
  its own, and recite offers `805 N.E.2d 522, 525`. The right form is `805 N.E.2d at 525`.
  The first member carries the name, and where it keeps its first page it is reported
  under `shortform-initial-page`.

**How to validate it.**

1. Read ALWD 19.5(b). Confirm that the pinpoint page follows a comma and a space.
2. Read ALWD 12.2(c), 19.11 and Indigo R5.1.1. Confirm that the exception covers a number
   that a reader could mistake for another part of the citation, and that a reporter
   volume and first page leave no such number.
3. Run the counter-example. recite reports the `at` and offers to delete it.
4. Run the positive example. recite reports nothing.
5. Run the counter-example under `--schema indigo`. recite reports it and prints Indigo
   R11.7.
6. Run the counter-example with no comma. recite reports the `at` with the space before it,
   and offers a comma and a space in their place.

```bash
printf 'United States v. Nixon, 418 U.S. 683, at 707 (1974)\n' | recite --stdin --only pincite-at-in-full-cite
printf 'United States v. Nixon, 418 U.S. 683, 707 (1974)\n' | recite --stdin --only pincite-at-in-full-cite
printf 'United States v. Nixon, 418 U.S. 683, at 707 (1974)\n' | recite --stdin --only pincite-at-in-full-cite --schema indigo
printf 'United States v. Nixon, 418 U.S. 683 at 707 (1974)\n' | recite --stdin --only pincite-at-in-full-cite
```

The rule code is in [`crates/recite-core/src/rules/pincite.rs`](../../crates/recite-core/src/rules/pincite.rs).

---

## `shortform-initial-page`

**Severity: error.** Topic: cases — short form.

| Manual | Rule number |
|---|---|
| ALWD (8th ed.) | 19.16(b) |
| Bluebook (21st ed.) | R10.9(a) |
| Indigo Book (2d ed.) | R15.2.2 |
| McGill Guide (9th ed.) | — |

**What it reports.** A short-form case citation that keeps the page on which the case begins
beside its pinpoint page. Delete the first page and put `at` before the pinpoint: write
`Nixon, 418 U.S. at 707`, not `Nixon, 418 U.S. 683 at 707` or `Nixon, 418 U.S. 683, 707`.
recite offers `at ` in place of everything from the first page to the pinpoint. Where a `p.`
stands before the pinpoint, the span stops short of it: the `p.` is
[`pincite-page-abbreviation`](#pincite-page-abbreviation)'s to delete, and the two
corrections apply together.

**Why the rule is correct.** ALWD 19.16(b) lists the components of the short form in order,
and the initial page is not one of them: the name of one party, with its procedural phrase if
it has one; the volume; the reporter's abbreviation; `at`; and the pinpoint.

The Indigo Book says it in words at R15.2.2:

> The shortened citation form also omits the first page of the case as found in the
> reporter, and simply provides an "at" with the pincite.

This is not `pincite-at-in-full-cite`. `A Juvenile, 334 N.E.2d 617 at 629` has a bare party
name and no court-and-date parenthetical, so it is a short form, and its `at` is right. What
is wrong is the `617`. Deleting the `at` instead would leave `334 N.E.2d 617 629`, which is
neither form. A citation of this shape is reported under this rule and never under
`pincite-at-in-full-cite`, unless a year somewhere in its parallel chain makes it a full
citation after all.

The Bluebook number R10.9(a) comes from the ALWD Guide's footnote at 19.16(b), which reads
`See 10.9(a)(i)`. Anthon cites Rule 10.9(a)(i) and Bluepages B10.2 for the same short form.
The Bluebook's own text is not verified against the 21st edition.

The McGill Guide gets an em dash. The catalogue does not list this rule for McGill, so the
rule does not exist for that schema. The Canadian short form is a different pattern, as
`pincite-missing-at` explains.

**A limit you must know.** recite needs one of two things before it reads the citation as
a short form.

* **An `at` after the first page.** A full citation takes none, and the bare party name
  with no parenthetical says the same. recite reports `Nixon, 418 U.S. 683 at 707` with or
  without a full citation before it.
* **An antecedent, where there is no `at`.** `Nixon, 418 U.S. 683, 707` on its own could be
  a full citation that lost its case name and its parenthetical. recite reports it only
  where an earlier full citation in the document begins at that page of that volume, under
  a name this one shortens.

These are not reported under this rule.

* A short form that keeps the first page and gives no pinpoint, `Nixon, 418 U.S. 683.` The
  page it lacks is one only the writer knows.
* A database short form, `Doe, 2005 WL 123456, at *4`, the short form of the placeholder
  under [`pincite-star-page`](#pincite-star-page). ALWD 19.16(e) keeps the whole database
  identifier in the short form, number and all. recite also leaves it alone written
  `Doe, 2005 WL 123456 at *4`, though that drops the comma 12.5(d) puts before `at`, and no
  rule reports the missing comma. A database citation is for a case no print reporter
  carries; 19.14(b) sends a reported case to the reporter.
* A public domain citation, `2019 OK 39`. The number after the postal code is an opinion
  number, not a page, so there is no first page to drop.
* A citation to a reporter recite does not know. recite does not read the name before one
  as a short-form party name, so it has no short form to report.
* A short form that keeps its procedural phrase, `In re Gault, 387 U.S. 1 at 30`, and the
  second member of a parallel short form, the `805 N.E.2d 522 at 525` in
  `Lopiano, 60 Mass. App. Ct. 723 at 726, 805 N.E.2d 522 at 525`. recite reads both as full
  citations: it reports `date-missing`, and reports the `at` under
  [`pincite-at-in-full-cite`](#pincite-at-in-full-cite) with a comma as the correction.
  The comma is wrong for a short form. Write `In re Gault, 387 U.S. at 30` and
  `805 N.E.2d at 525`. The first member of the parallel short form, `723 at 726`, is
  reported here.

**How to validate it.**

1. Read ALWD 19.16(b). Confirm that the initial page is not in the component list.
2. Read Indigo R15.2.2. Confirm that the short form omits the first page.
3. Run the first command. recite reports the `683 at ` and offers `at `.
4. Run the second command. recite reports the `683, ` and offers `at `.
5. Run the third command. recite reports nothing.
6. Run the fourth command, a short form with no pinpoint. recite reports nothing. This
   result is the limit above, not a defect.

```bash
printf 'United States v. Nixon, 418 U.S. 683, 705 (1974). See also 18 U.S.C. § 1503. Nixon, 418 U.S. 683 at 707.\n' | recite --stdin --only shortform-initial-page
printf 'United States v. Nixon, 418 U.S. 683, 705 (1974). See also 18 U.S.C. § 1503. Nixon, 418 U.S. 683, 707.\n' | recite --stdin --only shortform-initial-page
printf 'United States v. Nixon, 418 U.S. 683, 705 (1974). See also 18 U.S.C. § 1503. Nixon, 418 U.S. at 707.\n' | recite --stdin --only shortform-initial-page
printf 'United States v. Nixon, 418 U.S. 683, 705 (1974). See also 18 U.S.C. § 1503. Nixon, 418 U.S. 683.\n' | recite --stdin --only shortform-initial-page
```

The rule code is in [`crates/recite-core/src/rules/shortform.rs`](../../crates/recite-core/src/rules/shortform.rs).

---

## `pincite-star-page`

**Severity: warning.** Topic: page numbers — star pagination.

| Manual | Rule number |
|---|---|
| ALWD (8th ed.) | 12.5(d), 12.3, 12.4, 12.5(b) |
| Bluebook (21st ed.) | R10.8.1(a), B10.1.4 |
| Indigo Book (2d ed.) | R12.4.1 |
| McGill Guide (9th ed.) | — |

**What it reports.** The rule covers four faults, and the message names the one it found.
A pinpoint to a case in a commercial database carries no asterisk; add one after `at`. A
span of star pages repeats the asterisk before the concluding number; delete that second
asterisk. A scattered star page after the first loses its asterisk; restore it. A pinpoint
to a print reporter carries the asterisks the database displayed; delete them.

**Why the rule is correct.** The ALWD Guide splits star pagination by what the star means.
A case in a commercial database has no print pages, so the star page is the only page there
is. ALWD 12.5(d) states the form. After the database identifier come a comma, a space and
`at`, then a space, a single asterisk and the page.

The same rule then states how a span and a scattered list behave. The first page of a span
keeps its asterisk, and so does every page of a scattered list.

ALWD 12.3 states the other half of the span rule: drop the star before the concluding
number. ALWD 12.5(b) covers the opposite case, where the star page in a database does
correspond to a printed page. There the citation goes to the print reporter, and the guide
tells you to drop the asterisks or brackets. So the citation reads
`Ker v. California, 374 U.S. 23, 33 (1963)`, with no star.

The Indigo Book states the database form at R12.4.1: "Pincites are indicated with 'at' and
a * attached to the page number." Its examples carry one asterisk after `at`.

Kirwin reproduces Bluepages B10.1.4, "Pending and Unreported Cases", whose examples are
`at *1, *3` for scattered pages and `at *2–3` for a span. Those two examples match recite's
treatment of the star exactly. Kirwin does not name the Bluebook edition the guide follows.
The number R10.8.1(a) comes from the ALWD Guide's footnote at 12.5(d), which reads
`See 10.8.1(a)`. The Bluebook's own text is not verified against the 21st edition.

The McGill Guide gets an em dash. The catalogue does not list this rule for McGill, so the
rule does not exist for that schema.

**A limit you must know.** recite reads the asterisks and nothing else. It does not open the
database. It cannot tell you whether the star page exists, or whether the case is
unreported. recite also leaves two citations alone: a public domain citation, and a citation
whose reporter it does not recognise. In both, it cannot tell a print page from a database
page.

**How to validate it.**

1. Read ALWD 12.5(b) and 12.5(d). Confirm the two opposite treatments: omit the star for a
   print reporter, keep it for a database with no print counterpart.
2. Read ALWD 12.3 and 12.4 for the span and the scattered list.
3. Read Indigo R12.4.1. Confirm the `at` and the single asterisk.
4. Run each of the three counter-examples below. recite reports one fault for each, with a
   different message.
5. Run each positive example. recite reports nothing.

```bash
printf 'Doe v. Roe, No. 04-1234, 2005 WL 123456, at 3 (N.D. Ill. Jan. 5, 2005)\n' | recite --stdin --only pincite-star-page
printf 'Doe v. Roe, No. 04-1234, 2005 WL 123456, at *4–*5 (N.D. Ill. Jan. 5, 2005)\n' | recite --stdin --only pincite-star-page
printf 'Ker v. California, 374 U.S. 23, *33 (1963)\n' | recite --stdin --only pincite-star-page
printf 'Doe v. Roe, No. 04-1234, 2005 WL 123456, at *3 (N.D. Ill. Jan. 5, 2005)\n' | recite --stdin --only pincite-star-page
printf 'Ker v. California, 374 U.S. 23, 33 (1963)\n' | recite --stdin --only pincite-star-page --schema indigo
```

The rule code is in [`crates/recite-core/src/rules/pincite.rs`](../../crates/recite-core/src/rules/pincite.rs).

---

## `pincite-page-abbreviation`

**Severity: warning.** Topic: page numbers — pinpoint pages.

| Manual | Rule number |
|---|---|
| ALWD (8th ed.) | 12.1(c) |
| Bluebook (21st ed.) | R3.2(a) |
| Indigo Book (2d ed.) | R5.1.1 |
| McGill Guide (9th ed.) | — |

**What it reports.** A pinpoint page carries `p.` or `pp.` in front of it. Delete the
abbreviation and give the number alone.

**Why the rule is correct.** ALWD 12.1(c) states the bar and its one exception. In a
citation, a page number stands alone, with no `p.` or `pp.` before it. The guide then keeps
the two abbreviations for a document's cross-references to its own pages. The Indigo Book
states the same bar at R5.1.1: "Do not use p. or pp. to indicate a page reference." Both
manuals agree, and both give the number alone in every example.

A citation has no need of the abbreviation. The reader already knows that the number after
the reporter abbreviation is a page, because the citation format puts a page there.

The Bluebook number R3.2(a) comes from the ALWD Guide's footnote at 12.1(c), which reads
`3.2(a)`. No free source read for this page gives the Bluebook's own words on `p.` and
`pp.`. The Bluebook's text is not verified against the 21st edition.

The McGill Guide gets an em dash. The catalogue does not list this rule for McGill, so the
rule does not exist for that schema.

**How to validate it.**

1. Read ALWD 12.1(c) and Indigo R5.1.1. Confirm the bar and the cross-reference exception
   in ALWD.
2. Run the counter-example. recite reports the `p.` and offers to delete it.
3. Run the same fault after `Id. at`. recite reports it there too, because the rule also
   reads the pinpoint of an `Id.` citation and of a `supra` citation.
4. Run both positive examples. recite reports nothing.

```bash
printf 'United States v. Nixon, 418 U.S. 683, p. 707 (1974)\n' | recite --stdin --only pincite-page-abbreviation
printf 'United States v. Nixon, 418 U.S. 683, 705 (1974). Id. at p. 707.\n' | recite --stdin --only pincite-page-abbreviation
printf 'United States v. Nixon, 418 U.S. 683, 707 (1974)\n' | recite --stdin --only pincite-page-abbreviation
printf 'United States v. Nixon, 418 U.S. 683, p. 707 (1974)\n' | recite --stdin --only pincite-page-abbreviation --schema indigo
```

The rule code is in [`crates/recite-core/src/rules/pincite.rs`](../../crates/recite-core/src/rules/pincite.rs).

---

## `pincite-missing-for-quotation`

**Severity: warning.** Topic: cases — pinpoint citation.

| Manual | Rule number |
|---|---|
| ALWD (8th ed.) | 12.2(b) |
| Bluebook (21st ed.) | R3.2(a), B10.1.2 |
| Indigo Book (2d ed.) | R11.7 |
| McGill Guide (9th ed.) | 3.6 |

**What it reports.** A direct quotation ends, and the citation that follows it gives a
first page and no pinpoint page. Add the page the quotation appears on.

**Why the rule is correct.** ALWD 12.2(b) ties the pinpoint page to the quotation. A writer
who quotes a source, or points at a particular passage of it, gives the page where that
passage is.

The Indigo Book states the same duty at R11.7:

> Pincites are required in both full and short citations when those citations support a
> reference to a specific page of the case.

A reader who holds your quotation and your citation still cannot find the words. An opinion
runs over many pages, and the first page names only where the opinion starts.

Kirwin reproduces Bluepages B10.1.2, "Reporters and Pinpoint Citations", which requires the
pinpoint citation for the pages that relate to the cited proposition. Anthon gives the same
requirement under B10.1.2 and Rule 3.2(a). Kirwin does not name the Bluebook edition the
guide follows. The Bluebook's own text is not verified against the 21st edition. The McGill
number 3.6 comes from the McGill table of contents, which shows that 3.6 is the pinpoint
section. The text of McGill 3.6 is not read.

**A limit you must know.** Two conditions narrow this rule, and both can hide a real fault.
The quotation must hold five words or more; `quotation_min_words_for_pincite` in
`recite.toml` holds that count, and you can change it. The citation must also start within
four characters of the closing quotation mark. A citation further away in the sentence is
not joined to the quotation, and recite reports nothing. A bare `Id.` counts as a complete
pinpoint where the citation before it carried one.

**How to validate it.**

1. Read ALWD 12.2(b) and Indigo R11.7. Confirm that both require the pinpoint page for
   quoted material.
2. Run the counter-example. recite reports the citation and asks for the page.
3. Run the positive example. recite reports nothing.
4. Run the counter-example under `--schema mcgill`. The rule exists for all four manuals,
   so recite reports it and prints McGill 3.6.
5. Shorten the quotation to four words and run it again. recite reports nothing, because
   the quotation is below the threshold.

```bash
printf 'A general claim of privilege "must yield to the demonstrated, specific need for evidence in a pending criminal trial." United States v. Nixon, 418 U.S. 683 (1974).\n' | recite --stdin --only pincite-missing-for-quotation
printf 'A general claim of privilege "must yield to the demonstrated, specific need for evidence in a pending criminal trial." United States v. Nixon, 418 U.S. 683, 713 (1974).\n' | recite --stdin --only pincite-missing-for-quotation
printf 'A general claim of privilege "must yield to the demonstrated, specific need for evidence in a pending criminal trial." United States v. Nixon, 418 U.S. 683 (1974).\n' | recite --stdin --only pincite-missing-for-quotation --schema mcgill
```

The rule code is in [`crates/recite-core/src/rules/quotes.rs`](../../crates/recite-core/src/rules/quotes.rs).
