//! Normalisation: the comparison keys and tolerant patterns that let a table entry
//! match the spellings a writer actually uses.

use std::borrow::Cow;

use super::CaseWords;

// ---------------------------------------------------------------------------
// Normalisation
// ---------------------------------------------------------------------------

/// `s` with its first character in upper case.
#[must_use]
pub fn upper_first(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
        None => String::new(),
    }
}

/// `s` with its first character in lower case.
#[must_use]
pub fn lower_first(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_lowercase().collect::<String>() + c.as_str(),
        None => String::new(),
    }
}

/// Order `items` longest first, by the number of characters in `key`, so that an
/// alternation built from them is never pre-empted by a prefix of a later entry: the
/// regex crate resolves alternations leftmost-first. Ties break alphabetically, for a
/// deterministic pattern.
pub(crate) fn longest_first<T>(items: &mut [T], key: impl Fn(&T) -> &str) {
    items.sort_by(|a, b| {
        key(b)
            .chars()
            .count()
            .cmp(&key(a).chars().count())
            .then_with(|| key(a).cmp(key(b)))
    });
}

/// Fold typographic apostrophes onto the plain one.
///
/// `F. App’x` and `F. App'x` are the same citation form; Word inserts the curly one
/// on its own, and reporting it as a spacing error would flag every second citation in
/// a real document.
///
/// Borrowed when there is nothing to fold, which is nearly always: this runs on every
/// reporter and court a document names.
pub fn fold_apostrophes(s: &str) -> Cow<'_, str> {
    if !s.chars().any(|c| fold_char(c) != c) {
        return Cow::Borrowed(s);
    }
    Cow::Owned(s.chars().map(fold_char).collect())
}

/// [`fold_apostrophes`] for one character.
fn fold_char(c: char) -> char {
    match c {
        '\u{2019}' | '\u{2018}' | '\u{02bc}' | '`' => '\'',
        // Appendix 4(A) prints `N.–M. Ct. Crim. App.` with an en dash; a hyphen is the
        // same abbreviation typed on a plain keyboard.
        '\u{2013}' | '\u{2014}' => '-',
        // A no-break space is the space 9.2 asks for, kept from breaking: Word puts one in
        // `M.D. Fla.` to hold it on one line, and the guide's own e-text does the same.
        '\u{00a0}' | '\u{2007}' | '\u{202f}' => ' ',
        c => c,
    }
}

/// Whether `a` and `b` are the same once each is put through [`fold_apostrophes`],
/// without building either.
pub fn same_folded(a: &str, b: &str) -> bool {
    a.chars().map(fold_char).eq(b.chars().map(fold_char))
}

/// Collapse an abbreviation to a comparison key: lower-case, no whitespace, no periods,
/// curly apostrophes folded, and ordinal variants (`2nd`, `3rd`) folded onto `2d`/`3d`.
///
/// This is what lets recite say "you wrote `S.Ct.`, the table has `S. Ct.`" rather than
/// simply failing to recognise the reporter.
#[must_use]
pub fn abbreviation_key(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.char_indices();
    while let Some((i, c)) = chars.next() {
        match c {
            '.' | ' ' | '\t' | '\u{a0}' | '\u{2007}' | '\u{202f}' | '\n' | '\r' => {}
            '\u{2019}' | '\u{2018}' | '`' => out.push('\''),
            '\u{2013}' | '\u{2014}' => out.push('-'),
            _ if c.is_whitespace() => {}
            _ if c.is_ascii() => {
                // Fold "2nd" -> "2d", "3rd" -> "3d".
                let rest = &s.as_bytes()[i + 1..];
                if c.is_ascii_digit()
                    && rest.len() >= 2
                    && matches!(rest[0].to_ascii_lowercase(), b'n' | b'r')
                    && rest[1].eq_ignore_ascii_case(&b'd')
                {
                    out.push(c);
                    out.push('d');
                    chars.next();
                    chars.next();
                    continue;
                }
                out.push(c.to_ascii_lowercase());
            }
            _ => out.extend(c.to_lowercase()),
        }
    }
    out
}

/// Appendix 3(E): an abbreviation takes an `s` at its end for the plural, unless the table
/// says otherwise or the result would end in an awkward `ss.`; an abbreviation with two
/// periods, such as `A.I.`, puts the `s` after the last of them. Rule 19.2(e)(2) says the
/// same. The table lists the singulars the appendix prints; this derives the plural the
/// writer actually types — `Associates` for `Assocs.`, `Trustees` for `Trs.`, `Railroads`
/// for `R.R.s` — so that a party's plural, `Smith & Assocs.` or `Bd. of Trs.`, can be
/// enforced.
pub(super) fn add_plurals(words: &mut CaseWords) {
    // Words the appendix lists that are not nouns a party name pluralises, or whose
    // plural the appendix already gives under its own entry.
    const SKIP: &[&str] = &[
        "America",
        "American",
        "Africa",
        "African",
        "Europe",
        "European",
        "British",
        "English",
        "Scottish",
        "United States",
        "Public",
        "Private",
        "Chief",
        "Judge",
    ];
    let mut extra: Vec<(String, String)> = Vec::new();
    for (word, abbrev) in &words.abbrev {
        if word.contains(' ')
            || word.ends_with('s')
            || word.ends_with('y')
            || SKIP.contains(&word.as_str())
        {
            continue;
        }
        let plural = format!("{word}s");
        if words.abbrev.contains_key(&plural) {
            continue;
        }
        extra.push((plural, plural_abbreviation(abbrev)));
    }
    // Nouns in -y take -ies after a consonant and -s after a vowel: `Companies` for
    // `Cos.`, `Attorneys` for `Att'ys`. Listed rather than derived from every -y entry,
    // because most of those are adjectives (`Contemporary`, `Regulatory`, `Weekly`) that
    // a party name does not pluralise; and the local-government generics (`County`,
    // `Municipality`) are left out, since 19.2(j) and not the appendix governs them.
    const Y_NOUNS: &[&str] = &[
        "Academy",
        "Attorney",
        "Authority",
        "Casualty",
        "Community",
        "Company",
        "Faculty",
        "Guaranty",
        "Injury",
        "Laboratory",
        "Liability",
        "Library",
        "Policy",
        "Property",
        "Railway",
        "Secretary",
        "Society",
        "Surety",
        "Technology",
        "University",
        "Utility",
    ];
    for word in Y_NOUNS {
        let Some(abbrev) = words.abbrev.get(*word) else {
            continue;
        };
        let stem = &word[..word.len() - 1];
        let vowel_before = stem.ends_with(['a', 'e', 'i', 'o', 'u']);
        let plural = if vowel_before {
            format!("{word}s")
        } else {
            format!("{stem}ies")
        };
        if !words.abbrev.contains_key(&plural) {
            extra.push((plural, plural_abbreviation(abbrev)));
        }
    }
    for (k, v) in extra {
        words.abbrev.insert(k, v);
    }
    // The plural of a not-first-word exemption is exempt in the same position.
    let nfw: Vec<(String, String)> = words
        .not_first_word
        .iter()
        .filter(|(w, _)| !w.ends_with('s'))
        .map(|(w, a)| (format!("{w}s"), a.clone()))
        .collect();
    for (k, v) in nfw {
        words.not_first_word.entry(k).or_insert(v);
    }
}

/// The plural of an Appendix 3(E) abbreviation under the appendix's own rule.
#[must_use]
pub fn plural_abbreviation(abbrev: &str) -> String {
    if abbrev.ends_with("s.") || abbrev.ends_with('s') {
        return abbrev.to_string(); // would "end awkwardly with ss."; the plural is unchanged
    }
    let periods = abbrev.matches('.').count();
    match abbrev.strip_suffix('.') {
        // Two periods: the s goes after the final one — R.R.s, S.S.s.
        Some(_) if periods >= 2 => format!("{abbrev}s"),
        // One period: the s goes before it — Assoc. -> Assocs., Tr. -> Trs.
        Some(stem) => format!("{stem}s."),
        // A contraction takes a plain s — Ass'n -> Ass'ns, Dep't -> Dep'ts.
        None => format!("{abbrev}s"),
    }
}

/// The jurisdiction abbreviations McGill 3.9 puts before a level of court. Kept here
/// rather than in the table because they prefix an entry rather than being one.
pub(super) const JURISDICTIONS: &[&str] = &[
    "Alta", "BC", "Man", "NB", "NL", "Nfld", "NWT", "NS", "Nu", "Ont", "PEI", "Que", "Sask", "YT",
    "Yuk", "Fed", "Can",
];

/// One word of a court's name, reduced for comparison against the Appendix 4(C) table:
/// `abbreviation_key` plus the comma that may follow it in `Supreme Court, Appellate Division`.
pub(super) fn court_word_key(s: &str) -> String {
    abbreviation_key(s.trim_matches(','))
}

/// A court's full name, reduced for comparison. The connecting words are dropped so that
/// `Ohio Court of Appeals` matches the table's name for `Ohio Ct. App.` however the writer
/// punctuated it.
pub(super) fn court_name_key(s: &str) -> String {
    s.split_whitespace()
        .map(court_word_key)
        .filter(|w| !is_connector(w))
        .collect::<Vec<_>>()
        .join(" ")
}

/// An ordinal subdivision token: `2d`, `2d.`, `1st`, `3rd`, `11th`.
pub(super) fn is_ordinal(token: &str) -> bool {
    let t = token.trim_end_matches('.');
    let digits = t.chars().take_while(char::is_ascii_digit).count();
    digits > 0 && matches!(&t[digits..], "st" | "d" | "nd" | "rd" | "th")
}

/// The citation form of an ordinal: no trailing period (ALWD 9.1(a)), and the contracted
/// spelling for the second and third (Rule 11.3(b)).
pub(super) fn ordinal_form(token: &str) -> String {
    let t = token.trim_end_matches('.');
    let digits = t.chars().take_while(char::is_ascii_digit).count();
    let (n, suffix) = t.split_at(digits);
    let suffix = match suffix {
        "nd" => "d",
        "rd" => "d",
        other => other,
    };
    format!("{n}{suffix}")
}

/// A word that carries no abbreviation of its own and is simply dropped from a court
/// abbreviation: `Court of Appeals` is `Ct. App.`, not `Ct. of App.`
pub(super) fn is_connector(normalised_word: &str) -> bool {
    matches!(normalised_word, "of" | "for" | "the")
}

/// The Federal Register and the Congressional Record: official records, cited in a
/// reporter's volume-and-page shape, that are never a case whatever a reporter table says.
#[must_use]
pub fn is_official_record(abbrev: &str) -> bool {
    let n = abbreviation_key(abbrev);
    n == "fedreg" || n == "congrec"
}

/// The Federal Register, the one of [`is_official_record`]'s two whose notices and rules
/// are regulations, and are listed with them. The Congressional Record is legislative
/// history, an authority of its own kind.
#[must_use]
pub fn is_register(abbrev: &str) -> bool {
    abbreviation_key(abbrev) == "fedreg"
}

/// Does an abbreviation name a periodical rather than a case reporter?
///
/// Law reviews and journals are cited in exactly the same `volume abbreviation page`
/// shape as cases — `103 Harv. L. Rev. 405, 412 (1989)` — so without this the scanner
/// reads every footnote to a law review article as a case with an unrecognised reporter.
/// Only consulted for abbreviations that are not in the reporter table, so it cannot
/// shadow a real reporter such as `M.J.` or `N.J.`
pub fn looks_like_periodical(abbrev: &str) -> bool {
    let t = abbrev.trim();
    const MARKERS: &[&str] = &[
        "L. Rev.",
        "L.Rev.",
        "L. J.",
        "L.J.",
        "J. L.",
        "J.L.",
        "Rev.",
        "L. & ",
        "J. &",
        "Ann.",
        "Bull.",
        "Stud.",
        "Pol'y",
        "Law.",
        "Legal",
        "Y.B.",
        "Yearbook",
        "Forum",
        "Q.",
        "Mag.",
        "Chron.",
        "Gaz.",
        "Lawyer",
        "Jurist",
        "Notes",
        // The Congressional Record and the Federal Register are legislative and executive
        // records, cited in the same volume-page shape as a case and reported as a case
        // without this. ALWD 22.10 and 25.3 treat them as sources in their own right.
        "Cong. Rec.",
        "Cong.Rec.",
        "Fed. Reg.",
        "Fed.Reg.",
        // The journals of other disciplines, which a brief on medicine or economics cites
        // as often as a law review: `22 AIDS & Behav. 3566`, `32 J. Gen. Internal Med.
        // 192`, `43 Health Affs. 36`, `85 Antiviral Res. 1`, `19 Law & Contemp. Prob. 203`.
        // None is a word of a reporter's abbreviation; where one is a word of a reporter's
        // name, `Med. Devices Rep.`, the table holds the reporter and is asked first.
        "Med.",
        "Behav.",
        "Res.",
        "Health",
        "Affs.",
        "Sci.",
        "Psychol.",
        "Psychiatry",
        "Econ.",
        "Contemp.",
    ];
    // One search for all of them, built once: a `contains` per marker was most of what
    // this function cost, and it is asked about every unknown reporter.
    fn pattern(case_insensitive: bool) -> String {
        let alternatives: Vec<String> = MARKERS.iter().map(|m| regex::escape(m)).collect();
        let flags = if case_insensitive { "(?i)" } else { "" };
        format!("{flags}(?:{})", alternatives.join("|"))
    }
    if regex!(&pattern(/* case_insensitive= */ false)).is_match(t) {
        return true;
    }
    // Sources the guide cites in the same volume-page shape that are neither a case nor
    // a periodical, and whose abbreviations no marker above catches: International Legal
    // Materials for a treaty (26.1), Uniform Laws Annotated for a uniform act (30.6(b)),
    // the Register of Debates (22.10(c)(1)). Read as cases, each was a case
    // with no name to an unknown reporter.
    if t.len() <= 16 && matches!(abbreviation_key(t).as_str(), "ilm" | "ula" | "regdeb") {
        return true;
    }
    // A brief's table of authorities sets a periodical in capitals: `100 HARV. L. REV.`
    if !t.chars().any(char::is_lowercase)
        && t.chars().any(char::is_uppercase)
        && regex!(&pattern(/* case_insensitive= */ true)).is_match(t)
    {
        return true;
    }
    // `Yale L.J.`, `Am. J. Int'l L.` — a trailing journal or law marker.
    t.ends_with("J.") || t.ends_with(" L.") || t.ends_with("L.") && t.split_whitespace().count() > 1
}

/// An abbreviation with its periods and spaces removed — what actually has to be matched.
fn significant(abbrev: &str) -> usize {
    abbrev
        .chars()
        .filter(|c| *c != '.' && !c.is_whitespace())
        .count()
}

/// Whether an abbreviation is distinctive enough to be recognised without its periods.
///
/// Writers drop them constantly: `AD2d` for `A.D.2d`, `NY2d` for `N.Y.2d`, `Mich` for
/// `Mich.`, `F Supp` for `F. Supp.` Those spellings are wrong, but a citation the scanner
/// cannot see is a citation no rule can correct, so the periods are matched as optional
/// and Rule 9.1(a) reports the form afterwards.
///
/// Not for the shortest abbreviations. Strip the periods from `A.` and `P.` and what is
/// left is a single letter: `10 A 15` is a row of a table, not a citation to the Atlantic
/// Reporter, and `Or.`, `Pa.`, `La.` and `Md.` are the same problem. Three significant
/// characters is where the shape starts carrying itself — a threshold chosen because it
/// is the first length at which no state or regional reporter abbreviation collides with
/// an ordinary word in the position a reporter occupies.
pub(super) fn periods_optional(abbrev: &str) -> bool {
    significant(abbrev) >= 3
}

/// Build a whitespace- and ordinal-tolerant regex fragment for one abbreviation.
///
/// `"F. Supp. 2d"` becomes `F\.?\s*Supp\.?\s*2(?:d|nd|D|ND)`, which matches `F. Supp. 2d`,
/// `F.Supp.2d`, `F. Supp. 2nd`, `F Supp 2d` and so on. The caller compares the matched text
/// against the canonical form to decide whether to complain about spacing, the periods or
/// the ordinal.
#[must_use]
pub fn tolerant_pattern(abbrev: &str) -> String {
    const WHITESPACE: &str = "\\s*";
    let dot: &str = if periods_optional(abbrev) {
        "\\.?"
    } else {
        "\\."
    };
    let chars: Vec<char> = abbrev.chars().collect();
    let mut out = String::with_capacity(abbrev.len() * 4);
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c.is_whitespace() {
            while i < chars.len() && chars[i].is_whitespace() {
                i += 1;
            }
            out.push_str(WHITESPACE);
            continue;
        }
        // Ordinal series marker: digit followed by "d" or "th".
        if c.is_ascii_digit() {
            let rest: String = chars[i + 1..].iter().collect();
            if rest.starts_with("th") {
                out.push(c);
                out.push_str("(?:th|TH|Th)");
                i += 3;
                continue;
            }
            if rest.starts_with('d') && !rest[1..].starts_with(|ch: char| ch.is_alphanumeric()) {
                out.push(c);
                let alt = match c {
                    '2' => "(?:d|nd|D|ND|Nd)",
                    '3' => "(?:d|rd|D|RD|Rd)",
                    _ => "(?:d|D)",
                };
                out.push_str(alt);
                i += 2;
                continue;
            }
        }
        if c == '.' {
            out.push_str(dot);
            out.push_str(WHITESPACE);
            i += 1;
            continue;
        }
        if c == '\'' || c == '\u{2019}' {
            out.push_str("['\\x{2019}\\x{2018}]");
            i += 1;
            continue;
        }
        out.push_str(&regex::escape(&c.to_string()));
        i += 1;
    }
    // A pattern that ends in optional whitespace would swallow the separator before
    // the page number, so the caller could not require one. Trim it.
    while out.ends_with(WHITESPACE) {
        out.truncate(out.len() - WHITESPACE.len());
    }
    out
}
