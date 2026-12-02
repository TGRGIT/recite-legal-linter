//! The `Open`, `List` and `Walk` machines, fed answers until they finish or run out.
//!
//! The first part of the input is a header saying which machine and under what limits:
//!
//! ```text
//! machine=open-link|describe|open-entry|list|walk  link=URL  entry=N  root=N  refresh
//! pdf  bytes=N  wait=N  pages=N  docs=N  depth=N  loopback
//! ```
//!
//! and every later part is the answer to whatever the machine last asked for, as
//! `STATUS [retry=VALUE] [bytes=N] [over]` and a body. The limits are kept small so that
//! a few answers reach them.
//!
//! What the machines promise, and is checked after every step:
//!
//! * **They travel.** The page holds a machine as JSON between calls into a module that
//!   keeps nothing, so a machine and the step it returned must come back from JSON equal
//!   to what went in — or the page drives a different machine from the one the command
//!   line does.
//! * **They wait within the budget.** No pause shorter than a second (a service that
//!   kept answering `Retry-After: 0` would otherwise be asked again for ever) and none
//!   that takes the total past `max_wait_ms`.
//! * **A download carries the token only to the API.** A pre-authenticated download URL
//!   is the answer's, and must not be given the bearer as well.
//! * **What they finish with is what was asked for.** A document is never one that was
//!   cut off at the size limit; a listing is folders first, then by name; a walk holds
//!   only what this host reads, and says so when it stopped short.
#![no_main]

use std::fmt::Debug;

use libfuzzer_sys::fuzz_target;
use serde::de::DeserializeOwned;
use serde::Serialize;

use recite_connect::{
    Entry, Hosts, Kind, Limits, List, Listed, Locator, Machine, Open, Opened, Request, Source,
    Step, Walk, Walked,
};
use recite_fuzz::{Answer, Words};

fn travels<T: Serialize + DeserializeOwned + PartialEq + Debug>(what: &str, t: &T) {
    let json =
        serde_json::to_string(t).unwrap_or_else(|e| panic!("{what} does not serialise: {e}"));
    let back: T = serde_json::from_str(&json)
        .unwrap_or_else(|e| panic!("{what} does not come back from its own JSON: {e}\n{json}"));
    assert_eq!(&back, t, "{what} changed on the way through JSON");
}

fn document(source: Source, n: u64) -> Entry {
    let google = source == Source::GoogleDrive;
    Entry {
        source,
        id: if google {
            "1Kx9abcdefghij".into()
        } else {
            "01ITEMID".into()
        },
        drive_id: (!google).then(|| "b!drive".into()),
        name: ["Brief.docx", "Motion to Dismiss", "notes.md", "Opinion.pdf"][(n % 4) as usize]
            .into(),
        path: vec!["Litigation".into(), "Matter 123".into()],
        kind: [Kind::Docx, Kind::Docx, Kind::Markdown, Kind::Pdf][(n % 4) as usize],
        mime: String::new(),
        size: Some(4096),
        modified: Some("2026-09-23T14:02:11Z".into()),
        modified_by: None,
        web_url: None,
        revision: Some("412".into()),
        place: None,
        google_doc: google && n % 4 == 1,
        download_url: (!google && n.is_multiple_of(2)).then(|| {
            "https://contoso.sharepoint.com/_layouts/15/download.aspx?UniqueId=1&tempauth=x".into()
        }),
    }
}

/// Drive `m` from `first` through `answers`, checking each step; `done` checks what it
/// finished with, given the answer that finished it.
fn drive<M>(
    mut m: M,
    first: Step<M::Out>,
    answers: &[String],
    hosts: &Hosts,
    limits: &Limits,
    done: impl Fn(&M::Out, &recite_connect::Answer, &Request),
) where
    M: Machine + Serialize + DeserializeOwned + PartialEq + Debug,
    M::Out: Serialize + DeserializeOwned + PartialEq + Debug,
{
    let mut step = first;
    let mut waited = 0u64;
    let mut answers = answers.iter();
    let mut last: Option<(recite_connect::Answer, Request)> = None;
    loop {
        travels("a machine", &m);
        travels("a step", &step);
        let req = match step {
            Step::Send(req) => req,
            Step::Wait { ms, request } => {
                assert!(ms >= 1000, "a machine paused for {ms} ms");
                waited += ms;
                assert!(
                    waited <= limits.max_wait_ms,
                    "a machine has waited {waited} ms on a {} ms budget",
                    limits.max_wait_ms
                );
                request
            }
            Step::Done(out) => {
                if let Some((answer, req)) = &last {
                    done(&out, answer, req);
                }
                return;
            }
            Step::Refused(refusal) => {
                refusal.to_string();
                return;
            }
        };
        if req.binary && req.bearer {
            if let Err(why) = recite_connect::token_may_go_to(&req.url, req.backend, hosts) {
                panic!("a download carries the token somewhere it may not go: {why}\n{req:?}");
            }
        }
        let Some(chunk) = answers.next() else {
            return;
        };
        let a = Answer::parse(chunk);
        let answer = recite_connect::Answer {
            status: a.status,
            body: a.body,
            retry_after: a.retry_after,
            bytes_read: a.bytes_read,
            over_limit: a.over_limit,
        };
        step = m.feed(answer.clone());
        last = Some((answer, req));
    }
}

fn opened(limits: Limits) -> impl Fn(&Opened, &recite_connect::Answer, &Request) {
    move |out, answer, req| {
        if let Opened::Document { .. } = out {
            assert!(
                req.binary,
                "a document was finished on an answer that was not its bytes"
            );
            assert!(
                !answer.over_limit && answer.bytes_read.is_none_or(|n| n <= limits.max_bytes),
                "a document was finished from bytes cut off at the {} byte limit",
                limits.max_bytes
            );
        }
    }
}

fn listed(out: &Listed, _: &recite_connect::Answer, _: &Request) {
    let key = |e: &Entry| (e.kind != Kind::Folder, e.name.to_lowercase());
    assert!(
        out.entries.windows(2).all(|w| key(&w[0]) <= key(&w[1])),
        "a listing is not folders first, then by name"
    );
}

fn walked(limits: Limits) -> impl Fn(&Walked, &recite_connect::Answer, &Request) {
    move |out, _, _| {
        for d in &out.documents {
            assert!(
                d.kind.read_by(limits.read_pdf),
                "a walk collected {:?}, which this host does not read",
                d.kind
            );
        }
        assert!(
            out.documents.len() <= limits.max_documents || out.truncated,
            "a walk collected {} documents past its limit of {} and did not say so",
            out.documents.len(),
            limits.max_documents
        );
    }
}

fuzz_target!(|data: &[u8]| {
    let parts = recite_fuzz::chunks(data);
    let Some((head, answers)) = parts.split_first() else {
        return;
    };
    let w = Words::new(head);
    let hosts = if w.has("loopback") {
        Hosts {
            google_api: "http://127.0.0.1:8787".into(),
            microsoft_graph: "http://localhost:8788".into(),
        }
    } else {
        Hosts::default()
    };
    let limits = Limits {
        max_bytes: w.num("bytes", 1 << 20, 0..=1 << 30),
        read_pdf: w.has("pdf"),
        max_wait_ms: w.num("wait", 10_000, 0..=600_000),
        max_pages: w.num("pages", 3, 0..=8) as u32,
        max_documents: w.num("docs", 5, 0..=20) as usize,
        max_depth: w.num("depth", 3, 0..=6) as usize,
    };
    let all = recite_connect::roots(&Source::ALL);
    let root = all[w.num("root", 0, 0..=all.len() as u64 - 1) as usize].clone();

    match w.get("machine").unwrap_or("open-link") {
        m @ ("open-link" | "describe") => {
            let link = w
                .get("link")
                .unwrap_or("https://docs.google.com/document/d/1Kx9abcdefghij/edit");
            let Some(locator) = Locator::parse(link) else {
                return;
            };
            let (machine, first) = if m == "describe" {
                Open::describe(locator, hosts.clone(), limits)
            } else {
                Open::link(locator, hosts.clone(), limits)
            };
            drive(machine, first, answers, &hosts, &limits, opened(limits));
        }
        "open-entry" => {
            let n = w.num("entry", 0, 0..=7);
            let source = Source::ALL[(n % 3) as usize];
            let (machine, first) =
                Open::entry(document(source, n), w.has("refresh"), hosts.clone(), limits);
            drive(machine, first, answers, &hosts, &limits, opened(limits));
        }
        "list" => {
            let place = root.place.clone().expect("a root has a place");
            let (machine, first) =
                List::start(place, root.source, Vec::new(), hosts.clone(), limits);
            drive(machine, first, answers, &hosts, &limits, listed);
        }
        _ => {
            let (machine, first) = Walk::start(&root, hosts.clone(), limits);
            drive(machine, first, answers, &hosts, &limits, walked(limits));
        }
    }
});
