//! Furniture: the running headers, footers and page numbers a document repeats.

use std::collections::HashMap;

use crate::content::Page;
use crate::thresholds::MARGIN_BAND;

/// Drop running headers, footers and page numbers.
///
/// The test is repetition rather than position: a line at the top or bottom of a page
/// whose shape — its text with every digit masked — recurs across most of the document
/// is furniture, whatever it happens to say. That is what removes `Case 1:24-cv-00817
/// Document 42 Filed 03/11/25 Page 7 of 31` without knowing anything about court stamps.
pub(crate) fn drop_furniture(pages: &mut [Page]) {
    let count = pages.len();
    let mut seen: HashMap<String, usize> = HashMap::new();
    for page in pages.iter() {
        for i in edges(page) {
            *seen.entry(shape(&page.lines[i].text())).or_default() += 1;
        }
    }

    for page in pages.iter_mut() {
        let drop: Vec<usize> = edges(page)
            .into_iter()
            .filter(|&i| {
                let text = page.lines[i].text();
                is_page_number(&text)
                    || (count >= 2 && seen.get(&shape(&text)).copied().unwrap_or(0) * 2 > count)
            })
            .collect();
        for i in drop.into_iter().rev() {
            page.lines.remove(i);
        }
    }
}

/// The lines furniture could be: the first and last two on the page, and only those
/// sitting out in the margin. The margin is the point — the last line of a footnote can
/// perfectly well be `(2010).`, and read as a page number if position is not consulted.
fn edges(page: &Page) -> Vec<usize> {
    let n = page.lines.len();
    let mut out: Vec<usize> = (0..n.min(2)).collect();
    out.extend(n.saturating_sub(2).max(out.len())..n);
    out.retain(|&i| {
        let y = page.lines[i].y;
        y < MARGIN_BAND * page.height || y > (1.0 - MARGIN_BAND) * page.height
    });
    out
}

fn shape(text: &str) -> String {
    let mut out = String::new();
    let mut space = false;
    for ch in text.trim().chars() {
        if ch.is_whitespace() {
            space = !out.is_empty();
        } else {
            if space {
                out.push(' ');
                space = false;
            }
            out.push(if ch.is_ascii_digit() { '#' } else { ch });
        }
    }
    out
}

/// `12`, `- 12 -`, `Page 12`, `iv`.
fn is_page_number(text: &str) -> bool {
    let t = text
        .trim()
        .trim_matches(['-', '\u{2013}', '\u{2014}', '[', ']', '(', ')', '.'])
        .trim();
    let t = t.strip_prefix("Page").unwrap_or(t).trim();
    !t.is_empty()
        && t.len() <= 12
        && (t.chars().all(|c| c.is_ascii_digit()) || t.chars().all(|c| "ivxlcIVXLC".contains(c)))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Only what a page number looks like. Whether a line that looks like one *is* one
    /// is a question about where it sits, which `edges` answers and
    /// `a_year_on_the_last_line_survives` exercises.
    #[test]
    fn page_numbers_look_like_page_numbers() {
        assert!(is_page_number("12"));
        assert!(is_page_number(" - 12 - "));
        assert!(is_page_number("Page 12"));
        assert!(is_page_number("iv"));
        assert!(!is_page_number(""));
        assert!(!is_page_number("See Holland v. Florida"));
        assert!(!is_page_number("Page 12 of 31"));
    }

    #[test]
    fn a_shape_is_the_line_with_its_numbers_masked() {
        assert_eq!(
            shape("  Case 1:24-cv-00817   Page 7 of 31 "),
            "Case #:##-cv-##### Page # of ##"
        );
    }
}
