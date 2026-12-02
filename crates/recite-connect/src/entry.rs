//! One shape for everything a source holds.

use serde::{Deserialize, Serialize};

use recite::source::SourceFormat;
use recite::Provenance;

use crate::{Request, Source};

/// What an entry is, as far as recite is concerned.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Kind {
    /// A Word document, `.docx` or the macro-enabled `.docm`, or a Google Doc, which is
    /// exported as one.
    Docx,
    /// A PDF: read by the browser's separate PDF module, and refused by the command line.
    Pdf,
    /// Markdown, `.md` or `.markdown`.
    Markdown,
    /// Plain text, `.txt` or `.text`.
    PlainText,
    /// Something listed rather than read: a folder, or a root, shared drive, site or
    /// library that stands for one.
    Folder,
    /// A spreadsheet, a deck, an image: real, listed, and not something recite reads.
    Other,
}

impl Kind {
    /// The reader in the core that takes this kind, if one does. A PDF has none: it is
    /// read by the browser's separate module, and not by the command line at all.
    #[must_use]
    pub fn source_format(self) -> Option<SourceFormat> {
        match self {
            Kind::Docx => Some(SourceFormat::Docx),
            Kind::Markdown => Some(SourceFormat::Markdown),
            Kind::PlainText => Some(SourceFormat::PlainText),
            Kind::Pdf | Kind::Folder | Kind::Other => None,
        }
    }

    /// Something recite, in one host or the other, can lint.
    #[must_use]
    pub fn is_document(self) -> bool {
        matches!(
            self,
            Kind::Docx | Kind::Pdf | Kind::Markdown | Kind::PlainText
        )
    }

    /// Whether a host reads this kind: every document, less a PDF where there is no PDF
    /// reader. A folder walk collects exactly these.
    #[must_use]
    pub fn read_by(self, read_pdf: bool) -> bool {
        self.source_format().is_some() || (read_pdf && self == Kind::Pdf)
    }

    /// The extension a file of this kind is named with.
    #[must_use]
    pub fn extension(self) -> Option<&'static str> {
        match self {
            Kind::Docx => Some("docx"),
            Kind::Pdf => Some("pdf"),
            Kind::Markdown => Some("md"),
            Kind::PlainText => Some("txt"),
            Kind::Folder | Kind::Other => None,
        }
    }

    /// The kind's short name, as a listing or a refusal shows it: `Word`, `PDF`,
    /// `Markdown`, `Text`, `Folder` or `Other`.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Kind::Docx => "Word",
            Kind::Pdf => "PDF",
            Kind::Markdown => "Markdown",
            Kind::PlainText => "Text",
            Kind::Folder => "Folder",
            Kind::Other => "Other",
        }
    }
}

/// Something that can be listed: a folder, a root, or the places a source keeps its
/// roots. The host holds these opaquely and hands one back to a [`crate::List`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum Place {
    /// My Drive.
    GoogleRoot,
    /// The shared drives the account can see, each listed as a folder.
    GoogleSharedDrives,
    /// A folder, or a shared drive's root — Drive treats the drive id as one.
    GoogleFolder {
        /// The folder's Drive id, or the shared drive's.
        id: String,
    },
    /// OneDrive: my files.
    MicrosoftRoot,
    /// OneDrive: shared with me.
    MicrosoftSharedWithMe,
    /// The SharePoint sites the account can see, each listed as a folder.
    MicrosoftSites,
    /// A site's document libraries, each listed as a folder.
    MicrosoftSiteDrives {
        /// The site's id, as Graph's list of sites gives it.
        site_id: String,
    },
    /// A library's root.
    MicrosoftDriveRoot {
        /// The library's drive id.
        drive_id: String,
    },
    /// A folder in a drive.
    MicrosoftFolder {
        /// The drive the folder is in.
        drive_id: String,
        /// The folder's item id within that drive.
        item_id: String,
    },
}

/// A document, a folder, or something else, from any source.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    /// Which source it is in. For a Microsoft item the answer's drive type decides, and
    /// the source the request was made for stands where the answer does not say.
    pub source: Source,
    /// The backend's id for it: a Drive file id or a Graph item id, or the site's or the
    /// drive's for an entry that stands for one. A root has a fixed id of recite's own,
    /// such as `google:root`.
    pub id: String,
    /// The drive the item is in, where the backend has the notion.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub drive_id: Option<String>,
    /// The name the source shows. A Google Doc's has no extension, which
    /// [`Entry::file_name`] supplies.
    pub name: String,
    /// The folders above it, top first, as far as the answer said. Often empty for a
    /// search result: Drive names parents by id only.
    #[serde(default)]
    pub path: Vec<String>,
    /// What it is, from its MIME type, or from its name's extension where the type does
    /// not say.
    pub kind: Kind,
    /// The MIME type as the backend gave it; empty where it gave none, as for a Graph
    /// folder or a root.
    #[serde(default)]
    pub mime: String,
    /// The size in bytes, as the backend declared it; `None` where it does not say, as
    /// Drive does not for a Google Doc. A declared size is checked against the limit
    /// before anything is downloaded.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<u64>,
    /// RFC 3339, as the backend gave it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub modified: Option<String>,
    /// The display name of whoever changed it last, where the backend says.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub modified_by: Option<String>,
    /// A link that opens it in the provider's own interface — Drive's `webViewLink`,
    /// Graph's `webUrl` — and the link a report's provenance carries.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub web_url: Option<String>,
    /// The revision, as the backend identifies one: Drive's `headRevisionId`, Graph's
    /// `cTag`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub revision: Option<String>,
    /// How to list this, when it is a folder or stands for one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub place: Option<Place>,
    /// A native Google Doc, which is exported as Word rather than downloaded.
    #[serde(default)]
    pub google_doc: bool,
    /// Graph's pre-authenticated download URL, good for about an hour and carrying no
    /// token. Present after the item itself has been fetched, not from a listing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub download_url: Option<String>,
}

impl Entry {
    /// Can recite, in some host, read this?
    #[must_use]
    pub fn readable(&self) -> bool {
        self.kind.is_document()
    }

    /// The name to lint under: the entry's own, given the extension its kind needs
    /// when it has none — a Google Doc called *Motion to Dismiss* is
    /// `Motion to Dismiss.docx` once exported.
    #[must_use]
    pub fn file_name(&self) -> String {
        let Some(ext) = self.kind.extension() else {
            return self.name.clone();
        };
        let lower = self.name.to_ascii_lowercase();
        let already = match self.kind {
            Kind::Docx => lower.ends_with(".docx") || lower.ends_with(".docm"),
            Kind::Pdf => lower.ends_with(".pdf"),
            Kind::Markdown => lower.ends_with(".md") || lower.ends_with(".markdown"),
            Kind::PlainText => lower.ends_with(".txt") || lower.ends_with(".text"),
            Kind::Folder | Kind::Other => true,
        };
        if already {
            self.name.clone()
        } else {
            format!("{}.{ext}", self.name)
        }
    }

    /// `Litigation/Matter 123/Brief.docx`, or just the file name when the path is not
    /// known. A report's `path`, for a remote document.
    #[must_use]
    pub fn display_path(&self) -> String {
        let mut parts: Vec<String> = self.path.clone();
        parts.push(self.file_name());
        parts.join("/")
    }
}

impl Entry {
    /// Where a report says this document came from. `fetched_at` is the host's: this
    /// crate has no clock.
    #[must_use]
    pub fn provenance(&self, fetched_at: Option<String>) -> Provenance {
        Provenance {
            origin: self.source.origin().to_string(),
            url: self.web_url.clone(),
            revision: self.revision.clone(),
            modified: self.modified.clone(),
            fetched_at,
        }
    }
}

/// What a listing or a search answered: the entries, and how to ask for the next page.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Listing {
    /// This page's entries, in the order the backend gave them. Anything in the answer
    /// that could not be read as an entry is left out.
    pub entries: Vec<Entry>,
    /// The request for the next page; `None` on the last. A Microsoft search answers in
    /// one page.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next: Option<Request>,
}

/// What a MIME type and a name say the thing is.
pub(crate) fn kind_of(mime: &str, name: &str, is_folder: bool) -> (Kind, bool) {
    if is_folder || mime == "application/vnd.google-apps.folder" {
        return (Kind::Folder, false);
    }
    match mime {
        "application/vnd.google-apps.document" => return (Kind::Docx, true),
        "application/vnd.openxmlformats-officedocument.wordprocessingml.document"
        | "application/vnd.ms-word.document.macroenabled.12"
        | "application/vnd.ms-word.document.macroEnabled.12" => return (Kind::Docx, false),
        "application/pdf" => return (Kind::Pdf, false),
        "text/markdown" | "text/x-markdown" => return (Kind::Markdown, false),
        "text/plain" => return (Kind::PlainText, false),
        m if m.starts_with("application/vnd.google-apps.") => return (Kind::Other, false),
        _ => {}
    }
    let lower = name.to_ascii_lowercase();
    let ext = lower.rsplit('.').next().unwrap_or("");
    let kind = match ext {
        "docx" | "docm" => Kind::Docx,
        "pdf" => Kind::Pdf,
        "md" | "markdown" => Kind::Markdown,
        "txt" | "text" => Kind::PlainText,
        _ => Kind::Other,
    };
    (kind, false)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(name: &str, kind: Kind, google_doc: bool) -> Entry {
        Entry {
            source: Source::GoogleDrive,
            id: "x".into(),
            drive_id: None,
            name: name.into(),
            path: vec!["Litigation".into(), "Matter 123".into()],
            kind,
            mime: String::new(),
            size: None,
            modified: None,
            modified_by: None,
            web_url: None,
            revision: None,
            place: None,
            google_doc,
            download_url: None,
        }
    }

    #[test]
    fn a_google_doc_is_named_as_the_word_file_it_becomes() {
        let e = entry("Motion to Dismiss", Kind::Docx, true);
        assert_eq!(e.file_name(), "Motion to Dismiss.docx");
        assert_eq!(
            e.display_path(),
            "Litigation/Matter 123/Motion to Dismiss.docx"
        );
        assert_eq!(
            entry("Brief.DOCX", Kind::Docx, false).file_name(),
            "Brief.DOCX"
        );
        assert_eq!(
            entry("notes", Kind::Markdown, false).file_name(),
            "notes.md"
        );
        assert_eq!(entry("Damages", Kind::Other, false).file_name(), "Damages");
    }

    #[test]
    fn kinds_from_mime_then_extension() {
        assert_eq!(
            kind_of("application/vnd.google-apps.document", "x", false),
            (Kind::Docx, true)
        );
        assert_eq!(
            kind_of("application/vnd.google-apps.spreadsheet", "x", false),
            (Kind::Other, false)
        );
        assert_eq!(
            kind_of("application/vnd.google-apps.folder", "x", false),
            (Kind::Folder, false)
        );
        assert_eq!(kind_of("", "Reply.docx", false), (Kind::Docx, false));
        assert_eq!(
            kind_of("application/octet-stream", "order.PDF", false),
            (Kind::Pdf, false)
        );
        assert_eq!(kind_of("", "Exhibits", true), (Kind::Folder, false));
        assert_eq!(kind_of("", "model.xlsx", false), (Kind::Other, false));
        assert!(Kind::Pdf.is_document() && Kind::Pdf.source_format().is_none());
    }
}
