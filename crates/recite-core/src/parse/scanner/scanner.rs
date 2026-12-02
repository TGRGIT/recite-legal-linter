//! The scanner itself: the hits the patterns find, how they are ranked, and the walk
//! that turns each into a citation.

use std::ops::Range;

use regex::{Captures, Match, Regex};

use super::paren::Paren;
use super::{case, paren};
use crate::data::{System, Tables};
use crate::parse::{
    self, group, names, patterns, Citation, CiteKind, ParsedDocument, Patterns, Spanned, UrlCite,
    YearBrackets,
};
use crate::source::{Block, Document};
use crate::{data, source};

/// The words at `text[from..to]` in front of a secondary source or a session law that name
/// it — `Robin West, Jurisprudence and Gender`, `Patient Protection and Affordable Care
/// Act` — less the comma after them and any signal before them.
///
/// The words are read back to the start of the clause, and a citation sentence opens with
/// its signal, so without this the signal was the name: `See Pub. L. No. 100-242` went
/// into the table of authorities as an authority called `See`, and `See also Howe, Juries
/// as Judges` under S. The signal is the citation's, read by `assign_groups` from the text
/// in front of where the citation now starts. `None` when nothing is left.
///
/// `None` as well when the words open with a comma. Then they run on from the citation
/// before, which is where the scan stopped: in `Pub. L. No. 100-242, § 544, 101 Stat.
/// 1815` the `, § 544` in front of the Statutes at Large is the session law's pinpoint,
/// and it was listed as an authority of its own.
/// Where a citation found at `to` starts when the words in front of it, read back to
/// `from`, run on from the citation before with a comma: at that comma. The words name
/// nothing ([`lead_words`]), but they are still part of the citation they run on from —
/// the `, § 544` of `Pub. L. No. 100-242, § 544, 101 Stat. 1815` — and the rules that look
/// for a section symbol outside every citation must not find one there.
pub(super) fn run_on_start(text: &str, from: usize, to: usize) -> Option<usize> {
    let span = text.get(from..to)?;
    let words = span.trim_start();
    words
        .starts_with(',')
        .then(|| from + (span.len() - words.len()))
}

pub(super) fn lead_words(text: &str, from: usize, to: usize) -> Option<Spanned<String>> {
    let span = text.get(from..to)?;
    if span.trim_start().starts_with(',') {
        return None;
    }
    let head = span.trim_end();
    let head = head.strip_suffix(',').unwrap_or(head).trim();
    let head = head[names::strip_leading_signal(head)..].trim_start();
    let head = head.strip_prefix(',').unwrap_or(head).trim();
    // What the signal table does not read as part of a signal when commas set it off:
    // `See, generally, Schofield, ...`, `See, e. g., ...`.
    let head = ["generally", "e.g.", "e. g."]
        .iter()
        .find_map(|m| {
            let rest = head.strip_prefix(m)?;
            rest.starts_with([',', ' '])
                .then(|| rest.trim_start_matches(',').trim_start())
        })
        .unwrap_or(head);
    if head.is_empty() {
        return None;
    }
    // `head` is a slice of `span`, so its offset is exact even where the same words
    // appear twice.
    let off = from + (head.as_ptr() as usize - span.as_ptr() as usize);
    Some(Spanned::new(head.to_string(), off, off + head.len()))
}

/// Whether only whitespace stands between `at` and the start of its line in the original,
/// or of the block itself. Only plain text keeps its lines as segments, one to a line: a
/// styled block's segments start wherever its markup was taken out, `*84 Lumber Co.*`,
/// and it has no lines to ask about.
pub(super) fn opens_a_line(block: &Block, at: usize) -> bool {
    if block.has_style_info {
        return false;
    }
    let mut i = match block.segments.binary_search_by_key(&at, |s| s.clean_start) {
        Ok(i) => i,
        Err(0) => return block.text.get(..at).is_some_and(|g| g.trim().is_empty()),
        Err(i) => i - 1,
    };
    // A space folded from a no-break one is a segment of its own, and so is what follows
    // it; neither starts a line, so walk back to the segment that does.
    while i > 0 && (block.segments[i].is_fold() || block.segments[i - 1].is_fold()) {
        i -= 1;
    }
    let line = block.segments[i].clean_start;
    block
        .text
        .get(line..at)
        .is_some_and(|gap| gap.trim().is_empty())
}

/// Where a case name starting at `start` starts once a number with a line break on either
/// side of it is taken off its front. Text pulled out of a PDF runs a footnote's number
/// into the note's first words, `16 Zinermon v. Burch`, and a table of authorities' page
/// into the name on the next line, `... 29 EPA v. Mink`. Anywhere else a number in front of
/// a name is part of it: `See 84 Lumber Co. v. NLRB`.
pub(crate) fn without_line_number(block: &Block, start: usize, end: usize) -> usize {
    let Some(name) = block.text.get(start..end) else {
        return start;
    };
    let word_end = name.find(char::is_whitespace).unwrap_or(name.len());
    // A numbered line's number may carry its period: `5. Henry Cappellini et al.`
    let word = name[..word_end]
        .strip_suffix('.')
        .unwrap_or(&name[..word_end]);
    let (digits, range) = word.split_at(
        word.find(|c: char| !c.is_ascii_digit())
            .unwrap_or(word.len()),
    );
    let range_ok = range.is_empty()
        || range.strip_prefix(['-', '\u{2013}']).is_some_and(|r| {
            !r.is_empty() && r.len() <= 4 && r.bytes().all(|b| b.is_ascii_digit())
        });
    if digits.is_empty() || digits.len() > 4 || !range_ok {
        return start;
    }
    let words = name[word_end..].trim_start();
    if !words.starts_with(char::is_uppercase) {
        return start;
    }
    let name_at = start + (name.len() - words.len());
    if opens_a_line(block, start) || opens_a_line(block, name_at) {
        name_at
    } else {
        start
    }
}

/// A case name read from the text, and the label [`Scanner::without_label`] took off its
/// front, if any. Kept together so that a name rejected later takes its label with it.
pub(super) struct NameRead {
    pub(super) name: Spanned<String>,
    pub(super) label: Option<Range<usize>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum HitKind {
    CaseCore,
    CaseShort,
    CaseShortUnknown,
    CaseUnknown,
    Unreported,
    /// A public domain citation whose identifier is spelled like a reporter: `2009 S.D. 78`.
    PublicDomainNamed,
    Secondary,
    Id,
    Supra,
    Statute,
    /// A state statutory compilation or a model code — ALWD App. 1 and Ch. 30.
    Code,
    Url,
    /// An enacted law that is not a code section: a session law, or a Canadian statute.
    EnactedLaw,
    /// McGill 3.5, a neutral citation.
    Neutral,
    /// The same shape with a court identifier the table does not hold.
    NeutralUnknown,
}

#[derive(Debug, Clone)]
pub(super) struct Hit {
    pub(super) kind: HitKind,
    pub(super) start: usize,
    pub(super) end: usize,
}

/// Finds the citations in a document: matches the compiled patterns against each block's
/// text, ranks the hits where they overlap, and expands each one it keeps into a
/// [`Citation`].
///
/// [`crate::Linter::scan`] is the route every lint takes, and it sets
/// `require_citation_context` from the configuration. A scanner built with
/// [`Scanner::new`] alone keeps the default.
pub struct Scanner<'engine> {
    /// The patterns matched against the text, compiled from `tables`.
    pub patterns: &'engine Patterns,
    /// The tables a hit's reporter, court and code are resolved against.
    pub tables: &'engine Tables,
    /// Whether a citation found only by the generic `volume abbreviation page` shape, and
    /// not by the curated reporter alternation, needs something around it to show that it
    /// is one: a case name before it, a year after it, or a citation it follows. On by
    /// default, and set from `[options] require_citation_context`. Off, more is found, at
    /// the cost of false positives in ordinary prose.
    pub require_citation_context: bool,
}

impl<'engine> Scanner<'engine> {
    /// A scanner that matches `patterns` and resolves against `tables`, the tables those
    /// patterns were compiled from, with `require_citation_context` on.
    pub fn new(patterns: &'engine Patterns, tables: &'engine Tables) -> Self {
        Scanner {
            patterns,
            tables,
            require_citation_context: true,
        }
    }

    /// Every citation in `doc`, block by block in document order, gathered into
    /// string-citation groups — consecutive citations separated only by `;` and perhaps a
    /// signal — with the signal each one carries.
    #[must_use]
    pub fn scan_document(&self, doc: &Document) -> ParsedDocument {
        let mut citations = Vec::new();
        for block in &doc.blocks {
            citations.extend(self.scan_block(block));
        }
        let group_sizes = group::assign_groups(&mut citations, doc);
        ParsedDocument {
            citations,
            group_sizes,
        }
    }

    pub(super) fn scan_block(&self, block: &Block) -> Vec<Citation> {
        let text = &block.text;
        let p = self.patterns;
        let mut hits: Vec<Hit> = Vec::new();

        for m in p.case_core.find_iter(text) {
            hits.push(Hit {
                kind: HitKind::CaseCore,
                start: m.start(),
                end: m.end(),
            });
        }
        self.pincite_hits(text, &p.case_short, HitKind::CaseShort, &mut hits, |_| true);
        self.pincite_hits(
            text,
            &p.case_short_unknown,
            HitKind::CaseShortUnknown,
            &mut hits,
            |c| {
                let rep = c.name("rep").map(|m| m.as_str().trim_end()).unwrap_or("");
                // An abbreviation that does not end the way one does is a reporter only
                // if the table spells it that way: `139 Hawai'i at 165`, not `5 Members
                // at 10`.
                let shaped = rep.ends_with('.')
                    || rep.ends_with(|c: char| c.is_ascii_digit() || c == 'd' || c == 'h');
                if !shaped && self.tables.reporter(rep).is_none() {
                    return false;
                }
                // `90 Fed. Reg. at 10513`, `150 Cong. Rec. at 13,670`: `Reg.` and `Rec.`
                // end a record citation's abbreviation too often to be let through on
                // their own, but the two official records are cited exactly like a
                // periodical.
                data::is_official_record(rep) || case::keep_unknown_reporter_hit(rep, self.tables)
            },
        );
        // A cursor rather than `find_iter`, because a hit that ran into the next citation
        // is trimmed back and the scan has to resume from the TRIM, not from where the
        // greedy match ended. `42 U.S.C. § 1983, 17 C.F.R. § 240.10b-5` is one pattern
        // matching twice: the first match swallowed `, 17`, and `find_iter` then carried
        // on past it, so the C.F.R. citation was never looked for at all.
        scan_trimmed(text, &p.statute, HitKind::Statute, &mut hits);
        for code in [p.code.as_ref(), p.code_act.as_ref()].into_iter().flatten() {
            scan_trimmed(text, code, HitKind::Code, &mut hits);
        }
        // One pass over the unknown-reporter shape, offering both readings of it. A journal
        // abbreviation gets a `Secondary` hit as well as a `CaseUnknown` one and wins the
        // overlap on specificity; the two were separate loops until the second scan of a
        // 200,000-paragraph document started showing up in the timings.
        for m in p.case_unknown.find_iter(text) {
            let Some([_, rep, _]) = unknown_parts(m.as_str()) else {
                continue;
            };
            let rep = rep.as_str().trim_end();
            // A reporter the table holds is a reporter, whatever its abbreviation looks
            // like: `La. Ann.` is the Louisiana Annual Reports, not an annal, and offering
            // it as a periodical as well let the periodical win the overlap. Measured on
            // a corpus of opinions, every `La. Ann.` citation went to Other Authorities.
            let periodical = data::looks_like_periodical(rep)
                && (data::is_official_record(rep) || self.tables.reporter(rep).is_none());
            let keep = case::keep_unknown_reporter_hit(rep, self.tables);
            if !periodical && !keep {
                continue;
            }
            if periodical {
                hits.push(Hit {
                    kind: HitKind::Secondary,
                    start: m.start(),
                    end: m.end(),
                });
            }
            if keep {
                hits.push(Hit {
                    kind: HitKind::CaseUnknown,
                    start: m.start(),
                    end: m.end(),
                });
            }
        }
        self.pincite_hits(text, &p.id, HitKind::Id, &mut hits, |_| true);
        self.pincite_hits(text, &p.supra, HitKind::Supra, &mut hits, |_| true);
        for m in p.url.find_iter(text) {
            hits.push(Hit {
                kind: HitKind::Url,
                start: m.start(),
                end: m.end(),
            });
        }
        for m in p.unreported.find_iter(text) {
            hits.push(Hit {
                kind: HitKind::Unreported,
                start: m.start(),
                end: m.end(),
            });
        }
        // Entering the pattern costs more than looking for the identifiers it needs, and
        // nearly every paragraph has none of them.
        let named_possible = [
            "S.D", "S. D", "Ark.", "Guam", "V.I", "V. I", "COA", " MP ", "TSPR", "PRSC",
        ]
        .iter()
        .any(|n| text.contains(n));
        for m in p
            .neutral_named
            .find_iter(if named_possible { text } else { "" })
        {
            hits.push(Hit {
                kind: HitKind::PublicDomainNamed,
                start: m.start(),
                end: m.end(),
            });
        }
        // `2020-Ohio-6898` cannot exist without a hyphen, and most paragraphs of most
        // documents have none. The byte scan is far cheaper than entering the regex, and
        // on a document of 200,000 short paragraphs that difference is the whole cost of
        // the pattern.
        if text.as_bytes().contains(&b'-') {
            for m in p.neutral_hyphenated.find_iter(text) {
                hits.push(Hit {
                    kind: HitKind::Unreported,
                    start: m.start(),
                    end: m.end(),
                });
            }
            for m in p.tax_court_memo.find_iter(text) {
                hits.push(Hit {
                    kind: HitKind::Unreported,
                    start: m.start(),
                    end: m.end(),
                });
            }
        }
        if let Some(re) = p.neutral.as_ref() {
            for m in re.find_iter(text) {
                hits.push(Hit {
                    kind: HitKind::Neutral,
                    start: m.start(),
                    end: m.end(),
                });
            }
        }
        if let Some(re) = p.neutral_loose.as_ref() {
            for m in re.find_iter(text) {
                hits.push(Hit {
                    kind: HitKind::NeutralUnknown,
                    start: m.start(),
                    end: m.end(),
                });
            }
        }
        for m in p.book.find_iter(text) {
            // A book is `Author, Title`, and `Md. Code Ann., Crim. Law` has that shape:
            // a comma with capitalised text on both sides. Maryland is the one code in
            // the table whose name carries a comma, and the book reading starts EARLIER
            // than the code reading — at the signal or the sentence, not at `Md.` — so
            // the resolution below, which sorts by start before it compares specificity,
            // kept the book and threw the code away. `See Md. Code Ann., Crim. Law
            // § 3-203 (West, 2024).` landed in Other Authorities and every code rule was
            // silent on it, while the same text with nothing in front of it parsed
            // correctly.
            //
            // Rather than reorder the resolution — kept hits are disjoint and ascending
            // because it sorts by start, and the loop below depends on that — a book hit
            // that has a code citation inside it is simply not offered. A work whose
            // title is a statutory code is not a book.
            if let Some(code) = p.code.as_ref() {
                let inner = &text[m.start()..m.end()];
                if self.tables.code(code_name(code, inner)).is_some() {
                    continue;
                }
            }
            hits.push(Hit {
                kind: HitKind::Secondary,
                start: m.start(),
                end: m.end(),
            });
        }
        for m in p.enacted_law.find_iter(text) {
            hits.push(Hit {
                kind: HitKind::EnactedLaw,
                start: m.start(),
                end: m.end(),
            });
        }

        // Resolve overlaps: prefer the more specific kind, then the longer match.
        hits.sort_by(|a, b| {
            a.start
                .cmp(&b.start)
                .then_with(|| specificity(b.kind).cmp(&specificity(a.kind)))
                .then_with(|| (b.end - b.start).cmp(&(a.end - a.start)))
        });
        // Hits arrive sorted by start, and kept hits never overlap, so their ends
        // increase too: only the most recently kept hit can overlap the next candidate.
        // Comparing against all of them made a paragraph with thousands of citations
        // quadratic.
        let mut kept: Vec<Hit> = Vec::new();
        for h in hits {
            if kept.last().is_some_and(|k| h.start < k.end) {
                continue;
            }
            kept.push(h);
        }
        debug_assert!(
            kept.windows(2).all(|w| w[0].end <= w[1].start),
            "kept hits must be disjoint and ordered"
        );
        kept.sort_by_key(|h| h.start);

        let mut out = Vec::new();
        let mut left_bound = 0usize;
        for h in &kept {
            if let Some(c) = self.build(block, h, left_bound) {
                out.push(c);
            }
            left_bound = h.end;
        }
        out.sort_by_key(|c| (c.start, c.end));
        // A citation whose range lies within another's is inside that citation's
        // parenthetical (`(citing A; B)`, `(quoting X)`). Sorted by start, the enclosing
        // citation always comes first, so one backward look per citation suffices.
        let mut enclosing_end = 0usize;
        for c in out.iter_mut() {
            if c.start < enclosing_end && c.end <= enclosing_end {
                c.nested = true;
            } else {
                enclosing_end = enclosing_end.max(c.end);
            }
        }
        out
    }

    pub(super) fn build(&self, block: &Block, hit: &Hit, left: usize) -> Option<Citation> {
        let text = &block.text;
        match hit.kind {
            HitKind::CaseCore => self.build_case_core(block, hit, false, left),
            HitKind::CaseUnknown => self.build_case_core(block, hit, true, left),
            HitKind::CaseShort | HitKind::CaseShortUnknown => {
                self.build_case_short(block, hit, left)
            }
            HitKind::Unreported | HitKind::PublicDomainNamed => {
                self.build_unreported(block, hit, left)
            }
            HitKind::Secondary => self.build_secondary(block, hit, left),
            HitKind::EnactedLaw => self.build_enacted_law(block, hit, left),
            HitKind::Neutral => self.build_neutral(block, hit, left, true),
            HitKind::NeutralUnknown => self.build_neutral(block, hit, left, false),
            HitKind::Id => self.build_id(block, hit),
            HitKind::Supra => self.build_supra(block, hit, left),
            HitKind::Statute => self.build_statute(block, hit),
            HitKind::Code => self.build_code(block, hit),
            HitKind::Url => {
                // `[https://perma.cc/...]` is the archived copy that Rule 37.3(c) sets in
                // brackets after a URL, not an internet source with a date of its own.
                if text[..hit.start].ends_with('[') {
                    return None;
                }
                // The pattern is greedy to the next space; give back the sentence's own
                // punctuation so the reported span is the address and nothing else.
                let raw = &text[hit.start..hit.end];
                let trimmed = raw.trim_end_matches(['.', ',', ';', ':', '!', '?']);
                if trimmed.is_empty() {
                    return None;
                }
                let hit = &Hit {
                    kind: hit.kind,
                    start: hit.start,
                    end: hit.start + trimmed.len(),
                };
                let url = trimmed.to_string();
                // The date may sit on either side of the address, and how far away is a
                // matter of how much the citation says between them, not of a number of
                // bytes. 38.1(e)(2) puts "last visited" after the preservation location,
                // and 38.1(g) puts a pathway parenthetical before that: `https://example.org/
                // (click "Archives," then scroll to the 2019 index) (on file with author)
                // (last visited Feb. 14, 2026)`. And a URL appended to a citation that
                // already gives a date needs no second one — `... (Aug. 23, 2016),
                // http://...` — however long the parentheticals between them: a thesis's
                // `(May 5, 2017) (Ph.D. dissertation, Example University), http://`.
                // So both sides are read to the edge of this citation's clause, and no
                // further: a date belongs to the citation it is in.
                let after = &text[hit.end..url_clause_end(text, hit.end)];
                let before = &text[url_clause_start(text, hit.start)..hit.start];
                let has_date = after.contains("last visited")
                    || after.contains("last updated")
                    || self.patterns.trailing_year.is_match(after.trim_end())
                    || dated_parenthetical().is_match(after)
                    || dated_parenthetical().is_match(before)
                    // A source cited in print form and then given its address dates itself
                    // where its own rule says: a periodical's issue (28.3(d), `Dec. 2011, at
                    // 1, http://...`), a treaty's signing (`May 11, 2011, C.E.T.S. No. 210,
                    // http://...`).
                    || written_date().is_match(before)
                    || social_media_profile(before, &url);
                Some(Citation {
                    block: block.index,
                    start: hit.start,
                    end: hit.end,
                    kind: CiteKind::Url(UrlCite {
                        url: Spanned::new(url, hit.start, hit.end),
                        has_date,
                    }),
                    signal: None,
                    group: 0,
                    position: 0,
                    nested: false,
                    label: None,
                })
            }
        }
    }

    /// A case name read from the text, less any label in front of it that the typeface
    /// sets apart: `**Citation** *Commonwealth v. Sinai*`. `full` is false for the name of
    /// a short form. See [`label_trimmed_start`].
    ///
    /// The citation starts where the name now does, because every builder starts it
    /// there, and what was taken off travels with the name for [`Citation::label`]: the
    /// rules that read what is in front of a citation must not read the label as prose.
    /// A builder that goes on to reject the name drops the label with it.
    ///
    /// Only under the American tables: the labels are English, and McGill is left
    /// exactly as it was. The neutral-citation builder, which only the Canadian tables
    /// reach, does not ask.
    ///
    /// A footnote's number or a page that a line break sets off from the name is taken off
    /// first, and is no label.
    pub(super) fn without_label(
        &self,
        block: &Block,
        (start, end): (usize, usize),
        full: bool,
    ) -> NameRead {
        let text = &block.text;
        let start = without_line_number(block, start, end);
        let from = if self.patterns.system == System::Us {
            names::label_trimmed_start(block, start, end, full)
        } else {
            start
        };
        NameRead {
            name: Spanned::new(text[from..end].to_string(), from, end),
            label: (from > start).then(|| start..start + text[start..from].trim_end().len()),
        }
    }

    /// McGill 3.4 and 3.7.1: the year that opens a Canadian citation, and where the citation
    /// therefore starts. Returns the bracket form with the year, and the new start.
    pub(super) fn read_leading_year(
        &self,
        text: &str,
        volume_start: usize,
        left: usize,
    ) -> (Option<(YearBrackets, Spanned<i32>)>, usize) {
        let Some(re) = self.patterns.leading_year.as_ref() else {
            return (None, volume_start);
        };
        let lo = source::floor_char_boundary(text, volume_start.saturating_sub(12)).max(left);
        if lo >= volume_start {
            return (None, volume_start);
        }
        let Some(caps) = re.captures(&text[lo..volume_start]) else {
            return (None, volume_start);
        };
        let whole = caps.get(0).expect("whole match");
        let (brackets, m) = match (caps.name("square"), caps.name("round")) {
            (Some(m), _) => (YearBrackets::Square, m),
            (_, Some(m)) => (YearBrackets::Round, m),
            _ => return (None, volume_start),
        };
        let year: i32 = match m.as_str().parse() {
            Ok(y) => y,
            Err(_) => return (None, volume_start),
        };
        (
            Some((brackets, Spanned::new(year, lo + m.start(), lo + m.end()))),
            lo + whole.start(),
        )
    }

    /// Hits for a pattern ending in a pincite, with a pincite that runs on into a
    /// parallel citation's volume cut back and the scan resumed at the cut.
    ///
    /// `find_iter` resumes past the end of each match, so a pincite that swallowed the
    /// `95` out of `152 Wash. 2d at 219, 95 P.3d at 350` took the parallel authority with
    /// it: the scan restarted after the volume, never saw the reporter, and `95 P.3d at
    /// 350` reached neither a rule nor the table of authorities. `Id. at 52, 570 A.2d at
    /// 853` lost its parallel citation the same way. Cutting the hit where the pincite
    /// really ends leaves the second authority there to be found. The full citation form
    /// has always done this; the forms that reach a pincite through `at` did not.
    pub(super) fn pincite_hits(
        &self,
        text: &str,
        re: &Regex,
        kind: HitKind,
        hits: &mut Vec<Hit>,
        keep: impl Fn(&Captures) -> bool,
    ) {
        let mut from = 0usize;
        while from <= text.len() {
            let Some(c) = re.captures_at(text, from) else {
                break;
            };
            let m = c.get(0).expect("whole match");
            let end = match c.name("pin") {
                Some(pin) => {
                    self.truncate_pincite_before_parallel(
                        text,
                        pin.as_str(),
                        pin.start() + pin.as_str().trim_end().len(),
                    )
                    .1
                }
                None => m.end(),
            };
            if keep(&c) {
                hits.push(Hit {
                    kind,
                    start: m.start(),
                    end,
                });
            }
            // Never stand still: a zero-width or fully-truncated match would loop.
            from = end.max(m.start() + 1);
        }
    }

    /// Does a reporter, of any table, open `rest`? The curated alternation answers for most;
    /// the imported reporters — `L.R.A.`, `Am. St. Rep.`, `O.O.3d` — are reached by shape
    /// and looked up, as everywhere else.
    pub(super) fn reporter_opens(&self, rest: &str) -> bool {
        if self.patterns.reporter_follows.is_match(rest) {
            return true;
        }
        let shape = regex!(
            r"^\s*(?P<rep>(?:(?:[A-Z][A-Za-z'\x{2019}&.]{0,14}\.?|&)\s*){0,3}[A-Z][A-Za-z'\x{2019}&.]{0,16}\.?(?:\s*[0-9](?:d|th|st|nd|rd))?)\s*(?:[0-9]{1,5}|_{2,})\b"
        );
        shape
            .captures(rest)
            .and_then(|c| c.name("rep"))
            .is_some_and(|rep| self.tables.reporter(rep.as_str().trim()).is_some())
    }

    /// Is the text after a citation's page a parallel citation — a volume and a reporter —
    /// rather than a pinpoint? `2016 OK 37, 369 P.3d 1068`: `369` is not a paragraph.
    pub(super) fn parallel_citation_follows(&self, after: &str) -> bool {
        if self.patterns.parallel_follows.is_match(after) {
            return true;
        }
        let vol = regex!(r"^\s*,\s*[0-9]{1,4}\s+");
        if vol
            .find(after)
            .is_some_and(|m| self.reporter_opens(&after[m.end()..]))
        {
            return true;
        }
        let comma = regex!(r"^\s*,\s*");
        comma
            .find(after)
            .is_some_and(|m| self.identifier_opens(&after[m.end()..]))
    }

    /// Does `rest` open with a citation whose volume slot is a year — a database
    /// identifier or a public domain citation? Ohio's form puts its identifier between
    /// the official and the regional reporter, `166 Ohio St.3d 479, 2021-Ohio-4465, 187
    /// N.E.3d 510`, and Arkansas may put a database citation after its own, `2011 Ark. 474,
    /// at 3, 2011 Ark. LEXIS 561`. Without this the year was read as a pinpoint page of the
    /// citation before it, and the identifier lost its year.
    pub(super) fn identifier_opens(&self, rest: &str) -> bool {
        if !rest.starts_with(|c: char| c.is_ascii_digit()) {
            return false;
        }
        // Only the head is looked at: the patterns are unanchored, and the rest of the
        // paragraph is no business of this test.
        let mut cut = rest.len().min(48);
        while !rest.is_char_boundary(cut) {
            cut -= 1;
        }
        let head = &rest[..cut];
        let p = self.patterns;
        [&p.unreported, &p.neutral_hyphenated, &p.neutral_named]
            .iter()
            .any(|re| re.find(head).is_some_and(|m| m.start() == 0))
    }

    /// Drop trailing components of a pincite that are really the volume of a parallel
    /// citation. Returns the kept text and its end offset.
    pub(super) fn truncate_pincite_before_parallel(
        &self,
        text: &str,
        raw: &str,
        mut end: usize,
    ) -> (String, usize) {
        let mut kept = raw.trim_end().to_string();
        for _ in 0..4 {
            let rest = &text[end.min(text.len())..];
            let Some(cut) = kept.rfind(',') else { break };
            // `at 3, 2011 Ark. LEXIS 561`: the last component is the year of the identifier
            // that follows, which only reads as one with the rest of it.
            let last = kept[cut + 1..].trim_start();
            let opens = self.reporter_opens(rest)
                || (last.len() == 4 && {
                    let head: String = last.chars().chain(rest.chars().take(44)).collect();
                    self.identifier_opens(&head)
                });
            if !opens {
                break;
            }
            let before = kept.len();
            kept.truncate(cut);
            kept = kept.trim_end().to_string();
            // Everything dropped — the comma, the last component, and any whitespace
            // that preceded the comma — comes off the end offset.
            end -= before - kept.len();
        }
        (kept, end)
    }

    /// Read the trailing parentheticals of a citation, identifying the court-and-date one.
    #[expect(
        clippy::type_complexity,
        reason = "destructured where it is called, by each scanner that reads a citation's parentheticals"
    )]
    pub(super) fn read_parentheticals(
        &self,
        text: &str,
        from: usize,
    ) -> (
        Option<Spanned<String>>,
        Option<Spanned<String>>,
        Option<Spanned<i32>>,
        Vec<Spanned<String>>,
        usize,
    ) {
        let mut paren = None;
        let mut court = None;
        let mut year = None;
        let mut extras = Vec::new();
        let mut i = parse::skip_whitespace(text, from);
        let mut consumed_end = from;
        let mut guard = 0;
        while i < text.len() && text.as_bytes()[i] == b'(' && guard < 8 {
            guard += 1;
            let Some(Paren { inner: span, after }) = paren::read_paren(text, i) else {
                break;
            };
            let (inner_s, inner_e) = (span.start, span.end);
            let inner = &text[inner_s..inner_e];
            let sp = Spanned::new(inner.to_string(), inner_s, inner_e);
            // A parenthetical is the court-and-date one only if what precedes its year
            // looks like a court, not an explanatory phrase that happens to end in digits
            // (`citing 42 U.S.C. § 1983`).
            let shaped = |inner: &str, year_start: usize| {
                // Georgia's reports carry the regional parallel in parentheses, `236 Ga.
                // 804 (225 S.E.2d 241) (1976)`: a volume, a reporter and a page, whose page
                // is no year and whose reporter is no court.
                if regex!(r"^\s*[0-9]{1,4}\s+(?P<rep>[^()]+?)\s+[0-9]{1,5}\s*$")
                    .captures(inner)
                    .is_some_and(|c| self.tables.reporter(&c["rep"]).is_some())
                {
                    return false;
                }
                let head = &inner[..year_start];
                if self.patterns.court_date_shape.is_match(head) {
                    return true;
                }
                // A court name written out rather than abbreviated carries lower-case
                // connecting words — `Ohio Court of App.` — which the shape rejects.
                // Admit those only when the words really do name a court, so that an
                // explanatory parenthetical ending in a year is still read as prose and
                // not as a date of decision: `interpreting the Securities Exchange Act
                // of 1934` names no court and stays an explanatory parenthetical.
                //
                // A name that says it is a court — `Tenn. Court of Criminal Appeals`,
                // `Middle District of Alabama` — is one even where the table cannot place
                // it: the year is the year of decision, and what is wrong is the court's
                // form, which `court-unknown` can say. Reporting the year as missing sent
                // the writer looking for something that was there.
                court_head(self.patterns, head).is_some_and(|(name, _)| {
                    self.tables.court(&name).is_some() || names_a_court(&name)
                })
            };
            // McGill 3.9 gives the court and jurisdiction in a parenthetical of their own,
            // with no date: the year sits at the front of the citation under 3.6, or in
            // the neutral citation under 3.5. An American citation with a court and no
            // year is a citation missing its date (ALWD 19.7), so this is only read where
            // the Canadian tables are in use.
            let court_only = self.patterns.system == System::Ca
                && paren.is_none()
                && extras.is_empty()
                && self
                    .patterns
                    .trailing_year
                    .captures(inner.trim_end())
                    .is_none()
                && self.tables.court(inner.trim()).is_some();
            if court_only {
                let t = inner.trim();
                let off = inner.find(t).unwrap_or(0);
                court = Some(Spanned::new(
                    t.to_string(),
                    inner_s + off,
                    inner_s + off + t.len(),
                ));
                paren = Some(sp);
            // The court-and-date parenthetical is the first one that looks like a court and
            // a date — not merely the first one there is. Georgia writes the parallel
            // citations in a parenthetical of their own and the date in the next:
            // `442 U.S. 330, 339 (99 SCt 2326, 60 LE2d 931) (1979)`, which appears 3,577
            // times in 43,865 opinions. Requiring the date to come first reported every one
            // of them as a citation with no date.
            } else if paren.is_none() {
                if let Some(ym) = self
                    .patterns
                    .trailing_year
                    .captures(inner.trim_end())
                    .filter(|c| shaped(inner, c.name("year").map(|m| m.start()).unwrap_or(0)))
                {
                    let ym = ym.name("year").expect("named group");
                    let yv: i32 = ym.as_str().parse().unwrap_or(0);
                    year = Some(Spanned::new(yv, inner_s + ym.start(), inner_s + ym.end()));
                    // Court text is everything before the year, less any month/day.
                    if let Some((ht, off)) = court_head(self.patterns, &inner[..ym.start()]) {
                        let end = inner_s + off + ht.len();
                        court = Some(Spanned::new(ht, inner_s + off, end));
                    }
                    paren = Some(sp);
                } else {
                    extras.push(sp);
                }
            } else {
                extras.push(sp);
            }
            consumed_end = after;
            i = parse::skip_whitespace(text, after);
        }
        (paren, court, year, extras, consumed_end.max(from))
    }
}

/// The court named in a court-and-date parenthetical: everything before the year, less
/// any month and day and the comma that separated them. Returns the text and its offset
/// within `head`.
///
/// Both the test for whether a parenthetical is a court-and-date one and the extraction
/// of the court read this, so the two cannot disagree about where the court ends.
fn court_head(pats: &Patterns, head: &str) -> Option<(String, usize)> {
    let cut = pats.trailing_date.replace(head, "");
    let cut = cut.trim_end().trim_end_matches(',');
    // ALWD 19.6(c)(1) puts a Justice sitting as Circuit Justice before the court:
    // `(Kennedy, Circuit Justice, 9th Cir. 1986)`. The court is what follows.
    let cut = match cut.find("Circuit Justice,") {
        Some(i) => &cut[i + "Circuit Justice,".len()..],
        None => cut,
    };
    // A nested group — `(7th Cir. (Ill.) 2011)` — is not part of the court's name. 19.6(c)(1)
    // prints that very citation as Incorrect, so the state has to come off before the court
    // is looked up; leaving it on lost the year and reported the date as missing instead.
    let stripped;
    let cut = match (cut.find('('), cut.rfind(')')) {
        (Some(a), Some(b)) if b > a => {
            stripped = format!("{}{}", &cut[..a], &cut[b + 1..]);
            stripped.as_str()
        }
        _ => cut,
    };
    let name = cut.trim();
    if name.is_empty() {
        return None;
    }
    // The month and day come off the end, so an offset into the shortened text is still
    // an offset into `head`.
    Some((name.to_string(), cut.find(name).unwrap_or(0)))
}

/// Is `name` written as a court's name: capitalised words, a word that only a court's
/// name carries, and no lower-case word but the connectives of one? `Act of` is not;
/// `Tenn. Court of Criminal Appeals` is. Something has to say whose court it is, so the
/// court word cannot come first: `Court of Appeals` alone names no court at all.
fn names_a_court(name: &str) -> bool {
    let court_word = regex!(
        r"\b(?:Court|Ct\.|Appeals|App\.|District|Dist\.|Circuit|Cir\.|Division|Div\.|Tribunal)(?:\s|$)"
    );
    court_word.is_match(name)
        && !court_word.find(name).is_some_and(|m| m.start() == 0)
        && name.split_whitespace().all(|w| {
            w.starts_with(|c: char| c.is_uppercase() || c.is_ascii_digit())
                || matches!(w, "of" | "the" | "for" | "and" | "&" | "banc" | "en")
        })
}

/// The `code` capture of a match of the code pattern, for asking the table about it.
fn code_name<'t>(re: &Regex, text: &'t str) -> &'t str {
    re.captures(text)
        .and_then(|c| c.name("code"))
        .map_or("", |m| m.as_str().trim())
}

/// One part of a match: its text and where it is in the haystack, read as a
/// `regex::Match` is.
#[derive(Debug, Clone, Copy)]
pub(in crate::parse) struct Part<'haystack> {
    pub(super) haystack: &'haystack str,
    pub(super) start: usize,
    pub(super) end: usize,
}

impl<'haystack> Part<'haystack> {
    pub(in crate::parse) fn of(m: Match<'haystack>) -> Part<'haystack> {
        // The match's own haystack, re-sliced: `as_str` is `haystack[start..end]`.
        Part {
            haystack: m.as_str(),
            start: m.start(),
            end: m.end(),
        }
    }

    pub(in crate::parse) fn start(&self) -> usize {
        self.start
    }

    pub(in crate::parse) fn end(&self) -> usize {
        self.end
    }

    pub(in crate::parse) fn as_str(&self) -> &'haystack str {
        self.haystack
    }
}

/// A `case_unknown` match split into its volume, reporter and page — as the pattern's
/// groups split it, without a capturing search for them.
///
/// A capturing search costs the bounded backtracker on top of the match, and the scan
/// asks for the reporter of every volume-word-number shape in a document, nearly all of
/// which it then discards. The split is not a guess: the volume is the digits that open
/// the match, the page is the digits (or underscores) that close it, and the reporter is
/// what is left once the whitespace after the volume is gone, trailing whitespace and
/// all — the pattern's reporter never ends in a digit, so nothing of the page can be
/// read into it.
pub(in crate::parse) fn unknown_parts(m: &str) -> Option<[Part<'_>; 3]> {
    let bytes = m.as_bytes();
    let vol_end = bytes.iter().take_while(|b| b.is_ascii_digit()).count();
    let page_start = if m.ends_with("__") {
        m.trim_end_matches('_').len()
    } else {
        m.len()
            - bytes
                .iter()
                .rev()
                .take_while(|b| b.is_ascii_digit())
                .count()
    };
    let rep_start = m.len() - m[vol_end..].trim_start().len();
    if vol_end == 0 || page_start == m.len() || rep_start >= page_start {
        return None;
    }
    let part = |start: usize, end: usize| Part {
        haystack: &m[start..end],
        start,
        end,
    };
    Some([
        part(0, vol_end),
        part(rep_start, page_start),
        part(page_start, m.len()),
    ])
}

/// Every match of `re` in `text`, each trimmed where it ran into the next citation, with
/// the scan resuming from the trim.
fn scan_trimmed(text: &str, re: &Regex, kind: HitKind, hits: &mut Vec<Hit>) {
    let mut from = 0usize;
    while from <= text.len() {
        let Some(m) = re.find_at(text, from) else {
            return;
        };
        let end = trim_at_next_citation(text, m.start(), m.end());
        hits.push(Hit {
            kind,
            start: m.start(),
            end,
        });
        // Always advance, even where the trim produced an empty match, or this loops.
        from = end.max(m.start() + 1);
    }
}

/// Where a statute or code hit really ends, when its number ran into the next citation.
///
/// The number pattern admits a comma-separated list of sections, and a list is exactly
/// what the start of another citation looks like: in `Cal. Penal Code § 187, 42 U.S.C.
/// § 1983` the `, 42` is read as a second section, so the whole thing became ONE citation
/// called `Cal. Penal Code §§ 187, 42`, the `42 U.S.C. § 1983` hit was dropped as
/// overlapping, and `section-symbol-plural` fired a false error asking for `§§`.
///
/// This has to be done to the HIT rather than in the builders. By the time a builder
/// truncates the number, the overlapping hit has already been discarded, so the second
/// citation is gone whatever the first one then says about itself.
///
/// A title number followed by a code name is the tell, and it is one a section list can
/// never wear: sections are not introduced by an abbreviation. Both builders share this,
/// because both patterns share the list syntax — `42 U.S.C. § 1983, 17 C.F.R.
/// § 240.10b-5` failed the same way.
fn trim_at_next_citation(text: &str, start: usize, end: usize) -> usize {
    let mut at = end;
    // At most a handful of list members; the loop is a guard, not a search.
    for _ in 0..8 {
        let slice = &text[start..at];
        let Some(comma) = slice.rfind(',') else {
            return at;
        };
        let member = slice[comma + 1..].trim();
        // The last list member has to be a bare number to be a title number.
        if member.is_empty() || !member.chars().all(|c| c.is_ascii_digit()) {
            return at;
        }
        // What follows the HIT decides it, not what is inside: the code name that gives
        // the game away sits past the end, because the number pattern stopped at the
        // digits. `, 42` then ` U.S.C.` is a title and its code; `, 1988` then ` (2018)`
        // is the second section of a list.
        let following = text[at.min(text.len())..].trim_start();
        let word: String = following.chars().take(10).collect();
        let abbreviation_shaped = word.chars().next().is_some_and(|c| c.is_ascii_uppercase())
            && word
                .split_whitespace()
                .next()
                .is_some_and(|w| w.contains('.'));
        if !abbreviation_shaped {
            return at;
        }
        at = start + comma;
    }
    at
}

fn specificity(k: HitKind) -> u8 {
    match k {
        // A neutral citation is the most specific shape there is: a year, a court the
        // table holds, and a decision number.
        HitKind::Neutral => 10,
        HitKind::CaseShort => 9,
        HitKind::CaseCore => 8,
        // Only ever offered where the known-reporter short form did not match.
        HitKind::CaseShortUnknown => 5,
        HitKind::Unreported => 7,
        // Above a reporter citation, which it always overlaps: `2009 S.D. 78` is also
        // volume 2008 of South Dakota Reports, a volume that was never printed.
        HitKind::PublicDomainNamed => 9,
        HitKind::Statute => 6,
        HitKind::Code => 6,
        // A periodical reading of `103 Harv. L. Rev. 405` beats the unknown-reporter
        // reading of the same text; it is only ever offered for journal abbreviations.
        HitKind::Secondary => 5,
        HitKind::CaseUnknown => 4,
        // Above a case only where they overlap, which they do not: `130 Stat. 376` is
        // not a reporter citation, because `Stat.` is in neither reporter table.
        HitKind::EnactedLaw => 6,
        // Only ever accepted where a style of cause precedes it.
        HitKind::NeutralUnknown => 1,
        HitKind::Supra => 3,
        HitKind::Id => 2,
        HitKind::Url => 0,
    }
}

/// A parenthetical carrying a four-digit year: `(2016)`, `(Aug. 23, 2016)`, or saying that
/// there is none: `(n.d.)`.
fn dated_parenthetical() -> &'static Regex {
    // 38.1(e)(1) asks for a timestamp where the source carries one, so the year is not
    // always the last thing inside the parentheses: `(Nov. 4, 2024, at 10:45 ET)`. Nor is
    // it always this century or the last: the Congressional Globe is `(1861)`, and a
    // URL appended to it under 22.10 is no more an undated web page than one appended to
    // `(1961)`. And 33.1(d) and 34.5(f) give an undated source `n.d.` in the date's
    // place, which is the date component, supplied.
    regex!(r"\([^()]*(?:\b(?:1[6-9]|20)[0-9]{2}\b|\bn\.\s?d\.)[^()]*\)")
}

/// A date written out in a citation rather than in parentheses: `Dec. 2011`, `Oct. 5,
/// 1884`, `Spring 2019`. The months are spelled out or abbreviated and nothing else, so
/// that `Novartis 2020` and `Marshall 1990` are not dates.
fn written_date() -> &'static Regex {
    regex!(
        r"\b(?:(?:Jan(?:uary)?|Feb(?:ruary)?|Mar(?:ch)?|Apr(?:il)?|May|June?|July?|Aug(?:ust)?|Sep(?:t|tember)?|Oct(?:ober)?|Nov(?:ember)?|Dec(?:ember)?)\.?\s+(?:[0-9]{1,2},\s+)?|(?:Spring|Summer|Fall|Autumn|Winter)\s+)(?:1[6-9]|20)[0-9]{2}\b"
    )
}

/// Where the clause holding a URL starts: the text a date before the address may sit in.
///
/// Back over whole parentheticals, to the semicolon that ends the citation before it in a
/// string or the period that ends the sentence before it — a period after a closing
/// parenthesis or a number, since `Nev.` and `Univ.` end nothing, or after a lowercase
/// word of four letters or more with a capital after it, which no abbreviation in a
/// citation is: `is famous. The text`. A URL inside a
/// parenthetical, `(Example Univ., Papers of a Territorial Judge, https://...)`, reads
/// on past its opening parenthesis to the date of the citation the parenthetical belongs
/// to.
fn url_clause_start(text: &str, url_start: usize) -> usize {
    // Far enough for any citation's parentheticals; a bound so a paragraph with no
    // punctuation in it does not make every address in it a scan of the whole paragraph.
    let floor = source::floor_char_boundary(text, url_start.saturating_sub(600));
    let bytes = text.as_bytes();
    let mut depth = 0i32;
    let mut i = url_start;
    while i > floor {
        i -= 1;
        match bytes[i] {
            b')' | b']' => depth += 1,
            b'(' | b'[' => depth -= 1,
            b';' if depth <= 0 => return i + 1,
            b'.' if depth <= 0
                && bytes.get(i + 1).is_some_and(u8::is_ascii_whitespace)
                && i > 0
                && (matches!(bytes[i - 1], b')' | b']') || bytes[i - 1].is_ascii_digit()) =>
            {
                return i + 1;
            }
            b'.' if depth <= 0 && ends_sentence(bytes, i) => return i + 1,
            _ => {}
        }
    }
    // `floor` is on a character boundary, and every return above is just past an ASCII
    // byte.
    floor
}

/// Is the period at `i` the end of a sentence of prose: after a lowercase word of four
/// letters or more, with a capital letter after the space that follows it?
fn ends_sentence(bytes: &[u8], i: usize) -> bool {
    let word = bytes[..i]
        .iter()
        .rev()
        .take_while(|b| b.is_ascii_alphabetic())
        .count();
    let next = bytes[i + 1..].iter().position(|b| !b.is_ascii_whitespace());
    word >= 4
        && bytes[i - word..i].iter().all(u8::is_ascii_lowercase)
        && next.is_some_and(|n| n > 0 && bytes[i + 1 + n].is_ascii_uppercase())
}

/// Where the clause holding a URL ends: the text a date after the address may sit in.
///
/// Forward over every parenthetical and bracketed preservation location, to the semicolon
/// or period that ends the citation. Semicolons inside a pathway parenthetical (38.1(g):
/// `(follow "Directions" hyperlink; then search ...)`) are not the end of anything.
fn url_clause_end(text: &str, url_end: usize) -> usize {
    let ceiling = source::ceil_char_boundary(text, (url_end + 600).min(text.len()));
    let bytes = text.as_bytes();
    let mut depth = 0i32;
    let mut i = url_end;
    while i < ceiling {
        match bytes[i] {
            b'(' | b'[' => depth += 1,
            b')' | b']' => depth -= 1,
            b';' if depth <= 0 => return i,
            b'.' if depth <= 0 && bytes.get(i + 1).is_none_or(|b| b.is_ascii_whitespace()) => {
                return i;
            }
            _ => {}
        }
        i += 1;
    }
    ceiling
}

/// A citation to a social-media profile, which 38.2(g) gives no date at all: it is cited
/// as 38.2(b)–(f) cite a post, but with no content type, no title and no date
/// parenthetical — `Libr. of Cong. (@librarycongress), Instagram,
/// https://www.instagram.com/librarycongress`. Recognised by that whole shape, handle
/// and all, and by an address that ends in the same handle: a post cited without its title
/// and date has an address that goes on past it.
fn social_media_profile(before: &str, url: &str) -> bool {
    let shape = regex!(r"^\s*[^(),]+\(@(?P<handle>[A-Za-z0-9_.]+)\),\s*[^(),]+,\s*$");
    let Some(handle) = shape
        .captures(before)
        .map(|c| c["handle"].to_ascii_lowercase())
    else {
        return false;
    };
    let path = url.trim_end_matches('/').to_ascii_lowercase();
    let last = path.rsplit('/').next().unwrap_or("");
    last.trim_start_matches('@') == handle
}

pub(super) fn pincite_after_page() -> &'static Regex {
    // `p.`/`pp.` is admitted so that `113, p. 164 (1973)` still parses as a citation
    // and Rule 12.1(c) can object to the abbreviation, rather than the scanner ending
    // the citation before its parenthetical and reporting the date as missing.
    regex!(&format!(
        r"^(?:\s*,{{1,2}}\s*(?P<at>at\s+)?|\s+(?P<at2>at\s+))(?P<pabbr>pp?\.\s*|pages?\s+)?(?P<pin>{pin})",
        pin = patterns::pin()
    ))
}
