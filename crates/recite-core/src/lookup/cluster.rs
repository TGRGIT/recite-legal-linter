//! A case the database found, and the parallel citations it was reported under.

use std::fmt::{Display, Formatter};
use std::{cmp, fmt};

use serde::Serialize;

use crate::data::{Reporter, Tables};

/// The host that `absolute_url` in a cluster is relative to.
pub(super) const SITE: &str = "https://www.courtlistener.com";

/// One reporter an opinion is published in, as CourtListener spells it.
///
/// The parts stay strings. CourtListener's own help text warns that the page "is not an
/// integer, but is a string-type because several jurisdictions do funny things with the
/// so-called 'page'" — Roman numerals in Nebraska, `13301-M` in Connecticut — and a
/// parallel citation that cannot be parsed as a number is still a citation worth
/// offering. [`CiteKey`](super::CiteKey) takes `u32`s because it is what recite *sends*; this is what
/// CourtListener *answers*, and the two need not agree.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ParallelCite {
    /// The volume, usually a number; the year, for a public domain citation.
    pub volume: String,
    /// The reporter's abbreviation: CourtListener's spelling as it arrives, and recite's in
    /// what [`Cluster::alwd_order`] offers, a public domain identifier excepted.
    pub reporter: String,
    /// The first page, or a public domain citation's opinion number.
    pub page: String,
}

impl Display for ParallelCite {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        write!(f, "{} {} {}", self.volume, self.reporter, self.page)
    }
}

/// One opinion CourtListener holds at a citation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Cluster {
    /// The case name CourtListener records, from the first of `case_name`,
    /// `case_name_full` and `case_name_short` that it fills, made safe to print. Empty
    /// when it records none.
    pub case_name: String,
    /// `YYYY-MM-DD`, as CourtListener records it; may be empty.
    pub date_filed: String,
    /// CourtListener records the filing date as an estimate — common for older
    /// opinions — so the year must not be stated as fact.
    pub date_is_approximate: bool,
    /// The opinion's page on CourtListener, as an absolute URL. Empty when the answer
    /// gave none, or gave an address off CourtListener's own site, which is never
    /// printed as if it were a record.
    pub url: String,
    /// Every reporter the opinion appears in, in the order CourtListener returned them.
    ///
    /// This arrives with the lookup — the `citation-lookup` endpoint embeds the whole
    /// cluster, `citations` included — so parallel reporters cost no extra request.
    /// Unordered and unfiltered; [`Cluster::alwd_order`] is what turns it into an
    /// answer.
    pub citations: Vec<ParallelCite>,
}

impl Cluster {
    /// The year of decision, from the filing date. `None` when the date is missing, is
    /// not a date, or is only approximate.
    #[must_use]
    pub fn year(&self) -> Option<i32> {
        if self.date_is_approximate {
            return None;
        }
        let y = self.date_filed.get(..4)?;
        if !y.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        y.parse().ok()
    }

    /// One line naming the opinion, for a note under a finding.
    #[must_use]
    pub fn describe(&self) -> String {
        use std::fmt::Write as _;

        let name = if self.case_name.is_empty() {
            "(unnamed opinion)"
        } else {
            self.case_name.as_str()
        };
        let mut s = name.to_string();
        if !self.date_filed.is_empty() {
            let _ = write!(
                s,
                ", decided {}{}",
                self.date_filed,
                if self.date_is_approximate {
                    " (approximate)"
                } else {
                    ""
                }
            );
        }
        if !self.url.is_empty() {
            let _ = write!(s, ": {}", self.url);
        }
        s
    }

    /// The reporters this opinion may be cited to, best first under ALWD.
    ///
    /// The first element is the citation ALWD calls for; the rest are the parallel
    /// reporters, in the order the guide would fall back through. Empty when none of
    /// the reporters CourtListener named is one recite can vouch for.
    ///
    /// Three filters run before the ordering, and each drops citations on purpose:
    ///
    /// 1. **A reporter the tables do not carry is not offered.** This is what excludes
    ///    the database citations — `1973 U.S. LEXIS 159`, `2013 WL 1234` — without a
    ///    list of them to maintain: LEXIS and Westlaw identifiers appear in neither
    ///    reporter table, because ALWD 12.14 reaches for a database only where the case
    ///    is *unreported*, and a case with parallel reporters is by definition reported.
    ///    It also excludes reporters recite simply does not know, which is the
    ///    conservative reading: a citation form the linter cannot check is not one it
    ///    should put in a writer's document.
    /// 2. **An uncurated entry is recognised but not ranked.** `curated = false` marks
    ///    the generated entries that record a reporter's spelling and nothing else, so
    ///    there is no Appendix 1 metadata to order them by. This is the same line
    ///    [`Reporter::curated`] draws everywhere else, and it is why `38 A.L.R. 2d 1180`
    ///    does not come back as an alternative to `347 U.S. 483` — an annotation is not
    ///    a reporter of the holding.
    /// 3. **Federal and state reporters do not compete.** CourtListener lists
    ///    `53 Ohio Op. 326` for *Brown v. Board*; a state reprint of a Supreme Court
    ///    opinion is not an alternative to `347 U.S. 483`. Where any surviving reporter
    ///    is federal, the rest are dropped.
    ///
    /// The order is then [`Reporter::fallback_rank`] first and [`Reporter::kind`]
    /// second. `fallback_rank` carries the one chain ALWD spells out — 12.4(a)'s U.S.,
    /// then the Supreme Court Reporter, then Lawyers' Edition, then Law Week — and is
    /// set on those five entries and nowhere else.
    ///
    /// `kind` decides everywhere the guide states no order, and the thing to notice is
    /// that **regional outranks official**: ALWD 12.4(b) cites a state case to its
    /// regional reporter and adds the official state reporter only where a local rule
    /// demands the parallel cite. So *Palsgraf* comes back `162 N.E. 99` first and
    /// `248 N.Y. 339` second, which is the opposite of what "official" sounds like it
    /// should mean. The two orderings never collide: no regional reporter carries a
    /// federal court, so nothing regional can outrank `U.S.`
    ///
    /// Reporters come back in **recite's spelling, not CourtListener's**. The point of
    /// offering an alternative is that the writer can paste it into the document, and a
    /// citation the linter would then flag for its abbreviation would be a poor gift.
    pub fn alwd_order(&self, tables: &Tables) -> Vec<ParallelCite> {
        let mut kept: Vec<(&Reporter, &ParallelCite)> = Vec::new();
        for cite in &self.citations {
            let Some((reporter, _)) = tables.reporter(&cite.reporter) else {
                continue;
            };
            if !reporter.curated {
                continue;
            }
            // CourtListener occasionally lists one reporter twice for a cluster.
            if kept.iter().any(|(r, _)| r.abbrev == reporter.abbrev) {
                continue;
            }
            kept.push((reporter, cite));
        }

        // A looseleaf service does not settle which court decided the case. It reports
        // many courts and reports them early, so `59 U.S.L.W. 2344` sits beside a
        // Florida citation as readily as a federal one; taking it as proof the case is
        // federal deleted `570 So. 2d 275`, the citation ALWD actually asks for, and
        // left the service as the only thing on offer.
        let is_federal = |r: &Reporter| r.jurisdiction.as_deref() == Some("federal");
        let settles_it = |r: &Reporter| is_federal(r) && r.kind != "looseleaf";
        if kept.iter().any(|(r, _)| settles_it(r)) {
            kept.retain(|(r, _)| is_federal(r));
        }

        kept.sort_by(|(a, _), (b, _)| {
            // `fallback_rank` orders the members of one stated chain against each other.
            // Comparing a member to a non-member means nothing, and reading the absent
            // one as `u8::MAX` said the opposite of nothing: it put `59 U.S.L.W. 2344`,
            // ranked last *within* 12.4(a)'s Supreme Court chain, ahead of a regional
            // reporter that is not in that chain at all.
            let by_chain = match (a.fallback_rank, b.fallback_rank) {
                (Some(x), Some(y)) => x.cmp(&y),
                _ => cmp::Ordering::Equal,
            };
            by_chain
                .then_with(|| kind_rank(&a.kind).cmp(&kind_rank(&b.kind)))
                // Nothing below this line is a judgement, only a stable order: within
                // one family the later series is the living one, and the abbreviation
                // breaks the last tie so the list never depends on hash order.
                .then_with(|| b.series.cmp(&a.series))
                .then_with(|| a.abbrev.cmp(&b.abbrev))
        });

        let decided = self.year();
        kept.into_iter()
            .map(|(reporter, cite)| ParallelCite {
                volume: cite.volume.clone(),
                reporter: self.spelling_for(reporter, cite, decided),
                page: cite.page.clone(),
            })
            .collect()
    }

    /// How to write the reporter of one parallel citation.
    ///
    /// Normally the table's own spelling, so that what is offered is what recite would
    /// accept: `U. S.` and `S.Ct.` go out as `U.S.` and `S. Ct.`
    ///
    /// The exception is a public-domain citation, which puts the *year of decision*
    /// where a volume goes — `2025 ME 91` — and whose "reporter" is a court's own
    /// identifier rather than a reporter at all. Those identifiers collide with bound
    /// reporters: `ME` resolves to Maine Reports, and re-spelling it produced
    /// `2025 Me. 91`, a citation that does not exist and which the walkthrough then
    /// offered as the one ALWD asks for. Publication spans cannot catch this — the
    /// table records Maine Reports as still running — but the cluster knows when the
    /// case was decided, and a volume that *is* that year is the year.
    fn spelling_for(
        &self,
        reporter: &Reporter,
        cite: &ParallelCite,
        decided: Option<i32>,
    ) -> String {
        let volume_is_the_year = matches!(
            (cite.volume.trim().parse::<i32>(), decided),
            (Ok(v), Some(y)) if v == y
        );
        if volume_is_the_year {
            cite.reporter.trim().to_string()
        } else {
            reporter.abbrev.clone()
        }
    }
}

/// Where ALWD reaches for a reporter of each kind. Lower is preferred.
///
/// `regional` above `official` is the state-court rule of ALWD 12.4; see
/// [`Cluster::alwd_order`]. `looseleaf` is last because a service like *United States
/// Law Week* is cited only before the bound reporter exists.
fn kind_rank(kind: &str) -> u8 {
    match kind {
        "regional" => 0,
        "official" => 1,
        "unofficial" => 2,
        "looseleaf" => 3,
        _ => 4,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::System;

    /// Every `citations` array below is what `citation-lookup` actually returned for
    /// that case, `type` codes and all, copied from a live response rather than
    /// composed. The type codes are recorded but deliberately unused: CourtListener
    /// types `1928 N.Y. LEXIS 1269` as 2 (a state reporter) rather than 6 (Lexis), so a
    /// filter that trusted them would offer a LEXIS identifier as a citation. The
    /// reporter tables are the authority instead — see [`Cluster::alwd_order`].
    fn cluster_with(citations: &[(&str, &str, &str)]) -> Cluster {
        Cluster {
            case_name: "Test v. Test".into(),
            date_filed: "1970-01-01".into(),
            date_is_approximate: false,
            url: String::new(),
            citations: citations
                .iter()
                .map(|(v, r, pg)| ParallelCite {
                    volume: (*v).into(),
                    reporter: (*r).into(),
                    page: (*pg).into(),
                })
                .collect(),
        }
    }

    fn decided_in(date: &str, citations: &[(&str, &str, &str)]) -> Vec<String> {
        let tables = Tables::builtin(System::Us);
        let mut c = cluster_with(citations);
        c.date_filed = date.to_string();
        c.alwd_order(&tables)
            .iter()
            .map(ParallelCite::to_string)
            .collect()
    }

    fn ordered(citations: &[(&str, &str, &str)]) -> Vec<String> {
        let tables = Tables::builtin(System::Us);
        cluster_with(citations)
            .alwd_order(&tables)
            .iter()
            .map(ParallelCite::to_string)
            .collect()
    }

    #[test]
    fn scotus_leads_with_united_states_reports() {
        // Roe v. Wade, 410 U.S. 113. The LEXIS identifier is in no reporter table.
        assert_eq!(
            ordered(&[
                ("410", "U.S.", "113"),
                ("93", "S. Ct.", "705"),
                ("35", "L. Ed. 2d", "147"),
                ("1973", "U.S. LEXIS", "159"),
            ]),
            ["410 U.S. 113", "93 S. Ct. 705", "35 L. Ed. 2d 147"]
        );
    }

    #[test]
    fn a_state_reprint_does_not_compete_with_a_federal_reporter() {
        // Brown v. Board, 347 U.S. 483. CourtListener lists an Ohio Opinions reprint
        // and an A.L.R. annotation; neither is an alternative to U.S. Reports.
        assert_eq!(
            ordered(&[
                ("347", "U.S.", "483"),
                ("74", "S. Ct.", "686"),
                ("1954", "U.S. LEXIS", "2094"),
                ("38", "A.L.R. 2d", "1180"),
                ("53", "Ohio Op.", "326"),
                ("98", "L. Ed.", "873"),
            ]),
            ["347 U.S. 483", "74 S. Ct. 686", "98 L. Ed. 873"]
        );
    }

    /// The case that makes the ordering worth writing down: for a state court ALWD 12.4
    /// wants the *regional* reporter, so the official state reporter comes second.
    #[test]
    fn a_state_case_leads_with_the_regional_reporter() {
        // Palsgraf v. Long Island R.R., 248 N.Y. 339.
        assert_eq!(
            ordered(&[
                ("162", "N.E.", "99"),
                ("248", "N.Y.", "339"),
                ("59", "A.L.R.", "1253"),
                ("1928", "N.Y. LEXIS", "1269"),
            ]),
            ["162 N.E. 99", "248 N.Y. 339"]
        );
    }

    /// Both citations here are the real `citations` array of CourtListener cluster
    /// 1755263, *Conley v. Boyle Drug Co.* — a Florida Supreme Court case.
    #[test]
    fn a_looseleaf_does_not_make_a_state_case_federal() {
        // U.S.L.W. is `jurisdiction = "federal"`, but a looseleaf reports whichever
        // court it reaches first. Reading it as proof the case was federal deleted the
        // regional reporter ALWD 12.4(b) requires and left the service alone on offer.
        assert_eq!(
            ordered(&[("570", "So. 2d", "275"), ("59", "U.S.L.W.", "2344")]),
            ["570 So. 2d 275", "59 U.S.L.W. 2344"]
        );
    }

    /// Cluster 10681734, *In re Children of Krystal W.*, decided by the Supreme
    /// Judicial Court of Maine on 2025-09-30, whose only citation is `2025 ME 91`.
    #[test]
    fn a_public_domain_citation_keeps_its_own_spelling() {
        // `ME` is a court's identifier, not Maine Reports. Canonicalising it offered
        // `2025 Me. 91`, which is not a citation anyone can look up.
        assert_eq!(
            decided_in("2025-09-30", &[("2025", "ME", "91")]),
            ["2025 ME 91"]
        );
        // The same shape from Ohio, which happened to survive the old code because its
        // identifier and the reporter's abbreviation are spelled alike.
        assert_eq!(
            decided_in("2025-10-02", &[("2025", "Ohio", "4582")]),
            ["2025 Ohio 4582"]
        );
        // A volume is still a volume: 410 is not the year Roe was decided.
        assert_eq!(
            decided_in("1973-01-22", &[("410", "U. S.", "113")]),
            ["410 U.S. 113"]
        );
    }

    #[test]
    fn a_looseleaf_service_ranks_last() {
        // Chevron, 467 U.S. 837, which U.S. Law Week carried before the bound volume.
        let out = ordered(&[
            ("52", "U.S.L.W.", "4845"),
            ("104", "S. Ct.", "2778"),
            ("467", "U.S.", "837"),
        ]);
        assert_eq!(out.first().map(String::as_str), Some("467 U.S. 837"));
        assert_eq!(out.last().map(String::as_str), Some("52 U.S.L.W. 4845"));
    }

    #[test]
    fn reporters_come_back_in_recites_spelling() {
        // Offering a citation the linter would then flag would be a poor gift.
        assert_eq!(ordered(&[("410", "US", "113")]), ["410 U.S. 113"]);
    }

    #[test]
    fn nothing_recognised_is_no_answer_rather_than_a_bad_one() {
        assert!(ordered(&[("2013", "WL", "1234567")]).is_empty());
        assert!(ordered(&[]).is_empty());
    }

    /// A page need not be a number. CourtListener's own help text warns of Roman
    /// numerals in Nebraska and `13301-M` in Connecticut.
    #[test]
    fn a_page_that_is_not_a_number_still_travels() {
        assert_eq!(ordered(&[("248", "N.Y.", "13301-M")]), ["248 N.Y. 13301-M"]);
    }
}
