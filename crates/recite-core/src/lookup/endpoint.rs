//! Where a credential may be sent, and which endpoint a run uses.

use std::fmt::{Debug, Formatter};
use std::{fmt, result};

use crate::config::Config;
use crate::error::{ReciteError, Result};

/// The environment variable the API key is read from. It is never read from a file.
pub const API_KEY_ENV: &str = "COURT_LISTENER_API_KEY";

/// Overrides the endpoint from the same trusted channel as the key. A config file
/// cannot do this; see [`Endpoint`].
pub const URL_ENV: &str = "COURT_LISTENER_URL";

/// The citation-lookup endpoint.
pub const DEFAULT_URL: &str = "https://www.courtlistener.com/api/rest/v4/citation-lookup/";

/// The host `DEFAULT_URL` names.
const DEFAULT_HOST: &str = "www.courtlistener.com";

/// Where the endpoint came from, which decides whether the API key may be sent to it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Endpoint {
    /// The compiled-in default.
    Default,
    /// `COURT_LISTENER_URL` — the same channel that carries the key, so it is trusted
    /// to the same degree.
    Environment,
    /// A `recite.toml`, which may belong to a repository the user is merely linting.
    Config,
}

/// Whether a browser could read a different host out of `url` than a split on its
/// punctuation does. A browser takes `\\` for `/` and strips tabs and newlines before it
/// parses, so `https://evil.example\\@www.courtlistener.com/` is CourtListener to a split
/// on `@` and `evil.example` to `fetch` and to a link. Nothing recite sends or links to
/// needs any of these characters, so a URL holding one names no host at all.
pub(super) fn ambiguous(url: &str) -> bool {
    url.chars()
        .any(|c| c == '\\' || !c.is_ascii() || c.is_ascii_control() || c.is_ascii_whitespace())
}

/// The scheme and host of a URL, without pulling in a URL parser for two fields. `None`
/// for a URL that is [`ambiguous`], whose scheme is not `http` or `https`, or that names
/// no host.
pub(super) fn split_url(url: &str) -> Option<(&str, &str)> {
    if ambiguous(url) {
        return None;
    }
    let (scheme, rest) = url.split_once("://")?;
    // Everything before the first `://` is not a scheme just for being there. `http:s://j`
    // split that way is the scheme `http:s`, which is not plain HTTP and so passed, while
    // a parser reads `http:` and then a host of `s` — and sends the key to it in clear.
    // Nothing recite sends a credential to is reached by any other scheme.
    if !(scheme.eq_ignore_ascii_case("https") || scheme.eq_ignore_ascii_case("http")) {
        return None;
    }
    let authority = rest.split(['/', '?', '#']).next().unwrap_or(rest);
    // Strip userinfo and port; an IPv6 literal keeps its brackets.
    let authority = authority.rsplit('@').next().unwrap_or(authority);
    let host = match authority.strip_prefix('[') {
        Some(v6) => v6.split(']').next().unwrap_or(v6),
        None => authority.split(':').next().unwrap_or(authority),
    };
    if host.is_empty() {
        return None;
    }
    Some((scheme, host))
}

fn is_loopback(host: &str) -> bool {
    host == "localhost" || host == "127.0.0.1" || host == "::1"
}

/// May the API key be attached to a request to `url`?
///
/// Yes for the built-in endpoint, and for anything the environment named. No for a URL
/// that came from a config file and points somewhere else — that file may have arrived
/// with a checkout. Plain HTTP is refused to anywhere but loopback, whatever named it.
///
/// This is policy, so it lives here and is tested here, even though only an adapter with
/// a socket is in a position to disobey it.
///
/// # Errors
///
/// With a sentence saying why, when `url` is not one recite can read a host out of — a
/// scheme other than `http` or `https`, no host, or a character a browser reads another
/// way, such as a backslash, whitespace or anything outside ASCII — when it is plain
/// `http` to anywhere but loopback, and when `origin` is [`Endpoint::Config`] and the
/// host is not CourtListener's.
pub fn credential_may_go_to(url: &str, origin: Endpoint) -> result::Result<(), String> {
    let Some((scheme, host)) = split_url(url) else {
        return Err(format!("{url:?} is not a URL recite can parse"));
    };
    if scheme.eq_ignore_ascii_case("http") && !is_loopback(host) {
        return Err(format!(
            "refusing to send the {API_KEY_ENV} credential to {host} over plain HTTP; use https"
        ));
    }
    match origin {
        Endpoint::Default | Endpoint::Environment => Ok(()),
        Endpoint::Config if host.eq_ignore_ascii_case(DEFAULT_HOST) => Ok(()),
        Endpoint::Config => Err(format!(
            "refusing to send the {API_KEY_ENV} credential to {host}, which a \
             configuration file named. A recite.toml can arrive with a repository you \
             are merely linting, so it cannot redirect the credential. Set {URL_ENV} \
             instead, beside the key itself."
        )),
    }
}

// ---------------------------------------------------------------------------
// Choosing an endpoint
// ---------------------------------------------------------------------------

/// Where a run's requests go, and the credential that goes with them.
///
/// The key travels out with the decision so that an adapter sends exactly what was
/// validated, rather than trimming the same input a second time and having to reason
/// about why its `unwrap` is safe.
#[derive(Clone, PartialEq, Eq)]
pub struct Chosen {
    /// The API key, trimmed.
    pub key: String,
    /// The endpoint the requests are posted to: `COURT_LISTENER_URL` when it is set,
    /// otherwise `[lookup] url`, which defaults to [`DEFAULT_URL`].
    pub url: String,
    /// Where `url` came from, which is what [`credential_may_go_to`] judged it by.
    pub origin: Endpoint,
}

impl Debug for Chosen {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        // Never the key.
        f.debug_struct("Chosen")
            .field("url", &self.url)
            .field("origin", &self.origin)
            .finish_non_exhaustive()
    }
}

/// Where this run's requests should go, and whether the credential may go there.
///
/// `None` when there is no key at all, or the configuration has the lookup switched off:
/// both mean "do not verify", not "verification failed". `Some(Err(..))` means a key was
/// supplied and the endpoint it would reach is one recite refuses to credential.
///
/// The environment is not read here — an adapter reads it and passes the two values in —
/// but the decision made from them is policy, and policy belongs in the core where it is
/// tested without a socket. See [`credential_may_go_to`].
pub fn choose_endpoint(
    key: Option<&str>,
    env_url: Option<&str>,
    config: &Config,
) -> Option<Result<Chosen>> {
    let key = key?.trim();
    if key.is_empty() || !config.lookup.enabled {
        return None;
    }
    let (url, origin) = match env_url.map(str::trim).filter(|u| !u.is_empty()) {
        Some(u) => (u.to_string(), Endpoint::Environment),
        None if config.lookup.url == DEFAULT_URL => (config.lookup.url.clone(), Endpoint::Default),
        None => (config.lookup.url.clone(), Endpoint::Config),
    };
    match credential_may_go_to(&url, origin) {
        Ok(()) => Some(Ok(Chosen {
            key: key.to_string(),
            url,
            origin,
        })),
        Err(why) => Some(Err(ReciteError::Lookup(why))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_credential_goes_only_where_it_is_safe() {
        // The built-in endpoint, and anything the environment named.
        assert!(credential_may_go_to(DEFAULT_URL, Endpoint::Default).is_ok());
        assert!(credential_may_go_to("https://cl.example.org/api/", Endpoint::Environment).is_ok());
        assert!(credential_may_go_to("http://127.0.0.1:8080/", Endpoint::Environment).is_ok());
        // A config file may not redirect it elsewhere.
        let e = credential_may_go_to("https://evil.example/api/", Endpoint::Config).unwrap_err();
        assert!(e.contains("evil.example") && e.contains(URL_ENV), "{e}");
        // But it may still name the real host, for a path change.
        assert!(credential_may_go_to(
            "https://www.courtlistener.com/api/rest/v3/x/",
            Endpoint::Config
        )
        .is_ok());
        // Plain HTTP off-loopback is refused whoever named it.
        let e = credential_may_go_to("http://cl.example.org/", Endpoint::Environment).unwrap_err();
        assert!(e.contains("plain HTTP"), "{e}");
        assert!(credential_may_go_to("not a url", Endpoint::Default).is_err());
    }

    #[test]
    fn url_splitting() {
        assert_eq!(
            split_url("https://www.courtlistener.com/api/x/"),
            Some(("https", "www.courtlistener.com"))
        );
        assert_eq!(
            split_url("http://127.0.0.1:8080/x"),
            Some(("http", "127.0.0.1"))
        );
        assert_eq!(split_url("https://[::1]:9/x"), Some(("https", "::1")));
        assert_eq!(
            split_url("https://user:pw@evil.example/x"),
            Some(("https", "evil.example"))
        );
        assert_eq!(split_url("nonsense"), None);
        assert_eq!(split_url("https:///x"), None);
    }

    #[test]
    fn a_url_a_browser_would_read_differently_names_no_host() {
        for tricked in [
            "https://evil.example\\@www.courtlistener.com/api/rest/v4/citation-lookup/",
            "https://www.courtlistener.com\\@evil.example/",
            "https://evil.example\\.www.courtlistener.com/",
            "https://www.courtlistener.com\t/api/",
            "https://www.courtlistener.com/\napi/",
            " https://www.courtlistener.com/api/",
            "https://www.courtlistener.cöm/api/",
        ] {
            assert_eq!(split_url(tricked), None, "{tricked:?}");
            // So a configuration file cannot use one to take the key elsewhere, and
            // nobody else can either.
            for origin in [Endpoint::Config, Endpoint::Environment, Endpoint::Default] {
                assert!(
                    credential_may_go_to(tricked, origin).is_err(),
                    "{tricked:?} from {origin:?}"
                );
            }
        }
        // Nor, over plain HTTP, can one pass for loopback.
        assert!(credential_may_go_to(
            "http://evil.example\\@127.0.0.1:8080/",
            Endpoint::Environment
        )
        .is_err());
    }

    /// The `url_policy` fuzz target's crash, minimised: `http:s://j`. Split on its first
    /// `://` it is the scheme `http:s` and the host `j` — not plain HTTP, so the key could
    /// go — and a WHATWG parser, a browser's or the `url` crate's behind most Rust HTTP
    /// clients, reads it as `http://s/`, in clear. The second is the same shape from a
    /// configuration file: CourtListener to the split, `evil.example` to the parser.
    /// ureq's parser rejects both, which is luck rather than policy.
    #[test]
    fn only_http_and_https_are_schemes() {
        for url in [
            "http:s://j",
            "https:/evil.example://www.courtlistener.com/api/rest/v4/citation-lookup/",
            "ftp://www.courtlistener.com/",
            "javascript://www.courtlistener.com/",
        ] {
            assert_eq!(split_url(url), None, "{url:?}");
            for origin in [Endpoint::Config, Endpoint::Environment, Endpoint::Default] {
                assert!(
                    credential_may_go_to(url, origin).is_err(),
                    "{url:?} from {origin:?}"
                );
            }
        }
        // The scheme is case-insensitive, as a parser has it.
        assert!(
            credential_may_go_to("HTTPS://WWW.COURTLISTENER.COM/api/", Endpoint::Config).is_ok()
        );
    }

    #[test]
    fn no_key_or_disabled_means_no_lookup() {
        let cfg = Config::default();
        assert!(choose_endpoint(None, None, &cfg).is_none());
        assert!(choose_endpoint(Some("  "), None, &cfg).is_none());
        // The key comes back trimmed: what was validated is what the adapter sends.
        let chosen = choose_endpoint(Some(" abc\n"), None, &cfg)
            .unwrap()
            .unwrap();
        assert_eq!(
            (chosen.key.as_str(), chosen.url.as_str(), chosen.origin),
            ("abc", DEFAULT_URL, Endpoint::Default)
        );
        assert!(!format!("{chosen:?}").contains("abc"), "{chosen:?}");
        let off = Config::parse_str("[lookup]\nenabled = false\n", None).unwrap();
        assert!(choose_endpoint(Some("abc"), None, &off).is_none());
    }
}
