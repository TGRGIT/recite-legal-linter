//! The rule catalog and the court table, for the settings panel and the findings list.

use std::collections::{BTreeMap, BTreeSet};

use serde::Serialize;
use wasm_bindgen::prelude::wasm_bindgen;
use wasm_bindgen::JsError;

use recite::authority::Forum;
use recite::catalog::{Catalog, Schema, System};
use recite::data::Tables;

use crate::js;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct RuleOut {
    id: String,
    /// Severity under each schema after its overlay, keyed by schema id.
    ///
    /// A map rather than one field per manual: recite has four schemas now and gains
    /// them faster than this wire format should have to be rewritten. A rule absent
    /// under a schema is absent from this map, which is how the panel knows not to show
    /// it — `Id.` does not exist in a Canadian document.
    severity: BTreeMap<&'static str, &'static str>,
    /// The manual's own rule number under each schema, keyed the same way.
    refs: BTreeMap<&'static str, String>,
    /// `"courtlistener"` for the rules that come from the database rather than a manual.
    /// They carry no rule number, and they only exist when a lookup has run.
    source: String,
    topic: String,
    area: String,
    title: String,
    summary: String,
    bad: Vec<String>,
    good: Vec<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct SchemaOut {
    id: &'static str,
    name: String,
    edition: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct CatalogOut {
    /// Every schema recite can check against, in its own order.
    schemas: Vec<SchemaOut>,
    rules: Vec<RuleOut>,
    /// Every court that `[authority] court` accepts, for the settings panel to offer.
    /// Only these: a court `Forum::resolve` refuses is a configuration error, and a
    /// picker that offered one would break the next lint.
    courts: Vec<CourtOut>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct CourtOut {
    abbrev: String,
    name: String,
    /// The court table's class: `scotus`, `circuit`, `district`, and so on.
    class: String,
    /// The state or territory, for a state court or a district.
    #[serde(skip_serializing_if = "Option::is_none")]
    place: Option<String>,
}

/// The whole rule catalog: what every rule means, its manual references, and worked
/// examples on both sides.
///
/// # Errors
///
/// Only if the catalog fails to serialise as JSON, which a table of strings does not.
#[wasm_bindgen]
pub fn catalog() -> Result<String, JsError> {
    let c = Catalog::get();
    let out = CatalogOut {
        schemas: Schema::ALL
            .iter()
            .map(|&s| SchemaOut {
                id: s.as_str(),
                name: c.schema_name(s).to_string(),
                edition: c.conventions(s).edition.clone(),
            })
            .collect(),
        rules: c
            .iter()
            .map(|r| RuleOut {
                id: r.id.clone(),
                // Only the schemas the rule exists under. An absent key is the panel's
                // signal that there is nothing to show, which is stronger than a
                // severity of "off" — the rule does not exist there at all.
                severity: Schema::ALL
                    .iter()
                    .filter(|&&s| r.applies(s))
                    .map(|&s| (s.as_str(), c.default_severity(&r.id, s).as_str()))
                    .collect(),
                refs: Schema::ALL
                    .iter()
                    .filter(|&&s| r.applies(s))
                    .map(|&s| (s.as_str(), r.schema_number(s).to_string()))
                    .filter(|(_, n)| !n.is_empty())
                    .collect(),
                source: r.source.clone(),
                area: area_of(&r.topic),
                topic: r.topic.clone(),
                title: r.title.clone(),
                summary: r.summary.clone(),
                bad: r.bad.clone(),
                good: r.good.clone(),
            })
            .collect(),
        courts: forum_courts(),
    };
    serde_json::to_string(&out).map_err(js)
}

/// The courts a document can be going to, in the court table's order, each once.
///
/// The American tables only: the mandatory/persuasive analysis is stated for the
/// American manuals and not for McGill.
fn forum_courts() -> Vec<CourtOut> {
    let tables = Tables::builtin(System::Us);
    let mut seen = BTreeSet::new();
    tables
        .courts()
        .iter()
        .filter_map(|c| Forum::resolve(&c.abbrev, &tables).ok())
        .filter(|f| seen.insert(f.abbrev.clone()))
        .map(|f| CourtOut {
            abbrev: f.abbrev,
            name: f.name,
            class: f.class,
            place: f.place,
        })
        .collect()
}

/// The part of a topic before the em dash — `"cases — reporter series"` groups under
/// `"cases"`. The catalog writes topics that way throughout, so this is a split, not a
/// lookup table that could drift out of date.
fn area_of(topic: &str) -> String {
    topic
        .split('\u{2014}')
        .next()
        .unwrap_or(topic)
        .trim()
        .to_string()
}
