//! Throttling: how long a 429 wants, read from whichever of the three places the
//! server may say it.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::Deserialize;

use super::batch;

// ---------------------------------------------------------------------------
// Throttling
// ---------------------------------------------------------------------------

#[derive(Debug, Deserialize, Default)]
struct Throttle {
    #[serde(default)]
    wait_until: Option<String>,
    /// What the site-wide request throttle sends: "Request was throttled. Expected
    /// available in 42 seconds."
    #[serde(default)]
    detail: Option<String>,
    #[serde(default)]
    error_message: Option<String>,
}

/// Whatever the server said about why it refused, for an error message.
#[must_use]
pub fn detail_of(body: &str) -> String {
    let t: Throttle = serde_json::from_str(body).unwrap_or_default();
    for v in [t.detail, t.error_message].into_iter().flatten() {
        if !v.trim().is_empty() {
            return batch::sanitise(&v);
        }
    }
    batch::excerpt(body)
}

/// How long to sleep after an HTTP 429.
///
/// Three sources, in the order they can be trusted: the `Retry-After` header, the
/// `wait_until` timestamp the citation throttle sends, and the number of seconds the
/// site-wide throttle puts in the prose of its `detail`. `None` when the server gave no
/// intelligible answer — the caller then stops rather than guessing, because the wrong
/// guess is a run that sleeps for minutes and fails anyway.
pub fn throttle_wait(retry_after: Option<&str>, body: &str, now: SystemTime) -> Option<Duration> {
    // Every number here is the server's, so the arithmetic saturates: a `Retry-After` of
    // `9223372036854775807` is a wait of an hour like any other number past one, not an
    // overflow.
    let cap = |secs: i64| Duration::from_secs(secs.saturating_add(1).clamp(1, 3600) as u64);
    let until = |at: i64| cap(at.saturating_sub(unix_now(now)));
    if let Some(h) = retry_after.map(str::trim).filter(|h| !h.is_empty()) {
        if let Ok(secs) = h.parse::<i64>() {
            return Some(cap(secs));
        }
        if let Some(at) = parse_iso8601_utc(h) {
            return Some(until(at));
        }
    }
    let t: Throttle = serde_json::from_str(body).unwrap_or_default();
    if let Some(at) = t.wait_until.as_deref().and_then(parse_iso8601_utc) {
        return Some(until(at));
    }
    for field in [t.detail.as_deref(), t.error_message.as_deref()] {
        if let Some(secs) = field.and_then(seconds_in_prose) {
            return Some(cap(secs));
        }
    }
    None
}

fn unix_now(now: SystemTime) -> i64 {
    now.duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// "Expected available in 42 seconds." — the only number in the sentence.
fn seconds_in_prose(s: &str) -> Option<i64> {
    let lower = s.to_ascii_lowercase();
    let idx = lower.find(" second")?;
    let before = &lower[..idx];
    let digits: String = before
        .chars()
        .rev()
        .skip_while(|c| c.is_whitespace())
        .take_while(|c| c.is_ascii_digit())
        .collect();
    if digits.is_empty() {
        return None;
    }
    digits.chars().rev().collect::<String>().parse().ok()
}

/// `2024-05-01T12:34:56Z`, `…56.789012+00:00`, `…56-05:00`: seconds since the epoch.
/// Written out rather than pulling in a date library for one field.
///
/// Every field is held to what it can be — a four-digit year, a zone within a day —
/// before any of it is multiplied, so nothing a server writes here can overflow.
fn parse_iso8601_utc(s: &str) -> Option<i64> {
    let s = s.trim();
    let (date, rest) = s.split_once(['T', ' '])?;
    let mut d = date.split('-');
    let y: i64 = d.next()?.parse().ok()?;
    let m: u32 = d.next()?.parse().ok()?;
    let day: u32 = d.next()?.parse().ok()?;
    if d.next().is_some()
        || !(0..=9999).contains(&y)
        || !(1..=12).contains(&m)
        || !(1..=31).contains(&day)
    {
        return None;
    }
    // Split off the zone: Z, or a signed offset. The time part has no sign.
    let (time, offset_secs) = if let Some(t) = rest.strip_suffix('Z') {
        (t, 0i64)
    } else if let Some(i) = rest.rfind(['+', '-']) {
        let (t, z) = rest.split_at(i);
        let sign = if z.starts_with('-') { -1 } else { 1 };
        let mut zp = z[1..].split(':');
        let zh: i64 = zp.next()?.parse().ok()?;
        let zm: i64 = zp.next().unwrap_or("0").parse().ok()?;
        if zh > 23 || zm > 59 {
            return None;
        }
        (t, sign * (zh * 3600 + zm * 60))
    } else {
        (rest, 0)
    };
    let mut tp = time.split(':');
    let h: i64 = tp.next()?.parse().ok()?;
    let mi: i64 = tp.next()?.parse().ok()?;
    let sec: i64 = tp.next().unwrap_or("0").split('.').next()?.parse().ok()?;
    if h > 23 || mi > 59 || sec > 60 {
        return None;
    }
    Some(days_from_civil(y, m, day) * 86_400 + h * 3600 + mi * 60 + sec - offset_secs)
}

/// Howard Hinnant's `days_from_civil`: the inverse of `civil_year_from_days` in
/// `recite-cli`'s `clock.rs`.
fn days_from_civil(y: i64, m: u32, d: u32) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = (i64::from(m) + 9) % 12;
    let doy = (153 * mp + 2) / 5 + i64::from(d) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn iso8601_parsing() {
        assert_eq!(parse_iso8601_utc("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(
            parse_iso8601_utc("2024-01-01T00:00:00Z"),
            Some(19_723 * 86_400)
        );
        assert_eq!(
            parse_iso8601_utc("2024-01-01T00:00:00.123456+00:00"),
            Some(19_723 * 86_400)
        );
        assert_eq!(
            parse_iso8601_utc("2024-01-01T01:00:00+01:00"),
            Some(19_723 * 86_400)
        );
        assert_eq!(
            parse_iso8601_utc("2023-12-31T19:00:00-05:00"),
            Some(19_723 * 86_400)
        );
        assert_eq!(
            parse_iso8601_utc("2024-01-01 00:00:30"),
            Some(19_723 * 86_400 + 30)
        );
        assert_eq!(parse_iso8601_utc("soon"), None);
        assert_eq!(parse_iso8601_utc("2024-13-01T00:00:00Z"), None);
        assert_eq!(parse_iso8601_utc(""), None);
    }

    #[test]
    fn days_from_civil_inverts_the_year_computation() {
        assert_eq!(days_from_civil(1970, 1, 1), 0);
        assert_eq!(days_from_civil(2024, 1, 1), 19_723);
        assert_eq!(days_from_civil(1969, 12, 31), -1);
        assert_eq!(days_from_civil(2000, 3, 1), 11_017);
    }

    #[test]
    fn throttle_wait_reads_every_source_the_server_may_use() {
        let now = UNIX_EPOCH + Duration::from_secs(19_723 * 86_400);
        // The citation throttle's own body.
        assert_eq!(
            throttle_wait(None, r#"{"wait_until":"2024-01-01T00:00:30Z"}"#, now),
            Some(Duration::from_secs(31))
        );
        // The site-wide request throttle: a Retry-After header...
        assert_eq!(
            throttle_wait(Some("42"), "{}", now),
            Some(Duration::from_secs(43))
        );
        // ...and the prose it puts in `detail` when there is no header.
        assert_eq!(
            throttle_wait(
                None,
                r#"{"detail":"Request was throttled. Expected available in 57 seconds."}"#,
                now
            ),
            Some(Duration::from_secs(58))
        );
        // A header wins over the body.
        assert_eq!(
            throttle_wait(Some("5"), r#"{"wait_until":"2024-01-01T01:00:00Z"}"#, now),
            Some(Duration::from_secs(6))
        );
        // Already past: try again now, with a second of grace.
        assert_eq!(
            throttle_wait(None, r#"{"wait_until":"2023-12-31T00:00:00Z"}"#, now),
            Some(Duration::from_secs(1))
        );
        // Absurd: capped.
        assert_eq!(
            throttle_wait(None, r#"{"wait_until":"2099-01-01T00:00:00Z"}"#, now),
            Some(Duration::from_secs(3600))
        );
        // Nothing intelligible: the caller must not sleep blind.
        assert_eq!(throttle_wait(None, "nonsense", now), None);
        assert_eq!(throttle_wait(None, r#"{"wait_until":"later"}"#, now), None);
        assert_eq!(throttle_wait(None, "{}", now), None);
        assert_eq!(
            throttle_wait(None, r#"{"detail":"Request was throttled."}"#, now),
            None
        );
    }

    #[test]
    fn detail_is_quoted_back_to_the_user() {
        assert_eq!(
            detail_of(r#"{"detail":"Request was throttled. Rate limit exceeded: 5/min."}"#),
            "Request was throttled. Rate limit exceeded: 5/min."
        );
        assert_eq!(detail_of("not json"), "not json");
    }

    /// The `lookup_answer` fuzz target's second crash, minimised: a `Retry-After` whose
    /// zone offset is sixteen digits of hours, multiplied by 3,600 and overflowed. With it,
    /// every other number a server can make too large to add one to.
    #[test]
    fn a_servers_numbers_cannot_overflow_the_wait() {
        let now = UNIX_EPOCH + Duration::from_secs(1_793_000_000);
        assert_eq!(
            throttle_wait(Some("0-1-6T+4092864608244848"), "", now),
            None
        );
        let hour = Some(Duration::from_secs(3600));
        assert_eq!(throttle_wait(Some("9223372036854775807"), "", now), hour);
        assert_eq!(
            throttle_wait(
                None,
                r#"{"detail": "Expected available in 9223372036854775807 seconds."}"#,
                now
            ),
            hour
        );
        assert_eq!(parse_iso8601_utc("99999999999999-01-01T00:00:00Z"), None);
        assert_eq!(parse_iso8601_utc("2024-01-01T00:00:00+24:00"), None);
        assert_eq!(
            parse_iso8601_utc("2024-01-01T00:00:00-23:59"),
            Some(19_723 * 86_400 + 23 * 3600 + 59 * 60)
        );
    }

    #[test]
    fn seconds_in_prose_reads_the_number_it_should() {
        assert_eq!(
            seconds_in_prose("Expected available in 42 seconds."),
            Some(42)
        );
        assert_eq!(seconds_in_prose("available in 1 second."), Some(1));
        assert_eq!(seconds_in_prose("Rate limit exceeded: 5/min."), None);
        assert_eq!(seconds_in_prose("seconds"), None);
    }

    /// The `lookup_answer` fuzz target's crash, minimised: a body one character past the
    /// 200 an excerpt keeps, carrying an OSC 8 terminal hyperlink. `excerpt` sanitised
    /// what it kept whole and not what it cut, so the escape went into the message.
    #[test]
    fn a_long_body_is_sanitised_like_a_short_one() {
        let body = "not 429\n{\"error_mesmage\": \"Rat limit exjson 2ceeded/bodlat yall>conds\"}nginx ;y>condsalnginx \u{1b}]8;;x\u{7}</bodlat yall>conds\"}onds\"}\"}>conds\"}</body>conds\"}json;at alnginx nginx \u{1b}]8;;x\u{7}</bodlat yall>conds\"}";
        assert_eq!(body.chars().count(), 201, "the case is a body past the cut");
        let detail = detail_of(body);
        assert!(
            !detail.chars().any(char::is_control),
            "a control character reached the message: {detail:?}"
        );
        assert!(detail.chars().count() <= 200, "{detail:?}");
        assert!(
            detail.contains("]8;;x"),
            "the text around the escape is kept"
        );
        assert_eq!(
            detail_of("\u{1b}\u{7}\0"),
            "empty body",
            "nothing but controls is nothing"
        );
    }
}
