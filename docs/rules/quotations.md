# Quotations

Two rules. They read the quoted text itself, not the citation that follows it.

Read [the index](README.md) first. It gives the glossary, the four manuals, and the five
steps that validate any rule.

---

## `quotation-block-required`

**Severity: warning.** Topic: quotations — block quotations.

| Manual | Rule number |
|---|---|
| ALWD (8th ed.) | 6.5(a) |
| Bluebook (21st ed.) | R5.1(a) |
| Indigo Book (2d ed.) | R9.1 |
| McGill Guide (9th ed.) | — |

**What it reports.** The document holds a quotation of fifty words or more inside
quotation marks, in the run of the text. The rule asks you to set the quotation as an
indented block and to delete the quotation marks.

**Why the rule is correct.** ALWD 6.5(a) states the word count and both actions. A quotation
of fifty words or more goes in a single-spaced block, indented one tab from each margin, and
the block takes no quotation marks.

The Indigo Book states the same count at R9.1: "Set off quotations consisting of 50+ words
into a block quotation". The Bluebook states it at Rule 5.1(a). The three American manuals
agree, so recite uses one count for all three. The count is a schema convention, not a
constant: `block_quote_words` in `catalog.toml` holds it, and you can change it.

The McGill Guide is absent from the table because it measures a long quotation in **lines**,
not in words. A linter that reads a character stream cannot count lines, because the line
depends on the page. recite therefore sets `block_quote_words = 0` for McGill, which turns
the rule off. recite does not guess.

**How to validate it.**

1. Read ALWD 6.5(a), Bluebook Rule 5.1(a) and Indigo R9.1. Confirm that each states fifty
   words and that each forbids the quotation marks.
2. Count the words in your own quotation. Fifty is the threshold, and fifty words must be
   blocked.
3. Run the rule on a long quotation that stays in the run of the text. recite reports it.
4. Run the rule under `--schema mcgill`. recite reports nothing, because McGill counts
   lines.

```bash
recite --explain quotation-block-required
```

The rule code is in [`crates/recite-core/src/rules/quotes.rs`](../../crates/recite-core/src/rules/quotes.rs).

---

## `ellipsis-form`

**Severity: warning.** Topic: quotations — omissions.

| Manual | Rule number |
|---|---|
| ALWD (8th ed.) | 7.8 |
| Bluebook (21st ed.) | R5.3 |
| Indigo Book (2d ed.) | R8.3.1 |
| McGill Guide (9th ed.) | — |

**What it reports.** A quotation holds an ellipsis that is not three spaced points with a
space either side: `right...rooted`, `right ... rooted`, `right . . .rooted`, or the
single character `…` that a word processor substitutes for three typed periods. The rule
asks you to write `right . . . rooted`, and builds the replacement from what surrounds the
points: `intrusion....The` becomes `intrusion. . . . The` (7.9(c)), and an unspaced
ellipsis closing a quoted sentence becomes ` . . . .` (7.9(b)). It also reports a quotation
that begins with an ellipsis, which 7.9(a) forbids, and suggests deleting it. Points
joined by nonbreaking spaces, which 7.8 recommends, are spaced.

**Why the rule is correct.** ALWD 7.8 states it. An ellipsis is three periods with a space
between each pair, and a space on each side of the whole.

The Indigo Book states the same form at R8.3.1: "The ellipsis in legal writing is
represented by three periods and four spaces." The Bluebook states it at Rule 5.3. The
McGill Guide also has an ellipsis rule, but recite does not yet check quotations for the
Canadian schema, so the rule is absent there.

**A limit you must know.** recite checks how the points are set, not whether an ellipsis
belongs there. A correctly spaced ellipsis that closes a quotation, ` . . .”`, is not
reported, though 7.9(b) puts the sentence's own period after the points, and 7.10(a) leaves
the points out altogether after a word, phrase or fragment worked into the writer's own
sentence; recite cannot tell a sentence from a phrase. And it reads only quotations in
quotation marks, so a block quotation in a plain-text file, which has none, is not checked.

**How to validate it.**

1. Read ALWD 7.8, Bluebook Rule 5.3 and Indigo R8.3.1.
2. Put an unspaced ellipsis inside a quotation and lint the file. recite reports it and
   offers the spaced form as a suggestion.
3. Put the spaced form in the same place. recite reports nothing.

```bash
printf '"a fundamental right...rooted in liberty"\n' | recite --stdin --only ellipsis-form
```

The rule code is in [`crates/recite-core/src/rules/quotes.rs`](../../crates/recite-core/src/rules/quotes.rs).
