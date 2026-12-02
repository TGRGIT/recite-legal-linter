//! Mandatory and persuasive authority.
//!
//! One rule, and it is silent until `[authority] court` names the court the document is
//! going to. The hierarchy itself is in [`crate::authority`]; this module only decides
//! which citations to put through it and what to say about the answer.

use std::ops::Range;

use super::{ids, Finding, ParallelChains, RuleContext};
use crate::authority::{self, Authority, Classification, Forum};
use crate::data::ResolvedCourt;
use crate::parse::CiteKind;

pub fn run(ctx: &RuleContext) {
    if !ctx.enabled(ids::AUTHORITY_PERSUASIVE) {
        return;
    }
    let Some(forum) = ctx.config.forum(ctx.tables) else {
        // No forum named. "Persuasive" has no meaning without one, so the rule says
        // nothing rather than guessing at the reader's jurisdiction.
        return;
    };
    // A parallel citation is one decision cited to several reporters, so it is one
    // authority and draws one finding — anchored to the member that carries the case
    // name, with the court taken from whichever member carries the parenthetical.
    let chains = ctx.chains();
    for (n, cite) in ctx.parsed.citations.iter().enumerate() {
        let CiteKind::Case(c) = &cite.kind else {
            continue;
        };
        // A citation inside `(quoting …)` is the quoted court's authority, not the
        // author's own, and a short form repeats one already classified.
        if cite.nested || c.short_form || chains.continues_chain(n) {
            continue;
        }
        let Some(cited) = court_of_chain(ctx, chains, n) else {
            continue;
        };
        let verdict = authority::classify(&forum, &cited);
        if verdict.level != Authority::Persuasive {
            continue;
        }
        ctx.push(persuasive_finding(
            cite.block,
            cite.start..cite.end,
            &forum,
            &cited,
            &verdict,
        ));
    }
}

fn persuasive_finding(
    block: usize,
    range: Range<usize>,
    forum: &Forum,
    cited: &ResolvedCourt,
    verdict: &Classification,
) -> Finding {
    Finding::new(
        ids::AUTHORITY_PERSUASIVE,
        block,
        range,
        format!(
            "{} does not bind {}, so this authority is persuasive only",
            cited.abbrev, forum.abbrev
        ),
    )
    .note(verdict.reason.clone())
}

/// The court that decided the citation beginning at `n`, looking along its parallel
/// chain: the name sits on the first member and the court-and-date parenthetical on the
/// last, so neither alone is enough.
fn court_of_chain(ctx: &RuleContext, chains: &ParallelChains, n: usize) -> Option<ResolvedCourt> {
    ctx.parsed
        .citations
        .iter()
        .enumerate()
        .skip(n)
        .take_while(|(i, _)| chains.head[*i] == n)
        .find_map(|(_, cite)| match &cite.kind {
            CiteKind::Case(c) => ctx.tables.court_of_case(c),
            _ => None,
        })
}

#[cfg(test)]
mod tests {
    use crate::config::Config;
    use crate::diagnostic::Severity;
    use crate::{Diagnostic, Host, Linter};

    fn lint_in(forum: &str, text: &str) -> Vec<Diagnostic> {
        let mut cfg = Config::parse_str(&format!("[authority]\ncourt = \"{forum}\"\n"), None)
            .expect("a valid forum");
        cfg.options.current_year = Some(2026);
        Linter::new(cfg, Host::in_year(2026))
            .lint_str(text, None)
            .unwrap()
            .diagnostics
    }

    fn persuasive(forum: &str, text: &str) -> Vec<String> {
        lint_in(forum, text)
            .into_iter()
            .filter(|d| d.rule == "authority-persuasive")
            .map(|d| d.snippet)
            .collect()
    }

    #[test]
    fn without_a_forum_the_rule_says_nothing() {
        let mut cfg = Config::default();
        cfg.options.current_year = Some(2026);
        let out = Linter::new(cfg, Host::in_year(2026))
            .lint_str("Doe v. Roe, 400 F.3d 100 (7th Cir. 2005).", None)
            .unwrap()
            .diagnostics;
        assert!(
            out.iter().all(|d| d.rule != "authority-persuasive"),
            "{out:?}"
        );
    }

    #[test]
    fn a_sister_circuit_is_persuasive_and_the_home_circuit_is_not() {
        let text =
            "Doe v. Roe, 400 F.3d 100 (7th Cir. 2005); Smith v. Jones, 300 F.3d 1 (9th Cir. 2002).";
        let out = persuasive("9th Cir.", text);
        assert_eq!(out.len(), 1, "{out:?}");
        assert!(out[0].contains("7th Cir."), "{out:?}");
    }

    #[test]
    fn the_supreme_court_is_never_persuasive_in_a_federal_court() {
        // No court parenthetical: the reporter alone says it is the Supreme Court.
        assert!(persuasive("9th Cir.", "Roe v. Wade, 410 U.S. 113 (1973).").is_empty());
        assert!(persuasive("N.D. Cal.", "Roe v. Wade, 410 U.S. 113, 164 (1973).").is_empty());
    }

    #[test]
    fn a_state_court_is_not_bound_by_its_own_circuit() {
        let out = persuasive("Cal.", "Doe v. Roe, 400 F.3d 100 (9th Cir. 2005).");
        assert_eq!(out.len(), 1, "{out:?}");
        let d = lint_in("Cal.", "Doe v. Roe, 400 F.3d 100 (9th Cir. 2005).");
        let f = d.iter().find(|d| d.rule == "authority-persuasive").unwrap();
        assert!(
            f.notes[0].contains("no other federal court"),
            "{:?}",
            f.notes
        );
        assert_eq!(f.schema_rule, "judicial hierarchy");
        assert_eq!(f.severity, Severity::Warning);
    }

    #[test]
    fn a_nested_citation_is_not_the_authors_authority() {
        let text = "Smith v. Jones, 300 F.3d 1, 4 (9th Cir. 2002) (quoting Doe v. Roe, 400 F.3d 100, 105 (7th Cir. 2005)).";
        assert!(
            persuasive("9th Cir.", text).is_empty(),
            "{:?}",
            persuasive("9th Cir.", text)
        );
    }

    #[test]
    fn a_short_form_does_not_repeat_the_finding() {
        let text = "Doe v. Roe, 400 F.3d 100 (7th Cir. 2005). Doe, 400 F.3d at 105.";
        assert_eq!(persuasive("9th Cir.", text).len(), 1);
    }

    #[test]
    fn the_severity_is_configurable_like_any_other_rule() {
        let mut cfg = Config::parse_str(
            "[authority]\ncourt = \"9th Cir.\"\n\n[severity]\n\"authority-persuasive\" = \"off\"\n",
            None,
        )
        .unwrap();
        cfg.options.current_year = Some(2026);
        let out = Linter::new(cfg, Host::in_year(2026))
            .lint_str("Doe v. Roe, 400 F.3d 100 (7th Cir. 2005).", None)
            .unwrap()
            .diagnostics;
        assert!(out.iter().all(|d| d.rule != "authority-persuasive"));
    }

    #[test]
    fn a_forum_that_is_not_a_court_is_a_configuration_error() {
        let err = Config::parse_str("[authority]\ncourt = \"Hogwarts\"\n", None).unwrap_err();
        assert!(err.to_string().contains("[authority] court"), "{err}");
        assert!(err.to_string().contains("Hogwarts"), "{err}");
    }
}
