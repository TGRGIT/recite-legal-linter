//! Lines to blocks: the paragraphs, and the notes that come out behind them.

use std::collections::HashMap;

use recite_reading::{Emphasis, ReadBlock};

use crate::content::{Line, Page};
use crate::footnotes::{self, Note};
use crate::thresholds::{INDENT, PARAGRAPH_GAP, RAGGED_END};

/// A stretch of a paragraph set in one [`Emphasis`], as this crate accumulates it while
/// walking the page. [`Emphasis::to_flags`] is how it crosses.
struct StyleSpan {
    start: usize,
    end: usize,
    style: Emphasis,
}

/// The size most of the document's text is set in.
pub(crate) fn body_size(pages: &[Page]) -> f64 {
    dominant(
        pages
            .iter()
            .flat_map(|p| &p.lines)
            .map(|l| (l.size, l.length())),
    )
}

/// The commonest value, weighted by how much text is set in it and rounded to the
/// nearest half point, so that a rounding difference between two runs of one face does
/// not split them. Ties go to the larger value: where two sizes are equally common, the
/// bigger of them is the text and the smaller is the apparatus.
pub(crate) fn dominant(items: impl Iterator<Item = (f64, usize)>) -> f64 {
    let mut weights: HashMap<u32, usize> = HashMap::new();
    for (size, weight) in items {
        if size > 0.0 && weight > 0 {
            *weights.entry((size * 2.0).round() as u32).or_default() += weight;
        }
    }
    weights
        .into_iter()
        .max_by_key(|&(size, weight)| (weight, size))
        .map(|(size, _)| f64::from(size) / 2.0)
        .unwrap_or(12.0)
}

pub(crate) fn assemble(pages: &[Page], body: f64) -> Vec<ReadBlock> {
    let mut blocks: Vec<ReadBlock> = Vec::new();
    let mut counted = 0usize;
    // These three carry across the page break, which is the point of them being out
    // here: the paragraph still being built, the line it was last extended by, and the
    // notes waiting to come out behind it.
    let mut open: Option<Para> = None;
    let mut previous: Option<(&Line, u32)> = None;
    let mut pending: Vec<Note> = Vec::new();

    for page in pages {
        let (body_lines, notes) = footnotes::split_footnotes(page, body);
        let (left, right) = margins(&body_lines);
        let leading = usual_leading(&body_lines);

        for line in &body_lines {
            let starts = match previous {
                None => true,
                Some((prev, from)) => {
                    line.x0 > open.as_ref().map(|p| p.left).unwrap_or(left) + INDENT * (right - left)
                        || breaks_after(prev, line)
                        // Only within a page: y starts again at the top of the next one.
                        || (from == page.number && prev.y - line.y > PARAGRAPH_GAP * leading)
                        // A heading: a change of type size, or into or out of bold.
                        || (line.size - prev.size).abs() > 0.6
                        || line.bold != prev.bold
                }
            };

            if starts {
                flush(&mut blocks, open.take(), &mut pending, &mut counted);
                open = Some(Para::new(line, page.number));
            }
            if let Some(para) = open.as_mut() {
                para.add(line);
            }
            previous = Some((line, page.number));
        }

        // The notes are not emitted here. The paragraph at the foot of this page may
        // well continue onto the next one — a brief is double-spaced and its paragraphs
        // are long — and closing it early to make room for the notes would cut a
        // sentence, and sometimes a citation, in half at every page break in the
        // document. They come out behind it instead, wherever it ends.
        pending.extend(notes);
    }
    flush(&mut blocks, open.take(), &mut pending, &mut counted);

    blocks
}

/// Close the paragraph in hand, and let the notes waiting behind it out after it.
fn flush(
    blocks: &mut Vec<ReadBlock>,
    open: Option<Para>,
    pending: &mut Vec<Note>,
    counted: &mut usize,
) {
    emit(blocks, open, None);
    for group in pending.drain(..) {
        *counted += 1;
        // Numbered by its marker where one was legible, and by count where it was not —
        // a note with no number at all reads as a gap in the document.
        let number = group.number.unwrap_or_else(|| counted.to_string());
        emit(blocks, Some(group.para), Some(number));
    }
}

/// Did the paragraph end at `prev`?
///
/// It did if the first word of the line that follows would have fitted beside it. That
/// is the question a fixed distance from the right margin cannot answer: unjustified
/// text stops short of the margin on every line, by up to a word, and a block quotation
/// stops short of it on all of them. Comparing the two lines to each other rather than
/// to the page sidesteps both — the reference is wherever the text is actually reaching.
fn breaks_after(prev: &Line, next: &Line) -> bool {
    let room = next.x1 - prev.x1;
    room > first_word(next).max(RAGGED_END * next.size)
}

/// How wide the first word of a line is, apportioned from the line's own width. The
/// glyphs are not measured individually anywhere in this reader and do not need to be:
/// this decides whether a word would have fitted, not where it would have ended.
fn first_word(line: &Line) -> f64 {
    let text = line.text();
    let total = text.chars().count();
    let word = text
        .split_whitespace()
        .next()
        .map(|w| w.chars().count())
        .unwrap_or(0);
    if total == 0 {
        return 0.0;
    }
    (line.x1 - line.x0) * word as f64 / total as f64
}

fn emit(blocks: &mut Vec<ReadBlock>, para: Option<Para>, note: Option<String>) {
    if let Some(block) = para.and_then(|p| p.finish(note)) {
        blocks.push(block);
    }
}

/// A paragraph under construction: its text, the style spans over it, and the geometry
/// the next line is judged against.
pub(crate) struct Para {
    text: String,
    spans: Vec<StyleSpan>,
    page: u32,
    /// The paragraph's left edge, which is its first line's indent until a second line
    /// arrives at the margin and corrects it.
    left: f64,
}

impl Para {
    pub(crate) fn new(line: &Line, page: u32) -> Para {
        Para {
            text: String::new(),
            spans: Vec::new(),
            page,
            left: line.x0,
        }
    }

    pub(crate) fn add(&mut self, line: &Line) {
        // A word broken across a line keeps its hyphen. Dropping it would turn
        // `attorney-client` into one word, and nothing in the file distinguishes that
        // from `govern-ment`; a stray hyphen inside a word is the cheaper mistake.
        if !self.text.is_empty()
            && !self.text.ends_with('-')
            && !self.text.ends_with(char::is_whitespace)
        {
            let style = self.spans.last().map(|s| s.style).unwrap_or_default();
            self.push(" ", style);
        }
        // Trimmed at both ends, because a generator that lays text out on a fixed grid
        // pads every line to the full width with real spaces, and those are the shape of
        // the page rather than anything the author wrote. Spacing inside the line is
        // left alone: that much could be a table, or a citation set out deliberately.
        let runs: Vec<(&str, Emphasis)> = line
            .runs
            .iter()
            .filter(|run| !line.is_marker(run))
            .map(|run| (run.text.as_str(), run.style))
            .collect();
        let visible = |(text, _): &(&str, Emphasis)| !text.trim().is_empty();
        let (Some(first), Some(last)) = (
            runs.iter().position(visible),
            runs.iter().rposition(visible),
        ) else {
            return;
        };
        for (i, (text, style)) in runs[first..=last].iter().enumerate() {
            let text = match (i == 0, first + i == last) {
                (true, true) => text.trim(),
                (true, false) => text.trim_start(),
                (false, true) => text.trim_end(),
                (false, false) => text,
            };
            self.push(text, *style);
        }
        self.left = self.left.min(line.x0);
    }

    fn push(&mut self, text: &str, style: Emphasis) {
        if text.is_empty() || (self.text.is_empty() && text.trim().is_empty()) {
            return;
        }
        let start = self.text.len();
        self.text.push_str(text);
        let end = self.text.len();
        match self.spans.last_mut() {
            Some(last) if last.end == start && last.style == style => last.end = end,
            _ => self.spans.push(StyleSpan { start, end, style }),
        }
    }

    fn finish(self, note: Option<String>) -> Option<ReadBlock> {
        let end = self.text.trim_end().len();
        if end == 0 {
            return None;
        }
        Some(ReadBlock {
            note,
            page: self.page,
            spans: self
                .spans
                .iter()
                .filter(|s| s.start < end)
                .map(|s| (s.start, s.end.min(end), s.style.to_flags()))
                .collect(),
            text: self.text[..end].to_string(),
        })
    }
}

pub(crate) fn margins(lines: &[&Line]) -> (f64, f64) {
    let left = lines.iter().map(|l| l.x0).fold(f64::INFINITY, f64::min);
    let right = lines.iter().map(|l| l.x1).fold(f64::NEG_INFINITY, f64::max);
    if left.is_finite() && right > left {
        (left, right)
    } else {
        (0.0, 1.0)
    }
}

/// The gap between consecutive lines — the commonest one, not the average and not the
/// median. Line spacing inside a paragraph is exact and repeats on every line of the
/// page; a paragraph break is a different number that happens a handful of times. The
/// mode is the one statistic that ignores the second entirely.
fn usual_leading(lines: &[&Line]) -> f64 {
    let gaps: Vec<f64> = lines
        .windows(2)
        .map(|w| w[0].y - w[1].y)
        .filter(|g| *g > 0.0)
        .collect();
    if gaps.is_empty() {
        return f64::INFINITY;
    }
    dominant(gaps.into_iter().map(|g| (g, 1)))
}
