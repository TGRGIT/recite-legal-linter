//! What a rule reports, before the configuration gives it a severity.

use std::ops::Range;

/// A finding, before severity and rule-number resolution.
pub struct Finding {
    /// The id of the rule reporting it, one of the constants in [`super::ids`]. The
    /// configuration looks its severity and manual rule number up by this.
    pub rule: &'static str,
    /// The block it is in, an index into [`crate::source::Document::blocks`].
    pub block: usize,
    /// The span it points at, as a byte range into that block's normalised text. A
    /// `suggestion` replaces exactly this span.
    pub range: Range<usize>,
    /// One line saying what is wrong, specific to this occurrence.
    pub message: String,
    /// The text that should replace `range`, where one can be derived mechanically. The
    /// empty string asks for the span to be deleted.
    pub suggestion: Option<String>,
    /// Lines of further context, shown under the message in the order they were added.
    pub notes: Vec<String>,
}

impl Finding {
    /// A finding under `rule` that bytes `range` of block `block` are wrong, as `message`
    /// says, with no suggestion and no notes yet.
    pub fn new(
        rule: &'static str,
        block: usize,
        range: Range<usize>,
        message: impl Into<String>,
    ) -> Finding {
        Finding {
            rule,
            block,
            range,
            message: message.into(),
            suggestion: None,
            notes: Vec::new(),
        }
    }

    /// The same finding, with `s` as the replacement for its range. The empty string asks
    /// for the span to be deleted, and [`crate::apply`] closes up the gap that leaves.
    #[must_use]
    pub fn suggest(mut self, s: impl Into<String>) -> Finding {
        self.suggestion = Some(s.into());
        self
    }

    /// The same finding, with `s` added after its other notes.
    #[must_use]
    pub fn note(mut self, s: impl Into<String>) -> Finding {
        self.notes.push(s.into());
        self
    }
}
