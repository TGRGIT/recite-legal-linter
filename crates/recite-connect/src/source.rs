//! The three stores a reader can open a document from.

use serde::{Deserialize, Serialize};

use crate::backend::Backend;

/// Where a document lives, as the reader thinks of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Source {
    /// Google Drive: My Drive and the shared drives the account can see, Google Docs
    /// included.
    #[serde(rename = "google-drive")]
    GoogleDrive,
    /// OneDrive, personal or for business: the account's own files, and the files shared
    /// with it.
    // Not kebab-case, which would split the brand names: these are the ids the page and
    // the provenance use, and `Source::origin` spells them the same way.
    #[serde(rename = "onedrive")]
    OneDrive,
    /// SharePoint: the document libraries of the sites the account can see. Graph answers
    /// for it as it does for OneDrive, and the drive an item sits in says which it is.
    #[serde(rename = "sharepoint")]
    SharePoint,
}

impl Source {
    /// Every source, in the order [`crate::roots`] gives their roots.
    pub const ALL: [Source; 3] = [Source::GoogleDrive, Source::OneDrive, Source::SharePoint];

    /// Which API answers for this source.
    #[must_use]
    pub fn backend(self) -> Backend {
        match self {
            Source::GoogleDrive => Backend::Google,
            Source::OneDrive | Source::SharePoint => Backend::Microsoft,
        }
    }

    /// The source's name as a reader knows it, for a heading or a sentence:
    /// `Google Drive`, `OneDrive` or `SharePoint`.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Source::GoogleDrive => "Google Drive",
            Source::OneDrive => "OneDrive",
            Source::SharePoint => "SharePoint",
        }
    }

    /// The short name a report's provenance carries.
    #[must_use]
    pub fn origin(self) -> &'static str {
        match self {
            Source::GoogleDrive => "google-drive",
            Source::OneDrive => "onedrive",
            Source::SharePoint => "sharepoint",
        }
    }
}
