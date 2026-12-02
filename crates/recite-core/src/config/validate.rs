//! Rejecting a configuration that would make the rules contradict themselves.

use std::path::PathBuf;

use super::file::{ConnectSection, LookupSection, OptionsSection};
use crate::catalog::System;
use crate::data::{Court, Reporter, Tables};
use crate::error::{ReciteError, Result};

fn config_err(path: &dyn Fn() -> PathBuf, message: String) -> ReciteError {
    ReciteError::Config {
        path: path(),
        message,
    }
}

/// Reject option values that would make the rules contradict themselves — a negative
/// tolerance, a threshold of zero, or a value large enough to overflow the year
/// arithmetic in release builds.
pub(super) fn validate_options(o: &OptionsSection, path: &dyn Fn() -> PathBuf) -> Result<()> {
    let range = |name: &str, v: i64, lo: i64, hi: i64| -> Result<()> {
        if v < lo || v > hi {
            return Err(config_err(
                path,
                format!("[options] {name} = {v} is outside the permitted range {lo}..={hi}"),
            ));
        }
        Ok(())
    };
    range(
        "series_year_tolerance",
        o.series_year_tolerance.into(),
        0,
        50,
    )?;
    range(
        "us_volume_year_tolerance",
        o.us_volume_year_tolerance.into(),
        0,
        100,
    )?;
    range(
        "official_reporter_lag_years",
        o.official_reporter_lag_years.into(),
        0,
        100,
    )?;
    range("id_max_block_gap", o.id_max_block_gap as i64, 1, 1_000_000)?;
    range(
        "block_quote_word_threshold",
        o.block_quote_word_threshold as i64,
        1,
        100_000,
    )?;
    range(
        "quotation_min_words_for_pincite",
        o.quotation_min_words_for_pincite as i64,
        1,
        100_000,
    )?;
    if let Some(y) = o.current_year {
        range("current_year", y.into(), 1600, 3000)?;
    }
    Ok(())
}

/// Reject a lookup section that could never work: a URL that is not HTTP, or a timeout
/// of zero, which would abandon every request before it was sent.
pub(super) fn validate_lookup(l: &LookupSection, path: &dyn Fn() -> PathBuf) -> Result<()> {
    if !(l.url.starts_with("https://") || l.url.starts_with("http://")) {
        return Err(config_err(
            path,
            format!("[lookup] url = {:?} is not an http or https URL", l.url),
        ));
    }
    if l.timeout_ms == 0 || l.timeout_ms > 600_000 {
        return Err(config_err(
            path,
            format!(
                "[lookup] timeout_ms = {} is outside the permitted range 1..=600000",
                l.timeout_ms
            ),
        ));
    }
    if l.max_wait_ms > 3_600_000 {
        return Err(config_err(
            path,
            format!(
                "[lookup] max_wait_ms = {} is outside the permitted range 0..=3600000",
                l.max_wait_ms
            ),
        ));
    }
    Ok(())
}

/// The shape of a `[connect]` host: an origin and nothing after it, `https` or plain
/// `http` on loopback. Whether a file may name that host at all is not decided here —
/// see `recite_connect::choose_hosts`, which refuses anything but the provider's own.
pub(super) fn validate_connect(c: &ConnectSection, path: &dyn Fn() -> PathBuf) -> Result<()> {
    for (key, value) in [
        ("google_api", &c.google_api),
        ("microsoft_graph", &c.microsoft_graph),
    ] {
        let Some(value) = value else { continue };
        let v = value.trim_end_matches('/');
        let Some((scheme, rest)) = v.split_once("://") else {
            return Err(config_err(
                path,
                format!("[connect] {key} = {value:?} is not an http or https URL"),
            ));
        };
        // `[::1]:8080` splits on its own colons; a bracketed host runs to the `]`.
        let host = if rest.starts_with('[') {
            rest.split_inclusive(']').next().unwrap_or(rest)
        } else {
            rest.split(':').next().unwrap_or(rest)
        };
        let loopback = host == "localhost" || host == "127.0.0.1" || host == "[::1]";
        if !(scheme == "https" || (scheme == "http" && loopback)) {
            return Err(config_err(
                path,
                format!("[connect] {key} = {value:?} must be https (plain http only on loopback)"),
            ));
        }
        if rest.is_empty() || rest.contains(['/', '?', '#', '@']) {
            return Err(config_err(
                path,
                format!("[connect] {key} = {value:?} must name a host and nothing after it"),
            ));
        }
    }
    Ok(())
}

/// Reject user reporters and courts that reference classes the tables do not know, or
/// whose years run backwards — a typo here otherwise turns correct citations into errors.
pub(super) fn validate_tables(
    reporters: &[Reporter],
    courts: &[Court],
    path: &dyn Fn() -> PathBuf,
) -> Result<()> {
    let tables = Tables::builtin(System::Us);
    let known = |class: &str| tables.has_class(class);
    for c in courts {
        if !known(&c.class) {
            return Err(config_err(
                path,
                format!(
                    "[[courts]] {:?}: class {:?} is not one of {}",
                    c.abbrev,
                    c.class,
                    tables.class_names().join(", ")
                ),
            ));
        }
        if c.abbrev.trim().is_empty() {
            return Err(config_err(
                path,
                "[[courts]] entry has an empty abbrev".into(),
            ));
        }
    }
    for r in reporters {
        if r.abbrev.trim().is_empty() {
            return Err(config_err(
                path,
                "[[reporters]] entry has an empty abbrev".into(),
            ));
        }
        if let Some(end) = r.end {
            if end < r.start {
                return Err(config_err(
                    path,
                    format!(
                        "[[reporters]] {:?}: end ({end}) is before start ({})",
                        r.abbrev, r.start
                    ),
                ));
            }
        }
        for class in r.court_classes.iter().chain(r.extra_court_classes.iter()) {
            if !known(class) {
                return Err(config_err(
                    path,
                    format!(
                        "[[reporters]] {:?}: court class {:?} is not one of {}",
                        r.abbrev,
                        class,
                        tables.class_names().join(", ")
                    ),
                ));
            }
        }
    }
    Ok(())
}
