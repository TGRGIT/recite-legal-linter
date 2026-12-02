//! The clock.
//!
//! One function, and it is here rather than in the linter because that is the whole
//! point: `SystemTime::now()` compiles for `wasm32-unknown-unknown` and panics when
//! called, so a core that can reach it is a core that can kill a browser tab. The year
//! is read once, at the edge, and passed in as a [`recite::Host`].
use std::time;
use std::time::SystemTime;

// The clock, on purpose. The allowance is the crate's, in main.rs.

/// The current year from the system clock, computed without pulling in a date library.
pub fn current_year() -> i32 {
    let secs = SystemTime::now()
        .duration_since(time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let days = secs.div_euclid(86_400);
    civil_year_from_days(days)
}

/// Howard Hinnant's `civil_from_days`, reduced to the year component.
fn civil_year_from_days(z: i64) -> i32 {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097; // [0, 146096]
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (y + i64::from(m <= 2)) as i32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn current_year_is_plausible() {
        let y = current_year();
        assert!((2020..2200).contains(&y), "computed year {y}");
    }

    #[test]
    fn civil_year_known_points() {
        assert_eq!(civil_year_from_days(0), 1970);
        assert_eq!(civil_year_from_days(19_723), 2024); // 2024-01-01
        assert_eq!(civil_year_from_days(-1), 1969);
    }
}
