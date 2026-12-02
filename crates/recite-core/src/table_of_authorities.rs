//! The table of authorities.
//!
//! A brief lists every authority it cites, grouped by kind and alphabetised, with the
//! places in the document where each appears. recite builds that list from the same
//! parse the rules run over, and — when `[authority] court` names the court the document
//! is going to — marks each authority [`Mandatory`, `Conditional` or `Persuasive`],
//! which is the thing a writer actually wants to see at a glance.
//!
//! [`Mandatory`]: crate::authority::Authority::Mandatory
//! [`Conditional`]: crate::authority::Authority::Conditional
//! [`Persuasive`]: crate::authority::Authority::Persuasive
//!
//! # Where it says a citation appears
//!
//! A printed table of authorities gives page numbers. recite never paginates anything —
//! a `.docx` has no page breaks until something lays it out, and a Markdown file has no
//! pages at all — so the locations column names what recite can actually see: the
//! paragraph, the footnote, or the line. That is honest and it is enough to find the
//! citation again; it is not a substitute for the page numbers a court rule asks for.

use std::collections::{BTreeMap, HashSet};
use std::iter;

use serde::Serialize;

use crate::authority::{self, Authority, Classification, Forum, Link};
use crate::data::{System, Tables};
use crate::parse::{
    CaseCite, Citation, CiteKind, CodeKind, IdCite, ParsedDocument, SecondaryCite, SourceKind,
    StatuteCite, SupraCite,
};
use crate::rules::{history, shortform, ParallelChains};
use crate::source::Document;
use crate::{data, extract, rules};

/// One authority, and everywhere it is cited.
#[derive(Debug, Clone, Serialize)]
pub struct Entry {
    /// The authority in full citation form, rebuilt from its parts rather than quoted
    /// from the document, so that a table entry does not carry a pincite or a signal.
    ///
    /// One part is quoted: a code's publication parenthetical — `(West 2026)`,
    /// `(West, Westlaw through 2025)`, `(A.L.I. 1962)` — reproduced as written but for
    /// runs of white space, and under the McGill Guide's tables cut to the year. Two
    /// citations of one section from two publications, `(West 2026)` and
    /// `(LexisNexis 2026)`, are two entries.
    pub citation: String,
    /// What it is alphabetised on, lower-cased.
    #[serde(skip)]
    pub sort_key: String,
    /// How it stands to the configured forum; `None` when no forum is configured.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub authority: Option<Classification>,
    /// For a mandatory authority, the line of courts that makes it binding on the
    /// forum, from the cited court down: what "mandatory" is claiming, drawn out.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub chain: Vec<Link>,
    /// Where it is cited, in document order: `"paragraph 4"`, `"footnote 12"`.
    pub locations: Vec<String>,
    /// How many citations — full and short — point at it.
    pub count: usize,
    /// Every citation that stands for this authority, in document order: its full
    /// citations, the later reporters of a parallel chain, its short forms, and the
    /// `Id.` and `supra` that refer back to it. Indices into
    /// [`ParsedDocument::citations`], so a host holding the parse can show each one in
    /// place. Not serialised: an index means nothing to a reader without the parse, and
    /// `count` and `locations` already say what the command line prints.
    #[serde(skip)]
    pub appearances: Vec<Appearance>,
}

/// One place an authority is cited, and in what form.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Appearance {
    /// Index into [`ParsedDocument::citations`].
    pub citation: usize,
    /// How the citation there names the authority.
    pub form: Form,
}

/// The form a citation to an authority takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Form {
    /// The authority cited in full.
    Full,
    /// A later reporter in a parallel chain — `93 S. Ct. 705` after `410 U.S. 113`.
    Parallel,
    /// A short form that names the authority again — `Roe, 410 U.S. at 166`.
    Short,
    /// `Id.`, standing for the authority cited immediately before it.
    Id,
    /// `supra`, standing for an authority cited in full earlier.
    Supra,
}

impl Form {
    /// The form's name as the JSON output spells it: `full`, `parallel`, `short`, `id` or
    /// `supra`.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Form::Full => "full",
            Form::Parallel => "parallel",
            Form::Short => "short",
            Form::Id => "id",
            Form::Supra => "supra",
        }
    }
}

/// A group of authorities of one kind, in the order a table of authorities prints them.
#[derive(Debug, Clone, Serialize)]
pub struct Section {
    /// The heading it is printed under: `Cases`, `Statutes and Regulations` or
    /// `Other Authorities`.
    pub title: &'static str,
    /// Its authorities, alphabetised on [`Entry::sort_key`], and where two sort alike in
    /// the order they were first cited.
    pub entries: Vec<Entry>,
}

/// Every authority one document cites, grouped and alphabetised as a table of authorities
/// lists them, with where each is cited and — when `[authority] court` names a forum — how
/// each stands to it.
#[derive(Debug, Clone, Serialize)]
pub struct TableOfAuthorities {
    /// The document's path, as [`Document::display_path`] prints it.
    pub path: String,
    /// The court the authorities were measured against, when one was configured.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub forum: Option<String>,
    /// The three sections, each present even when it is empty, in the order they are
    /// printed: `Cases`, `Statutes and Regulations`, then `Other Authorities`.
    pub sections: Vec<Section>,
}

impl TableOfAuthorities {
    /// Whether the table lists no authority at all.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.sections.iter().all(|s| s.entries.is_empty())
    }

    /// How many authorities the table lists across its sections: entries, not citations.
    #[must_use]
    pub fn total(&self) -> usize {
        self.sections.iter().map(|s| s.entries.len()).sum()
    }

    /// How many entries carry an authority level at all. Statutes never do, and a case
    /// whose court recite cannot resolve does not either.
    #[must_use]
    pub fn graded(&self) -> usize {
        self.sections
            .iter()
            .flat_map(|s| &s.entries)
            .filter(|e| {
                e.authority
                    .as_ref()
                    .is_some_and(|a| a.level != Authority::Unknown)
            })
            .count()
    }

    /// How many entries stand to the forum at `level`. An entry that carries no level at
    /// all — a statute, a case whose court recite cannot resolve, any entry when no forum
    /// is configured — is counted under none.
    #[must_use]
    pub fn count_level(&self, level: Authority) -> usize {
        self.sections
            .iter()
            .flat_map(|s| &s.entries)
            .filter(|e| e.authority.as_ref().is_some_and(|a| a.level == level))
            .count()
    }
}

/// A key that identifies one authority across every citation of it.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
enum Key {
    /// Volume, normalised reporter and first page of the citation that opens the
    /// decision. Parallel citations of one decision — `410 U.S. 113, 93 S. Ct. 705,
    /// 35 L. Ed. 2d 147` — are one authority with three reporters, so every member is
    /// keyed on the first, and every later citation of the same decision lands on the
    /// same key.
    Case(u32, String, u32),
    /// A case cited only in short form, keyed on what a short form carries: the party
    /// name as well as the volume and reporter, because companion cases share a volume.
    CaseShort(u32, String, String),
    /// A decision whose page is not yet assigned — `570 U. S. ____ (2013)`. Every
    /// decision of the Term shares its volume and reporter, so a first page of nothing
    /// would fold them all into one authority; the party name does the work instead.
    CasePending(u32, String, String),
    Statute(String),
    Url(String),
    Secondary(String),
}

struct Building {
    key: Key,
    citation: String,
    /// What a `supra` naming this entry is matched against, where that is not
    /// `citation`: a statute's code and section, without the parenthetical the table
    /// prints after them. That parenthetical names a publisher — `(West 2026)`,
    /// `(McKinney 2024)` — and `West, supra` after `Robin West, Jurisprudence and
    /// Gender` means the article, not the statute that happens to be cited between them.
    supra_name: Option<String>,
    sort_key: String,
    case: Option<CaseCite>,
    /// The other reporters this decision is cited to, in the order they appear.
    parallel: Vec<String>,
    /// Its prior and subsequent history, as the document gives it. See [`History`].
    history: Vec<History>,
    /// The citation's own text where it is not volume, reporter and page: a public domain
    /// identifier as the writer gave it, `2011-NMSC-007`, `2009 S.D. 78`.
    head: Option<String>,
    locations: Vec<String>,
    count: usize,
    order: usize,
    appearances: Vec<Appearance>,
}

/// One step of a decision's history: `aff’d, 520 U.S. 300 (1997)`.
///
/// ALWD 32.9 lists every authority "using [its] full citation format", and 19.8 and
/// 19.9 make a case's history part of its full citation; 4.2(e) says histories "merely
/// 'tag along'" with it. So the history is printed in the decision's entry, and the
/// decision it points at is not an authority of its own — listed, it was a row headed by
/// a bare volume number, sorted ahead of every named case.
struct History {
    /// The phrase as written, with what follows it before the citation: `aff’d,`,
    /// `rev’d sub nom.`, and the name a decision under another name is reported by when
    /// the parser left it outside the citation.
    phrase: String,
    case: CaseCite,
    parallel: Vec<String>,
}

impl History {
    fn render(&self) -> String {
        let mut body = format!(
            "{} {} {}",
            self.case.volume.value,
            self.case.reporter.value.trim(),
            page_of(&self.case)
        );
        for extra in &self.parallel {
            body.push_str(", ");
            body.push_str(extra);
        }
        let phrase = self.phrase.split_whitespace().collect::<Vec<_>>().join(" ");
        format!("{phrase} {}", case_citation(&self.case, &body))
    }
}

/// Which list a building entry is in, before the lists become sections.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Group {
    Cases,
    Statutes,
    Others,
}

/// The key of the decision a citation belongs to: the volume, reporter and page of the
/// citation that opens its parallel chain, which is the same for every member of the
/// chain and for every later citation of the same decision.
fn decision_key(parsed: &ParsedDocument, chains: &ParallelChains, n: usize) -> Key {
    let head = chains.head[n];
    let at = parsed
        .citations
        .get(head)
        .and_then(|cite| match &cite.kind {
            CiteKind::Case(c) => Some(c),
            _ => None,
        })
        .or_else(|| match &parsed.citations[n].kind {
            CiteKind::Case(c) => Some(c),
            _ => None,
        });
    match at {
        Some(c) if c.page_pending => {
            let name = c
                .name
                .as_ref()
                .map(|n| n.value.trim().trim_end_matches(',').to_lowercase())
                .unwrap_or_default();
            // With no name and no page there is nothing to tell two such decisions
            // apart, and folding them together would list two authorities as one. Each
            // is its own row, keyed on the citation that opens it.
            let name = if name.is_empty() {
                format!("#{head}")
            } else {
                name
            };
            Key::CasePending(
                c.volume.value,
                data::abbreviation_key(&c.reporter.value),
                name,
            )
        }
        Some(c) => Key::Case(
            c.volume.value,
            data::abbreviation_key(&c.reporter.value),
            page_of_num(c),
        ),
        None => Key::Case(0, String::new(), 0),
    }
}

/// Fold a later member of a parallel chain into the entry the first member made.
///
/// It carries another reporter, and usually the court and year, because the
/// parenthetical sits on the last member of the chain.
fn merge_parallel(b: &mut Building, c: &CaseCite) {
    b.parallel.push(format!(
        "{} {} {}",
        c.volume.value,
        c.reporter.value.trim(),
        page_of(c)
    ));
    if let Some(head) = b.case.as_mut() {
        if head.court.is_none() {
            head.court = c.court.clone();
        }
        if head.year.is_none() {
            head.year = c.year;
        }
        if head.name.is_none() {
            head.name = c.name.clone();
        }
    }
}

/// Which listed case a short form means.
///
/// Companion cases share a volume by construction — 410 U.S. 113 and 410 U.S. 179 — so
/// volume and reporter alone are not enough. The party name decides it where the short
/// form carries one; a single candidate decides it where it does not; anything else is
/// left unattributed rather than guessed at.
fn resolve_short(candidates: &[usize], cases: &[Building], c: &CaseCite) -> Option<usize> {
    match candidates {
        [] => None,
        [only] => Some(*only),
        many => {
            // The party name, where the short form carries one.
            if let Some(name) = c.name.as_ref() {
                let key = name.value.trim().trim_end_matches(',').to_lowercase();
                if !key.is_empty() {
                    let matched: Vec<usize> = many
                        .iter()
                        .copied()
                        .filter(|i| {
                            cases[*i]
                                .case
                                .as_ref()
                                .and_then(|b| b.name.as_ref())
                                .is_some_and(|n| n.value.to_lowercase().contains(&key))
                        })
                        .collect();
                    if let [one] = matched.as_slice() {
                        return Some(*one);
                    }
                }
            }
            // Failing that, the pinpoint page: `410 U.S. at 166` is inside the opinion
            // that begins at 113 and not the one that begins at 179, so the answer is
            // the candidate with the greatest first page that does not exceed it.
            let pin = c
                .pincite
                .as_ref()?
                .parts
                .iter()
                .find_map(|p| p.first_page())?;
            let mut best: Option<(u32, usize)> = None;
            for &i in many {
                let Some(first) = cases[i].case.as_ref().and_then(|b| b.page.as_ref()) else {
                    continue;
                };
                if first.value <= pin && best.is_none_or(|(p, _)| first.value > p) {
                    best = Some((first.value, i));
                }
            }
            best.map(|(_, i)| i)
        }
    }
}

/// How a case cited only in short form is listed.
fn short_only_citation(c: &CaseCite) -> String {
    let name = c
        .name
        .as_ref()
        .map(|n| n.value.trim().trim_end_matches(',').to_string())
        .unwrap_or_default();
    let body = format!("{} {}", c.volume.value, c.reporter.value.trim());
    if name.is_empty() {
        format!("{body} (cited in short form only)")
    } else {
        format!("{name}, {body} (cited in short form only)")
    }
}

/// Build the table for one parsed document.
pub fn build(
    doc: &Document,
    parsed: &ParsedDocument,
    tables: &Tables,
    forum: Option<&Forum>,
) -> TableOfAuthorities {
    let mut cases: Vec<Building> = Vec::new();
    let mut statutes: Vec<Building> = Vec::new();
    let mut others: Vec<Building> = Vec::new();
    // Every candidate a short form could mean, so `410 U.S. at 166` is counted against
    // the right one of the companion cases that share a volume rather than the last one
    // seen. A short form that matches none of them, or more than one, is left out.
    let mut by_volume: BTreeMap<(u32, String), Vec<usize>> = BTreeMap::new();
    // The same for session laws and registers: each full citation's volume, series and
    // first page, so that `110 Stat. at 2267` is an appearance of the act that starts on
    // page 2105 of that volume, not an authority of its own.
    let mut enacted_by_volume: BTreeMap<(String, String), Vec<(u64, usize)>> = BTreeMap::new();
    // Parallel citations of one decision are one authority.
    let chains = rules::parallel_chains(doc, parsed, tables);
    // Which entry each citation stands for, so that an `Id.` can take the answer of the
    // citation before it rather than working it out again.
    let mut resolved: Vec<Option<(Group, usize)>> = vec![None; parsed.citations.len()];

    for (n, cite) in parsed.citations.iter().enumerate() {
        // The history of a decision already listed goes into its entry (see
        // [`History`]). An `Id.` after it means the decision, so it resolves to it.
        if let (CiteKind::Case(c), Some(root)) = (
            &cite.kind,
            history::history_root(doc, parsed, tables, &chains, n),
        ) {
            if let Some((Group::Cases, idx)) = resolved[root] {
                let b = &mut cases[idx];
                if chains.continues_chain(n) {
                    // A later reporter of the history decision.
                    if let Some(h) = b.history.last_mut() {
                        h.parallel.push(format!(
                            "{} {} {}",
                            c.volume.value,
                            c.reporter.value.trim(),
                            page_of(c)
                        ));
                        if h.case.court.is_none() {
                            h.case.court = c.court.clone();
                        }
                        if h.case.year.is_none() {
                            h.case.year = c.year;
                        }
                    }
                } else {
                    let prev = &parsed.citations[n - 1];
                    let phrase = doc
                        .blocks
                        .get(cite.block)
                        .and_then(|bl| bl.text.get(prev.end..cite.start))
                        .unwrap_or_default()
                        .trim()
                        .trim_start_matches(',')
                        .trim()
                        .to_string();
                    b.history.push(History {
                        phrase,
                        case: c.clone(),
                        parallel: Vec::new(),
                    });
                }
                resolved[n] = resolved[root];
                continue;
            }
        }
        let label = doc
            .blocks
            .get(cite.block)
            .map(|b| b.kind.label())
            .unwrap_or_default();
        let hit: Option<(Group, usize, Form)> = match &cite.kind {
            CiteKind::Case(c) => {
                if c.public_domain || c.database || c.neutral {
                    // Still an authority, and still belongs in the table; it just has no
                    // reporter to key on.
                    let text = format!("{} {} {}", c.volume.value, c.reporter.value, page_of(c));
                    let key = decision_key(parsed, &chains, n);
                    // 32.9 lists the full citation, and a public domain citation is written
                    // as the appendix prints it: `2011-NMSC-007` keeps its hyphens and its
                    // zeros, `2016 MT 14` takes no year in parentheses (its year is the
                    // first thing in it), and the reporters cited beside it stay beside it.
                    // Ohio sets its identifier between two reporters, so it may also be a
                    // later member of a chain.
                    let written = c.page.as_ref().and_then(|p| {
                        doc.blocks
                            .get(cite.block)
                            .and_then(|b| b.text.get(c.volume.start..p.end))
                            .map(str::to_string)
                    });
                    if c.public_domain && chains.continues_chain(n) {
                        let Some(idx) = cases.iter().position(|b| b.key == key) else {
                            continue;
                        };
                        cases[idx].parallel.push(written.unwrap_or(text));
                        Some((Group::Cases, idx, Form::Parallel))
                    } else {
                        let idx = push(
                            &mut cases,
                            key.clone(),
                            || Building {
                                key: key.clone(),
                                // Written once the chain is in, like a reporter citation's.
                                citation: if c.public_domain {
                                    String::new()
                                } else if c.database {
                                    database_citation(doc, cite, c, &text)
                                } else {
                                    case_citation(c, &text)
                                },
                                supra_name: None,
                                sort_key: sort_key_of(c, &text),
                                case: Some(c.clone()),
                                parallel: Vec::new(),
                                history: Vec::new(),
                                head: if c.public_domain {
                                    written.clone()
                                } else {
                                    None
                                },
                                locations: Vec::new(),
                                count: 0,
                                order: n,
                                appearances: Vec::new(),
                            },
                            &label,
                        );
                        Some((Group::Cases, idx, Form::Full))
                    }
                } else {
                    match (c.page.is_some() || c.page_pending, c.short_form) {
                        // A full citation: the authority itself, or another reporter for
                        // one already listed. A citation whose page is not yet assigned is
                        // one of these — it is the authority, and short forms of it resolve
                        // through the same index — and `decision_key` keys it on its name.
                        (true, false) => {
                            let key = decision_key(parsed, &chains, n);
                            let later = chains.continues_chain(n);
                            let idx = if later {
                                // A later member of a parallel chain. It adds a reporter, and
                                // usually the court and year, but it is not a second
                                // authority and not a second appearance of one.
                                match cases.iter().position(|b| b.key == key) {
                                    Some(idx) => {
                                        merge_parallel(&mut cases[idx], c);
                                        idx
                                    }
                                    None => continue,
                                }
                            } else {
                                push(
                                    &mut cases,
                                    key.clone(),
                                    || Building {
                                        key: key.clone(),
                                        citation: String::new(),
                                        supra_name: None,
                                        sort_key: String::new(),
                                        case: Some(c.clone()),
                                        parallel: Vec::new(),
                                        history: Vec::new(),
                                        head: None,
                                        locations: Vec::new(),
                                        count: 0,
                                        order: n,
                                        appearances: Vec::new(),
                                    },
                                    &label,
                                )
                            };
                            // Every reporter of the decision can carry a short form back to
                            // it: `410 U.S. at 166` and `93 S. Ct. at 709` mean the same case.
                            let norm = data::abbreviation_key(&c.reporter.value);
                            let slot = by_volume.entry((c.volume.value, norm)).or_default();
                            if !slot.contains(&idx) {
                                slot.push(idx);
                            }
                            let form = if later { Form::Parallel } else { Form::Full };
                            Some((Group::Cases, idx, form))
                        }
                        // A short form: another appearance of one already listed.
                        _ => {
                            let norm = data::abbreviation_key(&c.reporter.value);
                            let candidates = by_volume
                                .get(&(c.volume.value, norm.clone()))
                                .cloned()
                                .unwrap_or_default();
                            match resolve_short(&candidates, &cases, c) {
                                Some(idx) => {
                                    record(&mut cases[idx], &label);
                                    Some((Group::Cases, idx, Form::Short))
                                }
                                None if candidates.is_empty() => {
                                    // Cited only in short form; list it, since leaving it out
                                    // would understate what the document relies on.
                                    let name = c
                                        .name
                                        .as_ref()
                                        .map(|n| n.value.trim().to_string())
                                        .unwrap_or_default();
                                    let key =
                                        Key::CaseShort(c.volume.value, norm.clone(), name.clone());
                                    let idx = push(
                                        &mut cases,
                                        key,
                                        || Building {
                                            key: Key::CaseShort(
                                                c.volume.value,
                                                norm.clone(),
                                                name.clone(),
                                            ),
                                            citation: short_only_citation(c),
                                            supra_name: None,
                                            sort_key: sort_key_of(c, ""),
                                            case: Some(c.clone()),
                                            parallel: Vec::new(),
                                            history: Vec::new(),
                                            head: None,
                                            locations: Vec::new(),
                                            count: 0,
                                            order: n,
                                            appearances: Vec::new(),
                                        },
                                        &label,
                                    );
                                    Some((Group::Cases, idx, Form::Short))
                                }
                                // Ambiguous between companion cases: attributing it to one of
                                // them would put an authority in a place it never appears.
                                None => None,
                            }
                        }
                    }
                }
            }
            CiteKind::Statute(s) => {
                let (body, parenthetical) = statute_citation(s, tables.system());
                let text = match &parenthetical {
                    Some(p) => format!("{body} ({p})"),
                    None => body.clone(),
                };
                // ALWD 4.3(i) orders the SECONDARY sources, and its first category holds
                // uniform acts, model codes, restatements and principles. A model code is
                // not enacted law and does not belong beside 42 U.S.C. § 1983 — which is
                // the whole reason `CodeKind::Model` exists. This arm used to match on
                // `CiteKind::Statute` alone and never consult `s.kind`.
                let model = s.kind == CodeKind::Model;
                let group = if model {
                    Group::Others
                } else {
                    Group::Statutes
                };
                // And as a secondary source it is listed once, without its section:
                // 32.9(e) keeps pinpoints out of a table's full citations and lists a
                // secondary source a single time, however many of its subdivisions the
                // document cites. `Model Penal Code (A.L.I. 1962)`.
                let (text, body, sort_key) = if model {
                    let code = s.code.value.trim().to_string();
                    let text = match &parenthetical {
                        Some(p) => format!("{code} ({p})"),
                        None => code.clone(),
                    };
                    let key = text.to_lowercase();
                    (text, code, key)
                } else {
                    (text, body, statute_sort_key(s, tables))
                };
                let idx = push(
                    if group == Group::Others {
                        &mut others
                    } else {
                        &mut statutes
                    },
                    Key::Statute(text.clone()),
                    || Building {
                        key: Key::Statute(text.clone()),
                        citation: text.clone(),
                        supra_name: Some(body.clone()),
                        sort_key: sort_key.clone(),
                        case: None,
                        parallel: Vec::new(),
                        history: Vec::new(),
                        head: None,
                        locations: Vec::new(),
                        count: 0,
                        order: n,
                        appearances: Vec::new(),
                    },
                    &label,
                );
                Some((group, idx, Form::Full))
            }
            CiteKind::Url(u) => {
                let text = u.url.value.trim().to_string();
                let idx = push(
                    &mut others,
                    Key::Url(text.clone()),
                    || Building {
                        key: Key::Url(text.clone()),
                        citation: text.clone(),
                        supra_name: None,
                        sort_key: text.to_lowercase(),
                        case: None,
                        parallel: Vec::new(),
                        history: Vec::new(),
                        head: None,
                        locations: Vec::new(),
                        count: 0,
                        order: n,
                        appearances: Vec::new(),
                    },
                    &label,
                );
                Some((Group::Others, idx, Form::Full))
            }
            CiteKind::Secondary(s) => 'secondary: {
                let lead = s
                    .lead
                    .as_ref()
                    .map(|l| l.value.trim().trim_end_matches(',').to_string())
                    .unwrap_or_default();
                // ALWD 4.3(b)(2) lists session laws with the statutes and 4.3(f)(1) the
                // Federal Register with the regulations, and 32.9(c) counts both as
                // enacted law; the shape a book shares with them is no reason to list
                // them as secondary authority.
                let enacted = s.source.is_enacted();
                let (text, sort_key, key) = if enacted {
                    let text = enacted_citation(doc, cite, s);
                    // One document is one entry, cited with its title or without:
                    // keyed on where it is, `75 Fed. Reg. 60076`, and listed in that
                    // order.
                    let place = match (&s.volume, &s.periodical, &s.page) {
                        (Some(v), Some(p), Some(pg)) => format!(
                            "{} {} {}",
                            v.value.trim(),
                            data::abbreviation_key(&p.value),
                            pg.value.trim()
                        ),
                        _ => text.clone(),
                    };
                    let rank = match s.source {
                        SourceKind::Register => enacted_rank::REGISTER,
                        _ => enacted_rank::SESSION_LAW,
                    };
                    let sort_key = match s.source {
                        SourceKind::Register => format!("{rank} {}", natural(&place)),
                        _ => format!("{rank} {}", natural(&text)),
                    };
                    (text, sort_key, place)
                } else {
                    let key = lead.to_lowercase();
                    (lead.clone(), key, lead.clone())
                };
                if text.is_empty() {
                    break 'secondary None;
                }
                // The short form of a session law or a register names the page with
                // `at` — `110 Stat. at 2267`, `90 Fed. Reg. at 10513` — and is another
                // appearance of the full citation whose pages it falls in.
                let short = enacted
                    && (s.pincite.as_ref().is_some_and(|p| p.used_at)
                        || s.page.is_some()
                            && doc
                                .blocks
                                .get(cite.block)
                                .is_some_and(|b| extract::block_text_has_at(&b.text, s)));
                let place_key = match (&s.volume, &s.periodical) {
                    (Some(v), Some(p)) => {
                        Some((v.value.trim().to_string(), data::abbreviation_key(&p.value)))
                    }
                    _ => None,
                };
                let page_of = |s: &SecondaryCite| {
                    let raw = s
                        .page
                        .as_ref()
                        .map(|p| p.value.as_str())
                        .or_else(|| s.pincite.as_ref().map(|p| p.raw.as_str()))?;
                    let digits: String = raw
                        .chars()
                        .take_while(|c| c.is_ascii_digit() || *c == ',')
                        .filter(char::is_ascii_digit)
                        .collect();
                    digits.parse::<u64>().ok()
                };
                if short {
                    let found = place_key
                        .as_ref()
                        .and_then(|k| enacted_by_volume.get(k))
                        .zip(page_of(s))
                        .and_then(|(starts, page)| {
                            starts
                                .iter()
                                .filter(|(first, _)| *first <= page)
                                .max_by_key(|(first, _)| *first)
                                .map(|&(_, idx)| idx)
                        });
                    if let Some(idx) = found {
                        record(&mut statutes[idx], &label);
                        break 'secondary Some((Group::Statutes, idx, Form::Short));
                    }
                }
                let group = if enacted {
                    Group::Statutes
                } else {
                    Group::Others
                };
                let idx = push(
                    if group == Group::Statutes {
                        &mut statutes
                    } else {
                        &mut others
                    },
                    Key::Secondary(key.clone()),
                    || Building {
                        key: Key::Secondary(key.clone()),
                        citation: text.clone(),
                        // A `supra` names the act or document, not its volume and page.
                        supra_name: (enacted && !lead.is_empty()).then(|| lead.clone()),
                        sort_key: sort_key.clone(),
                        case: None,
                        parallel: Vec::new(),
                        history: Vec::new(),
                        head: None,
                        locations: Vec::new(),
                        count: 0,
                        order: n,
                        appearances: Vec::new(),
                    },
                    &label,
                );
                if enacted && !short {
                    if let (Some(k), Some(first)) = (place_key, page_of(s)) {
                        let slot = enacted_by_volume.entry(k).or_default();
                        if !slot.iter().any(|&(_, i)| i == idx) {
                            slot.push((first, idx));
                        }
                    }
                }
                // Cited only in short form, it is listed by what it gives.
                Some((group, idx, if short { Form::Short } else { Form::Full }))
            }
            // `Id.` and `supra` point at an authority already listed through the
            // citation they stand for. They are not counted — that would double-count
            // — but they are traced to it, so a reader can see what each one means.
            CiteKind::Id(_) => id_target(doc, parsed, n, &resolved).map(|(g, i)| (g, i, Form::Id)),
            CiteKind::Supra(s) => {
                let lists = [&cases, &statutes, &others];
                supra_target(doc, parsed, n, s, &resolved, |g, i| &lists[g as usize][i])
                    .map(|(g, i)| (g, i, Form::Supra))
            }
        };
        // `Id. § 1985` after `42 U.S.C. § 1983` is another section, and 32.9(c) lumps
        // the subsections of one section together, never two sections.
        let hit = match (hit, &cite.kind) {
            (Some((Group::Statutes, _, Form::Id)), CiteKind::Id(id)) => {
                match id_section(parsed, doc, n, id) {
                    Some(s) => {
                        let (body, parenthetical) = statute_citation(&s, tables.system());
                        let text = match &parenthetical {
                            Some(p) => format!("{body} ({p})"),
                            None => body.clone(),
                        };
                        let idx = push(
                            &mut statutes,
                            Key::Statute(text.clone()),
                            || Building {
                                key: Key::Statute(text.clone()),
                                citation: text.clone(),
                                supra_name: Some(body.clone()),
                                sort_key: statute_sort_key(&s, tables),
                                case: None,
                                parallel: Vec::new(),
                                history: Vec::new(),
                                head: None,
                                locations: Vec::new(),
                                count: 0,
                                order: n,
                                appearances: Vec::new(),
                            },
                            &label,
                        );
                        Some((Group::Statutes, idx, Form::Id))
                    }
                    None => hit,
                }
            }
            _ => hit,
        };
        if let Some((group, idx, form)) = hit {
            resolved[n] = Some((group, idx));
            let list = match group {
                Group::Cases => &mut cases,
                Group::Statutes => &mut statutes,
                Group::Others => &mut others,
            };
            let entry = &mut list[idx];
            // An `Id.` or `supra` is not counted, but the paragraph it stands in is one
            // where the authority is cited: a table that leaves it out sends the reader
            // past a page that relies on it.
            if matches!(form, Form::Id | Form::Supra)
                && !label.is_empty()
                && entry.locations.last().is_none_or(|l| *l != label)
            {
                entry.locations.push(label.clone());
            }
            entry.appearances.push(Appearance { citation: n, form });
        }
    }

    let finish = |title: &'static str, mut built: Vec<Building>| -> Section {
        // The display citation can only be written once the whole parallel chain is in,
        // and it is what the table is alphabetised on, so it is filled in before the
        // sort rather than after it.
        for b in &mut built {
            if b.citation.is_empty() {
                if let Some(c) = &b.case {
                    // The decision's own reporter first, then the parallel ones in the
                    // order they were cited.
                    let mut body = b.head.clone().unwrap_or_else(|| {
                        format!(
                            "{} {} {}",
                            c.volume.value,
                            c.reporter.value.trim(),
                            page_of(c)
                        )
                    });
                    for extra in &b.parallel {
                        body.push_str(", ");
                        body.push_str(extra);
                    }
                    b.citation = case_citation(c, &body);
                    b.sort_key = sort_key_of(c, "");
                }
            }
            // A decision cited twice with the same history lists it once.
            let mut seen = Vec::new();
            for h in &b.history {
                let text = h.render();
                if !seen.contains(&text) {
                    b.citation.push_str(", ");
                    b.citation.push_str(&text);
                    seen.push(text);
                }
            }
        }
        built.sort_by(|a, b| a.sort_key.cmp(&b.sort_key).then(a.order.cmp(&b.order)));
        Section {
            title,
            entries: built
                .into_iter()
                .map(|b| {
                    let graded = forum.and_then(|f| {
                        let c = b.case.as_ref()?;
                        let court = tables.court_of_case(c)?;
                        let verdict = authority::classify(f, &court);
                        let links = authority::chain(f, &court, &verdict, tables);
                        Some((verdict, links))
                    });
                    let (authority, chain) = match graded {
                        Some((a, c)) => (Some(a), c),
                        None => (None, Vec::new()),
                    };
                    Entry {
                        citation: b.citation,
                        sort_key: b.sort_key,
                        authority,
                        chain,
                        locations: dedup_in_order(b.locations),
                        count: b.count,
                        appearances: b.appearances,
                    }
                })
                .collect(),
        }
    };

    TableOfAuthorities {
        path: doc.display_path(),
        forum: forum.map(|f| f.abbrev.clone()),
        sections: vec![
            finish("Cases", cases),
            finish("Statutes and Regulations", statutes),
            finish("Other Authorities", others),
        ],
    }
}

/// What an `Id.` stands for: whatever the authority before it stands for.
///
/// The antecedent is the one the `id-*` rules find, and where they would report the
/// `Id.` as ambiguous — after a string citation, which could mean any of its members —
/// it is left untraced rather than guessed at.
fn id_target(
    doc: &Document,
    parsed: &ParsedDocument,
    n: usize,
    resolved: &[Option<(Group, usize)>],
) -> Option<(Group, usize)> {
    use crate::rules::shortform::{self, IdAntecedent};
    match shortform::id_antecedent(&doc.blocks, &parsed.citations, &parsed.group_sizes, n) {
        IdAntecedent::At(p) => resolved[p],
        IdAntecedent::None | IdAntecedent::Unread | IdAntecedent::Ambiguous { .. } => None,
    }
}

/// The section an `Id.` names when it changes the section of the statute it stands for:
/// `Id. § 1985` after `42 U.S.C. § 1983` is 42 U.S.C. § 1985. `None` for an `Id.` that
/// names no section, or the same one — and a subsection is the same one: `id. § 254(c)`
/// after `47 U.S.C. § 254(b)–(e)`, or after `id. § 254(b)`, still means § 254.
fn id_section(
    parsed: &ParsedDocument,
    doc: &Document,
    n: usize,
    id: &IdCite,
) -> Option<StatuteCite> {
    use crate::rules::shortform::{self, IdAntecedent};
    let section = named_section(parsed, doc, n, id)?;
    // Back through any `Id.` before it, to the statute itself, noting the nearest that
    // names a section of its own: that, not the statute's, is the one this one changes.
    let mut at = n;
    let mut current = None;
    let statute = loop {
        let IdAntecedent::At(p) =
            shortform::id_antecedent(&doc.blocks, &parsed.citations, &parsed.group_sizes, at)
        else {
            return None;
        };
        match &parsed.citations[p].kind {
            CiteKind::Id(earlier) => {
                if current.is_none() {
                    current = named_section(parsed, doc, p, earlier);
                }
                at = p;
            }
            CiteKind::Statute(s) => break s,
            _ => return None,
        }
    };
    let current = current.unwrap_or_else(|| statute.number.value.trim());
    // `§§ 1631 and 1641` is two sections, and an `Id. § 1641(c)` after it is one of them.
    let base = |s: &str| s.split('(').next().unwrap_or(s).trim().to_string();
    let same = current
        .split([',', ';', '&'])
        .flat_map(|part| part.split(" and "))
        .any(|part| base(part) == base(section));
    if statute.kind == CodeKind::Model || same {
        return None;
    }
    let mut s = statute.clone();
    s.number.value = section.to_string();
    s.multiple = false;
    s.open_ended = false;
    Some(s)
}

/// The section written after an `Id.`: `254(c)` in `id. § 254(c)`.
fn named_section<'a>(
    parsed: &ParsedDocument,
    doc: &'a Document,
    n: usize,
    id: &'a IdCite,
) -> Option<&'a str> {
    // The parser reads a page after `Id.` as its pinpoint, and leaves a section sign in
    // the text that follows.
    let cite = &parsed.citations[n];
    let after = match &id.pincite {
        Some(p) => p.raw.as_str(),
        None => doc
            .blocks
            .get(cite.block)
            .and_then(|b| b.text.get(cite.end..))
            .unwrap_or_default(),
    };
    Some(
        regex!(r"^\s*§\s*([0-9][0-9A-Za-z\-:()]*(?:\.[0-9][0-9A-Za-z\-:()]*)*)")
            .captures(after)?
            .get(1)?
            .as_str(),
    )
}

/// What a `supra` stands for.
///
/// `Posner, supra note 4, at 12` names its source, and it means the most recent earlier
/// authority that answers to that name. `42 U.S.C. § 1983, supra` names nothing and
/// means the citation it follows. A `supra` naming nothing that follows nothing —
/// `see discussion supra` — is a reference to the document itself, and `infra` points
/// forward to something not yet cited; neither is traced.
fn supra_target<'a>(
    doc: &Document,
    parsed: &ParsedDocument,
    n: usize,
    s: &SupraCite,
    resolved: &[Option<(Group, usize)>],
    entry: impl Fn(Group, usize) -> &'a Building,
) -> Option<(Group, usize)> {
    if s.keyword.value.eq_ignore_ascii_case("infra") {
        return None;
    }
    let cite = &parsed.citations[n];
    let Some(name) = s.name.as_ref() else {
        let (p, prev) = parsed.citations[..n]
            .iter()
            .enumerate()
            .rev()
            .find(|(_, c)| c.block == cite.block)?;
        let text = doc.blocks.get(cite.block).map(|b| b.text.as_str())?;
        let between = text.get(prev.end.min(cite.start)..cite.start)?;
        return if between.trim().trim_end_matches(',').is_empty() {
            resolved[p]
        } else {
            None
        };
    };
    let wanted = name.value.trim().trim_end_matches(',').to_lowercase();
    if wanted.is_empty() {
        return None;
    }
    (0..n)
        .rev()
        .filter_map(|p| resolved[p])
        .find(|&(g, i)| answers_to(entry(g, i), &wanted))
}

/// Whether an entry is the one a `supra` naming `wanted` (lower-cased) refers to.
fn answers_to(b: &Building, wanted: &str) -> bool {
    if let Some(name) = b.case.as_ref().and_then(|c| c.name.as_ref()) {
        return shortform::short_names(&name.value)
            .iter()
            .any(|s| s.chars().flat_map(char::to_lowercase).eq(wanted.chars()))
            || answers_to_text(&name.value.to_lowercase(), wanted);
    }
    let named = b.supra_name.as_deref().unwrap_or(&b.citation);
    answers_to_text(&named.to_lowercase(), wanted)
}

/// Whether `wanted` appears in `text` as whole words, not as part of a longer one:
/// `Roe, supra` names `Doe v. Roe` and not `Monroe v. Pape`. Both lower-cased.
fn answers_to_text(text: &str, wanted: &str) -> bool {
    let word = |c: Option<char>| c.is_some_and(char::is_alphanumeric);
    text.match_indices(wanted).any(|(at, m)| {
        !word(text[..at].chars().next_back()) && !word(text[at + m.len()..].chars().next())
    })
}

/// Add a citation to the group, creating the entry the first time.
fn push(into: &mut Vec<Building>, key: Key, make: impl FnOnce() -> Building, label: &str) -> usize {
    if let Some(idx) = into.iter().position(|b| b.key == key) {
        record(&mut into[idx], label);
        return idx;
    }
    let mut b = make();
    record(&mut b, label);
    into.push(b);
    into.len() - 1
}

fn record(b: &mut Building, label: &str) {
    b.count += 1;
    // Citations arrive in document order, so a location repeating is nearly always the
    // one just recorded; the rest are folded by `dedup_in_order` when the entry is
    // finished. Checking every earlier location here made an authority cited on every
    // line of a long document quadratic in its own count.
    if !label.is_empty() && b.locations.last().is_none_or(|l| l != label) {
        b.locations.push(label.to_string());
    }
}

/// The first occurrence of each, in order.
fn dedup_in_order(labels: Vec<String>) -> Vec<String> {
    let mut seen = HashSet::with_capacity(labels.len());
    labels
        .into_iter()
        .filter(|l| seen.insert(l.clone()))
        .collect()
}

fn page_of(c: &CaseCite) -> String {
    if c.page_pending {
        // The citation is reproduced as the writer must write it until the bound volume
        // exists; printing nothing would give `570 U. S.`, which is not a citation.
        return "___".to_string();
    }
    c.page
        .as_ref()
        .map(|p| p.value.to_string())
        .unwrap_or_default()
}

fn page_of_num(c: &CaseCite) -> u32 {
    c.page.as_ref().map(|p| p.value).unwrap_or(0)
}

/// A case in full citation form, without pincite or signal.
fn case_citation(c: &CaseCite, prebuilt: &str) -> String {
    use std::fmt::Write as _;

    let body = if prebuilt.is_empty() {
        format!(
            "{} {} {}",
            c.volume.value,
            c.reporter.value.trim(),
            page_of(c)
        )
    } else {
        prebuilt.to_string()
    };
    let mut out = String::new();
    if let Some(name) = &c.name {
        out.push_str(name.value.trim().trim_end_matches(','));
        out.push_str(", ");
    }
    out.push_str(body.trim());
    let court = c.court.as_ref().map(|s| s.value.trim()).unwrap_or("");
    // A public domain citation's year is the first thing in it (19.11); a parenthetical
    // is printed only where the writer gave one.
    let year = c
        .year
        .as_ref()
        .filter(|_| !(c.public_domain && c.paren.is_none()))
        .map(|y| y.value.to_string())
        .unwrap_or_default();
    match (court.is_empty(), year.is_empty()) {
        (true, true) => {}
        (true, false) => _ = write!(out, " ({year})"),
        (false, true) => _ = write!(out, " ({court})"),
        (false, false) => _ = write!(out, " ({court} {year})"),
    }
    out
}

/// A decision cited to a database, as the table lists it. ALWD 19.14(b)'s full citation
/// carries the docket number and the exact date — `Agran v. City of New York, No. 95 Civ.
/// 2170, 1997 WL 107452 (S.D.N.Y. Mar. 11, 1997)` — because the database number is not a
/// reporter and the year alone does not date an unreported decision. Only the star-page
/// pinpoint goes.
fn database_citation(doc: &Document, cite: &Citation, c: &CaseCite, body: &str) -> String {
    use std::fmt::Write as _;

    let text = doc
        .blocks
        .get(cite.block)
        .map(|b| b.text.as_str())
        .unwrap_or_default();
    let mut out = String::new();
    if let Some(name) = &c.name {
        out.push_str(name.value.trim().trim_end_matches(','));
        out.push_str(", ");
        // The docket number stands between the name and the database number.
        let docket = text
            .get(name.end..c.volume.start)
            .unwrap_or_default()
            .trim()
            .trim_matches(',')
            .trim();
        if docket.starts_with("No") && !docket.contains(['(', ')', ';']) {
            out.push_str(&docket.split_whitespace().collect::<Vec<_>>().join(" "));
            out.push_str(", ");
        }
    }
    out.push_str(body.trim());
    match c
        .paren
        .as_ref()
        .map(|p| p.value.split_whitespace().collect::<Vec<_>>().join(" "))
    {
        Some(p) if !p.is_empty() => _ = write!(out, " ({p})"),
        _ => return case_citation(c, body),
    }
    out
}

/// A table of authorities alphabetises cases by name, and the nameless by citation.
fn sort_key_of(c: &CaseCite, prebuilt: &str) -> String {
    match &c.name {
        Some(n) => n.value.trim().trim_start_matches("In re ").to_lowercase(),
        None if !prebuilt.is_empty() => prebuilt.to_lowercase(),
        None => format!(
            "{:0>6} {} {:0>6}",
            c.volume.value,
            data::abbreviation_key(&c.reporter.value),
            page_of_num(c)
        ),
    }
}

/// A statute as the table lists it: the code and section, and apart from them the
/// parenthetical that follows them, without its parentheses.
///
/// Apart because a `supra` is matched against the code and section alone: the
/// parenthetical names a publisher, and West, McKinney and Deering are surnames as well
/// (see [`Building::supra_name`]).
fn statute_citation(s: &StatuteCite, system: System) -> (String, Option<String>) {
    use std::fmt::Write as _;

    // The Model Rules of Professional Conduct are pinpointed with `r.` and the Model
    // Code of Professional Responsibility with `EC` or `DR` (ALWD 30.5(a)); a source that
    // uses a prefix instead of the section symbol is reproduced with it.
    // Illinois cites by act and section with no symbol at all: `720 Ill. Comp. Stat.
    // 5/12-3`.
    let symbol = match s.pinpoint_prefix.as_ref() {
        Some(prefix) => prefix.value.trim(),
        None if s.act_section => "",
        None if s.multiple => "§§",
        None => "§",
    };
    // The title number, where the code has one, and the chapter, title or article where
    // it addresses its sections through one instead: `42 U.S.C. § 1983`, but
    // `Mass. Gen. Laws ch. 272, § 53`.
    let mut out = String::new();
    if let Some(title) = &s.title {
        let _ = write!(out, "{} ", title.value);
    }
    out.push_str(s.code.value.trim());
    out.push(' ');
    if let Some(div) = &s.divider {
        let _ = write!(
            out,
            "{} {}, ",
            div.word.value.trim(),
            div.number.value.trim()
        );
    }
    if !symbol.is_empty() {
        out.push_str(symbol);
        out.push(' ');
    }
    out.push_str(s.number.value.trim());
    if s.open_ended {
        out.push_str(" et seq.");
    }
    // The publication parenthetical as written, not its year alone. ALWD 21.2(f) and
    // Appendix 1 give an annotated code its publisher, `Mass. Gen. Laws Ann. ch. 272,
    // § 53 (West 2026)`, and 30.3(a) gives a model code its promulgator, `Model Penal
    // Code § 250.2 (A.L.I. 1962)`; printing `(2026)` and `(1962)` listed citations the
    // document never made and the manual would mark wrong. It also folded `(West 2026)`
    // and `(LexisNexis 2026)` — two publications — into one entry that described neither.
    //
    // A run of white space is one space, so that `(West 2026)` typed once with a
    // non-breaking space, a tab or a soft line break is the same entry and not a second
    // that looks identical. A zero-width space is not white space and is kept.
    //
    // Under the McGill Guide's tables, the year alone, as before. McGill has its own form
    // for an American code, and nothing here was checked against it.
    let parenthetical = match system {
        System::Us => s
            .publication
            .as_ref()
            .map(|p| p.value.split_whitespace().collect::<Vec<_>>().join(" "))
            .filter(|p| !p.is_empty()),
        System::Ca => s.year.as_ref().map(|y| y.value.to_string()),
    };
    (out, parenthetical)
}

/// Where an entry of the combined "Statutes and Regulations" heading stands. ALWD 32.9(c)
/// puts statutes before regulations; 4.3(b) puts codified federal statutes before
/// uncodified ones, and both before the states' codes, "alphabetically by state".
mod enacted_rank {
    pub const CODIFIED_FEDERAL: u8 = 0;
    pub const SESSION_LAW: u8 = 1;
    pub const STATE: u8 = 2;
    pub const OTHER: u8 = 3;
    pub const REGULATION: u8 = 4;
    pub const REGISTER: u8 = 5;
}

/// Statutes sort by kind, then by state, code, title and section — 32.9(c)'s "numerical
/// order", in which § 206 comes before § 1132 and § 2000e-2 before § 12101.
fn statute_sort_key(s: &StatuteCite, tables: &Tables) -> String {
    let (rank, state) = match s.kind {
        CodeKind::Usc => (enacted_rank::CODIFIED_FEDERAL, String::new()),
        CodeKind::Cfr => (enacted_rank::REGULATION, String::new()),
        // By the state's name: Maine (Me.) before Maryland (Md.) before Massachusetts
        // (Mass.).
        CodeKind::State => (
            enacted_rank::STATE,
            tables
                .code(&s.code.value)
                .map(|c| c.jurisdiction.to_lowercase())
                .unwrap_or_default(),
        ),
        CodeKind::Model | CodeKind::Other => (enacted_rank::OTHER, String::new()),
    };
    // A code with no title number sorts as title zero, which puts every section of it
    // together and in section order — the same thing the number does for the codes that
    // have one.
    format!(
        "{rank} {state} {} {:0>10} {} {}",
        data::abbreviation_key(&s.code.value),
        s.title.as_ref().map_or(0, |t| t.value),
        natural(s.divider.as_ref().map_or("", |d| d.number.value.trim())),
        natural(s.number.value.trim())
    )
}

/// A key that sorts numbers by value: every run of digits is padded to one width, so
/// `206(a)(1)(C)` comes before `1132(a)(1)(B)` and `2.9` before `10.1`, which as text
/// they would not.
fn natural(s: &str) -> String {
    use std::fmt::Write as _;

    let mut out = String::with_capacity(s.len() + 16);
    let mut digits = String::new();
    for c in s.chars().chain(iter::once('\0')) {
        if c.is_ascii_digit() {
            digits.push(c);
            continue;
        }
        if !digits.is_empty() {
            let _ = write!(out, "{:0>10}", digits.trim_start_matches('0'));
            digits.clear();
        }
        if c != '\0' {
            out.extend(c.to_lowercase());
        }
    }
    out
}

/// A session law or a Federal Register document as the table lists it: the citation as
/// the document gives it, without its pinpoints — the page after the first, and the
/// section of an act (`§ 201`) — and with the date parenthetical that follows it. ALWD
/// 32.9(c) lists enacted law in "full citation format" without pinpoints; the name alone,
/// which is what was listed, is neither, and folded every Federal Register `Notice` into
/// one entry.
fn enacted_citation(doc: &Document, cite: &Citation, s: &SecondaryCite) -> String {
    let Some(text) = doc.blocks.get(cite.block).map(|b| b.text.as_str()) else {
        return String::new();
    };
    let (start, end) = (cite.start.min(text.len()), cite.end.min(text.len()));
    let mut out = String::new();
    let mut at = start;
    if let Some(p) = &s.pincite {
        // Set off by a comma and a space: `34,538` is a page written with a thousands
        // separator, not a page and a pinpoint.
        let set_off = regex!(r",\s+$").is_match(text.get(start..p.start).unwrap_or(""));
        if set_off && (start..=end).contains(&p.start) && p.end <= end {
            // The comma before the pinpoint goes with it.
            out.push_str(text[start..p.start].trim_end().trim_end_matches(','));
            at = p.end;
        }
    }
    out.push_str(&text[at..end]);
    let mut out = regex!(r",\s*§§?\s*[^,()]+,")
        .replace_all(&out, ",")
        .into_owned();
    if !out.trim_end().ends_with(')') {
        // The date parenthetical the scanner left outside the citation, after any pinpoint.
        if let Some(m) = regex!(r"^(?:,\s*[\d–\-]+)*\s*(\([^()]*\b\d{4}\))").captures(&text[end..])
        {
            out.push(' ');
            out.push_str(&m[1]);
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;
    use crate::source::plain;
    use crate::{Host, Linter};

    fn table_for(config: &str, text: &str) -> TableOfAuthorities {
        let mut cfg = Config::parse_str(config, None).expect("config");
        cfg.options.current_year = Some(2026);
        let doc = plain::parse(text, None);
        Linter::new(cfg, Host::in_year(2026)).table_of_authorities(&doc)
    }

    fn cases(t: &TableOfAuthorities) -> &Vec<Entry> {
        &t.sections
            .iter()
            .find(|s| s.title == "Cases")
            .unwrap()
            .entries
    }

    /// A name the lint stands down on — before a docket number, written year first — is
    /// the case's all the same, and the table lists it as `--citations` does.
    #[test]
    fn a_case_named_in_a_style_the_lint_leaves_alone_is_listed_by_its_name() {
        let t = table_for(
            "",
            "See Agran v. City of New York, No. 95 Civ. 2170 (JFK), 1997 WL 107452 \
             (S.D.N.Y. Mar. 11, 1997).",
        );
        let c = cases(&t);
        assert_eq!(c.len(), 1, "{c:?}");
        assert!(
            c[0].citation.starts_with("Agran v. City of New York"),
            "{c:?}"
        );
    }

    /// ALWD 32.9 lists a case in its full citation form, which 19.8 and 19.9 say carries
    /// its history; the decision the history points at is not an authority of its own.
    #[test]
    fn history_is_part_of_the_entry_and_not_an_authority_of_its_own() {
        let t = table_for(
            "",
            "See Smith v. Jones, 100 F.3d 200, 205 (2d Cir. 1996), aff’d, 520 U.S. 300 (1997).\n\n\
             Adams v. Baker, 50 F.4th 10, 12 (1st Cir. 2022), cert. denied, 143 S. Ct. 1000 \
             (2023).\n\n\
             Clark v. Dole, 600 F. Supp. 2d 1, 5 (D.D.C. 2009), rev’d sub nom. Clark v. \
             Evans, 610 F.3d 2 (D.C. Cir. 2010).\n\n\
             See Doe v. Roe, 101 F.3d 300 (2d Cir. 1996), aff’g 900 F. Supp. 1 (S.D.N.Y. \
             1995).\n\n\
             Stanford Daily v. Zurcher, 353 F. Supp. 124 (N.D. Cal. 1972), aff’d, 550 F.2d \
             464 (9th Cir. 1977), rev’d sub nom. Zurcher v. Stanford Daily, 436 U.S. 547 \
             (1978).\n\n\
             Id. at 127.\n",
        );
        let c: Vec<&str> = cases(&t).iter().map(|e| e.citation.as_str()).collect();
        assert_eq!(
            c,
            [
                "Adams v. Baker, 50 F.4th 10 (1st Cir. 2022), cert. denied, 143 S. Ct. 1000 (2023)",
                "Clark v. Dole, 600 F. Supp. 2d 1 (D.D.C. 2009), rev’d sub nom. Clark v. Evans, \
                 610 F.3d 2 (D.C. Cir. 2010)",
                "Doe v. Roe, 101 F.3d 300 (2d Cir. 1996), aff’g 900 F. Supp. 1 (S.D.N.Y. 1995)",
                "Smith v. Jones, 100 F.3d 200 (2d Cir. 1996), aff’d, 520 U.S. 300 (1997)",
                "Stanford Daily v. Zurcher, 353 F. Supp. 124 (N.D. Cal. 1972), aff’d, 550 F.2d \
                 464 (9th Cir. 1977), rev’d sub nom. Zurcher v. Stanford Daily, 436 U.S. 547 \
                 (1978)",
            ]
        );
        // The `Id.` after a citation with history means the decision, not its history.
        let stanford = &cases(&t)[4];
        assert!(
            stanford.appearances.iter().any(|a| a.form == Form::Id),
            "{stanford:?}"
        );
    }

    fn listed<'a>(t: &'a TableOfAuthorities, title: &str) -> Vec<&'a str> {
        t.sections
            .iter()
            .find(|s| s.title == title)
            .unwrap()
            .entries
            .iter()
            .map(|e| e.citation.as_str())
            .collect()
    }

    /// 32.9(c): statutes before regulations, each set out in numerical order — § 206 of a
    /// title before its § 1132, though as text `1132` sorts first — and 4.3(b): federal
    /// before state, and the states in the alphabetical order of their names.
    #[test]
    fn enacted_law_is_in_numerical_order_statutes_first() {
        let t = table_for(
            "",
            "See 40 C.F.R. § 52.21 (2020).\n\n\
             See Mass. Gen. Laws ch. 265, § 1 (2020).\n\n\
             See Me. Stat. tit. 17-A, § 201 (2020).\n\n\
             See 42 U.S.C. § 12101(a)(1).\n\n\
             See 42 U.S.C. § 2000e-2(a)(1).\n\n\
             See 29 U.S.C. § 1132(a)(1)(B) and 29 U.S.C. § 206(a)(1)(C).\n\n\
             See Initiation of Antidumping and Countervailing Duty Administrative Reviews, \
             75 Fed. Reg. 60076, 60078 (Sep. 29, 2010).\n\n\
             See Families First Coronavirus Response Act, Pub. L. No. 116-127, 134 Stat. \
             178, 195–96 (2020).\n",
        );
        assert_eq!(
            listed(&t, "Statutes and Regulations"),
            [
                "29 U.S.C. § 206(a)(1)(C)",
                "29 U.S.C. § 1132(a)(1)(B)",
                "42 U.S.C. § 2000e-2(a)(1)",
                "42 U.S.C. § 12101(a)(1)",
                "Families First Coronavirus Response Act, Pub. L. No. 116-127, 134 Stat. 178 \
                 (2020)",
                "Me. Stat. tit. 17-A, § 201 (2020)",
                "Mass. Gen. Laws ch. 265, § 1 (2020)",
                "40 C.F.R. § 52.21 (2020)",
                "Initiation of Antidumping and Countervailing Duty Administrative Reviews, 75 \
                 Fed. Reg. 60076 (Sep. 29, 2010)",
            ]
        );
    }

    /// A register's short form, `87 Fed. Reg. at 24,685`, is another appearance of the
    /// document whose pages it falls in, not an authority of its own; one that falls in
    /// none of them is listed as given.
    #[test]
    fn a_register_short_form_is_an_appearance_of_its_document() {
        let t = table_for(
            "",
            "See 87 Fed. Reg. 24,238 (Apr. 25, 2022).\n\n\
             See 87 Fed. Reg. at 24,685.\n\n\
             See 99 Fed. Reg. at 5.\n",
        );
        assert_eq!(
            listed(&t, "Statutes and Regulations"),
            ["87 Fed. Reg. 24,238 (Apr. 25, 2022)", "99 Fed. Reg. at 5"]
        );
        let entry = &t
            .sections
            .iter()
            .find(|s| s.title == "Statutes and Regulations")
            .unwrap()
            .entries[0];
        assert_eq!(entry.locations, ["paragraph 1", "paragraph 2"]);
        assert_eq!(
            entry.appearances.iter().map(|a| a.form).collect::<Vec<_>>(),
            [Form::Full, Form::Short]
        );
    }

    /// 32.9(e): a secondary source is listed once, without a pinpoint.
    #[test]
    fn a_model_code_is_listed_once_without_its_sections() {
        let t = table_for(
            "",
            "See Model Penal Code § 250.2(1)(a) (A.L.I. 1962). See Model Penal Code § 2.02 \
             (A.L.I. 1962).\n",
        );
        assert_eq!(
            listed(&t, "Other Authorities"),
            ["Model Penal Code (A.L.I. 1962)"]
        );
    }

    /// The paragraph an `Id.` stands in is one where the authority is cited, and `Id. §
    /// 1985` is another section.
    #[test]
    fn an_id_is_located_and_a_new_section_is_its_own_entry() {
        let t = table_for(
            "",
            "See Roe v. Wade, 410 U.S. 113, 120 (1973).\n\nId. at 125.\n\n\
             See 42 U.S.C. § 1983.\n\nId.\n\nId. § 1985.\n",
        );
        assert_eq!(cases(&t)[0].locations, ["paragraph 1", "paragraph 2"]);
        assert_eq!(cases(&t)[0].count, 1);
        assert_eq!(
            listed(&t, "Statutes and Regulations"),
            ["42 U.S.C. § 1983", "42 U.S.C. § 1985"]
        );
    }

    /// A subsection is not another section: a run of `id. § 254(c)` after `47 U.S.C.
    /// § 254(b)-(e)` all mean § 254, and an `Id.` changing the section of an `Id.` that
    /// changed it is measured against that one.
    #[test]
    fn an_id_naming_a_subsection_is_the_same_entry() {
        let t = table_for(
            "",
            "The principles, 47 U.S.C. \u{a7}254(b)-(e); the factors, id. \u{a7}254(c); who \
             pays, id. \u{a7}254(d).\n\n\
             See 50 U.S.C. \u{a7} 1641. Id. \u{a7} 1641(c). See id. \u{a7} 1651(a). Id. \
             \u{a7} 1651(b).\n",
        );
        assert_eq!(
            listed(&t, "Statutes and Regulations"),
            [
                "47 U.S.C. \u{a7} 254(b)-(e)",
                "50 U.S.C. \u{a7} 1641",
                "50 U.S.C. \u{a7} 1651(a)"
            ]
        );
    }

    /// Prose between a citation and its `Id.` — a time of day, a section named in a
    /// sentence, a parenthetical aside with a year in it — is not an authority recite
    /// failed to read, so the `Id.` is still located.
    #[test]
    fn an_id_after_prose_that_looks_cited_is_still_located() {
        for between in [
            "The hearing began at 10:30 that morning.",
            "He sued under \u{a7} 1983 there.",
            "Nothing happened (after the trial ended in 1989).",
        ] {
            let t = table_for(
                "",
                &format!("Roe v. Wade, 410 U.S. 113 (1973).\n\n{between}\n\nId. at 15.\n"),
            );
            assert_eq!(
                cases(&t)[0].locations,
                ["paragraph 1", "paragraph 3"],
                "{between}"
            );
        }
    }

    /// 19.14(b): the docket number and the exact date are part of a database citation.
    #[test]
    fn a_database_citation_keeps_its_docket_number_and_date() {
        let t = table_for(
            "",
            "Agran v. City of New York, No. 95 Civ. 2170, 1997 WL 107452, at *2 (S.D.N.Y. \
             Mar. 11, 1997).\n",
        );
        assert_eq!(
            cases(&t)[0].citation,
            "Agran v. City of New York, No. 95 Civ. 2170, 1997 WL 107452 (S.D.N.Y. Mar. 11, 1997)"
        );
    }

    #[test]
    fn cases_are_alphabetised_and_deduplicated() {
        let t = table_for(
            "",
            "Zeta v. Alpha, 300 F.3d 1 (7th Cir. 2002). Doe v. Roe, 400 F.3d 100 (7th Cir. 2005).\n\n\
             Doe v. Roe, 400 F.3d 100, 105 (7th Cir. 2005) again.",
        );
        let c = cases(&t);
        assert_eq!(c.len(), 2, "{c:#?}");
        assert_eq!(c[0].citation, "Doe v. Roe, 400 F.3d 100 (7th Cir. 2005)");
        assert_eq!(c[0].count, 2, "cited twice, listed once");
        assert_eq!(c[1].citation, "Zeta v. Alpha, 300 F.3d 1 (7th Cir. 2002)");
    }

    #[test]
    fn decisions_without_a_page_yet_are_separate_authorities() {
        // Every decision of the Term shares `570 U. S. ___`, so keying one on volume,
        // reporter and a first page of nothing folds them all into whichever was listed
        // first. The party name is what tells them apart.
        let t = table_for(
            "",
            "Fisher v. Univ. of Tex., 570 U.S. 297 (2013). \
             Shelby County v. Holder, 570 U.S. ___ (2013). \
             Vance v. Ball State Univ., 570 U.S. ___ (2013).",
        );
        let c = cases(&t);
        assert_eq!(c.len(), 3, "{c:#?}");
        assert_eq!(
            c[0].citation,
            "Fisher v. Univ. of Tex., 570 U.S. 297 (2013)"
        );
        assert_eq!(
            c[1].citation,
            "Shelby County v. Holder, 570 U.S. ___ (2013)"
        );
        assert_eq!(
            c[2].citation,
            "Vance v. Ball State Univ., 570 U.S. ___ (2013)"
        );
        assert!(c.iter().all(|e| e.count == 1), "{c:#?}");
    }

    #[test]
    fn a_short_form_counts_towards_the_authority_it_repeats() {
        let t = table_for(
            "",
            "Roe v. Wade, 410 U.S. 113, 164 (1973). Id. at 165. Roe, 410 U.S. at 166.",
        );
        let c = cases(&t);
        assert_eq!(c.len(), 1, "{c:#?}");
        // The full citation and the short form; `Id.` is not counted separately.
        assert_eq!(c[0].count, 2);
        assert_eq!(c[0].citation, "Roe v. Wade, 410 U.S. 113 (1973)");
    }

    #[test]
    fn the_entry_carries_no_pincite_and_no_signal() {
        let t = table_for("", "See Doe v. Roe, 400 F.3d 100, 105-07 (7th Cir. 2005).");
        assert_eq!(
            cases(&t)[0].citation,
            "Doe v. Roe, 400 F.3d 100 (7th Cir. 2005)"
        );
    }

    #[test]
    fn statutes_and_other_authorities_have_their_own_sections() {
        let t = table_for(
            "",
            "The claim arises under 42 U.S.C. \u{a7} 1983 and 17 C.F.R. \u{a7} 240.10b-5. \
             See https://example.org/page (last visited Jan. 1, 2024).",
        );
        let statutes = &t
            .sections
            .iter()
            .find(|s| s.title == "Statutes and Regulations")
            .unwrap()
            .entries;
        let texts: Vec<&str> = statutes.iter().map(|e| e.citation.as_str()).collect();
        assert!(texts.contains(&"42 U.S.C. \u{a7} 1983"), "{texts:?}");
        assert!(texts.contains(&"17 C.F.R. \u{a7} 240.10b-5"), "{texts:?}");
        let others = &t
            .sections
            .iter()
            .find(|s| s.title == "Other Authorities")
            .unwrap()
            .entries;
        assert!(
            others.iter().any(|e| e.citation.contains("example.org")),
            "{others:#?}"
        );
    }

    #[test]
    fn a_model_rule_is_a_secondary_authority_listed_without_its_rule() {
        // Two rules at once, because one citation answers both.
        //
        // ALWD 32.9(e): a secondary source is listed once, without a pinpoint — so
        // without its `r. 1.7` (30.5(a)'s pinpoint for the Model Rules).
        // ALWD 4.3(i): model codes, with uniform acts, restatements and principles, make
        // up the first category of SECONDARY sources. A model code is not enacted law, so it
        // does not belong in the statutes section beside a state code — which is the
        // whole reason `CodeKind::Model` exists. It was filed there until the arm
        // started consulting `s.kind`.
        let t = table_for(
            "",
            "See Model Rules of Pro. Conduct r. 1.7 (A.B.A. 1983). \
             Also Mass. Gen. Laws ch. 272, \u{a7} 53 (2026).",
        );
        let of = |title: &str| -> Vec<String> {
            t.sections
                .iter()
                .find(|s| s.title == title)
                .map(|s| s.entries.iter().map(|e| e.citation.clone()).collect())
                .unwrap_or_default()
        };
        let statutes = of("Statutes and Regulations");
        let others = of("Other Authorities");
        // And its promulgator: ALWD 30.5(a) puts `A.B.A.` in the parenthetical.
        assert!(
            others
                .iter()
                .any(|c| c == "Model Rules of Pro. Conduct (A.B.A. 1983)"),
            "model rule should be a secondary authority, listed once: \
             statutes={statutes:?} others={others:?}"
        );
        assert!(
            statutes
                .iter()
                .any(|c| c == "Mass. Gen. Laws ch. 272, \u{a7} 53 (2026)"),
            "a state code is still a statute: statutes={statutes:?} others={others:?}"
        );
    }

    fn section_entries<'t>(t: &'t TableOfAuthorities, title: &str) -> &'t [Entry] {
        t.sections
            .iter()
            .find(|s| s.title == title)
            .map_or(&[], |s| s.entries.as_slice())
    }

    fn section(t: &TableOfAuthorities, title: &str) -> Vec<String> {
        section_entries(t, title)
            .iter()
            .map(|e| e.citation.clone())
            .collect()
    }

    /// ALWD 21.2(f) and Appendix 1's template for the annotated code: the publisher stands
    /// in the parenthetical with the year. The table printed the year alone.
    #[test]
    fn a_state_code_keeps_its_publisher() {
        let t = table_for(
            "",
            "Under the statute, Mass. Gen. Laws Ann. ch. 272, \u{a7} 53 (West 2026), it is \
             a crime.",
        );
        assert_eq!(
            listed(&t, "Statutes and Regulations"),
            ["Mass. Gen. Laws Ann. ch. 272, \u{a7} 53 (West 2026)"]
        );
    }

    /// Every other publication parenthetical the table lists is reproduced as written as
    /// well: a bare year, a supplement, a federal annotated code's publisher, a model
    /// code's promulgator. An explanatory parenthetical is still left off — one whose
    /// first word begins with a publisher's name, `Western`, as much as any other — and a
    /// citation with no parenthetical gains none.
    #[test]
    fn every_publication_parenthetical_is_listed_as_written() {
        let t = table_for(
            "",
            "See Mass. Gen. Laws ch. 272, \u{a7} 53 (2026).\n\n\
             See 42 U.S.C. \u{a7} 1983 (2018) (providing a remedy).\n\n\
             See 42 U.S.C. \u{a7} 1985 (Supp. V 2018).\n\n\
             See 5 U.S.C.A. \u{a7} 572 (West 2024).\n\n\
             See 17 C.F.R. \u{a7} 240.10b-5 (2024).\n\n\
             See Fla. Stat. Ann. \u{a7} 776.012 (LexisNexis 2024).\n\n\
             See 42 U.S.C. \u{a7} 1988.\n\n\
             See Mass. Gen. Laws ch. 272, \u{a7} 54 (Western Massachusetts practice).\n\n\
             See Model Penal Code \u{a7} 250.2(1)(a) (A.L.I. 1962).",
        );
        let statutes = section(&t, "Statutes and Regulations");
        for want in [
            "Mass. Gen. Laws ch. 272, \u{a7} 53 (2026)",
            "42 U.S.C. \u{a7} 1983 (2018)",
            "42 U.S.C. \u{a7} 1985 (Supp. V 2018)",
            "5 U.S.C.A. \u{a7} 572 (West 2024)",
            "17 C.F.R. \u{a7} 240.10b-5 (2024)",
            "Fla. Stat. Ann. \u{a7} 776.012 (LexisNexis 2024)",
            "42 U.S.C. \u{a7} 1988",
            "Mass. Gen. Laws ch. 272, \u{a7} 54",
        ] {
            assert!(statutes.iter().any(|c| c == want), "{want}: {statutes:#?}");
        }
        assert_eq!(statutes.len(), 8, "{statutes:#?}");
        assert_eq!(
            section(&t, "Other Authorities"),
            ["Model Penal Code (A.L.I. 1962)"]
        );
    }

    /// ALWD 21.2(f): a code read in a commercial database gives the database's currency
    /// after a comma. That parenthetical is not a court and a date, so the parser never
    /// read a year from it, and the table printed nothing at all.
    #[test]
    fn a_database_parenthetical_is_listed_as_written() {
        let t = table_for(
            "",
            "See Mass. Gen. Laws Ann. ch. 272, \u{a7} 53 (West, Westlaw through 2025).",
        );
        assert_eq!(
            listed(&t, "Statutes and Regulations"),
            ["Mass. Gen. Laws Ann. ch. 272, \u{a7} 53 (West, Westlaw through 2025)"]
        );
    }

    /// A federal annotated code names its publisher in the same two forms a state code
    /// does that carry no date: the Indigo Book's bare `(West)`, and 21.2(f)'s database
    /// currency after a comma. Read only as a date, both were left off the entry.
    #[test]
    fn a_federal_annotated_code_keeps_a_parenthetical_with_no_date() {
        let t = table_for(
            "",
            "See 5 U.S.C.A. \u{a7} 572 (West).\n\n\
             See 18 U.S.C.A. \u{a7} 1030 (West, Westlaw through Pub. L. No. 118-1).\n\n\
             See 42 U.S.C. \u{a7} 1983 (Western District practice).",
        );
        let statutes = section(&t, "Statutes and Regulations");
        for want in [
            "5 U.S.C.A. \u{a7} 572 (West)",
            "18 U.S.C.A. \u{a7} 1030 (West, Westlaw through Pub. L. No. 118-1)",
            "42 U.S.C. \u{a7} 1983",
        ] {
            assert!(statutes.iter().any(|c| c == want), "{want}: {statutes:#?}");
        }
        assert_eq!(statutes.len(), 3, "{statutes:#?}");
    }

    /// The signal that opens a citation sentence is not part of the authority it introduces.
    /// Read back to the start of the clause, it was: `See Pub.L. No. 100-242` and `See 140
    /// Cong. Rec. S9379` were listed as an authority called `See`, `See also Howe, ...` under
    /// S, and the session law's own pinpoint, `, § 544`, as another. A session law with no
    /// popular name is listed under its number, with the statutes.
    #[test]
    fn a_signal_is_not_listed_as_an_authority() {
        let t = table_for(
            "",
            "The amendment passed in 1988. See Pub.L. No. 100-242, \u{a7} 544, 101 Stat. 1815 \
             (1988).\n\n\
             Most was never collected. See 140 Cong. Rec. S9379, S9430 (1992).\n\n\
             The rule is old. See also Howe, Juries as Judges of Criminal Law, 52 Harv. L. Rev. \
             582, 590 (1939).\n\n\
             And older. See, generally, Schofield, New Trials and the Seventh Amendment, 8 Ill. \
             L. Rev. 287, 290 (1913).",
        );
        // A session law is enacted law, and is listed with the statutes.
        assert_eq!(
            listed(&t, "Statutes and Regulations"),
            ["Pub.L. No. 100-242, 101 Stat. 1815 (1988)"]
        );
        let others = section(&t, "Other Authorities");
        assert_eq!(
            others,
            [
                "Howe, Juries as Judges of Criminal Law",
                "Schofield, New Trials and the Seventh Amendment"
            ],
            "{others:#?}"
        );
    }

    /// Two citations of one section from one publication are one entry, however the space
    /// in the parenthetical was typed. Two publications are two entries: they used to be
    /// folded into one `(2026)` that described neither.
    #[test]
    fn one_publication_is_one_entry_and_two_are_two() {
        let t = table_for(
            "",
            "Mass. Gen. Laws Ann. ch. 272, \u{a7} 53 (West 2026).\n\n\
             Mass. Gen. Laws Ann. ch. 272, \u{a7} 53 (West\u{a0}2026).\n\n\
             Mass. Gen. Laws Ann. ch. 272, \u{a7} 53 (LexisNexis 2026).",
        );
        let statutes = section_entries(&t, "Statutes and Regulations");
        assert_eq!(statutes.len(), 2, "{statutes:#?}");
        let west = statutes
            .iter()
            .find(|e| e.citation.ends_with("(West 2026)"))
            .unwrap_or_else(|| panic!("{statutes:#?}"));
        assert_eq!(west.count, 2);
        assert_eq!(west.locations, ["paragraph 1", "paragraph 2"]);
        assert!(
            statutes
                .iter()
                .any(|e| e.citation.ends_with("(LexisNexis 2026)") && e.count == 1),
            "{statutes:#?}"
        );
    }

    /// The McGill Guide's table is what it was: the year alone.
    #[test]
    fn under_mcgill_a_code_keeps_the_year_alone() {
        let t = table_for(
            "[general]\nschema = \"mcgill\"\n",
            "See 5 U.S.C.A. \u{a7} 572 (West 2024). See 42 U.S.C. \u{a7} 1983 (2018).",
        );
        assert_eq!(
            listed(&t, "Statutes and Regulations"),
            [
                "42 U.S.C. \u{a7} 1983 (2018)",
                "5 U.S.C.A. \u{a7} 572 (2024)"
            ]
        );
    }

    #[test]
    fn the_authority_column_is_empty_without_a_forum() {
        let t = table_for("", "Doe v. Roe, 400 F.3d 100 (7th Cir. 2005).");
        assert!(t.forum.is_none());
        assert!(cases(&t)[0].authority.is_none());
        assert_eq!(t.count_level(Authority::Persuasive), 0);
    }

    #[test]
    fn the_authority_column_grades_every_case_against_the_forum() {
        let t = table_for(
            "[authority]\ncourt = \"9th Cir.\"\n",
            "Roe v. Wade, 410 U.S. 113 (1973). Doe v. Roe, 400 F.3d 100 (7th Cir. 2005). \
             Smith v. Jones, 300 F.3d 1 (9th Cir. 2002). Cal. v. Other, 5 Cal. 5th 1 (Cal. 2018).",
        );
        assert_eq!(t.forum.as_deref(), Some("9th Cir."));
        let levels: Vec<(&str, Authority)> = cases(&t)
            .iter()
            .map(|e| (e.citation.as_str(), e.authority.as_ref().unwrap().level))
            .collect();
        let of = |needle: &str| {
            levels
                .iter()
                .find(|(c, _)| c.contains(needle))
                .unwrap_or_else(|| panic!("{needle} not in {levels:?}"))
                .1
        };
        assert_eq!(of("410 U.S. 113"), Authority::Mandatory);
        assert_eq!(of("9th Cir."), Authority::Mandatory);
        assert_eq!(of("7th Cir."), Authority::Persuasive);
        // California is in the Ninth Circuit, so its high court is final on California
        // law and binds the forum under Erie — on that question and no other.
        assert_eq!(of("Cal."), Authority::Conditional);
        assert_eq!(t.count_level(Authority::Persuasive), 1);
        assert_eq!(t.count_level(Authority::Mandatory), 2);
        assert_eq!(t.count_level(Authority::Conditional), 1);
        assert_eq!(t.graded(), 4);
    }

    #[test]
    fn locations_name_what_recite_can_actually_see() {
        let t = table_for(
            "",
            "First paragraph cites Doe v. Roe, 400 F.3d 100 (7th Cir. 2005).\n\n\
             Second paragraph cites it again: Doe v. Roe, 400 F.3d 100 (7th Cir. 2005).",
        );
        let e = &cases(&t)[0];
        assert_eq!(e.locations.len(), 2, "{:?}", e.locations);
        assert!(e.locations[0].starts_with("paragraph"), "{:?}", e.locations);
        assert_ne!(e.locations[0], e.locations[1]);
    }

    #[test]
    fn an_empty_document_makes_an_empty_table() {
        let t = table_for(
            "",
            "No citations here at all, only prose about the record below.",
        );
        assert!(t.is_empty());
        assert_eq!(t.total(), 0);
    }

    /// One decision cited to three reporters is one authority, not three, and the name
    /// on the first member belongs with the court and year on the last.
    #[test]
    fn a_public_domain_citation_is_listed_as_the_appendix_prints_it() {
        let t = table_for(
            "",
            "Oldham v. Oldham, 2011-NMSC-007, ¶ 10, 149 N.M. 215, 247 P.3d 736.\n\n\
             State v. Harrison, 166 Ohio St. 3d 479, 2021-Ohio-4465, 187 N.E.3d 510, ¶ 11.",
        );
        let c = cases(&t);
        let listed: Vec<&str> = c.iter().map(|e| e.citation.as_str()).collect();
        assert_eq!(
            listed,
            [
                "Oldham v. Oldham, 2011-NMSC-007, 149 N.M. 215, 247 P.3d 736",
                "State v. Harrison, 166 Ohio St. 3d 479, 2021-Ohio-4465, 187 N.E.3d 510",
            ]
        );
    }

    #[test]
    fn a_parallel_citation_is_one_authority() {
        let t = table_for(
            "[authority]\ncourt = \"9th Cir.\"\n",
            "Roe v. Wade, 410 U.S. 113, 93 S. Ct. 705, 35 L. Ed. 2d 147 (1973).",
        );
        let c = cases(&t);
        assert_eq!(c.len(), 1, "{c:#?}");
        assert_eq!(
            c[0].citation,
            "Roe v. Wade, 410 U.S. 113, 93 S. Ct. 705, 35 L. Ed. 2d 147 (1973)"
        );
        assert_eq!(c[0].count, 1);
        assert_eq!(c[0].authority.as_ref().unwrap().level, Authority::Mandatory);
        assert_eq!(t.total(), 1);
    }

    /// Companion cases share a volume by construction, so volume and reporter alone
    /// cannot say which one a short form means.
    #[test]
    fn a_short_form_lands_on_the_right_one_of_two_cases_in_a_volume() {
        let t = table_for(
            "",
            "Roe v. Wade, 410 U.S. 113, 164 (1973). Doe v. Bolton, 410 U.S. 179 (1973).\n\n\
             As Roe explained, 410 U.S. at 166.",
        );
        let c = cases(&t);
        assert_eq!(c.len(), 2, "{c:#?}");
        let bolton = c.iter().find(|e| e.citation.contains("Bolton")).unwrap();
        let roe = c.iter().find(|e| e.citation.contains("Wade")).unwrap();
        assert_eq!(bolton.count, 1, "Bolton is cited once");
        assert_eq!(bolton.locations, ["paragraph 1"]);
        assert_eq!(roe.count, 2, "Roe is cited twice");
        assert_eq!(roe.locations, ["paragraph 1", "paragraph 2"]);
    }

    /// The pinpoint decides it where the name does not: page 166 is inside the opinion
    /// that begins at 113, not the one that begins at 179.
    #[test]
    fn a_pinpoint_decides_which_companion_case_a_short_form_means() {
        let t = table_for(
            "",
            "Roe v. Wade, 410 U.S. 113, 164 (1973). Doe v. Bolton, 410 U.S. 179 (1973).\n\n\
             The Court went on, 410 U.S. at 190.",
        );
        let c = cases(&t);
        let bolton = c.iter().find(|e| e.citation.contains("Bolton")).unwrap();
        assert_eq!(bolton.count, 2, "190 is inside Bolton: {c:#?}");
        assert_eq!(bolton.locations, ["paragraph 1", "paragraph 2"]);
    }

    /// A short form that carries neither a name nor a pinpoint could mean either
    /// companion case, so it is left unattributed rather than put against one of them at
    /// a paragraph it never appears in.
    #[test]
    fn an_ambiguous_short_form_is_not_guessed_at() {
        let t = table_for(
            "",
            "Roe v. Wade, 410 U.S. 113, 164 (1973). Doe v. Bolton, 410 U.S. 179 (1973).\n\n\
             Both were decided the same day. See 410 U.S. 113.",
        );
        let c = cases(&t);
        assert_eq!(c.len(), 2, "{c:#?}");
        assert!(c.iter().any(|e| e.locations == ["paragraph 1"]), "{c:#?}");
    }

    /// A case that appears only in short form is still an authority the document relies
    /// on, and two of them in one volume are two rows.
    #[test]
    fn cases_cited_only_in_short_form_are_listed_separately() {
        let t = table_for("", "Roe, 410 U.S. at 166. Bolton, 410 U.S. at 190.");
        let c = cases(&t);
        assert_eq!(c.len(), 2, "{c:#?}");
        assert!(
            c.iter().any(|e| e.citation.starts_with("Bolton, 410 U.S.")),
            "{c:#?}"
        );
        assert!(
            c.iter().any(|e| e.citation.starts_with("Roe, 410 U.S.")),
            "{c:#?}"
        );
        assert!(c[0].citation.contains("cited in short form only"), "{c:#?}");
    }

    fn forms(e: &Entry) -> Vec<Form> {
        e.appearances.iter().map(|a| a.form).collect()
    }

    #[test]
    fn an_id_is_traced_to_the_authority_before_it() {
        let t = table_for(
            "",
            "Roe v. Wade, 410 U.S. 113, 164 (1973). Id. at 165. Roe, 410 U.S. at 166. \
             Id. at 167. Id.",
        );
        let c = cases(&t);
        assert_eq!(c.len(), 1, "{c:#?}");
        assert_eq!(
            forms(&c[0]),
            [Form::Full, Form::Id, Form::Short, Form::Id, Form::Id]
        );
        // Still not counted: the table's count is of citations, not of references.
        assert_eq!(c[0].count, 2);
    }

    #[test]
    fn an_id_follows_the_most_recent_authority() {
        let t = table_for(
            "",
            "Roe v. Wade, 410 U.S. 113 (1973). Doe v. Roe, 400 F.3d 100 (7th Cir. 2005). \
             Id. at 105.",
        );
        let c = cases(&t);
        let doe = c.iter().find(|e| e.citation.contains("400 F.3d")).unwrap();
        let roe = c.iter().find(|e| e.citation.contains("Wade")).unwrap();
        assert_eq!(forms(doe), [Form::Full, Form::Id]);
        assert_eq!(forms(roe), [Form::Full]);
    }

    /// After `A; B.` an `Id.` could mean either, so it is not attributed to one.
    #[test]
    fn an_id_after_a_string_citation_is_not_traced() {
        let t = table_for(
            "",
            "See Roe v. Wade, 410 U.S. 113 (1973); Doe v. Roe, 400 F.3d 100 (7th Cir. 2005). \
             Id. at 105.",
        );
        for e in cases(&t) {
            assert!(!forms(e).contains(&Form::Id), "{e:#?}");
        }
    }

    #[test]
    fn a_parallel_reporter_is_an_appearance_of_the_same_authority() {
        let t = table_for(
            "",
            "Roe v. Wade, 410 U.S. 113, 93 S. Ct. 705 (1973). Id. at 164.",
        );
        let c = cases(&t);
        assert_eq!(c.len(), 1, "{c:#?}");
        assert_eq!(forms(&c[0]), [Form::Full, Form::Parallel, Form::Id]);
    }

    #[test]
    fn a_supra_is_traced_to_the_source_it_names() {
        let t = table_for(
            "",
            "Richard A. Posner, The Problems of Jurisprudence 45 (1990). \
             Doe v. Roe, 400 F.3d 100 (7th Cir. 2005).\n\n\
             See Posner, supra, at 50.",
        );
        let others = &t
            .sections
            .iter()
            .find(|s| s.title == "Other Authorities")
            .unwrap()
            .entries;
        let posner = others
            .iter()
            .find(|e| e.citation.contains("Posner"))
            .unwrap_or_else(|| panic!("{others:#?}"));
        assert_eq!(forms(posner), [Form::Full, Form::Supra]);
        assert_eq!(forms(&cases(&t)[0]), [Form::Full]);
    }

    /// "roe" is inside "Monroe", and a later case whose name merely contains the
    /// short name is not the one a `supra` means.
    #[test]
    fn a_supra_matches_a_name_not_a_fragment_of_one() {
        let t = table_for(
            "",
            "Richard A. Posner, The Problems of Jurisprudence 45 (1990). \
             Frank Easterbrook, Statutes' Domains 12 (1983). Posnerian, not Posner. \
             See Easterbrook, supra, at 5. Posner, supra, at 50.",
        );
        let others = &t
            .sections
            .iter()
            .find(|s| s.title == "Other Authorities")
            .unwrap()
            .entries;
        for e in others {
            assert_eq!(forms(e), [Form::Full, Form::Supra], "{others:#?}");
        }
        let t = table_for(
            "",
            "Roe v. Wade, 410 U.S. 113 (1973). Monroe v. Pape, 365 U.S. 167 (1961). \
             Roe, supra, at 115.",
        );
        let c = cases(&t);
        let roe = c.iter().find(|e| e.citation.contains("Wade")).unwrap();
        let monroe = c.iter().find(|e| e.citation.contains("Monroe")).unwrap();
        assert_eq!(forms(roe), [Form::Full, Form::Supra], "{c:#?}");
        assert_eq!(forms(monroe), [Form::Full], "{c:#?}");
        assert!(!answers_to_text("monroe v. pape", "roe"));
        assert!(answers_to_text("doe v. roe", "roe"));
        assert!(answers_to_text("richard a. posner, the problems", "posner"));
    }

    #[test]
    fn a_supra_naming_nothing_means_the_citation_it_follows() {
        let t = table_for(
            "",
            "The claim arises under 42 U.S.C. \u{a7} 1983, supra, at 5.",
        );
        let statutes = &t
            .sections
            .iter()
            .find(|s| s.title == "Statutes and Regulations")
            .unwrap()
            .entries;
        assert_eq!(
            forms(&statutes[0]),
            [Form::Full, Form::Supra],
            "{statutes:#?}"
        );
    }

    /// A publisher's name is a surname often enough, and the table prints it in a code's
    /// parenthetical. `West, supra` after Robin West's article means the article, even
    /// with an annotated code from West cited between them; the code answers to its own
    /// name and section, not to its publisher's.
    #[test]
    fn a_supra_naming_an_author_is_not_traced_to_a_publisher() {
        for (author, code, wanted) in [
            (
                "Robin West, Jurisprudence and Gender, 55 U. Chi. L. Rev. 1, 5 (1988).",
                "Mass. Gen. Laws Ann. ch. 272, \u{a7} 53 (West 2026).",
                "West, supra, at 7.",
            ),
            (
                "Lee McKinney, A Title, 10 Harv. L. Rev. 1, 5 (2020).",
                "N.Y. Penal Law \u{a7} 125.25 (McKinney 2024).",
                "McKinney, supra, at 7.",
            ),
        ] {
            let t = table_for("", &format!("{author}\n\nSee {code}\n\n{wanted}"));
            let others = section_entries(&t, "Other Authorities");
            let statutes = section_entries(&t, "Statutes and Regulations");
            assert_eq!(others.len(), 1, "{others:#?}");
            assert_eq!(forms(&others[0]), [Form::Full, Form::Supra], "{others:#?}");
            assert_eq!(statutes.len(), 1, "{statutes:#?}");
            assert_eq!(forms(&statutes[0]), [Form::Full], "{statutes:#?}");
        }
    }

    #[test]
    fn a_supra_that_refers_to_the_document_is_not_traced() {
        let t = table_for(
            "",
            "Doe v. Roe, 400 F.3d 100 (7th Cir. 2005).\n\nAs discussed supra, the claim fails.",
        );
        assert_eq!(forms(&cases(&t)[0]), [Form::Full]);
    }

    #[test]
    fn a_database_citation_is_listed_even_though_it_has_no_reporter() {
        let t = table_for(
            "",
            "Smith v. Jones, No. 04-cv-123, 2005 WL 123456, at *3 (S.D.N.Y. Mar. 1, 2005).",
        );
        let c = cases(&t);
        assert_eq!(c.len(), 1, "{c:#?}");
        assert!(
            c[0].citation.contains("2005 WL 123456"),
            "{:?}",
            c[0].citation
        );
    }
}
