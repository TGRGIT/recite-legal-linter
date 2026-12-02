# The rules, explained

recite checks legal citations against one of four citation manuals. This folder explains
every rule: what the rule reports, why the rule is correct, and how you can check that for
yourself.

These pages use Simplified Technical English. Sentences are short, the voice is active, and
one word carries one meaning. The glossary below fixes the words.

## Glossary

| Word | Meaning in these pages |
|---|---|
| rule | One of recite's 95 checks. A rule has an identifier such as `reporter-spacing`. |
| rule number | The number a citation manual gives to its own rule, such as ALWD `19.4(a)`. |
| manual | The ALWD Guide, the Bluebook, the Indigo Book or the McGill Guide. |
| schema | recite's name for the manual it checks against: `alwd`, `bluebook`, `indigo` or `mcgill`. |
| citation | The reference to a legal authority in the document that recite reads. |
| finding | One report from one rule about one citation. |
| severity | `error`, `warning` or `off`. An error means the citation cannot be correct. |

## The four manuals

| Schema | Manual | Edition these rule numbers belong to | System |
|---|---|---|---|
| `alwd` | ALWD Guide to Legal Citation | Eighth edition (2026) | United States |
| `bluebook` | The Bluebook: A Uniform System of Citation | Twenty-first edition | United States |
| `indigo` | The Indigo Book: A Manual of Legal Citation | Second edition, 2.0 with the 2023 updates | United States |
| `mcgill` | Canadian Guide to Uniform Legal Citation | Ninth edition (2018) | Canada |

Read these warnings before you rely on a rule number.

**Warning.** Editions renumber. The ALWD eighth edition renumbers the guide from end to
end: the seventh edition calls cases Rule 12, and the eighth calls them Chapter 19. Check
each number against the edition you hold.

**Warning.** The Indigo Book numbers in these pages are second-edition numbers. The copy at
`law.resource.org/pub/us/code/blue/IndigoBook.html` is the first edition (2016). The first
edition numbers its rules R1 to R21 with no nesting, so none of these numbers exist in it.

**Warning.** A manual that does not state a rule gets an em dash in that rule's table. For a
rule that rests on a manual, the rule then does not exist for that schema. recite does not
report it, `--list-rules` does not print it, and `--only` cannot switch it on.

Two groups of rules rest on no manual: [`authority-persuasive`](authority.md), which comes
from the judicial hierarchy, and the five [verification](verification.md) rules, which come
from CourtListener. Every row of their tables is an em dash, and they still run under the
schemas their pages name. `--list-rules` prints their source where a rule number would go.

## How to read a rule page

Every rule has four parts.

1. **What it reports.** The condition that makes the rule produce a finding.
2. **Rule numbers.** One row for each manual, with the number that states the rule.
3. **Why the rule is correct.** What the manual says, or the reason recite holds the rule
   when no manual states it. The Indigo Book is free to read and these pages quote it. The
   ALWD Guide is not, and these pages give its rules in recite's own words, quoting no more
   than the few words a point turns on, each with its rule number, so that you can read the
   rule itself in your copy.
4. **How to validate it.** The steps that prove the rule to you.

## How to validate any rule yourself

Do these five steps for the rule you want to check.

1. Print the rule. Run the command below. The output gives the title, the severity, the
   rule number for your schema, and the examples.

```bash
recite --explain reporter-spacing
```

2. Read the manual at that number. Open your copy of the manual and read the rule text.
   Ask one question: does the text at that number state the condition in part 1?

3. Run the counter-example. Put the `error` example from `--explain` in a file and lint it.
   The rule must produce a finding.

```bash
printf "Doe v. Roe, 300 F.App'x 1 (9th Cir. 2008).\n" | recite --stdin --only reporter-spacing
```

4. Run the positive example. Put the `ok` example in a file and lint it. The rule must
   produce no finding.

```bash
printf "Doe v. Roe, 300 F. App'x 1 (9th Cir. 2008).\n" | recite --stdin --only reporter-spacing
```

5. Check the other manuals. Add `--schema bluebook`, `--schema indigo` or `--schema mcgill`
   and repeat steps 3 and 4. A rule that a manual does not state produces no finding under
   that schema.

## Where the rules live in the repository

| Thing | Path |
|---|---|
| The rule table: identifier, severity, rule numbers, examples | `crates/recite-core/src/data/catalog.toml` |
| The rule code | `crates/recite-core/src/rules/` |
| The reporter, court and case-name tables | `crates/recite-core/src/data/` |
| An original example for each ALWD rule, from public sources, with the rule's verdict | `crates/recite-core/tests/data/rule_examples.toml` |
| The Indigo Book's and the McGill Guide's own examples | `crates/recite-core/tests/data/indigo.toml`, `mcgill.toml` |

The rule table is data, not code. You can correct any rule number for your own edition, and
change any severity, in a `recite.toml` file. You do not recompile recite.

```toml
[schema_rules]
"reporter-series-year" = "R12.4(c)"

[severity]
"reporter-spacing" = "off"
```

## The pages

| Page | Rules |
|---|---|
| [Reporters](reporters.md) | 13 |
| [Case names](case-names.md) | 10 |
| [Pincites and page spans](pincites.md) | 13 |
| [Courts and dates](courts-and-dates.md) | 12 |
| [Short forms](short-forms.md) | 8 |
| [Signals and order](signals.md) | 5 |
| [Statutes and regulations](statutes.md) | 15 |
| [Quotations](quotations.md) | 2 |
| [Typeface](typeface.md) | 5 |
| [Structure and online sources](structure.md) | 3 |
| [Canadian citations](canadian.md) | 3 |
| [Authority](authority.md) | 1 |
| [Verification against CourtListener](verification.md) | 5 |
