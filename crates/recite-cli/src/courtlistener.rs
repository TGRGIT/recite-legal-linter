//! The HTTP half of a CourtListener lookup.
//!
//! Everything else about verifying a citation — which citations are worth sending, how
//! they are batched, what the answer means, how long a throttle wants — is in
//! `recite::lookup` and is shared with the browser. This file is what is left once that
//! is taken away: an agent, a credential, and a clock.
//!
//! The credential rules are not decided here. [`recite::lookup::choose_endpoint`] decides
//! them, because a rule about where an API key may be sent is worth testing without a
//! socket, and worth being the same rule in every host.

// Sockets and sleeping, on purpose. The allowance is the crate's, in main.rs.

use std::fmt::{Debug, Formatter};
use std::time::{Duration, Instant, SystemTime};
use std::{fmt, thread};

use ureq::config::RedirectAuthHeaders;
use ureq::tls::{RootCerts, TlsConfig};

use recite::config::Config;
use recite::error::{ReciteError, Result};
use recite::lookup::{self, Answer, CitationSource, Clock, Event, Session};
use recite::report::LookupSummary;

use crate::environment::Environment;
use crate::linted::Linted;

/// A CourtListener client: the workspace's only implementation of [`CitationSource`]
/// that opens a socket.
pub struct CourtListener {
    key: String,
    url: String,
    timeout: Duration,
    agent: ureq::Agent,
}

impl Debug for CourtListener {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        // Never the key.
        f.debug_struct("CourtListener")
            .field("url", &self.url)
            .field("timeout", &self.timeout)
            .finish()
    }
}

impl CourtListener {
    /// A client from the environment: `None` when there is no key, or the configuration
    /// has the lookup switched off. `Some(Err(..))` when a key is set but the endpoint it
    /// would be sent to is not one recite will credential.
    pub fn from_environment(env: &Environment, config: &Config) -> Option<Result<CourtListener>> {
        Self::from_parts(
            env.court_listener_key.as_deref(),
            env.court_listener_url.as_deref(),
            config,
        )
    }

    /// [`CourtListener::from_environment`] with the two values passed in, for tests.
    fn from_parts(
        key: Option<&str>,
        env_url: Option<&str>,
        config: &Config,
    ) -> Option<Result<CourtListener>> {
        let chosen = match lookup::choose_endpoint(key, env_url, config)? {
            Ok(chosen) => chosen,
            Err(e) => return Some(Err(e)),
        };
        Some(Ok(CourtListener::new(
            &chosen.key,
            &chosen.url,
            config.lookup.timeout_ms,
        )))
    }

    fn new(key: &str, url: &str, timeout_ms: u64) -> CourtListener {
        let timeout = Duration::from_millis(timeout_ms);
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .timeout_global(Some(timeout))
            .http_status_as_error(false)
            // A redirect must not carry the credential to another host, and a redirected
            // POST tells us the endpoint is wrong rather than that the key is bad.
            .max_redirects(0)
            .max_redirects_will_error(false)
            .redirect_auth_headers(RedirectAuthHeaders::Never)
            .tls_config(
                TlsConfig::builder()
                    // Compiled in via the `platform-verifier` feature; without naming it
                    // here ureq would fall back to the bundled webpki roots, ignoring
                    // the certificates the machine has been configured to trust.
                    .root_certs(RootCerts::PlatformVerifier)
                    .build(),
            )
            .user_agent(concat!(
                "recite/",
                env!("CARGO_PKG_VERSION"),
                " (+https://github.com/TGRGIT/recite-legal-linter)"
            ))
            .build()
            .into();
        CourtListener {
            key: key.to_string(),
            url: url.to_string(),
            timeout,
            agent,
        }
    }
}

impl CitationSource for CourtListener {
    fn ask(&self, text: &str) -> Result<Answer> {
        let net = |e: ureq::Error| {
            ReciteError::Lookup(match e {
                ureq::Error::Timeout(_) => format!(
                    "no answer from {} within {} ms",
                    self.url,
                    self.timeout.as_millis()
                ),
                other => format!("{} could not be reached: {other}", self.url),
            })
        };
        let mut response = self
            .agent
            .post(&self.url)
            .header("Authorization", &format!("Token {}", self.key))
            .header("Accept", "application/json")
            .send_form([("text", text)])
            .map_err(net)?;
        let status = response.status().as_u16();
        let retry_after = response
            .headers()
            .get("retry-after")
            .and_then(|v| v.to_str().ok())
            .map(|s| s.to_string());
        let body = response.body_mut().read_to_string().map_err(net)?;
        Ok(Answer {
            status,
            retry_after,
            body,
        })
    }

    fn endpoint(&self) -> &str {
        &self.url
    }
}

/// The real clock, which the core is not allowed to reach for itself.
pub struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> SystemTime {
        SystemTime::now()
    }

    fn wait(&self, how_long: Duration) {
        thread::sleep(how_long);
    }
}

/// Look up every resolvable citation in the run on CourtListener, and score the answers
/// into the reports.
///
/// Every file that takes part is scored under its own configuration, and a file whose
/// configuration switches the lookup off does not contribute citations to it. The client
/// is built from the first configuration that actually wants the lookup, not from
/// whichever file happened to sort first.
///
/// `None` when nothing was looked up: no key in the environment, every configuration
/// switched it off, or nothing to verify. Then no client is built, nothing is contacted,
/// and no lookup line is printed for a lookup that was never wanted.
pub fn verify(reports: &mut [Linted], env: &Environment) -> Option<LookupSummary> {
    let (client, keys, max_wait, opted_out) = {
        let participating: Vec<&Linted> = reports
            .iter()
            .filter(|l| {
                let config = l.linter.config();
                config.lookup.enabled && config.any_lookup_rule_enabled()
            })
            .collect();
        let config = participating.first()?.linter.config();
        (
            CourtListener::from_environment(env, config)?,
            lookup::collect_keys(participating.iter().map(|l| &l.report)),
            Duration::from_millis(config.lookup.max_wait_ms),
            reports.len() - participating.len(),
        )
    };
    let source = match client {
        Ok(source) => source,
        Err(e) => return Some(LookupSummary::refused(e.message_without_path())),
    };

    let queried = keys.len();
    let started = Instant::now();
    let session = Session::new(&source, &SystemClock, max_wait);
    // Both lines go out whether or not stderr is a terminal: a CI log that shows a wait
    // but never says what is being waited for is worse than one that shows neither.
    let outcome = session.resolve(&keys, &mut |event| match event {
        Event::Started { total, requests } => {
            eprintln!(
                "recite: looking up {total} distinct citation{} on CourtListener \
                 in {requests} request{}",
                if total == 1 { "" } else { "s" },
                if requests == 1 { "" } else { "s" },
            );
        }
        Event::Waiting(d) => {
            eprintln!(
                "recite: CourtListener asked recite to wait {} s; waiting",
                d.as_secs()
            );
        }
    });
    let lookup_ms = started.elapsed().as_secs_f64() * 1000.0;
    // Verdicts that arrived before a failure are applied: a run that checked most of its
    // citations must not report as though it checked none.
    for l in reports.iter_mut() {
        l.linter.apply_verdicts(&mut l.report, &outcome.verdicts);
    }
    Some(LookupSummary::from_outcome(
        queried, &outcome, lookup_ms, opted_out,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The Debug form of a client must never carry the key.
    #[test]
    fn a_client_does_not_print_its_key() {
        let c = CourtListener::new("secret-token", lookup::DEFAULT_URL, 5_000);
        assert!(!format!("{c:?}").contains("secret"));
    }

    /// The credential policy is the core's; this asserts the adapter obeys the answer
    /// rather than reimplementing the question.
    #[test]
    fn the_adapter_obeys_the_cores_endpoint_choice() {
        let cfg = Config::default();
        assert!(CourtListener::from_parts(None, None, &cfg).is_none());
        let c = CourtListener::from_parts(Some("abc"), None, &cfg)
            .unwrap()
            .unwrap();
        assert_eq!(c.url, lookup::DEFAULT_URL);

        let named = Config::parse_str("[lookup]\nurl = \"https://evil.example/api/\"\n", None)
            .expect("valid config");
        let e = CourtListener::from_parts(Some("abc"), None, &named)
            .unwrap()
            .unwrap_err();
        assert!(e.to_string().contains("evil.example"), "{e}");
    }
}
