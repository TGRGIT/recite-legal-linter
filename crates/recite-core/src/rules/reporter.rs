//! Reporter rules: abbreviation form, series, volume, and the choice of reporter.

use regex::Regex;

use super::{ids, Finding, RuleContext};
use crate::data;
use crate::parse::{CaseCite, Citation, CiteKind, Spanned};

fn bad_ordinal() -> &'static Regex {
    regex!(r"[0-9](?:nd|rd|D\b|ND|RD|TH|Nd|Rd|Th)")
}

/// Rewrite `2nd`/`3rd`/upper-case ordinals into their citation forms so that a spacing
/// problem can be reported separately from an ordinal problem.
fn fix_ordinals(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let b: Vec<char> = s.chars().collect();
    let mut i = 0;
    while i < b.len() {
        if b[i].is_ascii_digit() {
            let rest: String = b[i + 1..].iter().collect();
            let lower = rest.to_ascii_lowercase();
            if lower.starts_with("nd") || lower.starts_with("rd") {
                out.push(b[i]);
                out.push('d');
                i += 3;
                continue;
            }
            if lower.starts_with("th") {
                out.push(b[i]);
                out.push_str("th");
                i += 3;
                continue;
            }
            if lower.starts_with('d') {
                out.push(b[i]);
                out.push('d');
                i += 2;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    out
}

pub fn run(ctx: &RuleContext) {
    let citations = &ctx.parsed.citations;
    let group_sizes = &ctx.parsed.group_sizes;
    for (idx, cite) in citations.iter().enumerate() {
        let CiteKind::Case(case) = &cite.kind else {
            continue;
        };
        check_form(ctx, cite.block, case);
        // 19.4(c): only the last member of a parallel citation carries the date, and it
        // dates every member. Without it the first — the official reporter, the one
        // 19.4(c) puts first — was the one reporter never checked against its year.
        let year = case.year.as_ref().map(|y| y.value).or_else(|| {
            if case.short_form {
                return None;
            }
            let mut j = idx;
            while let Some(next) = citations.get(j + 1) {
                if !super::is_parallel_pair(ctx.doc, &citations[j], next) {
                    break;
                }
                if let Some(y) = next.as_case().and_then(|c| c.year.as_ref()) {
                    return Some(y.value);
                }
                j += 1;
            }
            None
        });
        check_series_and_volume(ctx, cite.block, case, year);
        check_nominative(
            ctx,
            cite.block,
            case,
            citations
                .get(idx + 1)
                .filter(|n| super::is_parallel_pair(ctx.doc, cite, n)),
        );
        check_official_preference(ctx, idx, citations, group_sizes, case);
    }
}

fn check_form(ctx: &RuleContext, block: usize, case: &CaseCite) {
    // A public domain citation's "reporter" is the state's two-letter postal code
    // (19.11); the reporter rules have nothing to say about it. Neither do they about a
    // Lexis or Westlaw identifier (19.14(b)), which is modelled as a case whose reporter
    // is the database so that the name, court and date rules can run over it.
    if case.public_domain || case.database {
        return;
    }
    let raw = &case.reporter.value;
    let range = case.reporter.start..case.reporter.end;

    // ALWD 9.1(a): an abbreviation takes exactly the periods the table gives it, and an
    // ordinal contraction takes none. Reported separately from the reporter's own form so
    // that an otherwise correct abbreviation is not called unrecognised over one period.
    if let Some((s, e)) = case.reporter_trailing_period {
        let correct = ctx
            .tables
            .reporter(raw)
            .map(|(r, _)| r.abbrev.clone())
            .unwrap_or_else(|| raw.clone());
        // `U.S..` doubles the period the form already ends in; `A.3d.` adds one to a
        // form that ends in none. The same deletion fixes both, but only one of them is
        // a form that "does not end in a period".
        let msg = if correct.ends_with('.') {
            format!("{correct:?} takes one period at the end; delete the extra one")
        } else {
            format!("{correct:?} does not end in a period; delete the one after it")
        };
        ctx.push(Finding::new(ids::REPORTER_ABBREVIATION_FORM, block, s..e, msg).suggest(""));
    }

    if case.reporter_unknown {
        ctx.push(
            Finding::new(
                ids::REPORTER_UNKNOWN,
                block,
                range,
                format!("{raw:?} is not a reporter recite recognises"),
            )
            .note(
                "Checked against every reporter table recite ships for this manual. Add \
                 the reporter under [[reporters]] in recite.toml if your jurisdiction \
                 uses it.",
            ),
        );
        return;
    }

    let Some((rep, canonical)) = ctx.tables.reporter(raw) else {
        return;
    };
    if canonical {
        return;
    }
    // The findings below all say "the citation form is X" and offer X as a rewrite. On a
    // curated entry X is the Appendix 1 abbreviation. On an imported one it is whatever
    // reporters-db calls the edition, which nobody has checked against the appendix — so
    // the rewrite could turn correct ALWD text into something that is not. Recognising an
    // imported reporter is worth a great deal; prescribing its spelling is worth nothing.
    if !rep.curated {
        return;
    }

    let mut reported_ordinal = false;
    if bad_ordinal().is_match(raw) {
        reported_ordinal = true;
        ctx.push(
            Finding::new(
                ids::REPORTER_ORDINAL_FORM,
                block,
                range.clone(),
                format!(
                    "reporter series ordinal written as {raw:?}; the citation form is {:?}",
                    rep.abbrev
                ),
            )
            .suggest(rep.abbrev.clone()),
        );
    }

    // A spelling the tables recognise but that is a different NAME for the reporter, not
    // its citation form mistyped. `Atl. Rep.` is not `A.` spaced wrong; it is what the
    // Atlantic Reporter was called when the volume was printed. Telling the writer where
    // to put the spaces would be answering a question they did not ask.
    if ctx.tables.is_nonstandard_name(raw) {
        ctx.push(
            Finding::new(
                ids::REPORTER_NONSTANDARD_NAME,
                block,
                range,
                format!(
                    "{raw:?} names the same reporter as {:?}, which is the citation form",
                    rep.abbrev
                ),
            )
            .suggest(rep.abbrev.clone()),
        );
        return;
    }

    // 9.2(a) asks for a space, not for a particular character: a no-break space keeps
    // `S. Ct.` on one line and is still the space the abbreviation takes. Nor is the
    // apostrophe's shape a spacing question — the guide prints `F. App’x` with a curly
    // one, the table spells it straight.
    let written = fold_space_and_apostrophe(&fix_ordinals(raw));
    let table = fold_space_and_apostrophe(&rep.abbrev);
    // ALWD 9.2(e) lets a court filing "close up" the spaces in a reporter abbreviation to
    // conserve words, so `So.2d` is correct form there and only the ordinal is checked.
    // Closing up removes spaces; it does not license `F. 3d`, which adds one.
    let spacing_optional =
        ctx.config.document_type.allows_closed_reporter_spacing() && is_closed_up(&written, &table);
    if written != table && !spacing_optional {
        // Keep the writer's apostrophe: `F.App’x` becomes `F. App’x`, not `F. App'x`.
        let suggestion = if raw.contains('\u{2019}') {
            rep.abbrev.replace('\'', "\u{2019}")
        } else {
            rep.abbrev.clone()
        };
        // What is left after normalising ordinals is a spacing or punctuation problem.
        let msg = if reported_ordinal {
            format!("{raw:?} is also spaced incorrectly; the citation form is {suggestion:?}")
        } else {
            format!("{raw:?} should be written {suggestion:?}")
        };
        ctx.push(
            Finding::new(ids::REPORTER_SPACING, block, range, msg)
                .suggest(suggestion)
                .note(
                    "Adjacent single capitals close up (S.W.2d); abbreviations of two or \
                     more letters are set off by a space (S. Ct., F. Supp.).",
                ),
        );
    }
}

fn check_series_and_volume(ctx: &RuleContext, block: usize, case: &CaseCite, year: Option<i32>) {
    if case.public_domain {
        return;
    }
    let Some((rep, _)) = ctx.tables.reporter(&case.reporter.value) else {
        return;
    };
    // Both checks below read dates and volume counts out of the table. The curated table
    // takes them from ALWD Appendix 1; the imported one takes them from reporters-db,
    // which records a start of 1750 wherever it does not know, and no final volume at
    // all. Judging a citation against a date nobody vouched for would mean telling a
    // writer their year is wrong on the strength of a placeholder.
    if !rep.curated {
        return;
    }
    let range = case.reporter.start..case.reporter.end;

    // Volume beyond the end of a closed series.
    if let Some(max) = rep.max_volume {
        if case.volume.value > max {
            let successor = ctx
                .tables
                .family_of(rep)
                .into_iter()
                .find(|r| r.series == rep.series + 1)
                .map(|r| r.abbrev.clone());
            let mut f = Finding::new(
                ids::REPORTER_SERIES_VOLUME,
                block,
                case.volume.start..case.reporter.end,
                format!(
                    "{} ended at volume {}; there is no volume {}",
                    rep.abbrev, max, case.volume.value
                ),
            );
            if let Some(s) = successor {
                f = f.note(format!("Volumes after {max} appear in {s}."));
            }
            ctx.push(f);
        }
    }

    let Some(year) = year else {
        return;
    };
    // Leave implausible years to the date rules rather than compounding the report.
    if year < 1600 || year > ctx.current_year {
        return;
    }

    let tol = ctx.config.options.series_year_tolerance;
    if !rep.covers_year(year, tol) {
        let sibling = ctx
            .tables
            .family_of(rep)
            .into_iter()
            .find(|r| r.abbrev != rep.abbrev && r.covers_year(year, 0))
            .map(|r| (r.abbrev.clone(), r.start, r.end));
        match sibling {
            Some((abbrev, _, _)) => {
                ctx.push(
                    Finding::new(
                        ids::REPORTER_SERIES_YEAR,
                        block,
                        range,
                        format!(
                            "{} covers {}; a {year} decision belongs in {abbrev}",
                            rep.abbrev,
                            span_text(rep.start, rep.end)
                        ),
                    )
                    .suggest(abbrev),
                );
            }
            None if year < rep.start - tol => {
                ctx.push(Finding::new(
                    ids::REPORTER_YEAR_BEFORE_SERIES,
                    block,
                    range,
                    format!(
                        "{} began publication in {}; a {year} decision cannot appear in it",
                        rep.abbrev, rep.start
                    ),
                ));
            }
            None => {
                ctx.push(Finding::new(
                    ids::REPORTER_SERIES_YEAR,
                    block,
                    range,
                    format!(
                        "{} covers {}, which does not include {year}",
                        rep.abbrev,
                        span_text(rep.start, rep.end)
                    ),
                ));
            }
        }
    }

    // United States Reports volumes advance at a predictable rate.
    if rep.abbrev == "U.S." {
        if let Some(estimate) = ctx.tables.us_volume_year(case.volume.value) {
            let tol = ctx.config.options.us_volume_year_tolerance;
            if (estimate - year).abs() > tol {
                ctx.push(
                    Finding::new(
                        ids::REPORTER_VOLUME_YEAR_ANCHOR,
                        block,
                        case.volume.start..case.reporter.end,
                        format!(
                            "{} U.S. covers roughly {estimate}, but the parenthetical says {year}",
                            case.volume.value
                        ),
                    )
                    .note(format!(
                        "Volume and year disagree by {} years; the tolerance is {tol}.",
                        (estimate - year).abs()
                    )),
                );
            }
        }
    }
}

fn check_official_preference(
    ctx: &RuleContext,
    idx: usize,
    citations: &[Citation],
    group_sizes: &[usize],
    case: &CaseCite,
) {
    if case.short_form {
        return;
    }
    let Some((rep, _)) = ctx
        .tables
        .reporter(&case.reporter.value)
        .map(|(r, c)| (r.clone(), c))
    else {
        return;
    };
    let Some(preferred) = rep.prefer.clone() else {
        return;
    };
    let Some(year) = case.year.as_ref().map(|y| y.value) else {
        return;
    };
    if year > ctx.current_year - ctx.config.options.official_reporter_lag_years {
        return; // the official citation may not exist yet
    }
    // 19.4(b)(3) states the order of preference for a case "decided later than 1874";
    // 19.4(b)(4) governs the nominative reporters that came before it.
    if year <= 1874 {
        return;
    }
    // 19.10(b): an in-chambers opinion from before 1969 that United States Reports did
    // not print goes first to S. Ct., failing that to Rapp's collection, then to L. Ed.
    // or L. Ed. 2d, and last to U.S.L.W. Which of them were printed in U.S. is not
    // something recite can know, so it does not ask for U.S.
    if year <= 1969
        && case
            .extra_parens
            .iter()
            .any(|p| p.value.to_ascii_lowercase().contains("in chambers"))
    {
        return;
    }
    // A citation to the preferred reporter alongside this one — as a parallel citation or
    // elsewhere in the same string citation — is exactly what the rule asks for. Elsewhere
    // in the string it has to be the same decision, though: `See Smith v. Jones, 550 U.S.
    // 544 (2007); Miranda v. Arizona, 86 S. Ct. 1602 (1966)` cites Miranda to S. Ct. as
    // surely as if Smith were not there.
    let cite = &citations[idx];
    let group = cite.group;
    let _ = group_sizes;
    let same_decision = |c: &Citation| {
        let Some(other) = c.as_case() else {
            return false;
        };
        let same_year = other.year.as_ref().is_none_or(|y| y.value == year);
        let same_name = match (&other.name, &case.name) {
            (Some(a), Some(b)) => {
                data::abbreviation_key(&a.value) == data::abbreviation_key(&b.value)
            }
            _ => true,
        };
        same_year && same_name
    };
    let is_preferred = |c: &Citation| {
        matches!(&c.kind, CiteKind::Case(cc)
            if data::abbreviation_key(&cc.reporter.value)
                == data::abbreviation_key(&preferred))
    };
    // Walk the whole chain of parallel citations in both directions:
    // `384 U.S. 436, 86 S. Ct. 1602, 16 L. Ed. 2d 694` is one citation with three reporters.
    let mut neighbour_parallel = false;
    let mut j = idx;
    while j > 0 && super::is_parallel_pair(ctx.doc, &citations[j - 1], &citations[j]) {
        j -= 1;
        if is_preferred(&citations[j]) {
            neighbour_parallel = true;
        }
    }
    // 19.13 and 19.16(d): `___ U.S. ___`, blanks and then its S. Ct. parallel, cites the
    // official reporter for a decision whose bound volume has not yet given it a volume
    // and page, which is exactly the preferred citation.
    if let Some(head) = citations[j].as_case() {
        let text = ctx.block_text(citations[j].block);
        let lead = &text[citations[j].start.min(head.volume.start)..head.volume.start];
        if lead.contains("U.S. __") {
            return;
        }
    }
    let mut j = idx;
    while let Some(n) = citations.get(j + 1) {
        if !super::is_parallel_pair(ctx.doc, &citations[j], n) {
            break;
        }
        if is_preferred(n) {
            neighbour_parallel = true;
        }
        j += 1;
    }
    // The members of a string citation sit together in document order, so the walk
    // stops at its edges; scanning every citation for each one was quadratic in a
    // paragraph of thousands.
    let in_group = citations[..idx]
        .iter()
        .rev()
        .take_while(|c| c.group == group)
        .chain(citations[idx + 1..].iter().take_while(|c| c.group == group));
    let has_parallel =
        neighbour_parallel || in_group.filter(|c| is_preferred(c)).any(same_decision);
    if has_parallel {
        return;
    }
    ctx.push(
        Finding::new(
            ids::REPORTER_PREFER_OFFICIAL,
            cite.block,
            case.reporter.start..case.reporter.end,
            format!(
                "cite Supreme Court decisions to {preferred}; {} is used only until the \
                 official citation is available",
                rep.abbrev
            ),
        )
        .note(format!(
            "The {preferred} citation for a {year} decision has been published."
        )),
    );
}

/// Sidebar 19.4: the nominative reporters, their United States Reports volumes, and the
/// offset that turns a U.S. volume into the nominative volume (`5 U.S.` is `1 Cranch`).
const NOMINATIVES: &[(&str, u32, u32)] = &[
    ("Dall.", 1, 4),
    ("Cranch", 5, 13),
    ("Wheat.", 14, 25),
    ("Pet.", 26, 41),
    ("How.", 42, 65),
    ("Black", 66, 67),
    ("Wall.", 68, 90),
];

/// ALWD 19.4(b)(4): a citation to an early volume of the United States Reports gives the
/// matching nominative reporter's volume and abbreviation in parentheses, placed
/// immediately after "U.S.".
/// `parallel` is the citation that follows this one as a parallel citation, if any.
fn check_nominative(ctx: &RuleContext, block: usize, case: &CaseCite, parallel: Option<&Citation>) {
    if case.short_form || case.public_domain || case.database {
        return;
    }
    if data::abbreviation_key(&case.reporter.value) != "us" {
        return;
    }
    let vol = case.volume.value;
    let expected = NOMINATIVES
        .iter()
        .find(|(_, lo, hi)| vol >= *lo && vol <= *hi)
        .map(|(name, lo, _)| (*name, vol - lo + 1));
    // The nominative's span is its contents; a suggestion that brings its own
    // parentheses has to replace the written ones too, or `(1 Wheat.)` became
    // `((1 Cranch))`, and an omission left `410 U.S. () 113`.
    let text = ctx.block_text(block);
    let parens = |nom: &Spanned<String>| {
        let (s, e) = (nom.start, nom.end);
        if text[..s].ends_with('(') && text[e..].starts_with(')') {
            (s - 1)..(e + 1)
        } else {
            s..e
        }
    };
    match (expected, case.nominative.as_ref()) {
        (None, None) => {}
        (None, Some(nom)) => {
            ctx.push(
                Finding::new(
                    ids::NOMINATIVE_REPORTER_MISMATCH,
                    block,
                    {
                        let r = parens(nom);
                        // With the space before it: `410 U.S. 113`, not `410 U.S.  113`.
                        let lead = text[..r.start].len() - text[..r.start].trim_end().len();
                        (r.start - lead)..r.end
                    },
                    format!(
                        "volume {vol} of United States Reports is past the nominative \
                         reporters, which end at volume 90; omit ({})",
                        nom.value
                    ),
                )
                .suggest(""),
            );
        }
        // Where the nominative reporter's pages are numbered differently from the United
        // States Reports', 19.4(b)(4) gives the two as parallel citations instead: `5 U.S.
        // 137, 1 Cranch 140` names the nominative volume already.
        (Some((name, _)), None)
            if parallel.and_then(|c| c.as_case()).is_some_and(|c| {
                data::abbreviation_key(&c.reporter.value) == data::abbreviation_key(name)
            }) => {}
        (Some((name, n)), None) => {
            ctx.push(
                Finding::new(
                    ids::NOMINATIVE_REPORTER_MISSING,
                    block,
                    case.reporter.start..case.reporter.end,
                    format!(
                        "volume {vol} of United States Reports is a nominative-reporter \
                         volume; cite it {vol} U.S. ({n} {name})"
                    ),
                )
                .suggest(format!("U.S. ({n} {name})"))
                .note("Sidebar 19.4 lists the nominative reporters and their U.S. volumes."),
            );
        }
        (Some((name, n)), Some(nom)) => {
            let mut parts = nom.value.split_whitespace();
            let written_vol: Option<u32> = parts.next().and_then(|v| v.parse().ok());
            let written_name = parts.collect::<Vec<_>>().join(" ");
            let same_name = data::abbreviation_key(&written_name) == data::abbreviation_key(name);
            if !same_name || written_vol != Some(n) {
                ctx.push(
                    Finding::new(
                        ids::NOMINATIVE_REPORTER_MISMATCH,
                        block,
                        parens(nom),
                        format!(
                            "volume {vol} of United States Reports is volume {n} of {name}, \
                             not ({})",
                            nom.value
                        ),
                    )
                    .suggest(format!("({n} {name})")),
                );
            } else if fold_space_and_apostrophe(nom.value.trim()) != format!("{n} {name}") {
                // The right reporter and volume, written otherwise than Sidebar 19.4
                // prints it: `Wheat.` takes a period and `Cranch` none (9.1(a)), and the
                // volume is set off by a space.
                ctx.push(
                    Finding::new(
                        ids::NOMINATIVE_REPORTER_MISMATCH,
                        block,
                        parens(nom),
                        format!(
                            "Sidebar 19.4 writes the nominative reporter ({n} {name}), not ({})",
                            nom.value
                        ),
                    )
                    .suggest(format!("({n} {name})")),
                );
            }
        }
    }
}

/// Every space character as an ASCII space, every apostrophe as `'`.
fn fold_space_and_apostrophe(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            '\u{2019}' | '\u{2018}' | '`' => '\'',
            c if c.is_whitespace() => ' ',
            c => c,
        })
        .collect()
}

/// `written` is `table` with none, some or all of its spaces deleted, and nothing else
/// changed: the closed-up form 9.2(e) allows in a court document.
fn is_closed_up(written: &str, table: &str) -> bool {
    let mut w = written.chars().peekable();
    for t in table.chars() {
        if w.peek() == Some(&t) {
            w.next();
        } else if t != ' ' {
            return false;
        }
    }
    w.next().is_none()
}

fn span_text(start: i32, end: Option<i32>) -> String {
    match end {
        Some(e) => format!("{start}\u{2013}{e}"),
        None => format!("{start} to the present"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fix_ordinals_normalises() {
        assert_eq!(fix_ordinals("F.3rd"), "F.3d");
        assert_eq!(fix_ordinals("F.2nd"), "F.2d");
        assert_eq!(fix_ordinals("P.2D"), "P.2d");
        assert_eq!(fix_ordinals("Cal. 4TH"), "Cal. 4th");
        assert_eq!(fix_ordinals("F. Supp. 2d"), "F. Supp. 2d");
        assert_eq!(fix_ordinals("U.S."), "U.S.");
    }

    #[test]
    fn closed_up_only_removes_spaces() {
        assert!(is_closed_up("So.2d", "So. 2d"));
        assert!(is_closed_up("F.Supp.2d", "F. Supp. 2d"));
        assert!(is_closed_up("F. Supp.2d", "F. Supp. 2d"));
        assert!(is_closed_up("F.3d", "F.3d"));
        assert!(!is_closed_up("F. 3d", "F.3d"));
        assert!(!is_closed_up("U. S.", "U.S."));
        assert!(!is_closed_up("N. E. 2d", "N.E.2d"));
    }

    #[test]
    fn bad_ordinal_detection() {
        assert!(bad_ordinal().is_match("F.3rd"));
        assert!(bad_ordinal().is_match("F.2nd"));
        assert!(!bad_ordinal().is_match("F.3d"));
        assert!(!bad_ordinal().is_match("Cal. 4th"));
    }
}
