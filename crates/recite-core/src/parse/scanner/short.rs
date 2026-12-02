//! The short forms: a case or periodical cited again, `Id.` and `supra`.

use regex::Captures;

use super::case;
use super::scanner::{self, Hit, Scanner};
use crate::data;
use crate::parse::{
    self, names, CaseCite, Citation, CiteKind, IdCite, Pincite, SecondaryCite, SourceKind, Spanned,
    SupraCite,
};
use crate::source::Block;

impl<'engine> Scanner<'engine> {
    pub(super) fn build_case_short(
        &self,
        block: &Block,
        hit: &Hit,
        left: usize,
    ) -> Option<Citation> {
        let text = &block.text;
        let slice = &text[hit.start..hit.end];
        let (caps, unknown) = match self.patterns.case_short.captures(slice) {
            Some(c) => (c, false),
            None => (self.patterns.case_short_unknown.captures(slice)?, true),
        };
        let base = hit.start;
        let vol_m = caps.name("vol")?;
        let rep_m = caps.name("rep")?;
        // As for the full citation (`case.rs`): `case_short` spells only the curated
        // reporters, so a generic hit on one the imported table holds is still a
        // known reporter. `36 Op. O.L.C. at 10` is a short form under 25.8(a), and its
        // full citation is accepted.
        let known = self.tables.reporter(rep_m.as_str().trim_end()).is_some();
        if unknown {
            let rep_txt = rep_m.as_str().trim_end();
            // `Easterbrook, Statutes' Domains, 50 U. Chi. L. Rev. at 544` is an article cited
            // again in the volume-and-journal shape writers use (28.7(a) would make it
            // `Easterbrook, supra, at 544`), and `130 Stat. at 380` is a session law's short
            // form (21.9): neither is a case cited to a reporter recite does not know.
            // A reporter the table holds is a reporter, whatever its abbreviation looks
            // like, as in the scan: `5 La. Ann. at 12` is the Louisiana Annual Reports.
            if data::looks_like_periodical(rep_txt)
                && (data::is_official_record(rep_txt) || self.tables.reporter(rep_txt).is_none())
            {
                return self.build_periodical_short(block, hit, &caps, left);
            }
            if !known && !case::plausible_unknown_reporter(rep_txt, self.tables) {
                return None;
            }
        }
        // A period the table's own form does not carry. Kept as a span so the rule can
        // point at it; scanning it here is what keeps `294 A.3d. at 243` a citation.
        let repdot = caps
            .name("repdot")
            .map(|m| (base + m.start(), base + m.end()));
        let pin_m = caps.name("pin")?;
        let volume: u32 = vol_m.as_str().parse().ok()?;
        let raw = pin_m.as_str().trim().to_string();
        let pincite = Pincite {
            parts: parse::parse_pincite_parts(&raw),
            raw,
            start: base + pin_m.start(),
            end: base + pin_m.start() + pin_m.as_str().trim_end().len(),
            used_at: true,
            at_range: None,
            page_abbrev: caps
                .name("pabbr")
                .map(|m| (base + m.start(), base + m.end())),
        };
        let mut cite_end = pincite.end;
        let (paren, court, year, extras, end_after) = self.read_parentheticals(text, cite_end);
        cite_end = end_after;

        let (name, label) = names::find_short_name(text, base, left)
            .map(|r| self.without_label(block, r, false))
            .map_or((None, None), |r| (Some(r.name), r.label));
        let start = name.as_ref().map(|n| n.start).unwrap_or(base);

        Some(Citation {
            block: block.index,
            start,
            end: cite_end,
            kind: CiteKind::Case(CaseCite {
                name,
                volume: Spanned::new(volume, base + vol_m.start(), base + vol_m.end()),
                reporter: Spanned::new(
                    rep_m.as_str().trim_end().to_string(),
                    base + rep_m.start(),
                    base + rep_m.start() + rep_m.as_str().trim_end().len(),
                ),
                page: None,
                pincite: Some(pincite),
                paren,
                court,
                year,
                extra_parens: extras,
                short_form: true,
                name_is_short: true,
                reporter_unknown: unknown && !known,
                page_pending: false,
                public_domain: false,
                reporter_trailing_period: repdot,
                nominative: None,
                database: false,
                neutral: false,
                leading_year: None,
            }),
            signal: None,
            group: 0,
            position: 0,
            nested: false,
            label,
        })
    }

    /// The short form of a periodical article: an authority for `Id.` to point at, with
    /// nothing of its own to check.
    fn build_periodical_short(
        &self,
        block: &Block,
        hit: &Hit,
        caps: &Captures,
        left: usize,
    ) -> Option<Citation> {
        let text = &block.text;
        let base = hit.start;
        let rep_m = caps.name("rep")?;
        let pin_m = caps.name("pin")?;
        let rep_txt = rep_m.as_str().trim_end();
        let raw = pin_m.as_str().trim().to_string();
        let pincite = Pincite {
            parts: parse::parse_pincite_parts(&raw),
            raw,
            start: base + pin_m.start(),
            end: base + pin_m.start() + pin_m.as_str().trim_end().len(),
            used_at: true,
            at_range: None,
            page_abbrev: None,
        };
        let end = pincite.end;
        let lead = names::find_short_name(text, base, left)
            .map(|(s, e)| Spanned::new(text[s..e].to_string(), s, e));
        let start = lead.as_ref().map(|l| l.start).unwrap_or(base);
        let vol = caps.name("vol")?;
        Some(Citation {
            block: block.index,
            start,
            end,
            kind: CiteKind::Secondary(SecondaryCite {
                source: if data::is_register(rep_txt) {
                    SourceKind::Register
                } else {
                    SourceKind::Periodical
                },
                volume: Some(Spanned::new(
                    vol.as_str().to_string(),
                    base + vol.start(),
                    base + vol.end(),
                )),
                page: None,
                lead,
                periodical: Some(Spanned::new(
                    rep_txt.to_string(),
                    base + rep_m.start(),
                    base + rep_m.start() + rep_txt.len(),
                )),
                year: None,
                pincite: Some(pincite),
            }),
            signal: None,
            group: 0,
            position: 0,
            nested: false,
            label: None,
        })
    }

    pub(super) fn build_id(&self, block: &Block, hit: &Hit) -> Option<Citation> {
        let text = &block.text;
        let caps = self.patterns.id.captures(&text[hit.start..hit.end])?;
        let base = hit.start;
        let kw = caps.name("kw")?;
        // `ID-13-1107`, a docket number in Idaho: the word is part of a compound.
        if text[base + kw.end()..].starts_with(['-', '\u{2010}', '\u{2011}']) {
            return None;
        }
        // Require a citation position: start of block, or after sentence/clause punctuation.
        let before = text[..base].trim_end();
        // The signal's own spelling, period and all — `Id.`, `id.`, `ibid.` — and not an
        // `ID` or an `Id` with nothing after it, which prose writes too: `(see ID card)`.
        let spelled = kw.as_str().ends_with('.')
            && kw
                .as_str()
                .as_bytes()
                .get(1)
                .is_some_and(u8::is_ascii_lowercase);
        let ok = before.is_empty()
            || before.ends_with('.')
            || before.ends_with(';')
            || before.ends_with(':')
            || before.ends_with(',')
            || before.ends_with('(')
            || before.ends_with('"')
            || before.ends_with('\u{201d}')
            || before.ends_with('\u{2019}')
            || before.ends_with('\u{00bb}')
            // A sentence that closed inside a parenthetical: `(Citations omitted.) Id.`
            || before.ends_with(".)")
            || parse::classify_signal(&text[parse::clause_start(text, base)..base]).is_some()
            // A signal can open a citation clause in the middle of a sentence, after a
            // comma, which does not end a clause: `whose parents were bound, see id. at
            // 435`. Only the words since the comma are the signal.
            || before
                .rfind(',')
                .is_some_and(|c| parse::classify_signal(&before[c + 1..]).is_some())
            || spelled && after_a_signal_or_a_note(before)
            // A capitalized `Id.` with a pinpoint is a citation wherever it stands, even
            // where the text lost the period before it: `DMCA §§ 1201-1203 Id. at ¶¶
            // 153-179`.
            || kw.as_str() == "Id." && caps.name("pin").is_some()
            || opens_a_footnote(block, before, kw.as_str());
        if !ok {
            return None;
        }
        let pincite = caps.name("pin").map(|m| {
            let raw = m.as_str().trim().to_string();
            Pincite {
                parts: parse::parse_pincite_parts(&raw),
                raw,
                start: base + m.start(),
                end: base + m.start() + m.as_str().trim_end().len(),
                used_at: true,
                at_range: None,
                page_abbrev: caps
                    .name("pabbr")
                    .map(|m| (base + m.start(), base + m.end())),
            }
        });
        let end = pincite.as_ref().map(|p| p.end).unwrap_or(base + kw.end());
        Some(Citation {
            block: block.index,
            start: base + kw.start(),
            end,
            kind: CiteKind::Id(IdCite {
                raw: kw.as_str().to_string(),
                pincite,
            }),
            signal: None,
            group: 0,
            position: 0,
            nested: false,
            label: None,
        })
    }

    pub(super) fn build_supra(&self, block: &Block, hit: &Hit, left: usize) -> Option<Citation> {
        let text = &block.text;
        let caps = self.patterns.supra.captures(&text[hit.start..hit.end])?;
        let base = hit.start;
        let kw = caps.name("kw")?;
        // `supra-RAND`, `infra-red`: the word is part of a compound, not a back-reference.
        if text[base + kw.end()..].starts_with(['-', '\u{2010}', '\u{2011}']) {
            return None;
        }
        let pincite = caps.name("pin").map(|m| {
            let raw = m.as_str().trim().to_string();
            Pincite {
                parts: parse::parse_pincite_parts(&raw),
                raw,
                start: base + m.start(),
                end: base + m.start() + m.as_str().trim_end().len(),
                used_at: true,
                at_range: None,
                page_abbrev: caps
                    .name("pabbr")
                    .map(|m| (base + m.start(), base + m.end())),
            }
        });
        let name = names::find_supra_name(text, base + kw.start(), left)
            .map(|(s, e)| Spanned::new(text[s..e].to_string(), s, e));
        let start = name.as_ref().map(|n| n.start).unwrap_or(base + kw.start());
        let end = pincite
            .as_ref()
            .map(|p| p.end)
            .unwrap_or(base + caps.get(0).map(|m| m.end()).unwrap_or(kw.end()));
        Some(Citation {
            block: block.index,
            start,
            end,
            kind: CiteKind::Supra(SupraCite {
                name,
                keyword: Spanned::new(kw.as_str().to_string(), base + kw.start(), base + kw.end()),
                note: caps.name("note").map(|m| m.as_str().to_string()),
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

/// Whether `before` — the text in front of an `Id.` — ends in a footnote number that opens
/// a line of the original: `44 Id. at 260.` A PDF prints a footnote as its number and its
/// text, and text pulled out of one runs the footnotes into the paragraph around them, so
/// the line is the only sign of where the note begins. Measured on a corpus of briefs, the
/// footnotes of one amicus brief held forty `Id.`s that went unread this way.
///
/// A number at the start of a line is also just a count — `3 ID cards` — so `keyword` must
/// be the signal's own spelling, `Id.` or `id.`, period and all: not `ID`, and not `Id`
/// with nothing after it.
fn opens_a_footnote(block: &Block, before: &str, keyword: &str) -> bool {
    if !keyword.ends_with('.')
        || !keyword
            .as_bytes()
            .get(1)
            .is_some_and(u8::is_ascii_lowercase)
    {
        return false;
    }
    let digits = before.len() - before.trim_end_matches(|c: char| c.is_ascii_digit()).len();
    if digits == 0 || digits > 3 {
        return false;
    }
    scanner::opens_a_line(block, before.len() - digits)
}

/// The places an `Id.` stands that the clause reader does not see as the start of one:
///
/// * a signal after a sentence that ends at a word the clause reader takes for an
///   abbreviation — `the Act.`, `title II.`, `the Fourteenth Amendment.` — as in
///   `effects of title II. See id. at 91`;
/// * a signal inside the bracket that opens a citation sentence: `(See id. § 7(C))`;
/// * a footnote's call between the sentence and the `Id.`: `on a weekly basis.4 Id.`;
/// * an explanatory parenthetical that quotes or cites it: `(quoting id. at 774)`.
fn after_a_signal_or_a_note(before: &str) -> bool {
    let signal_since =
        |p: Option<usize>| p.is_some_and(|p| parse::classify_signal(&before[p + 1..]).is_some());
    signal_since(before.rfind('.'))
        || signal_since(before.rfind(['(', '[']))
        || follows_a_footnote_call(before)
        || ["(quoting", "(citing", "(quoted in", "(cited in"]
            .iter()
            .any(|p| before.ends_with(p))
}

/// Whether `before` ends in a footnote's call set against the end of a sentence or a
/// quotation: `basis.4`, `satisfaction,"2`. The call is printed straight after the
/// punctuation, with no space; a number after a space is something else.
fn follows_a_footnote_call(before: &str) -> bool {
    let digits = before.len() - before.trim_end_matches(|c: char| c.is_ascii_digit()).len();
    let rest = &before[..before.len() - digits];
    let Some(mark) = rest
        .chars()
        .next_back()
        .filter(|c| matches!(c, '.' | '"' | '\u{201d}'))
    else {
        return false;
    };
    (1..=3).contains(&digits)
        // Not a decimal: `§ 12.42 Id.` is a section and its number.
        && !rest[..rest.len() - mark.len_utf8()].ends_with(|c: char| c.is_ascii_digit())
}
