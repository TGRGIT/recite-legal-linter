//! The source-agnostic surface: what a host asks for, and what the answers mean.

use std::collections::BTreeSet;
use std::fmt::{Display, Formatter};
use std::{error, fmt};

use serde::{Deserialize, Serialize};

use crate::entry::{Entry, Kind, Listing, Place};
use crate::locator::Locator;
use crate::request::{self, Answer, Request};
use crate::{google, microsoft, Backend, Hosts, Source};

/// Why a document is not going to be read. Each one is a sentence a reader can act on,
/// and none of them means recite crashed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "reason", rename_all = "kebab-case")]
pub enum Refusal {
    /// A spreadsheet, a deck, an image: an entry of `Kind::Other`, refused before any
    /// download is asked for.
    NotADocument {
        /// The entry's name, as its source gave it.
        name: String,
        /// What it is instead, article and all — `a Google Sheet`, `an image` — to finish
        /// the sentence `{name} is {what}`.
        what: String,
    },
    /// Larger than `[general] max_file_size`, known before a byte was downloaded.
    TooLarge {
        /// The entry's name, as its source gave it.
        name: String,
        /// The size the source declared, in bytes.
        size: u64,
        /// The limit it is over, in bytes: `Limits::max_bytes`.
        limit: u64,
    },
    /// A Google Doc past Drive's 10 MB export cap.
    ExportTooLarge {
        /// The Doc's name, filled in by the `Open` that asked for the export; empty when
        /// the refusal was read from an answer on its own.
        name: String,
    },
    /// A folder where a document was wanted, or the reverse.
    WrongKind {
        /// The entry's name, as its source gave it.
        name: String,
        /// What was wanted instead, with its article: `a document` or `a folder`.
        wanted: String,
    },
    /// The command line does not read this kind (a PDF); the browser does.
    NotReadHere {
        /// The entry's name, as its source gave it.
        name: String,
        /// The kind, without an article, as `Kind::label` names it: `PDF`.
        what: String,
    },
    /// The token was refused: expired, revoked, or wrong.
    Unauthorized,
    /// The account may not read this: a `403` that is neither a rate limit nor Drive's
    /// export cap.
    NoAccess,
    /// A `404`: nothing is at that link, or it has been moved or deleted.
    NotFound,
    /// The API asked for a pause. `wait_ms` when it said how long.
    Throttled {
        /// The pause asked for, in milliseconds, from a `Retry-After` given in seconds and
        /// capped at an hour. `None` when the answer named no pause, or named a date.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        wait_ms: Option<u64>,
    },
    /// A redirect: never followed with a credential attached.
    Redirected,
    /// Something else from the API.
    Upstream {
        /// The HTTP status code the API answered with.
        status: u16,
        /// What the error body said, in either backend's shape, or the whole body when it
        /// is not JSON: on one line, and cut to 200 characters.
        message: String,
    },
    /// An answer that could not be read.
    BadAnswer {
        /// The whole sentence the refusal shows: which answer, and what was wrong with it.
        message: String,
    },
    /// No size in advance, and the download ran past `[general] max_file_size`.
    StoppedAtLimit {
        /// The entry's name, as its source gave it.
        name: String,
        /// The limit it ran past, in bytes: `Limits::max_bytes`.
        limit: u64,
    },
    /// A folder walk reached its depth limit.
    TooDeep {
        /// `Limits::max_depth`: how many levels of folders a walk reads, the folder walked
        /// being the first.
        limit: usize,
    },
    /// A folder walk found more documents than it will lint in one run.
    TooMany {
        /// The name of the folder walked.
        name: String,
        /// The most documents a walk collects: `Limits::max_documents`.
        limit: usize,
    },
    /// A folder walk met a folder whose listing ran past its page limit. (A [`crate::List`]
    /// that does is not refused: its answer says it is `truncated`.)
    TooManyPages {
        /// `Limits::max_pages`: how many pages of one folder's listing a walk reads.
        limit: u32,
    },
    /// This deployment has the backend switched off.
    SwitchedOff {
        /// The backend whose `[connect]` switch is off, as [`crate::switched_on`] says.
        backend: Backend,
    },
}

impl Display for Refusal {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Refusal::NotADocument { name, what } => write!(
                f,
                "{name} is {what}; recite reads documents (Word, Google Docs, PDF, Markdown, text), not that"
            ),
            Refusal::TooLarge { name, size, limit } => {
                write!(f, "{name} is {size} bytes, over the {limit} byte limit; nothing was downloaded")
            }
            Refusal::ExportTooLarge { name } => write!(
                f,
                "{name} is too large for Google to export as Word (the cap is 10 MB)"
            ),
            Refusal::WrongKind { name, wanted } => write!(f, "{name} is not {wanted}"),
            Refusal::NotReadHere { name, what } => {
                write!(f, "{name} is a {what}, which the command line does not read")
            }
            Refusal::Unauthorized => write!(f, "the sign-in was refused: the token has expired or was revoked"),
            Refusal::NoAccess => write!(f, "you do not have access to this document; ask its owner to share it"),
            Refusal::NotFound => write!(f, "nothing is at that link; it may have been moved or deleted"),
            Refusal::Throttled { wait_ms: Some(ms) } => {
                write!(f, "the service asked recite to wait {} s", ms / 1000)
            }
            Refusal::Throttled { wait_ms: None } => write!(f, "the service asked recite to wait, without saying how long"),
            Refusal::Redirected => write!(f, "the service redirected the request; not following it with a credential"),
            Refusal::Upstream { status, message } => write!(f, "the service answered {status}: {message}"),
            Refusal::BadAnswer { message } => write!(f, "{message}"),
            Refusal::StoppedAtLimit { name, limit } => write!(
                f,
                "{name} is larger than the {limit} byte limit; the download was stopped"
            ),
            Refusal::TooDeep { limit } => write!(
                f,
                "folders are nested more than {limit} deep here; nothing below was read"
            ),
            Refusal::TooMany { name, limit } => write!(
                f,
                "{name} holds more than {limit} documents; lint a narrower folder"
            ),
            Refusal::TooManyPages { limit } => write!(
                f,
                "the listing runs past {limit} pages; the rest of it was not read"
            ),
            Refusal::SwitchedOff { backend } => {
                let (what, key) = match backend {
                    Backend::Google => ("Google Drive", "google"),
                    Backend::Microsoft => ("OneDrive and SharePoint", "microsoft"),
                };
                write!(
                    f,
                    "reading {what} links is switched off; set `[connect] {key} = true` in the \
                     recite.toml that governs this run to switch it on"
                )
            }
        }
    }
}

impl error::Error for Refusal {}

/// The message inside an API error body, from either backend's shape.
fn error_message(body: &str) -> String {
    let v: serde_json::Value = match serde_json::from_str(body) {
        Ok(v) => v,
        Err(_) => return truncate(body.trim()),
    };
    let m = v["error"]["message"]
        .as_str()
        .or_else(|| v["error_description"].as_str())
        .or_else(|| v["error"].as_str())
        .or_else(|| v["message"].as_str())
        .unwrap_or("");
    truncate(m)
}

fn truncate(s: &str) -> String {
    let one_line = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if one_line.chars().count() > 200 {
        one_line.chars().take(199).collect::<String>() + "\u{2026}"
    } else {
        one_line
    }
}

/// What a status code means, before the body is read as anything.
pub(crate) fn classify(answer: &Answer) -> Result<(), Refusal> {
    let body = &answer.body;
    match answer.status {
        200..=299 => Ok(()),
        300..=399 => Err(Refusal::Redirected),
        401 => Err(Refusal::Unauthorized),
        403 if body.contains("RateLimitExceeded") || body.contains("rateLimitExceeded") => {
            Err(Refusal::Throttled {
                wait_ms: request::retry_after(answer).map(|d| d.as_millis() as u64),
            })
        }
        403 if body.contains("exportSizeLimitExceeded") => Err(Refusal::ExportTooLarge {
            name: String::new(),
        }),
        403 => Err(Refusal::NoAccess),
        404 => Err(Refusal::NotFound),
        429 | 503 => Err(Refusal::Throttled {
            wait_ms: request::retry_after(answer).map(|d| d.as_millis() as u64),
        }),
        status => Err(Refusal::Upstream {
            status,
            message: error_message(body),
        }),
    }
}

/// The request that says what a link names.
pub(crate) fn metadata_request(locator: &Locator, hosts: &Hosts) -> Request {
    match locator {
        Locator::GoogleFile { id } | Locator::GoogleFolder { id } => google::metadata(id, hosts),
        Locator::MicrosoftLink { url } => microsoft::share_metadata(url, hosts),
    }
}

/// The entry a link named, from the metadata answer.
pub(crate) fn parse_metadata(locator: &Locator, answer: &Answer) -> Result<Entry, Refusal> {
    classify(answer)?;
    let v: serde_json::Value =
        serde_json::from_str(&answer.body).map_err(|e| Refusal::BadAnswer {
            message: format!("the service answered with something other than JSON: {e}"),
        })?;
    let entry = match locator.backend() {
        Backend::Google => google::parse_file(&v, &[]),
        Backend::Microsoft => microsoft::parse_item(&v, locator.source_hint()),
    }
    .map_err(|message| Refusal::BadAnswer { message })?;
    Ok(entry)
}

/// The request that fetches an entry's metadata afresh — its current revision, its
/// modified time and, for Microsoft, a new download URL — for a document opened a while
/// ago. Graph's download URL lasts about an hour and a listing's revision is whatever it
/// was when the listing was made, so neither is kept for a Refresh. Read the answer with
/// [`parse_resolved`].
pub(crate) fn refresh_request(entry: &Entry, hosts: &Hosts) -> Request {
    match entry.source.backend() {
        Backend::Google => google::metadata(&entry.id, hosts),
        Backend::Microsoft => microsoft::item_metadata(entry, hosts),
    }
}

/// The entry again, from the answer to [`refresh_request`]: the same document, now with
/// what only the item itself carries (the download URL). The path and source the
/// listing knew are kept where the item does not say.
pub(crate) fn parse_resolved(entry: &Entry, answer: &Answer) -> Result<Entry, Refusal> {
    classify(answer)?;
    let v: serde_json::Value =
        serde_json::from_str(&answer.body).map_err(|e| Refusal::BadAnswer {
            message: format!("the service answered with something other than JSON: {e}"),
        })?;
    let mut fresh = match entry.source.backend() {
        Backend::Google => google::parse_file(&v, &entry.path),
        Backend::Microsoft => microsoft::parse_item(&v, entry.source),
    }
    .map_err(|message| Refusal::BadAnswer { message })?;
    if fresh.path.is_empty() {
        fresh.path = entry.path.clone();
    }
    Ok(fresh)
}

/// The request for the document's bytes, or why there will not be one. `limit` is
/// `[general] max_file_size`; the check happens here, against the size the listing
/// gave, so nothing too large is ever downloaded. `read_pdf` is whether this host can
/// read one (the browser can; the command line cannot).
pub(crate) fn download_request(
    entry: &Entry,
    hosts: &Hosts,
    limit: u64,
    read_pdf: bool,
) -> Result<Request, Refusal> {
    match entry.kind {
        Kind::Folder => {
            return Err(Refusal::WrongKind {
                name: entry.name.clone(),
                wanted: "a document".into(),
            })
        }
        Kind::Other => {
            return Err(Refusal::NotADocument {
                name: entry.name.clone(),
                what: describe_other(&entry.mime, &entry.name),
            })
        }
        Kind::Pdf if !read_pdf => {
            return Err(Refusal::NotReadHere {
                name: entry.name.clone(),
                what: "PDF".into(),
            })
        }
        _ => {}
    }
    if let Some(size) = entry.size {
        if size > limit {
            return Err(Refusal::TooLarge {
                name: entry.name.clone(),
                size,
                limit,
            });
        }
    }
    match entry.source.backend() {
        Backend::Google => Ok(google::download(entry, hosts)),
        Backend::Microsoft => microsoft::download(entry).ok_or_else(|| Refusal::BadAnswer {
            message: format!(
                "{} carries no download URL; fetch the item first",
                entry.name
            ),
        }),
    }
}

fn describe_other(mime: &str, name: &str) -> String {
    match mime {
        "application/vnd.google-apps.spreadsheet" => "a Google Sheet".into(),
        "application/vnd.google-apps.presentation" => "a Google Slides deck".into(),
        "application/vnd.google-apps.form" => "a Google Form".into(),
        "application/vnd.google-apps.drawing" => "a Google Drawing".into(),
        m if m.starts_with("image/") => "an image".into(),
        _ => {
            let lower = name.to_ascii_lowercase();
            let ext = lower.rsplit('.').next().unwrap_or("");
            match ext {
                "xlsx" | "xlsm" | "xls" | "csv" => "a spreadsheet".into(),
                "pptx" | "ppt" => "a slide deck".into(),
                "doc" => "a legacy Word file (.doc), which recite does not read".into(),
                "" => "not a document recite reads".into(),
                e => format!("a .{e} file"),
            }
        }
    }
}

/// The backends behind a set of sources, once each.
fn backends(sources: &[Source]) -> BTreeSet<Backend> {
    sources.iter().map(|s| s.backend()).collect()
}

/// One search request per backend behind the sources asked for. Both go out at once;
/// the answers come back through [`parse_entries`] and are merged with [`merge`].
#[must_use]
pub fn search_requests(query: &str, sources: &[Source], hosts: &Hosts) -> Vec<Request> {
    let query = query.trim();
    if query.is_empty() {
        return Vec::new();
    }
    backends(sources)
        .into_iter()
        .map(|b| match b {
            Backend::Google => google::search(query, hosts),
            Backend::Microsoft => microsoft::search(query, hosts),
        })
        .collect()
}

/// The recently used documents, one request per backend.
#[must_use]
pub fn recent_requests(sources: &[Source], hosts: &Hosts) -> Vec<Request> {
    backends(sources)
        .into_iter()
        .map(|b| match b {
            Backend::Google => google::recent(hosts),
            Backend::Microsoft => microsoft::recent(hosts),
        })
        .collect()
}

/// The request that lists a place.
pub(crate) fn list_request(place: &Place, hosts: &Hosts) -> Request {
    match place {
        Place::GoogleRoot | Place::GoogleSharedDrives | Place::GoogleFolder { .. } => {
            google::list(place, hosts)
        }
        _ => microsoft::list(place, hosts),
    }
}

/// The roots of each source, as folder entries the host can list: the tree's first
/// level, and the only vocabulary the providers keep.
#[must_use]
pub fn roots(sources: &[Source]) -> Vec<Entry> {
    let root = |source: Source, id: &str, name: &str, place: Place| Entry {
        source,
        id: id.to_string(),
        drive_id: None,
        name: name.to_string(),
        path: Vec::new(),
        kind: Kind::Folder,
        mime: String::new(),
        size: None,
        modified: None,
        modified_by: None,
        web_url: None,
        revision: None,
        place: Some(place),
        google_doc: false,
        download_url: None,
    };
    let mut out = Vec::new();
    for s in Source::ALL {
        if !sources.contains(&s) {
            continue;
        }
        match s {
            Source::GoogleDrive => {
                out.push(root(s, "google:root", "My Drive", Place::GoogleRoot));
                out.push(root(
                    s,
                    "google:shared",
                    "Shared drives",
                    Place::GoogleSharedDrives,
                ));
            }
            Source::OneDrive => {
                out.push(root(s, "onedrive:root", "My files", Place::MicrosoftRoot));
                out.push(root(
                    s,
                    "onedrive:shared",
                    "Shared with me",
                    Place::MicrosoftSharedWithMe,
                ));
            }
            Source::SharePoint => {
                out.push(root(
                    s,
                    "sharepoint:sites",
                    "All sites",
                    Place::MicrosoftSites,
                ));
            }
        }
    }
    out
}

/// Read a listing, search or recent answer. `place` is what was listed, when something
/// was; `hint` is the source to assume for a Microsoft item whose drive does not say;
/// `request_url` is the URL that was asked, which Drive's next page is built from.
///
/// # Errors
///
/// The [`Refusal`] the status code means, when it is not a `2xx`; and
/// [`Refusal::BadAnswer`] when the body is not JSON, or is missing the list that a
/// listing, a search or a recent answer holds. An entry in the list that cannot be read
/// is left out rather than refused.
pub fn parse_entries(
    backend: Backend,
    hint: Source,
    place: Option<&Place>,
    request_url: &str,
    answer: &Answer,
) -> Result<Listing, Refusal> {
    classify(answer)?;
    let listing = match backend {
        Backend::Google => google::parse_listing(place, request_url, &answer.body),
        Backend::Microsoft => microsoft::parse_listing(place, hint, &answer.body),
    }
    .map_err(|message| Refusal::BadAnswer { message })?;
    // A listed folder's children inherit its path, so a row can say where it is even
    // when the backend named parents by id alone.
    Ok(listing)
}

/// Folders first, then documents, each by name — a listing's order in every source.
pub fn sort_listing(entries: &mut [Entry]) {
    entries.sort_by(|a, b| {
        let fa = a.kind == Kind::Folder;
        let fb = b.kind == Kind::Folder;
        fb.cmp(&fa)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
}

/// Search results from several sources, as one list: by how well the name matches,
/// then by when the document last changed, never grouped by source.
#[must_use]
pub fn merge(groups: Vec<Vec<Entry>>, query: &str) -> Vec<Entry> {
    let q = query.trim().to_lowercase();
    let terms: Vec<&str> = q.split_whitespace().collect();
    let mut all: Vec<(u8, Entry)> = groups
        .into_iter()
        .flatten()
        .map(|e| (score(&e.name, &q, &terms), e))
        .collect();
    all.sort_by(|(sa, a), (sb, b)| {
        sb.cmp(sa)
            .then_with(|| b.modified.cmp(&a.modified))
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    all.into_iter().map(|(_, e)| e).collect()
}

fn score(name: &str, q: &str, terms: &[&str]) -> u8 {
    if terms.is_empty() {
        return 0;
    }
    let n = name.to_lowercase();
    let stem = n.rsplit_once('.').map(|(s, _)| s).unwrap_or(&n);
    let all = terms.iter().all(|t| n.contains(t));
    if stem == q {
        4
    } else if all && n.starts_with(terms[0]) {
        3
    } else if all {
        2
    } else if terms.iter().any(|t| n.contains(t)) {
        1
    } else {
        0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn doc(source: Source, name: &str, modified: &str, size: Option<u64>) -> Entry {
        Entry {
            source,
            id: name.to_string(),
            drive_id: Some("d".into()),
            name: name.to_string(),
            path: Vec::new(),
            kind: Kind::Docx,
            mime: String::new(),
            size,
            modified: Some(modified.to_string()),
            modified_by: None,
            web_url: None,
            revision: None,
            place: None,
            google_doc: false,
            download_url: Some("https://contoso.sharepoint.com/dl?tempauth=1".into()),
        }
    }

    #[test]
    fn status_codes_become_refusals_a_reader_can_act_on() {
        let a = |status, body: &str| Answer {
            status,
            body: body.into(),
            ..Answer::default()
        };
        assert_eq!(classify(&a(200, "")), Ok(()));
        assert_eq!(classify(&a(401, "")), Err(Refusal::Unauthorized));
        assert_eq!(
            classify(&a(
                403,
                r#"{"error":{"message":"The user does not have sufficient permissions"}}"#
            )),
            Err(Refusal::NoAccess)
        );
        assert_eq!(
            classify(&a(
                403,
                r#"{"error":{"errors":[{"reason":"userRateLimitExceeded"}]}}"#
            )),
            Err(Refusal::Throttled { wait_ms: None })
        );
        assert_eq!(classify(&a(404, "")), Err(Refusal::NotFound));
        assert_eq!(classify(&a(302, "")), Err(Refusal::Redirected));
        let mut t = a(429, "");
        t.retry_after = Some("12".into());
        assert_eq!(
            classify(&t),
            Err(Refusal::Throttled {
                wait_ms: Some(12_000)
            })
        );
        assert_eq!(
            classify(&a(
                500,
                r#"{"error":{"code":"generalException","message":"General exception while processing"}}"#
            )),
            Err(Refusal::Upstream {
                status: 500,
                message: "General exception while processing".into()
            })
        );
        assert!(Refusal::NoAccess.to_string().contains("ask its owner"));
    }

    #[test]
    fn a_download_is_refused_before_a_byte_moves() {
        let hosts = Hosts::default();
        let big = doc(Source::SharePoint, "Exhibit binder.pdf", "", Some(91 << 20));
        let mut big = big;
        big.kind = Kind::Pdf;
        assert!(matches!(
            download_request(&big, &hosts, 64 << 20, true),
            Err(Refusal::TooLarge { size, .. }) if size == 91 << 20
        ));
        assert!(matches!(
            download_request(&big, &hosts, 128 << 20, false),
            Err(Refusal::NotReadHere { .. })
        ));
        assert!(download_request(&big, &hosts, 128 << 20, true).is_ok());

        let mut sheet = doc(Source::GoogleDrive, "Damages model", "", None);
        sheet.kind = Kind::Other;
        sheet.mime = "application/vnd.google-apps.spreadsheet".into();
        assert_eq!(
            download_request(&sheet, &hosts, u64::MAX, true),
            Err(Refusal::NotADocument {
                name: "Damages model".into(),
                what: "a Google Sheet".into()
            })
        );
        let mut folder = doc(Source::OneDrive, "Filed", "", None);
        folder.kind = Kind::Folder;
        assert!(matches!(
            download_request(&folder, &hosts, u64::MAX, true),
            Err(Refusal::WrongKind { .. })
        ));

        // A Microsoft listing row has no download URL yet: it cannot be downloaded as is.
        let mut row = doc(Source::OneDrive, "Reply.docx", "", Some(10));
        row.download_url = None;
        assert!(download_request(&row, &hosts, u64::MAX, true).is_err());
        let ready = doc(Source::OneDrive, "Reply.docx", "", Some(10));
        assert!(
            !download_request(&ready, &hosts, u64::MAX, true)
                .unwrap()
                .bearer
        );
        let g = doc(Source::GoogleDrive, "Brief.docx", "", Some(10));
        // A refresh always goes back to the source, whatever the entry already holds.
        assert!(refresh_request(&g, &hosts)
            .url
            .contains("/drive/v3/files/Brief.docx?fields="));
        assert!(refresh_request(&ready, &hosts)
            .url
            .ends_with("/drives/d/items/Reply.docx"));
        assert!(download_request(&g, &hosts, u64::MAX, true).unwrap().bearer);
    }

    #[test]
    fn one_request_per_backend_and_roots_per_source() {
        let hosts = Hosts::default();
        let all = search_requests("motion", &Source::ALL, &hosts);
        assert_eq!(
            all.len(),
            2,
            "OneDrive and SharePoint share one Graph request"
        );
        assert_eq!(
            search_requests("motion", &[Source::OneDrive, Source::SharePoint], &hosts).len(),
            1
        );
        assert!(search_requests("   ", &Source::ALL, &hosts).is_empty());
        assert_eq!(recent_requests(&[Source::GoogleDrive], &hosts).len(), 1);
        let r = roots(&Source::ALL);
        assert_eq!(r.len(), 5);
        assert!(r
            .iter()
            .all(|e| e.kind == Kind::Folder && e.place.is_some()));
        assert_eq!(roots(&[Source::SharePoint])[0].name, "All sites");
    }

    #[test]
    fn merged_results_rank_by_match_then_recency_across_sources() {
        let g = vec![
            doc(
                Source::GoogleDrive,
                "Motion to Dismiss — Draft 3",
                "2026-09-09T10:00:00.000Z",
                None,
            ),
            doc(
                Source::GoogleDrive,
                "Memo — dismissal standard",
                "2026-08-28T10:00:00.000Z",
                None,
            ),
            doc(
                Source::GoogleDrive,
                "Motion to Dismiss",
                "2026-09-01T10:00:00.000Z",
                None,
            ),
        ];
        let m = vec![
            doc(
                Source::SharePoint,
                "Motion to Dismiss — Reply.docx",
                "2026-09-22T17:41:03Z",
                None,
            ),
            doc(
                Source::OneDrive,
                "Opposition to Motion to Dismiss.docx",
                "2026-09-21T09:00:00Z",
                None,
            ),
        ];
        let names: Vec<String> = merge(vec![g, m], "motion dismiss")
            .into_iter()
            .map(|e| e.name)
            .collect();
        assert_eq!(
            names,
            vec![
                "Motion to Dismiss — Reply.docx", // every word, leads with the first; newest
                "Motion to Dismiss — Draft 3",    // the same, older
                "Motion to Dismiss",              // the same, oldest
                "Opposition to Motion to Dismiss.docx", // every word, but not leading with it
                "Memo — dismissal standard",      // one word
            ]
        );
        // Sources interleave: a SharePoint file sits between two Google ones above.
        let mut listing = vec![
            doc(Source::OneDrive, "b.docx", "", None),
            doc(Source::OneDrive, "Zeta", "", None),
            doc(Source::OneDrive, "a.docx", "", None),
        ];
        listing[1].kind = Kind::Folder;
        sort_listing(&mut listing);
        let names: Vec<&str> = listing.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, vec!["Zeta", "a.docx", "b.docx"]);
    }

    #[test]
    fn a_link_is_read_through_its_backend() {
        let hosts = Hosts::default();
        let loc = Locator::parse("https://drive.google.com/file/d/1234567890abc/view").unwrap();
        assert!(metadata_request(&loc, &hosts)
            .url
            .contains("/files/1234567890abc?"));
        let e = parse_metadata(
            &loc,
            &Answer::ok(r#"{"id":"1234567890abc","name":"Brief.docx","mimeType":"application/vnd.openxmlformats-officedocument.wordprocessingml.document","size":"4096"}"#),
        )
        .unwrap();
        assert_eq!((e.kind, e.size), (Kind::Docx, Some(4096)));
        assert_eq!(
            parse_metadata(
                &loc,
                &Answer {
                    status: 404,
                    ..Answer::default()
                }
            ),
            Err(Refusal::NotFound)
        );
        assert!(matches!(
            parse_metadata(&loc, &Answer::ok("<html>")),
            Err(Refusal::BadAnswer { .. })
        ));
        let ms = Locator::parse("https://contoso-my.sharepoint.com/personal/a/Documents/x.docx")
            .unwrap();
        let e = parse_metadata(
            &ms,
            &Answer::ok(
                r#"{"id":"1","name":"x.docx","file":{},"parentReference":{"driveId":"d"}}"#,
            ),
        )
        .unwrap();
        assert_eq!(
            e.source,
            Source::OneDrive,
            "the hint stands when the drive does not say"
        );
    }
}
