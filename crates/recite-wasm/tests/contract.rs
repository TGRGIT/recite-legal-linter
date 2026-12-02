//! The contract with the page.
//!
//! Everything this module hands JavaScript is a JSON string, so every field name in it is
//! load-bearing and none of them is checked by a compiler. Rename `schemaRule` to
//! `schema_rule` and the Rust still builds, the wasm still builds, the page still loads,
//! and every finding renders with an empty rule reference. That is the failure this file
//! exists to catch.
//!
//! It runs on the host. `crate-type` includes `rlib` for exactly this reason: these are
//! ordinary functions over `&[u8]` and `&str`, and nothing about them needs a browser.
//! The one thing that does — the UTF-16 conversion — has its own file, `offsets.rs`.

use serde_json::{json, Value};

use recite::{Config, Host, Linter};

const YEAR: i32 = 2026;

fn lint_text(text: &str) -> Value {
    let json = recite_wasm::lint(text.as_bytes(), "brief.txt", "", YEAR, "[]")
        .expect("linting plain text cannot fail");
    serde_json::from_str(&json).expect("the module emits valid JSON")
}

/// Every key `public/assets/*.js` reads off a report, in the spelling it reads it.
///
/// Taken from the consumers, not from the producer: `render.js`, `walkthrough.js`,
/// `lookups.js` and `app.js` between them name these, and a report missing one renders
/// something wrong rather than failing.
#[test]
fn a_report_carries_every_field_the_page_reads() {
    // A correct full citation first, so that the wrong one after it — which is what the
    // corrections are about — has an antecedent and so can be offered a short form.
    let r = lint_text(
        "Doe v. Roe, 400 F.3d 100, 102 (7th Cir. 2005). The court went on. \
         Doe v. Roe, 400 F.3rd 100, 105 (7th Cir. 2005). Id.. at 106.",
    );

    // Always present.
    for key in [
        "path",
        "format",
        "schema",
        "schemaName",
        "schemaEdition",
        "documentType",
        "stats",
        "readWarnings",
        "diagnostics",
        "blocks",
        "citations",
        "corrections",
        "authorities",
    ] {
        assert!(r.get(key).is_some(), "the report has no {key:?}: {r}");
    }
    // Omitted when empty, which the page relies on: an absent `lookups` is how it knows
    // nothing was verified, as distinct from everything having been checked and found.
    assert!(
        r.get("lookups").is_none(),
        "a run with no verdicts should carry no lookups: {}",
        r["lookups"]
    );

    for key in ["blocks", "bytes", "citations", "errors", "warnings"] {
        assert!(r["stats"].get(key).is_some(), "stats has no {key:?}");
    }

    let d = r["diagnostics"]
        .as_array()
        .and_then(|a| a.first())
        .expect("this document produces findings");
    for key in [
        "rule",
        "severity",
        "message",
        "schemaRule",
        "block",
        "start",
        "end",
        "snippet",
    ] {
        assert!(d.get(key).is_some(), "a finding has no {key:?}: {d}");
    }

    let b = r["blocks"]
        .as_array()
        .and_then(|a| a.first())
        .expect("a block");
    for key in ["index", "label", "kind", "text"] {
        assert!(b.get(key).is_some(), "a block has no {key:?}: {b}");
    }
    // `emphasis` and `page` are omitted when they say nothing: plain text carries no
    // formatting, and only a PDF has a page.
    assert!(
        b.get("emphasis").is_none(),
        "plain text claimed emphasis: {b}"
    );

    let c = r["citations"]
        .as_array()
        .and_then(|a| a.first())
        .expect("a citation");
    for key in ["block", "start", "end", "kind"] {
        assert!(c.get(key).is_some(), "a citation has no {key:?}: {c}");
    }
    // A full case citation to a reporter with a page is one a database could resolve,
    // and one the reporter swap can narrow to its `volume reporter page`.
    for key in [
        "volume",
        "reporter",
        "page",
        "tripleStart",
        "tripleEnd",
        "pincite",
    ] {
        assert!(
            c.get(key).is_some(),
            "a resolvable citation has no {key:?}: {c}"
        );
    }

    // The walkthrough's itinerary. `walkthrough.js` reads all of these off each entry;
    // `choices` is omitted when nothing is contested, and pinned in `offsets.rs`.
    let corrections = r["corrections"].as_array().expect("corrections");
    let corr = corrections
        .iter()
        .find(|c| c["original"].as_str().is_some_and(|o| o.contains("F.3rd")))
        .expect("the wrong citation has a correction");
    for key in [
        "citation",
        "findings",
        "original",
        "corrected",
        "edits",
        "shortForms",
    ] {
        assert!(
            corr.get(key).is_some(),
            "a correction has no {key:?}: {corr}"
        );
    }
    let edit = corr["edits"]
        .as_array()
        .and_then(|a| a.first())
        .expect("an edit");
    for key in ["start", "end", "replacement", "rule"] {
        assert!(edit.get(key).is_some(), "an edit has no {key:?}: {edit}");
    }
    assert!(
        !corr["shortForms"].as_array().unwrap().is_empty(),
        "a repeated citation with a pincite should be offered a short form: {corr}"
    );
}

/// The table of authorities as the page reads it: sections of entries, each listing the
/// citations that stand for it, and each citation pointing back at its entry — which is
/// how the page says what an `Id.` or a `supra` means.
#[test]
fn every_id_and_supra_points_at_the_authority_it_stands_for() {
    let r = lint_text(
        "Roe v. Wade, 410 U.S. 113, 164 (1973). Id. at 165.\n\n\
         Richard A. Posner, The Problems of Jurisprudence 45 (1990).\n\n\
         See Posner, supra, at 50. Roe, 410 U.S. at 166.",
    );
    let sections = r["authorities"]["sections"].as_array().expect("sections");
    let titles: Vec<&str> = sections
        .iter()
        .map(|s| s["title"].as_str().unwrap())
        .collect();
    assert_eq!(
        titles,
        ["Cases", "Statutes and Regulations", "Other Authorities"]
    );
    let citations = r["citations"].as_array().unwrap();

    // Every appearance names a citation that points back at the entry listing it.
    let mut seen = Vec::new();
    for (si, section) in sections.iter().enumerate() {
        for (ei, entry) in section["entries"].as_array().unwrap().iter().enumerate() {
            assert!(entry["citation"].is_string(), "{entry}");
            assert!(entry["count"].is_u64(), "{entry}");
            for a in entry["appearances"].as_array().unwrap() {
                let c = &citations[a["citation"].as_u64().unwrap() as usize];
                assert_eq!(c["authority"], serde_json::json!([si, ei]), "{c}");
                seen.push((
                    entry["citation"].as_str().unwrap().to_string(),
                    a["form"].as_str().unwrap().to_string(),
                    c["kind"].as_str().unwrap().to_string(),
                ));
            }
        }
    }
    let has = |needle: &str, form: &str| {
        seen.iter()
            .any(|(cite, f, _)| cite.contains(needle) && f == form)
    };
    assert!(has("Roe v. Wade", "full"), "{seen:?}");
    assert!(has("Roe v. Wade", "id"), "{seen:?}");
    assert!(has("Roe v. Wade", "short"), "{seen:?}");
    assert!(has("Posner", "full"), "{seen:?}");
    assert!(has("Posner", "supra"), "{seen:?}");
}

/// The Authorities tab prints `citation` as the module hands it over, so the entry it
/// shows for an annotated code is the one `recite --toa` prints: with the publisher ALWD
/// 21.2(f) puts in the parenthetical, not the year alone.
#[test]
fn a_code_reaches_the_page_with_its_publisher() {
    let r = lint_text(
        "Under the statute, Mass. Gen. Laws Ann. ch. 272, \u{a7} 53 (West 2026), it is a crime.",
    );
    let statutes = r["authorities"]["sections"]
        .as_array()
        .expect("sections")
        .iter()
        .find(|s| s["title"] == "Statutes and Regulations")
        .expect("a statutes section");
    let entries: Vec<&str> = statutes["entries"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["citation"].as_str().unwrap())
        .collect();
    assert_eq!(
        entries,
        ["Mass. Gen. Laws Ann. ch. 272, \u{a7} 53 (West 2026)"]
    );
}

/// And the publisher in that entry is not a name a `supra` can mean. The page labels a
/// `supra` with the entry it points at — "supra — refers to …" — and `West, supra` after
/// Robin West's article refers to the article, not to the code from West cited between.
#[test]
fn a_supra_naming_an_author_is_not_pointed_at_a_publisher() {
    let r = lint_text(
        "Robin West, Jurisprudence and Gender, 55 U. Chi. L. Rev. 1, 5 (1988).\n\n\
         See Mass. Gen. Laws Ann. ch. 272, \u{a7} 53 (West 2026).\n\n\
         West, supra, at 7.",
    );
    let sections = r["authorities"]["sections"].as_array().expect("sections");
    let supra = r["citations"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["kind"] == "supra")
        .expect("a supra");
    let at = supra["authority"].as_array().expect("a traced supra");
    let (si, ei) = (at[0].as_u64().unwrap(), at[1].as_u64().unwrap());
    let entry = &sections[si as usize]["entries"][ei as usize];
    assert_eq!(
        entry["citation"], "Robin West, Jurisprudence and Gender",
        "{supra}"
    );
}

/// `elapsedMs` is the page's, not the module's.
///
/// The module has no clock — `Instant::now()` panics on the target it is built for — so
/// it reports no timings at all and the page measures the whole call with
/// `performance.now()`. A report that started carrying one would mean somebody had put a
/// clock back into the linter.
#[test]
fn the_report_claims_no_timings() {
    let r = lint_text("Roe v. Wade, 410 U.S. 113, 164 (1973).");
    assert!(r.get("elapsedMs").is_none(), "the module timed something");
    assert!(r["stats"].get("readMs").is_none());
    assert!(r["stats"].get("parseMs").is_none());
    assert!(r["stats"].get("rulesMs").is_none());
}

/// A correct citation produces nothing, through the same path the page uses.
///
/// The corpus asserts this of `Linter::lint_str`. This asserts it of `lint`, which is a
/// different route into the same rules and the one every visitor actually takes.
#[test]
fn the_browser_route_agrees_with_the_linter() {
    let text = "Roe v. Wade, 410 U.S. 113, 164 (1973).";
    let r = lint_text(text);
    assert_eq!(
        r["diagnostics"].as_array().map(Vec::len),
        Some(0),
        "a correct citation produced findings: {}",
        r["diagnostics"]
    );

    let linter = Linter::new(Config::default(), Host::in_year(YEAR));
    let native = linter.lint_str(text, None).unwrap();
    assert_eq!(
        native.stats.citations,
        r["stats"]["citations"].as_u64().unwrap() as usize
    );
    assert_eq!(
        native.stats.blocks,
        r["stats"]["blocks"].as_u64().unwrap() as usize
    );
}

/// The year arrives from the page, and it has to be used.
///
/// A citation dated after the current year is a typo, and which year that is cannot be
/// read from a clock here. If `current_year` were ignored — or defaulted — this passes
/// with either argument.
#[test]
fn the_year_the_page_supplies_is_the_year_that_is_used() {
    let text = "Doe v. Roe, 400 F.3d 100 (7th Cir. 2030).";
    let fired = |year: i32| -> Vec<String> {
        let json = recite_wasm::lint(text.as_bytes(), "b.txt", "", year, "[]").unwrap();
        let v: Value = serde_json::from_str(&json).unwrap();
        v["diagnostics"]
            .as_array()
            .unwrap()
            .iter()
            .map(|d| d["rule"].as_str().unwrap_or_default().to_string())
            .collect()
    };
    assert!(
        fired(2026).iter().any(|r| r == "date-future"),
        "2030 should be in the future in 2026: {:?}",
        fired(2026)
    );
    assert!(
        !fired(2035).iter().any(|r| r == "date-future"),
        "2030 should not be in the future in 2035: {:?}",
        fired(2035)
    );
}

/// The settings panel sends a `recite.toml`, and a bad one must be an error rather than
/// a silently ignored one.
#[test]
fn the_configuration_is_read_and_a_broken_one_is_refused() {
    let json = recite_wasm::lint(
        b"Doe v. Roe, 400 F.3rd 100 (7th Cir. 2005).",
        "b.txt",
        "[severity]\n\"reporter-ordinal-form\" = \"off\"\n",
        YEAR,
        "[]",
    )
    .expect("a valid configuration");
    let v: Value = serde_json::from_str(&json).unwrap();
    let rules: Vec<&str> = v["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|d| d["rule"].as_str())
        .collect();
    assert!(
        !rules.contains(&"reporter-ordinal-form"),
        "a rule switched off in the settings still fired: {rules:?}"
    );

    // A malformed configuration is refused, but that cannot be asserted here: the error
    // is a `JsError`, and constructing one calls a wasm-bindgen import that panics with
    // "cannot call wasm-bindgen imported functions on non-wasm targets". The refusal
    // itself is `Config::parse_str`'s and is tested in the core.
}

/// The catalog the settings panel is built from.
#[test]
fn the_catalog_carries_what_the_settings_panel_reads() {
    let v: Value = serde_json::from_str(&recite_wasm::catalog().unwrap()).unwrap();
    let rule = v["rules"]
        .as_array()
        .and_then(|a| a.first())
        .expect("a rule");
    for key in [
        "id", "area", "topic", "title", "summary", "bad", "good", "refs", "severity", "source",
    ] {
        assert!(
            rule.get(key).is_some(),
            "a catalog rule has no {key:?}: {rule}"
        );
    }
    let schema = v["schemas"]
        .as_array()
        .and_then(|a| a.first())
        .expect("a schema");
    for key in ["id", "name", "edition"] {
        assert!(
            schema.get(key).is_some(),
            "a schema has no {key:?}: {schema}"
        );
    }
}

/// Every court the settings panel offers as the forum is one the linter accepts. A
/// court it refused would be a configuration error, and the page would stop linting the
/// moment somebody picked it.
#[test]
fn every_court_offered_as_the_forum_is_accepted() {
    let v: Value = serde_json::from_str(&recite_wasm::catalog().unwrap()).unwrap();
    let courts = v["courts"].as_array().expect("courts");
    assert!(courts.len() > 100, "{} courts", courts.len());
    for key in ["abbrev", "name", "class"] {
        assert!(courts[0].get(key).is_some(), "a court has no {key:?}");
    }
    let abbrevs: Vec<&str> = courts
        .iter()
        .map(|c| c["abbrev"].as_str().unwrap())
        .collect();
    for wanted in ["U.S.", "9th Cir.", "N.D. Cal.", "Cal.", "Cal. Ct. App."] {
        assert!(abbrevs.contains(&wanted), "{wanted} is not offered");
    }
    for abbrev in abbrevs {
        let config = format!("[authority]\ncourt = {abbrev:?}\n");
        recite_wasm::lint(b"Nothing.", "brief.txt", &config, YEAR, "[]")
            .unwrap_or_else(|_| panic!("{abbrev} is offered but refused"));
    }
}

/// A mandatory authority carries the courts it is mandatory through; nothing else does.
#[test]
fn a_mandatory_authority_carries_its_chain() {
    let json = recite_wasm::lint(
        b"Roe v. Wade, 410 U.S. 113 (1973). Doe v. Roe, 400 F.3d 100 (7th Cir. 2005).",
        "brief.txt",
        "[authority]\ncourt = \"N.D. Cal.\"\n",
        YEAR,
        "[]",
    )
    .unwrap();
    let r: Value = serde_json::from_str(&json).unwrap();
    assert_eq!(r["authorities"]["forum"], "N.D. Cal.");
    let cases = r["authorities"]["sections"][0]["entries"]
        .as_array()
        .unwrap();
    let roe = cases
        .iter()
        .find(|e| e["citation"].as_str().unwrap().contains("Wade"))
        .unwrap();
    assert_eq!(roe["level"], "mandatory");
    let chain: Vec<(&str, &str)> = roe["chain"]
        .as_array()
        .unwrap()
        .iter()
        .map(|l| (l["court"].as_str().unwrap(), l["role"].as_str().unwrap()))
        .collect();
    assert_eq!(
        chain,
        [
            ("U.S.", "cited"),
            ("9th Cir.", "via"),
            ("N.D. Cal.", "forum")
        ]
    );
    assert_eq!(roe["chain"][0]["overNext"], "hears appeals from");
    assert!(roe["chain"][1]["name"]
        .as_str()
        .unwrap()
        .contains("Ninth Circuit"));
    let doe = cases
        .iter()
        .find(|e| e["citation"].as_str().unwrap().contains("7th Cir."))
        .unwrap();
    assert_eq!(doe["level"], "persuasive");
    assert!(doe.get("chain").is_none(), "{doe}");
}

/// The plan the consent dialog shows is the request that will be sent, not a description
/// of one. `web/AGENTS.md` calls this the strongest of the five things that keep
/// verification optional, so it is worth a test on this side too.
#[test]
fn a_lookup_plan_is_the_literal_request() {
    let keys = r#"[{"volume":410,"reporter":"U.S.","page":113},
                   {"volume":347,"reporter":"U.S.","page":483}]"#;
    let v: Value = serde_json::from_str(&recite_wasm::lookup_plan(keys).unwrap()).unwrap();
    assert_eq!(v["citations"], 2);
    let text = v["requests"][0]["text"].as_str().expect("request text");
    // A blank line between citations, not a single newline: CourtListener runs eyecite
    // over this text, and eyecite reads two citations to the same reporter on adjacent
    // lines as one. See `lookup::render_batch`.
    assert_eq!(text, "347 U.S. 483\n\n410 U.S. 113\n\n");
}

/// What the lookup panel reads once CourtListener has answered.
///
/// The exchange is carried back raw, as the page carries it, and read by the same code
/// the command line uses; what this pins is the spelling of what comes out the other
/// side, keyed by the citation as it was sent.
#[test]
fn a_verified_report_carries_what_the_lookup_panel_reads() {
    let exchange = r#"[{
        "keys": [{"volume": 400, "reporter": "F.3d", "page": 100}],
        "status": 200,
        "body": "[{\"start_index\":0,\"end_index\":12,\"status\":200,\"clusters\":[{\"case_name\":\"Doe v. Roe\",\"date_filed\":\"2005-03-01\",\"absolute_url\":\"/opinion/1/doe/\"}]}]"
    }]"#;
    let json = recite_wasm::lint(
        b"Doe v. Roe, 400 F.3d 100, 105 (7th Cir. 2005).",
        "b.txt",
        "",
        YEAR,
        exchange,
    )
    .expect("a lint with a verdict");
    let r: Value = serde_json::from_str(&json).unwrap();

    let verdict = r["lookups"]
        .get("400 F.3d 100")
        .expect("the verdict is keyed by the citation as sent");
    for key in ["citation", "status", "matches"] {
        assert!(
            verdict.get(key).is_some(),
            "a verdict has no {key:?}: {verdict}"
        );
    }
    assert_eq!(verdict["status"], "found");
    let m = verdict["matches"]
        .as_array()
        .and_then(|a| a.first())
        .expect("a match");
    for key in ["caseName", "dateFiled", "year", "url"] {
        assert!(m.get(key).is_some(), "a match has no {key:?}: {m}");
    }
}

/// A document the page fetched from a source carries where it came from, under the name
/// `app.js` and `export.js` read; a dropped file carries nothing.
#[test]
fn a_fetched_document_carries_its_provenance_and_a_file_does_not() {
    let with = recite_wasm::lint_from(
        b"Roe v. Wade, 410 U.S. 113 (1973).",
        "Motion to Dismiss.docx.txt",
        "",
        YEAR,
        "[]",
        r#"{"origin":"google-drive","url":"https://docs.google.com/document/d/x/edit","revision":"0B9","modified":"2026-09-23T14:02:11Z","fetched_at":"2026-09-23T14:05:00Z"}"#,
    )
    .unwrap();
    let with: Value = serde_json::from_str(&with).unwrap();
    assert_eq!(with["provenance"]["origin"], "google-drive");
    assert_eq!(with["provenance"]["revision"], "0B9");
    // Snake case inside `provenance`, as `app.js` reads it: the struct is the core's, and
    // the core's fields travel under their own names.
    assert_eq!(with["provenance"]["fetched_at"], "2026-09-23T14:05:00Z");
    let without = lint_text("Roe v. Wade, 410 U.S. 113 (1973).");
    assert!(without.get("provenance").is_none(), "{without}");
}

/// The picker drives the protocol crate through one entry point; these are the op names
/// and the shape of what comes back, as `picker.js` reads them.
#[test]
fn the_connect_bridge_speaks_the_pickers_vocabulary() {
    let connect = |op: &str, args: Value| -> Value {
        let out = recite_wasm::connect(op, &args.to_string()).unwrap_or_else(|_| panic!("op {op}"));
        serde_json::from_str(&out).unwrap()
    };
    // A link is a locator; a query is not.
    let loc = connect(
        "locator",
        json!({ "text": "https://docs.google.com/document/d/1234567890abc/edit" }),
    );
    assert_eq!(loc["kind"], "google-file");
    assert!(connect("locator", json!({ "text": "motion dismiss" })).is_null());
    // One request per backend, carrying who must sign it.
    let reqs = connect(
        "search",
        json!({ "query": "motion", "sources": ["google-drive", "onedrive", "sharepoint"] }),
    );
    assert_eq!(reqs.as_array().unwrap().len(), 2);
    for r in reqs.as_array().unwrap() {
        for key in ["backend", "method", "url", "bearer", "headers"] {
            assert!(r.get(key).is_some(), "a request has no {key}: {r}");
        }
    }
    // Roots per source; a listing is a machine the page drives: start it, send what it
    // asks, feed it the answer, and it says what came of it.
    let roots = connect("roots", json!({ "sources": ["google-drive"] }));
    assert_eq!(roots[0]["place"]["kind"], "google-root");
    let started = connect(
        "list",
        json!({ "place": roots[0]["place"], "source": "google-drive", "path": ["My Drive"] }),
    );
    let req = &started["step"]["send"];
    for key in ["backend", "method", "url", "bearer", "headers"] {
        assert!(req.get(key).is_some(), "a request has no {key}: {req}");
    }
    let listed = connect(
        "feed",
        json!({
            "held": started["held"],
            "answer": { "status": 200, "body": r#"{"files":[{"id":"a","name":"Brief.docx","mimeType":"application/vnd.openxmlformats-officedocument.wordprocessingml.document","size":"10"},{"id":"f","name":"Exhibits","mimeType":"application/vnd.google-apps.folder"}]}"# }
        }),
    );
    let entries = listed["step"]["done"]["entries"].as_array().unwrap();
    assert_eq!(entries[0]["kind"], "folder", "folders first: {listed}");
    assert_eq!(entries[1]["path"], json!(["My Drive"]));
    for key in ["source", "id", "name", "path", "kind", "mime", "google_doc"] {
        assert!(
            entries[1].get(key).is_some(),
            "an entry has no {key}: {}",
            entries[1]
        );
    }
    // A refusal carries a sentence to show.
    let started = connect(
        "list",
        json!({ "place": roots[0]["place"], "source": "google-drive" }),
    );
    let refused = connect(
        "feed",
        json!({ "held": started["held"], "answer": { "status": 403, "body": "" } }),
    );
    assert_eq!(refused["step"]["refused"]["reason"], "no-access");
    assert!(refused["step"]["message"]
        .as_str()
        .unwrap()
        .contains("ask its owner"));
    // Opening refuses by size before a byte is downloaded ...
    let small = connect(
        "open-entry",
        json!({ "entry": entries[1], "limits": { "max_bytes": 5, "read_pdf": true } }),
    );
    assert_eq!(small["step"]["refused"]["reason"], "too-large");
    // ... goes straight to the bytes for a Google row, and names the file to lint under.
    let open = connect(
        "open-entry",
        json!({ "entry": entries[1], "limits": { "max_bytes": 500, "read_pdf": true } }),
    );
    assert_eq!(open["step"]["send"]["bearer"], true);
    assert_eq!(open["step"]["send"]["binary"], true);
    let done = connect(
        "feed",
        json!({ "held": open["held"], "answer": { "status": 200, "bytes_read": 10 } }),
    );
    assert_eq!(done["step"]["done"]["what"], "document");
    assert_eq!(done["step"]["done"]["file_name"], "Brief.docx");
    // ... and says so when the page had to stop reading at the limit.
    let over = connect(
        "feed",
        json!({ "held": open["held"], "answer": { "status": 200, "over_limit": true } }),
    );
    assert_eq!(over["step"]["refused"]["reason"], "stopped-at-limit");
    // A refresh goes back to the source for the current revision first.
    let fresh = connect(
        "open-entry",
        json!({ "entry": entries[1], "refresh": true }),
    );
    assert!(
        fresh["step"]["send"]["url"]
            .as_str()
            .unwrap()
            .contains("/drive/v3/files/a?fields="),
        "{fresh}"
    );
    // A throttle is a wait the page sits out, with the request to make after it.
    let wait = connect(
        "feed",
        json!({ "held": fresh["held"], "answer": { "status": 429, "retry_after": "2" } }),
    );
    assert_eq!(wait["step"]["wait"]["ms"], 2000);
    assert_eq!(wait["step"]["wait"]["request"], fresh["step"]["send"]);
    // A link can be described without being downloaded.
    let described = connect("open-link", json!({ "locator": loc, "describe": true }));
    let described = connect(
        "feed",
        json!({
            "held": described["held"],
            "answer": { "status": 200, "body": r#"{"id":"1234567890abc","name":"Motion","mimeType":"application/vnd.google-apps.document"}"# }
        }),
    );
    assert_eq!(described["step"]["done"]["what"], "described");
    assert_eq!(described["step"]["done"]["entry"]["name"], "Motion");
    // Search answers are read one at a time and merged.
    let rows = connect(
        "parse-entries",
        json!({
            "backend": "google", "hint": "google-drive", "url": "",
            "answer": { "status": 200, "body": r#"{"files":[{"id":"b","name":"Motion.docx","mimeType":"application/vnd.openxmlformats-officedocument.wordprocessingml.document"}]}"# }
        }),
    );
    let merged = connect(
        "merge",
        json!({ "groups": [rows["ok"]["entries"]], "query": "motion" }),
    );
    assert_eq!(merged[0]["name"], "Motion.docx");
    // And the token policy answers plainly.
    let ok = connect(
        "token-may-go-to",
        json!({ "url": "https://www.googleapis.com/drive/v3/files/x", "backend": "google" }),
    );
    assert_eq!(ok["ok"], true);
    let no = connect(
        "token-may-go-to",
        json!({ "url": "https://contoso.sharepoint.com/dl", "backend": "microsoft" }),
    );
    assert_eq!(no["ok"], false);
    assert!(no["why"]
        .as_str()
        .unwrap()
        .contains("contoso.sharepoint.com"));
}

/// Every finding inside a citation belongs to that citation's correction, and to no
/// other. Grouping is one sweep in offset order rather than every finding against every
/// citation, and this is the shape that made the old grouping the most expensive thing
/// in the page: one paragraph of cited lines, a finding on each. The corrected text is
/// checked too, because it is now rebuilt from a window around the citation rather than
/// from a copy of the paragraph, and closing the gap after a deletion is what the window
/// has to get right.
#[test]
fn every_finding_in_a_citation_is_claimed_by_its_correction_once() {
    let line = "Doe v. Roe, 400 F.3rd 100, at 105 (7th Cir. 2005); ";
    let r = lint_text(&line.repeat(200));
    let citations = r["citations"].as_array().expect("citations");
    let diagnostics = r["diagnostics"].as_array().expect("diagnostics");
    let corrections = r["corrections"].as_array().expect("corrections");
    assert_eq!(citations.len(), 200, "{}", r["stats"]);
    assert_eq!(corrections.len(), 200);

    let span = |v: &Value| (v["block"].as_u64(), v["start"].as_u64(), v["end"].as_u64());
    let covers = |c: &Value, d: &Value| {
        let (cb, cs, ce) = span(c);
        let (db, ds, de) = span(d);
        cb == db && ds >= cs && de <= ce
    };
    let mut claimed = vec![0usize; diagnostics.len()];
    for corr in corrections {
        let c = &citations[corr["citation"].as_u64().unwrap() as usize];
        for f in corr["findings"].as_array().unwrap() {
            let f = f.as_u64().unwrap() as usize;
            assert!(
                covers(c, &diagnostics[f]),
                "{corr} claims {}",
                diagnostics[f]
            );
            claimed[f] += 1;
        }
        assert_eq!(
            corr["corrected"], "Doe v. Roe, 400 F.3d 100, 105 (7th Cir. 2005)",
            "{corr}"
        );
    }
    for (i, d) in diagnostics.iter().enumerate() {
        let inside = citations.iter().any(|c| covers(c, d));
        assert_eq!(claimed[i], usize::from(inside), "{d}");
    }
}

/// A PDF's footnote reaches the page as a footnote, with the emphasis its reader found:
/// the reading's `note` and its spans' flags are the only source of either.
#[test]
fn a_footnote_keeps_its_kind_and_its_emphasis() {
    let reading = json!({ "blocks": [
        { "page": 1, "text": "The court went on.", "spans": [] },
        { "note": "1", "page": 1, "text": "See Roe v. Wade, 410 U.S. 113 (1973).", "spans": [[4, 15, 1]] },
    ]});
    let json = recite_wasm::lint_document(&reading.to_string(), "brief.pdf", "", YEAR, "[]")
        .expect("linting a PDF's reading cannot fail");
    let r: Value = serde_json::from_str(&json).expect("the module emits valid JSON");
    let note = r["blocks"]
        .as_array()
        .and_then(|b| b.get(1))
        .expect("the footnote's block");
    assert_eq!(note["kind"], "footnote", "{note}");
    assert!(
        note.get("emphasis").is_some(),
        "the footnote's italics were lost: {note}"
    );
}

/// A Markdown file is read as Markdown and rebuilt as one: the correction spliced in and
/// every other byte as it was.
#[test]
fn a_markdown_file_is_rebuilt_with_its_correction() {
    let markdown = "# Brief\n\nDoe v. Roe, 400 F.3rd 100 (7th Cir. 2005).\n";
    let r: Value = serde_json::from_str(
        &recite_wasm::lint(markdown.as_bytes(), "brief.md", "", YEAR, "[]")
            .expect("linting Markdown cannot fail"),
    )
    .expect("the module emits valid JSON");
    assert_eq!(r["format"], "markdown", "{}", r["format"]);
    let (block, start) = r["blocks"]
        .as_array()
        .expect("blocks")
        .iter()
        .find_map(|b| {
            let text = b["text"].as_str()?;
            Some((b["index"].as_u64()?, text.find("F.3rd")?))
        })
        .expect("the block that cites F.3rd");
    let edits = json!([{ "block": block, "start": start, "end": start + 5, "text": "F.3d" }]);
    let rebuilt = recite_wasm::rewrite(markdown.as_bytes(), "brief.md", &edits.to_string())
        .unwrap_or_else(|_| panic!("a Markdown file can be rebuilt"));
    assert_eq!(rebuilt, markdown.replace("F.3rd", "F.3d"));
}
