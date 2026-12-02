//! Every citation in a document, as data.
//!
//! The rules read the parse and report what is wrong with it. This hands the parse itself
//! to whoever asked — a citator, a research tool, a table built somewhere else — in a
//! shape that does not need recite to read: what each citation is, where it sits, what
//! its parts are, and which authority it stands for.
//!
//! That last part is the table of authorities' own reading. A short form, an `Id.` and a
//! `supra` are each traced to the authority they repeat by
//! [`crate::table_of_authorities::build`], and the answer here is that one, so the list and
//! the table can never disagree about what a citation means. One that the table leaves
//! untraced — an `Id.` after a string citation, a short form that could be either of two
//! companion cases — has no authority here either, rather than a guess.

use std::collections::HashMap;

use serde::Serialize;

use crate::data::Tables;
use crate::diagnostic::Location;
use crate::parse::{
    self, Citation, CiteKind, CodeKind, ListingName, ParsedDocument, PinPart, Pincite,
    SecondaryCite, SourceKind, Spanned,
};
use crate::rules::ParallelChains;
use crate::source::Document;
use crate::table_of_authorities::{Form, TableOfAuthorities};
use crate::{rules, source};

/// The citations of one document, and the authorities they stand for.
#[derive(Debug, Clone, Serialize)]
pub struct CitationList {
    /// The document's path, as [`Document::display_path`] prints it.
    pub path: String,
    /// Every citation in the document, in document order. A `supra` or `infra` that points
    /// into the document itself and a running header are left out, and a citation the
    /// parse reads as two is listed once.
    pub citations: Vec<Extracted>,
    /// What [`Extracted::authority`] indexes: every authority the document cites, in the
    /// order the table of authorities lists them.
    pub authorities: Vec<AuthorityRef>,
}

/// One authority, as the table of authorities names it.
#[derive(Debug, Clone, Serialize)]
pub struct AuthorityRef {
    /// `Cases`, `Statutes and Regulations` or `Other Authorities`.
    pub section: &'static str,
    /// The authority in full citation form, rebuilt from its parts.
    pub citation: String,
}

/// One citation, as written and as read.
#[derive(Debug, Clone, Serialize)]
pub struct Extracted {
    /// What kind of authority: `case`, `id`, `supra`, `statute`, `url` or `secondary`.
    pub kind: &'static str,
    /// How it cites it: `full`, `parallel`, `short`, `id` or `supra`.
    pub form: &'static str,
    /// The citation exactly as the document writes it.
    pub text: String,
    /// Where: the block, offsets into its text, and the line and column of the file.
    pub location: Location,
    /// The byte offset in the file at which the citation starts, for a format that keeps
    /// one (not `.docx`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file_start: Option<usize>,
    /// The byte offset in the file at which it ends, exclusive; present exactly when
    /// `file_start` is.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file_end: Option<usize>,
    /// The introductory signal, as written.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub signal: Option<String>,
    /// The string citation it belongs to: a number every citation of one string shares,
    /// and no other string in the document has.
    pub group: usize,
    /// Its place in that string citation, from 0 for the first authority.
    pub position: usize,
    /// Inside another citation's parenthetical — `(citing ...)`.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub nested: bool,
    /// Index into [`CitationList::authorities`]: the authority this citation stands for.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub authority: Option<usize>,

    /// A case name, the name in front of `supra`, or a secondary source's author and title.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The volume of a case's reporter or of a periodical. A session law's or a register's
    /// volume is its `title`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub volume: Option<u32>,
    /// The reporter as written.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reporter: Option<String>,
    /// The reporter as the table spells it, where the table knows it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reporter_canonical: Option<String>,
    /// The first page of a case in its reporter, or of an article in its periodical; for a
    /// public domain or database citation, the number written in its place. `None` for a
    /// short form, and for a decision whose page is not yet assigned (`570 U.S. ___`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub page: Option<u32>,
    /// The pinpoint as written: `164`, `164-65 & n.4`, `*4`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pincite: Option<String>,
    /// The first page the pinpoint gives: `164` of `164-65`. `None` where no part of it is
    /// a page — a star page, a paragraph, a note.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pin_page: Option<u32>,
    /// The first place the pinpoint names, whatever it is counted in: `164`, a star page
    /// `*4`, a paragraph `¶ 20`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pin_first: Option<String>,
    /// The court, as the court-and-date parenthetical names it: `9th Cir.`, `S.D.N.Y.`.
    /// `None` where the parenthetical names none, as when the reporter alone says which
    /// court decided the case.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub court: Option<String>,
    /// The year its parenthetical gives or, for a case written year first, the year in front
    /// of it: `(1968) 257 Cal. App. 2d 770`. Every member of a parallel citation carries it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub year: Option<i32>,
    /// The court-and-date parenthetical, as written, without its parentheses.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parenthetical: Option<String>,
    /// Explanatory and other parentheticals after it.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub explanatory: Vec<String>,
    /// `public_domain`, `database`, `neutral`, `page_pending`, `reporter_unknown`.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub flags: Vec<&'static str>,

    /// A statute's kind: `usc`, `cfr`, `state`, `model` or `other`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub code_kind: Option<&'static str>,
    /// A code's title number, `42` of `42 U.S.C.`, or the volume of a session law or a
    /// register, `132` of `132 Stat.`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<u32>,
    /// The code as written: `U.S.C.`, `C.F.R.`, `Cal. Civ. Proc. Code`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    /// The section and its subdivisions, as written.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub section: Option<String>,
    /// A periodical's abbreviation, for an article.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub periodical: Option<String>,
    /// The address of a source cited by its URL, as written.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
}

impl Extracted {
    fn new(kind: &'static str, form: &'static str, text: String, location: Location) -> Self {
        Extracted {
            kind,
            form,
            text,
            location,
            file_start: None,
            file_end: None,
            signal: None,
            group: 0,
            position: 0,
            nested: false,
            authority: None,
            name: None,
            volume: None,
            reporter: None,
            reporter_canonical: None,
            page: None,
            pincite: None,
            pin_page: None,
            pin_first: None,
            court: None,
            year: None,
            parenthetical: None,
            explanatory: Vec::new(),
            flags: Vec::new(),
            code_kind: None,
            title: None,
            code: None,
            section: None,
            periodical: None,
            url: None,
        }
    }

    fn pin(&mut self, pin: Option<&Pincite>) {
        if let Some(p) = pin {
            self.pincite = Some(p.raw.trim().to_string());
            self.pin_page = p.parts.iter().find_map(PinPart::first_page);
            self.pin_first = p.parts.first().and_then(|part| match part {
                PinPart::Paragraph(n) => Some(format!("\u{b6} {n}")),
                PinPart::Other(o) => {
                    let o = o.trim();
                    let digits: String = o
                        .trim_start_matches('*')
                        .chars()
                        .take_while(char::is_ascii_digit)
                        .collect();
                    (o.starts_with('*') && !digits.is_empty()).then(|| format!("*{digits}"))
                }
                other => other.first_page().map(|p| p.to_string()),
            });
        }
    }
}

/// Whether the page of a session law or register follows `at`: `110 Stat. at 2267`.
pub(crate) fn block_text_has_at(text: &str, s: &SecondaryCite) -> bool {
    let (Some(series), Some(page)) = (&s.periodical, &s.page) else {
        return false;
    };
    text.get(series.end..page.start)
        .is_some_and(|between| between.split_whitespace().any(|w| w == "at"))
}

/// Whether a `supra` or `infra` the parse keeps for the rules is a pointer into this
/// document rather than a citation of anything: `see infra Part II.A`, `pp. 2-20, infra`,
/// `App., infra`, `§ III, supra`, a `supra` with no source named. One with no source
/// named is a tag on the citation in front of it, `42 U.S.C. § 1983, supra`, `(306 N.Y.
/// 786, supra)`, and that citation is listed already, with the authority the table traces
/// the tag to.
fn refers_to_this_document(doc: &Document, cite: &Citation) -> bool {
    let CiteKind::Supra(s) = &cite.kind else {
        return false;
    };
    let Some(text) = doc.blocks.get(cite.block).map(|b| b.text.as_str()) else {
        return false;
    };
    if parse::is_cross_reference(text, s.keyword.end) {
        return true;
    }
    let Some(name) = s.name.as_ref().map(|n| n.value.trim()) else {
        // Except one that opens a citation sentence of its own, with the page it cites:
        // `(Supra, at 443.)`, the authority last cited.
        let opens = text[..s.keyword.start].trim_end().ends_with(['(', '[']);
        return !(opens && s.keyword.value == "Supra" && s.pincite.is_some());
    };
    // A page, a note, a section, a part or an appendix of this document: `p. 18`,
    // `pp.18-43`, `n. 4`, `\u{a7} III`, `\u{b6} 12`, `II.C`, `App.`
    let first = name.split_whitespace().next().unwrap_or("");
    name.starts_with(['\u{a7}', '\u{b6}'])
        || matches!(
            first.trim_end_matches(','),
            "p." | "pp." | "n." | "nn." | "note" | "notes" | "App." | "App" | "Appendix"
        )
        || first.starts_with("pp.")
        || names_parts(name)
}

/// Whether `name` is nothing but the numbers of parts of a document: `II`, `II.C`,
/// `IV.A.2`, `III and IV`. A part is numbered in Roman numerals and lettered from the top
/// of the alphabet, so `I.N.S.` and `XL Specialty` are names.
fn names_parts(name: &str) -> bool {
    let part = regex!(r"^[IVXLC]+(?:\.(?:[A-H]|[a-h]|[0-9]{1,2}))*\.?$");
    let mut words = name
        .split(|c: char| c.is_whitespace() || c == ',')
        .filter(|w| !w.is_empty())
        .peekable();
    words.peek().is_some() && words.all(|w| matches!(w, "and" | "&") || part.is_match(w))
}

/// Reporters whose decisions are published under a title rather than the names of
/// parties: `Constitutionality of the Presidential Records Act, 50 Op. O.L.C. __`.
const TITLED_REPORTERS: &[&str] = &["Op. O.L.C.", "Op. Att'y Gen.", "Comp. Gen."];

/// The members of a parallel citation are one decision, and the name, the year and the
/// court belong to all of them: `Roe v. Wade, 410 U.S. 113, 93 S. Ct. 705 (1973)` gives
/// both reporters the name and the year. The parse reads each where it is written — the
/// name in front of the first, the parenthetical after the last — because the rules are
/// about where things are written; a reader of the list wants to know what each one cites.
fn share_across_parallel_chains(extracted: &mut [(usize, Extracted)], chains: &ParallelChains) {
    let mut i = 0;
    while i < extracted.len() {
        let head = chains
            .head
            .get(extracted[i].0)
            .copied()
            .unwrap_or(extracted[i].0);
        let mut j = i + 1;
        while j < extracted.len() && chains.head.get(extracted[j].0) == Some(&head) {
            j += 1;
        }
        if j - i > 1 {
            let members = &mut extracted[i..j];
            // A name belongs to the reporters after it until the next name: where the
            // chain runs on through a second case, `Stovall v. Denno, 388 U.S. 293, 87 S.
            // Ct. 1967, Kirby v. Illinois, 406 U.S. 682, 92 S. Ct. 1877`, the last reporter
            // is Kirby's.
            let mut name = members.iter().find_map(|(_, e)| e.name.clone());
            let year = members.iter().find_map(|(_, e)| e.year);
            let court = members.iter().find_map(|(_, e)| e.court.clone());
            let cases = members.iter_mut().filter(|(_, e)| e.kind == "case");
            for (_, e) in cases {
                if e.name.is_some() {
                    name = e.name.clone();
                }
                e.name = e.name.take().or_else(|| name.clone());
                e.year = e.year.or(year);
                e.court = e.court.take().or_else(|| court.clone());
            }
        }
        i = j;
    }
}

/// Read the case names the scan leaves for the linter to stand down on — written year
/// first, before `supra`, before a bracketed citation or a docket number with a
/// parenthesis in it, an opinion's title ([`crate::parse::listing_case_name`]) — into
/// `parsed`, so that the table of authorities built from it can trace a short form or a
/// `supra` to them as well as list them.
///
/// The lint never sees these names: a rule about a case name has nothing to say about
/// a style it has no rules for.
pub(crate) fn read_listing_names(doc: &Document, parsed: &mut ParsedDocument, tables: &Tables) {
    // The block being read, and how far into it the citations before this one reach: a
    // name is looked for only to the right of both.
    let mut left_block = usize::MAX;
    let mut left_end = 0usize;
    for cite in parsed.citations.iter_mut() {
        if left_block != cite.block {
            left_block = cite.block;
            left_end = 0;
        }
        let end = cite.end;
        if let (CiteKind::Case(c), Some(block)) = (&mut cite.kind, doc.blocks.get(cite.block)) {
            if c.name.is_none() && left_end <= c.volume.start {
                let titled = tables
                    .reporter(&c.reporter.value)
                    .is_some_and(|(r, _)| TITLED_REPORTERS.contains(&r.abbrev.as_str()));
                if let Some(ListingName { span, year }) =
                    parse::listing_case_name(&block.text, c.volume.start, left_end, titled)
                {
                    let (s, e) = (span.start, span.end);
                    let name = parse::tidy_listing_name(&block.text[s..e]);
                    let s = parse::without_line_number(block, e - name.len(), e);
                    c.name = Some(Spanned::new(block.text[s..e].to_string(), s, e));
                    c.year = c.year.or(year);
                }
            }
        }
        left_end = left_end.max(end);
    }
}

/// A parallel citation in brackets straight after the first is the same decision:
/// `Moses v. State, 245 Ga. 180, 181 (263 SE2d 916)`, `Wise v. Clapper (1968) 257 Cal.
/// App. 2d 770, 774 [65 Cal. Rptr. 231]`. Only straight after: a citation inside an
/// explanatory parenthetical, `(citing 5 U.S. 6)`, is another case.
fn share_into_brackets(
    extracted: &mut [(usize, Extracted)],
    doc: &Document,
    parsed: &ParsedDocument,
) {
    for k in 1..extracted.len() {
        if extracted[k].1.kind != "case" || extracted[k].1.name.is_some() {
            continue;
        }
        let (prev, this) = (
            &parsed.citations[extracted[k - 1].0],
            &parsed.citations[extracted[k].0],
        );
        let (CiteKind::Case(p), CiteKind::Case(t)) = (&prev.kind, &this.kind) else {
            continue;
        };
        if prev.block != this.block || t.short_form {
            continue;
        }
        let from = p
            .pincite
            .as_ref()
            .map(|x| x.end)
            .or(p.page.map(|x| x.end))
            .unwrap_or(p.reporter.end);
        let gap = doc
            .blocks
            .get(this.block)
            .and_then(|b| b.text.get(from..t.volume.start))
            .map(str::trim);
        if matches!(gap, Some("(" | "[")) {
            let (name, year) = (extracted[k - 1].1.name.clone(), extracted[k - 1].1.year);
            let e = &mut extracted[k].1;
            e.name = name;
            e.year = e.year.or(year);
        }
    }
}

/// Which citations are a running header: a full citation that is the whole of its line,
/// printed word for word as the whole of another line as well — `40 Op. O.L.C. 13 (2016)`
/// at the head of every page of the opinion it is the citation of. It names the document
/// being read, not an authority the document cites. A citation in the body shares its line
/// with the sentence it supports, and one in a table of authorities with its page numbers.
fn running_headers(doc: &Document, parsed: &ParsedDocument) -> Vec<bool> {
    let alone: Vec<Option<&str>> = parsed
        .citations
        .iter()
        .map(|c| {
            if !matches!(&c.kind, CiteKind::Case(k) if !k.short_form) {
                return None;
            }
            let text = doc.blocks.get(c.block)?.text.as_str();
            let own = text.get(c.start..c.end)?.trim();
            let from = text[..c.start].rfind('\n').map_or(0, |i| i + 1);
            let to = text[c.end..].find('\n').map_or(text.len(), |i| c.end + i);
            (text[from..to].trim() == own).then_some(own)
        })
        .collect();
    let mut seen = HashMap::<&str, usize>::new();
    for own in alone.iter().flatten() {
        *seen.entry(own).or_default() += 1;
    }
    alone
        .iter()
        .map(|own| own.is_some_and(|own| seen[own] > 1))
        .collect()
}

/// The caption of a decision cited by its docket number, which the parse reads as a work
/// for want of a reporter: `Doe 1 v. Thornbury, No. 23-5609 (6th Cir. July 8, 2023)`,
/// `Sislik v. Commissioner, T.C. Memo 1989-495 (1989)`. A paper filed in a case is cited
/// the same way, and stays a work: `Pet. for Writ of Cert. Before J., Carmen v. Idaho, No.
/// 81-1313 (U.S. Jan. 22, 1982)`, `Brief for Respondent, Smith v. Jones, No. 22-1`.
fn docket_caption<'t>(text: &'t str, cite: &Citation) -> Option<&'t str> {
    let own = text.get(cite.start..cite.end)?;
    let docket = regex!(
        r"^(?P<caption>(?:In re\s|Ex parte\s|[^;]{0,150}?\bv\.?\s)[^;]{0,150}?),\s*(?:[^,;()]{0,60}?\b)?(?:Nos?\.\s*[A-Z]?[0-9]|T\.\s?C\.\s?Memo\.?\s*[0-9]{4}-[0-9]+)"
    );
    let caption = docket.captures(own)?.name("caption")?;
    // Decided: a parenthetical with the year of the decision.
    if !regex!(r"\([^()]*\b(?:1[89]|20)[0-9]{2}\)").is_match(&own[caption.end()..]) {
        return None;
    }
    // The clause it stands in, back to the last semicolon or bracket: a paper is named in
    // front of the caption.
    let from = text[..cite.start]
        .rfind([';', '(', '['])
        .map_or(0, |i| i + 1)
        .max(source::floor_char_boundary(
            text,
            cite.start.saturating_sub(200),
        ));
    let paper = regex!(
        r"\b(?:Brief|Br\.|Petition|Pet\.|Reply|Motion|Mot\.|Mem\.|Memorandum|Transcript|Tr\.|Oral Arg|Compl\.|Complaint|Order|Stipulation|Decl\.|Declaration|App\.|Appendix|Dkt\.|ECF|Letter|Amicus)"
    );
    let named = caption.as_str().split(" v.").next().unwrap_or("");
    if paper.is_match(&text[from..cite.start]) || paper.is_match(named) {
        return None;
    }
    // Where the parse ran the caption on from the end of a sentence, `Court denied. Ohio v.
    // EPA`, the caption is what follows the sentence.
    let caption = caption.as_str();
    let start = caption
        .rmatch_indices(". ")
        .map(|(i, _)| i + 2)
        .find(|&i| caption[i..].contains(" v.") || caption[i..].starts_with("In re"))
        .unwrap_or(0);
    Some(caption[start..].trim())
}

/// Where the volume of a reporter or a periodical starts: the part of a citation a `supra`
/// can give the page of.
fn reporter_start(cite: &Citation) -> Option<usize> {
    match &cite.kind {
        CiteKind::Case(c) => Some(c.volume.start),
        CiteKind::Secondary(s) => s.volume.as_ref().or(s.periodical.as_ref()).map(|v| v.start),
        _ => None,
    }
}

/// Whether a session law or a register names its page with `at`: `132 Stat. at 2143`.
fn at_a_page(text: &str, cite: &Citation) -> bool {
    matches!(&cite.kind, CiteKind::Secondary(s) if s.source.is_enacted()
        && (s.pincite.as_ref().is_some_and(|p| p.used_at) || block_text_has_at(text, s)))
}

/// Stretch `e` over `start..end` of its block.
fn widen(e: &mut Extracted, doc: &Document, block: usize, start: usize, end: usize) {
    let (Some(b), Some(location)) = (doc.blocks.get(block), doc.locate(block, start..end)) else {
        return;
    };
    e.text = b
        .text
        .get(location.start..location.end)
        .unwrap_or_default()
        .to_string();
    e.file_start = b.orig_offset(location.start);
    e.file_end = b.orig_end(location.end);
    e.location = location;
}

/// Two citations the parse reads apart, for the rules, that are one citation to a reader:
///
/// * a `supra` written straight before the reporter or the periodical it gives the page
///   of — California's `(People v. Banks, supra, 59 Cal.4th at p. 1176)`, `Note, supra, 29
///   Hastings L.J. at p. 754` — is one citation with it, named as the `supra` names it;
/// * a session law or a register cited at a page after an `Id.` and the section it points
///   to — `Id. § 1652(g)(1)(A), 132 Stat. at 2143` — says where that section of the `Id.`'s
///   authority is printed. It is part of the `Id.`, not a citation of its own.
fn fold_halves(extracted: &mut Vec<(usize, Extracted)>, doc: &Document, parsed: &ParsedDocument) {
    // What lies between an `Id.` and the page it is printed at: the section, title or
    // chapter, and its subdivisions. `§ 1652(f )(1)–(2), (k)(1),`, `tit. II,`, `sec. 4(a),`
    let provision = regex!(
        r"^\s*(?:§§?|[Ss]ecs?\.|[Tt]it\.|[Tt]itle|[Cc]h\.|[Aa]rt\.|[Pp]t\.|[Dd]iv\.)\s*[0-9A-Za-z][0-9A-Za-z\-]*(?:[\s,\-\u{2013}\u{2014}]*\([0-9A-Za-z ]{1,4}\))*\s*,\s*$"
    );
    let mut k = 0;
    while k + 1 < extracted.len() {
        let (a, b) = (
            &parsed.citations[extracted[k].0],
            &parsed.citations[extracted[k + 1].0],
        );
        let Some(text) = doc.blocks.get(a.block).map(|bl| bl.text.as_str()) else {
            k += 1;
            continue;
        };
        let between = |to: usize| (a.block == b.block).then(|| text.get(a.end..to)).flatten();
        if matches!(a.kind, CiteKind::Supra(_))
            && reporter_start(b)
                .and_then(between)
                .is_some_and(|gap| matches!(gap.trim(), "" | ","))
        {
            let (_, supra) = extracted.remove(k);
            let e = &mut extracted[k].1;
            widen(e, doc, a.block, supra.location.start, b.end);
            e.name = e.name.take().or(supra.name);
            e.signal = e.signal.take().or(supra.signal);
            e.authority = e.authority.or(supra.authority);
            e.group = supra.group;
            e.position = supra.position;
            continue;
        }
        if matches!(a.kind, CiteKind::Id(_))
            && at_a_page(text, b)
            && reporter_start(b)
                .and_then(between)
                .is_some_and(|gap| provision.is_match(gap))
        {
            extracted.remove(k + 1);
            widen(&mut extracted[k].1, doc, a.block, a.start, b.end);
        }
        k += 1;
    }
}

/// A `supra` the parse opened at a bracket keeps the signal inside it in its name: `(See
/// Gordon, supra, ...)`. Only after a bracket, where nothing else can stand before the name:
/// `Contra Costa County, supra` is a name.
fn split_bracketed_signal(name: &str) -> (Option<String>, String) {
    let Some(rest) = name.strip_prefix(['(', '[']) else {
        return (None, name.to_string());
    };
    // The longest signal of up to three words: `See`, `See also`, `See, e.g.,`.
    let ends: Vec<usize> = rest
        .match_indices(char::is_whitespace)
        .map(|(i, _)| i)
        .take(3)
        .collect();
    for &end in ends.iter().rev() {
        let (signal, name) = (rest[..end].trim_end_matches(','), rest[end..].trim());
        if parse::classify_signal(signal).is_some() && name.starts_with(char::is_uppercase) {
            return (Some(signal.to_string()), name.to_string());
        }
    }
    (None, rest.to_string())
}

/// Every citation in `parsed`, in document order, with the authority each stands for.
///
/// `table_of_authorities` must be the table built from this same parse; its appearances
/// are what say which authority a citation means.
pub fn list(
    doc: &Document,
    parsed: &ParsedDocument,
    tables: &Tables,
    table_of_authorities: &TableOfAuthorities,
) -> CitationList {
    let mut authorities = Vec::new();
    let mut authority_of: Vec<Option<(usize, Form)>> = vec![None; parsed.citations.len()];
    for section in &table_of_authorities.sections {
        for entry in &section.entries {
            let at = authorities.len();
            authorities.push(AuthorityRef {
                section: section.title,
                citation: entry.citation.clone(),
            });
            for a in &entry.appearances {
                if let Some(slot) = authority_of.get_mut(a.citation) {
                    *slot = Some((at, a.form));
                }
            }
        }
    }

    let chains = rules::parallel_chains(doc, parsed, tables);
    let headers = running_headers(doc, parsed);
    let mut extracted: Vec<(usize, Extracted)> = parsed
        .citations
        .iter()
        .enumerate()
        .filter(|&(n, cite)| !headers[n] && !refers_to_this_document(doc, cite))
        .filter_map(|(n, cite)| {
            let block = doc.blocks.get(cite.block)?;
            let location = doc.locate(cite.block, cite.start..cite.end)?;
            let text = block
                .text
                .get(location.start..location.end)
                .unwrap_or_default()
                .to_string();
            let traced = authority_of[n];
            let (kind, default_form) = match &cite.kind {
                CiteKind::Case(c) if c.short_form => ("case", Form::Short),
                CiteKind::Case(_) => ("case", Form::Full),
                CiteKind::Id(_) => ("id", Form::Id),
                CiteKind::Supra(_) => ("supra", Form::Supra),
                CiteKind::Statute(_) => ("statute", Form::Full),
                CiteKind::Url(_) => ("url", Form::Full),
                // A session law and a register are enacted law and regulation, whatever
                // shape the parse shares with a book. Their short form names the page with
                // `at`: `110 Stat. at 2267`, `90 Fed. Reg. at 10513`.
                CiteKind::Secondary(s) if s.source.is_enacted() => (
                    "statute",
                    if s.pincite.as_ref().is_some_and(|p| p.used_at)
                        || s.page.is_some() && block_text_has_at(&block.text, s)
                    {
                        Form::Short
                    } else {
                        Form::Full
                    },
                ),
                CiteKind::Secondary(s) if s.pincite.as_ref().is_some_and(|p| p.used_at) => {
                    ("secondary", Form::Short)
                }
                CiteKind::Secondary(s)
                    if s.source == SourceKind::Work
                        && docket_caption(&block.text, cite).is_some() =>
                {
                    ("case", Form::Full)
                }
                CiteKind::Secondary(_) => ("secondary", Form::Full),
            };
            let form = traced.map_or(default_form, |(_, f)| f);
            let mut e = Extracted::new(kind, form.as_str(), text, location.clone());
            e.file_start = block.orig_offset(location.start);
            e.file_end = block.orig_end(location.end);
            e.signal = cite.signal.as_ref().map(|s| s.text.trim().to_string());
            e.group = cite.group;
            e.position = cite.position;
            e.nested = cite.nested;
            e.authority = traced.map(|(a, _)| a);
            match &cite.kind {
                CiteKind::Case(c) => {
                    e.name = c.name.as_ref().map(|n| {
                        parse::tidy_listing_name(n.value.trim().trim_end_matches(',')).to_string()
                    });
                    e.volume = Some(c.volume.value);
                    e.reporter = Some(c.reporter.value.trim().to_string());
                    e.reporter_canonical = tables
                        .reporter(&c.reporter.value)
                        .map(|(r, _)| r.abbrev.clone());
                    e.page = c.page.map(|p| p.value);
                    e.pin(c.pincite.as_ref());
                    e.court = c.court.as_ref().map(|s| s.value.trim().to_string());
                    e.year = c
                        .year
                        .map(|y| y.value)
                        .or(c.leading_year.map(|l| l.year.value))
                        .or(e.year);
                    e.parenthetical = c.paren.as_ref().map(|p| p.value.trim().to_string());
                    e.explanatory = c
                        .extra_parens
                        .iter()
                        .map(|p| p.value.trim().to_string())
                        .collect();
                    for (on, flag) in [
                        (c.public_domain, "public_domain"),
                        (c.database, "database"),
                        (c.neutral, "neutral"),
                        (c.page_pending, "page_pending"),
                        (c.reporter_unknown, "reporter_unknown"),
                    ] {
                        if on {
                            e.flags.push(flag);
                        }
                    }
                }
                CiteKind::Id(i) => e.pin(i.pincite.as_ref()),
                CiteKind::Supra(s) => {
                    // Less a bracket the `supra` opens inside, and a signal inside that:
                    // `(Margulis, supra, ...)`, `(See Gordon, supra, ...)`.
                    if let Some(n) = &s.name {
                        let (signal, name) = split_bracketed_signal(n.value.trim());
                        if let Some(at) = e.text.find(name.as_str()).filter(|&at| at > 0) {
                            widen(&mut e, doc, cite.block, location.start + at, location.end);
                        }
                        e.signal = e.signal.take().or(signal);
                        e.name = Some(name);
                    }
                    e.pin(s.pincite.as_ref());
                }
                CiteKind::Statute(s) => {
                    e.code_kind = Some(match s.kind {
                        CodeKind::Usc => "usc",
                        CodeKind::Cfr => "cfr",
                        CodeKind::State => "state",
                        CodeKind::Model => "model",
                        CodeKind::Other => "other",
                    });
                    e.title = s.title.map(|t| t.value);
                    e.code = Some(s.code.value.trim().to_string());
                    e.section = Some(s.number.value.trim().to_string());
                    e.year = s.year.map(|y| y.value);
                    e.parenthetical = s.publication.as_ref().map(|p| p.value.trim().to_string());
                }
                CiteKind::Url(u) => e.url = Some(u.url.value.trim().to_string()),
                CiteKind::Secondary(s) if s.source.is_enacted() => {
                    e.name = s.lead.as_ref().map(|l| l.value.trim().to_string());
                    e.code_kind = Some(match s.source {
                        SourceKind::Register => "register",
                        _ => "session_law",
                    });
                    e.title = s.volume.as_ref().and_then(|v| v.value.parse().ok());
                    e.code = s.periodical.as_ref().map(|p| p.value.trim().to_string());
                    e.section = s
                        .page
                        .as_ref()
                        .map(|p| p.value.clone())
                        .or_else(|| s.pincite.as_ref().map(|p| p.raw.trim().to_string()));
                    e.year = s.year.map(|y| y.value);
                    e.pin(s.pincite.as_ref());
                }
                CiteKind::Secondary(s) if kind == "case" => {
                    e.name = docket_caption(&block.text, cite).map(str::to_string);
                    e.year = s.year.map(|y| y.value);
                }
                CiteKind::Secondary(s) => {
                    e.name = s.lead.as_ref().map(|l| l.value.trim().to_string());
                    e.periodical = s.periodical.as_ref().map(|p| p.value.trim().to_string());
                    e.volume = s.volume.as_ref().and_then(|v| v.value.parse().ok());
                    e.page = s.page.as_ref().and_then(|p| p.value.parse().ok());
                    e.year = s.year.map(|y| y.value);
                    e.pin(s.pincite.as_ref());
                }
            }
            Some((n, e))
        })
        .collect();
    fold_halves(&mut extracted, doc, parsed);
    share_across_parallel_chains(&mut extracted, &chains);
    share_into_brackets(&mut extracted, doc, parsed);
    let citations = extracted.into_iter().map(|(_, e)| e).collect();

    CitationList {
        path: doc.display_path(),
        citations,
        authorities,
    }
}

#[cfg(test)]
mod tests {
    use crate::source::plain;
    use crate::{Config, Host, Linter};

    fn extract(text: &str) -> super::CitationList {
        let linter = Linter::new(Config::default(), Host::in_year(2026));
        let doc = plain::parse(text, None);
        linter.citations(&doc)
    }

    #[test]
    fn a_full_citation_is_read_into_its_parts() {
        let l = extract("See Roe v. Wade, 410 U.S. 113, 164 (1973).");
        let c = &l.citations[0];
        assert_eq!((c.kind, c.form), ("case", "full"));
        assert_eq!(c.name.as_deref(), Some("Roe v. Wade"));
        assert_eq!(
            (c.volume, c.page, c.pin_page),
            (Some(410), Some(113), Some(164))
        );
        assert_eq!(c.reporter.as_deref(), Some("U.S."));
        assert_eq!(c.year, Some(1973));
        assert_eq!(c.signal.as_deref(), Some("See"));
        assert_eq!(c.file_start, Some(4));
    }

    #[test]
    fn short_forms_id_and_supra_name_the_authority_they_repeat() {
        let l = extract(
            "Roe v. Wade, 410 U.S. 113 (1973). Id. at 120. Roe, 410 U.S. at 150. \
             Brown v. Bd. of Educ., 347 U.S. 483 (1954). Roe, 410 U.S. at 160.",
        );
        let forms: Vec<_> = l.citations.iter().map(|c| c.form).collect();
        assert_eq!(forms, ["full", "id", "short", "full", "short"]);
        let roe = l.citations[0].authority;
        assert!(roe.is_some());
        assert_eq!(l.citations[1].authority, roe);
        assert_eq!(l.citations[2].authority, roe);
        assert_eq!(l.citations[4].authority, roe);
        assert_ne!(l.citations[3].authority, roe);
        assert_eq!(l.authorities[roe.unwrap()].section, "Cases");
    }

    #[test]
    fn every_reporter_of_a_parallel_citation_carries_the_name_and_year() {
        let l = extract("Roe v. Wade, 410 U.S. 113, 93 S. Ct. 705, 35 L. Ed. 2d 147 (1973).");
        assert_eq!(l.citations.len(), 3);
        for c in &l.citations {
            assert_eq!(c.name.as_deref(), Some("Roe v. Wade"), "{c:?}");
            assert_eq!(c.year, Some(1973), "{c:?}");
        }
    }

    #[test]
    fn a_pointer_into_the_document_is_not_a_citation() {
        let l = extract(
            "Roe v. Wade, 410 U.S. 113 (1973). See infra Part II.A; pp. 2-20, infra; \
             Roe, supra, at 120.",
        );
        let kinds: Vec<_> = l.citations.iter().map(|c| (c.kind, c.form)).collect();
        assert_eq!(kinds, [("case", "full"), ("supra", "supra")]);
    }

    /// A `supra` is a pointer into the document only when what it names is part of the
    /// document. An agency's initials, a name that opens with a Roman numeral and a quoted
    /// title are sources.
    #[test]
    fn a_supra_is_a_pointer_only_when_it_names_part_of_the_document() {
        let supras = |text: &str| -> Vec<Option<String>> {
            extract(text)
                .citations
                .into_iter()
                .filter(|c| c.kind == "supra")
                .map(|c| c.name)
                .collect()
        };
        let names = supras(
            "INS v. Chadha, 462 U.S. 919 (1983). The agency argued otherwise. I.N.S., supra, \
             at 951. XL Specialty Ins. Co. v. Bollinger Shipyards, 800 F.3d 178 (5th Cir. \
             2015). The policy did not apply. XL Specialty, supra, at 181. See \
             \u{201c}The Federalist No. 10,\u{201d} supra, at 5. See \u{a7} III, supra; \
             see also II.C, supra.",
        );
        assert_eq!(names.len(), 3, "{names:?}");
        assert!(
            names[0].as_deref().is_some_and(|n| n.contains("I.N.S.")),
            "{names:?}"
        );
        assert!(
            names[1]
                .as_deref()
                .is_some_and(|n| n.contains("XL Specialty")),
            "{names:?}"
        );
        assert!(
            names[2]
                .as_deref()
                .is_some_and(|n| n.contains("Federalist")),
            "{names:?}"
        );

        // A `supra` tagging the citation in front of it is that citation, listed once,
        // under the authority it repeats.
        let l = extract(
            "Suit lies under 42 U.S.C. \u{a7} 1983. The claim arises under \
             42 U.S.C. \u{a7} 1983, supra.",
        );
        let kinds: Vec<_> = l.citations.iter().map(|c| c.kind).collect();
        assert_eq!(kinds, ["statute", "statute"], "{:?}", l.citations);
        assert!(l.citations[0].authority.is_some());
        assert_eq!(l.citations[0].authority, l.citations[1].authority);
    }

    #[test]
    fn a_statute_is_read_into_its_parts() {
        let l = extract("Under 42 U.S.C. \u{a7} 1983 (2018), a person may sue.");
        let c = &l.citations[0];
        assert_eq!((c.kind, c.code_kind), ("statute", Some("usc")));
        assert_eq!((c.title, c.section.as_deref()), (Some(42), Some("1983")));
        assert_eq!(c.year, Some(2018));
    }

    #[test]
    fn a_supra_before_the_page_it_names_is_one_citation_with_it() {
        let l = extract(
            "The rule is old. (See Gordon, supra, 55 Nw.U.L.Rev. at p. 601; People v. Banks, \
             supra, 59 Cal.4th at p. 1176.) The court in Price v. Hal Roach Studios, Inc., \
             supra, 400 F. Supp. 836, confronted it.",
        );
        let read: Vec<_> = l
            .citations
            .iter()
            .map(|c| (c.kind, c.text.as_str(), c.name.as_deref()))
            .collect();
        assert_eq!(
            read,
            [
                (
                    "secondary",
                    "Gordon, supra, 55 Nw.U.L.Rev. at p. 601",
                    Some("Gordon")
                ),
                ("case", "Banks, supra, 59 Cal.4th at p. 1176", Some("Banks")),
                (
                    "case",
                    "Hal Roach Studios, Inc., supra, 400 F. Supp. 836",
                    Some("Hal Roach Studios, Inc.")
                ),
            ],
            "{read:#?}"
        );
        assert_eq!(l.citations[0].signal.as_deref(), Some("See"));
    }

    #[test]
    fn a_supra_followed_by_another_citation_is_not_folded_into_it() {
        // A name between them is the next citation's own.
        let l = extract("See Gordon, supra; Roe v. Wade, 410 U.S. 113 (1973).");
        let kinds: Vec<_> = l.citations.iter().map(|c| c.kind).collect();
        assert_eq!(kinds, ["supra", "case"]);
        let l = extract("See Gordon, supra, Roe v. Wade, 410 U.S. 113 (1973).");
        let kinds: Vec<_> = l.citations.iter().map(|c| c.kind).collect();
        assert_eq!(kinds, ["supra", "case"]);
    }

    #[test]
    fn the_page_of_a_session_law_after_an_id_is_part_of_the_id() {
        let l = extract(
            "Pub. L. No. 115-232, \u{a7} 1652, 132 Stat. 1636, 2140 (2018). The Commission \
             was to report. Id. \u{a7} 1652(g)(1)(A), 132 Stat. at 2143; see also id. \u{a7} \
             1652(f )(1)\u{2013}(2), (k)(1), 132 Stat. at 2142. See id. tit. II, 132 Stat. at \
             2296. Id. \u{a7} 3(a), 90 Fed. Reg. at 8354.",
        );
        let ids: Vec<_> = l
            .citations
            .iter()
            .filter(|c| c.kind == "id")
            .map(|c| c.text.as_str())
            .collect();
        assert_eq!(
            ids,
            [
                "Id. \u{a7} 1652(g)(1)(A), 132 Stat. at 2143",
                "id. \u{a7} 1652(f )(1)\u{2013}(2), (k)(1), 132 Stat. at 2142",
                "id. tit. II, 132 Stat. at 2296",
                "Id. \u{a7} 3(a), 90 Fed. Reg. at 8354",
            ]
        );
        assert!(
            !l.citations
                .iter()
                .any(|c| c.text.contains(" at 21") && c.kind == "statute"),
            "{:#?}",
            l.citations
        );
    }

    #[test]
    fn a_running_header_is_not_a_citation() {
        let l = extract(
            "The Clause reaches it. See Roe v. Wade, 410 U.S. 113 (1973).\n\n9\n\n40 Op. \
             O.L.C. 1 (2016)\n\nhe receives an emolument.\n\n10\n\n40 Op. O.L.C. 1 (2016)\n\n\
             Roe v. Wade, 410 U.S. 113 (1973)\n\nis a case cited once on a line of its own.",
        );
        let texts: Vec<_> = l.citations.iter().map(|c| c.text.as_str()).collect();
        assert_eq!(
            texts,
            [
                "Roe v. Wade, 410 U.S. 113 (1973)",
                "Roe v. Wade, 410 U.S. 113 (1973)"
            ],
            "{texts:#?}"
        );
    }

    #[test]
    fn a_journal_of_another_discipline_is_not_a_case() {
        let l = extract(
            "See Huang et al., PrEP Use, 22 AIDS & Behav. 3566 (2018); Nimmer, The Right of \
             Publicity, 19 Law & Contemp. Prob. 203, 204 (1954); Cost Changes, 43 Health \
             Affs. 36 (2024); Note, Developments, 100 HARV. L. REV. 1606, 1643 (1987).",
        );
        let kinds: Vec<_> = l
            .citations
            .iter()
            .map(|c| (c.kind, c.text.as_str()))
            .collect();
        assert!(kinds.iter().all(|(k, _)| *k == "secondary"), "{kinds:#?}");
        assert_eq!(kinds.len(), 4, "{kinds:#?}");
    }

    #[test]
    fn a_supra_in_new_york_and_california_styles_is_listed() {
        let l = extract(
            "Arrington v. New York Times Co., 55 N.Y.2d 433 (1982). He relies on Arrington \
             (supra) for that conclusion. It was immune. (Supra, at 443.) In re I.A., 40 \
             Cal.App.5th 19 (2019). It had consequences. (In re I.A., supra, at p. 1493.)",
        );
        let supras: Vec<_> = l
            .citations
            .iter()
            .filter(|c| c.kind == "supra")
            .map(|c| (c.name.as_deref(), c.pincite.as_deref()))
            .collect();
        assert_eq!(
            supras,
            [
                (Some("Arrington"), None),
                (None, Some("443")),
                (Some("In re I.A."), Some("1493"))
            ],
            "{:#?}",
            l.citations
        );
    }

    #[test]
    fn a_decision_cited_by_its_docket_number_is_a_case() {
        let l = extract(
            "The Sixth Circuit stayed it. Doe 1 v. Thornbury, No. 23-5609 (6th Cir. July 8, \
             2023). See, e.g., Pet. of Adm\u{2019}r of Gen. Servs. for Writ of Cert. Before \
             J., Carmen v. Idaho, No. 81-1313 (U.S. Jan. 22, 1982).",
        );
        let read: Vec<_> = l
            .citations
            .iter()
            .map(|c| (c.kind, c.name.as_deref()))
            .collect();
        assert_eq!(
            read,
            [
                ("case", Some("Doe 1 v. Thornbury")),
                ("secondary", read[1].1),
            ],
            "{:#?}",
            l.citations
        );
    }

    #[test]
    fn a_session_law_after_an_id_and_a_sentence_is_its_own_citation() {
        let l = extract("Id. \u{a7} 5. Congress then passed 132 Stat. at 2143.");
        let kinds: Vec<_> = l.citations.iter().map(|c| c.kind).collect();
        assert_eq!(kinds, ["id", "statute"]);
    }
}
