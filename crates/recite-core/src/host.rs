//! What the linter needs from the world and cannot work out for itself.

/// The facts about *now* that a run depends on.
///
/// A value, not a `trait Clock`. The distinction matters here more than it usually does:
/// `Instant` and `SystemTime` have no constructor other than `now()`, so a trait
/// returning one **compiles** for `wasm32-unknown-unknown` and then panics with
/// `unreachable executed` the first time a visitor opens the page. An `i32` cannot be
/// called. The year is constant for the length of a run, so passing it by value costs
/// nothing and removes the whole class of failure.
///
/// There is deliberately no `Default` and no fallback: a fallback would have to reach
/// `SystemTime::now()` from inside the core, which is the exact call the browser cannot
/// make. A core that wants the year gets it from here, or gets a compile error.
///
/// [`crate::lookup::Clock`] is the other half of the same idea, and is a trait rather
/// than a value because a retry has to read the time more than once.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Host {
    /// The year "in the future" is measured against. Several rules compare a decision's
    /// date with it: a citation dated after it is a typo, and a reporter series that had
    /// not begun by it is the wrong series.
    pub current_year: i32,
}

impl Host {
    /// The host, given the year it measured.
    #[must_use]
    pub fn in_year(current_year: i32) -> Host {
        Host { current_year }
    }
}
