//! The picker's half of `recite-connect`, for the page.
//!
//! The page has the `fetch`, the timer and the tokens; this has the thinking. One entry
//! point, `connect(op, args)`, takes and returns JSON. Opening a document and listing a
//! folder are machines (`recite_connect::Open`, `List`) that the page drives: an op
//! starts one and says what to do first, `feed` hands it an answer and says what to do
//! next, and the machine travels back and forth as JSON because this module keeps
//! nothing between calls. What order to ask in, how many pages to read, how long to sit
//! out a throttle and what an answer means are decided here, exactly as they are for the
//! command line, which drives the same machines. The ops and their argument names are
//! the contract, pinned by `tests/contract.rs`.
//!
//! Nothing here opens a connection, and nothing here holds a token: `token-may-go-to`
//! answers whether the page may attach one to a URL, and the page does the attaching.

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use wasm_bindgen::prelude::wasm_bindgen;
use wasm_bindgen::JsError;

use recite_connect::{
    Answer, Backend, Entry, Hosts, Limits, List, Locator, Machine, Open, Place, Refusal, Source,
    Step,
};

/// A machine the page is holding between calls. Externally tagged, `{"open": …}`: a
/// tag serde has to look for inside the object makes it buffer the whole machine and
/// compile a second deserializer for every type in it, which weighed 40 KB here.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum Held {
    Open(Box<Open>),
    List(Box<List>),
}

/// Run one protocol step. `args` is a JSON object; what it must hold depends on `op`.
///
/// | op | takes | gives |
/// |---|---|---|
/// | `locator` | `text` | a locator, or `null` for a search query |
/// | `roots` | `sources` | the folder entries at the top of each source |
/// | `open-link` | `locator`, `describe?`, `hosts`, `limits` | `{held, step}` |
/// | `open-entry` | `entry`, `refresh?`, `hosts`, `limits` | `{held, step}` |
/// | `list` | `place`, `source`, `path?`, `hosts`, `limits` | `{held, step}` |
/// | `feed` | `held`, `answer` | `{held, step}` |
/// | `search` | `query`, `sources`, `hosts` | one request per backend |
/// | `recent` | `sources`, `hosts` | one request per backend |
/// | `parse-entries` | `backend`, `hint`, `url`, `answer` | `{ok: listing}` or `{refused, message}` |
/// | `merge` | `groups`, `query` | one ranked list |
/// | `token-may-go-to` | `url`, `backend`, `hosts` | `{ok: bool, why?}` |
///
/// A `step` is `{send: request}`, `{wait: {ms, request}}`, `{done: …}` or
/// `{refused: …, message}`. Opening is done with `{what: "document", entry, file_name,
/// display_path}` — the bytes of the last answer are the document — or `{what:
/// "folder", entry}`, or `{what: "described", entry}` when `describe` was asked for.
/// Listing is done with `{entries, truncated}`.
///
/// # Errors
///
/// When `args` is not JSON, when a field the operation needs is missing or is not the
/// shape the table gives it, or when `op` is not one of the operations above. A refusal
/// is not an error: it is an answer, `{refused, message}`.
#[wasm_bindgen]
pub fn connect(op: &str, args: &str) -> Result<String, JsError> {
    let v: Value = serde_json::from_str(args).map_err(crate::js)?;
    let out = match op {
        "locator" => json!(Locator::parse(text(&v, "text")?)),
        "roots" => json!(recite_connect::roots(&field::<Vec<Source>>(&v, "sources")?)),
        "open-link" => {
            let locator = field::<Locator>(&v, "locator")?;
            let started = if v["describe"].as_bool().unwrap_or(false) {
                Open::describe(locator, hosts(&v)?, limits(&v)?)
            } else {
                Open::link(locator, hosts(&v)?, limits(&v)?)
            };
            held(Held::Open(Box::new(started.0)), step(started.1))
        }
        "open-entry" => {
            let (m, s) = Open::entry(
                field::<Entry>(&v, "entry")?,
                v["refresh"].as_bool().unwrap_or(false),
                hosts(&v)?,
                limits(&v)?,
            );
            held(Held::Open(Box::new(m)), step(s))
        }
        "list" => {
            let path: Option<Vec<String>> = optional(&v, "path")?;
            let (m, s) = List::start(
                field::<Place>(&v, "place")?,
                field::<Source>(&v, "source")?,
                path.unwrap_or_default(),
                hosts(&v)?,
                limits(&v)?,
            );
            held(Held::List(Box::new(m)), step(s))
        }
        "feed" => {
            let answer = field::<Answer>(&v, "answer")?;
            match field::<Held>(&v, "held")? {
                Held::Open(mut m) => {
                    let s = step(m.feed(answer));
                    held(Held::Open(m), s)
                }
                Held::List(mut m) => {
                    let s = step(m.feed(answer));
                    held(Held::List(m), s)
                }
            }
        }
        "search" => json!(recite_connect::search_requests(
            text(&v, "query")?,
            &field::<Vec<Source>>(&v, "sources")?,
            &hosts(&v)?
        )),
        "recent" => json!(recite_connect::recent_requests(
            &field::<Vec<Source>>(&v, "sources")?,
            &hosts(&v)?
        )),
        // A search or a recent list is one request per backend, run in parallel and
        // merged; no sequence to hold, so its answers are read one at a time.
        "parse-entries" => refusable(
            recite_connect::parse_entries(
                field::<Backend>(&v, "backend")?,
                field::<Source>(&v, "hint")?,
                None,
                v["url"].as_str().unwrap_or(""),
                &field::<Answer>(&v, "answer")?,
            )
            .map(|mut l| {
                recite_connect::sort_listing(&mut l.entries);
                l
            }),
        ),
        "merge" => json!(recite_connect::merge(
            field::<Vec<Vec<Entry>>>(&v, "groups")?,
            v["query"].as_str().unwrap_or("")
        )),
        "token-may-go-to" => {
            match recite_connect::token_may_go_to(
                text(&v, "url")?,
                field::<Backend>(&v, "backend")?,
                &hosts(&v)?,
            ) {
                Ok(()) => json!({ "ok": true }),
                Err(why) => json!({ "ok": false, "why": why }),
            }
        }
        other => return Err(crate::js(format!("unknown connect op {other:?}"))),
    };
    serde_json::to_string(&out).map_err(crate::js)
}

fn held(machine: Held, step: Value) -> Value {
    json!({ "held": machine, "step": step })
}

/// A step as the page reads it; a refusal carries its sentence, which is Rust's to
/// word.
fn step<T: Serialize>(s: Step<T>) -> Value {
    match s {
        Step::Refused(r) => json!({ "refused": r, "message": r.to_string() }),
        other => json!(other),
    }
}

fn refusable<T: Serialize>(r: Result<T, Refusal>) -> Value {
    match r {
        Ok(t) => json!({ "ok": t }),
        Err(r) => json!({ "refused": r, "message": r.to_string() }),
    }
}

fn text<'a>(v: &'a Value, key: &str) -> Result<&'a str, JsError> {
    v[key]
        .as_str()
        .ok_or_else(|| crate::js(format!("connect: {key} must be a string")))
}

fn field<T: DeserializeOwned>(v: &Value, key: &str) -> Result<T, JsError> {
    serde_json::from_value(v[key].clone()).map_err(|e| crate::js(format!("connect: {key}: {e}")))
}

fn optional<T: DeserializeOwned>(v: &Value, key: &str) -> Result<Option<T>, JsError> {
    if v[key].is_null() {
        return Ok(None);
    }
    field(v, key).map(Some)
}

/// The API hosts the page was told about at boot; the defaults when it says nothing.
fn hosts(v: &Value) -> Result<Hosts, JsError> {
    if v["hosts"].is_null() {
        return Ok(Hosts::default());
    }
    field(v, "hosts")
}

/// The bounds the page runs under. The page reads PDFs; the size limit is its own.
fn limits(v: &Value) -> Result<Limits, JsError> {
    if v["limits"].is_null() {
        return Ok(Limits {
            read_pdf: true,
            ..Limits::default()
        });
    }
    field(v, "limits")
}
