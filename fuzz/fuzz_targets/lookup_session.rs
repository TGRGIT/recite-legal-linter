//! A whole lookup against a fake CourtListener and clock, folded back into the report.
//!
//! The first part of the input is a document; its full case citations are the keys. Each
//! later part is the next answer the fake server gives, as `STATUS [retry=VALUE]` and a
//! body, and when they run out the server stops answering. The clock is a recording: it
//! moves only when the session waits, which is how `Session`'s own tests work, so a run
//! that would sleep for an hour takes a microsecond.
//!
//! Checked: the session never waits less than a second or more than an hour at a time,
//! never more than its budget in all, and attributes verdicts only to keys it sent; and
//! once `apply_verdicts` has merged them, the report still keeps every invariant a lint
//! report keeps, and no finding it added carries a control character the server wrote.
//! The document's own control characters are stripped first, so that one found is the
//! server's.
#![no_main]

use std::cell::RefCell;
use std::collections::VecDeque;
use std::iter;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use libfuzzer_sys::fuzz_target;

use recite::lookup::{self, Answer, CitationSource, Clock, Session};
use recite::source::SourceFormat;
use recite::{ReciteError, Result};

const BUDGET: Duration = Duration::from_secs(180);

struct Server(RefCell<VecDeque<Answer>>);

impl CitationSource for Server {
    fn ask(&self, _text: &str) -> Result<Answer> {
        self.0
            .borrow_mut()
            .pop_front()
            .ok_or_else(|| ReciteError::Lookup("the server stopped answering".into()))
    }

    fn endpoint(&self) -> &str {
        "https://www.courtlistener.com/api/rest/v4/citation-lookup/"
    }
}

struct Recorded(RefCell<(SystemTime, Vec<Duration>)>);

impl Clock for Recorded {
    fn now(&self) -> SystemTime {
        self.0.borrow().0
    }

    fn wait(&self, how_long: Duration) {
        let mut s = self.0.borrow_mut();
        s.0 += how_long;
        s.1.push(how_long);
    }
}

fuzz_target!(|data: &[u8]| {
    let parts = recite_fuzz::chunks(data);
    let Some((document, answers)) = parts.split_first() else {
        return;
    };
    let document: String = document
        .chars()
        .filter(|c| !c.is_control() || *c == '\n')
        .collect();

    let linter = recite_fuzz::linter();
    let doc = linter
        .read(document.as_bytes(), None, SourceFormat::PlainText)
        .expect("plain text always reads");
    let mut report = linter.lint_document(&doc);
    let keys = lookup::collect_keys([&report]);

    let server = Server(RefCell::new(
        answers
            .iter()
            .map(|a| {
                let a = recite_fuzz::Answer::parse(a);
                Answer {
                    status: a.status,
                    retry_after: a.retry_after,
                    body: a.body,
                }
            })
            .collect(),
    ));
    let clock = Recorded(RefCell::new((
        UNIX_EPOCH + Duration::from_secs(1_793_000_000),
        Vec::new(),
    )));
    let mut events = 0usize;
    let outcome = Session::new(&server, &clock, BUDGET).resolve(&keys, &mut |_| events += 1);

    let waits = clock.0.borrow().1.clone();
    for w in &waits {
        assert!(
            (1..=3600).contains(&w.as_secs()),
            "the session waited {w:?}"
        );
    }
    let total: Duration = waits.iter().sum();
    assert!(
        total <= BUDGET,
        "the session waited {total:?} on a {BUDGET:?} budget"
    );
    for k in outcome.verdicts.keys() {
        assert!(
            keys.contains(k),
            "a verdict for {k}, which was never asked about"
        );
    }
    if let Some(e) = &outcome.error {
        let e = e.to_string();
        assert!(
            !e.chars().any(char::is_control),
            "the error carries a control character: {e:?}"
        );
    }

    let before = report.diagnostics.len();
    linter.apply_verdicts(&mut report, &outcome.verdicts);
    recite_fuzz::check_report(&doc, &report);
    assert!(
        report.diagnostics.len() >= before,
        "applying verdicts removed a finding"
    );
    let lookup_findings = report
        .diagnostics
        .iter()
        .filter(|d| d.rule.starts_with("lookup-"));
    for d in lookup_findings {
        let lines_of = iter::once(&d.message).chain(&d.notes);
        for line in lines_of {
            assert!(
                !line.chars().any(char::is_control),
                "{} carries a control character: {line:?}",
                d.rule
            );
        }
    }
    recite_fuzz::fix(&doc, &report);
});
