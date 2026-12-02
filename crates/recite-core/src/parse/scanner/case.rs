//! Reported, unreported and neutral case citations.

use super::scanner::{self, Hit, Part, Scanner};
use crate::data::{self, Tables};
use crate::parse::{self, names, CaseCite, Citation, CiteKind, LeadingYear, Pincite, Spanned};
use crate::source::Block;

impl<'engine> Scanner<'engine> {
    pub(super) fn build_case_core(
        &self,
        block: &Block,
        hit: &Hit,
        unknown: bool,
        left: usize,
    ) -> Option<Citation> {
        let text = &block.text;
        let hay = &text[hit.start..hit.end];
        let base = hit.start;
        let (vol_m, rep_m, repdot, nominative, page_m) = if unknown {
            let [vol, rep, page] = super::scanner::unknown_parts(hay)?;
            (vol, rep, None, None, page)
        } else {
            let caps = self.patterns.case_core.captures(hay)?;
            (
                Part::of(caps.name("vol")?),
                Part::of(caps.name("rep")?),
                // A period the table's own form does not carry. Kept as a span so the
                // rule can point at it; scanning it here is what keeps `294 A.3d. at
                // 243` a citation.
                caps.name("repdot")
                    .map(|m| (base + m.start(), base + m.end())),
                caps.name("nominative").map(|m| {
                    Spanned::new(
                        m.as_str().trim().to_string(),
                        base + m.start(),
                        base + m.end(),
                    )
                }),
                Part::of(caps.name("page")?),
            )
        };

        let rep_raw = rep_m.as_str().trim_end();
        let known = self.tables.reporter(rep_raw).is_some();
        let reporter_unknown = unknown && !known;
        if unknown {
            // `case_core` has already claimed this citation only if its own pattern
            // matches the spelling as written. `466 US 668` resolves to the United States
            // Reports through the table, but the alternation spells them `U.S.` and never
            // saw it, so the generic hit is the only one there is.
            if known && self.patterns.reporter_exact.is_match(rep_raw) {
                return None;
            }
            // The token tests bind whatever the tables hold; the shape tests are only for
            // a reporter no table knows.
            if !reporter_slot_token_ok(rep_raw, self.tables) {
                return None;
            }
            if !known && !plausible_unknown_reporter(rep_raw, self.tables) {
                return None;
            }
        }

        let volume: u32 = vol_m.as_str().parse().ok()?;
        // Appendix 6(C) cites the I.R.S.'s rulings to the Cumulative Bulletin and the
        // Internal Revenue Bulletin by year and number, `Rev. Rul. 99-6, 1999-1 C.B.
        // 432`, `I.R.S. Notice 2014-21, 2014-16 I.R.B. 938`, and the acquiescence that
        // follows a Tax Court decision the same way, by the Bulletin's year, part and page. Those are
        // administrative compilations (App. 7(A)) with no court-and-date parenthetical, not
        // volume 2 of a case reporter, and reading them as one reported every such
        // citation in the appendix as an undated case.
        // Only the five bytes before the volume are looked at: a pattern anchored at the
        // end still scans from the start, and that made a paragraph quadratic.
        let before_volume = &text.as_bytes()[..base + vol_m.start()];
        let tail = &before_volume[before_volume.len().saturating_sub(5)..];
        if tail.len() == 5
            && tail[..4].iter().all(u8::is_ascii_digit)
            && tail[4] == b'-'
            && self
                .tables
                .reporter(rep_raw)
                .is_some_and(|(r, _)| matches!(r.abbrev.as_str(), "C.B." | "I.R.B."))
        {
            return None;
        }
        // `570 U. S. ____` — the decision is too recent to have a page. The citation is
        // otherwise complete, so it is scanned as the full citation it is and carries no
        // first page, which is what the pinpoint rules already know how to skip.
        let page_pending = page_m.as_str().starts_with('_');
        let mut page: Option<u32> = if page_pending {
            None
        } else {
            Some(page_m.as_str().parse().ok()?)
        };
        let mut page_span = (base + page_m.start(), base + page_m.end());
        let mut cite_end = base + page_m.end();
        // American Federal Tax Reports number their pages by year, the year and a hyphen
        // before the page, in the form Appendix 6 gives them: the Eleventh Circuit's
        // Ballard v. Commissioner (2008) is at `101 A.F.T.R.2d (RIA) 2008-1577`; the
        // prefix is the volume's year, not the decision's. The page is the number after
        // the hyphen; the year before it is part of the page number, and of a pinpoint's
        // when it repeats it, in the shape `2008-<first page>, 2008-<pinpoint>`. Cut at
        // the hyphen, the citation lost its date parenthetical.
        let mut page_year_prefix: Option<&str> = None;
        if !page_pending
            && rep_raw.starts_with("A.F.T.R.")
            && matches!(page_m.as_str().len(), 2 | 4)
        {
            if let Some(m) = regex!(r"^-([0-9]{1,6})\b").captures(&text[cite_end..]) {
                let n = m.get(1)?;
                page = Some(n.as_str().parse().ok()?);
                page_span = (cite_end + n.start(), cite_end + n.end());
                page_year_prefix = Some(page_m.as_str());
                cite_end += m.get(0)?.end();
            }
        }

        // Pincite: `, 164` or the erroneous `, at 164`.
        let mut pincite = None;
        let after = &text[cite_end..];
        // `410 U.S. 113, 93 S. Ct. 705` is a parallel citation, not a pinpoint page.
        let parallel_next = self.parallel_citation_follows(after);
        if !parallel_next {
            if let Some(caps2) = scanner::pincite_after_page().captures(after) {
                let whole = caps2.get(0)?;
                let at = caps2.name("at").or_else(|| caps2.name("at2"));
                let pin = caps2.name("pin")?;
                // A pincite must not run on into a parallel citation's volume:
                // `384 U.S. 436, 444, 86 S. Ct. 1602` gives a pincite of 444, not "444, 86".
                let (raw, pin_end) =
                    self.truncate_pincite_before_parallel(text, pin.as_str(), cite_end + pin.end());
                let consumed = if pin_end < cite_end + whole.end() {
                    pin_end - cite_end
                } else {
                    whole.end()
                };
                let mut raw = raw;
                let mut pin_start = cite_end + pin.start();
                // `92-5639, 92-5640`: the pinpoint is page 5640 of the same year.
                if let Some(pfx) = page_year_prefix {
                    if let Some(rest) = raw
                        .strip_prefix(pfx)
                        .and_then(|r| r.strip_prefix('-'))
                        .filter(|r| r.starts_with(|c: char| c.is_ascii_digit()))
                    {
                        pin_start += raw.len() - rest.len();
                        raw = rest.to_string();
                    }
                }
                pincite = Some(Pincite {
                    parts: parse::parse_pincite_parts(&raw),
                    raw,
                    start: pin_start,
                    end: pin_end,
                    used_at: at.is_some(),
                    at_range: at.map(|m| (cite_end + m.start(), cite_end + m.end())),
                    page_abbrev: caps2
                        .name("pabbr")
                        .map(|m| (cite_end + m.start(), cite_end + m.end())),
                });
                cite_end += consumed;
            }
        }
        // What stands between the page and the date when the citation is to the whole of
        // something rather than a page of it: the appendices of 16.3, `517 U.S. 952 apps.
        // A–C (1996)`, and 12.6's `passim`. Neither is a pinpoint page, and the date
        // parenthetical after them is still the citation's. So too a note on the first
        // page, written `<volume> F.3d <page> n.2 (<court> <year>)` with no pinpoint page
        // before the note: 14.1(a) would repeat the page, but the date is there either way.
        if let Some(m) = regex!(
            r"^\s+(?:apps?\.\s+[A-Z](?:\s*[\-\x{2013}]\s*[A-Z])?|passim|nn?\.\s?[0-9]{1,4}(?:\s*[\-\x{2013}]\s*[0-9]{1,4})?)\b"
        )
        .find(&text[cite_end..])
        {
            if text[cite_end + m.end()..].trim_start().starts_with('(') {
                cite_end += m.end();
            }
        }

        // Parentheticals.
        let (paren, court, year, extras, end_after_parens) =
            self.read_parentheticals(text, cite_end);
        cite_end = end_after_parens;

        // McGill 3.4 and 3.7.1: the year that opens a Canadian citation, `[2001] 1 SCR 3` or
        // `(1990) 74 DLR (4th) 321`. It is scanned here so that the citation's span
        // includes it and the rules can see which bracket the writer used.
        let (leading_year, mut cite_start) = self.read_leading_year(text, base, left);
        // A database identifier whose volume is the year — `1998 CanLII 5115` — carries
        // its own date, and no parenthetical is needed to supply one.
        let mut year = year;
        // California and New York write the date in front of the citation rather than
        // after it: `People v. Galvan (2020) 52 Cal.App.5th 1134`. Recognising the
        // citation without also reading that year reported a correct citation as undated,
        // which is worse than not having seen it at all.
        if year.is_none() {
            let from = text[..base]
                .char_indices()
                .rev()
                .nth(12)
                .map_or(0, |(i, _)| i);
            if let Some(m) = self
                .patterns
                .leading_year_paren
                .captures(&text[from..base])
                .and_then(|c| c.name("y"))
            {
                if let Ok(v) = m.as_str().parse::<i32>() {
                    year = Some(Spanned::new(
                        v,
                        base + from + m.start() - from,
                        base + from + m.end() - from,
                    ));
                }
            }
        }
        if year.is_none()
            && self
                .tables
                .reporter(rep_raw)
                .is_some_and(|(r, _)| r.volume_is_year)
        {
            year = Some(Spanned::new(
                volume as i32,
                base + vol_m.start(),
                base + vol_m.end(),
            ));
        }
        // The leading year keeps its own span. `year` is the year the rules about dates
        // read, and the court-and-date parenthetical wins that slot where there is one;
        // the bracket rules need to know where the *leading* year was written.
        let leading_year = match leading_year {
            Some((brackets, y)) => {
                if year.is_none() {
                    year = Some(y);
                }
                Some(LeadingYear { brackets, year: y })
            }
            None => None,
        };
        let mut read = names::find_case_name(text, cite_start, left)
            .map(|r| self.without_label(block, r, true));
        // A citation with no date parenthetical and a bare party name before it is a short
        // form with `at` left out; recognising the name is what lets the short-form rules
        // say so instead of reporting a missing date.
        let mut name_is_short = false;
        if read.is_none() && year.is_none() && !unknown {
            read = names::find_short_name(text, cite_start, left)
                .map(|r| self.without_label(block, r, false))
                .filter(|r| r.name.value.split_whitespace().count() <= 6)
                // `436, 444, 86 S. Ct. 1602`: the "444" before the S. Ct. volume is the
                // previous reporter's pincite, not a party.
                .filter(|r| r.name.value.chars().any(|c| c.is_alphabetic()));
            name_is_short = read.is_some();
        }
        let (name, label) = read.map_or((None, None), |r| (Some(r.name), r.label));
        if let Some(n) = name.as_ref() {
            cite_start = cite_start.min(n.start);
        }
        let start = cite_start;

        // A citation found by the generic shape rather than by the reporter alternation
        // has to show that it is one: a year, or a case name in front of it. `The 3 Ill. 4
        // defendants were unavailable` is otherwise a citation.
        //
        // Except where the reporter numbers its volumes by year. `2021 NY Slip Op 05327`
        // carries its own date and names its own reporter, and New York and Ohio write
        // exactly that at the head of an opinion with no case name before it and no comma
        // after the parties.
        let names_itself = self
            .tables
            .reporter(rep_raw)
            .is_some_and(|(r, _)| r.volume_is_year)
            && (1750..=2200).contains(&volume);
        // A citation can also take its context from what is in front of it: the page of the
        // citation it is parallel to, or the date parenthetical California and New York put
        // before the citation rather than after it. Only the tail is looked at, so the cost
        // does not grow with the paragraph.
        let tail_start = text[..base]
            .char_indices()
            .rev()
            .nth(40)
            .map_or(0, |(i, _)| i);
        // And only for a reporter one of the tables holds. `21 U.S.T. 2517, 330 U.N.T.S. 38`
        // is a treaty in its ALWD Rule 23 parallel form, and the first half looks exactly
        // like the page of a citation — so an unknown abbreviation after it would inherit
        // context it has not earned, and be reported as a case with no date.
        let follows_a_citation = known
            && self
                .patterns
                .citation_precedes
                .is_match(&text[tail_start..base]);
        // A spelling a table confirms, and that could only be an abbreviation — two
        // words, two periods, or a series — needs no context of its own: `57 O.O. 411`,
        // `21 Pa. Superior Ct. 386`, `99 A.L.R.2d 478`. The guard is for the loose shape
        // the generic pattern admits, `12 Mar. 2019`, and none of those reaches here.
        let unmistakable = known && {
            let r = rep_raw.trim();
            r.matches('.').count() >= 2
                || r.split_whitespace().count() >= 2
                || regex!(r"[0-9](?:d|th|st|nd|rd)$").is_match(r)
        };
        if unknown
            && self.require_citation_context
            && !unmistakable
            && !names_itself
            && !follows_a_citation
            && year.is_none()
            && name.is_none()
        {
            return None;
        }

        Some(Citation {
            block: block.index,
            start,
            end: cite_end,
            kind: CiteKind::Case(CaseCite {
                name,
                volume: Spanned::new(volume, base + vol_m.start(), base + vol_m.end()),
                reporter: Spanned::new(
                    rep_raw.to_string(),
                    base + rep_m.start(),
                    base + rep_m.start() + rep_raw.len(),
                ),
                page: page.map(|p| Spanned::new(p, page_span.0, page_span.1)),
                pincite,
                paren,
                court,
                year,
                extra_parens: extras,
                short_form: false,
                name_is_short,
                reporter_unknown,
                page_pending,
                public_domain: false,
                reporter_trailing_period: repdot,
                nominative,
                database: false,
                neutral: false,
                leading_year,
            }),
            signal: None,
            group: 0,
            position: 0,
            nested: false,
            label,
        })
    }

    /// `Doe v. Roe, No. 04-1234, 2005 WL 123456, at *3 (N.D. Ill. Jan. 5, 2005)`. Modelled
    /// as a case whose "reporter" is the database, so the name, court and date rules apply
    /// and the reporter rules — which do not know the database — stay silent.
    pub(super) fn build_unreported(
        &self,
        block: &Block,
        hit: &Hit,
        left: usize,
    ) -> Option<Citation> {
        let text = &block.text;
        // The named identifiers first: `1999 MP 10` has the shape of a postal code too,
        // and the postal check below would turn it away.
        let caps = self
            .patterns
            .neutral_named
            .captures(&text[hit.start..hit.end])
            .or_else(|| self.patterns.unreported.captures(&text[hit.start..hit.end]))
            .or_else(|| {
                self.patterns
                    .neutral_hyphenated
                    .captures(&text[hit.start..hit.end])
            })
            .or_else(|| {
                self.patterns
                    .tax_court_memo
                    .captures(&text[hit.start..hit.end])
            })?;
        let base = hit.start;
        let year_m = caps.name("year")?;
        // Either a database identifier (`2005 WL 123456`) or a public domain one
        // (`2019 OK 39`, `2014 WI App 55`) — Rule 19.11 gives them the same shape.
        let public_domain = caps.name("db").is_none();
        // `2020-Ohio-6898` and `1999-NMCA-035` name the court rather than the state, so
        // they identify themselves and need no postal check.
        let named = caps.name("pdname");
        if public_domain && named.is_none() {
            // The regex matches any two capitals; only a real postal code is a public
            // domain citation (19.11).
            const POSTAL: &[&str] = &[
                "AL", "AK", "AZ", "AR", "CA", "CO", "CT", "DE", "DC", "FL", "GA", "HI", "ID", "IL",
                "IN", "IA", "KS", "KY", "LA", "ME", "MD", "MA", "MI", "MN", "MS", "MO", "MT", "NE",
                "NV", "NH", "NJ", "NM", "NY", "NC", "ND", "OH", "OK", "OR", "PA", "RI", "SC", "SD",
                "TN", "TX", "UT", "VT", "VA", "WA", "WV", "WI", "WY",
            ];
            let code = caps.name("pd")?.as_str();
            let code = code.split_whitespace().next().unwrap_or(code);
            if !POSTAL.contains(&code) {
                return None;
            }
        }
        let db_m = caps
            .name("db")
            .or_else(|| caps.name("pd"))
            .or_else(|| caps.name("pdname"))?;
        let num_m = caps
            .name("num")
            .or_else(|| caps.name("pdnum"))
            .or_else(|| caps.name("pdnamenum"))?;
        let volume: u32 = year_m.as_str().parse().ok()?;
        // An unpublished public domain opinion carries a trailing U (19.11), and several
        // states letter the number for other reasons — `2015 WY 90A`, `2014 IL 115811-B`.
        let page: u32 = num_m
            .as_str()
            .split(['-'])
            .next()
            .unwrap_or("")
            .trim_end_matches(|c: char| c.is_ascii_uppercase())
            .parse()
            .ok()?;
        let mut cite_end = base + num_m.end();
        let mut pincite = None;
        // `2016 OK 37, 369 P.3d 1068` — the number after the comma opens the parallel
        // citation; it is not a paragraph of this one.
        let parallel_next = self.parallel_citation_follows(&text[cite_end..]);
        if let Some(caps2) = scanner::pincite_after_page()
            .captures(&text[cite_end..])
            .filter(|_| !parallel_next)
        {
            let whole = caps2.get(0)?;
            let at = caps2.name("at").or_else(|| caps2.name("at2"));
            let pin = caps2.name("pin")?;
            // The pinpoint must not run on into a parallel citation's volume:
            // `2019 OK 39, para 5, 457 P.3d 1007` gives a pinpoint of para 5, not "5, 457".
            // build_case_core has always done this; without it here the public domain
            // citation swallowed the reporter cited beside it, and the chain that shares
            // its year was never formed.
            let (raw, pin_end) =
                self.truncate_pincite_before_parallel(text, pin.as_str(), cite_end + pin.end());
            let consumed = if pin_end < cite_end + whole.end() {
                pin_end - cite_end
            } else {
                whole.end()
            };
            // A star page in an unreported decision is always introduced by "at";
            // that is the correct form, not the full-citation error.
            let _ = at;
            pincite = Some(Pincite {
                parts: parse::parse_pincite_parts(&raw),
                raw,
                start: cite_end + pin.start(),
                end: pin_end,
                used_at: false,
                at_range: None,
                page_abbrev: caps2
                    .name("pabbr")
                    .map(|m| (cite_end + m.start(), cite_end + m.end())),
            });
            cite_end += consumed;
        }
        let (paren, court, mut year, extras, end_after) = self.read_parentheticals(text, cite_end);
        cite_end = end_after;
        // A public domain citation carries its year of decision in the citation itself
        // and takes no court/date parenthetical at all (19.11), so the year comes from
        // the front of it. Without this every such citation was reported as undated.
        if public_domain && year.is_none() {
            year = Some(Spanned::new(
                volume as i32,
                base + year_m.start(),
                base + year_m.end(),
            ));
        }
        // The docket number comes off before the label does: the label test asks whether
        // the name is italic throughout, and the docket number after it is roman.
        let mut read = names::find_case_name(text, base, left)
            .map(|(s, e)| (s, s + names::strip_docket(&text[s..e]).len()))
            .map(|r| self.without_label(block, r, true));
        // 19.16(e): the short citation to a database case keeps the whole identifier —
        // `Ullom, 2010 W. Va. LEXIS 143 at *19–20` — so a database citation with no
        // parenthetical and a bare party name before it is that short form, not a full
        // citation missing its date. A public domain citation's year is its own, so it
        // says nothing about which form this is; a bare party name before it is the short
        // form all the same — `Oldham, 2011-NMSC-007, ¶ 10` (Appendix 2, New Mexico).
        let mut short_form = false;
        if read.is_none() && (public_domain || year.is_none()) {
            read = names::find_short_name(text, base, left)
                .map(|r| self.without_label(block, r, false))
                .filter(|r| r.name.value.split_whitespace().count() <= 6)
                .filter(|r| !r.name.value.chars().any(|c| c.is_ascii_digit()))
                .filter(|r| r.name.value.chars().any(|c| c.is_alphabetic()));
            short_form = read.is_some();
        }
        let (name, label) = read.map_or((None, None), |r| (Some(r.name), r.label));
        let start = name.as_ref().map(|n| n.start).unwrap_or(base);
        // `In 2018 CA 50 new statutes were enacted` has the shape of a public domain
        // citation and is prose. Require what a citation actually carries: a case name,
        // or a pinpoint, or a parenthetical.
        //
        // Only of the bare form, though. The ambiguity is entirely in the two-letter
        // postal code: `2020-Ohio-6898`, `2012 UT App 180` and `2022 IL App (1st) 201107-U`
        // name themselves, and no sentence contains one by accident. Demanding context of
        // those costs real citations — New York and Ohio head their opinions with the
        // citation and no comma before it, which is where 1,300 of them were being lost.
        let self_identifying =
            caps.name("pdname").is_some() || db_m.as_str().trim().contains(char::is_whitespace);
        if public_domain
            && !self_identifying
            && name.is_none()
            && pincite.is_none()
            && paren.is_none()
        {
            return None;
        }
        Some(Citation {
            block: block.index,
            start,
            end: cite_end,
            kind: CiteKind::Case(CaseCite {
                name,
                volume: Spanned::new(volume, base + year_m.start(), base + year_m.end()),
                reporter: Spanned::new(
                    db_m.as_str().to_string(),
                    base + db_m.start(),
                    base + db_m.end(),
                ),
                page: Some(Spanned::new(page, base + num_m.start(), base + num_m.end())),
                pincite,
                paren,
                court,
                year,
                extra_parens: extras,
                short_form,
                name_is_short: short_form,
                reporter_unknown: false,
                page_pending: false,
                public_domain,
                reporter_trailing_period: None, // an unreported citation names a database, not a reporter
                nominative: None,
                database: !public_domain,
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

    /// McGill 3.5: `R v Latimer, 2001 SCC 1`. Modelled as a case whose "reporter" is the
    /// court's own identifier and whose "page" is the decision number, so that the name,
    /// pinpoint and short-form rules apply to it while the reporter rules — which have
    /// nothing to say about a court identifier — stand down.
    pub(super) fn build_neutral(
        &self,
        block: &Block,
        hit: &Hit,
        left: usize,
        known_court: bool,
    ) -> Option<Citation> {
        let text = &block.text;
        let re = if known_court {
            self.patterns.neutral.as_ref()?
        } else {
            self.patterns.neutral_loose.as_ref()?
        };
        let caps = re.captures(&text[hit.start..hit.end])?;
        let base = hit.start;
        let year_m = caps.name("year")?;
        let court_m = caps.name("court")?;
        let num_m = caps.name("num")?;
        let court_txt = court_m.as_str();
        let resolved = self.tables.court(court_txt).is_some();
        // The specific pattern is an alternation over the court table, so a hit from it
        // whose court does not resolve is a contradiction and not ours to build.
        //
        // The reverse is not an error. That alternation is case-sensitive while the table
        // lookup folds case and spacing, so a squashed upper-case identifier — `SUPCT` for
        // `Sup Ct` — resolves in the table but never matches the alternation, and the
        // loose pattern picks it up instead. Dropping it here left the whole line
        // unparsed and therefore unchecked, which is worse than either reporting it or
        // reporting nothing about it.
        if known_court && !resolved {
            return None;
        }
        let year: i32 = year_m.as_str().parse().ok()?;
        let number: u32 = num_m.as_str().parse().ok()?;
        let mut cite_end = base + num_m.end();
        let mut pincite = None;
        if let Some(caps2) = scanner::pincite_after_page().captures(&text[cite_end..]) {
            let whole = caps2.get(0)?;
            let pin = caps2.name("pin")?;
            let (raw, pin_end) =
                self.truncate_pincite_before_parallel(text, pin.as_str(), cite_end + pin.end());
            let consumed = if pin_end < cite_end + whole.end() {
                pin_end - cite_end
            } else {
                whole.end()
            };
            pincite = Some(Pincite {
                parts: parse::parse_pincite_parts(&raw),
                raw,
                start: cite_end + pin.start(),
                end: pin_end,
                used_at: caps2.name("at").or_else(|| caps2.name("at2")).is_some(),
                at_range: None,
                page_abbrev: None,
            });
            cite_end += consumed;
        }
        let (paren, paren_court, _year, extras, end_after) =
            self.read_parentheticals(text, cite_end);
        cite_end = end_after;
        let name = names::find_case_name(text, base, left)
            .map(|(s, e)| Spanned::new(text[s..e].to_string(), s, e));
        // A court identifier the table does not hold is only a citation where a style of
        // cause precedes it; otherwise it is prose that happens to be shaped like one.
        if !known_court && name.is_none() {
            return None;
        }
        let start = name.as_ref().map(|n| n.start).unwrap_or(base);
        Some(Citation {
            block: block.index,
            start,
            end: cite_end,
            kind: CiteKind::Case(CaseCite {
                name,
                volume: Spanned::new(year as u32, base + year_m.start(), base + year_m.end()),
                reporter: Spanned::new(
                    court_txt.to_string(),
                    base + court_m.start(),
                    base + court_m.end(),
                ),
                page: Some(Spanned::new(
                    number,
                    base + num_m.start(),
                    base + num_m.end(),
                )),
                pincite,
                paren,
                court: paren_court,
                year: Some(Spanned::new(
                    year,
                    base + year_m.start(),
                    base + year_m.end(),
                )),
                extra_parens: extras,
                short_form: false,
                name_is_short: false,
                reporter_unknown: !known_court,
                page_pending: false,
                public_domain: false,
                reporter_trailing_period: None,
                nominative: None,
                database: false,
                neutral: true,
                leading_year: None,
            }),
            signal: None,
            group: 0,
            position: 0,
            nested: false,
            label: None,
        })
    }
}

/// Tokens that occupy the reporter slot without being a reporter.
///
/// `Ex parte King, 17 Id. 115`, `2017 N.T. 44`, `1 Appellant's App. at 65`,
/// `05 Fajardo Dep. at 12`, `97 Civ. 4335`: a number, a capitalised abbreviation ending
/// in a period, and another number is the shape of a citation to the record, to a
/// transcript, to a brief and to a docket, as much as it is the shape of a citation to a
/// reporter. Reading them as cases produced 204 spurious reporters named `Id.` across the
/// benchmark corpus and another hundred-odd across the rest of the family.
///
/// Rejected here rather than in [`plausible_unknown_reporter`], which runs after overlap
/// resolution has already thrown away the `Id.` back-reference that overlapped this hit.
/// A token the tables recognise is never rejected: `Cal. App. 5th` and `NY Slip Op` reach
/// the scanner through the same generic pattern.
pub(super) fn keep_unknown_reporter_hit(rep: &str, tables: &Tables) -> bool {
    // A hit that will be thrown away when it is built is worse than no hit at all: overlap
    // resolution runs first, so the doomed hit takes the span and whatever else wanted it
    // — a back-reference, or the case name and date of the citation beside it — is gone by
    // the time the build fails. `Millar v Taylor (1769), 4 Burr 2303, 98 ER 201` lost its
    // whole parenthetical that way, because `Burr` claimed a span it could not keep.
    //
    // So the same tests the build applies are applied here.
    //
    // The token tests come first and bind whatever the tables hold. A month, a
    // back-reference and a bare level of court are not reporters, and reporters-db offers
    // spellings for all three — asking the table first let `12 Mar. 2019` and
    // `4 App. 300` past every guard written to stop them.
    if !reporter_slot_token_ok(rep, tables) {
        return false;
    }
    tables.reporter(rep).is_some()
        || data::looks_like_periodical(rep)
        || plausible_unknown_reporter(rep, tables)
}

fn reporter_slot_token_ok(rep: &str, tables: &Tables) -> bool {
    let t = rep.trim();
    if t.is_empty() {
        return false;
    }
    // These two hold whatever the tables say, and the order matters: a token some table
    // happens to carry would otherwise take the early return below and skip every guard.
    // reporters-db offers `Mar.` as a spelling of the Kentucky reporter `A.K. Marsh.`,
    // which made `12 Mar. 2019` a citation, and `Id. Sec. 4253(a)` opens with `Id.`
    //
    // Compared without normalising: this runs for every candidate in the document, and
    // `abbreviation_key` allocates.
    let head = t
        .split_whitespace()
        .next()
        .unwrap_or("")
        .trim_end_matches('.');
    if head.eq_ignore_ascii_case("id")
        || head.eq_ignore_ascii_case("ibid")
        || head.eq_ignore_ascii_case("td")
    {
        return false;
    }
    // Nor further in: `14 Task Force. Id. at 16` is a sentence that ends and an `Id.` after
    // it, not a reporter called `Task Force. Id.`
    if t.split_whitespace()
        .any(|w| matches!(w, "Id." | "id." | "Ibid." | "ibid."))
    {
        return false;
    }
    const MONTHS: &[&str] = &[
        "jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "sept", "oct", "nov", "dec",
    ];
    if head.len() <= 4
        && head.len() == t.trim_end_matches('.').len()
        && MONTHS.iter().any(|m| head.eq_ignore_ascii_case(m))
    {
        return false;
    }
    // A bare level of court is not a reporter either, whatever the tables hold.
    // reporters-db offers `App.` as a spelling of `Ohio App.` and `Div.` of `App. Div.`,
    // and `See Pet. Br. 12, 4 App. 300 of the joint appendix` is not a case. Those two are
    // the only spellings in either table this catches; a reporter whose name merely ENDS
    // in such a word — `F. Appx.`, the Federal Appendix — is matched whole and unaffected,
    // which is why the last-word tests below stay behind the lookup.
    let whole = data::abbreviation_key(t);
    if matches!(
        whole.as_str(),
        "cir" | "ctapp" | "app" | "super" | "dist" | "div" | "bankr" | "bap" | "ct" | "cl"
    ) {
        return false;
    }
    if tables.reporter(t).is_some() {
        return true;
    }
    // A back-reference, a signal, or `Td.` — which is what OCR makes of `Id.`
    if matches!(
        whole.as_str(),
        "id" | "ibid" | "td" | "supra" | "infra" | "cf" | "eg" | "ie" | "accord" | "contra"
    ) {
        return false;
    }
    // The last word carries the kind of thing cited. `Fajardo Dep.`, `Appellant's App.`,
    // `Reply Mem.`, `Trial Tr.` all differ only in whose it is.
    let last = t
        .split_whitespace()
        .next_back()
        .map(data::abbreviation_key)
        .unwrap_or_default();
    //
    // Only words that are not also part of a reporter's name. `App.`, `Br.`, `Op.` and
    // `Ct.` all look like record citations and all end real reporters — `Tex. Ct. App.`,
    // `B.R.`, `NY Slip Op`, `Ct. Cl.` — and a reporter one system's tables happen not to
    // carry is exactly what another system's `reporter-unknown` exists to report.
    const RECORD: &[&str] = &[
        // transcripts, depositions and testimony
        "tr",
        "nt",
        "dep",
        "hrg",
        "hr'g",
        "test",
        "transcript",
        "trans",
        // briefs, motions and the papers around them
        "mem",
        "memo",
        "aff",
        "affid",
        "decl",
        "exh",
        "appx",
        "appdx",
        "pet",
        "mot",
        "opp",
        // structural divisions of a document
        "vol",
        "art",
        "pt",
        "para",
        "tit",
        "col",
        "fig",
        "tbl",
        "sched",
        // dockets and the designators that number them
        "civ",
        "cr",
        "crim",
        "docket",
        "dkt",
        // rules and registers, which the statute rules handle
        "rule",
        "reg",
        "regs",
        "sess",
        "dept",
        "dep't",
        "sec",
        "secs",
        // treaty series, cited under ALWD 23 and not to a court at all
        "ust",
        "unts",
        "tias",
        "lnts",
    ];
    if RECORD.contains(&last.as_str()) {
        return false;
    }
    // `1 Appellant's App. at 65` and `05 Fajardo Dep. at 12` name whose document it is.
    // A reporter abbreviation contracts — `Ass'n`, `Att'y`, `Dep't` — but never possesses.
    if t.split_whitespace().any(|w| {
        let w = data::fold_apostrophes(w);
        w.ends_with("'s") || w.ends_with("'s.")
    }) {
        return false;
    }
    // A party name swept into the reporter slot: `12 ACME CORP. 283`. A real reporter
    // abbreviation is title case; a caption is not.
    const CORPORATE: &[&str] = &["corp", "inc", "llc", "llp", "ltd", "co", "ass'n", "assn"];
    !CORPORATE.contains(&last.as_str())
}

/// Is an unknown abbreviation plausibly a reporter rather than ordinary prose?
pub(super) fn plausible_unknown_reporter(rep: &str, tables: &Tables) -> bool {
    let t = rep.trim();
    // Also applied when the hit was produced, so that the back-reference a record citation
    // overlaps survives; repeated here because a hit can be re-read against these patterns
    // while a longer citation around it is being expanded.
    if !reporter_slot_token_ok(t, tables) {
        return false;
    }
    if t.len() < 2 || t.chars().count() > 26 {
        return false;
    }
    // The generic pattern admits an abbreviation ending in neither a period nor a series
    // ordinal — `Mich`, `Ohio St`, `Iowa` — because writers drop the periods and the table
    // can say what was meant. Nothing confirms an abbreviation no table has, so there the
    // stricter requirement stands: it has to end the way an abbreviation ends. Without it
    // `2 Pub. Papers 1697 (Sep. 30, 2002)`, which ALWD 25.9(b) cites as a presidential
    // paper, reads as a case in a reporter called `Pub. Papers`.
    let ends_like_an_abbreviation = t.ends_with('.')
        || t.ends_with(')')
        || t.rsplit(|c: char| c.is_whitespace() || c == '.')
            .next()
            .is_some_and(|w| {
                let w = w.to_ascii_lowercase();
                matches!(
                    w.as_str(),
                    "2d" | "3d" | "4th" | "5th" | "6th" | "7th" | "8th" | "9th" | "10th"
                )
            });
    if !t.contains('.') || !ends_like_an_abbreviation {
        return false;
    }
    // A law review is not a reporter, and reading one as a case produces two findings on
    // a perfectly correct footnote.
    if data::looks_like_periodical(t) {
        return false;
    }
    // A state's official reporter and its highest court share an abbreviation — Nev.,
    // Ohio St., Cal. — so a court abbreviation cannot be rejected out of hand here. The
    // two never occupy the same position: a court sits inside the parenthetical, a
    // reporter between the volume and the page, and this function is only consulted for
    // the latter. `require_citation_context` still holds the line for a bare
    // `number word number` in prose.
    let n = data::abbreviation_key(t);
    if matches!(
        n.as_str(),
        "usc" | "usca" | "cfr" | "fedreg" | "stat" | "no" | "nos"
    ) {
        return false;
    }
    // A leading month abbreviation is a date, not a reporter.
    const MONTHS: &[&str] = &[
        "jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "sept", "oct", "nov", "dec",
    ];
    let first = t.split('.').next().unwrap_or("").to_ascii_lowercase();
    !MONTHS.contains(&first.as_str())
}
