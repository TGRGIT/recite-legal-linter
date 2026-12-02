//! A report paired with the linter that produced it, as the run and the lookup share it.

use recite::lint::{LintReport, Linter};

/// A report with the linter that produced it, because a lookup finding is scored under
/// the configuration that governs that file.
pub(crate) struct Linted {
    pub(crate) report: LintReport,
    pub(crate) linter: Linter,
}
