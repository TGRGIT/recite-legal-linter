//! Reading a page: what its content stream draws, and what the page comes back as.

use std::collections::HashMap;

use lopdf::content::{Content, Operation};
use lopdf::{Dictionary, Document as Pdf, Object, ObjectId, Stream};

use recite_reading::Emphasis;

use crate::font::{self, FontInfo};
use crate::geometry::Matrix;
use crate::thresholds::{
    MAX_FORM_DEPTH, MAX_OPERATORS, MAX_RULES, RULE_THICKNESS, SUPERSCRIPT_RISE, SUPERSCRIPT_SIZE,
};
use crate::{lines, object};

// ---------------------------------------------------------------------------
// What a page comes back as
// ---------------------------------------------------------------------------

pub(crate) struct Page {
    pub(crate) number: u32,
    pub(crate) height: f64,
    pub(crate) lines: Vec<Line>,
}

pub(crate) struct Line {
    /// Baseline of the line's main text, y increasing up the page.
    pub(crate) y: f64,
    pub(crate) x0: f64,
    pub(crate) x1: f64,
    /// The size most of the line is set in.
    pub(crate) size: f64,
    /// Is most of the line bold? A heading set at the body size is otherwise
    /// indistinguishable from the paragraph above it.
    pub(crate) bold: bool,
    pub(crate) runs: Vec<Run>,
}

pub(crate) struct Run {
    pub(crate) x0: f64,
    pub(crate) x1: f64,
    pub(crate) y: f64,
    pub(crate) size: f64,
    pub(crate) style: Emphasis,
    pub(crate) text: String,
}

impl Line {
    /// Is this run a superscript — which, in a brief, means a footnote marker?
    pub(crate) fn is_marker(&self, run: &Run) -> bool {
        run.size <= SUPERSCRIPT_SIZE * self.size && run.y >= self.y + SUPERSCRIPT_RISE * self.size
    }

    pub(crate) fn text(&self) -> String {
        self.runs.iter().map(|r| r.text.as_str()).collect()
    }

    pub(crate) fn length(&self) -> usize {
        self.runs.iter().map(|r| r.text.chars().count()).sum()
    }
}

/// A thin rectangle or horizontal stroke: an underline, a footnote separator, a table
/// border. Only the first is interesting, and only in relation to the text above it.
pub(crate) struct Rule {
    pub(crate) y: f64,
    pub(crate) x0: f64,
    pub(crate) x1: f64,
}

// ---------------------------------------------------------------------------
// Reading a page
// ---------------------------------------------------------------------------

pub(crate) fn read_page(pdf: &Pdf, id: ObjectId, number: u32) -> Result<Page, String> {
    let ((mx0, my0, mx1, my1), rotate) = page_geometry(pdf, id);
    let (w, h) = ((mx1 - mx0).abs(), (my1 - my0).abs());

    // Put the page's lower-left corner at the origin and undo `/Rotate`, so everything
    // downstream can assume x runs along the line and y up the page.
    let origin = Matrix::translate(-mx0, -my0);
    let (base, height) = match rotate.rem_euclid(360) {
        90 => (origin.then(Matrix::new(0.0, -1.0, 1.0, 0.0, 0.0, w)), w),
        180 => (origin.then(Matrix::new(-1.0, 0.0, 0.0, -1.0, w, h)), h),
        270 => (origin.then(Matrix::new(0.0, 1.0, -1.0, 0.0, h, 0.0)), w),
        _ => (origin, h),
    };

    let data = pdf.get_page_content(id);
    let content = Content::decode(&data).map_err(|e| e.to_string())?;

    let mut ink = Ink::default();
    let scope = page_scope(pdf, id);
    run_content(pdf, &content.operations, &[&scope], base, &mut ink, 0);

    let mut lines = lines::into_lines(ink.runs);
    lines::underline(&mut lines, &ink.rules);
    for line in &mut lines {
        lines::blend_spaces(line);
    }
    // A line of nothing but spaces is not a line. Dropping it here rather than later is
    // what lets the blank line between two paragraphs do its job: the gap the layout
    // sees becomes two lines' worth, which is the signal that they are two paragraphs.
    lines.retain(|line| !line.text().trim().is_empty());
    Ok(Page {
        number,
        height,
        lines,
    })
}

/// `/MediaBox` and `/Rotate`, either of which may be inherited from a `/Pages` node.
fn page_geometry(pdf: &Pdf, id: ObjectId) -> ((f64, f64, f64, f64), i64) {
    let mut media = None;
    let mut rotate = None;
    let mut node = pdf.get_dictionary(id).ok();
    let mut guard = 0;

    while let Some(dict) = node {
        if media.is_none() {
            if let Ok(b) = dict.get_deref(b"MediaBox", pdf).and_then(Object::as_array) {
                if b.len() == 4 {
                    let v: Vec<f64> = b.iter().map(object::num).collect();
                    media = Some((v[0], v[1], v[2], v[3]));
                }
            }
        }
        if rotate.is_none() {
            rotate = dict.get_deref(b"Rotate", pdf).and_then(Object::as_i64).ok();
        }
        guard += 1;
        if guard > 64 || (media.is_some() && rotate.is_some()) {
            break;
        }
        node = dict
            .get(b"Parent")
            .and_then(Object::as_reference)
            .and_then(|p| pdf.get_dictionary(p))
            .ok();
    }

    // US Letter, for a page that declares nothing. Only the furniture and footnote
    // heuristics consult the page box at all, and both degrade quietly.
    (
        media.unwrap_or((0.0, 0.0, 612.0, 792.0)),
        rotate.unwrap_or(0),
    )
}

/// Everything a content stream drew that this reader has a use for, and what it has
/// left to spend getting there.
struct Ink {
    runs: Vec<Run>,
    rules: Vec<Rule>,
    budget: u32,
}

impl Default for Ink {
    fn default() -> Ink {
        Ink {
            runs: Vec::new(),
            rules: Vec::new(),
            budget: MAX_OPERATORS,
        }
    }
}

/// The graphics and text state a content stream threads through its operators.
#[derive(Clone, Copy)]
struct State {
    ctm: Matrix,
    tm: Matrix,
    tlm: Matrix,
    size: f64,
    char_spacing: f64,
    word_spacing: f64,
    h_scale: f64,
    leading: f64,
    rise: f64,
}

impl State {
    fn new(ctm: Matrix) -> State {
        State {
            ctm,
            tm: Matrix::IDENTITY,
            tlm: Matrix::IDENTITY,
            size: 0.0,
            char_spacing: 0.0,
            word_spacing: 0.0,
            h_scale: 1.0,
            leading: 0.0,
            rise: 0.0,
        }
    }

    fn next_line(&mut self, tx: f64, ty: f64) {
        self.tlm = Matrix::translate(tx, ty).then(self.tlm);
        self.tm = self.tlm;
    }
}

/// One level of resources: a page's, or a form XObject's own.
///
/// A stack rather than a map because a form may rebind `/F1` to a different font than
/// the page did, and the page's `/F1` has to come back when the form is done.
struct Scope<'pdf> {
    resources: Vec<&'pdf Dictionary>,
    fonts: HashMap<Vec<u8>, FontInfo<'pdf>>,
}

fn page_scope<'pdf>(pdf: &'pdf Pdf, id: ObjectId) -> Scope<'pdf> {
    let mut resources = Vec::new();
    if let Ok((direct, inherited)) = pdf.get_page_resources(id) {
        resources.extend(direct);
        resources.extend(
            inherited
                .into_iter()
                .filter_map(|r| pdf.get_dictionary(r).ok()),
        );
    }
    let fonts = pdf
        .get_page_fonts(id)
        .map(|f| {
            f.into_iter()
                .map(|(n, d)| (n, font::font_info(pdf, d)))
                .collect()
        })
        .unwrap_or_default();
    Scope { resources, fonts }
}

fn form_scope<'pdf>(pdf: &'pdf Pdf, dict: &'pdf Dictionary) -> Scope<'pdf> {
    let mut resources = Vec::new();
    let mut fonts = HashMap::new();
    if let Ok(res) = dict.get_deref(b"Resources", pdf).and_then(Object::as_dict) {
        if let Ok(f) = res.get_deref(b"Font", pdf).and_then(Object::as_dict) {
            for (name, value) in f.iter() {
                let font = match value {
                    Object::Reference(id) => pdf.get_dictionary(*id).ok(),
                    Object::Dictionary(d) => Some(d),
                    _ => None,
                };
                if let Some(font) = font {
                    fonts.insert(name.clone(), font::font_info(pdf, font));
                }
            }
        }
        resources.push(res);
    }
    Scope { resources, fonts }
}

fn font<'pdf>(scopes: &'pdf [&Scope<'pdf>], name: &[u8]) -> Option<&'pdf FontInfo<'pdf>> {
    scopes.iter().rev().find_map(|scope| scope.fonts.get(name))
}

fn xobject<'pdf>(pdf: &'pdf Pdf, scopes: &[&Scope<'pdf>], name: &[u8]) -> Option<&'pdf Stream> {
    scopes.iter().rev().find_map(|scope| {
        scope.resources.iter().find_map(|res| {
            res.get_deref(b"XObject", pdf)
                .and_then(Object::as_dict)
                .and_then(|x| x.get_deref(name, pdf))
                .and_then(Object::as_stream)
                .ok()
        })
    })
}

fn run_content<'pdf>(
    pdf: &'pdf Pdf,
    ops: &[Operation],
    scopes: &[&Scope<'pdf>],
    ctm: Matrix,
    ink: &mut Ink,
    depth: u32,
) {
    let mut state = State::new(ctm);
    let mut stack: Vec<State> = Vec::new();
    let mut current: Option<Vec<u8>> = None;
    let mut path: Vec<(f64, f64, f64, f64)> = Vec::new();

    for op in ops {
        if ink.budget == 0 {
            return;
        }
        ink.budget -= 1;

        let v = op.operands.as_slice();
        match (op.operator.as_str(), v) {
            ("q", _) => stack.push(state),
            ("Q", _) => {
                if let Some(s) = stack.pop() {
                    state = s;
                }
            }
            ("cm", _) => {
                if let Some(m) = Matrix::from_operands(v) {
                    state.ctm = m.then(state.ctm);
                }
            }

            ("BT", _) => {
                state.tm = Matrix::IDENTITY;
                state.tlm = Matrix::IDENTITY;
            }
            ("Tf", _) => {
                current = v.first().and_then(|o| o.as_name().ok()).map(<[u8]>::to_vec);
                state.size = v.get(1).map(object::num).unwrap_or(0.0);
            }
            ("Td", [tx, ty, ..]) => state.next_line(object::num(tx), object::num(ty)),
            ("TD", [tx, ty, ..]) => {
                state.leading = -object::num(ty);
                state.next_line(object::num(tx), object::num(ty));
            }
            ("Tm", _) => {
                if let Some(m) = Matrix::from_operands(v) {
                    state.tlm = m;
                    state.tm = state.tlm;
                }
            }
            ("T*", _) => state.next_line(0.0, -state.leading),
            ("TL", [leading, ..]) => state.leading = object::num(leading),
            ("Tc", [spacing, ..]) => state.char_spacing = object::num(spacing),
            ("Tw", [spacing, ..]) => state.word_spacing = object::num(spacing),
            ("Tz", [scale, ..]) => state.h_scale = object::num(scale) / 100.0,
            ("Ts", [rise, ..]) => state.rise = object::num(rise),

            // `'` is `T* Tj`; `"` is `aw Tw ac Tc T* Tj`, with the string last in both.
            ("Tj" | "'" | "\"", _) => {
                if op.operator != "Tj" {
                    if let ("\"", [word_spacing, char_spacing, _, ..]) = (op.operator.as_str(), v) {
                        state.word_spacing = object::num(word_spacing);
                        state.char_spacing = object::num(char_spacing);
                    }
                    state.next_line(0.0, -state.leading);
                }
                if let Some(s) = v.last().and_then(|o| o.as_str().ok()) {
                    show(s, scopes, current.as_deref(), &mut state, ink);
                }
            }
            ("TJ", _) => {
                let Some(Ok(items)) = v.first().map(Object::as_array) else {
                    continue;
                };
                for item in items {
                    match item {
                        Object::String(s, _) => {
                            show(s, scopes, current.as_deref(), &mut state, ink)
                        }
                        // A displacement against the writing direction, in thousandths
                        // of an em. Kerning is a few units of it; a word space set this
                        // way is a few hundred, and arrives as a gap between two runs.
                        n => {
                            let tx = -object::num(n) / 1000.0 * state.size * state.h_scale;
                            state.tm = Matrix::translate(tx, 0.0).then(state.tm);
                        }
                    }
                }
            }

            // Paths, for the sake of underlines. Only the flat ones are kept.
            ("re", [x, y, w, h, ..]) => {
                let (x, y, w, h) = (
                    object::num(x),
                    object::num(y),
                    object::num(w),
                    object::num(h),
                );
                path.push((x, y, x + w, y + h));
            }
            ("m", [x, y, ..]) => {
                let (x, y) = (object::num(x), object::num(y));
                path.push((x, y, x, y));
            }
            ("l", [x, y, ..]) => {
                if let Some(&(_, _, px, py)) = path.last() {
                    path.push((px, py, object::num(x), object::num(y)));
                }
            }
            ("f" | "F" | "f*" | "B" | "B*" | "b" | "b*" | "S" | "s", _) => {
                let room = MAX_RULES.saturating_sub(ink.rules.len());
                ink.rules.extend(
                    path.drain(..)
                        .filter_map(|(ax, ay, bx, by)| rule(ax, ay, bx, by, &state.ctm))
                        .take(room),
                );
            }
            ("n" | "W" | "W*", _) => path.clear(),

            ("Do", _) if depth < MAX_FORM_DEPTH => {
                if let Some(name) = v.first().and_then(|o| o.as_name().ok()) {
                    draw_form(pdf, name, scopes, &state, ink, depth);
                }
            }
            _ => {}
        }
    }
}

/// A form XObject: its own content stream, its own `/Matrix`, and possibly its own
/// resources. Page furniture — stamps, letterheads — often arrives this way.
fn draw_form<'pdf>(
    pdf: &'pdf Pdf,
    name: &[u8],
    scopes: &[&Scope<'pdf>],
    state: &State,
    ink: &mut Ink,
    depth: u32,
) {
    let Some(stream) = xobject(pdf, scopes, name) else {
        return;
    };
    if !stream
        .dict
        .get(b"Subtype")
        .and_then(Object::as_name)
        .is_ok_and(|s| s == b"Form")
    {
        return;
    }
    let (Ok(data), matrix) = (
        stream.get_plain_content(),
        stream
            .dict
            .get_deref(b"Matrix", pdf)
            .and_then(Object::as_array)
            .ok()
            .filter(|a| a.len() == 6)
            .and_then(|a| Matrix::from_operands(a))
            .unwrap_or(Matrix::IDENTITY),
    ) else {
        return;
    };
    let Ok(content) = Content::decode(&data) else {
        return;
    };

    let scope = form_scope(pdf, &stream.dict);
    let mut inner: Vec<&Scope> = scopes.to_vec();
    inner.push(&scope);
    run_content(
        pdf,
        &content.operations,
        &inner,
        matrix.then(state.ctm),
        ink,
        depth + 1,
    );
}

// ---------------------------------------------------------------------------
// Showing text
// ---------------------------------------------------------------------------

fn show(bytes: &[u8], scopes: &[&Scope], name: Option<&[u8]>, state: &mut State, ink: &mut Ink) {
    let Some(font) = name.and_then(|n| font(scopes, n)) else {
        return;
    };

    // The text rendering matrix is [size·h 0 0; 0 size 0; 0 rise 1] × Tm × CTM, but only
    // two things are wanted from it: where the glyphs start, and how big they came out.
    let placed = state.tm.then(state.ctm);
    let (x0, y) = Matrix::translate(0.0, state.rise)
        .then(placed)
        .apply(0.0, 0.0);
    let size = state.size * placed.y_scale();

    let mut tx = 0.0;
    for code in font.codes(bytes) {
        let mut advance = font.width(code) / 1000.0 * state.size + state.char_spacing;
        if !font.two_byte && code == 32 {
            advance += state.word_spacing;
        }
        tx += advance * state.h_scale;
    }
    state.tm = Matrix::translate(tx, 0.0).then(state.tm);

    if !placed.upright() || size <= 0.0 {
        return;
    }
    let text = clean(&font.decode(bytes));
    if text.is_empty() {
        return;
    }
    let (x1, _) = Matrix::translate(0.0, state.rise)
        .then(state.tm.then(state.ctm))
        .apply(0.0, 0.0);

    ink.runs.push(Run {
        x0,
        x1: x1.max(x0),
        y,
        size,
        style: font.style,
        text,
    });
}

/// Ligatures back into their letters, and invisible characters away.
///
/// A ligature is the typesetter's decision, not something the author wrote, and a case
/// name carrying one would no longer match the words around it. Non-breaking and thin
/// spaces are left exactly as they are: recite's scanner already reads them as
/// whitespace, and they are evidence of how the citation was really set.
fn clean(s: &str) -> String {
    if s.is_ascii() {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '\u{fb00}' => out.push_str("ff"),
            '\u{fb01}' => out.push_str("fi"),
            '\u{fb02}' => out.push_str("fl"),
            '\u{fb03}' => out.push_str("ffi"),
            '\u{fb04}' => out.push_str("ffl"),
            '\u{fb05}' | '\u{fb06}' => out.push_str("st"),
            '\u{00ad}' | '\u{feff}' | '\u{0000}' => {}
            ch => out.push(ch),
        }
    }
    out
}

fn rule(ax: f64, ay: f64, bx: f64, by: f64, ctm: &Matrix) -> Option<Rule> {
    let (x0, y0) = ctm.apply(ax, ay);
    let (x1, y1) = ctm.apply(bx, by);
    let (lo, hi) = (x0.min(x1), x0.max(x1));
    let thickness = (y1 - y0).abs();
    if thickness > RULE_THICKNESS || hi - lo < 3.0 || hi - lo < thickness {
        return None;
    }
    Some(Rule {
        y: (y0 + y1) / 2.0,
        x0: lo,
        x1: hi,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ligatures_come_apart_and_soft_hyphens_go() {
        assert_eq!(
            clean("o\u{fb03}ce of the pre\u{00ad}sident"),
            "office of the president"
        );
    }
}
