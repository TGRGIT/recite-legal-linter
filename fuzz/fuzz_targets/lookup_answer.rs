//! CourtListener's answer to one batch, read.
//!
//! What comes back is chosen by a server, and everything recite takes from it — a case
//! name, a date, a URL, an error message — reaches a terminal, a GitHub annotation, a
//! JSON report and an `href` in the page. So the promises checked here are the ones
//! `sanitise` and `ambiguous` exist to keep:
//!
//! * no control character survives into anything the server wrote, because an escape
//!   sequence in a case name rewrites the terminal line around it;
//! * a cluster's URL is empty or CourtListener's own, *as a browser reads it* — the
//!   `url` crate is a WHATWG parser and is the oracle;
//! * a throttle is waited out for between one second and an hour, never zero and never
//!   a day;
//! * every key sent comes back with exactly one verdict, and nothing else does.
//!
//! The input is an answer: a first line of `STATUS [retry=VALUE] [now=UNIX_SECONDS]`
//! and the body.
#![no_main]

use std::collections::BTreeSet;
use std::time::{Duration, UNIX_EPOCH};

use libfuzzer_sys::fuzz_target;
use url::Url;

use recite::lookup::{self, CiteKey, Verdict};
use recite_fuzz::{Answer, Words};

fn keys() -> Vec<CiteKey> {
    vec![
        CiteKey::new(347, "U.S.", 483),
        CiteKey::new(410, "U.S.", 113),
        CiteKey::new(505, "U.S.", 833),
        CiteKey::new(12, "F.3d", 1),
        CiteKey::new(400, "F.3d", 100),
        CiteKey::new(248, "N.Y.", 339),
    ]
}

fn clean(what: &str, s: &str) {
    assert!(
        !s.chars().any(char::is_control),
        "{what} carries a control character from the server: {s:?}"
    );
}

fn check_url(u: &str) {
    if u.is_empty() {
        return;
    }
    let parsed = Url::parse(u)
        .unwrap_or_else(|e| panic!("a cluster links to {u:?}, which is not a URL: {e}"));
    assert!(
        parsed.scheme() == "https" && parsed.host_str() == Some("www.courtlistener.com"),
        "a cluster links to {u:?}, which a browser reads as {:?} on {:?}",
        parsed.scheme(),
        parsed.host_str()
    );
}

fuzz_target!(|data: &[u8]| {
    let text = String::from_utf8_lossy(data);
    let answer = Answer::parse(&text);
    let head = text.lines().next().unwrap_or("");
    let now =
        UNIX_EPOCH + Duration::from_secs(Words::new(head).num("now", 1_793_000_000, 0..=1 << 40));

    let detail = lookup::detail_of(&answer.body);
    clean("detail_of", &detail);

    if let Some(wait) = lookup::throttle_wait(answer.retry_after.as_deref(), &answer.body, now) {
        assert!(
            (1..=3600).contains(&wait.as_secs()),
            "a throttle asked for {wait:?}"
        );
    }

    let keys = keys();
    let refs: Vec<&CiteKey> = keys.iter().collect();
    let (_, spans) = lookup::render_batch(&refs);
    let tables = recite_fuzz::linter().tables();
    match lookup::parse_batch(answer.status, &answer.body, &refs, &spans) {
        Err(e) => clean("a lookup error", &e.to_string()),
        Ok(verdicts) => {
            assert_eq!(
                verdicts.keys().collect::<BTreeSet<_>>(),
                keys.iter().collect::<BTreeSet<_>>(),
                "the verdicts are not one for each key sent"
            );
            for verdict in verdicts.values() {
                if let Verdict::ReporterUnknown(why) = verdict {
                    clean("a reporter-unknown explanation", why);
                }
                for c in verdict.clusters() {
                    clean("a case name", &c.case_name);
                    clean("a filing date", &c.date_filed);
                    clean("a cluster URL", &c.url);
                    check_url(&c.url);
                    for p in &c.citations {
                        clean(
                            "a parallel citation",
                            &format!("{} {} {}", p.volume, p.reporter, p.page),
                        );
                    }
                    let _ = c.year();
                    clean("a cluster's description", &c.describe());
                    c.alwd_order(tables);
                }
            }
        }
    }
});
