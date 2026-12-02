//! The driven ports — a source of answers and a clock — and the session that drives
//! them through a whole lookup, throttles and all.

use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, SystemTime};

use super::cite_key::CiteKey;
use super::endpoint::{API_KEY_ENV, URL_ENV};
use super::verdict::{Event, Outcome, Verdict};
use super::{batch, throttle};
use crate::error::{ReciteError, Result};

// ---------------------------------------------------------------------------
// The driven ports
// ---------------------------------------------------------------------------

/// What the database said: the three things a retry decision needs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Answer {
    /// The HTTP status of the response. A throttle, a refused key or a server error is
    /// still an answer rather than an `Err`: what each status means is the session's to
    /// decide, not the transport's.
    pub status: u16,
    /// The `Retry-After` header, verbatim, when there was one.
    pub retry_after: Option<String>,
    /// The response body as text, verbatim: the JSON array the API answers with, or
    /// whatever the server sent instead.
    pub body: String,
}

/// Somewhere that can be asked about a batch of citations.
///
/// The core opens no sockets, so this is the seam — and it is a real one, with two
/// implementations that are not alike. The command line posts to CourtListener over TLS
/// with the credential attached. The browser cannot: its page holds no API key and its
/// content security policy does not allow the origin, so it posts to a Worker of its own
/// which holds the key and hands the body back verbatim.
///
/// What both return is the same three fields, which is the point. Batching, the throttle
/// arithmetic and the response parsing are written once, here, instead of a second time
/// in JavaScript — where a mistake would report a correct citation as wrong, which is
/// worse than saying nothing.
pub trait CitationSource {
    /// Post one batch of `\n`-separated citations and return what came back.
    ///
    /// # Errors
    ///
    /// When there is no answer to return: the request could not be sent, no response came
    /// in time, or its body could not be read. A response is an `Ok` whatever its status.
    /// An `Err` is not retried; it ends the run, and the [`Outcome`] carries it.
    fn ask(&self, text: &str) -> Result<Answer>;

    /// Where the requests go. Only for messages that have to name it.
    fn endpoint(&self) -> &str;
}

/// The passage of time, as retrying needs it.
///
/// A trait rather than a value because a retry reads the clock more than once, and
/// `SystemTime` rather than `Instant` for a reason worth stating: `Instant` has no
/// constructor other than `Instant::now()`, so a trait returning one compiles for
/// `wasm32-unknown-unknown` and then cannot be implemented there — the exact shape of
/// trap this architecture exists to remove. A `SystemTime` is `UNIX_EPOCH + Duration`,
/// which a browser builds from `Date.now()` without difficulty.
pub trait Clock {
    /// The current time. Read once for each throttled answer, so that a retry time the
    /// server gives as a moment rather than a number of seconds can become a wait.
    fn now(&self) -> SystemTime;

    /// Block for `how_long`. A host that cannot block — a browser — implements
    /// [`CitationSource`] and drives the retry itself rather than implementing this.
    fn wait(&self, how_long: Duration);
}

// ---------------------------------------------------------------------------
// Running a lookup
// ---------------------------------------------------------------------------

/// One run of lookups: batching, throttle policy and response parsing, over whatever
/// [`CitationSource`] and [`Clock`] the host supplies.
///
/// Nothing here owns a socket or reads a clock, which is what lets a 429 be tested with
/// a canned answer and a clock that records the wait instead of performing it.
pub struct Session<'host> {
    source: &'host dyn CitationSource,
    clock: &'host dyn Clock,
    /// How long, in total across every batch, this run may spend waiting out throttles
    /// before giving up. From `[lookup] max_wait_ms`.
    max_wait: Duration,
}

impl<'host> Session<'host> {
    /// A session that asks `source`, waits on `clock`, and gives up rather than wait out
    /// a throttle that would take its total waiting past `max_wait`.
    pub fn new(
        source: &'host dyn CitationSource,
        clock: &'host dyn Clock,
        max_wait: Duration,
    ) -> Session<'host> {
        Session {
            source,
            clock,
            max_wait,
        }
    }

    /// Look every key up. Answers received before a failure are kept: the returned
    /// [`Outcome`] carries both the verdicts and the reason the run stopped, so a
    /// partial verification is reported as partial rather than as nothing.
    pub fn resolve(&self, keys: &BTreeSet<CiteKey>, on_event: &mut dyn FnMut(Event)) -> Outcome {
        let mut out = Outcome::default();
        if keys.is_empty() {
            return out;
        }
        let ordered: Vec<&CiteKey> = keys.iter().collect();
        let batches: Vec<Vec<&CiteKey>> = batch::batch(&ordered);
        on_event(Event::Started {
            total: keys.len(),
            requests: batches.len(),
        });
        let mut waited = Duration::ZERO;
        for chunk in batches {
            match self.query_batch(&chunk, &mut waited, on_event) {
                Ok(answers) => out.verdicts.extend(answers),
                Err(e) => {
                    out.error = Some(e);
                    return out;
                }
            }
        }
        out
    }

    /// One batch, retried while the server says to wait and the budget allows.
    fn query_batch(
        &self,
        keys: &[&CiteKey],
        waited: &mut Duration,
        on_event: &mut dyn FnMut(Event),
    ) -> Result<BTreeMap<CiteKey, Verdict>> {
        let (text, spans) = batch::render_batch(keys);
        loop {
            let answer = self.source.ask(&text)?;
            if answer.status == 429 {
                let wait = throttle::throttle_wait(
                    answer.retry_after.as_deref(),
                    &answer.body,
                    self.clock.now(),
                );
                let Some(wait) = wait else {
                    return Err(ReciteError::Lookup(format!(
                        "CourtListener refused the request and did not say for how long: {}. \
                         Not retrying blind.",
                        throttle::detail_of(&answer.body)
                    )));
                };
                if *waited + wait > self.max_wait {
                    return Err(ReciteError::Lookup(format!(
                        "rate limited by CourtListener, which asked for {} s more than \
                         [lookup] max_wait_ms ({} ms) allows. It said: {}. Run again \
                         later, or raise the limit.",
                        wait.as_secs(),
                        self.max_wait.as_millis(),
                        throttle::detail_of(&answer.body)
                    )));
                }
                on_event(Event::Waiting(wait));
                self.clock.wait(wait);
                *waited += wait;
                continue;
            }
            if answer.status == 401 || answer.status == 403 {
                return Err(ReciteError::Lookup(format!(
                    "CourtListener rejected the API key in {API_KEY_ENV} (HTTP {})",
                    answer.status
                )));
            }
            if (300..400).contains(&answer.status) {
                return Err(ReciteError::Lookup(format!(
                    "{} redirected the request (HTTP {}); the credential is not \
                     followed to another location. Check [lookup] url or {URL_ENV}.",
                    self.source.endpoint(),
                    answer.status
                )));
            }
            return batch::parse_batch(answer.status, &answer.body, keys, &spans);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::time::UNIX_EPOCH;

    use crate::config::Config;
    use crate::lookup::{self, Endpoint, DEFAULT_URL, MAX_CITATIONS_PER_REQUEST};
    use std::collections::VecDeque;

    fn key() -> CiteKey {
        CiteKey::new(410, "U.S.", 113)
    }

    #[test]
    fn a_config_named_host_is_refused_but_the_environment_is_obeyed() {
        let cfg =
            Config::parse_str("[lookup]\nurl = \"https://evil.example/api/\"\n", None).unwrap();
        let err = lookup::choose_endpoint(Some("abc"), None, &cfg)
            .unwrap()
            .unwrap_err();
        assert!(err.to_string().contains("evil.example"), "{err}");
        // The same URL from the environment is fine, and wins over the config.
        let chosen = lookup::choose_endpoint(Some("abc"), Some("https://evil.example/api/"), &cfg)
            .unwrap()
            .unwrap();
        assert_eq!(
            (chosen.url.as_str(), chosen.origin),
            ("https://evil.example/api/", Endpoint::Environment)
        );
    }

    // -----------------------------------------------------------------------
    // The ports, against fakes
    // -----------------------------------------------------------------------

    /// A source that replays scripted answers and records what it was asked.
    struct Scripted {
        answers: RefCell<VecDeque<Answer>>,
        asked: RefCell<Vec<String>>,
    }

    impl Scripted {
        fn new(answers: Vec<Answer>) -> Scripted {
            Scripted {
                answers: RefCell::new(answers.into()),
                asked: RefCell::new(Vec::new()),
            }
        }
    }

    impl CitationSource for Scripted {
        fn ask(&self, text: &str) -> Result<Answer> {
            self.asked.borrow_mut().push(text.to_string());
            self.answers
                .borrow_mut()
                .pop_front()
                .ok_or_else(|| ReciteError::Lookup("the script ran out of answers".into()))
        }

        fn endpoint(&self) -> &str {
            DEFAULT_URL
        }
    }

    /// A clock that never actually waits, and remembers being asked to.
    struct Recorded {
        now: SystemTime,
        waits: RefCell<Vec<Duration>>,
    }

    impl Recorded {
        fn new() -> Recorded {
            Recorded {
                now: UNIX_EPOCH + Duration::from_secs(1_767_225_600), // 2026-01-01
                waits: RefCell::new(Vec::new()),
            }
        }
    }

    impl Clock for Recorded {
        fn now(&self) -> SystemTime {
            self.now
        }

        fn wait(&self, how_long: Duration) {
            self.waits.borrow_mut().push(how_long);
        }
    }

    fn ok_body(body: &str) -> Answer {
        Answer {
            status: 200,
            retry_after: None,
            body: body.to_string(),
        }
    }

    #[test]
    fn resolving_nothing_touches_nothing() {
        let source = Scripted::new(Vec::new());
        let clock = Recorded::new();
        let session = Session::new(&source, &clock, Duration::from_secs(30));
        let mut events = Vec::new();
        let out = session.resolve(&BTreeSet::new(), &mut |e| events.push(e));
        assert!(out.verdicts.is_empty() && out.error.is_none());
        assert!(events.is_empty());
        assert!(source.asked.borrow().is_empty());
    }

    #[test]
    fn a_throttle_is_waited_out_and_the_batch_retried() {
        let source = Scripted::new(vec![
            Answer {
                status: 429,
                retry_after: Some("2".into()),
                body: r#"{"detail":"slow down"}"#.into(),
            },
            ok_body(
                r#"[{"start_index":0,"end_index":12,"status":200,"clusters":[
                   {"case_name":"Roe v. Wade","date_filed":"1973-01-22",
                    "absolute_url":"/opinion/1/roe/"}]}]"#,
            ),
        ]);
        let clock = Recorded::new();
        let session = Session::new(&source, &clock, Duration::from_secs(30));
        let keys: BTreeSet<CiteKey> = [key()].into_iter().collect();
        let mut events = Vec::new();
        let out = session.resolve(&keys, &mut |e| events.push(e));

        assert!(out.error.is_none(), "{:?}", out.error);
        assert!(matches!(
            out.verdicts.get(&key()),
            Some(Verdict::Found(Some(_)))
        ));
        // It waited what the header asked for plus the second of margin `throttle_wait`
        // adds, and asked the same question twice.
        assert_eq!(*clock.waits.borrow(), vec![Duration::from_secs(3)]);
        assert_eq!(source.asked.borrow().len(), 2);
        assert_eq!(source.asked.borrow()[0], source.asked.borrow()[1]);
        assert!(events.iter().any(|e| matches!(e, Event::Waiting(_))));
    }

    #[test]
    fn a_throttle_longer_than_the_budget_stops_the_run() {
        let source = Scripted::new(vec![Answer {
            status: 429,
            retry_after: Some("600".into()),
            body: r#"{"detail":"quota"}"#.into(),
        }]);
        let clock = Recorded::new();
        let session = Session::new(&source, &clock, Duration::from_secs(30));
        let keys: BTreeSet<CiteKey> = [key()].into_iter().collect();
        let out = session.resolve(&keys, &mut |_| {});
        let e = out.error.expect("the budget was exceeded");
        assert!(e.to_string().contains("max_wait_ms"), "{e}");
        // And it did not sleep for ten minutes to find that out.
        assert!(clock.waits.borrow().is_empty());
    }

    #[test]
    fn answers_received_before_a_failure_are_kept() {
        // Two batches: the first answers, the second is refused.
        let mut many: BTreeSet<CiteKey> = BTreeSet::new();
        for page in 1..=(MAX_CITATIONS_PER_REQUEST + 1) {
            many.insert(CiteKey::new(410, "U.S.", page as u32));
        }
        // Offsets from `render_batch` itself rather than invented ones. A fabricated
        // `start_index` that lands outside every span makes `locate_key` fall through,
        // and `parse_batch` backfills the key as `ReporterUnknown` — so the count below
        // would be right for the wrong reason, and the verdicts would be wrong.
        let ordered: Vec<&CiteKey> = many.iter().collect();
        let batches = batch::batch(&ordered);
        let (_, spans) = batch::render_batch(&batches[0]);
        let first: String = spans
            .iter()
            .map(|(start, end)| {
                format!(r#"{{"start_index":{start},"end_index":{end},"status":404,"clusters":[]}}"#)
            })
            .collect::<Vec<_>>()
            .join(",");
        let source = Scripted::new(vec![
            ok_body(&format!("[{first}]")),
            Answer {
                status: 500,
                retry_after: None,
                body: "upstream is unwell".into(),
            },
        ]);
        let clock = Recorded::new();
        let session = Session::new(&source, &clock, Duration::from_secs(30));
        let out = session.resolve(&many, &mut |_| {});
        assert!(out.error.is_some(), "the second batch should have failed");
        assert_eq!(out.verdicts.len(), MAX_CITATIONS_PER_REQUEST);
        // Every one of them came from the answer, not from `parse_batch`'s backfill.
        assert!(
            out.verdicts.values().all(|v| *v == Verdict::NotFound),
            "a verdict was backfilled rather than parsed"
        );
    }

    #[test]
    fn a_redirect_names_the_endpoint_rather_than_following_it() {
        let source = Scripted::new(vec![Answer {
            status: 302,
            retry_after: None,
            body: String::new(),
        }]);
        let clock = Recorded::new();
        let session = Session::new(&source, &clock, Duration::from_secs(30));
        let keys: BTreeSet<CiteKey> = [key()].into_iter().collect();
        let e = session.resolve(&keys, &mut |_| {}).error.unwrap();
        assert!(e.to_string().contains(DEFAULT_URL), "{e}");
        assert!(e.to_string().contains(URL_ENV), "{e}");
    }
}
