//! Rule identifiers.
//!
//! Every string a rule implementation can emit is declared here as a constant, so
//! that a typo is a compile error rather than a diagnostic nobody can configure.
//! `ids::ALL` is cross-checked against the embedded catalog by a unit test.

macro_rules! rule_ids {
    ($($(#[$m:meta])* $konst:ident => $s:literal),* $(,)?) => {
        $($(#[$m])* pub const $konst: &str = $s;)*
        /// Every rule id, in catalog order.
        pub const ALL: &[&str] = &[$($s),*];
    };
}

rule_ids! {
    /// Unrecognised reporter abbreviation
    REPORTER_UNKNOWN => "reporter-unknown",
    /// Reporter abbreviation spaced incorrectly
    REPORTER_SPACING => "reporter-spacing",
    /// Reporter named by a spelling that is not the citation form
    REPORTER_NONSTANDARD_NAME => "reporter-nonstandard-name",
    /// Reporter abbreviation carries a period the table does not
    REPORTER_ABBREVIATION_FORM => "reporter-abbreviation-form",
    /// Reporter series ordinal written incorrectly
    REPORTER_ORDINAL_FORM => "reporter-ordinal-form",
    /// Reporter series inconsistent with the year of decision
    REPORTER_SERIES_YEAR => "reporter-series-year",
    /// Decision predates the reporter series
    REPORTER_YEAR_BEFORE_SERIES => "reporter-year-before-series",
    /// Volume number beyond the end of a closed reporter series
    REPORTER_SERIES_VOLUME => "reporter-series-volume",
    /// Court cannot publish in the cited reporter
    REPORTER_COURT_MISMATCH => "reporter-court-mismatch",
    /// Supreme Court case not cited to United States Reports
    REPORTER_PREFER_OFFICIAL => "reporter-prefer-official",
    /// U.S. Reports volume inconsistent with the year of decision
    REPORTER_VOLUME_YEAR_ANCHOR => "reporter-volume-year-anchor",
    /// An early U.S. Reports volume cited without its nominative reporter
    NOMINATIVE_REPORTER_MISSING => "nominative-reporter-missing",
    /// The nominative reporter parenthetical does not match the U.S. Reports volume
    NOMINATIVE_REPORTER_MISMATCH => "nominative-reporter-mismatch",
    /// "v." written incorrectly
    CASE_NAME_VERSUS => "case-name-versus",
    /// Full citation without a case name
    CASE_NAME_MISSING => "case-name-missing",
    /// Case name is not italicised
    CASE_NAME_NOT_ITALIC => "case-name-not-italic",
    /// "et al." in a case name
    CASE_NAME_ET_AL => "case-name-et-al",
    /// Word in the case name should be abbreviated
    CASE_NAME_ABBREVIATION => "case-name-abbreviation",
    /// Non-standard abbreviation used in a case name
    CASE_NAME_ABBREVIATION_FORM => "case-name-abbreviation-form",
    /// Local government party name abbreviated
    CASE_NAME_LOCAL_GOVERNMENT => "case-name-local-government",
    /// The United States, as a party, written "U.S." or "United States of America"
    CASE_NAME_UNITED_STATES => "case-name-united-states",
    /// "The" kept as the first word of a party's name
    CASE_NAME_LEADING_THE => "case-name-leading-the",
    /// A surname suffix such as Jr. kept in a party's name
    CASE_NAME_SURNAME_SUFFIX => "case-name-surname-suffix",
    /// The comma after a case name is italicised
    CASE_NAME_COMMA_ITALIC => "case-name-comma-italic",
    /// A case name ending in a period that closes no abbreviation
    CASE_NAME_STRAY_PERIOD => "case-name-stray-period",
    /// Pincite precedes the first page of the opinion
    PINCITE_BEFORE_FIRST_PAGE => "pincite-before-first-page",
    /// Page range runs backwards
    PINCITE_INVERTED_RANGE => "pincite-inverted-range",
    /// Repetitious digits not dropped from a page span
    PAGE_RANGE_ABBREVIATED => "page-range-abbreviated",
    /// Too many repetitious digits dropped from a page span
    PAGE_RANGE_OVER_ELIDED => "page-range-over-elided",
    /// Page span joined by an em dash
    PAGE_SPAN_EM_DASH => "page-span-em-dash",
    /// Consecutive pages listed instead of written as a span
    CONSECUTIVE_PAGES_LISTED => "consecutive-pages-listed",
    /// Short-form citation missing "at"
    PINCITE_MISSING_AT => "pincite-missing-at",
    /// "at" used in a full citation
    PINCITE_AT_IN_FULL_CITE => "pincite-at-in-full-cite",
    /// Short-form case citation keeps the initial page
    SHORTFORM_INITIAL_PAGE => "shortform-initial-page",
    /// Quotation cited without a pinpoint page
    PINCITE_MISSING_FOR_QUOTATION => "pincite-missing-for-quotation",
    /// Star pages written wrongly, or asterisks kept where the reporter has real pages
    PINCITE_STAR_PAGE => "pincite-star-page",
    /// "p." or "pp." before a pinpoint page
    PINCITE_PAGE_ABBREVIATION => "pincite-page-abbreviation",
    /// Court omitted from the parenthetical
    COURT_PARENTHETICAL_MISSING => "court-parenthetical-missing",
    /// Court named although the reporter already identifies it
    COURT_PARENTHETICAL_REDUNDANT => "court-parenthetical-redundant",
    /// Court named although the reporter already identifies it (not a Supreme Court reporter)
    COURT_PARENTHETICAL_UNNECESSARY => "court-parenthetical-unnecessary",
    /// Unrecognised court abbreviation
    COURT_UNKNOWN => "court-unknown",
    /// Court abbreviation punctuated or spaced incorrectly
    COURT_ABBREVIATION_FORM => "court-abbreviation-form",
    /// Year of decision missing
    DATE_MISSING => "date-missing",
    /// Year of decision is in the future
    DATE_FUTURE => "date-future",
    /// Year of decision is implausible
    DATE_IMPLAUSIBLE => "date-implausible",
    /// Exact date on a reported case, or a year alone on a database citation
    DATE_FORM => "date-form",
    /// Year repeated on a case whose subsequent history is from the same year
    HISTORY_SAME_YEAR => "history-same-year",
    /// Subsequent history dated before the decision, or prior history dated after it
    HISTORY_YEAR_ORDER => "history-year-order",
    /// History attributed to a court that does not review the cited one
    HISTORY_COURT_MISMATCH => "history-court-mismatch",
    /// "Id." with no preceding authority
    ID_NO_ANTECEDENT => "id-no-antecedent",
    /// "Id." after a citation to more than one authority
    ID_AFTER_STRING_CITE => "id-after-string-cite",
    /// "Id." separated from its antecedent
    ID_STALE => "id-stale",
    /// "Id." written incorrectly
    ID_FORM => "id-form",
    /// "Id." is not italicised
    ID_NOT_ITALIC => "id-not-italic",
    /// "supra" with no earlier full citation
    SUPRA_NO_ANTECEDENT => "supra-no-antecedent",
    /// "supra" used for a case, statute, or constitution
    SUPRA_FOR_CASE => "supra-for-case",
    /// "supra" is not italicised
    SUPRA_NOT_ITALIC => "supra-not-italic",
    /// Short-form case citation used before the full citation
    SHORTFORM_BEFORE_FULL => "shortform-before-full",
    /// Short-form case citation with no matching full citation
    SHORTFORM_UNKNOWN_ANTECEDENT => "shortform-unknown-antecedent",
    /// Unrecognised introductory signal
    SIGNAL_UNKNOWN => "signal-unknown",
    /// Introductory signal is not italicised
    SIGNAL_NOT_ITALIC => "signal-not-italic",
    /// Signal punctuated incorrectly
    SIGNAL_PUNCTUATION => "signal-punctuation",
    /// Signals out of order in a string citation
    SIGNAL_ORDER => "signal-order",
    /// Authorities out of order within a signal
    STRING_CITE_ORDER => "string-cite-order",
    /// Section symbol omitted
    SECTION_SYMBOL_MISSING => "section-symbol-missing",
    /// No space after the section symbol
    SECTION_SYMBOL_SPACING => "section-symbol-spacing",
    /// Wrong number of section symbols
    SECTION_SYMBOL_PLURAL => "section-symbol-plural",
    /// United States Code title does not exist
    USC_TITLE_INVALID => "usc-title-invalid",
    /// Date parenthetical on a current U.S.C. citation
    USC_DATE_PARENTHETICAL => "usc-date-parenthetical",
    /// Code of Federal Regulations title does not exist
    CFR_TITLE_INVALID => "cfr-title-invalid",
    /// Code abbreviation punctuated incorrectly
    CODE_ABBREVIATION_FORM => "code-abbreviation-form",
    /// "and" or an ampersand between non-consecutive pages
    NONCONSECUTIVE_PAGES_CONJUNCTION => "nonconsecutive-pages-conjunction",
    /// "et seq." used instead of the actual span
    SECTION_ET_SEQ => "section-et-seq",
    /// "at" before a section or paragraph symbol
    SECTION_AT_BEFORE_SYMBOL => "section-at-before-symbol",
    /// A space between a section number and its own subdivision
    SECTION_SUBDIVISION_SPACING => "section-subdivision-spacing",
    /// No comma between a code's chapter, title or article and its section
    CODE_DIVIDER_COMMA => "code-divider-comma",
    /// A comma between the publisher and the year of a statute's publication parenthetical
    CODE_PUBLISHER_COMMA => "code-publisher-comma",
    /// A model code cited without its publication parenthetical
    MODEL_CODE_PARENTHETICAL => "model-code-parenthetical",
    /// An unofficial statutory compilation cited where the jurisdiction has an official one
    CODE_PREFER_OFFICIAL => "code-prefer-official",
    /// Quotation of fifty or more words must be blocked
    QUOTATION_BLOCK_REQUIRED => "quotation-block-required",
    /// Ellipsis written without spaced periods
    ELLIPSIS_FORM => "ellipsis-form",
    /// Internet source without a date parenthetical
    URL_MISSING_DATE => "url-missing-date",
    /// A citation sentence that does not end with a period
    CITATION_SENTENCE_PERIOD => "citation-sentence-period",
    /// Unbalanced parentheses or brackets in a citation
    CITATION_UNBALANCED_PARENS => "citation-unbalanced-parens",
    /// Doubled punctuation inside a citation
    DOUBLE_PUNCTUATION => "double-punctuation",
    /// A Canadian reporter's year bracketed the wrong way
    YEAR_BRACKET_FORM => "year-bracket-form",
    /// The comma after a style of cause on the wrong side of the bracketed year
    YEAR_BRACKET_COMMA => "year-bracket-comma",
    /// A section symbol where the manual writes "s"
    STATUTE_SECTION_SYMBOL => "statute-section-symbol",
    /// A C.F.R. citation with no year
    CFR_DATE_MISSING => "cfr-date-missing",
    /// No opinion at this citation in CourtListener
    LOOKUP_NOT_FOUND => "lookup-not-found",
    /// Citation matches more than one opinion in CourtListener
    LOOKUP_AMBIGUOUS => "lookup-ambiguous",
    /// Reporter not carried by CourtListener
    LOOKUP_REPORTER_UNKNOWN => "lookup-reporter-unknown",
    /// Year of decision differs from CourtListener's record
    LOOKUP_YEAR_MISMATCH => "lookup-year-mismatch",
    /// Case name differs from CourtListener's record
    LOOKUP_CASE_NAME_MISMATCH => "lookup-case-name-mismatch",
    /// Authority is persuasive, not mandatory, in the forum
    AUTHORITY_PERSUASIVE => "authority-persuasive",
}

#[cfg(test)]
mod tests {
    use crate::catalog::Catalog;
    use std::collections::BTreeSet;

    #[test]
    fn ids_match_catalog_exactly() {
        let catalog: BTreeSet<&str> = Catalog::get().ids().collect();
        let declared: BTreeSet<&str> = super::ALL.iter().copied().collect();
        let missing: Vec<_> = catalog.difference(&declared).collect();
        let extra: Vec<_> = declared.difference(&catalog).collect();
        assert!(
            missing.is_empty(),
            "catalog rules with no id constant: {missing:?}"
        );
        assert!(
            extra.is_empty(),
            "id constants with no catalog entry: {extra:?}"
        );
    }

    #[test]
    fn ids_are_unique() {
        let mut seen = BTreeSet::new();
        for id in super::ALL {
            assert!(seen.insert(*id), "duplicate rule id constant: {id}");
        }
    }
}
