# Case names

Ten rules. They read the case name at the front of a citation, not the reporter, the court
or the date.

Read [the index](README.md) first. It gives the glossary, the four manuals, and the five
steps that validate any rule.

---

## `case-name-versus`

**Severity: error.** Topic: cases — case name.

| Manual | Rule number |
|---|---|
| ALWD (8th ed.) | 19.2(c) |
| Bluebook (21st ed.) | R10.2.1(a) |
| Indigo Book (2d ed.) | — |
| McGill Guide (9th ed.) | 3.3 |

**What it reports.** The case name separates the two parties with a form the schema does not
use. Under `alwd` and `bluebook`, recite reports `vs.`, `V.`, `Vs.` and `versus`. Under
`mcgill` it reports `v.`, because the McGill Guide writes a bare `v`. Write the separator
your schema uses.

**Why the rule is correct.** The ALWD Guide states the American form at 19.2(c). The
caption may join the parties with `v.`, `vs.` or `versus`. The citation always joins them
with a lower-case `v.`

The McGill Guide is not free to read. This page relies on the University of Alberta Law
Library tutorial on legal citation, which states the Canadian form:

> The entire style of cause should be italicized, including the v or action, which should
> be lowercase and not be followed by a period.

The Bluebook is not free to read either. The library guides of Suffolk University Law
School and the University of Illinois Chicago put the party-name rules at R10.2.1, and
every example in them writes `v.` with a period. The number R10.2.1(a) is not verified
against the 21st edition.

The Indigo Book carries an em dash because it states no rule on the separator. It names the
"v." in the heading of R11.5.2 and writes `v.` in every example, and it gives no
instruction on the form. recite therefore does not report this rule under `--schema indigo`.

**How to validate it.**

1. Read ALWD 19.2(c). Confirm the sentence that covers "v.," "vs." and "versus".
2. Run the first command below. recite reports `vs.` and suggests `v.`.
3. Run the second command below. recite reports the period and suggests `v`.
4. Select the rule under `--schema indigo`. recite refuses the selection, because the
   Indigo Book does not state the rule.

```bash
printf 'Roe vs. Wade, 410 U.S. 113 (1973)\n' | recite --stdin --only case-name-versus
printf 'Roe v. Wade, 410 U.S. 113 (1973)\n' | recite --stdin --schema mcgill --only case-name-versus
```

The rule code is in [`crates/recite-core/src/rules/case_name.rs`](../../crates/recite-core/src/rules/case_name.rs).

---

## `case-name-missing`

**Severity: warning.** Topic: cases — case name.

| Manual | Rule number |
|---|---|
| ALWD (8th ed.) | 19.1 |
| Bluebook (21st ed.) | R10.2 |
| Indigo Book (2d ed.) | R11.1 |
| McGill Guide (9th ed.) | 3.2 |

**What it reports.** The citation gives a reporter volume, a reporter, a first page and a
year, and it gives no case name. recite reads this as a full citation with the name left
out. Put the case name in front of the volume number.

**Why the rule is correct.** The case name is the first component of a full citation. ALWD
19.1 sets out the order of up to nine components. The name comes first, then the volume, the
reporter, the first page and any pinpoint, and then the parenthetical with the court and
the date.

The Indigo Book gives the same order at R11.1:

> Italicized case name followed by an unitalicized comma
>
> volume number, reporter, first page of the case in the reporter
>
> comma, space, and pincite to an exact page

The Bluebook is not free to read. The Suffolk University Law School guide names Rule 10.2 as
the party-name rule for both textual sentences and citation sentences. The number is not
verified against the 21st edition.

The McGill Guide is not free to read. The University of Alberta Law Library tutorial states
that 3.2.1 gives the general form for a neutral citation and 3.2.2 the general form for a
reporter-based citation. The tutorial names the style of cause as the first key element of
both forms.

**A limit you must know.** recite keeps silent in four places where a manual permits the
omission. It reports nothing after a parallel citation, nothing after a subsequent-history
phrase, nothing inside an explanatory reference, and nothing where the prose before the
citation already names the case. The last case is ALWD 2.1(c): the writer names the case in
the sentence and puts the rest of the citation on its own.

**How to validate it.**

1. Read ALWD 19.1 and Indigo R11.1. Confirm that the case name opens the list of components.
2. Run the first command below. recite reports the citation.
3. Run the second command below. recite reports nothing.
4. Name the case in the prose before a bare citation, as in
   `The Court decided Roe v. Wade. 410 U.S. 113 (1973).` recite reports nothing.

```bash
printf '410 U.S. 113 (1973)\n' | recite --stdin --only case-name-missing
printf 'Roe v. Wade, 410 U.S. 113 (1973)\n' | recite --stdin --only case-name-missing
```

The rule code is in [`crates/recite-core/src/rules/case_name.rs`](../../crates/recite-core/src/rules/case_name.rs).

---

## `case-name-et-al`

**Severity: warning.** Topic: cases — case name.

| Manual | Rule number |
|---|---|
| ALWD (8th ed.) | 19.2(c) |
| Bluebook (21st ed.) | R10.2.1(a) |
| Indigo Book (2d ed.) | R11.5.5 |
| McGill Guide (9th ed.) | 3.3 |

**What it reports.** The case name holds `et al.`, `et ux.` or `et vir.`. Each of these
phrases stands for parties the case name leaves out. Delete the phrase. Name only the first
party on each side.

**Why the rule is correct.** ALWD 19.2(c) states the omission. A case name drops `et al.`,
`et ux.` and every other phrase that stands for parties the name does not list.

The Indigo Book states it at R11.5.5:

> Do not add "et al." to indicate the omission of other parties not listed. Delete "et al."
> even if used in a case caption indicating multiple parties.

The Bluebook is not free to read. The Georgetown University Law Center note on Bluebook
citation forms states the instruction and the number: "Do not include 'et al.' in a case
name. Rule 10.2.1(a)." The number is not verified against the 21st edition.

The McGill Guide is not free to read. The University of Alberta Law Library tutorial covers
the style of cause from 3.3 and states the same limit: "Use only a single party name on each
side of the action, and use only last names."

**How to validate it.**

1. Read ALWD 19.2(c) and Indigo R11.5.5. Confirm that each one deletes the phrase.
2. Run the first command below. recite reports `et al.` and suggests that you delete it.
3. Run the second command below. recite reports nothing.
4. Repeat step 2 with `--schema indigo`. recite reports the same finding at R11.5.5.

```bash
printf 'Smith et al. v. Jones, 100 F.3d 1 (1st Cir. 1996)\n' | recite --stdin --only case-name-et-al
printf 'Smith v. Jones, 100 F.3d 1 (1st Cir. 1996)\n' | recite --stdin --only case-name-et-al
```

The rule code is in [`crates/recite-core/src/rules/case_name.rs`](../../crates/recite-core/src/rules/case_name.rs).

---

## `case-name-abbreviation`

**Severity: warning.** Topic: cases — case name.

| Manual | Rule number |
|---|---|
| ALWD (8th ed.) | 19.2(e)(2) |
| Bluebook (21st ed.) | R10.2.1(c), R10.2.2, T6 |
| Indigo Book (2d ed.) | R11.3.1 |
| McGill Guide (9th ed.) | 3.3 |

**What it reports.** The case name spells out a word that the manual's own case-name table
abbreviates, such as `Corporation` for `Corp.`. recite reports the word and suggests the
table's form. Write the abbreviation.

**Why the rule is correct.** ALWD 19.2(e)(2) makes the appendix compulsory. In the name of
an organisation, every word that Appendix 3(E) lists takes the appendix's abbreviation. A
person's own name inside the organisation's name stays as it is.

The Indigo Book states the same duty at R11.3.1:

> Abbreviate common words in case names according to Table T11.

The Bluebook is not free to read. The University of Illinois Chicago guide states that
R10.2.1 applies to every case name, and that a case name in a citation takes the further
abbreviations of R10.2.2. The University of Illinois guide names Table T6 as the word table
for R10.2.2. These numbers are not verified against the 21st edition.

The McGill Guide is not free to read, and it works differently. The University of Alberta
Law Library tutorial covers the style of cause from 3.3 and gives no table of several
hundred required words. recite therefore loads a small Canadian table for `mcgill`, which
holds the corporate designations alone.

**A limit you must know.** recite abbreviates only the words in its own table, and in
general it cannot tell a person's name from an organisation's name. It holds five
exemptions: a state that is itself a party, the United States as a whole party, a caption
phrase such as `Estate of`, a word the appendix exempts in first position, and a person the
court names only by an article and a noun for an individual, as in
`Commonwealth v. A Juvenile` or `In re An Attorney`. That last is the "apart from a
person’s name" of 19.2(e)(2): the designation stands in the caption for the individual's
own name. recite holds a short list of these nouns: `Juvenile`, `Minor`, `Child`, `Infant`,
`Youth`, `Student`, `Patient`, `Juror`, `Witness`, `Attorney` and `Employee`. The article
and the noun must be the whole party. `Doe v. A Corporation` names an organisation in the
same shape, so recite still reports it. It also still reports `A & B Corporation`,
`A.B.C. Corporation` and a designation with no article, such as
`United States v. Juvenile Male`.

recite also keeps silent inside a textual sentence, because ALWD 9.3 states the contrary
duty there. As a general rule, a case name that does grammatical work in a sentence of
prose keeps its words in full, and so does a case name in a citation embedded in that
sentence.

recite reads the text on both sides of the citation to decide this. Prose before the
citation in the same clause puts it inside a sentence, as in `In Acme Corporation v. Jones`.
Where nothing comes before the citation, recite reads the first word after it and its
parentheticals. A lower-case word puts the citation inside a sentence, as the subject of
`Brown v. Board of Education, 347 U.S. 483 (1954), held that ...`. The exceptions carry a
citation sentence on: a history phrase from Chart 19.3, a signal, `with` after `compare`,
`and`, `at`, `available at`, `quoted in`, `cited in` and `reprinted in`. A later
authority after a semicolon is part of a string citation, and recite does not read past
it. A case named `sub nom.` in the history of another stands wherever that citation
stands. Written `sub nom.,` with a comma, the name stays unchecked. Under
`--schema mcgill`, recite reads only the text before the citation.

A citation sentence that follows a sentence of prose is not inside it. recite reads the
period, any closing quotation mark, the space and the capital that opens the citation as a
sentence end. It cannot do so where the word before the period might be an abbreviation:
`Inc.`, `U.S.`, `cf.`, a single letter or digit, as in `Id. at 5.`, or any capitalised word
of nine letters or fewer, such as `Ohio.` or a surname. It does not read `?` or `!` as a
sentence end at all, since company names carry them, as in `Yahoo! Inc.`. In each of these
cases recite keeps silent.

**How to validate it.**

1. Read ALWD 19.2(e)(2) and Indigo R11.3.1. Open ALWD Appendix 3(E) and find the word.
2. Run the first command below. recite reports `Corporation` and suggests `Corp.`.
3. Run the second command below. recite reports nothing.
4. Put the same citation inside a textual sentence, as in
   `In Acme Corporation v. Jones, 100 F.3d 1 (1st Cir. 1996), the court agreed.` recite
   reports nothing, under ALWD 9.3.
5. Run the third command below, where the citation is its own sentence after a sentence of
   prose. recite reports `Corporation`, as in step 2.
6. Run the fourth command below, where the same citation is the subject of a textual
   sentence. recite reports nothing, under ALWD 9.3.
7. Run the fifth command below. recite reports nothing, because `A Juvenile` is the court's
   name for a person. Run the sixth command below. recite reports `Corporation`, because
   `A Corporation` names an organisation.

```bash
printf 'Acme Corporation v. Jones, 100 F.3d 1 (1st Cir. 1996)\n' | recite --stdin --only case-name-abbreviation
printf 'Acme Corp. v. Jones, 100 F.3d 1 (1st Cir. 1996)\n' | recite --stdin --only case-name-abbreviation
printf 'The court agreed. Acme Corporation v. Jones, 100 F.3d 1 (1st Cir. 1996).\n' | recite --stdin --only case-name-abbreviation
printf 'The court agreed. Acme Corporation v. Jones, 100 F.3d 1 (1st Cir. 1996), held that the contract was void.\n' | recite --stdin --only case-name-abbreviation
printf 'Commonwealth v. A Juvenile, 334 N.E.2d 617, 621 (Mass. 1975).\n' | recite --stdin --only case-name-abbreviation
printf 'Doe v. A Corporation, 709 F.2d 1043 (5th Cir. 1983).\n' | recite --stdin --only case-name-abbreviation
```

The rule code is in [`crates/recite-core/src/rules/case_name.rs`](../../crates/recite-core/src/rules/case_name.rs).

---

## `case-name-abbreviation-form`

**Severity: warning.** Topic: cases — case name.

| Manual | Rule number |
|---|---|
| ALWD (8th ed.) | 19.2(e)(2), 9.1(a) |
| Bluebook (21st ed.) | R10.2.1(c), R10.2.2, T6 |
| Indigo Book (2d ed.) | R11.3.1, T11 |
| McGill Guide (9th ed.) | 3.3 |

**What it reports.** The case name abbreviates a word, but not in the manual's form. The
common fault is a period where the manual writes an apostrophe: `Dept.` for `Dep't`,
`Assn.` for `Ass'n`, `Natl.` for `Nat'l`. recite reports the written form and suggests the
manual's form.

**Why the rule is correct.** ALWD 9.1(a) explains the apostrophe. Most abbreviations end in
a period, but some are contractions, which take an apostrophe and no final period.

ALWD 19.2(e)(2) then makes the guide's own form compulsory over the reporter's form. Where
the caption abbreviates a word one way and Appendix 3(B), Appendix 3(E) or Chart 19.1
abbreviates it another, the citation takes the guide's form.

The Indigo Book prints `Dep't` for `Department` in Table T11, and R11.3.1 makes that table
compulsory. The Bluebook is not free to read; the University of Illinois and University of
Illinois Chicago guides name Table T6 as its equivalent table, under R10.2.2. The Bluebook
numbers are not verified against the 21st edition.

The McGill Guide is not free to read, and it takes the opposite convention. Emond
Publishing's McGill-style reference states it: "In titles following McGill style, in both
citations and running texts, omit periods when using an abbreviation or acronym, except for
'e.g.,' 'i.e.,' and 'etc.'" The University of Alberta tutorial states the same fact. recite
loads a separate Canadian table for `mcgill`, and that table writes `Ltd`, `Co` and `Inc`
with no final period.

**How to validate it.**

1. Read ALWD 9.1(a) and 19.2(e)(2). Find `Department` in Appendix 3(E).
2. Run the first command below. recite reports `Dept.` and suggests `Dep't`.
3. Run the second command below. recite reports nothing.
4. Run the third command below. recite reports `Co.` and suggests `Co`, because the McGill
   Guide drops the period.

```bash
printf "Caron v. N.H. Dept. of Emp. Sec., 294 A.3d 238 (N.H. 2022)\n" | recite --stdin --only case-name-abbreviation-form
printf "Caron v. N.H. Dep't of Emp. Sec., 294 A.3d 238 (N.H. 2022)\n" | recite --stdin --only case-name-abbreviation-form
printf 'Smith v Acme Co. Ltd, 2018 SCC 1\n' | recite --stdin --schema mcgill --only case-name-abbreviation-form
```

The rule code is in [`crates/recite-core/src/rules/case_name.rs`](../../crates/recite-core/src/rules/case_name.rs).

---

## `case-name-local-government`

**Severity: warning.** Topic: cases — case name.

| Manual | Rule number |
|---|---|
| ALWD (8th ed.) | 19.2(j) |
| Bluebook (21st ed.) | R10.2.2 |
| Indigo Book (2d ed.) | R11.3.2 |
| McGill Guide (9th ed.) | — |

**What it reports.** A city, county, township, village, borough, parish or municipality is
itself a party, and the case name abbreviates the generic word: `Cnty. of Kane` for
`County of Kane`. recite reports the abbreviation and suggests the full word. Write the local
government's name in full.

**Why the rule is correct.** ALWD 19.2(j) states the exception to the appendix. Where a
city, a municipality or another local government is itself a party, the case name gives
that party's full name and abbreviates none of its words.

The Indigo Book states the same exception at R11.3.2:

> Abbreviate geographical locations according to Table T12. Do not abbreviate a geographical
> place if it is one of the parties in the case.

The Bluebook is not free to read. The Suffolk University Law School guide states the
exception — use Table T10 "unless the geographical unit is the entire name of the party" —
and the University of Illinois guide attributes that instruction to R10.2.2. The number is
not verified against the 21st edition.

The McGill Guide carries an em dash. This page found no source for an equivalent Canadian
rule, so recite does not report the rule under `--schema mcgill`.

**A limit you must know.** recite recognises the local government in two shapes only. The
first shape puts the generic word first, before `of`, as in `City of Chicago`. The second
shape puts the generic word last, as in `Kane County`. recite excludes `City` and `Town` in
last position, because those words belong to place names more often than to governments. A
designation after the locality — a board, a district, a department, a company — puts the
party under a different rule, and recite applies the abbreviation table to it again. A local
government in any other shape keeps its abbreviation and gets no finding.

**Where the guide disagrees with itself.** Three examples that the ALWD Guide prints under
other rules abbreviate a local government that is a party: a county under 12.5(d), a village
under 19.14(c), and another county under 3.6(a). recite reports all three. 19.2(j) keeps
"any of the words" of the party's full name, and `County` is one of those words. 19.2(j)
itself prints three examples, and the one whose party is a township puts the generic word
last and spells it out, as `Santiago v. Warminster Township, 629 F.3d 121 (3d Cir. 2010)`
does. The village example under 19.14(c) puts its generic word before `of`, the shape of
`Bielanski v. Cnty. of Kane`, so no narrower rule could let the guide's form through and
still report this one.

**How to validate it.**

1. Read ALWD 19.2(j) and Indigo R11.3.2. Confirm that the party's own name stays full.
2. Run the first command below. recite reports `Cnty.` and suggests `County`.
3. Run the second command below. recite reports nothing.
4. Select the rule under `--schema mcgill`. recite refuses the selection, because the McGill
   Guide does not state the rule.

```bash
printf 'Bielanski v. Cnty. of Kane, 550 F.3d 632 (7th Cir. 2008)\n' | recite --stdin --only case-name-local-government
printf 'Bielanski v. County of Kane, 550 F.3d 632 (7th Cir. 2008)\n' | recite --stdin --only case-name-local-government
```

The rule code is in [`crates/recite-core/src/rules/case_name.rs`](../../crates/recite-core/src/rules/case_name.rs).

---

## `case-name-united-states`

**Severity: error.** Topic: cases — case name.

| Manual | Rule number |
|---|---|
| ALWD (8th ed.) | 19.2(h) |
| Bluebook (21st ed.) | R10.2.2 |
| Indigo Book (2d ed.) | R11.5.8 |
| McGill Guide (9th ed.) | — |

**What it reports.** The government of the United States is a whole party, and the case name
writes it `U.S.`, `US` or `United States of America`. recite reports the party and suggests
`United States`. The abbreviation `U.S.` stays correct inside a longer name, such as
`U.S. Term Limits, Inc.` or `U.S. Dep't of Agric.`

**Why the rule is correct.** ALWD 19.2(h) states both halves of the rule. Where the federal
government is a party, the case name calls it `United States`, never `US` or `U.S.`,
whatever the caption says. Where the caption adds `of America`, the case name drops those
words.

The same rule adds the exception that recite honours: where the words are part of the name
of a department, an agency or an organisation, they take the abbreviation `U.S.` The Indigo
Book states the rule at R11.5.8:

> Spell out "United States" when it is a named party. Omit "of America."

The Bluebook is not free to read. The Georgetown University Law Center note states the
substance: "Always spell out 'United States' in a case name when the U.S. is a party, but
use the abbreviation when it is part of an agency or company name." The Suffolk and
University of Illinois guides put the geographical-unit exception at R10.2.2. The number is
not verified against the 21st edition.

The McGill Guide carries an em dash, because the American federal government is not a party
the Canadian guide provides for. recite does not report the rule under `--schema mcgill`.

**How to validate it.**

1. Read ALWD 19.2(h) and Indigo R11.5.8. Confirm the whole-party rule and the exception.
2. Run the first command below. recite reports `U.S.` and suggests `United States`.
3. Run the second command below. recite reports `United States of America`.
4. Run the third command below. recite reports nothing, because `U.S.` opens a longer name.

```bash
printf 'U.S. v. Nixon, 418 U.S. 683 (1974)\n' | recite --stdin --only case-name-united-states
printf 'United States of America v. Abbas, 560 F.3d 660 (7th Cir. 2009)\n' | recite --stdin --only case-name-united-states
printf 'U.S. Term Limits, Inc. v. Thornton, 514 U.S. 779 (1995)\n' | recite --stdin --only case-name-united-states
```

The rule code is in [`crates/recite-core/src/rules/case_name.rs`](../../crates/recite-core/src/rules/case_name.rs).

---

## `case-name-leading-the`

**Severity: warning.** Topic: cases — case name.

| Manual | Rule number |
|---|---|
| ALWD (8th ed.) | 19.2(r) |
| Bluebook (21st ed.) | R10.2.1(d) |
| Indigo Book (2d ed.) | R11.5.12 |
| McGill Guide (9th ed.) | — |

**What it reports.** A party's name opens with `The`. recite reports the article and suggests
that you delete it. recite keeps the article in `The King` and `The Queen`.

**Why the rule is correct.** ALWD 19.2(r) states the rule and its three exceptions. A
party's name drops a first word `The`. It keeps the article in three cases: in the name of
the thing an in rem action is brought against, in a popular name the case is known by, and
where the party itself is `The King` or `The Queen`.

The Indigo Book states the same three exceptions at R11.5.12:

> Delete "the" as the first word of a party's name. Make an exception if the party is "The
> Queen" or the "The King," or when referring to the established popular name in a citation
> or citation clause. Also retain "the" if it is part of the name of the object of an in rem
> action.

The Bluebook is not free to read. The University of Illinois Chicago guide sets out R10.2.1(d)
with the same content, and gives `The Queen v. Lydon` and `In re The Thames Bridge` as the
exceptions. The number is not verified against the 21st edition.

The McGill Guide carries an em dash. This page found no source for an equivalent Canadian
rule, so recite does not report the rule under `--schema mcgill`.

**A limit you must know.** recite reads the rule only where the case name holds a versus
separator. An in rem name and an established popular name carry no separator, so recite
passes over both. recite does not hold a list of popular names, so a popular name with a
separator gets a finding you must ignore.

**How to validate it.**

1. Read ALWD 19.2(r) and Indigo R11.5.12. Confirm the three exceptions.
2. Run the first command below. recite reports `The` and suggests that you delete it.
3. Run the second command below. recite reports nothing.
4. Run the third command below. recite reports nothing, because `The King` is an exception.

```bash
printf 'The Dow Chem. Co. v. United States, 476 U.S. 227 (1986)\n' | recite --stdin --only case-name-leading-the
printf 'Dow Chem. Co. v. United States, 476 U.S. 227 (1986)\n' | recite --stdin --only case-name-leading-the
printf 'The King v. Angee, 8 Haw. 259 (1891)\n' | recite --stdin --only case-name-leading-the
```

The rule code is in [`crates/recite-core/src/rules/case_name.rs`](../../crates/recite-core/src/rules/case_name.rs).

---

## `case-name-surname-suffix`

**Severity: warning.** Topic: cases — case name.

| Manual | Rule number |
|---|---|
| ALWD (8th ed.) | 19.2(d)(1) |
| Bluebook (21st ed.) | R10.2.1(g) |
| Indigo Book (2d ed.) | R11.5.1 |
| McGill Guide (9th ed.) | — |

**What it reports.** A party's name keeps a surname suffix: `Jr.`, `Sr.`, `II`, `III` or
`IV`. recite reports the suffix and suggests that you delete it. An individual party carries
the surname alone.

**Why the rule is correct.** ALWD 19.2(d)(1) names the suffixes. A party who is a person
appears by surname alone, spelled as the caption spells it, and the surname drops a suffix
such as `Jr.` or `III`.

The Indigo Book states the surname rule at R11.5.1, and it is narrower: "use the person's
full family name (i.e., their surname). Delete first name and initials." The Indigo Book
does not name the suffixes. recite reports the rule under `--schema indigo` on the strength
of the surname rule alone.

The Bluebook is not free to read. The University of Illinois Chicago guide gives R10.2.1(g)
as the given-names rule: "omit given names or initials of individuals, but not in names of
business firms". That guide does not name the suffixes either, and the number is not
verified against the 21st edition.

The McGill Guide carries an em dash. The University of Alberta tutorial states that a
Canadian style of cause uses "only last names", and this page found no McGill rule number
for the suffixes. recite does not report the rule under `--schema mcgill`.

**A limit you must know.** recite reads `Jr.` and `Sr.` where a party ends, with or without
the comma. It reads `II`, `III` and `IV` only at the end of the name or before the
separator. A numeral inside an organisation's name keeps its place: `La Costita III, Inc.`
gets no finding, because a business designation follows it.

**How to validate it.**

1. Read ALWD 19.2(d)(1). Confirm the sentence that omits "Jr." and "III".
2. Run the first command below. recite reports `, Jr.` and suggests that you delete it.
3. Run the second command below. recite reports nothing.
4. Repeat step 2 with `--schema indigo`. recite reports the same finding at R11.5.1.

```bash
printf 'Drohan v. Vaughn, Jr., 176 F.3d 17 (1st Cir. 1999)\n' | recite --stdin --only case-name-surname-suffix
printf 'Drohan v. Vaughn, 176 F.3d 17 (1st Cir. 1999)\n' | recite --stdin --only case-name-surname-suffix
```

The rule code is in [`crates/recite-core/src/rules/case_name.rs`](../../crates/recite-core/src/rules/case_name.rs).

---

## `case-name-stray-period`

**Severity: error.** Topic: cases — case name.

| Manual | Rule number |
|---|---|
| ALWD (8th ed.) | 19.1, 19.2(e) |
| Bluebook (21st ed.) | R10.2 |
| Indigo Book (2d ed.) | R8 |
| McGill Guide (9th ed.) | — |

**What it reports.** The case name ends in a period, and the word before that period is one
Appendix 3(E) lists spelled out. The period closes no abbreviation, so the citation reads
`A Juvenile., 334 N.E.2d 617` — the name's full stop and the citation's comma back to back.

**Why the rule is correct.** Two rules together. ALWD 19.2(e)(2) is where an abbreviation in
an organisation's name comes from — Appendix 3(E), with Appendix 3(B) for geographic terms
and Chart 19.1. Every word of an organisation's name that Appendix 3(E) lists takes its
abbreviation; a person's name inside it does not.

The same rule also allows a writer to shorten a word the appendix does not list, if the word
has at least eight letters, the abbreviation saves a lot of space, and readers will
understand it at once. recite does not read those, which is one more reason the test below asks only about words the
appendix lists.

And 19.1 gives the components of a full citation, in which what separates the case name from
the volume number is a comma. Nothing in either puts a period at the end of a name. A word
the appendix knows spelled out is by definition not one of the appendix's abbreviations, so
a period after it belongs to neither rule.

**Why `double-punctuation` cannot report this.** That rule matches `,,`, `..`, `,.` and
`.,,` — and deliberately *not* a plain `.,`. The reason is `Sanders v. Brown Co., 123 F.3d 4`:
a period followed by a comma is correct after every `Co.`, `Inc.`, `Ass'n`, `Bros.` and
`Dep't of Transp.` in a brief, and a rule that reported them all would be turned off within
a page. The distinction is not the punctuation, it is the word in front of it.

**Why the test is a table lookup and not the shape of the word.** The obvious reading —
anything recite's tables do not carry is not an abbreviation — was tried first and is wrong.
recite's table is Appendix 3(E), not the set of every abbreviation in use, so a real one it
happens not to list is reported as a stray period on a correct citation. `Pub. v. Dom.,
2019 OK 39` in this project's own CLI fixtures was the case that found it. The rule now asks
the narrower question, which the table can actually answer: is this word a KEY in
Appendix 3(E)? `Juvenile` is, abbreviated `Juv.`, so `Juvenile.` is neither the word nor its
abbreviation.

**What that costs.** A surname wearing a full stop — `In re Estate of Vaughn.` — passes in
silence, because no appendix abbreviates `Vaughn`. That is the trade this project makes
everywhere: a quiet linter over one that is occasionally wrong about a correct citation.

**The correction is to delete the period.** recite suggests the deletion, and for this
example it is the only right edit: `Commonwealth v. A Juvenile, 334 N.E.2d 617`.
Abbreviating the word would also give the period something to close, and in an
organisation's name that is the edit 19.2(e)(2) requires anyway. But `A Juvenile` is not an
organisation's name. It is the court's name for a person it keeps anonymous, which
19.2(e)(2) leaves alone — "apart from a person’s name" — and which `case-name-abbreviation`
therefore does not ask you to shorten. Deleting the period is also the edit that is right
wherever the name is part of a textual sentence, where Rule 9.3 generally does not
abbreviate words in a case name.

**How to validate it.**

1. Read ALWD 19.2(e)(2), then find `Juvenile` in Appendix 3(E). Confirm it is listed, and
   that its abbreviation is `Juv.`
2. Run the counter-example. recite reports it and offers the deletion.

```bash
printf 'It has been disallowed. Commonwealth v. A Juvenile., 334 N.E.2d 617, 625 (Mass. 1975).\n' | recite --stdin --only case-name-stray-period
```

3. Run each positive example. recite reports nothing for any of them — the first because
   no period stands between the name and its comma, the rest because `Co.` and `Bros.` are
   abbreviations.

```bash
printf 'It has been disallowed. Commonwealth v. A Juvenile, 334 N.E.2d 617, 625 (Mass. 1975).\n' | recite --stdin --only case-name-stray-period
printf 'The court disagreed. Sanders v. Brown Co., 123 F.3d 4, 9 (5th Cir. 1997).\n' | recite --stdin --only case-name-stray-period
printf 'The court disagreed. Smith v. Jones Bros., 123 F.3d 4, 9 (5th Cir. 1997).\n' | recite --stdin --only case-name-stray-period
```

The rule code is in [`crates/recite-core/src/rules/case_name.rs`](../../crates/recite-core/src/rules/case_name.rs).
