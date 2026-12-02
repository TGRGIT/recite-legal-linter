//! Parsed citation model.

use std::ops::Range;

use crate::data;

/// A value read from a citation, with the range of text it was read from.
///
/// The offsets are bytes into the text of the [`crate::source::Block`] the citation was
/// found in, so `start..end` is what a finding about the value points at and what a fix
/// to it replaces.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Spanned<T> {
    /// What was read: a number parsed from the text, or the text as written, at most
    /// trimmed of the whitespace around it.
    pub value: T,
    /// Byte offset of the value's first character.
    pub start: usize,
    /// Byte offset just past the value's last character.
    pub end: usize,
}

impl<T> Spanned<T> {
    /// Pairs `value` with the byte range `start..end` it was read from. Nothing checks the
    /// range against the value: the scanner takes both from the same match.
    pub fn new(value: T, start: usize, end: usize) -> Self {
        Spanned { value, start, end }
    }
}

/// Introductory signals, in the order ALWD requires them to appear (R45).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Signal {
    /// No signal: the authority directly supports the proposition. A word in the signal's
    /// place that only looks like one, `viz.` or `q.v.`, is read as this too, with
    /// [`SignalIssue::Unknown`].
    None,
    /// `e.g.,`: the authority is one of several that support the proposition. Combined
    /// with another signal it takes that signal's place, so `see, e.g.,` is read as
    /// [`Signal::See`].
    Eg,
    /// `accord`: the authority agrees with the one the text quotes or relies on.
    Accord,
    /// `see`: the authority supports the proposition indirectly, by inference or in dicta.
    See,
    /// `see also`: additional support, usually explained in a parenthetical.
    SeeAlso,
    /// `cf.`: the authority supports the proposition by analogy.
    Cf,
    /// `compare`: a comparison of authorities supports the proposition. The authority
    /// after its `with` is the second half of the signal, not a citation of its own.
    Compare,
    /// `contrast`: a contrast between authorities supports the proposition. Chart 3.1
    /// prints it beside `compare`, with a `with` of its own. It is ALWD's alone, and
    /// recite accepts it under every schema.
    Contrast,
    /// `contra`: the authority directly contradicts the proposition.
    Contra,
    /// `but see`: the authority contradicts the proposition indirectly. ALWD 3.6(b) drops
    /// the `but` after another signal of contradiction, so the American order rule reads a
    /// `see` there as this.
    ButSee,
    /// `but cf.`: the authority contradicts the proposition by analogy.
    ButCf,
    /// `see generally`: background material. It ranks last.
    SeeGenerally,
}

impl Signal {
    /// Ordering rank within a string citation; lower comes first.
    #[must_use]
    pub fn rank(self) -> u8 {
        self as u8
    }

    /// The signal as the American manuals spell it, in lower case: `see also`, `cf.`, and
    /// `e.g.,` with the comma Chart 3.1 makes part of it. Empty for [`Signal::None`].
    /// [`crate::parse::classify_signal`] builds its suggested spelling from this.
    #[must_use]
    pub fn canonical(self) -> &'static str {
        match self {
            Signal::None => "",
            Signal::Eg => "e.g.,",
            Signal::Accord => "accord",
            Signal::See => "see",
            Signal::SeeAlso => "see also",
            Signal::Cf => "cf.",
            Signal::Compare => "compare",
            Signal::Contrast => "contrast",
            Signal::Contra => "contra",
            Signal::ButSee => "but see",
            Signal::ButCf => "but cf.",
            Signal::SeeGenerally => "see generally",
        }
    }
}

/// What is wrong with a signal as written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SignalIssue {
    /// Recognisable but punctuated wrongly, e.g. `See e.g.` for `See, e.g.,`.
    Punctuation {
        /// The signal as it should be written, capitalised as the writer had it:
        /// `See, e.g.,`.
        suggestion: String,
    },
    /// Looks like a signal but is not one.
    Unknown,
}

/// The signal in front of a citation: which signal it is, how and where it was written,
/// and what is wrong with it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SignalUse {
    /// The signal it was read as. A combination with `e.g.` is the signal combined with,
    /// so `See, e.g.,` is [`Signal::See`]; a word that only looks like a signal is
    /// [`Signal::None`].
    pub signal: Signal,
    /// The signal exactly as written, less the whitespace around it: `See, e.g.,`.
    pub text: String,
    /// Byte offset in the block's text at which the signal starts.
    pub start: usize,
    /// Byte offset just past the signal's last character.
    pub end: usize,
    /// What is wrong with the signal as written; `None` where it is spelled and punctuated
    /// as the American manuals print it. Capitalisation is judged separately, from
    /// [`SignalUse::capitalised`] and the place the signal stands in.
    pub issue: Option<SignalIssue>,
    /// `true` when the signal is capitalised as written.
    pub capitalised: bool,
}

/// How the two numbers of a page span were joined.
///
/// ALWD 12.3 gives three: a hyphen, an en dash, and the word `to`. Sidebar 12.2 explains
/// that the em dash denotes neither — it belongs to prose, not to a span of numbers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpanJoiner {
    /// A hyphen, `164-70`: one of Rule 12.3's three.
    Hyphen,
    /// An en dash, `164–70`: one of Rule 12.3's three.
    EnDash,
    /// An em dash, `164—70`, which Sidebar 12.2 rules out. Recorded so that
    /// `page-span-em-dash` can report it rather than the span going unread.
    EmDash,
    /// The word `to`, `164 to 170`: one of Rule 12.3's three.
    To,
}

/// One component of a pincite.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PinPart {
    /// A single page: `164`.
    Page(u32),
    /// `164-170`, or `164-70` with digits elided.
    Span {
        /// The span's first page: `164` of `164-70`.
        from: u32,
        /// The concluding number as written, elided or not: the `70` of `164-70`.
        to_raw: String,
        /// The concluding page in full, its elided digits restored from `from`: 170 for
        /// `164-70`. Less than `from` where the span runs backwards.
        to: u32,
        /// The concluding number was written with fewer digits than the first: the
        /// contraction Rule 12.3 asks for in a span numbered 100 or higher, or one that
        /// went further than it allows.
        elided: bool,
        /// What joined the two numbers. Rule 12.3 offers three; Sidebar 12.2 rules out
        /// the em dash, so the parser records which was used rather than normalising.
        joiner: SpanJoiner,
    },
    /// `\u{b6} 6`, `\u{b6}\u{b6} 13-14` — a paragraph number in an opinion that numbers its
    /// paragraphs. Deliberately not a `Page`: comparing it against the first page of the
    /// opinion would report every one of them as preceding it.
    Paragraph(u32),
    /// `n.4`, `nn.4-6`, `& n.12`.
    Note(String),
    /// A page reached through `&` or `and` rather than a comma. Rule 12.4 forbids both.
    Conjunction {
        /// The page the conjunction introduces: `170` of `164 & 170`.
        page: u32,
        /// The conjunction as written, `&` or `and`, which the fix replaces with a comma.
        word: String,
    },
    /// Anything else that appeared where a pincite was expected.
    Other(String),
}

impl PinPart {
    /// The first page this part names, for comparing with the page an opinion begins on:
    /// the page itself, a span's first page, or the page after a conjunction. `None` for
    /// a paragraph, a note or anything unread, none of which is a page of the reporter.
    #[must_use]
    pub fn first_page(&self) -> Option<u32> {
        match self {
            PinPart::Page(p) | PinPart::Conjunction { page: p, .. } => Some(*p),
            PinPart::Span { from, .. } => Some(*from),
            _ => None,
        }
    }
}

/// A pinpoint: the page, span, paragraph or note of an authority that a citation points
/// to, as written and read into its parts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pincite {
    /// The pinpoint as written, without the comma, `at` or `p.` that introduces it:
    /// `164-70`, `98 n.5`, `¶ 12`, `*4`.
    pub raw: String,
    /// [`Pincite::raw`] read into its components, in the order written; see
    /// [`crate::parse::parse_pincite_parts`].
    pub parts: Vec<PinPart>,
    /// Byte offset in the block's text of the pinpoint's first character, past whatever
    /// introduces it.
    pub start: usize,
    /// Byte offset just past the pinpoint's last character.
    pub end: usize,
    /// The pincite was introduced by `at`.
    pub used_at: bool,
    /// The byte span of the `at` before a full citation's pinpoint — the `at` of
    /// `410 U.S. 113, at 164`, which ALWD 19.5(b) does not allow — so that a rule can offer
    /// to delete it. `None` where no `at` was written, and where the `at` belongs — in a
    /// short form, or before a database citation's star page — and no span is kept.
    pub at_range: Option<(usize, usize)>,
    /// A `p.` or `pp.` before the page number, which Rule 12.1(c) reserves for a
    /// document's cross-references to its own pages.
    pub page_abbrev: Option<(usize, usize)>,
}

/// A case citation: a full citation to a reporter or one of its short forms, and the
/// public domain, database and neutral citations read into the same shape, each with a
/// flag saying which fields mean something else.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CaseCite {
    /// The case name in front of the citation, as written — `Roe v. Wade` — or the bare
    /// party name of a short form (see [`CaseCite::name_is_short`]). `None` where nothing
    /// in front of the citation reads as one.
    pub name: Option<Spanned<String>>,
    /// The volume number. For a public domain, database or neutral citation, the year
    /// that stands in its place: `2019` of `2019 OK 39`.
    pub volume: Spanned<u32>,
    /// Reporter exactly as written.
    pub reporter: Spanned<String>,
    /// Page as written; `None` for a short form (`410 U.S. at 164`).
    pub page: Option<Spanned<u32>>,
    /// The pinpoint, where the citation gives one: the `164` of `410 U.S. 113, 164`. A
    /// short form to a reporter always has one; `None` elsewhere means the citation is to
    /// the decision as a whole.
    pub pincite: Option<Pincite>,
    /// Raw contents of the court-and-date parenthetical, if there is one.
    pub paren: Option<Spanned<String>>,
    /// The court the parenthetical names, as written and less any date: `9th Cir.` of
    /// `(9th Cir. 2005)`, or, under McGill, the contents of a parenthetical that names
    /// only a court: `Ont CA`. `None` where the parenthetical gives only a year, as after a
    /// reporter that names its court itself (`410 U.S. 113 (1973)`), or where there is none.
    pub court: Option<Spanned<String>>,
    /// The year of decision. Read from the court-and-date parenthetical where there is
    /// one, except in a neutral citation, whose year is its own; failing that, from
    /// wherever else the citation carries it: in front, as California and New York write
    /// it (`People v. Galvan (2020) 52 Cal.App.5th 1134`); in the volume's place
    /// (`2019 OK 39`, `1998 CanLII 5115`); or in McGill's leading year. `None` where the
    /// citation gives none.
    pub year: Option<Spanned<i32>>,
    /// Explanatory and other trailing parentheticals.
    pub extra_parens: Vec<Spanned<String>>,
    /// The citation is a short form (ALWD 19.16) rather than a full citation:
    /// `Roe, 410 U.S. at 164`, or a database or public domain identifier after a bare
    /// party name, `Oldham, 2011-NMSC-007, ¶ 10`.
    pub short_form: bool,
    /// The name attached to the citation is a short-form party name rather than a full
    /// case name (`Roe`, not `Roe v. Wade`).
    pub name_is_short: bool,
    /// The reporter was not found in the reporter table.
    pub reporter_unknown: bool,
    /// A public domain citation (ALWD 19.11): `2019 OK 39`. Its "reporter" is a state
    /// postal code, its "page" an opinion number, and its year sits in the citation
    /// itself rather than in a court/date parenthetical, so the reporter and pinpoint
    /// rules do not apply to it.
    pub public_domain: bool,
    /// A period follows the reporter abbreviation that the table's own form does not
    /// carry — `294 A.3d. at 243`. Scanned rather than rejected, so that the citation
    /// still parses and every other rule still runs over it.
    pub reporter_trailing_period: Option<(usize, usize)>,
    /// The nominative-reporter parenthetical Rule 19.4(b)(4) puts after `U.S.` for the
    /// first ninety volumes: `5 U.S. (1 Cranch) 137`.
    pub nominative: Option<Spanned<String>>,
    /// The decision is too recent to have been paginated, and is cited with a blank
    /// where the page will go: `570 U. S. ____ (2013)` (ALWD 19.4(c), Bluebook
    /// R10.8.1(b)). [`CaseCite::page`] is `None` — there is no first page to compare a
    /// pinpoint against — but this is a full citation, not a short form, and every rule
    /// that does not need a page runs over it.
    ///
    /// Volume and reporter cannot tell two of them apart, because every decision of the
    /// Term shares them, so the table of authorities keys such a citation on the party
    /// name instead.
    pub page_pending: bool,
    /// A decision cited to a commercial database (19.14(b)) rather than a reporter:
    /// `2005 WL 123456`. Its "page" is a document number and its pinpoints are star pages.
    pub database: bool,
    /// McGill 3.5: a neutral citation, `2001 SCC 1`. Its "reporter" is the court's own
    /// identifier and its "page" the decision number, so the reporter rules do not apply
    /// and the court is known without a parenthetical.
    pub neutral: bool,
    /// McGill 3.4 and 3.7.1: the year that opens the citation, where one was found, and how it was
    /// bracketed. `None` where the citation carries no leading year.
    ///
    /// This is deliberately separate from [`CaseCite::year`]. A citation may carry both a
    /// leading year and a court-and-date parenthetical, and `year` is filled from the
    /// parenthetical first; a rule about the *brackets* must look here, or it will read
    /// and rewrite the wrong one.
    pub leading_year: Option<LeadingYear>,
}

/// McGill 3.4 and 3.7: the year opening a Canadian citation, with its span.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LeadingYear {
    /// How the writer bracketed it.
    pub brackets: YearBrackets,
    /// The four digits, without their brackets. The parser only ever builds this from a
    /// pattern of the form `[dddd]` or `(dddd)`, so the byte before `start` is always the
    /// opening bracket and the byte at `end` always the closing one. Both are ASCII, so
    /// widening this span by one on each side cannot land inside a multi-byte character.
    pub year: Spanned<i32>,
}

impl LeadingYear {
    /// The span of the year together with its brackets.
    #[must_use]
    pub fn with_brackets(&self) -> Range<usize> {
        self.year.start.saturating_sub(1)..self.year.end + 1
    }
}

/// McGill 3.7.1: how the year opening a Canadian citation is bracketed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum YearBrackets {
    /// `[2001] 1 SCR 3` — the reporter is organised by year, and the year is part of the
    /// citation rather than a comment on it.
    Square,
    /// `(1990) 74 DLR (4th) 321` — the volumes run independently of the year.
    Round,
}

impl YearBrackets {
    /// The form's name, `square` or `round`: the spelling of a reporter's
    /// [`data::Reporter::year_brackets`], and the word a message uses for the brackets.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            YearBrackets::Square => "square",
            YearBrackets::Round => "round",
        }
    }

    /// The year as it would be written in this form.
    #[must_use]
    pub fn wrap(self, year: i32) -> String {
        match self {
            YearBrackets::Square => format!("[{year}]"),
            YearBrackets::Round => format!("({year})"),
        }
    }
}

impl CaseCite {
    /// Could a database resolve this citation?
    ///
    /// CourtListener needs a volume, a reporter and a page, and answers for American
    /// reported decisions. A short form has no first page. A public domain citation
    /// (`2019 OK 39`) and a Canadian neutral citation (`2001 SCC 1`) name a court rather
    /// than a reporter. A commercial database citation (`2005 WL 123456`) names a
    /// database, and its "page" is a document number: CourtListener's own reporter table
    /// carries `WL` and `U.S. Dist. LEXIS`, so it answers 404 rather than "unknown
    /// reporter", which would report every correctly cited unpublished decision as
    /// missing.
    #[must_use]
    pub fn resolvable(&self) -> bool {
        !self.short_form && !self.public_domain && !self.database && !self.neutral
    }

    /// Key for a short form: volume plus reporter, since the page is the pincite.
    #[must_use]
    pub fn volume_key(&self) -> (u32, String) {
        (
            self.volume.value,
            data::abbreviation_key(&self.reporter.value),
        )
    }
}

/// `Id.`, or `ibid`: the authority cited immediately before, cited again (ALWD 18.3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IdCite {
    /// `Id.`, `id.`, `Ibid.`, `Id` — exactly as written.
    pub raw: String,
    /// The pinpoint after `at`, `Id. at 164`; `None` for a bare `Id.`.
    pub pincite: Option<Pincite>,
}

/// A back-reference by `supra` (ALWD 18.4), or a forward one by `infra`:
/// `Prosser, supra note 12, at 45`. Either word may instead point within the document —
/// `supra Part III` — and the rules then leave it alone as a cross-reference.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SupraCite {
    /// The antecedent name preceding `supra`, if one was found.
    pub name: Option<Spanned<String>>,
    /// The word itself, `supra` or `infra`, capitalised or not, as written: its span is
    /// what the typeface rule checks for italics.
    pub keyword: Spanned<String>,
    /// The note number after `note` or `notes`, as written: `12`, or a range such as
    /// `3-5`. `None` where none is given.
    pub note: Option<String>,
    /// The pinpoint after `at`: the `45` of `supra note 12, at 45`.
    pub pincite: Option<Pincite>,
}

/// Which code a [`StatuteCite`] cites. It decides which rules apply — the title-number
/// checks for the federal codes, the publication parenthetical for a model code — and
/// where the table of authorities lists the citation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CodeKind {
    /// The United States Code, or one of its annotated editions, U.S.C.A. and U.S.C.S.:
    /// `42 U.S.C. § 1983`.
    Usc,
    /// The Code of Federal Regulations: `17 C.F.R. § 240.10b-5`.
    Cfr,
    /// A state, territorial or District of Columbia statutory compilation from ALWD
    /// Appendix 1: `Mass. Gen. Laws Ann. ch. 272, § 53 (West 2026)`.
    State,
    /// A model code, uniform law or sentencing guideline from ALWD Chapter 30:
    /// `Model Penal Code § 250.2(1)(a) (A.L.I. 1962)`.
    Model,
    /// A code read by the federal statute pattern that is neither of the federal codes.
    /// That pattern matches only those two, so the scanner produces none at present; the
    /// table of authorities would list one with the model codes.
    Other,
}

/// A chapter, title or article standing between a code's name and its section.
///
/// Massachusetts, Vermont and Louisiana address a section through one; most states do
/// not. ALWD Appendix 1 prints a comma after it in every template that then gives a
/// section, which is what `code-divider-comma` reports the absence of.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Divider {
    /// `ch.`, `tit.` or `art.` exactly as written.
    pub word: Spanned<String>,
    /// The number that follows it.
    pub number: Spanned<String>,
    /// The comma between that number and the section symbol, where there is one.
    pub comma: Option<(usize, usize)>,
}

/// A citation to a section of a code: the United States Code or the Code of Federal
/// Regulations, a state's compilation from ALWD Appendix 1, or a model code from
/// Chapter 30.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StatuteCite {
    /// Which code it is, and so which rules apply to it.
    pub kind: CodeKind,
    /// The title number in front of the code abbreviation — `42` in `42 U.S.C. § 1983`.
    ///
    /// `None` for a code that has none: every model code, and the state compilations
    /// that address a section directly (`Conn. Gen. Stat. § 52-577`) or through a
    /// chapter after the name rather than a number before it.
    pub title: Option<Spanned<u32>>,
    /// Code abbreviation as written, e.g. `U.S.C.`, `USC`, `C.F.R.`.
    pub code: Spanned<String>,
    /// The chapter, title or article addressing the section, where the code uses one.
    pub divider: Option<Divider>,
    /// The section symbol(s) as written; `None` when omitted.
    pub section_symbol: Option<Spanned<String>>,
    /// The prefix a source uses INSTEAD of a section symbol, where it uses one.
    ///
    /// ALWD 30.5(a) gives the Model Rules of Professional Conduct `r.` before the rule
    /// number and the Model Code of Professional Responsibility `EC` and `DR`. Those
    /// citations have no section symbol and want none, so the rules about the symbol have
    /// nothing to say about them.
    pub pinpoint_prefix: Option<Spanned<String>>,
    /// Cited by act and section, `5/11-61-2`, the Illinois form. It takes no section
    /// symbol, so none is missing.
    pub act_section: bool,
    /// The section number with its subdivisions, as written: `1983`, `250.2(1)(a)`, and a
    /// list of further subdivisions of the same section after a comma,
    /// `250.2(1)(a), (c)` — the shape ALWD 13.3(b) gives such a list, `§ 1332(a), (c), (d)`.
    pub number: Spanned<String>,
    /// Where the whole pinpoint ends: past a span or `et seq.` after the number and, for a
    /// state or model code, past the Appendix 3(C) subdivisions ALWD 30.3(a) puts there —
    /// `§ 2.05 cmt. 1`, `§ 3B1.4 cmt. n.2`. [`StatuteCite::number`]'s end where nothing
    /// follows it.
    pub pinpoint_end: usize,
    /// `true` when the number denotes more than one section (a span or a list). A list of
    /// subdivisions within one section is one section.
    pub multiple: bool,
    /// `et seq.` follows: the citation runs on from the section, and both `§` and `§§`
    /// are in use for that, so neither is reported.
    pub open_ended: bool,
    /// The year of the parenthetical read as a court and a date ([`StatuteCite::paren`]):
    /// `2018` of `(2018)`, `2026` of `(West 2026)`. `None` where there is none, including
    /// where a comma after the publisher makes the parenthetical an aside, `(West, 2026)`,
    /// which [`StatuteCite::publication`] still carries.
    pub year: Option<Spanned<i32>>,
    /// The contents of the parenthetical read as a court and a date, without its
    /// parentheses: `2018`, `West 2026`, `Supp. V 2018`. `None` where there is none.
    pub paren: Option<Spanned<String>>,
    /// The publisher named at the head of the publication parenthetical — `West`,
    /// `LexisNexis`, `A.L.I.` — with the span of everything from the opening parenthesis
    /// to the end of that name, and the separator that follows it.
    ///
    /// ALWD 21.2(f) puts one space between the publisher and the year; a comma there is
    /// the form the same rule reserves for a commercial database's currency. `code-publisher-comma`
    /// needs both the name and what followed it to tell those apart.
    pub publisher: Option<Publisher>,
    /// The whole publication parenthetical, as written and without its parentheses:
    /// `West 2026`, `2018`, `Supp. V 2018`, `A.L.I. 1962` — and, for a state or model code,
    /// whose [`StatuteCite::publisher`] the scanner reads, the 21.2(f) form
    /// `West, Westlaw through 2025` and a bare `West`.
    ///
    /// Not [`StatuteCite::paren`], which is the parenthetical read as a court and a date,
    /// and which a database parenthetical never is: the comma after the publisher sees to
    /// that, so a citation carrying one has no `paren` and no `year` at all. Not
    /// [`StatuteCite::year`] either. The table of authorities printed the year alone, and
    /// listed `Mass. Gen. Laws Ann. ch. 272, § 53 (2026)` for a citation that carries the
    /// `(West 2026)` ALWD 21.2(f) and Appendix 1 ask for.
    pub publication: Option<Spanned<String>>,
}

/// The publisher at the head of a statute's publication parenthetical.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Publisher {
    /// The name the parenthetical opens with, as written — `West`, `LexisNexis`,
    /// `A.L.I.` — with the span of the name alone.
    pub name: Spanned<String>,
    /// What stands between the publisher and whatever follows it, as written.
    pub separator: String,
    /// Span of that separator, so a rule can offer a replacement for it alone.
    pub separator_span: (usize, usize),
}

/// A web address cited as a source, and whether the citation dates it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UrlCite {
    /// The address as written, less the sentence punctuation the pattern ran into.
    pub url: Spanned<String>,
    /// `true` when a date or "last visited" parenthetical follows.
    pub has_date: bool,
}

/// What a [`SecondaryCite`] cites.
///
/// One shape — a name, perhaps a volume, a series and a page — serves four kinds of
/// authority that no rule checks, and they are told apart here so that the ones which are
/// enacted law are listed and reported as enacted law: ALWD 14.2 and 15.1 put the Statutes
/// at Large and the Federal Register with the statutes and regulations, not with the books.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SourceKind {
    /// A book, report, treatise or other work cited by its title.
    Work,
    /// An article in a periodical: `12 Harv. L. Rev. 34`.
    Periodical,
    /// An enacted law that is not a section of a code: `Pub. L. No. 108-275, 118 Stat.
    /// 831`, `134 Stat. 1182`, `1878 Miss. Laws 175`, `RSC 1985, c C-46`.
    SessionLaw,
    /// A regulation as the Federal Register publishes it: `85 Fed. Reg. 7425`.
    Register,
}

impl SourceKind {
    /// Enacted law or regulation, rather than commentary on it.
    #[must_use]
    pub fn is_enacted(self) -> bool {
        matches!(self, SourceKind::SessionLaw | SourceKind::Register)
    }
}

/// A book, periodical or session-law citation. Not checked by any rule, but it is an
/// authority, and an `Id.` or `supra` after it must be able to find it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SecondaryCite {
    /// Which kind of authority this is. The enacted ones ([`SourceKind::is_enacted`]) are
    /// listed and reported as enacted law rather than with the books.
    pub source: SourceKind,
    /// The author/title text before the volume or page, as written.
    pub lead: Option<Spanned<String>>,
    /// The periodical abbreviation, when this is an article; the series of a session law
    /// or register — `Stat.`, `Fed. Reg.`, `Miss. Laws`, `Pub. L. No.`.
    pub periodical: Option<Spanned<String>>,
    /// The volume in front of the series, as written: `118` of `118 Stat. 831`, `1878`
    /// of `1878 Miss. Laws 175`.
    pub volume: Option<Spanned<String>>,
    /// The page after the series, or a public law's number: `831`, `108-275`.
    pub page: Option<Spanned<String>>,
    /// The year of a parenthetical after the citation that reads as a date: `1898` of
    /// `12 Harv. L. Rev. 34 (1898)`. Always `None` for a session law and for a short form,
    /// which are not read for one.
    pub year: Option<Spanned<i32>>,
    /// The pinpoint, where one follows: the `36` of `12 Harv. L. Rev. 34, 36`, or the one
    /// after `at` in a repeat citation by volume and journal, `50 U. Chi. L. Rev. at 544`,
    /// a shape writers use although 28.7(a) shortens an article with `supra`. Always `None`
    /// for a session law, whose pinpoint is not read.
    pub pincite: Option<Pincite>,
}

/// What a [`Citation`] cites, with the parts the scanner read for that kind of authority.
// A case is the common kind by a wide margin, so it is not boxed: that would cost an
// allocation per citation on the hot path. (Clippy's `large_enum_variant` no longer
// fires here; if it starts to, this is the reason to `expect` it.)
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CiteKind {
    /// A case, in full or in short form: to a reporter, a database, or a public domain or
    /// neutral identifier.
    Case(CaseCite),
    /// `Id.` or `ibid`.
    Id(IdCite),
    /// `supra` or `infra`.
    Supra(SupraCite),
    /// A section of a federal, state or model code.
    Statute(StatuteCite),
    /// A web address.
    Url(UrlCite),
    /// A book, article, session law or Federal Register citation: no rule checks it, but
    /// an `Id.` or `supra` can refer to it.
    Secondary(SecondaryCite),
}

/// One citation found in a document: where it is, what it cites, and how it stands in the
/// string citation around it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Citation {
    /// Index of the block the citation was found in, which is its place in
    /// [`crate::source::Document::blocks`]. Every offset the citation holds is a byte
    /// offset into that block's text.
    pub block: usize,
    /// Byte offset at which the citation starts. Its signal, and any label in front of it,
    /// stand before this and are not part of it.
    pub start: usize,
    /// Byte offset just past the citation's end, after its pinpoint and any
    /// parentheticals it carries.
    pub end: usize,
    /// What the citation cites, with the parts read from it.
    pub kind: CiteKind,
    /// The introductory signal in front of the citation, where there is one. It is read
    /// when the citations are grouped into string citations, once the whole document has
    /// been scanned.
    pub signal: Option<SignalUse>,
    /// Index of the string-citation group this belongs to, unique per document.
    pub group: usize,
    /// Position within the group; 0 is the first authority.
    pub position: usize,
    /// The citation sits inside another citation's parenthetical — `(citing A; B)` — and
    /// so is not what a following `Id.` refers to.
    pub nested: bool,
    /// A label in front of the case name that the typeface sets apart from it — the bold
    /// `Citation` of `**Citation** *Commonwealth v. Sinai*, 714 N.E.2d 830` — and that is
    /// therefore not part of the name or the citation. `None` for nearly every citation.
    /// See [`Citation::lead_end`].
    pub label: Option<Range<usize>>,
}

impl Citation {
    /// The case citation's parts, where [`Citation::kind`] is [`CiteKind::Case`]; `None`
    /// for every other kind.
    #[must_use]
    pub fn as_case(&self) -> Option<&CaseCite> {
        match &self.kind {
            CiteKind::Case(c) => Some(c),
            _ => None,
        }
    }

    /// Where the text in front of the citation ends: its start, or the start of its label.
    ///
    /// Whatever asks what comes before a citation — a signal, the semicolon of a string
    /// citation, prose that makes it a clause of a textual sentence — asks up to here. A
    /// label is none of those things. It stands where `Citation:` would, and a citation
    /// behind one opens its own sentence exactly as it does behind the colon; measured to
    /// [`Citation::start`] instead, `Citation` reads as a sentence the citation is part
    /// of, and the rules that only apply to a citation sentence fall silent.
    #[must_use]
    pub fn lead_end(&self) -> usize {
        self.label.as_ref().map_or(self.start, |l| l.start)
    }
}

/// Everything the rules need about one document after parsing.
#[derive(Debug, Clone, Default)]
pub struct ParsedDocument {
    /// Every citation found, in reading order: block by block, and within a block by
    /// where each starts.
    pub citations: Vec<Citation>,
    /// Number of authorities in each group, indexed by group id.
    pub group_sizes: Vec<usize>,
}
