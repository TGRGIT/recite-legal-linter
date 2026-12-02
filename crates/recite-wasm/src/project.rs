//! The document, its findings and its corrections in the page's coordinates.
//!
//! This is where every byte offset the core produced becomes a UTF-16 code-unit index
//! (see `offsets.rs` for why), and where the walkthrough's itinerary is worked out.

use std::cmp::Reverse;
use std::collections::HashSet;

use recite::apply;
use recite::apply::{Choice, Edit};
use recite::data::Tables;
use recite::diagnostic::Diagnostic;
use recite::parse::{CiteKind, ParsedDocument};
use recite::rules::shortform;
use recite::source::Document;
use recite::table_of_authorities::TableOfAuthorities;

use crate::offsets;
use crate::offsets::Utf16;
use crate::wire::{
    self, AppearanceOut, AuthoritiesOut, BlockOut, ChoiceOut, CitationOut, CorrectionOut, EditOut,
    EntryOut, Finding, LinkOut, SectionOut,
};

/// A document and its findings, in the page's coordinates.
pub(crate) struct Projected {
    pub findings: Vec<Finding>,
    pub blocks: Vec<BlockOut>,
    pub citations: Vec<CitationOut>,
    pub corrections: Vec<CorrectionOut>,
    /// `wire_index[i]` is where `parsed.citations[i]` landed in `citations`.
    pub wire_index: Vec<usize>,
}

/// Build the wire-format report, translating every offset from a UTF-8 byte index into
/// a UTF-16 code-unit index.
pub(crate) fn project(
    doc: &Document,
    diagnostics: &[Diagnostic],
    parsed: &ParsedDocument,
    pages: &[u32],
    tables: &Tables,
) -> Projected {
    let n = doc.blocks.len();
    let mut diag_by_block: Vec<Vec<usize>> = vec![Vec::new(); n];
    for (i, d) in diagnostics.iter().enumerate() {
        if let Some(slot) = diag_by_block.get_mut(d.location.block) {
            slot.push(i);
        }
    }
    let mut cites_by_block: Vec<Vec<usize>> = vec![Vec::new(); n];
    for (i, c) in parsed.citations.iter().enumerate() {
        if let Some(slot) = cites_by_block.get_mut(c.block) {
            slot.push(i);
        }
    }

    let mut findings: Vec<Option<Finding>> = (0..diagnostics.len()).map(|_| None).collect();
    let mut blocks = Vec::with_capacity(n);
    let mut citations = Vec::with_capacity(parsed.citations.len());
    // `citations` is built block by block; `parsed.citations` is the scanner's own order.
    // They are very likely the same, but a correction pointing at the wrong citation is
    // the walkthrough showing the writer the wrong text, so the mapping is recorded
    // rather than assumed.
    let mut wire_index: Vec<usize> = vec![usize::MAX; parsed.citations.len()];

    for (bi, block) in doc.blocks.iter().enumerate() {
        let emphasis_bytes: Vec<(usize, usize)> = if block.has_style_info {
            merge_adjacent(
                block
                    .spans
                    .iter()
                    .filter(|s| s.style.emphasised())
                    .map(|s| (s.start, s.end)),
            )
        } else {
            Vec::new()
        };

        let mut wanted = Vec::new();
        for &i in &diag_by_block[bi] {
            wanted.push(diagnostics[i].location.start);
            wanted.push(diagnostics[i].location.end);
        }
        for &i in &cites_by_block[bi] {
            wanted.push(parsed.citations[i].start);
            wanted.push(parsed.citations[i].end);
            if let CiteKind::Case(case) = &parsed.citations[i].kind {
                wanted.push(case.volume.start);
                if let Some(page) = &case.page {
                    wanted.push(page.end);
                }
            }
        }
        for &(a, b) in &emphasis_bytes {
            wanted.push(a);
            wanted.push(b);
        }
        let map = offsets::utf16_offsets(&block.text, wanted);
        let at = |b: usize| map.get(&b).copied().unwrap_or_default();

        for &i in &diag_by_block[bi] {
            let d = &diagnostics[i];
            findings[i] = Some(Finding::from(d, at(d.location.start), at(d.location.end)));
        }
        for &i in &cites_by_block[bi] {
            let c = &parsed.citations[i];
            let case = match &c.kind {
                CiteKind::Case(case) => Some(case),
                _ => None,
            };
            // Only a full citation to a reporter with a page can be looked up.
            let resolvable = case.filter(|case| case.resolvable());
            let page = resolvable.and_then(|case| case.page.as_ref().map(|p| p.value));
            wire_index[i] = citations.len();
            citations.push(CitationOut {
                block: bi,
                start: at(c.start),
                end: at(c.end),
                kind: wire::cite_kind(&c.kind),
                short_form: case.is_some_and(|case| case.short_form),
                volume: page.and(resolvable.map(|case| case.volume.value)),
                reporter: page
                    .and(resolvable.map(|case| tables.reporter_spelling(&case.reporter.value))),
                page,
                triple_start: page
                    .and(resolvable.map(|case| at(case.volume.start).from_origin(at(c.start)))),
                triple_end: page.and(resolvable.and_then(|case| {
                    case.page
                        .as_ref()
                        .map(|p| at(p.end).from_origin(at(c.start)))
                })),
                pincite: resolvable.is_some_and(|case| case.pincite.is_some()),
                authority: None,
            });
        }
        blocks.push(BlockOut {
            index: bi,
            kind: wire::block_kind(&block.kind),
            label: block.kind.label(),
            page: pages.get(bi).copied(),
            text: block.text.clone(),
            emphasis: emphasis_bytes
                .into_iter()
                .map(|(a, b)| (at(a), at(b)))
                .collect(),
        });
    }

    // A diagnostic pointing at a block that does not exist should not silently vanish;
    // it is reported against block 0 with a zero-width span.
    let findings = findings
        .into_iter()
        .enumerate()
        .map(|(i, f)| f.unwrap_or_else(|| Finding::from(&diagnostics[i], Utf16::ZERO, Utf16::ZERO)))
        .collect();

    let mut corrections = corrections_for(doc, diagnostics, parsed);
    corrections.retain_mut(|c| {
        let mapped = wire_index.get(c.citation).copied().unwrap_or(usize::MAX);
        c.citation = mapped;
        mapped != usize::MAX
    });
    Projected {
        findings,
        blocks,
        citations,
        corrections,
        wire_index,
    }
}

/// The table of authorities on the wire, and each citation pointed at its entry.
///
/// The table indexes the parse; the page holds `Report::citations`, which [`project`]
/// built block by block. `wire_index` is the mapping between the two, and an
/// appearance it cannot map is dropped rather than pointed at the wrong citation.
pub(crate) fn authorities_out(
    table_of_authorities: TableOfAuthorities,
    wire_index: &[usize],
    citations: &mut [CitationOut],
) -> AuthoritiesOut {
    let sections = table_of_authorities
        .sections
        .into_iter()
        .enumerate()
        .map(|(si, section)| SectionOut {
            title: section.title,
            entries: section
                .entries
                .into_iter()
                .enumerate()
                .map(|(ei, entry)| {
                    let appearances = entry
                        .appearances
                        .iter()
                        .filter_map(|a| {
                            let w = wire_index.get(a.citation).copied()?;
                            let out = citations.get_mut(w)?;
                            out.authority = Some([si, ei]);
                            Some(AppearanceOut {
                                citation: w,
                                form: a.form.as_str(),
                            })
                        })
                        .collect();
                    EntryOut {
                        citation: entry.citation,
                        level: entry.authority.as_ref().map(|a| a.level.as_str()),
                        reason: entry.authority.map(|a| a.reason),
                        chain: entry
                            .chain
                            .into_iter()
                            .map(|l| LinkOut {
                                court: l.court,
                                name: l.name,
                                role: l.role,
                                over_next: l.over_next.map(|r| r.phrase()),
                            })
                            .collect(),
                        count: entry.count,
                        appearances,
                    }
                })
                .collect(),
        })
        .collect();
    AuthoritiesOut {
        forum: table_of_authorities.forum,
        sections,
    }
}

/// Work out, for each citation that has findings, what it would say corrected.
///
/// The walkthrough's itinerary. Grouping is by containment: a finding belongs to the
/// **innermost** citation whose span covers it, because a parallel chain encloses the
/// citations it is made of and attaching a pincite finding to the outer one would point
/// the writer at the wrong text.
///
/// The corrections themselves come from `recite::apply`, so the conflict policy and the
/// gap-closing after a deletion are the library's and are tested there rather than
/// reimplemented in a browser. They are settled a chain at a time — see [`settle`] — so
/// that no two corrections ever claim the same text, and `corrected` is exactly the
/// citation with its `edits` spliced in: the page splices the same list itself.
///
/// `recite::apply` works in bytes and the page splices in UTF-16 code units, so every
/// offset is converted before it leaves — the same conversion [`project`] makes for the
/// citation and finding spans, against the citation's own text rather than the block's.
/// Leaving one list in bytes is not a visible error: the two agree until a citation
/// contains a character that is more than one byte, and then it is spliced in the wrong
/// place and written into the rebuilt file that way. See crates/recite-wasm/tests/offsets.rs.
fn corrections_for(
    doc: &Document,
    diagnostics: &[Diagnostic],
    parsed: &ParsedDocument,
) -> Vec<CorrectionOut> {
    let mut out = Vec::new();
    let mine_by_citation = findings_by_citation(doc, diagnostics, parsed);
    let settled = settle(doc, diagnostics, parsed, &mine_by_citation);
    let antecedent = antecedents(parsed);

    for (ci, c) in parsed.citations.iter().enumerate() {
        let Some(block) = doc.blocks.get(c.block) else {
            continue;
        };
        if c.end > block.text.len() || c.start >= c.end {
            continue;
        }

        let mine = &mine_by_citation[ci];
        if mine.is_empty() {
            continue;
        }

        let original = block.text[c.start..c.end].to_string();
        let (effective, contested) = &settled[ci];

        // In the order they apply, and every one inside the citation, so this is the
        // splice the page makes of `edits` below.
        let corrected = if effective.is_empty() {
            None
        } else {
            let mut text = original.clone();
            for e in effective {
                text.replace_range(e.start - c.start..e.end - c.start, &e.replacement);
            }
            Some(text).filter(|t| *t != original)
        };

        // Every offset that leaves here is in UTF-16 code units over `original`, because
        // that is what the page splices with. `at` below is the only thing that converts
        // them, and both lists go through it.
        let mut wanted = Vec::with_capacity(effective.len() * 2 + contested.len() * 2);
        for e in effective {
            wanted.push(e.start - c.start);
            wanted.push(e.end - c.start);
        }
        for ch in contested {
            wanted.push(ch.start - c.start);
            wanted.push(ch.end - c.start);
        }
        let map = offsets::utf16_offsets(&original, wanted);
        let at = |b: usize| map.get(&b).copied().unwrap_or_default();

        let edits = effective
            .iter()
            .map(|e| EditOut {
                start: at(e.start - c.start),
                end: at(e.end - c.start),
                replacement: e.replacement.clone(),
                rule: e.rule.clone(),
            })
            .collect();

        out.push(CorrectionOut {
            citation: ci,
            findings: mine.clone(),
            original,
            short_forms: short_forms_for(parsed, ci, antecedent[ci]),
            edits,
            corrected,
            choices: contested
                .iter()
                .map(|ch| ChoiceOut {
                    start: at(ch.start - c.start),
                    end: at(ch.end - c.start),
                    was: block.text[ch.start..ch.end].to_string(),
                    options: ch.options.clone(),
                })
                .collect(),
        });
    }
    out
}

/// Which findings each citation owns: `result[ci]` lists the diagnostics, in their own
/// order, whose span the citation covers and no citation inside it covers.
///
/// Innermost wins. A parallel chain encloses the citations it is made of, and a pincite
/// finding attached to the chain rather than the member would point the writer at the
/// wrong text. Citations otherwise stand apart — the scanner keeps no two that overlap —
/// so the ones covering a finding form a chain, and the innermost is the last opened.
///
/// One sweep per block, in offset order, rather than every finding against every
/// citation and every citation against every other. The pairwise version was quadratic
/// in a single paragraph's citations, and a document hard-wrapped into thousands of
/// cited lines with a finding on each — the shape the host guards as
/// `emitting_findings_is_linear_in_wrapped_lines`, which does not run this code — spent
/// seven times longer here than in the linter, and forty-eight times longer for eight
/// times the lines.
fn findings_by_citation(
    doc: &Document,
    diagnostics: &[Diagnostic],
    parsed: &ParsedDocument,
) -> Vec<Vec<usize>> {
    let blocks = doc.blocks.len();
    let mut cites_by_block: Vec<Vec<usize>> = vec![Vec::new(); blocks];
    for (i, c) in parsed.citations.iter().enumerate() {
        let Some(block) = doc.blocks.get(c.block) else {
            continue;
        };
        if c.end > block.text.len() || c.start >= c.end {
            continue;
        }
        cites_by_block[c.block].push(i);
    }
    let mut diags_by_block: Vec<Vec<usize>> = vec![Vec::new(); blocks];
    for (i, d) in diagnostics.iter().enumerate() {
        if let Some(slot) = diags_by_block.get_mut(d.location.block) {
            slot.push(i);
        }
    }

    let mut mine: Vec<Vec<usize>> = vec![Vec::new(); parsed.citations.len()];
    for (cites, diags) in cites_by_block.iter_mut().zip(diags_by_block.iter_mut()) {
        // Outer before inner: by start, and the longer first where two start together.
        cites.sort_by_key(|&i| (parsed.citations[i].start, Reverse(parsed.citations[i].end)));
        diags.sort_by_key(|&i| diagnostics[i].location.start);

        let ends_before = |i: usize, at: usize| parsed.citations[i].end < at;
        let mut open: Vec<usize> = Vec::new();
        let mut next = 0;
        for &di in diags.iter() {
            let d = &diagnostics[di].location;
            while next < cites.len() && parsed.citations[cites[next]].start <= d.start {
                // A citation that ended before this one starts covers nothing at or
                // after it, and nothing that follows starts any earlier.
                let start = parsed.citations[cites[next]].start;
                while open.last().is_some_and(|&o| ends_before(o, start)) {
                    open.pop();
                }
                open.push(cites[next]);
                next += 1;
            }
            while open.last().is_some_and(|&o| ends_before(o, d.start)) {
                open.pop();
            }
            let owner = open.iter().rev().find(|&&o| {
                let c = &parsed.citations[o];
                d.start >= c.start && d.end <= c.end
            });
            if let Some(&owner) = owner {
                mine[owner].push(di);
            }
        }
    }
    for m in &mut mine {
        m.sort_unstable();
    }
    mine
}

/// Each citation's corrections, settled: the edits it applies, as
/// [`recite::apply::effective`] would apply them, and the spans its findings contest.
///
/// A correction is planned with every other that could reach the same text, which means
/// the other citations of its chain: citations that overlap — a parallel chain and its
/// members, a reporter cited inside another's parenthetical — planned together and the
/// result handed back, each edit to the citation whose finding asked for it. Planned one
/// citation at a time, an outer citation's correction could rewrite the whole of a
/// member that has corrections of its own, and the page's "accept all", which applies
/// every correction at once, was refused with two edits on the same text. Most chains
/// are one citation, so for most documents this is the plan it always was.
///
/// The edits are settled with each one bound to its own citation: a deletion at a
/// citation's first word may not close up with the space in front of it, which is not in
/// the citation and has no offset in the page's coordinates, so it takes the space after
/// it or none.
fn settle(
    doc: &Document,
    diagnostics: &[Diagnostic],
    parsed: &ParsedDocument,
    mine: &[Vec<usize>],
) -> Vec<(Vec<Edit>, Vec<Choice>)> {
    let mut out: Vec<(Vec<Edit>, Vec<Choice>)> = vec![Default::default(); parsed.citations.len()];
    let mut by_block: Vec<Vec<usize>> = vec![Vec::new(); doc.blocks.len()];
    for (ci, owned) in mine.iter().enumerate() {
        if !owned.is_empty() {
            by_block[parsed.citations[ci].block].push(ci);
        }
    }
    for (bi, cites) in by_block.iter_mut().enumerate() {
        // Outer before inner, as `findings_by_citation` orders them, so that of the
        // citations covering a span the last is the innermost — the one owning it.
        cites.sort_by_key(|&i| (parsed.citations[i].start, Reverse(parsed.citations[i].end)));
        let text = &doc.blocks[bi].text;
        let mut i = 0;
        while i < cites.len() {
            let mut end = parsed.citations[cites[i]].end;
            let mut j = i + 1;
            while j < cites.len() && parsed.citations[cites[j]].start < end {
                end = end.max(parsed.citations[cites[j]].end);
                j += 1;
            }
            let chain = &cites[i..j];
            i = j;

            let owner = |start: usize, end: usize| {
                chain.iter().rev().copied().find(|&ci| {
                    let c = &parsed.citations[ci];
                    c.start <= start && end <= c.end
                })
            };
            let mut findings: Vec<usize> = chain
                .iter()
                .flat_map(|&ci| mine[ci].iter().copied())
                .collect();
            findings.sort_unstable();
            let plan = apply::plan(findings.iter().map(|&d| &diagnostics[d]));
            let bound = |e: &Edit| match owner(e.start, e.end) {
                Some(ci) => parsed.citations[ci].start..parsed.citations[ci].end,
                None => e.start..e.end,
            };
            for e in apply::effective_within(text, bi, &plan.edits, bound) {
                if let Some(ci) = owner(e.start, e.end) {
                    out[ci].0.push(e);
                }
            }
            for ch in plan.choices {
                if let Some(ci) = owner(ch.start, ch.end) {
                    out[ci].1.push(ch);
                }
            }
        }
    }
    out
}

/// For each citation, whether a full citation with a page to the same volume and
/// reporter comes earlier in the document. One pass with a set, rather than a look back
/// over every earlier citation for each one.
fn antecedents(parsed: &ParsedDocument) -> Vec<bool> {
    let mut seen: HashSet<(u32, String)> = HashSet::new();
    parsed
        .citations
        .iter()
        .map(|cite| match &cite.kind {
            CiteKind::Case(c) if !c.short_form && c.page.is_some() => {
                let key = c.volume_key();
                let earlier = seen.contains(&key);
                seen.insert(key);
                earlier
            }
            CiteKind::Case(c) => seen.contains(&c.volume_key()),
            _ => false,
        })
        .collect()
}

/// Short forms citation `ci` could take, best first, or nothing.
///
/// Available only when the citation is a full one with a name and a pincite, and an
/// earlier citation in the document is a full citation to the same volume and reporter
/// (`antecedent`, from [`antecedents`]). Without the earlier one a short form names a
/// case the reader has not met; without a pincite there is no page for it to point at.
fn short_forms_for(parsed: &ParsedDocument, ci: usize, antecedent: bool) -> Vec<String> {
    let cite = &parsed.citations[ci];
    let CiteKind::Case(case) = &cite.kind else {
        return Vec::new();
    };
    if case.short_form || case.page.is_none() {
        return Vec::new();
    }
    let (Some(name), Some(pincite)) = (case.name.as_ref(), case.pincite.as_ref()) else {
        return Vec::new();
    };

    if !antecedent {
        return Vec::new();
    }

    // The pincite as the writer wrote it, less any `at` it already carries — the short
    // form supplies its own.
    let page = pincite
        .raw
        .trim()
        .trim_start_matches(',')
        .trim()
        .strip_prefix("at ")
        .unwrap_or_else(|| pincite.raw.trim().trim_start_matches(',').trim());
    if page.is_empty() {
        return Vec::new();
    }

    shortform::short_name_candidates(&name.value)
        .into_iter()
        .map(|short| {
            format!(
                "{short}, {} {} at {page}",
                case.volume.value,
                case.reporter.value.trim()
            )
        })
        .collect()
}

fn merge_adjacent(spans: impl Iterator<Item = (usize, usize)>) -> Vec<(usize, usize)> {
    let mut out: Vec<(usize, usize)> = Vec::new();
    for (start, end) in spans {
        match out.last_mut() {
            Some(last) if last.1 >= start => last.1 = last.1.max(end),
            _ => out.push((start, end)),
        }
    }
    out
}
