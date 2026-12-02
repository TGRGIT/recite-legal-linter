# Canadian citations

Three rules. The McGill Guide states all three, and no other manual states any of them.
recite reports them only under `--schema mcgill`.

Read [the index](README.md) first. It gives the glossary, the four manuals, and the five
steps that validate any rule.

**The McGill Guide is not free to read, and this project holds no copy.** Every rule number
below comes from Thomson Reuters' published table of contents for the ninth edition, which
names the sections. Where this page states what the Guide *says*, it names the third-party
source. Nothing here is quoted from the Guide itself.

**A tenth edition was published in June 2023.** recite targets the ninth (2018), and
`catalog.toml` says so. Check any number below against the edition you hold.

---

## `year-bracket-form`

**Severity: error.** Topic: cases — year of decision.

| Manual | Rule number |
|---|---|
| ALWD (8th ed.) | — |
| Bluebook (21st ed.) | — |
| Indigo Book (2d ed.) | — |
| McGill Guide (9th ed.) | 3.4, 3.7 |

**What it reports.** The year at the front of the citation is in round brackets where the
reporter takes square brackets, or the reverse. recite decides from its own reporter table,
which records a bracket form for each Canadian reporter.

**Why the rule is correct.** The bracket says whether the year is part of the citation. A
reporter whose volume numbers restart each year needs the year to find the volume, so the
year is part of the citation and takes square brackets. A reporter whose volumes run on
independently does not need it, so the year is a comment on the citation and takes round
brackets.

Thomson Reuters' table of contents for the ninth edition gives section 3.4 as "Year of
Decision" and 3.7.1 as "Year of Reporter", which are the two places the Guide treats the
year. The University of Calgary and Queen's University library guides both print the two
forms, with `[2003] 5 WWR 421` for a year-organised reporter and `(1990), 74 DLR (4th) 321`
for a volume-numbered one.

**Two limits you must know.**

* recite's table gives each reporter **one** bracket form for the whole of its life. Several
  Canadian reporters changed from volume-numbered to year-organised — the Supreme Court
  Reports and the Exchequer Court Reports both did so in 1923 — and recite does not model
  the change. It therefore reports some correct pre-1923 citations as errors.
* A reporter that recite's Canadian table does not hold produces no citation at all, so no
  bracket is checked. The Canadian table has gaps.

Both limits are recorded in the repository. Neither is a claim about the Guide.

**How to validate it.**

1. Find your reporter in
   [`reporters_ca.toml`](../../crates/recite-core/src/data/reporters_ca.toml) and read its
   `year_brackets` field.
2. Confirm against a Canadian library guide that the reporter is organised the way the
   field says, for the years you cite.
3. Run the counter-example. recite reports it and offers the other bracket.

```bash
printf 'Smith v Jones (2003), 5 WWR 421 (Sask CA).\n' | recite --stdin --schema mcgill --only year-bracket-form
```

4. Run the positive example. recite reports nothing.

```bash
printf 'Smith v Jones, [2003] 5 WWR 421 (Sask CA).\n' | recite --stdin --schema mcgill --only year-bracket-form
```

The rule code is in [`crates/recite-core/src/rules/mcgill.rs`](../../crates/recite-core/src/rules/mcgill.rs).

---

## `year-bracket-comma`

**Severity: warning.** Topic: cases — year of decision.

| Manual | Rule number |
|---|---|
| ALWD (8th ed.) | — |
| Bluebook (21st ed.) | — |
| Indigo Book (2d ed.) | — |
| McGill Guide (9th ed.) | 3.4 |

**What it reports.** The comma that separates the style of cause from the citation is on the
wrong side of the year. Move it.

**Why the rule is correct.** The comma follows the bracket, for the same reason the bracket
follows the reporter. A square-bracketed year is part of the citation, so the comma comes
before it: `Smith v Jones, [2003] 5 WWR 421`. A round-bracketed year is not part of the
citation, so the comma comes after it: `Smith v Jones (1990), 74 DLR (4th) 321`. Canadian
library guides print both forms with the comma in those places.

**A limit you must know.** The rule says nothing when no style of cause precedes the year.
A citation that opens a footnote or a table entry has no comma to place, and
`case-name-missing` already reports the absent name.

**How to validate it.**

1. Read the two forms in a Canadian library guide. Note where each comma sits.
2. Run the counter-example. recite reports it.

```bash
printf 'Smith v Jones (1990) 74 DLR (4th) 321 (Ont CA).\n' | recite --stdin --schema mcgill --only year-bracket-comma
```

3. Run the positive example, with the comma after `(1990)`. recite reports nothing.
4. Delete the style of cause and run it again. recite reports nothing, because there is no
   comma to place.

The rule code is in [`crates/recite-core/src/rules/mcgill.rs`](../../crates/recite-core/src/rules/mcgill.rs).

---

## `statute-section-symbol`

**Severity: error.** Topic: statutes — sections.

| Manual | Rule number |
|---|---|
| ALWD (8th ed.) | — |
| Bluebook (21st ed.) | — |
| Indigo Book (2d ed.) | — |
| McGill Guide (9th ed.) | 2.1 |

**What it reports.** A Canadian statutory citation uses the section symbol `§`. The McGill
Guide writes `s` for one section and `ss` for several. Replace the symbol.

**Why the rule is correct.** Thomson Reuters' ninth-edition table of contents gives section
2.1 as "Statutes" and 2.1.10 as "Pinpoint". Canadian library guides and the Court Martial
Appeal Court of Canada's own style guide all print the form `s 745`, with no period, because
the McGill Guide drops periods from abbreviations. The section symbol belongs to the
American manuals.

**A limit you must know.** recite does not report the symbol in a citation to American law,
which a Canadian factum may properly give in its own system's form. recite recognises
American law by a short list of markers — `U.S.C.`, `C.F.R.`, `Stat.`, `Pub. L.` and a few
others. An American **state** code is not on that list, so recite reports `Cal. Penal Code
§ 187` in a Canadian document. Switch the rule off if you cite state codes:

```toml
[severity]
"statute-section-symbol" = "off"
```

recite always suggests `s` or `ss`. A Québec civil-code provision is an article, cited
`art 1457 CCQ`, and recite does not suggest `art`.

**How to validate it.**

1. Read section 2.1 in your own copy of the Guide, or a Canadian library guide that
   reproduces the form.
2. Run the counter-example. recite reports it and offers `s`.

```bash
printf 'Criminal Code, RSC 1985, c C-46, § 745.\n' | recite --stdin --schema mcgill --only statute-section-symbol
```

3. Run the positive example, `Criminal Code, RSC 1985, c C-46, s 745.` recite reports
   nothing.
4. Run a United States Code citation under `--schema mcgill`. recite reports nothing,
   because the guard recognises American law.

The rule code is in [`crates/recite-core/src/rules/mcgill.rs`](../../crates/recite-core/src/rules/mcgill.rs).
