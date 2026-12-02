//! Signal rules: how a signal is punctuated, and the order of authorities.

use super::{ids, Finding, RuleContext};
use crate::authority;
use crate::data::{self, ResolvedCourt, System};
use crate::parse::{Citation, CiteKind, Signal, SignalIssue, SignalUse, StatuteCite};

pub fn run(ctx: &RuleContext) {
    let citations = &ctx.parsed.citations;
    for cite in citations {
        let Some(sig) = cite.signal.as_ref() else {
            continue;
        };
        match &sig.issue {
            Some(SignalIssue::Punctuation { suggestion }) => {
                // The canonical spelling is the American one; a manual that punctuates
                // signals differently is asked what it wants before anything is reported.
                let want = canonical_signal(ctx, suggestion);
                if same_spelling(&sig.text, &want) {
                    check_capitalisation(ctx, cite, sig);
                    continue;
                }
                ctx.push(
                    Finding::new(
                        ids::SIGNAL_PUNCTUATION,
                        cite.block,
                        sig.start..sig.end,
                        format!("the signal {:?} is written {:?}", want, sig.text),
                    )
                    .suggest(want),
                );
            }
            Some(SignalIssue::Unknown) => {
                ctx.push(
                    Finding::new(
                        ids::SIGNAL_UNKNOWN,
                        cite.block,
                        sig.start..sig.end,
                        format!("{:?} is not a recognised introductory signal", sig.text),
                    )
                    .note(
                        "The signals are: [none], e.g., accord, see, see also, cf., compare, \
                         contrast, contra, but see, but cf., see generally.",
                    ),
                );
            }
            None => {
                // No American problem, but the schema may still spell the signal
                // differently: `See, e.g.,` is `See e.g.` under McGill 1.3.6.
                let want = canonical_signal(ctx, &sig.text);
                if !same_spelling(&sig.text, &want) {
                    ctx.push(
                        Finding::new(
                            ids::SIGNAL_PUNCTUATION,
                            cite.block,
                            sig.start..sig.end,
                            format!("the signal {:?} is written {:?}", want, sig.text),
                        )
                        .suggest(want),
                    );
                } else {
                    check_capitalisation(ctx, cite, sig);
                }
            }
        }
    }

    check_order(ctx, citations);
}

/// Is the signal as written `want`, whatever kind of space stands between its words? A
/// no-break space keeps `But see` on one line and is a space all the same.
fn same_spelling(written: &str, want: &str) -> bool {
    written.split_whitespace().eq(want.split_whitespace())
}

/// The signal as this manual punctuates it. McGill 1.3.6 puts nothing between the signal
/// and the authority, and the guide drops the period from abbreviations generally, so
/// what the American manuals write `See, e.g.,` is `See e.g.` in Canada and `Cf.` is
/// `Cf`.
fn canonical_signal(ctx: &RuleContext, american: &str) -> String {
    let conv = ctx.config.conventions();
    let mut s = american.to_string();
    if !conv.signal_comma {
        s = s.replace(',', "");
    }
    let mut words: Vec<String> = s.split_whitespace().map(str::to_string).collect();
    if !conv.abbreviation_periods {
        // The period comes off a one-word abbreviation such as `cf.`, but not off `e.g.`,
        // whose periods are internal to it. The guide excepts e.g., i.e. and etc. from
        // the rule that drops them.
        if let Some(last) = words.last_mut() {
            if last.ends_with('.') && !last[..last.len() - 1].contains('.') {
                last.pop();
            }
        }
    }
    words.join(" ")
}

/// ALWD 3.4: a signal that opens a citation sentence takes a capital letter, and one that
/// opens a citation clause takes a lower-case letter. Inside a string citation the
/// signals after the first follow a semicolon and are lower case, as in all of 3.6(b)'s
/// examples; so `...; see Byrd v. United States`, never `...; See`.
fn check_capitalisation(ctx: &RuleContext, cite: &Citation, sig: &SignalUse) {
    if sig.signal == Signal::None {
        return;
    }
    let text = ctx.block_text(cite.block);
    if cite.position > 0 && sig.capitalised {
        ctx.push(
            Finding::new(
                ids::SIGNAL_PUNCTUATION,
                cite.block,
                sig.start..sig.end,
                format!(
                    "a signal after a semicolon in a string citation is lower case: {:?}",
                    data::lower_first(&sig.text)
                ),
            )
            .suggest(data::lower_first(&sig.text)),
        );
    } else if cite.position == 0
        && sig.capitalised
        && opens_a_clause(text[..sig.start.min(text.len())].trim_end())
    {
        // 3.4's lower case for a signal that opens a citation clause — one set off by a
        // comma inside a textual sentence (2.1(b)).
        ctx.push(
            Finding::new(
                ids::SIGNAL_PUNCTUATION,
                cite.block,
                sig.start..sig.end,
                format!(
                    "a signal that begins a citation clause is lower case: {:?}",
                    data::lower_first(&sig.text)
                ),
            )
            .suggest(data::lower_first(&sig.text)),
        );
    } else if cite.position == 0
        && !sig.capitalised
        && super::ends_a_sentence(text[..sig.start.min(text.len())].trim_end())
    {
        ctx.push(
            Finding::new(
                ids::SIGNAL_PUNCTUATION,
                cite.block,
                sig.start..sig.end,
                format!(
                    "capitalise a signal that begins a citation sentence: {:?}",
                    data::upper_first(&sig.text)
                ),
            )
            .suggest(data::upper_first(&sig.text)),
        );
    }
}

/// Does `before` end with the comma that sets a citation clause off inside a sentence of
/// text — `…is narrow, See Clark` or `…of the reasonable buyer,” E.g., Haldane` — or with
/// the semicolon of a string whose authority before recite does not read (`Fed. R. Evid.
/// 403; But cf. Morrow`, a string citation with its `but` capitalised)?
fn opens_a_clause(before: &str) -> bool {
    let t = before.trim_end_matches(['"', '\u{201d}', '\u{2019}', '\'']);
    (t.ends_with(',') || t.ends_with(';')) && t.len() > 1
}

fn check_order(ctx: &RuleContext, citations: &[Citation]) {
    let chains = ctx.chains();
    let american = ctx.tables.system() == System::Us;
    // The authority before, in the order of authorities: not a later reporter of a
    // parallel citation, not the history or related authority that tags along with a
    // case (ALWD 4.2(e)), and not a citation inside another's parenthetical.
    let mut prev: Option<usize> = None;
    // The signal governing the authority before: its own, or the one that introduced the
    // string it is in, which "carr[ies] through" to the end of it (3.6(a)).
    let mut current = Signal::None;
    for (i, b) in citations.iter().enumerate() {
        if b.nested || chains.continues_chain(i) || tags_along(ctx, i) {
            continue;
        }
        let own = b.signal.as_ref().map(|s| s.signal);
        let Some(p) = prev.replace(i) else {
            current = own.unwrap_or(Signal::None);
            continue;
        };
        let a = &citations[p];
        // Chart 3.1's `compare ... with ...` and `contrast ... with ...`: the authority
        // after `with` is the second half of the signal, not a citation of its own, and
        // the string goes on after it under the same signal.
        if compared_with(ctx, a, b) {
            continue;
        }
        // History set off by a comma opens a group of its own, which the next authority
        // joins with its semicolon: `A, aff'd, B; C` is still one string of A and C.
        let same_string = a.group == b.group
            || citations[p + 1..i]
                .iter()
                .all(|c| !c.nested && c.block == b.block);
        if !same_string || b.position == 0 {
            current = own.unwrap_or(Signal::None);
            continue;
        }
        // Inside a string citation an authority with no signal of its own is governed by
        // the signal that introduced the string, so there is nothing to order.
        let Some(written) = own else {
            check_authority_order(ctx, (p, a), (i, b));
            continue;
        };
        let sa = current;
        // 3.6(b): but see and but cf. lose their `but` when they follow citations that
        // another contradicting signal has introduced. Chart 3.1 says which: but see after
        // contra, and but cf. after contra or but see. So there `see` is but see and `cf.`
        // is but cf. — `Contra A; see B; cf. C` is in order — and a `but` kept there is
        // reported. A `see` after but see is not one of them: it is support, out of order.
        let omits_but = |s: Signal| match s {
            Signal::ButSee => sa == Signal::Contra,
            Signal::ButCf => matches!(sa, Signal::Contra | Signal::ButSee),
            _ => false,
        };
        let sb = match written {
            Signal::See if american && omits_but(Signal::ButSee) => Signal::ButSee,
            Signal::Cf if american && omits_but(Signal::ButCf) => Signal::ButCf,
            other => other,
        };
        current = sb;
        if american && omits_but(written) {
            if let Some(sig) = b.signal.as_ref() {
                let without = regex!(r"(?i)^but\s+")
                    .replace(sig.text.trim(), "")
                    .into_owned();
                ctx.push(
                    Finding::new(
                        ids::SIGNAL_ORDER,
                        b.block,
                        sig.start..sig.end,
                        format!(
                            "omit \"but\" after a signal indicating contradiction: {without:?}"
                        ),
                    )
                    .suggest(without),
                );
            }
        }

        if sb.rank() < sa.rank() {
            let where_ = b
                .signal
                .as_ref()
                .map(|s| s.start..s.end)
                .unwrap_or(b.start..b.end);
            ctx.push(
                Finding::new(
                    ids::SIGNAL_ORDER,
                    b.block,
                    where_,
                    format!(
                        "{:?} comes before {:?} in a string citation",
                        display_signal(sb),
                        display_signal(sa)
                    ),
                )
                .note(
                    "Order: [no signal], e.g., accord, see, see also, cf., compare, contra, \
                     but see, but cf., see generally.",
                ),
            );
            continue;
        }
        if sa != sb {
            continue; // different signals: the ordering rule below does not apply
        }
        check_authority_order(ctx, (p, a), (i, b));
    }
}

/// Is `b` the authority after the `with` of a `compare` or `contrast` that `a` opened?
fn compared_with(ctx: &RuleContext, a: &Citation, b: &Citation) -> bool {
    a.block == b.block
        && ctx
            .block_text(b.block)
            .get(a.end..b.lead_end())
            .is_some_and(|between| regex!(r"^[^;]*,\s*(?:and\s+)?with\s*$").is_match(between))
}

/// Is the citation at `i` attached to the authority before it rather than an authority of
/// its own in the string? ALWD 4.2(e): a case's place in a string is fixed by the
/// decision itself, and its prior or subsequent history stays attached to that decision's
/// full citation. A related authority introduced by `quoted in`, `cited in` or
/// `reprinted in` is attached the same way: it says where the first may be found, and is
/// not another authority the string relies on.
fn tags_along(ctx: &RuleContext, i: usize) -> bool {
    if super::history::history_root(ctx.doc, ctx.parsed, ctx.tables, ctx.chains(), i).is_some() {
        return true;
    }
    let citations = &ctx.parsed.citations;
    let (Some(prev), Some(cite)) = (i.checked_sub(1).map(|p| &citations[p]), citations.get(i))
    else {
        return false;
    };
    prev.block == cite.block
        && ctx
            .block_text(cite.block)
            .get(prev.end..cite.lead_end())
            .is_some_and(|between| {
                regex!(r"^\s*,?\s*(?:quoted|cited|reprinted)\s+in\b").is_match(between)
            })
}

/// A section number as a sequence to compare: its runs of digits by value, so § 1983
/// comes before § 2000e-2 and § 12101.
fn section_key(section: &str) -> Vec<(u64, String)> {
    regex!(r"(\d+)|(\D+)")
        .captures_iter(section.trim())
        .map(|c| match (c.get(1), c.get(2)) {
            (Some(d), _) => (d.as_str().parse().unwrap_or(u64::MAX), String::new()),
            (_, Some(t)) => (0, t.as_str().to_lowercase()),
            _ => (0, String::new()),
        })
        .collect()
}

/// Where a case stands in ALWD 4.3(d): federal before state, and then —
#[derive(Debug, Clone, PartialEq, Eq)]
enum Place {
    /// 4.3(d)(1): one of the federal courts in the order the rule lists them, each a
    /// category of its own (`0` the Supreme Court … `16` the agencies). The name is the
    /// agency's for an agency, which is ordered "alphabetically by agency", and empty
    /// otherwise.
    Federal(u8, String),
    /// 4.3(d)(2): state courts sort by the state's name, A to Z, and the courts of one
    /// state by their rank. The state's name and the court's rank.
    State(String, u32),
}

/// ALWD 4.3(d)(1) lists the federal courts one by one, and each is a category of its own
/// for reverse chronological order: the Court of Claims, the Court of Customs and Patent
/// Appeals and the Bankruptcy Appellate Panels above the district courts; the Judicial
/// Panel on Multidistrict Litigation and the Court of International Trade above the
/// bankruptcy courts; then the Court of Federal Claims, the Court of Appeals for the
/// Armed Forces, the Court of Appeals for Veterans Claims, the Tax Court and the agencies,
/// in that order. A federal court the rule does not list — a service court of criminal
/// appeals, the Foreign Intelligence Surveillance Court — has no place in it and is not
/// ordered.
fn federal_place(court: &ResolvedCourt) -> Option<Place> {
    let folded = data::fold_apostrophes(&court.abbrev);
    let abbrev = folded.trim();
    let category = match abbrev {
        _ if court.class == "scotus" => 0,
        "Emer. Ct. App." => 2,
        "Temp. Emer. Ct. App." => 3,
        "Ct. Cl." => 4,
        // The Court of Customs Appeals, which became the Court of Customs and Patent
        // Appeals.
        "C.C.P.A." | "Ct. Cust. App." => 5,
        _ if abbrev.starts_with("B.A.P.") => 6,
        _ if court.class == "circuit" => 1,
        _ if court.class == "district" => 7,
        "J.P.M.L." => 8,
        // The Court of International Trade, and the Customs Court it replaced.
        "Ct. Int'l Trade" | "Cust. Ct." => 9,
        _ if abbrev.starts_with("Bankr.") => 10,
        "Reg'l Rail Reorg. Ct." => 11,
        // The Court of Federal Claims, whose predecessors were the Court of Claims' trial
        // division and then the Claims Court.
        "Fed. Cl." | "Cl. Ct." => 12,
        // The Court of Appeals for the Armed Forces, once the Court of Military Appeals.
        "C.A.A.F." | "C.M.A." => 13,
        "Vet. App." => 14,
        // The Tax Court, once the Board of Tax Appeals.
        "T.C." | "B.T.A." => 15,
        "B.I.A." | "B.C.A." | "B.P.A.I." | "T.T.A.B." => {
            return Some(Place::Federal(16, court.name.to_lowercase()));
        }
        _ => return None,
    };
    Some(Place::Federal(category, String::new()))
}

fn check_authority_order(
    ctx: &RuleContext,
    (ia, a): (usize, &Citation),
    (ib, b): (usize, &Citation),
) {
    use crate::parse::CodeKind;
    // Constitutions and statutes precede cases; regulations and other administrative
    // materials follow them.
    let kind_rank = |c: &Citation| -> Option<u8> {
        match &c.kind {
            // ALWD 4.3(b) is one category for all of them: it lists codified federal
            // statutes as item (1) and codified STATE statutes as item (5), and 4.3(b)
            // comes before 4.3(d) Cases. A state code used to fall into the catch-all
            // below, so `Roe v. Wade …; 42 U.S.C. § 1983` was reported and the identical
            // `Roe v. Wade …; Mass. Gen. Laws ch. 272, § 53` was not.
            CiteKind::Statute(s) if s.kind == CodeKind::Usc || s.kind == CodeKind::State => Some(0),
            CiteKind::Case(_) => Some(1),
            CiteKind::Statute(s) if s.kind == CodeKind::Cfr => Some(2),
            // A model code, uniform law or sentencing guideline is NOT enacted law. ALWD
            // 4.3(i) files them under secondary sources, item (1), which this rule does
            // not order — so they are unranked on purpose rather than by omission.
            CiteKind::Statute(s) if s.kind == CodeKind::Model => None,
            _ => None,
        }
    };
    if let (Some(ka), Some(kb)) = (kind_rank(a), kind_rank(b)) {
        if kb < ka {
            let msg = match (ka, kb) {
                (_, 0) => "statutes are cited before cases within a signal",
                (2, 1) => "cases are cited before regulations within a signal",
                _ => "authorities are out of order within a signal",
            };
            ctx.push(Finding::new(
                ids::STRING_CITE_ORDER,
                b.block,
                b.start..b.end,
                msg,
            ));
            return;
        }
    }

    // Within the statutes, 4.3(b) puts codified federal statutes first, as item (1),
    // ordered by title number and then by section number, and codified state statutes at
    // item (5), ordered by state, alphabetically.
    if let (CiteKind::Statute(x), CiteKind::Statute(y)) = (&a.kind, &b.kind) {
        let state = |s: &StatuteCite| {
            ctx.tables
                .code(&s.code.value)
                .map(|c| c.jurisdiction.clone())
        };
        let message = match (&x.kind, &y.kind) {
            (CodeKind::State, CodeKind::Usc) => {
                Some("federal statutes are cited before state statutes".to_string())
            }
            (CodeKind::Usc, CodeKind::Usc) => {
                let key = |s: &StatuteCite| {
                    (
                        s.title.as_ref().map(|t| t.value),
                        section_key(&s.number.value),
                    )
                };
                (key(y) < key(x))
                    .then(|| "federal statutes are cited by title, then by section".to_string())
            }
            (CodeKind::State, CodeKind::State) => match (state(x), state(y)) {
                (Some(sx), Some(sy)) if sy < sx => Some(format!(
                    "state statutes are ordered alphabetically by state: {sy} before {sx}"
                )),
                _ => None,
            },
            _ => None,
        };
        if let Some(message) = message {
            ctx.push(Finding::new(
                ids::STRING_CITE_ORDER,
                b.block,
                b.start..b.end,
                message,
            ));
        }
        return;
    }

    if a.as_case().is_none() || b.as_case().is_none() {
        return;
    }
    // A parallel citation gives its court and year once, after its last reporter, so
    // both are read off the whole chain.
    let chains = ctx.chains();
    let chain = |head: usize| {
        ctx.parsed
            .citations
            .iter()
            .enumerate()
            .skip(head)
            .take_while(move |(i, _)| chains.head[*i] == head)
            .filter_map(|(_, c)| c.as_case())
    };
    // (where it stands, year, court abbreviation)
    let rank = |head: usize| -> Option<(Place, i32, String)> {
        let court = chain(head).find_map(|c| ctx.tables.court_of_case(c));
        let year = chain(head).find_map(|c| c.year.as_ref().map(|y| y.value))?;
        let place = match &court {
            Some(court) if court.class.starts_with("state-") => {
                // A court with no place — `App. Div.` written without its state — cannot
                // be put in alphabetical order.
                let name = authority::place_name(Some(court.place.as_deref()?));
                let name = name.strip_prefix("the ").unwrap_or(name);
                Place::State(name.to_string(), ctx.tables.class_rank(&court.class))
            }
            Some(court) => federal_place(court)?,
            // No court: a federal reporter says which level of court it reports. A state
            // reporter without a court names no state, so it has no place to compare.
            None => {
                let rep = chain(head)
                    .find_map(|c| ctx.tables.reporter(&c.reporter.value).map(|(r, _)| r))?;
                match rep.court_classes.first()?.as_str() {
                    "scotus" => Place::Federal(0, String::new()),
                    "circuit" => Place::Federal(1, String::new()),
                    "district" => Place::Federal(7, String::new()),
                    _ => return None,
                }
            }
        };
        Some((place, year, court.map(|c| c.abbrev).unwrap_or_default()))
    };
    let (Some((pa, ya, aa)), Some((pb, yb, ab))) = (rank(ia), rank(ib)) else {
        return;
    };
    let higher = || {
        Some((
            "decisions of the higher court are cited first".to_string(),
            false,
        ))
    };
    let chronological = || {
        Some((
            format!("within one court, cite in reverse chronological order: {yb} before {ya}"),
            true,
        ))
    };
    let finding = match (&pa, &pb) {
        // Federal authorities come before state authorities.
        (Place::Federal(..), Place::State(..)) => None,
        (Place::State(..), Place::Federal(..)) => Some((
            "federal decisions are cited before state decisions".to_string(),
            false,
        )),
        (Place::Federal(x, _), Place::Federal(y, _)) if y < x => higher(),
        (Place::Federal(x, xn), Place::Federal(y, yn)) if x == y && yn < xn => Some((
            "agency decisions are ordered alphabetically by agency".to_string(),
            false,
        )),
        // Reverse chronological order applies within one category: the federal courts
        // of appeals are one, as are the district courts, and an agency is one.
        (Place::Federal(x, xn), Place::Federal(y, yn)) if x == y && xn == yn && yb > ya => {
            chronological()
        }
        (Place::Federal(..), Place::Federal(..)) => None,
        // Different states: alphabetical by the state's name, not its abbreviation —
        // Maine (Me.) before Maryland (Md.) before Massachusetts (Mass.), Washington
        // (Wash.) before West Virginia (W. Va.).
        (Place::State(x, _), Place::State(y, _)) if x != y => (y < x).then(|| {
            (
                format!("state decisions are ordered alphabetically by state: {y} before {x}"),
                false,
            )
        }),
        // One state: by rank of court, then by date within one court.
        (Place::State(_, ra), Place::State(_, rb)) if rb < ra => higher(),
        (Place::State(_, ra), Place::State(_, rb)) if rb == ra && yb > ya && aa == ab => {
            chronological()
        }
        (Place::State(..), Place::State(..)) => None,
    };
    if let Some((message, by_date)) = finding {
        let f = Finding::new(ids::STRING_CITE_ORDER, b.block, b.start..b.end, message);
        ctx.push(if by_date {
            f.note("Order of authorities is by court, then by date, most recent first.")
        } else {
            f
        });
    }
}

fn display_signal(s: Signal) -> &'static str {
    match s {
        Signal::None => "[no signal]",
        other => other.canonical(),
    }
}
