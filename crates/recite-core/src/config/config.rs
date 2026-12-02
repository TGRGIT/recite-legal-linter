//! The resolved configuration a lint run actually uses.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::str::FromStr;
use std::sync::Arc;

use super::file::{
    AuthoritySection, ConfigFile, ConnectSection, DocumentType, LookupSection, OptionsSection,
};
use super::validate;
use crate::authority::Forum;
use crate::catalog::{Catalog, Conventions, Schema};
use crate::data::{Court, Reporter, Tables};
use crate::diagnostic::Severity;
use crate::error::{ReciteError, Result};
use crate::parse::Patterns;
use crate::rules::ids;
use crate::source::docx::{DocxOptions, TrackedChanges};

/// The names a configuration file may have, in the order a host should look for them.
///
/// There is no `Config::load` and no `Config::discover`. Reading a file and walking up a
/// directory tree belong to the host — the browser has neither — so the command line
/// does that in `fsio`, using this list. What the core keeps is
/// [`Config::parse_str`]: turning text into policy, which is the part worth testing
/// without a filesystem.
pub const CONFIG_NAMES: [&str; 2] = ["recite.toml", ".recite.toml"];

/// The configuration a lint run uses: the catalog's defaults for one citation manual, with
/// a `recite.toml` laid over them.
///
/// It is built from text by [`Config::parse_str`], or from a file already parsed by
/// [`Config::from_file`], and checked as it is built: every rule the file names is one the
/// catalog knows, every option is inside its range, and a configured court is one the
/// tables can place. `Config::default()` is what an empty file gives — ALWD, a practice
/// document, every rule at its default severity. The fields are public so that a host can
/// go on to adjust them, as the command line does for `--only` and `--ignore`; what was
/// checked is the configuration as it was read.
#[derive(Debug, Clone)]
pub struct Config {
    /// The citation manual checked against: `[general] schema`, unless the host asked for
    /// another. It decides which rules exist at all, their default severities, the rule
    /// numbers printed with a finding, and which reporter and court tables are used.
    pub schema: Schema,
    /// The kind of document checked: `[general] document_type`, with its synonyms
    /// resolved (`"brief"` is [`DocumentType::Court`], `"memo"` [`DocumentType::Practice`]).
    /// It decides which typeface and spacing conventions the rules expect.
    pub document_type: DocumentType,
    /// The severity of every rule in the catalog, by rule id: the schema's default, unless
    /// `[severity]` set another. A rule switched off is here as [`Severity::Off`]; for an id
    /// that is not here at all, [`Config::severity`] answers [`Severity::Warning`].
    pub severities: BTreeMap<String, Severity>,
    /// Only the severities the user set explicitly, kept so that switching schema on the
    /// command line can recompute the defaults without discarding them.
    pub explicit_severities: BTreeMap<String, Severity>,
    /// Rule numbers corrected with `[schema_rules]`, by rule id: printed after the manual's
    /// name in place of the catalog's number (see [`Config::schema_rule`]). A rule that
    /// reports a database's answer has no number to correct, and naming one is refused.
    pub schema_rules: BTreeMap<String, String>,
    /// `[options]`: the thresholds individual rules read, each checked against its range.
    pub options: OptionsSection,
    /// `[lookup]`: whether and where case citations are verified against CourtListener.
    /// The API key is not part of it; a host reads that from the environment.
    pub lookup: LookupSection,
    /// `[connect]`: which document stores a link may be read from. Only the shape of its
    /// hosts is checked here; which hosts are allowed is `recite-connect`'s decision.
    pub connect: ConnectSection,
    /// `[authority]`: the court the document is going to, if any. [`Config::forum`]
    /// resolves it against the tables.
    pub authority: AuthoritySection,
    /// How a `.docx` is read: `[docx]`, with `tracked_changes` already parsed.
    pub docx: DocxOptions,
    /// `[general] max_file_size`: the largest input, in bytes, a host should lint. The core
    /// never opens a file, so it is the host that enforces this.
    pub max_file_size: u64,
    /// `[general] warnings_as_errors`: a run that reports a warning fails, as one that
    /// reports an error does. It changes how a host judges the run, not the severity a
    /// finding is printed with.
    pub warnings_as_errors: bool,
    /// `[general] no_warnings`: report errors only. A rule at [`Severity::Warning`] counts
    /// as switched off (see [`Config::is_enabled`]).
    pub no_warnings: bool,
    /// The file this configuration was read from, as the host named it; `None` when it was
    /// built from text with no path, or is the default.
    pub source_path: Option<PathBuf>,
    /// Reporters added by the user, merged over the built-in table.
    pub extra_reporters: Vec<Reporter>,
    /// Courts added by the user, merged over the built-in table.
    pub extra_courts: Vec<Court>,
}

impl Default for Config {
    fn default() -> Self {
        Config::from_file(ConfigFile::default(), None).expect("default config is valid")
    }
}

/// The same as [`Config::parse_str`] with no path: `text.parse::<Config>()`.
impl FromStr for Config {
    type Err = ReciteError;

    fn from_str(text: &str) -> Result<Config> {
        Config::parse_str(text, None)
    }
}

impl Config {
    /// Resolve an already parsed `recite.toml` into the configuration a run uses, under the
    /// schema the file names, or ALWD if it names none: that schema's defaults first, then
    /// the file's settings over them. `source_path` is the file it was read from, if any.
    ///
    /// # Errors
    ///
    /// [`ReciteError::Config`], naming `source_path` or else `<config>`, if the file:
    ///
    /// * names a schema, document type or `[docx] tracked_changes` mode that does not exist;
    /// * gives `[severity]` a rule the catalog does not know, a value that is not a
    ///   severity (`"off"`, `"warning"`, `"error"` or a synonym of one), or anything but
    ///   off for a rule the schema's manual does not state;
    /// * gives `[schema_rules]` a rule the catalog does not know, or one that reports a
    ///   database's answer and so has no manual number to correct;
    /// * sets an `[options]` value outside its range, a `[lookup]` URL that is not `http` or
    ///   `https` or a timeout or wait outside its bounds, or a `[connect]` host that is not
    ///   a bare `https` origin (`http` only on loopback);
    /// * adds a `[[reporters]]` or `[[courts]]` entry with an empty abbreviation, an
    ///   unknown court class, or an end year before its start;
    /// * or names an `[authority] court` the tables cannot place, under a manual that
    ///   states `authority-persuasive`.
    pub fn from_file(file: ConfigFile, source_path: Option<PathBuf>) -> Result<Config> {
        Config::from_file_with(file, source_path, None)
    }

    /// As [`Config::from_file`], but with the schema the command line asked for.
    ///
    /// The override has to arrive here rather than being applied afterwards. `[severity]`
    /// is validated against the schema in force, and a rule of the requested manual would
    /// otherwise be rejected for not belonging to the manual named in the file — which is
    /// not the one the run is using.
    ///
    /// # Errors
    ///
    /// As [`Config::from_file`]. The file's own `[general] schema` is still checked when it
    /// is overridden, so that a typo in a committed configuration is not masked by a flag.
    pub fn from_file_with(
        file: ConfigFile,
        source_path: Option<PathBuf>,
        override_schema: Option<Schema>,
    ) -> Result<Config> {
        let cfg_path = || {
            source_path
                .clone()
                .unwrap_or_else(|| PathBuf::from("<config>"))
        };

        // The file's own schema is still parsed even when overridden, so that a typo in a
        // committed config is reported rather than masked by a command-line flag.
        let from_file = if file.general.schema.is_empty() {
            Schema::Alwd
        } else {
            Schema::parse(&file.general.schema).ok_or_else(|| ReciteError::Config {
                path: cfg_path(),
                message: format!(
                    "unknown schema {:?}; expected one of {}",
                    file.general.schema,
                    Schema::names()
                ),
            })?
        };
        let schema = override_schema.unwrap_or(from_file);

        let catalog = Catalog::get();
        let mut severities = BTreeMap::new();
        for id in catalog.ids() {
            severities.insert(id.to_string(), catalog.default_severity(id, schema));
        }
        let mut explicit_severities = BTreeMap::new();
        for (id, raw) in &file.severity {
            if catalog.rule(id).is_none() {
                return Err(ReciteError::Config {
                    path: cfg_path(),
                    message: format!("[severity] refers to unknown rule {id:?}"),
                });
            }
            let sev = Severity::parse(raw).ok_or_else(|| ReciteError::Config {
                path: cfg_path(),
                message: format!(
                    "[severity] {id}: {raw:?} is not \"off\", \"warning\" or \"error\""
                ),
            })?;
            // A rule the schema's manual does not state cannot be switched on for it.
            // Saying so is better than accepting the line and ignoring it.
            if !catalog.applies(id, schema) && sev != Severity::Off {
                return Err(ReciteError::Config {
                    path: cfg_path(),
                    message: format!(
                        "[severity] {id:?} is not a rule of the {}; it cannot be enabled \
                         under [general] schema = {:?}",
                        catalog.schema_name(schema),
                        schema.as_str()
                    ),
                });
            }
            severities.insert(id.clone(), sev);
            explicit_severities.insert(id.clone(), sev);
        }
        for id in file.schema_rules.keys() {
            let Some(meta) = catalog.rule(id) else {
                return Err(ReciteError::Config {
                    path: cfg_path(),
                    message: format!("[schema_rules] refers to unknown rule {id:?}"),
                });
            };
            if meta.is_external() {
                return Err(ReciteError::Config {
                    path: cfg_path(),
                    message: format!(
                        "[schema_rules] cannot renumber {id:?}: it reports what {} says,                          not what a manual states, and has no rule number to correct",
                        meta.source_label()
                    ),
                });
            }
        }

        let document_type = match file
            .general
            .document_type
            .trim()
            .to_ascii_lowercase()
            .as_str()
        {
            "" | "practice" | "memo" => DocumentType::Practice,
            // A brief is what ALWD 9.2(e) is written for: a filing may close up the spaces
            // in a reporter's abbreviation, since a court can cap the words a filing uses.
            "court" | "filing" | "brief" => DocumentType::Court,
            "academic" | "footnote" => DocumentType::Academic,
            other => {
                return Err(ReciteError::Config {
                    path: cfg_path(),
                    message: format!(
                        "[general] document_type: {other:?} is not \"practice\", \"court\" or \"academic\""
                    ),
                })
            }
        };

        let tracked_changes = match file
            .docx
            .tracked_changes
            .trim()
            .to_ascii_lowercase()
            .as_str()
        {
            "" | "accept" | "accepted" => TrackedChanges::Accept,
            "reject" | "rejected" | "original" => TrackedChanges::Reject,
            other => {
                return Err(ReciteError::Config {
                    path: cfg_path(),
                    message: format!(
                        "[docx] tracked_changes: {other:?} is not \"accept\" or \"reject\""
                    ),
                })
            }
        };

        validate::validate_options(&file.options, &cfg_path)?;
        validate::validate_lookup(&file.lookup, &cfg_path)?;
        validate::validate_connect(&file.connect, &cfg_path)?;
        validate::validate_tables(&file.reporters, &file.courts, &cfg_path)?;
        // A forum named wrongly would misclassify every authority in the document
        // silently, so it is resolved now, against the same tables the run will use.
        // Under a manual that does not state the rule the setting is inert, and
        // rejecting an American court name in a Canadian project would be gratuitous.
        let authority_applies = catalog.applies(ids::AUTHORITY_PERSUASIVE, schema);
        if let Some(court) = file.authority.court.as_ref().filter(|_| authority_applies) {
            let system = catalog.conventions(schema).system;
            let tables = if file.courts.is_empty() && file.reporters.is_empty() {
                Tables::builtin(system)
            } else {
                Arc::new(Tables::with_extra(
                    system,
                    file.reporters.clone(),
                    file.courts.clone(),
                ))
            };
            Forum::resolve(court, &tables).map_err(|e| ReciteError::Config {
                path: cfg_path(),
                message: format!("[authority] court: {e}"),
            })?;
        }

        Ok(Config {
            schema,
            document_type,
            severities,
            explicit_severities,
            schema_rules: file.schema_rules.clone(),
            options: file.options.clone(),
            lookup: file.lookup.clone(),
            connect: file.connect.clone(),
            authority: file.authority.clone(),
            docx: DocxOptions {
                include_footnotes: file.docx.include_footnotes,
                include_endnotes: file.docx.include_endnotes,
                include_headers: file.docx.include_headers,
                include_footers: file.docx.include_footers,
                include_tables: file.docx.include_tables,
                include_comments: file.docx.include_comments,
                tracked_changes,
                max_uncompressed_bytes: file.docx.max_uncompressed_bytes,
            },
            max_file_size: file.general.max_file_size,
            warnings_as_errors: file.general.warnings_as_errors,
            no_warnings: file.general.no_warnings,
            source_path,
            extra_reporters: file.reporters,
            extra_courts: file.courts,
        })
    }

    /// Enable `rules` — the meaning of `--only` — restoring a rule a schema profile or
    /// the config file had switched off.
    pub fn enable(&mut self, rule: &str) {
        let current = self.severity(rule);
        if current != Severity::Off {
            return;
        }
        let catalog = Catalog::get();
        // A rule the manual does not state stays off whatever is asked of it.
        if !catalog.applies(rule, self.schema) {
            return;
        }
        let restored = match catalog.rule(rule).map(|m| m.default_severity()) {
            Some(Severity::Off) | None => Severity::Warning,
            Some(s) => s,
        };
        self.severities.insert(rule.to_string(), restored);
    }

    /// Does this schema's manual state `rule` at all?
    #[must_use]
    pub fn applies(&self, rule: &str) -> bool {
        Catalog::get().applies(rule, self.schema)
    }

    /// The forum this document is going to, if one is configured.
    ///
    /// Validated when the configuration is read, so a `None` here means none was asked
    /// for rather than that one could not be understood.
    pub fn forum(&self, tables: &Tables) -> Option<Forum> {
        let court = self.authority.court.as_deref()?;
        Forum::resolve(court, tables).ok()
    }

    /// Could a lookup produce any finding at all under this configuration?
    ///
    /// With every `lookup-*` rule off — or under a manual that states none of them —
    /// the requests would be sent, the throttle waited out and the answers thrown away,
    /// and a failure would fail the run for a check the user had switched off.
    #[must_use]
    pub fn any_lookup_rule_enabled(&self) -> bool {
        // The CourtListener rules specifically: another external source — the judicial
        // hierarchy, which needs no network at all — must not make recite send requests.
        Catalog::get()
            .iter()
            .filter(|r| r.source() == Some("courtlistener"))
            .any(|r| self.is_enabled(&r.id))
    }

    /// Read a configuration from the text of a `recite.toml`.
    ///
    /// Turning text into policy is all the core does with a configuration file: finding
    /// the file and reading it are the host's, which is why there is no `Config::load`.
    /// `path` is where the text came from, if anywhere, and names it in an error.
    ///
    /// # Errors
    ///
    /// [`ReciteError::Config`] if `text` is not TOML, has a section or key the format does
    /// not define, or gives a key a value of the wrong type; and whatever
    /// [`Config::from_file`] rejects.
    pub fn parse_str(text: &str, path: Option<PathBuf>) -> Result<Config> {
        Config::parse_str_with(text, path, None)
    }

    /// As [`Config::parse_str`], but with the schema the command line asked for.
    ///
    /// # Errors
    ///
    /// As [`Config::parse_str`].
    pub fn parse_str_with(
        text: &str,
        path: Option<PathBuf>,
        override_schema: Option<Schema>,
    ) -> Result<Config> {
        let file: ConfigFile = toml::from_str(text).map_err(|e| ReciteError::Config {
            path: path.clone().unwrap_or_else(|| PathBuf::from("<config>")),
            message: e.to_string(),
        })?;
        Config::from_file_with(file, path, override_schema)
    }

    /// Switch citation manual, recomputing every default while keeping the severities the
    /// user set explicitly. Used by `--schema` on the command line.
    pub fn set_schema(&mut self, schema: Schema) {
        let catalog = Catalog::get();
        self.schema = schema;
        for id in catalog.ids() {
            self.severities
                .insert(id.to_string(), catalog.default_severity(id, schema));
        }
        // An explicit severity survives a schema switch, but only for a rule the new
        // manual states: `--schema mcgill` must not carry an American rule across.
        for (id, sev) in &self.explicit_severities {
            if catalog.applies(id, schema) {
                self.severities.insert(id.clone(), *sev);
            }
        }
    }

    /// The severity `rule` is reported at, or [`Severity::Warning`] for an id this
    /// configuration does not hold. It does not ask whether the manual states the rule, nor
    /// apply `no_warnings`; [`Config::is_enabled`] does both.
    #[must_use]
    pub fn severity(&self, rule: &str) -> Severity {
        self.severities
            .get(rule)
            .copied()
            .unwrap_or(Severity::Warning)
    }

    /// Whether `rule` runs at all: the schema's manual states it, its severity is not off,
    /// and it is not a warning that `no_warnings` silences.
    #[must_use]
    pub fn is_enabled(&self, rule: &str) -> bool {
        // A rule this manual does not state cannot fire, whatever severity lookup would
        // fall back to for an id that is not in the table.
        if !self.applies(rule) {
            return false;
        }
        let s = self.severity(rule);
        s != Severity::Off && !(self.no_warnings && s == Severity::Warning)
    }

    /// The manual rule reference printed with a diagnostic, e.g. `"ALWD 19.4(a)"`.
    #[must_use]
    pub fn schema_rule(&self, rule: &str) -> String {
        let label = match self.schema {
            Schema::Alwd => "ALWD",
            Schema::Bluebook => "Bluebook",
            Schema::Indigo => "Indigo",
            Schema::McGill => "McGill",
        };
        if let Some(custom) = self.schema_rules.get(rule) {
            return format!("{label} {custom}");
        }
        match Catalog::get().rule(rule) {
            // A database check has no manual rule number; it names the database.
            Some(meta) if meta.is_external() => meta.source_label().to_string(),
            Some(meta) => {
                let n = meta.schema_number(self.schema);
                if n.is_empty() {
                    label.to_string()
                } else {
                    format!("{label} {n}")
                }
            }
            None => label.to_string(),
        }
    }

    /// The conventions of the manual this configuration checks against.
    #[must_use]
    pub fn conventions(&self) -> &'static Conventions {
        Catalog::get().conventions(self.schema)
    }

    /// The tables this configuration selects, and the patterns compiled from them.
    ///
    /// Both together, because the choice is one choice: a configuration that adds no
    /// reporters and no courts of its own uses the shipped tables, and can therefore use
    /// the patterns already compiled from them. That is the common case — every default
    /// configuration, every `--schema` — and it is the difference between
    /// `Linter::new` costing 28 ms and costing nothing.
    #[must_use]
    pub fn build_engine(&self) -> (Arc<Tables>, Arc<Patterns>) {
        let system = self.conventions().system;
        if self.extra_reporters.is_empty() && self.extra_courts.is_empty() {
            return (Tables::builtin(system), Patterns::builtin(system));
        }
        let tables = Arc::new(Tables::with_extra(
            system,
            self.extra_reporters.clone(),
            self.extra_courts.clone(),
        ));
        let patterns = Arc::new(Patterns::new(&tables));
        (tables, patterns)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lookup;

    #[test]
    fn defaults_are_alwd() {
        let c = Config::default();
        assert_eq!(c.schema, Schema::Alwd);
        assert_eq!(c.severity("page-range-abbreviated"), Severity::Warning);
        assert_eq!(c.severity("pincite-before-first-page"), Severity::Error);
    }

    #[test]
    fn bluebook_schema_switches_defaults_and_labels() {
        let c = Config::parse_str("[general]\nschema = \"bluebook\"\n", None).unwrap();
        assert_eq!(c.severity("usc-date-parenthetical"), Severity::Warning);
        assert_eq!(
            Config::default().severity("usc-date-parenthetical"),
            Severity::Off
        );
        assert!(c
            .schema_rule("pincite-before-first-page")
            .starts_with("Bluebook"));
    }

    #[test]
    fn severity_overrides_apply() {
        let c = Config::parse_str(
            "[severity]\n\"reporter-series-year\" = \"error\"\n\"page-range-abbreviated\" = \"off\"\n",
            None,
        )
        .unwrap();
        assert_eq!(c.severity("reporter-series-year"), Severity::Error);
        assert!(!c.is_enabled("page-range-abbreviated"));
    }

    #[test]
    fn unknown_rule_in_severity_is_rejected() {
        let err =
            Config::parse_str("[severity]\n\"no-such-rule\" = \"error\"\n", None).unwrap_err();
        assert!(err.to_string().contains("no-such-rule"));
    }

    #[test]
    fn unknown_severity_value_is_rejected() {
        let err =
            Config::parse_str("[severity]\n\"reporter-unknown\" = \"loud\"\n", None).unwrap_err();
        assert!(err.to_string().contains("loud"));
    }

    #[test]
    fn unknown_key_is_rejected() {
        assert!(Config::parse_str("[general]\nshema = \"alwd\"\n", None).is_err());
    }

    #[test]
    fn switching_schema_keeps_explicit_severities() {
        let mut c = Config::parse_str(
            "[severity]\n\"usc-date-parenthetical\" = \"error\"\n\"reporter-unknown\" = \"off\"\n",
            None,
        )
        .unwrap();
        assert_eq!(c.severity("usc-date-parenthetical"), Severity::Error);
        c.set_schema(Schema::Bluebook);
        // The ALWD profile turns this rule off by default, but the user said error.
        assert_eq!(c.severity("usc-date-parenthetical"), Severity::Error);
        assert_eq!(c.severity("reporter-unknown"), Severity::Off);
        // Everything the user did not mention takes the new schema's default.
        assert_eq!(c.severity("pincite-before-first-page"), Severity::Error);
        assert!(c
            .schema_rule("pincite-before-first-page")
            .starts_with("Bluebook"));
    }

    #[test]
    fn schema_rule_override() {
        let c = Config::parse_str(
            "[schema_rules]\n\"reporter-series-year\" = \"R99.9\"\n",
            None,
        )
        .unwrap();
        assert_eq!(c.schema_rule("reporter-series-year"), "ALWD R99.9");
    }

    #[test]
    fn extra_reporters_are_merged() {
        let c = Config::parse_str(
            r#"
[[reporters]]
abbrev = "Wn.2d"
name = "Washington Reports (local style)"
family = "wn"
series = 2
start = 1939
court_classes = ["state-high"]
implies_court = "Wash."
"#,
            None,
        )
        .unwrap();
        let t = c.build_engine().0;
        assert_eq!(t.reporter("Wn.2d").unwrap().0.family, "wn");
        assert!(t.reporter("U.S.").is_some(), "builtins survive the merge");
    }

    #[test]
    fn option_ranges_are_enforced() {
        for bad in [
            "[options]\nseries_year_tolerance = -5\n",
            "[options]\nseries_year_tolerance = 2147483647\n",
            "[options]\nid_max_block_gap = 0\n",
            "[options]\nblock_quote_word_threshold = 0\n",
            "[options]\ncurrent_year = 12\n",
        ] {
            let err = Config::parse_str(bad, None).expect_err(bad);
            assert!(err.to_string().contains("[options]"), "{err}");
        }
        assert!(Config::parse_str("[options]\nseries_year_tolerance = 3\n", None).is_ok());
    }

    #[test]
    fn user_tables_are_validated() {
        let err = Config::parse_str(
            "[[courts]]\nabbrev = \"X.\"\nname = \"x\"\nclass = \"state-intermediate\"\n",
            None,
        )
        .expect_err("unknown class");
        assert!(err.to_string().contains("state-inter"), "{err}");
        let err = Config::parse_str(
            "[[reporters]]\nabbrev = \"X.\"\nname = \"x\"\nfamily = \"x\"\nstart = 1990\nend = 1980\n",
            None,
        )
        .expect_err("years backwards");
        assert!(err.to_string().contains("before start"), "{err}");
    }

    #[test]
    fn enable_restores_a_rule_the_schema_turned_off() {
        let mut c = Config::default();
        assert_eq!(c.severity("usc-date-parenthetical"), Severity::Off);
        c.enable("usc-date-parenthetical");
        assert_eq!(c.severity("usc-date-parenthetical"), Severity::Warning);
    }

    #[test]
    fn document_type_values() {
        assert_eq!(Config::default().document_type, DocumentType::Practice);
        let c = Config::parse_str("[general]\ndocument_type = \"academic\"\n", None).unwrap();
        assert_eq!(c.document_type, DocumentType::Academic);
        assert!(c.document_type.full_cite_case_name_is_roman());
        assert!(!c.document_type.allows_closed_reporter_spacing());
        let c = Config::parse_str("[general]\ndocument_type = \"court\"\n", None).unwrap();
        assert!(c.document_type.allows_closed_reporter_spacing());
        let c = Config::parse_str("[general]\ndocument_type = \"brief\"\n", None).unwrap();
        assert_eq!(c.document_type, DocumentType::Court);
        assert!(!c.document_type.full_cite_case_name_is_roman());
        assert!(Config::parse_str("[general]\ndocument_type = \"thesis\"\n", None).is_err());
    }

    #[test]
    fn tracked_changes_values() {
        let c = Config::parse_str("[docx]\ntracked_changes = \"reject\"\n", None).unwrap();
        assert_eq!(c.docx.tracked_changes, TrackedChanges::Reject);
        assert!(Config::parse_str("[docx]\ntracked_changes = \"maybe\"\n", None).is_err());
    }

    #[test]
    fn both_connect_sources_are_off_until_a_configuration_turns_them_on() {
        let c = Config::default();
        assert!(!c.connect.google && !c.connect.microsoft);
        assert!(c.connect.google_api.is_none() && c.connect.microsoft_graph.is_none());
        let both = Config::parse_str("[connect]\ngoogle = true\nmicrosoft = true\n", None).unwrap();
        assert!(both.connect.google && both.connect.microsoft);
        assert!(Config::parse_str("[connect]\ngoogle = \"yes\"\n", None).is_err());
    }

    /// The core checks the shape of a `[connect]` host and nothing more; which hosts a
    /// file may name is `recite-connect`'s policy, applied where a link is used.
    #[test]
    fn connect_hosts_are_checked_for_shape_here() {
        for ok in [
            "[connect]\nmicrosoft_graph = \"https://graph.microsoft.us/\"\n",
            "[connect]\ngoogle_api = \"https://anything.example\"\n",
            "[connect]\ngoogle_api = \"http://127.0.0.1:9\"\n",
            "[connect]\ngoogle_api = \"http://[::1]:9\"\n",
        ] {
            assert!(Config::parse_str(ok, None).is_ok(), "{ok}");
        }
        for bad in [
            "[connect]\ngoogle_api = \"http://www.googleapis.com\"\n",
            "[connect]\ngoogle_api = \"http://[::2]:9\"\n",
            "[connect]\ngoogle_api = \"https://x.example/path\"\n",
            "[connect]\nmicrosoft_graph = \"graph.microsoft.com\"\n",
            "[connect]\ngoogle_token = \"never-in-a-file\"\n",
        ] {
            let e = Config::parse_str(bad, None).expect_err(bad).to_string();
            assert!(
                e.contains("[connect]") || e.contains("google_token"),
                "{bad}: {e}"
            );
        }
    }

    #[test]
    fn lookup_section_defaults_and_validation() {
        let c = Config::default();
        assert!(c.lookup.enabled);
        assert_eq!(c.lookup.url, lookup::DEFAULT_URL);
        let c = Config::parse_str(
            "[lookup]\nenabled = false\nurl = \"http://127.0.0.1:1/\"\ntimeout_ms = 5\n",
            None,
        )
        .unwrap();
        assert!(!c.lookup.enabled);
        assert_eq!(c.lookup.timeout_ms, 5);
        for bad in [
            "[lookup]\nurl = \"ftp://x\"\n",
            "[lookup]\ntimeout_ms = 0\n",
            "[lookup]\nmax_wait_ms = 99999999\n",
            "[lookup]\napi_key = \"never-in-a-file\"\n",
        ] {
            let err = Config::parse_str(bad, None).expect_err(bad);
            let msg = err.to_string();
            assert!(msg.contains("[lookup]") || msg.contains("api_key"), "{msg}");
        }
    }

    #[test]
    fn external_rules_print_their_source_not_a_manual_number() {
        let c = Config::default();
        assert_eq!(c.schema_rule("lookup-not-found"), "CourtListener");
        let mut bb = Config::default();
        bb.set_schema(Schema::Bluebook);
        assert_eq!(bb.schema_rule("lookup-not-found"), "CourtListener");
        // Renumbering is refused rather than attributing a database verdict to the
        // manual, which "ALWD n/a" did.
        let err = Config::parse_str("[schema_rules]\n\"lookup-not-found\" = \"n/a\"\n", None)
            .expect_err("an external rule has no number to correct");
        assert!(err.to_string().contains("cannot renumber"), "{err}");
        // Under a manual that does not state them they do not exist at all.
        let mut mcgill = Config::default();
        mcgill.set_schema(Schema::McGill);
        assert!(!mcgill.applies("lookup-not-found"));
        assert!(!mcgill.is_enabled("lookup-not-found"));
        assert!(!mcgill.any_lookup_rule_enabled());
        assert!(Config::default().any_lookup_rule_enabled());
    }

    #[test]
    fn a_config_parses_from_a_str() {
        let c: Config = "[severity]\n\"page-range-abbreviated\" = \"error\"\n"
            .parse()
            .expect("a valid configuration");
        assert_eq!(c.severity("page-range-abbreviated"), Severity::Error);
    }
}
