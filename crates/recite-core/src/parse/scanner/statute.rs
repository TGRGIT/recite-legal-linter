//! Codes, statutes and enacted law.

use regex::{Match, Regex};

use super::scanner::{self, Hit, Scanner};
use crate::data;
use crate::parse::{
    self, Citation, CiteKind, CodeKind, Divider, Paren, Publisher, SecondaryCite, SourceKind,
    Spanned, StatuteCite,
};
use crate::source::Block;

impl<'engine> Scanner<'engine> {
    /// An enacted law cited otherwise than as a section of a code: a federal session law
    /// (ALWD 21.6) or a Canadian statute (McGill 2.1). Neither manual's form is checked —
    /// the point is that the law is an authority, so an `Id.`, `ibid` or `supra` after
    /// one has something to refer to and is not reported as dangling.
    pub(super) fn build_enacted_law(
        &self,
        block: &Block,
        hit: &Hit,
        left: usize,
    ) -> Option<Citation> {
        let text = &block.text;
        // `(West, Westlaw through Pub. L. No. 118-1)` dates a compilation; the public law
        // is how far the database is current, not an authority the writer cites.
        let before = text[..hit.start].trim_end();
        if before
            .rsplit(char::is_whitespace)
            .next()
            .is_some_and(|w| w.eq_ignore_ascii_case("through"))
        {
            return None;
        }
        let lo = parse::clause_start(text, hit.start).max(left);
        let caps = self
            .patterns
            .enacted_law
            .captures(&text[hit.start..hit.end]);
        let at = |m: Match| {
            Spanned::new(
                m.as_str().trim().to_string(),
                hit.start + m.start(),
                hit.start + m.start() + m.as_str().trim_end().len(),
            )
        };
        // The series, the volume in front of it and the page or number after it.
        let (periodical, volume, page) = match &caps {
            Some(c) if c.name("publaw").is_some() => {
                (c.name("publaw").map(at), None, c.name("lawno").map(at))
            }
            Some(c) if c.name("stat").is_some() => (
                c.name("stat").map(at),
                c.name("vol").map(at),
                c.name("page").map(at),
            ),
            Some(c) if c.name("series").is_some() => (
                c.name("series").map(at),
                c.name("svol").map(at),
                c.name("spage").map(at),
            ),
            Some(c) if c.name("regnal").is_some() => (
                c.name("regnal").map(at),
                c.name("rvol").map(at),
                c.name("chap").map(at),
            ),
            _ => (None, None, None),
        };
        // A session law with no popular name in front of it is named by its number, which
        // is how the table of authorities lists it: `Pub. L. No. 100-242`. Not a parallel
        // citation running on from the one before, `, 101 Stat. 1815`, which is that law.
        let run_on = scanner::run_on_start(text, lo, hit.start);
        let lead = scanner::lead_words(text, lo, hit.start).or_else(|| {
            // The number alone, not the Statutes at Large page scanned with it.
            let own_end = match &caps {
                Some(c) => c.name("lawno").map_or(hit.end, |m| hit.start + m.end()),
                None => hit.end,
            };
            let own = text[hit.start..own_end].trim_end();
            (run_on.is_none() && !own.is_empty())
                .then(|| Spanned::new(own.to_string(), hit.start, hit.start + own.len()))
        });
        let start = lead
            .as_ref()
            .map(|l| l.start)
            .or(run_on)
            .unwrap_or(hit.start);
        Some(Citation {
            block: block.index,
            start,
            end: hit.end,
            kind: CiteKind::Secondary(SecondaryCite {
                source: SourceKind::SessionLaw,
                lead,
                periodical,
                volume,
                page,
                year: None,
                pincite: None,
            }),
            signal: None,
            group: 0,
            position: 0,
            nested: false,
            label: None,
        })
    }

    pub(super) fn build_statute(&self, block: &Block, hit: &Hit) -> Option<Citation> {
        let text = &block.text;
        let caps = self.patterns.statute.captures(&text[hit.start..hit.end])?;
        let base = hit.start;
        // `WL 27 CFR § 72.21` is a database identifier (25.1(e)), reproduced as the
        // database prints it, not a citation to the code.
        let before = text[..base].trim_end();
        if before.ends_with("WL") || before.ends_with("Westlaw") || before.ends_with("LEXIS") {
            return None;
        }
        let title_m = caps.name("title")?;
        let code_m = caps.name("code")?;
        let num_m = caps.name("num")?;
        let title: u32 = title_m.as_str().parse().ok()?;
        let code_raw = code_m.as_str().trim().to_string();
        let kind = if data::abbreviation_key(&code_raw).starts_with("usc") {
            CodeKind::Usc
        } else if data::abbreviation_key(&code_raw).starts_with("cfr") {
            CodeKind::Cfr
        } else {
            CodeKind::Other
        };
        // The greedy number pattern absorbs the sentence's full stop, and the closing
        // parenthesis of a parenthetical the citation sits in; give both back.
        let mut number = section_number(attached_subdivisions(num_m.as_str())).to_string();
        // `42 U.S.C. § 1983, 15 years after the events` — the comma continuation is part
        // of the sentence, not a list of sections. A real continuation is followed by
        // punctuation or a joining word, never by ordinary prose.
        let mut truncated = false;
        for _ in 0..4 {
            let end = base + num_m.start() + number.len();
            if !next_word_is_prose(text, end, &number) {
                break;
            }
            let Some(cut) = number.rfind(',') else { break };
            number.truncate(cut);
            number = number.trim_end().to_string();
            truncated = true;
        }
        if number.is_empty() {
            return None;
        }
        // A span or a list means the plural section symbol. The continuation may be
        // written with a word ("1983 to 1985"), which the number pattern stops before.
        let tail_start = base + num_m.start() + number.len();
        let tail = parse::window(text, tail_start, 24);
        // If the continuation turned out to be prose, it is not a list of sections; and
        // `§ 1983 and 42 U.S.C. § 1988` continues with a whole new citation, not a section.
        let continues = !truncated
            && section_continuation().is_match(tail)
            && !continuation_is_new_citation().is_match(tail);
        // `§ 101 et seq.` and `§§ 101 et seq.` are both in use; neither is reported.
        let open_ended = et_seq_follows().is_match(tail);
        let multiple =
            names_several_sections(&number) || continues || looks_like_section_span(&number);
        let mut cite_end = base + num_m.start() + number.len();
        // A U.S.C.A. or U.S.C.S. citation names its publisher as a state code does, and
        // in the same two forms the date parenthetical cannot hold: `(West)` with no year,
        // and 21.2(f)'s `(West, Westlaw through Pub. L. No. 118-1)`, which the comma files
        // with the explanatory asides. Read here for the table, and as `publisher` for
        // `code-publisher-comma`: the sentence of 21.2(f) it rests on, which puts one
        // space between the publisher and the year, is about the unofficial printed and
        // online versions of the United States Code — these two.
        //
        // Both read past the rest of the pinpoint. `29 C.F.R. §§ 541.1 to 541.3 (2025)`
        // and `§ 541.1(a) to (c) (2025)` carry their year after the span, and reading from
        // the first number reported `cfr-date-missing` on them.
        let mut open = parse::skip_whitespace(
            text,
            skip_subdivisions(text, skip_pinpoint_tail(text, cite_end)),
        );
        // An executive order is cited to its first page in Title 3 and, under 25.9(c), a
        // comma and a pinpoint may follow, which can go on to the order's own section:
        // `Exec. Order No. 13,132, 3 C.F.R. 206, 209 § 6(a) (2000)`.
        if caps.name("sym").is_none() {
            if let Some(m) = regex!(r"^\u{a7}\s*[0-9][0-9A-Za-z.\-]*(?:\([0-9A-Za-z]+\))*")
                .find(&text[open.min(text.len())..])
            {
                open = parse::skip_whitespace(text, open + m.end());
            }
        }
        let paren_from = if text[open.min(text.len())..].starts_with('(') {
            open
        } else {
            cite_end
        };
        let publisher = self.read_publisher(text, paren_from);
        let headed = publisher
            .as_ref()
            .and_then(|p| headed_publication(text, p, paren_from));
        let unofficial = matches!(data::abbreviation_key(&code_raw).as_str(), "usca" | "uscs");
        let (paren, _court, year, extras, end_after) = self.read_parentheticals(text, paren_from);
        cite_end = end_after;
        // Failing that, whatever was read as the date — `(2018)`, `(Supp. V 2018)` — with
        // everything in front of the year that was read with it. A parenthetical with no
        // year in it is not a date, and McGill's court-only parenthetical is one of those.
        let publication = headed.or_else(|| paren.clone().filter(|_| year.is_some()));
        Some(Citation {
            block: block.index,
            start: base + title_m.start(),
            end: cite_end,
            kind: CiteKind::Statute(StatuteCite {
                kind,
                title: Some(Spanned::new(
                    title,
                    base + title_m.start(),
                    base + title_m.end(),
                )),
                // Neither federal code addresses a section through a chapter, title or
                // article. The `(West 2024)` on a U.S.C.A. citation is read by
                // `read_parentheticals` into `paren` like any other, and into
                // `publication` above for the table.
                divider: None,
                publisher: publisher.filter(|_| unofficial),
                code: Spanned::new(
                    code_raw,
                    base + code_m.start(),
                    base + code_m.start() + code_m.as_str().trim_end().len(),
                ),
                section_symbol: caps.name("sym").map(|m| {
                    Spanned::new(m.as_str().to_string(), base + m.start(), base + m.end())
                }),
                // The federal codes address everything through a section symbol.
                pinpoint_prefix: None,
                act_section: false,
                number: Spanned::new(
                    number.clone(),
                    base + num_m.start(),
                    base + num_m.start() + number.len(),
                ),
                pinpoint_end: skip_pinpoint_tail(text, base + num_m.start() + number.len()),
                multiple,
                open_ended,
                year,
                paren,
                publication,
            }),
            signal: None,
            group: 0,
            position: 0,
            nested: false,
            label: None,
        })
        .map(|mut c| {
            if let CiteKind::Statute(_) = &c.kind {
                let _ = &extras;
            }
            c.end = cite_end;
            c
        })
    }

    /// A citation to a state statutory compilation or a model code.
    ///
    /// ALWD App. 1 for the state codes, Ch. 30 for the model ones. The federal codes go
    /// through [`Scanner::build_statute`] instead, which knows their title numbers; this
    /// one knows the table, and a code name it does not hold never reaches here at all.
    pub(super) fn build_code(&self, block: &Block, hit: &Hit) -> Option<Citation> {
        let text = &block.text;
        let slice = &text[hit.start..hit.end];
        // A hit from `code`, or failing that from `code_act`, the Illinois form.
        let caps = match self
            .patterns
            .code
            .as_ref()
            .and_then(|re| re.captures(slice))
        {
            Some(caps) => caps,
            None => self.patterns.code_act.as_ref()?.captures(slice)?,
        };
        let act_section = caps.name("sym").is_none()
            && caps.name("sym2").is_none()
            && caps.name("pinkw").is_none()
            && caps.name("pinkw2").is_none()
            && caps
                .name("num")
                .or_else(|| caps.name("num2"))
                .or_else(|| caps.name("num3"))
                .is_some_and(|m| m.as_str().contains('/'));
        let base = hit.start;
        // `Westlaw Mass. Gen. Laws ch. 272, § 53` is a database identifier reproduced as
        // the database prints it, not a citation to the code. Same reasoning as
        // `build_statute`'s.
        let before = text[..base].trim_end();
        if before.ends_with("WL") || before.ends_with("Westlaw") || before.ends_with("LEXIS") {
            return None;
        }

        let code_m = caps.name("code")?;
        let code_raw = code_m.as_str().trim().to_string();
        let entry = self.tables.code(&code_raw)?;
        // The three branches of the `code` pattern carry the same parts under different
        // names, because a regex cannot repeat a capture name.
        let sym_m = caps.name("sym").or_else(|| caps.name("sym2"));
        let pinkw_m = caps.name("pinkw").or_else(|| caps.name("pinkw2"));
        let num_any = caps
            .name("num")
            .or_else(|| caps.name("num2"))
            .or_else(|| caps.name("num3"));
        let kind = if entry.is_model() {
            CodeKind::Model
        } else {
            CodeKind::State
        };

        // The leading number is the code's title or chapter only where the table says the
        // code has one. Everywhere else a number in front of the name belongs to the
        // sentence — "the 3 Mass. Gen. Laws provisions" is not title 3 of anything.
        let title_m = caps.name("title").filter(|_| entry.leading_number);
        let title = title_m.and_then(|m| m.as_str().parse::<u32>().ok());
        // A leading number the table did not ask for is not part of the citation, so the
        // citation starts at the name instead.
        let start = match (title_m, title) {
            (Some(m), Some(_)) => base + m.start(),
            _ => base + code_m.start(),
        };

        // A divider the table does not give this code is not a divider. ALWD App. 1 gives
        // Connecticut no chapter element at all, and `Conn. Gen. Stat. ch. 926 § 52-577`
        // drew `code-divider-comma` — a rule whose whole basis is "the fifteen appendix
        // templates that carry both". The pattern accepts `ch.|tit.|art.|pt.` after any
        // name, so the table has to be the one that says which of them is real.
        let divider_ok = if let Some(word) = caps.name("div") {
            let written = word.as_str().trim_end_matches('.').to_lowercase();
            let allowed = entry
                .divider
                .as_deref()
                .map(|d| d.trim_end_matches('.').to_lowercase());
            allowed.as_deref() == Some(written.as_str())
        } else {
            false
        };
        // Likewise the pinpoint prefix. ALWD 30.5(a) gives `r.` to the Model Rules of
        // Professional Conduct and `EC`/`DR` to the Model Code of Professional
        // Responsibility, and to nothing else — but the pattern offered them after any
        // code, and a blanket arm in `rules/statute.rs` then suppressed
        // `section-symbol-missing`, so `Mass. Gen. Laws ch. 272, r. 53 (2026)` reported
        // clean. A prefix the table does not give is read as no pinpoint marker at all,
        // which is what it is: the citation is missing its section symbol.
        let pinkw = pinkw_m.filter(|m| {
            let written = m.as_str().trim();
            entry
                .pinpoints
                .iter()
                .any(|p| p.eq_ignore_ascii_case(written))
        });

        // With the symbol optional, SOMETHING has to mark this as a citation rather than
        // a sentence that mentions a code. A divider or a leading title number does it —
        // both come from the table, so neither can be invented by the text. Without one,
        // `the Model Penal Code has 4 parts` and `Ala. Code was revised in 1975` would
        // parse.
        if sym_m.is_none() && pinkw.is_none() && !act_section {
            let has_divider = divider_ok;
            let has_title = title.is_some();
            if !has_divider && !has_title {
                return None;
            }
        }

        // Eight templates stop at the divider — `Tex. Ins. Code Ann. art. 21.21`, all five
        // Louisiana codes — so for those the ARTICLE is the pinpoint and there is no
        // section. Modelling it as a pinpoint prefix rather than a divider is what makes
        // the rest fall out: the table of authorities prints `art. 21.21` because
        // `statute_citation` already honours a prefix, and `section-symbol-missing` stays
        // quiet because a citation with a prefix is not missing a symbol.
        let terminal = divider_ok && entry.divider_terminal && num_any.is_none();
        let num_m = match (num_any, terminal) {
            (Some(m), _) => m,
            (None, true) => caps.name("divnum")?,
            (None, false) => return None,
        };
        let divider = caps
            .name("div")
            .filter(|_| divider_ok && !terminal)
            .and_then(|word| {
                let number = caps.name("divnum")?;
                Some(Divider {
                    word: Spanned::new(
                        word.as_str().to_string(),
                        base + word.start(),
                        base + word.end(),
                    ),
                    number: Spanned::new(
                        number.as_str().to_string(),
                        base + number.start(),
                        base + number.end(),
                    ),
                    comma: caps
                        .name("divcomma")
                        .map(|m| (base + m.start(), base + m.end())),
                })
            });

        // The greedy number pattern absorbs the sentence's full stop, and the closing
        // parenthesis of a parenthetical the citation sits in; give both back.
        let mut number = section_number(attached_subdivisions(num_m.as_str())).to_string();
        // `Mass. Gen. Laws ch. 272, § 53, which the court read narrowly` — the comma
        // continuation is the sentence, not a list of sections. The same four-round
        // walk back that `build_statute` does, for the same reason.
        let mut truncated = false;
        for _ in 0..4 {
            let end = base + num_m.start() + number.len();
            if !next_word_is_prose(text, end, &number) {
                break;
            }
            let Some(cut) = number.rfind(',') else { break };
            number.truncate(cut);
            number = number.trim_end().to_string();
            truncated = true;
        }
        if number.is_empty() {
            return None;
        }

        let tail_start = base + num_m.start() + number.len();
        let tail = parse::window(text, tail_start, 24);
        let continues = !truncated
            && section_continuation().is_match(tail)
            && !continuation_is_new_citation().is_match(tail);
        let open_ended = et_seq_follows().is_match(tail);
        // A hyphen inside a section number does NOT make it a span here, unless the
        // writer already wrote the plural symbol.
        //
        // State codes hyphenate their section numbers natively — `Conn. Gen. Stat.
        // § 52-577` is one section, `Md. Code Ann., Crim. Law § 3-203` is one section,
        // `Ga. Code Ann. § 16-5-1` is one section. ALWD 12.3 says so itself: it notes
        // that some publications put a hyphen inside a page or section number, and warns
        // that a hyphen used for a span there would confuse the reader. Reading
        // those as spans reported `section-symbol-plural` on correct citations, which is
        // the one kind of mistake a citation linter must not make.
        //
        // `§§ 53-54` is still a span: the writer's own plural symbol says it is, and
        // taking them at their word costs nothing. What is given up is a span written
        // with a single symbol, which now passes in silence.
        let plural_symbol =
            sym_m.is_some_and(|m| m.as_str().chars().filter(|c| *c == '\u{a7}').count() > 1);
        let multiple = names_several_sections(&number)
            || continues
            || (plural_symbol && looks_like_section_span(&number));

        let mut cite_end = base + num_m.start() + number.len();

        // The publisher at the head of the publication parenthetical, read from the
        // document rather than from `read_parentheticals`' answer.
        //
        // That is deliberate and it is the whole point of the rule this feeds.
        // `read_parentheticals` classifies a parenthetical as the court-and-date one only
        // when the text before its year has a court's shape — and `West, ` does not,
        // because of the comma. So `(West 2026)` arrives as `paren` and `(West, 2026)`
        // arrives as an explanatory aside. Keying the publisher off `paren` would have
        // made `code-publisher-comma` blind to exactly the form it exists to report.
        let pinpoint_end;
        let (publisher, headed, open) = {
            // Past any subdivision the writer spaced away from its section:
            // `Model Penal Code § 250.2 (1)(a) (A.L.I. 1962)` carries its publication
            // parenthetical, and the space before `(1)(a)` is `section-subdivision-spacing`'s
            // to report. Reading the FIRST parenthetical as the publisher's would have made
            // `model-code-parenthetical` fire as well, on a citation that has one.
            // Past the rest of the pinpoint as well as any subdivision. `cite_end` is the
            // end of the FIRST section number, and a citation may carry more after it:
            // `§§ 2-201 to 2-210` and `§ 250.2 et seq.` both continue, and `build_code`
            // has just recognised each of them as `continues` / `open_ended`. Starting
            // the scan at the first number left the publication parenthetical invisible
            // behind them, so `model-code-parenthetical` fired on citations that carry
            // one and `code-publisher-comma` went blind on every spanned citation.
            //
            // And past the subdivisions ALWD 30.3(a) puts after the section: its pinpoint
            // goes on from the section to a subsection, a comment or an illustration.
            // `Model Penal Code § 210.3 cmt. 5 (A.L.I. 1980)` and, under 30.5(a), `Model
            // Rules of Pro. Conduct r. 1.6 cmt. 3 (A.B.A. 1983)` drew
            // `model-code-parenthetical`, an error, because the scan for the parenthetical
            // stopped at `cmt.`.
            let after_pinpoint = skip_subdivisions(text, skip_pinpoint_tail(text, cite_end));
            let after_designators = skip_designators(text, after_pinpoint);
            // Recorded only where a designator was read: what `skip_subdivisions` steps
            // over may be the sentence's own (`§ 250.2(1)(a), (c) and (d) of which`).
            pinpoint_end = if after_designators > after_pinpoint {
                after_designators
            } else {
                skip_pinpoint_tail(text, cite_end)
            };
            let open = parse::skip_whitespace(text, after_designators);
            let publisher = self.read_publisher(text, open);
            let headed = publisher
                .as_ref()
                .and_then(|p| headed_publication(text, p, open));
            (publisher, headed, open)
        };

        // The date is read from the same place, where a parenthetical opens there:
        // `Colo. Rev. Stat. §§ 13-21-111 to -115 (2024)` has its year after the span.
        let paren_from = if text[open.min(text.len())..].starts_with('(') {
            open
        } else {
            cite_end
        };
        let (paren, _court, year, _extras, end_after) = self.read_parentheticals(text, paren_from);
        cite_end = end_after;
        // The parenthetical the publisher heads, where there is one, is the publication
        // parenthetical, and it is the same one the rules read: `model-code-parenthetical`
        // is satisfied by it and `code-publisher-comma` looks inside it. Failing that, the
        // one read as a date: `Mass. Gen. Laws ch. 272, § 53 (2026)`.
        let publication = headed.or_else(|| paren.clone().filter(|_| year.is_some()));

        Some(Citation {
            block: block.index,
            start,
            end: cite_end,
            kind: CiteKind::Statute(StatuteCite {
                kind,
                title: title.map(|t| {
                    let m = title_m.expect("title parsed only where the group matched");
                    Spanned::new(t, base + m.start(), base + m.end())
                }),
                code: Spanned::new(
                    code_raw,
                    base + code_m.start(),
                    base + code_m.start() + code_m.as_str().trim_end().len(),
                ),
                divider,
                section_symbol: sym_m.map(|m| {
                    Spanned::new(m.as_str().to_string(), base + m.start(), base + m.end())
                }),
                pinpoint_prefix: pinkw
                    .or_else(|| caps.name("div").filter(|_| terminal))
                    .map(|m| {
                        Spanned::new(
                            m.as_str().trim_end().to_string(),
                            base + m.start(),
                            base + m.start() + m.as_str().trim_end().len(),
                        )
                    }),
                act_section,
                number: Spanned::new(
                    number.clone(),
                    base + num_m.start(),
                    base + num_m.start() + number.len(),
                ),
                pinpoint_end,
                multiple,
                open_ended,
                year,
                paren,
                publisher,
                publication,
            }),
            signal: None,
            group: 0,
            position: 0,
            nested: false,
            label: None,
        })
    }
}

impl Scanner<'_> {
    /// The publisher at the head of the parenthetical opening at `open`, if one does.
    fn read_publisher(&self, text: &str, open: usize) -> Option<Publisher> {
        let pc = self
            .patterns
            .publisher
            .captures(&text[open.min(text.len())..])?;
        let name = pc.name("name")?;
        // `(West)` with nothing after the publisher has no separator at all, so the group
        // is optional and its span collapses to the name's end.
        let sep = pc.name("sep");
        Some(Publisher {
            name: Spanned::new(
                name.as_str().to_string(),
                open + name.start(),
                open + name.end(),
            ),
            separator: sep.map_or(String::new(), |m| m.as_str().to_string()),
            separator_span: sep.map_or((open + name.end(), open + name.end()), |m| {
                (open + m.start(), open + m.end())
            }),
        })
    }
}

/// The whole of the parenthetical at `open` that `publisher` heads, without its
/// parentheses: the publication parenthetical, for the table of authorities.
///
/// Read apart from `read_parentheticals` because `(West, Westlaw through 2025)` is not a
/// court and a date, so that files it with the explanatory asides, and because in `U.C.C.
/// §§ 2-201 to 2-210 (A.L.I. ...)` it lies past the first section number, which is where
/// `read_parentheticals` starts.
///
/// Only where the name is a word of its own. The publisher pattern has no boundary after
/// the name, so `(Western Massachusetts practice)` opens with `West` and `(Westlaw through
/// 2025)` does too; neither is headed by a publisher, and taking them for publication
/// parentheticals listed an explanatory aside in the table of authorities as if it were
/// the publication. The boundary is asked for here and not in the pattern, because the
/// rules read `publisher` as well, and nothing they report is meant to move with the table.
fn headed_publication(text: &str, publisher: &Publisher, open: usize) -> Option<Spanned<String>> {
    if !ends_a_word(text, publisher.name.end) {
        return None;
    }
    let Paren { inner, .. } = parse::read_paren(text, open)?;
    Some(Spanned::new(
        text[inner.clone()].to_string(),
        inner.start,
        inner.end,
    ))
}

/// Is the next word after `pos`, the end of `number`, ordinary prose rather than a
/// continuation of a citation?
///
/// After a list item that is a bare subdivision, ANY word is. A list of subdivisions goes
/// on with a comma, a joining word or the publication parenthetical, never with a word,
/// so in `Model Penal Code § 250.2(1)(a), (A) Purpose and (B) Knowledge` the `(A)` labels
/// the sentence's own enumeration and is no part of the section. Asking for lower case
/// there, as after a section number, let `Purpose` through and the number became
/// `250.2(1)(a), (A)`.
fn next_word_is_prose(text: &str, pos: usize, number: &str) -> bool {
    const JOINERS: &[&str] = &["and", "to", "through", "et", "or", "seq."];
    let rest = parse::window(text, pos, 24);
    if !rest.starts_with(char::is_whitespace) {
        return false;
    }
    let word = rest.split_whitespace().next().unwrap_or("");
    if JOINERS.contains(&word) {
        return false;
    }
    let after_subdivision = number
        .rsplit_once(',')
        .is_some_and(|(_, item)| item.trim_start().starts_with('('));
    if after_subdivision {
        return word.starts_with(char::is_alphabetic);
    }
    word.len() >= 2 && word.chars().all(|c| c.is_ascii_lowercase())
}

/// Does a hyphen inside a section number separate two sections, or is it part of one?
///
/// `1981-1983` is a span; `240.10b-5` is a single rule of the securities regulations.
/// Both sides must be purely numeric, and the second must not be smaller than the first.
///
/// An en dash is a span whenever the right-hand side does not start lower than the
/// left, whatever else stands either side of it: `2000e–2000e-17`, `80a-1–80a-64` and
/// `13-21-111–13-21-115` are spans, and so is an elided `21.10–.40`, which 13.2(a)
/// permits and which a test of the two sides for bare digits read as a single section. But
/// the United States Reports sets a section's own hyphen as an en dash, so `2000e–2` and
/// `78u–4` are each one section: their right-hand sides start lower than their left.
///
/// And where hyphens alone join two hyphenated numbers of the same shape, `13-1101-13-1105`,
/// the middle hyphen is the span: 12.3 warns against the form, but it names two sections.
fn looks_like_section_span(number: &str) -> bool {
    let section_shaped =
        |s: &str| s.starts_with(|c: char| c.is_ascii_digit()) && !s.contains(char::is_whitespace);
    // The elided right-hand side 13.2(a) permits: `.40` after `21.10`, `-1105` after
    // `13-1101`.
    let elided =
        |s: &str| s.starts_with(['.', '-']) && s[1..].starts_with(|c: char| c.is_ascii_digit());
    if let Some((i, c)) = number
        .char_indices()
        .find(|(_, c)| matches!(c, '\u{2013}' | '\u{2014}'))
    {
        let (lhs, rhs) = (&number[..i], &number[i + c.len_utf8()..]);
        let lead = |s: &str| {
            let digits = s.find(|c: char| !c.is_ascii_digit()).unwrap_or(s.len());
            s[..digits].parse::<u64>().ok()
        };
        let ascending = matches!((lead(lhs), lead(rhs)), (Some(a), Some(b)) if b >= a);
        return section_shaped(lhs) && ((section_shaped(rhs) && ascending) || elided(rhs));
    }
    // `893.54-.55`: a hyphen before an elided decimal is a span as well.
    if let Some((lhs, rhs)) = number.split_once("-.") {
        return section_shaped(lhs) && rhs.starts_with(|c: char| c.is_ascii_digit());
    }
    let hyphens: Vec<usize> = number.match_indices('-').map(|(i, _)| i).collect();
    if hyphens.len() >= 3 && hyphens.len() % 2 == 1 {
        let mid = hyphens[hyphens.len() / 2];
        let (lhs, rhs) = (&number[..mid], &number[mid + 1..]);
        // The same title or chapter on both sides: `13-1101` and `13-1105`.
        fn head(s: &str) -> Option<&str> {
            s.rsplit_once('-').map(|(h, _)| h)
        }
        if section_shaped(lhs) && section_shaped(rhs) && head(lhs) == head(rhs) {
            return true;
        }
    }
    let Some((lhs, rhs)) = number.split_once('-') else {
        return false;
    };
    // A section number may end in a letter: 15 U.S.C. §§ 1692-1692p is a span.
    fn strip(s: &str) -> &str {
        s.trim_end_matches(|c: char| c.is_ascii_alphabetic())
    }
    let (lhs, rhs) = (strip(lhs), strip(rhs));
    let numeric = |s: &str| !s.is_empty() && s.chars().all(|c| c.is_ascii_digit() || c == '.');
    if !numeric(lhs) || !numeric(rhs) {
        return false;
    }
    // A subdivided section number carries its own hyphen: 26 C.F.R. § 1.401-1 is one
    // section, not sections 1.401 to 1. A span between subdivided sections has the same
    // shape on both sides — 1.401-1.403 — so the tell is a decimal on one side only.
    if lhs.contains('.') != rhs.contains('.') {
        return false;
    }
    let head = |s: &str| s.split('.').next().unwrap_or("").parse::<u64>().ok();
    match (head(lhs), head(rhs)) {
        (Some(a), Some(b)) => b >= a,
        _ => false,
    }
}

/// Whether the contents of a parenthetical are a section's own subdivision.
///
/// The question a citation ending in `(...)` always raises, because every kind of
/// parenthetical wears the same brackets. `§ 107 (a)` has a subdivision spaced away from
/// its section; `§ 572 (West)`, `§ 1983 (2018)` and `§ 53 (West 2026)` have a publisher,
/// a year and both, and all three are correct.
///
/// A subdivision is small and it is not capitalised the way a name is: digits, lower-case
/// letters, a single capital, or upper-case Roman numerals. `West` is four letters and
/// looked like one under a rule that asked only for length and alphanumerics — the Indigo
/// Book's own `5 U.S.C.A. § 572 (West)`, which it prints as correct, was reported.
pub(crate) fn is_subdivision(inner: &str) -> bool {
    if inner.is_empty() || inner.len() > 4 || !inner.chars().all(|c| c.is_ascii_alphanumeric()) {
        return false;
    }
    let all = |f: fn(&char) -> bool| inner.chars().all(|c| f(&c));
    // `(1)`, `(12)`, `(103)`. Four digits is a year; no code subdivides that far.
    if all(|c| c.is_ascii_digit()) {
        return inner.len() <= 3;
    }
    // `(a)`, `(iv)`, `(viii)`, `(a1)` — lower case, possibly with digits after it.
    if inner.starts_with(|c: char| c.is_ascii_lowercase())
        && all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
    {
        return true;
    }
    // `(A)`, `(B)` — a single capital, and upper-case Roman numerals.
    inner.len() == 1 && inner.starts_with(|c: char| c.is_ascii_uppercase())
        || all(|c| matches!(c, 'I' | 'V' | 'X'))
}

/// Whether a word ends at `at`: the characters either side of it are not both letters or
/// digits. `West` ends one in `(West 2026)` and `(West, Westlaw through 2025)`, and not
/// in `(Western Massachusetts practice)`.
fn ends_a_word(text: &str, at: usize) -> bool {
    let word = |c: Option<char>| c.is_some_and(char::is_alphanumeric);
    !(word(text[..at].chars().next_back()) && word(text[at..].chars().next()))
}

/// Past any run of subdivisions following `from`, whether or not the writer closed them
/// up to the section number.
///
/// And past a span or a list of them, once a subdivision has been read: ALWD 13.2(c)
/// spans subdivisions of one section, `§ 2000e-5(e)–(g)` and `¶ 42(b) to (d)`, and 13.3(b)
/// lists them, `§ 1332(a), (c), (d)`. The section number holds only what is closed up to
/// it and joined by commas, so `§ 250.2 (1)(a), (c) (A.L.I. 1962)` and
/// `§ 250.2(1)(a) to (c) (A.L.I. 1962)` both left the rest of the pinpoint between the
/// number and the publication parenthetical, and `model-code-parenthetical` asked for
/// the parenthetical they give. `and` and `&` are stepped over as well: whatever the
/// manual makes of them, the parenthetical after them is still the citation's.
fn skip_subdivisions(text: &str, from: usize) -> usize {
    let mut at = from;
    for _ in 0..8 {
        let at_end = at.min(text.len());
        let open = match subdivision_joiner().find(&text[at_end..]) {
            // Only from a subdivision: after a bare section the comma is the sentence's.
            Some(m) if text[..at_end].ends_with(')') => at_end + m.end() - 1,
            _ => parse::skip_whitespace(text, at),
        };
        if open >= text.len() || text.as_bytes()[open] != b'(' {
            break;
        }
        let Some(close) = text[open..].find(')') else {
            break;
        };
        if !is_subdivision(&text[open + 1..open + close]) {
            break;
        }
        at = open + close + 1;
    }
    at
}

/// What joins one subdivision to the next in a list or a span, up to and including the
/// parenthesis that opens the next: `, (`, `, and (`, ` to (`, ` & (`, `–(`.
fn subdivision_joiner() -> &'static Regex {
    regex!(r"^\s*(?:,\s*(?:and\s+|&\s*)?|(?:and|to|through)\s+|&\s*|[-\u{2013}]\s*)\(")
}

/// `et seq.` after a section number, and the misspelt `et. seq.` — "et" is a whole
/// word, not an abbreviation, but the writer who puts a period after it still means
/// "and the following", and 13.2(b) reports the idiom, not its spelling.
fn et_seq_follows() -> &'static Regex {
    regex!(r"^\s*,?\s*et\.?\s+seq\.?")
}

/// A continuation whose number is the title of another code citation.
fn continuation_is_new_citation() -> &'static Regex {
    regex!(
        r"^\s*(?:,|and|&|to|through|\u{2013}|-)\s*[0-9]{1,3}\s+(?:U\.?\s?S\.?\s?C|C\.?\s?F\.?\s?R)"
    )
}

/// Text that continues a section citation after the first number, e.g. `" to 1985"`.
///
/// After `to` the concluding number may be elided, under ALWD 12.3 — `Ariz. Rev. Stat.
/// Ann. §§ 13-1101 to -1105 (2025)` — and under 13.2(a), which lets a writer drop the
/// digits or letters the two numbers share before a punctuation mark, `¶¶ 21.10–.40`.
/// Asking for a digit straight after `to` read `§§ 13-21-111 to -115` as one section and
/// told the writer to drop a §.
fn section_continuation() -> &'static Regex {
    regex!(r"^\s*(?:(?:,|and|&|\u{2013}|-)\s*[0-9]|(?:to|through)\s*[-.]?[0-9])")
}

/// A section number as the greedy number pattern matched it, less what belongs to the
/// sentence around it: a trailing full stop or comma, and a closing parenthesis that
/// closes nothing the number opened.
///
/// The pattern admits parentheses because subsections are written with them —
/// `§ 78j(b)`, `§ 1983(a)(1)` — so `(citing 42 U.S.C. § 1983)` handed the citation its
/// parenthetical's `)`, and the table of authorities listed `42 U.S.C. § 1983)` as an
/// authority apart from `42 U.S.C. § 1983`.
/// Past a section-number continuation and an `et seq.` following `from`.
///
/// `to 2-210`, `and 2-210`, `- 2-210`, `et seq.` — the shapes `section_continuation` and
/// `et_seq_follows` recognise, whose END this needs and they do not report.
fn skip_pinpoint_tail(text: &str, from: usize) -> usize {
    let mut at = from;
    for _ in 0..4 {
        let rest = &text[at.min(text.len())..];
        let trimmed = rest.trim_start();
        let gap = rest.len() - trimmed.len();
        let word = ["to", "and", "through", "&", "-", "\u{2013}"]
            .iter()
            .find(|w| trimmed.starts_with(**w));
        match word {
            Some(w) => {
                let after = trimmed[w.len()..].trim_start();
                let taken = after
                    .chars()
                    .take_while(|c| c.is_ascii_alphanumeric() || *c == '.' || *c == '-')
                    .count();
                // Less the sentence's full stop: no section number ends in one.
                let digits = after[..taken].trim_end_matches(['.', '-']).len();
                // `to -103` and `to .55`, the elided concluding numbers of 12.3 and 13.2(a).
                let elided = matches!(*w, "to" | "through")
                    && after.starts_with(['-', '.'])
                    && after[1..].starts_with(|c: char| c.is_ascii_digit());
                if digits == 0 || !(elided || after.starts_with(|c: char| c.is_ascii_digit())) {
                    break;
                }
                at += gap + w.len() + (trimmed[w.len()..].len() - after.len()) + digits;
            }
            None => match ["et seq.", "et. seq."]
                .iter()
                .find(|w| trimmed.starts_with(**w))
            {
                Some(w) => at += gap + w.len(),
                None => break,
            },
        }
    }
    at
}

/// Past the Appendix 3(C) subdivisions that follow a section or rule, `from` the end of
/// it: `cmt. 1`, `cmt. n.2`, `cmt. background`, `illus. 1`, `note 2`, `n.4`, `hist. n.`,
/// `app. A`, and a page within one of them, `cmt. 1, at 3`. Where none follows, `from`.
///
/// ALWD 30.3(a): the pinpoint after the title names the section and may go on to a
/// subsection, a comment or an illustration, each abbreviated by Appendix 3(C). 30.5(a)
/// adds `cmt.` for the Model Rules and `note` for the Model Code of Professional
/// Responsibility.
fn skip_designators(text: &str, from: usize) -> usize {
    let mut at = from;
    for _ in 0..4 {
        match subdivision_designator().find(&text[at.min(text.len())..]) {
            Some(m) => at += m.end(),
            None => break,
        }
    }
    at
}

/// One Appendix 3(C) subdivision and what it numbers, with any span or list of them:
/// `cmt. 4`, `cmts. 1–2`, `illus. 1 & 3`, `introductory cmt.`. A page within the
/// subdivision follows a comma, `, at 3`; nothing else does.
fn subdivision_designator() -> &'static Regex {
    regex!(
        r"^(?:\s+(?:introductory\s+cmt\.|cmts?\.(?:\s*n\.\s*[0-9]+|\s+(?:[0-9]+[A-Za-z]?|[a-z]\b|background\b))?|illus\.\s*[0-9]+|nn?\.\s*[0-9]+|notes?\s+[0-9]+|hist\.\s+nn?\.(?:\s*[0-9]+)?|app\.\s+[0-9A-Z]+\b|paras?\.\s*[0-9]+)|\s*,\s+at\s+[0-9]+)(?:\s*(?:[-\u{2013}]|,|&|and|to)\s*(?:[0-9]+[A-Za-z]?|[a-z])\b)*"
    )
}

fn section_number(raw: &str) -> &str {
    let mut number = raw;
    loop {
        let trimmed = number.trim_end().trim_end_matches(['.', ',', ';', ':']);
        let unbalanced =
            trimmed.ends_with(')') && trimmed.matches(')').count() > trimmed.matches('(').count();
        if unbalanced {
            number = &trimmed[..trimmed.len() - 1];
        } else {
            return trimmed;
        }
    }
}

/// A section number as the pattern matched it, less a list of subdivisions that follows
/// no subdivision of its own.
///
/// ALWD 13.3(b)'s list is of subdivisions WITHIN one section, so the item before it
/// carries one of its own: `§ 1332(a), (c), (d)`. A bare section and a comma before a
/// parenthesis — `Model Penal Code § 250.2, (1) the actor` — is the sentence's own
/// enumeration, which the pattern cannot tell apart because it cannot look behind.
///
/// And the `)` before the comma has to be the subdivision's. The number pattern admits
/// parentheses, so it also takes in the one that closes a parenthetical the citation sits
/// in, and the sentence's enumeration may carry on after that: in `(see 42 U.S.C.
/// § 1983(a)), (b) its history`, `1983(a))` ends in a parenthesis that the number never
/// opened. Read as a list, the number became `1983(a)), (b` once [`section_number`] gave
/// back the last `)` — in the table of authorities and in every message that names it.
fn attached_subdivisions(raw: &str) -> &str {
    for (comma, _) in raw.match_indices(',') {
        let before = raw[..comma].trim_end();
        let closes_own =
            before.ends_with(')') && before.matches('(').count() == before.matches(')').count();
        if opens_subdivision(raw, comma) && !closes_own {
            return before;
        }
    }
    raw
}

/// Whether the comma at `comma` in a section number opens a list item that is a bare
/// subdivision, `(c)`, rather than another section number. The one test the three readings
/// of such a list share: [`attached_subdivisions`], [`first_provision`] and
/// [`names_several_sections`].
fn opens_subdivision(number: &str, comma: usize) -> bool {
    number[comma + 1..].trim_start().starts_with('(')
}

/// The provision a section number names first: `250.2(1)(a)` of `250.2(1)(a), (c)`.
///
/// A list of subdivisions within one section (ALWD 13.3(b)) is counted as a reference by
/// its first item, which is all the scanner read of it before it read the list. The rules key a reference by it. So
/// `Model Penal Code § 250.2(1)(a), (c) (A.L.I. 1962)` followed later by
/// `Model Penal Code § 250.2(1)(a)` is a full citation and then a short one, and the
/// short one is not asked for the parenthetical the full one gives — which a key made of
/// the whole list would do, since the two numbers differ. A list of sections alone,
/// `250.2(1)(a), 250.3`, is kept whole, as before.
pub(crate) fn first_provision(number: &str) -> &str {
    number
        .match_indices(',')
        .find(|&(comma, _)| opens_subdivision(number, comma))
        .map_or(number, |(comma, _)| number[..comma].trim_end())
}

/// Whether a section number names more than one section: whether a comma in it stands
/// before another NUMBER.
///
/// `250.2(1)(a), 250.3` names two sections and takes `§§`. `250.2(1)(a), (c)` names
/// one, and ALWD 13.3(b) gives scattered subdivisions within one section the single
/// symbol — `§ 1332(a), (c), (d)`. Asking only whether the number held a comma would
/// report `section-symbol-plural` on the form 13.3(b) prescribes.
///
/// A comma closed up between a digit and three more digits is the section's own:
/// Nebraska numbers its sections `60-6,196` and `81-8,209`. A list puts "commas and
/// spaces" between its sections (13.3(a)), so `1981, 1983` is still two of them.
fn names_several_sections(number: &str) -> bool {
    number.match_indices(',').any(|(i, _)| {
        let item = &number[i + 1..];
        let internal = number[..i].ends_with(|c: char| c.is_ascii_digit())
            && item.len() >= 3
            && item.as_bytes()[..3].iter().all(u8::is_ascii_digit)
            && !item[3..].starts_with(|c: char| c.is_ascii_digit());
        !internal && item.trim_start().starts_with(|c: char| c.is_ascii_digit())
    })
}
