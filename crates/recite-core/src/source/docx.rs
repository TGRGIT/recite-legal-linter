//! `.docx` reader.
//!
//! Reads the WordprocessingML parts directly (no conversion step) so that character
//! formatting survives: legal writing puts most citations in footnotes, and whether a case
//! name is italicised is a real ALWD question that a plain-text pipeline throws away.
//!
//! What is handled:
//!
//! * body paragraphs, tables (cell by cell), footnotes, endnotes, and optionally
//!   headers, footers and comments;
//! * footnotes emitted **in reference order**, immediately after the paragraph that cites
//!   them — including notes cited from inside other notes — and numbered the way the
//!   reader sees them, not by the file's internal ids;
//! * italic/underline/bold/small-caps resolved through `w:rStyle` and `w:pStyle` chains in
//!   `styles.xml`, not just direct formatting;
//! * tracked changes (`w:ins`/`w:del`, `w:moveTo`/`w:moveFrom`) accepted or rejected, per
//!   config, applied to footnote references as well as text; hidden text (`w:vanish`) is
//!   not read;
//! * field instruction text ignored, tabs and breaks folded to spaces, symbol-font
//!   characters (`w:sym`) mapped, text boxes and drawings skipped rather than spliced into
//!   the surrounding prose;
//! * element names matched by local name, so a part that binds the WordprocessingML
//!   namespace to a prefix other than `w` (or to the default namespace) reads the same;
//! * UTF-16 parts decoded.
//!
//! Malformed archives, missing parts, XML that does not close, and compression bombs are
//! all reported as errors rather than panicking. A `document.xml` that yields no text at
//! all is reported as a warning, so a silently empty read never passes as "clean".

use std::collections::HashMap;
use std::io::Cursor;
use std::mem;
use std::path::PathBuf;

use quick_xml::events::{BytesStart, Event};
use quick_xml::{escape, Reader};
use zip::ZipArchive;

use super::{Block, BlockKind, Columns, Document, SourceFormat, Style, StyleSpan};
use crate::error::{ReciteError, Result};
use crate::source;

/// How to treat tracked changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TrackedChanges {
    /// Read the document as if all changes were accepted (insertions in, deletions out).
    #[default]
    Accept,
    /// Read the document as if all changes were rejected (insertions out, deletions in).
    Reject,
}

/// How a `.docx` is read: which of its parts, how its tracked changes are taken, and how
/// large an archive is refused before it is read. `[docx]` sets each field, and the
/// default is what an empty `[docx]` section gives.
#[derive(Debug, Clone)]
pub struct DocxOptions {
    /// `[docx] include_footnotes`: read the footnotes, each straight after the paragraph
    /// that first refers to it and numbered in that order.
    pub include_footnotes: bool,
    /// `[docx] include_endnotes`: read the endnotes, placed and numbered the same way.
    pub include_endnotes: bool,
    /// `[docx] include_headers`: read the page headers, after the body and its notes.
    pub include_headers: bool,
    /// `[docx] include_footers`: read the page footers, after the headers.
    pub include_footers: bool,
    /// `[docx] include_tables`: read the paragraphs of table cells. Turned off, the cells
    /// are left out but the notes they refer to are still read.
    pub include_tables: bool,
    /// `[docx] include_comments`: read the comments, after everything else.
    pub include_comments: bool,
    /// `[docx] tracked_changes`: whether the document is read with its tracked changes
    /// accepted or rejected.
    pub tracked_changes: TrackedChanges,
    /// Refuse archives whose declared uncompressed size exceeds this, to bound the work a
    /// hostile file can cause.
    pub max_uncompressed_bytes: u64,
}

impl Default for DocxOptions {
    fn default() -> Self {
        DocxOptions {
            include_footnotes: true,
            include_endnotes: true,
            include_headers: false,
            include_footers: false,
            include_tables: true,
            include_comments: false,
            tracked_changes: TrackedChanges::Accept,
            max_uncompressed_bytes: 512 * 1024 * 1024,
        }
    }
}

// ---------------------------------------------------------------------------
// XML helpers — everything is matched by local name so the namespace prefix is irrelevant.
// ---------------------------------------------------------------------------

fn local_of(e: &BytesStart) -> Vec<u8> {
    e.local_name().as_ref().to_vec()
}

/// Attribute value by local name (`val`, `id`, `char`), whatever prefix it carries.
fn attr(e: &BytesStart, name: &str) -> Option<String> {
    e.attributes().flatten().find_map(|a| {
        if a.key.local_name().as_ref() == name.as_bytes() {
            Some(String::from_utf8_lossy(a.value.as_ref()).into_owned())
        } else {
            None
        }
    })
}

/// `w:val` semantics for a toggle property: absent attribute means "on".
fn toggle_value(e: &BytesStart) -> bool {
    match attr(e, "val") {
        None => true,
        Some(v) => !matches!(v.as_str(), "0" | "false" | "off" | "none" | "None"),
    }
}

fn underline_on(e: &BytesStart) -> bool {
    match attr(e, "val") {
        None => true,
        Some(v) => !matches!(v.as_str(), "none" | "0" | "false"),
    }
}

/// A reader over one part. Empty-element tags are expanded so that `<w:br/>` and
/// `<w:br></w:br>` — both legal — arrive the same way.
fn reader(xml: &str) -> Reader<&[u8]> {
    let mut r = Reader::from_str(xml);
    r.config_mut().expand_empty_elements = true;
    r
}

/// The character a `w:sym` element stands for.
///
/// Symbol-font code points sit in the private-use range F000-F0FF, offset from Latin-1 by
/// 0xF000. Only characters that matter to a citation are mapped; anything else is dropped
/// rather than guessed at.
fn symbol_char(e: &BytesStart) -> Option<char> {
    let raw = attr(e, "char")?;
    let code = u32::from_str_radix(raw.trim_start_matches("0x"), 16).ok()?;
    let code = if (0xf000..=0xf0ff).contains(&code) {
        code - 0xf000
    } else {
        code
    };
    match code {
        0xa7 => Some('\u{a7}'), // section
        0xb6 => Some('\u{b6}'), // pilcrow
        0x2d | 0xad => Some('-'),
        0x97 => Some('\u{2014}'), // em dash
        0x96 => Some('\u{2013}'), // en dash
        c if (0x20..0x7f).contains(&c) => char::from_u32(c),
        _ => None,
    }
}

// ---------------------------------------------------------------------------
// styles.xml
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Default)]
struct StyleDef {
    based_on: Option<String>,
    italic: Option<bool>,
    underline: Option<bool>,
    bold: Option<bool>,
    small_caps: Option<bool>,
    hidden: Option<bool>,
}

#[derive(Debug, Default)]
struct StyleTable {
    defs: HashMap<String, StyleDef>,
    /// The paragraph style marked `w:default="1"`, applied to every paragraph without
    /// an explicit `w:pStyle` (Word omits the Normal style reference).
    default_paragraph: Option<String>,
}

impl StyleTable {
    /// Resolve a style id through its `basedOn` chain. Cycles terminate at a depth cap.
    fn resolve(&self, id: &str) -> Style {
        let mut chain: Vec<&StyleDef> = Vec::new();
        let mut cur = Some(id.to_string());
        let mut depth = 0;
        while let Some(k) = cur {
            let Some(def) = self.defs.get(&k) else { break };
            chain.push(def);
            cur = def.based_on.clone();
            depth += 1;
            if depth > 16 {
                break;
            }
        }
        let mut s = Style::default();
        for def in chain.iter().rev() {
            if let Some(v) = def.italic {
                s.italic = v;
            }
            if let Some(v) = def.underline {
                s.underline = v;
            }
            if let Some(v) = def.bold {
                s.bold = v;
            }
            if let Some(v) = def.small_caps {
                s.small_caps = v;
            }
            if let Some(v) = def.hidden {
                s.hidden = v;
            }
        }
        s
    }
}

fn parse_styles(xml: &str) -> StyleTable {
    let mut table = StyleTable::default();
    let mut rd = reader(xml);
    let mut cur_id: Option<String> = None;
    let mut cur = StyleDef::default();
    // Revision history inside a style (`w:rPrChange`) records the formatting *before* a
    // tracked change; reading it would let the old value win.
    let mut skip = 0usize;
    loop {
        match rd.read_event() {
            Ok(Event::Eof) | Err(_) => break,
            Ok(Event::Start(e)) => match local_of(&e).as_slice() {
                b"rPrChange" | b"pPrChange" => skip += 1,
                _ if skip > 0 => {}
                b"style" => {
                    cur_id = attr(&e, "styleId");
                    cur = StyleDef::default();
                    let is_default = attr(&e, "default").is_some_and(|v| v == "1" || v == "true");
                    let is_para = attr(&e, "type").is_none_or(|t| t == "paragraph");
                    if is_default && is_para {
                        table.default_paragraph = cur_id.clone();
                    }
                }
                b"basedOn" => cur.based_on = attr(&e, "val"),
                b"i" => cur.italic = Some(toggle_value(&e)),
                b"u" => cur.underline = Some(underline_on(&e)),
                b"b" => cur.bold = Some(toggle_value(&e)),
                b"smallCaps" => cur.small_caps = Some(toggle_value(&e)),
                b"vanish" | b"specVanish" => cur.hidden = Some(toggle_value(&e)),
                _ => {}
            },
            Ok(Event::End(e)) => match e.local_name().as_ref() {
                b"rPrChange" | b"pPrChange" => skip = skip.saturating_sub(1),
                b"style" if skip == 0 => {
                    if let Some(id) = cur_id.take() {
                        table.defs.insert(id, mem::take(&mut cur));
                    }
                }
                _ => {}
            },
            _ => {}
        }
    }
    table
}

// ---------------------------------------------------------------------------
// Body / notes parsing
// ---------------------------------------------------------------------------

/// A paragraph collected from a part, before footnote interleaving.
#[derive(Debug, Clone)]
struct RawPara {
    kind: BlockKind,
    text: String,
    spans: Vec<StyleSpan>,
    /// Footnote ids referenced from this paragraph, in order.
    footnote_refs: Vec<String>,
    endnote_refs: Vec<String>,
    /// Set as a block quotation: see [`quotation_style`] and the `w:ind` handling.
    quotation: bool,
}

/// Elements whose entire subtree is invisible to the reader.
const SKIPPED: &[&[u8]] = &[
    b"instrText",
    b"Fallback",
    b"fldChar",
    b"rPrChange",
    b"pPrChange",
    b"drawing",
    b"pict",
    b"txbxContent",
    b"delInstrText",
];

struct PartParser<'doc> {
    styles: &'doc StyleTable,
    opts: &'doc DocxOptions,
    out: Vec<RawPara>,

    text: String,
    spans: Vec<StyleSpan>,
    footnote_refs: Vec<String>,
    endnote_refs: Vec<String>,

    /// Element stack of local names.
    stack: Vec<Vec<u8>>,
    run_style: Style,
    run_hidden: bool,
    para_style: Style,
    /// This paragraph is set as a block quotation.
    para_quotation: bool,
    in_del: usize,
    in_ins: usize,
    skip_depth: usize,
    /// A tracked deletion of the table row / cell we are inside (or an insertion, when
    /// rejecting); its content is not read.
    row_removed: bool,
    cell_removed: bool,
    /// The paragraph mark itself is tracked as removed, so this paragraph joins the next.
    merge_with_next: bool,
    table_depth: usize,
    /// (row, col, row_removed, cell_removed) of each enclosing table.
    table_stack: Vec<(usize, usize, bool, bool)>,
    row: usize,
    col: usize,
    paragraph_no: usize,
    /// Note ids whose only reference was inside a tracked change we are not showing.
    suppressed_notes: Vec<String>,
}

impl<'doc> PartParser<'doc> {
    fn new(styles: &'doc StyleTable, opts: &'doc DocxOptions) -> Self {
        PartParser {
            styles,
            opts,
            out: Vec::new(),
            text: String::new(),
            spans: Vec::new(),
            footnote_refs: Vec::new(),
            endnote_refs: Vec::new(),
            stack: Vec::new(),
            run_style: styles
                .default_paragraph
                .as_deref()
                .map(|id| styles.resolve(id))
                .unwrap_or_default(),
            run_hidden: false,
            para_style: styles
                .default_paragraph
                .as_deref()
                .map(|id| styles.resolve(id))
                .unwrap_or_default(),
            para_quotation: false,
            in_del: 0,
            in_ins: 0,
            skip_depth: 0,
            row_removed: false,
            cell_removed: false,
            merge_with_next: false,
            table_depth: 0,
            table_stack: Vec::new(),
            row: 0,
            col: 0,
            paragraph_no: 0,
            suppressed_notes: Vec::new(),
        }
    }

    /// Is a tracked change of this kind one we are hiding under the current mode?
    fn change_is_hidden(&self, local: &[u8]) -> bool {
        match self.opts.tracked_changes {
            TrackedChanges::Accept => matches!(local, b"del" | b"moveFrom" | b"cellDel"),
            TrackedChanges::Reject => matches!(local, b"ins" | b"moveTo" | b"cellIns"),
        }
    }

    /// Directly inside `w:pPr/w:rPr` — the paragraph mark's own properties — and not
    /// inside a skipped subtree. `w:pPr/w:numPr/w:ins` records inserted list numbering,
    /// which is not a paragraph mark.
    fn in_paragraph_mark_properties(&self) -> bool {
        if self.skip_depth > 0 {
            return false;
        }
        let n = self.stack.len();
        // The marker element itself has just been pushed, so its parents sit at n-2, n-3.
        n >= 3 && self.stack[n - 2].as_slice() == b"rPr" && self.stack[n - 3].as_slice() == b"pPr"
    }

    fn in_row_properties(&self) -> bool {
        let n = self.stack.len();
        self.skip_depth == 0 && n >= 2 && self.stack[n - 2].as_slice() == b"trPr"
    }

    /// Directly inside `w:pPr`, the paragraph's own properties.
    fn in_paragraph_properties(&self) -> bool {
        let n = self.stack.len();
        self.skip_depth == 0 && n >= 2 && self.stack[n - 2].as_slice() == b"pPr"
    }

    fn in_cell_properties(&self) -> bool {
        let n = self.stack.len();
        self.skip_depth == 0 && n >= 2 && self.stack[n - 2].as_slice() == b"tcPr"
    }

    fn text_is_visible(&self) -> bool {
        if self.skip_depth > 0 || self.run_hidden || self.row_removed || self.cell_removed {
            return false;
        }
        match self.opts.tracked_changes {
            TrackedChanges::Accept => self.in_del == 0,
            TrackedChanges::Reject => self.in_ins == 0,
        }
    }

    fn push_text(&mut self, s: &str) {
        if s.is_empty() {
            return;
        }
        let start = self.text.len();
        // The no-break spaces Word inserts are spaces to the reader; see `folds_to_space`.
        // A `.docx` keeps no byte offsets, so the fold is just a replacement.
        if s.contains(super::folds_to_space) {
            self.text.extend(
                s.chars()
                    .map(|c| if super::folds_to_space(c) { ' ' } else { c }),
            );
        } else {
            self.text.push_str(s);
        }
        let end = self.text.len();
        let style = self.run_style;
        match self.spans.last_mut() {
            Some(last) if last.end == start && last.style == style => last.end = end,
            _ => self.spans.push(StyleSpan { start, end, style }),
        }
    }

    fn current_kind(&mut self, base: Option<&BlockKind>) -> BlockKind {
        if let Some(k) = base {
            return k.clone();
        }
        if self.table_depth > 0 {
            BlockKind::TableCell {
                row: self.row,
                column: self.col,
            }
        } else {
            BlockKind::Body {
                paragraph: self.paragraph_no,
            }
        }
    }

    /// The style a paragraph starts from before any `w:pStyle`.
    fn base_paragraph_style(&self) -> Style {
        self.styles
            .default_paragraph
            .as_deref()
            .map(|id| self.styles.resolve(id))
            .unwrap_or_default()
    }

    fn flush_paragraph(&mut self, base: Option<&BlockKind>) {
        // A removed paragraph mark joins this paragraph to the next one, exactly as the
        // reader sees it once the change is applied.
        if mem::take(&mut self.merge_with_next) {
            return;
        }
        // Count every paragraph in the body, including the empty ones, so that
        // "paragraph 33" is the paragraph the writer counts in Word. Skipping the blanks
        // is cheaper but puts the number further out with every blank line in the file.
        if base.is_none() && self.table_depth == 0 {
            self.paragraph_no += 1;
        }
        let mut text = mem::take(&mut self.text);
        let spans = mem::take(&mut self.spans);
        underlined_blanks_to_underscores(&mut text, &spans);
        let fr = mem::take(&mut self.footnote_refs);
        let er = mem::take(&mut self.endnote_refs);
        let quotation = mem::take(&mut self.para_quotation);
        self.para_style = self.base_paragraph_style();
        if text.trim().is_empty() && fr.is_empty() && er.is_empty() {
            return;
        }
        let kind = self.current_kind(base);
        self.out.push(RawPara {
            kind,
            text,
            spans,
            footnote_refs: fr,
            endnote_refs: er,
            quotation,
        });
    }

    /// Are we inside a `w:r`? Distinguishes a tab character from a tab-stop declaration.
    fn inside_run(&self) -> bool {
        self.stack.iter().rev().any(|n| n.as_slice() == b"r")
    }

    fn in_run_props(&self) -> bool {
        // Revision history and drawings are skipped wholesale; the formatting they carry
        // describes something other than the text we are reading.
        if self.skip_depth > 0 {
            return false;
        }
        // `w:rPr` under `w:pPr` describes the paragraph mark, not the text runs.
        let mut saw_rpr = false;
        for name in self.stack.iter().rev() {
            match name.as_slice() {
                b"rPr" => saw_rpr = true,
                b"pPr" => return false,
                b"r" => return saw_rpr,
                b"p" => return false,
                _ => {}
            }
        }
        false
    }

    fn run(&mut self, xml: &str, base: Option<&BlockKind>) -> Result<()> {
        let mut rd = reader(xml);
        loop {
            match rd.read_event() {
                Ok(Event::Eof) => break,
                Err(e) => {
                    return Err(ReciteError::Docx(format!("malformed XML: {e}")));
                }
                Ok(Event::Start(e)) => {
                    let name = local_of(&e);
                    self.stack.push(name.clone());
                    let n = name.as_slice();
                    if SKIPPED.contains(&n) {
                        self.skip_depth += 1;
                        continue;
                    }
                    match n {
                        // Tracked changes recorded as *properties* rather than wrappers:
                        // a deleted paragraph mark, row or cell.
                        b"del" | b"ins" if self.in_paragraph_mark_properties() => {
                            if self.change_is_hidden(n) {
                                self.merge_with_next = true;
                            }
                        }
                        b"del" | b"ins" if self.in_row_properties() => {
                            if self.change_is_hidden(n) {
                                self.row_removed = true;
                            }
                        }
                        b"cellDel" | b"cellIns" if self.in_cell_properties() => {
                            if self.change_is_hidden(n) {
                                self.cell_removed = true;
                            }
                        }
                        b"del" | b"moveFrom" => self.in_del += 1,
                        b"ins" | b"moveTo" => self.in_ins += 1,
                        b"tbl" => {
                            // Remember where we were: a nested table would otherwise leave
                            // the outer table's counters — and its tracked-deletion state —
                            // wrong for everything after it.
                            self.table_stack.push((
                                self.row,
                                self.col,
                                self.row_removed,
                                self.cell_removed,
                            ));
                            self.table_depth += 1;
                            self.row = 0;
                            self.col = 0;
                        }
                        b"tr" => {
                            self.row += 1;
                            self.col = 0;
                        }
                        b"tc" => self.col += 1,
                        b"r" if self.skip_depth == 0 => {
                            self.run_style = self.para_style;
                            self.run_hidden = self.para_style.hidden;
                        }
                        b"i" if self.in_run_props() => self.run_style.italic = toggle_value(&e),
                        b"u" if self.in_run_props() => self.run_style.underline = underline_on(&e),
                        b"b" if self.in_run_props() => self.run_style.bold = toggle_value(&e),
                        b"smallCaps" if self.in_run_props() => {
                            self.run_style.small_caps = toggle_value(&e)
                        }
                        // Hidden text is never printed; do not lint it.
                        b"vanish" | b"specVanish" if self.in_run_props() => {
                            self.run_hidden = toggle_value(&e)
                        }
                        b"rStyle" if self.in_run_props() => {
                            if let Some(id) = attr(&e, "val") {
                                let s = self.styles.resolve(&id);
                                self.run_style = merge(self.run_style, s);
                                self.run_hidden = self.run_style.hidden;
                            }
                        }
                        b"pStyle" if self.skip_depth == 0 => {
                            if let Some(id) = attr(&e, "val") {
                                self.para_style = self.styles.resolve(&id);
                                self.run_style = self.para_style;
                                self.run_hidden = self.para_style.hidden;
                                self.para_quotation |= quotation_style(&id);
                            }
                        }
                        // ALWD 6.5(a) sets a block quotation in from both margins, a tab
                        // on each side. A paragraph indented on one side only is
                        // a list item or a hanging indent, not a quotation; nor is one
                        // pulled in on both sides by less than a quarter of an inch (360
                        // twentieths of a point, half a tab), which is a template's trim
                        // on its body text.
                        b"ind" if self.in_paragraph_properties() => {
                            let side = |a: &str, b: &str| {
                                attr(&e, a)
                                    .or_else(|| attr(&e, b))
                                    .and_then(|v| v.parse::<i64>().ok())
                                    .is_some_and(|v| v >= 360)
                            };
                            if side("left", "start") && side("right", "end") {
                                self.para_quotation = true;
                            }
                        }
                        b"tab" | b"ptab" | b"br" | b"cr" => {
                            // A `w:tab` inside `w:pPr/w:tabs` declares a tab stop; only a
                            // tab inside a run is a character.
                            if self.text_is_visible() && self.inside_run() {
                                self.push_text(" ");
                            }
                        }
                        b"noBreakHyphen" => {
                            if self.text_is_visible() {
                                self.push_text("-");
                            }
                        }
                        b"sym" => {
                            if self.text_is_visible() {
                                if let Some(c) = symbol_char(&e) {
                                    self.push_text(&c.to_string());
                                }
                            }
                        }
                        // A reference inside a deleted run goes with the deletion — and
                        // so does its note, which must not resurface as "unreferenced".
                        b"footnoteReference" | b"endnoteReference" => {
                            if let Some(id) = attr(&e, "id") {
                                if self.text_is_visible() {
                                    if n == b"footnoteReference" {
                                        self.footnote_refs.push(id);
                                    } else {
                                        self.endnote_refs.push(id);
                                    }
                                } else if self.skip_depth == 0 {
                                    self.suppressed_notes.push(id);
                                }
                            }
                        }
                        _ => {}
                    }
                }
                Ok(Event::End(e)) => {
                    let name = e.local_name().as_ref().to_vec();
                    let n = name.as_slice();
                    if SKIPPED.contains(&n) {
                        self.skip_depth = self.skip_depth.saturating_sub(1);
                    } else {
                        match n {
                            b"del" | b"moveFrom" => self.in_del = self.in_del.saturating_sub(1),
                            b"ins" | b"moveTo" => self.in_ins = self.in_ins.saturating_sub(1),
                            b"tbl" => {
                                self.table_depth = self.table_depth.saturating_sub(1);
                                if let Some((row, col, rr, cr)) = self.table_stack.pop() {
                                    self.row = row;
                                    self.col = col;
                                    self.row_removed = rr;
                                    self.cell_removed = cr;
                                }
                            }
                            b"tr" => self.row_removed = false,
                            b"tc" => self.cell_removed = false,
                            b"r" if self.skip_depth == 0 => {
                                self.run_style = self.para_style;
                                self.run_hidden = self.para_style.hidden;
                            }
                            // A paragraph inside a text box or a drawing does not end the
                            // paragraph that contains it.
                            b"p" if self.skip_depth == 0 => self.flush_paragraph(base),
                            _ => {}
                        }
                    }
                    self.stack.pop();
                }
                Ok(Event::Text(t)) => {
                    if !self.text_is_visible() || !self.in_text_node() {
                        continue;
                    }
                    let s = t
                        .decode()
                        .map_err(|e| ReciteError::Docx(format!("bad text node: {e}")))?;
                    self.push_text(&s);
                }
                // `&amp;` and `&#x2014;` arrive as events of their own, between the text on
                // either side; `push_text` joins the pieces back into one span.
                Ok(Event::GeneralRef(r)) => {
                    if !self.text_is_visible() || !self.in_text_node() {
                        continue;
                    }
                    let s = r
                        .decode()
                        .map_err(|e| ReciteError::Docx(format!("bad text node: {e}")))
                        .and_then(|name| {
                            escape::unescape(&format!("&{name};"))
                                .map(|s| s.into_owned())
                                .map_err(|e| ReciteError::Docx(format!("bad text node: {e}")))
                        })?;
                    self.push_text(&s);
                }
                Ok(Event::CData(t)) if self.text_is_visible() && self.in_text_node() => {
                    let s = String::from_utf8_lossy(t.as_ref()).into_owned();
                    self.push_text(&s);
                }
                _ => {}
            }
        }
        // A part that ends mid-paragraph still contributes its text.
        self.flush_paragraph(base);
        Ok(())
    }

    /// Inside `w:t`, or inside `w:delText` when deletions are being shown.
    fn in_text_node(&self) -> bool {
        match self.stack.last().map(|n| n.as_slice()) {
            Some(b"t") => true,
            Some(b"delText") => self.opts.tracked_changes == TrackedChanges::Reject,
            _ => false,
        }
    }
}

/// Write a blank as the line a reader sees.
///
/// ALWD 19.13 marks a reporter volume and page not yet assigned with three underlined
/// spaces each, between the docket number and a database citation:
/// `No. <docket>, ___ F.4th ___, <database identifier>`. 19.16(d) shows the same blank
/// in a parallel citation: `Carroll v. Carman, ___ U.S. ___, 135 S. Ct. 348`. In Word
/// each blank is spaces with underlining on, which prints as a line and reads, as text,
/// as nothing at all, so the citation became `,     U.S.    ,` and the blank was not
/// recognised as one.
/// Three or more underlined spaces in a row are turned into the underscores they look
/// like. Fewer are left alone: an underlined case name has single spaces between its words.
fn underlined_blanks_to_underscores(text: &mut String, spans: &[StyleSpan]) {
    // The spans are in order and do not overlap, so the underlined stretches are found in
    // one pass: adjacent underlined spans join, since Word splits runs wherever it likes.
    let mut runs: Vec<(usize, usize)> = Vec::new();
    let mut stretch: Option<(usize, usize)> = None;
    let close = |stretch: Option<(usize, usize)>, runs: &mut Vec<(usize, usize)>| {
        let Some((lo, hi)) = stretch else { return };
        let bytes = &text.as_bytes()[lo..hi.min(text.len())];
        let mut i = 0;
        while i < bytes.len() {
            if bytes[i] != b' ' {
                i += 1;
                continue;
            }
            let start = i;
            while i < bytes.len() && bytes[i] == b' ' {
                i += 1;
            }
            if i - start >= 3 {
                runs.push((lo + start, lo + i));
            }
        }
    };
    let underlined = spans.iter().filter(|s| s.style.underline);
    for s in underlined {
        stretch = match stretch {
            Some((lo, hi)) if hi == s.start => Some((lo, s.end)),
            other => {
                close(other, &mut runs);
                Some((s.start, s.end))
            }
        };
    }
    close(stretch, &mut runs);
    for (s, e) in runs {
        // ASCII for ASCII: the spans' offsets stay where they were.
        text.replace_range(s..e, &"_".repeat(e - s));
    }
}

/// Whether a paragraph style is one for block quotations: Word's built-in `Quote`,
/// `IntenseQuote` and `BlockText`, and the `BlockQuote` or `Quotation` of a firm's template.
fn quotation_style(id: &str) -> bool {
    let id = id.to_ascii_lowercase();
    id.contains("quot") || id == "blocktext"
}

/// Apply a character style on top of the paragraph style.
///
/// Italic, bold and small caps are *toggle* properties (ECMA-376 §17.7.3): when both the
/// paragraph style and the character style set one, the effective value is the exclusive
/// or — which is why Word's built-in Emphasis style inside an italic paragraph renders
/// upright. Underline and hidden are plain values and simply accumulate.
fn merge(base: Style, over: Style) -> Style {
    Style {
        italic: base.italic ^ over.italic,
        bold: base.bold ^ over.bold,
        underline: base.underline || over.underline,
        small_caps: base.small_caps ^ over.small_caps,
        hidden: base.hidden || over.hidden,
    }
}

// ---------------------------------------------------------------------------
// Notes parts
// ---------------------------------------------------------------------------

/// Parse `footnotes.xml` / `endnotes.xml` into id -> paragraphs with the XML reader,
/// so single-quoted attributes, whitespace around `=`, comments and namespace prefixes
/// are all handled the way an XML parser handles them. Separator pseudo-notes are
/// skipped.
fn parse_notes(
    xml: &str,
    local: &[u8],
    styles: &StyleTable,
    opts: &DocxOptions,
    is_footnote: bool,
) -> Result<Vec<(String, Vec<RawPara>)>> {
    // First pass: find each note's id and the byte span of its body, via the reader's
    // positions; the body is then handed to the ordinary paragraph parser.
    let mut rd = reader(xml);
    let mut spans: Vec<(String, usize, usize)> = Vec::new();
    let mut open: Option<(String, usize, bool)> = None; // (id, body start, separator)
    let mut depth = 0usize;
    loop {
        let pos_before = rd.buffer_position() as usize;
        match rd.read_event() {
            Ok(Event::Eof) => break,
            Err(e) => return Err(ReciteError::Docx(format!("malformed XML: {e}"))),
            Ok(Event::Start(e)) if e.local_name().as_ref() == local && open.is_none() => {
                let id = attr(&e, "id").unwrap_or_default();
                let separator = attr(&e, "type")
                    .map(|t| t == "separator" || t == "continuationSeparator")
                    .unwrap_or(false);
                open = Some((id, rd.buffer_position() as usize, separator));
                depth = 0;
            }
            Ok(Event::Start(e)) if open.is_some() && e.local_name().as_ref() == local => {
                depth += 1;
            }
            Ok(Event::End(e)) if open.is_some() && e.local_name().as_ref() == local => {
                if depth > 0 {
                    depth -= 1;
                    continue;
                }
                let (id, start, separator) = open.take().expect("open note");
                if !separator && !id.is_empty() && id != "0" && id != "-1" {
                    spans.push((id, start, pos_before));
                }
            }
            _ => {}
        }
    }
    let mut out = Vec::new();
    for (id, start, end) in spans {
        let start = source::floor_char_boundary(xml, start.min(xml.len()));
        let end = source::floor_char_boundary(xml, end.min(xml.len()).max(start));
        let inner = &xml[start..end];
        let kind = if is_footnote {
            BlockKind::Footnote { number: id.clone() }
        } else {
            BlockKind::Endnote { number: id.clone() }
        };
        let mut p = PartParser::new(styles, opts);
        p.run(inner, Some(&kind))?;
        out.push((id, p.out));
    }
    Ok(out)
}

// ---------------------------------------------------------------------------
// Entry point
// ---------------------------------------------------------------------------

/// Decode a part to text. Word writes UTF-8, but the specification permits UTF-16, and a
/// UTF-16 part read as UTF-8 is silent garbage rather than an error.
fn decode_part(buf: Vec<u8>) -> String {
    if let [0xff, 0xfe, rest @ ..] = buf.as_slice() {
        let units: Vec<u16> = rest
            .chunks_exact(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect();
        return String::from_utf16_lossy(&units);
    }
    if let [0xfe, 0xff, rest @ ..] = buf.as_slice() {
        let units: Vec<u16> = rest
            .chunks_exact(2)
            .map(|c| u16::from_be_bytes([c[0], c[1]]))
            .collect();
        return String::from_utf16_lossy(&units);
    }
    // `read_to_string` fails on invalid UTF-8; fall back to a lossy decode so a slightly
    // malformed file still lints rather than aborting the run.
    let s = match String::from_utf8(buf) {
        Ok(v) => v,
        Err(e) => String::from_utf8_lossy(e.as_bytes()).into_owned(),
    };
    s.strip_prefix('\u{feff}').map(str::to_string).unwrap_or(s)
}

/// Emit a note's paragraphs, then — recursively — any notes it references itself.
#[expect(
    clippy::too_many_arguments,
    reason = "the recursion's state, threaded by hand: both note maps, the output, its two counters and the depth"
)]
fn emit_note(
    id: &str,
    footnotes: &mut HashMap<String, Vec<RawPara>>,
    endnotes: &mut HashMap<String, Vec<RawPara>>,
    ordered: &mut Vec<RawPara>,
    fn_counter: &mut usize,
    en_counter: &mut usize,
    is_footnote: bool,
    depth: usize,
) {
    if depth > 16 {
        return;
    }
    let source = if is_footnote {
        &mut *footnotes
    } else {
        &mut *endnotes
    };
    let Some(paras) = source.remove(id) else {
        return;
    };
    // Number by reference order: that is the number the reader sees, and the file's
    // internal ids need not be sequential.
    let number = if is_footnote {
        *fn_counter += 1;
        *fn_counter
    } else {
        *en_counter += 1;
        *en_counter
    };
    let mut nested: Vec<(String, bool)> = Vec::new();
    for mut p in paras {
        p.kind = if is_footnote {
            BlockKind::Footnote {
                number: number.to_string(),
            }
        } else {
            BlockKind::Endnote {
                number: number.to_string(),
            }
        };
        nested.extend(p.footnote_refs.iter().map(|r| (r.clone(), true)));
        nested.extend(p.endnote_refs.iter().map(|r| (r.clone(), false)));
        ordered.push(p);
    }
    for (rid, is_fn) in nested {
        emit_note(
            &rid,
            footnotes,
            endnotes,
            ordered,
            fn_counter,
            en_counter,
            is_fn,
            depth + 1,
        );
    }
}

/// Read a `.docx` from its bytes.
///
/// The blocks come in reading order: each body paragraph or table cell followed by the
/// notes it refers to, numbered as the reader sees them; then the notes nothing refers to,
/// labelled by their ids; then the headers, footers and comments `opts` asks for. Every
/// block carries style information and none carries segments, because an offset into a
/// paragraph's text names no position in the XML: a finding has no line or column, and
/// [`crate::apply::rewrite`] declines to rebuild the file. `path` is kept for display.
///
/// A damaged part costs only itself. Footnotes or endnotes that do not parse are left out
/// with a warning in [`Document::warnings`]; a header, footer or comments part that does
/// not parse is left out without one. A body with markup but no text at all is read, and
/// warned about, so that an empty read never passes as clean.
///
/// # Errors
///
/// [`ReciteError::Docx`] if `bytes` is not a zip archive, if its entries together declare
/// more than `opts.max_uncompressed_bytes` uncompressed, if it has no readable
/// `word/document.xml`, or if that part is not well-formed XML.
pub fn parse(bytes: &[u8], path: Option<PathBuf>, opts: &DocxOptions) -> Result<Document> {
    use std::io::Read;

    let mut zip = ZipArchive::new(Cursor::new(bytes))
        .map_err(|e| ReciteError::Docx(format!("not a readable .docx archive: {e}")))?;

    let mut declared: u64 = 0;
    for i in 0..zip.len() {
        if let Ok(f) = zip.by_index_raw(i) {
            declared = declared.saturating_add(f.size());
        }
    }
    if declared > opts.max_uncompressed_bytes {
        return Err(ReciteError::Docx(format!(
            "archive expands to {declared} bytes, above the {} byte limit",
            opts.max_uncompressed_bytes
        )));
    }

    let names: Vec<String> = (0..zip.len())
        .filter_map(|i| zip.by_index_raw(i).ok().map(|f| f.name().to_string()))
        .collect();

    let read_part = |zip: &mut ZipArchive<Cursor<&[u8]>>, name: &str| -> Option<String> {
        let mut f = zip.by_name(name).ok()?;
        let mut buf = Vec::new();
        f.read_to_end(&mut buf).ok()?;
        Some(decode_part(buf))
    };

    let styles = read_part(&mut zip, "word/styles.xml")
        .map(|s| parse_styles(&s))
        .unwrap_or_default();

    let document_xml = read_part(&mut zip, "word/document.xml").ok_or_else(|| {
        ReciteError::Docx("archive has no word/document.xml; is this really a .docx?".into())
    })?;

    let mut warnings = Vec::new();

    let mut body = PartParser::new(&styles, opts);
    body.run(&document_xml, None)?;
    let suppressed = body.suppressed_notes.clone();
    let body_paras = body.out;
    if body_paras.is_empty() && document_xml.len() > 256 {
        warnings.push(
            "word/document.xml contains markup but no readable text; nothing was linted"
                .to_string(),
        );
    }

    // Footnotes and endnotes, keyed by id.
    let mut footnotes: HashMap<String, Vec<RawPara>> = HashMap::new();
    if opts.include_footnotes {
        if let Some(xml) = read_part(&mut zip, "word/footnotes.xml") {
            match parse_notes(
                &xml,
                b"footnote",
                &styles,
                opts,
                /* is_footnote= */ true,
            ) {
                Ok(notes) => footnotes.extend(notes),
                Err(e) => warnings.push(format!("footnotes skipped: {e}")),
            }
        }
    }
    let mut endnotes: HashMap<String, Vec<RawPara>> = HashMap::new();
    if opts.include_endnotes {
        if let Some(xml) = read_part(&mut zip, "word/endnotes.xml") {
            match parse_notes(
                &xml, b"endnote", &styles, opts, /* is_footnote= */ false,
            ) {
                Ok(notes) => endnotes.extend(notes),
                Err(e) => warnings.push(format!("endnotes skipped: {e}")),
            }
        }
    }
    // A note whose only reference was inside a tracked change we are not showing is not
    // part of the document as read.
    for id in &suppressed {
        footnotes.remove(id);
        endnotes.remove(id);
    }

    // Interleave: each body paragraph, then the notes it references, then the notes
    // those reference, in reading order.
    let mut ordered: Vec<RawPara> = Vec::new();
    let (mut fn_counter, mut en_counter) = (0usize, 0usize);
    for para in body_paras {
        let frefs = para.footnote_refs.clone();
        let erefs = para.endnote_refs.clone();
        if opts.include_tables || !matches!(para.kind, BlockKind::TableCell { .. }) {
            ordered.push(para);
        }
        for id in frefs {
            emit_note(
                &id,
                &mut footnotes,
                &mut endnotes,
                &mut ordered,
                &mut fn_counter,
                &mut en_counter,
                true,
                0,
            );
        }
        for id in erefs {
            emit_note(
                &id,
                &mut footnotes,
                &mut endnotes,
                &mut ordered,
                &mut fn_counter,
                &mut en_counter,
                false,
                0,
            );
        }
    }
    // Notes never referenced from anything we read keep their file id, marked as such.
    let mut leftover: Vec<(String, Vec<RawPara>)> = footnotes.into_iter().collect();
    leftover.sort_by_key(|(id, _)| id.parse::<i64>().unwrap_or(i64::MAX));
    for (id, paras) in leftover {
        for mut p in paras {
            p.kind = BlockKind::Footnote {
                number: format!("id {id}"),
            };
            ordered.push(p);
        }
    }
    let mut leftover: Vec<(String, Vec<RawPara>)> = endnotes.into_iter().collect();
    leftover.sort_by_key(|(id, _)| id.parse::<i64>().unwrap_or(i64::MAX));
    for (id, paras) in leftover {
        for mut p in paras {
            p.kind = BlockKind::Endnote {
                number: format!("id {id}"),
            };
            ordered.push(p);
        }
    }

    if opts.include_headers || opts.include_footers {
        let mut parts: Vec<&String> = names
            .iter()
            .filter(|n| {
                (opts.include_headers && n.starts_with("word/header"))
                    || (opts.include_footers && n.starts_with("word/footer"))
            })
            .collect();
        // header10.xml sorts before header2.xml as a string; order by the number.
        let part_number = |n: &str| -> (u8, u64) {
            let is_footer = n.starts_with("word/footer");
            let digits: String = n.chars().filter(|c| c.is_ascii_digit()).collect();
            (u8::from(is_footer), digits.parse().unwrap_or(0))
        };
        parts.sort_by_key(|n| part_number(n));
        for name in parts {
            let is_header = name.starts_with("word/header");
            if let Some(xml) = read_part(&mut zip, name) {
                let mut p = PartParser::new(&styles, opts);
                let kind = if is_header {
                    BlockKind::Header
                } else {
                    BlockKind::Footer
                };
                if p.run(&xml, Some(&kind)).is_ok() {
                    ordered.extend(p.out);
                }
            }
        }
    }

    if opts.include_comments {
        if let Some(xml) = read_part(&mut zip, "word/comments.xml") {
            let mut p = PartParser::new(&styles, opts);
            let kind = BlockKind::Comment {
                author: "unknown".into(),
            };
            if p.run(&xml, Some(&kind)).is_ok() {
                ordered.extend(p.out);
            }
        }
    }

    let blocks: Vec<Block> = ordered
        .into_iter()
        .enumerate()
        .map(|(i, p)| Block {
            index: i,
            kind: p.kind,
            text: p.text,
            spans: p.spans,
            has_style_info: true,
            segments: Vec::new(),
            quotation: p.quotation,
        })
        .collect();

    Ok(Document {
        path,
        format: SourceFormat::Docx,
        blocks,
        line_starts: Vec::new(),
        source: None,
        warnings,
        columns: Columns::default(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn style_chain_resolves_through_based_on() {
        let xml = r#"<w:styles xmlns:w="x">
          <w:style w:styleId="Base"><w:rPr><w:i/></w:rPr></w:style>
          <w:style w:styleId="Child"><w:basedOn w:val="Base"/><w:rPr><w:b/></w:rPr></w:style>
        </w:styles>"#;
        let t = parse_styles(xml);
        let s = t.resolve("Child");
        assert!(s.italic && s.bold);
    }

    #[test]
    fn style_chain_cycle_terminates() {
        let xml = r#"<w:styles xmlns:w="x">
          <w:style w:styleId="A"><w:basedOn w:val="B"/><w:rPr><w:i/></w:rPr></w:style>
          <w:style w:styleId="B"><w:basedOn w:val="A"/></w:style>
        </w:styles>"#;
        let t = parse_styles(xml);
        let _ = t.resolve("A");
    }

    #[test]
    fn toggle_off_values_disable() {
        let xml = r#"<w:styles xmlns:w="x">
          <w:style w:styleId="A"><w:rPr><w:i w:val="0"/></w:rPr></w:style>
        </w:styles>"#;
        assert!(!parse_styles(xml).resolve("A").italic);
    }

    #[test]
    fn style_revision_history_is_ignored() {
        let xml = r#"<w:styles xmlns:w="x">
          <w:style w:styleId="Changed"><w:rPr><w:i/><w:rPrChange w:id="9"><w:rPr><w:i w:val="0"/></w:rPr></w:rPrChange></w:rPr></w:style>
        </w:styles>"#;
        assert!(parse_styles(xml).resolve("Changed").italic);
    }

    fn notes(xml: &str) -> Vec<(String, Vec<RawPara>)> {
        parse_notes(
            xml,
            b"footnote",
            &StyleTable::default(),
            &DocxOptions::default(),
            true,
        )
        .expect("parse")
    }

    #[test]
    fn block_quotations_are_marked() {
        let styles = StyleTable::default();
        let opts = DocxOptions::default();
        let mut p = PartParser::new(&styles, &opts);
        let xml = r#"<w:document xmlns:w="x"><w:body>
          <w:p><w:pPr><w:ind w:left="720" w:right="720"/></w:pPr><w:r><w:t>both</w:t></w:r></w:p>
          <w:p><w:pPr><w:ind w:left="720" w:hanging="360"/></w:pPr><w:r><w:t>one</w:t></w:r></w:p>
          <w:p><w:pPr><w:ind w:left="144" w:right="144"/></w:pPr><w:r><w:t>trim</w:t></w:r></w:p>
          <w:p><w:pPr><w:pStyle w:val="BlockQuote"/></w:pPr><w:r><w:t>styled</w:t></w:r></w:p>
          <w:p><w:r><w:t>plain</w:t></w:r></w:p>
        </w:body></w:document>"#;
        p.run(xml, None).expect("parse");
        let marked: Vec<(&str, bool)> = p
            .out
            .iter()
            .map(|r| (r.text.as_str(), r.quotation))
            .collect();
        assert_eq!(
            marked,
            vec![
                ("both", true),
                ("one", false),
                ("trim", false),
                ("styled", true),
                ("plain", false)
            ]
        );
    }

    #[test]
    fn notes_skip_separators() {
        let xml = r#"<w:footnotes xmlns:w="x">
          <w:footnote w:type="separator" w:id="-1"><w:p/></w:footnote>
          <w:footnote w:type="continuationSeparator" w:id="0"><w:p/></w:footnote>
          <w:footnote w:id="2"><w:p><w:r><w:t>A</w:t></w:r></w:p></w:footnote>
          <w:footnote w:id="3"><w:p><w:r><w:t>B</w:t></w:r></w:p></w:footnote>
        </w:footnotes>"#;
        let n = notes(xml);
        assert_eq!(n.len(), 2);
        assert_eq!(n[0].0, "2");
        assert_eq!(n[0].1[0].text, "A");
    }

    #[test]
    fn notes_accept_single_quotes_spacing_and_comments() {
        let xml = "<w:footnotes xmlns:w='x'><!-- <w:footnote w:id=\"9\"> --><w:footnote\n\tw:id = '1'><w:p><w:r><w:t>Roe</w:t></w:r></w:p></w:footnote></w:footnotes>";
        let n = notes(xml);
        assert_eq!(n.len(), 1, "{n:?}");
        assert_eq!(n[0].0, "1");
        assert_eq!(n[0].1[0].text, "Roe");
    }

    #[test]
    fn notes_are_prefix_agnostic() {
        let xml = r#"<ns0:footnotes xmlns:ns0="x"><ns0:footnote ns0:id="2"><ns0:p><ns0:r><ns0:t>A</ns0:t></ns0:r></ns0:p></ns0:footnote></ns0:footnotes>"#;
        let n = notes(xml);
        assert_eq!(n.len(), 1);
        assert_eq!(n[0].0, "2");
    }

    #[test]
    fn notes_survive_truncated_input() {
        let xml =
            r#"<w:footnotes xmlns:w="x"><w:footnote w:id="2"><w:p><w:r><w:t>A</w:t></w:r></w:p>"#;
        // Either a clean error or a clean parse; never a panic.
        let _ = parse_notes(
            xml,
            b"footnote",
            &StyleTable::default(),
            &DocxOptions::default(),
            true,
        );
    }

    #[test]
    fn utf16_parts_are_decoded() {
        let text = "<a>é</a>";
        let mut le = vec![0xff, 0xfe];
        for u in text.encode_utf16() {
            le.extend_from_slice(&u.to_le_bytes());
        }
        assert_eq!(decode_part(le), text);
        let mut be = vec![0xfe, 0xff];
        for u in text.encode_utf16() {
            be.extend_from_slice(&u.to_be_bytes());
        }
        assert_eq!(decode_part(be), text);
        assert_eq!(decode_part(b"\xEF\xBB\xBF<a/>".to_vec()), "<a/>");
    }
}
