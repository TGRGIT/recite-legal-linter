# Typeface

Five rules. They read which runs of the document are italic.

Read [the index](README.md) first. It gives the glossary, the four manuals, and the five
steps that validate any rule.

## A limit that applies to all five

**These rules run only on input that carries character formatting.** recite reads emphasis
from `.docx` runs and from Markdown emphasis. A plain-text file carries no such
information, so recite asks nothing and reports nothing. A draft in `.txt` never collects a
wall of typeface findings.

recite treats underlining as italics. The ALWD Guide allows that substitution at 8.3(a):
underlining may stand in wherever the guide calls for italics. The same rule bars
underlining in academic footnotes. recite does not enforce that sentence. A writer who
underlines in an academic footnote is not told.

No statement on this page rests on the typeface of a manual's printed example. Every claim
comes from what a manual says in words, or from a named third-party source.

---

## `case-name-not-italic`

**Severity: warning.** Topic: typeface — case names.

| Manual | Rule number |
|---|---|
| ALWD (8th ed.) | 19.2(a)(1), 19.2(a)(2)FN |
| Bluebook (21st ed.) | R2.1(a), B2 |
| Indigo Book (2d ed.) | R2.1 |
| McGill Guide (9th ed.) | 3.3 |

**What it reports.** The case name in a citation is in ordinary type, or only part of it is
italic. Italicise the whole name, including the `v.` and the punctuation inside the name.

**Why the rule is correct.** ALWD 19.2(a)(1) states it. The case name is italic, and so are
its `v.` and any punctuation inside the name. Underlining takes the place of italics where a
court rule or another instruction calls for it (8.3(a)).

ALWD's own Chart 8.1 lists case names in full citations, academic footnotes excepted, and
points at 19.2(a). The Indigo Book states it at R2.1, whose heading is "Italicized
Components of Legal Citations" and whose first item is case names.

**The academic exception.** ALWD 19.2(a)(2)FN reverses the rule inside an academic
footnote. There a full citation sets the case name and its internal punctuation in ordinary
type, and keeps only a procedural phrase in the name italic.

Set `document_type = "academic"` and recite stops checking full-citation case names. It
still checks short-form references, which 19.2(a)(2)FN keeps in italics. recite does not
check the procedural phrases that the same sentence keeps italic.

**A label in front of the name.** Outlines and case briefs often put a label such as
`Citation` or `Short Cite` in front of a citation. In text, the label looks like the first
word of a party: `Citation Commonwealth v. Sinai` has the same shape as `Citation Oil & Gas
Corp. v. Fowler`. Where the input carries formatting, recite uses the typeface to tell them
apart. The label is not part of the case name when what follows it is a complete case name
by itself, and either:

* the label is bold and the name has no bold in it — no manual sets a case name in bold; or
* the label is in ordinary type, the name is italic throughout, and the label is `Citation`,
  `Cite`, `Full Citation`, `Full Cite`, `Short Citation`, `Short Cite`, `Short Form` or
  `Parallel Citation`, with or without a period or dash after it. The docket number of a
  database citation is not part of the name, so it may be roman.

recite then checks the name without the label, and the table of authorities lists the case
under its own name. The citation behind the label opens its own citation sentence, as it
does behind `Citation:`, so the abbreviation and final-period rules still apply to it. A
roman name after a bold label is still reported. `Smith *Corp. v. Jones*` is still
reported, because `Smith` is neither bold nor a label. The cost runs the other way: bold
words before an italic name, as in `**Smith** *Corp. v. Jones*`, are read as a label, and so
is `Citation` before a party name of which only the rest is italic. A plain-text file has no
typeface, so there the label stays in the name. McGill is unchanged.

**The Bluebook has two conventions, and recite uses one.** Bluepages B2 italicises the case
name in a court document. Rule 2.1(a) is the law-review convention, which sets the case name
of a full citation in roman. recite's `bluebook` schema follows the Bluepages, which is what
its examples show. This project holds no copy of the Bluebook, so neither number is verified
against the twenty-first edition.

**How to validate it.**

1. Read ALWD 19.2(a)(1) and Chart 8.1, then ALWD 19.2(a)(2)FN.
2. Read Indigo R2.1.
3. Run the counter-example as Markdown. recite reports the roman name.

```bash
printf 'Roe v. Wade, 410 U.S. 113 (1973).\n' | recite --stdin --stdin-format md --only case-name-not-italic
```

4. Run the positive example. recite reports nothing.

```bash
printf '*Roe v. Wade*, 410 U.S. 113 (1973).\n' | recite --stdin --stdin-format md --only case-name-not-italic
```

5. Run the counter-example as plain text. recite reports nothing, because plain text carries
   no formatting.
6. Run a citation with a bold label. recite reports nothing. Remove the asterisks around the
   case name, and recite reports `Commonwealth v. Sinai` without the label.

```bash
printf '**Citation** *Commonwealth v. Sinai*, 714 N.E.2d 830 (Mass. App. Ct. 1999).\n' | recite --stdin --stdin-format md --only case-name-not-italic
```

The rule code is in [`crates/recite-core/src/rules/typography.rs`](../../crates/recite-core/src/rules/typography.rs).

---

## `case-name-comma-italic`

**Severity: warning.** Topic: typeface — case names.

| Manual | Rule number |
|---|---|
| ALWD (8th ed.) | 19.2(a)(1); 8.3(b) |
| Bluebook (21st ed.) | R2.1(a), B2 |
| Indigo Book (2d ed.) | R11.2, R15.2.2 |
| McGill Guide (9th ed.) | 3.3 |

**What it reports.** The italics run on past the end of the case name and take in the
comma that leads into the rest of the citation. Move the end of the italics to before the
comma. Every other typeface rule looks for emphasis that is absent. This one looks for
emphasis that is present and wrong.

**Why the rule is correct.** ALWD 19.2(a)(1) ends with the instruction: the comma between
the case name and the rest of the citation is in ordinary type.

ALWD 8.3(b) states the same thing as a general rule: punctuation after an italic component
is neither italic nor underlined.

The Indigo Book agrees at R11.2: "italicize everything in the case name, but don't italicize
the comma at the end of the case name". R15.2.2 repeats it for short forms: "the case name
is italicized but the comma after the case name is not italicized".

**The rule holds in academic footnotes too.** ALWD 19.2(a)(2)FN sets only the case name and
the punctuation inside it in ordinary type. The separating comma is not internal
punctuation, so 19.2(a)(1) is never displaced. recite checks the comma whether or not the
name itself is roman.

**How to validate it.**

1. Read ALWD 19.2(a)(1) and 8.3(b), then Indigo R11.2 and R15.2.2.
2. Run the counter-example. recite reports the italic comma.

```bash
printf '*Carman,* 749 F.3d at 199.\n' | recite --stdin --stdin-format md --only case-name-comma-italic
```

3. Run the positive example. recite reports nothing.

```bash
printf '*Carman*, 749 F.3d at 199.\n' | recite --stdin --stdin-format md --only case-name-comma-italic
```

4. Repeat step 2 with `--config` naming `document_type = "academic"`. recite still reports
   the comma.

The rule code is in [`crates/recite-core/src/rules/typography.rs`](../../crates/recite-core/src/rules/typography.rs).

---

## `id-not-italic`

**Severity: warning.** Topic: typeface — short citations.

| Manual | Rule number |
|---|---|
| ALWD (8th ed.) | 18.3(b) |
| Bluebook (21st ed.) | R4.1, B2 |
| Indigo Book (2d ed.) | R2.1 |
| McGill Guide (9th ed.) | 1.4.2 |

**What it reports.** The short-form keyword is in ordinary type. Italicise it. Under the
three American manuals the keyword is `Id.` and the period is part of it. Under the McGill
Guide the keyword is `ibid`, which carries no period.

**Why the rule is correct.** ALWD's Chart 8.1 lists the short citations `id.` and `supra`,
and points at 18.3 and 18.4. The Indigo Book lists cross references, including `id.`, among the
italicised components at R2.1.

The McGill Guide is not free to read. The University of Calgary Law Library's McGill Guide
quick reference prints `Ibid` in italics and attributes the rule to 1.4.2. The catalogue's
`abbreviation_periods = false` for the McGill schema is why recite's message drops the
period there.

**How to validate it.**

1. Read ALWD 18.3(b) and Chart 8.1, then Indigo R2.1.
2. Run the counter-example. recite reports it and names the period.

```bash
printf 'Roe v. Wade, 410 U.S. 113 (1973).\n\nId. at 164.\n' | recite --stdin --stdin-format md --only id-not-italic
```

3. Run the positive example, with `*Id.*` in place of `Id.` recite reports nothing.
4. Repeat step 2 under `--schema mcgill`, writing `Ibid at 164.` The message names no
   period, because the McGill keyword has none.

The rule code is in [`crates/recite-core/src/rules/typography.rs`](../../crates/recite-core/src/rules/typography.rs).

---

## `supra-not-italic`

**Severity: warning.** Topic: typeface — short citations.

| Manual | Rule number |
|---|---|
| ALWD (8th ed.) | 8.3(a); 17.2(a)FN; 18.4 |
| Bluebook (21st ed.) | R4.2, B2 |
| Indigo Book (2d ed.) | R2.1 |
| McGill Guide (9th ed.) | 1.4.3 |

**What it reports.** The word `supra` or `infra` is in ordinary type. Italicise the word.
The comma after it stays in ordinary type.

**Why the rule is correct.** ALWD 8.3(a) sends the reader to Chart 8.1, which lists two
entries that cover this word: one for internal cross-references with `supra` and `infra`,
pointing at 17.2FN, and one for the short citations `id.` and `supra`, pointing at 18.3 and
18.4. The Indigo Book
lists "Cross references, (e.g., *infra, supra* and *id.*)" among the italicised components
at R2.1.

**The rule number used to be wrong.** The catalogue read `8.3(a); 18.4(c)`. ALWD 18.4(c)
gives the format of a `supra` short citation and says nothing about typeface. The entry now
reads `8.3(a); 17.2(a)FN; 18.4`, which are the three places the guide's own chart points to.

**How to validate it.**

1. Read ALWD 8.3(a) and Chart 8.1. Find the two rows that name `supra`.
2. Read ALWD 18.4(c). Confirm that it states a format and no typeface.
3. Run the counter-example. recite reports it.

```bash
printf 'Tribe, supra, at 42.\n' | recite --stdin --stdin-format md --only supra-not-italic
```

4. Run the positive example. recite reports nothing.

```bash
printf 'Tribe, *supra*, at 42.\n' | recite --stdin --stdin-format md --only supra-not-italic
```

The rule code is in [`crates/recite-core/src/rules/typography.rs`](../../crates/recite-core/src/rules/typography.rs).

---

## `signal-not-italic`

**Severity: warning.** Topic: typeface — signals.

| Manual | Rule number |
|---|---|
| ALWD (8th ed.) | 3.4 |
| Bluebook (21st ed.) | R2.1(d), B2 |
| Indigo Book (2d ed.) | R2.1 |
| McGill Guide (9th ed.) | — |

**What it reports.** An introductory signal is in ordinary type, in whole or in part.
Italicise the signal. In a combined signal, the comma that joins the two signals is part of
the signal and is italic: `*See, e.g.*,` passes, and `*See*, *e.g.*,` is reported. The
comma that follows the signal stays in ordinary type. ALWD Chart 3.1 says so of *e.g.*: its
periods are italic and the comma after it is not, and where it joins another signal, the
comma in front of it is italic.

**A limit you must know.** recite does not report an italic comma after the signal.
`*See, e.g.,*` passes, although 8.3(b) keeps the punctuation after such a component out of
italics.

**Why the rule is correct.** ALWD 3.4 states the rule and its one exception. A signal is
normally italic, under Rule 8. A signal word that serves as the verb of a sentence of text
is not.

The Indigo Book lists "Introductory signals (e.g., *see, cf.* and *accord*)" among the
italicised components at R2.1.

The McGill Guide carries an em dash because recite records no McGill rule on signal
typeface. That is a claim about recite's catalogue, not proof that the Guide is silent. The
Guide is not free to read.

**A limit you must know.** recite tells the signal from the verb by grammar: prose leads
into the word and the citation ends the sentence. A lower-case signal that opens the **last**
citation clause of a sentence meets both conditions and is a signal all the same, so recite
misses it. The rule errs towards silence, which is the safer direction for a linter.

**How to validate it.**

1. Read ALWD 3.4 and Indigo R2.1.
2. Run the counter-example. recite reports the roman signal.

```bash
printf 'See *Roe v. Wade*, 410 U.S. 113 (1973).\n' | recite --stdin --stdin-format md --only signal-not-italic
```

3. Run the positive example. recite reports nothing.

```bash
printf '*See* *Roe v. Wade*, 410 U.S. 113 (1973).\n' | recite --stdin --stdin-format md --only signal-not-italic
```

4. Test the verb exception. recite reports nothing here, because `see` is the sentence's
   verb.

```bash
printf 'For examples of the doctrine, see *Roe v. Wade*, 410 U.S. 113 (1973).\n' | recite --stdin --stdin-format md --only signal-not-italic
```

The rule code is in [`crates/recite-core/src/rules/typography.rs`](../../crates/recite-core/src/rules/typography.rs).
