//! Secondary sources: periodicals and books.

use regex::Match;

use super::scanner::{self, Hit, Scanner};
use crate::data;
use crate::parse::{self, Citation, CiteKind, Pincite, SecondaryCite, SourceKind, Spanned};
use crate::source::Block;

impl<'engine> Scanner<'engine> {
    /// A book or law review article. Nothing is checked, but `Id.` and `supra` after it
    /// need an antecedent to point at.
    pub(super) fn build_secondary(
        &self,
        block: &Block,
        hit: &Hit,
        left: usize,
    ) -> Option<Citation> {
        let text = &block.text;
        let slice = &text[hit.start..hit.end];
        let base = hit.start;
        let mut run_on = None;
        let mut source = SourceKind::Work;
        let mut number = (None, None);
        let (lead, periodical, pin_range, mut cite_end) = if let Some(c) =
            self.patterns.case_unknown.captures(slice)
        {
            let rep = c.name("rep")?;
            let page = c.name("page")?;
            let vol = c.name("vol")?;
            let rep_txt = rep.as_str().trim_end();
            let per = Spanned::new(
                rep_txt.to_string(),
                base + rep.start(),
                base + rep.start() + rep_txt.len(),
            );
            source = if data::is_register(rep_txt) {
                SourceKind::Register
            } else {
                SourceKind::Periodical
            };
            let at =
                |m: Match| Spanned::new(m.as_str().to_string(), base + m.start(), base + m.end());
            number = (Some(at(vol)), Some(at(page)));
            let lo = parse::clause_start(text, base).max(left);
            let lead = scanner::lead_words(text, lo, base);
            run_on = scanner::run_on_start(text, lo, base);
            (
                lead,
                Some(per),
                (base + page.start(), base + page.end()),
                base + page.end(),
            )
        } else {
            let c = self.patterns.book.captures(slice)?;
            let lead_m = c.name("lead")?;
            let pin = c.name("pin")?;
            // A book is its author and title. A lead that was nothing but a signal,
            // `See also, 12`, names no book.
            let lead = scanner::lead_words(text, base + lead_m.start(), base + lead_m.end())?;
            (
                Some(lead),
                None,
                (base + pin.start(), base + pin.end()),
                base + pin.end(),
            )
        };
        let mut pincite = None;
        if let Some(caps2) = scanner::pincite_after_page().captures(&text[cite_end..]) {
            let whole = caps2.get(0)?;
            let pin = caps2.name("pin")?;
            let raw = pin.as_str().trim().to_string();
            pincite = Some(Pincite {
                parts: parse::parse_pincite_parts(&raw),
                raw,
                start: cite_end + pin.start(),
                end: cite_end + pin.start() + pin.as_str().trim_end().len(),
                used_at: false,
                at_range: None,
                page_abbrev: None,
            });
            cite_end += whole.end();
        }
        let (_paren, _court, year, _extras, end_after) = self.read_parentheticals(text, cite_end);
        cite_end = end_after.max(pin_range.1);
        let start = lead.as_ref().map(|l| l.start).or(run_on).unwrap_or(base);
        Some(Citation {
            block: block.index,
            start,
            end: cite_end,
            kind: CiteKind::Secondary(SecondaryCite {
                source,
                lead,
                periodical,
                volume: number.0,
                page: number.1,
                year,
                pincite,
            }),
            signal: None,
            group: 0,
            position: 0,
            nested: false,
            label: None,
        })
    }
}
