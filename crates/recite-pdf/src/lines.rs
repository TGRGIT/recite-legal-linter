//! Runs to lines.

use crate::blocks;
use crate::content::{Line, Rule, Run};
use crate::thresholds::{SAME_LINE, UNDERLINE_ABOVE, UNDERLINE_BELOW, WORD_GAP};

pub(crate) fn into_lines(mut runs: Vec<Run>) -> Vec<Line> {
    runs.sort_by(|a, b| b.y.total_cmp(&a.y).then(a.x0.total_cmp(&b.x0)));

    let mut lines: Vec<Line> = Vec::new();
    for run in runs {
        match lines.last_mut() {
            // Sorted downwards, so `line.y - run.y` is the drop from the lowest baseline
            // the line has so far. A superscript arrives before the text it marks and is
            // pulled down onto it by what follows, which is why a line's baseline is the
            // lowest of its runs rather than the first.
            Some(line) if line.y - run.y <= SAME_LINE * line.size.max(run.size) => {
                line.y = line.y.min(run.y);
                line.x0 = line.x0.min(run.x0);
                line.x1 = line.x1.max(run.x1);
                line.size = line.size.max(run.size);
                line.runs.push(run);
            }
            _ => lines.push(Line {
                y: run.y,
                x0: run.x0,
                x1: run.x1,
                size: run.size,
                bold: false,
                runs: vec![run],
            }),
        }
    }

    for line in &mut lines {
        line.runs.sort_by(|a, b| a.x0.total_cmp(&b.x0));
        // The size that decides what counts as a superscript is the size most of the
        // line is set in, not the largest thing on it.
        line.size = blocks::dominant(line.runs.iter().map(|r| (r.size, r.text.chars().count())));
        let weigh = |bold: bool| {
            line.runs
                .iter()
                .filter(|r| r.style.bold == bold)
                .map(|r| r.text.trim().chars().count())
                .sum::<usize>()
        };
        line.bold = weigh(true) > weigh(false);
        space_out(line);
    }
    lines
}

/// Put the spaces back.
///
/// A PDF need not contain any: justified text is routinely set by moving the cursor
/// between the words, and a subsetted font may have no space glyph at all. So a gap
/// wider than a fraction of the type size becomes one — unless there is already a space
/// on one side of it, which is the common case and must not be doubled.
fn space_out(line: &mut Line) {
    let size = line.size.max(1.0);
    let mut spaced: Vec<Run> = Vec::with_capacity(line.runs.len());
    for run in line.runs.drain(..) {
        if let Some(prev) = spaced.last() {
            let gap = run.x0 - prev.x1;
            let joined = prev.text.ends_with(char::is_whitespace)
                || run.text.starts_with(char::is_whitespace);
            if gap > WORD_GAP * size && !joined {
                spaced.push(Run {
                    x0: prev.x1,
                    x1: run.x0,
                    y: run.y,
                    size: run.size,
                    style: prev.style,
                    text: " ".to_string(),
                });
            }
        }
        spaced.push(run);
    }
    line.runs = spaced;
}

/// Give every space its neighbour's typeface.
///
/// A space has none of its own: whether it was set in the italic font or the upright one
/// changes nothing on the page. Letting it stand as evidence is what turns a case name
/// whose spaces happen to have been set upright into a partly-italicised one, which is a
/// finding — and this runs after `underline` so that a rule drawn under a whole phrase
/// carries across the spaces inside it too.
pub(crate) fn blend_spaces(line: &mut Line) {
    for i in 0..line.runs.len() {
        if line.runs[i].text.trim().is_empty() {
            let from = if i > 0 {
                i - 1
            } else {
                (i + 1).min(line.runs.len() - 1)
            };
            line.runs[i].style = line.runs[from].style;
        }
    }
}

/// Mark text sitting just above a thin rule as underlined.
pub(crate) fn underline(lines: &mut [Line], rules: &[Rule]) {
    if rules.is_empty() {
        return;
    }
    for line in lines.iter_mut() {
        for run in &mut line.runs {
            let width = run.x1 - run.x0;
            if width <= 0.0 || run.text.trim().is_empty() {
                continue;
            }
            run.style.underline = rules.iter().any(|r| {
                r.x1.min(run.x1) - r.x0.max(run.x0) > 0.6 * width
                    && run.y - r.y <= UNDERLINE_BELOW * run.size
                    && r.y - run.y <= UNDERLINE_ABOVE * run.size
            });
        }
    }
}
