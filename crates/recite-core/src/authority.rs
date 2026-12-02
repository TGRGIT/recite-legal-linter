//! Mandatory and persuasive authority.
//!
//! Every other part of recite asks whether a citation is written correctly. This part
//! asks a different question: given the court the document is going to, does the cited
//! decision *bind* that court, or merely persuade it? The answer is a matter of judicial
//! hierarchy, not of citation form, so it lives here rather than in `rules/`, and it is
//! silent until a forum is named in configuration:
//!
//! ```toml
//! [authority]
//! court = "9th Cir."
//! ```
//!
//! # What the hierarchy says
//!
//! | Forum | Bound by |
//! |---|---|
//! | Supreme Court of the United States | its own decisions |
//! | a federal court of appeals | the Supreme Court, and its own circuit |
//! | a federal district or bankruptcy court | the Supreme Court, and the circuit it sits in |
//! | a state court of last resort | the Supreme Court on federal questions, and itself |
//! | a state intermediate appellate court | the Supreme Court on federal questions, and its own state's court of last resort |
//! | a state trial court | the above, and its own state's intermediate appellate courts |
//!
//! Three consequences are worth stating because they surprise people. A federal court of
//! appeals does not bind a state court, even a state court inside that circuit: a state
//! court answers to the Supreme Court and to no other federal court. A federal district
//! court binds nobody, not even itself. And a decision of one circuit is only persuasive
//! in another.
//!
//! # Where it depends on the question
//!
//! Two relationships are binding on some questions and not others, and a linter cannot
//! read a proposition to tell which. They are reported as [`Authority::Conditional`]
//! rather than forced into one of the other two:
//!
//! * The Supreme Court binds a state court **on questions of federal law**. On a question
//!   of that state's own law the state's court of last resort is final.
//! * Under *Erie*, a federal court applying a state's law is bound by that state's court
//!   of last resort **on questions of that state's law** — but a federal court usually
//!   sits on federal questions, where a state decision binds it not at all.
//!
//! # What this cannot know
//!
//! Whether a decision is still good law, whether the proposition it is cited for is
//! holding or dictum, whether an intermediate decision has been depublished, and which
//! body of law a sentence rests on. The classification is of *courts*, and it is only as
//! good as the court the citation names: a citation with no court parenthetical, or one
//! whose court recite cannot resolve, is [`Authority::Unknown`].

use std::fmt;
use std::fmt::{Display, Formatter};

use serde::Serialize;

use crate::data::{ResolvedCourt, Tables};

/// How a cited decision stands to the forum the document is going to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Authority {
    /// The forum must follow it.
    Mandatory,
    /// It binds the forum on one class of question and not on others — see the module
    /// documentation. Which class is in [`Classification::reason`].
    Conditional,
    /// The forum may be persuaded by it but need not follow it.
    Persuasive,
    /// The citation names no court, or one recite cannot place in the hierarchy.
    Unknown,
}

impl Authority {
    /// The level as one lower-case word — `mandatory`, `conditional`, `persuasive` or
    /// `unknown` — as `Display` writes it and the JSON carries it.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Authority::Mandatory => "mandatory",
            Authority::Conditional => "conditional",
            Authority::Persuasive => "persuasive",
            Authority::Unknown => "unknown",
        }
    }

    /// The word a table of authorities prints in its own column.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Authority::Mandatory => "Mandatory",
            Authority::Conditional => "Conditional",
            Authority::Persuasive => "Persuasive",
            Authority::Unknown => "—",
        }
    }
}

impl Display for Authority {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// A classification, with the sentence that explains it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Classification {
    /// How the cited decision stands to the forum.
    pub level: Authority,
    /// Why, in one line, naming both courts. Printed as a note under a finding, and
    /// carried in the JSON table of authorities; the human table prints the level only,
    /// because a sentence per row would not fit beside it.
    pub reason: String,
}

impl Classification {
    fn new(level: Authority, reason: impl Into<String>) -> Classification {
        Classification {
            level,
            reason: reason.into(),
        }
    }
}

/// The court the document is going to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Forum {
    /// Canonical abbreviation, as the court table spells it.
    pub abbrev: String,
    /// The court's full name, as [`ResolvedCourt::name`] gives it.
    pub name: String,
    /// One of the court table's classes: `scotus`, `circuit`, `district`, `bankruptcy`,
    /// `specialized`, `state-high`, `state-inter`, `state-trial`.
    pub class: String,
    /// The state or territory whose court it is; `None` for a federal court that sits
    /// for more than one.
    pub place: Option<String>,
    /// The federal circuit it belongs to; `None` for a state court.
    pub circuit: Option<String>,
    /// The court a statute puts over this one, where that is not its circuit.
    pub appeals_to: Option<String>,
    /// Which half of a split court of last resort this is.
    pub subject: Option<String>,
}

impl Forum {
    /// Resolve the court named in `[authority] court` against the table.
    ///
    /// `Err` carries a message naming what was not understood, for a configuration
    /// error: naming the forum wrongly would silently misclassify every authority in
    /// the document, which is worse than refusing to start.
    ///
    /// # Errors
    ///
    /// When `text` is empty or names no court in `tables`, and when it names a court that
    /// cannot be placed in a hierarchy: a level of court rather than a particular one, a
    /// court imported from courts-db that recite has not placed in its own, or a court with
    /// neither a place nor a circuit that does not sit for the whole country.
    pub fn resolve(text: &str, tables: &Tables) -> Result<Forum, String> {
        let text = text.trim();
        if text.is_empty() {
            return Err("is empty".to_string());
        }
        let Some(c) = tables.court(text) else {
            return Err(format!(
                "{text:?} is not a court in the table; add it with [[courts]] or use the \
                 abbreviation from Appendix 1 or 4"
            ));
        };
        if c.generic {
            return Err(format!(
                "{text:?} names a level of court rather than a particular one, so it \
                 cannot be placed in a judicial hierarchy"
            ));
        }
        // A court imported from courts-db has a class derived from someone else's
        // taxonomy and no circuit at all. Naming one as the forum would misclassify every
        // authority in the document against a guess, which is the thing this function
        // refuses to do.
        if !c.curated {
            return Err(format!(
                "{:?} is a court recite recognises but has not placed in its own court \
                 hierarchy; mandatory and persuasive authority cannot be \
                 decided for it. Add it under [[courts]] in recite.toml with its circuit.",
                c.abbrev
            ));
        }
        // The Supreme Court and the specialised federal courts sit for the whole
        // country, so they have neither a place nor a circuit and still have a
        // position in the hierarchy.
        if c.place.is_none() && c.circuit.is_none() && !nationwide(&c.class) {
            return Err(format!(
                "{:?} is not a court whose place in the hierarchy recite knows; \
                 mandatory and persuasive authority cannot be decided for it",
                c.abbrev
            ));
        }
        Ok(Forum {
            abbrev: c.abbrev.clone(),
            name: c.name.clone(),
            class: c.class.clone(),
            place: c.place.clone(),
            circuit: c.circuit.clone(),
            appeals_to: c.appeals_to.clone(),
            subject: c.subject,
        })
    }

    /// How the forum is named in an explanation.
    fn describe(&self) -> &str {
        &self.abbrev
    }
}

/// Classify a cited court against the forum.
#[must_use]
pub fn classify(forum: &Forum, cited: &ResolvedCourt) -> Classification {
    // Everything below reads `place`, `circuit`, `adopted_by`, `subject`,
    // `prior_panels_bind` and `inter_binds_statewide`. On an imported court those are
    // defaults, not facts, and a classification built from them is a statement of law
    // recite cannot support — the worst thing this feature can do.
    if !cited.curated {
        return Classification::new(
            Authority::Unknown,
            format!(
                "{} is not in recite's own court hierarchy, so what \
                 binds {} cannot be decided",
                cited.abbrev,
                forum.describe()
            ),
        );
    }
    // A level of court, not a particular one: `(CA)` with no province, `App. Div.` with
    // no state, an abolished circuit court left deliberately unplaced. Nothing can be
    // said about where it sits.
    if cited.generic
        || (cited.place.is_none()
            && cited.circuit.is_none()
            && cited.adopted_by.is_empty()
            && !nationwide(&cited.class))
    {
        return Classification::new(
            Authority::Unknown,
            format!(
                "{} is not a court recite can place in the hierarchy",
                cited.abbrev
            ),
        );
    }
    let same_court = cited.abbrev == forum.abbrev;
    let same_place = match (&forum.place, &cited.place) {
        (Some(a), Some(b)) => a == b,
        _ => false,
    };
    let same_circuit = match (&forum.circuit, &cited.circuit) {
        (Some(a), Some(b)) => a == b,
        _ => false,
    };
    // A court whose decisions this forum, or the circuit it sits in, took over as its
    // own precedent.
    let adopted = cited
        .adopted_by
        .iter()
        .any(|a| *a == forum.abbrev || Some(a.as_str()) == forum.circuit.as_deref());
    // The court a statute puts over this forum, where that is not its circuit.
    let reviews_forum = forum
        .appeals_to
        .as_deref()
        .is_some_and(|a| a == cited.abbrev);
    let f = forum.describe();
    let c = cited.abbrev.as_str();

    // Erie applies in every federal court, and the state whose law governs is chosen by
    // the forum's conflicts rules, not by geography: a federal court in California
    // routinely applies New York or Delaware law. So a state's court of last resort is
    // conditional authority in any federal forum, not merely a neighbouring one.
    let erie = |cited: &ResolvedCourt| {
        Classification::new(
            Authority::Conditional,
            format!(
                "on a question of {} law, {c} is final and binds {f} under Erie; on a \
                 federal question it does not bind it at all",
                place_name(cited.place.as_deref())
            ),
        )
    };
    let erie_intermediate = || {
        Classification::new(
            Authority::Conditional,
            format!(
                "on a question of {} law {f} follows {c} unless it is convinced the \
                 state's court of last resort would hold otherwise; on a federal \
                 question it does not bind it at all",
                place_name(cited.place.as_deref())
            ),
        )
    };

    match forum.class.as_str() {
        // The Supreme Court answers to nobody — on a federal question. A state's own law
        // is the exception, and it is not Erie: a state's court of last resort is the
        // final expositor of that state's law, and the Supreme Court takes its reading as
        // given rather than reviewing it. So a state high court is conditional here, as it
        // is in every other federal forum, and not merely persuasive.
        "scotus" => match cited.class.as_str() {
            "scotus" => Classification::new(
                Authority::Mandatory,
                "the Supreme Court's own decisions govern until it overrules them",
            ),
            "state-high" => Classification::new(
                Authority::Conditional,
                format!(
                    "on a question of {} law, {c} is the final expositor and {f} takes its \
                     reading as given; on a federal question no court binds {f}",
                    place_name(cited.place.as_deref())
                ),
            ),
            _ => Classification::new(
                Authority::Persuasive,
                format!("no court binds the Supreme Court, so {c} can only persuade it"),
            ),
        },

        // A court of appeals follows the Supreme Court and its own prior panels.
        "circuit" => match cited.class.as_str() {
            "scotus" => {
                Classification::new(Authority::Mandatory, format!("the Supreme Court binds {f}"))
            }
            _ if adopted => Classification::new(
                Authority::Mandatory,
                format!("{f} adopted the decisions of {c} as its own binding precedent"),
            ),
            "circuit" if same_circuit => Classification::new(
                Authority::Mandatory,
                format!("a prior panel of {f} binds later panels of the same circuit"),
            ),
            "circuit" => Classification::new(
                Authority::Persuasive,
                format!("{c} is a different circuit from {f}, which it does not bind"),
            ),
            "state-high" => erie(cited),
            "state-inter" => erie_intermediate(),
            _ => Classification::new(
                Authority::Persuasive,
                format!("{c} is below or outside {f} in the hierarchy"),
            ),
        },

        // A district or bankruptcy court follows the Supreme Court and its own circuit.
        // It binds nothing, not even itself.
        "district" | "bankruptcy" => match cited.class.as_str() {
            "scotus" => {
                Classification::new(Authority::Mandatory, format!("the Supreme Court binds {f}"))
            }
            _ if adopted => Classification::new(
                Authority::Mandatory,
                format!("{f}'s circuit adopted the decisions of {c} as binding precedent"),
            ),
            "circuit" if same_circuit => Classification::new(
                Authority::Mandatory,
                format!("{c} is the circuit {f} sits in, and binds it"),
            ),
            // The Federal Circuit has exclusive appellate jurisdiction over some
            // subjects — patent above all — so its law governs those questions in every
            // district court, whatever circuit the district sits in.
            "circuit" if c == "Fed. Cir." => Classification::new(
                Authority::Conditional,
                format!(
                    "on a question within the Federal Circuit's exclusive jurisdiction, \
                     chiefly patent, its law governs in {f}; on anything else the {} \
                     does",
                    forum.circuit.as_deref().unwrap_or("regional circuit")
                ),
            ),
            "circuit" => Classification::new(
                Authority::Persuasive,
                format!(
                    "{f} sits in the {}, not in {c}",
                    forum.circuit.as_deref().unwrap_or("circuit")
                ),
            ),
            "state-high" => erie(cited),
            "state-inter" => erie_intermediate(),
            "district" | "bankruptcy" => Classification::new(
                Authority::Persuasive,
                format!(
                    "a trial court binds no other court, not even itself, so {c} can only \
                     persuade {f}"
                ),
            ),
            _ => Classification::new(
                Authority::Persuasive,
                format!("{c} is not in {f}'s appellate line"),
            ),
        },

        // A specialised federal court: the Supreme Court, and whatever court the statute
        // puts over it.
        "specialized" => match cited.class.as_str() {
            "scotus" => {
                Classification::new(Authority::Mandatory, format!("the Supreme Court binds {f}"))
            }
            _ if reviews_forum => Classification::new(
                Authority::Mandatory,
                format!("{c} hears appeals from {f}, and binds it"),
            ),
            _ if adopted => Classification::new(
                Authority::Mandatory,
                format!("{f} adopted the decisions of {c} as its own binding precedent"),
            ),
            _ if same_court => Classification::new(
                Authority::Persuasive,
                format!("{f}'s own decisions do not bind it as precedent"),
            ),
            _ => Classification::new(
                Authority::Persuasive,
                format!(
                    "{c} is not the court that reviews {f}; check the statute that governs \
                     appeals from it"
                ),
            ),
        },

        // A state court of last resort is final on its own state's law, and follows the
        // Supreme Court on federal questions.
        "state-high" => match cited.class.as_str() {
            "scotus" => Classification::new(
                Authority::Conditional,
                format!(
                    "the Supreme Court binds {f} on questions of federal law; on {} law \
                     {f} is itself final",
                    place_name(forum.place.as_deref())
                ),
            ),
            "state-high" if same_court => Classification::new(
                Authority::Mandatory,
                format!("{f}'s own decisions govern until it overrules them"),
            ),
            // Texas and Oklahoma each have two courts of last resort, split by subject.
            // Neither reviews the other.
            "state-high" if same_place => split_court(forum, cited),
            "circuit" | "district" | "bankruptcy" | "specialized" => Classification::new(
                Authority::Persuasive,
                format!(
                    "a state court answers to the Supreme Court and to no other federal \
                     court, so {c} can only persuade {f}"
                ),
            ),
            _ => Classification::new(Authority::Persuasive, format!("{c} does not bind {f}")),
        },

        // An intermediate appellate court follows its own court of last resort.
        "state-inter" => match cited.class.as_str() {
            "scotus" => Classification::new(
                Authority::Conditional,
                format!("the Supreme Court binds {f} on questions of federal law"),
            ),
            "state-high" if same_place => Classification::new(
                Authority::Mandatory,
                format!("{c} is {f}'s own court of last resort, and binds it"),
            ),
            // Whether one panel binds the next is a question each state answers for
            // itself, and the table carries the answer.
            "state-inter" if same_place && cited.prior_panels_bind => Classification::new(
                Authority::Mandatory,
                format!(
                    "in this state a published decision of {c} binds its later panels, \
                     which only the court of last resort may overrule"
                ),
            ),
            "state-inter" if same_place => Classification::new(
                Authority::Persuasive,
                format!("a sister panel of {c} does not bind {f}"),
            ),
            "circuit" | "district" | "bankruptcy" | "specialized" => Classification::new(
                Authority::Persuasive,
                format!(
                    "a state court answers to the Supreme Court and to no other federal \
                     court, so {c} can only persuade {f}"
                ),
            ),
            _ => Classification::new(Authority::Persuasive, format!("{c} does not bind {f}")),
        },

        // A trial court follows every appellate court above it in its own state.
        "state-trial" => match cited.class.as_str() {
            "scotus" => Classification::new(
                Authority::Conditional,
                format!("the Supreme Court binds {f} on questions of federal law"),
            ),
            "state-high" if same_place => Classification::new(
                Authority::Mandatory,
                format!("{c} is {f}'s own court of last resort, and binds it"),
            ),
            // Most states make an intermediate decision binding on every trial court;
            // Texas, Ohio and Louisiana bind only the district that decided it.
            "state-inter" if same_place && cited.inter_binds_statewide => Classification::new(
                Authority::Mandatory,
                format!("{c} is an appellate court of {f}'s own state, and binds it"),
            ),
            "state-inter" if same_place => Classification::new(
                Authority::Conditional,
                format!(
                    "in this state {c} binds the trial courts of its own appellate \
                     district only, so this binds {f} if it is the district {f} sits in"
                ),
            ),
            "circuit" | "district" | "bankruptcy" | "specialized" => Classification::new(
                Authority::Persuasive,
                format!(
                    "a state court answers to the Supreme Court and to no other federal \
                     court, so {c} can only persuade {f}"
                ),
            ),
            _ => Classification::new(Authority::Persuasive, format!("{c} does not bind {f}")),
        },

        other => Classification::new(
            Authority::Unknown,
            format!("recite does not know where a court of class {other:?} sits"),
        ),
    }
}

/// One court in the line of authority that makes a decision binding on the forum.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Link {
    /// Canonical abbreviation, as the court table spells it.
    pub court: String,
    /// The court's full name, as [`ResolvedCourt::name`] gives it; the abbreviation again
    /// for a court in the middle of the chain that the table does not hold.
    pub name: String,
    /// What this court is in the chain: the cited court, the forum, a court between the
    /// two, or the cited court and the forum at once.
    pub role: Role,
    /// How this court stands to the next one down the chain; `None` on the last.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub over_next: Option<Relation>,
}

/// Where a court sits in a chain of authority.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    /// The court that decided the cited case.
    Cited,
    /// A court between the two, named because it is how the line runs.
    Via,
    /// The court the document is going to.
    Forum,
    /// The cited court is the forum: its own precedent binds it.
    Own,
}

/// What one court in a chain is to the court below it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Relation {
    /// It hears appeals from the court below.
    Reviews,
    /// The court below, or its circuit, took its decisions over as binding precedent.
    Adopted,
    /// It binds the court below without reviewing it directly — a state's court of last
    /// resort over its trial courts, say, or an appellate court over every trial court
    /// in the state.
    Binds,
}

impl Relation {
    /// The phrase a chain prints between two courts, reading down.
    #[must_use]
    pub fn phrase(self) -> &'static str {
        match self {
            Relation::Reviews => "hears appeals from",
            Relation::Adopted => "adopted as binding precedent by",
            Relation::Binds => "binds",
        }
    }
}

/// The line of courts that makes `cited` binding on `forum`, from the cited court down.
///
/// `verdict` is [`classify`]'s answer for the same two courts, taken rather than worked
/// out again so the chain cannot disagree with the level printed beside it. What a
/// classification of [`Authority::Mandatory`] claims, drawn out: `U.S.` over
/// `9th Cir.` over `N.D. Cal.` rather than the bare word. Empty for anything that is not
/// mandatory, because a chain there would be a claim recite is not making. A court in
/// the middle is named from `tables`; the Supreme Court binds every federal court
/// directly, and the circuit between is drawn because that is the line appeals run
/// along, not because the Supreme Court's authority passes through it.
pub fn chain(
    forum: &Forum,
    cited: &ResolvedCourt,
    verdict: &Classification,
    tables: &Tables,
) -> Vec<Link> {
    if verdict.level != Authority::Mandatory {
        return Vec::new();
    }
    let link = |court: &str, name: &str, role: Role, over_next: Option<Relation>| Link {
        court: court.to_string(),
        name: name.to_string(),
        role,
        over_next,
    };
    let via = |abbrev: &str, over_next: Relation| {
        let name = tables
            .court(abbrev)
            .map(|c| c.name)
            .unwrap_or_else(|| abbrev.to_string());
        link(abbrev, &name, Role::Via, Some(over_next))
    };
    let top = |r: Relation| link(&cited.abbrev, &cited.name, Role::Cited, Some(r));
    let bottom = link(&forum.abbrev, &forum.name, Role::Forum, None);

    if cited.abbrev == forum.abbrev {
        return vec![link(&forum.abbrev, &forum.name, Role::Own, None)];
    }
    let federal_trial = matches!(forum.class.as_str(), "district" | "bankruptcy");
    // The circuit a federal trial court sits in, where it is not the forum itself.
    let circuit = forum
        .circuit
        .as_deref()
        .filter(|c| federal_trial && *c != forum.abbrev);

    if cited.class == "scotus" {
        let middle = circuit.or_else(|| {
            forum
                .appeals_to
                .as_deref()
                .filter(|a| forum.class == "specialized" && *a != cited.abbrev)
        });
        return match middle {
            Some(m) => vec![top(Relation::Reviews), via(m, Relation::Reviews), bottom],
            None => vec![top(Relation::Reviews), bottom],
        };
    }
    if cited.adopted_by.contains(&forum.abbrev) {
        return vec![top(Relation::Adopted), bottom];
    }
    if let Some(c) = circuit.filter(|c| cited.adopted_by.iter().any(|a| a == c)) {
        return vec![top(Relation::Adopted), via(c, Relation::Reviews), bottom];
    }
    let relation = match (cited.class.as_str(), forum.class.as_str()) {
        ("circuit", "district" | "bankruptcy") => Relation::Reviews,
        (_, "specialized") => Relation::Reviews,
        ("state-high", "state-inter") => Relation::Reviews,
        _ => Relation::Binds,
    };
    vec![top(relation), bottom]
}

/// Texas and Oklahoma split final authority between two courts by subject matter, and
/// neither reviews the other.
fn split_court(forum: &Forum, cited: &ResolvedCourt) -> Classification {
    let subject = |s: Option<&str>| match s {
        Some("criminal") => "criminal",
        Some("civil") => "civil",
        _ => "other",
    };
    Classification::new(
        Authority::Conditional,
        format!(
            "{} and {} are separate courts of last resort for {} in {}: {} is final on {} \
             matters and does not review {}",
            cited.abbrev,
            forum.abbrev,
            place_name(cited.place.as_deref()),
            place_name(cited.place.as_deref()),
            cited.abbrev,
            subject(cited.subject.as_deref()),
            forum.abbrev,
        ),
    )
}

/// Does `higher` hear appeals from `lower` — is it a court that can affirm, reverse or
/// vacate `lower`'s decision, or deny certiorari from it?
///
/// The question the prior- and subsequent-history rules ask, and a narrower one than
/// [`classify`] answers: a court binds many it does not review. The answer is `None`
/// where recite cannot say — an imported court, a level of court with no place — so
/// that a rule reading it withholds a finding rather than guessing. The same court is
/// `Some(true)`: a court modifies, amends and vacates its own decisions on rehearing.
#[must_use]
pub fn reviews(higher: &ResolvedCourt, lower: &ResolvedCourt) -> Option<bool> {
    if !higher.curated || !lower.curated || higher.generic || lower.generic {
        return None;
    }
    if higher.abbrev == lower.abbrev {
        return Some(true);
    }
    // A state court the table does not place — `App. Div.` with no state, which ALWD
    // 19.6 allows where the reporter names the state — cannot be said to be reviewed by
    // anyone in particular, or to review anyone; a federal trial court with no circuit
    // likewise.
    let unplaced = |c: &ResolvedCourt| {
        (c.class.starts_with("state-") && c.place.is_none())
            || (matches!(c.class.as_str(), "district" | "bankruptcy") && c.circuit.is_none())
    };
    if unplaced(higher) || unplaced(lower) {
        return None;
    }
    let same_place = match (&higher.place, &lower.place) {
        (Some(a), Some(b)) => a == b,
        _ => false,
    };
    // Two courts of one state at the same level — New York's Appellate Term under its
    // Appellate Division, Texas's two courts of last resort — may or may not stand one
    // over the other, and the table does not say which; nothing is claimed.
    if same_place && higher.class.starts_with("state-") && higher.class == lower.class {
        return None;
    }
    let answer = match higher.class.as_str() {
        // The Supreme Court reviews every court in the country: the federal courts on
        // appeal and certiorari, the state courts on certiorari on federal questions.
        "scotus" => true,
        "circuit" => {
            // The Federal Circuit hears appeals from every district court in the cases its
            // statute gives it, patent cases above all; the two emergency courts of
            // appeals did the same for price-control cases. None of them is the circuit
            // of any district, and each reviews them all.
            let nationwide = matches!(
                higher.abbrev.as_str(),
                "Fed. Cir." | "Emer. Ct. App." | "Temp. Emer. Ct. App."
            );
            // 19.6(c)(2)'s Fifth Circuit units sat over the districts of a circuit they
            // are not named for: Unit B over Georgia, Florida and Alabama, which are the
            // Eleventh Circuit's now, and the former Fifth Circuit over both.
            let sits_for = |circuit: &str| {
                circuit == higher.abbrev
                    || higher.circuit.as_deref() == Some(circuit)
                    || higher.adopted_by.iter().any(|a| a == circuit)
            };
            (matches!(lower.class.as_str(), "district" | "bankruptcy")
                && (nationwide || lower.circuit.as_deref().is_some_and(sits_for)))
                // The C.C.P.A. sat where the Federal Circuit, which adopted its precedent,
                // sits now: over the Customs Court.
                || lower.appeals_to.as_deref().is_some_and(sits_for)
                || (lower.class == "specialized" && lower.appeals_to.is_none())
        }
        // A district court hears appeals from its own bankruptcy court.
        "district" => {
            lower.class == "bankruptcy"
                && lower
                    .abbrev
                    .strip_prefix("Bankr. ")
                    .is_some_and(|base| base == higher.abbrev)
        }
        // A bankruptcy appellate panel hears them for the circuit's bankruptcy courts.
        "bankruptcy" => {
            higher.abbrev.starts_with("B.A.P. ")
                && lower.class == "bankruptcy"
                && lower.abbrev.starts_with("Bankr. ")
                && lower.circuit.is_some()
                && lower.circuit == higher.circuit
        }
        "specialized" => lower.appeals_to.as_deref() == Some(higher.abbrev.as_str()),
        "state-high" => same_place && matches!(lower.class.as_str(), "state-inter" | "state-trial"),
        "state-inter" => same_place && lower.class == "state-trial",
        _ => false,
    };
    Some(answer)
}

/// Classes of court that sit for the whole country, and so carry neither a place nor a
/// circuit while still having a position in the hierarchy.
fn nationwide(class: &str) -> bool {
    matches!(class, "scotus" | "specialized")
}

/// A state or territory's name from its code, for an explanation that reads as prose.
pub(crate) fn place_name(code: Option<&str>) -> &str {
    let Some(code) = code else {
        return "that state's";
    };
    match code {
        "al" => "Alabama",
        "ak" => "Alaska",
        "az" => "Arizona",
        "ar" => "Arkansas",
        "ca" => "California",
        "co" => "Colorado",
        "ct" => "Connecticut",
        "de" => "Delaware",
        "dc" => "District of Columbia",
        "fl" => "Florida",
        "ga" => "Georgia",
        "hi" => "Hawaii",
        "id" => "Idaho",
        "il" => "Illinois",
        "in" => "Indiana",
        "ia" => "Iowa",
        "ks" => "Kansas",
        "ky" => "Kentucky",
        "la" => "Louisiana",
        "me" => "Maine",
        "md" => "Maryland",
        "ma" => "Massachusetts",
        "mi" => "Michigan",
        "mn" => "Minnesota",
        "ms" => "Mississippi",
        "mo" => "Missouri",
        "mt" => "Montana",
        "ne" => "Nebraska",
        "nv" => "Nevada",
        "nh" => "New Hampshire",
        "nj" => "New Jersey",
        "nm" => "New Mexico",
        "ny" => "New York",
        "nc" => "North Carolina",
        "nd" => "North Dakota",
        "oh" => "Ohio",
        "ok" => "Oklahoma",
        "or" => "Oregon",
        "pa" => "Pennsylvania",
        "ri" => "Rhode Island",
        "sc" => "South Carolina",
        "sd" => "South Dakota",
        "tn" => "Tennessee",
        "tx" => "Texas",
        "ut" => "Utah",
        "vt" => "Vermont",
        "va" => "Virginia",
        "wa" => "Washington",
        "wv" => "West Virginia",
        "wi" => "Wisconsin",
        "wy" => "Wyoming",
        "pr" => "Puerto Rico",
        "gu" => "Guam",
        "vi" => "the Virgin Islands",
        "mp" => "the Northern Mariana Islands",
        "as" => "American Samoa",
        "cz" => "the Canal Zone",
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::System;
    use std::sync::Arc;

    fn tables() -> Arc<Tables> {
        Tables::builtin(System::Us)
    }

    fn forum(abbrev: &str) -> Forum {
        Forum::resolve(abbrev, &tables()).expect(abbrev)
    }

    fn level(forum_abbrev: &str, cited_abbrev: &str) -> Authority {
        let t = tables();
        let cited = t.court(cited_abbrev).expect(cited_abbrev);
        classify(&forum(forum_abbrev), &cited).level
    }

    fn why(forum_abbrev: &str, cited_abbrev: &str) -> String {
        let t = tables();
        let cited = t.court(cited_abbrev).expect(cited_abbrev);
        classify(&forum(forum_abbrev), &cited).reason
    }

    fn chain_of(forum_abbrev: &str, cited_abbrev: &str) -> Vec<(String, Role, Option<Relation>)> {
        let t = tables();
        let cited = t.court(cited_abbrev).expect(cited_abbrev);
        let f = forum(forum_abbrev);
        chain(&f, &cited, &classify(&f, &cited), &t)
            .into_iter()
            .map(|l| (l.court, l.role, l.over_next))
            .collect()
    }

    fn l(court: &str, role: Role, over: Option<Relation>) -> (String, Role, Option<Relation>) {
        (court.to_string(), role, over)
    }

    #[test]
    fn the_chain_runs_from_the_supreme_court_through_the_circuit() {
        use Relation::*;
        use Role::*;
        assert_eq!(
            chain_of("N.D. Cal.", "U.S."),
            [
                l("U.S.", Cited, Some(Reviews)),
                l("9th Cir.", Via, Some(Reviews)),
                l("N.D. Cal.", Forum, None),
            ]
        );
        assert_eq!(
            chain_of("9th Cir.", "U.S."),
            [l("U.S.", Cited, Some(Reviews)), l("9th Cir.", Forum, None)]
        );
        assert_eq!(
            chain_of("N.D. Cal.", "9th Cir."),
            [
                l("9th Cir.", Cited, Some(Reviews)),
                l("N.D. Cal.", Forum, None)
            ]
        );
        // The names come with it, the middle one from the table.
        let t = tables();
        let (f, us) = (forum("N.D. Cal."), t.court("U.S.").unwrap());
        let links = chain(&f, &us, &classify(&f, &us), &t);
        assert_eq!(
            links[1].name,
            "United States Court of Appeals for the Ninth Circuit"
        );
    }

    #[test]
    fn a_court_bound_by_its_own_decisions_is_a_chain_of_one() {
        assert_eq!(
            chain_of("9th Cir.", "9th Cir."),
            [l("9th Cir.", Role::Own, None)]
        );
    }

    #[test]
    fn a_state_chain_stays_in_the_state() {
        assert_eq!(
            chain_of("Cal. Ct. App.", "Cal."),
            [
                l("Cal.", Role::Cited, Some(Relation::Reviews)),
                l("Cal. Ct. App.", Role::Forum, None)
            ]
        );
    }

    #[test]
    fn nothing_that_is_not_mandatory_has_a_chain() {
        // Persuasive, and conditional under Erie: neither is a claim of a binding line.
        assert!(chain_of("N.D. Cal.", "7th Cir.").is_empty());
        assert!(chain_of("N.D. Cal.", "Cal.").is_empty());
        assert!(chain_of("Cal.", "U.S.").is_empty());
    }

    #[test]
    fn a_forum_must_be_a_court_that_has_a_place_in_the_hierarchy() {
        let t = tables();
        assert_eq!(forum("9th Cir.").circuit.as_deref(), Some("9th Cir."));
        assert_eq!(forum("S.D.N.Y.").circuit.as_deref(), Some("2d Cir."));
        assert_eq!(forum("S.D.N.Y.").place.as_deref(), Some("ny"));
        assert_eq!(forum("Cal. Ct. App.").place.as_deref(), Some("ca"));
        assert!(Forum::resolve("", &t).is_err());
        assert!(Forum::resolve("Not A Court", &t)
            .unwrap_err()
            .contains("not a court"));
        // A court the table holds but cannot place: the generic Appellate Division.
        assert!(Forum::resolve("App. Div.", &t).is_err());
    }

    #[test]
    fn the_supreme_court_binds_every_federal_court() {
        for f in ["9th Cir.", "S.D.N.Y.", "D. Mass.", "Fed. Cl."] {
            assert_eq!(level(f, "U.S."), Authority::Mandatory, "{f}");
        }
    }

    #[test]
    fn a_circuit_binds_itself_and_its_districts_and_nobody_else() {
        assert_eq!(level("9th Cir.", "9th Cir."), Authority::Mandatory);
        assert_eq!(level("N.D. Cal.", "9th Cir."), Authority::Mandatory);
        assert_eq!(level("C.D. Cal.", "9th Cir."), Authority::Mandatory);
        // A different circuit, and a district in it.
        assert_eq!(level("9th Cir.", "2d Cir."), Authority::Persuasive);
        assert_eq!(level("N.D. Cal.", "2d Cir."), Authority::Persuasive);
        assert_eq!(level("S.D.N.Y.", "9th Cir."), Authority::Persuasive);
        assert!(
            why("S.D.N.Y.", "9th Cir.").contains("2d Cir."),
            "{}",
            why("S.D.N.Y.", "9th Cir.")
        );
    }

    #[test]
    fn a_district_court_binds_no_one() {
        // Not another district, not the same district, not its own circuit.
        assert_eq!(level("N.D. Cal.", "C.D. Cal."), Authority::Persuasive);
        assert_eq!(level("N.D. Cal.", "N.D. Cal."), Authority::Persuasive);
        assert_eq!(level("9th Cir.", "N.D. Cal."), Authority::Persuasive);
        assert_eq!(level("Cal.", "N.D. Cal."), Authority::Persuasive);
    }

    #[test]
    fn a_federal_court_of_appeals_does_not_bind_a_state_court() {
        // Even the circuit the state sits in.
        assert_eq!(level("Cal.", "9th Cir."), Authority::Persuasive);
        assert_eq!(level("Cal. Ct. App.", "9th Cir."), Authority::Persuasive);
        assert_eq!(level("Cal. Super. Ct.", "9th Cir."), Authority::Persuasive);
        let r = why("Cal. Ct. App.", "9th Cir.");
        assert!(r.contains("no other federal court"), "{r}");
    }

    #[test]
    fn a_state_hierarchy_binds_downwards_within_one_state() {
        // The high court binds the intermediate and trial courts of its own state.
        assert_eq!(level("Cal. Ct. App.", "Cal."), Authority::Mandatory);
        assert_eq!(level("Cal. Super. Ct.", "Cal."), Authority::Mandatory);
        // The intermediate court binds trial courts but not itself.
        assert_eq!(
            level("Cal. Super. Ct.", "Cal. Ct. App."),
            Authority::Mandatory
        );
        assert_eq!(
            level("Cal. Ct. App.", "Cal. Ct. App."),
            Authority::Persuasive
        );
        // And nothing from another state binds any of them.
        assert_eq!(level("Cal. Ct. App.", "N.Y."), Authority::Persuasive);
        assert_eq!(level("Cal.", "N.Y."), Authority::Persuasive);
        // A high court is not bound by its own intermediate court.
        assert_eq!(level("Cal.", "Cal. Ct. App."), Authority::Persuasive);
    }

    #[test]
    fn the_massachusetts_chain_runs_through_every_trial_department() {
        // Appendix 1(B) names the Boston Municipal Court where Appendix 4(B) does not, so
        // it is in the table on the same footing as the Superior Court. Both are
        // departments of the Trial Court of the Commonwealth, and the hierarchy treats
        // every one of them alike.
        for f in [
            "Mass. Super. Ct.",
            "Mass. Dist. Ct.",
            "Bos. Mun. Ct.",
            "Mass. Commw. Ct.",
        ] {
            assert_eq!(forum(f).place.as_deref(), Some("ma"), "{f}");
            // Both Massachusetts appellate courts bind the whole trial bench: the Appeals
            // Court binds statewide, which is the default and the Massachusetts answer.
            assert_eq!(level(f, "Mass."), Authority::Mandatory, "{f}");
            assert_eq!(level(f, "Mass. App. Ct."), Authority::Mandatory, "{f}");
            // A state court answers to the Supreme Court on federal questions and to no
            // other federal court, whatever circuit it sits in.
            assert_eq!(level(f, "U.S."), Authority::Conditional, "{f}");
            assert_eq!(level(f, "1st Cir."), Authority::Persuasive, "{f}");
            assert_eq!(level(f, "D. Mass."), Authority::Persuasive, "{f}");
            // And no trial department binds another, or itself.
            assert_eq!(level(f, "Bos. Mun. Ct."), Authority::Persuasive, "{f}");
            assert_eq!(level(f, "Mass. Super. Ct."), Authority::Persuasive, "{f}");
        }
        // Upwards, the trial bench binds nothing at all.
        assert_eq!(
            level("Mass. App. Ct.", "Bos. Mun. Ct."),
            Authority::Persuasive
        );
        assert_eq!(level("Mass.", "Bos. Mun. Ct."), Authority::Persuasive);
        // A sister Appeals Court panel does not bind, but the SJC always does.
        assert_eq!(
            level("Mass. App. Ct.", "Mass. App. Ct."),
            Authority::Persuasive
        );
        assert_eq!(level("Mass. App. Ct.", "Mass."), Authority::Mandatory);
        // Erie runs the other way across the line, on Massachusetts law only.
        assert_eq!(level("D. Mass.", "Mass."), Authority::Conditional);
        assert_eq!(level("1st Cir.", "Mass. App. Ct."), Authority::Conditional);
    }

    #[test]
    fn the_supreme_court_binds_a_state_court_only_on_federal_questions() {
        for f in ["Cal.", "Cal. Ct. App.", "Cal. Super. Ct."] {
            assert_eq!(level(f, "U.S."), Authority::Conditional, "{f}");
            assert!(why(f, "U.S.").contains("federal law"), "{}", why(f, "U.S."));
        }
        assert!(
            why("Cal.", "U.S.").contains("California"),
            "{}",
            why("Cal.", "U.S.")
        );
    }

    /// A federal court applies whatever state's law its forum's conflicts rules select,
    /// which is routinely a state outside its circuit. Keying Erie to geography reported
    /// controlling authority as merely persuasive.
    #[test]
    fn erie_reaches_any_state_not_merely_a_neighbouring_one() {
        for f in ["N.D. Cal.", "9th Cir.", "Bankr. S.D.N.Y."] {
            assert_eq!(level(f, "Cal."), Authority::Conditional, "{f}");
            assert_eq!(
                level(f, "N.Y."),
                Authority::Conditional,
                "{f} can be called on to apply New York law"
            );
            assert_eq!(level(f, "Del."), Authority::Conditional, "{f}");
        }
        let r = why("N.D. Cal.", "Del.");
        assert!(r.contains("Erie") && r.contains("Delaware"), "{r}");
        // An intermediate state court is evidence of that state's law, not final on it.
        assert_eq!(level("N.D. Cal.", "Cal. Ct. App."), Authority::Conditional);
        assert!(
            why("N.D. Cal.", "Cal. Ct. App.").contains("court of last resort would hold"),
            "{}",
            why("N.D. Cal.", "Cal. Ct. App.")
        );
    }

    /// Texas and Oklahoma each have two courts of last resort, split by subject. Neither
    /// reviews the other, so neither binds the other.
    #[test]
    fn a_split_court_of_last_resort_does_not_bind_its_counterpart() {
        for (a, b) in [
            ("Tex.", "Tex. Crim. App."),
            ("Tex. Crim. App.", "Tex."),
            ("Okla.", "Okla. Crim. App."),
            ("Okla. Crim. App.", "Okla."),
        ] {
            assert_eq!(level(a, b), Authority::Conditional, "{a} <- {b}");
            let r = why(a, b);
            assert!(r.contains("separate courts of last resort"), "{r}");
            assert!(r.contains(b), "the reason names the cited court: {r}");
        }
        // Each still governs itself.
        assert_eq!(level("Tex.", "Tex."), Authority::Mandatory);
        assert_eq!(
            level("Tex. Crim. App.", "Tex. Crim. App."),
            Authority::Mandatory
        );
        // And a state with one court of last resort is unaffected.
        assert_eq!(level("Cal.", "Cal."), Authority::Mandatory);
    }

    /// 28 U.S.C. s 1295 and Art. 67 UCMJ put a particular court over each of these, and
    /// it is not the circuit they sit in — they sit in none.
    #[test]
    fn a_specialised_court_is_bound_by_the_court_that_reviews_it() {
        for f in ["Fed. Cl.", "Ct. Int'l Trade", "Cust. Ct."] {
            assert_eq!(level(f, "Fed. Cir."), Authority::Mandatory, "{f}");
            assert!(why(f, "Fed. Cir.").contains("hears appeals from"), "{f}");
        }
        for f in ["A. Ct. Crim. App.", "A.F. Ct. Crim. App."] {
            assert_eq!(level(f, "C.A.A.F."), Authority::Mandatory, "{f}");
        }
        // Another circuit is not the one that reviews them.
        assert_eq!(level("Fed. Cl.", "9th Cir."), Authority::Persuasive);
        assert_eq!(level("Fed. Cl.", "U.S."), Authority::Mandatory);
    }

    /// South Corp. v. United States and Bonner v. City of Prichard: a court can take
    /// over an abolished court's decisions as its own binding precedent.
    #[test]
    fn adopted_precedent_binds_the_court_that_adopted_it() {
        assert_eq!(level("Fed. Cir.", "Ct. Cl."), Authority::Mandatory);
        assert_eq!(level("Fed. Cir.", "C.C.P.A."), Authority::Mandatory);
        assert!(
            why("Fed. Cir.", "Ct. Cl.").contains("adopted"),
            "{}",
            why("Fed. Cir.", "Ct. Cl.")
        );
        // The former Fifth Circuit binds both of its successors, and nobody else.
        assert_eq!(level("5th Cir.", "Former 5th Cir."), Authority::Mandatory);
        assert_eq!(level("11th Cir.", "Former 5th Cir."), Authority::Mandatory);
        assert_eq!(level("9th Cir.", "Former 5th Cir."), Authority::Persuasive);
        // And through a district court in one of them.
        assert_eq!(level("N.D. Ala.", "Former 5th Cir."), Authority::Mandatory);
    }

    /// The Federal Circuit's exclusive subjects reach every district court, whatever
    /// circuit it sits in.
    #[test]
    fn the_federal_circuit_governs_its_own_subjects_everywhere() {
        assert_eq!(level("N.D. Cal.", "Fed. Cir."), Authority::Conditional);
        let r = why("N.D. Cal.", "Fed. Cir.");
        assert!(r.contains("patent"), "{r}");
        // A regional circuit does not apply Federal Circuit law.
        assert_eq!(level("9th Cir.", "Fed. Cir."), Authority::Persuasive);
    }

    /// Michigan, Wisconsin and North Carolina make a published intermediate decision
    /// bind later panels; most states do not.
    #[test]
    fn whether_a_prior_panel_binds_is_a_question_each_state_answers() {
        for f in ["Mich. Ct. App.", "Wis. Ct. App.", "N.C. Ct. App."] {
            assert_eq!(level(f, f), Authority::Mandatory, "{f}");
            assert!(why(f, f).contains("binds its later panels"), "{f}");
        }
        for f in ["Cal. Ct. App.", "Ill. App. Ct."] {
            assert_eq!(level(f, f), Authority::Persuasive, "{f}");
        }
    }

    /// Most states make an intermediate decision bind every trial court; Texas, Ohio and
    /// Louisiana bind only the district that decided it.
    #[test]
    fn a_districted_intermediate_court_binds_only_its_own_district() {
        assert_eq!(
            level("Cal. Super. Ct.", "Cal. Ct. App."),
            Authority::Mandatory
        );
        assert_eq!(level("Tex. Dist. Ct.", "Tex. App."), Authority::Conditional);
        let r = why("Tex. Dist. Ct.", "Tex. App.");
        assert!(r.contains("appellate district"), "{r}");
    }

    /// The pre-1912 circuit courts were trial courts, abolished by the Judicial Code of
    /// 1911. They are not the courts of appeals their abbreviations resemble.
    #[test]
    fn an_abolished_circuit_court_is_not_the_modern_circuit() {
        let t = tables();
        let old = t.court("C.C.D. Mass.").expect("C.C.D. Mass.");
        assert!(old.circuit.is_none(), "{old:?}");
        assert_eq!(classify(&forum("D. Mass."), &old).level, Authority::Unknown);
        assert_eq!(classify(&forum("1st Cir."), &old).level, Authority::Unknown);
        // And an enumerated abbreviation that merely begins with C.C. is itself.
        let ccpa = t.court("C.C.P.A.").expect("C.C.P.A.");
        assert_eq!(ccpa.abbrev, "C.C.P.A.");
    }

    #[test]
    fn the_supreme_court_answers_to_nobody_on_a_federal_question() {
        assert_eq!(level("U.S.", "U.S."), Authority::Mandatory);
        assert_eq!(level("U.S.", "9th Cir."), Authority::Persuasive);
        // A state's own law is the exception, and recite used to get it wrong: it called
        // a state court of last resort merely persuasive in the Supreme Court, which is
        // false on a question of that state's law. The state's high court is the final
        // expositor of it, so the relationship is conditional — the same answer every
        // other federal forum gives, and one that draws no finding.
        assert_eq!(level("U.S.", "Cal."), Authority::Conditional);
        assert!(
            why("U.S.", "Cal.").contains("California"),
            "{}",
            why("U.S.", "Cal.")
        );
        // An intermediate state court is a different matter: it does not bind the
        // Supreme Court on any question, because its own high court can overrule it.
        assert_eq!(level("U.S.", "Cal. Ct. App."), Authority::Persuasive);
    }

    #[test]
    fn a_bankruptcy_court_follows_the_circuit_it_sits_in() {
        assert_eq!(level("Bankr. S.D.N.Y.", "2d Cir."), Authority::Mandatory);
        assert_eq!(level("Bankr. S.D.N.Y.", "9th Cir."), Authority::Persuasive);
        assert_eq!(level("Bankr. S.D.N.Y.", "U.S."), Authority::Mandatory);
    }

    #[test]
    fn a_court_that_cannot_be_placed_is_unknown_not_persuasive() {
        let t = tables();
        let cited = t.court("App. Div.").expect("App. Div. is in the table");
        assert_eq!(classify(&forum("N.Y."), &cited).level, Authority::Unknown);
    }

    #[test]
    fn every_forum_class_is_handled() {
        // A rule that fell through to the catch-all would report every authority as
        // unknown, which reads like a bug in the table rather than in the code.
        let t = tables();
        let scotus = t.court("U.S.").unwrap();
        for f in [
            "U.S.",
            "9th Cir.",
            "N.D. Cal.",
            "Bankr. S.D.N.Y.",
            "Fed. Cl.",
            "Cal.",
            "Cal. Ct. App.",
            "Cal. Super. Ct.",
        ] {
            let c = classify(&forum(f), &scotus);
            assert_ne!(c.level, Authority::Unknown, "{f}: {}", c.reason);
            assert!(!c.reason.is_empty(), "{f}");
        }
    }

    #[test]
    fn place_names_read_as_prose() {
        assert_eq!(place_name(Some("ca")), "California");
        assert_eq!(place_name(Some("vi")), "the Virgin Islands");
        assert_eq!(place_name(None), "that state's");
        assert_eq!(place_name(Some("zz")), "zz");
    }
}
