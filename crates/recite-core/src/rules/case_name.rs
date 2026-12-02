//! Case-name rules: the versus separator, omitted parties, and abbreviation.

use super::{ids, Finding, ParallelChains, RuleContext};
use crate::data::{self, System};
use crate::parse::{CaseCite, Citation, CiteKind, Paren, Spanned};
use crate::{parse, source};

pub fn run(ctx: &RuleContext) {
    let citations = &ctx.parsed.citations;
    let chains = ctx.chains();
    for (idx, cite) in citations.iter().enumerate() {
        let CiteKind::Case(case) = &cite.kind else {
            continue;
        };
        let block = cite.block;
        let text = ctx.block_text(block);

        match &case.name {
            None => {
                // A decision with no page yet (`570 U.S. ___ (2013)`) is a full citation
                // too, and needs its name as much as any other.
                let is_full = (case.page.is_some() || case.page_pending)
                    && !case.short_form
                    && case.year.is_some();
                let follows_parallel = chains.continues_chain(idx);
                // ALWD 19.8: a citation introduced by a subsequent-history phrase is the
                // same case at a later stage. Repeating its name would be the error.
                let follows_history = ctx
                    .tables
                    .case_words()
                    .history
                    .ends_with_phrase(&text[..cite.start]);
                if is_full
                    && !follows_parallel
                    && !follows_history
                    && !super::inside_explanatory_reference(text, cite.start)
                    && !named_in_preceding_text(ctx, cite)
                    && !titled(ctx, cite, case)
                {
                    ctx.push(Finding::new(
                        ids::CASE_NAME_MISSING,
                        block,
                        cite.start..cite.end,
                        "full citation has no case name",
                    ));
                }
            }
            Some(name) => {
                check_versus(ctx, block, name);
                check_et_al(ctx, block, name);
                check_united_states(ctx, block, name);
                check_leading_the(ctx, block, name);
                check_surname_suffix(ctx, block, name);
                check_stray_period(ctx, block, name);
                // Rule 9.3: a case name that does grammatical work in the writer's own
                // sentence — an embedded citation included — keeps its words in full. Only
                // a citation standing on its own, after at most a signal, takes the short
                // forms.
                if !is_embedded(ctx, idx) && !is_popular_name(ctx, &name.value) {
                    check_abbreviations(ctx, block, name);
                }
            }
        }
    }
}

/// Titles of the orders a court publishes in its reporter, which are not party names:
/// `Amendments to Federal Rules of Civil Procedure, 575 U.S. 1055 (2015)`, dated with
/// the year the order was made.
const ORDER_TITLES: &[&str] = &["Amendments to ", "Amendment to ", "Order ", "Rules "];

/// Does a title stand in front of this nameless citation, in a place the guide cites one?
///
/// ALWD 25.5(a) names an agency decision by its parties "or title", 25.7(a) an advisory
/// opinion by its title "if any" — `Dana Corp., 351 NLRB 434 (2007)`, `A Sitting
/// President's Amenability to Indictment & Crim. Prosecution, 24 Op. O.L.C. 222 (2000)` —
/// and the Supreme Court publishes its rule amendments under a title too. The case-name
/// finder anchors on a versus separator or a procedural phrase, so none of these was read
/// as a name, and each was reported as a full citation with none.
///
/// Two places count. Before a reporter recite holds no Appendix 1 metadata for — the
/// imported agency reporters and any it does not know — a capitalised phrase set off by a
/// comma is the decision's name or title. Before any reporter, a title that opens like a
/// court's order. A bare party name before a court's own reporter is still reported: that
/// is the full citation the rule exists for.
fn titled(ctx: &RuleContext, cite: &Citation, case: &CaseCite) -> bool {
    let text = ctx.block_text(cite.block);
    let before = text[..cite.start.min(text.len())].trim_end();
    let Some(before) = before.strip_suffix(',') else {
        return false;
    };
    // The docket number between the title and the citation is not part of the title:
    // `Acme Corp., No. 25-CA-123456, 2020 NLRB LEXIS 123` (ALWD 25.5(a)).
    let before = match regex!(r",\s*Nos?\.\s+[A-Z]{0,4}[\-:]?[0-9][^,]*$").find(before) {
        Some(m) => before[..m.start()].trim_end(),
        None => before,
    };
    let lo = parse::clause_start(text, before.len());
    let title = text[lo.min(before.len())..before.len()].trim();
    let title = title
        .get(parse::strip_leading_signal_len(title)..)
        .unwrap_or(title)
        .trim_start();
    if !title.starts_with(|c: char| c.is_uppercase()) {
        return false;
    }
    // A title does not end in a number, but the citation before a parallel one does:
    // `Roe v. Wade, 410 U.S. 113, 93 S. Ct. 705`. A Treasury Decision is the exception,
    // named by its number — `T.D. 2747, 20 Treas. Dec. Int. Rev. 457 (1918)`
    // (Appendix 6).
    if title.ends_with(|c: char| c.is_ascii_digit()) && !title.starts_with("T.D. ") {
        return false;
    }
    if ORDER_TITLES.iter().any(|t| title.starts_with(t)) {
        return true;
    }
    let curated = ctx
        .tables
        .reporter(&case.reporter.value)
        .is_some_and(|(r, _)| r.curated);
    !curated
}

/// A case cited by its popular name (ALWD 19.2(q)) or named for the object of an in rem
/// action (19.2(r)): no versus separator, and "The" kept in front or `Cases` at the end.
/// The guide prints such a name as the literature knows it — `The Civil Rights Cases`,
/// not `The Civ. Rts. Cases` — so Appendix 3(E), which 19.2(e)(2) applies to an
/// organisation's name, does not reach it.
fn is_popular_name(ctx: &RuleContext, name: &str) -> bool {
    ctx.patterns.versus.find(name).is_none()
        && (name.starts_with("The ") || name.trim_end().ends_with(" Cases"))
}

/// ALWD 2.1(c) and 19.16(c) let a writer name the case in the prose and give the rest of
/// the citation, without the name, in a citation sentence of its own. A nameless citation
/// that follows prose naming a case is that form, not a citation missing its name. The
/// name in the prose is recognised by its versus separator or procedural phrase, and must
/// not belong to another citation.
fn named_in_preceding_text(ctx: &RuleContext, cite: &Citation) -> bool {
    names_an_uncited_case(ctx, cite.block, cite.start, 400) || named_at_note_reference(ctx, cite)
}

/// ALWD 2.1(d)FN and 19.16(g)FN: a footnote whose sentence names the case — `... as the
/// Court held in Kisor v. Wilkie,¹` — gives only the rest of the citation, `¹ 588 U.S.
/// 558 (2019).` The note is a block of its own, so the name was never in reach. A citation
/// that opens a footnote or an endnote, after at most a signal, takes its name from the
/// paragraph that calls the note: the nearest block before it that is not itself a note,
/// which is where the .docx reader puts the calling paragraph.
///
/// The reader keeps no offset for the reference mark, so the whole paragraph is searched
/// rather than the text before the mark; a case it names and does not cite is enough.
/// Markdown and plain text carry no note blocks, and their footnotes are not reached.
fn named_at_note_reference(ctx: &RuleContext, cite: &Citation) -> bool {
    use crate::source::BlockKind;
    let is_note =
        |k: &BlockKind| matches!(k, BlockKind::Footnote { .. } | BlockKind::Endnote { .. });
    let blocks = &ctx.doc.blocks;
    let Some(block) = blocks.get(cite.block) else {
        return false;
    };
    if !is_note(&block.kind) {
        return false;
    }
    let lead = block.text.get(..cite.start).unwrap_or("").trim();
    if !lead.is_empty() && parse::classify_signal(lead).is_none() {
        return false;
    }
    let Some(caller) = blocks[..cite.block]
        .iter()
        .rev()
        .find(|b| !is_note(&b.kind))
    else {
        return false;
    };
    // The whole paragraph, within reason: the mark may be anywhere in it.
    names_an_uncited_case(ctx, caller.index, caller.text.len(), 4000)
}

/// Does `block`, in the `reach` bytes before `upto`, name a case — by a versus separator or a procedural phrase
/// — that is not the name of one of its own citations?
fn names_an_uncited_case(ctx: &RuleContext, block: usize, upto: usize, reach: usize) -> bool {
    let text = ctx.block_text(block);
    let upto = upto.min(text.len());
    let lo = source::floor_char_boundary(text, upto.saturating_sub(reach));
    let window = &text[lo..upto];
    let mut positions: Vec<usize> = ctx
        .patterns
        .versus
        .find_iter(window)
        .map(|m| lo + m.start())
        .collect();
    for phrase in ["In re ", "Ex parte "] {
        positions.extend(window.match_indices(phrase).map(|(i, _)| lo + i));
    }
    positions.into_iter().any(|p| {
        !ctx.parsed.citations.iter().any(|c| {
            c.block == block
                && c.as_case()
                    .and_then(|k| k.name.as_ref())
                    .is_some_and(|n| n.start <= p && p < n.end)
        })
    })
}

/// ALWD 19.2(i): where a state, commonwealth or territory is a party and its name stays in
/// the case name — the court belongs to another jurisdiction, so only `State of` and the
/// like fall away — that name is written out whole, never shortened. The Appendix 3(E)
/// words inside one (South, North, West, New) are therefore left alone.
const STATES: &[&str] = &[
    "Alabama",
    "Alaska",
    "Arizona",
    "Arkansas",
    "California",
    "Colorado",
    "Connecticut",
    "Delaware",
    "Florida",
    "Georgia",
    "Hawaii",
    "Hawai'i",
    "Idaho",
    "Illinois",
    "Indiana",
    "Iowa",
    "Kansas",
    "Kentucky",
    "Louisiana",
    "Maine",
    "Maryland",
    "Massachusetts",
    "Michigan",
    "Minnesota",
    "Mississippi",
    "Missouri",
    "Montana",
    "Nebraska",
    "Nevada",
    "New Hampshire",
    "New Jersey",
    "New Mexico",
    "New York",
    "North Carolina",
    "North Dakota",
    "Ohio",
    "Oklahoma",
    "Oregon",
    "Pennsylvania",
    "Rhode Island",
    "South Carolina",
    "South Dakota",
    "Tennessee",
    "Texas",
    "Utah",
    "Vermont",
    "Virginia",
    "Washington",
    "West Virginia",
    "Wisconsin",
    "Wyoming",
    "District of Columbia",
    "Puerto Rico",
    "Guam",
    "Virgin Islands",
    "American Samoa",
    "Northern Mariana Islands",
];

/// The byte ranges within `name` of parties that are a state's own name.
fn state_party_ranges(ctx: &RuleContext, name: &str) -> Vec<(usize, usize)> {
    parties(ctx, name)
        .into_iter()
        .filter_map(|(off, party)| {
            let lead = party.len() - party.trim_start().len();
            let core = party.trim().trim_end_matches(',').trim_end();
            let core = for_prefix(
                core,
                &[
                    "State of ",
                    "Commonwealth of ",
                    "People of ",
                    "Territory of ",
                ],
            );
            STATES
                .iter()
                .any(|s| data::same_folded(core, s))
                .then_some((off + lead, off + lead + party.trim().len()))
        })
        .collect()
}

/// The nouns a court puts after an indefinite article to name a party it keeps anonymous:
/// `Commonwealth v. A Juvenile`, `In re A Minor`, `In re An Attorney`. Each names one
/// human being by what they are in the case. Only three of them are in Appendix 3(E) —
/// `Juvenile`, `Attorney` and `Employee` — and the rest are listed so that the set reads
/// as what it is rather than as a list of the words that happened to draw a finding.
///
/// A list, not a shape. `A` and one capitalised word is also how an organisation is
/// named when its own name is withheld — `Doe v. A Corporation`, `Smith v. A Hospital`
/// — and an organisation's name is exactly what 19.2(e)(2) abbreviates.
const PERSON_DESIGNATIONS: &[&str] = &[
    "Juvenile", "Minor", "Child", "Infant", "Youth", "Student", "Patient", "Juror", "Witness",
    "Attorney", "Employee",
];

/// The byte ranges within `name` of parties that are a court's designation for a person it
/// keeps anonymous: an indefinite article and one of [`PERSON_DESIGNATIONS`], as in
/// `Commonwealth v. A Juvenile` or `In re A Minor`.
///
/// ALWD 19.2(e)(2) applies Appendix 3(E)'s abbreviations to the words of an
/// organisation's name, but not to a person's name within it. `A Juvenile` is not an
/// organisation's name. It is
/// the name the caption gives an individual in place of their own, so the appendix's
/// `Juv.` — there for a juvenile court or a juvenile-services agency — does not reach it,
/// any more than it would reach the child's surname.
///
/// The test is kept narrow on purpose: the whole party has to be the article and the
/// noun. With a second word, an ampersand or an initialism the party is an organisation's
/// name, so `A Juvenile Services Corp.`, `A & B Corporation` and `A.B.C. Corporation` are
/// still abbreviated, and so is `A Corporation`, whose noun names no person. A designation
/// without the article — `United States v. Juvenile Male` — is not recognised, because
/// without it nothing distinguishes a person from the first word of an agency's name.
fn person_designation_ranges(ctx: &RuleContext, name: &str) -> Vec<(usize, usize)> {
    parties(ctx, name)
        .into_iter()
        .filter_map(|(off, party)| {
            let lead = party.len() - party.trim_start().len();
            // A stray full stop (`A Juvenile.`) is `case-name-stray-period`'s to report;
            // the designation in front of it is still a person's.
            let core = party.trim().trim_end_matches([',', '.']).trim_end();
            let core = for_prefix(
                core,
                &[
                    "In re ",
                    "Ex parte ",
                    "In the Matter of ",
                    "In the Interest of ",
                ],
            );
            let noun = for_prefix(core, &["A ", "An "]);
            (noun.len() < core.len() && PERSON_DESIGNATIONS.contains(&noun))
                .then_some((off + lead, off + lead + party.trim().len()))
        })
        .collect()
}

fn for_prefix<'a>(s: &'a str, prefixes: &[&str]) -> &'a str {
    for p in prefixes {
        if let Some(rest) = s.strip_prefix(p) {
            return rest;
        }
    }
    s
}

/// Is the citation grammatically inside a textual sentence rather than standing as its
/// own citation sentence or clause?
///
/// Rule 9.3 turns on how the case name is used, and the scanner can see that only at the
/// citation's two edges. Before it, prose that the clause scan reaches without crossing a
/// sentence end, a semicolon or a closing parenthesis — `In`, `The court in` — puts the
/// citation inside a sentence, and a signal does not. With nothing before it, the text
/// after it decides: a citation sentence ends there, or carries on into its history or
/// the next authority, while a textual sentence whose subject the citation is carries on
/// in words — `Brown v. Board of Education, 347 U.S. 483 (1954), held that ...`.
fn is_embedded(ctx: &RuleContext, idx: usize) -> bool {
    let chains = ctx.chains();
    let cite = &ctx.parsed.citations[idx];
    let text = ctx.block_text(cite.block);
    // Up to the label, where there is one: `**Citation** *Commonwealth v. Sinai*, ...`
    // opens its own sentence, as it does behind `Citation:`.
    let start = cite.lead_end();
    let lead_start = parse::clause_start(text, start);
    let lead = text[lead_start.min(start)..start].trim();
    if !lead.is_empty() {
        // A signal is not prose, and nor is one that opens a citation clause: ALWD 2.1(b)
        // sets such a clause off with commas inside the sentence it supports — `The rule
        // is settled, see Acme Corp. v. Jones, ...` — so a signal after the last of the
        // lead's commas makes the citation a clause, not a part of speech. The signal may
        // hold commas of its own (`see, e.g.,`), so every comma is tried.
        let after_comma = lead
            .match_indices(',')
            .any(|(i, _)| parse::classify_signal(&lead[i + 1..]).is_some());
        return parse::classify_signal(lead).is_none() && !after_comma;
    }
    // McGill places citations in footnotes rather than in sentences of text, and its table
    // of history phrases (3.11) is not Chart 19.3, so under it a citation is judged by what
    // comes before it alone, as it always was — the history of another decision included,
    // which `history_of` would otherwise read through McGill's table.
    if ctx.tables.system() == System::Ca {
        return false;
    }
    // A case named `sub nom.` in another decision's history is part of that citation, and
    // stands wherever it stands. The period of `nom.` is followed by the name's capital,
    // so the clause scan stops there and finds nothing before the name, even inside `In
    // Smith v. Jones, ..., aff'd sub nom. Bd. of Educ. v. Jones, ..., the Court held`.
    // Written `sub nom.,` the phrase is the name's lead instead, which is not a signal, so
    // that name is left alone above, as it always was.
    if let Some(decision) = history_of(ctx, chains, idx) {
        return is_embedded(ctx, decision);
    }
    // A later authority of a string citation. No sentence of text takes a string citation
    // as its subject, and a citation clause (2.1(b)) that ends in the middle of one is
    // still a citation.
    if text[..start].trim_end().ends_with(';') {
        return false;
    }
    sentence_goes_on(ctx, chains, idx)
}

/// The decision whose history the citation at `idx` is — the head of the parallel chain
/// just before it — when all that separates the two is a phrase from Chart 19.3 and, for
/// a decision reported under another name, `sub nom.`. The same adjacency the history
/// rules require.
fn history_of(ctx: &RuleContext, chains: &ParallelChains, idx: usize) -> Option<usize> {
    let citations = &ctx.parsed.citations;
    let prev = idx.checked_sub(1)?;
    let (before, cite) = (&citations[prev], citations.get(idx)?);
    if before.block != cite.block || chains.continues_chain(idx) {
        return None;
    }
    let between = ctx.block_text(cite.block).get(before.end..cite.start)?;
    let history = &ctx.tables.case_words().history;
    let (phrase, end) = history.phrase_after_span(between)?;
    let gap = between[end..].trim();
    let renamed = super::history::sub_nom(phrase) || super::history::sub_nom(gap);
    let adjacent = gap.is_empty()
        || gap == ","
        || (renamed && !gap.contains([';', '(', ')']) && !gap.chars().any(|c| c.is_ascii_digit()));
    adjacent.then_some(chains.head[prev])
}

/// Words that carry a citation sentence on past one authority without making it prose:
/// the `with` of Chart 3.1's `compare ... with`, `and` between the authorities it compares
/// or between two dispositions (19.8(c)), `at` before a pinpoint set off by a comma,
/// `available at`, and the related-authority phrases `quoted in`, `cited in` and `reprinted
/// in`. `citing` and `quoting` belong in a parenthetical, `(quoting ...)`, and set off by a
/// comma instead they are that parenthetical written wrongly, not the verb of a sentence
/// the citation is the subject of. Then Chart 19.3 phrases as courts also write them,
/// with more words than the chart prints: `overruled on other grounds by`, `abrogated in
/// part by`, `superseded on other grounds by`, `reh'g en banc denied`. And as courts
/// abbreviate them otherwise: the Tax Court's `affg.` and `affd.`, `reh. denied`, `rev.
/// denied`, Indiana's `trans. denied`, North Carolina's `disc. review denied`, New Jersey's
/// `app. dism.`, `cert den'd`, `motion for rehearing denied`, and the Commissioner's
/// `acquiescence`. Each is history, and the sentence it ends is a citation sentence; none
/// is a verb a textual sentence could go on with. `affirmed` and `reversed` are left out
/// for that reason: `Smith v. Jones, ..., affirmed the conviction` is a textual sentence.
/// Last, a footnote pinpoint the scanner left outside the citation: `321 F.2d 948, 951,
/// note 11`, `n. 4`.
const CITATION_GOES_ON: &[&str] = &[
    "with",
    "and",
    "at",
    "available",
    "quoted",
    "cited",
    "quoting",
    "citing",
    "reprinted",
    "overruled",
    "abrogated",
    "superseded",
    "reh'g",
    "affg.",
    "affd.",
    "reh.",
    "rev.",
    "trans.",
    "disc.",
    "app.",
    "cert",
    "motion",
    "acquiescence",
    "note",
    "n.",
    "nn.",
];

/// Does the sentence carry on in words after the citation at `idx` — after its parallel
/// citations, its parentheticals and any history the scanner read as a citation?
fn sentence_goes_on(ctx: &RuleContext, chains: &ParallelChains, idx: usize) -> bool {
    let citations = &ctx.parsed.citations;
    let history = &ctx.tables.case_words().history;
    let mut last = idx;
    loop {
        while chains.has_parallel_successor(last) {
            last += 1;
        }
        let cite = &citations[last];
        let after = ctx.block_text(cite.block).get(cite.end..).unwrap_or("");
        let after = after_parentheticals(after);
        let after = after.strip_prefix(',').unwrap_or(after).trim_start();
        if history.starts_with_phrase(after) {
            // The sentence goes on after the history's own citation, if anywhere.
            if history_of(ctx, chains, last + 1) == Some(chains.head[last]) {
                last += 1;
                continue;
            }
            return false;
        }
        if !after.starts_with(|c: char| c.is_lowercase()) {
            return false;
        }
        let word = after
            .split(|c: char| c.is_whitespace() || c == ',')
            .next()
            .unwrap_or("");
        // A signal is not prose here either: `..., see also ...` is a string citation
        // punctuated with a comma where a semicolon belongs, not a sentence of text.
        return !CITATION_GOES_ON.contains(&data::fold_apostrophes(word).as_ref())
            && parse::classify_signal(word).is_none();
    }
}

/// `text` with the parentheticals at its start — `(en banc)`, `(holding that ...)` — and
/// the space around them skipped. An unbalanced parenthesis stops the skipping.
fn after_parentheticals(text: &str) -> &str {
    let mut rest = text.trim_start();
    while let Some(Paren { after, .. }) = parse::read_paren(rest, 0) {
        rest = rest[after..].trim_start();
    }
    rest
}

/// A case name ending in a period on a word Appendix 3(E) knows spelled out.
///
/// `Commonwealth v. A Juvenile., 334 N.E.2d 617` — the period is a slip, and the comma
/// after it is the citation's own. The pair reads as doubled punctuation, but
/// `double-punctuation` deliberately leaves `.,` out of its alternation: `Smith Co., 123
/// F.3d 4` is correct and enormously common, and reporting every `Inc.,`, `Ass'n,` and
/// `Bros.,` in a brief would make that rule unusable.
///
/// So the question is whether the word in front of the period is an abbreviation, and
/// the answer has to come from the table rather than from the shape of the word. The
/// test used here is the tightest one that answers it: the word is a KEY in Appendix
/// 3(E) — a word the appendix knows spelled out and gives an abbreviation for. `Juvenile`
/// is such a key, abbreviated `Juv.`, so `Juvenile.` is neither the word nor its
/// abbreviation and the period has nothing to close.
///
/// The looser reading — anything absent from the table is not an abbreviation — is
/// wrong: recite's table is Appendix 3(E), not the set of all abbreviations in use, so
/// a real one it happens not to carry (`Dom.`, which the CLI's own test fixture uses)
/// would be reported as a stray period on a correct citation. Narrow and certain beats
/// broad and occasionally wrong; the cost is that a surname wearing a full stop passes
/// in silence.
fn check_stray_period(ctx: &RuleContext, block: usize, name: &Spanned<String>) {
    if !ctx.enabled(ids::CASE_NAME_STRAY_PERIOD) {
        return;
    }
    let raw = name.value.trim_end();
    let Some(stripped) = raw.strip_suffix('.') else {
        return;
    };
    // An ellipsis is not a full stop, and neither is the second period of `Id..`, which
    // is `double-punctuation`'s to report.
    if stripped.ends_with('.') {
        return;
    }
    let last = stripped
        .rsplit(|c: char| c.is_whitespace() || c == ',')
        .next()
        .unwrap_or("");
    let Some(abbreviation) = spelled_out_word(ctx, last) else {
        return;
    };
    // `Habitat for Human.`: the word and its period are the appendix's abbreviation of
    // Humanity, as `Law.` is of Lawyer.
    if is_listed_abbreviation(ctx, &format!("{last}.")) {
        return;
    }
    let end = name.start + raw.len();
    ctx.push(
        Finding::new(
            ids::CASE_NAME_STRAY_PERIOD,
            block,
            end - 1..end,
            format!(
                "{last:?} is the word spelled out, not an abbreviation of it, so it \
                 takes no period"
            ),
        )
        .suggest("")
        .note(format!(
            "Appendix 3(E) abbreviates {last:?} to {abbreviation:?}. A period at the end \
             of a case name belongs to an abbreviation; here it leaves the name and the \
             citation's comma back to back."
        )),
    );
}

/// The abbreviation Appendix 3(E) gives for `word`, where the appendix knows the word
/// spelled out. `None` for anything else — including every abbreviation, which appears in
/// those tables as a value rather than a key.
///
/// `local_government` is deliberately NOT consulted, and the reason is the rule's own
/// premise. Those words are the ones ALWD 19.2(j) says a party's name keeps "without
/// abbreviating any of the words" — so the appendix does not give them an abbreviation,
/// and `case-name-local-government` exists to report anybody who uses one. Reading that
/// table here asserted the opposite in the note: `Doe v. Boston City.` produced
/// "Appendix 3(E) abbreviates \"City\" to \"\"" — an empty abbreviation, because
/// `case_words.toml` stores `"City" = ""` precisely to record that there is none — and
/// for `Borough` it would have claimed an abbreviation that 19.2(j) forbids.
///
/// An empty value from the other two tables is refused for the same reason: a word the
/// appendix leaves alone is not a word it abbreviates.
fn spelled_out_word<'a>(ctx: &'a RuleContext, word: &str) -> Option<&'a str> {
    let words = ctx.tables.case_words();
    let key = data::fold_apostrophes(word);
    // Matched literally, as the table's own header says its keys are: `abbreviation_key` would
    // strip the period and collapse a word onto its abbreviation.
    words
        .abbrev
        .get(key.as_ref())
        .or_else(|| words.not_first_word.get(key.as_ref()))
        .map(|s| s.as_str())
        .filter(|s| !s.is_empty())
}

/// The versus separator, which the manuals do not agree about: `v.` in the United States,
/// `v` in Canada, where the guide drops the period from an abbreviation that ends in the
/// word's own last letter. The rule reads the schema's convention rather than the American
/// form, so that neither is corrected into the other.
fn check_versus(ctx: &RuleContext, block: usize, name: &Spanned<String>) {
    let correct = &ctx.config.conventions().versus;
    // The name finder anchors on the last separator, and a name with a correct one has
    // its separator already: a `V` or `V.` before it is a Roman numeral or an initial in
    // the first party — `Plaza V Assocs. v. Wells Fargo Bank`, `John V. Smith Co. v.
    // Jones` — and "correcting" it would corrupt the party's name (19.2(e)(1)).
    let separators: Vec<_> = ctx
        .patterns
        .versus
        .captures_iter(&name.value)
        .map(|c| c.name("v").expect("named group"))
        .collect();
    if separators.iter().any(|m| m.as_str() == correct) {
        return;
    }
    let Some(m) = separators.last() else {
        return;
    };
    let written = m.as_str();
    let start = name.start + m.start();
    ctx.push(
        Finding::new(
            ids::CASE_NAME_VERSUS,
            block,
            start..start + written.len(),
            format!("case names use {correct:?}, not {written:?}"),
        )
        .suggest(correct.clone()),
    );
}

/// ALWD 19.2(c): drop `et al.`, `et ux.` and any other words that stand for further or
/// unnamed parties.
///
/// The span takes in the comma a caption sets the phrase off with — `Acme Corp., et al.`,
/// `Smith, et al. v. Jones` — so that deleting it leaves the name as the guide prints it
/// rather than `Corp.,, 45 F.4th` or `Smith, v. Jones`.
fn check_et_al(ctx: &RuleContext, block: usize, name: &Spanned<String>) {
    if let Some(m) = ctx.patterns.et_al.find(&name.value) {
        let phrase = m.as_str();
        let before = name.value[..m.start()].trim_end();
        let from = if before.ends_with(',') {
            before.len() - 1
        } else {
            m.start()
        };
        ctx.push(
            Finding::new(
                ids::CASE_NAME_ET_AL,
                block,
                name.start + from..name.start + m.end(),
                format!("omit {phrase:?}; name only the first party on each side"),
            )
            .suggest(""),
        );
    }
}

/// The parties of a case name, each with its offset: the text either side of the versus
/// separator, or the whole name when there is none.
fn parties<'a>(ctx: &RuleContext, name: &'a str) -> Vec<(usize, &'a str)> {
    match ctx.patterns.versus.find(name) {
        Some(m) => vec![(0, &name[..m.start()]), (m.end(), &name[m.end()..])],
        None => vec![(0, name)],
    }
}

/// A party less its 19.2(o) relator tail: what precedes `ex rel.`, whatever space the
/// writer put around it — a no-break space binds the phrase as often as not.
fn before_ex_rel(party: &str) -> &str {
    regex!(r"\sex\srel\.\s")
        .find(party)
        .map_or(party, |m| &party[..m.start()])
}

/// ALWD 19.2(h): the federal government as a party is `United States`, whatever the
/// caption prints: never `US` or `U.S.`, and without a trailing `of America`.
fn check_united_states(ctx: &RuleContext, block: usize, name: &Spanned<String>) {
    for (off, party) in parties(ctx, &name.value) {
        let trimmed = party.trim();
        let lead = party.len() - party.trim_start().len();
        // The relator tail is not part of the government's name.
        let head = before_ex_rel(trimmed);
        let head = head.trim_end_matches(',').trim_end();
        // 19.2(r) takes the article off the front of a party's name, so the government is
        // still the government in "The United States of America v. Jones". Leaving the
        // article on made this rule miss the party, and the appendix rule then told the
        // writer to abbreviate "United States" — the one thing 19.2(h) forbids.
        let article = head.len() - head.trim_start_matches("The ").len();
        let head = &head[article..];
        let wrong = matches!(
            head,
            "U.S." | "US" | "U. S." | "USA" | "U.S.A." | "U. S. A." | "United States of America"
        );
        if !wrong {
            continue;
        }
        let start = name.start + off + lead + article;
        ctx.push(
            Finding::new(
                ids::CASE_NAME_UNITED_STATES,
                block,
                start..start + head.len(),
                format!("the United States as a party is written \"United States\", not {head:?}"),
            )
            .suggest("United States"),
        );
    }
}

/// ALWD 19.2(r): a party's name loses a leading "The", except where the article belongs to
/// the thing an in rem action is named for, to a case's settled popular name, or to the
/// Crown (`The King`, `The Queen`) as a party. The in rem and popular-name cases carry no
/// versus separator, so only adversarial names are examined.
fn check_leading_the(ctx: &RuleContext, block: usize, name: &Spanned<String>) {
    if ctx.patterns.versus.find(&name.value).is_none() {
        return;
    }
    for (off, party) in parties(ctx, &name.value) {
        let lead = party.len() - party.trim_start().len();
        let trimmed = party.trim();
        let Some(rest) = trimmed.strip_prefix("The ") else {
            continue;
        };
        let rest = rest.trim_end_matches(',').trim();
        if matches!(rest, "Queen" | "King") {
            continue;
        }
        let start = name.start + off + lead;
        ctx.push(
            Finding::new(
                ids::CASE_NAME_LEADING_THE,
                block,
                start..start + 4,
                format!("omit \"The\" as the first word of a party's name: {rest:?}"),
            )
            .suggest(""),
        );
    }
}

/// ALWD 19.2(d)(1): a generational suffix after a person's surname — `Jr.`, `Sr.`, a
/// Roman numeral — is left out of the case name.
fn check_surname_suffix(ctx: &RuleContext, block: usize, name: &Spanned<String>) {
    // `Jr.`/`Sr.` where a party ends, with or without the comma; a Roman numeral only
    // where nothing follows it but the separator or the end of the name — `La Costita
    // III, Inc.` is an organisation's name, not a suffix. Neither where the party goes on
    // after it: 19.2(e)(1) keeps the full name of the person an organisation is named
    // after, `Martin Luther King, Jr., Elementary Sch. Child.`.
    let re = regex!(
        r"(?P<suffix>,?\s+(?:Jr\.|Sr\.))(?:,?\s+v\.|,?\s*$)|(?P<suffix2>,?\s+(?:II|III|IV))(?:\s+v\.|\s*$)"
    );
    let adversarial = ctx.patterns.versus.is_match(&name.value);
    for caps in re.captures_iter(&name.value) {
        let Some(m) = caps.name("suffix").or_else(|| caps.name("suffix2")) else {
            continue;
        };
        // A Roman numeral is a surname suffix only on an individual in an adversarial
        // name. 19.2(s) numbers the decisions of one case — `Singleton II`, and 19.16(f)'s
        // `Hostess III` — and that short name has no `v.`; and a numeral after an
        // organisation's word numbers the organisation: `Blackstone Capital Partners IV`,
        // `Highland Crusader Fund II`.
        if caps.name("suffix2").is_some()
            && (!adversarial || numbers_an_organisation(ctx, &name.value[..m.start()]))
        {
            continue;
        }
        let start = name.start + m.start();
        ctx.push(
            Finding::new(
                ids::CASE_NAME_SURNAME_SUFFIX,
                block,
                start..start + m.as_str().len(),
                format!(
                    "omit the surname suffix {:?}",
                    m.as_str().trim().trim_start_matches(',').trim()
                ),
            )
            .suggest(""),
        );
    }
}

/// Multi-word designations Chart 19.1 abbreviates to initials only where they designate
/// the business — `Wells Fargo Bank, National Association` is `Wells Fargo Bank, N.A.` —
/// and not where they open the name of an organisation of that kind: `National
/// Association of Manufacturers` is `Nat'l Ass'n of Mfrs.`, word by word under Appendix
/// 3(E).
const TRAILING_DESIGNATIONS: &[&str] = &["National Association", "Professional Association"];

/// Appendix 3(E) words that name an office, which a caption makes a party by itself
/// (`Smith v. Commissioner`, `Jones v. Director`) and which are no one's surname.
const OFFICES: &[&str] = &[
    "Commissioner",
    "Commissioners",
    "Director",
    "Secretary",
    "Administrator",
    "Administratrix",
    "Executor",
    "Executrix",
    "Superintendent",
    "Treasurer",
];

/// Is `written` itself one of Appendix 3(E)'s abbreviations? `Human.` (Humanity) and
/// `Law.` (Lawyer) are a key of the table with a period after it, and read as the key
/// they would be reported as the word spelled out.
fn is_listed_abbreviation(ctx: &RuleContext, written: &str) -> bool {
    let written = data::fold_apostrophes(written);
    ctx.tables
        .case_words()
        .abbrev
        .values()
        .any(|v| v.as_str() == written.as_ref())
}

/// ALWD 19.2(l): the Commissioner of Internal Revenue as a party is ordinarily just
/// `Comm'r`, the `of Internal Revenue` dropped. The range of a party that is the
/// Commissioner with the phrase still on, so that one finding replaces the whole of it
/// rather than the appendix pass abbreviating each word and leaving the phrase in.
fn commissioner_party(ctx: &RuleContext, name: &str) -> Option<(usize, usize)> {
    parties(ctx, name).into_iter().find_map(|(off, party)| {
        let lead = party.len() - party.trim_start().len();
        let core = party.trim().trim_end_matches(',').trim_end();
        (core == "Commissioner of Internal Revenue")
            .then_some((off + lead, off + lead + core.len()))
    })
}

/// Words after which a Roman numeral numbers an organisation — a fund, a partnership, a
/// series of investors — rather than a person's generation.
const NUMBERED_ORGANISATIONS: &[&str] = &[
    "Fund",
    "Partners",
    "Partnership",
    "Associates",
    "Investors",
    "Holdings",
    "Capital",
    "Ventures",
    "Trust",
    "Properties",
    "Realty",
    "Plaza",
    "LP",
    "L.P.",
    "LLC",
    "L.L.C.",
];

/// Does the party text `before` a Roman numeral end in an organisation's word: one of
/// [`NUMBERED_ORGANISATIONS`], or a word or abbreviation of Appendix 3(E)?
fn numbers_an_organisation(ctx: &RuleContext, before: &str) -> bool {
    let Some(word) = before.split_whitespace().last() else {
        return false;
    };
    let word = word.trim_end_matches(',');
    let words = ctx.tables.case_words();
    NUMBERED_ORGANISATIONS.contains(&word)
        || words.abbrev.contains_key(word)
        || is_listed_abbreviation(ctx, word)
}

fn check_abbreviations(ctx: &RuleContext, block: usize, name: &Spanned<String>) {
    let words = ctx.tables.case_words();

    // ALWD 19.2(j): a city, county, township or other local government named as a party
    // keeps its full name. The gate is narrow on purpose — a party that merely contains a
    // locality, or that carries a further designation, is a governmental entity under
    // 19.2(k) or an ordinary organisation under 19.2(e), and the appendix still applies.
    //
    // Only that party is exempt. The other side of `Acme Corporation v. City of Chicago`
    // is an organisation, and 19.2(e)(2) abbreviates it as it would anywhere else.
    let local_parties = local_government_parties(ctx, &name.value);
    for (_, _, hit) in &local_parties {
        let Some(hit) = hit else {
            continue;
        };
        ctx.push(
            Finding::new(
                ids::CASE_NAME_LOCAL_GOVERNMENT,
                block,
                name.start + hit.start..name.start + hit.end,
                format!(
                    "{:?} is not abbreviated when the local government is itself a party",
                    hit.written
                ),
            )
            .suggest(hit.full.clone()),
        );
    }
    let in_local_party =
        |s: usize, e: usize| local_parties.iter().any(|(ps, pe, _)| s >= *ps && e <= *pe);

    let commissioner = commissioner_party(ctx, &name.value);
    if let Some((s, e)) = commissioner {
        ctx.push(
            Finding::new(
                ids::CASE_NAME_ABBREVIATION,
                block,
                name.start + s..name.start + e,
                "the Commissioner of Internal Revenue is written \"Comm'r\" in a case name, \
                 without \"of Internal Revenue\"",
            )
            .suggest("Comm'r"),
        );
    }

    let state_parties = state_party_ranges(ctx, &name.value);
    let anonymous_persons = person_designation_ranges(ctx, &name.value);
    for m in ctx.patterns.unabbreviated_case_word.find_iter(&name.value) {
        let written = m.as_str();
        let folded = data::fold_apostrophes(written);
        let word = folded.as_ref();
        let Some(abbrev) = words.abbrev.get(word) else {
            continue;
        };
        if in_local_party(m.start(), m.end())
            || commissioner.is_some_and(|(s, e)| m.start() >= s && m.end() <= e)
        {
            continue;
        }
        // ALWD 19.2(i): the state's own name is never abbreviated.
        if state_parties
            .iter()
            .any(|(s, e)| m.start() >= *s && m.end() <= *e)
        {
            continue;
        }
        // `Habitat for Human.`, `Ass'n of Trial Law.`: the word and its period are the
        // appendix's abbreviation of a longer word, not the word spelled out.
        if name.value[m.end()..].starts_with('.')
            && is_listed_abbreviation(ctx, &format!("{word}."))
        {
            continue;
        }
        // ALWD 19.2(d)(1): a person's surname is written as the caption spells it, with
        // no part of it shortened. A party that is one word and nothing else is a surname
        // — `West v. Atkins`, `English v. Gen. Elec. Co.`, `Street v. New York` — whatever
        // else the word means; an organisation's name is not a single appendix word. An
        // office is not a surname, and 19.2(l) abbreviates the one that is a party by
        // itself most often: `Crane v. Comm'r`.
        if !word.contains(' ')
            && !OFFICES.contains(&word)
            && is_whole_party(ctx, &name.value, m.start(), m.end())
        {
            continue;
        }
        // Chart 19.1's initials designate the business; `National Association of
        // Manufacturers` names one and takes the appendix word by word.
        if TRAILING_DESIGNATIONS.contains(&word) && name.value[m.end()..].starts_with(" of ") {
            let mut at = m.start();
            for part in word.split(' ') {
                if let Some(a) = words.abbrev.get(part) {
                    let start = name.start + at;
                    ctx.push(
                        Finding::new(
                            ids::CASE_NAME_ABBREVIATION,
                            block,
                            start..start + part.len(),
                            format!("abbreviate {part:?} as {a:?} in a case name"),
                        )
                        .suggest(a.clone()),
                    );
                }
                at += part.len() + 1;
            }
            continue;
        }
        // ALWD 19.2(e)(2) abbreviates an organisation's name "apart from a person's name",
        // and `A Juvenile` is the name a court gives a person it keeps anonymous.
        if anonymous_persons
            .iter()
            .any(|(s, e)| m.start() >= *s && m.end() <= *e)
        {
            continue;
        }
        // ALWD 19.2(h): the federal government, when it is a party, is called `United
        // States` in full, never reduced to initials, whatever form the caption uses. The
        // appendix form is for the words inside a longer name, as in `U.S. Dep't of
        // Justice`.
        if word == "United States" && is_whole_party(ctx, &name.value, m.start(), m.end()) {
            continue;
        }
        // Appendix 3(E) exempts a word in first position: its entry for `Law(s)` notes
        // that the word stays whole when it opens the name.
        if words.not_first_word.contains_key(word) && starts_a_party(&name.value, m.start()) {
            continue;
        }
        // ALWD 19.2(d)(1): a person's name is not shortened, and where the caption puts
        // `Estate of` or `Will of` in front of the surname, those words stay with it.
        if matches!(word, "Estate" | "Will") && name.value[m.end()..].starts_with(" of ") {
            continue;
        }
        // ALWD 19.2(h) tells the writer to OMIT "of America" from the government's name,
        // not to abbreviate it. Telling them to write "U.S. of Am." would be wrong twice.
        if word == "America" && name.value[..m.start()].ends_with("United States of ") {
            continue;
        }
        let start = name.start + m.start();
        let abbrev = in_writers_apostrophe(written, abbrev);
        ctx.push(
            Finding::new(
                ids::CASE_NAME_ABBREVIATION,
                block,
                start..name.start + m.end(),
                format!("abbreviate {written:?} as {abbrev:?} in a case name"),
            )
            .suggest(abbrev),
        );
    }

    // ALWD 9.1(a): the word is abbreviated, but not the way the appendix abbreviates it.
    for caps in ctx
        .patterns
        .nonstandard_case_word
        .captures_iter(&name.value)
    {
        let m = caps.name("word").expect("named group");
        let written = m.as_str();
        let Some(correct) = words.wrong.get(data::fold_apostrophes(written).as_ref()) else {
            continue;
        };
        // A local government's own generic is case-name-local-government's to report,
        // with the word spelled out: `Kane Cty.` is not to become `Kane Cnty.`.
        if in_local_party(m.start(), m.end()) {
            continue;
        }
        let start = name.start + m.start();
        let correct = in_writers_apostrophe(written, correct);
        ctx.push(
            Finding::new(
                ids::CASE_NAME_ABBREVIATION_FORM,
                block,
                start..name.start + m.end(),
                format!(
                    "{written:?} is not the citation form; this manual abbreviates it {correct:?}"
                ),
            )
            .suggest(correct),
        );
    }
}

/// `abbrev`, a table value spelled with the straight apostrophe, in the apostrophe the
/// writer used: a suggestion for `Dep’t.` is `Dep’t`, not a change of typeface.
fn in_writers_apostrophe(written: &str, abbrev: &str) -> String {
    if written.contains('\u{2019}') {
        abbrev.replace('\'', "\u{2019}")
    } else {
        abbrev.to_string()
    }
}

/// Does the word at `at` open the case name or the party after the `v.`?
fn starts_a_party(name: &str, at: usize) -> bool {
    name[..at]
        .trim_end()
        .rsplit_once(' ')
        .map(|(_, last)| last)
        .is_none_or(|last| last.is_empty() || last.ends_with("v."))
        || name[..at].trim().is_empty()
}

/// Is the span `start..end` the whole of the party it sits in — rather than one word of a
/// longer entity name? A procedural `ex rel.` tail does not count against it.
fn is_whole_party(ctx: &RuleContext, name: &str, start: usize, end: usize) -> bool {
    let (from, to) = match ctx.patterns.versus.find(name) {
        Some(m) if start >= m.end() => (m.end(), name.len()),
        Some(m) => (0, m.start()),
        None => (0, name.len()),
    };
    let party = name[from..to.max(from)].trim();
    let party = before_ex_rel(party).trim().trim_end_matches(',');
    // 19.2(h) tells the writer to drop "of America", so the party is still the government
    // itself and still written out. 19.2(r) does the same for a leading "The": both are
    // reported on their own, and neither turns the party into a longer entity's name.
    let party = party.strip_suffix(" of America").unwrap_or(party);
    let party = party.strip_prefix("The ").unwrap_or(party);
    party == &name[start..end]
}

/// An abbreviated local-government generic, and where it sits in the case name.
struct LocalGovHit {
    start: usize,
    end: usize,
    written: String,
    full: String,
}

/// The parties of this case name that are a local government under ALWD 19.2(j): each
/// one's range in the name, and the generic in it that is written abbreviated, if any.
///
/// The rule reaches only the government itself, in one of two shapes: `City of Chicago`
/// (the generic leads) or `Kane County` (the generic is the last word). `City` and `Town`
/// are excluded from the second shape, where they are almost always part of a place name
/// — `Kansas City Southern Railway`. Anything following the locality that designates a
/// board, district, department, company or the like puts the party under 19.2(k) instead.
///
/// The second shape is not a guess at the rule's reach. 19.2(j)'s own example spells the
/// generic out in last place, as `Santiago v. Warminster Township, 629 F.3d 121 (3d Cir.
/// 2010)` does, and Appendix 3(E) points from its `Twp.` to Rule 19.2(j). Three of the
/// guide's examples printed under other rules abbreviate such a party all the same — two
/// counties in this shape, under 12.5(d) and 3.6(a), and a village in the other, under
/// 19.14(c). They do not make 19.2(j) ambiguous: a county that is itself a party is
/// written out in full, no word of it abbreviated, and `County` is one of its words.
/// Narrowing the rule to let them through would let `Kane Cnty.` and `Warminster Twp.`
/// through with them,
/// so the rule stays as 19.2(j) states it, and
/// `crates/recite-core/tests/data/rule_examples.toml`, an original suite built from public
/// sources, holds the forms it reports and the ones it leaves alone.
fn local_government_parties(
    ctx: &RuleContext,
    name: &str,
) -> Vec<(usize, usize, Option<LocalGovHit>)> {
    parties(ctx, name)
        .into_iter()
        .filter_map(|(off, party)| {
            let found = party_generic(ctx, party)?;
            let lead = party.len() - party.trim_start().len();
            let end = off + party.trim_end().len();
            Some((
                off + lead,
                end,
                found.map(|mut h| {
                    h.start += off;
                    h.end += off;
                    h
                }),
            ))
        })
        .collect()
}

/// Words that may stand before the generic of shape (a) without making the party anything
/// but the local government: `Charter Township of Clinton`, `Consolidated City of
/// Indianapolis`.
const LOCAL_GOVERNMENT_QUALIFIERS: &[&str] = &["Charter", "Consolidated", "Incorporated"];

fn party_generic(ctx: &RuleContext, party: &str) -> Option<Option<LocalGovHit>> {
    let words = ctx.tables.case_words();
    // 19.2(r): a leading "The" is dropped from the name, so it is not a substantive word.
    let trimmed = party.trim_start();
    let lead = party.len() - trimmed.len();
    let (body, lead) = match trimmed.strip_prefix("The ") {
        Some(rest) => (rest, lead + 4),
        None => (trimmed, lead),
    };
    // 19.2(j): a larger geographic unit set off by a comma is not part of the name.
    let body = body.split(',').next().unwrap_or(body).trim_end();

    let toks: Vec<(usize, &str)> = word_positions(body);
    if toks.is_empty() {
        return None;
    }
    // A designation after the locality means 19.2(k) governs, not 19.2(j).
    if toks
        .iter()
        .any(|(_, w)| words.entity_designation.words.iter().any(|d| d == w))
    {
        return None;
    }

    // The generic, spelled out, abbreviated as the appendix would, or abbreviated some
    // other way the [wrong] table knows (`Cty.` for `Cnty.`): each is the same word, and
    // 19.2(j) wants it spelled out.
    let generic = |w: &str| -> Option<(&String, &String)> {
        words.local_government.iter().find(|(full, abbrev)| {
            *full == w
                || (!abbrev.is_empty()
                    && (*abbrev == w || words.wrong.get(w).is_some_and(|c| c == *abbrev)))
        })
    };

    // Shape (a): `City of Chicago` — the generic leads and `of` follows it. A qualifier
    // may come first (`Charter Township of Clinton`), and two generics may be joined
    // (`City and County of Denver`, `City & County of San Francisco`).
    let first = usize::from(
        toks.len() > 1
            && LOCAL_GOVERNMENT_QUALIFIERS.contains(&toks[0].1)
            && generic(toks[1].1).is_some(),
    );
    let mut generics = vec![first];
    if toks.len() > first + 2
        && matches!(toks[first + 1].1, "and" | "&")
        && generic(toks[first + 2].1).is_some()
    {
        generics.push(first + 2);
    }
    let of = generics.last().expect("non-empty") + 1;
    if toks.len() > of + 1 && toks[of].1 == "of" && generic(toks[first].1).is_some() {
        let mut found = Some(None);
        for &g in &generics {
            let (full, abbrev) = generic(toks[g].1).expect("checked");
            if let Some(Some(h)) = hit(toks[g], full, abbrev, lead) {
                found = Some(Some(h));
                break;
            }
        }
        return found;
    }
    // Shape (b): `Kane County` — the generic is the last word. `City` and `Town` are out:
    // in final position they belong to place names far more often than to governments.
    let last = *toks.last().expect("non-empty");
    if !matches!(last.1, "City" | "Town") {
        if let Some((full, abbrev)) = generic(last.1) {
            return hit(last, full, abbrev, lead);
        }
    }
    None
}

/// Recognised either way; a finding only where the generic is written otherwise than in
/// full — `City` has no abbreviation to expand.
fn hit(
    (at, written): (usize, &str),
    full: &str,
    _abbrev: &str,
    lead: usize,
) -> Option<Option<LocalGovHit>> {
    if written == full {
        return Some(None);
    }
    Some(Some(LocalGovHit {
        start: lead + at,
        end: lead + at + written.len(),
        written: written.to_string(),
        full: full.to_string(),
    }))
}

/// Whitespace-separated words with their byte offsets.
fn word_positions(s: &str) -> Vec<(usize, &str)> {
    let mut out = Vec::new();
    let mut at = 0;
    for w in s.split(' ') {
        if !w.is_empty() {
            out.push((at, w));
        }
        at += w.len() + 1;
    }
    out
}
