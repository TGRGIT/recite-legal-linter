//! Which hosts a run talks to, and whether it talks to a store at all.
//!
//! Every rule here is about where a token goes, so every rule is here, in one place, and
//! the same in both hosts: the defaults, which hosts a `recite.toml` may name, which an
//! environment variable may, and whether a store has been switched on. The core parses
//! the `[connect]` section and checks its shape; it does not know what the hosts are.
//! [`crate::token_may_go_to`] then holds every request to the hosts chosen here.

use serde::{Deserialize, Serialize};

use recite::config::ConnectSection;

use crate::backend::Backend;

/// Google's public API host, used when neither the environment nor a configuration
/// names another.
pub const DEFAULT_GOOGLE_API: &str = "https://www.googleapis.com";
/// Microsoft Graph's global host, used when neither the environment nor a configuration
/// names another.
pub const DEFAULT_MICROSOFT_GRAPH: &str = "https://graph.microsoft.com";

/// The only hosts a `recite.toml` may name: the providers' own, public and national
/// clouds. A config file can arrive inside a repository you are merely linting, and the
/// host it names is where your token is sent — the rule `[lookup] url` follows for the
/// CourtListener key. Anywhere else is named in the environment, beside the token.
pub const KNOWN_GOOGLE_APIS: &[&str] = &[DEFAULT_GOOGLE_API];
/// The Graph hosts a `recite.toml` may name, for the reason [`KNOWN_GOOGLE_APIS`] gives:
/// the global cloud, which is the default and so comes first, then the national clouds —
/// the US government's two and China's.
pub const KNOWN_MICROSOFT_GRAPHS: &[&str] = &[
    DEFAULT_MICROSOFT_GRAPH,
    "https://graph.microsoft.us",
    "https://dod-graph.microsoft.us",
    "https://microsoftgraph.chinacloudapi.cn",
];

/// The environment variables that may name any host — a test double, a proxy — because
/// they travel with the token rather than with a checkout.
pub const GOOGLE_API_ENV: &str = "RECITE_GOOGLE_API_URL";
/// The environment variable that may name any Microsoft Graph host, as
/// [`GOOGLE_API_ENV`] may any Google one: it is set beside the token, not in a checkout.
pub const MS_GRAPH_ENV: &str = "RECITE_MS_GRAPH_URL";

/// Has the configuration switched this store on? Both are off by default.
#[must_use]
pub fn switched_on(section: &ConnectSection, backend: Backend) -> bool {
    match backend {
        Backend::Google => section.google,
        Backend::Microsoft => section.microsoft,
    }
}

/// The hosts for a run: an environment override first, then a configuration's choice
/// among the providers' own hosts, then the default. The environment is read by the
/// adapter and passed in. An error says which setting to change.
///
/// # Errors
///
/// The `Err` is the sentence to show. It is returned when `env_google` or `env_graph`
/// is not an `https` origin with nothing after the host (plain `http` is allowed on
/// loopback only), and when the section names a host that is not in
/// [`KNOWN_GOOGLE_APIS`] or [`KNOWN_MICROSOFT_GRAPHS`], case and a trailing `/` aside.
/// A variable that is empty or blank counts as unset.
pub fn choose_hosts(
    section: &ConnectSection,
    env_google: Option<&str>,
    env_graph: Option<&str>,
) -> Result<Hosts, String> {
    Ok(Hosts {
        google_api: choose(
            "google_api",
            GOOGLE_API_ENV,
            env_google,
            section.google_api.as_deref(),
            KNOWN_GOOGLE_APIS,
        )?,
        microsoft_graph: choose(
            "microsoft_graph",
            MS_GRAPH_ENV,
            env_graph,
            section.microsoft_graph.as_deref(),
            KNOWN_MICROSOFT_GRAPHS,
        )?,
    })
}

fn choose(
    key: &str,
    var: &str,
    env: Option<&str>,
    config: Option<&str>,
    known: &[&str],
) -> Result<String, String> {
    if let Some(e) = env.map(str::trim).filter(|e| !e.is_empty()) {
        let v = e.trim_end_matches('/');
        return if origin_ok(v) {
            Ok(v.to_string())
        } else {
            Err(format!(
                "{var}={e:?} must be an https origin with nothing after the host (plain http \
                 only on loopback)"
            ))
        };
    }
    if let Some(c) = config {
        let v = c.trim().trim_end_matches('/');
        return match known.iter().find(|k| k.eq_ignore_ascii_case(v)) {
            Some(k) => Ok((*k).to_string()),
            None => Err(format!(
                "[connect] {key} = {c:?} is not one of the provider's API hosts ({}). A \
                 recite.toml can arrive with a repository you are merely linting, so it cannot \
                 choose where a token is sent; set {var} instead, beside the token.",
                known.join(", ")
            )),
        };
    }
    Ok(known[0].to_string())
}

/// `https://host[:port]`, or `http://` on loopback, and nothing after the host.
fn origin_ok(v: &str) -> bool {
    match v.split_once("://") {
        Some(("https", rest)) => !rest.is_empty() && !rest.contains(['/', '?', '#', '@']),
        Some(("http", rest)) => {
            // `[::1]:8080` splits on its own colons; a bracketed host runs to the `]`.
            let host = if rest.starts_with('[') {
                rest.split_inclusive(']').next().unwrap_or(rest)
            } else {
                rest.split(':').next().unwrap_or(rest)
            };
            (host == "localhost" || host == "127.0.0.1" || host == "[::1]")
                && !rest.contains(['/', '?', '#', '@'])
        }
        _ => false,
    }
}

/// The API hosts a run's requests go to, and so where its tokens go. Chosen by
/// [`choose_hosts`]; the defaults are the public ones.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Hosts {
    /// The origin Drive requests are built on, and the only one a Google token may go
    /// to: scheme, host and port, with no path and no trailing `/`.
    pub google_api: String,
    /// The origin Graph requests are built on, and the only one a Microsoft token may go
    /// to, in the same form.
    pub microsoft_graph: String,
}

impl Default for Hosts {
    fn default() -> Self {
        Hosts {
            google_api: DEFAULT_GOOGLE_API.to_string(),
            microsoft_graph: DEFAULT_MICROSOFT_GRAPH.to_string(),
        }
    }
}

impl Hosts {
    pub(crate) fn base(&self, backend: Backend) -> &str {
        match backend {
            Backend::Google => &self.google_api,
            Backend::Microsoft => &self.microsoft_graph,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn section(google_api: Option<&str>, graph: Option<&str>) -> ConnectSection {
        ConnectSection {
            google_api: google_api.map(str::to_string),
            microsoft_graph: graph.map(str::to_string),
            ..ConnectSection::default()
        }
    }

    #[test]
    fn a_config_file_may_choose_only_the_providers_own_hosts() {
        assert_eq!(
            choose_hosts(&section(None, None), None, None).unwrap(),
            Hosts::default()
        );
        let us = choose_hosts(
            &section(None, Some("https://graph.microsoft.us/")),
            None,
            None,
        )
        .unwrap();
        assert_eq!(us.microsoft_graph, "https://graph.microsoft.us");
        for (g, m) in [
            (Some("https://evil.example"), None),
            (None, Some("https://graph.microsoft.com.evil.example")),
            (None, Some("http://127.0.0.1:9")),
        ] {
            let e = choose_hosts(&section(g, m), None, None).unwrap_err();
            assert!(e.contains("[connect]") && e.contains("_URL"), "{e}");
        }
    }

    #[test]
    fn the_environment_may_name_any_origin_and_wins() {
        let h = choose_hosts(
            &section(Some("https://evil.example"), None),
            Some("http://127.0.0.1:8080/"),
            Some("https://graph.proxy.firm.example"),
        )
        .unwrap();
        assert_eq!(h.google_api, "http://127.0.0.1:8080");
        assert_eq!(h.microsoft_graph, "https://graph.proxy.firm.example");
        // Loopback in every spelling the token check accepts, IPv6 included.
        for local in ["http://localhost:9", "http://[::1]:8080", "http://[::1]"] {
            assert!(
                choose_hosts(&section(None, None), Some(local), None).is_ok(),
                "{local}"
            );
        }
        assert!(choose_hosts(&section(None, None), Some("http://[::2]:8080"), None).is_err());
        for bad in [
            "http://example.com",
            "https://x.example/v1.0",
            "ftp://x",
            "https://u@x",
        ] {
            let e = choose_hosts(&section(None, None), Some(bad), None).unwrap_err();
            assert!(
                e.contains(GOOGLE_API_ENV) && e.contains("loopback"),
                "{bad}: {e}"
            );
        }
        // An empty variable is no variable.
        assert_eq!(
            choose_hosts(&section(None, None), Some("  "), None).unwrap(),
            Hosts::default()
        );
    }

    #[test]
    fn both_stores_are_off_until_switched_on() {
        let off = ConnectSection::default();
        assert!(!switched_on(&off, Backend::Google) && !switched_on(&off, Backend::Microsoft));
        let g = ConnectSection {
            google: true,
            ..ConnectSection::default()
        };
        assert!(switched_on(&g, Backend::Google) && !switched_on(&g, Backend::Microsoft));
    }
}
