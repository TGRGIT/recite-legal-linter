//! The environment.
//!
//! Every variable recite's own code reads, read once at the start of a run, the way
//! [`crate::clock`] reads the year: the rest of the crate is handed values and reads
//! nothing. That keeps the list of variables in one place, and keeps a variable from
//! being read twice and answering differently. `tools/check-boundary.sh` fails if
//! `std::env::var` appears in any other file of this crate.
//!
//! The libraries read a few of their own, which this does not list or control: `ureq`
//! honours `HTTP_PROXY`, `HTTPS_PROXY`, `ALL_PROXY` and `NO_PROXY` for every request it
//! sends, the CourtListener key's included, and `rayon` sizes its pool from
//! `RAYON_NUM_THREADS` when `--jobs` is not given.
//!
//! The credentials are read from here only, never from a `recite.toml`, because a
//! configuration file can arrive inside a repository you are merely linting.

// The environment, on purpose. The allowance is the crate's, in main.rs.

use std::ffi::OsString;
use std::fmt::{Debug, Formatter};
use std::{env, fmt};

use recite::lookup;
use recite_connect::{GOOGLE_API_ENV, MS_GRAPH_ENV};

/// An access token for Google Drive, as `gcloud auth print-access-token` prints it.
pub const GOOGLE_TOKEN_ENV: &str = "RECITE_GOOGLE_TOKEN";
/// An access token for Microsoft Graph, as `az account get-access-token` prints it.
pub const MS_TOKEN_ENV: &str = "RECITE_MS_TOKEN";

/// What the environment says, read once.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Environment {
    /// `NO_COLOR` is set and not empty (<https://no-color.org>).
    pub no_color: bool,
    /// `COURT_LISTENER_API_KEY`, as set.
    pub court_listener_key: Option<String>,
    /// `COURT_LISTENER_URL`, as set: a self-hosted CourtListener.
    pub court_listener_url: Option<String>,
    /// `RECITE_GOOGLE_TOKEN`, trimmed; absent when empty.
    pub google_token: Option<String>,
    /// `RECITE_MS_TOKEN`, trimmed; absent when empty.
    pub ms_token: Option<String>,
    /// `RECITE_GOOGLE_API_URL`, trimmed; absent when empty.
    pub google_api: Option<String>,
    /// `RECITE_MS_GRAPH_URL`, trimmed; absent when empty.
    pub ms_graph: Option<String>,
}

impl Environment {
    /// The process's environment.
    pub fn read() -> Environment {
        Environment::from_lookup(|name| env::var_os(name))
    }

    /// The environment as `get` answers it: [`Environment::read`] with the process left
    /// out, for tests.
    fn from_lookup(get: impl Fn(&str) -> Option<OsString>) -> Environment {
        // A value that is not Unicode cannot be a key, a token or a URL, so it reads as
        // unset rather than as something to send.
        let text = |name: &str| get(name).and_then(|v| v.into_string().ok());
        let trimmed = |name: &str| {
            text(name)
                .map(|v| v.trim().to_string())
                .filter(|v| !v.is_empty())
        };
        Environment {
            no_color: get("NO_COLOR").is_some_and(|v| !v.is_empty()),
            court_listener_key: text(lookup::API_KEY_ENV),
            court_listener_url: text(lookup::URL_ENV),
            google_token: trimmed(GOOGLE_TOKEN_ENV),
            ms_token: trimmed(MS_TOKEN_ENV),
            google_api: trimmed(GOOGLE_API_ENV),
            ms_graph: trimmed(MS_GRAPH_ENV),
        }
    }

    /// Whether a CourtListener lookup could run: a key, or a self-hosted instance that
    /// may not need one. The configuration and `--offline` still have their say.
    pub fn names_court_listener(&self) -> bool {
        self.court_listener_key.is_some() || self.court_listener_url.is_some()
    }
}

impl Debug for Environment {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        // Which variables are set, and never what the secrets are.
        let set = |v: &Option<String>| v.as_ref().map(|_| "<set>");
        f.debug_struct("Environment")
            .field("no_color", &self.no_color)
            .field("court_listener_key", &set(&self.court_listener_key))
            .field("court_listener_url", &self.court_listener_url)
            .field("google_token", &set(&self.google_token))
            .field("ms_token", &set(&self.ms_token))
            .field("google_api", &self.google_api)
            .field("ms_graph", &self.ms_graph)
            .finish()
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::ffi::OsString;

    use super::*;

    fn environment(vars: &[(&str, &str)]) -> Environment {
        let vars: HashMap<String, OsString> = vars
            .iter()
            .map(|(k, v)| ((*k).to_string(), OsString::from(*v)))
            .collect();
        Environment::from_lookup(|name| vars.get(name).cloned())
    }

    #[test]
    fn nothing_set_is_nothing() {
        assert_eq!(environment(&[]), Environment::default());
        assert!(!environment(&[]).names_court_listener());
    }

    #[test]
    fn no_color_needs_a_value() {
        assert!(environment(&[("NO_COLOR", "1")]).no_color);
        // https://no-color.org: "when present and not an empty string".
        assert!(!environment(&[("NO_COLOR", "")]).no_color);
    }

    #[test]
    fn court_listener_is_taken_as_written() {
        let env = environment(&[
            (lookup::API_KEY_ENV, " k "),
            (lookup::URL_ENV, "http://localhost:8000"),
        ]);
        // Not trimmed: choose_endpoint decides what a key or a URL may look like.
        assert_eq!(env.court_listener_key.as_deref(), Some(" k "));
        assert_eq!(
            env.court_listener_url.as_deref(),
            Some("http://localhost:8000")
        );
        assert!(env.names_court_listener());
        assert!(environment(&[(lookup::URL_ENV, "http://x")]).names_court_listener());
    }

    #[test]
    fn cloud_values_are_trimmed_and_empty_is_unset() {
        let env = environment(&[
            (GOOGLE_TOKEN_ENV, "  g-token\n"),
            (MS_TOKEN_ENV, "   "),
            (GOOGLE_API_ENV, "https://www.googleapis.com "),
            (MS_GRAPH_ENV, ""),
        ]);
        assert_eq!(env.google_token.as_deref(), Some("g-token"));
        assert_eq!(env.ms_token, None);
        assert_eq!(
            env.google_api.as_deref(),
            Some("https://www.googleapis.com")
        );
        assert_eq!(env.ms_graph, None);
    }

    #[test]
    fn debug_never_shows_a_secret() {
        let env = environment(&[
            (lookup::API_KEY_ENV, "cl-secret"),
            (GOOGLE_TOKEN_ENV, "g-secret"),
            (MS_TOKEN_ENV, "m-secret"),
        ]);
        let shown = format!("{env:?}");
        for secret in ["cl-secret", "g-secret", "m-secret"] {
            assert!(!shown.contains(secret), "{shown}");
        }
        assert!(shown.contains("<set>"), "{shown}");
    }
}
