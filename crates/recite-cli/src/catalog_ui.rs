//! `--list-rules` and `--explain`: the catalog, for a reader rather than a run.
//!
//! These answer "what does recite check, and why does it think that?" — a different
//! question from "what is wrong with this brief", and one that reads the catalog and
//! never a document. They are here rather than in the linter because what they produce
//! is a terminal's output: wrapped to a width, coloured if the terminal takes colour,
//! and paged by the reader's own pager.

use std::io::Write;

use recite::catalog::{Catalog, Schema};
use recite::config::Config;
use recite::diagnostic::Severity;
use recite::error::ReciteError;
use recite::lookup;
use recite::report::{Format, Style};

use crate::run::{stdout_err as io, EXIT_OK, EXIT_TOOL_ERROR};

pub fn list_rules(
    out: &mut dyn Write,
    config: &Config,
    format: Format,
    style: Style,
) -> Result<(), ReciteError> {
    let catalog = Catalog::get();
    let schema = config.schema;
    match format {
        Format::Json => {
            let rules: Vec<_> = catalog
                .iter()
                .filter(|r| r.applies(schema))
                .map(|r| {
                    serde_json::json!({
                        "id": r.id,
                        "severity": config.severity(&r.id).as_str(),
                        "default_severity": catalog.default_severity(&r.id, schema).as_str(),
                        "schema": schema.as_str(),
                        "schema_rule": config.schema_rule(&r.id),
                        "source": r.source(),
                        "topic": r.topic,
                        "title": r.title,
                        "summary": r.summary,
                        "incorrect": r.bad,
                        "correct": r.good,
                    })
                })
                .collect();
            let value = serde_json::json!({
                "schema": schema.as_str(),
                "name": catalog.schema_name(schema),
                "edition": catalog.conventions(schema).edition,
                "system": catalog.conventions(schema).system.as_str(),
                "rules": rules,
            });
            writeln!(
                out,
                "{}",
                serde_json::to_string_pretty(&value).expect("a JSON value always serialises")
            )
            .map_err(io)?;
        }
        _ => {
            let edition = &catalog.conventions(schema).edition;
            writeln!(out, "{}", style.bold(edition)).map_err(io)?;
            writeln!(out).map_err(io)?;
            let width = catalog.ids_for(schema).map(|i| i.len()).max().unwrap_or(24);
            let applicable = catalog.iter().filter(|r| r.applies(schema));
            for r in applicable {
                let sev = config.severity(&r.id);
                writeln!(
                    out,
                    "{:width$}  {:7}  {:10}  {}",
                    style.bold(&r.id),
                    style.severity(sev),
                    style.cyan(&config.schema_rule(&r.id)),
                    style.dim(&r.topic),
                    width = width + if style.color { 8 } else { 0 },
                )
                .map_err(io)?;
            }
            writeln!(out).map_err(io)?;
            writeln!(
                out,
                "{}",
                style.dim(&format!(
                    "{} rules.\n\
                     Check the rule numbers against your edition of the manual \u{2014} editions\n\
                     renumber \u{2014} and correct any that differ with [schema_rules] in\n\
                     recite.toml. The topic on the right is edition-independent.",
                    catalog.ids_for(schema).count()
                ))
            )
            .map_err(io)?;
        }
    }
    Ok(())
}

pub fn explain(
    out: &mut dyn Write,
    rule: &str,
    config: &Config,
    style: Style,
) -> Result<u8, ReciteError> {
    use std::fmt::Write as _;

    let catalog = Catalog::get();
    let schema = config.schema;
    let Some(meta) = catalog.rule(rule) else {
        let near: Vec<&str> = catalog
            .ids()
            .filter(|id| id.contains(rule) || rule.contains(*id))
            .collect();
        eprintln!("recite: no rule {rule:?}");
        if !near.is_empty() {
            eprintln!("Did you mean: {}", near.join(", "));
        }
        return Ok(EXIT_TOOL_ERROR);
    };
    // A rule this manual does not state has no number, no severity and no standing here.
    // Printing it under this schema's name would attribute it to a manual that is silent
    // on it, which is what `--list-rules` already declines to do.
    if !catalog.applies(&meta.id, schema) {
        eprintln!(
            "recite: {} is not a rule of the {}",
            meta.id,
            catalog.schema_name(schema)
        );
        let states: Vec<&str> = Schema::ALL
            .iter()
            .filter(|s| catalog.applies(&meta.id, **s))
            .map(|s| catalog.schema_name(*s))
            .collect();
        if !states.is_empty() {
            eprintln!("It is stated by: {}", states.join(", "));
            eprintln!(
                "Try: recite --schema {} --explain {}",
                Schema::ALL
                    .iter()
                    .find(|s| catalog.applies(&meta.id, **s))
                    .map(|s| s.as_str())
                    .unwrap_or("alwd"),
                meta.id
            );
        }
        return Ok(EXIT_TOOL_ERROR);
    }
    writeln!(out, "{}  {}", style.bold(&meta.id), meta.title).map_err(io)?;
    writeln!(
        out,
        "{}",
        style.cyan(&format!(
            "{} \u{2014} {}",
            config.schema_rule(&meta.id),
            meta.topic
        ))
    )
    .map_err(io)?;
    let effective = config.severity(&meta.id);
    let default = catalog.default_severity(&meta.id, schema);
    let line = if effective == default {
        format!("severity: {effective}")
    } else {
        format!("severity: {effective} (default {default}, changed by your configuration)")
    };
    writeln!(out, "{}", style.dim(&line)).map_err(io)?;
    writeln!(out).map_err(io)?;
    writeln!(out, "{}", wrap(&meta.summary, 88)).map_err(io)?;
    writeln!(out).map_err(io)?;
    // The examples are the rule's, not the manual's. A rule that is off by default is off
    // because the manual accepts what it reports — ALWD 21.2(f) prints `18 U.S.C. § 1965
    // (2012)` as correct — so its counter-examples are not errors under this schema.
    // Keyed on the schema's default, not on the configuration: a rule the user switched
    // off is not off under the manual.
    if default == Severity::Off && effective == Severity::Off {
        let line = format!(
            "Off under the {}: recite does not report the {} marked error unless you switch \
             the rule on.",
            catalog.schema_name(schema),
            if meta.bad.len() == 1 {
                "example"
            } else {
                "examples"
            }
        );
        writeln!(out, "{}", style.dim(&wrap(&line, 88))).map_err(io)?;
    }
    for b in &meta.bad {
        writeln!(out, "  {} {}", style.severity(Severity::Error), b).map_err(io)?;
    }
    for g in &meta.good {
        writeln!(out, "  {}    {}", style.bold("ok"), g).map_err(io)?;
    }
    writeln!(out).map_err(io)?;
    let mut footer = format!(
        "Change the severity with:\n  [severity]\n  \"{}\" = \"off\"        # or \"warning\", \"error\"",
        meta.id
    );
    match meta.source() {
        Some("courtlistener") => {
            let _ = write!(
                footer,
                "\n\nThis finding comes from {}, not from the manual. It is produced only when \
                 {} is set in the environment; --offline or [lookup] enabled = false switches it off.",
                meta.source_label(),
                lookup::API_KEY_ENV
            );
        }
        Some("hierarchy") => {
            let _ = write!(
                footer,
                "\n\nThis finding comes from the {}, not from the manual. It is produced only \
                 once you name the court the document is going to:\n  [authority]\n  court = \"9th Cir.\"",
                meta.source_label()
            );
        }
        Some(other) => {
            let _ = write!(
                footer,
                "\n\nThis finding comes from {other}, not from the manual."
            );
        }
        None => {
            let _ = write!(
                footer,
                "\n\nCorrect the rule number for your edition with:\n  [schema_rules]\n  \"{}\" = \"{}\"",
                meta.id,
                config
                    .schema_rule(&meta.id)
                    .split_once(' ')
                    .map(|(_, n)| n.to_string())
                    .unwrap_or_default()
            );
        }
    }
    writeln!(out, "{}", style.dim(&footer)).map_err(io)?;
    Ok(EXIT_OK)
}

fn wrap(s: &str, width: usize) -> String {
    let mut out = String::new();
    let mut line = 0usize;
    for word in s.split_whitespace() {
        if line > 0 && line + 1 + word.len() > width {
            out.push('\n');
            line = 0;
        } else if line > 0 {
            out.push(' ');
            line += 1;
        }
        out.push_str(word);
        line += word.len();
    }
    out
}
