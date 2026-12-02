//! Which document a pasted link names.

use serde::{Deserialize, Serialize};

use crate::{Backend, Source};

/// A link, understood.
///
/// Google links carry the file or folder id in the path, so it is read out here.
/// Microsoft links come in too many shapes to read — a sharing short link, a `:w:/r/`
/// link, a personal-site path — and Graph resolves any of them from the URL itself, so
/// the URL is kept whole.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum Locator {
    /// A file in Google Docs or Drive: any `docs.google.com` link with `/d/<id>` in it,
    /// whatever the file turns out to be, Drive's `/file/d/<id>`, and its `/open` and
    /// `/uc` links with an `id=` in the query.
    GoogleFile {
        /// The file's Drive id, read out of the link.
        id: String,
    },
    /// A Drive folder link, `/folders/<id>`, which may be a shared drive's root.
    GoogleFolder {
        /// The folder's Drive id, read out of the link.
        id: String,
    },
    /// A OneDrive or SharePoint link of any shape, for Graph to resolve.
    MicrosoftLink {
        /// The link as it was pasted, less the whitespace around it: Graph is given the
        /// whole of it, query and all.
        url: String,
    },
}

impl Locator {
    /// Read a link. `None` for anything that is not a Google Drive, Google Docs,
    /// OneDrive or SharePoint URL — which is how a caller tells a search query from a
    /// pasted link.
    #[must_use]
    pub fn parse(text: &str) -> Option<Locator> {
        let text = text.trim();
        let rest = text
            .strip_prefix("https://")
            .or_else(|| text.strip_prefix("http://"))?;
        let (host, path) = match rest.find('/') {
            Some(i) => (&rest[..i], &rest[i..]),
            None => (rest, "/"),
        };
        let host = host.to_ascii_lowercase();
        let host = host.split('@').next_back().unwrap_or(&host).to_string();
        let path_only = path.split(['?', '#']).next().unwrap_or(path);
        let query = path
            .split_once('?')
            .map(|(_, q)| q.split('#').next().unwrap_or(q));

        if host == "docs.google.com" {
            // /document/d/<id>/edit, /spreadsheets/d/<id>/…: the kind is settled later
            // by the file's MIME type, so a spreadsheet is refused as one rather than
            // being unrecognised here.
            return google_id_after(path_only, "/d/").map(|id| Locator::GoogleFile { id });
        }
        if host == "drive.google.com" {
            if let Some(id) = google_id_after(path_only, "/folders/") {
                return Some(Locator::GoogleFolder { id });
            }
            if let Some(id) = google_id_after(path_only, "/file/d/") {
                return Some(Locator::GoogleFile { id });
            }
            if path_only == "/open" || path_only == "/uc" {
                let id = query
                    .and_then(|q| q.split('&').find_map(|kv| kv.strip_prefix("id=")))
                    .filter(|id| is_google_id(id))?;
                return Some(Locator::GoogleFile { id: id.to_string() });
            }
            return None;
        }
        if is_microsoft_host(&host) {
            return Some(Locator::MicrosoftLink {
                url: text.to_string(),
            });
        }
        None
    }

    /// The backend that answers for the link, and so whose token reading it takes.
    #[must_use]
    pub fn backend(&self) -> Backend {
        match self {
            Locator::GoogleFile { .. } | Locator::GoogleFolder { .. } => Backend::Google,
            Locator::MicrosoftLink { .. } => Backend::Microsoft,
        }
    }

    /// The source a link most likely names. A Microsoft item's real source is settled
    /// by the answer (`driveType`); this is the guess to show while it is in flight.
    #[must_use]
    pub fn source_hint(&self) -> Source {
        match self {
            Locator::GoogleFile { .. } | Locator::GoogleFolder { .. } => Source::GoogleDrive,
            Locator::MicrosoftLink { url } => {
                let lower = url.to_ascii_lowercase();
                if lower.contains("-my.sharepoint.")
                    || lower.contains("1drv.ms")
                    || lower.contains("onedrive.live.com")
                {
                    Source::OneDrive
                } else {
                    Source::SharePoint
                }
            }
        }
    }

    /// Whether a link names something to list rather than something to open. A
    /// Microsoft link cannot say until Graph answers.
    #[must_use]
    pub fn is_folder(&self) -> Option<bool> {
        match self {
            Locator::GoogleFile { .. } => Some(false),
            Locator::GoogleFolder { .. } => Some(true),
            Locator::MicrosoftLink { .. } => None,
        }
    }
}

fn google_id_after(path: &str, marker: &str) -> Option<String> {
    let i = path.find(marker)? + marker.len();
    let id: String = path[i..]
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .collect();
    is_google_id(&id).then_some(id)
}

fn is_google_id(id: &str) -> bool {
    id.len() >= 10
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

fn is_microsoft_host(host: &str) -> bool {
    host == "1drv.ms"
        || host == "onedrive.live.com"
        || host.ends_with(".sharepoint.com")
        || host.ends_with(".sharepoint.us")
        || host.ends_with(".sharepoint.de")
        || host.ends_with(".sharepoint.cn")
        || host.ends_with(".sharepoint-df.com")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn google_links_in_their_shapes() {
        let id = "1Kx9AbCdEfGhIjKlMnOpQrStUvWxYz0123456789";
        for url in [
            format!("https://docs.google.com/document/d/{id}/edit?usp=sharing"),
            format!("https://docs.google.com/document/u/0/d/{id}/edit#heading=h.1"),
            format!("https://docs.google.com/spreadsheets/d/{id}/edit"),
            format!("https://drive.google.com/file/d/{id}/view?usp=drive_link"),
            format!("https://drive.google.com/open?id={id}"),
            format!("  https://drive.google.com/uc?export=download&id={id}  "),
        ] {
            assert_eq!(
                Locator::parse(&url),
                Some(Locator::GoogleFile { id: id.to_string() }),
                "{url}"
            );
        }
        assert_eq!(
            Locator::parse(&format!("https://drive.google.com/drive/u/1/folders/{id}")),
            Some(Locator::GoogleFolder { id: id.to_string() })
        );
        assert_eq!(
            Locator::parse(&format!(
                "https://drive.google.com/drive/folders/{id}?usp=sharing"
            )),
            Some(Locator::GoogleFolder { id: id.to_string() })
        );
        assert_eq!(
            Locator::parse("https://drive.google.com/drive/my-drive"),
            None
        );
        assert_eq!(
            Locator::parse("https://docs.google.com/document/d/short/edit"),
            None
        );
    }

    #[test]
    fn microsoft_links_are_kept_whole() {
        for url in [
            "https://contoso.sharepoint.com/:w:/r/sites/Litigation/Shared%20Documents/Matter%20123/Brief.docx?d=w1&csf=1",
            "https://contoso-my.sharepoint.com/personal/ana_firm_example/Documents/Reply.docx",
            "https://1drv.ms/w/s!AbCdEf",
            "https://contoso.sharepoint.us/sites/Appeals/Shared%20Documents/x.docx",
        ] {
            assert_eq!(
                Locator::parse(url),
                Some(Locator::MicrosoftLink {
                    url: url.to_string()
                }),
                "{url}"
            );
        }
        assert_eq!(
            Locator::parse("https://contoso-my.sharepoint.com/personal/a/Documents/x.docx")
                .unwrap()
                .source_hint(),
            Source::OneDrive
        );
        assert_eq!(
            Locator::parse("https://contoso.sharepoint.com/sites/L/x.docx")
                .unwrap()
                .source_hint(),
            Source::SharePoint
        );
    }

    #[test]
    fn prose_and_other_sites_are_not_links() {
        for text in [
            "motion dismiss",
            "https://example.com/docs.google.com/document/d/1234567890abc/edit",
            "https://evil.example/?u=https://contoso.sharepoint.com/x",
            "docs.google.com/document/d/1234567890abc/edit",
            "https://notsharepoint.com/sites/x",
        ] {
            assert_eq!(Locator::parse(text), None, "{text:?}");
        }
        // A userinfo trick does not make another host Google's.
        assert_eq!(
            Locator::parse("https://docs.google.com@evil.example/document/d/1234567890abc/edit"),
            None
        );
    }
}
