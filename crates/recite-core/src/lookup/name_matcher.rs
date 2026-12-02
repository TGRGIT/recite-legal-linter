//! Does the case name a writer put before a citation agree with the name the database
//! records at it?
//!
//! `lookup-not-found` catches a citation with nothing at it. It cannot catch the other
//! failure, which is the one that costs sanctions: a citation to a real volume and page
//! whose opinion is a different case from the one named. That is what an invented
//! citation usually looks like — the name is plausible, the reporter and page are real,
//! and they belong to someone else's case. The lookup already brings back the recorded
//! name; this module compares it with what the document says, on the machine, so nothing
//! more is sent than before.
//!
//! The comparison is deliberately tolerant, because the two names are written to
//! different conventions. The manuals abbreviate (`Bd. of Educ.`), drop given names and
//! `et al.`, and keep only the first party on each side; CourtListener's record may do
//! any, all or none of that, and often carries the case as the reporter printed it. So:
//!
//! * a side agrees when the two share one significant word, after both are put through
//!   the same abbreviation table and stripped of punctuation — `Board` and `Bd.` are the
//!   same word, `Comm'n` and `Commission` are the same word;
//! * an acronym agrees with the initials of the words it stands for, so `NRDC` matches
//!   `Natural Resources Defense Council`;
//! * `State`, `People` and `Commonwealth` stand for any state, because a manual writes
//!   `Ohio v. Roberts` where the reporter prints `State v. Roberts`, and a state's name
//!   is read in its abbreviated form too (`Wash.`, `Mass.`); a named state is still
//!   itself, so `Texas v. New Mexico` is not `Kansas v. Colorado`;
//! * `United States`, `U.S.` and `United States of America` are one word;
//! * words that designate an entity — `Inc.`, `Corp.`, `Board` — are not significant on
//!   their own, so two unrelated corporations do not agree because both are corporations;
//! * the two sides of a `v.` may be swapped, because an appeal reverses them.
//!
//! What survives all of that is a name whose parties share nothing with the recorded
//! ones, which is the case worth reporting.

use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};

use crate::data::CaseWords;

/// Words that carry no identity of their own on either side of a `v.`.
const STOPWORDS: &[&str] = &[
    "a",
    "an",
    "and",
    "the",
    "of",
    "on",
    "for",
    "in",
    "re",
    "ex",
    "parte",
    "rel",
    "et",
    "al",
    "ux",
    "vir",
    "v",
    "vs",
    "versus",
    "matter",
    "application",
    "petition",
    "appeal",
    "estate",
    "dba",
    "aka",
    "fka",
    "nka",
    "by",
    "through",
    "his",
    "her",
    "its",
    "their",
    "as",
    "next",
    "friend",
    "trustee",
    "guardian",
];

/// Designations that say what kind of party this is rather than which one. Two unrelated
/// companies both end in `Inc.`; that is not agreement.
const DESIGNATIONS: &[&str] = &[
    "inc", "corp", "co", "cos", "ltd", "llc", "llp", "lp", "plc", "pllc", "sa", "ag", "gmbh",
    "bros", "assn", "assocs", "assoc", "bd", "dept", "dist", "govt", "hosp", "ins", "intl", "mfg",
    "natl", "ry", "rr", "sch", "univ", "util", "bank", "trust", "fund", "group", "grp",
];

/// The public parties that are one and the same however the writer or the reporter
/// styles them. ALWD 19.2(i) and Bluebook R10.2.1(f) write `State` in the state's own
/// courts and the state's name elsewhere, so `State`, `People` and `Commonwealth` stand
/// for whichever state the case is from.
const SOVEREIGN_WILDCARDS: &[&str] = &["state", "people", "commonwealth"];

/// A state's name as one token (a two-word name has its space removed by
/// [`fold_sovereign_phrases`] first). A named state keeps its identity, so that
/// `Texas v. New Mexico` is not `Kansas v. Colorado`, while matching any wildcard.
const SOVEREIGN: &[&str] = &[
    "alabama",
    "alaska",
    "arizona",
    "arkansas",
    "california",
    "colorado",
    "connecticut",
    "delaware",
    "florida",
    "georgia",
    "hawaii",
    "idaho",
    "illinois",
    "indiana",
    "iowa",
    "kansas",
    "kentucky",
    "louisiana",
    "maine",
    "maryland",
    "massachusetts",
    "michigan",
    "minnesota",
    "mississippi",
    "missouri",
    "montana",
    "nebraska",
    "nevada",
    "newhampshire",
    "newjersey",
    "newmexico",
    "newyork",
    "northcarolina",
    "northdakota",
    "ohio",
    "oklahoma",
    "oregon",
    "pennsylvania",
    "rhodeisland",
    "southcarolina",
    "southdakota",
    "tennessee",
    "texas",
    "utah",
    "vermont",
    "virginia",
    "washington",
    "westvirginia",
    "wisconsin",
    "wyoming",
    "districtofcolumbia",
    "puertorico",
];

/// Two-word names, folded into one token before the name is split into words.
const SOVEREIGN_PHRASES: &[&str] = &[
    "new hampshire",
    "new jersey",
    "new mexico",
    "new york",
    "north carolina",
    "north dakota",
    "rhode island",
    "south carolina",
    "south dakota",
    "west virginia",
    "puerto rico",
    "district of columbia",
];

/// The states as ALWD Appendix 3(B) and Bluebook T10 abbreviate them, with the periods
/// and spaces already stripped, against the token of the state's name, plus variants
/// writers use (`calif`, `wisc`) that are not Appendix 3(B) forms. Where ALWD 19.2(i)
/// keeps a party state's name at all — before a court of another jurisdiction; in its own
/// courts the state is just `State`, `Commonwealth` or `People` — it writes the name out
/// in full, so `Washington v. Glucksberg` is the ALWD form; these are tolerated because a
/// writer or a database may still print `Wash. v. Glucksberg`.
const SOVEREIGN_ABBREVIATIONS: &[(&str, &str)] = &[
    ("ala", "alabama"),
    ("ariz", "arizona"),
    ("ark", "arkansas"),
    ("cal", "california"),
    ("calif", "california"),
    ("colo", "colorado"),
    ("conn", "connecticut"),
    ("del", "delaware"),
    ("fla", "florida"),
    ("ga", "georgia"),
    ("haw", "hawaii"),
    ("ill", "illinois"),
    ("ind", "indiana"),
    ("kan", "kansas"),
    ("ky", "kentucky"),
    ("la", "louisiana"),
    ("me", "maine"),
    ("md", "maryland"),
    ("mass", "massachusetts"),
    ("mich", "michigan"),
    ("minn", "minnesota"),
    ("miss", "mississippi"),
    ("mo", "missouri"),
    ("mont", "montana"),
    ("neb", "nebraska"),
    ("nev", "nevada"),
    ("nh", "newhampshire"),
    ("nj", "newjersey"),
    ("nm", "newmexico"),
    ("ny", "newyork"),
    ("nc", "northcarolina"),
    ("nd", "northdakota"),
    ("okla", "oklahoma"),
    ("or", "oregon"),
    ("pa", "pennsylvania"),
    ("ri", "rhodeisland"),
    ("sc", "southcarolina"),
    ("sd", "southdakota"),
    ("tenn", "tennessee"),
    ("tex", "texas"),
    ("vt", "vermont"),
    ("va", "virginia"),
    ("wash", "washington"),
    ("wva", "westvirginia"),
    ("wis", "wisconsin"),
    ("wisc", "wisconsin"),
    ("wyo", "wyoming"),
    ("dc", "districtofcolumbia"),
    ("pr", "puertorico"),
];

/// The prefix a sovereign token carries, so that it is never read as an abbreviation of
/// an ordinary word.
const SOVEREIGN_PREFIX: &str = "state:";

/// Compares case names under one abbreviation table.
pub struct NameMatcher {
    /// Lower-cased full word or non-standard abbreviation, against the normalised form
    /// of the appendix abbreviation.
    abbrev: HashMap<String, String>,
    designations: HashSet<String>,
}

/// One side of a `v.`: the words that identify the party, and the acronyms among them.
#[derive(Debug, Default, PartialEq, Eq)]
struct Party {
    /// Every normalised word, stopwords excluded.
    words: Vec<String>,
    /// Those that could identify the party on their own.
    significant: HashSet<String>,
    /// Words written entirely in capitals, as `NRDC`, normalised.
    acronyms: Vec<String>,
    /// The first letter of each word as written, stopwords excluded, in order: what an
    /// acronym for the party would be made of. Taken before the sovereign phrases are
    /// folded and before any word is normalised, because both rewrite first letters —
    /// `People` becomes a `state:` token and `United States` one word — and `NAACP`
    /// against `National Association for the Advancement of Colored People` would
    /// otherwise be read as a mismatch of its own initials.
    initials: String,
}

impl NameMatcher {
    /// A matcher that reads names through one system's case-name words. Every word
    /// Appendix 3(E) abbreviates, and every non-standard abbreviation it rules out, is
    /// folded onto the appendix's own abbreviation, and the entity designations of ALWD
    /// 19.2(k) join the words that say what kind of party a side is rather than which.
    ///
    /// Building one indexes the whole table, so it is worth doing only when there is a
    /// recorded name to compare against.
    pub fn new(words: &CaseWords) -> NameMatcher {
        let mut abbrev = HashMap::new();
        for (full, abbr) in &words.abbrev {
            abbrev.insert(full.to_lowercase(), strip(abbr));
        }
        for (wrong, right) in &words.wrong {
            abbrev.insert(strip(wrong), strip(right));
        }
        let mut designations: HashSet<String> =
            DESIGNATIONS.iter().map(|d| d.to_string()).collect();
        for w in &words.entity_designation.words {
            let lower = w.to_lowercase();
            let mapped = abbrev.get(&lower).cloned().unwrap_or_else(|| strip(w));
            designations.insert(mapped);
            designations.insert(strip(w));
        }
        NameMatcher {
            abbrev,
            designations,
        }
    }

    /// Does `written` name the same case as `recorded`?
    ///
    /// `true` wherever the two cannot be told apart, which includes a name with no
    /// identifying word in it at all: the rule reports disagreement, never doubt.
    ///
    /// Two parties against two: each has to be found on the record, in either order.
    /// One party in common is not agreement, and deliberately: `Doe v. Roe` cited to
    /// the page that is `Roe v. Wade` is the case the rule exists for, and `State v.
    /// Smith` against `State v. Jones` shares the sovereign with ten thousand other
    /// cases. The cost is that a caption changed between stages — `Sebelius v. Hobby
    /// Lobby` for what the decision records as `Burwell v. Hobby Lobby Stores` — is
    /// reported too; the docs say so, and the name at the citation is the record's.
    #[must_use]
    pub fn agree(&self, written: &str, recorded: &str) -> bool {
        let w = self.parties(written);
        let r = self.parties(recorded);
        if w.is_empty() || r.is_empty() {
            return true;
        }
        if let ([w0, w1], [r0, r1]) = (w.as_slice(), r.as_slice()) {
            return (self.side_agrees(w0, r0) && self.side_agrees(w1, r1))
                || (self.side_agrees(w0, r1) && self.side_agrees(w1, r0));
        }
        // `In re Smith` against `Smith v. Jones`: one side is all the writer gave, so
        // it has to be found somewhere in the record.
        w.iter()
            .any(|ws| r.iter().any(|rs| self.side_agrees(ws, rs)))
    }

    fn side_agrees(&self, a: &Party, b: &Party) -> bool {
        // Nothing but designations on one side — `Board of Trustees`, `Dep't of Educ.`
        // — and the words themselves are all there is to compare. A shared
        // designation alone is not agreement, so the smaller side must be found whole
        // in the larger: `Dep't of Educ.` is in `Department of Education of New York`
        // and not in `Department of Transportation`.
        if a.significant.is_empty() || b.significant.is_empty() {
            if a.words.is_empty() || b.words.is_empty() {
                return true;
            }
            // Among designations a two-letter abbreviation is read as one: `Ed.` is
            // `Educ.`. Nowhere else, or `Ed` would be `Edwards`.
            let generic = |x: &str, y: &str| {
                same_word(x, y)
                    || (x.len() >= 2 && y.starts_with(x))
                    || (y.len() >= 2 && x.starts_with(y))
            };
            let within = |small: &[String], large: &[String]| {
                small.iter().all(|x| large.iter().any(|y| generic(x, y)))
            };
            // Of two sides the same length neither is the smaller, and which is looked for
            // in the other cannot be left to which was written and which recorded: `Bd.
            // Bd.` is found in `Bd. Educ.` and not the other way about, so the rule agreed
            // with one order and argued with the other. Found either way is agreement, as
            // anything the comparison cannot tell apart is.
            return match a.words.len().cmp(&b.words.len()) {
                Ordering::Less => within(&a.words, &b.words),
                Ordering::Greater => within(&b.words, &a.words),
                Ordering::Equal => within(&a.words, &b.words) || within(&b.words, &a.words),
            };
        }
        if a.significant
            .iter()
            .any(|x| b.significant.iter().any(|y| same_word(x, y)))
        {
            return true;
        }
        // `NRDC` against `Natural Resources Defense Council, Inc.`: the acronym is the
        // initials, or opens them (the `Inc.` at the end has no letter in the acronym).
        // Never the other way round, or `Alpha Corp.` would stand for `ACME`.
        let acronym_of = |acronyms: &[String], other: &Party| {
            let ini = &other.initials;
            acronyms.iter().any(|a| {
                (2..=6).contains(&a.len()) && ini.len() >= 2 && ini.starts_with(a.as_str())
            })
        };
        acronym_of(&a.acronyms, b) || acronym_of(&b.acronyms, a)
    }

    /// Split a name into its parties.
    fn parties(&self, name: &str) -> Vec<Party> {
        let name = name.replace(['\u{2019}', '\u{2018}', '`'], "'");
        // A record printed entirely in capitals — many older opinions are — has no
        // acronyms in it, only capitals.
        let all_caps = {
            let letters: Vec<char> = name.chars().filter(|c| c.is_alphabetic()).collect();
            !letters.is_empty() && letters.iter().all(|c| c.is_uppercase())
        };
        let mut sides = Vec::new();
        for raw in split_versus(&name) {
            let mut party = Party::default();
            // The initials come from the words as written; see `Party::initials`.
            for token in words_of(raw) {
                let bare = strip(token);
                if bare.is_empty()
                    || bare.chars().all(|c| c.is_ascii_digit())
                    || STOPWORDS.contains(&bare.as_str())
                {
                    continue;
                }
                party.initials.extend(bare.chars().next());
            }
            let folded = fold_sovereign_phrases(raw);
            for token in words_of(&folded) {
                let acronym = !all_caps && is_acronym(token);
                let Some(word) = self.normalise(token) else {
                    continue;
                };
                if acronym {
                    party.acronyms.push(word.clone());
                }
                if !self.designations.contains(&word) {
                    party.significant.insert(word.clone());
                }
                party.words.push(word);
            }
            if !party.words.is_empty() {
                sides.push(party);
            }
        }
        sides
    }

    /// One word of a name in comparable form, or `None` for a word that says nothing.
    fn normalise(&self, token: &str) -> Option<String> {
        let bare = strip(token);
        if bare.is_empty() || bare.chars().all(|c| c.is_ascii_digit()) {
            return None;
        }
        if STOPWORDS.contains(&bare.as_str()) {
            return None;
        }
        if matches!(bare.as_str(), "us" | "usa" | "unitedstates") {
            return Some("unitedstates".to_string());
        }
        if SOVEREIGN_WILDCARDS.contains(&bare.as_str()) {
            return Some(SOVEREIGN_PREFIX.to_string());
        }
        if SOVEREIGN.contains(&bare.as_str()) {
            return Some(format!("{SOVEREIGN_PREFIX}{bare}"));
        }
        if let Some((_, full)) = SOVEREIGN_ABBREVIATIONS
            .iter()
            .find(|(abbr, _)| *abbr == bare.as_str())
        {
            return Some(format!("{SOVEREIGN_PREFIX}{full}"));
        }
        // Initials, `U. S. A.` written with spaces, a middle initial.
        if bare.chars().count() == 1 {
            return None;
        }
        let lower = token
            .trim_matches(|c: char| !c.is_alphanumeric())
            .to_lowercase();
        let looked_up = self
            .abbrev
            .get(&lower)
            .or_else(|| self.abbrev.get(&bare))
            .or_else(|| lower.strip_suffix('s').and_then(|s| self.abbrev.get(s)))
            .cloned();
        Some(looked_up.unwrap_or(bare))
    }
}

/// The words of one side of a name, split where a word ends: on whitespace, on
/// punctuation that never joins two words, and on a hyphen or a dash.
fn words_of(side: &str) -> impl Iterator<Item = &str> {
    side.split(|c: char| {
        c.is_whitespace()
            || matches!(
                c,
                ',' | ';'
                    | ':'
                    | '('
                    | ')'
                    | '['
                    | ']'
                    | '"'
                    | '/'
                    | '&'
                    | '-'
                    | '\u{2013}'
                    | '\u{2014}'
            )
    })
    .filter(|token| !token.is_empty())
}

/// `educ` and `education` are the same word: the record may abbreviate by a table the
/// writer's does not know, or not at all. Only a short word is read as an abbreviation
/// of a longer one, so that `Roberts` is not `Robertson`.
fn same_word(a: &str, b: &str) -> bool {
    if a == b {
        return true;
    }
    // A sovereign: the bare wildcard (`State`, `People`) is any state; two named states
    // are the same only when they are the same state.
    match (
        a.starts_with(SOVEREIGN_PREFIX),
        b.starts_with(SOVEREIGN_PREFIX),
    ) {
        (true, true) => return a == SOVEREIGN_PREFIX || b == SOVEREIGN_PREFIX,
        (true, false) | (false, true) => return false,
        (false, false) => {}
    }
    let (short, long) = if a.len() <= b.len() { (a, b) } else { (b, a) };
    (3..=5).contains(&short.len()) && long.starts_with(short)
}

/// Lower-case letters and digits only.
fn strip(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

/// Written entirely in capitals, at least two of them: `NRDC`, `EPA`, `AT&T`.
fn is_acronym(token: &str) -> bool {
    let letters: Vec<char> = token.chars().filter(|c| c.is_alphabetic()).collect();
    letters.len() >= 2 && letters.iter().all(|c| c.is_uppercase()) && !token.contains('.')
}

/// Where an ASCII `needle` occurs in `hay`, ignoring ASCII case, at or after `from`.
///
/// Matching byte by byte against an ASCII needle means every byte of the match is
/// ASCII, so the offsets it returns are character boundaries of `hay` whatever else
/// `hay` contains. Lower-casing the whole string and searching that would not be: a
/// character whose lower-case form is a different length (`İ`, the Kelvin sign) shifts
/// every offset after it, and slicing the original at such an offset panics.
fn find_ascii_ci(hay: &str, needle: &str, from: usize) -> Option<usize> {
    let h = hay.as_bytes();
    let n = needle.as_bytes();
    if n.is_empty() || h.len() < n.len() || from > h.len() - n.len() {
        return None;
    }
    (from..=h.len() - n.len()).find(|&i| h[i..i + n.len()].eq_ignore_ascii_case(n))
}

/// `New York` becomes `NewYork` and `United States of America` becomes `US`, so that
/// the tokeniser sees one word for one party.
fn fold_sovereign_phrases(name: &str) -> String {
    let mut out = name.to_string();
    for phrase in SOVEREIGN_PHRASES {
        while let Some(at) = find_ascii_ci(&out, phrase, 0) {
            let joined: String = phrase.chars().filter(|c| !c.is_whitespace()).collect();
            out.replace_range(at..at + phrase.len(), &joined);
        }
    }
    for phrase in ["united states of america", "united states"] {
        while let Some(at) = find_ascii_ci(&out, phrase, 0) {
            out.replace_range(at..at + phrase.len(), "US");
        }
    }
    out
}

/// The parties either side of the versus separator, in whichever form it was written.
///
/// A record often carries given names, and a given name has a middle initial: `Oliver
/// V. Brown v. Board of Education`. The lower-case separator is the real one wherever
/// there is one; a capital `V.` counts only in a name that has no other, such as one
/// printed entirely in capitals. Among candidates of the same kind the last wins, which
/// is what the parser's own name reader does for the same reason.
fn split_versus(name: &str) -> Vec<&str> {
    let bytes = name.as_bytes();
    let mut lower_case: Option<(usize, usize)> = None;
    let mut any_case: Option<(usize, usize)> = None;
    for sep in ["versus ", "vs. ", "vs ", "v. ", "v "] {
        let mut from = 0;
        while let Some(at) = find_ascii_ci(name, sep, from) {
            from = at + 1;
            let before_ok = at == 0 || !bytes[at - 1].is_ascii_alphanumeric();
            if !before_ok {
                continue;
            }
            let span = (at, at + sep.len());
            if bytes[at].is_ascii_lowercase() {
                if lower_case.is_none_or(|(s, _)| at > s) {
                    lower_case = Some(span);
                }
            } else if any_case.is_none_or(|(s, _)| at > s) {
                any_case = Some(span);
            }
        }
    }
    match lower_case.or(any_case) {
        Some((s, e)) => vec![&name[..s], &name[e..]],
        None => vec![name],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::System;
    use crate::data::Tables;

    fn matcher() -> NameMatcher {
        NameMatcher::new(Tables::builtin(System::Us).case_words())
    }

    fn agree(a: &str, b: &str) -> bool {
        matcher().agree(a, b)
    }

    #[test]
    fn the_same_name_agrees() {
        assert!(agree("Roe v. Wade", "Roe v. Wade"));
        assert!(agree("Miranda v. Arizona", "Miranda v. Arizona"));
    }

    /// The `case_names` fuzz target's crash, minimised, and the readable shape of it:
    /// designation-only sides of the same length, one repeating a word. The smaller side
    /// is looked for in the larger, and with neither smaller it was always the written
    /// one, so the answer turned on argument order. It may not now.
    #[test]
    fn agreement_does_not_depend_on_which_name_is_the_record() {
        for (a, b) in [
            ("Trs Trs", "af Tr"),
            ("Bd. Bd.", "Bd. Educ."),
            ("Dep't of Educ. Educ.", "Dep't of Educ. Transp."),
        ] {
            assert_eq!(agree(a, b), agree(b, a), "{a:?} and {b:?}");
        }
        assert!(agree("Bd. Bd.", "Bd. Educ."), "found one way is agreement");
        assert!(
            !agree("Dep't of Educ.", "Dep't of Transp."),
            "and not found is not"
        );
    }

    #[test]
    fn a_different_case_at_the_citation_does_not() {
        assert!(!agree("Doe v. Roe", "Roe v. Wade"));
        assert!(!agree("Plessy v. Ferguson", "Brown v. Board of Education"));
        assert!(!agree("State v. Smith", "State v. Jones"));
        assert!(!agree(
            "Acme Inc. v. Zeta Corp.",
            "Omega Inc. v. Delta Corp."
        ));
    }

    #[test]
    fn abbreviations_and_full_words_are_the_same_word() {
        assert!(agree(
            "Brown v. Bd. of Educ.",
            "Brown v. Board of Education"
        ));
        assert!(agree(
            "Brown v. Board of Education",
            "Brown v. Bd. of Educ."
        ));
        assert!(agree(
            "Nat'l Labor Relations Bd. v. Jones & Laughlin Steel Corp.",
            "National Labor Relations Board v. Jones & Laughlin Steel Corporation"
        ));
        assert!(agree(
            "Sec. & Exch. Comm'n v. Chenery Corp.",
            "Securities and Exchange Commission v. Chenery Corp."
        ));
        assert!(agree("Brown v. Bd. of Ed.", "Brown v. Board of Education"));
    }

    #[test]
    fn an_acronym_matches_its_initials() {
        assert!(agree(
            "Chevron U.S.A. Inc. v. NRDC",
            "Chevron U. S. A. Inc. v. Natural Resources Defense Council, Inc."
        ));
        assert!(agree(
            "NLRB v. Jones & Laughlin Steel Corp.",
            "National Labor Relations Board v. Jones & Laughlin Steel Corp."
        ));
        assert!(agree(
            "FCC v. Fox Television Stations, Inc.",
            "Federal Communications Commission v. Fox Television Stations, Inc."
        ));
    }

    /// The initials an acronym stands for are the words as written. The sovereign
    /// folding and the normalising rewrite first letters — `People` becomes the
    /// `state:` token, `United States` one word — and an acronym read against those
    /// was a mismatch of its own initials.
    #[test]
    fn an_acronym_is_the_initials_of_the_name_as_written() {
        assert!(agree(
            "NAACP v. Alabama ex rel. Patterson",
            "National Association for the Advancement of Colored People v. Alabama ex rel. Patterson"
        ));
        assert!(agree(
            "USDA v. Moreno",
            "United States Department of Agriculture v. Moreno"
        ));
        assert!(agree("NYSE v. Smith", "New York Stock Exchange v. Smith"));
        assert!(agree(
            "PETA v. Doughney",
            "People for the Ethical Treatment of Animals v. Doughney"
        ));
        assert!(agree(
            "USPS v. Gregory",
            "United States Postal Service v. Gregory"
        ));
        // And an acronym that is not the initials is still not.
        assert!(!agree(
            "NAACP v. Patterson",
            "National Rifle Association v. Patterson"
        ));
    }

    /// One party in common is not the same case: the headline example shares `Roe`.
    #[test]
    fn one_party_in_common_is_not_agreement() {
        assert!(!agree("Doe v. Roe", "Roe v. Wade"));
        assert!(!agree(
            "Sebelius v. Hobby Lobby",
            "Burwell v. Hobby Lobby Stores, Inc."
        ));
    }

    #[test]
    fn a_character_that_grows_when_lower_cased_does_not_panic() {
        // `İ` lower-cases to two code points and the Kelvin sign to one ASCII `k`;
        // an offset taken from a lower-cased copy would land inside a character.
        let _ = agree("\u{130} New York\u{e9} v. Smith", "State v. Smith");
        assert!(agree("\u{130} New York v. Smith", "State v. Smith"));
        assert!(!agree("K\u{e9} v. Smith", "Jones v. Brown"));
        assert!(agree("\u{212a}elvin v. Wade", "Kelvin v. Wade"));
        let _ = split_versus("\u{130}\u{130} v. \u{130}");
        let _ = fold_sovereign_phrases("\u{130} new york \u{130} united states");
    }

    #[test]
    fn a_middle_initial_is_not_the_versus() {
        assert!(agree(
            "Brown v. Bd. of Educ.",
            "Oliver V. Brown v. Board of Education of Topeka"
        ));
        assert!(agree(
            "Smith v. United States",
            "John V. SMITH, Plaintiff-Appellant, v. UNITED STATES of America, Defendant-Appellee"
        ));
        assert_eq!(
            split_versus("Oliver V. Brown v. Board"),
            vec!["Oliver V. Brown ", "Board"]
        );
        // A name in capitals has only capital separators, and the last of them is it.
        assert_eq!(split_versus("SMITH V. JONES"), vec!["SMITH ", "JONES"]);
        assert!(agree("Smith v. Jones", "SMITH V. JONES"));
    }

    #[test]
    fn a_record_in_capitals_is_not_a_string_of_acronyms() {
        assert!(!agree(
            "Alpha Corp. v. Jackson",
            "ACME WIDGET CO. v. JACKSON"
        ));
        assert!(agree(
            "Acme Widget Co. v. Jackson",
            "ACME WIDGET CO. v. JACKSON"
        ));
        // And an acronym opens the initials; the initials do not open the acronym.
        assert!(!agree("AC Corp. v. Jackson", "Alpha Widget Co. v. Jackson"));
    }

    #[test]
    fn a_hyphen_is_a_word_break() {
        assert!(agree(
            "Hewlett-Packard Co. v. Acme",
            "Hewlett Packard Co. v. Acme"
        ));
        assert!(agree(
            "Hewlett Packard Co. v. Acme",
            "Hewlett-Packard Co. v. Acme"
        ));
        assert!(agree("Smith v. Jones", "Smith\u{2013}Jones v. Jones"));
    }

    #[test]
    fn an_abbreviated_state_is_the_state() {
        assert!(agree("Wash. v. Glucksberg", "Washington v. Glucksberg"));
        assert!(agree("Cal. v. Greenwood", "California v. Greenwood"));
        assert!(agree("Pa. v. Muniz", "Pennsylvania v. Muniz"));
        assert!(agree(
            "Mass. v. EPA",
            "Massachusetts v. Environmental Protection Agency"
        ));
        assert!(agree("N.Y. v. Quarles", "New York v. Quarles"));
        assert!(agree("Wash. v. Glucksberg", "State v. Glucksberg"));
    }

    #[test]
    fn two_named_states_are_two_states() {
        assert!(!agree("Texas v. New Mexico", "Kansas v. Colorado"));
        assert!(agree(
            "Texas v. New Mexico",
            "State of Texas v. State of New Mexico"
        ));
        assert!(agree("New Mexico v. Texas", "Texas v. New Mexico"));
    }

    #[test]
    fn two_agencies_do_not_agree_on_being_departments() {
        assert!(!agree(
            "Dep't of Educ. v. Smith",
            "Department of Transportation v. Smith"
        ));
        assert!(agree(
            "Dep't of Educ. v. Smith",
            "Department of Education of the State of New York v. Smith"
        ));
    }

    #[test]
    fn the_sovereign_is_one_party_however_styled() {
        assert!(agree("Ohio v. Roberts", "State v. Roberts"));
        assert!(agree(
            "People v. Smith",
            "The People of the State of New York v. Smith"
        ));
        assert!(agree(
            "United States v. Nixon",
            "United States of America v. Nixon"
        ));
        assert!(agree("U.S. v. Nixon", "United States v. Nixon"));
        assert!(agree("State v. Smith", "New Jersey v. Smith"));
        assert!(!agree("Ohio v. Roberts", "State v. Robertson"));
    }

    #[test]
    fn given_names_and_et_al_do_not_matter() {
        assert!(agree(
            "Roe v. Wade",
            "Jane Roe, et al. v. Henry Wade, District Attorney of Dallas County"
        ));
        assert!(agree(
            "Smith v. Jones",
            "John A. Smith, Jr., et ux. v. Robert Jones"
        ));
    }

    #[test]
    fn an_appeal_swaps_the_parties() {
        assert!(agree("Wade v. Roe", "Roe v. Wade"));
    }

    #[test]
    fn a_procedural_name_is_looked_for_on_either_side() {
        assert!(agree("In re Marriage of Smith", "Smith v. Smith"));
        assert!(agree("Estate of Jones", "In re Estate of Jones"));
        assert!(agree("Ex parte Milligan", "Milligan, Ex parte"));
        assert!(!agree("In re Grand Jury Subpoena", "Doe v. Roe"));
    }

    #[test]
    fn designations_alone_are_not_agreement() {
        assert!(!agree("Acme Inc. v. Jones", "Zeta Inc. v. Smith"));
        // But two boards with nothing else to their names are compared on those words.
        assert!(agree("Bd. of Trs. v. Fox", "Board of Trustees v. Fox"));
    }

    #[test]
    fn a_name_with_nothing_to_compare_is_not_reported() {
        assert!(agree("", "Roe v. Wade"));
        assert!(agree("Roe v. Wade", ""));
        // Initials are a name: two different juveniles are two different cases.
        assert!(!agree("In re A.B.", "In re C.D."));
        // Spaced initials are dropped as middle initials would be, and nothing is left
        // to disagree about.
        assert!(agree("In re A.B.", "In re A. B."));
    }

    #[test]
    fn the_versus_separator_is_found_in_its_common_spellings() {
        assert_eq!(split_versus("Roe v. Wade"), vec!["Roe ", "Wade"]);
        assert_eq!(split_versus("Roe vs. Wade"), vec!["Roe ", "Wade"]);
        assert_eq!(split_versus("Roe versus Wade"), vec!["Roe ", "Wade"]);
        assert_eq!(split_versus("Roe v Wade"), vec!["Roe ", "Wade"]);
        assert_eq!(split_versus("In re Smith"), vec!["In re Smith"]);
        // `v` inside a word is not a separator.
        assert_eq!(split_versus("Avon v. Devon"), vec!["Avon ", "Devon"]);
    }
}
