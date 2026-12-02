//! Footnotes: the small-typed lines at the foot of a page, split into notes.

use crate::blocks::{self, Para};
use crate::content::{Line, Page};
use crate::thresholds::{FOOTNOTE_REGION, FOOTNOTE_SIZE, INDENT};

pub(crate) struct Note {
    pub(crate) number: Option<String>,
    pub(crate) para: Para,
}

/// Split a page into its body and its footnotes.
///
/// The signal is type size: notes are set smaller than the text and sit at the foot of
/// the page. A block quotation is indented but not smaller, which is what keeps it out
/// of this. The region is the run of small-typed lines reaching the bottom of the page —
/// smaller type higher up is a caption or a heading, not a note.
pub(crate) fn split_footnotes(page: &Page, body: f64) -> (Vec<&Line>, Vec<Note>) {
    let mut first = page.lines.len();
    let from_the_foot = page.lines.iter().enumerate().rev();
    for (i, line) in from_the_foot {
        if line.size > FOOTNOTE_SIZE * body || line.y > FOOTNOTE_REGION * page.height {
            break;
        }
        first = i;
    }
    if first == page.lines.len() {
        return (page.lines.iter().collect(), Vec::new());
    }

    let (body_lines, note_lines) = page.lines.split_at(first);
    let note_refs: Vec<&Line> = note_lines.iter().collect();
    let (left, right) = blocks::margins(&note_refs);

    let mut notes: Vec<Note> = Vec::new();
    for line in note_lines {
        let number = note_number(line);
        // A marker starts a note. So does an indent, for a note whose marker was not
        // recognised — but a line at the left margin is the previous note running on.
        if number.is_some() || notes.is_empty() || line.x0 > left + INDENT * (right - left) {
            notes.push(Note {
                number,
                para: Para::new(line, page.number),
            });
        }
        if let Some(note) = notes.last_mut() {
            note.para.add(line);
        }
    }
    (body_lines.iter().collect(), notes)
}

/// The marker a footnote starts with: a raised smaller run, or a plain leading number.
fn note_number(line: &Line) -> Option<String> {
    let first = line.runs.iter().find(|r| !r.text.trim().is_empty())?;
    let text = first.text.trim();
    if line.is_marker(first) {
        let number = text.trim_end_matches(['.', ')']);
        return (!number.is_empty()).then(|| number.to_string());
    }
    let digits: String = text.chars().take_while(char::is_ascii_digit).collect();
    if !digits.is_empty() && digits.len() <= 3 && text[digits.len()..].starts_with(['.', ')', ' '])
    {
        return Some(digits);
    }
    None
}
