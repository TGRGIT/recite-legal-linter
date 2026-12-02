//! Court resolution: from the text of a parenthetical, or from the reporter that
//! implies a court, to the table's entry for it.

use super::normalise::{self, JURISDICTIONS};
use super::Tables;
use crate::parse::CaseCite;

/// A court resolved from a parenthetical, possibly with a bankruptcy prefix applied.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedCourt {
    /// The court table gives this entry no jurisdiction, so it names a level of court
    /// rather than a particular one — McGill's `(CA)`, `(QB)`, `(TD)`, used where the
    /// reporter already says which province. A level cannot contradict a reporter.
    pub generic: bool,
    /// Canonical abbreviation, e.g. `"S.D.N.Y."` or `"Bankr. S.D.N.Y."`.
    pub abbrev: String,
    /// The court's name as the court table gives it, `"Supreme Court of Ohio"`. A court
    /// composed rather than found has the base court's name with what was added in
    /// parentheses — `Bankr.`, or a McGill province — and a trial court built from
    /// Appendix 4(C)'s words has the text as written.
    pub name: String,
    /// The court table's class: `scotus`, `circuit`, `district`, `bankruptcy`,
    /// `specialized`, `state-high`, `state-inter` or `state-trial` in the American tables,
    /// `scc`, `prov-appeal` and their fellows in the Canadian. A prefix brings its own:
    /// `Bankr.` and `B.A.P.` make a `bankruptcy` court, `C.C.` a `circuit` one.
    pub class: String,
    /// The class's place in the hierarchy, lower for a higher court; see
    /// [`Tables::class_rank`].
    pub rank: u32,
    /// See [`Court::place`](super::Court::place).
    pub place: Option<String>,
    /// See [`Court::circuit`](super::Court::circuit).
    pub circuit: Option<String>,
    /// See [`Court::appeals_to`](super::Court::appeals_to).
    pub appeals_to: Option<String>,
    /// See [`Court::subject`](super::Court::subject).
    pub subject: Option<String>,
    /// See [`Court::adopted_by`](super::Court::adopted_by).
    pub adopted_by: Vec<String>,
    /// See [`Court::prior_panels_bind`](super::Court::prior_panels_bind).
    pub prior_panels_bind: bool,
    /// See [`Court::inter_binds_statewide`](super::Court::inter_binds_statewide).
    pub inter_binds_statewide: bool,
    /// True when the text differed from the canonical form only in spacing/punctuation.
    pub misformatted: bool,
    /// See [`Court::curated`](super::Court::curated). Carried here because the rules that reason about a court
    /// see a `ResolvedCourt`, not the table entry, and a class or a circuit that came
    /// from courts-db is a guess they must not act on.
    pub curated: bool,
}

impl Tables {
    /// Which court decided a case: the parenthetical names it when the reporter does
    /// not. Where the reporter alone identifies the court — `410 U.S.` is the Supreme
    /// Court, `Cal. Rptr.` a California court — ALWD 19.6(a) says to leave the
    /// parenthetical out, so the reporter's `implies_court` is the only thing that can
    /// supply it.
    pub fn court_of_case(&self, c: &CaseCite) -> Option<ResolvedCourt> {
        if let Some(text) = &c.court {
            if let Some(resolved) = self.court(&text.value) {
                return Some(resolved);
            }
        }
        let (reporter, _) = self.reporter(&c.reporter.value)?;
        self.court(reporter.implies_court.as_deref()?)
    }

    /// Resolve a court abbreviation as written in a parenthetical.
    ///
    /// A court whose name is spelled out instead of abbreviated is resolved too, and
    /// comes back `misformatted`: ALWD 19.6(a) requires the abbreviation from Appendix
    /// 1 or 4, so `Ohio Court of Appeals` is a citation to a court recite knows
    /// perfectly well, written the wrong way. Reporting it as an unknown court would
    /// send the writer to extend the table instead of to Appendix 4.
    pub fn court(&self, text: &str) -> Option<ResolvedCourt> {
        let text = text.trim();
        if let Some(c) = self.court_exact(text) {
            return Some(c);
        }
        // The table's own name for the court: `Supreme Court of Ohio` is cited `Ohio`,
        // which no amount of word-by-word abbreviating would arrive at.
        if let Some(&idx) = self.by_court_name.get(&normalise::court_name_key(text)) {
            let c = &self.courts[idx];
            return Some(ResolvedCourt {
                generic: false,
                abbrev: c.abbrev.clone(),
                name: c.name.clone(),
                class: c.class.clone(),
                rank: self.class_rank(&c.class),
                place: c.place.clone(),
                circuit: c.circuit.clone(),
                appeals_to: c.appeals_to.clone(),
                subject: c.subject.clone(),
                adopted_by: c.adopted_by.clone(),
                prior_panels_bind: c.prior_panels_bind,
                inter_binds_statewide: c.inter_binds_statewide,
                misformatted: true,
                curated: c.curated,
            });
        }
        // McGill 3.9 prefixes a level of court with the province where the reporter does
        // not already supply it: `(Ont HC)` is the High Court in Ontario. The level is in
        // the table; the province is not part of it.
        if let Some((jurisdiction, rest)) = text.split_once(' ') {
            if JURISDICTIONS.contains(&jurisdiction) {
                if let Some(mut c) = self.court_exact(rest.trim()) {
                    if c.generic {
                        c.abbrev = format!("{jurisdiction} {}", c.abbrev);
                        c.name = format!("{} ({jurisdiction})", c.name);
                        c.misformatted = c.abbrev != text;
                        return Some(c);
                    }
                }
            }
        }
        // Written out word by word, whole or in part: `Ohio Court of App.`
        if let Some(rewritten) = self.abbreviate_court_words(text) {
            if let Some(mut c) = self.court_exact(&rewritten) {
                c.misformatted = true;
                return Some(c);
            }
        }
        // A department, district or division carried in the parenthetical. ALWD
        // 19.6(c)(4) leaves one out unless it matters, and when it does, wants it written
        // the way that court itself orders and numbers it, with any of its words that
        // Appendix 3(G) lists shortened, so the ordinal is put back where the writer had
        // it rather than dropped — `N.Y. 2d. App Div` is the Appellate Division,
        // misspelt, not an unknown court.
        self.court_with_subdivision(text)
            .or_else(|| self.court_with_trailing_subdivision(text))
            .or_else(|| self.state_high_court_spelled_out(text))
            .or_else(|| self.constructed_trial_court(text))
    }

    /// A trial court built the way Appendix 4(B) has the writer build one it does not
    /// list, on the pattern of the courts it does, with whatever further words Appendix
    /// 4(C) supplies: the state's abbreviation and the 4(C) words, `Ga. Juv. Ct.`,
    /// `Ohio Prob. Ct.`, `Md. Dist. Ct.`.
    /// And Appendix 1's county courts, `Fla. Broward County Ct.` (Florida) and `Bergen
    /// County Ct.` (New Jersey, where the reporter names the state), with 4(C)'s `Cnty.`
    /// accepted for `County`. The court is recognised and nothing is claimed about it:
    /// the table has no entry to vouch for its place in the hierarchy.
    fn constructed_trial_court(&self, text: &str) -> Option<ResolvedCourt> {
        let text = text.trim();
        let county =
            regex!(r"^(?:(?P<state>.+?)\s+)?(?:[A-Z][a-z]+\s+){1,2}(?:County|Cnty\.)\s+Ct\.$");
        let state = if let Some(c) = county.captures(text) {
            // `Palm Beach County Ct.` names no state: the optional state takes `Palm`
            // first, and a county of two words with nothing before it is the reading
            // left when `Palm` is no state.
            let bare = regex!(r"^(?:[A-Z][a-z]+\s+){1,2}(?:County|Cnty\.)\s+Ct\.$");
            c.name("state")
                .map(|m| m.as_str())
                .filter(|s| !bare.is_match(text) || self.court_exact(s.trim()).is_some())
        } else {
            // The state is the first word or two; everything after it 4(C) words, ending
            // in a court and naming no appellate one, which the table lists.
            let mut found = None;
            let first_two_spaces = text.match_indices(' ').map(|(i, _)| i).take(2);
            for split in first_two_spaces {
                let (head, rest) = (&text[..split], text[split..].trim());
                let words: Vec<&str> = rest.split_whitespace().collect();
                let all_4c = words.iter().all(|w| self.court_abbrev_words.contains(*w));
                if all_4c && words.last() == Some(&"Ct.") && !words.contains(&"App.") {
                    found = Some(head);
                    break;
                }
            }
            Some(found?)
        };
        let place = match state {
            Some(s) => {
                let c = self.court_exact(s.trim())?;
                if c.class != "state-high" {
                    return None;
                }
                c.place
            }
            None => None,
        };
        Some(ResolvedCourt {
            generic: false,
            abbrev: text.to_string(),
            name: text.to_string(),
            class: "state-trial".to_string(),
            rank: self.class_rank("state-trial"),
            place,
            circuit: None,
            appeals_to: None,
            subject: None,
            adopted_by: Vec::new(),
            prior_panels_bind: false,
            inter_binds_statewide: true,
            misformatted: false,
            curated: false,
        })
    }

    /// `Wash. Sup. Ct.`, `Ohio Sup. Ct.`, `Mass. Sup. Jud. Ct.`: the state's court of last
    /// resort with the words for it added, which 19.6(c)(4) leaves out: the parenthetical
    /// gives the state's abbreviation alone, without naming its highest court. Only where
    /// the state's abbreviation is that court, and the whole is not a
    /// court of its own: `N.Y. Sup. Ct.` is New York's trial court, and is found before
    /// this is tried.
    fn state_high_court_spelled_out(&self, text: &str) -> Option<ResolvedCourt> {
        let text = text.trim();
        let state = [
            " Sup. Jud. Ct.",
            " Supreme Judicial Court",
            " Sup. Ct.",
            " S. Ct.",
            " Supreme Court",
        ]
        .iter()
        .find_map(|s| text.strip_suffix(s))?;
        let mut c = self.court_exact(state.trim())?;
        if c.class != "state-high" {
            return None;
        }
        c.misformatted = true;
        Some(c)
    }

    /// A state court followed by the department, district, division or county that
    /// 19.6(c)(4) lets the writer add when it is relevant, in the court's own style:
    /// `N.Y. App. Div. 2d Dep't`, `Ill. App. Ct. 1st Dist.`, `Wash. Ct. App. Div. 2`,
    /// `Mo. Ct. App. E.D.`, `N.Y. Sup. Ct. Suffolk Cty.` (as the guide's own Menna example
    /// prints it; Appendix 3(G) gives `Cnty.`, and both are accepted). The court is
    /// resolved without it and the subdivision is kept as written. Only a state court
    /// takes one here: 19.6(c)(1) tells the writer to omit a federal court's division,
    /// and the division rule says so.
    fn court_with_trailing_subdivision(&self, text: &str) -> Option<ResolvedCourt> {
        let caps = regex!(
            r"^(?P<court>.+?)\s+(?P<sub>[0-9]{1,2}(?:st|d|nd|rd|th)\s+(?:Dep['\x{2019}]t|Dist\.|Cir\.|Div\.)|(?:Div\.|Dep['\x{2019}]t|Dist\.)\s+[0-9]{1,2}|[NESW]\.D\.|(?:[A-Z][a-z]+\s+){1,2}(?:Cnty\.|Cty\.))$"
        )
        .captures(text.trim())?;
        let base = caps.name("court")?.as_str();
        let sub = caps.name("sub")?.as_str();
        let mut c = self.court_exact(base).or_else(|| {
            self.abbreviate_court_words(base)
                .and_then(|r| self.court_exact(&r))
                .map(|mut c| {
                    c.misformatted = true;
                    c
                })
        })?;
        if !c.class.starts_with("state-") {
            return None;
        }
        c.abbrev = format!("{} {sub}", c.abbrev);
        Some(c)
    }

    /// Resolve a court whose abbreviation carries an ordinal subdivision, by setting the
    /// ordinal aside, resolving the rest, and putting it back in the same position.
    fn court_with_subdivision(&self, text: &str) -> Option<ResolvedCourt> {
        let tokens: Vec<&str> = text.split_whitespace().collect();
        let at = tokens.iter().position(|t| normalise::is_ordinal(t))?;
        let ordinal = normalise::ordinal_form(tokens[at]);
        let rest: Vec<&str> = tokens
            .iter()
            .enumerate()
            .filter(|(i, _)| *i != at)
            .map(|(_, t)| *t)
            .collect();
        let joined = rest.join(" ");
        let mut c = self.court_exact(&joined).or_else(|| {
            self.abbreviate_court_words(&joined)
                .and_then(|r| self.court_exact(&r))
        })?;
        // Rebuild the canonical abbreviation with the ordinal in the writer's position,
        // counted in tokens of the canonical form rather than of what they wrote.
        let mut canon: Vec<String> = c.abbrev.split_whitespace().map(str::to_string).collect();
        let insert_at = at.min(canon.len());
        canon.insert(insert_at, ordinal);
        c.abbrev = canon.join(" ");
        // `Fla. 2d Dist. Ct. App.` is the form the guide itself prints; only a court that
        // differs from the rebuilt abbreviation has anything wrong with it.
        c.misformatted = !normalise::same_folded(&c.abbrev, text.trim());
        Some(c)
    }

    /// Rewrite a court's name with Appendix 4(C), so that a name written out in words can
    /// be looked up as the abbreviation it should have been. Words the appendix does not
    /// cover — a state, a city — are kept as written; the result is only ever a lookup
    /// key, so a wrong guess fails to match rather than inventing a court. `None` when
    /// there was nothing to rewrite.
    fn abbreviate_court_words(&self, text: &str) -> Option<String> {
        let tokens: Vec<&str> = text.split_whitespace().collect();
        if tokens.len() < 2 || tokens.len() > 16 {
            return None;
        }
        let norm: Vec<String> = tokens
            .iter()
            .map(|t| normalise::court_word_key(t))
            .collect();
        let mut out: Vec<&str> = Vec::with_capacity(tokens.len());
        let mut changed = false;
        let mut i = 0;
        while i < tokens.len() {
            if let Some((n, abbrev)) = self
                .court_words
                .get(&norm[i])
                .into_iter()
                .flatten()
                .filter(|(phrase, _)| i + phrase.len() <= tokens.len())
                .find(|(phrase, _)| norm[i..i + phrase.len()] == phrase[..])
                .map(|(phrase, abbrev)| (phrase.len(), abbrev.as_str()))
            {
                changed |= n > 1 || abbrev != tokens[i];
                if !abbrev.is_empty() {
                    out.push(abbrev);
                }
                i += n;
            } else if normalise::is_connector(&norm[i]) {
                changed = true;
                i += 1;
            } else {
                out.push(tokens[i]);
                i += 1;
            }
        }
        (changed && !out.is_empty()).then(|| out.join(" "))
    }

    /// Resolve a court abbreviation written in the table's own form, allowing for the
    /// spacing and punctuation slips `abbreviation_key` folds away.
    ///
    /// Handles the `Bankr.` and `B.A.P.` prefixes, which are not enumerated in the table
    /// because they compose with every district and circuit.
    fn court_exact(&self, text: &str) -> Option<ResolvedCourt> {
        // An abbreviation the table holds outright is that court, whatever prefix it
        // begins with: `C.C.P.A.` is the Court of Customs and Patent Appeals, not the
        // Court of Appeals composed with `C.C.`.
        if let Some(&idx) = self.by_court_norm.get(&normalise::abbreviation_key(text)) {
            let c = &self.courts[idx];
            let accepted = normalise::same_folded(text, &c.abbrev)
                || c.aliases.iter().any(|a| normalise::same_folded(a, text));
            return Some(ResolvedCourt {
                generic: c.jurisdiction.is_none(),
                misformatted: !accepted,
                curated: c.curated,
                abbrev: c.abbrev.clone(),
                name: c.name.clone(),
                class: c.class.clone(),
                rank: self.class_rank(&c.class),
                place: c.place.clone(),
                circuit: c.circuit.clone(),
                appeals_to: c.appeals_to.clone(),
                subject: c.subject.clone(),
                adopted_by: c.adopted_by.clone(),
                prior_panels_bind: c.prior_panels_bind,
                inter_binds_statewide: c.inter_binds_statewide,
            });
        }
        // `C.C.` marks an old federal circuit court under Rule 19.6(c)(3) and composes
        // with a district the same way the bankruptcy prefixes do.
        // `Bankr. S.D.N.Y.` takes a space; `C.C.E.D. Tex.` does not — 9.2(b) closes up
        // adjacent single capitals, and C.C. is two of them.
        for (prefix, class, gap) in [
            ("Bankr.", "bankruptcy", " "),
            ("B.A.P.", "bankruptcy", " "),
            ("C.C.", "circuit", ""),
        ] {
            let pnorm = normalise::abbreviation_key(prefix);
            let tnorm = normalise::abbreviation_key(text);
            if tnorm.len() > pnorm.len() && tnorm.starts_with(&pnorm) {
                let rest_norm = &tnorm[pnorm.len()..];
                if let Some(&idx) = self.by_court_norm.get(rest_norm) {
                    let base = &self.courts[idx];
                    // Each prefix takes one kind of court: a bankruptcy court and an old
                    // circuit court are a district's (`Bankr. N.D. Ala.`, `C.C.D. Mass.`),
                    // a bankruptcy appellate panel a circuit's (`B.A.P. 9th Cir.`).
                    // `Bankr. Tex.` and `B.A.P. S.D.N.Y.` name no court. courts-db classes
                    // some historic districts as circuits, so an imported base is let
                    // through either way.
                    let fits = match prefix {
                        "B.A.P." => base.class == "circuit",
                        _ => base.class == "district" || (!base.curated && base.class == "circuit"),
                    };
                    if !fits {
                        continue;
                    }
                    let canonical = format!("{prefix}{gap}{}", base.abbrev);
                    return Some(ResolvedCourt {
                        generic: false,
                        misformatted: !normalise::same_folded(&canonical, text),
                        curated: base.curated,
                        abbrev: canonical,
                        name: format!("{} ({})", base.name, prefix),
                        class: class.to_string(),
                        rank: self.class_rank(class),
                        // A bankruptcy court sits in the district it names and belongs
                        // to its circuit. An old circuit court does NOT: the pre-1912
                        // circuit courts were principally trial courts, abolished by the
                        // Judicial Code of 1911, and are not the court of appeals whose
                        // abbreviation they resemble. Leaving them unplaced makes the
                        // authority analysis answer "unknown" instead of "binding".
                        place: if prefix == "C.C." {
                            None
                        } else {
                            base.place.clone()
                        },
                        circuit: if prefix == "C.C." {
                            None
                        } else {
                            base.circuit.clone()
                        },
                        appeals_to: None,
                        subject: None,
                        adopted_by: Vec::new(),
                        prior_panels_bind: false,
                        inter_binds_statewide: true,
                    });
                }
            }
        }
        let idx = *self.by_court_norm.get(&normalise::abbreviation_key(text))?;
        let c = &self.courts[idx];
        let accepted = normalise::same_folded(text, &c.abbrev)
            || c.aliases.iter().any(|a| normalise::same_folded(a, text));
        Some(ResolvedCourt {
            generic: c.jurisdiction.is_none(),
            misformatted: !accepted,
            curated: c.curated,
            abbrev: c.abbrev.clone(),
            name: c.name.clone(),
            class: c.class.clone(),
            rank: self.class_rank(&c.class),
            place: c.place.clone(),
            circuit: c.circuit.clone(),
            appeals_to: c.appeals_to.clone(),
            subject: c.subject.clone(),
            adopted_by: c.adopted_by.clone(),
            prior_panels_bind: c.prior_panels_bind,
            inter_binds_statewide: c.inter_binds_statewide,
        })
    }
}
