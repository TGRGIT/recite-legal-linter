use super::{
    CaseCite, Citation, CiteKind, CodeKind, ParsedDocument, Patterns, PinPart, Scanner, Signal,
    SignalIssue, SourceKind, SpanJoiner, StatuteCite,
};
use crate::data::{System, Tables};
use crate::source::{markdown, plain, Document, Emphasis, SourceFormat};

fn scan(text: &str) -> (Document, ParsedDocument) {
    let doc = plain::parse(text, None);
    let tables = Tables::builtin(System::Us);
    let pats = Patterns::new(&tables);
    let scanner = Scanner::new(&pats, &tables);
    let parsed = scanner.scan_document(&doc);
    (doc, parsed)
}

fn cases(text: &str) -> Vec<CaseCite> {
    scan(text)
        .1
        .citations
        .into_iter()
        .filter_map(|c| match c.kind {
            CiteKind::Case(cc) => Some(cc),
            _ => None,
        })
        .collect()
}

#[test]
fn extracts_a_full_case_citation() {
    let c = &cases("Roe v. Wade, 410 U.S. 113, 164 (1973).")[0];
    assert_eq!(c.name.as_ref().unwrap().value, "Roe v. Wade");
    assert_eq!(c.volume.value, 410);
    assert_eq!(c.reporter.value, "U.S.");
    assert_eq!(c.page.as_ref().unwrap().value, 113);
    assert_eq!(c.pincite.as_ref().unwrap().raw, "164");
    assert_eq!(c.year.as_ref().unwrap().value, 1973);
    assert!(c.court.is_none());
    assert!(!c.short_form);
}

#[test]
fn extracts_court_from_parenthetical() {
    let c = &cases("Doe v. Roe, 400 F.3d 100, 105 (7th Cir. 2005).")[0];
    assert_eq!(c.court.as_ref().unwrap().value, "7th Cir.");
    assert_eq!(c.year.as_ref().unwrap().value, 2005);
}

#[test]
fn full_date_parenthetical_splits_court_and_year() {
    let c = &cases("Doe v. Roe, 100 F. Supp. 3d 1, 5 (N.D. Cal. Mar. 3, 2015).")[0];
    assert_eq!(c.court.as_ref().unwrap().value, "N.D. Cal.");
    assert_eq!(c.year.as_ref().unwrap().value, 2015);
}

#[test]
fn procedural_phrase_case_names() {
    for (text, name) in [
        (
            "In re Grand Jury Subpoena, 100 F.3d 9999 (1st Cir. 1996).",
            "In re Grand Jury Subpoena",
        ),
        ("Ex parte Young, 209 U.S. 123 (1908).", "Ex parte Young"),
    ] {
        let c = &cases(text)[0];
        assert_eq!(c.name.as_ref().unwrap().value, name, "{text}");
    }
}

#[test]
fn case_name_does_not_swallow_the_previous_sentence() {
    let c = &cases("The court disagreed. Roe v. Wade, 410 U.S. 113 (1973).")[0];
    assert_eq!(c.name.as_ref().unwrap().value, "Roe v. Wade");
}

#[test]
fn case_name_survives_internal_abbreviations() {
    let c = &cases("Nat'l Ass'n of Mfrs. v. SEC, 748 F.3d 359 (D.C. Cir. 2014).")[0];
    assert_eq!(
        c.name.as_ref().unwrap().value,
        "Nat'l Ass'n of Mfrs. v. SEC"
    );
}

#[test]
fn extracts_short_form() {
    let c = &cases("Roe, 410 U.S. at 164.")[0];
    assert!(c.short_form);
    assert_eq!(c.volume.value, 410);
    assert!(c.page.is_none());
    assert_eq!(c.pincite.as_ref().unwrap().raw, "164");
    assert_eq!(c.name.as_ref().unwrap().value, "Roe");
}

#[test]
fn detects_at_in_a_full_citation() {
    let c = &cases("Roe v. Wade, 410 U.S. 113, at 164 (1973).")[0];
    assert!(c.pincite.as_ref().unwrap().used_at);
    assert!(!c.short_form);
}

#[test]
fn pincite_spans_and_elision() {
    let parts = super::parse_pincite_parts("164-170");
    assert_eq!(
        parts,
        vec![PinPart::Span {
            from: 164,
            to_raw: "170".into(),
            to: 170,
            elided: false,
            joiner: SpanJoiner::Hyphen,
        }]
    );
    let parts = super::parse_pincite_parts("164-70");
    assert_eq!(
        parts,
        vec![PinPart::Span {
            from: 164,
            to_raw: "70".into(),
            to: 170,
            elided: true,
            joiner: SpanJoiner::Hyphen,
        }]
    );
    let parts = super::parse_pincite_parts("1103-07");
    assert_eq!(parts[0].first_page(), Some(1103));
    match &parts[0] {
        PinPart::Span { to, .. } => assert_eq!(*to, 1107),
        other => panic!("unexpected {other:?}"),
    }
}

#[test]
fn pincite_lists_and_notes() {
    let parts = super::parse_pincite_parts("164, 168");
    assert_eq!(parts, vec![PinPart::Page(164), PinPart::Page(168)]);
    let parts = super::parse_pincite_parts("164 n.3");
    assert!(matches!(parts[0], PinPart::Other(_) | PinPart::Page(_)));
}

#[test]
fn id_and_supra() {
    let (_, p) = scan("Roe v. Wade, 410 U.S. 113 (1973). Id. at 164. Tribe, supra, at 42.");
    let kinds: Vec<&str> = p
        .citations
        .iter()
        .map(|c| match &c.kind {
            CiteKind::Case(_) => "case",
            CiteKind::Id(_) => "id",
            CiteKind::Supra(_) => "supra",
            CiteKind::Statute(_) => "statute",
            CiteKind::Url(_) => "url",
            CiteKind::Secondary(_) => "secondary",
        })
        .collect();
    assert_eq!(kinds, vec!["case", "id", "supra"]);
}

#[test]
fn statutes_are_extracted() {
    let (_, p) = scan("See 42 U.S.C. \u{a7} 1983 (2018); 17 C.F.R. \u{a7} 240.10b-5.");
    let statutes: Vec<&StatuteCite> = p
        .citations
        .iter()
        .filter_map(|c| match &c.kind {
            CiteKind::Statute(s) => Some(s),
            _ => None,
        })
        .collect();
    assert_eq!(statutes.len(), 2);
    assert_eq!(statutes[0].title.as_ref().unwrap().value, 42);
    assert_eq!(statutes[0].kind, CodeKind::Usc);
    assert_eq!(statutes[0].year.as_ref().unwrap().value, 2018);
    assert_eq!(statutes[1].kind, CodeKind::Cfr);
    assert_eq!(statutes[1].number.value, "240.10b-5");
}

fn statutes(text: &str) -> Vec<StatuteCite> {
    scan(text)
        .1
        .citations
        .into_iter()
        .filter_map(|c| match c.kind {
            CiteKind::Statute(s) => Some(s),
            _ => None,
        })
        .collect()
}

/// ALWD 13.3(b): scattered subdivisions within one section take one symbol and commas,
/// `§ 1332(a), (c), (d)`. The list is part of the section number, it names one section,
/// and what follows it — the publication parenthetical — belongs to the citation.
#[test]
fn a_list_of_subdivisions_is_part_of_the_section_number() {
    let s = &statutes(
        "See Model Penal Code \u{a7} 250.2(1)(a), (c) (A.L.I. 1962); 18 U.S.C. \u{a7} 2 (2018).",
    );
    assert_eq!(s.len(), 2, "the next citation in the string is its own");
    assert_eq!(s[0].kind, CodeKind::Model);
    assert_eq!(s[0].number.value, "250.2(1)(a), (c)");
    assert!(!s[0].multiple);
    assert_eq!(s[0].publisher.as_ref().unwrap().name.value, "A.L.I.");
    assert_eq!(s[0].year.as_ref().unwrap().value, 1962);
    assert_eq!(s[1].title.as_ref().unwrap().value, 18);
    assert_eq!(s[1].number.value, "2");

    // A federal list whose later member runs deeper than its first, and a list after a
    // span.
    let s = &statutes("42 U.S.C. \u{a7} 2000e-5(e), (g)(2)(B) (2018).");
    assert_eq!(s[0].number.value, "2000e-5(e), (g)(2)(B)");
    assert!(!s[0].multiple);
    assert_eq!(s[0].year.as_ref().unwrap().value, 2018);
    let s = &statutes("U.C.C. \u{a7} 2-207(1)(a)\u{2013}(c), (e) (A.L.I. & Unif. L. Comm'n 1977).");
    assert_eq!(s[0].number.value, "2-207(1)(a)\u{2013}(c), (e)");
    assert!(s[0].publisher.is_some());

    // A list of SECTIONS is still more than one.
    let s = &statutes("Model Penal Code \u{a7}\u{a7} 250.2(1)(a), 250.3 (A.L.I. 1962).");
    assert_eq!(s[0].number.value, "250.2(1)(a), 250.3");
    assert!(s[0].multiple);
}

/// The list goes on only while a comma is followed by a parenthesised subdivision, and
/// only after a subdivision of the section's own.
#[test]
fn a_list_of_subdivisions_stops_where_the_sentence_resumes() {
    for (text, number) in [
        // A word after the list: `and (d)` is prose, and 13.3(a) joins with commas alone.
        (
            "Model Penal Code \u{a7} 250.2(1)(a), (c) and (d) of which the first governs.",
            "250.2(1)(a), (c)",
        ),
        ("Model Penal Code \u{a7} 250.2(1)(a), (c), which governs.", "250.2(1)(a), (c)"),
        // Something in parentheses that is not a subdivision.
        ("Model Penal Code \u{a7} 250.2(1)(a), (A.L.I. 1962).", "250.2(1)(a)"),
        ("Model Penal Code \u{a7} 250.2(1)(a), (2018).", "250.2(1)(a)"),
        // The sentence's own enumeration after a bare section.
        ("Under Model Penal Code \u{a7} 250.2, (1) the actor must fight.", "250.2"),
        // A parenthetical the citation sits in keeps its closing parenthesis.
        (
            "Doe v. Roe, 400 F.3d 100 (7th Cir. 2005) (citing Model Penal Code \u{a7} 250.2(1)(a), (c)).",
            "250.2(1)(a), (c)",
        ),
        // ...and the sentence's enumeration after it is the sentence's: the `)` before the
        // comma closes the parenthetical, not a subdivision.
        (
            "The court considered (a) the code (see Model Penal Code \u{a7} 250.2(1)(a)), (b) the case law.",
            "250.2(1)(a)",
        ),
        (
            "The court relied on two grounds: (a) the statute (see 42 U.S.C. \u{a7} 1983(a)), (b) its history.",
            "1983(a)",
        ),
        (
            "Two grounds: (1) the code (Mass. Gen. Laws ch. 272, \u{a7} 53(a)), (2) the cases.",
            "53(a)",
        ),
        (
            "The test has parts (see Model Penal Code \u{a7} 250.2(1)(a), (c)), (d) and (e).",
            "250.2(1)(a), (c)",
        ),
        // A bare subdivision with a word after it labels the sentence's own list.
        (
            "Under Model Penal Code \u{a7} 250.2(1)(a), (A) Purpose and (B) Knowledge are required.",
            "250.2(1)(a)",
        ),
        (
            "Under Model Penal Code \u{a7} 250.2(1)(a), (b) a person who fights is guilty.",
            "250.2(1)(a)",
        ),
    ] {
        let s = statutes(text);
        assert_eq!(s.len(), 1, "{text}");
        assert_eq!(s[0].number.value, number, "{text}");
    }
}

/// ALWD 13.2(c) spans subdivisions with `to` as well as a dash, `¶ 42(b) to (d)`, and
/// the section number does not take the word in. The publication parenthetical after it
/// is still the citation's, and so is one after a list a writer ended with `and`.
#[test]
fn the_publisher_is_read_past_the_rest_of_the_pinpoint() {
    for text in [
        "Model Penal Code \u{a7} 250.2(1)(a) to (c) (A.L.I. 1962).",
        "Model Penal Code \u{a7} 250.2(1)(a), (c) to (e) (A.L.I. 1962).",
        "Model Penal Code \u{a7} 250.2(1)(a) \u{2013} (c) (A.L.I. 1962).",
        "Model Penal Code \u{a7} 250.2(1)(a), (b), and (c) (A.L.I. 1962).",
        "Model Penal Code \u{a7} 250.2(1)(a), (b) & (c) (A.L.I. 1962).",
        "Mass. Gen. Laws Ann. ch. 272, \u{a7} 53(a) to (b) (West, 2026).",
    ] {
        let s = statutes(text);
        assert_eq!(s.len(), 1, "{text}");
        assert!(s[0].publisher.is_some(), "{text}");
    }
    // A word that is not a joiner, or a joiner before something that is not a
    // subdivision, still ends the pinpoint.
    for text in [
        "The court applied Model Penal Code \u{a7} 250.2(1)(a), (c) and (d) of which the first governs.",
        "Model Penal Code \u{a7} 250.2(1)(a) and (A.L.I. 1962).",
        "Under Model Penal Code \u{a7} 250.2, and (A.L.I. 1962).",
    ] {
        let s = statutes(text);
        assert_eq!(s.len(), 1, "{text}");
        assert!(s[0].publisher.is_none(), "{text}");
    }
}

/// The publication parenthetical is kept whole, publisher and all, and not only where it
/// was read as a date. `(West, Westlaw through 2025)` has no `paren` and no `year`, and is
/// still the publication parenthetical ALWD 21.2(f) asks for.
#[test]
fn the_publication_parenthetical_is_kept_whole() {
    let publication = |text: &str| -> Option<String> {
        scan(text)
            .1
            .citations
            .into_iter()
            .find_map(|c| match c.kind {
                CiteKind::Statute(s) => Some(s.publication.map(|p| p.value)),
                _ => None,
            })?
    };
    for (text, want) in [
        (
            "Under the statute, Mass. Gen. Laws Ann. ch. 272, \u{a7} 53 (West 2026), it is a crime.",
            Some("West 2026"),
        ),
        (
            "See Mass. Gen. Laws Ann. ch. 272, \u{a7} 53 (West, Westlaw through 2025).",
            Some("West, Westlaw through 2025"),
        ),
        ("See Mass. Gen. Laws ch. 272, \u{a7} 53 (2026).", Some("2026")),
        (
            "See Model Penal Code \u{a7} 250.2 (1)(a) (A.L.I. 1962).",
            Some("A.L.I. 1962"),
        ),
        ("See 42 U.S.C. \u{a7} 1983 (Supp. V 2018).", Some("Supp. V 2018")),
        ("See 5 U.S.C.A. \u{a7} 572 (West 2024).", Some("West 2024")),
        // An explanatory parenthetical is not a publication one, even where its first
        // word begins with a publisher's name.
        ("See 42 U.S.C. \u{a7} 1983 (providing a remedy).", None),
        (
            "See Mass. Gen. Laws ch. 272, \u{a7} 53 (Western Massachusetts practice).",
            None,
        ),
        ("See Mass. Gen. Laws ch. 272, \u{a7} 53.", None),
    ] {
        assert_eq!(publication(text).as_deref(), want, "{text}");
    }
}

#[test]
fn signals_are_classified() {
    for (text, expected) in [
        ("see", Some(Signal::See)),
        ("See", Some(Signal::See)),
        ("see also", Some(Signal::SeeAlso)),
        ("But see", Some(Signal::ButSee)),
        ("Cf.", Some(Signal::Cf)),
        ("But cf.", Some(Signal::ButCf)),
        ("See generally", Some(Signal::SeeGenerally)),
        ("Contra", Some(Signal::Contra)),
        ("Accord", Some(Signal::Accord)),
        ("Compare", Some(Signal::Compare)),
        ("See, e.g.,", Some(Signal::See)),
        ("E.g.,", Some(Signal::Eg)),
        ("The court held that", None),
        ("", None),
    ] {
        let got = super::classify_signal(text).map(|(s, _)| s);
        assert_eq!(got, expected, "classifying {text:?}");
    }
}

#[test]
fn malformed_signals_carry_a_suggestion() {
    let (_, issue) = super::classify_signal("See e.g.").expect("recognised");
    match issue {
        Some(SignalIssue::Punctuation { suggestion }) => assert_eq!(suggestion, "See, e.g.,"),
        other => panic!("expected a punctuation issue, got {other:?}"),
    }
    let (_, issue) = super::classify_signal("Cf").expect("recognised");
    assert!(matches!(issue, Some(SignalIssue::Punctuation { .. })));
    assert!(super::classify_signal("Cf.").unwrap().1.is_none());
}

#[test]
fn string_citations_are_grouped() {
    let (_, p) = scan(
        "See Roe v. Wade, 410 U.S. 113 (1973); Doe v. Roe, 400 F.3d 100 (7th Cir. 2005). \
         Separately, Smith v. Jones, 100 F.3d 9999 (1st Cir. 1996).",
    );
    assert_eq!(p.citations.len(), 3);
    assert_eq!(p.citations[0].group, p.citations[1].group);
    assert_ne!(p.citations[1].group, p.citations[2].group);
    assert_eq!(p.citations[0].position, 0);
    assert_eq!(p.citations[1].position, 1);
    assert_eq!(p.citations[0].signal.as_ref().unwrap().signal, Signal::See);
}

#[test]
fn signals_inside_a_string_cite_are_attached() {
    let (_, p) = scan(
        "See Roe v. Wade, 410 U.S. 113 (1973); but see Doe v. Roe, 400 F.3d 100 (7th Cir. 2005).",
    );
    assert_eq!(
        p.citations[1].signal.as_ref().unwrap().signal,
        Signal::ButSee
    );
    assert_eq!(p.citations[0].group, p.citations[1].group);
}

#[test]
fn unknown_reporters_need_citation_context() {
    // A reporter neither the ALWD table nor reporters-db has ever heard of. It is still
    // read as a citation, because the surrounding shape is one, and reported as a reporter
    // recite does not recognise — which is the finding that tells the writer to extend the
    // table rather than leaving the line unchecked.
    let (_, p) = scan("Smith v. Jones, 12 Zq. Rptr. 34 (1988).");
    let unknown: Vec<_> = p
        .citations
        .iter()
        .filter(|c| matches!(&c.kind, CiteKind::Case(cc) if cc.reporter_unknown))
        .collect();
    assert_eq!(
        unknown.len(),
        1,
        "expected the unknown reporter to be found"
    );

    let (_, p) = scan("The 3 Zq. 4 defendants were unavailable.");
    let unknown: Vec<_> = p
        .citations
        .iter()
        .filter(|c| matches!(&c.kind, CiteKind::Case(cc) if cc.reporter_unknown))
        .collect();
    assert!(unknown.is_empty(), "prose should not be read as a citation");
}

#[test]
fn what_sits_between_two_numbers_without_being_a_reporter() {
    // A number, a capitalised abbreviation and another number is the shape of a citation
    // to the record, to a transcript, to a brief and to a docket as much as it is the
    // shape of a citation to a reporter. Each of these was read as a case before the
    // suppression went in, and `Id.` alone accounted for 204 across the benchmark corpus.
    for text in [
        // back-references, and what OCR makes of them
        "Ex parte King, 17 Id. 115 is the old short form.",
        "The statute is 18 U.S.C. Sec. 4253(a) (1970) 10 Id. Sec. 4253(a).",
        // transcripts, depositions, testimony
        "We rely on 2017 N.T. 44 for that.",
        "As shown at 05 Fajardo Dep. at 12 the witness agreed.",
        "See 3 Trial Tr. 88 for the exchange.",
        // briefs, motions, memoranda
        "Reply at 3 Reply Mem. at 7.",
        "See 2 Pls.' Aff. 14 in support.",
        // dockets and their designators
        "Johnston v. Askin, 97 Civ. 4335 is the docket.",
        "The matter is 21 Cr. 550 on the criminal side.",
        // structural divisions of a document
        "Compare 4 Art. 12 with the schedule.",
        "See 3 Tbl. 9 of the appendix.",
        // a level of court is not a reporter
        "Stuhl v. Tauro, 1 Cir. 1973 is a court and a year.",
        // a party name swept into the slot
        "Smith v. Jones, 12 ACME CORP. 283 (1885).",
        "See 1 Appellant's App. at 65 for the record.",
        // a date
        "See Ex. 4, 12 Mar. 2019 email from Smith to Jones.",
        // a treaty, cited under ALWD 23 and not to a court at all
        "Convention, 21 U.S.T. 2517, 330 U.N.T.S. 38.",
    ] {
        let cs = cases(text);
        assert!(
            cs.is_empty(),
            "{text:?} should hold no case citation, got {cs:?}"
        );
    }

    // And the suppression does not reach a real citation that happens to sit nearby.
    for text in [
        "Baz v. Qux, 161 AD3d 837 (2018) is a real citation.",
        "Cal v. App, 23 Cal.App.5th 244 (2018) too.",
        "Doe v. Roe, 676 F.2d 939, 944 (7th Cir. 1982).",
    ] {
        assert_eq!(cases(text).len(), 1, "{text:?} is a citation");
    }
}

#[test]
fn a_legislative_record_is_a_secondary_source_not_a_case() {
    // `103 Cong. Rec. 16,487 (1957)` has the shape of a case and is a record of debate.
    let (_, p) = scan("See 103 Cong. Rec. 16,487 (1957) for the debate.");
    assert!(
        p.citations
            .iter()
            .all(|c| !matches!(&c.kind, CiteKind::Case(_))),
        "got {:?}",
        p.citations
    );
    // Nor is it a regulation, as the Federal Register is: the debate is listed with the
    // other authorities, not with the laws.
    let source = |text: &str| {
        scan(text).1.citations.iter().find_map(|c| match &c.kind {
            CiteKind::Secondary(s) => Some(s.source),
            _ => None,
        })
    };
    assert_eq!(
        source("See 103 Cong. Rec. 16,487 (1957) for the debate."),
        Some(SourceKind::Periodical)
    );
    assert_eq!(
        source("See 85 Fed. Reg. 7425 (Feb. 10, 2020)."),
        Some(SourceKind::Register)
    );
    // And its short form is read, as the register's is.
    assert_eq!(
        source("The sponsor said so. 150 Cong. Rec. at 13,670."),
        Some(SourceKind::Periodical)
    );
    assert_eq!(
        source("The agency said so. 85 Fed. Reg. at 7426."),
        Some(SourceKind::Register)
    );
}

#[test]
fn a_neutral_citation_names_itself_and_needs_no_case_name() {
    // New York and Ohio head an opinion with the citation and no comma before it, which is
    // where these were being lost. None of these shapes occurs in a sentence by accident.
    for text in [
        "R.K. v R.G. 2021 NY Slip Op 05327 Decided on October 1, 2021.",
        "Matter of Wagner v Del Valle (2021 NY Slip Op 05345)",
        "It is reported at 2021-Ohio-3626.",
        "The decision is 2012 UT App 180 and it binds us.",
        "See 2022 IL App (1st) 201107-U for the rule.",
        "Nm v. Ca, 2005-NMCA-078 is the form.",
    ] {
        let cs = cases(text);
        assert_eq!(cs.len(), 1, "{text:?} should be one citation, got {cs:?}");
    }
}

#[test]
fn a_tax_court_memorandum_is_numbered_by_year() {
    // The Tax Court numbers memoranda by year and sequence, and writes the reporter first.
    for text in [
        "Smith v. Comm'r, T.C. Memo 1986-519.",
        "Jones v. Comm'r, T.C. Memo. 2019-1234, aff'd.",
        "Doe v. Comm'r, T. C. Memo. 2007-157.",
    ] {
        let cs = cases(text);
        assert_eq!(cs.len(), 1, "{text:?} -> {cs:?}");
        assert!(cs[0].page.is_some(), "the sequence number is the page");
    }
    let cs = cases("Smith v. Comm'r, T.C. Memo 1986-519.");
    assert_eq!(cs[0].volume.value, 1986);
    assert_eq!(cs[0].page.as_ref().map(|p| p.value), Some(519));

    // A hyphenated pair of numbers in prose is not one.
    for text in [
        "The memo covered 2019-1234 items that year.",
        "The range 1986-519 was audited in full.",
    ] {
        let (_, p) = scan(text);
        assert!(p.citations.is_empty(), "{text:?} -> {:?}", p.citations);
    }
}

#[test]
fn a_citation_can_take_its_context_from_what_precedes_it() {
    // The middle of a parallel chain carries neither the case name nor the date: the first
    // member has the one and the last has the other.
    let chain = cases("Foley v. Ohio, 54 Ohio St.2d 279, 8 O.O.3d 261, 376 N.E.2d 578 (1978).");
    assert_eq!(chain.len(), 3, "got {chain:?}");
    assert!(chain.iter().any(|c| c.reporter.value == "O.O.3d"));

    // California and New York put the date in front of the citation rather than after it.
    let ca =
        cases("The trial court cited People v. Galvan (2020) 52 Cal.App.5th 1134, review granted.");
    assert_eq!(ca.len(), 1, "got {ca:?}");
    assert_eq!(ca[0].volume.value, 52);

    // Neither of those makes any number before a comma into context.
    let (_, p) = scan("In 2020, 52 different ways were tried.");
    assert!(p.citations.is_empty(), "got {:?}", p.citations);
}

#[test]
fn short_reporter_spellings_resolve_to_their_citation_form() {
    // Each of these was already read as a citation and reported as a reporter recite did
    // not recognise; what the import adds is knowing which reporter it is.
    let tables = Tables::builtin(System::Us);
    for (written, meant) in [
        // A spelling of a reporter one of the tables already had.
        ("71 O.O. 2d 223", "Ohio Op. 2d"),
        ("8 O.O. 3d 452", "Ohio Op. 3d"),
        ("21 CIT 110", "Ct. Int'l Trade"),
        // And one that is a reporter in its own right, whose name is simply short.
        ("2 C.B. 97", "C.B."),
    ] {
        let text = format!("Doe v. Roe, {written} (1997).");
        let cs = cases(&text);
        assert_eq!(cs.len(), 1, "{text:?} -> {cs:?}");
        assert!(!cs[0].reporter_unknown, "{written} should be recognised");
        let (resolved, _) = tables
            .reporter(&cs[0].reporter.value)
            .unwrap_or_else(|| panic!("{written} should resolve"));
        assert_eq!(
            resolved.abbrev, meant,
            "{written} resolved to the wrong reporter"
        );
    }

    // `O.S.` is deliberately NOT among them. It is the Ohio State Reports and also the
    // Oklahoma Statutes, and `68 O.S. 2358` — title 68, section 2358 — is shaped exactly
    // like a volume and a page. Admitting it meant offering to rewrite a correct Oklahoma
    // statute into an Ohio case reporter. It stays unrecognised, which says something true.
    let cs = cases("Oklahoma imposes the tax under 68 O.S. 2358 (2021).");
    assert_eq!(cs.len(), 1);
    assert!(
        cs[0].reporter_unknown,
        "O.S. must not resolve to a reporter"
    );
    assert!(tables.reporter("O.S.").is_none());

    // A section number with a letter in it is not a page at all, so the statute forms
    // never reach the question.
    for text in [
        "Cited 51 O.S. 24A.30, Court Records.",
        "See 22 O.S. 991b, Revocation in Whole.",
        "as required by 74 O.S. 18B(D). Moreover,",
    ] {
        let (_, p) = scan(text);
        assert!(p.citations.is_empty(), "{text:?} -> {:?}", p.citations);
    }
}

#[test]
fn a_bare_postal_code_still_needs_context() {
    // `2018 CA 50` has the shape of a public domain citation under 19.11 and is the one
    // shape that really does turn up in prose. It keeps the requirement the others lose.
    for text in [
        "In 2018 CA 50 new statutes were enacted that year.",
        "The board met in 2018 OK 22 times last year.",
    ] {
        let (_, p) = scan(text);
        assert!(
            p.citations.is_empty(),
            "{text:?} is prose, got {:?}",
            p.citations
        );
    }
}

#[test]
fn a_reporter_only_the_imported_table_has_is_still_recognised() {
    // `Op. Att'y Gen.` is not in ALWD Appendix 1, so recite used to report it as an
    // unknown reporter. reporters-db has it, and the import is what turns a complaint
    // about a correct citation into silence.
    let cs = cases("Op. of the Att'y Gen., 12 Op. Att'y Gen. 34 (1988).");
    assert_eq!(cs.len(), 1, "got {cs:?}");
    assert!(!cs[0].reporter_unknown, "the imported table should know it");
}

#[test]
fn dates_are_not_read_as_reporters() {
    let (_, p) = scan("The motion was filed on 4 Mar. 2015 and denied.");
    assert!(p.citations.is_empty(), "got {:?}", p.citations);
}

#[test]
fn extra_parentheticals_are_separated() {
    let c = &cases("Doe v. Roe, 400 F.3d 100 (7th Cir. 2005) (en banc) (holding that x).")[0];
    assert_eq!(c.year.as_ref().unwrap().value, 2005);
    assert_eq!(c.extra_parens.len(), 2);
    assert_eq!(c.extra_parens[0].value, "en banc");
}

#[test]
fn nested_parentheses_are_balanced() {
    let c = &cases("Doe v. Roe, 400 F.3d 100 (7th Cir. 2005) (quoting Smith (1990)).")[0];
    assert_eq!(c.extra_parens.len(), 1);
    assert_eq!(c.extra_parens[0].value, "quoting Smith (1990)");
}

#[test]
fn scanner_is_deterministic_and_sorted() {
    let text = "See Roe v. Wade, 410 U.S. 113, 164 (1973); Doe v. Roe, 400 F.3d 100 (7th Cir. 2005). Id. at 102.";
    let (_, a) = scan(text);
    let (_, b) = scan(text);
    assert_eq!(a.citations, b.citations);
    for w in a.citations.windows(2) {
        assert!(w[0].start <= w[1].start);
    }
}

#[test]
fn no_panics_on_adversarial_text() {
    for s in [
        "",
        "(((((((((((",
        ")))))))))))",
        "410 U.S.",
        "410 U.S. ",
        ", 410 U.S. 113, at at at 164 (((1973",
        "Id. Id. Id. Id.",
        "supra supra supra",
        "\u{a7}\u{a7}\u{a7}\u{a7}",
        "42 U.S.C. \u{a7}",
        "\u{4e2d}\u{6587} 410 U.S. 113 \u{4e2d}\u{6587}",
        "v. v. v. v., 1 U.S. 1 (1)",
    ] {
        let _ = scan(s);
    }
    let big = "Roe v. Wade, 410 U.S. 113 (1973). ".repeat(500);
    let (_, p) = scan(&big);
    assert_eq!(p.citations.len(), 500);
}

#[test]
fn case_name_does_not_absorb_leading_prose() {
    for (text, expected) in [
        (
            "the court then held, Roe v. Wade, 410 U.S. 113 (1973).",
            "Roe v. Wade",
        ),
        ("a,, Roe v. Wade, 410 U.S. 113 (1973).", "Roe v. Wade"),
        (
            "as explained in In re Grand Jury, 100 F.3d 9999 (1st Cir. 1996).",
            "In re Grand Jury",
        ),
    ] {
        let c = &cases(text)[0];
        assert_eq!(c.name.as_ref().unwrap().value, expected, "{text}");
    }
}

#[test]
fn lowercase_party_names_survive() {
    let c = &cases("eBay Inc. v. MercExchange, 547 U.S. 388 (2006).")[0];
    assert_eq!(c.name.as_ref().unwrap().value, "eBay Inc. v. MercExchange");
}

#[test]
fn parallel_citation_is_not_read_as_a_pincite() {
    let cs = cases("Roe v. Wade, 410 U.S. 113, 93 S. Ct. 705 (1973).");
    assert_eq!(cs.len(), 2);
    assert!(cs[0].pincite.is_none(), "got pincite {:?}", cs[0].pincite);
    assert_eq!(cs[0].reporter.value, "U.S.");
    assert_eq!(cs[1].reporter.value, "S. Ct.");
    assert!(
        cs[1].name.is_none(),
        "the parallel cite has no name of its own"
    );
    assert_eq!(cs[1].year.as_ref().unwrap().value, 1973);
}

#[test]
fn short_form_admits_the_comma_before_at() {
    // How the United States Reports and the Court's own slip opinions write a short
    // form. Without it none of them parsed, so no antecedent was resolved, no pinpoint
    // checked, and none of them reached the table of authorities.
    for text in [
        "Roe, 410 U.S., at 164.",
        "Grutter, 539 U. S., at 328.",
        "Fisher, 631 F. 3d, at 230.",
    ] {
        let cs = cases(text);
        assert_eq!(cs.len(), 1, "no short form in {text:?}");
        assert!(cs[0].short_form);
        assert!(cs[0].pincite.is_some(), "no pincite in {text:?}");
    }
    // The page after `at` is still what makes it a citation.
    assert!(cases("The vote was 410 U.S., at least in part.").is_empty());
    // And the space before `at` is still required.
    assert!(cases("Roe, 410 U.S.at 164.").is_empty());
}

#[test]
fn a_comma_may_stand_between_the_reporter_and_the_page() {
    // The ordinary American form through the nineteenth century, and how a large part of
    // the Supreme Court's own early volumes are written. Without it the citation did not
    // parse at all: no rule ran over the line and it never reached the table of
    // authorities.
    for (text, page) in [
        (
            "Fox v. Chicago, St. P. & K.C. Ry. Co., 86 Iowa, 368, 373 (1892).",
            368,
        ),
        ("State v. Smith, 152 Wash., 219, 222 (1929).", 219),
        ("Cort v. Ash, 422 U. S., 66, 79 (1975).", 66),
    ] {
        let cs = cases(text);
        assert_eq!(cs.len(), 1, "no citation in {text:?}");
        assert_eq!(
            cs[0].page.as_ref().unwrap().value,
            page,
            "wrong page in {text:?}"
        );
        assert!(!cs[0].short_form, "{text:?} is a full citation");
    }
    // The space after the comma is still what makes it a citation.
    assert!(cases("Fox v. Ry. Co., 86 Iowa,368 (1892).").is_empty());
    // This reaches the reporters in the alternation, which holds the curated tables only.
    // An imported reporter — `Cranch`, `Wall.`, `How.` — is found through the generic
    // `volume abbreviation page` shape instead, and that shape cannot take a comma
    // without admitting ordinary prose, so the nineteenth-century nominative reporters
    // stay outside this. Pinned so that widening it is a decision rather than a side
    // effect.
    assert!(cases("United States v. Fisher, 2 Cranch, 358, 386 (1805).").is_empty());
    assert_eq!(
        cases("United States v. Fisher, 2 Cranch 358, 386 (1805).").len(),
        1
    );
}

#[test]
fn a_series_may_be_written_in_parentheses() {
    // `24 F. (2d) 341` is how the Federal Reporter's second series was cited into the
    // 1960s. The table spells it `F.2d`, so the two halves are joined for the lookup.
    for text in [
        "Buckeye Incubator Co. v. Hillpot, 24 F. (2d) 341, 344 (C.C.A. 3d 1928).",
        "United States v. Clapp, 63 F.(2d) 793, 795 (C.C.A. 2d 1933).",
    ] {
        let cs = cases(text);
        assert_eq!(cs.len(), 1, "no citation in {text:?}");
        assert_eq!(
            cs[0].volume.value,
            if text.contains("24 F.") { 24 } else { 63 }
        );
    }
    // A court parenthetical after the page is not a series.
    let cs = cases("Hillpot v. Buckeye, 24 F. 341, 344 (2d Cir. 1928).");
    assert_eq!(cs.len(), 1);
    assert_eq!(cs[0].page.as_ref().unwrap().value, 341);
}

#[test]
fn a_short_form_may_point_at_a_page_not_yet_assigned() {
    // The short form of a decision too recent to be paginated. The full form has read the
    // blank since `page_pending` was added; the short form had not, so every pinpoint
    // into a current-Term decision was invisible.
    let cs = cases("Burrage v. United States, 571 U. S. 204 (2014). Burrage, 571 U. S., at ___.");
    assert_eq!(cs.len(), 2, "the short form did not parse");
    assert!(cs[1].short_form);
    assert!(cs[1].pincite.is_some(), "the blank is the pinpoint");
    // A blank with nothing in front of it is still not a citation.
    assert!(cases("The signature line read ___.").is_empty());
}

#[test]
fn a_pinpoint_may_spell_out_the_word_page() {
    // `296 U.S. at page 192` is how a good deal of mid-century writing cites a pinpoint.
    // Reading it lets Rule 12.1(c) object to the spelling; refusing it lost the citation.
    let cs =
        cases("United States v. Hastings, 296 U.S. 188 (1935). Hastings, 296 U.S. at page 192.");
    assert_eq!(cs.len(), 2, "the short form did not parse");
    assert!(cs[1].short_form);
    assert_eq!(cs[1].pincite.as_ref().unwrap().raw, "192");
    // A page number must still follow.
    assert!(cases("Hastings, 296 U.S. at pages.").is_empty());
}

#[test]
fn a_parallel_short_form_follows_a_short_form_or_an_id() {
    // `374 U. S., at 33, 83 S. Ct., at 1628` is one decision cited twice. The pincite
    // swallowed the parallel citation's volume — a pinpoint of `33, 83` — and the scan
    // resumed past it, so the second authority was never seen. `reporter_follows` only
    // looked for whitespace after the reporter, and a short form puts a comma there.
    let cs =
        cases("Ker v. California, 374 U.S. 23 (1963). Ker, 374 U.S., at 33, 83 S.Ct., at 1628.");
    assert_eq!(cs.len(), 3, "the parallel short form was lost");
    assert_eq!(cs[1].pincite.as_ref().unwrap().raw, "33");
    assert_eq!(cs[2].volume.value, 83);
    // A pincite that really is a list of pages is untouched.
    let cs = cases("Roe, 410 U.S., at 164, 170.");
    assert_eq!(cs.len(), 1);
    assert_eq!(cs[0].pincite.as_ref().unwrap().raw, "164, 170");
}

#[test]
fn parallel_short_forms_are_separate_authorities() {
    // `152 Wash. 2d at 219, 95 P.3d at 350` is two citations of one decision, not one
    // citation with a pincite of "219, 95". The scanner used to take the parallel
    // volume into the pincite and then resume past it, losing the second authority.
    let cs = cases(
        "State v. Heritage, 152 Wash. 2d 210, 215, 95 P.3d 345, 347 (2004). \
                    Heritage, 152 Wash. 2d at 219, 95 P.3d at 350.",
    );
    let shorts: Vec<_> = cs.iter().filter(|c| c.short_form).collect();
    assert_eq!(shorts.len(), 2, "got {shorts:#?}");
    assert_eq!(shorts[0].reporter.value, "Wash. 2d");
    assert_eq!(shorts[0].pincite.as_ref().unwrap().raw, "219");
    assert_eq!(shorts[1].reporter.value, "P.3d");
    assert_eq!(shorts[1].pincite.as_ref().unwrap().raw, "350");
    // A pincite that really is a list of pages is still one pincite.
    let one = &cases("Roe, 410 U.S. at 164, 170.")[0];
    assert_eq!(one.pincite.as_ref().unwrap().raw, "164, 170");
}

#[test]
fn id_and_supra_leave_a_parallel_citation_behind() {
    let (_, parsed) = scan("Id. at 52, 570 A.2d at 853.");
    assert_eq!(parsed.citations.len(), 2);
    match &parsed.citations[0].kind {
        CiteKind::Id(i) => assert_eq!(i.pincite.as_ref().unwrap().raw, "52"),
        other => panic!("expected an Id., got {other:?}"),
    }
    match &parsed.citations[1].kind {
        CiteKind::Case(c) => {
            assert_eq!(c.reporter.value, "A.2d");
            assert_eq!(c.pincite.as_ref().unwrap().raw, "853");
        }
        other => panic!("expected a case, got {other:?}"),
    }

    let (_, parsed) = scan("Easterbrook, supra note 4, at 52, 570 A.2d at 853.");
    assert_eq!(parsed.citations.len(), 2);
    match &parsed.citations[0].kind {
        CiteKind::Supra(sc) => assert_eq!(sc.pincite.as_ref().unwrap().raw, "52"),
        other => panic!("expected a supra, got {other:?}"),
    }
}

#[test]
fn a_page_not_yet_assigned_is_still_a_full_citation() {
    for text in [
        "Arkansas Game & Fish Comm'n v. United States, 568 U. S. ___ (2012).",
        "Fisher v. Univ. of Tex., 570 U.S. ____ (2013).",
    ] {
        let cs = cases(text);
        assert_eq!(cs.len(), 1, "nothing found in {text:?}");
        let c = &cs[0];
        assert!(!c.short_form, "{text:?} is a full citation");
        assert!(c.page_pending, "{text:?} has no page yet");
        assert!(
            c.page.is_none(),
            "there is no first page to compare against"
        );
        assert!(c.name.is_some(), "the case name is still read");
        assert!(c.year.is_some(), "the year is still read");
    }
    // A blank is only a page where a volume and a reporter put one.
    assert!(cases("The line was left ___ and nothing was cited.").is_empty());
}

#[test]
fn short_form_without_at_keeps_its_party_name() {
    let cs = cases("Roe v. Wade, 410 U.S. 113, 152 (1973). Roe, 410 U.S. 164.");
    assert_eq!(cs.len(), 2);
    assert_eq!(cs[1].name.as_ref().unwrap().value, "Roe");
    assert!(cs[1].name_is_short);
}

#[test]
fn clause_start_respects_abbreviations() {
    let t = "See Nat'l Ass'n of Mfrs. v. SEC, 748 F.3d 359";
    let idx = t.find("748").unwrap();
    let s = super::clause_start(t, idx);
    assert_eq!(s, 0, "abbreviation periods must not end the clause");
}

#[test]
fn clause_start_finds_sentence_boundary() {
    let t = "It was denied. Roe v. Wade, 410 U.S. 113";
    let idx = t.find("410").unwrap();
    assert_eq!(super::clause_start(t, idx), t.find("Roe").unwrap());
}

#[test]
fn clause_start_reads_the_capital_at_the_position_it_was_asked_about() {
    // Asked about the first letter of a citation sentence, the capital that makes the
    // period before it a sentence end is the character AT the position, one past the
    // window. Reading only the window, the scan ran on to the start of the paragraph.
    let t = "The court agreed. Acme Corp. v. Jones, 100 F.3d 9999";
    let idx = t.find("Acme").unwrap();
    assert_eq!(super::clause_start(t, idx), idx);
    // A sentence whose period sits inside a closing quotation mark, straight or curly.
    for t in [
        "The conduct was \"tumultuous.\" Acme Corp. v. Jones, 100 F.3d 9999",
        "The conduct was \u{201c}tumultuous.\u{201d} Acme Corp. v. Jones, 100 F.3d 9999",
        "The conduct was \u{2018}tumultuous.\u{2019} Acme Corp. v. Jones, 100 F.3d 9999",
    ] {
        let idx = t.find("Acme").unwrap();
        assert_eq!(super::clause_start(t, idx), idx, "{t}");
    }
}

#[test]
fn clause_start_lookahead_still_respects_abbreviations() {
    // The capital is at the position in each of these too, but the word before the period
    // is an abbreviation, so no sentence has ended there.
    for (t, at) in [
        ("See Widget Inc. Acme Corp. v. Jones, 100 F.3d 9999", "Acme"),
        ("Saccameno v. U.S. Bank N.A., 943 F.3d 1071", "Bank"),
        ("See Nat'l Ass'n of Mfrs. v. SEC, 748 F.3d 359", "SEC"),
        // A signal in lower case inside a sentence, which `see` in the same place already
        // was: the clause runs back to the sentence's start.
        (
            "The court agreed, cf. Acme Corp. v. Jones, 100 F.3d 9999",
            "Acme",
        ),
    ] {
        let idx = t.find(at).unwrap();
        assert_eq!(super::clause_start(t, idx), 0, "{t}");
    }
    // Nor does a period end one before a lower-case word, or with no space after it.
    for (t, at) in [("It was so. and then", "and"), ("Smith.Jones", "Jones")] {
        let idx = t.find(at).unwrap();
        assert_eq!(super::clause_start(t, idx), 0, "{t}");
    }
}

#[test]
fn an_enacted_law_opening_a_sentence_does_not_take_the_one_before_as_its_name() {
    let lead_of = |text: &str| {
        let (_, p) = scan(text);
        let law = p.citations.into_iter().next().expect("the session law");
        let CiteKind::Secondary(s) = law.kind else {
            panic!("an enacted law is recorded as a secondary authority");
        };
        (law.start, s.lead.map(|l| l.value))
    };
    // With no popular name in front of it, a session law is named by its number.
    let text = "The statute was amended. Pub. L. No. 114-153, 130 Stat. 376 (2016).";
    let number = Some("Pub. L. No. 114-153".to_string());
    assert_eq!(lead_of(text), (text.find("Pub.").unwrap(), number.clone()));
    // Nor is the signal that opens the sentence its name.
    let text = "The statute was amended. See Pub. L. No. 114-153, 130 Stat. 376 (2016).";
    assert_eq!(lead_of(text), (text.find("Pub.").unwrap(), number));
    // A name that does belong to the law is still read.
    let text = "It was enacted. Defend Trade Secrets Act of 2016, Pub. L. No. 114-153.";
    assert_eq!(
        lead_of(text),
        (
            text.find("Defend").unwrap(),
            Some("Defend Trade Secrets Act of 2016".to_string())
        )
    );
}

/// The part of a public law a citation names stands between its number and its page in the
/// Statutes at Large, and the citation runs on to that page. Anything else in that place —
/// a clause, a sentence, a case — ends the law at its number, and a `Stat.` page further on
/// belongs to something else.
#[test]
fn a_public_law_reaches_its_statutes_at_large_page_only_through_its_parts() {
    let law_ends = |text: &str| -> Vec<String> {
        scan(text)
            .1
            .citations
            .iter()
            .filter(
                |c| matches!(&c.kind, CiteKind::Secondary(s) if s.source == SourceKind::SessionLaw),
            )
            .map(|c| text[c.start..c.end].to_string())
            .collect()
    };
    for (text, law) in [
        (
            "See Pub. L. No. 111-148, \u{a7} 1501, 124 Stat. 119, 242 (2010).",
            "Pub. L. No. 111-148, \u{a7} 1501, 124 Stat. 119",
        ),
        (
            "See Pub. L. No. 113-235, div. E, tit. V, 128 Stat. 2130 (2014).",
            "Pub. L. No. 113-235, div. E, tit. V, 128 Stat. 2130",
        ),
        (
            "See Pub. L. No. 107-296, \u{a7}\u{a7} 471\u{2013}472, 474, 116 Stat. 2135 (2002).",
            "Pub. L. No. 107-296, \u{a7}\u{a7} 471\u{2013}472, 474, 116 Stat. 2135",
        ),
        (
            "See Pub. L. No. 103-322, Title VI, \u{a7} 60003(a)(1), 108 Stat. 1796 (1994).",
            "Pub. L. No. 103-322, Title VI, \u{a7} 60003(a)(1), 108 Stat. 1796",
        ),
        // The date of enactment, as the Code's notes give it, and a list of subsections.
        (
            "See Pub. L. No. 94-265, \u{a7}303(a)(1)(A), (b)(7), Apr. 13, 1976, 90 Stat. 331.",
            "Pub. L. No. 94-265, \u{a7}303(a)(1)(A), (b)(7), Apr. 13, 1976, 90 Stat. 331",
        ),
        // A part inside a part, in brackets.
        (
            "See Pub. L. No. 104-208, Div. A, Tit. I, Sec. 101(f ) [tit. VI, \u{a7} 658(b)(2)], \
             110 Stat. 3009.",
            "Pub. L. No. 104-208, Div. A, Tit. I, Sec. 101(f ) [tit. VI, \u{a7} 658(b)(2)], \
             110 Stat. 3009",
        ),
    ] {
        assert_eq!(law_ends(text), [law], "{text}");
    }

    let text = "Pub. L. No. 104-7, which took effect in April. See Smith v. Jones, 12 F.3d 45, \
                118 Stat. 831.";
    let laws = law_ends(text);
    assert_eq!(
        laws.first().map(String::as_str),
        Some("Pub. L. No. 104-7"),
        "{laws:?}"
    );
    let case = cases(text);
    assert_eq!(case.len(), 1, "the case between them is read: {case:?}");
    assert_eq!(case[0].reporter.value, "F.3d");
    // Nor does one law reach across another, or past its own page to the next one's.
    let text = "Pub. L. No. 104-7, \u{a7} 2, Pub. L. No. 105-8, \u{a7} 3, 111 Stat. 12.";
    let laws = law_ends(text);
    assert_eq!(
        laws.first().map(String::as_str),
        Some("Pub. L. No. 104-7"),
        "{laws:?}"
    );
    let text = "Pub. L. No. 111-203, 124 Stat. 1376 (2010) ........ 3, 8 \
                Judiciary Act of 1789, ch. 20, 1 Stat. 73.";
    let laws = law_ends(text);
    assert_eq!(
        laws.first().map(String::as_str),
        Some("Pub. L. No. 111-203, 124 Stat. 1376")
    );
}

/// A footnote pulled out of a PDF is its number and its text on a line of their own, so a
/// number opening a line may stand in front of an `Id.` where punctuation would. But a
/// number at the start of a line is more often a count, and `ID` is a word.
#[test]
fn a_footnote_number_opens_an_id_and_a_count_does_not() {
    let ids = |text: &str| {
        scan(text)
            .1
            .citations
            .iter()
            .filter(|c| matches!(c.kind, CiteKind::Id(_)))
            .count()
    };
    assert_eq!(
        ids("See Smith v. Jones, 1 F.3d 2 (1999).\n44 Id. at 260."),
        1
    );
    assert_eq!(
        ids("The officers seized\n3 ID cards and a wallet from the car."),
        0
    );
    assert_eq!(
        ids("The officers seized\n3 Id cards and a wallet from the car."),
        0
    );
}

/// An `Id.` in the places the clause reader does not see as the start of a citation: after
/// a sentence ending at a word it takes for an abbreviation, inside the bracket that opens
/// a citation sentence, after a footnote's call, in a parenthetical that quotes it, and
/// capitalized with a pinpoint where the text lost the period in front of it.
#[test]
fn an_id_is_read_wherever_a_citation_can_stand() {
    let ids = |text: &str| {
        scan(text)
            .1
            .citations
            .iter()
            .filter(|c| matches!(c.kind, CiteKind::Id(_)))
            .count()
    };
    for text in [
        "Scalia described the effects of title II. See id. at 91.",
        "The respondent now resides in Singapore. See ibid. That is wrong.",
        "That is the Fourteenth Amendment. See id. at 1353-54.",
        "It is enforceable. (See id. \u{a7} 7(C)) (acknowledging it).",
        "It may inform consumers. (See id., at pp. 576-577.)",
        "Attacks happen on a weekly basis.4 Id. Incidents range widely.",
        "This \u{201c}moral satisfaction,\u{201d}2 id. at 762, was not enough.",
        "Smith v. Jones, 500 U.S. 1 (1990) (quoting id. at 774).",
        "Plaintiffs allege violations of the DMCA \u{a7}\u{a7} 1201-1203 Id. at \u{b6}\u{b6} 153-179.",
    ] {
        assert_eq!(ids(text), 1, "{text}");
    }
    for text in [
        "He showed it (see ID card) at the door.",
        "In re: Allen, BAP No. ID-13-1107-JuKiKu.",
        "Under \u{a7} 12.42 Id. stuff is listed.",
        "It cost 3 dollars.4 Ids were issued.",
    ] {
        assert_eq!(ids(text), 0, "{text}");
    }
}

/// A number in front of a case name is the name's own unless it is plainly not: a list of
/// pages, a star page, or a footnote's number at the start of a line.
#[test]
fn a_number_in_front_of_a_case_name_is_dropped_only_as_a_page_or_a_footnote() {
    let name = |text: &str| {
        let found = cases(text);
        found[0]
            .name
            .as_ref()
            .map(|n| n.value.clone())
            .unwrap_or_default()
    };
    // Parties whose names begin with a number.
    assert_eq!(
        name("See 84 Lumber Co. v. NLRB, 568 F.3d 1086 (9th Cir. 2009)."),
        "84 Lumber Co. v. NLRB"
    );
    assert_eq!(
        name("See 1-800 Contacts, Inc. v. Lens.com, Inc., 722 F.3d 1229 (10th Cir. 2013)."),
        "1-800 Contacts, Inc. v. Lens.com, Inc."
    );
    assert_eq!(
        name("See 10 Ring Precision, Inc. v. Jones, 722 F.3d 711 (5th Cir. 2013)."),
        "10 Ring Precision, Inc. v. Jones"
    );
    // A footnote's number, which a PDF prints at the start of the note's first line.
    assert_eq!(
        name("as the court held.\n16 Zinermon v. Burch, 494 U.S. 113 (1990)."),
        "Zinermon v. Burch"
    );
    // The same, set out on its own line with the note indented below it.
    assert_eq!(
        name("as the court held.\n\u{2002}1\t\n      White v. White, 293 Neb. 439 (2016)."),
        "White v. White"
    );
    // A table of authorities' page, ending the line before the name, and a range of them.
    assert_eq!(
        name("Morley v. CIA, 508 F.3d 1108 (D.C. Cir. 2007) ........ 29\nEPA v. Mink, 410 U.S. 73 (1973)"),
        "Morley v. CIA"
    );
    assert_eq!(
        cases("Morley v. CIA, 508 F.3d 1108 (D.C. Cir. 2007) ........ 29\nEPA v. Mink, 410 U.S. 73 (1973)")[1]
            .name
            .as_ref()
            .map(|n| n.value.as_str()),
        Some("EPA v. Mink")
    );
    assert_eq!(
        cases("Morley v. CIA, 508 F.3d 1108 (D.C. Cir. 2007) .... 7-8\nEPA v. Mink, 410 U.S. 73 (1973)")[1]
            .name
            .as_ref()
            .map(|n| n.value.as_str()),
        Some("EPA v. Mink")
    );
    // Markup is not a line: emphasis opening on the number leaves it the name's.
    let doc = markdown::parse(
        "See *84 Lumber Co. v. NLRB*, 568 F.3d 1086 (9th Cir. 2009).",
        None,
    );
    let tables = Tables::builtin(System::Us);
    let pats = Patterns::new(&tables);
    let p = Scanner::new(&pats, &tables).scan_document(&doc);
    let c = p.citations[0].as_case().unwrap();
    assert_eq!(c.name.as_ref().unwrap().value, "84 Lumber Co. v. NLRB");
    // The pages of a table of authorities on one line, and a star page.
    assert_eq!(
        name("Cases: 14, 20 Acme Corp. v. Jones, 100 F.3d 9999 (1st Cir. 1996)"),
        "Acme Corp. v. Jones"
    );
    assert_eq!(
        name("So it was. *1147 State v. Madere, 352 So. 2d 666 (La. 1977)."),
        "State v. Madere"
    );
}

#[test]
fn markdown_italics_reach_the_scanner() {
    let doc = markdown::parse("*Roe v. Wade*, 410 U.S. 113 (1973).", None);
    assert_eq!(doc.format, SourceFormat::Markdown);
    let tables = Tables::builtin(System::Us);
    let pats = Patterns::new(&tables);
    let p = Scanner::new(&pats, &tables).scan_document(&doc);
    let c = p.citations[0].as_case().unwrap();
    let n = c.name.as_ref().unwrap();
    assert_eq!(n.value, "Roe v. Wade");
    assert_eq!(doc.blocks[0].emphasis(n.start..n.end), Emphasis::All);
}

/// A label the typeface sets apart is not part of the case name, and the citation starts
/// where the name does — which is what the table of authorities and every rule reading
/// the span see. Without a typeface there is no telling the label from the first word of
/// a party, as in `Citation Oil & Gas Corp. v. Fowler`, so there the name is left whole.
#[test]
fn a_label_set_apart_by_its_typeface_is_not_part_of_the_case_name() {
    let tables = Tables::builtin(System::Us);
    let pats = Patterns::new(&tables);
    let scan_md = |src: &str| {
        let doc = markdown::parse(src, None);
        let p = Scanner::new(&pats, &tables).scan_document(&doc);
        (doc.blocks[0].text.clone(), p.citations)
    };
    let name = |c: &Citation| c.as_case().unwrap().name.as_ref().unwrap().value.clone();

    let (text, cites) =
        scan_md("**Citation** *Commonwealth v. Sinai*, 714 N.E.2d 830 (Mass. App. Ct. 1999).");
    let n = cites[0].as_case().unwrap().name.as_ref().unwrap();
    assert_eq!(n.value, "Commonwealth v. Sinai");
    let at = text.find("Commonwealth").unwrap();
    assert_eq!((n.start, cites[0].start), (at, at));
    // The label is kept beside the citation, and what is in front of the citation ends
    // where the label starts.
    assert_eq!(cites[0].label, Some(0.."Citation".len()));
    assert_eq!(cites[0].lead_end(), 0);

    // A short form loses a label of two words.
    let (text, cites) = scan_md(
        "*Commonwealth v. Sinai*, 714 N.E.2d 830 (Mass. App. Ct. 1999). \
         **Short Cite** *Sinai*, 714 N.E.2d at 832.",
    );
    let short = cites[1].as_case().unwrap();
    assert!(short.short_form);
    assert_eq!(name(&cites[1]), "Sinai");
    assert_eq!(cites[1].start, text.rfind("Sinai").unwrap());
    let label = text.find("Short Cite").unwrap();
    assert_eq!(cites[1].label, Some(label..label + "Short Cite".len()));

    // And one whose party starts with a small letter: what may begin a short form is what
    // may begin a party.
    let (_, cites) = scan_md(
        "*eBay Inc. v. MercExchange, L.L.C.*, 547 U.S. 388 (2006). \
         **Short Cite** *eBay*, 547 U.S. at 391.",
    );
    assert_eq!(name(&cites[1]), "eBay");

    // A roman label may end in a period, which is no sentence end before a capital
    // (`Citation.` reads as an abbreviation), and stays part of the label.
    let (_, cites) =
        scan_md("Citation. *Commonwealth v. Sinai*, 714 N.E.2d 830 (Mass. App. Ct. 1999).");
    assert_eq!(name(&cites[0]), "Commonwealth v. Sinai");
    assert_eq!(cites[0].label, Some(0.."Citation.".len()));

    // A database citation's docket number is roman. It comes off the name before the label
    // test asks whether the rest is italic throughout.
    let (_, cites) =
        scan_md("Citation *Smith v. Jones*, No. 04-1234, 2005 WL 123456 (D. Mass. Jan. 5, 2005).");
    assert!(cites[0].as_case().unwrap().database);
    assert_eq!(name(&cites[0]), "Smith v. Jones");
    assert_eq!(cites[0].label, Some(0.."Citation".len()));

    // A labelled authority after a semicolon is still the next member of the string
    // citation: the semicolon is looked for up to the label, not through it.
    let (_, cites) = scan_md(
        "*Commonwealth v. Zettel*, 706 N.E.2d 1158 (Mass. App. Ct. 1999); \
         Cite *Commonwealth v. Sinai*, 714 N.E.2d 830 (Mass. App. Ct. 1999).",
    );
    assert_eq!(name(&cites[1]), "Commonwealth v. Sinai");
    assert_eq!((cites[1].group, cites[1].position), (cites[0].group, 1));

    let plain = &scan("Citation Commonwealth v. Sinai, 714 N.E.2d 830 (Mass. App. Ct. 1999).")
        .1
        .citations[0];
    assert_eq!(name(plain), "Citation Commonwealth v. Sinai");
    assert_eq!(plain.label, None);
}

/// McGill's behaviour is left as it was: the label test runs only under the American
/// tables.
#[test]
fn a_label_is_left_on_a_canadian_style_of_cause() {
    let src = "**Citation** *R v Oakes*, [1986] 1 SCR 103.";
    let doc = markdown::parse(src, None);
    let tables = Tables::builtin(System::Ca);
    let pats = Patterns::new(&tables);
    let p = Scanner::new(&pats, &tables).scan_document(&doc);
    let n = p.citations[0].as_case().unwrap().name.as_ref().unwrap();
    assert_eq!(n.value, "Citation R v Oakes");
}

#[test]
fn abbreviated_party_names_do_not_split_a_string_citation() {
    // `Atl.` is not in any finite abbreviation list, but treating it as a sentence end
    // truncates the case name and — worse — makes the two authorities look like separate
    // citation sentences, which silently disables the string-citation rules.
    let (_, p) = scan(
        "Ashcroft v. Iqbal, 556 U.S. 662, 663 (2009); Bell Atl. Corp. v. Twombly, 550 U.S. 544, 570 (2007).",
    );
    assert_eq!(p.citations.len(), 2);
    assert_eq!(
        p.citations[1]
            .as_case()
            .unwrap()
            .name
            .as_ref()
            .unwrap()
            .value,
        "Bell Atl. Corp. v. Twombly"
    );
    assert_eq!(p.citations[0].group, p.citations[1].group);
    assert_eq!(p.group_sizes, vec![2]);
}

#[test]
fn a_real_sentence_boundary_still_ends_the_name() {
    for (text, expected) in [
        (
            "The court disagreed. Roe v. Wade, 410 U.S. 113 (1973).",
            "Roe v. Wade",
        ),
        (
            "It was denied in 2005. Roe v. Wade, 410 U.S. 113 (1973).",
            "Roe v. Wade",
        ),
        (
            "The motion was granted. In re Grand Jury, 100 F.3d 9999 (1st Cir. 1996).",
            "In re Grand Jury",
        ),
    ] {
        let c = &cases(text)[0];
        assert_eq!(c.name.as_ref().unwrap().value, expected, "{text}");
    }
}

#[test]
fn a_list_of_subdivisions_is_counted_by_its_first() {
    assert_eq!(super::first_provision("250.2(1)(a), (c)"), "250.2(1)(a)");
    assert_eq!(
        super::first_provision("2000e-5(e), (g)(2)(B)"),
        "2000e-5(e)"
    );
    assert_eq!(super::first_provision("250.2(1)(a)"), "250.2(1)(a)");
    // A list of sections names more than one provision and is kept whole.
    assert_eq!(
        super::first_provision("250.2(1)(a), 250.3"),
        "250.2(1)(a), 250.3"
    );
}

#[test]
fn the_unknown_reporter_split_is_the_patterns_own() {
    // `scanner::unknown_parts` reads the volume, reporter and page of a `case_unknown`
    // match off its text instead of asking the regex for its groups. Every match in the
    // behavioural corpora, and a few shapes chosen for their edges, must split exactly
    // as the groups do.
    let tables = Tables::builtin(System::Us);
    let pats = Patterns::new(&tables);
    let mut texts: Vec<String> = [
        "410 U.S. 113; 12 F. Supp. 2d 194; 5 Cal. App. 4th 1102; 37 T.C.M. (CCH) 1306",
        "7 Fed. Reg. __; 1 Wn. App. 2d 5; 88 Cal.Rptr. 654; 45 So.2d12; 2 Dall.\u{a0}384",
        "12345 F. 2d 1; 3 A & B Rep. 77; 9 N. Y. 2d 729 ; 61 Ohio St.3d 259, 262",
        "100 Harv. L. Rev. 1 (1986); 133 Pac. 303; 6 Atl. 152; 22 Op. Att\u{2019}y Gen. 36",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    for data in [
        include_str!("../../tests/data/corpus.toml"),
        include_str!("../../tests/data/rule_examples.toml"),
        include_str!("../../tests/data/indigo.toml"),
        include_str!("../../tests/data/mcgill.toml"),
    ] {
        texts.push(data.to_string());
    }
    let mut seen = 0;
    for text in &texts {
        for c in pats.case_unknown.captures_iter(text) {
            let whole = c.get(0).unwrap();
            let parts = super::scanner::unknown_parts(whole.as_str())
                .unwrap_or_else(|| panic!("no split for {:?}", whole.as_str()));
            for (part, group) in parts.iter().zip(["vol", "rep", "page"]) {
                let g = c.name(group).unwrap();
                assert_eq!(
                    (
                        part.start() + whole.start(),
                        part.end() + whole.start(),
                        part.as_str()
                    ),
                    (g.start(), g.end(), g.as_str()),
                    "{group} of {:?}",
                    whole.as_str()
                );
            }
            seen += 1;
        }
    }
    assert!(seen > 500, "only {seen} matches compared");
}
