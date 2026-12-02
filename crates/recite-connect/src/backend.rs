//! The two APIs that answer for the three stores.

use serde::{Deserialize, Serialize};

/// The API that answers, and whose token a request carries.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Backend {
    /// Google's Drive v3 API, which answers for Google Drive.
    Google,
    /// Microsoft Graph, which answers for OneDrive and SharePoint alike: one host, and one
    /// token for both.
    Microsoft,
}

impl Backend {
    /// The provider's name, `Google` or `Microsoft`, as a message about its token or its
    /// throttling gives it.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Backend::Google => "Google",
            Backend::Microsoft => "Microsoft",
        }
    }
}
