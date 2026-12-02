//! A pasted link or a search query, read, and the first request each one makes.
//!
//! What the reader types into the picker is either a link to a document in Google Drive,
//! OneDrive or SharePoint, or words to search for, and `Locator::parse` is what tells
//! the two apart. From either, `recite-connect` builds the request that goes out with the
//! reader's bearer token — and the URL of that request is built from the configured API
//! host and the reader's text, which is the shape of an injection: an id or a query that
//! moved the request somewhere else would carry the token with it.
//!
//! So every request built here that carries the token must be one `token_may_go_to`
//! would let it go to. These are requests the machine made itself, not URLs an answer
//! named, so a refusal is not the policy working; it is the token about to be offered to
//! a host it was never meant for, and only the host's second check stopping it.
#![no_main]

use libfuzzer_sys::fuzz_target;

use recite_connect::{Hosts, Limits, Locator, Open, Request, Source, Step};

fn hosts() -> [Hosts; 2] {
    [
        Hosts::default(),
        Hosts {
            google_api: "http://127.0.0.1:8787".into(),
            microsoft_graph: "http://localhost:8788/graph".into(),
        },
    ]
}

fn may_carry_token(req: &Request, hosts: &Hosts, what: &str) {
    if req.bearer {
        if let Err(why) = recite_connect::token_may_go_to(&req.url, req.backend, hosts) {
            panic!(
                "{what} built a request carrying the token that the policy refuses: {why}\n{req:?}"
            );
        }
    }
}

fuzz_target!(|data: &[u8]| {
    let text = String::from_utf8_lossy(data);
    for hosts in hosts() {
        if let Some(locator) = Locator::parse(&text) {
            let json = serde_json::to_string(&locator).expect("a locator serialises");
            let back: Locator = serde_json::from_str(&json).expect("a locator deserialises");
            assert_eq!(back, locator, "a locator changed on the way through JSON");
            let _ = locator.source_hint();
            let _ = locator.is_folder();
            for describe in [false, true] {
                let (_, step) = if describe {
                    Open::describe(locator.clone(), hosts.clone(), Limits::default())
                } else {
                    Open::link(locator.clone(), hosts.clone(), Limits::default())
                };
                let Step::Send(req) = step else {
                    panic!("opening a link did not begin with a request: {step:?}");
                };
                assert_eq!(
                    req.backend,
                    locator.backend(),
                    "a link asked the wrong backend"
                );
                may_carry_token(&req, &hosts, "opening a link");
            }
        }
        for req in recite_connect::search_requests(&text, &Source::ALL, &hosts) {
            may_carry_token(&req, &hosts, "a search");
        }
        for req in recite_connect::recent_requests(&Source::ALL, &hosts) {
            may_carry_token(&req, &hosts, "the recent list");
        }
    }
});
