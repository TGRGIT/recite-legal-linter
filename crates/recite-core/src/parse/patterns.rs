//! Compiled matching patterns, derived from the reporter and court tables.
//!
//! Detection is regex-first: an alternation built from the reporter table finds
//! `volume reporter page` triples with high precision, and everything around them
//! (case name, pincite, parenthetical) is recovered by bounded expansion. A looser
//! fallback pattern catches reporters that are not in the table at all, which is what
//! makes `reporter-unknown` possible.

use std::sync::Arc;

use regex::Regex;

use crate::catalog::System;
use crate::data::{self, Tables};

/// Every regular expression the scanner and the rules match with, compiled for one set of
/// [`Tables`].
///
/// The reporter, court, code, publisher and case-word patterns are built from the tables;
/// the rest are fixed. Compiling them is most of the cost of building a [`crate::Linter`],
/// so the built-in tables' patterns are compiled once and shared through
/// [`Patterns::builtin`], and only tables a configuration has extended get a compilation
/// of their own, through [`Patterns::new`].
pub struct Patterns {
    /// `410 U.S. 113` — a known reporter with a first page.
    pub case_core: Regex,
    /// `410 U.S. at 164` — a known reporter in short form.
    pub case_short: Regex,
    /// The reporter alternation anchored at both ends, to ask whether `case_core` can
    /// reach a particular spelling.
    pub reporter_exact: Regex,
    /// A short form whose reporter is not in the table.
    pub case_short_unknown: Regex,
    /// `410 Foo. 113` — an abbreviation-shaped reporter that is not in the table.
    pub case_unknown: Regex,
    /// `Id.`, `id.`, `Ibid.`, optionally with `at 164`.
    pub id: Regex,
    /// `supra` / `infra`, optionally with `note 4` and `at 42`.
    pub supra: Regex,
    /// `42 U.S.C. § 1983`, `17 C.F.R. § 240.10b-5`, and their malformed spellings.
    pub statute: Regex,
    /// Any section symbol followed by a value; used for spacing and plurality checks.
    pub section_symbol: Regex,
    /// A web address beginning `http://`, `https://` or `www.`, running to the next
    /// whitespace, quotation mark, angle bracket or closing bracket; the scanner trims any
    /// sentence punctuation off its end.
    pub url: Regex,

    /// A trailing year in a parenthetical.
    pub trailing_year: Regex,
    /// A trailing month/day before the year in an unreported-decision parenthetical.
    pub trailing_date: Regex,
    /// Doubled comma, or a period against a comma. A doubled period is
    /// `rules::structure`'s `double_periods`, which can tell two from the three of an
    /// ellipsis.
    pub doubled_punct: Regex,
    /// `et al.` inside a case name.
    pub et_al: Regex,
    /// Words that ALWD abbreviates in case names.
    pub unabbreviated_case_word: Regex,
    /// A word abbreviated, but not the way Appendix 3(E) abbreviates it.
    pub nonstandard_case_word: Regex,
    /// `v.` and its misspellings inside a case name.
    pub versus: Regex,
    /// A reporter and page immediately following, which marks a parallel citation rather
    /// than a pincite: `410 U.S. 113, 93 S. Ct. 705`.
    pub parallel_follows: Regex,
    /// A reporter abbreviation at the very start of the text, used to tell a pincite
    /// component from the volume of a parallel citation.
    pub reporter_follows: Regex,
    /// What sits immediately to the left of a citation that is not the first in its
    /// sentence: a page or a year, then the separator.
    pub citation_precedes: Regex,
    /// `(2020)` immediately before a citation — the California and New York habit of
    /// putting the date in front of it.
    pub leading_year_paren: Regex,
    /// `2005 WL 123456`, `2005 U.S. Dist. LEXIS 1234` — an unreported decision.
    pub unreported: Regex,
    /// `2020-Ohio-6898`, `1999-NMCA-035` — the hyphenated public domain citation.
    pub neutral_hyphenated: Regex,
    /// `2009 S.D. 78`, `2022 Guam 17`, `2011 Ark. 474` — a public domain citation whose
    /// identifier is a name rather than a postal code.
    pub neutral_named: Regex,
    /// `T.C. Memo. 2019-1234` — a Tax Court memorandum opinion, numbered by year.
    pub tax_court_memo: Regex,
    /// `Author, Title 25 (8th ed. 2011)` — a book, treatise or report.
    pub book: Regex,
    /// A parenthetical whose text before the year is a court (and optional date), rather
    /// than an explanatory parenthetical that happens to end in digits.
    pub court_date_shape: Regex,
    /// McGill 3.5, the neutral citation: `2001 SCC 1`, `2015 ONCA 123`. The court
    /// identifier is matched against the Canadian court table, so a bare `2015 ABC 12`
    /// is not one. `None` outside the Canadian tables.
    pub neutral: Option<Regex>,
    /// The same shape with any run of capitals, for a mistyped court identifier. Only
    /// accepted where a style of cause precedes it.
    pub neutral_loose: Option<Regex>,
    /// McGill 3.4 and 3.7.1, the year that opens a Canadian citation, in square brackets where the
    /// reporter is organised by year and round where it is not. `None` outside them.
    pub leading_year: Option<Regex>,
    /// The citation system these patterns were built for.
    pub system: System,
    /// An enacted law that is not a code section: a federal session law under ALWD 21.6
    /// (`Pub. L. No. 114-153, § 2, 130 Stat. 376`), or a Canadian statute under
    /// McGill 2.1 (`RSC 1985, c C-46`). Recognised so that an `Id.`, `ibid` or `supra`
    /// after one has an antecedent; nothing about its own form is checked.
    pub enacted_law: Regex,
    /// A citation to a state statutory compilation or a model code — ALWD Appendix 1 and
    /// Chapter 30. Federal codes stay in `statute`, which knows their title numbers.
    ///
    /// `None` where the tables hold no codes, which is every Canadian one: McGill
    /// addresses a statute through Rule 2.1, and `enacted_law` already scans that. It has
    /// to be an option rather than a pattern over an empty alternation, because
    /// `(?P<code>)` matches the empty string — so the rest of the pattern reduces to
    /// "a section symbol and a number", and `§ 43(a), 15 U.S.C. § 1125(a)` was claimed by
    /// a hit that then resolved to no code and threw the U.S.C. citation away with it.
    pub code: Option<Regex>,
    /// A code cited by act and section with no section symbol at all:
    /// `720 Ill. Comp. Stat. 5/12-3`. That is Illinois' form (ALWD 21.4(a), App. 1),
    /// and `code` cannot admit it, because it requires a symbol to keep a code name
    /// followed by a number from reading as a citation. This one is kept off prose
    /// another way: the name is only a code with a number before it, the number
    /// must be there, and the section must be the `act/section` pair with its slash.
    pub code_act: Option<Regex>,
    /// The publisher at the head of a publication parenthetical, and what follows it.
    pub publisher: Regex,
}

/// One pinpoint element: a page, optionally preceded by a note marker, a paragraph
/// symbol or the word `para`, and optionally carrying a note of its own — `506`, `n.5`,
/// `506 n.5`, `*12`, `para 5`.
///
/// `paras?` is admitted for every system: ALWD 13.4 uses `para.` for an unnumbered
/// paragraph, and McGill 3.6 uses `para` for every paragraph pinpoint. Which of the two
/// forms is right is the manual's business, not the scanner's.
///
/// A doubled star and a star spaced from its page, `**3` and `* 3`, are scanned so that
/// `pincite-star-page` can report them (12.5(a) sets a star against its page, unspaced).
/// Without them the pinpoint ended at the star and a full citation was reported as
/// missing its date.
pub(crate) const PINCITE_ELEMENT: &str = r"(?:n{1,2}\.\s*|\x{b6}{1,2}\s*|paras?\.?\s+)?(?:\*{1,2}[ \t]?)?[0-9]+(?:\s*&?\s*n{1,2}\.\s*[0-9]+(?:\s*[-\x{2013}]\s*[0-9]+)?)?";

/// A whole pinpoint: elements joined by the separators Rules 12.3 and 12.4 discuss. The
/// em dash is scanned here although 12.3 does not offer it, so that the rule can report
/// it rather than the scanner silently ending the citation early.
///
/// Or a blank, [`PENDING`]: a decision with no page yet has no pinpoint page either, and
/// is cited `570 U.S. ___, ___ (2013)` and `570 U.S., at ___`. Without it the scanner
/// stopped at the second blank and never reached the court-and-date parenthetical, so a
/// correct citation was reported as having none. The blank is kept as
/// [`PinPart::Other`](super::PinPart::Other), which no page rule compares against anything.
///
/// The serial comma before a conjunction is a separator too: `5, 14, and 26` is one of
/// 12.4's own Incorrect examples, and with one separator allowed the pinpoint ended at
/// 14, so `nonconsecutive-pages-conjunction` never saw it and the citation was reported
/// as missing its date instead.
pub(crate) fn pin() -> String {
    format!(
        r"(?:{PENDING}|{PINCITE_ELEMENT}(?:\s*(?:,\s*(?:&|and)\s|[,\-\x{{2013}}\x{{2014}}]|to|&|and)\s*{PINCITE_ELEMENT})*)"
    )
}

/// The abbreviation ALWD Appendix 1 and Bluebook T1 give each state, as it opens the name
/// of the state's session laws.
const STATE_ABBREVIATION: &str = r"(?:Ala\.|Alaska|Ariz\.|Ark\.|Cal\.|Colo\.|Conn\.|Del\.|D\.\s?C\.|Fla\.|Ga\.|Haw\.|Idaho|Ill\.|Ind\.|Iowa|Kan\.|Ky\.|La\.|Me\.|Md\.|Mass\.|Mich\.|Minn\.|Miss\.|Mo\.|Mont\.|Neb\.|Nev\.|N\.\s?H\.|N\.\s?J\.|N\.\s?M\.|N\.\s?Y\.|N\.\s?C\.|N\.\s?D\.|Ohio|Okla\.|Or\.|Pa\.|R\.\s?I\.|S\.\s?C\.|S\.\s?D\.|Tenn\.|Tex\.|Utah|Vt\.|Va\.|Wash\.|W\.\s?Va\.|Wis\.|Wyo\.)";

/// What follows the state in the name of its session laws: `Laws`, `Acts`, `Sess. Laws`,
/// `Pub. Acts`, `Gen. Laws`, `Acts & Resolves`, `Stat.` (Nevada's), `Legis. Serv.`.
const SESSION_SERIES: &str = r"(?:(?:Reg\.|Spec\.|Extra(?:\.|ordinary)?|[0-9](?:st|d|nd|rd|th)\s+(?:Extra(?:ordinary)?\.?\s+)?)\s*Sess\.\s+)?(?:Sess\.\s+Laws|Pub\.\s+Acts|Priv\.\s+Acts|Spec\.\s+Acts|Gen\.\s+Laws|Spec\.\s+Laws|Local\s+Laws|Laws|Acts(?:\s+&\s+Resolves)?|Stat\.|Legis\.\s+Serv\.)";

/// The part of a public law that a citation addresses, between its number and its page in
/// the Statutes at Large: `§ 33(1)(A)`, `§§ 471–472, 474`, `§303(a)(1)(A), (b)(7)`,
/// `div. E`, `tit. V`, `Sec. 101(f ) [tit. VI, § 658(b)(2)]`, `Title VI`, `app. A` — and the
/// date of enactment the Code's notes put there, `§118, Nov. 28, 1990`. Named parts and
/// dates and nothing else, so that the gap cannot reach across a sentence, a case
/// citation or another law to a `Stat.` page that belongs to something else.
fn law_part() -> String {
    const ONE: &str = r"(?:\x{a7}\x{a7}?|[Ss]ecs?\.|[Dd]iv\.|[Tt]its?\.|[Tt]itle|[Ss]ubtit\.|[Aa]pp\.|[Pp]ts?\.|[Cc]h\.)\s*[0-9A-Za-z](?:[0-9A-Za-z\-\x{2013}]|\([0-9A-Za-z]{1,6}\s?\))*(?:\s*[\-\x{2013}]\s*[0-9A-Za-z()]+|,\s*[0-9][0-9A-Za-z()]*|,\s*\([0-9A-Za-z]{1,6}\)[0-9A-Za-z()]*)*";
    const DATE: &str = r"(?:Jan|Feb|Mar|Apr|May|June?|July?|Aug|Sept?|Oct|Nov|Dec)[a-z]*\.?\s+[0-9]{1,2},\s+[0-9]{4}";
    format!(r"(?:{ONE}|\[{ONE}(?:,\s*{ONE})*\]|{DATE})")
}

/// A period that follows a reporter abbreviation which does not itself end in one.
/// Matched so the citation keeps parsing; Rule 9.1(a) then reports it.
const REPORTER_DOT: &str = r"(?P<repdot>\.)?";

/// A page that has not been assigned yet: `570 U. S. ____ (2013)`.
///
/// A decision of the current Term has no page in its reporter until the bound volume is
/// printed, and until then it is cited with a blank — ALWD 19.4(c), Bluebook R10.8.1(b).
/// Reading the blank is what lets every other rule run over such a citation: its case
/// name, its `v.`, its court-and-date parenthetical, and an `Id.` that follows it. The
/// rules that need a first page ask for one and find `None`, exactly as they do for a
/// short form.
const PENDING: &str = r"_{2,}";

/// A further subdivision of the same section, standing after a comma in a section number:
/// the `(c)` of `§ 250.2(1)(a), (c)`, and the `(g)(2)(B)` of `§ 2000e-5(e), (g)(2)(B)`.
///
/// ALWD 13.3(b) cites scattered subdivisions within one section with a single symbol and
/// commas, `§ 1332(a), (c), (d)`, and a later member of such a list may run deeper than
/// the first: `42 U.S.C. § 2000e-5(e), (g)(2)(B)`.
/// A section number continued only by a comma and a DIGIT stopped at the first `(c)`, so
/// everything after it — the publication parenthetical above all — was outside the
/// citation, and `Model Penal Code § 250.2(1)(a), (c) (A.L.I. 1962)` was told to give
/// the parenthetical it gives.
///
/// The contents are the shapes [`is_subdivision`](super::is_subdivision) admits — up to
/// three digits, lower case with digits after it, one capital, upper-case Roman numerals
/// — so a year, a court or a publisher in parentheses never continues a number. A comma
/// followed by anything else still ends it, and so does a word: 13.3(a) separates a list
/// with commas alone, `§§ 1331, 1343, 1367`, with no `and` or `&` before its last item,
/// so the `and (d)` of `(c) and (d) of which` is left to the sentence. What may run on
/// from the subdivision is the wider of the two classes a first section number takes, the
/// `code` pattern's, so `(c)–(e)` and `(h)(2)(A)` stay in one piece.
const SUBDIVISION_ITEM: &str =
    r"\((?:[0-9]{1,3}|[a-z][a-z0-9]{0,3}|[A-Z]|[IVX]{1,4})\)[0-9A-Za-z()\-\x{2013}\x{2014}./]*";

/// The `at` that introduces a short form's pinpoint, and the comma some writers put in
/// front of it.
///
/// `539 U. S., at 328` is not a slip: it is how the United States Reports and the
/// Supreme Court's own slip opinions write a short form, and so how briefs written to
/// that house style write one. Without the comma the short form did not parse at all —
/// no antecedent was resolved for it, no pinpoint was checked, and it was absent from
/// the table of authorities. The space before `at` stays mandatory, so `410 U.S.at 164`
/// is still not a citation.
const AT: &str = r"\s*,?\s+at\s+";

/// The `p.`, `pp.` or spelled-out `page` a writer may put in front of a pinpoint.
///
/// `296 U. S. at page 192` is how a good deal of mid-century writing cites a pinpoint, and
/// how West's own headnotes did. Without it the short form did not parse at all, so no
/// rule ran over the line; with it, Rule 12.1(c) can object to the spelling instead of the
/// scanner ending the citation early. A page number must still follow, so `at pages` on
/// its own is not a citation.
const PAGE_ABBREVIATION: &str = r"(?P<pabbr>pp?\.\s*|pages?\s+)?";

/// The comma that older citations put between the reporter and the first page.
///
/// `Smith v. Bryan, 99 N.C., 100, 103` is not a typo: a comma there was the ordinary
/// American form through the nineteenth century, and a great deal of the Supreme Court's
/// own early volumes is written that way. Without it the citation did not parse at all —
/// no rule ran over the line, no `Id.` resolved to it, and it never reached the table of
/// authorities. The space stays mandatory, so `99 N.C.,100` is still not a citation.
///
/// This reaches the reporters in the alternation, which holds the curated tables only. An
/// imported reporter — `2 Cranch, 358`, `24 How., 300` — is found through the generic
/// `volume abbreviation page` shape instead, and that shape cannot take a comma without
/// admitting ordinary prose, so the nominative reporters stay outside this.
const REPORTER_PAGE_SEPARATOR: &str = r"\s*,?\s+";

/// A reporter's series written in parentheses after the abbreviation: `24 F. (2d) 341`.
///
/// The Federal Reporter's second series was cited this way into the 1960s, and the
/// American tables spell it `F.2d`, so `Tables::reporter` drops the parentheses to reach
/// it. The Canadian reporters carry their series in the table's own abbreviation —
/// `DLR (4th)` — and match the alternation whole; what this branch adds for them is the
/// series the tables happen not to list, `77 BCLR (2d) 248` among them.
const SERIES_PAREN: &str = r"(?:\s*\((?:[2-9]d|[2-9]th|1[0-9]th)\))?";

/// An alternation over a set of literal strings, longest first so that a longer entry is
/// never pre-empted by a prefix of itself — the regex crate resolves alternations
/// leftmost-first.
fn alternation<'a>(words: impl Iterator<Item = &'a String>) -> String {
    let mut v: Vec<&str> = words.map(|s| s.as_str()).collect();
    data::longest_first(&mut v, |s| s);
    v.iter()
        .map(|w| regex::escape(w))
        .collect::<Vec<_>>()
        .join("|")
}

/// The words, and for each one spelled with a straight apostrophe the same word with the
/// curly one. Kept as plain literals rather than a character class in each, so that the
/// alternation stays one the regex engine can search as a set of strings.
fn either_apostrophe<'a>(words: impl Iterator<Item = &'a String>) -> Vec<String> {
    let mut out = Vec::new();
    for w in words {
        if w.contains('\'') {
            out.push(w.replace('\'', "\u{2019}"));
        }
        out.push(w.clone());
    }
    out
}

impl Patterns {
    /// The patterns for a system's built-in tables, compiled once and shared.
    ///
    /// [`Patterns::new`] is not cheap: most of it is `regex` compiling an alternation
    /// over every reporter abbreviation in the table, and it was measured at 22–28 ms on
    /// a warm machine — an order of magnitude more than scanning a short brief, and
    /// more than parsing the 445 KB of tables it is derived from. Nothing cached it, so
    /// every `Linter::new` paid it again, and both hosts had grown a cache of their own
    /// to avoid doing so: the browser keyed one on the settings text, and the command
    /// line kept a `HashMap` of linters by configuration path.
    ///
    /// Keyed by system alone, which is sound because that is exactly what
    /// [`Tables::builtin`] is keyed by, and the patterns are a pure function of the
    /// tables. A configuration carrying `[[reporters]]` or `[[courts]]` of its own has
    /// different tables and so gets its own compilation, through [`Patterns::new`].
    #[must_use]
    pub fn builtin(system: System) -> Arc<Patterns> {
        use std::sync::OnceLock;
        static US: OnceLock<Arc<Patterns>> = OnceLock::new();
        static CA: OnceLock<Arc<Patterns>> = OnceLock::new();
        let cell = match system {
            System::Us => &US,
            System::Ca => &CA,
        };
        cell.get_or_init(|| Arc::new(Patterns::new(&Tables::builtin(system))))
            .clone()
    }

    /// Compile every pattern for `tables`.
    ///
    /// Tens of milliseconds, most of it the reporter alternation, so this is for tables a
    /// configuration has extended with `[[reporters]]` or `[[courts]]`. The built-in
    /// tables' patterns come from [`Patterns::builtin`], which compiles them once.
    pub fn new(tables: &Tables) -> Patterns {
        let rep = tables.reporter_alternation();
        let court = tables.court_alternation();
        let system = tables.system();

        let case_core = data::compile(&format!(
            r"(?P<vol>[0-9]{{1,4}})\s+(?P<rep>(?:{rep}){SERIES_PAREN}){REPORTER_DOT}{REPORTER_PAGE_SEPARATOR}(?:\((?P<nominative>[0-9]{{1,3}}\s+[A-Za-z.'&\s]{{1,16}})\)\s+)?(?P<page>[0-9]{{1,5}}\b|{PENDING})"
        ));
        // A short form whose reporter is not in the table. Without this the whole
        // citation vanishes from the parse and NO rule runs over the line — not the
        // typeface rules, not the antecedent rules. The mandatory `at` is the guard.
        let case_short_unknown = data::compile(&format!(
            r"(?P<vol>[0-9]{{1,4}})\s+(?P<rep>(?:(?:[A-Z][A-Za-z'\x{{2019}}&.]{{0,14}}\.?|&)\s+){{0,3}}[A-Z][A-Za-z'\x{{2019}}&.]{{0,16}}\.?\s*(?:[0-9](?:d|th|nd|rd)\s*)?){REPORTER_DOT}{AT}{PAGE_ABBREVIATION}(?P<pin>{pin}|{PENDING})",
            pin = pin()
        ));
        // `case_core` claims a reporter only if its pattern actually matches the spelling
        // in front of it. Asking the table instead would answer for `US` — which folds
        // onto `U.S.` in the lookup — that `case_core` had it, when the alternation
        // requires the periods and never matched a thing.
        let reporter_exact = data::compile(&format!(r"^(?:{rep})$"));
        let case_short = data::compile(&format!(
            r"(?P<vol>[0-9]{{1,4}})\s+(?P<rep>{rep}){REPORTER_DOT}{AT}{PAGE_ABBREVIATION}(?P<pin>{pin}|{PENDING})",
            pin = pin()
        ));
        // An abbreviation-shaped token between a volume and a page. This is the pattern
        // that reaches every reporter outside the curated alternation, so it has to admit
        // the three ways a reporter abbreviation ends:
        //
        //   a period            `A.L.R.`, `Am. St. Rep.`, `T.C.M. (CCH)`
        //   a series ordinal    `AD2d`, `NY3d`, `Cal.Rptr.2d`, `F. Supp. 2d`
        //   neither             `Mich`, `Ohio St`, `Iowa`
        //
        // The ordinal is its own optional element rather than part of the last word, so
        // that both `Cal.App.5th` and `Cal. App. 5th` are reached.
        //
        // The third is the loose one, and it is the reason `Tables::reporter` is consulted
        // before any of these becomes a citation: a bare capitalised word between two
        // numbers is only a reporter if the table says it is. `plausible_unknown_reporter`
        // holds the line for the ones the table does not know.
        let case_unknown = data::compile(
            r"(?P<vol>[0-9]{1,4})\s+(?P<rep>(?:(?:[A-Z][A-Za-z'\x{2019}&.]{0,14}\.?|&)\s+){0,3}[A-Z][A-Za-z'\x{2019}&.()]{0,20}\.?\s*(?:[0-9](?:d|th|st|nd|rd)\s*)?(?:\([A-Z][A-Za-z-]{1,6}\)\s*)?)(?P<page>[0-9]{1,5}\b|_{2,})",
        );
        // The pinpoint after `Id. at` and `supra, at` takes in a page joined by `&` or
        // `and`, so that 12.4's `5, 14 & 26` reaches `nonconsecutive-pages-conjunction`
        // after a short form as it does after a reporter. Only before a number: `Id. at 5
        // & n.12` is a page and a note on it, and `Id. at 5 and the court` is prose.
        let id = data::compile(&format!(
            r"(?P<kw>\b(?:[Ii]bid|[Ii]d|IBID|ID)\b\.{{0,2}})(?:\s*,?\s*at\s+{PAGE_ABBREVIATION}(?P<pin>(?:\x{{b6}}{{1,2}}\s*)?\*?[0-9](?:[0-9,\-\x{{2013}}\x{{2014}}\s*]|(?:&|and)\s*[0-9])*))?"
        ));
        let supra = data::compile(&format!(
            r"\b(?P<kw>supra|infra|Supra|Infra)\b(?:\s+notes?\s+(?P<note>[0-9]+(?:\s*[-\x{{2013}}]\s*[0-9]+)?))?(?:\s*,?\s*at\s+{PAGE_ABBREVIATION}(?P<pin>\*?[0-9](?:[0-9,\-\x{{2013}}\x{{2014}}\s*]|(?:&|and)\s*[0-9])*))?"
        ));
        let statute = data::compile(&format!(
            r"(?P<title>[0-9]{{1,3}})\s*(?P<code>U\.?\s?S\.?\s?C\.?(?:\s?A\.?|\s?S\.?)?|C\.?\s?F\.?\s?R\.?)\s*(?P<sym>\u{{a7}}{{1,3}}|[Ss]ections?|[Ss]ecs?\.)?\s*(?P<num>[0-9](?:[0-9A-Za-z()\-\x{{2013}}\x{{2014}}]|\.[0-9A-Za-z(])*(?:\s*,\s*(?:[0-9](?:[0-9A-Za-z()\-]|\.[0-9A-Za-z(])*|{SUBDIVISION_ITEM}))*)",
        ));
        let section_symbol = data::compile(r"(?P<sym>\u{a7}{1,3})(?P<gap>\s*)(?P<num>[0-9A-Za-z])");
        let url = data::compile(r#"(?:https?://|www\.)[^\s<>"'\)\]]+"#);

        let trailing_year = data::compile(r"(?P<year>[0-9]{3,4})\s*$");
        // The month as Appendix 3(A) abbreviates it, and as writers get it wrong: spelled
        // out (`March 30, 2004`), without its period (`Mar 30`), or with an ordinal day
        // (`Nov. 10th`, which 11.3(c) forbids). All of them are a date, and taking any of
        // them for part of the court's name made the court unknown and the year missing;
        // `date-form` says what is wrong with them instead. `Mar.` is March only with a day
        // after it: the Supreme Court of the Northern Mariana Islands is `(N. Mar. 1992)`.
        let trailing_date = data::compile(
            r"\b(?:(?:January|February|March|April|August|September|October|November|December|Jan\.?|Feb\.?|Apr\.?|May|June|July|Aug\.?|Sept\.?|Sep\.?|Oct\.?|Nov\.?|Dec\.?)\s*(?:[0-9]{1,2}(?:st|nd|rd|th)?)?|Mar\.?\s*[0-9]{1,2}(?:st|nd|rd|th)?),?\s*$",
        );
        // No branch for `..`: the regex crate has no lookbehind, so a pattern for two
        // periods also matches the last two of `...`, and an unspaced ellipsis in a
        // parenthetical was reported as a doubled period in the citation (an error, under
        // 19.1) rather than as the ellipsis it is (7.8).
        let doubled_punct = data::compile(r"(?:,\s*,|,\.|\.,\s*,)");
        // ALWD 19.2(c) drops `et al.` and `et ux.` from a party's name, and with them any
        // phrase that stands for further parties or for parties left unnamed; the pattern
        // also takes `et vir`, the husband's counterpart of `et ux.`
        let et_al = data::compile(r"\bet\s+(?:al|ux|vir)\.?");
        // Appendix 3(E), as an alternation over the words themselves. Longest first so
        // that "American Bar Association" wins over "American".
        //
        // The tables spell their contractions with the straight apostrophe, and the guide
        // and every word processor print the curly one, so each apostrophe in either
        // alternation takes both: `Dep’t.` is the same mistake as `Dep't.`. The rule folds
        // what it matched before looking it up.
        let unabbreviated_case_word = data::compile(&format!(
            r"\b(?P<word>{})\b",
            alternation(either_apostrophe(tables.case_words().abbrev.keys()).iter())
        ));
        // The same appendix read backwards: the abbreviation a writer reaches for that
        // is not the one the appendix gives. Matched literally, so that "Bros" is caught
        // without "Bros." — which is correct — being caught with it.
        let nonstandard_case_word = data::compile(&format!(
            r"(?:^|[^A-Za-z'\x{{2019}}])(?P<word>{})(?:$|[^A-Za-z'\x{{2019}}.])",
            alternation(either_apostrophe(tables.case_words().wrong.keys()).iter())
        ));
        // The separator is delimited by whitespace, not by word boundaries: `\b` after
        // `vs.` falls between two non-word characters and never matches.
        let versus =
            data::compile(r"\s(?P<v>[Vv][Ss]\.{1,2}|[Vv][Ss]|[Vv]\.{1,2}|[Vv]|[Vv]ersus|VERSUS)\s");

        let parallel_follows = data::compile(&format!(r"^\s*,\s*[0-9]{{1,4}}\s+(?:{rep})\s"));
        // `\s` alone missed the short form of a parallel citation: in
        // `509 U. S., at 642, 113 S. Ct., at 2824` the second reporter is followed by a
        // comma, not a space, so the pincite `642, 113` was never cut back and the
        // parallel authority was never scanned.
        let reporter_follows = data::compile(&format!(r"^\s*(?:{rep})(?:\s|,)"));
        // `66 Ohio St.2d 192 , 20 O.O.3d 200` — the middle of a parallel chain, where only
        // the first member carries the case name and only the last carries the date. And
        // `People v. Galvan (2020) 52 Cal.App.5th 1134`, the California and New York habit
        // of putting the date in front of the citation rather than after it. Both leave a
        // citation with no context of its own, and both are unmistakably citations. So is
        // the older habit of putting the parallel citation in parentheses,
        // `114 Pa. 335 (6 Atl. 152)`.
        // The number before the separator has to be the PAGE of a citation, which means an
        // abbreviation in front of it — `Ohio St.2d 279 ,`. Any number would do it
        // otherwise, and `There were 15, 3 Ill. 4 of them counted` is the sentence the
        // requirement exists to keep out.
        let leading_year_paren = data::compile(r"\((?P<y>(?:1[6-9]|20)[0-9]{2})\)[,;]?\s*$");
        let citation_precedes = data::compile(
            r"(?:[A-Za-z][A-Za-z.'\x{2019}]*(?:\.|[0-9](?:d|th|st|nd|rd))\s+[0-9]{1,5}\s*[,;(]|\((?:1[6-9]|20)[0-9]{2}\)[,;]?)\s*$",
        );
        // `2005 WL 123456`, `2024 LX 123456`, `2009 Mich. App. LEXIS 1229` — the Lexis
        // identifier carries the court, as 19.14(b) explains, and New York's style drops
        // its periods: `2019 US Dist LEXIS 219665` — and the public domain
        // citation of Rule 19.11, which has the same shape: year, identifier, opinion
        // number. The identifier there is the
        // state's two-letter postal code, optionally followed by a court abbreviation,
        // and the number may carry a trailing U for an unpublished opinion.
        //
        // The postal code is matched as any two capitals and checked against the real
        // list in Rust: a fifty-one-way alternation inside this pattern cost two seconds
        // on 225KB of adversarial text.
        // The public domain branch carries three shapes Rule 19.11 treats alike:
        //
        //   `2019 OK 39`                    the postal code alone
        //   `2012 UT App 180`               with the level of court, period or not
        //   `2022 IL App (1st) 201107-U`    Illinois names the appellate district too
        //
        // and a fourth the rule does not print but half a dozen states use, in which the
        // separator is a hyphen and the identifier is a name rather than a postal code:
        // `2020-Ohio-6898`, `1999-NMCA-035`. It is matched separately because the postal
        // check that keeps `2015 IT 30` out of the parse has nothing to say about `Ohio`.
        //
        // `U` on the end marks an unpublished opinion, and a trailing `-B` a modified one.
        // A bare letter suffix — `2009 Ark. 189A`, `108 MT 23N` — is not matched: those
        // reporters are named rather than postal-coded, and widening the number to admit
        // any letter cost more in the alternation than the handful of citations was worth.
        let unreported = data::compile(
            r"(?P<year>(?:19|20)[0-9]{2})\s+(?:(?P<db>WL|LX|BL|Westlaw|(?:[A-Z][A-Za-z.'\x{2019}]{0,7}(?:\.\s*|\s+)){0,4}LEXIS)\s+(?P<num>[0-9]{1,9})|(?P<pd>[A-Z]{2}(?:\s+(?:App\.?|APP|CIV\s+APP|CR|Ct\.\s?App\.|Civ\.\s?App\.|Crim\.\s?App\.|Super\.?|Tax)(?:\s*\((?:1st|2d|3d|4th|5th)\))?)?)\s+(?P<pdnum>[0-9]{1,6}U?(?:-[A-Z])?))\b",
        );
        // The hyphenated neutral citation kept apart from the shape above. The hyphens are
        // tight: `2020-Ohio-6898` is always written closed, and admitting spaces around
        // them turned a table of "2018 - Ohio - 4310" rows into three citations.
        //
        // `2020-Ohio-6898` and `1999-NMCA-035` are the same kind of citation as
        // `2019 OK 39` — Rule 19.11's public domain identifier — but folding them into one
        // pattern costs far more than it looks: the alternation above is scanned over every
        // byte of the document, and widening it took extraction from 34.7 MB/s to 21.1 on
        // the ten-percent CourtListener corpus. Kept separate, the literal `-Ohio-` gives
        // the prefilter something to find and the scan costs nothing measurable.
        // The Tax Court numbers its memorandum opinions by year and sequence rather than by
        // volume and page, and writes the reporter first: `T.C. Memo. 2019-1234`. The same
        // two numbers as a public domain citation, in the other order, so the group names
        // are the ones `build_unreported` already reads.
        let tax_court_memo = data::compile(
            r"(?P<pdname>T\.?\s?C\.?\s+Memo\.?)\s+(?P<year>(?:19|20)[0-9]{2})-(?P<pdnamenum>[0-9]{1,4})\b",
        );
        let neutral_hyphenated = data::compile(
            r"(?P<year>(?:19|20)[0-9]{2})-(?P<pdname>Ohio|NMCA|NMSC|NMCERT)-(?P<pdnamenum>[0-9]{1,6}[A-Z]?)\b",
        );
        // Appendix 1 prints a handful of public domain identifiers that are neither a
        // postal code nor hyphenated, and four of them are spelled like a reporter:
        //
        //   `2009 S.D. 78`     South Dakota, "Year S.D. opinion number"
        //   `2011 Ark. 474`    Arkansas, "Year Ark. opinion number, at page number"
        //   `2022 Guam 17`     Guam, "Year Guam opinion number ¶ paragraph number"
        //   `2020 V.I. 15`     the Virgin Islands, "Year V.I. page number"
        //
        // and `2016 COA 35` (Colorado's Court of Appeals, one letter too long for the
        // postal pattern), `1999 MP 10` (the Northern Mariana Islands) and `2017 TSPR
        // 186` (Puerto Rico) besides. Read as reporters, the first four made the year the
        // volume — South Dakota Reports never reached a hundred volumes — and every
        // citation was reported as undated. The year is what tells them apart, so the
        // scanner prefers this reading wherever the two overlap.
        let neutral_named = data::compile(
            r"(?P<year>(?:19|20)[0-9]{2})\s+(?P<pdname>S\.\s?D\.|Ark\.(?:\s?App\.)?|Guam|V\.\s?I\.|COA|MP|TSPR|PRSC)\s+(?P<pdnamenum>[0-9]{1,6})\b",
        );
        // Author, Title 25 (year) / Author, Title § 4.2 (3d ed. 2011). The title must
        // not contain a citation-shaped `volume reporter page`, which the scanner has
        // already claimed; overlap resolution prefers the more specific kind.
        let book = data::compile(
            r"(?P<lead>[A-Z][^,;()\n]{1,80},\s+[A-Z][^,;()\n]{2,120}?)\s+(?P<pin>(?:\u{a7}\s*)?[0-9][0-9.\-]*)\s*\((?P<paren>[^()]*?(?P<year>(?:1[6-9]|20)[0-9]{2}))\)",
        );
        // A court abbreviation, then perhaps a date. The court may carry a numbered
        // subdivision, which 19.6(c)(4) writes with the word order and numbering the court
        // itself uses — `Wash. Ct. App. Div. 2`, `La. App. 1 Cir.` — and Missouri's local
        // form writes `Mo. banc`; the date's month may be spelled out or its day written
        // as an ordinal, which are faults of form and not a missing year. The number is
        // a whole word: the tokens may abut, and without the boundary `225` was `22` and
        // `5`, so a parallel in parentheses, `(225 S.E.2d 241)`, was a court and a year.
        let court_date_shape = data::compile(
            r"^(?:(?:[A-Z][A-Za-z'\x{2019}.&\-]*\.?|[0-9]{1,2}(?:st|d|th|nd|rd)?\b\.?|D\.|banc|en)\s*)*(?:(?:January|February|March|April|August|September|October|November|December|Jan|Feb|Mar|Apr|May|June|July|Aug|Sept|Sep|Oct|Nov|Dec)\.?\s+[0-9]{1,2}(?:st|nd|rd|th)?,?\s*)?$",
        );

        // McGill 3.5. The identifier is an alternation over the court table rather than
        // any run of capitals, so `2015 ONCA 123` is a citation and `2015 ABC 123` is not.
        // Two patterns, because a mistyped identifier must still be reportable. The first
        // is an alternation over the court table and can never match prose. The second
        // matches any run of capitals and is only accepted where a style of cause was
        // found immediately before it, which is what keeps `In 2015 THE COURT held 5` out.
        let neutral = (system == System::Ca).then(|| {
            data::compile(&format!(
                r"(?P<year>(?:1[89]|20)[0-9]{{2}})\s+(?P<court>{court})\s+(?P<num>[0-9]{{1,6}})\b"
            ))
        });
        let neutral_loose = (system == System::Ca).then(|| {
            data::compile(
                r"(?P<year>(?:1[89]|20)[0-9]{2})\s+(?P<court>[A-Z][A-Z0-9]{1,7})\s+(?P<num>[0-9]{1,6})\b",
            )
        });
        // McGill 3.4 and 3.7.1. Either bracket form is scanned; which one belongs to the reporter
        // is the rule's business.
        let leading_year = (system == System::Ca).then(|| {
            data::compile(r"(?:\[(?P<square>[0-9]{4})\]|\((?P<round>[0-9]{4})\))\s*,?\s*$")
        });

        // ALWD 21.6(b)-(d) and McGill 2.1. Two shapes, because the systems write an
        // enacted law completely differently, and both are scanned whichever tables are
        // loaded: a document may quote the other system's law even where it does not
        // cite in it.
        //
        // A public law and the Statutes at Large page it is printed at are one law cited
        // twice over, `Pub. L. No. 108-275, 118 Stat. 831`, with perhaps a section between
        // them, `Pub. L. No. 107-296, §§ 471-472, 116 Stat. 2135`; they are scanned as one
        // citation. And a state's session laws, ALWD 14.2(b) and Appendix 1: the year (or
        // volume), the state, the series and the page, `1878 Miss. Laws 175`.
        let enacted_law = data::compile(&format!(
            concat!(
                r"(?:\b(?P<publaw>(?:Pub|Priv)\.\s*L\.(?:\s*No\.)?)\s*(?P<lawno>[0-9]{{1,3}}-[0-9]{{1,4}})",
                // Whatever addresses the part of the law cited — `§ 33(1)(A)`, `div. E,
                // tit. V`, `sec. 2(4), § 7(a)` — stands between the number and the page.
                r"(?:,\s*(?:{part}(?:,?\s*{part}){{0,5}},\s*)?(?P<pvol>[0-9]{{1,3}})\s+Stat\.\s+(?:at\s+)?(?P<ppage>[0-9]{{1,5}}))?",
                r"|\b(?P<vol>[0-9]{{1,3}})\s+(?P<stat>Stat\.)\s+(?:at\s+)?(?P<page>[0-9]{{1,5}})",
                r"|\b(?P<svol>(?:1[6-9]|20)[0-9]{{2}}|[0-9]{{1,3}})\s+(?P<series>{st}\s+{ser})",
                r"\s+(?P<spage>[0-9]{{1,5}})\b",
                r"|\b(?:RS|S|RR)(?:C|A|BC|M|NB|NL|NS|NWT|NU|O|PEI|Q|S|Y)\s+[0-9]{{4}}(?:-[0-9]{{2}})?",
                r"(?:\s*\([^()]{{1,24}}\))?,\s*(?:c|Reg)\s+[A-Za-z0-9][A-Za-z0-9.\-]*",
                // An English statute, by regnal year and chapter: `2 Edw. 3, c. 3`,
                // `14 Car. 2, c. 3`, `13 Edw. 1 c. 6`.
                r"|\b(?P<rvol>[0-9]{{1,2}}(?:\s*&\s*[0-9]{{1,2}})?)\s+(?P<regnal>(?:Hen|Edw|Eliz|Car|Jac|Will|Geo|Vict|Ric|Anne|Ph\.\s*&\s*M|W\.\s*&\s*M)\.?\s+[0-9IVX]{{1,4}})",
                r",?\s+(?P<chap>c(?:h)?\.\s*[0-9]{{1,4}})\b",
                r"|\bCCSM\s+c\s+[A-Za-z0-9][A-Za-z0-9.\-]*",
                r"|\bSOR/[0-9]{{2,4}}-[0-9]{{1,4}})",
            ),
            st = STATE_ABBREVIATION,
            ser = SESSION_SERIES,
            part = law_part(),
        ));

        // ALWD App. 1 and Ch. 30. One pattern for every non-federal code, because they
        // differ only in which of its optional parts they use:
        //
        //   `Mass. Gen. Laws Ann. ch. 272, § 53`   name, divider, section
        //   `Conn. Gen. Stat. § 52-577`            name, section
        //   `42 Pa. Cons. Stat. § 8542`            title, name, section
        //   `765 Ill. Comp. Stat. 1005/1`          title, name, number — no symbol at all
        //   `Model Penal Code § 250.2(1)(a)`       name, section
        //   `Model Rules of Pro. Conduct r. 1.7`   name, rule
        //
        // The name is the alternation, so nothing outside the table can match it, and
        // that is the whole of what keeps this pattern off ordinary prose: every branch
        // is a literal the regex crate can prefilter on.
        //
        // The section symbol is optional so that `section-symbol-missing` has something
        // to report, but only where a divider or a title number made the citation
        // unmistakable — a bare code name followed by a number is `Ill. Comp. Stat.`'s
        // form and nobody else's, and admitting it generally would read
        // "the Model Penal Code has 4 parts" as a citation.
        // ALWD App. 1 and Ch. 30. Three branches, and what they have in common is that
        // every one of them ends in a NUMBER.
        //
        // That is the load-bearing part. The section symbol has to be optional — Illinois,
        // Louisiana and seven other jurisdictions print forms without one, and
        // `section-symbol-missing` cannot fire on a citation that never parsed — but when
        // the symbol AND the number were both made optional the pattern matched a bare
        // code name anywhere in a document. Every mention of any of the hundred-odd names
        // became a hit that the resolver had to order and the builder had to reject, and
        // citation-dense text went from 3.7 MiB/s to 1.5 against a floor of 2.
        let code = (!tables.code_alternation().is_empty()).then(|| {
            data::compile(&format!(
                concat!(
                    // An optional title or chapter number in front of the name. Whether it
                    // belongs to the citation is the table's business, not the pattern's:
                    // `build_code` keeps it only for a code whose `leading_number` says so.
                    r"(?:(?P<title>[0-9]{{1,4}})\s+)?",
                    r"(?P<code>{code_alt})",
                    r"(?:",
                    //  1. a divider. `ch. 272,` / `tit. 12,` / `art. 3` — the comma is
                    //     captured rather than required, because its absence is what
                    //     `code-divider-comma` reports. The section after it is optional:
                    //     eight templates stop at the article.
                    r"\s*(?P<div>ch\.|tit\.|art\.|pt\.)\s*(?P<divnum>[0-9][0-9A-Za-z.\-]*)",
                    r"(?P<divcomma>\s*,)?",
                    //     A symbol or a prefix only with a number after it: one a
                    //     paragraph ends on, `art. 42.12 \x{{a7}}`, marks nothing.
                    r"(?:\s*(?:(?P<sym>\x{{a7}}{{1,3}})|(?P<pinkw>r\.|EC|DR)\s)?\s*(?P<num>{num}))?",
                    r"|",
                    //  2. no divider, so the symbol or the prefix carries it.
                    r"\s*(?:(?P<sym2>\x{{a7}}{{1,3}})|(?P<pinkw2>r\.|EC|DR)\s)\s*(?P<num2>{num})",
                    r"|",
                    //  3. neither, which only a code numbered from the front can be —
                    //     `42 Pa. Cons. Stat. 8542`. `build_code` requires `leading_number`
                    //     of the entry, so a bare `<name> <number>` elsewhere is dropped
                    //     after the match rather than being matched at all.
                    r"\s+(?P<num3>{num})",
                    r")",
                ),
                code_alt = tables.code_alternation(),
                num = format!(
                    r"[0-9](?:[0-9A-Za-z()\-\x{{2013}}\x{{2014}}/]|\.[0-9A-Za-z(]|:[0-9A-Za-z])*(?:\s*,\s*(?:[0-9](?:[0-9A-Za-z()\-/]|\.[0-9A-Za-z(]|:[0-9A-Za-z])*|{SUBDIVISION_ITEM}))*"
                ),
            ))
        });
        let code_act = (!tables.code_act_alternation().is_empty()).then(|| {
            data::compile(&format!(
                r"(?P<title>[0-9]{{1,4}})\s+(?P<code>{alt})\s*(?P<num>[0-9]{{1,4}}/[0-9][0-9A-Za-z()\-\x{{2013}}./]*)",
                alt = tables.code_act_alternation(),
            ))
        });
        // The head of a publication parenthetical: `(West 2026)`, `(West, 2026)`,
        // `(A.L.I. 1962)`, `(LexisNexis 2024)`, `(West, Westlaw through 2025)`. A model
        // code's promulgator is read in ALWD's initials and in the Bluebook's and the
        // Indigo Book's spelled-out form — `(Am. L. Inst. 1962)`, `(Am. Bar Ass'n 2020)`
        // — because the rule that asks for it applies under all three. What is
        // captured is the name, the separator after it, and nothing else — 21.2(f)'s
        // year form and its database form differ in the separator alone.
        // The head of a publication parenthetical: `(West 2026)`, `(West, 2026)`,
        // `(A.L.I. 1962)`, `(LexisNexis 2024)`, `(West, Westlaw through 2025)`. What is
        // captured is the name, the separator after it, and nothing else — 21.2(f)'s
        // year form and its database form differ in the separator alone.
        //
        // Built from the code table's own `publishers`, `promulgator` and
        // `promulgator_spelled` columns. It was a hardcoded alternation here, with no tie
        // to the table: a code added with a publisher the list did not carry made
        // `model-code-parenthetical` raise a false error on a citation that carries its
        // parenthetical, and `code-publisher-comma` go blind on the form it exists to
        // report. `Model Penal Code \u{a7} 210.2 (Am. L. Inst. 1985)` — the Bluebook's
        // spelling of the same body — was exactly that, until the spelling was added in
        // both places by hand.
        let publisher = data::compile(&format!(
            r"^\(\s*(?P<name>{names})(?P<sep>\s*,\s*|\s+)?",
            names = tables.publisher_alternation(),
        ));

        Patterns {
            case_core,
            case_short,
            reporter_exact,
            case_short_unknown,
            case_unknown,
            id,
            supra,
            statute,
            code,
            code_act,
            publisher,
            section_symbol,
            url,

            trailing_year,
            trailing_date,
            doubled_punct,
            et_al,
            unabbreviated_case_word,
            nonstandard_case_word,
            versus,
            parallel_follows,
            reporter_follows,
            citation_precedes,
            leading_year_paren,
            unreported,
            neutral_hyphenated,
            neutral_named,
            tax_court_memo,
            book,
            court_date_shape,
            enacted_law,
            neutral,
            neutral_loose,
            leading_year,
            system,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pats() -> Patterns {
        Patterns::new(&Tables::builtin(System::Us))
    }

    #[test]
    fn case_core_finds_the_common_shapes() {
        let p = pats();
        for (text, vol, rep, page) in [
            ("Roe v. Wade, 410 U.S. 113 (1973)", "410", "U.S.", "113"),
            (
                "Doe v. Roe, 400 F.3d 100 (7th Cir. 2005)",
                "400",
                "F.3d",
                "100",
            ),
            (
                "X v. Y, 100 F. Supp. 2d 1 (D. Mass. 2000)",
                "100",
                "F. Supp. 2d",
                "1",
            ),
            ("X v. Y, 86 S.Ct. 1602 (1966)", "86", "S.Ct.", "1602"),
            ("X v. Y, 5 Cal. 4th 12 (1993)", "5", "Cal. 4th", "12"),
            ("X v. Y, 12 So. 3d 9 (Fla. 2009)", "12", "So. 3d", "9"),
            ("X, 999 N.Y.S.2d 4 (App. Div. 2014)", "999", "N.Y.S.2d", "4"),
        ] {
            let c = p
                .case_core
                .captures(text)
                .unwrap_or_else(|| panic!("no match in {text:?}"));
            assert_eq!(&c["vol"], vol, "vol in {text:?}");
            assert_eq!(&c["rep"], rep, "rep in {text:?}");
            assert_eq!(&c["page"], page, "page in {text:?}");
        }
    }

    #[test]
    fn case_core_reads_a_nominative_parenthetical() {
        let p = pats();
        let c = p
            .case_core
            .captures("Marbury v. Madison, 5 U.S. (1 Cranch) 137, 177 (1803)")
            .unwrap();
        assert_eq!(&c["vol"], "5");
        assert_eq!(&c["rep"], "U.S.");
        assert_eq!(&c["page"], "137");
        assert_eq!(&c["nominative"], "1 Cranch");
    }

    #[test]
    fn case_core_prefers_the_longest_reporter() {
        let p = pats();
        let c = p.case_core.captures("100 F. Supp. 3d 1").unwrap();
        assert_eq!(&c["rep"], "F. Supp. 3d");
        let c = p.case_core.captures("100 F.2d 1").unwrap();
        assert_eq!(&c["rep"], "F.2d");
    }

    #[test]
    fn case_core_rejects_prose() {
        let p = pats();
        for text in [
            "the 3 defendants filed 4 motions",
            "Section 1983 provides 2 remedies",
            "In 2005 the court held",
        ] {
            assert!(
                p.case_core.captures(text).is_none(),
                "false match in {text:?}"
            );
        }
    }

    #[test]
    fn short_form_matches_at() {
        let p = pats();
        let c = p.case_short.captures("Roe, 410 U.S. at 164").unwrap();
        assert_eq!(&c["vol"], "410");
        assert_eq!(&c["pin"], "164");
        let c = p.case_short.captures("Roe, 410 U.S. at 164-170").unwrap();
        assert_eq!(&c["pin"], "164-170");
    }

    #[test]
    fn unknown_reporter_pattern() {
        let p = pats();
        let c = p.case_unknown.captures("12 Op. Att'y Gen. 34").unwrap();
        assert_eq!(&c["vol"], "12");
        assert_eq!(c["rep"].trim(), "Op. Att'y Gen.");
    }

    #[test]
    fn unknown_reporter_with_internal_periods() {
        let p = pats();
        let c = p.case_unknown.captures("410 U.S.R. 113").unwrap();
        assert_eq!(c["rep"].trim(), "U.S.R.");
    }

    #[test]
    fn id_variants() {
        let p = pats();
        for s in ["Id.", "id.", "Ibid.", "Id", "Id. at 164"] {
            assert!(p.id.is_match(s), "{s:?} should match");
        }
        let c = p.id.captures("Id. at 164").unwrap();
        assert_eq!(&c["kw"], "Id.");
        assert_eq!(&c["pin"], "164");
    }

    #[test]
    fn statute_variants() {
        let p = pats();
        for (s, title, code, num) in [
            ("42 U.S.C. § 1983", "42", "U.S.C.", "1983"),
            ("42 USC 1983", "42", "USC", "1983"),
            ("42 U.S.C.A. § 1983", "42", "U.S.C.A.", "1983"),
            ("17 C.F.R. § 240.10b-5", "17", "C.F.R.", "240.10b-5"),
            (
                "42 U.S.C. \u{a7}\u{a7} 1981-1983",
                "42",
                "U.S.C.",
                "1981-1983",
            ),
        ] {
            let c = p
                .statute
                .captures(s)
                .unwrap_or_else(|| panic!("no match {s:?}"));
            assert_eq!(&c["title"], title, "{s}");
            assert_eq!(&c["code"], code, "{s}");
            assert_eq!(&c["num"], num, "{s}");
        }
    }

    #[test]
    fn statute_pattern_does_not_match_a_case_cite() {
        let p = pats();
        assert!(p.statute.captures("410 U.S. 113").is_none());
    }

    #[test]
    fn section_symbol_spacing() {
        let p = pats();
        let c = p.section_symbol.captures("\u{a7}1983").unwrap();
        assert_eq!(&c["gap"], "");
        let c = p.section_symbol.captures("\u{a7} 1983").unwrap();
        assert_eq!(&c["gap"], " ");
    }

    #[test]
    fn trailing_year_and_date() {
        let p = pats();
        assert_eq!(
            &p.trailing_year.captures("7th Cir. 2005").unwrap()["year"],
            "2005"
        );
        assert!(p.trailing_date.is_match("N.D. Cal. Mar. 3, "));
        assert!(!p.trailing_date.is_match("7th Cir. "));
    }

    #[test]
    fn unreported_and_book_patterns() {
        let p = pats();
        let c = p
            .unreported
            .captures("Doe v. Roe, No. 04-1234, 2005 WL 123456, at *3")
            .unwrap();
        assert_eq!(&c["year"], "2005");
        assert_eq!(&c["db"], "WL");
        assert_eq!(&c["num"], "123456");
        let c = p
            .book
            .captures("Richard A. Posner, Economic Analysis of Law 25 (8th ed. 2011).")
            .unwrap();
        assert_eq!(&c["year"], "2011");
        assert_eq!(&c["pin"], "25");
    }

    #[test]
    fn court_date_shape_rejects_explanatory_parentheticals() {
        let p = pats();
        for ok in [
            "7th Cir. ",
            "S.D.N.Y. ",
            "N.D. Cal. Mar. 3, ",
            "",
            "Fla. Dist. Ct. App. ",
            "Bankr. S.D.N.Y. ",
            "Ct. Int'l Trade ",
        ] {
            assert!(
                p.court_date_shape.is_match(ok),
                "{ok:?} should look like a court"
            );
        }
        for bad in [
            "citing 42 U.S.C. § ",
            "interpreting the Securities Exchange Act of ",
            "quoting Smith, 300 U.S. at ",
            "225 S.E.2d ",
        ] {
            assert!(
                !p.court_date_shape.is_match(bad),
                "{bad:?} should not look like a court"
            );
        }
    }

    #[test]
    fn versus_separator_forms() {
        let p = pats();
        for (name, written) in [
            ("Roe v. Wade", "v."),
            ("Roe vs. Wade", "vs."),
            ("Roe V. Wade", "V."),
            ("Roe v Wade", "v"),
            ("Roe vs Wade", "vs"),
            ("Roe versus Wade", "versus"),
        ] {
            let c = p
                .versus
                .captures(name)
                .unwrap_or_else(|| panic!("no match in {name:?}"));
            assert_eq!(&c["v"], written, "{name}");
        }
        assert!(p.versus.captures("Ex parte Young").is_none());
    }

    #[test]
    fn doubled_punctuation_is_not_an_ellipsis() {
        let p = pats();
        assert!(!p.doubled_punct.is_match("right...rooted"));
        assert!(p.doubled_punct.is_match("Wade,, 410"));
        assert!(!p.doubled_punct.is_match("Wade, 410"));
    }
}
