# Structure and online sources

Three rules. Two read the shape of a citation. One reads a citation to a web page.

Read [the index](README.md) first. It gives the glossary, the four manuals, and the five
steps that validate any rule.

---

## `citation-unbalanced-parens`

**Severity: error.** Topic: citation structure.

| Manual | Rule number |
|---|---|
| ALWD (8th ed.) | 19.1, 19.6(a) |
| Bluebook (21st ed.) | R10.1 |
| Indigo Book (2d ed.) | R11.1 |
| McGill Guide (9th ed.) | 3.2 |

**What it reports.** A parenthesis opens inside the citation and never closes. Close it.

**Why the rule is correct.** ALWD 19.6(a) states it for the court-and-date parenthetical:
the parenthesis opens before the court's abbreviation and closes once the date of decision
(19.7) is in. ALWD 19.1 lists the components of a full case citation, and one of them, the
court-and-date parenthetical, is parenthesised. An explanatory parenthetical, under 19.8(g)
and Rule 5, is a second. The Indigo Book gives the components at R11.1, "Elements of a Full
Citation". A parenthetical that never closes is not one of those components, so the
citation does not have the form the manual gives it.

The rule also catches a real and common slip: the closing bracket of the court-and-date
parenthetical typed after the next parenthetical rather than before it.

**How to validate it.**

1. Read ALWD 19.1, 19.6(a) and Indigo R11.1. Confirm the closing parenthesis.
2. Run the counter-example. recite reports the open bracket. Run it again without
   `--only`, and recite also reports `date-missing`, because the unclosed bracket swallows
   the year.

```bash
printf 'Doe v. Roe, 400 F.3d 100 (7th Cir. 2005 (per curiam)\n' | recite --stdin --only citation-unbalanced-parens
```

3. Run the positive example. recite reports nothing.

```bash
printf 'Doe v. Roe, 400 F.3d 100 (7th Cir. 2005) (per curiam)\n' | recite --stdin --only citation-unbalanced-parens
```

The rule code is in [`crates/recite-core/src/rules/structure.rs`](../../crates/recite-core/src/rules/structure.rs).

---

## `double-punctuation`

**Severity: error.** Topic: citation structure.

| Manual | Rule number |
|---|---|
| ALWD (8th ed.) | 19.1 |
| Bluebook (21st ed.) | R10.1 |
| Indigo Book (2d ed.) | R11.1 |
| McGill Guide (9th ed.) | 3.2 |

**What it reports.** A comma or a period appears twice in a row inside a citation. Delete
one of them.

**Why the rule is correct.** This rule rests on the same ground as the one above: each
manual gives a full citation a fixed shape, and a doubled separator is not part of it. No
manual states the rule in words, because no manual states that a typing slip is wrong.

recite reports the doubled mark only inside a citation it has already recognised. Doubled
punctuation in the surrounding prose is not a citation defect, and recite says nothing
about it.

**How to validate it.**

1. Read ALWD 19.1 and Indigo R11.1 for the components and the single comma between them.
2. Run the counter-example. recite reports the doubled comma.

```bash
printf 'United States v. Nixon,, 418 U.S. 683 (1974)\n' | recite --stdin --only double-punctuation
```

3. Run the positive example, `United States v. Nixon, 418 U.S. 683 (1974)`. recite reports
   nothing.

The rule code is in [`crates/recite-core/src/rules/structure.rs`](../../crates/recite-core/src/rules/structure.rs).

---

## `url-missing-date`

**Severity: warning.** Topic: internet sources.

| Manual | Rule number |
|---|---|
| ALWD (8th ed.) | 38.1(e) |
| Bluebook (21st ed.) | R18.2.2 |
| Indigo Book (2d ed.) | R33.5 |
| McGill Guide (9th ed.) | — |

**What it reports.** A citation to an internet source carries no date. Add the date of the
source in parentheses. Where the page shows no date, give the date you read it, after the
URL and after any permanent preservation link.

**Why the rule is correct.** ALWD 38.1(e) always asks for a date; which date, and where it
sits, depends on the page. A page that is dated takes that date, in parentheses straight
after the site's name (38.1(e)(1)). A page with no date of its own takes the day the writer
last visited or archived it, marked `last visited` and moved after the URL and any
permanent preservation link (38.1(e)(2)). Either date is given as precisely as the source
permits.

The Indigo Book requires the source's own date at R33.5: "Include the date of the webpage or
publication, as published on the website."

**Why this is a warning and not an error.** The rule cannot tell a page that shows no date
from a writer who omitted one. The finding is a prompt to look, not proof of a defect.

The McGill Guide carries an em dash. The McGill Guide does state rules for online sources,
at 1.6 and 6.19; recite does not yet check them for the Canadian schema. The em dash records
a gap in recite, not a gap in the Guide.

**How to validate it.**

1. Read ALWD 38.1(e) and Indigo R33.5.
2. Run the counter-example. recite reports the missing date.

```bash
printf "Nat'l Ctr. for St. Cts., https://www.ncsc.org\n" | recite --stdin --only url-missing-date
```

3. Run the positive example. recite reports nothing.

```bash
printf "Nat'l Ctr. for St. Cts., https://www.ncsc.org [https://perma.cc/AB12-CD34] (last visited Mar. 4, 2024)\n" | recite --stdin --only url-missing-date
```

The rule code is in [`crates/recite-core/src/rules/quotes.rs`](../../crates/recite-core/src/rules/quotes.rs).
