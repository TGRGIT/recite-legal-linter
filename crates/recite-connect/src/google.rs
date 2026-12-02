//! Google Drive, through the Drive v3 API.

use serde_json::Value;

use crate::entry::{self, Entry, Kind, Listing, Place};
use crate::{request, Backend, Hosts, Request, Source};

const FILE_FIELDS: &str =
    "id,name,mimeType,size,modifiedTime,lastModifyingUser(displayName),webViewLink,headRevisionId,version,driveId,parents";

const WORD_MIME: &str = "application/vnd.openxmlformats-officedocument.wordprocessingml.document";

/// The MIME types recite reads, as a Drive query clause.
fn readable_clause() -> String {
    [
        "application/vnd.google-apps.document",
        WORD_MIME,
        "application/vnd.ms-word.document.macroenabled.12",
        "application/pdf",
        "text/markdown",
        "text/plain",
    ]
    .iter()
    .map(|m| format!("mimeType = '{m}'"))
    .collect::<Vec<_>>()
    .join(" or ")
}

fn files_url(
    hosts: &Hosts,
    q: &str,
    order: &str,
    page_size: u32,
    page_token: Option<&str>,
) -> String {
    let mut url = format!(
        "{}/drive/v3/files?q={}&fields={}&supportsAllDrives=true&includeItemsFromAllDrives=true&corpora=allDrives&pageSize={page_size}",
        hosts.google_api,
        request::percent_encode(q),
        request::percent_encode(&format!("nextPageToken,files({FILE_FIELDS})")),
    );
    if !order.is_empty() {
        url.push_str("&orderBy=");
        url.push_str(&request::percent_encode(order));
    }
    if let Some(t) = page_token {
        url.push_str("&pageToken=");
        url.push_str(&request::percent_encode(t));
    }
    url
}

/// A Drive query string literal: `'` and `\` escaped.
fn q_literal(s: &str) -> String {
    s.replace('\\', "\\\\").replace('\'', "\\'")
}

pub(crate) fn metadata(id: &str, hosts: &Hosts) -> Request {
    Request::get(
        Backend::Google,
        format!(
            "{}/drive/v3/files/{}?fields={}&supportsAllDrives=true",
            hosts.google_api,
            request::percent_encode(id),
            request::percent_encode(FILE_FIELDS)
        ),
    )
}

pub(crate) fn download(entry: &Entry, hosts: &Hosts) -> Request {
    let url = if entry.google_doc {
        format!(
            "{}/drive/v3/files/{}/export?mimeType={}",
            hosts.google_api,
            request::percent_encode(&entry.id),
            request::percent_encode(WORD_MIME)
        )
    } else {
        format!(
            "{}/drive/v3/files/{}?alt=media&supportsAllDrives=true",
            hosts.google_api,
            request::percent_encode(&entry.id)
        )
    };
    Request::download(Backend::Google, url, /* bearer= */ true)
}

pub(crate) fn search(query: &str, hosts: &Hosts) -> Request {
    let q = format!(
        "fullText contains '{}' and trashed = false and ({})",
        q_literal(query),
        readable_clause()
    );
    // No `orderBy`: Drive refuses to sort a query with a `fullText` term ("Sorting is not
    // supported for queries with fullText terms") and answers 400. `merge` ranks the
    // results across every source anyway.
    Request::get(Backend::Google, files_url(hosts, &q, "", 25, None))
}

pub(crate) fn recent(hosts: &Hosts) -> Request {
    let q = format!("trashed = false and ({})", readable_clause());
    Request::get(
        Backend::Google,
        files_url(hosts, &q, "viewedByMeTime desc", 15, None),
    )
}

pub(crate) fn list(place: &Place, hosts: &Hosts) -> Request {
    match place {
        Place::GoogleSharedDrives => Request::get(
            Backend::Google,
            format!(
                "{}/drive/v3/drives?pageSize=100&fields=nextPageToken,drives(id,name)",
                hosts.google_api
            ),
        ),
        Place::GoogleRoot => {
            let q = "'root' in parents and trashed = false";
            Request::get(
                Backend::Google,
                files_url(hosts, q, "folder,name", 100, None),
            )
        }
        Place::GoogleFolder { id } => {
            let q = format!("'{}' in parents and trashed = false", q_literal(id));
            Request::get(
                Backend::Google,
                files_url(hosts, &q, "folder,name", 100, None),
            )
        }
        _ => unreachable!("a Microsoft place is never listed through Drive"),
    }
}

/// The same request for the next page.
fn next_page(request_url: &str, token: &str) -> Request {
    let base = request_url
        .split("&pageToken=")
        .next()
        .unwrap_or(request_url);
    Request::get(
        Backend::Google,
        format!("{base}&pageToken={}", request::percent_encode(token)),
    )
}

pub(crate) fn parse_file(v: &Value, folder_path: &[String]) -> Result<Entry, String> {
    let id = v["id"]
        .as_str()
        .ok_or("a Drive file with no id")?
        .to_string();
    let name = v["name"].as_str().unwrap_or("").to_string();
    let mime = v["mimeType"].as_str().unwrap_or("").to_string();
    let (kind, google_doc) = entry::kind_of(&mime, &name, /* is_folder= */ false);
    let place = (kind == Kind::Folder).then(|| Place::GoogleFolder { id: id.clone() });
    Ok(Entry {
        source: Source::GoogleDrive,
        drive_id: v["driveId"].as_str().map(str::to_string),
        name,
        path: folder_path.to_vec(),
        kind,
        mime,
        size: v["size"].as_str().and_then(|s| s.parse().ok()),
        modified: v["modifiedTime"].as_str().map(str::to_string),
        modified_by: v["lastModifyingUser"]["displayName"]
            .as_str()
            .map(str::to_string),
        web_url: v["webViewLink"].as_str().map(str::to_string),
        // Drive gives a head revision only for a file with binary content; a Google Doc
        // has none, and it is the Doc whose report most needs saying which version it
        // read. `version` rises with every change to any file, Docs included.
        revision: v["headRevisionId"]
            .as_str()
            .or_else(|| v["version"].as_str())
            .map(str::to_string),
        place,
        google_doc,
        download_url: None,
        id,
    })
}

/// A `files.list` or `drives.list` answer.
pub(crate) fn parse_listing(
    place: Option<&Place>,
    request_url: &str,
    body: &str,
) -> Result<Listing, String> {
    let v: Value = serde_json::from_str(body)
        .map_err(|e| format!("Drive answered with something other than JSON: {e}"))?;
    let next = v["nextPageToken"]
        .as_str()
        .map(|t| next_page(request_url, t));
    if matches!(place, Some(Place::GoogleSharedDrives)) {
        let drives = v["drives"]
            .as_array()
            .ok_or("a drives.list answer with no drives")?;
        let entries = drives
            .iter()
            .filter_map(|d| {
                let id = d["id"].as_str()?.to_string();
                Some(Entry {
                    source: Source::GoogleDrive,
                    drive_id: Some(id.clone()),
                    name: d["name"].as_str().unwrap_or("").to_string(),
                    path: vec!["Shared drives".into()],
                    kind: Kind::Folder,
                    mime: "application/vnd.google-apps.folder".into(),
                    size: None,
                    modified: None,
                    modified_by: None,
                    web_url: Some(format!("https://drive.google.com/drive/folders/{id}")),
                    revision: None,
                    place: Some(Place::GoogleFolder { id: id.clone() }),
                    google_doc: false,
                    download_url: None,
                    id,
                })
            })
            .collect();
        return Ok(Listing { entries, next });
    }
    let files = v["files"]
        .as_array()
        .ok_or("a files.list answer with no files")?;
    let entries = files
        .iter()
        .filter_map(|f| parse_file(f, &[]).ok())
        .collect();
    Ok(Listing { entries, next })
}

#[cfg(test)]
mod tests {
    use super::*;

    const DOC: &str = r#"{
      "id": "1Kx9", "name": "Motion to Dismiss — Draft 4",
      "mimeType": "application/vnd.google-apps.document",
      "modifiedTime": "2026-09-23T14:02:11.000Z",
      "lastModifyingUser": { "displayName": "R. Okafor" },
      "webViewLink": "https://docs.google.com/document/d/1Kx9/edit?usp=drivesdk",
      "version": "412", "driveId": "0AB", "parents": ["0AB"]
    }"#;

    #[test]
    fn a_google_doc_is_a_word_document_to_be_exported() {
        let e = parse_file(&serde_json::from_str(DOC).unwrap(), &[]).unwrap();
        assert_eq!(e.kind, Kind::Docx);
        assert!(e.google_doc);
        assert_eq!(e.size, None);
        assert_eq!(
            e.revision.as_deref(),
            Some("412"),
            "a Doc has no head revision"
        );
        assert_eq!(e.modified_by.as_deref(), Some("R. Okafor"));
        let hosts = Hosts::default();
        let d = download(&e, &hosts);
        assert!(
            d.url
                .contains("/files/1Kx9/export?mimeType=application%2Fvnd.openxmlformats"),
            "{}",
            d.url
        );
        assert!(d.bearer && d.binary);
        let mut w = e;
        w.google_doc = false;
        w.name = "Brief.docx".into();
        assert!(download(&w, &hosts)
            .url
            .ends_with("/files/1Kx9?alt=media&supportsAllDrives=true"));
    }

    #[test]
    fn search_and_listing_requests_reach_every_drive() {
        let hosts = Hosts::default();
        let s = search("motion 'dismiss'", &hosts);
        assert!(s
            .url
            .starts_with("https://www.googleapis.com/drive/v3/files?q="));
        assert!(s
            .url
            .contains("supportsAllDrives=true&includeItemsFromAllDrives=true&corpora=allDrives"));
        // The literal is escaped and encoded.
        assert!(
            s.url.contains(&request::percent_encode(
                "fullText contains 'motion \\'dismiss\\''"
            )),
            "{}",
            s.url
        );
        assert!(s
            .url
            .contains(&request::percent_encode("mimeType = 'application/pdf'")));
        assert!(
            !s.url.contains("orderBy"),
            "Drive refuses to sort a fullText query: {}",
            s.url
        );
        let l = list(&Place::GoogleFolder { id: "0AB".into() }, &hosts);
        assert!(l.url.contains(&request::percent_encode(
            "'0AB' in parents and trashed = false"
        )));
        assert!(l.url.contains(&request::percent_encode("folder,name")));
        assert!(list(&Place::GoogleSharedDrives, &hosts)
            .url
            .contains("/drive/v3/drives?"));
        assert!(metadata("1Kx9", &hosts)
            .url
            .contains("/drive/v3/files/1Kx9?fields="));
    }

    #[test]
    fn listings_page_and_shared_drives_are_folders() {
        let body = format!(
            r#"{{"nextPageToken":"tok&2","files":[{DOC},{{"id":"f1","name":"Exhibits","mimeType":"application/vnd.google-apps.folder"}}]}}"#
        );
        let l = list(&Place::GoogleRoot, &Hosts::default());
        let listing = parse_listing(Some(&Place::GoogleRoot), &l.url, &body).unwrap();
        assert_eq!(listing.entries.len(), 2);
        assert_eq!(listing.entries[1].kind, Kind::Folder);
        assert_eq!(
            listing.entries[1].place,
            Some(Place::GoogleFolder { id: "f1".into() })
        );
        let next = listing.next.unwrap();
        assert!(next.url.ends_with("&pageToken=tok%262"), "{}", next.url);
        // Paging again replaces the token rather than stacking them.
        let again = parse_listing(Some(&Place::GoogleRoot), &next.url, &body)
            .unwrap()
            .next
            .unwrap();
        assert_eq!(again.url.matches("pageToken=").count(), 1);

        let drives = r#"{"drives":[{"id":"0AB","name":"Litigation"}]}"#;
        let d = parse_listing(Some(&Place::GoogleSharedDrives), "", drives).unwrap();
        assert_eq!(d.entries[0].name, "Litigation");
        assert_eq!(
            d.entries[0].place,
            Some(Place::GoogleFolder { id: "0AB".into() })
        );
        assert!(parse_listing(None, "", "not json").is_err());
    }
}
