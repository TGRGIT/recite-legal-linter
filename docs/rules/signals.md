# Signals and order

Five rules. Four read the signal that introduces a citation. One reads the punctuation at
the end of a citation sentence.

Read [the index](README.md) first. It gives the glossary, the four manuals, and the five
steps that validate any rule.

---

## `signal-unknown`

**Severity: warning.** Topic: signals.

| Manual | Rule number |
|---|---|
| ALWD (8th ed.) | 3.3 |
| Bluebook (21st ed.) | R1.2 |
| Indigo Book (2d ed.) | R4.2 |
| McGill Guide (9th ed.) | 1.3.6 |

**What it reports.** A word stands in front of the citation, in the place a signal takes.
The word is not one of the twelve signals recite recognises. The finding prints the twelve
signals. Replace the word with a signal from that list, or delete the word.

**Why the rule is correct.** Each manual publishes a closed list of signals. ALWD 3.3 sends
the writer to the chart that holds the list: a signal comes from Chart 3.1.

Chart 3.1 names twelve signals. The order runs: no signal, e.g., accord, see, see also,
cf., compare, contrast, contra, but see, but cf., see generally. The Indigo Book gives its
own list at R4.2:

> There are four basic categories of signals

The Indigo table holds eleven of the twelve. It has no `contrast`, which is ALWD's own
signal.

The Bluebook states its signals at Rule 1.2. This repository holds no copy of the
twenty-first edition, so the number is not verified against the book. A Georgetown
University Law Center Writing Center guide names Rule 1.2(a) to 1.2(d) as the four
categories of signals. The McGill Guide states the rule at 1.3.6. That number comes from
the publisher's table of contents for the ninth edition. The table of contents titles the
section "Introductory Signals".

recite keeps one list of signals for all four schemas, and the list is the American one.
recite therefore accepts `contrast` under the Indigo and McGill schemas, whose manuals do
not list it. The list also has no `see especially`, which an Ontario Tech University guide
gives as a McGill signal. The rule is a check on the word, not a check on the signal's fit
to the manual.

**How to validate it.**

1. Read ALWD 3.3 and Chart 3.1. Count the signals in the chart. Confirm that `viz.` is
   absent from it.
2. Read Indigo R4.2. Confirm the four categories and the same signal words.
3. Run the counter-example. recite reports the word and prints its own list.

```bash
printf 'Viz. Roe v. Wade, 410 U.S. 113 (1973).\n' | recite --stdin --only signal-unknown
```

4. Run the positive example. recite reports nothing.

```bash
printf 'See Roe v. Wade, 410 U.S. 113 (1973).\n' | recite --stdin --only signal-unknown
```

5. Repeat step 3 under each other schema. All four manuals state the rule, so recite
   reports the word four times, under a different rule number each time.

```bash
printf 'Viz. Roe v. Wade, 410 U.S. 113 (1973).\n' | recite --stdin --schema mcgill --only signal-unknown
```

The rule code is in [`crates/recite-core/src/rules/signals.rs`](../../crates/recite-core/src/rules/signals.rs).

---

## `signal-punctuation`

**Severity: warning.** Topic: signals.

| Manual | Rule number |
|---|---|
| ALWD (8th ed.) | 3.3, 3.4 |
| Bluebook (21st ed.) | R1.2 |
| Indigo Book (2d ed.) | R4.5, R4.6.2 |
| McGill Guide (9th ed.) | 1.3.6 |

**What it reports.** recite recognises the signal, but finds its comma or its capital
letter wrong. `E.g.` carries a comma, and recite reports the signal without one. A signal
that opens a citation sentence takes a capital; a signal after a semicolon does not. Write
the signal in the form the suggestion gives.

**Why the rule is correct.** ALWD Chart 3.1 fixes the comma that follows `e.g.`: the
signal's periods are in italics, and the comma after it is in ordinary type. The chart
therefore treats the comma as part of the signal. The chart also shows the combined forms
`See, e.g.,` and `See generally, e.g.,`. ALWD 3.4 fixes the capital letter: a signal that
opens a citation sentence starts with a capital.

ALWD 2.1(b) states the opposite case. A signal that begins a citation clause takes no
capital letter.

The Indigo Book states both points in its own words. R4.6.2 says the comma in `e.g.,`
stays upright. R4.5.1 says the signal is capitalised at the start of a citation sentence.
R4.5.2 says the signal stays lower case at the start of a citation clause.

The third condition rests on the manuals' examples, not on their words. No manual in this
repository states in a sentence that a signal after a semicolon in a string citation is
lower case. Both examples that ALWD 3.6(b) prints write it that way, so in that style a
string goes on `...; see Byrd v. United States, 584 U.S. 395 (2018)`, never `...; See`.
Indigo R4.3 does the same. Treat this part of the rule as a reading of the examples.

The Bluebook states signals at Rule 1.2. This repository holds no copy of the twenty-first
edition, so the number is not verified against the book. The McGill Guide inverts the
American punctuation. An Ontario Tech University guide to the McGill Guide states that no
punctuation mark separates the signal from the source, and writes `Cf` with no period.
recite holds that convention as data, not as code. The fields `signal_comma` and
`abbreviation_periods` in `catalog.toml` carry it, and you can change both.

**How to validate it.**

1. Read ALWD Chart 3.1, ALWD 3.4 and ALWD 2.1(b). Confirm the comma and the capital letter.
2. Read Indigo R4.5.1, R4.5.2 and R4.6.2. Confirm the same two points.
3. Run the three counter-examples. recite reports one finding for each.

```bash
printf 'See e.g. Roe v. Wade, 410 U.S. 113 (1973).\n' | recite --stdin --only signal-punctuation
printf 'E.g. Roe v. Wade, 410 U.S. 113 (1973).\n' | recite --stdin --only signal-punctuation
printf 'See Roe v. Wade, 410 U.S. 113 (1973); See also Doe v. Roe, 400 F.3d 100 (7th Cir. 2005).\n' | recite --stdin --only signal-punctuation
```

4. Run the corrected forms. recite reports nothing.

```bash
printf 'See, e.g., Roe v. Wade, 410 U.S. 113 (1973).\n' | recite --stdin --only signal-punctuation
printf 'E.g., Roe v. Wade, 410 U.S. 113 (1973).\n' | recite --stdin --only signal-punctuation
printf 'See Roe v. Wade, 410 U.S. 113 (1973); see also Doe v. Roe, 400 F.3d 100 (7th Cir. 2005).\n' | recite --stdin --only signal-punctuation
```

5. Run the American form under the Canadian schema. recite reverses the suggestion and
   asks for `See e.g.`.

```bash
printf 'See, e.g., Roe v. Wade, 410 U.S. 113 (1973).\n' | recite --stdin --schema mcgill --only signal-punctuation
```

The rule code is in [`crates/recite-core/src/rules/signals.rs`](../../crates/recite-core/src/rules/signals.rs).

---

## `signal-order`

**Severity: warning.** Topic: signals — order.

| Manual | Rule number |
|---|---|
| ALWD (8th ed.) | 3.6(b) |
| Bluebook (21st ed.) | R1.3 |
| Indigo Book (2d ed.) | R4.3 |
| McGill Guide (9th ed.) | — |

**What it reports.** One string citation holds two authorities with different signals. The
second signal comes earlier in the manual's signal table than the first. Move the
authorities so that the signals follow the table's order.

**Why the rule is correct.** ALWD 3.6(b) states the rule: authorities under different
signals follow the order of the signals in Chart 3.1.

Chart 3.1 runs from the strongest support to the weakest. It then gives comparison,
contradiction and background material, in that order. recite holds the same sequence, and
ranks `contrast` beside `compare`. The note recite prints with the finding leaves
`contrast` out, because ALWD alone states that signal. ALWD 3.6(b) adds a rule for a
combined signal: where *e.g.* is joined to another signal, the pair sorts where the signal
before *e.g.* would sort, so `see also, e.g.,` sorts as `see also`. And it drops a word:
where `but see` or `but cf.` follows authorities that another contradicting signal has
already introduced, the `but` goes. So `Contra A; see B; cf.
C.` is in order — `see` there is but see, `cf.` but cf. — and a `but` kept there
(`Contra A; but see B.`) is reported, with the signal without it offered. The authority
after the `with` of a `compare` is part of that signal, not a string of its own.

The Indigo Book orders signals by category at R4.3:

> they should be ordered according to categories of signals

Indigo R4.2 prints the categories as a table, and the table lists the supporting signals in
the same sequence as ALWD. Indigo states the order between categories in words. It does not
state an order inside one category in words. The order recite applies inside the supporting
category is a reading of the R4.2 table.

The Bluebook states the order of signals at Rule 1.3. This repository holds no copy of the
twenty-first edition, so the number is not verified against the book. A Georgetown
University Law Center Writing Center guide states that signals follow the order in which
Rule 1.2 lists them. The McGill Guide has an em dash in the table. recite does not apply
this rule to the Canadian schema, and `--only signal-order` under `--schema mcgill` fails
with a message that the rule does not exist there.

**How to validate it.**

1. Read ALWD 3.6(b) and Chart 3.1. Confirm that `see` comes before `see also`.
2. Read Indigo R4.2 and R4.3. Confirm the same sequence in the table.
3. Run the counter-example. recite reports the second signal and prints the order.

```bash
printf 'See also Casey, 505 U.S. at 846; see Roe, 410 U.S. at 164.\n' | recite --stdin --only signal-order
```

4. Run the corrected order. recite reports nothing.

```bash
printf 'See Roe, 410 U.S. at 164; see also Casey, 505 U.S. at 846.\n' | recite --stdin --only signal-order
```

5. Repeat step 3 under the Indigo schema. recite reports the same defect at Indigo R4.3.

```bash
printf 'See also Casey, 505 U.S. at 846; see Roe, 410 U.S. at 164.\n' | recite --stdin --schema indigo --only signal-order
```

The rule code is in [`crates/recite-core/src/rules/signals.rs`](../../crates/recite-core/src/rules/signals.rs).

---

## `string-cite-order`

**Severity: warning.** Topic: order of cited authorities.

| Manual | Rule number |
|---|---|
| ALWD (8th ed.) | 4.2, 4.3 |
| Bluebook (21st ed.) | R1.4 |
| Indigo Book (2d ed.) | — |
| McGill Guide (9th ed.) | — |

**What it reports.** Two authorities follow one signal, and the second outranks the first.
recite applies a default order: statutes, then cases, then regulations, and federal before
state. It puts the higher court first, and the most recent decision first inside one court.
The manual does not impose this order, so check a finding before you reorder anything.
The order is ALWD 4.3's: the federal courts in the sequence 4.3(d)(1) lists them, each its
own category; the states alphabetically by name, so Maine (Me.) comes before Maryland (Md.)
and Massachusetts (Mass.); the federal codes by title and section. A case's prior and
subsequent history, and a source it is `cited in` or `quoted in`, tag along with it
(4.2(e)), and the case is what is ordered.

**Why the rule is correct.** ALWD 4.1 states that the writer chooses the order: under one
signal, the authorities may come in more than one order.

ALWD 4.2 opens with the same limit: it calls Rules 4.2 and 4.3 guidelines, not
requirements.

ALWD 4.1 adds that a more significant authority comes first, whatever its type, origin or
age. The rule is therefore a prompt to check an order. It is not a defect in the citation.
Treat every finding as a question.

Inside those limits, recite takes its order from the guide. ALWD 4.2(b) puts federal
authority before state authority. ALWD 4.2(c) puts the higher court first for courts of one
jurisdiction. ALWD 4.2(d) puts the cases of one court in reverse chronological order. The
same rule treats all the federal courts of appeals as one court. It treats all the federal
district courts as one court too.

ALWD 4.3 gives the order of specific sources. Its subsections put statutes (4.3(b)) before
cases (4.3(d)) before executive and administrative materials (4.3(f)), and recite uses that
sequence. 4.3(d)(1) ranks the federal courts, with the Supreme Court of the United States
at the head of the list. 4.3(d)(2) groups state cases by state, takes the states in
alphabetical order, and puts the higher court first inside each state.

recite reads the rank of a court from its own court table,
`crates/recite-core/src/data/courts.toml`, not from the list in 4.3(d)(1). That table places
the Supreme Court of the United States above the courts of appeals. It places the courts of
appeals above the district courts. Where the table and 4.3(d)(1) disagree, 4.3(d)(1) is the
manual's order. A finding about court rank is only as correct as that table.

The Bluebook states the order of authorities at Rule 1.4. This repository holds no copy of
the twenty-first edition, so the number is not verified against the book. A Georgetown
University Law Center Writing Center guide reports on Rule 1.4. The guide states that the
twenty-first edition asks only for a logical order. It states that earlier editions gave a
strict hierarchy. The Indigo Book and the McGill Guide have an em dash in the table, and
recite does not apply the rule to those two schemas.

**How to validate it.**

1. Read ALWD 4.1 first, then read ALWD 4.2. Confirm that 4.1 controls 4.2.
2. Read ALWD 4.2(b), 4.2(c) and 4.2(d), and 4.3(b), 4.3(d) and 4.3(f). Confirm the tests
   recite applies.
3. Run the counter-example. recite asks for the Supreme Court decision first.

```bash
printf 'See Doe v. Roe, 400 F.3d 100 (7th Cir. 2005); Roe v. Wade, 410 U.S. 113 (1973).\n' | recite --stdin --only string-cite-order
```

4. Run the corrected order. recite reports nothing.

```bash
printf 'See Roe v. Wade, 410 U.S. 113 (1973); Doe v. Roe, 400 F.3d 100 (7th Cir. 2005).\n' | recite --stdin --only string-cite-order
```

5. Repeat step 3 under the Bluebook schema. recite reports the same defect at Bluebook R1.4.

```bash
printf 'See Doe v. Roe, 400 F.3d 100 (7th Cir. 2005); Roe v. Wade, 410 U.S. 113 (1973).\n' | recite --stdin --schema bluebook --only string-cite-order
```

The rule code is in [`crates/recite-core/src/rules/signals.rs`](../../crates/recite-core/src/rules/signals.rs).

---

## `citation-sentence-period`

**Severity: warning.** Topic: citation structure.

| Manual | Rule number |
|---|---|
| ALWD (8th ed.) | 2.1(a) |
| Bluebook (21st ed.) | B1.1 |
| Indigo Book (2d ed.) | R3.2 |
| McGill Guide (9th ed.) | — |

**What it reports.** A citation stands as its own sentence and has no final period. recite
applies the test only where the citation opens the sentence and nothing follows. A citation
opens the sentence at the start of the paragraph, after a signal, or after the period that
ends a sentence of prose. Add the period.

**Why the rule is correct.** Under ALWD 2.1(a), a citation that stands as its own sentence
needs a capital first letter and a closing period.

ALWD 2.1(b) states the different treatment of a citation clause. A clause sits inside a
textual sentence between commas. It takes the sentence's own final period only where the
clause ends the sentence. recite does not check citation clauses, because it cannot tell
whether the text after a citation continues the sentence.

The Indigo Book covers citation sentences at R3.2. R3.2 does not state the final period in
words. Every example under it closes with a period, such as `347 U.S. 340, 344-345 (1954).`
The Indigo number therefore rests on the examples.

The Bluebook states the rule at B1.1, in the Bluepages. This repository holds no copy of
the twenty-first edition, so the number is not verified against the book. A third-party
Bluepages guide by Professor Kenneth F. Kirwin covers B1.1. By that guide's account, a
citation sentence opens with a capital and closes with a period. That guide is not the
Bluebook.

The McGill Guide has an em dash in the table. The guide places citations in footnotes, so a
citation sentence does not arise. recite does not apply the rule to the Canadian schema.

**How to validate it.**

1. Read ALWD 2.1(a), then read ALWD 2.1(b). Confirm the difference between a citation
   sentence and a citation clause.
2. Read Indigo R3.2. Confirm that its examples end with a period.
3. Run the counter-example. recite marks the place where the period belongs.

```bash
printf 'Roe v. Wade, 410 U.S. 113, 164 (1973)\n' | recite --stdin --only citation-sentence-period
```

4. Run the positive example. recite reports nothing.

```bash
printf 'Roe v. Wade, 410 U.S. 113, 164 (1973).\n' | recite --stdin --only citation-sentence-period
```

5. Repeat step 3 under the Bluebook and the Indigo schemas. recite reports the same defect
   at Bluebook B1.1 and at Indigo R3.2.

```bash
printf 'Roe v. Wade, 410 U.S. 113, 164 (1973)\n' | recite --stdin --schema bluebook --only citation-sentence-period
printf 'Roe v. Wade, 410 U.S. 113, 164 (1973)\n' | recite --stdin --schema indigo --only citation-sentence-period
```

The rule code is in [`crates/recite-core/src/rules/structure.rs`](../../crates/recite-core/src/rules/structure.rs).
