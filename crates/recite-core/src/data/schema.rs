//! The shape of the embedded tables — what `reporters.toml`, `courts.toml`,
//! `case_words.toml` and `codes.toml` deserialise into.

use std::collections::HashMap;
use std::sync::OnceLock;

use serde::Deserialize;

use super::normalise;
use crate::source;

// ---------------------------------------------------------------------------
// Reporters
// ---------------------------------------------------------------------------

/// One statutory compilation or model code: ALWD Appendix 1's "Statutory compilations"
/// tables, and the titles Chapter 30 names.
///
/// See `codes.toml` for where each field comes from and — more importantly — for what
/// recite does and does not claim with it.
#[derive(Debug, Clone, Deserialize)]
pub struct Code {
    /// The citation form, as the appendix prints it: `Mass. Gen. Laws Ann.`
    pub abbrev: String,
    /// Whose code this is, spelled out: the state, territory or district — `Massachusetts`
    /// — or, for a model code, the body that promulgates it, `American Law Institute`.
    /// Messages name it, and state statutes are put in order by it (ALWD 4.3(b)); it is
    /// never matched against the text.
    pub jurisdiction: String,
    /// Whether this is a jurisdiction's compilation or a model code, and so whether its
    /// publication parenthetical is optional or required. `state` where the table says
    /// nothing.
    #[serde(default)]
    pub kind: CodeClass,
    /// `ch.`, `tit.` or `art.` — the subdivision that addresses the section.
    #[serde(default)]
    pub divider: Option<String>,
    /// The publishers the appendix names for this compilation: `West`, `LexisNexis`.
    /// Every code's publishers, with the model codes' promulgators, make up the one
    /// alternation the scanner reads the head of a publication parenthetical from, so a
    /// publisher no code lists is one the parenthetical rules cannot see.
    #[serde(default)]
    pub publishers: Vec<String>,
    /// The appendix marks this source official, with its red star. Read only to word
    /// `code-prefer-official`'s message: the code another entry's [`Code::prefer`] names
    /// is called official only where it carries this mark.
    #[serde(default)]
    pub official: bool,
    /// The appendix marks this source preferred for a national audience, with its red
    /// asterisk. No rule reads it: it is kept with `official` as the record of which mark
    /// stands behind another entry's [`Code::prefer`].
    #[serde(default)]
    pub preferred: bool,
    /// The starred source for the same jurisdiction, where this is not it.
    #[serde(default)]
    pub prefer: Option<String>,
    /// The title or chapter number comes before the abbreviation, not after it.
    #[serde(default)]
    pub leading_number: bool,
    /// A subject abbreviation sits inside the citation: `Cal. Penal Code`.
    #[serde(default)]
    pub subject: bool,
    /// The fixed word closing such a citation, where there is one: `Code`, `Law`.
    #[serde(default)]
    pub subject_suffix: Option<String>,
    /// The template stops at the divider and gives no section — `art. 21.21`, not
    /// `art. 21.21, § 3`. Eight of the twenty codes with a divider. See `codes.toml`.
    #[serde(default)]
    pub divider_terminal: bool,
    /// The subject abbreviations this code actually uses — see `codes.toml` on where they
    /// come from and why the list being incomplete is the safe direction.
    #[serde(default)]
    pub subjects: Vec<String>,
    /// That subject follows a comma: `Md. Code Ann., Crim. Law`.
    #[serde(default)]
    pub subject_comma: bool,
    /// Model codes: the abbreviation its publication parenthetical begins with.
    #[serde(default)]
    pub promulgator: Option<String>,
    /// The same promulgator as the Bluebook and the Indigo Book write it, spelled out
    /// by the Bluebook's abbreviation tables — `Am. L. Inst.` where ALWD has `A.L.I.`.
    /// `None` where the two agree.
    #[serde(default)]
    pub promulgator_spelled: Option<String>,
    /// The prefixes this code's pinpoint may take instead of a section symbol — `r.` for
    /// the Model Rules, `EC` and `DR` for the Model Code of Professional Responsibility
    /// (ALWD 30.5(a)). See `codes.toml`.
    #[serde(default)]
    pub pinpoints: Vec<String>,
    /// Model codes: the Chapter 30 rule that governs the citation, where it is not 30.3 —
    /// `30.5` for the A.B.A.'s codes of professional responsibility, `30.6` for uniform
    /// laws. They ask for different years: under 30.3(a) the parenthetical gives the year
    /// the code was adopted (or, if it has been amended since, its latest amendment) rather
    /// than the year it was published; under 30.5(a) and 30.6(a) it gives the year the
    /// work was published.
    #[serde(default)]
    pub rule: Option<String>,
}

/// Whether a code is a jurisdiction's statutory compilation or a model code.
///
/// They part company in one place only, and it is the publication parenthetical: ALWD
/// 21.2(f) makes a state code's optional, while 30.3(a) requires a model code's.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CodeClass {
    /// A state's, territory's or the District of Columbia's statutory compilation, from
    /// Appendix 1. The default.
    #[default]
    State,
    /// A model code, uniform law or sentencing guideline, from Chapter 30.
    Model,
}

impl Code {
    /// Whether this is one of Chapter 30's model codes rather than a jurisdiction's
    /// compilation: what makes a citation to it a [`crate::parse::CodeKind::Model`] and
    /// not a `State`.
    #[must_use]
    pub fn is_model(&self) -> bool {
        self.kind == CodeClass::Model
    }

    /// The regular expression fragment matching this code's NAME — everything before the
    /// chapter, title, article or section number.
    ///
    /// For most codes that is the abbreviation itself, spaced and punctuated tolerantly
    /// so that `Mass.Gen.Laws Ann.` is recognised and `code-abbreviation-form` gets to
    /// report it rather than the citation going unparsed.
    ///
    /// Four codes put a subject abbreviation inside the name — `Cal. Penal Code`,
    /// `N.Y. Penal Law`, `Tex. Bus. & Com. Code Ann.`, `Md. Code Ann., Crim. Law`.
    ///
    /// The subject is matched as an ALTERNATION over the `subjects` column, not by shape.
    /// It was a shape once — one to four capitalised words between the two fixed ends —
    /// and the doc comment claimed the ends were "what keeps `Cal.` from matching a
    /// sentence that merely mentions California". They are not: `He was convicted in
    /// Cal. Under Model Penal Code § 210.2 it would be murder.` has a capitalised run
    /// between `Cal.` and `Code` like any real subject does, and it parsed as a
    /// California statute named "Cal. Under Model Penal Code". `--toa` then listed that
    /// statute as an authority, in a document filed in a court. No bound on the SHAPE of
    /// a capitalised run separates a subject from an ordinary sentence; only knowing the
    /// subjects does.
    ///
    /// A code with `subject` set and no `subjects` listed matches nothing at all, which
    /// is deliberate: silence is the failure this table is allowed to have.
    #[must_use]
    pub fn name_pattern(&self) -> String {
        let head = normalise::tolerant_pattern(&self.abbrev);
        if !self.subject {
            return head;
        }
        if self.subjects.is_empty() {
            return String::new();
        }
        // Longest first, so `Civ. Proc.` is never pre-empted by `Civ.`: the regex crate
        // resolves an alternation leftmost-first, and several subjects are prefixes of
        // others.
        let mut subjects: Vec<&String> = self.subjects.iter().collect();
        subjects.sort_by(|a, b| b.len().cmp(&a.len()).then_with(|| a.cmp(b)));
        let subject = subjects
            .iter()
            .map(|s| normalise::tolerant_pattern(s))
            .collect::<Vec<_>>()
            .join("|");
        match (&self.subject_suffix, self.subject_comma) {
            // `Md. Code Ann., Crim. Law` — the subject follows a comma and runs to the
            // section symbol, so there is no closing word to anchor against.
            (None, true) => format!(r"{head}\s*,\s*(?:{subject})"),
            (None, false) => head,
            (Some(suffix), _) => {
                let tail = normalise::tolerant_pattern(suffix);
                format!(r"{head}\s*(?:{subject})\s*{tail}")
            }
        }
    }
}

#[derive(Debug, Default, Deserialize)]
pub(super) struct CodesFile {
    #[serde(default)]
    pub(super) code: Vec<Code>,
}

/// One reporter series: a row of ALWD Appendix 1 in the curated tables, of the Free Law
/// Project's reporters-db in the imported one, or of a user's `[[reporters]]` in
/// `recite.toml`. See `reporters.toml` for what the columns mean and where they come from.
#[derive(Debug, Clone, Deserialize)]
pub struct Reporter {
    /// The citation form, as the table spells it: `F.3d`, `S. Ct.`. A spelling that
    /// differs only in spacing or punctuation resolves to this entry, and the reporter
    /// rules report the difference.
    pub abbrev: String,
    /// The reporter's full title: `Federal Reporter, Third Series`.
    pub name: String,
    /// The key the series of one reporter share — `f` for `F.`, `F.2d`, `F.3d` and
    /// `F.4th` — which is what lets a citation to the wrong series be pointed at the
    /// right one.
    pub family: String,
    /// The series' number within its family, from 1: `F.3d` is 3. The successor of a
    /// closed series is the member of its family numbered one higher.
    #[serde(default = "one")]
    pub series: u8,
    /// The first year of decisions the series covers. Where Appendix 1 and the reporter's
    /// publication history disagree, the earlier of the two, so that a year either source
    /// accepts draws no finding. reporters-db records 1750 wherever it does not know,
    /// which is one reason an uncurated entry's years are never judged.
    pub start: i32,
    /// The last year the series covers, on the same terms as [`Reporter::start`]; `None`
    /// while it is still being published.
    #[serde(default)]
    pub end: Option<i32>,
    /// The final volume of a closed series, where the table records it. A citation to a
    /// later volume is reported, with the next series named where there is one.
    #[serde(default)]
    pub max_volume: Option<u32>,
    /// Appendix 1's kind of reporter: `official`, one the guide stars as official for its
    /// jurisdiction and the default; `unofficial`; `regional`; or `looseleaf`. It orders
    /// the parallel citations a lookup offers, regional first (ALWD 12.4(b)), and holds a
    /// looseleaf service to an exact date (31.1(h)).
    #[serde(default = "official")]
    pub kind: String,
    /// Whose courts report here: `federal`, `state`, or the one state a reporter is
    /// confined to (`ny`); the Canadian table has codes of its own (`canada`, `on`,
    /// `west`). `None` for a regional reporter, which [`Reporter::places`] confines
    /// instead, and wherever the table does not say. It limits the reporters suggested in
    /// place of a mismatched one, and a federal reporter among a case's parallel
    /// citations settles that the case is federal.
    #[serde(default)]
    pub jurisdiction: Option<String>,
    /// The classes of court, by the court table's `class` names, whose decisions this
    /// reporter publishes: `circuit` and `specialized` for `F.3d`.
    /// [`Reporter::accepts_court`] holds a court to these, and `reporter-court-mismatch`
    /// reports one it does not accept. Empty on an imported entry, which accepts every
    /// court.
    #[serde(default)]
    pub court_classes: Vec<String>,
    /// Classes of court that reported here for part of the series' life only, up to
    /// [`Reporter::extra_court_classes_until`]: the district courts in `F.2d`, until
    /// `F. Supp.` began in 1932.
    #[serde(default)]
    pub extra_court_classes: Vec<String>,
    /// The last year, inclusive, in which [`Reporter::extra_court_classes`] report here.
    /// `None` means throughout, and a citation with no year is accepted either way.
    #[serde(default)]
    pub extra_court_classes_until: Option<i32>,
    /// Single courts, by abbreviation, that report here although their class does not:
    /// Appendix 1(B) lists F.2d under the territorial District Court of Alaska to 1946,
    /// and Guam Reports under the District Court of Guam. A class would admit every
    /// district court; these admit the one the appendix names.
    #[serde(default)]
    pub extra_courts: Vec<String>,
    /// The last year, inclusive, in which [`Reporter::extra_courts`] report here. `None`
    /// means throughout.
    #[serde(default)]
    pub extra_courts_until: Option<i32>,
    /// The states whose courts report here, by the courts table's `place`, for a reporter
    /// that holds some states' decisions and not others': Chart 19.2 confines A. to nine
    /// jurisdictions and Cal. Rptr. to California. Empty means no limit by state.
    #[serde(default)]
    pub places: Vec<String>,
    /// The reporter takes more than one court's decisions, so a citation to it names the
    /// deciding court before the year in its parenthetical; `court-parenthetical-missing`
    /// reports one that does not. A public domain citation, which names its own court, is
    /// exempt.
    #[serde(default)]
    pub court_required: bool,
    /// A court the reporter alone identifies; naming it in the parenthetical is redundant.
    #[serde(default)]
    pub implies_court: Option<String>,
    /// A reporter that should be preferred over this one (official over unofficial).
    #[serde(default)]
    pub prefer: Option<String>,
    /// Appendix 1's order of preference among the parallel reporters for one court,
    /// lower first, where the guide states an order. `None` where it does not.
    ///
    /// This is not `prefer` and does not duplicate it. `prefer` answers "which single
    /// reporter should this citation have been?", which is what
    /// `check_official_preference` reports on; all three Supreme Court alternatives
    /// answer `U.S.` to that and so cannot be ordered against each other by it. This
    /// answers the different question "given that U.S. Reports is unavailable, which
    /// next?" — ALWD 12.4(a)'s chain of U.S., then the Supreme Court Reporter, then
    /// Lawyers' Edition, then United States Law Week.
    ///
    /// It is set only for that chain, because outside it the guide does not rank
    /// parallel reporters and `kind` is the whole answer: a state case takes the
    /// regional reporter (12.4(b)), and no order among the rest is stated.
    #[serde(default)]
    pub fallback_rank: Option<u8>,
    /// McGill 3.7.1: `"square"` where the reporter is organised by year and the year is
    /// part of the citation (`[2001] 1 SCR 3`); `"round"` where the volumes run
    /// independently of the year (`(1990) 74 DLR (4th) 321`); `"none"` where the
    /// reporter takes no year of its own. Empty outside the Canadian tables.
    #[serde(default)]
    pub year_brackets: String,
    /// McGill writes a reporter's series in parentheses — `DLR (4th)` — where the
    /// American reporters write `F.4th`.
    #[serde(default)]
    pub series_parenthesised: bool,
    /// The "volume" is the year of the decision, as in the CanLII database identifier
    /// `1998 CanLII 5115`. Such a citation carries its date in the identifier and needs
    /// no year of its own.
    #[serde(default)]
    pub volume_is_year: bool,
    /// Whether this entry was checked against ALWD Appendix 1 by hand.
    ///
    /// The hand-written tables carry the metadata the rules reason over: which classes of
    /// court report to the reporter, which of two parallel reporters the guide prefers,
    /// what the final volume of a closed series is. The Free Law Project's reporters-db,
    /// which `reporters_flp.toml` is generated from, records that a reporter exists and
    /// how it is spelled and nothing more.
    ///
    /// So an uncurated entry is recognised but not judged. It makes the citation visible
    /// to the scanner — which is what stops `126 A.L.R. 1121` being reported as an
    /// unknown reporter, and what lets the typeface and short-form rules run over the
    /// line at all — while the rules that would have to guess at Appendix 1 metadata step
    /// aside. Guessing there would mean telling a lawyer a correct citation is wrong,
    /// which is worse than saying nothing.
    #[serde(default = "yes")]
    pub curated: bool,
}

fn one() -> u8 {
    1
}
fn yes() -> bool {
    true
}
fn official() -> String {
    "official".into()
}

impl Reporter {
    /// Whether `year` falls within the series' publication span, allowing `tol` years of
    /// slack at each end for the ordinary lag between decision and publication.
    #[must_use]
    pub fn covers_year(&self, year: i32, tol: i32) -> bool {
        if year < self.start - tol {
            return false;
        }
        match self.end {
            Some(e) => year <= e + tol,
            None => true,
        }
    }

    /// Whether a court of `class` reports here in `year`: one of
    /// [`Reporter::court_classes`], or one of [`Reporter::extra_court_classes`] up to its
    /// last year. An imported reporter accepts every class, because reporters-db does not
    /// record which courts report to it.
    #[must_use]
    pub fn accepts_court_class(&self, class: &str, year: Option<i32>) -> bool {
        // reporters-db does not record which courts report to a reporter, so an imported
        // entry has no classes at all and would reject every court put to it — turning
        // every citation the import made visible into a reporter-court mismatch. The gate
        // sits here rather than at the call site so that a rule added later cannot
        // reintroduce it.
        if !self.curated {
            return true;
        }
        if self.court_classes.iter().any(|c| c == class) {
            return true;
        }
        if self.extra_court_classes.iter().any(|c| c == class) {
            return match (self.extra_court_classes_until, year) {
                (Some(until), Some(y)) => y <= until,
                (Some(_), None) => true, // no year to contradict it
                (None, _) => true,
            };
        }
        false
    }

    /// [`Reporter::accepts_court_class`], and the single courts of
    /// [`Reporter::extra_courts`] besides.
    ///
    /// A state court is also held to [`Reporter::places`]: `100 A.2d 1 (Cal. 1953)` names
    /// a court whose class the Atlantic Reporter takes, in a state it does not.
    #[must_use]
    pub fn accepts_court(
        &self,
        court: &str,
        class: &str,
        place: Option<&str>,
        year: Option<i32>,
    ) -> bool {
        if self.accepts_court_class(class, year) {
            let elsewhere = class.starts_with("state-")
                && !self.places.is_empty()
                && place.is_some_and(|p| !self.places.iter().any(|q| q == p));
            return !elsewhere;
        }
        self.extra_courts.iter().any(|c| c == court)
            && match (self.extra_courts_until, year) {
                (Some(until), Some(y)) => y <= until,
                _ => true,
            }
    }
}

/// A known point on the line from a volume of United States Reports to the year it
/// covers, from `[[us_volume_anchor]]` in `reporters.toml`.
/// [`crate::data::Tables::us_volume_year`] interpolates between them.
#[derive(Debug, Clone, Deserialize)]
pub struct UsVolumeAnchor {
    /// A volume of United States Reports.
    pub volume: u32,
    /// The year of the decisions that volume reports.
    pub year: i32,
}

/// A spelling of a reporter that appears in real filings but is not the citation form.
///
/// `291 AD2d 298` and `10 Atl. Rep. 39` are both the writer's meaning expressed the wrong
/// way. Recognising them is what turns "recite does not know this reporter" — which sends
/// the writer off to extend the table — into "the citation form is `291 A.D.2d 298`".
#[derive(Debug, Clone, Deserialize)]
pub struct Variation {
    /// The canonical abbreviation, as it appears in one of the reporter tables.
    pub of: String,
    /// The spellings that resolve to it.
    pub spellings: Vec<String>,
    /// Resolve only the spellings as written, periods and all, and not every spelling
    /// that is the same once its periods are gone: `Pac.` is the Pacific Reporter, and
    /// `Pa.C.`, which folds onto it, is not.
    #[serde(default)]
    pub exact: bool,
}

#[derive(Debug, Deserialize, Default)]
pub(super) struct ReportersFile {
    pub(super) reporter: Vec<Reporter>,
    #[serde(default)]
    pub(super) us_volume_anchor: Vec<UsVolumeAnchor>,
    #[serde(default)]
    pub(super) variation: Vec<Variation>,
}

// ---------------------------------------------------------------------------
// Courts
// ---------------------------------------------------------------------------

/// One court of the courts table: how a citation names it, and where it sits in the
/// judicial hierarchy.
#[derive(Debug, Clone, Deserialize)]
pub struct Court {
    /// The abbreviation a court-and-date parenthetical gives it, in Appendix 4's form:
    /// `9th Cir.`, `S.D.N.Y.`, `Ohio Ct. App.`.
    pub abbrev: String,
    /// The court's full name.
    pub name: String,
    /// The kind of court, a key of the table's `[class]` section: it decides which
    /// reporters the court may appear with, and where its decisions come in a string
    /// citation.
    pub class: String,
    /// Whose court this is: `"federal"` or `"state"`, or a province or territory in the
    /// Canadian table. Absent where the table does not say.
    #[serde(default)]
    pub jurisdiction: Option<String>,
    /// The state, territory or district whose court this is, as a two-letter code
    /// (`"ca"`, `"ny"`, `"dc"`, `"pr"`). Absent for a court that sits for the whole
    /// country — the Supreme Court, a court of appeals, the specialised federal
    /// courts — and for an abbreviation too generic to belong to one place.
    ///
    /// Together with `circuit` this is what [`crate::authority`] reasons over; it is
    /// not used by any rule about the form of a citation.
    #[serde(default)]
    pub place: Option<String>,
    /// The federal circuit this court belongs to: its own for a court of appeals, the
    /// one it sits in for a district or bankruptcy court. Absent for state courts and
    /// for federal courts of nationwide subject-matter jurisdiction.
    #[serde(default)]
    pub circuit: Option<String>,
    /// The court that reviews this one, where a statute names one and it is not the
    /// circuit the court sits in: the Federal Circuit over the Court of Federal Claims
    /// and the Court of International Trade (28 U.S.C. § 1295), the Court of Appeals for
    /// the Armed Forces over the service criminal-appeals courts (Art. 67, UCMJ).
    #[serde(default)]
    pub appeals_to: Option<String>,
    /// Courts that took this court's decisions over as their own binding precedent: the
    /// Federal Circuit adopted the Court of Claims and the C.C.P.A. (South Corp. v.
    /// United States), and the Fifth and Eleventh Circuits both adopted the former Fifth
    /// Circuit (Bonner v. City of Prichard).
    #[serde(default)]
    pub adopted_by: Vec<String>,
    /// Which half of a split court of last resort this is: `"civil"` or `"criminal"`.
    /// Texas and Oklahoma each have two, and neither reviews the other.
    #[serde(default)]
    pub subject: Option<String>,
    /// Whether a published decision of this intermediate court binds its own later
    /// panels. Michigan (MCR 7.215(J)(1)), Wisconsin (Cook v. Cook) and North Carolina
    /// (In re Civil Penalty) say yes; most states say no.
    #[serde(default)]
    pub prior_panels_bind: bool,
    /// Whether this intermediate court binds every trial court in the state, or only
    /// those of its own appellate district. Statewide is the majority rule; Texas, Ohio
    /// and Louisiana are districted.
    #[serde(default = "yes")]
    pub inter_binds_statewide: bool,
    /// Other spellings the guide itself uses for this court. Recognised, and NOT reported
    /// as misformatted: where the appendix and a worked example disagree, both are the
    /// guide's own.
    #[serde(default)]
    pub aliases: Vec<String>,
    /// Whether this entry was written by hand, its abbreviation checked against ALWD
    /// Appendix 1 or 4 and its place in the hierarchy added by recite (Appendix 4 gives
    /// only abbreviations). See
    /// [`Reporter::curated`].
    ///
    /// An uncurated court resolves, so the citation is understood and the court-and-date
    /// rules can check its form. What courts-db does not record is everything the
    /// authority rules reason over — the circuit a court sits in, what reviews it, how far
    /// its decisions reach — and those fields take the defaults that claim least, so an
    /// imported court is read as persuasive where a curated one might be mandatory.
    /// Under-claiming is the safe direction: it withholds an argument rather than
    /// inventing one.
    #[serde(default = "yes")]
    pub curated: bool,
}

/// A kind of court, from the courts table's `[class]` section.
#[derive(Debug, Clone, Deserialize)]
pub struct CourtClass {
    /// Where the class's decisions come among authorities cited under one signal: a
    /// lower rank is cited first.
    pub rank: u32,
    /// How a finding names the class: `federal court of appeals`.
    pub label: String,
}

/// Appendix 3(E) and the non-standard forms it rules out.
#[derive(Debug, Deserialize, Default)]
pub struct CaseWords {
    /// Word spelled out in full, against the abbreviation the appendix gives it.
    #[serde(default)]
    pub abbrev: HashMap<String, String>,
    /// A non-standard abbreviation, against the appendix form that replaces it.
    #[serde(default)]
    pub wrong: HashMap<String, String>,
    /// Words that make a party a local government, against the abbreviation ALWD
    /// 19.2(j) forbids for it.
    #[serde(default)]
    pub local_government: HashMap<String, String>,
    /// Words the appendix abbreviates only when something precedes them in the name.
    #[serde(default)]
    pub not_first_word: HashMap<String, String>,
    /// Designations that put a party under 19.2(k) rather than 19.2(j).
    #[serde(default)]
    pub entity_designation: EntityDesignations,
    /// Chart 19.3, the subsequent- and prior-history phrases.
    #[serde(default)]
    pub history: HistoryPhrases,
}

/// Chart 19.3's subsequent- and prior-history phrases, and how they begin.
#[derive(Debug, Deserialize, Default)]
pub struct HistoryPhrases {
    /// The phrases, as the chart spells them: `aff'd`, `rev'g`, `cert. denied`.
    #[serde(default)]
    pub phrases: Vec<String>,
    /// The characters the phrases open with, folded as [`folded_prefix`] folds them;
    /// worked out on first use.
    #[serde(skip)]
    openers: OnceLock<Vec<char>>,
}

/// The longest phrase in Chart 19.3 is well under this. Both sides of a citation are
/// examined for every citation in the document, so the window has to be a constant:
/// folding and lower-casing the whole preceding text made a paragraph of many citations
/// quadratic.
const HISTORY_WINDOW: usize = 48;

impl HistoryPhrases {
    /// Does the text immediately before a citation end with a history phrase, so that the
    /// citation is the same case at a later stage rather than a new authority?
    pub fn ends_with_phrase(&self, before: &str) -> bool {
        let lo = source::floor_char_boundary(before, before.len().saturating_sub(HISTORY_WINDOW));
        let t = before[lo..].trim_end();
        let t = t.strip_suffix(',').unwrap_or(t).trim_end();
        self.phrases.iter().any(|p| {
            folded_suffix(t, p).is_some_and(|at| {
                t[..at]
                    .chars()
                    .next_back()
                    .is_none_or(|c| !c.is_alphanumeric())
            })
        })
    }

    /// Does the text immediately after a citation open with a history phrase?
    pub fn starts_with_phrase(&self, after: &str) -> bool {
        self.phrase_after(after).is_some()
    }

    /// The history phrase the text immediately after a citation opens with, as the
    /// table spells it — the longest one, so that `aff'd in part, rev'd in part` is
    /// not read as `aff'd`.
    pub fn phrase_after(&self, after: &str) -> Option<&str> {
        self.phrase_after_span(after).map(|(p, _)| p)
    }

    /// [`Self::phrase_after`], with the byte offset in `after` at which the phrase
    /// ends, so that a rule can see what follows it.
    pub fn phrase_after_span(&self, after: &str) -> Option<(&str, usize)> {
        let hi = source::floor_char_boundary(after, HISTORY_WINDOW.min(after.len()));
        let window = &after[..hi];
        let t = window.trim_start();
        let t = t.strip_prefix(',').unwrap_or(t).trim_start();
        // 19.8(c): two decisions of one court in a case's history are joined by an
        // italic `and` — `reh'g granted, 441 F.3d 1029 (9th Cir.), and rev'd on reh'g, ...`.
        let t = t.strip_prefix("and ").unwrap_or(t).trim_start();
        // The phrases in the chart open with a letter, and what follows a citation nearly
        // never does — a comma, a parenthesis, the next volume — so most citations are
        // answered here without trying a phrase.
        let openers = self.openers.get_or_init(|| {
            let mut v: Vec<char> = self
                .phrases
                .iter()
                .filter_map(|p| p.chars().next().map(fold_for_phrase))
                .collect();
            v.sort_unstable();
            v.dedup();
            v
        });
        let first = t.chars().next().map(fold_for_phrase)?;
        if openers.binary_search(&first).is_err() {
            return None;
        }
        let lead = window.len() - t.len();
        self.phrases
            .iter()
            .filter_map(|p| folded_prefix(t, p).map(|n| (p.as_str(), lead + n)))
            .max_by_key(|(p, _)| p.len())
    }
}

/// Where `text` ends with `phrase`, ignoring case and the spelling of the apostrophe,
/// the byte offset in `text` at which the phrase begins. [`folded_prefix`] from the other
/// end; this runs for every citation against every phrase in the chart, so it builds
/// nothing either.
fn folded_suffix(text: &str, phrase: &str) -> Option<usize> {
    let mut start = text.len();
    let mut text_chars = text.char_indices().rev();
    for want in phrase.chars().rev() {
        let (at, got) = text_chars.next()?;
        if fold_for_phrase(got) != fold_for_phrase(want) {
            return None;
        }
        start = at;
    }
    Some(start)
}

/// How [`folded_prefix`] and [`folded_suffix`] compare a character.
fn fold_for_phrase(c: char) -> char {
    match c {
        '\u{2019}' | '\u{2018}' | '\u{02bc}' | '`' => '\'',
        // A writer binds `cert. denied` together with a no-break space so that a line
        // never breaks inside it; the phrase is the same phrase.
        '\u{a0}' | '\u{202f}' | '\u{2009}' => ' ',
        c => c.to_ascii_lowercase(),
    }
}

/// Where `text` opens with `phrase`, ignoring case and the spelling of the apostrophe,
/// the number of bytes of `text` the phrase covers. Walks the two together rather than
/// folding and lower-casing copies, so it allocates nothing and the offset it returns
/// is an offset into `text` as written.
fn folded_prefix(text: &str, phrase: &str) -> Option<usize> {
    let fold = fold_for_phrase;
    let mut consumed = 0;
    let mut text_chars = text.char_indices();
    for want in phrase.chars() {
        let (at, got) = text_chars.next()?;
        if fold(got) != fold(want) {
            return None;
        }
        consumed = at + got.len_utf8();
    }
    Some(consumed)
}

/// The designations that, following a locality's name, make a party a governmental entity
/// or an ordinary organisation rather than the local government itself, so that ALWD
/// 19.2(k) governs it rather than 19.2(j): `Kane Cnty. Sch. Dist.`, `Bank of Kane Cnty.`.
#[derive(Debug, Deserialize, Default)]
pub struct EntityDesignations {
    /// The designating words, written out and abbreviated: `Board` and `Bd.`.
    #[serde(default)]
    pub words: Vec<String>,
}

#[derive(Debug, Deserialize, Default)]
pub(super) struct CourtsFile {
    #[serde(default)]
    pub(super) court: Vec<Court>,
    #[serde(default)]
    pub(super) class: HashMap<String, CourtClass>,
    #[serde(default)]
    pub(super) abbrev: HashMap<String, String>,
    /// Appendix 4(A) and 4(B): a court as the appendix names it, against its abbreviation.
    #[serde(default)]
    pub(super) names: HashMap<String, String>,
}
