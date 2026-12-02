//! Case names: reading leftwards from a citation's volume for the parties, and for
//! the short name a short form carries.

use std::iter;
use std::ops::Range;

use regex::Regex;

use super::{signals, Spanned};
use crate::source;
use crate::source::Block;

// ---------------------------------------------------------------------------
// Name extraction
// ---------------------------------------------------------------------------

/// Words that join two capitalised parts of a party name.
///
/// Anything else that is entirely lower case ends the name: `relied on Doe v. Roe` must
/// yield `Doe v. Roe`, not `relied on Doe v. Roe`.
const NAME_CONNECTIVES: &[&str] = &[
    "of", "the", "and", "ex", "rel.", "rel", "de", "del", "la", "le", "van", "von", "du", "da",
    "di", "for", "&",
    // `Smith et al. v. Jones` — kept so that case-name-et-al can see and object to it.
    // ALWD 19.2(c) names et ux. and et vir alongside it; without them the party name is
    // not found at all and recite reports a citation that plainly has one as having none.
    "et", "al.", "al", "ux.", "ux", "vir.", "vir",
];

/// Procedural phrases that open a case name in place of a versus separator.
const PROCEDURAL_PHRASES: &[&str] = &[
    "In the Matter of ",
    "In the Interest of ",
    "Application of ",
    "Petition of ",
    "Appeal of ",
    "Succession of ",
    "Guardianship of ",
    "Conservatorship of ",
    "Adoption of ",
    "Marriage of ",
    "State ex rel. ",
    "Commonwealth ex rel. ",
    "People ex rel. ",
    "United States ex rel. ",
    "In re ",
    "Ex parte ",
    "Ex rel. ",
    "Matter of ",
    "Estate of ",
];

/// Where the last of [`PROCEDURAL_PHRASES`] in `region` begins. A writer binds `In re` to
/// the name with a no-break space as often as not, so that a line never ends on `In`;
/// that is the same phrase, and read only literally the name was lost and the citation
/// reported as having none. The spaces are folded only when the region has such a space,
/// so the ordinary case stays a plain search.
fn procedural_phrase_at(region: &str) -> Option<usize> {
    const SPACES: [char; 3] = ['\u{a0}', '\u{202f}', '\u{2009}'];
    if !region.contains(SPACES) {
        return PROCEDURAL_PHRASES
            .iter()
            .filter_map(|ph| region.rfind(ph))
            .max();
    }
    // Each such space is one character, so a char-for-char fold keeps every character
    // where it was: positions are counted in characters and mapped back to bytes.
    let folded: String = region
        .chars()
        .map(|c| if SPACES.contains(&c) { ' ' } else { c })
        .collect();
    let at = PROCEDURAL_PHRASES
        .iter()
        .filter_map(|ph| folded.rfind(ph))
        .max()?;
    let nth = folded[..at].chars().count();
    region.char_indices().nth(nth).map(|(i, _)| i)
}

/// Words that open the writer's sentence or clause rather than a party's name: a
/// preposition such as `In` or `Under`, a signal, a subordinating word. Walking left from
/// the `v.`, the first party ends at one of them, so in `In Acme Corp. v. Jones, the court
/// held` the name is `Acme Corp. v. Jones`. That is recite's reading of the grammar, not a
/// rule of ALWD's. 19.2(p) is narrower and about a different `In`: the procedural phrases
/// `in re` and `ex parte`, which it drops from the case name when adversarial parties
/// follow them, a `v.` being the sign, so a caption `In re Acme Corp. v. Jones` is cited
/// as `Acme Corp. v. Jones`.
const NOT_A_PARTY_LEAD: &[&str] = &[
    "In",
    "Under",
    "Per",
    "Citing",
    "Quoting",
    "Accord",
    "See",
    "Compare",
    "Contra",
    "Cf.",
    "But",
    "Whether",
    "Because",
    "Although",
    "Where",
    "When",
    "While",
    "Since",
    "After",
    "Before",
    "Unlike",
    "Like",
    "Following",
    "Applying",
    "Construing",
    "Distinguishing",
];

/// Could this word be part of a party name?
///
/// Party names carry a capital somewhere — `eBay`, `3M`, `Nat'l` — while the prose that
/// runs up to a citation does not.
fn word_can_be_party(word: &str) -> bool {
    let w = word.trim_matches(|c: char| !c.is_alphanumeric() && c != '\'' && c != '&');
    if w.is_empty() {
        return false;
    }
    w.chars().any(|c| c.is_uppercase() || c.is_ascii_digit())
}

fn is_connective(word: &str) -> bool {
    let w = word.trim_end_matches(',');
    NAME_CONNECTIVES.iter().any(|c| c.eq_ignore_ascii_case(w))
}

/// Walk left from `from` (a byte offset in `region`) over words that belong to the first
/// party, and return where the name starts.
fn party_start(region: &str, from: usize) -> usize {
    let head = &region[..from];
    // (start offset, word) pairs, in reverse order.
    let mut words: Vec<(usize, &str)> = Vec::new();
    let mut idx = 0usize;
    for w in head.split_inclusive(char::is_whitespace) {
        let trimmed = w.trim_end();
        if !trimmed.is_empty() {
            words.push((idx, trimmed));
        }
        idx += w.len();
    }
    let mut start = from;
    let mut i = words.len();
    while i > 0 {
        i -= 1;
        let (off, w) = words[i];
        if NOT_A_PARTY_LEAD.contains(&w.trim_end_matches(','))
            && !signal_word_names_a_place(w, words.get(i + 1).map(|(_, n)| *n))
        {
            break;
        }
        // The second word of `See Also` and `See Generally`, capitalised wrongly, is the
        // signal's and not the first party's: the name is `Roe v. Wade`, not `Also Roe v.
        // Wade`, and signal-punctuation gets to say how the signal should be written.
        if matches!(w, "Also" | "Generally") && i > 0 && words[i - 1].1.eq_ignore_ascii_case("see")
        {
            break;
        }
        // A word that closes a quotation is the end of the writer's sentence or phrase,
        // not part of a party: `the “Fourth Amendment” Terry v. Ohio`. Only the double
        // marks — the single one is also an apostrophe, `Workers’ Comp.` — and only once
        // a word has been taken, because a name that is itself a quoted title ends in
        // one: `“The Federalist No. 10,” supra`.
        if start < from && w.ends_with(['"', '\u{201d}']) {
            break;
        }
        // What a citation to a court document or a transcript puts in front of the case
        // name is not part of it: the document's title — `Complaint, *Lexmark Int'l, Inc.
        // v. Static Control Components, Inc.*` (19.15(b)) — and a time-marker pinpoint,
        // `Oral Argument at 41:05, *Carpenter v. United States*`. A title is set off by a
        // comma; `Brief, Inc.` is a party.
        if w.ends_with(',')
            && (is_document_title(w.trim_end_matches(','), words.get(i + 1).map(|x| x.1))
                || (w.contains(':') && w.chars().any(|c| c.is_ascii_digit())))
        {
            break;
        }
        if word_can_be_party(w) {
            start = off;
            continue;
        }
        // A connective only continues the name if the word to its left could be a party.
        if is_connective(w)
            && i > 0
            && (word_can_be_party(words[i - 1].1) || is_connective(words[i - 1].1))
        {
            start = off;
            continue;
        }
        break;
    }
    start
}

/// The titles of court documents that a citation to one names before the case (ALWD
/// 19.15(b), 32.2).
const DOCUMENT_TITLES: &[&str] = &[
    "Complaint",
    "Answer",
    "Brief",
    "Motion",
    "Memorandum",
    "Petition",
    "Transcript",
    "Declaration",
    "Affidavit",
    "Reply",
    "Order",
    "Opinion",
    "Stipulation",
    "Indictment",
];

/// Business designations that may follow a comma inside a party's name.
const DESIGNATIONS_AFTER_A_COMMA: &[&str] = &[
    "Inc.", "LLC", "L.L.C.", "Ltd.", "Co.", "Corp.", "LP", "L.P.", "LLP", "L.L.P.", "N.A.", "P.C.",
    "PC", "P.A.", "PA", "PLLC",
];

/// Is `word`, followed by a comma and then `next`, a court document's title rather than
/// the first word of a party such as `Brief, Inc.`?
fn is_document_title(word: &str, next: Option<&str>) -> bool {
    DOCUMENT_TITLES.contains(&word)
        && !next.is_some_and(|n| DESIGNATIONS_AFTER_A_COMMA.contains(&n.trim_end_matches(',')))
}

/// Where a case name with neither a versus separator nor a procedural phrase starts, when
/// `region` ends in one: a name the guide keeps "The" in front of.
///
/// ALWD 19.2(q) lets a case the literature always calls by a popular name be cited by
/// it — `The Head Money Cases, 112 U.S. 580 (1884)` — and 19.2(r) keeps the article on
/// such a name and on the thing named in an in rem action, `The Paquete Habana, 175 U.S.
/// 677 (1900)`. Without an anchor the citation was reported as having no
/// case name at all. The anchor is the article, or a last word `Cases` (`Slaughter-House
/// Cases`), with nothing but capitalised words between it and the comma; anything looser
/// would read a sentence's own capitalised words as a name.
fn popular_name_start(region: &str) -> Option<usize> {
    let start = party_start(region, region.len());
    let after_signal = start + strip_leading_signal(&region[start..]);
    let name = region[after_signal..].trim();
    let all_capitalised = name
        .split_whitespace()
        .all(|w| w.starts_with(|c: char| c.is_uppercase()));
    let popular = name.starts_with("The ") || name.ends_with(" Cases");
    (all_capitalised && popular && name.split_whitespace().count() >= 2).then_some(after_signal)
}

/// Is a signal word the first word of a place name instead — `Contra Costa`, the
/// California county, whose water district is a party as often as any — given the word
/// after it?
fn signal_word_names_a_place(word: &str, next: Option<&str>) -> bool {
    word == "Contra" && next.is_some_and(|n| n.trim_end_matches(',') == "Costa")
}

/// Strip an introductory signal from the front of a candidate case name.
pub(crate) fn strip_leading_signal(name: &str) -> usize {
    if let Some((first, rest)) = name.split_once(char::is_whitespace) {
        if signal_word_names_a_place(first, rest.split_whitespace().next()) {
            return 0;
        }
    }
    let mut best = 0usize;
    let mut idx = 0usize;
    let mut taken = 0;
    for w in name.split_inclusive(char::is_whitespace) {
        idx += w.len();
        taken += 1;
        if taken > 3 {
            break;
        }
        if signals::classify_signal(&name[..idx]).is_some() {
            best = idx;
        }
    }
    best
}

/// Find the case name immediately preceding `upto` (the start of the volume number).
///
/// The name is anchored on its versus separator or its procedural phrase and then grown
/// leftwards one word at a time, rather than taken as everything back to the start of the
/// clause. Taking the whole clause reads the sentence's own prose as party names, which
/// produces error-level findings on correct text — `Our analysis vs the holding in Doe v.
/// Roe, 400 F.3d 100 (7th Cir. 2005)` reported the English word "vs" as a malformed
/// versus separator, with a suggestion that would have corrupted the sentence.
pub(super) fn find_case_name(text: &str, upto: usize, left: usize) -> Option<(usize, usize)> {
    let head = &text[..upto.min(text.len())];
    let trimmed = head.trim_end();
    if !trimmed.ends_with(',') {
        return None;
    }
    let name_end = before_pending_member(text, trimmed.len() - 1, left);
    case_name_ending_at(text, name_end, left)
        .or_else(|| name_before_parenthetical(text, name_end, left))
}

/// How far back [`before_pending_member`] and [`name_before_parenthetical`] look: well
/// past a docket number and a reporter's abbreviation, short of anything that would make
/// the scan grow with the paragraph.
const TAIL_WINDOW: usize = 160;

/// `name_end`, moved back over a parallel member that has no volume or page yet and the
/// docket number in front of it. ALWD 19.13 cites a case its reporter has not yet printed
/// by its docket number, then `___ F.4th ___` for the volume and page, then a database
/// identifier; and a Supreme Court decision cited before its United States Reports
/// volume appeared was written `Carroll v. Carman, ___ U.S. ___, 135 S. Ct. 348 (2014)`.
/// Read from the citation that has a volume, the blanks are not part of the name, and nor
/// is the docket number, which is set in ordinary type.
fn before_pending_member(text: &str, name_end: usize, left: usize) -> usize {
    let lo = source::floor_char_boundary(text, name_end.saturating_sub(TAIL_WINDOW))
        .max(left.min(name_end));
    let window = &text[lo..name_end];
    let Some(m) = regex!(r",\s*_{2,}\s+[^,_]{1,30}?\s+_{2,}\s*$").find(window) else {
        return name_end;
    };
    let before = &window[..m.start()];
    match regex!(r",\s*Nos?\.\s+[^,]{1,40}$").find(before) {
        Some(d) => lo + d.start(),
        None => lo + m.start(),
    }
}

/// The name in front of a parenthetical that ends at `name_end`: a bankruptcy case under
/// 19.2(p)(2), `Zebley v. Graff (In re Graff)`, and a case known by a popular name under
/// 19.2(q), `Edye v. Robertson (The Head Money Cases)`. The closing parenthesis ends the clause, so without this the formal name was
/// never read and none of the case-name rules saw it. Only a parenthetical that is itself
/// a name — it opens with a capital — counts; `(1972)` is California's year, which the
/// listing reads elsewhere.
fn name_before_parenthetical(text: &str, name_end: usize, left: usize) -> Option<(usize, usize)> {
    let head = text.get(..name_end)?.trim_end();
    if !head.ends_with(')') {
        return None;
    }
    let lo = source::floor_char_boundary(head, head.len().saturating_sub(TAIL_WINDOW))
        .max(left.min(head.len()));
    let open = head[lo..].rfind('(').map(|i| lo + i)?;
    let inner = &head[open + 1..head.len() - 1];
    if !inner.starts_with(|c: char| c.is_uppercase()) || inner.contains(['(', ')']) {
        return None;
    }
    let before = head[..open].trim_end().len();
    if before <= left {
        return None;
    }
    case_name_ending_at(text, before, left)
}

/// [`find_case_name`] for a name that ends at `name_end`, whatever separates it from the
/// citation.
fn case_name_ending_at(text: &str, name_end: usize, left: usize) -> Option<(usize, usize)> {
    // Never reach back past the citation before this one: in a parallel citation the
    // text to the left is another authority, not a case name.
    let lo = signals::clause_start(text, name_end).max(left);
    if lo >= name_end {
        return None;
    }
    let region = &text[lo..name_end];

    // A versus separator anchors the name; the last one in the region is the real one,
    // since prose before it may contain the English word.
    let anchor = versus_anchor(region)
        .and_then(|v| {
            let start = party_start(region, v);
            // No party name to the left of the separator: this is not a case name, it is
            // the English word "v" or "versus" in the prose.
            (start < v).then_some(start)
        })
        .or_else(|| procedural_phrase_at(region))
        .or_else(|| popular_name_start(region))?;

    let candidate = &region[anchor..];
    let after_signal = anchor + strip_leading_signal(candidate);
    if after_signal >= region.len() {
        return None;
    }
    let name = without_leading_numbers(region[after_signal..].trim());
    if name.is_empty() || name.len() > 200 || !name.chars().any(|c| c.is_alphabetic()) {
        return None;
    }
    let off = region[after_signal..].find(name)?;
    Some((
        lo + after_signal + off,
        lo + after_signal + off + name.len(),
    ))
}

// ---------------------------------------------------------------------------
// A label in front of the name
// ---------------------------------------------------------------------------

/// What a writer puts in front of a citation in notes, outlines and case briefs, compared
/// ignoring case and the spacing between the words.
///
/// Consulted only for a label in ordinary type before a name in italics. A bold label
/// needs no list (see [`label_trimmed_start`]); a roman one is told apart from the first
/// word of a party name by nothing but the word, so the list is kept to words whose
/// business is labelling a citation. `Case` is not on it — `Case v. L.A. Lumber Prods.
/// Co.` is a case — and nor is a word that heads a topic, such as `Holding`. Even
/// `Citation` begins a party name now and then, which is the cost
/// [`label_trimmed_start`] describes.
const CITATION_LABELS: &[&str] = &[
    "citation",
    "cite",
    "full citation",
    "full cite",
    "short citation",
    "short cite",
    "short form",
    "parallel citation",
];

/// Is `words` one of [`CITATION_LABELS`]? A period or dash the writer ended the label with
/// comes off first, so `Citation.` and `Citation—` are labels: before a capital the period
/// reads as an abbreviation and ends nothing, and a dash against the word goes into the
/// name with it. A dash standing on its own already stops [`find_case_name`] short of the
/// label, and a colon stops [`clause_start`], so neither reaches here.
fn is_citation_label(words: &str) -> bool {
    let words = words.trim_end_matches(|c: char| {
        c.is_whitespace() || matches!(c, '.' | '-' | '\u{2013}' | '\u{2014}')
    });
    CITATION_LABELS.iter().any(|label| {
        let mut got = words.split_whitespace();
        label
            .split(' ')
            .all(|want| got.next().is_some_and(|w| w.eq_ignore_ascii_case(want)))
            && got.next().is_none()
    })
}

/// Do `words` end the way a sentence does, with a period and perhaps a closing quotation
/// mark? Text cannot tell `The officer then arrested John Smith. Terry v. Ohio` from
/// `Bell Atl. Corp. v. Twombly`, because a short capitalised word before a period is far
/// more often an abbreviation in a party name than a sentence's last word. The typeface
/// can: roman words ending in a period before a name italicised throughout are the end
/// of the writer's sentence, which ALWD 19.2(a) does not ask to be italicised.
fn ends_sentence(words: &str) -> bool {
    words
        .trim_end_matches(['"', '\'', '\u{201d}', '\u{2019}'])
        .ends_with('.')
}

/// Is `rest` a case name by itself? For a full citation, a party running from its first
/// word up to a versus separator, or a procedural phrase at its head — what
/// [`find_case_name`] anchors on. For a short form, a first word that could begin a party
/// name, which takes in `eBay` and `3M` as well as `Sinai`.
fn stands_alone(rest: &str, full: bool) -> bool {
    if full {
        versus_anchor(rest).is_some_and(|v| party_start(rest, v) == 0)
            || PROCEDURAL_PHRASES.iter().any(|ph| rest.starts_with(ph))
    } else {
        rest.split_whitespace()
            .next()
            .is_some_and(word_can_be_party)
    }
}

/// Where the case name at `start..end` of `block` really starts, once a label that the
/// typeface sets apart from it is taken off the front.
///
/// [`find_case_name`] reads text, and in text a label is a party: `Citation Commonwealth
/// v. Sinai` is capitalised words up to a `v.`, exactly as `Citation Oil & Gas Corp. v.
/// Fowler` is. Outlines and case briefs often put such a label in front of a citation,
/// and the name read through it was reported as only partly italicised and listed in
/// the table of authorities under C. What tells the two apart is the typeface, so this
/// runs only where the typeface is known; a `.txt` file keeps the name it had.
///
/// The name starts at a word boundary `w` when `text[w..end]` is a name by itself
/// ([`stands_alone`]) and the words before `w` are set apart from it in one of two ways:
///
/// * **In bold, before a name with no bold in it.** No manual sets any part of a case
///   name in bold, so bold words that stop where the name starts are not part of it.
/// * **In ordinary type, before a name italicised throughout, when the words are one of
///   [`CITATION_LABELS`].** The list is what keeps `Smith *Corp. v. Jones*` a name that
///   is only partly italicised.
/// * **In ordinary type ending in a period, before a name italicised throughout** — the
///   end of the sentence before the citation ([`ends_sentence`]). The cost is a party's
///   leading words left roman up to an abbreviation, `Bell Atl. *Corp. v. Twombly*`,
///   which goes unreported.
///
/// Both tests are strict — every character, not most of them — and each can pass at one
/// boundary at most, the one where the typeface changes: `**Short Cite** *Sinai*` comes
/// apart after `Cite` and nowhere else, because at `Cite` the rest still has bold in it.
/// Where the two tests pass at different boundaries the first wins.
///
/// What is left alone is what should still be reported. `Commonwealth *v. Sinai*` and
/// `*Roe* v. *Wade*` have no name by itself after the roman words. A heading in bold
/// throughout has no point where the bold stops. And `**Citation** Commonwealth v. Sinai`
/// loses its label and is reported for what it is: a case name in ordinary type. The cost
/// is the other way round: `Citation *Oil & Gas Corp. v. Fowler*`, with the first word of
/// the party left roman, reads as a label and goes unreported, and so do bold words in
/// front of an italic name, `**Smith** *Corp. v. Jones*`. Set in italics throughout, the
/// name keeps every word.
pub(super) fn label_trimmed_start(block: &Block, start: usize, end: usize, full: bool) -> usize {
    if !block.has_style_info {
        return start;
    }
    let text = &block.text;
    let Some(name) = text.get(start..end) else {
        return start;
    };
    let mut after_space = false;
    for (i, c) in name.char_indices() {
        let at_word = after_space && !c.is_whitespace();
        after_space = c.is_whitespace();
        if !at_word {
            continue;
        }
        let label = start..start + name[..i].trim_end().len();
        let rest = start + i..end;
        let bold = || {
            block.styled_throughout(label.clone(), |s| s.bold)
                && block.styled_throughout(rest.clone(), |s| !s.bold)
        };
        let roman = || {
            (is_citation_label(&text[label.clone()]) || ends_sentence(&text[label.clone()]))
                && block.styled_throughout(label.clone(), |s| !s.emphasised())
                && block.styled_throughout(rest.clone(), |s| s.emphasised())
        };
        if (bold() || roman()) && stands_alone(&text[rest.clone()], full) {
            return rest.start;
        }
    }
    start
}

/// A case name less the page references in front of its first party: the pages of a table
/// of authorities, a star page — `14, 20 Acme Corp. v. Jones`, `*1147 State v.
/// Madere`. A digit is a party word, because `3M Co.` and `84 Lumber Co.` are parties, so
/// the party walk takes them in; but a party's name is not a list of numbers, nor a star
/// page. A single number is left alone, because `84 Lumber Co.` and `1-800 Contacts` are
/// exactly that: the scanner, which knows where the lines of the original began, takes
/// off one that a line break sets apart, a footnote's number or a page.
fn without_leading_numbers(name: &str) -> &str {
    let mut rest = name;
    let mut numbers = 0;
    let mut listed = false;
    loop {
        let word_end = rest.find(char::is_whitespace).unwrap_or(rest.len());
        let raw = &rest[..word_end];
        let word = raw.trim_start_matches('*');
        let bare_number = word.starts_with(|c: char| c.is_ascii_digit())
            && word
                .chars()
                .all(|c| c.is_ascii_digit() || matches!(c, ',' | '.' | '-' | '\u{2013}'));
        if !bare_number {
            break;
        }
        numbers += 1;
        listed |= raw.starts_with('*') || word.contains(',');
        rest = rest[word_end..].trim_start();
    }
    let pages = numbers > 1 || listed;
    if pages && rest.len() < name.len() && rest.starts_with(|c: char| c.is_uppercase()) {
        rest
    } else {
        name
    }
}

/// Drop a trailing docket number from a case name: `Doe v. Roe, No. 04-1234` -> `Doe v. Roe`.
pub(super) fn strip_docket(name: &str) -> &str {
    // The number itself may open with letters: `No. CV-13-2546 RS`, `No. A-1234-19`.
    let re = regex!(r",\s*Nos?\.\s+[A-Z]{0,4}[\-:]?[0-9][^,]*$");
    match re.find(name) {
        Some(m) => name[..m.start()].trim_end(),
        None => name,
    }
}

/// Byte offset of the last versus separator in `region`, pointing at the separator itself.
fn versus_anchor(region: &str) -> Option<usize> {
    let re = regex!(r"\s(?:[Vv][Ss]\.{1,2}|[Vv][Ss]|[Vv]\.{1,2}|[Vv]|[Vv]ersus|VERSUS)\s");
    re.find_iter(region).map(|m| m.start()).last()
}

/// Candidate split points for stripping a leading signal.
fn signal_split_points(lead: &str) -> Vec<usize> {
    let mut v = Vec::new();
    let mut count = 0;
    for (i, c) in lead.char_indices() {
        if c.is_whitespace() {
            v.push(i);
            count += 1;
            if count > 4 {
                break;
            }
        }
    }
    v
}

/// The short name preceding `410 U.S. at 164`: a single party name and a comma.
pub(super) fn find_short_name(text: &str, upto: usize, left: usize) -> Option<(usize, usize)> {
    let head = &text[..upto.min(text.len())];
    let trimmed = head.trim_end();
    if !trimmed.ends_with(',') {
        return None;
    }
    short_name_ending_at(text, trimmed.len() - 1, left)
}

/// [`find_short_name`] for a name that ends at `name_end`.
fn short_name_ending_at(text: &str, name_end: usize, left: usize) -> Option<(usize, usize)> {
    if left >= name_end {
        return None;
    }
    let start = signals::clause_start(text, name_end).max(left);
    let mut candidate_start = start;
    let lead = &text[start..name_end];
    for split in signal_split_points(lead) {
        if signals::classify_signal(&lead[..split]).is_some() {
            candidate_start = start + split;
        }
    }
    // A short form names one party, so walk left over party-like words from the comma.
    let region = &text[candidate_start..name_end];
    candidate_start += party_start(region, region.len());
    if candidate_start >= name_end {
        return None;
    }
    let name = without_leading_numbers(text[candidate_start..name_end].trim());
    if name.is_empty() || name.len() > 120 {
        return None;
    }
    let off = text[candidate_start..name_end].find(name)?;
    Some((candidate_start + off, candidate_start + off + name.len()))
}

// ---------------------------------------------------------------------------
// Names for a listing
// ---------------------------------------------------------------------------

/// What can stand between a case name and its citation besides the comma the linter
/// reads names up to. Each is correct in some style the linter has no rules for, and a
/// listing of citations wants the name all the same:
///
/// * a year first, as California, Illinois and Ohio write it: `People v. Pier (1972), 51
///   Ill. 2d 96`, `Wise v. Clapper (1968) 257 Cal. App. 2d 770`, `King v. Cawood, (1790)
///   92 Eng. Rep. 386`;
/// * `supra` before a short form: `State v. Lawrence, supra, 282 Conn. at 155`;
/// * a docket number with a parenthesis in it, which the clause would otherwise end at:
///   `Am. Foreign Serv. Ass'n v. Trump, No. 1:25-CV-352 (CJN), 2025 WL 573762`;
/// * the citation in brackets after the name: `Glass v. Gens-Jarboe, Inc. (306 N.Y. 786)`;
/// * a title in quotation marks, the comma inside them: `"History of Refusals …," 6 Op.
///   O.L.C. 751`.
fn listing_separator() -> &'static Regex {
    regex!(
        r#"(?x)
        (?: ,?\s*\(\s*(?P<year>[0-9]{4})\s*\)\s*,?
          | ,?\s+(?P<supra>supra)\s*,?
          | ,\s*(?:Civ(?:il)?\.?\s+A(?:ction)?\.?\s+|Case\s+)?Nos?\.\s[^;,]{1,60}(?:,\s*[^;,]{1,40}){0,3},
          | \s[(\[]
          | ,\s*[\x{201d}"] | [\x{201d}"]\s*,
        )$"#
    )
}

/// A case name for the listing of citations, where [`find_case_name`] found none: read
/// past what [`listing_separator`] allows between a name and its citation, and for an
/// opinion published under a title rather than parties — `Constitutionality of the
/// Presidential Records Act, 50 Op. O.L.C. __` — take the title (`titled`).
///
/// A case name [`listing_case_name`] found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ListingName {
    /// Where the name is in the block's text.
    pub(crate) span: Range<usize>,
    /// The year a year-first citation wrote in front of the volume.
    pub(crate) year: Option<Spanned<i32>>,
}

/// Returns the name's span and the year a year-first citation wrote in front of the
/// volume.
pub(crate) fn listing_case_name(
    text: &str,
    upto: usize,
    left: usize,
    titled: bool,
) -> Option<ListingName> {
    let head = text.get(..upto.min(text.len()))?.trim_end();
    if head.len() <= left {
        return None;
    }
    let (name_end, year, supra) = match listing_separator().captures(head) {
        Some(c) => {
            let m = c.get(0)?;
            (
                m.start(),
                c.name("year").and_then(|y| {
                    let value: i32 = y.as_str().parse().ok()?;
                    Some(Spanned::new(value, y.start(), y.end()))
                }),
                c.name("supra").is_some(),
            )
        }
        None if head.ends_with(',') => (head.len() - 1, None, false),
        None => return None,
    };
    let name_end = text[..name_end].trim_end().len();
    if name_end <= left {
        return None;
    }
    case_name_ending_at(text, name_end, left)
        .or_else(|| {
            supra
                .then(|| short_name_ending_at(text, name_end, left))
                .flatten()
        })
        .or_else(|| {
            titled
                .then(|| title_ending_at(text, name_end, left))
                .flatten()
        })
        .map(|(s, e)| ListingName { span: s..e, year })
}

/// Short words a title leaves in lower case.
const TITLE_SMALL_WORDS: &[&str] = &[
    "a",
    "an",
    "and",
    "the",
    "of",
    "to",
    "for",
    "in",
    "on",
    "at",
    "by",
    "with",
    "under",
    "from",
    "into",
    "or",
    "as",
    "upon",
    "between",
    "against",
    "over",
    "during",
    "through",
    "without",
    "within",
    "after",
    "before",
    "about",
    "among",
    "concerning",
    "regarding",
    "not",
    "be",
    "is",
    "are",
    "may",
    "sic",
    "[sic]",
    "v.",
    "vs.",
    "ex",
    "rel.",
    "re",
    "de",
    "la",
];

/// The title of an opinion that ends at `name_end`: the longest run of words back to the
/// start of the clause, or to a comma within it, that is set as a title — capitalised
/// words with only the small ones in lower case.
fn title_ending_at(text: &str, name_end: usize, left: usize) -> Option<(usize, usize)> {
    let lo = signals::clause_start(text, name_end).max(left);
    let region = text.get(lo..name_end)?;
    let after_signal = strip_leading_signal(region);
    let starts = iter::once(after_signal).chain(
        region[after_signal..]
            .match_indices(", ")
            .map(|(i, _)| after_signal + i + 2),
    );
    for at in starts {
        let candidate = region[at..].trim_start_matches(|c: char| {
            c.is_whitespace() || matches!(c, '"' | '\u{201c}' | '\u{2018}' | '[')
        });
        let words: Vec<&str> = candidate.split_whitespace().collect();
        let is_title = !words.is_empty()
            && words.len() <= 30
            && candidate.starts_with(|c: char| c.is_uppercase())
            && words.iter().all(|w| {
                let bare = w.trim_matches(|c: char| !c.is_alphanumeric() && c != '[' && c != ']');
                !bare.starts_with(|c: char| c.is_lowercase())
                    || TITLE_SMALL_WORDS.contains(&bare.to_lowercase().as_str())
                    || TITLE_SMALL_WORDS.contains(&w.to_lowercase().as_str())
            });
        if is_title {
            let start = name_end - candidate.len();
            return Some((start, name_end));
        }
    }
    None
}

/// A name the scan read, tidied for the listing of citations: less what sits in front of
/// the parties — page numbers from a table of authorities, a parenthesis the citation
/// opens inside, a sentence that ended in a quotation, a stray lower-case word — none of
/// which is the case's name.
pub(crate) fn tidy_listing_name(name: &str) -> &str {
    let mut name = name.trim();
    // `Lord Thurlow, (Knox v. Symmonds`: a bracket the name does not close.
    for (open, close) in [('(', ')'), ('[', ']')] {
        if let Some(i) = name.rfind(open) {
            if !name[i..].contains(close) && name.len() > i + 1 {
                name = name[i + 1..].trim_start();
            }
        }
    }
    // `bind[ing] only the Executive." Rehnquist Memorandum`: a quotation closed a sentence.
    let closes = regex!(r#"[.!?,;][\x{201d}"']\s+"#);
    if let Some(m) = closes.find_iter(name).last() {
        let rest = &name[m.end()..];
        if rest.starts_with(|c: char| c.is_uppercase()) {
            name = rest;
        }
    }
    let name = without_leading_numbers(name);
    // `the Act. Bituminous Material & Supply Co.`
    let mut rest = name;
    while let Some((word, after)) = rest.split_once(char::is_whitespace) {
        if matches!(word, "the" | "of" | "and" | "for" | "&" | "in" | "to") {
            rest = after.trim_start();
        } else {
            break;
        }
    }
    if rest.starts_with(|c: char| c.is_uppercase()) {
        rest
    } else {
        name
    }
}

/// The antecedent name before `supra`.
pub(super) fn find_supra_name(text: &str, kw_start: usize, left: usize) -> Option<(usize, usize)> {
    let head = &text[..kw_start];
    let trimmed = head.trim_end();
    // New York's official style puts the word in brackets after the name: `Arrington
    // (supra)`.
    let trimmed = trimmed
        .strip_suffix(',')
        .or_else(|| trimmed.strip_suffix('('))
        .unwrap_or(trimmed);
    let name_end = trimmed.trim_end().len();
    if name_end == 0 || left >= name_end {
        return None;
    }
    let start = signals::clause_start(text, name_end).max(left);
    let region = &text[start..name_end];
    // `See Tribe, supra` — the signal is not part of the antecedent's name.
    let after_signal = strip_leading_signal(region);
    // Walk left over name-like words only: `As noted supra` and `See discussion supra`
    // are cross-references into the document, and their prose is not a source name.
    let tail = &region[after_signal..];
    let name_start = after_signal + party_start(tail, tail.len());
    // `Pet. Br. at 41, 47, Hardison, supra`: the pages of the citation before are not
    // part of the name.
    let name = without_leading_numbers(region[name_start..].trim());
    if name.is_empty() || name.len() > 120 || !name.chars().any(|c| c.is_alphabetic()) {
        return None;
    }
    let off = region[name_start..].find(name)?;
    let mut from = start + name_start + off;
    // The words that open a case's name without being a party's: `In re I.A., supra` is
    // In re I.A., not a part of this document numbered I.A.
    for opener in [
        "In re ",
        "in re ",
        "Ex parte ",
        "ex parte ",
        "Matter of ",
        "matter of ",
    ] {
        if text[start..from].ends_with(opener) {
            from -= opener.len();
            break;
        }
    }
    Some((from, start + name_start + off + name.len()))
}

/// Words that turn `supra` into a cross-reference to another part of the same document
/// rather than a short form for a source cited earlier.
const CROSS_REFERENCE_TARGETS: &[&str] = &[
    "Part", "part", "Section", "section", "Chapter", "chapter", "Subpart", "text", "Table",
    "Figure", "App", "Appendix", "pp.", "p.", "\u{a7}", "\u{b6}",
];

/// Does `supra` here point at another part of this document (`see supra Part III`)?
#[must_use]
pub fn is_cross_reference(text: &str, after_keyword: usize) -> bool {
    let rest = super::window(text, after_keyword, 24);
    let word = rest.split_whitespace().next().unwrap_or("");
    !word.is_empty() && CROSS_REFERENCE_TARGETS.contains(&word.trim_end_matches(&[',', '.'][..]))
        || CROSS_REFERENCE_TARGETS.contains(&word)
}
