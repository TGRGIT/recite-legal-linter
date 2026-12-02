//! Documents that live in Google Drive, OneDrive or SharePoint.
//!
//! A link on the command line is fetched and linted like a file. What to ask for, in
//! what order, what each answer means, how far a folder walk goes, how long a throttle
//! is sat out and where a token may be sent are all `recite_connect`, shared with the
//! browser; this file is what is left once that is taken away — an HTTP agent, two
//! bearer tokens from the environment, a sleep, and a clock for the provenance.
//!
//! The tokens come from the environment only, never from a `recite.toml`, for the
//! reason the CourtListener key never does: a config file can arrive inside a repository
//! you are merely linting. [`crate::environment`] reads them. `gcloud auth print-access-token` and `az account
//! get-access-token` are the expected sources; recite does not reimplement a sign-in.

// Sockets, the clock and a sleep, on purpose. The allowance is the
// crate's, in main.rs.

use std::collections::HashMap;
use std::fmt::{Debug, Formatter};
use std::path::PathBuf;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use std::{fmt, thread};

use ureq::config::RedirectAuthHeaders;
use ureq::http::HeaderValue;
use ureq::tls::{RootCerts, TlsConfig};

use recite::config::Config;
use recite::error::ReciteError;
use recite::report::Failure;
use recite::source::SourceFormat;
use recite::Provenance;
use recite_connect::{
    Answer, Backend, Entry, Hosts, Limits, Locator, Machine, Open, Opened, Refusal, Request, Step,
    Walk,
};

use crate::environment::{Environment, GOOGLE_TOKEN_ENV, MS_TOKEN_ENV};

/// A remote document, fetched: what the linter needs, and what the report records.
pub struct Fetched {
    pub path: PathBuf,
    pub bytes: Vec<u8>,
    pub format: SourceFormat,
    pub provenance: Provenance,
}

/// Which inputs are links. A link-shaped argument that names no document recite can
/// reach is a failure by that name, never a file that does not exist.
pub fn split_inputs(paths: &[PathBuf]) -> (Vec<PathBuf>, Vec<(String, Locator)>, Vec<Failure>) {
    let mut files = Vec::new();
    let mut links = Vec::new();
    let mut failures = Vec::new();
    for p in paths {
        let s = p.to_string_lossy();
        if !(s.starts_with("https://") || s.starts_with("http://")) {
            files.push(p.clone());
            continue;
        }
        match Locator::parse(&s) {
            Some(loc) => links.push((s.to_string(), loc)),
            None => failures.push(Failure {
                path: s.to_string(),
                error: "not a Google Drive, Google Docs, OneDrive or SharePoint link".into(),
            }),
        }
    }
    (files, links, failures)
}

/// The links whose source the configuration has switched on, and a failure for each of
/// the rest that says which setting would switch it on. Nothing is contacted for a link
/// whose source is off, and no client is built unless some link needs one.
pub fn gate(
    links: Vec<(String, Locator)>,
    config: &Config,
) -> (Vec<(String, Locator)>, Vec<Failure>) {
    let mut on = Vec::new();
    let mut off = Vec::new();
    for (text, locator) in links {
        let backend = locator.backend();
        if recite_connect::switched_on(&config.connect, backend) {
            on.push((text, locator));
        } else {
            off.push(refused(&text, Refusal::SwitchedOff { backend }));
        }
    }
    (on, off)
}

/// An HTTP client for the two backends: the workspace's only code that sends a bearer
/// to either.
pub struct Client {
    /// Bearer requests: no redirect is ever followed with the token attached.
    auth: ureq::Agent,
    /// A pre-authenticated download URL, which carries no token and may redirect.
    plain: ureq::Agent,
    tokens: HashMap<Backend, String>,
    hosts: Hosts,
    limits: Limits,
    timeout: Duration,
}

impl Debug for Client {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        // Never the tokens.
        f.debug_struct("Client")
            .field("hosts", &self.hosts)
            .field("backends", &self.tokens.keys().collect::<Vec<_>>())
            .finish_non_exhaustive()
    }
}

impl Client {
    pub fn from_environment(config: &Config, env: &Environment) -> Result<Client, ReciteError> {
        Client::from_parts(
            config,
            env.google_token.clone(),
            env.ms_token.clone(),
            env.google_api.clone(),
            env.ms_graph.clone(),
        )
    }

    fn from_parts(
        config: &Config,
        google_token: Option<String>,
        ms_token: Option<String>,
        google_api: Option<String>,
        ms_graph: Option<String>,
    ) -> Result<Client, ReciteError> {
        // Which hosts, and whether a configuration may name one, is the shared crate's
        // decision; reading the environment is this one's.
        let hosts = recite_connect::choose_hosts(
            &config.connect,
            google_api.as_deref(),
            ms_graph.as_deref(),
        )
        .map_err(ReciteError::Other)?;
        let mut tokens = HashMap::new();
        if let Some(t) = google_token {
            tokens.insert(Backend::Google, t);
        }
        if let Some(t) = ms_token {
            tokens.insert(Backend::Microsoft, t);
        }
        let timeout = Duration::from_millis(config.lookup.timeout_ms.max(1_000));
        let build = |redirects: u32| -> ureq::Agent {
            ureq::Agent::config_builder()
                .timeout_global(Some(timeout))
                .http_status_as_error(false)
                .max_redirects(redirects)
                .max_redirects_will_error(false)
                .redirect_auth_headers(RedirectAuthHeaders::Never)
                .tls_config(
                    TlsConfig::builder()
                        .root_certs(RootCerts::PlatformVerifier)
                        .build(),
                )
                .user_agent(concat!(
                    "recite/",
                    env!("CARGO_PKG_VERSION"),
                    " (+https://github.com/TGRGIT/recite-legal-linter)"
                ))
                .build()
                .into()
        };
        Ok(Client {
            auth: build(0),
            plain: build(5),
            tokens,
            hosts,
            // The command line has no PDF reader; every other bound is the shared default.
            limits: Limits {
                max_bytes: config.max_file_size,
                read_pdf: false,
                ..Limits::default()
            },
            timeout,
        })
    }

    fn token(&self, backend: Backend) -> Result<&str, ReciteError> {
        self.tokens
            .get(&backend)
            .map(String::as_str)
            .ok_or_else(|| {
                ReciteError::Other(match backend {
                    Backend::Google => format!(
                        "{GOOGLE_TOKEN_ENV} is not set; a Google Drive link needs an access token \
                     (for example from `gcloud auth print-access-token`)"
                    ),
                    Backend::Microsoft => format!(
                        "{MS_TOKEN_ENV} is not set; a OneDrive or SharePoint link needs an access \
                     token (for example from `az account get-access-token --resource \
                     https://graph.microsoft.com`)"
                    ),
                })
            })
    }

    /// Make one request. A binary body is read up to the download limit and no further;
    /// the machine that asked is told how much was read and whether reading stopped.
    ///
    /// An error names the URL without its query: a Graph download URL carries a live
    /// `tempauth` credential there, and an error message ends up in stderr, in the JSON
    /// report's failures and in a CI log.
    fn exchange(&self, req: &Request) -> Result<(Answer, Vec<u8>), ReciteError> {
        let shown = redact(&req.url);
        let limit = if req.binary {
            self.limits.max_bytes
        } else {
            JSON_LIMIT
        };
        let net = |e: ureq::Error| {
            ReciteError::Other(match e {
                ureq::Error::Timeout(_) => {
                    format!(
                        "no answer from {shown} within {} ms",
                        self.timeout.as_millis()
                    )
                }
                // ureq's own message can quote the URL it was given; say what kind of
                // failure it was and name the redacted URL instead.
                other => format!("{shown} could not be reached: {}", kind_of_error(&other)),
            })
        };
        let agent = if req.bearer { &self.auth } else { &self.plain };
        // GET and POST build differently in ureq; `force_send_body` makes a GET accept
        // the (empty) body so both take the same path below.
        let mut builder = if req.method == "POST" {
            agent.post(&req.url)
        } else {
            agent.get(&req.url).force_send_body()
        };
        for (k, v) in &req.headers {
            builder = builder.header(k, v);
        }
        if req.bearer {
            let token = self.token(req.backend)?;
            // Policy, decided in the shared crate and obeyed here.
            recite_connect::token_may_go_to(&req.url, req.backend, &self.hosts)
                .map_err(ReciteError::Other)?;
            builder = builder.header("Authorization", &format!("Bearer {token}"));
        }
        let mut response = builder
            .send(req.body.as_deref().unwrap_or(""))
            .map_err(net)?;
        let status = response.status().as_u16();
        let retry_after = response
            .headers()
            .get("retry-after")
            .and_then(|v: &HeaderValue| v.to_str().ok())
            .map(str::to_string);
        let bytes = match response.body_mut().with_config().limit(limit).read_to_vec() {
            Ok(b) => b,
            Err(ureq::Error::BodyExceedsLimit(_)) if req.binary => {
                return Ok((
                    Answer {
                        status,
                        over_limit: true,
                        ..Answer::default()
                    },
                    Vec::new(),
                ));
            }
            Err(ureq::Error::BodyExceedsLimit(_)) => {
                return Err(ReciteError::Other(format!(
                    "the answer from {shown} was larger than {limit} bytes"
                )));
            }
            Err(e) => return Err(net(e)),
        };
        let binary_ok = req.binary && (200..300).contains(&status);
        let answer = Answer {
            status,
            body: if binary_ok {
                String::new()
            } else {
                String::from_utf8_lossy(&bytes).into_owned()
            },
            retry_after,
            bytes_read: req.binary.then_some(bytes.len() as u64),
            over_limit: false,
        };
        Ok((answer, bytes))
    }

    /// Run a machine to its end: make each request it asks for, sit out each wait it
    /// asks for, and hand back what it came to with the body of the last answer — the
    /// document, when the machine was opening one.
    fn drive<M: Machine>(
        &self,
        machine: &mut M,
        mut step: Step<M::Out>,
    ) -> Result<(M::Out, Vec<u8>), Stop> {
        let mut last = Vec::new();
        loop {
            let request = match step {
                Step::Done(out) => return Ok((out, last)),
                Step::Refused(r) => return Err(Stop::Refused(r)),
                Step::Send(request) => request,
                Step::Wait { ms, request } => {
                    eprintln!(
                        "recite: {} asked recite to wait {} s; waiting",
                        request.backend.label(),
                        ms.div_ceil(1000)
                    );
                    thread::sleep(Duration::from_millis(ms));
                    request
                }
            };
            let (answer, bytes) = self.exchange(&request).map_err(Stop::Failed)?;
            last = bytes;
            step = machine.feed(answer);
        }
    }

    /// Open one document or folder by link, or one document from a walk.
    fn open(&self, (machine, step): (Open, Step<Opened>)) -> Result<(Opened, Vec<u8>), Stop> {
        let mut machine = machine;
        self.drive(&mut machine, step)
    }
}

/// The most JSON an API answer may be. A listing page is tens of kilobytes.
const JSON_LIMIT: u64 = 16 << 20;

/// Why a machine stopped short: a refusal it reached, or a request that got no answer.
enum Stop {
    Refused(Refusal),
    Failed(ReciteError),
}

impl Stop {
    fn at(self, what: &str) -> Failure {
        match self {
            Stop::Refused(r) => refused(what, r),
            Stop::Failed(e) => Failure {
                path: what.to_string(),
                error: e.message_without_path(),
            },
        }
    }
}

/// A URL with its query and fragment removed, for an error message. Graph's
/// pre-authenticated download URL carries its credential in the query.
fn redact(url: &str) -> String {
    let cut = url.find(['?', '#']).unwrap_or(url.len());
    if cut < url.len() {
        format!("{}?…", &url[..cut])
    } else {
        url.to_string()
    }
}

/// What went wrong, without ureq's own wording, which can quote the request URL.
fn kind_of_error(e: &ureq::Error) -> &'static str {
    match e {
        ureq::Error::Io(_) => "the connection failed",
        ureq::Error::HostNotFound => "the host was not found",
        ureq::Error::ConnectionFailed => "the connection was refused",
        ureq::Error::Tls(_) | ureq::Error::Rustls(_) => "the TLS handshake failed",
        ureq::Error::TooManyRedirects => "too many redirects",
        ureq::Error::RedirectFailed => "a redirect could not be followed",
        _ => "the request failed",
    }
}

fn refused(what: &str, r: Refusal) -> Failure {
    Failure {
        path: what.to_string(),
        error: r.to_string(),
    }
}

/// Fetch every document each link names — the document itself, or everything readable
/// under a folder. A link that fails is a failure by its own text; a document under a
/// folder that fails is a failure by its path, and the rest of the folder is still
/// fetched. A folder past the document cap is refused whole rather than linted in part.
pub fn fetch(client: &Client, links: &[(String, Locator)]) -> (Vec<Fetched>, Vec<Failure>) {
    let (hosts, limits) = (&client.hosts, client.limits);
    let mut out = Vec::new();
    let mut failures = Vec::new();
    for (text, locator) in links {
        let entry = match client.open(Open::link(locator.clone(), hosts.clone(), limits)) {
            Err(stop) => {
                failures.push(stop.at(text));
                continue;
            }
            Ok((
                Opened::Document {
                    entry, provenance, ..
                },
                bytes,
            )) => {
                match fetched(entry, provenance, bytes, text) {
                    Ok(f) => out.push(f),
                    Err(f) => failures.push(f),
                }
                continue;
            }
            Ok((Opened::Folder { entry } | Opened::Described { entry }, _)) => entry,
        };
        let (mut walk, step) = Walk::start(&entry, hosts.clone(), limits);
        let walked = match client.drive(&mut walk, step) {
            Ok((walked, _)) => walked,
            Err(stop) => {
                failures.push(stop.at(text));
                continue;
            }
        };
        failures.extend(
            walked
                .failures
                .into_iter()
                .map(|f| refused(&f.path, f.refusal)),
        );
        if walked.truncated {
            continue;
        }
        for doc in walked.documents {
            let what = doc.display_path();
            match client.open(Open::entry(
                doc,
                /* refresh= */ false,
                hosts.clone(),
                limits,
            )) {
                Ok((
                    Opened::Document {
                        entry, provenance, ..
                    },
                    bytes,
                )) => match fetched(entry, provenance, bytes, &what) {
                    Ok(f) => out.push(f),
                    Err(f) => failures.push(f),
                },
                Ok(_) => {}
                Err(stop) => failures.push(stop.at(&what)),
            }
        }
    }
    (out, failures)
}

/// A downloaded document, as the linter takes it.
fn fetched(
    entry: Entry,
    provenance: Provenance,
    bytes: Vec<u8>,
    what: &str,
) -> Result<Fetched, Failure> {
    let format = entry.kind.source_format().ok_or_else(|| {
        refused(
            what,
            Refusal::NotReadHere {
                name: entry.name.clone(),
                what: entry.kind.label().to_string(),
            },
        )
    })?;
    Ok(Fetched {
        path: PathBuf::from(entry.display_path()),
        bytes,
        format,
        provenance: Provenance {
            fetched_at: Some(now_rfc3339()),
            ..provenance
        },
    })
}

/// The current instant as RFC 3339 in UTC, without a date crate for one field.
fn now_rfc3339() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    // Civil date from days since the epoch (Howard Hinnant's algorithm).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z",
        rem / 3_600,
        (rem % 3_600) / 60,
        rem % 60
    )
}

#[cfg(test)]
mod tests {
    use recite_connect::GOOGLE_API_ENV;

    use super::*;

    #[test]
    fn links_are_told_from_paths() {
        let (files, links, bad) = split_inputs(&[
            PathBuf::from("briefs/"),
            PathBuf::from("https://docs.google.com/document/d/1234567890abc/edit"),
            PathBuf::from("https://example.com/brief.docx"),
        ]);
        assert_eq!(files.len(), 1);
        assert_eq!(links.len(), 1);
        assert_eq!(bad.len(), 1);
        assert!(bad[0].error.contains("not a Google Drive"));
    }

    #[test]
    fn a_client_names_no_token_and_needs_one_per_backend() {
        let cfg = Config::default();
        let c = Client::from_parts(&cfg, Some("g-secret".into()), None, None, None).unwrap();
        assert!(!format!("{c:?}").contains("secret"));
        assert!(c.token(Backend::Google).is_ok());
        let e = c.token(Backend::Microsoft).unwrap_err().to_string();
        assert!(e.contains(MS_TOKEN_ENV) && e.contains("az account"), "{e}");
        // Which hosts the environment may name is the shared crate's to say; that it is
        // asked, and its answer obeyed, is this one's.
        let loopback = Some("http://127.0.0.1:8080/".to_string());
        assert!(Client::from_parts(&cfg, None, None, loopback, None).is_ok());
        let plain = Some("http://example.com".to_string());
        let e = Client::from_parts(&cfg, None, None, plain, None).unwrap_err();
        assert!(e.to_string().contains(GOOGLE_API_ENV), "{e}");
    }

    #[test]
    fn a_source_that_is_off_is_refused_before_anything_is_built() {
        let (_, links, _) = split_inputs(&[
            PathBuf::from("https://docs.google.com/document/d/1234567890abc/edit"),
            PathBuf::from("https://contoso.sharepoint.com/:w:/r/sites/L/x.docx"),
        ]);
        let off = Config::default();
        let (on, refused) = gate(links.clone(), &off);
        assert!(on.is_empty());
        assert_eq!(refused.len(), 2);
        assert!(
            refused[0].error.contains("[connect] google = true"),
            "{}",
            refused[0].error
        );
        assert!(
            refused[1].error.contains("[connect] microsoft = true"),
            "{}",
            refused[1].error
        );
        let google_only = Config::parse_str("[connect]\ngoogle = true\n", None).unwrap();
        let (on, refused) = gate(links, &google_only);
        assert_eq!((on.len(), refused.len()), (1, 1));
        assert_eq!(on[0].1.backend(), Backend::Google);
    }

    #[test]
    fn a_url_in_an_error_carries_no_credential() {
        assert_eq!(
            redact("https://contoso.sharepoint.com/_layouts/15/download.aspx?UniqueId=x&tempauth=SECRET"),
            "https://contoso.sharepoint.com/_layouts/15/download.aspx?…"
        );
        assert_eq!(
            redact("https://graph.microsoft.com/v1.0/me"),
            "https://graph.microsoft.com/v1.0/me"
        );
        assert_eq!(redact("https://x/y#frag"), "https://x/y?…");
    }

    #[test]
    fn the_clock_reads_as_rfc3339() {
        let s = now_rfc3339();
        assert_eq!(s.len(), 20, "{s}");
        assert!(s.ends_with('Z') && s.starts_with("20"), "{s}");
    }
}
