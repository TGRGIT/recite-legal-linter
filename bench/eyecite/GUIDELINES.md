# Annotation guidelines: what is a citation, and what are its parts

You are building a gold standard of legal citations. Each item is a short excerpt from a
real legal document — a court opinion, a brief, or a legal memorandum — converted to plain
text. Line breaks, page numbers, running headers and OCR errors are left in, as they would
be in text pasted out of a PDF.

In most items one region is marked with `⟦` and `⟧`. Your job is to list **every citation
that overlaps the marked region**, even partly, and to read each one into its parts. If the
marked region contains no citation, the list is empty. Do not list citations elsewhere in
the excerpt that do not touch the marked region.

In a *sweep* item nothing is marked: list **every** citation in the excerpt.

Judge what a careful lawyer would call a citation of an authority. Nothing else matters:
not whether the citation is correctly formatted, not whether it is complete, not whether
you recognise the reporter. A badly formatted citation is still a citation; a number that
looks like one but is not is not.

## Categories

| category | what | examples |
|---|---|---|
| `case` | a citation of a judicial decision, or of an administrative or executive adjudication or opinion published in a reporter-like series | `Roe v. Wade, 410 U.S. 113 (1973)`; `410 U.S. at 164`; `2019 OK 39`; `2005 WL 123456`; `2001 Ohio App. LEXIS 3407`; `Carpenter v. James, No. 22-75 (2d Cir. Mar. 14, 2022)`; `20 I. & N. Dec. 872 (BIA 1994)`; `137 NLRB 1552`; `31 Op. O.L.C. 1`; `40 Op. Att'y Gen. 58`; `69 Comp. Gen. 263`; `48 Op. O.L.C. __ (2024)` |
| `statute` | enacted law and regulations: codes, session laws, the Statutes at Large, public laws, regulations, the Federal Register, constitutions, court rules, treaties, uniform and model codes, foreign statutes | `42 U.S.C. § 1983`; `5 U.S.C. 706(2)(A)`; `Cal. Penal Code § 187`; `19 O.S. 215.9`; `N.Y. U.C.C. § 2-314(1)`; `Pub. L. No. 108-275, 118 Stat. 831`; `134 Stat. 1182`; `110 Stat. at 2267`; `1878 Miss. Laws 175`; `45 C.F.R. § 149.510`; `85 Fed. Reg. 7425`; `90 Fed. Reg. at 10513`; `U.S. Const. art. III, § 1`; `Fed. R. Civ. P. 12(b)(6)` |
| `secondary` | books, treatises, law review and journal articles, encyclopedias, dictionaries, restatements, reports, newspapers, legislative history documents | `12 Harv. L. Rev. 34 (1999)`; `96 Notre Dame L. Rev. at 684`; `Richard A. Posner, Economic Analysis of Law 23 (2d ed. 1977)`; `39 Am. Jur. 356`; `Restatement (Second) of Torts § 402A`; `H.R. Rep. No. 108-528, at 3` |
| `id` | `Id.`, `id.`, `Ibid.`, `ibid.` standing for the authority cited just before | `Id. at 5`; `id. § 2(g)(3)`; `See id.` |
| `supra` | a name followed by `supra` (or `infra`) standing for an authority cited elsewhere; `supra note 4` | `Posner, supra note 4, at 12`; `Smith, supra`; `McNamara, infra` |
| `url` | a web address given as the source of something | `https://perma.cc/6TGX-YS5D`; `www.bls.gov/charts/` |

### Not citations

* **Internal cross-references** to the document's own parts or pages: `see Part II, infra`;
  `discussed supra`; `supra at 5` (meaning this document's page 5); `infra note 12` with no
  source named.
* **Running headers and footers** that repeat the document's own citation or caption:
  a line `50 Op. O.L.C. __ (Aug. 25, 2026)` at the top of each page of that opinion;
  `Case 1:25-cv-00469 Document 39-1 Filed 04/23/25 Page 29 of 55`. Mark these `not_citation`
  with `"why": "header"` — if the marked region is one, return it that way rather than an
  empty list, so it can be told apart from prose.
* Bare section or paragraph references with no code named, in prose or in a citation:
  `§ 1983`, `§§ 471–472`, `¶ 12`. Do not list them. (A bare section after `Id.` is part of
  the `id` citation, not a separate one.)
* Dates, dollar amounts, docket captions, page numbers, exhibit numbers, statistics, and
  any other number that merely resembles a volume and page.
* A case name with no citation attached (`In Roe, the Court held …`).

### One citation or several

* Each member of a **parallel citation** is its own `case` citation:
  `410 U.S. 113, 93 S. Ct. 705, 35 L. Ed. 2d 147 (1973)` is three. They share the case
  name, court and year.
* A **string citation** (`A; B; C`) is one citation per authority.
* A public law with its Statutes at Large page, `Pub. L. No. 108-275, 118 Stat. 831`, is
  one `statute` citation (two numbers for one enactment). A section of a code followed by
  its Statutes at Large source is also one.
* A citation inside another citation's explanatory parenthetical — `(citing Davis v.
  Shalala, 862 F. Supp. 1, 4 (D.D.C. 1994))` — is its own citation.
* Subsequent history (`aff'd, 92 U.S. 90 (1875)`) is its own `case` citation.

## Form

`form` is `full` or `short`:

* a `case` is `full` when it gives a first page (or a blank `__`/`___` in place of one, or a
  public-domain, database or docket number), `short` when it gives only a pinpoint:
  `410 U.S. at 164`, `Roe, 410 U.S. at 164`, `2016 WL 123, at *3` written after the full cite
  in the short form `Name, 2016 WL 123, at *3` is still `full`.
* a `statute` is `short` when it is a short form of an earlier full citation —
  `110 Stat. at 2267`, `90 Fed. Reg. at 10513` — otherwise `full`.
* a `secondary` is `short` when it is `Vol. Journal at page` — `96 Notre Dame L. Rev. at 684`
  — otherwise `full`.
* `id`, `supra` and `url` have no form; leave it `null`.

## Parts

Give the parts as the document gives them, corrected only for obvious OCR or extraction
damage (`U.S.\n457` is page 457; `Dali.` in a nineteenth-century citation is `Dall.`).
Use `null` for a part that is not there. Do not supply a part from your own knowledge: if the
citation does not state its year, `year` is `null`.

For a `case`:

* `name` — the case name as written, without signal or label: `Roe v. Wade`,
  `Ams. for Prosperity v. Grewal`, `In re Burbano`; for a short form, the short name if
  one is written (`Roe`), else `null`.
* `volume` — integer; the year for a public-domain or database citation (`2019` in
  `2019 OK 39`, `2005` in `2005 WL 123456`).
* `reporter` — the reporter, database or public-domain court code as written, spaces
  normalised: `U.S.`, `F. Supp. 2d`, `So.2d`, `WL`, `U.S. Dist. LEXIS`, `OK`, `Op. O.L.C.`.
* `page` — the first page (or document number) as a string: `"113"`, `"123456"`, `"__"`.
  `null` for a short form.
* `pin` — the first pinpoint as a string, exactly the first page/paragraph/star page cited:
  `"164"` for `, 164-65`; `"*6"` for `, at *6`; `"¶ 19"` for `, ¶ 19`; `"1341"` for
  `, 1341–42`. For a short form `410 U.S. at 164`, `"164"`. `null` if none.
* `year` — integer year of decision, from the parenthetical (for every member of a parallel
  citation, the year in the chain's parenthetical).
* `court` — the court as the parenthetical abbreviates it (`9th Cir.`, `S.D.N.Y.`,
  `Tex. App.`), or, where the parenthetical names no court because the reporter implies it,
  the court the reporter implies: `U.S.` → `U.S. Supreme Court`; a state's official reporter
  → that state's highest court only if the reporter covers only that court (`Cal. 4th` →
  `Cal.`), otherwise `null`.
* `docket` — a docket number, if the citation gives one: `22-75`.

For a `statute`:

* `title` — the title or volume number in front of the code, as a string: `"42"` in
  `42 U.S.C. § 1983`, `"118"` in `118 Stat. 831`, `"19"` in `19 O.S. 215.9`; `null` if
  none (`Cal. Penal Code § 187`).
* `code` — the code or series as written: `U.S.C.`, `C.F.R.`, `Stat.`, `Fed. Reg.`,
  `Cal. Penal Code`, `O.S.`, `Pub. L. No.`, `U.S. Const.`.
* `section` — the first section, rule, article or page cited, with its subdivisions, as
  a string: `"1983"`, `"706(2)(A)"`, `"831"`, `"108-275"` for a public law number,
  `"art. III, § 1"`.
* `year` — if the citation gives one.

For `secondary`, give `name` (author and title, or the journal article title if that is all
there is), `volume`, `reporter` (the journal or series abbreviation, e.g.
`Harv. L. Rev.`), `page` and `year` where present. For `id`, `supra` and `url`, give only
`pin` (for `id`/`supra`) and `name` (for `supra`: the name in front of it).

## Output

For each item, write one JSON object on one line:

```json
{"item": "op-123#45", "citations": [
  {"text": "410 U.S. 113", "category": "case", "form": "full", "name": "Roe v. Wade",
   "volume": 410, "reporter": "U.S.", "page": "113", "pin": "164", "year": 1973,
   "court": "U.S. Supreme Court", "docket": null}
]}
```

* `text` is the **core** of the citation copied exactly from the excerpt, character for
  character, line breaks included (write them as `\n`): for a case the volume through the
  page (`410 U.S. 113`) or through the pinpoint for a short form (`410 U.S. at 164`), or the
  docket number (`No. 22-75`) where there is no reporter; for a statute the title through the
  section (`42 U.S.C. § 1983`, `Pub. L. No. 108-275`); for `id` the keyword (`Id.`); for
  `supra` the name through the keyword (`Smith, supra`); for `secondary` the volume through
  the page for an article (`12 Harv. L. Rev. 34`), otherwise the title (`Economic Analysis
  of Law`); for `url` the address. It must be an exact substring of the excerpt.
* Omit keys whose value is `null` if you like; include `category` and `text` always.
* A header or footer: `{"text": "...", "category": "not_citation", "why": "header"}`.
* If something is genuinely ambiguous, add `"unsure": true` and a short `"note"`.

Write the objects in the order the items are given, one per item, and nothing else in the
output file.

## Clarifications (settled after the pilot batch)

* `Id.` pointing at the record — an exhibit, a transcript, a video, the complaint — is still
  an `id` citation. Do not mark it unsure.
* `Id. § 951(a)(1), 130 Stat. at 2371` is one `id` citation; its `text` runs from `Id.`
  through the Statutes at Large page.
* An act cited by its short name with a Statutes at Large page — `NSF Act § 10, 64 Stat. at
  152`, `FY 2018 NDAA, § 925(d)(2), 131 Stat. at 1527` — is one short `statute` citation
  whose `text` is the Statutes at Large part (`64 Stat. at 152`): `title` `"64"`, `code`
  `"Stat."`, `section` `"152"`.
* `Pub. L. No. 108-275, 118 Stat. 831` is one full `statute` citation whose `text` is the
  public law number (`Pub. L. No. 108-275`); the same with a popular name in front.
* A session law, `1878 Miss. Laws 175`: `title` is the year or volume in front (`"1878"`),
  `code` the session law series (`Miss. Laws`), `section` the page (`"175"`), and `year`
  the year if it is one.
* `Note, supra, 52 Ind. L.J. at 638` is one short `secondary` citation; the page after `at`
  is its `pin`.
* A revenue ruling, an executive order or another administrative document cited by number
  (`Rev. Rul. 2019-24`, `Exec. Order No. 13199`) is a `statute` (administrative material);
  when it is followed by its Federal Register citation, that is one citation whose `text`
  is the Federal Register part.
* A filed brief or other court paper cited by docket number is `secondary`.
