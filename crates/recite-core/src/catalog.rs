//! The rule catalog: rule identity, default severity, and the mapping onto a
//! citation manual's rule numbers.
//!
//! The catalog ships as TOML (`src/data/catalog.toml`) embedded at compile time. It is
//! parsed once, lazily. Keeping it as data rather than Rust means a law librarian can
//! audit the whole rule-number mapping with `recite --list-rules`, and correct any
//! entry from a `recite.toml` without recompiling.

use std::collections::BTreeMap;
use std::sync::OnceLock;

use serde::{Deserialize, Serialize};

use crate::data;
use crate::diagnostic::Severity;

const CATALOG_TOML: &str = include_str!("data/catalog.toml");

/// The external authorities a rule may cite instead of a manual. Empty means the rule
/// comes from the manual itself, which is all but four of them.
const SOURCES: &[&str] = &["", "courtlistener", "hierarchy"];

/// Which citation manual to check against.
///
/// A schema is more than a set of rule numbers. It selects the reporter and court tables,
/// the conventions the rules read (the versus separator, whether `ibid.` is a citation
/// form, whether `supra` may stand for a case), and which rules apply at all. A rule that
/// does not exist in a manual is not merely turned off under it — it is absent, and no
/// configuration can turn it on. See [`Conventions`] and `catalog.toml`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Schema {
    /// The ALWD Guide to Legal Citation (8th ed.). The default.
    #[default]
    Alwd,
    /// The Bluebook: A Uniform System of Citation (21st ed.).
    Bluebook,
    /// The Indigo Book (2d ed.): a public-domain implementation of the Bluebook's system,
    /// which shares its tables and nearly every rule.
    Indigo,
    /// The Canadian Guide to Uniform Legal Citation (9th ed.), the McGill Guide. The only
    /// schema of the Canadian system, with reporter and court tables of its own.
    McGill,
}

impl Schema {
    /// Every schema, in the order the enum declares them, for a caller that has to
    /// consider each manual in turn.
    pub const ALL: &'static [Schema] = &[
        Schema::Alwd,
        Schema::Bluebook,
        Schema::Indigo,
        Schema::McGill,
    ];

    /// The schema's canonical name, as configuration and `--schema` write it: `alwd`,
    /// `bluebook`, `indigo` or `mcgill`. It keys the schema's section of `catalog.toml`
    /// and is the spelling a rule's `applies_to` uses; [`Schema::parse`] reads it back.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Schema::Alwd => "alwd",
            Schema::Bluebook => "bluebook",
            Schema::Indigo => "indigo",
            Schema::McGill => "mcgill",
        }
    }

    /// The schema a configuration value or `--schema` names, ignoring case and
    /// surrounding whitespace. Besides each canonical name it accepts `bb` and `blue` for
    /// the Bluebook, `indigobook` and `indigo-book` for the Indigo Book, and `canada` and
    /// `canadian` for McGill. `None` for anything else.
    #[must_use]
    pub fn parse(s: &str) -> Option<Schema> {
        match s.trim().to_ascii_lowercase().as_str() {
            "alwd" => Some(Schema::Alwd),
            "bluebook" | "bb" | "blue" => Some(Schema::Bluebook),
            "indigo" | "indigobook" | "indigo-book" => Some(Schema::Indigo),
            "mcgill" | "canada" | "canadian" => Some(Schema::McGill),
            _ => None,
        }
    }

    /// The accepted spellings, for an error message.
    #[must_use]
    pub fn names() -> String {
        Schema::ALL
            .iter()
            .map(|s| format!("{:?}", s.as_str()))
            .collect::<Vec<_>>()
            .join(", ")
    }
}

/// One rule as the catalog describes it: its id, its default severity, its number in each
/// manual, and the prose and examples `--list-rules` and `--explain` print.
///
/// Read from a `[[rule]]` table of `catalog.toml`. The rule numbers are the shipped ones:
/// a project holding a different edition corrects them with `[schema_rules]`, which
/// [`crate::config::Config::schema_rule`] consults first, and this entry stays as it is.
#[derive(Debug, Clone, Deserialize)]
pub struct RuleMeta {
    /// The stable kebab-case identifier, e.g. `"reporter-unknown"`: what a diagnostic's
    /// `rule` carries, and what `[severity]`, `--only` and `--ignore` name.
    pub id: String,
    /// The default severity as the catalog writes it, `"warning"` where the entry gives
    /// none. Never `"off"`: a rule that is off under one manual is switched off by that
    /// schema's overlay instead. [`RuleMeta::default_severity`] parses it, and
    /// [`Catalog::default_severity`] applies the overlay as well.
    #[serde(default = "default_severity_str")]
    pub default: String,
    /// What the rule is about, independent of any edition's numbering, e.g.
    /// `"cases — reporter abbreviation"`. It prints beside the rule number, so that a
    /// finding can be identified even where an edition has renumbered the rule.
    pub topic: String,
    /// A one-line name for the rule, e.g. `"Unrecognised reporter abbreviation"`: the
    /// heading of `--explain`.
    pub title: String,
    /// What the rule checks and why, as a paragraph of prose: the body of `--explain`.
    pub summary: String,
    /// The rule's number in the ALWD Guide (8th ed.), e.g. `"19.4(a)"`. Empty for a rule
    /// ALWD does not state, and for an external rule, which no manual numbers.
    #[serde(default)]
    pub alwd: String,
    /// The rule's number in the Bluebook (21st ed.), e.g. `"R10.3.2, T1"`. Empty for a
    /// rule the Bluebook does not state, and for an external rule.
    #[serde(default)]
    pub bluebook: String,
    /// The rule's number in the Indigo Book (2d ed.), e.g. `"R11.6.2, T1, T3"`. Empty for
    /// a rule the Indigo Book does not state, and for an external rule.
    #[serde(default)]
    pub indigo: String,
    /// The rule's number in the McGill Guide (9th ed.), e.g. `"3.7.2, App C"`. Empty for a
    /// rule the McGill Guide does not state, and for an external rule.
    #[serde(default)]
    pub mcgill: String,
    /// The schemas whose manuals state this rule. Empty means every schema.
    ///
    /// A rule outside this list does not exist for that schema: it is not in
    /// `--list-rules`, it cannot fire, and `--only` cannot resurrect it. That is what
    /// keeps `Id.` out of a Canadian document and `ibid` out of an American one.
    #[serde(default)]
    pub applies_to: Vec<String>,
    /// Counter-examples: text the rule reports, which `--explain` prints marked as
    /// errors. `tests/corpus.rs` checks that the rule fires on each one, wherever it can
    /// be judged from the example alone.
    #[serde(default)]
    pub bad: Vec<String>,
    /// The same kind of text written correctly, which `--explain` offers as the form to
    /// copy. `tests/corpus.rs` checks that the rule is silent on each one.
    #[serde(default)]
    pub good: Vec<String>,
    /// Set on rules that come from an external database rather than the manual —
    /// `"courtlistener"` — so they carry no manual rule number and the offline suites
    /// know to skip them.
    #[serde(default)]
    pub source: String,
}

fn default_severity_str() -> String {
    "warning".to_string()
}

impl RuleMeta {
    /// The rule's default severity before any schema's overlay: `default` parsed, or
    /// [`Severity::Warning`] if it does not parse, which the catalog's tests forbid.
    #[must_use]
    pub fn default_severity(&self) -> Severity {
        Severity::parse(&self.default).unwrap_or(Severity::Warning)
    }

    /// The manual rule number for `schema`, e.g. `"R12.4"`.
    #[must_use]
    pub fn schema_number(&self, schema: Schema) -> &str {
        match schema {
            Schema::Alwd => &self.alwd,
            Schema::Bluebook => &self.bluebook,
            Schema::Indigo => &self.indigo,
            Schema::McGill => &self.mcgill,
        }
    }

    /// Does this rule exist under `schema`?
    #[must_use]
    pub fn applies(&self, schema: Schema) -> bool {
        self.applies_to.is_empty() || self.applies_to.iter().any(|s| s == schema.as_str())
    }

    /// Is this finding produced by an external lookup rather than by a manual rule?
    #[must_use]
    pub fn is_external(&self) -> bool {
        !self.source.is_empty()
    }

    /// What to print where a manual rule number would go, for an external rule.
    #[must_use]
    pub fn source_label(&self) -> &str {
        match self.source.as_str() {
            "courtlistener" => "CourtListener",
            "hierarchy" => "judicial hierarchy",
            other => other,
        }
    }

    /// The external authority's own name, or `None` for an ordinary rule.
    #[must_use]
    pub fn source(&self) -> Option<&str> {
        if self.source.is_empty() {
            None
        } else {
            Some(self.source.as_str())
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
struct CatalogFile {
    rule: Vec<RuleMeta>,
    #[serde(default)]
    schema: BTreeMap<String, Conventions>,
}

/// The citation system a schema belongs to, which selects the reporter and court tables.
///
/// Two schemas of the same system share tables; two of different systems share nothing.
/// `S.C.R.` is not a Canadian reporter and `SCR` is not an American one, and neither
/// table can see the other.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum System {
    /// The United States: ALWD, the Bluebook, the Indigo Book.
    #[default]
    Us,
    /// Canada: the McGill Guide.
    Ca,
}

impl System {
    /// The system's code as `catalog.toml` writes it, `us` or `ca`. It is also the
    /// `system` that `--list-rules --format json` reports.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            System::Us => "us",
            System::Ca => "ca",
        }
    }
}

/// What a rule needs to know about the manual it is checking against.
///
/// Every field here is something the manuals genuinely disagree about, so that a rule can
/// be written once and read the convention rather than being written four times. A
/// difference too large for a parameter — Canadian neutral citations, the bracketed year —
/// is a separate rule gated by `applies_to` instead.
#[derive(Debug, Clone, Deserialize)]
pub struct Conventions {
    /// The manual's name, as printed in `--list-rules`.
    #[serde(default)]
    pub name: String,
    /// The edition, for the summary line.
    #[serde(default)]
    pub edition: String,
    /// Which of a rule's number fields this schema reads.
    #[serde(default)]
    pub rule_field: String,
    /// Which reporter and court tables apply.
    #[serde(default)]
    pub system: System,
    /// The separator between the parties of a case name: `v.` in the United States,
    /// `v` in Canada, where the guide drops the period from most abbreviations.
    #[serde(default = "versus_us")]
    pub versus: String,
    /// Whether abbreviations carry periods at all. McGill writes `SCR`, `Ltd`, `Co`.
    #[serde(default = "yes")]
    pub abbreviation_periods: bool,
    /// The short form for "the same source again": `Id.` in the United States, `ibid`
    /// in Canada. Rules report the form this schema uses and reject the others.
    #[serde(default = "id_us")]
    pub id_keyword: String,
    /// May `supra` stand for a case? ALWD 18.4(b) says no; McGill 1.4.3 says yes.
    #[serde(default)]
    pub supra_may_cite_case: bool,
    /// The number of words above which a quotation is set as a block. `0` where the
    /// manual measures something else, such as McGill's four lines.
    #[serde(default = "fifty")]
    pub block_quote_words: usize,
    /// Whether a signal carries the commas the American manuals give it. ALWD 3.3 and
    /// Indigo R4.6.2 write `See, e.g.,`; McGill 1.3.6 writes `See e.g.` with no
    /// punctuation between the signal and the authority.
    #[serde(default = "yes")]
    pub signal_comma: bool,
    /// Severity overlay: the schema's own default for a rule.
    #[serde(default)]
    pub severity: BTreeMap<String, String>,
}

fn versus_us() -> String {
    "v.".to_string()
}
fn id_us() -> String {
    "Id.".to_string()
}
fn yes() -> bool {
    true
}
fn fifty() -> usize {
    50
}

impl Default for Conventions {
    fn default() -> Self {
        Conventions {
            name: String::new(),
            edition: String::new(),
            rule_field: String::new(),
            system: System::Us,
            versus: versus_us(),
            abbreviation_periods: true,
            id_keyword: id_us(),
            supra_may_cite_case: false,
            block_quote_words: 50,
            signal_comma: true,
            severity: BTreeMap::new(),
        }
    }
}

impl Conventions {
    /// The keyword as it is written when it opens a citation sentence.
    #[must_use]
    pub fn id_capitalised(&self) -> String {
        data::upper_first(&self.id_keyword)
    }

    /// The keyword in the lower case a citation clause takes.
    #[must_use]
    pub fn id_lowercase(&self) -> String {
        data::lower_first(&self.id_keyword)
    }
}

/// The parsed catalog, indexed by rule id.
#[derive(Debug)]
pub struct Catalog {
    rules: BTreeMap<String, RuleMeta>,
    order: Vec<String>,
    schemas: BTreeMap<String, Conventions>,
}

impl Catalog {
    fn load() -> Catalog {
        let parsed: CatalogFile = toml::from_str(CATALOG_TOML)
            .expect("embedded rule catalog is malformed; this is a recite bug");
        let mut rules = BTreeMap::new();
        let mut order = Vec::with_capacity(parsed.rule.len());
        for r in parsed.rule {
            assert!(
                SOURCES.contains(&r.source.as_str()),
                "rule {} names unknown source {:?}; add it to SOURCES",
                r.id,
                r.source
            );
            order.push(r.id.clone());
            if rules.insert(r.id.clone(), r.clone()).is_some() {
                panic!("duplicate rule id in catalog: {}", r.id);
            }
        }
        Catalog {
            rules,
            order,
            schemas: parsed.schema,
        }
    }

    /// The process-wide catalog.
    pub fn get() -> &'static Catalog {
        static CATALOG: OnceLock<Catalog> = OnceLock::new();
        CATALOG.get_or_init(Catalog::load)
    }

    /// The entry for the rule `id`, whichever schemas state it, or `None` if the catalog
    /// has no such rule. [`Catalog::applies`] says whether it exists under a schema.
    #[must_use]
    pub fn rule(&self, id: &str) -> Option<&RuleMeta> {
        self.rules.get(id)
    }

    /// Rules in catalog (documentation) order.
    pub fn iter(&self) -> impl Iterator<Item = &RuleMeta> {
        self.order.iter().filter_map(move |id| self.rules.get(id))
    }

    /// How many rules the catalog holds across every schema, not under any one of them.
    #[must_use]
    pub fn len(&self) -> usize {
        self.rules.len()
    }

    /// Whether the catalog holds no rules at all, which is never true of the embedded one.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.rules.is_empty()
    }

    /// Every rule id, in catalog (documentation) order, whichever schemas state it.
    /// [`Catalog::ids_for`] gives only those of one schema.
    pub fn ids(&self) -> impl Iterator<Item = &str> {
        self.order.iter().map(|s| s.as_str())
    }

    /// The manual's name, e.g. `"ALWD Guide to Legal Citation"`, for a message or the
    /// summary line. The schema's short name if the catalog has no section for it.
    #[must_use]
    pub fn schema_name(&self, schema: Schema) -> &str {
        self.schemas
            .get(schema.as_str())
            .map(|p| p.name.as_str())
            .unwrap_or(schema.as_str())
    }

    /// The conventions `schema` is checked under.
    #[must_use]
    pub fn conventions(&self, schema: Schema) -> &Conventions {
        static FALLBACK: OnceLock<Conventions> = OnceLock::new();
        self.schemas
            .get(schema.as_str())
            .unwrap_or_else(|| FALLBACK.get_or_init(Conventions::default))
    }

    /// The rules that exist under `schema`, in catalog order.
    pub fn ids_for(&self, schema: Schema) -> impl Iterator<Item = &str> {
        self.order
            .iter()
            .filter(move |id| self.rules.get(*id).is_some_and(|r| r.applies(schema)))
            .map(|s| s.as_str())
    }

    /// Does `id` exist under `schema`?
    #[must_use]
    pub fn applies(&self, id: &str, schema: Schema) -> bool {
        self.rules.get(id).is_some_and(|r| r.applies(schema))
    }

    /// Default severity for `id` under `schema`, applying the schema's overlay. A rule
    /// the schema's manual does not state is off, and [`Catalog::applies`] keeps it off.
    #[must_use]
    pub fn default_severity(&self, id: &str, schema: Schema) -> Severity {
        if !self.applies(id, schema) {
            return Severity::Off;
        }
        let base = self
            .rules
            .get(id)
            .map(|r| r.default_severity())
            .unwrap_or(Severity::Warning);
        if let Some(profile) = self.schemas.get(schema.as_str()) {
            if let Some(o) = profile.severity.get(id) {
                if let Some(s) = Severity::parse(o) {
                    return s;
                }
            }
        }
        base
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_parses_and_is_nonempty() {
        let c = Catalog::get();
        assert!(c.len() >= 50, "catalog shrank unexpectedly: {}", c.len());
    }

    #[test]
    fn every_rule_has_a_number_for_every_schema_it_applies_to() {
        for r in Catalog::get().iter() {
            if r.is_external() {
                // A database check has no manual rule number under any schema; it
                // prints the source instead, and must still say which schemas it
                // applies to.
                for &schema in Schema::ALL {
                    assert!(
                        r.schema_number(schema).is_empty(),
                        "{} is external but carries a {} rule number",
                        r.id,
                        schema.as_str()
                    );
                }
                assert!(!r.source_label().is_empty(), "{} has no source label", r.id);
                assert!(
                    !r.applies_to.is_empty(),
                    "{} is external and must name the schemas it applies to",
                    r.id
                );
            }
            for &schema in Schema::ALL {
                if r.is_external() {
                    continue;
                }
                if !r.applies(schema) {
                    continue;
                }
                assert!(
                    !r.schema_number(schema).is_empty(),
                    "{} applies to {} but has no rule number for it",
                    r.id,
                    schema.as_str()
                );
            }
            for s in &r.applies_to {
                assert!(
                    Schema::parse(s).is_some(),
                    "{} names unknown schema {s:?} in applies_to",
                    r.id
                );
            }
        }
    }

    #[test]
    fn every_schema_has_conventions() {
        let c = Catalog::get();
        for &schema in Schema::ALL {
            let conv = c.conventions(schema);
            assert!(!conv.name.is_empty(), "{} has no name", schema.as_str());
            assert!(
                !conv.rule_field.is_empty(),
                "{} has no rule_field",
                schema.as_str()
            );
            assert!(
                !conv.edition.is_empty(),
                "{} has no edition",
                schema.as_str()
            );
            assert!(
                !conv.versus.is_empty() && !conv.id_keyword.is_empty(),
                "{} has an empty convention",
                schema.as_str()
            );
        }
    }

    #[test]
    fn every_rule_has_examples() {
        for r in Catalog::get().iter() {
            assert!(!r.topic.is_empty(), "{} missing topic", r.id);
            assert!(!r.bad.is_empty(), "{} has no counter-example", r.id);
            assert!(!r.good.is_empty(), "{} has no positive example", r.id);
            assert!(
                Severity::parse(&r.default).is_some(),
                "{} has unparseable default severity {:?}",
                r.id,
                r.default
            );
            assert_ne!(
                r.default_severity(),
                Severity::Off,
                "{} defaults to off; that should be a schema overlay instead",
                r.id
            );
        }
    }

    #[test]
    fn rule_ids_are_kebab_case() {
        for id in Catalog::get().ids() {
            assert!(
                id.chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-'),
                "rule id not kebab-case: {id}"
            );
        }
    }

    #[test]
    fn schema_overlay_applies() {
        // ALWD 21.2(f) makes the publication date optional, so the rule is off there;
        // the Bluebook profile leaves it on.
        let c = Catalog::get();
        assert_eq!(
            c.default_severity("usc-date-parenthetical", Schema::Alwd),
            Severity::Off
        );
        assert_eq!(
            c.default_severity("usc-date-parenthetical", Schema::Bluebook),
            Severity::Warning
        );
        // A rule with no overlay keeps its catalog default under both.
        for schema in [Schema::Alwd, Schema::Bluebook] {
            assert_eq!(
                c.default_severity("page-range-abbreviated", schema),
                Severity::Warning
            );
        }
    }

    #[test]
    fn external_rules_are_marked() {
        let c = Catalog::get();
        assert!(c.rule("lookup-not-found").unwrap().is_external());
        assert_eq!(
            c.rule("lookup-not-found").unwrap().source_label(),
            "CourtListener"
        );
        assert!(!c.rule("reporter-unknown").unwrap().is_external());
        for r in c.iter() {
            let external = r.id.starts_with("lookup-") || r.id.starts_with("authority-");
            assert_eq!(external, r.is_external(), "{}", r.id);
            // The label is a real name, not the raw key echoed back.
            if r.is_external() {
                assert_ne!(r.source_label(), r.source().unwrap(), "{}", r.id);
            }
        }
    }

    #[test]
    fn schema_overlays_reference_real_rules() {
        let c = Catalog::get();
        for (schema, profile) in &c.schemas {
            for id in profile.severity.keys() {
                assert!(
                    c.rule(id).is_some(),
                    "schema {schema} overlays unknown rule {id}"
                );
            }
        }
    }
}
