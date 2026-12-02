//! One listing, search or recent answer from Drive or Graph, read into entries.
//!
//! The first part of the input is a header — `backend=google|microsoft`,
//! `hint=google-drive|onedrive|sharepoint`, `place=<kind>` — and each later part is an
//! answer, as `STATUS [retry=VALUE]` and a body. Every entry read has to survive the JSON
//! the page holds it in unchanged, name itself as a file and a path, and say where it
//! came from; a listing has to sort folders first; and the next page of a Drive listing,
//! which recite builds from the URL it asked and the page token Drive sent, has to be one
//! the token may still go to. (Graph names its next page whole, in `@odata.nextLink`, so
//! that one is an answer's URL and the policy refusing it is the policy working.)
#![no_main]

use libfuzzer_sys::fuzz_target;

use recite_connect::{Backend, Entry, Hosts, Kind, Place, Source};
use recite_fuzz::{Answer, Words};

fn place(name: &str) -> Option<Place> {
    Some(match name {
        "google-root" => Place::GoogleRoot,
        "google-shared-drives" => Place::GoogleSharedDrives,
        "google-folder" => Place::GoogleFolder {
            id: "0B1Kx9folder".into(),
        },
        "microsoft-root" => Place::MicrosoftRoot,
        "microsoft-shared-with-me" => Place::MicrosoftSharedWithMe,
        "microsoft-sites" => Place::MicrosoftSites,
        "microsoft-site-drives" => Place::MicrosoftSiteDrives {
            site_id: "contoso.sharepoint.com,1,2".into(),
        },
        "microsoft-drive-root" => Place::MicrosoftDriveRoot {
            drive_id: "b!drive".into(),
        },
        "microsoft-folder" => Place::MicrosoftFolder {
            drive_id: "b!drive".into(),
            item_id: "01ITEM".into(),
        },
        _ => return None,
    })
}

fn round_trip(e: &Entry) {
    let json = serde_json::to_string(e).expect("an entry serialises");
    let back: Entry = serde_json::from_str(&json).expect("an entry deserialises");
    assert_eq!(&back, e, "an entry changed on the way through JSON");
}

fuzz_target!(|data: &[u8]| {
    let parts = recite_fuzz::chunks(data);
    let Some((head, answers)) = parts.split_first() else {
        return;
    };
    let words = Words::new(head);
    let backend = match words.get("backend") {
        Some("microsoft") => Backend::Microsoft,
        _ => Backend::Google,
    };
    let hint = match words.get("hint") {
        Some("onedrive") => Source::OneDrive,
        Some("sharepoint") => Source::SharePoint,
        _ => Source::GoogleDrive,
    };
    let place = words.get("place").and_then(place);
    let hosts = Hosts::default();
    let source = match backend {
        Backend::Google => Source::GoogleDrive,
        Backend::Microsoft => Source::OneDrive,
    };
    let asked = recite_connect::search_requests("brief", &[source], &hosts)
        .remove(0)
        .url;

    let mut groups = Vec::new();
    for chunk in answers {
        let a = Answer::parse(chunk);
        let answer = recite_connect::Answer {
            status: a.status,
            body: a.body,
            retry_after: a.retry_after,
            bytes_read: a.bytes_read,
            over_limit: a.over_limit,
        };
        match recite_connect::parse_entries(backend, hint, place.as_ref(), &asked, &answer) {
            Err(refusal) => {
                refusal.to_string();
            }
            Ok(mut listing) => {
                if let (Backend::Google, Some(next)) = (backend, &listing.next) {
                    if let Err(why) =
                        recite_connect::token_may_go_to(&next.url, next.backend, &hosts)
                    {
                        panic!(
                            "Drive's next page is a URL the token may not go to: {why}\n{next:?}"
                        );
                    }
                }
                for e in &listing.entries {
                    round_trip(e);
                    let _ = e.readable();
                    let _ = e.file_name();
                    let _ = e.display_path();
                    let _ = e.provenance(None);
                }
                recite_connect::sort_listing(&mut listing.entries);
                let folders = |e: &Entry| e.kind == Kind::Folder;
                assert!(
                    listing
                        .entries
                        .iter()
                        .skip_while(|e| folders(e))
                        .all(|e| !folders(e)),
                    "a sorted listing has a folder after a document"
                );
                groups.push(listing.entries);
            }
        }
    }
    let total: usize = groups.iter().map(Vec::len).sum();
    let merged = recite_connect::merge(groups, head);
    assert_eq!(
        merged.len(),
        total,
        "merging search results lost or invented one"
    );
});
