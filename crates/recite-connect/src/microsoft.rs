//! OneDrive and SharePoint, through Microsoft Graph.

use serde_json::Value;

use crate::entry::{self, Entry, Kind, Listing, Place};
use crate::{request, Backend, Hosts, Request, Source};

/// Graph's encoding of a sharing URL: `u!` and the URL in URL-safe base64, unpadded.
pub(crate) fn share_id(url: &str) -> String {
    format!("u!{}", request::base64url(url.as_bytes()))
}

pub(crate) fn share_metadata(url: &str, hosts: &Hosts) -> Request {
    Request::get(
        Backend::Microsoft,
        format!(
            "{}/v1.0/shares/{}/driveItem",
            hosts.microsoft_graph,
            share_id(url)
        ),
    )
}

/// The item itself, which — unlike a listing's row — carries the download URL.
pub(crate) fn item_metadata(entry: &Entry, hosts: &Hosts) -> Request {
    let drive = entry.drive_id.as_deref().unwrap_or("");
    let url = if drive.is_empty() {
        format!(
            "{}/v1.0/me/drive/items/{}",
            hosts.microsoft_graph,
            request::percent_encode(&entry.id)
        )
    } else {
        format!(
            "{}/v1.0/drives/{}/items/{}",
            hosts.microsoft_graph,
            request::percent_encode(drive),
            request::percent_encode(&entry.id)
        )
    };
    Request::get(Backend::Microsoft, url)
}

/// The pre-authenticated download URL, sent bare: it carries its own short-lived
/// credential, and the Graph token has no business on another host.
pub(crate) fn download(entry: &Entry) -> Option<Request> {
    entry
        .download_url
        .clone()
        .map(|url| Request::download(Backend::Microsoft, url, /* bearer= */ false))
}

pub(crate) fn search(query: &str, hosts: &Hosts) -> Request {
    // KQL: the words, and only the file types recite reads.
    let kql = format!(
        "{} AND (filetype:docx OR filetype:docm OR filetype:pdf OR filetype:md OR filetype:txt)",
        query.replace('"', " ")
    );
    let body = serde_json::json!({
        "requests": [{
            "entityTypes": ["driveItem"],
            "query": { "queryString": kql },
            "from": 0,
            "size": 25
        }]
    });
    Request::post_json(
        Backend::Microsoft,
        format!("{}/v1.0/search/query", hosts.microsoft_graph),
        body.to_string(),
    )
}

pub(crate) fn recent(hosts: &Hosts) -> Request {
    Request::get(
        Backend::Microsoft,
        format!("{}/v1.0/me/drive/recent?$top=15", hosts.microsoft_graph),
    )
}

pub(crate) fn list(place: &Place, hosts: &Hosts) -> Request {
    let g = &hosts.microsoft_graph;
    let url = match place {
        Place::MicrosoftRoot => format!("{g}/v1.0/me/drive/root/children?$top=100"),
        Place::MicrosoftSharedWithMe => format!("{g}/v1.0/me/drive/sharedWithMe"),
        Place::MicrosoftSites => {
            format!("{g}/v1.0/sites?search=*&$select=id,displayName,name,webUrl")
        }
        Place::MicrosoftSiteDrives { site_id } => format!(
            "{g}/v1.0/sites/{}/drives?$select=id,name,webUrl,driveType",
            request::percent_encode(site_id)
        ),
        Place::MicrosoftDriveRoot { drive_id } => {
            format!(
                "{g}/v1.0/drives/{}/root/children?$top=100",
                request::percent_encode(drive_id)
            )
        }
        Place::MicrosoftFolder { drive_id, item_id } => format!(
            "{g}/v1.0/drives/{}/items/{}/children?$top=100",
            request::percent_encode(drive_id),
            request::percent_encode(item_id)
        ),
        _ => unreachable!("a Google place is never listed through Graph"),
    };
    Request::get(Backend::Microsoft, url)
}

/// OneDrive or SharePoint, from the drive the item sits in.
fn source_of(v: &Value, hint: Source) -> Source {
    match v["parentReference"]["driveType"].as_str() {
        Some("documentLibrary") => Source::SharePoint,
        Some("business") | Some("personal") => Source::OneDrive,
        _ => hint,
    }
}

/// `/drives/b!x/root:/Litigation/Matter 123` → `["Litigation", "Matter 123"]`.
fn path_of(v: &Value) -> Vec<String> {
    let raw = v["parentReference"]["path"].as_str().unwrap_or("");
    let after = match raw.find("root:") {
        Some(i) => &raw[i + "root:".len()..],
        None => return Vec::new(),
    };
    after
        .split('/')
        .filter(|s| !s.is_empty())
        .map(percent_decode)
        .collect()
}

/// `%XX` escapes decoded, working on bytes throughout: a byte-offset slice of a `&str`
/// panics inside a multi-byte character, and a panic here is a dead linter in the page.
fn percent_decode(s: &str) -> String {
    fn hex(b: u8) -> Option<u8> {
        match b {
            b'0'..=b'9' => Some(b - b'0'),
            b'a'..=b'f' => Some(b - b'a' + 10),
            b'A'..=b'F' => Some(b - b'A' + 10),
            _ => None,
        }
    }
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let (Some(hi), Some(lo)) = (hex(bytes[i + 1]), hex(bytes[i + 2])) {
                out.push(hi << 4 | lo);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// A driveItem — or a `sharedWithMe` / `recent` row, whose real item is `remoteItem`.
pub(crate) fn parse_item(v: &Value, hint: Source) -> Result<Entry, String> {
    let remote = &v["remoteItem"];
    let item = if remote.is_object() { remote } else { v };
    let id = item["id"]
        .as_str()
        .or_else(|| v["id"].as_str())
        .ok_or("a Graph item with no id")?
        .to_string();
    let name = item["name"]
        .as_str()
        .or_else(|| v["name"].as_str())
        .unwrap_or("")
        .to_string();
    let is_folder = item["folder"].is_object();
    let mime = item["file"]["mimeType"].as_str().unwrap_or("").to_string();
    let (kind, _) = entry::kind_of(&mime, &name, is_folder);
    let drive_id = item["parentReference"]["driveId"]
        .as_str()
        .map(str::to_string);
    let source = source_of(item, hint);
    let place = match (kind, &drive_id) {
        (Kind::Folder, Some(d)) => Some(Place::MicrosoftFolder {
            drive_id: d.clone(),
            item_id: id.clone(),
        }),
        _ => None,
    };
    Ok(Entry {
        source,
        drive_id,
        name,
        path: path_of(item),
        kind,
        mime,
        size: item["size"].as_u64(),
        modified: item["lastModifiedDateTime"]
            .as_str()
            .or_else(|| v["lastModifiedDateTime"].as_str())
            .map(str::to_string),
        modified_by: item["lastModifiedBy"]["user"]["displayName"]
            .as_str()
            .or_else(|| v["lastModifiedBy"]["user"]["displayName"].as_str())
            .map(str::to_string),
        web_url: item["webUrl"].as_str().map(str::to_string),
        revision: item["cTag"]
            .as_str()
            .or_else(|| item["eTag"].as_str())
            .map(str::to_string),
        place,
        google_doc: false,
        download_url: item["@microsoft.graph.downloadUrl"]
            .as_str()
            .map(str::to_string),
        id,
    })
}

fn folder_entry(
    id: String,
    name: String,
    web_url: Option<String>,
    path: Vec<String>,
    place: Place,
) -> Entry {
    Entry {
        source: Source::SharePoint,
        drive_id: match &place {
            Place::MicrosoftDriveRoot { drive_id } => Some(drive_id.clone()),
            _ => None,
        },
        name,
        path,
        kind: Kind::Folder,
        mime: String::new(),
        size: None,
        modified: None,
        modified_by: None,
        web_url,
        revision: None,
        place: Some(place),
        google_doc: false,
        download_url: None,
        id,
    }
}

/// A children, recent, sharedWithMe, sites, drives or search answer.
pub(crate) fn parse_listing(
    place: Option<&Place>,
    hint: Source,
    body: &str,
) -> Result<Listing, String> {
    let v: Value = serde_json::from_str(body)
        .map_err(|e| format!("Graph answered with something other than JSON: {e}"))?;
    let next = v["@odata.nextLink"]
        .as_str()
        .map(|u| Request::get(Backend::Microsoft, u.to_string()));

    match place {
        Some(Place::MicrosoftSites) => {
            let sites = v["value"]
                .as_array()
                .ok_or("a sites answer with no value")?;
            let entries = sites
                .iter()
                .filter_map(|s| {
                    let id = s["id"].as_str()?.to_string();
                    let name = s["displayName"]
                        .as_str()
                        .or_else(|| s["name"].as_str())
                        .unwrap_or("")
                        .to_string();
                    Some(folder_entry(
                        id.clone(),
                        name,
                        s["webUrl"].as_str().map(str::to_string),
                        vec!["Sites".into()],
                        Place::MicrosoftSiteDrives { site_id: id },
                    ))
                })
                .collect();
            return Ok(Listing { entries, next });
        }
        Some(Place::MicrosoftSiteDrives { .. }) => {
            let drives = v["value"]
                .as_array()
                .ok_or("a drives answer with no value")?;
            let entries = drives
                .iter()
                .filter_map(|d| {
                    let id = d["id"].as_str()?.to_string();
                    Some(folder_entry(
                        id.clone(),
                        d["name"].as_str().unwrap_or("").to_string(),
                        d["webUrl"].as_str().map(str::to_string),
                        Vec::new(),
                        Place::MicrosoftDriveRoot { drive_id: id },
                    ))
                })
                .collect();
            return Ok(Listing { entries, next });
        }
        _ => {}
    }

    // A search answer nests its hits; everything else is a flat `value`.
    if let Some(containers) = v["value"][0]["hitsContainers"].as_array() {
        let mut entries = Vec::new();
        for c in containers {
            for hit in c["hits"].as_array().into_iter().flatten() {
                if let Ok(e) = parse_item(&hit["resource"], hint) {
                    entries.push(e);
                }
            }
        }
        return Ok(Listing {
            entries,
            next: None,
        });
    }
    let items = v["value"]
        .as_array()
        .ok_or("a Graph answer with no value")?;
    let entries = items
        .iter()
        .filter_map(|i| parse_item(i, hint).ok())
        .collect();
    Ok(Listing { entries, next })
}

#[cfg(test)]
mod tests {
    use super::*;

    const ITEM: &str = r#"{
      "id": "01ABC", "name": "Motion to Dismiss — Reply.docx", "size": 397312,
      "lastModifiedDateTime": "2026-09-22T17:41:03Z",
      "lastModifiedBy": { "user": { "displayName": "Ana Ferreira" } },
      "webUrl": "https://contoso.sharepoint.com/sites/Litigation/Shared%20Documents/Matter%20123/Motion%20to%20Dismiss%20%E2%80%94%20Reply.docx",
      "cTag": "\"c:{9F8},1\"", "eTag": "\"{9F8},4\"",
      "file": { "mimeType": "application/vnd.openxmlformats-officedocument.wordprocessingml.document" },
      "parentReference": { "driveId": "b!xyz", "driveType": "documentLibrary", "path": "/drives/b!xyz/root:/Matter%20123" },
      "@microsoft.graph.downloadUrl": "https://contoso.sharepoint.com/_layouts/15/download.aspx?tempauth=abc"
    }"#;

    #[test]
    fn a_library_item_is_a_sharepoint_word_file_with_its_path() {
        let e = parse_item(&serde_json::from_str(ITEM).unwrap(), Source::OneDrive).unwrap();
        assert_eq!(e.source, Source::SharePoint);
        assert_eq!(e.kind, Kind::Docx);
        assert_eq!(e.path, vec!["Matter 123".to_string()]);
        assert_eq!(e.size, Some(397_312));
        assert_eq!(e.revision.as_deref(), Some("\"c:{9F8},1\""));
        assert_eq!(e.drive_id.as_deref(), Some("b!xyz"));
        let d = download(&e).unwrap();
        assert!(!d.bearer, "the download URL is pre-authenticated");
        assert!(d.binary);
        assert_eq!(
            e.display_path(),
            "Matter 123/Motion to Dismiss — Reply.docx"
        );
    }

    #[test]
    fn onedrive_is_told_from_sharepoint_by_the_drive() {
        let v: Value = serde_json::from_str(
            r#"{"id":"1","name":"x.pdf","file":{"mimeType":"application/pdf"},"parentReference":{"driveId":"d","driveType":"business"}}"#,
        )
        .unwrap();
        let e = parse_item(&v, Source::SharePoint).unwrap();
        assert_eq!(e.source, Source::OneDrive);
        assert_eq!(e.kind, Kind::Pdf);
        assert!(e.download_url.is_none());
        // A folder becomes a place.
        let f: Value = serde_json::from_str(r#"{"id":"f","name":"Filed","folder":{"childCount":3},"parentReference":{"driveId":"d"}}"#).unwrap();
        let e = parse_item(&f, Source::OneDrive).unwrap();
        assert_eq!(
            e.place,
            Some(Place::MicrosoftFolder {
                drive_id: "d".into(),
                item_id: "f".into()
            })
        );
        // A shared-with-me row points at its remote item.
        let r: Value = serde_json::from_str(r#"{"id":"local","name":"Reply.docx","remoteItem":{"id":"remote","name":"Reply.docx","file":{},"parentReference":{"driveId":"other","driveType":"documentLibrary"}}}"#).unwrap();
        let e = parse_item(&r, Source::OneDrive).unwrap();
        assert_eq!(
            (e.id.as_str(), e.drive_id.as_deref(), e.source),
            ("remote", Some("other"), Source::SharePoint)
        );
    }

    #[test]
    fn requests_and_the_sharing_link_encoding() {
        let hosts = Hosts::default();
        let url = "https://contoso.sharepoint.com/:w:/r/sites/L/Shared%20Documents/x.docx?d=1";
        let r = share_metadata(url, &hosts);
        assert!(
            r.url
                .starts_with("https://graph.microsoft.com/v1.0/shares/u!aHR0cHM6Ly9jb250b3Nv"),
            "{}",
            r.url
        );
        assert!(r.url.ends_with("/driveItem"));
        assert!(!r.url.contains('='), "no padding: {}", r.url);
        let s = search("motion \"dismiss\"", &hosts);
        assert_eq!(s.method, "POST");
        assert!(s.body.as_deref().unwrap().contains("filetype:docx"));
        assert!(!s.body.as_deref().unwrap().contains("\\\"dismiss\\\""));
        assert!(list(
            &Place::MicrosoftFolder {
                drive_id: "b!x".into(),
                item_id: "01A".into()
            },
            &hosts
        )
        .url
        .ends_with("/drives/b%21x/items/01A/children?$top=100"));
        assert!(list(&Place::MicrosoftSites, &hosts)
            .url
            .contains("/v1.0/sites?search=*"));
    }

    #[test]
    fn listings_in_their_shapes() {
        let children = format!(
            r#"{{"@odata.nextLink":"https://graph.microsoft.com/v1.0/next","value":[{ITEM}]}}"#
        );
        let l = parse_listing(Some(&Place::MicrosoftRoot), Source::OneDrive, &children).unwrap();
        assert_eq!(l.entries.len(), 1);
        assert_eq!(l.next.unwrap().url, "https://graph.microsoft.com/v1.0/next");

        let search = format!(
            r#"{{"value":[{{"hitsContainers":[{{"hits":[{{"hitId":"1","resource":{ITEM}}}]}}]}}]}}"#
        );
        let s = parse_listing(None, Source::OneDrive, &search).unwrap();
        assert_eq!(s.entries[0].name, "Motion to Dismiss — Reply.docx");

        let sites = r#"{"value":[{"id":"contoso.sharepoint.com,1,2","displayName":"Litigation","webUrl":"https://contoso.sharepoint.com/sites/Litigation"}]}"#;
        let s = parse_listing(Some(&Place::MicrosoftSites), Source::SharePoint, sites).unwrap();
        assert_eq!(
            s.entries[0].place,
            Some(Place::MicrosoftSiteDrives {
                site_id: "contoso.sharepoint.com,1,2".into()
            })
        );
        let drives =
            r#"{"value":[{"id":"b!lib","name":"Shared Documents","driveType":"documentLibrary"}]}"#;
        let d = parse_listing(
            Some(&Place::MicrosoftSiteDrives {
                site_id: "s".into(),
            }),
            Source::SharePoint,
            drives,
        )
        .unwrap();
        assert_eq!(
            d.entries[0].place,
            Some(Place::MicrosoftDriveRoot {
                drive_id: "b!lib".into()
            })
        );
        assert_eq!(d.entries[0].kind, Kind::Folder);
    }

    #[test]
    fn paths_decode() {
        assert_eq!(percent_decode("Matter%20123"), "Matter 123");
        assert_eq!(percent_decode("100%"), "100%");
        assert_eq!(percent_decode("a%2"), "a%2");
        // A `%` next to a multi-byte character used to slice through it and panic.
        assert_eq!(percent_decode("50%aé"), "50%aé");
        assert_eq!(percent_decode("%é1"), "%é1");
        assert_eq!(percent_decode("é%"), "é%");
        // `from_str_radix` took a sign; hex digits alone are an escape.
        assert_eq!(percent_decode("%+5x"), "%+5x");
        assert_eq!(percent_decode("Caf%C3%A9"), "Café");
    }
}
