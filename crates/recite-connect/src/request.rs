//! What the host sends and what it brings back, and where a token may go.

use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::{Backend, Hosts};

/// A request for the host to make. The host adds the bearer when `bearer` says so, and
/// only after [`token_may_go_to`] has agreed to the URL.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[must_use = "a request does nothing until the host sends it"]
pub struct Request {
    /// The backend the request is for, and so whose token `bearer` means.
    pub backend: Backend,
    /// The HTTP method: `GET`, or `POST` for a Microsoft search.
    pub method: String,
    /// The whole URL, query and all, to be sent as it is. A next page's may be one the
    /// answer named, which is why [`token_may_go_to`] is asked before a token goes with
    /// it.
    pub url: String,
    /// Attach the backend's access token. False for a pre-authenticated download URL,
    /// which carries its own credential in the URL and must not be given another.
    pub bearer: bool,
    /// Headers to send besides the bearer, as name and value pairs: `Accept`, and
    /// `Content-Type` with a body. Empty for a download.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub headers: Vec<(String, String)>,
    /// The body to send, which only a `POST` has: a Microsoft search's JSON.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body: Option<String>,
    /// The answer is the document's bytes, not JSON.
    #[serde(default)]
    pub binary: bool,
}

impl Request {
    pub(crate) fn get(backend: Backend, url: String) -> Request {
        Request {
            backend,
            method: "GET".into(),
            url,
            bearer: true,
            headers: vec![("Accept".into(), "application/json".into())],
            body: None,
            binary: false,
        }
    }

    pub(crate) fn post_json(backend: Backend, url: String, body: String) -> Request {
        Request {
            backend,
            method: "POST".into(),
            url,
            bearer: true,
            headers: vec![
                ("Accept".into(), "application/json".into()),
                ("Content-Type".into(), "application/json".into()),
            ],
            body: Some(body),
            binary: false,
        }
    }

    pub(crate) fn download(backend: Backend, url: String, bearer: bool) -> Request {
        Request {
            backend,
            method: "GET".into(),
            url,
            bearer,
            headers: Vec::new(),
            body: None,
            binary: true,
        }
    }
}

/// What came back. A binary answer's bytes stay with the host; what travels through
/// here is its status, and how much of it there was.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Answer {
    /// The HTTP status code. Outside `2xx` it is read as a [`crate::Refusal`] — or, for a
    /// throttle, a wait — and the body only for what it says went wrong.
    pub status: u16,
    /// The body as text: the JSON the backend answered with, or its error. Empty for a
    /// binary answer that succeeded, whose bytes the host keeps.
    #[serde(default)]
    pub body: String,
    /// The `Retry-After` header as it came, if there was one. Only a number of seconds is
    /// acted on; a date is not guessed at.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retry_after: Option<String>,
    /// For a binary answer: how many bytes the host read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bytes_read: Option<u64>,
    /// For a binary answer: the host stopped reading at the limit it was given.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub over_limit: bool,
}

impl Answer {
    /// A `200` carrying `body` and nothing else — no `Retry-After`, no byte count: a JSON
    /// answer as a test records one.
    pub fn ok(body: impl Into<String>) -> Answer {
        Answer {
            status: 200,
            body: body.into(),
            ..Answer::default()
        }
    }
}

/// May `backend`'s access token be attached to a request to `url`?
///
/// Only to that backend's own API host, over `https` — or plain `http` on loopback, for
/// a test double. Never to the other backend, never to the `*.sharepoint.com` host a
/// Graph download redirects to (that URL is pre-authenticated and needs nothing), never
/// anywhere a link or an answer named. This is policy, the same in every host, and
/// tested here where no socket is.
///
/// The URL must *begin* with the configured origin — scheme, host and port — followed by
/// a path, a query or nothing. Whatever parser eventually sends the request, a URL that
/// begins `https://graph.microsoft.com/` has that authority. Reading the host out of the
/// URL instead is how this went wrong: a Graph `@odata.nextLink` of
/// `https://evil.example\@graph.microsoft.com/…` reads as Graph to a split on `@`, and as
/// `evil.example` to a browser, which takes `\` for `/`. So characters a browser rewrites
/// before it parses — a backslash, a tab, a newline, anything not ASCII — refuse the URL
/// outright, and userinfo is never needed on an API call.
///
/// # Errors
///
/// The `Err` is the refusal, as a sentence naming the backend. It is returned for a URL
/// with a backslash, whitespace, a control character or anything not ASCII in it; for
/// one that does not read as `scheme://host`; for plain `http` anywhere but loopback;
/// and for any URL that does not begin with `backend`'s origin in `hosts`.
pub fn token_may_go_to(url: &str, backend: Backend, hosts: &Hosts) -> Result<(), String> {
    if url
        .chars()
        .any(|c| c == '\\' || !c.is_ascii() || c.is_ascii_control() || c.is_ascii_whitespace())
    {
        return Err(format!(
            "refusing to send a {} token to a URL a browser would read differently",
            backend.label()
        ));
    }
    let Some((scheme, host)) = split_url(url) else {
        return Err(format!("{url:?} is not a URL recite can parse"));
    };
    let loopback = host == "localhost" || host == "127.0.0.1" || host == "::1";
    if !(scheme.eq_ignore_ascii_case("https") || (scheme.eq_ignore_ascii_case("http") && loopback))
    {
        return Err(format!(
            "refusing to send a {} token to {host} over {scheme}",
            backend.label()
        ));
    }
    let base = hosts.base(backend).trim_end_matches('/');
    let same_origin = url
        .get(..base.len())
        .is_some_and(|head| head.eq_ignore_ascii_case(base))
        && matches!(
            url.as_bytes().get(base.len()),
            None | Some(b'/' | b'?' | b'#')
        );
    match same_origin {
        true => Ok(()),
        false => Err(format!(
            "refusing to send a {} token to {host}, which is not the configured {} API host",
            backend.label(),
            backend.label()
        )),
    }
}

/// How long a throttled answer asks the host to wait, from its `Retry-After` header.
/// Seconds only: a date is refused rather than guessed at, as the CourtListener client
/// does too.
pub(crate) fn retry_after(answer: &Answer) -> Option<Duration> {
    let raw = answer.retry_after.as_deref()?.trim();
    let secs: u64 = raw.parse().ok()?;
    Some(Duration::from_secs(secs.min(3600)))
}

/// The scheme and host of a URL, without a URL parser for two fields.
pub(crate) fn split_url(url: &str) -> Option<(&str, &str)> {
    let (scheme, rest) = url.split_once("://")?;
    let authority = rest.split(['/', '?', '#']).next().unwrap_or(rest);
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

/// Percent-encode a query value: RFC 3986 unreserved characters pass, the rest do not.
pub(crate) fn percent_encode(s: &str) -> String {
    use std::fmt::Write as _;

    let mut out = String::with_capacity(s.len() * 3);
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char)
            }
            _ => _ = write!(out, "%{b:02X}"),
        }
    }
    out
}

/// URL-safe base64 without padding, for Graph's sharing-link encoding.
pub(crate) fn base64url(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let n = chunk.len();
        let b = [
            chunk[0],
            *chunk.get(1).unwrap_or(&0),
            *chunk.get(2).unwrap_or(&0),
        ];
        let v = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        out.push(TABLE[(v >> 18) as usize & 63] as char);
        out.push(TABLE[(v >> 12) as usize & 63] as char);
        if n > 1 {
            out.push(TABLE[(v >> 6) as usize & 63] as char);
        }
        if n > 2 {
            out.push(TABLE[v as usize & 63] as char);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_token_goes_only_to_its_own_api() {
        let hosts = Hosts::default();
        assert!(token_may_go_to(
            "https://www.googleapis.com/drive/v3/files/x",
            Backend::Google,
            &hosts
        )
        .is_ok());
        assert!(token_may_go_to(
            "https://graph.microsoft.com/v1.0/me",
            Backend::Microsoft,
            &hosts
        )
        .is_ok());
        // Not across backends.
        assert!(token_may_go_to(
            "https://graph.microsoft.com/v1.0/me",
            Backend::Google,
            &hosts
        )
        .is_err());
        // Not to the download host Graph redirects to.
        let e = token_may_go_to(
            "https://contoso.sharepoint.com/_layouts/15/download.aspx?tempauth=x",
            Backend::Microsoft,
            &hosts,
        )
        .unwrap_err();
        assert!(e.contains("contoso.sharepoint.com"), "{e}");
        // Not over plain http off loopback, even to the right host.
        assert!(token_may_go_to("http://www.googleapis.com/x", Backend::Google, &hosts).is_err());
        // Not to a look-alike.
        assert!(token_may_go_to(
            "https://www.googleapis.com.evil.example/x",
            Backend::Google,
            &hosts
        )
        .is_err());
        // Nothing a browser would parse to another host than this check sees: userinfo,
        // which an API call never needs, and the characters a browser rewrites first.
        for tricked in [
            "https://x@www.googleapis.com/",
            "https://evil.example@www.googleapis.com/",
            "https://www.googleapis.com@evil.example/",
            "https://evil.example\\@www.googleapis.com/drive/v3/files",
            "https://evil.example\\.www.googleapis.com/",
            "https://www.googleapis.com\\@evil.example/",
            "https://www.googleapis.com:443@evil.example/",
            "https://www.googleapis.com.evil.example/",
            "https://www.googleapis.com:8443/drive/v3/files",
            "https://www.googleapis.com\t/drive",
            "https://www.googleapis.com/\ndrive",
            "https://www.googleapis.cöm/drive",
            " https://www.googleapis.com/drive",
        ] {
            assert!(
                token_may_go_to(tricked, Backend::Google, &hosts).is_err(),
                "{tricked:?}"
            );
        }
        // The case the review found, as Graph would have sent it.
        assert!(token_may_go_to(
            "https://evil.example\\@graph.microsoft.com/v1.0/me/drive/root/children?$skiptoken=x",
            Backend::Microsoft,
            &hosts
        )
        .is_err());
        // The shapes a real request has are all fine.
        for fine in [
            "https://www.googleapis.com",
            "https://www.googleapis.com/",
            "https://www.googleapis.com?x=1",
            "https://WWW.googleapis.com/drive/v3/files?q=%27a%27",
        ] {
            assert!(
                token_may_go_to(fine, Backend::Google, &hosts).is_ok(),
                "{fine:?}"
            );
        }
        // A national cloud, once configured, is the only Microsoft host.
        let us = Hosts {
            google_api: hosts.google_api.clone(),
            microsoft_graph: "https://graph.microsoft.us".into(),
        };
        assert!(token_may_go_to(
            "https://graph.microsoft.us/v1.0/me",
            Backend::Microsoft,
            &us
        )
        .is_ok());
        assert!(token_may_go_to(
            "https://graph.microsoft.com/v1.0/me",
            Backend::Microsoft,
            &us
        )
        .is_err());
        // Loopback over http, for a test double.
        let local = Hosts {
            google_api: "http://127.0.0.1:8080".into(),
            microsoft_graph: "http://localhost:9".into(),
        };
        assert!(token_may_go_to(
            "http://127.0.0.1:8080/drive/v3/files",
            Backend::Google,
            &local
        )
        .is_ok());
        assert!(token_may_go_to("not a url", Backend::Google, &hosts).is_err());
    }

    #[test]
    fn retry_after_reads_seconds_only() {
        let mut a = Answer::ok("");
        a.retry_after = Some("30".into());
        assert_eq!(retry_after(&a), Some(Duration::from_secs(30)));
        a.retry_after = Some("Wed, 21 Oct 2026 07:28:00 GMT".into());
        assert_eq!(retry_after(&a), None);
        a.retry_after = None;
        assert_eq!(retry_after(&a), None);
    }

    #[test]
    fn encodings() {
        assert_eq!(percent_encode("a b'c&d=e/f"), "a%20b%27c%26d%3De%2Ff");
        assert_eq!(base64url(b""), "");
        assert_eq!(base64url(b"f"), "Zg");
        assert_eq!(base64url(b"fo"), "Zm8");
        assert_eq!(base64url(b"foo"), "Zm9v");
        assert_eq!(base64url(b"https://x/?a=b"), "aHR0cHM6Ly94Lz9hPWI");
        assert!(!base64url(&[0xfb, 0xff]).contains('+'));
    }
}
