//! Verification against CourtListener's citation-lookup API.
//!
//! Everything else recite does is offline. This module is the one exception, and it is
//! opt-in: it runs only when `COURT_LISTENER_API_KEY` is set in the environment and
//! `[lookup] enabled` has not been switched off. The distinct full case citations in a
//! run are sent in batches, and each answer becomes a [`Verdict`] that
//! [`crate::lint::Linter::apply_verdicts`] turns into diagnostics under the `lookup-*`
//! rules.
//!
//! The API is documented at
//! <https://www.courtlistener.com/help/api/rest/citation-lookup/>. It answers with a
//! JSON array of citation objects, each carrying a `status` that reads like an HTTP
//! code: 200 found, 404 not in the database, 300 more than one match, 400 reporter not
//! known.
//!
//! # Everything but the request
//!
//! This module holds the whole of a lookup except the part that opens a socket.
//! [`render_batch`] writes the request; [`parse_batch`] reads the answer;
//! [`throttle_wait`] works out how long a 429 wants; [`choose_endpoint`] and
//! [`credential_may_go_to`] decide where a credential may be sent; and
//! [`crate::Linter::apply_verdicts`] turns the result into diagnostics. The socket itself
//! is behind [`CitationSource`], a trait, with [`Clock`] beside it for the waiting;
//! [`Session`] drives the two.
//!
//! There are two hosts and they cannot share a transport. The command line posts to
//! CourtListener over TLS with the key attached, through a `CitationSource` of its own,
//! and runs a `Session`. The browser cannot: the page holds no key, and its content
//! security policy does not allow the origin — so it posts to a Cloudflare Worker that
//! holds the key and relays the body back, and it calls [`batch_of`], [`render_batch`]
//! and [`parse_batch`] directly. Either way the batching, the throttle arithmetic and
//! the response parsing are written once, here, rather than a second time in
//! JavaScript. A citation linter that reports a correct citation as wrong is worse than
//! one that says nothing, so a second implementation of this is a real risk rather than
//! a stylistic objection. The two ports exist so that the throttle can be tested
//! without a socket: a fake clock records the waits instead of performing them.
//!
//! # Two throttles, not one
//!
//! The endpoint counts citations — sixty a minute — *and* is also covered by the
//! site-wide per-user request throttle, which on an ordinary account is a few requests a
//! minute. Sending one request per citation hits the request throttle long before the
//! citation throttle, so citations go out in batches: one request carries up to
//! [`MAX_CITATIONS_PER_REQUEST`] of them in the API's text mode. A throttled response
//! may explain the wait in a `Retry-After` header, a `wait_until` timestamp, or the
//! prose of a `detail` message, and all three are read. When none of them is
//! intelligible recite stops rather than sleeping blind.
//!
//! # Where the credential may go
//!
//! `[lookup] url` can come from a `recite.toml` discovered by walking up from an input
//! file — which means from a repository the user merely lints. The API key is therefore
//! sent only to the built-in endpoint or to one named by `COURT_LISTENER_URL`, which
//! reaches recite through the same trusted channel as the key itself. A config file that
//! names a different host is refused rather than quietly credentialed. See
//! [`Endpoint`].

mod batch;
mod cite_key;
mod cluster;
mod endpoint;
mod name_matcher;
mod session;
mod throttle;
mod verdict;

pub use batch::{
    batch, batch_of, parse_batch, render_batch, BATCH_SEPARATOR, MAX_CITATIONS_PER_REQUEST,
};
pub use cite_key::{collect_keys, CiteKey};
pub use cluster::{Cluster, ParallelCite};
pub use endpoint::{
    choose_endpoint, credential_may_go_to, Chosen, Endpoint, API_KEY_ENV, DEFAULT_URL, URL_ENV,
};
pub use name_matcher::NameMatcher;
pub use session::{Answer, CitationSource, Clock, Session};
pub use throttle::{detail_of, throttle_wait};
pub use verdict::{Event, Outcome, Verdict};
