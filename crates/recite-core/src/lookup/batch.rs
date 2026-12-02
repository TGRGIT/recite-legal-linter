//! Batching: writing the request the API's text mode takes, and reading its answer
//! back onto the citations that were asked about.

use std::collections::BTreeMap;
use std::mem;

use serde::Deserialize;

use super::cite_key::CiteKey;
use super::cluster::{Cluster, ParallelCite, SITE};
use super::endpoint;
use super::verdict::Verdict;
use crate::error::{ReciteError, Result};

/// How many citations go in one request. The API documents a ceiling of 250 per
/// request; staying under it leaves room for the text to carry them all.
pub const MAX_CITATIONS_PER_REQUEST: usize = 200;

/// How large the `text` field may be. The API documents 64,000 characters and blocks
/// anything larger, so batches are also cut by length.
const MAX_TEXT_CHARS: usize = 50_000;

// ---------------------------------------------------------------------------
// Batching
// ---------------------------------------------------------------------------

/// Split the keys into requests small enough for the API's own limits.
#[must_use]
pub fn batch<'a>(keys: &[&'a CiteKey]) -> Vec<Vec<&'a CiteKey>> {
    batch_of(keys, MAX_CITATIONS_PER_REQUEST)
}

/// [`batch`], for a host that wants smaller requests than the API's own ceiling.
///
/// recite sends [`MAX_CITATIONS_PER_REQUEST`] at a time and sleeps when the throttle
/// answers, which is a bargain only a program running unattended can strike. A host
/// that cannot sleep — a browser, with somebody watching — does better to keep each
/// request inside the per-minute citation budget, so that no single request can exceed
/// it and a throttle becomes something to report rather than something to wait out.
#[must_use]
pub fn batch_of<'a>(keys: &[&'a CiteKey], max_citations: usize) -> Vec<Vec<&'a CiteKey>> {
    let max_citations = max_citations.max(1);
    let mut out = Vec::new();
    let mut current: Vec<&CiteKey> = Vec::new();
    let mut chars = 0usize;
    for key in keys {
        let len = key.to_string().chars().count() + BATCH_SEPARATOR.chars().count();
        if !current.is_empty() && (current.len() >= max_citations || chars + len > MAX_TEXT_CHARS) {
            out.push(mem::take(&mut current));
            chars = 0;
        }
        current.push(key);
        chars += len;
    }
    if !current.is_empty() {
        out.push(current);
    }
    out
}

/// What follows each citation in a batch's text: a blank line, so that every citation is a
/// paragraph of its own.
///
/// The blank line is load-bearing. CourtListener runs eyecite over this text, and eyecite
/// reads two citations to the SAME reporter on adjacent lines as one citation with a
/// parallel reference: given `"410 U.S. 113\n505 U.S. 833\n"` it returns a single
/// citation and drops the second. The keys arrive from a `BTreeSet` ordered by volume,
/// then reporter, then page, so same-reporter neighbours are the normal case in a brief,
/// not a corner case. Every citation eyecite swallows comes back in no item, and
/// [`parse_batch`] then reports it as a reporter the database does not carry — a wrong
/// finding on a citation that is perfectly good. A blank line between citations cannot be
/// read as a parallel or string-cite separator, and restores one answer per citation.
pub const BATCH_SEPARATOR: &str = "\n\n";

/// The text sent for one batch, and the character range each citation occupies in it.
///
/// One citation per paragraph, so that an answer's `start_index` identifies which
/// citation it belongs to without having to match strings the server may have normalised.
/// Each citation is written as `volume reporter page` and followed by
/// [`BATCH_SEPARATOR`]. The ranges count characters rather than bytes, as `start_index`
/// does, and are what [`parse_batch`] takes back with the answer.
#[must_use]
pub fn render_batch(keys: &[&CiteKey]) -> (String, Vec<(usize, usize)>) {
    let mut text = String::new();
    let mut spans = Vec::with_capacity(keys.len());
    for key in keys {
        let start = text.chars().count();
        let rendered = key.to_string();
        text.push_str(&rendered);
        spans.push((start, start + rendered.chars().count()));
        text.push_str(BATCH_SEPARATOR);
    }
    (text, spans)
}

// ---------------------------------------------------------------------------
// Response parsing
// ---------------------------------------------------------------------------

#[derive(Debug, Deserialize)]
pub(super) struct Item {
    #[serde(default)]
    citation: String,
    #[serde(default)]
    normalized_citations: Vec<String>,
    #[serde(default)]
    start_index: usize,
    #[serde(default)]
    status: u16,
    #[serde(default)]
    error_message: String,
    #[serde(default)]
    clusters: Vec<RawCluster>,
}

#[derive(Debug, Deserialize)]
struct RawCluster {
    #[serde(default)]
    case_name: String,
    #[serde(default)]
    case_name_full: String,
    #[serde(default)]
    case_name_short: String,
    #[serde(default)]
    date_filed: String,
    #[serde(default)]
    date_filed_is_approximate: bool,
    #[serde(default)]
    absolute_url: String,
    #[serde(default)]
    citations: Vec<RawCitation>,
}

#[derive(Debug, Deserialize)]
struct RawCitation {
    #[serde(default)]
    volume: String,
    #[serde(default)]
    reporter: String,
    #[serde(default)]
    page: String,
}

impl RawCluster {
    fn into_cluster(self) -> Cluster {
        // An opinion may carry any one of the three name fields; prefer the one a
        // reader would recognise.
        let name = [&self.case_name, &self.case_name_full, &self.case_name_short]
            .into_iter()
            .find(|n| !n.trim().is_empty())
            .cloned()
            .unwrap_or_default();
        let url = match self.absolute_url.trim() {
            "" => String::new(),
            u if u.starts_with('/') => format!("{SITE}{u}"),
            // Only CourtListener's own site is linked: a server that answers with
            // somewhere else must not have that address printed as if it were a record,
            // and the page puts it in an `href`. So it must *begin* with the site —
            // scheme, host and a slash — and hold nothing a browser would read as a
            // different host; reading the host out of it is how that went wrong.
            u if !endpoint::ambiguous(u)
                && u.get(..SITE.len() + 1)
                    .is_some_and(|head| head.eq_ignore_ascii_case(&format!("{SITE}/"))) =>
            {
                u.to_string()
            }
            _ => String::new(),
        };
        Cluster {
            case_name: sanitise(&name),
            date_filed: sanitise(&self.date_filed),
            date_is_approximate: self.date_filed_is_approximate,
            url: sanitise(&url),
            citations: self
                .citations
                .into_iter()
                .filter(|c| {
                    !c.volume.trim().is_empty()
                        && !c.reporter.trim().is_empty()
                        && !c.page.trim().is_empty()
                })
                .map(|c| ParallelCite {
                    volume: sanitise(&c.volume),
                    reporter: sanitise(&c.reporter),
                    page: sanitise(&c.page),
                })
                .collect(),
        }
    }
}

/// Strip control characters from text the server chose.
///
/// It reaches a terminal, a GitHub annotation and a JSON report; an escape sequence or a
/// newline in a case name would rewrite the line around it.
pub(super) fn sanitise(s: &str) -> String {
    let cleaned: String = s
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    let cleaned = cleaned.trim();
    if cleaned.chars().count() > 300 {
        cleaned.chars().take(299).collect::<String>() + "\u{2026}"
    } else {
        cleaned.to_string()
    }
}

/// Map one batch's answers back onto the keys that were sent.
///
/// A citation the parser did not recognise at all comes back in no item; the reporter is
/// one CourtListener does not carry, which is exactly what `lookup-reporter-unknown`
/// reports.
///
/// `keys` and `spans` are what [`render_batch`] was given and gave back for the batch.
/// `status` is the HTTP status of the response, which only an error message reads.
///
/// # Errors
///
/// When `body` is not a JSON array of citation objects — an error page, say, or a
/// throttle's message — and when the answer for one of `keys` carries a status other than
/// 200, 300, 400 or 404: a 429 from the citation throttle, or one the API does not document.
pub fn parse_batch(
    status: u16,
    body: &str,
    keys: &[&CiteKey],
    spans: &[(usize, usize)],
) -> Result<BTreeMap<CiteKey, Verdict>> {
    let items: Vec<Item> = match serde_json::from_str(body) {
        Ok(items) => items,
        Err(_) => {
            return Err(ReciteError::Lookup(format!(
                "unexpected answer from CourtListener (HTTP {status}): {}",
                excerpt(body)
            )))
        }
    };
    let mut out = BTreeMap::new();
    for item in items {
        let Some(key) = locate_key(&item, keys, spans) else {
            // An answer that matches nothing that was sent. Ignoring it is right: the
            // alternative is attributing a verdict to the wrong citation.
            continue;
        };
        let clusters: Vec<Cluster> = item
            .clusters
            .into_iter()
            .map(RawCluster::into_cluster)
            .collect();
        let verdict = match item.status {
            200 => Verdict::Found(clusters.into_iter().next()),
            404 => Verdict::NotFound,
            300 => Verdict::Ambiguous(clusters),
            400 => Verdict::ReporterUnknown(sanitise(&item.error_message)),
            429 => {
                return Err(ReciteError::Lookup(format!(
                    "rate limited while checking {key}: {}",
                    if item.error_message.is_empty() {
                        "too many citations".to_string()
                    } else {
                        sanitise(&item.error_message)
                    }
                )))
            }
            other => {
                return Err(ReciteError::Lookup(format!(
                    "CourtListener returned status {other} for {key}: {}",
                    if item.error_message.is_empty() {
                        "no explanation given".to_string()
                    } else {
                        sanitise(&item.error_message)
                    }
                )))
            }
        };
        out.insert(key.clone(), verdict);
    }
    // Anything the parser passed over is a reporter it does not carry.
    for key in keys {
        out.entry((*key).clone())
            .or_insert_with(|| Verdict::ReporterUnknown(String::new()));
    }
    Ok(out)
}

/// Which sent citation an answer belongs to: by its position in the text that was sent,
/// falling back to the citation string when the server reports no usable offset.
pub(super) fn locate_key<'a>(
    item: &Item,
    keys: &[&'a CiteKey],
    spans: &[(usize, usize)],
) -> Option<&'a CiteKey> {
    for (i, (start, end)) in spans.iter().enumerate() {
        if item.start_index >= *start && item.start_index < *end {
            return keys.get(i).copied();
        }
    }
    let matches = |a: &str, b: &str| squash(a) == squash(b);
    keys.iter().copied().find(|k| {
        let rendered = k.to_string();
        matches(&item.citation, &rendered)
            || item
                .normalized_citations
                .iter()
                .any(|n| matches(n, &rendered))
    })
}

/// Compare citations without being defeated by spacing.
fn squash(s: &str) -> String {
    s.chars()
        .filter(|c| !c.is_whitespace())
        .flat_map(|c| c.to_lowercase())
        .collect()
}

/// A server's body as one line of at most 200 characters, for an error message.
///
/// Control characters are folded into the whitespace before anything is cut, as
/// [`sanitise`] would fold them. The cut used to come first and only the short branch was
/// sanitised, so past 200 characters an escape sequence the server wrote — a terminal
/// hyperlink, a screen clear — went out in the message untouched.
pub(super) fn excerpt(s: &str) -> String {
    let one_line = s
        .split(|c: char| c.is_whitespace() || c.is_control())
        .filter(|w| !w.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    if one_line.chars().count() > 200 {
        one_line.chars().take(199).collect::<String>() + "\u{2026}"
    } else if one_line.is_empty() {
        "empty body".to_string()
    } else {
        one_line
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key() -> CiteKey {
        CiteKey::new(410, "U.S.", 113)
    }

    fn one(body: &str, k: &CiteKey) -> Result<Verdict> {
        let keys = [k];
        let (_, spans) = render_batch(&keys);
        let mut m = parse_batch(200, body, &keys, &spans)?;
        Ok(m.remove(k).expect("a verdict for the only key"))
    }

    #[test]
    fn a_host_may_ask_for_smaller_requests_than_the_api_allows() {
        let keys: Vec<CiteKey> = (1..=70u32).map(|v| CiteKey::new(v, "U.S.", 1)).collect();
        let refs: Vec<&CiteKey> = keys.iter().collect();
        assert_eq!(batch(&refs).len(), 1, "the API would take all seventy");
        let split = batch_of(&refs, 60);
        assert_eq!(split.iter().map(Vec::len).collect::<Vec<_>>(), [60, 10]);
        // Every key travels, once, in order.
        let flat: Vec<&CiteKey> = split.concat();
        assert_eq!(flat, refs);
        // A degenerate limit must not loop forever or lose anything.
        assert_eq!(batch_of(&refs, 0).len(), 70);
    }

    #[test]
    fn parallel_citations_survive_a_lookup() {
        let body = r#"[{"citation":"410 U.S. 113","start_index":0,"status":200,
            "clusters":[{"case_name":"Roe v. Wade","date_filed":"1973-01-22",
            "citations":[{"volume":"410","reporter":"U.S.","page":"113","type":1},
                         {"volume":"93","reporter":"S. Ct.","page":"705","type":1},
                         {"volume":"","reporter":"U.S.","page":"9"}]}]}]"#;
        let Verdict::Found(Some(c)) = one(body, &key()).unwrap() else {
            panic!("expected one cluster");
        };
        // The third is dropped on the way in: a citation missing a part is not one.
        assert_eq!(c.citations.len(), 2);
        assert_eq!(c.citations[1].to_string(), "93 S. Ct. 705");
    }

    #[test]
    fn found_with_one_cluster() {
        let body = r#"[{"citation":"410 U.S. 113","normalized_citations":["410 U.S. 113"],
            "start_index":0,"end_index":12,"status":200,"error_message":"",
            "clusters":[{"id":108713,"case_name":"Roe v. Wade","date_filed":"1973-01-22",
            "absolute_url":"/opinion/108713/roe-v-wade/","extra":true}]}]"#;
        let Verdict::Found(Some(c)) = one(body, &key()).unwrap() else {
            panic!("expected one cluster");
        };
        assert_eq!(c.case_name, "Roe v. Wade");
        assert_eq!(c.year(), Some(1973));
        assert_eq!(
            c.url,
            "https://www.courtlistener.com/opinion/108713/roe-v-wade/"
        );
        assert_eq!(
            c.describe(),
            "Roe v. Wade, decided 1973-01-22: https://www.courtlistener.com/opinion/108713/roe-v-wade/"
        );
    }

    #[test]
    fn the_other_statuses() {
        let nf = r#"[{"citation":"410 U.S. 999","start_index":0,"status":404,"error_message":"Citation not found","clusters":[]}]"#;
        assert_eq!(one(nf, &key()).unwrap(), Verdict::NotFound);
        let amb = r#"[{"start_index":0,"status":300,"clusters":[{"case_name":"A v. B","date_filed":"1996-01-01"},{"case_name":"C v. D"}]}]"#;
        match one(amb, &key()).unwrap() {
            Verdict::Ambiguous(cs) => {
                assert_eq!(cs.len(), 2);
                assert_eq!(cs[1].year(), None);
                assert_eq!(cs[1].describe(), "C v. D");
            }
            other => panic!("{other:?}"),
        }
        let rep =
            r#"[{"start_index":0,"status":400,"error_message":"Zzz. is not a reporter we know"}]"#;
        assert_eq!(
            one(rep, &key()).unwrap(),
            Verdict::ReporterUnknown("Zzz. is not a reporter we know".into())
        );
        // A citation the parser skipped entirely is a reporter it does not carry.
        assert_eq!(
            one("[]", &key()).unwrap(),
            Verdict::ReporterUnknown(String::new())
        );
        let found_empty = r#"[{"start_index":0,"status":200,"clusters":[]}]"#;
        assert_eq!(one(found_empty, &key()).unwrap(), Verdict::Found(None));
    }

    #[test]
    fn an_approximate_date_is_not_stated_as_a_year() {
        let body = r#"[{"start_index":0,"status":200,"clusters":[{"case_name":"Old v. Case",
            "date_filed":"1875-01-01","date_filed_is_approximate":true}]}]"#;
        let Verdict::Found(Some(c)) = one(body, &key()).unwrap() else {
            panic!()
        };
        assert!(c.date_is_approximate);
        assert_eq!(c.year(), None, "an estimate must not contradict the author");
        assert!(c.describe().contains("(approximate)"), "{}", c.describe());
    }

    #[test]
    fn a_cluster_may_name_itself_in_any_of_three_fields() {
        let body = r#"[{"start_index":0,"status":200,"clusters":[{"case_name":"",
            "case_name_full":"Roe et al. v. Wade, District Attorney","date_filed":"1973-01-22"}]}]"#;
        let Verdict::Found(Some(c)) = one(body, &key()).unwrap() else {
            panic!()
        };
        assert_eq!(c.case_name, "Roe et al. v. Wade, District Attorney");
    }

    #[test]
    fn server_text_cannot_rewrite_the_terminal() {
        let body = "[{\"start_index\":0,\"status\":200,\"clusters\":[{\"case_name\":\"A\\u001b[31mv.\\nB\",\"date_filed\":\"2000-01-01\",\"absolute_url\":\"https://evil.example/x\"}]}]";
        let Verdict::Found(Some(c)) = one(body, &key()).unwrap() else {
            panic!()
        };
        assert!(!c.case_name.contains('\u{1b}'), "{:?}", c.case_name);
        assert!(!c.case_name.contains('\n'), "{:?}", c.case_name);
        assert_eq!(c.url, "", "an off-site link is not printed as a record");
    }

    #[test]
    fn only_a_link_that_begins_with_the_site_is_kept() {
        let link = |url: &str| {
            let body = format!(
                r#"[{{"start_index":0,"status":200,"clusters":[{{"case_name":"A v. B","date_filed":"2000-01-01","absolute_url":{}}}]}}]"#,
                serde_json::to_string(url).unwrap()
            );
            let Verdict::Found(Some(c)) = one(&body, &key()).unwrap() else {
                panic!("{body}")
            };
            c.url
        };
        assert_eq!(
            link("/opinion/1/a/"),
            "https://www.courtlistener.com/opinion/1/a/"
        );
        assert_eq!(
            link("https://www.courtlistener.com/opinion/1/a/"),
            "https://www.courtlistener.com/opinion/1/a/"
        );
        // Each of these reads as CourtListener to a split on `@` or a prefix check that
        // stops at the host, and goes somewhere else in a browser — or is simply not it.
        for off_site in [
            "https://evil.example\\@www.courtlistener.com/opinion/1/a/",
            "https://www.courtlistener.com\\@evil.example/opinion/1/a/",
            "https://www.courtlistener.com@evil.example/opinion/1/a/",
            "https://www.courtlistener.com.evil.example/opinion/1/a/",
            "https://www.courtlistener.com:8443/opinion/1/a/",
            "http://www.courtlistener.com/opinion/1/a/",
            "https://www.courtlistener.com/opinion/\t1/",
            "javascript:alert(1)",
        ] {
            assert_eq!(link(off_site), "", "{off_site:?}");
        }
    }

    #[test]
    fn failures_are_errors_that_name_the_citation() {
        let e = one("<html>Server Error</html>", &key()).unwrap_err();
        assert!(
            e.to_string().contains("HTTP 200") || e.to_string().contains("unexpected"),
            "{e}"
        );
        let e = one(
            r#"[{"start_index":0,"status":429,"error_message":"slow down"}]"#,
            &key(),
        )
        .unwrap_err();
        assert!(e.to_string().contains("rate limited"), "{e}");
        let e = one(r#"[{"start_index":0,"status":418}]"#, &key()).unwrap_err();
        assert!(e.to_string().contains("418"), "{e}");
    }

    #[test]
    fn batches_map_answers_back_to_the_right_citation() {
        let a = CiteKey::new(410, "U.S.", 113);
        let b = CiteKey::new(400, "F.3d", 100);
        let c = CiteKey::new(100, "F.3d", 1);
        let keys = [&a, &b, &c];
        let (text, spans) = render_batch(&keys);
        assert_eq!(text, "410 U.S. 113\n\n400 F.3d 100\n\n100 F.3d 1\n\n");
        // Deliberately out of order, with the middle one missing.
        let body = format!(
            r#"[{{"citation":"100 F.3d 1","start_index":{},"status":404,"clusters":[]}},
                {{"citation":"410 U.S. 113","start_index":{},"status":200,"clusters":[{{"case_name":"Roe v. Wade","date_filed":"1973-01-22"}}]}}]"#,
            spans[2].0, spans[0].0
        );
        let out = parse_batch(200, &body, &keys, &spans).unwrap();
        assert!(matches!(out[&a], Verdict::Found(Some(_))));
        assert_eq!(out[&c], Verdict::NotFound);
        assert_eq!(out[&b], Verdict::ReporterUnknown(String::new()));
    }

    /// Two citations to the same reporter must not sit on adjacent lines.
    ///
    /// CourtListener runs eyecite over the text this function writes, and eyecite reads
    /// `"410 U.S. 113\n505 U.S. 833"` as ONE citation with a parallel reference — the
    /// second is dropped, comes back in no item, and `parse_batch` then calls it a
    /// reporter the database does not carry. Verified against eyecite directly: three
    /// U.S. Reports citations one per line yield two citations; the same three separated
    /// by blank lines yield three. The keys arrive ordered by volume, then reporter, then
    /// page, so same-reporter neighbours are the ordinary case.
    #[test]
    fn citations_are_separated_by_a_blank_line() {
        let a = CiteKey::new(410, "U.S.", 113);
        let b = CiteKey::new(505, "U.S.", 833);
        let keys = [&a, &b];
        let (text, spans) = render_batch(&keys);
        assert_eq!(text, "410 U.S. 113\n\n505 U.S. 833\n\n");
        assert!(
            !text.contains("113\n505"),
            "same-reporter citations on adjacent lines merge in eyecite: {text:?}"
        );
        // The spans still point at the citations themselves, in characters.
        assert_eq!(&text[spans[0].0..spans[0].1], "410 U.S. 113");
        assert_eq!(&text[spans[1].0..spans[1].1], "505 U.S. 833");
    }

    /// The `lookup_session` fuzz target's crash, minimised: an answer that is not JSON,
    /// 201 characters of it, NULs and all. The error quotes the body, and quoted it raw
    /// once it was longer than the 200 characters an excerpt keeps.
    #[test]
    fn an_unreadable_answer_is_quoted_without_its_control_characters() {
        let body = "[{\"citation\":\u{fffd}\u{fffd}\u{fffd}\u{fffd}\u{fffd}\u{fffd}\u{fffd}\u{fffd}\"147\"}]}]}]ge\":14\u{fffd}\u{fffd}\u{0}\u{0}\u{0}\u{8}]}]}] \"14\u{fffd}\u{fffd}\u{fffd}\u{0}\u{0}\u{0}\u{0}\u{0}14\u{fffd}\u{fffd}\u{fffd}\u{0}\u{0}\u{0}\u{0}\u{0}e\"\u{1}\u{0}\u{0}\u{0}\u{0}\u{fffd}\u{fffd}\u{0}\u{0}\u{0}\u{0}\u{0}] \"14\u{fffd}\u{fffd}\u{fffd}\u{0}\u{0}\u{0}\u{0}\u{0}14\u{fffd}\u{fffd}\u{fffd}\u{0}\u{0}\u{0}\u{0}\u{0}\u{fffd}\u{0}\u{0}\u{0}\u{0}\u{0}\u{0}\u{1}}]}]ge\"\u{1}\u{0}\u{0}\u{0}\u{0}\u{0}\u{0}\u{8}]}]}] \"14\u{fffd}\u{fffd}\u{fffd}\u{0}\u{0}\u{0}\u{0}\u{0}14\u{fffd}\u{fffd}\u{fffd}\u{0}\u{0}\u{0}\u{0}\u{0}e\"\u{1}\u{0}\u{0}\u{0}\u{0}\u{fffd}\u{fffd}\u{0}\u{0}\u{0}\u{0}\u{0}] \"14\u{fffd}\u{fffd}\u{fffd}\u{0}\u{0}\u{0}\u{0}\u{0}14\u{fffd}\u{fffd}\u{fffd}\u{0}\u{0}\u{0}\u{0}\u{0}\u{fffd}\u{0}\u{0}\u{0}\u{0}\u{0}";
        assert_eq!(body.chars().count(), 201, "the case is a body past the cut");
        let err = one(body, &CiteKey::new(1, "U.S.", 1))
            .expect_err("not JSON")
            .to_string();
        assert!(err.contains("unexpected answer"), "{err}");
        assert!(
            !err.chars().any(char::is_control),
            "a control character reached the message: {err:?}"
        );
    }

    #[test]
    fn a_batch_is_cut_to_the_apis_limits() {
        let keys: Vec<CiteKey> = (0..450).map(|i| CiteKey::new(i, "F.3d", i + 1)).collect();
        let refs: Vec<&CiteKey> = keys.iter().collect();
        let batches = batch(&refs);
        assert_eq!(batches.len(), 3);
        assert!(batches.iter().all(|b| b.len() <= MAX_CITATIONS_PER_REQUEST));
        assert_eq!(batches.iter().map(|b| b.len()).sum::<usize>(), 450);
    }
}
