//! Where a citation's sentence and clause begin, and the signal that introduces it.

use regex::Regex;

use super::{Signal, SignalIssue};
use crate::{data, source};

// ---------------------------------------------------------------------------
// Abbreviation-aware sentence boundaries
// ---------------------------------------------------------------------------

/// Words that end in a period inside a case name and must not be read as a sentence end.
///
/// `cf` is not part of a name, but it stands before one: `The court agreed, cf. Acme Corp.
/// v. Jones, ...` is a clause of the sentence, as it is with `see` in the same place. A
/// capitalised `Cf.` is caught by the short-word test below; the lower-case signal, whose
/// period is never a sentence's, needs naming.
const NAME_ABBREVS: &[&str] = &[
    "Agric", "Am", "Ass'n", "Assn", "Att'y", "Auth", "Bd", "Bhd", "Bros", "Cal", "Cir", "Cmty",
    "Cnty", "Co", "Comm'n", "Comm'r", "Coop", "Corp", "Cos", "Ctr", "Ctrs", "Def", "Dep't", "Dept",
    "Dist", "Dr", "Educ", "Elec", "Eng'g", "Eng'rs", "Enter", "Envtl", "Equip", "Exch", "Exec",
    "Fed", "Fin", "Found", "Gov't", "Grp", "Hldgs", "Hosp", "Indus", "Ins", "Inst", "Int'l",
    "Invs", "Jr", "Lab", "Labs", "Liab", "Ltd", "Mach", "Med", "Mem'l", "Metro", "Mfg", "Mfrs",
    "Mgmt", "Mkt", "Mktg", "Mr", "Mrs", "Ms", "Mun", "Mut", "Nat'l", "No", "Nos", "Org", "Pac",
    "Pharm", "Prod", "Prods", "Prof'l", "Prot", "Publ'g", "Reg'l", "Rehab", "Rel", "Rest", "Ret",
    "Rev", "Rts", "Ry", "Sav", "Sch", "Sec'y", "Serv", "Servs", "Soc'y", "Sr", "St", "Sur", "Sys",
    "Tech", "Tel", "Telecomm", "Transp", "Twp", "Univ", "Util", "Utils", "Vill", "ex", "rel", "v",
    "vs", "Jan", "Feb", "Mar", "Apr", "Jun", "Jul", "Aug", "Sept", "Sep", "Oct", "Nov", "Dec",
    "cf",
];

/// Is the period at `dot` part of an abbreviation rather than the end of a sentence?
fn period_is_abbreviation(s: &str, dot: usize) -> bool {
    let bytes = s.as_bytes();
    if dot == 0 {
        return true;
    }
    // Multi-period abbreviations: "U.S.", "N.Y.", "S.D.N.Y.".
    let mut i = dot;
    let mut word_start = dot;
    while i > 0 {
        let c = bytes[i - 1];
        if c.is_ascii_alphanumeric() || c == b'\'' || c == 0xe2 || c >= 0x80 {
            i -= 1;
            word_start = i;
        } else {
            break;
        }
    }
    // A no-break space is not part of the word, though its bytes are not ASCII: `ex rel.`
    // written with one is the word `rel` after `ex`, not one word `ex rel`, which the
    // tests below take for the end of a sentence.
    if let Some((i, c)) = s[word_start..dot]
        .char_indices()
        .rev()
        .find(|(_, c)| c.is_whitespace())
    {
        word_start += i + c.len_utf8();
    }
    if word_start == dot {
        // A period straight after a closing bracket or quotation mark ends a sentence;
        // after anything else there is no word for it to abbreviate.
        return !matches!(bytes[dot - 1], b')' | b']' | b'"' | b'\'');
    }
    let word = &s[word_start..dot];
    if word_start > 0 && bytes[word_start - 1] == b'.' {
        return true; // part of a chain like "U.S."
    }
    if word.chars().count() == 1 {
        return true; // an initial
    }
    if word.chars().all(|c| c.is_ascii_uppercase()) && word.len() <= 4 {
        return true;
    }
    if NAME_ABBREVS.contains(&word) {
        return true;
    }
    // Any short capitalised word before a period is an abbreviation far more often than
    // it is the last word of a sentence: party names are built out of them (Bell Atl.
    // Corp., Pac. Gas, St. Louis, Nw. Airlines), and no finite list covers them all.
    // Getting this wrong truncates the case name and splits a string citation in two,
    // which silently disables the order-of-authorities and `Id.` rules.
    word.chars().next().is_some_and(|c| c.is_uppercase()) && word.chars().count() <= 9
}

/// How far back the scanner looks for an introductory signal. The longest signal,
/// `see also, e.g.,`, is well under this.
const SIGNAL_WINDOW: usize = 48;

/// The signal introducing the citation at `pos`, if there is one.
///
/// Signals contain periods (`e.g.`, `cf.`), so a boundary scan cannot find where one
/// starts. Instead each whitespace-delimited suffix of a short window before the citation
/// is offered to [`classify_signal`], longest first, and the first that classifies wins.
/// Only a suffix ending exactly at the citation counts, so the word immediately before the
/// authority has to be the signal.
///
/// Much cheaper than scanning the whole clause: the window is fixed, and
/// [`classify_signal`] rejects almost every candidate on its first byte.
pub(super) fn signal_lead_start(text: &str, pos: usize, floor: usize) -> usize {
    let pos = pos.min(text.len());
    let lo =
        source::floor_char_boundary(text, pos.saturating_sub(SIGNAL_WINDOW)).max(floor.min(pos));
    if lo >= pos {
        return pos;
    }
    let window = &text[lo..pos];
    let mut starts = vec![0usize];
    let mut after_ws = false;
    for (i, c) in window.char_indices() {
        // A citation in parentheses opens with its signal straight after the bracket:
        // `(see Torres v. Madrid, 592 U.S. 306 (2021))`, an aside writers set in prose.
        if c.is_whitespace() || c == '(' || c == '[' {
            after_ws = true;
        } else if after_ws {
            starts.push(i);
            after_ws = false;
        }
    }
    for st in starts {
        if classify_signal(&window[st..]).is_some() {
            return lo + st;
        }
    }
    pos
}

/// The quotation marks a sentence's period may close inside. American usage puts the
/// period within the quotation — `the conduct was “tumultuous.” Commonwealth v. …` — so
/// the space that marks the sentence end comes after the mark, not straight after the
/// period.
const CLOSING_QUOTES: [char; 4] = ['"', '\'', '\u{201d}', '\u{2019}'];

/// Where the next sentence begins, if the period at `dot` in `s` ends one: any closing
/// quotation marks, at least one space, then an upper-case letter or an opening quotation
/// mark — and a word before the period that is not an abbreviation, so that `Nat'l Ass'n
/// of Mfrs. v. SEC` and `Widget Inc. Acme Corp. v. Jones` are not split.
///
/// The lookahead reads on from `s` into `after` when it has to, and the offset it returns
/// is then `s.len()`: the next sentence begins at the position `clause_start` was asked
/// about.
fn sentence_resumes(s: &str, dot: usize, after: &str) -> Option<usize> {
    let mut rest = s[dot + 1..].chars().chain(after.chars()).peekable();
    let mut at = dot + 1;
    let mut quoted = false;
    while let Some(c) = rest.next_if(|c| CLOSING_QUOTES.contains(c)) {
        at += c.len_utf8();
        quoted = true;
    }
    let mut spaced = false;
    while let Some(c) = rest.next_if(|c| c.is_whitespace()) {
        at += c.len_utf8();
        spaced = true;
    }
    let opens = rest
        .peek()
        .is_some_and(|c| c.is_uppercase() || *c == '"' || *c == '\u{201c}');
    if !(spaced && opens) {
        return None;
    }
    // A quotation closed after the period ends the sentence whatever the word before it:
    // no party name has a closing quotation mark after one of its abbreviations, and the
    // short-word test would otherwise read the quotation's last word as one. A short
    // quotation that ends its sentence, its citation straight after as ALWD 6.4(d) places
    // it, ends exactly so — `… no weapons were found on Katz.” Terry v. Ohio, 392 U.S. 1,
    // 7 (1968)` — and "Katz" is a capitalised word of four letters.
    // `Id.` never continues a party name, so the period before it ends a sentence even
    // after a short capitalised word the test below would take for an abbreviation: `The
    // tenant sued Kowalski. Id. at 212`.
    //
    // Read in that order, cheapest first: this runs at every period of every clause.
    if quoted || !period_is_abbreviation(s, dot) {
        return Some(at.min(s.len()));
    }
    let id_follows = rest.next() == Some('I')
        && rest.next() == Some('d')
        && matches!(rest.next(), Some('.' | ' '));
    id_follows.then_some(at.min(s.len()))
}

/// How far back `clause_start` will look. A citation clause — signal, case name, and the
/// punctuation before it — is short; scanning the whole paragraph for every citation makes
/// a document with one very long paragraph quadratic.
const CLAUSE_WINDOW: usize = 512;

/// Start of the clause containing `pos`: just after the previous sentence end, semicolon,
/// colon, closing parenthesis, or quotation mark.
///
/// Bounded to a fixed window of 512 bytes; case names are capped well below that, so the
/// bound never truncates a name it would otherwise have found.
///
/// The bound is on where the scan begins, not on what it may read to decide a boundary.
/// Whether a period ends a sentence depends on the character after it, and when `pos` is
/// the first letter of a citation sentence — `The court agreed. Acme Corp. v. Jones, …`,
/// asked about `Acme` — that character is the one AT `pos`, just past the window. Read
/// only inside the window, the period that ends `agreed` looked like the middle of a
/// sentence, and every citation sentence that followed prose was taken for part of it:
/// `case-name-abbreviation` and `citation-sentence-period` both stood down on it as if it
/// were a case named inside a textual sentence. So the period's lookahead runs on into
/// the text that follows `pos` — a few closing quotation marks and spaces, then one
/// character — while the window still decides where the scan starts.
#[must_use]
pub fn clause_start(text: &str, pos: usize) -> usize {
    let pos = pos.min(text.len());
    let window_lo = source::floor_char_boundary(text, pos.saturating_sub(CLAUSE_WINDOW));
    window_lo + clause_start_in(&text[window_lo..pos], &text[pos..])
}

/// [`clause_start`] within the window `s`. `after` is the text that follows the window,
/// read only to finish the lookahead of a period near its end.
fn clause_start_in(s: &str, after: &str) -> usize {
    let bytes = s.as_bytes();
    let mut start = 0usize;
    let mut i = 0usize;
    while i < s.len() {
        let c = bytes[i];
        match c {
            b';' => start = i + 1,
            // A colon ends a clause only as punctuation. Inside a docket number
            // (`No. 2:19-cv-04417`) or a transcript pinpoint (`at 6:16-23`) it is part of
            // the token, and cutting there loses the case name.
            b':' if i + 1 >= s.len() || bytes[i + 1].is_ascii_whitespace() => start = i + 1,
            b')' | b']' => start = i + 1,
            b'"' => start = i + 1,
            b'.' => {
                if let Some(next) = sentence_resumes(s, i, after) {
                    start = next;
                }
            }
            _ => {}
        }
        i += 1;
    }
    // Skip whatever punctuation and whitespace separates the boundary from the content.
    while start < s.len() && matches!(s.as_bytes()[start], b'.' | b',' | b';' | b':' | b')' | b']')
        || (start < s.len() && s.as_bytes()[start].is_ascii_whitespace())
    {
        start += 1;
    }
    start
}

// ---------------------------------------------------------------------------
// Signals
// ---------------------------------------------------------------------------

fn signal_regex() -> &'static Regex {
    regex!(
        r"(?ix)^
              (?P<but>but\s+)?
              (?P<base>see\s+generally|see\s+also|see|cf|accord|contrast|contra|compare|e\.?\s*g\.?)
              (?P<eg>\s*,?\s*e\.?\s*g\.?)?
              \s*[.,]*\s*$"
    )
}

fn lookalike_regex() -> &'static Regex {
    regex!(r"(?ix)^(cp\.?|conf\.?|viz\.?|sed\s+vide|q\.?v\.?)\s*[.,]*\s*$")
}

/// Classify the text immediately preceding a citation as a signal.
#[must_use]
pub fn classify_signal(raw: &str) -> Option<(Signal, Option<SignalIssue>)> {
    let t = raw.trim();
    // Cheap rejection first: this is called several times per citation, and a regex
    // execution costs far more than looking at the first byte.
    if t.is_empty() || t.len() > 48 {
        return None;
    }
    let first = t.as_bytes()[0].to_ascii_lowercase();
    if !matches!(first, b's' | b'c' | b'a' | b'b' | b'e' | b'v' | b'q') {
        return None;
    }
    if t.chars().count() > 24 {
        return None;
    }
    if lookalike_regex().is_match(t) {
        return Some((Signal::None, Some(SignalIssue::Unknown)));
    }
    let caps = signal_regex().captures(t)?;
    let but = caps.name("but").is_some();
    let base = caps["base"].to_ascii_lowercase();
    let base = base.split_whitespace().collect::<Vec<_>>().join(" ");
    let has_eg = caps.name("eg").is_some();
    let base_is_eg = base.starts_with("e.") || base == "eg" || base.starts_with("e ");

    let signal = match (but, base.as_str()) {
        (false, "see") => Signal::See,
        (false, "see also") => Signal::SeeAlso,
        (false, "see generally") => Signal::SeeGenerally,
        (false, "cf") => Signal::Cf,
        (false, "accord") => Signal::Accord,
        (false, "contra") => Signal::Contra,
        (false, "compare") => Signal::Compare,
        (false, "contrast") => Signal::Contrast,
        (true, "see") => Signal::ButSee,
        (true, "cf") => Signal::ButCf,
        (true, "see also") => Signal::ButSee,
        (true, "compare") => Signal::Compare,
        (true, "contra") => Signal::Contra,
        (true, "contrast") => Signal::Contrast,
        _ if base_is_eg => Signal::Eg,
        _ => return None,
    };

    // Rebuild the canonical spelling and compare, preserving the writer's capitalisation.
    let canonical_core = match signal {
        Signal::Eg => "e.g.,".to_string(),
        _ => {
            let mut s = signal.canonical().to_string();
            if has_eg {
                s.push_str(", e.g.,");
            }
            s
        }
    };
    let written_upper = t.chars().next().is_some_and(|c| c.is_uppercase());
    let canonical = if written_upper {
        data::upper_first(&canonical_core)
    } else {
        canonical_core
    };
    // A bare signal is written without a trailing comma before the authority. `e.g.,`
    // is the exception: Chart 3.1 prints the comma as part of the signal, on its own and
    // when it is combined with another signal — `See, e.g.,`.
    // The space between a signal's words may be a no-break, narrow no-break or thin
    // space — the typographer's way of keeping `But see` on one line — and is a space all
    // the same.
    let normalised_written = t.split_whitespace().collect::<Vec<_>>().join(" ");
    let comma_is_part_of_signal = signal == Signal::Eg || has_eg;
    let issue = if normalised_written == canonical
        || (!comma_is_part_of_signal && normalised_written == canonical.trim_end_matches(','))
    {
        None
    } else {
        Some(SignalIssue::Punctuation {
            suggestion: canonical,
        })
    };
    Some((signal, issue))
}
