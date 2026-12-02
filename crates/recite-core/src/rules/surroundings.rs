//! Reading the prose around a citation: where a sentence ends, and whether the citation
//! sits inside an explanatory reference to another.

use crate::source;

/// Does `before` end a sentence? A closing quotation mark or bracket counts only when the
/// punctuation inside it does: `"fundamental," id. at 153` is a citation clause, and the
/// lower-case `id.` in it is right.
pub(crate) fn ends_a_sentence(before: &str) -> bool {
    let t = before.trim_end_matches(['"', '\u{201d}', '\u{2019}', '\'', ')', ']']);
    t.is_empty() || t.ends_with('.') || t.ends_with('?') || t.ends_with('!')
}

/// Does the text just before `pos` introduce a nested citation (`quoting`, `citing`)?
#[must_use]
pub fn inside_explanatory_reference(text: &str, pos: usize) -> bool {
    let lo = pos.saturating_sub(40);
    let lo = source::floor_char_boundary(text, lo);
    let window = &text[lo..pos.min(text.len())];
    const LEADERS: &[&str] = &[
        // Nested citations.
        "quoting",
        "citing",
        "quoted in",
        "cited in",
        "reprinted in",
        "discussing",
        "construing",
        "interpreting",
        "distinguishing",
        "following",
        // Prior and subsequent history, which introduces a citation with no name of its
        // own because the name is the one already given.
        "aff'd",
        "aff'g",
        "rev'd",
        "rev'g",
        "vacated",
        "modified",
        "amended",
        "superseded",
        "remanded",
        "enforced",
        "adhered to",
        "overruling",
        "overruled by",
        "abrogating",
        "abrogated by",
        "recognized as",
        "cert. denied",
        "cert. granted",
        "reh'g denied",
        "reh'g granted",
        "appeal dismissed",
        "appeal docketed",
        "on remand",
        "sub nom.",
    ];
    LEADERS.iter().any(|l| window.contains(l))
}
