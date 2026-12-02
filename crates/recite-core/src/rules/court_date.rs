//! Court-and-date parenthetical rules.

use regex::Regex;

use super::{ids, Finding, RuleContext};
use crate::catalog::Schema;
use crate::data::{Reporter, ResolvedCourt};
use crate::parse::{CaseCite, Citation, CiteKind};

pub fn run(ctx: &RuleContext) {
    let citations = &ctx.parsed.citations;
    let chains = ctx.chains();
    for (idx, cite) in citations.iter().enumerate() {
        let CiteKind::Case(case) = &cite.kind else {
            continue;
        };
        if case.short_form || case.name_is_short {
            // A short form carries no court-and-date parenthetical of its own.
            check_dates(ctx, cite.block, case);
            continue;
        }
        // A citation followed by a parallel citation shares the later parenthetical.
        let has_parallel_successor = chains.has_parallel_successor(idx);
        // In `30 N.Y.3d 100, 90 N.E.3d 100 (2017)` the official reporter beside this one
        // already names the court; requiring it again in the parenthetical is wrong.
        // In `100 P.3d 1, 200 Cal. Rptr. 3d 5 (2005)` neither reporter names the court,
        // so the parenthetical must; only a chain whose first reporter implies the court
        // may leave it out.
        //
        // The second clause is the other way a chain is covered: one court parenthetical,
        // written once at the end, serves every member. `100 P.3d 1, 200 Cal. Rptr. 3d 5
        // (Cal. 2005)` is the ordinary parallel form under all four manuals, and without
        // this the head of the chain was reported as lacking a court that the chain in
        // fact names. A chain with no court anywhere is still reported.
        let follows_parallel = (chains.chain_implies_court[idx] && chains.continues_chain(idx))
            || chains.chain_has_court[idx];

        // A citation the writer is about to give subsequent history for may leave its
        // year to the history's own citation (ALWD 19.8(d)). Prior history — `rev'g`,
        // `aff'g` — is not that: the earlier decision's year is not the cited one's, and
        // 19.8(d) speaks of subsequent history only. The Bluebook's R10.5(d), as the
        // sources the docs cite work it, applies to prior history too (`(4th Cir.), aff'g
        // 800 F. Supp. 56 (M.D.N.C. 1992)`), so the distinction is ALWD's alone.
        let alwd = ctx.config.schema == Schema::Alwd;
        let history_follows = ctx
            .tables
            .case_words()
            .history
            .phrase_after(&ctx.block_text(cite.block)[cite.end..])
            .is_some_and(|p| !(alwd && super::history::is_prior(p)));

        check_dates(ctx, cite.block, case);
        check_date_form(ctx, cite, case);
        if history_follows {
            check_history_same_year(ctx, idx, citations, case);
        }
        // A public domain citation carries the year at the front, so a print reporter
        // cited in parallel after it needs no parenthetical of its own (19.6(c)(5)).
        let chain_dated = chains.chain_has_year[idx];
        // Judged from the identifier's own volume: the case-name reader may take the
        // authority in front of it for a name, and `cite.start` with it.
        let database_parallel = case.database
            && !chains.continues_chain(idx)
            && parallel_to_preceding_authority(ctx.block_text(cite.block), case.volume.start);
        if !has_parallel_successor && !history_follows && !chain_dated && !database_parallel {
            check_presence(ctx, cite, case);
        }
        check_court(ctx, cite, case, follows_parallel);
    }
}

/// ALWD 19.7: a case cited to a print reporter, the Federal Appendix among them, takes the
/// year of decision alone; a case no reporter publishes takes the full date, month, day
/// and year.
fn check_date_form(ctx: &RuleContext, cite: &Citation, case: &CaseCite) {
    let (Some(paren), Some(year)) = (case.paren.as_ref(), case.year.as_ref()) else {
        return;
    };
    if case.public_domain {
        return;
    }
    // 19.7 turns on the reporter being a print reporter, and 19.14(c) gives the other
    // side of it: a case may be cited to a looseleaf service only while no reporter or
    // commercial database carries it, and then 31.1(h) gives it the exact date, the month
    // shortened as Appendix 3(A) does it: `(D. Or. Sep. 9, 2019)`.
    // Nothing in reporters-db says which of the two an imported reporter is, so for one
    // the curated table has not vouched for, neither form is reported.
    if ctx
        .tables
        .reporter(&case.reporter.value)
        .is_some_and(|(r, _)| !r.curated)
    {
        return;
    }
    let head_end = year
        .start
        .saturating_sub(paren.start)
        .min(paren.value.len());
    let head = &paren.value[..head_end];
    // A court abbreviation may contain a word that also names a month: the District of
    // the Northern Mariana Islands is `D.N. Mar. I.`, and a user-defined `[[courts]]`
    // entry may collide the same way. The date always follows the court inside the
    // parenthetical, so a court the table recognises is skipped before the month is
    // looked for; suggesting the year alone would otherwise delete the court.
    //
    // The court's span is the part before the date whether or not the table knows it, so
    // it is skipped either way: `N. Mar. I. Commw. Super. Ct.` is not a court recite
    // holds, and its `Mar.` is not March.
    let after_court = case
        .court
        .as_ref()
        .map_or(0, |c| c.end.saturating_sub(paren.start));
    let dateable = head.get(after_court..).unwrap_or("");
    let has_month = month_word().is_match(dateable);
    // A month with no day after it is not the exact date either: `(N.D. Ill. Jan. 2005)`.
    let has_day = regex!(r"[0-9]{1,2}(?:st|nd|rd|th)?,?\s*$").is_match(dateable.trim_end());
    if case.database {
        if !has_month || !has_day {
            ctx.push(
                Finding::new(
                    ids::DATE_FORM,
                    cite.block,
                    year.start..year.end,
                    "a case cited to a database is not in a reporter, so its parenthetical \
                     gives the exact date: Month Day, Year",
                )
                .note("For example: (N.D. Ill. Jan. 5, 2005)."),
            );
        } else {
            check_month_form(ctx, cite, paren.start + after_court, dateable);
        }
        return;
    }
    let Some((rep, _)) = ctx.tables.reporter(&case.reporter.value) else {
        return; // a looseleaf service recite does not know: no rule to apply
    };
    // A looseleaf service such as United States Law Week is cited with an exact date, as
    // 19.6(b)'s own example shows, and 31.1(h) requires the full month, day and year for a
    // decision a looseleaf service reports.
    if rep.kind == "looseleaf" {
        if !has_month || !has_day {
            ctx.push(
                Finding::new(
                    ids::DATE_FORM,
                    cite.block,
                    year.start..year.end,
                    "a case in a looseleaf service gives the exact date: Month Day, Year",
                )
                .note("For example: (U.S. Dec. 11, 2012)."),
            );
        }
        return;
    }
    // 19.6(c)(2): a pre-split Fifth Circuit unit "add[s] the abbreviated month of
    // decision", as `(5th Cir. Unit B Aug. 1981)` does; without it the unit is reported.
    if case
        .court
        .as_ref()
        .is_some_and(|c| regex!(r"\bUnit [AB]\b").is_match(&c.value))
    {
        if !has_month {
            ctx.push(Finding::new(
                ids::DATE_FORM,
                cite.block,
                year.start..year.end,
                "a Fifth Circuit unit adds the abbreviated month of decision before the year \
                 (19.6(c)(2))",
            ));
        }
        return;
    }
    if has_month {
        let month_start = month_word()
            .find(dateable)
            .map(|m| paren.start + after_court + m.start())
            .unwrap_or(year.start);
        ctx.push(
            Finding::new(
                ids::DATE_FORM,
                cite.block,
                month_start..year.end,
                format!(
                    "a case cited to a print reporter gives the year of decision only: {}",
                    year.value
                ),
            )
            .suggest(year.value.to_string()),
        );
    }
}

fn month_word() -> &'static Regex {
    regex!(
        r"\b(?:January|February|March|April|August|September|October|November|December|Jan|Feb|Mar|Apr|May|June|July|Aug|Sept|Sep|Oct|Nov|Dec)\b\.?"
    )
}

/// The exact date a database citation gives is written as Appendix 3(A) abbreviates the
/// month — `Jan.`, `Mar.`, `Sep.`, with May, June and July in full — and with a cardinal
/// day: 11.3(c), "Do not use ordinal numbers in dates", `Nov. 10, 2010` and not `Nov.
/// 10th, 2010`. `dateable` starts at `offset` in the block.
fn check_month_form(ctx: &RuleContext, cite: &Citation, offset: usize, dateable: &str) {
    let Some(c) = regex!(
        r"\b(?P<m>January|February|March|April|August|September|October|November|December|Jan|Feb|Mar|Apr|May|June|July|Aug|Sept|Sep|Oct|Nov|Dec)(?P<dot>\.)?\s+(?P<d>[0-9]{1,2})(?P<ord>st|nd|rd|th)?\b"
    )
    .captures(dateable) else {
        return;
    };
    let (Some(whole_m), Some(m), Some(d)) = (c.get(0), c.name("m"), c.name("d")) else {
        return;
    };
    let month = m.as_str();
    let abbrev = match month {
        "January" | "Jan" => "Jan.",
        "February" | "Feb" => "Feb.",
        "March" | "Mar" => "Mar.",
        "April" | "Apr" => "Apr.",
        "August" | "Aug" => "Aug.",
        "September" | "Sep" => "Sep.",
        "Sept" => "Sept.",
        "October" | "Oct" => "Oct.",
        "November" | "Nov" => "Nov.",
        "December" | "Dec" => "Dec.",
        other => other, // May, June, July: written in full, no period
    };
    let dot = if c.name("dot").is_some() { "." } else { "" };
    let written_month = format!("{month}{dot}");
    let ordinal = c.name("ord").is_some();
    if written_month == abbrev && !ordinal {
        return;
    }
    let message = if ordinal {
        "a date takes a cardinal day, not an ordinal one (11.3(c))".to_string()
    } else {
        format!("abbreviate the month as Appendix 3(A) does: {abbrev}")
    };
    ctx.push(
        Finding::new(
            ids::DATE_FORM,
            cite.block,
            offset + whole_m.start()..offset + whole_m.end(),
            message,
        )
        .suggest(format!("{abbrev} {}", d.as_str())),
    );
}

/// ALWD 19.8(d): when the subsequent history falls in the year the case was decided, the
/// year is given once, in the history citation's parenthetical, and the first court/date
/// parenthetical carries the court alone. `749 F.3d 192 (3d Cir.), rev'd, 574 U.S. 13
/// (2014)`.
fn check_history_same_year(ctx: &RuleContext, idx: usize, citations: &[Citation], case: &CaseCite) {
    let Some(year) = case.year.as_ref() else {
        return;
    };
    // The history citation is the next one; its own year may sit on the last member of
    // a parallel chain.
    let mut j = idx + 1;
    let history_year = loop {
        let Some(next) = citations.get(j) else {
            break None;
        };
        if next.block != citations[idx].block {
            break None;
        }
        match next.as_case() {
            Some(c) if c.year.is_some() => break c.year.as_ref().map(|y| y.value),
            Some(_)
                if citations
                    .get(j + 1)
                    .is_some_and(|n| super::is_parallel_pair(ctx.doc, next, n)) =>
            {
                j += 1;
            }
            _ => break None,
        }
    };
    if history_year == Some(year.value) {
        let text = ctx.block_text(citations[idx].block);
        // The year and the space before it come out; the court stays.
        let mut s = year.start;
        while s > 0 && text.as_bytes()[s - 1] == b' ' {
            s -= 1;
        }
        let mut e = year.end;
        // A parenthetical that held only the year goes with it: `410 U.S. 113 (1973),
        // reh'g denied` becomes `410 U.S. 113, reh'g denied`, not `410 U.S. 113 (),`.
        let open = text[..year.start].trim_end_matches(' ');
        let close = text[year.end..].trim_start_matches(' ');
        if let (Some(o), true) = (open.strip_suffix('('), close.starts_with(')')) {
            s = o.trim_end_matches(' ').len();
            e = year.end + (text.len() - year.end - close.len()) + 1;
        }
        // An exact date — `(N.D. Ill. Jan. 5, 2005)` — loses more than its year; what it
        // should keep is the writer's call, so the finding makes no edit.
        let exact_date = case
            .paren
            .as_ref()
            .is_some_and(|p| month_word().is_match(&p.value));
        let finding = Finding::new(
            ids::HISTORY_SAME_YEAR,
            citations[idx].block,
            s..e,
            format!(
                "the subsequent history is from {}, the same year; give the year only \
                 in the history citation's parenthetical",
                year.value
            ),
        );
        ctx.push(if exact_date {
            finding
        } else {
            finding.suggest("")
        });
    }
}

fn check_dates(ctx: &RuleContext, block: usize, case: &CaseCite) {
    let Some(year) = case.year.as_ref() else {
        return;
    };
    let now = ctx.current_year;
    if year.value > now {
        ctx.push(Finding::new(
            ids::DATE_FUTURE,
            block,
            year.start..year.end,
            format!("the parenthetical year {} is in the future", year.value),
        ));
    } else if year.value < 1600 {
        ctx.push(Finding::new(
            ids::DATE_IMPLAUSIBLE,
            block,
            year.start..year.end,
            format!(
                "{} is not a plausible year of decision; a digit is probably missing",
                year.value
            ),
        ));
    }
}

fn check_presence(ctx: &RuleContext, cite: &Citation, case: &CaseCite) {
    if case.year.is_some() {
        return;
    }
    // A citation inside another citation's parentheses with no case name of its own is a
    // parallel citation, and takes the enclosing citation's date. Georgia writes them that
    // way — `265 Ga. 762 (452 SE2d 756) (1995)` — 3,577 times in 43,865 opinions. One that
    // does carry a name is a different authority being cited, and does need its own date.
    if cite.nested && case.name.is_none() {
        return;
    }
    let block = cite.block;
    if follows_louisiana_public_domain(ctx.block_text(block), case.volume.start) {
        return;
    }
    // 29.5: an A.L.R. annotation is cited `Author, Annotation, Title, 100 A.L.R.5th 1, § 2
    // (2002)`, and the section pinpoint the guide prefers sits between the page and the
    // date, where no case pinpoint does. The scanner stops at it and finds no
    // date; but an annotation is not a case, and 19.7 has nothing to say about it.
    if is_annotation(ctx, cite, case) {
        return;
    }
    // A trailing parenthetical with no year at all, or no parenthetical.
    let where_ = case
        .paren
        .as_ref()
        .map(|p| p.start..p.end)
        .unwrap_or(cite.start..cite.end);
    if case.extra_parens.is_empty() && case.paren.is_none() {
        ctx.push(Finding::new(
            ids::DATE_MISSING,
            block,
            where_,
            "full citation has no court-and-date parenthetical",
        ));
    } else {
        ctx.push(Finding::new(
            ids::DATE_MISSING,
            block,
            where_,
            "the citation's parenthetical gives no year of decision",
        ));
    }
}

/// A database identifier with no case name, set after a comma straight after something
/// else: the parallel citation the guide adds to an authority recite does not read as a
/// case. Chapter 22 adds one to a bill or a committee report, 25.3 to the Federal
/// Register and 25.5(b) to an agency reporter, and all three have one shape: the print
/// citation with its date — a report's number and year, say — then a comma and the
/// database identifier. The date belongs to the authority in front, and 19.7 does not
/// reach the identifier. A parallel to a case recite does read is a chain, and is judged
/// as one.
///
/// A signal is not an authority: `E.g., 2005 WL 123456` is still a case without its
/// name or its date.
fn parallel_to_preceding_authority(text: &str, start: usize) -> bool {
    let before = text[..start.min(text.len())].trim_end();
    let Some(before) = before.strip_suffix(',') else {
        return false;
    };
    let before = before.trim_end();
    let Some(last) = before.chars().last() else {
        return false;
    };
    // A docket number ends in a digit too, and 19.14's database form puts one before
    // the identifier: `Smith v. Jones, No. 05-1234, 2005 WL 123456` is no parallel. A
    // number an authority is cited by is a different thing — `ECF No. 532, 2014 WL`, or
    // a committee report's `Rep. No.` before its Westlaw identifier — so only a segment
    // that is the docket number.
    let segment = before.rsplit(',').next().unwrap_or(before);
    if regex!(r"^\s*(?:(?:Civ|Crim)[a-z]*\.?\s+(?:A(?:ction)?\.?\s+)?)?Nos?\.\s").is_match(segment)
    {
        return false;
    }
    // A page, a number or a closing parenthetical; `E.g.,` ends in a period.
    last.is_ascii_digit() || last == ')'
}

/// Is this "case" an A.L.R. or L.R.A. annotation — the word `Annotation` written in the
/// lead, as 29.5(a) requires?
fn is_annotation(ctx: &RuleContext, cite: &Citation, case: &CaseCite) -> bool {
    let rep = case.reporter.value.as_str();
    if !(rep.starts_with("A.L.R") || rep.starts_with("L.R.A")) {
        return false;
    }
    let text = ctx.block_text(cite.block);
    let mut lo = cite.start.saturating_sub(160);
    while !text.is_char_boundary(lo) {
        lo -= 1;
    }
    text[lo..case.reporter.start.min(text.len())].contains("Annotation,")
}

/// The public domain form Appendix 1 sets out for a Louisiana opinion issued after 1993:
/// the case name, the opinion number (with `p.` and a page when a pinpoint is given, in
/// which case 19.5(c) wants the Southern Reporter pinpoint too), the court and a numeric
/// date (month/day/two-digit year) in parentheses, then a semicolon and the Southern
/// Reporter parallel — `Sutton v. Lambert, 94-2301 (La. App. 1 Cir. 6/23/95); 657 So. 2d
/// 697`. The court and the date are in the public domain half, and the Southern Reporter
/// citation that follows takes no parenthetical of its own. Appendix 2 prints the same
/// form with a comma, and a four-digit year in its second example, so both are accepted.
fn follows_louisiana_public_domain(text: &str, start: usize) -> bool {
    let mut lo = start.saturating_sub(48);
    while !text.is_char_boundary(lo) {
        lo -= 1;
    }
    let before = &text[lo..start.min(text.len())];
    regex!(
        r"\(La\.(?:\s*App\.\s*[0-9]{1,2}\s*Cir\.)?\s+[0-9]{1,2}/[0-9]{1,2}/(?:[0-9]{2}|[0-9]{4})\)\s*[,;]\s*$"
    )
    .is_match(before)
}

fn check_court(ctx: &RuleContext, cite: &Citation, case: &CaseCite, follows_parallel: bool) {
    let block = cite.block;
    let reporter = ctx.tables.reporter(&case.reporter.value).map(|(r, _)| r);

    // ALWD 19.6(c)(1): a federal court of appeals is named without the state an appeal
    // came up from, so `(9th Cir. (Cal.) 2015)` is wrong. The nested group is stripped
    // before the court is looked up, so it has to be reported from the parenthetical.
    if let Some(paren) = case.paren.as_ref() {
        if let (Some(a), Some(b)) = (paren.value.find('('), paren.value.rfind(')')) {
            if b > a {
                let inner = &paren.value[a..=b];
                // The space before the group goes with it, or deleting it as suggested
                // leaves `(9th Cir.  2015)`.
                let space = paren.value[..a].len() - paren.value[..a].trim_end().len();
                let start = paren.start + a - space;
                ctx.push(
                    Finding::new(
                        ids::COURT_ABBREVIATION_FORM,
                        block,
                        start..paren.start + a + inner.len(),
                        format!("omit {inner:?}: the parenthetical carries the court and the date, and nothing else"),
                    )
                    .suggest(""),
                );
            }
        }
    }

    match case.court.as_ref() {
        Some(court_text) => {
            let resolved = ctx.tables.court(&court_text.value);
            let Some(court) = resolved else {
                // ALWD 19.6(c)(1): a federal district court is named without its division
                // or unit, so `(N.D. Tex. Dallas Div. 2019)` is wrong; the court is the
                // one before the division, and that is what is reported.
                //
                // Federal only. `N.J. Super. App. Div.` is not the New Jersey Supreme Court
                // with a division left on, nor `N.Y. Sup. Ct. App. Div.` the trial court:
                // an appellate division is a different court, and the suggestion turned a
                // decision of one into a decision of the other.
                if let Some(c) = division_bases(&court_text.value)
                    .iter()
                    .find_map(|base| ctx.tables.court(base))
                    .filter(|c| matches!(c.class.as_str(), "district" | "bankruptcy"))
                {
                    ctx.push(
                        Finding::new(
                            ids::COURT_ABBREVIATION_FORM,
                            block,
                            court_text.start..court_text.end,
                            format!(
                                "omit the division of the district court: {:?} is cited {:?}",
                                court_text.value, c.abbrev
                            ),
                        )
                        .suggest(c.abbrev),
                    );
                    return;
                }
                // Do not complain about a court we cannot even name when the reporter is
                // itself unknown; one diagnostic for the pair is enough.
                if !case.reporter_unknown {
                    ctx.push(
                        Finding::new(
                            ids::COURT_UNKNOWN,
                            block,
                            court_text.start..court_text.end,
                            format!(
                                "{:?} is not a court abbreviation recite recognises",
                                court_text.value
                            ),
                        )
                        .note(
                            "Add it under [[courts]] in recite.toml if it is a court your \
                             jurisdiction uses.",
                        ),
                    );
                }
                return;
            };
            // Only where the table can vouch for the form to write. An imported entry's
            // abbreviation is courts-db's, not Appendix 4's, and prescribing it rewrote
            // ALWD's `D.C.` into `D.C. Ct. App.`
            if court.misformatted && court.curated {
                ctx.push(
                    Finding::new(
                        ids::COURT_ABBREVIATION_FORM,
                        block,
                        court_text.start..court_text.end,
                        format!(
                            "{:?} should be written {:?}",
                            court_text.value, court.abbrev
                        ),
                    )
                    .suggest(court.abbrev.clone()),
                );
            }
            let Some(rep) = reporter else { return };
            // A public domain citation is read against the reporter its postal code shares
            // a spelling with (`2015 ME 12` against Maine Reports), but its parenthetical,
            // where a court sets one, is the court's own format, not a redundancy.
            if rep.implies_court.as_deref() == Some(court.abbrev.as_str()) && !case.public_domain {
                // ALWD 19.6(b) prints a court parenthetical on a Supreme Court reporter as
                // Incorrect. For every other reporter that names its court, 19.6(a) says
                // only that the abbreviation is "unnecessary" — a weaker thing to say, and
                // a weaker thing to report.
                let scotus_only = rep.court_classes.iter().all(|c| c == "scotus");
                let rule = if scotus_only {
                    ids::COURT_PARENTHETICAL_REDUNDANT
                } else {
                    ids::COURT_PARENTHETICAL_UNNECESSARY
                };
                ctx.push(
                    Finding::new(
                        rule,
                        block,
                        court_text.start..court_text.end,
                        format!(
                            "omit the court: {} is published only by the {}",
                            rep.abbrev, court.name
                        ),
                    )
                    .suggest(""),
                );
                return;
            }
            let year = case.year.as_ref().map(|y| y.value);
            // A bare level of court — McGill's `(CA)`, `(QB)`, `(TD)`, used where the
            // reporter already names the province — says nothing that could contradict
            // the reporter, and the same abbreviation serves several courts.
            // The gate in `accepts_court_class` is on the REPORTER. The other half of the
            // comparison is the court's class, and on an imported court that came from
            // courts-db's taxonomy, not Appendix 1 — `E.D.S.C.` arrives classed as a court
            // of appeals, which turns `208 F. Supp. 344 (E.D.S.C. 1962)`, a correct
            // citation, into an error. Both sides have to be vouched for.
            if !court.generic
                && court.curated
                && !rep.accepts_court(&court.abbrev, &court.class, court.place.as_deref(), year)
            {
                ctx.push(
                    Finding::new(
                        ids::REPORTER_COURT_MISMATCH,
                        block,
                        // The reporter and the court contradict each other, so the whole
                        // citation is what the reader needs to see.
                        cite.start..cite.end,
                        format!(
                            "{} does not report decisions of {} ({})",
                            rep.abbrev,
                            court.abbrev,
                            ctx.tables.class_label(&court.class)
                        ),
                    )
                    .note(suggest_reporter_for(ctx, rep, &court, year)),
                );
            }
        }
        None => {
            let Some(rep) = reporter else { return };
            // A public domain identifier names its court (19.11): `2011 Ark. 474` is the
            // Supreme Court's and `2013 Ark. App. 750` the Court of Appeals'.
            if rep.court_required && case.year.is_some() && !follows_parallel && !case.public_domain
            {
                ctx.push(Finding::new(
                    ids::COURT_PARENTHETICAL_MISSING,
                    block,
                    case.paren
                        .as_ref()
                        .map(|p| p.start..p.end)
                        .unwrap_or(case.reporter.start..case.reporter.end),
                    format!(
                        "{} does not identify the deciding court; name it before the year",
                        rep.abbrev
                    ),
                ));
            }
        }
    }
}

/// The courts a trailing division name might belong to, longest first.
///
/// `N.D. Tex. Dallas Div.` could be `N.D. Tex.` with the Dallas division, or `N.D.` with a
/// "Tex. Dallas" division; only the court table can say which, and `N.D.` is the Supreme
/// Court of North Dakota. Taking the first split that parses named a different court
/// altogether, so every split of one to three capitalised division words is offered and
/// the caller keeps the longest one that resolves. `E.D. Va. Alexandria Division`, whose
/// shortest split (`E.D.`) is no court at all, resolves for the same reason.
fn division_bases(court: &str) -> Vec<String> {
    let court = court.trim();
    let head = match court
        .strip_suffix("Div.")
        .or_else(|| court.strip_suffix("Division"))
    {
        Some(h) if h.ends_with(char::is_whitespace) => h.trim_end(),
        _ => return Vec::new(),
    };
    let starts: Vec<usize> = head
        .char_indices()
        .filter(|&(i, c)| {
            !c.is_whitespace() && (i == 0 || head[..i].ends_with(char::is_whitespace))
        })
        .map(|(i, _)| i)
        .collect();
    let mut out = Vec::new();
    for words in 1..=3usize {
        if starts.len() <= words {
            break;
        }
        let at = starts[starts.len() - words];
        // A division is named in capitalised words — `Dallas`, `San Jose`.
        if !head[at..]
            .split_whitespace()
            .all(|w| w.starts_with(char::is_uppercase))
        {
            continue;
        }
        let base = head[..at].trim_end();
        if !base.is_empty() {
            out.push(base.to_string());
        }
    }
    out
}

/// Name a reporter that does carry the court in question, when one exists.
///
/// App. 1(A) lists reporters court by court and series by series, so the ones named have
/// to take this court in this year: F. Supp. 3d is no home for a 1950 district court
/// decision, nor F.R.D. for a court of appeals', nor Fed. Cl. for the Tax Court's.
fn suggest_reporter_for(
    ctx: &RuleContext,
    rep: &Reporter,
    court: &ResolvedCourt,
    year: Option<i32>,
) -> String {
    let fits = |r: &&Reporter| {
        r.curated
            // The cited reporter's jurisdiction, or — for a regional or state reporter
            // cited for another state's court — the court's own state.
            && (r.jurisdiction == rep.jurisdiction
                || court
                    .place
                    .as_ref()
                    .is_some_and(|p| r.places.contains(p)))
            && r.accepts_court(&court.abbrev, &court.class, court.place.as_deref(), year)
            && year.is_none_or(|y| r.covers_year(y, 0))
            // A reporter that names a court of its own (Fed. Cl., T.C.) holds no other's.
            && r.implies_court.as_ref().is_none_or(|c| *c == court.abbrev)
    };
    let all: Vec<&Reporter> = ctx.tables.reporters().iter().filter(fits).collect();
    // The court's own reporter first; then those whose first class is the court's — F.3d
    // for a court of appeals, F. Supp. 2d for a district court — before the ones that
    // only also take it (F.R.D., B.R.).
    let own: Vec<&str> = all
        .iter()
        .filter(|r| r.implies_court.is_some())
        .map(|r| r.abbrev.as_str())
        .collect();
    let primary: Vec<&str> = all
        .iter()
        .filter(|r| r.court_classes.first() == Some(&court.class))
        .map(|r| r.abbrev.as_str())
        .collect();
    let candidates: Vec<&str> = if !own.is_empty() {
        own
    } else if !primary.is_empty() {
        primary
    } else {
        all.iter().map(|r| r.abbrev.as_str()).collect()
    };
    let candidates: Vec<&str> = candidates.into_iter().take(3).collect();
    if candidates.is_empty() {
        return "Check the reporter, or the court named in the parenthetical.".to_string();
    }
    let list = candidates.join(", ");
    // Reporter abbreviations end in a period of their own; do not add a second.
    let stop = if list.ends_with('.') { "" } else { "." };
    format!("Decisions of that court appear in {list}{stop}")
}

#[cfg(test)]
mod tests {
    use super::division_bases;

    #[test]
    fn a_division_is_stripped_back_longest_court_first() {
        // "N.D." is the Supreme Court of North Dakota, so it must not come first.
        assert_eq!(
            division_bases("N.D. Tex. Dallas Div."),
            vec!["N.D. Tex.".to_string(), "N.D.".to_string()]
        );
        assert_eq!(
            division_bases("N.D. Cal. San Jose Div."),
            vec![
                "N.D. Cal. San".to_string(),
                "N.D. Cal.".to_string(),
                "N.D.".to_string()
            ]
        );
        assert_eq!(
            division_bases("E.D. Va. Alexandria Division"),
            vec!["E.D. Va.".to_string(), "E.D.".to_string()]
        );
        assert_eq!(
            division_bases("D. Ariz. Prescott Div."),
            vec!["D. Ariz.".to_string(), "D.".to_string()]
        );
    }

    #[test]
    fn a_court_without_a_division_is_left_alone() {
        assert!(division_bases("S.D. Fla.").is_empty());
        assert!(division_bases("7th Cir.").is_empty());
        assert!(division_bases("Div.").is_empty());
    }
}
