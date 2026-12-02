//! Columns, which this reader does not separate but does notice.

use crate::content::{Line, Page};
use crate::thresholds::{
    COLUMN_ALIGN, COLUMN_LINES, COLUMN_MIN_CHARS, COLUMN_MIN_LINES, GUTTER_GAP,
};

/// Is this page set in more than one column?
///
/// Nothing here separates them, and that is the point of asking. `into_lines` collects
/// runs by baseline, and two columns share every baseline, so a two-column page comes
/// back as lines read straight across the gutter: half a sentence from the left column
/// and then half of a different one from the right. Every paragraph built out of those
/// is wrong, and wrong in the worst way available — the report that follows is fluent,
/// confident and about a document nobody wrote. The same principle that makes a scanned
/// page say so rather than come back clean applies, so the pages are counted and the
/// reader is told.
///
/// The signal is the second column's left edge and not the width of the gap. A left
/// column whose line ends short of its measure leaves a gap that begins anywhere, but
/// the right column begins flush on every line of the page. Ragged-right or justified,
/// that edge is the one thing a column of type is guaranteed to have.
///
/// What this cannot see is columns that do not share a baseline grid — a figure pushing
/// one of them down the page, say. Their lines never meet, so no line has a gutter in
/// it, and the interleaving they produce is as silent as it ever was.
pub(crate) fn is_columned(page: &Page) -> bool {
    if page.lines.len() < COLUMN_MIN_LINES {
        return false;
    }
    let wanted = (COLUMN_LINES * page.lines.len() as f64).ceil() as usize;
    let edges: Vec<Vec<f64>> = page.lines.iter().map(gutter_edges).collect();

    // Every candidate edge is tried as the gutter rather than an average taken over
    // them: a page with one column of type and one stray tab stop has two answers, and
    // only one of them is the column.
    edges.iter().flatten().any(|&x| {
        edges
            .iter()
            .filter(|line| line.iter().any(|&e| (e - x).abs() <= COLUMN_ALIGN))
            .count()
            >= wanted
    })
}

/// Where a line's later columns begin: the left edge of the text after any gap wide
/// enough to be a gutter, with a substantial run of text on both sides of it.
///
/// The spaces `space_out` put in are not text and are skipped, which is what leaves the
/// gutter visible as a gap at all — it was bridged by one of them on the way here.
fn gutter_edges(line: &Line) -> Vec<f64> {
    let size = line.size.max(1.0);
    let ink: Vec<(f64, f64, usize)> = line
        .runs
        .iter()
        .filter(|r| !r.text.trim().is_empty())
        .map(|r| (r.x0, r.x1, r.text.trim().chars().count()))
        .collect();
    let total: usize = ink.iter().map(|&(_, _, n)| n).sum();

    let mut before = 0usize;
    let mut edges = Vec::new();
    for (i, &(x0, _, chars)) in ink.iter().enumerate() {
        if i > 0
            && x0 - ink[i - 1].1 > GUTTER_GAP * size
            && before >= COLUMN_MIN_CHARS
            && total - before >= COLUMN_MIN_CHARS
        {
            edges.push(x0);
        }
        before += chars;
    }
    edges
}

#[cfg(test)]
mod tests {
    use recite_reading::Emphasis;

    use super::*;
    use crate::content::Run;

    #[test]
    fn a_tab_stop_is_not_a_gutter() {
        let line = |runs: Vec<Run>| Line {
            y: 700.0,
            x0: runs[0].x0,
            x1: runs[runs.len() - 1].x1,
            size: 10.0,
            bold: false,
            runs,
        };
        let run = |x0: f64, text: &str| Run {
            x0,
            x1: x0 + 5.0 * text.chars().count() as f64,
            y: 700.0,
            size: 10.0,
            style: Emphasis::default(),
            text: text.to_string(),
        };

        // A gutter: substantial text on both sides of a wide gap.
        assert_eq!(
            gutter_edges(&line(vec![
                run(72.0, "the presumption runs the other way"),
                run(290.0, "where the United States is a party"),
            ])),
            [290.0]
        );
        // A page number against a heading, and a line number in a pleading margin:
        // wide gaps both, with nothing on one side of them to be a column.
        assert!(gutter_edges(&line(vec![
            run(72.0, "STATEMENT OF THE CASE"),
            run(500.0, "4"),
        ]))
        .is_empty());
        assert!(gutter_edges(&line(vec![
            run(50.0, "7"),
            run(90.0, "the complaint was filed in March"),
        ]))
        .is_empty());
    }
}
