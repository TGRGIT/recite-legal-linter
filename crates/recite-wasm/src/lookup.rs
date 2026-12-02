//! The CourtListener lookup, as far as this module takes it.
//!
//! The module has no transport and cannot acquire one: `wasm32-unknown-unknown` has no
//! sockets, and the core this is built from has no HTTP client in its dependency list at
//! all — sending a request is a `lookup::CitationSource`, and the only implementation
//! that opens a socket is `recite-cli`'s, which is not in this binary. See AGENTS.md.
//!
//! So the page does the talking and this does the thinking. [`lookup_plan`] says what
//! would be sent; the page carries it to a same-origin relay and brings the answer back
//! as an [`Exchange`], which `lint` reads. Splitting it this way is not a workaround for
//! the missing socket — it is what makes the request inspectable. The text `lookup_plan`
//! returns is the exact text that goes out, so the page can put it in front of the
//! writer before anything is sent.
//!
//! The answers come back in through `lint` rather than through an entry point of their
//! own, because what a verdict produces is findings: `lookup-not-found` and the rest go
//! into the report under the reader's own severities, and so into the walkthrough's
//! itinerary.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use wasm_bindgen::prelude::wasm_bindgen;
use wasm_bindgen::JsError;

use recite::data::Tables;
use recite::lint::Linter;
use recite::lookup::{self, CiteKey, Cluster, Verdict};

use crate::{compiled, js};

/// Citations per request, and the same number the relay enforces.
///
/// CourtListener throttles to sixty valid citations a minute. recite's own client sends
/// two hundred at a time and sleeps when the throttle answers; a page with somebody
/// watching it cannot sleep, so it keeps each request inside the per-minute budget
/// instead. At this size no single request can exceed the throttle, which turns a 429
/// from something to wait out into something that should not happen.
///
/// If this and `MAX_CITATIONS` in `src/lookup.js` ever disagree, the larger one produces
/// requests the smaller one rejects. They are the same number for that reason.
const RELAY_CITATIONS_PER_REQUEST: usize = 60;

#[derive(Deserialize, Serialize, Clone)]
pub(crate) struct KeyIn {
    volume: u32,
    reporter: String,
    page: u32,
}

impl KeyIn {
    fn to_key(&self) -> CiteKey {
        CiteKey::new(self.volume, &self.reporter, self.page)
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct RequestOut {
    /// Exactly what the relay will send, one citation per line, and nothing else.
    text: String,
    /// The citations this request carries, to hand back with the answer.
    keys: Vec<KeyIn>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct PlanOut {
    requests: Vec<RequestOut>,
    /// Distinct citations, after the duplicates in the document collapse.
    citations: usize,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct MatchOut {
    case_name: String,
    /// `YYYY-MM-DD` as CourtListener records it; may be empty.
    date_filed: String,
    /// Absent where the date is missing or CourtListener marks it an estimate, which it
    /// does for many older opinions. A year recite is not sure of must not be offered
    /// as one to cite.
    #[serde(skip_serializing_if = "Option::is_none")]
    year: Option<i32>,
    #[serde(skip_serializing_if = "String::is_empty")]
    url: String,
    /// Every reporter this case may be cited to, best first under ALWD. The first is
    /// the default; see `Cluster::alwd_order` for what is dropped and why.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    alternatives: Vec<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct VerdictOut {
    /// The citation as sent, `410 U.S. 113`, which is how the page finds its row again.
    citation: String,
    /// `found`, `notFound`, `ambiguous` or `reporterUnknown`.
    status: &'static str,
    /// CourtListener's own explanation, on `reporterUnknown` only.
    #[serde(skip_serializing_if = "Option::is_none")]
    detail: Option<String>,
    /// One entry for `found`, several for `ambiguous`, none otherwise.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    matches: Vec<MatchOut>,
}

fn match_out(cluster: &Cluster, tables: &Tables) -> MatchOut {
    MatchOut {
        year: cluster.year(),
        alternatives: cluster
            .alwd_order(tables)
            .iter()
            .map(ToString::to_string)
            .collect(),
        case_name: cluster.case_name.clone(),
        date_filed: cluster.date_filed.clone(),
        url: cluster.url.clone(),
    }
}

/// What a lookup of `keys_json` would send, split into requests the API will accept.
///
/// Duplicates collapse and the order is the sorted one, so the same document always
/// produces the same text — a payload the writer has approved once does not change
/// shape underneath them on a re-run.
///
/// # Errors
///
/// When `keys_json` is not a JSON array of citation keys.
///
/// # Panics
///
/// Never: every key a request holds was taken from the map it is looked up in.
#[wasm_bindgen]
pub fn lookup_plan(keys_json: &str) -> Result<String, JsError> {
    let incoming: Vec<KeyIn> = serde_json::from_str(keys_json).map_err(js)?;
    let by_key: BTreeMap<CiteKey, KeyIn> = incoming.into_iter().map(|k| (k.to_key(), k)).collect();
    let keys: Vec<&CiteKey> = by_key.keys().collect();

    let requests = lookup::batch_of(&keys, RELAY_CITATIONS_PER_REQUEST)
        .into_iter()
        .map(|chunk| {
            let (text, _) = lookup::render_batch(&chunk);
            RequestOut {
                text,
                keys: chunk
                    .iter()
                    .map(|k| by_key.get(*k).expect("batched from this map").clone())
                    .collect(),
            }
        })
        .collect();

    serde_json::to_string(&PlanOut {
        requests,
        citations: by_key.len(),
    })
    .map_err(js)
}

/// A full case citation, assembled from what a lookup answered.
///
/// Held apart from [`MatchOut`] rather than added to it, and that separation is the
/// point rather than tidiness. The report is a report of the *document*: every string
/// in it either came out of the writer's file or is a judgement recite made about one.
/// A citation assembled from a database answer is neither, and the moment it sits
/// beside `snippet` and `suggestion` it also sits in the JSON the page exports, where
/// nothing distinguishes a line recite read from a line recite wrote. It is also work
/// nobody has asked for until they ask: a sixty-citation brief re-lints on every
/// settings change, and this is built when a reader opens the panel.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct CiteOut {
    /// The case name exactly as CourtListener gave it — not abbreviated, not corrected.
    ///
    /// recite has no case-name abbreviator to call: `rules::case_name` reports on the
    /// words of a name the scanner found and rebuilds nothing, so an abbreviation
    /// performed here would be invented rather than applied. The panel says whose
    /// spelling this is. Its own field rather than part of `rest` because whether a full
    /// citation's case name is set in italics is a *document type* question and not a
    /// schema one, and answering it is the page's.
    #[serde(skip_serializing_if = "String::is_empty")]
    case_name: String,
    /// Everything after the name, the separating comma included: `", 410 U.S. 113
    /// (1973)"`. Joining the two halves is a citation-form decision, which is why the
    /// comma is here and not in the page. Where the answer carries no name at all it
    /// begins with the volume instead.
    #[serde(skip_serializing_if = "String::is_empty")]
    rest: String,
    /// The `volume reporter page` this form is built on, on its own, so the page can
    /// leave it out of "also reported at" without inferring which alternative it was.
    #[serde(skip_serializing_if = "String::is_empty")]
    triple: String,
    /// Why there is no citation to offer: `"noCuratedReporter"`, meaning nothing
    /// CourtListener named for this opinion resolves in the tables this manual uses.
    /// That is the ordinary answer for a database identifier — `1973 U.S. LEXIS 159` is
    /// in no reporter table — and the *only* answer under the McGill Guide, whose tables
    /// are Canadian and meet no American reporter.
    #[serde(skip_serializing_if = "Option::is_none")]
    unavailable: Option<&'static str>,
    /// The reporter does not identify the court and the answer cannot supply one:
    /// CourtListener's record carries no court, and guessing one from the reporter's
    /// court classes is exactly what `court_required` exists to forbid.
    ///
    /// Where it is true, `rest` carries a literal `[court]` where the abbreviation goes,
    /// so the line reads as visibly unfinished rather than as a citation with a silent
    /// hole in it. That stops the eye; it does not round-trip through recite, whose
    /// parenthetical parser is defeated by the bracket. The panel's own sentence beside
    /// the line is what tells the reader what to do.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    court_unknown: bool,
    /// No year in the parenthetical: the date is missing, is not a date, or
    /// CourtListener marks it an estimate. The same rule `MatchOut::year` already
    /// follows — a year recite is not sure of must not be offered as one to cite.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    year_unknown: bool,
}

/// The full citation for every opinion a lookup found, under the reader's own manual.
///
/// Its own entry point rather than a field on the report, for the reason `CiteOut`
/// gives. The exchanges come back in raw rather than digested so that the bytes
/// CourtListener sent are read in exactly one place — `merge_verdicts`, the same
/// function the lint uses.
///
/// `config_toml` and `current_year` are taken so the call goes through the compiled
/// configuration the lint has just used: a cache hit rather than a second compilation,
/// and — the part that matters for correctness — a reporter the reader added with
/// `[[reporters]]` is in the tables here too.
///
/// The schema chooses which reporter and court tables apply, and that is the whole of
/// it: ALWD, the Bluebook and the Indigo Book are identical on every behavioural field
/// recite models for a full case citation, and the case name is CourtListener's,
/// passed through untouched. Under McGill the tables are Canadian, no American reporter
/// resolves, and the honest answer is that there is no line to give.
///
/// # Errors
///
/// When `lookups_json` is not the JSON the relay's exchanges come back as, or when
/// `config_toml` is not a valid configuration.
#[wasm_bindgen]
pub fn lookup_cites(
    config_toml: &str,
    current_year: i32,
    lookups_json: &str,
) -> Result<String, JsError> {
    let exchanges = exchanges_from(lookups_json)?;
    compiled::with_compiled(config_toml, current_year, |linter| {
        let verdicts = merge_verdicts(&exchanges);
        let out: BTreeMap<String, Vec<CiteOut>> = verdicts
            .iter()
            .map(|(key, verdict)| {
                // The same traversal `verdicts_out` makes, deliberately: the page joins
                // `cites[key][i]` to `lookups[key].matches[i]` by position, and that
                // join holds only while both walk the same clusters in the same order.
                let cites = verdict
                    .clusters()
                    .iter()
                    .map(|cl| cite_out(cl, linter))
                    .collect();
                (key.to_string(), cites)
            })
            .collect();
        serde_json::to_string(&out).map_err(js)
    })?
}

/// Assemble one citation from one opinion. See [`lookup_cites`] for what the schema
/// reaches and [`CiteOut`] for what the answer cannot say.
fn cite_out(cluster: &Cluster, linter: &Linter) -> CiteOut {
    use std::fmt::Write as _;

    let year = cluster.year();

    // The same list `MatchOut::alternatives` carries, best first under ALWD — which is
    // the only ordering recite has, and which is why the panel labels the line with the
    // manual rather than letting it pass as an unqualified answer. Empty is a real
    // result rather than a failure: a database identifier, a reporter the tables do not
    // carry, an uncurated entry, or the Canadian tables meeting an American reporter.
    let order = cluster.alwd_order(linter.tables());
    let Some(chosen) = order.first() else {
        return CiteOut {
            case_name: cluster.case_name.clone(),
            rest: String::new(),
            triple: String::new(),
            unavailable: Some("noCuratedReporter"),
            court_unknown: false,
            year_unknown: year.is_none(),
        };
    };

    // Already recite's own spelling — `alwd_order` re-spells through the tables, public
    // domain citations excepted, so that what is offered is what recite would accept.
    // Neither this nor the page may spell it again.
    let reporter = linter.tables().reporter(&chosen.reporter).map(|(r, _)| r);
    let implies_court = reporter.is_some_and(|r| r.implies_court.is_some());
    let court_unknown = reporter.is_some_and(|r| r.court_required) && !implies_court;

    let mut rest = String::new();
    if !cluster.case_name.is_empty() {
        rest.push_str(", ");
    }
    // `ParallelCite`'s own `Display`. Its volume and page are strings on purpose —
    // Roman numerals in the early Nebraska reports, `13301-M` in Connecticut — so
    // nothing here parses them as numbers.
    rest.push_str(&chosen.to_string());
    match (court_unknown, year) {
        (false, Some(y)) => _ = write!(rest, " ({y})"),
        (false, None) => {}
        (true, Some(y)) => _ = write!(rest, " ([court] {y})"),
        (true, None) => rest.push_str(" ([court])"),
    }

    CiteOut {
        case_name: cluster.case_name.clone(),
        rest,
        triple: chosen.to_string(),
        unavailable: None,
        court_unknown,
        year_unknown: year.is_none(),
    }
}

/// One request and the answer it got, as the page carries them back.
///
/// The page holds these rather than a digested form of them, so that a re-lint — after
/// a settings change, say — still has everything the lookup returned without asking
/// CourtListener a second time.
#[derive(Deserialize)]
pub(crate) struct Exchange {
    keys: Vec<KeyIn>,
    status: u16,
    body: String,
}

/// The exchanges a caller carried back, or none. `""` and `"[]"` both mean none.
pub(crate) fn exchanges_from(json: &str) -> Result<Vec<Exchange>, JsError> {
    if json.trim().is_empty() {
        return Ok(Vec::new());
    }
    serde_json::from_str(json).map_err(js)
}

/// Every verdict across every exchange.
///
/// The spans are re-derived rather than carried across the boundary and back:
/// `render_batch` is a function of the keys alone, so the same keys give the same text
/// and the same offsets. One less thing for a caller to get wrong.
///
/// An exchange that cannot be read is skipped rather than raised. A lookup is an extra,
/// and an extra that stops a document being linted is worse than no extra; the page has
/// already reported whatever went wrong at the time it went wrong.
pub(crate) fn merge_verdicts(exchanges: &[Exchange]) -> BTreeMap<CiteKey, Verdict> {
    let mut all = BTreeMap::new();
    for exchange in exchanges {
        let owned: Vec<CiteKey> = exchange.keys.iter().map(KeyIn::to_key).collect();
        let keys: Vec<&CiteKey> = owned.iter().collect();
        let (_, spans) = lookup::render_batch(&keys);
        if let Ok(verdicts) = lookup::parse_batch(exchange.status, &exchange.body, &keys, &spans) {
            all.extend(verdicts);
        }
    }
    all
}

/// The verdicts as the walkthrough shows them, keyed by citation.
pub(crate) fn verdicts_out(
    verdicts: &BTreeMap<CiteKey, Verdict>,
    tables: &Tables,
) -> BTreeMap<String, VerdictOut> {
    verdicts
        .iter()
        .map(|(key, verdict)| {
            let (status, detail) = match verdict {
                Verdict::Found(_) => ("found", None),
                Verdict::NotFound => ("notFound", None),
                Verdict::Ambiguous(_) => ("ambiguous", None),
                Verdict::ReporterUnknown(why) => ("reporterUnknown", Some(why.clone())),
            };
            let citation = key.to_string();
            (
                citation.clone(),
                VerdictOut {
                    citation,
                    status,
                    detail,
                    matches: verdict
                        .clusters()
                        .iter()
                        .map(|cl| match_out(cl, tables))
                        .collect(),
                },
            )
        })
        .collect()
}
