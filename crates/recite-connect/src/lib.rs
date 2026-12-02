//! Reading a document out of Google Drive, OneDrive or SharePoint — the protocol.
//!
//! Three *sources* a reader sees, two *backends* that answer for them (Google Drive; and
//! Microsoft Graph for both OneDrive and SharePoint), and one shape for everything that
//! comes back, so that a Google Doc, a Word file in OneDrive and a PDF in a SharePoint
//! library are one [`Entry`] wherever they are shown.
//!
//! Nothing here opens a connection. Every function either builds a [`Request`] for the
//! host to send or reads an [`Answer`] the host received, which is what lets one
//! implementation serve the terminal (`ureq`) and the browser (`fetch`), and lets all of
//! it be tested with recorded answers and no network. The host also owns the token: the
//! [`Request`] says only whether the backend's bearer belongs on it, and
//! [`token_may_go_to`] says whether the URL is one the token may be sent to at all.

#![forbid(unsafe_code)]

mod backend;
mod entry;
mod google;
mod hosts;
mod locator;
mod machine;
mod microsoft;
mod plan;
mod request;
mod source;

pub use backend::Backend;
pub use entry::{Entry, Kind, Listing, Place};
pub use hosts::{
    choose_hosts, switched_on, Hosts, DEFAULT_GOOGLE_API, DEFAULT_MICROSOFT_GRAPH, GOOGLE_API_ENV,
    KNOWN_GOOGLE_APIS, KNOWN_MICROSOFT_GRAPHS, MS_GRAPH_ENV,
};
pub use locator::Locator;
pub use machine::{Limits, List, Listed, Machine, Open, Opened, Step, Walk, WalkFailure, Walked};
// The single-request surface the picker's search uses directly: its requests run in
// parallel across sources and are merged, which no sequence needs to own.
pub use plan::{
    merge, parse_entries, recent_requests, roots, search_requests, sort_listing, Refusal,
};
pub use request::{token_may_go_to, Answer, Request};
pub use source::Source;
