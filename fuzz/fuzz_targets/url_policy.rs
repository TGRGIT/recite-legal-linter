//! Where a credential may be sent, checked against how URLs are really read.
//!
//! Two policies, each a function of a URL string and nothing else:
//!
//! * `recite::lookup::credential_may_go_to`, for the CourtListener API key. A URL a
//!   `recite.toml` named — and so may have arrived with a repository the writer is only
//!   linting — may receive it only if it is CourtListener; any URL over plain HTTP only if
//!   it is loopback.
//! * `recite_connect::token_may_go_to`, for the Google and Microsoft bearer tokens: only
//!   to the backend's own configured API origin.
//!
//! Both decide by reading the URL with a split on its punctuation rather than a parser,
//! and both say why that is safe: they refuse any character a browser rewrites before it
//! parses. This holds them to it. Whenever a policy says yes, the URL is read by a WHATWG
//! parser (the `url` crate — how the page's `fetch` and `href` read it) and by `http`'s
//! (how ureq, and so the command line, reads it), and wherever either parser accepts it,
//! the host it finds has to be one the policy meant. A URL a parser rejects cannot be
//! sent by that parser's client, so a refusal there is no leak.
#![no_main]

use std::str;

use libfuzzer_sys::fuzz_target;
use url::Url;

use recite::lookup::{self, Endpoint};
use recite_connect::{Backend, Hosts, KNOWN_GOOGLE_APIS, KNOWN_MICROSOFT_GRAPHS};

const COURTLISTENER: &str = "www.courtlistener.com";

/// Each parser's reading of `url`: scheme, host, port. Hosts lower-cased, IPv6 without
/// brackets, so that the two parsers and the policies compare like with like.
fn readings(url: &str) -> Vec<(&'static str, String, String, Option<u16>)> {
    use std::str::FromStr;

    let mut out = Vec::new();
    if let Ok(u) = Url::parse(url) {
        if let Some(host) = u.host_str() {
            out.push((
                "a browser",
                u.scheme().to_ascii_lowercase(),
                host.trim_matches(['[', ']']).to_ascii_lowercase(),
                u.port_or_known_default(),
            ));
        }
    }
    if let Ok(u) = http::Uri::from_str(url) {
        if let (Some(scheme), Some(host)) = (u.scheme_str(), u.host()) {
            let scheme = scheme.to_ascii_lowercase();
            let port = u.port_u16().or(match scheme.as_str() {
                "https" => Some(443),
                "http" => Some(80),
                _ => None,
            });
            out.push((
                "ureq",
                scheme,
                host.trim_matches(['[', ']']).to_ascii_lowercase(),
                port,
            ));
        }
    }
    out
}

fn loopback(host: &str) -> bool {
    matches!(host, "localhost" | "127.0.0.1" | "::1")
}

fuzz_target!(|data: &[u8]| {
    let Ok(url) = str::from_utf8(data) else {
        return;
    };
    let read = readings(url);

    for origin in [Endpoint::Default, Endpoint::Environment, Endpoint::Config] {
        if lookup::credential_may_go_to(url, origin).is_err() {
            continue;
        }
        for (who, scheme, host, _) in &read {
            assert!(
                scheme != "http" || loopback(host),
                "the API key may go to {url:?} from {origin:?}, which {who} sends in clear to {host}"
            );
            assert!(
                origin != Endpoint::Config || host == COURTLISTENER,
                "a recite.toml may send the API key to {url:?}, which {who} sends to {host}"
            );
        }
    }

    let mut configurations: Vec<Hosts> = Vec::new();
    let googles = KNOWN_GOOGLE_APIS
        .iter()
        .copied()
        .chain(["http://127.0.0.1:8787"]);
    for google in googles {
        let graphs = KNOWN_MICROSOFT_GRAPHS
            .iter()
            .copied()
            .chain(["http://localhost:8788"]);
        for graph in graphs {
            configurations.push(Hosts {
                google_api: google.to_string(),
                microsoft_graph: graph.to_string(),
            });
        }
    }
    for hosts in &configurations {
        for backend in [Backend::Google, Backend::Microsoft] {
            if recite_connect::token_may_go_to(url, backend, hosts).is_err() {
                continue;
            }
            let base = match backend {
                Backend::Google => &hosts.google_api,
                Backend::Microsoft => &hosts.microsoft_graph,
            };
            let meant = &readings(base)[0];
            for (who, scheme, host, port) in &read {
                assert!(
                    (scheme, host, port) == (&meant.1, &meant.2, &meant.3),
                    "the {backend:?} token may go to {url:?}, which {who} sends to \
                     {scheme}://{host}:{port:?}, not {base}"
                );
            }
        }
    }
});
