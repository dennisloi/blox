//! One row of the editor: its gutter and rails, its block's fields (or its
//! text), and what is said about it at its end.

use super::cards::{card_body, card_head, is_card, flat_card, is_comb, is_seqproc, node_color, push_card_rails, rail_cards, section_label};
use super::theme::*;
use super::Lb;
use crate::app::bufwin::View;
use crate::app::listedit::on_its_lines;
use crate::app::{App, Mode, Spot};
use crate::doc::{Block, Node, NodeKind, RowKind};
use crate::expr;
use crate::highlight::Tok;
use crate::template::{self, Cat, Emit, FieldDef, FieldKind, Seg, Template};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::Line;

/// Longest text whose operators are looked for on every drawing.
const LONGEST: usize = 2000;

/// A click past the end of a row still means its last field.
const TO_THE_RIGHT: usize = 200;

/// One window being drawn: what its rows share.
pub(super) struct Pane<'a> {
    app: &'a App,
    vw: &'a View<'a>,
    /// columns inside the frame
    width: usize,
    insert: bool,
    /// the text searched for, and whether only whole words count
    search: Option<String>,
    whole: bool,
    /// the word under the cursor (its other places are marked)
    same: Option<String>,
    /// visual mode: the rows; characters (row, field, from, to); a column
    /// (field, from, to) on every selected row
    rows: Option<(usize, usize)>,
    chars: Option<(usize, usize, usize, usize)>,
    column: Option<(usize, usize, usize)>,
    /// fields edited together (node, field)
    multi: Vec<(u64, usize)>,
}

impl<'a> Pane<'a> {
    pub fn new(app: &'a App, vw: &'a View<'a>, width: usize) -> Pane<'a> {
        let on = vw.focused;
        Pane {
            app,
            vw,
            width,
            insert: on && app.mode == Mode::Insert,
            search: app.highlight_pattern(),
            whole: app.search_word && app.mode != Mode::Search,
            same: if on { app.word_under_cursor() } else { None },
            rows: if on { app.visual_range() } else { None },
            chars: if on { app.vchar_range() } else { None },
            column: if on { app.block_cols() } else { None },
            multi: if on { app.multi_rows() } else { Vec::new() },
        }
    }

    fn matches(&self, s: &str) -> bool {
        match &self.search {
            Some(p) if self.whole => crate::app::search::has_word(s, p),
            Some(p) => s.to_ascii_lowercase().contains(p.as_str()),
            None => false,
        }
    }

    /// The characters of field `fi` on row `ri` that are selected.
    fn selected(&self, ri: usize, fi: usize) -> Option<(usize, usize)> {
        if let Some((_, _, a, b)) = self.chars.filter(|(r, f, _, _)| *r == ri && *f == fi) {
            return Some((a, b));
        }
        let (f, a, b) = self.column?;
        let (first, last) = self.rows?;
        (fi == f && (first..=last).contains(&ri)).then_some((a, b + 1))
    }

    /// Row `ri`, drawn: a line, or as many as its value goes over.
    pub fn draw(&self, ri: usize) -> Vec<Drawn> {
        let mut r = RowDraw::new(self, ri);
        r.gutter();
        let (node, blocks) = (r.node, self.app.blocks);
        match (r.row.kind, &node.kind, r.tpl) {
            (RowKind::Header, NodeKind::Raw(s), _) => r.raw(s),
            (RowKind::Header, NodeKind::Block(b), Some(t)) if template::is_comment(t) => r.comment(b),
            (RowKind::Header, NodeKind::Block(b), Some(t)) if t.cat == Cat::Section => r.section(b),
            (RowKind::Header, NodeKind::Block(b), Some(t)) => r.block(b, t),
            (RowKind::Open(bi) | RowKind::Close(bi), _, Some(t)) if blocks => r.card_section(t, bi),
            (RowKind::Open(bi) | RowKind::Close(bi), _, Some(t)) => r.body_line(t, bi),
            (RowKind::Ghost(bi), _, Some(t)) => r.ghost(t, bi),
            (RowKind::Footer, NodeKind::Block(b), Some(t)) => r.footer(b, t),
            _ => {}
        }
        r.notes();
        r.finish()
    }
}

/// A row (or a line of it), drawn.
pub(super) struct Drawn {
    pub line: Line<'static>,
    /// columns its text takes
    pub width: usize,
    /// the cursor is on it (and nothing is selected), and in which column
    pub lit: bool,
    pub cursor: Option<usize>,
    /// where its fields are, for clicks
    pub fields: Vec<Spot>,
}

/// A row being drawn.
struct RowDraw<'a> {
    p: &'a Pane<'a>,
    ri: usize,
    row: &'a crate::doc::Row,
    node: &'a Node,
    tpl: Option<&'static Template>,
    is_cur: bool,
    diags: Option<&'a Vec<(usize, Option<usize>)>>,
    /// block mode: the row is of a block drawn as a card
    card: bool,
    /// the colour of its kind, and the style of its fixed words
    col: Color,
    lit: Style,
    lb: Lb,
    cursor: Option<usize>,
    fields: Vec<Spot>,
    /// where its text starts, after the glyph or the badge
    start: usize,
    /// its lines before this one
    done: Vec<(Lb, Option<usize>, Vec<Spot>)>,
}

/// What the parts of a block's header share while it is drawn.
struct Header<'a> {
    b: &'a Block,
    t: &'static Template,
    /// a named process / instance: its name is the highlighted badge, its
    /// kind follows in plain text
    named: bool,
    /// the keyword the badge stands for, and the fixed part that has it
    kw: &'static str,
    skip_kw: Option<usize>,
    /// declarations / map lines: their run's columns (as in the file)
    run: Option<(usize, usize)>,
    /// (a pill before some of the names, `signal`, moves them by its edges)
    before: usize,
    /// the last character of the fixed part just drawn: a blank goes between
    /// it and an editable field where they would touch (`if ( a = b ) then`),
    /// on screen only
    edge: Option<char>,
    after_field: bool,
}

fn italic(c: Color) -> Style {
    Style::new().fg(c).add_modifier(Modifier::ITALIC)
}

fn bold(c: Color) -> Style {
    Style::new().fg(c).add_modifier(Modifier::BOLD)
}

fn badge(bg: Color) -> Style {
    bold(BG_DARK).bg(bg)
}

/// Characters that need a blank between them and a field.
fn touches(c: Option<char>) -> bool {
    c.is_some_and(|c| !c.is_whitespace() && !matches!(c, '.' | ';' | ','))
}

/// The first word of a fixed part (`if (` -> `if`).
fn first_word(l: &str) -> &str {
    l.trim().split(|c: char| !c.is_alphanumeric() && c != '_').next().unwrap_or("")
}

/// `…{n}…` pieces of a body's opening line: the text, and the field's number.
fn pieces(line: &str) -> Vec<(&str, Option<usize>)> {
    let mut out = Vec::new();
    let mut rest = line;
    while let Some(i) = rest.find('{') {
        let after = &rest[i + 1..];
        let Some(j) = after.find('}') else { break };
        out.push((&rest[..i], Some(after[..j].parse().unwrap_or(usize::MAX))));
        rest = &after[j + 1..];
    }
    out.push((rest, None));
    out
}

impl<'a> RowDraw<'a> {
    fn new(p: &'a Pane<'a>, ri: usize) -> RowDraw<'a> {
        let row = &p.vw.rows[ri];
        let node = p.vw.doc.node(&row.path);
        let tpl = node.tpl();
        let blocks = p.app.blocks;
        let card = blocks && tpl.is_some_and(is_card);
        let col = match tpl {
            Some(_) if is_comb(node) => COMB,
            Some(t) if blocks || matches!(t.id, "if" | "elsif") => type_color(t),
            Some(t) => cat_color(t.cat),
            None => FG,
        };
        RowDraw {
            p,
            ri,
            row,
            node,
            tpl,
            is_cur: ri == p.vw.cur.row,
            diags: p.vw.row_diags(ri),
            card,
            col,
            // on a card's bar the fixed words are light
            lit: if card && row.kind == RowKind::Header { Style::new().fg(dim(FG, 0.35)) } else { bold(col) },
            lb: Lb::new(),
            cursor: None,
            fields: Vec::new(),
            start: 0,
            done: Vec::new(),
        }
    }

    /// Goes on with the next line of the row, at column `x`.
    fn wrap(&mut self, x: usize) {
        self.done.push((std::mem::replace(&mut self.lb, Lb::new()), self.cursor.take(), std::mem::take(&mut self.fields)));
        let blocks = self.p.app.blocks;
        self.lb.push("      ", if blocks { Style::new().bg(if self.is_cur { BG_HL } else { BG }) } else { Style::new() });
        push_rails(&mut self.lb, self.p.app, self.p.vw, self.row);
        self.lb.push(" ".repeat(x.saturating_sub(self.lb.x)), Style::new());
    }

    /// The sign column, the line number (relative) and the rails of the
    /// blocks around the row.
    fn gutter(&mut self) {
        let (vw, blocks) = (self.p.vw, self.p.app.blocks);
        // block mode: the gutter keeps the background, the cards start after it
        let on = |st: Style| if blocks { st.bg(if self.is_cur { BG_HL } else { BG }) } else { st };
        let worst = self.diags.and_then(|v| v.iter().filter_map(|(i, _)| vw.diags.get(*i)).map(|d| d.sev).max());
        match worst {
            Some(s) => self.lb.push(format!("{} ", sev_sign(s)), on(Style::new().fg(sev_color(s)))),
            None => self.lb.push("  ", on(Style::new())),
        }
        if self.is_cur {
            self.lb.push(format!("{:>3} ", self.ri + 1), on(bold(ORANGE)));
        } else {
            self.lb.push(format!("{:>3} ", self.ri.abs_diff(vw.cur.row)), on(Style::new().fg(GUTTER)));
        }
        push_rails(&mut self.lb, self.p.app, vw, self.row);
    }

    /// The cursor is on the text that starts here.
    fn cursor_here(&mut self) {
        self.cursor = Some(self.lb.x + self.p.vw.cur.ch);
    }

    fn spot(&mut self, from: usize, to: usize, field: usize) {
        self.fields.push(Spot { from, to, field, ch: 0 });
    }

    /// From `x0` to the end of the row: field `fi`.
    fn rest_is(&mut self, x0: usize, fi: usize) {
        self.spot(x0, self.lb.x.max(x0 + 1) + TO_THE_RIGHT, fi);
    }

    /// The style of a text that is a whole field: searched for, or the
    /// cursor's (not while it is typed in).
    fn marked(&self, text: &str, st: Style) -> Style {
        if self.p.matches(text) {
            st.bg(SEARCH).fg(FG)
        } else if self.is_cur && !self.p.insert {
            st.bg(CHIP_FOCUS)
        } else {
            st
        }
    }

    /// Text that is no block.
    fn raw(&mut self, s: &str) {
        self.lb.push("  ", Style::new());
        if self.is_cur {
            self.cursor_here();
        }
        let len = s.chars().count();
        self.spot(self.lb.x, self.lb.x + len.max(1) + TO_THE_RIGHT, 0);
        if s.is_empty() {
            if self.is_cur {
                let words = template::triggers_in(self.p.vw.doc.ctx_at(&self.row.path));
                let hint = if words.is_empty() { "raw text".to_string() } else { format!("type a keyword: {}", words.join(" ")) };
                self.lb.push(hint, italic(COMMENT));
            }
            return;
        }
        // a row longer than the window: its start, or the part around the cursor
        let room = self.p.width.saturating_sub(self.lb.x + 2).max(24);
        let listed = if !self.is_cur && len > room { crate::app::listedit::split_list(s) } else { None };
        let (start, cut, note) = if let Some((pre, elems, post)) = &listed {
            (0, Some(format!("{pre}( {} elements ↓ ){post}", elems.len())), Some("  ␣ce edits".to_string()))
        } else if len > room {
            let (start, end) = self.part(len, room.saturating_sub(if self.is_cur { 2 } else { 18 }), self.is_cur);
            let more = if self.is_cur { "…".to_string() } else { format!("… (+{} chars)", len - end) };
            (start, Some(s.chars().skip(start).take(end - start).collect()), (end < len).then_some(more))
        } else {
            (0, None, None)
        };
        if start > 0 {
            self.lb.push("…", Style::new().fg(COMMENT));
            self.cursor = Some(self.lb.x + self.p.vw.cur.ch.saturating_sub(start));
            self.fields = vec![Spot { from: self.lb.x, to: self.lb.x + TO_THE_RIGHT, field: 0, ch: start }];
        }
        self.code(cut.as_deref().unwrap_or(s), start);
        if let Some(n) = note {
            self.lb.push(n, italic(COMMENT));
        }
    }

    /// The characters shown of a text too long for its `room`: around the
    /// cursor when it is `edited`, else its start.
    fn part(&self, len: usize, room: usize, edited: bool) -> (usize, usize) {
        let width = room.max(12);
        let start = if edited { self.p.vw.cur.ch.saturating_sub(width / 2).min(len.saturating_sub(width)) } else { 0 };
        (start, (start + width).min(len))
    }

    /// Raw text in the colours of its language (`start`: the characters cut
    /// off before it).
    fn code(&mut self, s: &str, start: usize) {
        if let Some((a, b)) = self.p.selected(self.ri, 0) {
            push_sel(&mut self.lb, s, Style::new().fg(FG).bg(CHIP), Some((a.saturating_sub(start), b.saturating_sub(start))));
            return;
        }
        let bg = if self.p.matches(s) {
            Some(SEARCH)
        } else if self.is_cur && !self.p.insert {
            Some(CHIP_FOCUS)
        } else {
            None
        };
        for (a, b, t) in crate::highlight::lex_lang(s, self.p.vw.doc.lang) {
            let mut st = tok_style(t);
            if let Some(bg) = bg {
                st = st.bg(bg);
            }
            if !self.is_cur && t == Tok::Ident && self.p.same.as_ref().is_some_and(|w| w.eq_ignore_ascii_case(&s[a..b])) {
                st = st.bg(SAME_WORD);
            }
            self.lb.push(s[a..b].to_string(), st);
        }
    }

    /// A comment row: no `--`, a soft bar, italic; TODO-style tags as badges.
    fn comment(&mut self, b: &Block) {
        let (text, path) = (b.fields[0].as_str(), &self.row.path);
        let (doc, blocks) = (self.p.vw.doc, self.p.app.blocks);
        // block mode, a doxygen header: a card of labelled fields (the row
        // being edited shows as it is)
        if let (true, false, Some((&(bi, i), up))) = (blocks, self.is_cur, path.split_last()) {
            if let Some(d) = crate::doxy::classify(doc.list(up, bi), i) {
                return self.doxygen(d);
            }
        }
        // in a port / generic map: the title of the lines under it
        if crate::app::portgroup::group_size(doc, path).is_some() && (!text.is_empty() || self.is_cur) {
            return self.group_title(text);
        }
        let color = if blocks { COMMENT_LIGHT } else { COMMENT };
        self.lb.push("▏ ", Style::new().fg(if blocks { COMMENT_LIGHT } else { dim(COMMENT, 0.2) }));
        let x0 = self.lb.x;
        if self.is_cur {
            self.cursor_here();
        }
        if !text.is_empty() {
            let st = self.marked(text, italic(color));
            push_comment(&mut self.lb, text, st);
        } else if self.is_cur {
            self.lb.push("‹comment›  (TODO FIXME NOTE HACK… are highlighted, a third - makes a section)", italic(GUTTER));
        }
        self.rest_is(x0, 0);
    }

    /// The title of the lines under it in a map: `▾ clocks ────`.
    fn group_title(&mut self, text: &str) {
        self.lb.push("▾ ", Style::new().fg(YELLOW));
        let x0 = self.lb.x;
        if self.is_cur {
            self.cursor_here();
        }
        if text.is_empty() {
            self.lb.push("‹group name›", italic(GUTTER));
        } else {
            let st = self.marked(text, bold(YELLOW));
            self.lb.push(text.to_string(), st);
        }
        self.rest_is(x0, 0);
        let fill = 40usize.saturating_sub(self.lb.x).max(3);
        self.lb.push(format!(" {}", "─".repeat(fill)), Style::new().fg(dim(YELLOW, 0.4)));
    }

    /// A row of a doxygen header: `┃ brief   what it does`.
    fn doxygen(&mut self, d: crate::doxy::Row) {
        use crate::doxy::Row as D;
        let lb = &mut self.lb;
        let bar = Style::new().fg(dim(DOC_COL, 0.55));
        let md = |lb: &mut Lb, t: &str| {
            for (piece, strong, code) in crate::doxy::md(t) {
                let st = match (strong, code) {
                    (_, true) => Style::new().fg(CYAN).bg(CHIP),
                    (true, _) => bold(YELLOW),
                    _ => Style::new().fg(FG),
                };
                lb.push(piece, st);
            }
        };
        let x0 = lb.x;
        match d {
            D::Head { file } => {
                lb.push(" DOC ", badge(DOC_COL));
                lb.push(" ", Style::new());
                lb.push(file.unwrap_or_default(), bold(FG));
            }
            D::Rule => lb.push(format!("╰{}", "─".repeat(40)), bar),
            D::Tag { tag, text, w } => {
                lb.push("┃ ", bar);
                let color = match tag.as_str() {
                    "warning" | "attention" | "bug" => RED,
                    "todo" | "note" => YELLOW,
                    _ => DOC_COL,
                };
                lb.push(format!("{tag:<w$}"), bold(color));
                if tag == "brief" {
                    lb.push(text, bold(FG));
                } else {
                    md(lb, &text);
                }
            }
            D::Cont { text, w } => {
                lb.push("┃ ", bar);
                lb.push(" ".repeat(w), Style::new());
                md(lb, &text);
            }
            D::Blank => lb.push("┃", bar),
        }
        self.rest_is(x0, 0);
    }

    /// A section's banner: `§ title ━━━━`.
    fn section(&mut self, b: &Block) {
        let title = b.fields[0].as_str();
        self.lb.push(if self.node.folded { "▸ " } else { "§ " }, bold(BLUE));
        let x0 = self.lb.x;
        if self.is_cur {
            self.cursor_here();
        }
        if title.is_empty() {
            self.lb.push("‹section title›", italic(COMMENT));
        } else {
            let st = self.marked(title, bold(FG));
            self.lb.push(title.to_string(), st);
        }
        self.spot(x0, self.lb.x + TO_THE_RIGHT, 0);
        let fill = 64usize.saturating_sub(self.lb.x).max(3);
        self.lb.push(format!(" {}", "━".repeat(fill)), Style::new().fg(dim(BLUE, 0.4)));
        if self.node.folded {
            let n = b.bodies[0].iter().filter(|c| !c.is_trivially_empty()).count();
            self.lb.push(format!(" ⋯ {n} items"), Style::new().fg(COMMENT));
        }
    }

    /// A block's own row: its badge or glyph, the fixed words, the fields,
    /// the comment at its end.
    fn block(&mut self, b: &'a Block, t: &'static Template) {
        let mut h = self.header(b, t);
        self.badge(&h);
        self.start = self.lb.x;
        let mut fi = 0;
        for (si, seg) in t.header.iter().enumerate() {
            match seg {
                Seg::Lit(l) => self.fixed(&mut h, si, l),
                Seg::Body(n, with, without) => self.fixed(&mut h, si, if b.bodies[*n].is_empty() { without } else { with }),
                // (a card says INSTANCE, and nothing of the usual library)
                Seg::Work if self.card || b.own_library(fi) => {}
                Seg::Work => self.lb.push("work.", self.lit),
                Seg::Ui(l) => self.lb.push(*l, italic(COMMENT)),
                Seg::Mirror(i, p) => {
                    if let Some(v) = b.fields.get(*i).filter(|v| !v.is_empty()) {
                        self.lb.push(format!("{p}{v}"), self.lit);
                    }
                }
                Seg::Field(fd) => {
                    self.field(&mut h, si, fi, fd);
                    fi += 1;
                }
            }
        }
        if let Some(text) = &b.trail {
            self.trail(text, b.fields.len());
        }
        if self.node.folded {
            let n = self.p.vw.compiled.map.get(&self.node.id).map(|m| m.last - m.first + 1).unwrap_or(0);
            self.lb.push(format!("  ⋯ {n} lines"), Style::new().fg(COMMENT));
        }
    }

    fn header(&self, b: &'a Block, t: &'static Template) -> Header<'a> {
        let kw = if t.id == "pkgbody" { t.title } else { t.title.split(' ').next().unwrap_or("") };
        // the keyword the badge stands for (wherever the header has it)
        let has_kw = |sg: &Seg| matches!(sg, Seg::Lit(l) if first_word(l).eq_ignore_ascii_case(kw) || l.trim() == kw);
        let siblings = self.row.path.split_last().map(|(&(bi, i), up)| (self.p.vw.doc.list(up, bi), i));
        let run = siblings.filter(|_| crate::compile::aligned_decl(t.id)).and_then(|(l, i)| crate::compile::align_runs(l).get(i).copied().flatten());
        let first_set = |n: &Node| matches!(&n.kind, NodeKind::Block(b) if !b.fields[0].is_empty());
        let shifted = self.p.app.blocks && t.name > 0 && run.is_some() && !first_set(self.node) && siblings.is_some_and(|(l, _)| l.iter().any(first_set));
        Header {
            b,
            t,
            named: self.card && matches!(t.id, "process" | "seqproc" | "seqproc_all" | "instance" | "compinst" | "plaininst") && b.fields.first().is_some_and(|s| !s.trim().is_empty()),
            kw,
            skip_kw: if self.card { t.header.iter().position(has_kw) } else { None },
            run,
            before: if shifted { 2 } else { 0 },
            edge: None,
            after_field: false,
        }
    }

    /// What a block's row starts with. Block mode: a card starts with its
    /// kind as a badge, which stands for the keyword the header begins with.
    fn badge(&mut self, h: &Header) {
        let folded = self.node.folded;
        if !self.card {
            // (nothing below it: `with s select y <= a when others;`)
            let NodeKind::Block(b) = &self.node.kind else { return };
            let single = h.t.bodies.iter().zip(&b.bodies).all(|(d, l)| !d.ghost && l.is_empty());
            let glyph = match (single, folded) {
                (true, _) => "▪ ",
                (_, true) => "▸ ",
                _ => "╭ ",
            };
            return self.lb.push(glyph, Style::new().fg(self.col));
        }
        if !h.named {
            let kind = match h.t.id {
                "instance" => "INSTANCE".to_string(),
                "compinst" | "plaininst" => "COMPONENT".to_string(),
                _ => h.t.title.to_uppercase(),
            };
            self.lb.push(format!(" {kind} "), badge(self.col));
        }
        // a named one: its name's pill starts under the bar's column (the rails below)
        self.lb.push(if folded { " ▸ " } else if h.named { "" } else { " " }, Style::new().fg(FG));
    }

    /// Fixed part `si` of a header.
    fn fixed(&mut self, h: &mut Header, si: usize, l: &str) {
        let x = self.fixed_text(h, si, l);
        if !x.is_empty() {
            if h.after_field && !self.p.app.blocks && touches(x.chars().next()) {
                self.lb.push(" ", Style::new());
            }
            h.edge = x.chars().last();
            self.lb.push(x, self.lit);
        }
        h.after_field = false;
    }

    /// A fixed part as shown: in a card without the keyword the badge stands
    /// for, and without the words that only close the header (`then`, `is`,
    /// `loop`).
    fn fixed_text(&self, h: &Header, si: usize, l: &str) -> String {
        let mut x = l.to_string();
        if Some(si) == h.skip_kw {
            let lead = x.len() - x.trim_start().len();
            x = x[lead + h.kw.len().min(x.len() - lead)..].trim().to_string();
        }
        if !self.p.app.blocks {
            return x;
        }
        // no `;` or `,` at the end of a row
        if si + 1 == h.t.header.len() {
            x = x.trim_end().trim_end_matches([';', ',']).to_string();
        }
        if self.card {
            if x.trim().eq_ignore_ascii_case(": entity") || x.trim().eq_ignore_ascii_case(": component") {
                x = if h.named { " ".into() } else { " : ".into() };
            }
            for w in ["then", "is", "loop", "generate"] {
                let low = x.trim_end().to_ascii_lowercase();
                if low == w || low.ends_with(&format!(" {w}")) {
                    x = x.trim_end()[..x.trim_end().len() - w.len()].trim_end().to_string();
                }
            }
        }
        match h.t.id {
            // a condition without the parentheses around it
            "if" | "elsif" => x.replace(['(', ')'], "").trim().to_string(),
            // a clocked process shows its clock (the sensitivity list is the
            // process's business)
            "seqproc" if x.contains("process") => "clock".into(),
            "seqproc" => x.replace(['(', ')'], "").trim().to_string(),
            "seqproc_all" if x.contains("process") => String::new(),
            "forgen" | "ifgen" => x.replace(" : for ", " : ").replace(" : if ", " : "),
            // the badge says what it is
            "plaininst" => " ".into(),
            // the badge says what it is, the section below what it takes
            "record" => String::new(),
            "function" | "procedure" | "funcdecl" | "procdecl" if x.trim() == "return" => "→".into(),
            "function" | "procedure" | "funcdecl" | "procdecl" => x.trim_end_matches('(').trim_end().to_string(),
            _ => x,
        }
    }

    /// Field `fi` of a header (its part `si`).
    fn field(&mut self, h: &mut Header, si: usize, fi: usize, fd: &FieldDef) {
        let v = h.b.fields.get(fi).map(|s| s.as_str()).unwrap_or("");
        // block mode: fields are pills (a space of their colour around them)
        let pill = self.p.app.blocks;
        // what may stand before the name (`signal`, `impure`): offered on the
        // cursor's row only
        if fd.optional && v.is_empty() && fi < h.t.name && !self.is_cur {
            return;
        }
        // printed on the line that ends the parameters
        if matches!(fd.emit, Emit::Without(n) if !h.b.bodies[n].is_empty()) {
            self.lb.push(if pill { " →" } else { "  → " }, Style::new().fg(COMMENT));
            h.edge = None;
        }
        if touches(h.edge.take()) && !pill {
            self.lb.push(" ", Style::new());
        }
        h.after_field = true;
        // on a line of its own
        if let Some(p) = fd.prefix.strip_prefix('\n').filter(|_| !(fd.optional && v.is_empty())) {
            self.wrap(self.start);
            self.lb.push(p, self.lit);
        }
        let (x0, before) = (self.lb.x, self.done.len());
        let st = self.field_style(h, fi, fd, v);
        if v.is_empty() {
            self.placeholder(h, fi, fd, st);
        } else {
            self.value(fi, fd, v, st);
            // a label just before the keyword loses its `: ` with it
            let dropped = h.skip_kw == Some(si + 1) || (h.named && fi == 0);
            if !fd.suffix.is_empty() && !dropped {
                if fd.suffix.starts_with(')') && !pill {
                    self.lb.push(" ", Style::new());
                }
                self.lb.push(fd.suffix, self.lit);
                // `main : process`: the suffix's own blank is enough
                if fd.suffix.ends_with(' ') {
                    h.after_field = false;
                }
            }
        }
        // (what follows it starts its last line)
        h.after_field &= fd.emit != Emit::Below || self.done.len() == before;
        // the columns of its run
        let col = match h.run {
            Some((nw, _)) if fi == h.t.name => nw.saturating_sub(crate::compile::lead_len(self.node)) + h.before,
            Some((_, mw)) if crate::compile::mode_field(h.t) == Some(fi) => mw,
            _ => 0,
        };
        let end = x0 + col + fd.prefix.chars().count() + fd.suffix.chars().count() + 2 * usize::from(pill);
        if self.lb.x < end && self.done.len() == before {
            self.lb.push(" ".repeat(end - self.lb.x), Style::new());
        }
        if h.named && fi == 0 {
            let kind = match h.t.id {
                "instance" => "instance",
                "compinst" | "plaininst" => "component",
                "process" => "process",
                _ => "sequential process",
            };
            self.lb.push(format!(" {kind} "), Style::new().fg(COMMENT));
        }
    }

    /// The cursor is in field `fi`.
    fn focused(&self, fi: usize) -> bool {
        self.is_cur && self.p.vw.cur.field == fi
    }

    fn field_style(&self, h: &Header, fi: usize, fd: &FieldDef, v: &str) -> Style {
        if self.focused(fi) {
            return if self.p.insert { Style::new().fg(FG).bg(CHIP_EDIT) } else { badge(self.col).add_modifier(Modifier::UNDERLINED) };
        }
        if self.p.multi.contains(&(self.node.id, fi)) {
            return Style::new().fg(FG).bg(CHIP_EDIT).add_modifier(Modifier::UNDERLINED);
        }
        let err = self.diags.is_some_and(|d| d.iter().any(|(_, f)| *f == Some(fi)));
        let mut st = if h.named && fi == 0 && !err {
            badge(self.col)
        } else {
            let color = match &fd.kind {
                FieldKind::Type => CYAN,
                FieldKind::Choice(_) => MAGENTA,
                _ => FG,
            };
            Style::new().fg(color).bg(CHIP)
        };
        if err {
            st = st.fg(RED).add_modifier(Modifier::UNDERLINED);
        }
        if self.p.matches(v) {
            st = st.bg(SEARCH).fg(FG);
        }
        st
    }

    /// An empty field: `‹name›` (`‹name?›` for one that may stay empty).
    fn placeholder(&mut self, h: &Header, fi: usize, fd: &FieldDef, st: Style) {
        let (focused, pill) = (self.focused(fi), self.p.app.blocks);
        if focused {
            self.cursor = Some(self.lb.x + usize::from(pill));
        }
        let inferred = if h.t.id == "architecture" && fi == 1 { self.p.vw.doc.entity_before(self.row.path[0].1) } else { None };
        let text = match inferred {
            Some(e) => format!("‹{e}›"),
            None if fd.optional => format!("‹{}?›", fd.name),
            None => format!("‹{}›", fd.name),
        };
        let mut st = st.fg(if focused && !self.p.insert { BG_DARK } else { COMMENT }).add_modifier(Modifier::ITALIC);
        let ghost = fd.optional && !focused;
        if ghost {
            st = st.bg(BG).fg(GUTTER);
        }
        // keep the ghost apart from the text it sits next to
        let apart = ghost && !pill;
        if apart && !fd.prefix.is_empty() {
            self.lb.push(" ", Style::new());
        }
        if pill {
            self.lb.push(" ", st);
        }
        self.spot(self.lb.x, self.lb.x + text.chars().count(), fi);
        self.lb.push(text, st);
        if pill {
            self.lb.push(" ", st);
        }
        if apart && fd.prefix.is_empty() && !fd.suffix.is_empty() {
            self.lb.push(" ", Style::new());
        }
    }

    /// A field's value, after its prefix.
    fn value(&mut self, fi: usize, fd: &FieldDef, v: &str, st: Style) {
        let pill = self.p.app.blocks;
        if !fd.prefix.is_empty() && !fd.prefix.starts_with('\n') {
            self.lb.push(fd.prefix, self.lit);
            if fd.prefix.ends_with('(') && !pill {
                self.lb.push(" ", Style::new());
            }
        }
        let below = fd.emit == Emit::Below && v.contains('\n');
        let lines = expr::lines_in(v, below);
        let (x0, start) = (self.lb.x + usize::from(pill), self.start + usize::from(pill));
        let room = self.p.width.saturating_sub(x0 + 4 + fd.suffix.chars().count()).max(24);
        // (what hangs from the statement has more room)
        let more = |l: &expr::Part| (x0 + l.indent).saturating_sub(l.column(x0, start));
        if lines.iter().any(|l| l.indent + l.b - l.a > room + more(l)) || !on_its_lines(v) {
            self.pad(pill, st);
            self.long_value(fi, fd, v, room, st);
            return self.pad(pill, st);
        }
        let styles = self.text_styles(fi, fd, v, st);
        let ends = lines[1..].iter().map(|l| l.from - 1).chain([v.chars().count()]);
        for (l, end) in lines.iter().zip(ends) {
            if l.from > 0 || below {
                self.wrap(l.column(x0, start) - usize::from(pill));
            }
            self.pad(pill, st);
            if self.focused(fi) && (l.from..=end).contains(&self.p.vw.cur.ch) {
                self.cursor = Some(self.lb.x + self.p.vw.cur.ch - l.from);
            }
            self.fields.push(Spot { from: self.lb.x, to: self.lb.x + end - l.from + 1, field: fi, ch: l.from });
            self.text(v, (l.from, end), &styles);
            self.pad(pill, st);
        }
        if below {
            self.wrap(self.start);
        }
    }

    /// A blank of the colour of the field, before and after it (block mode).
    fn pad(&mut self, pill: bool, st: Style) {
        if pill {
            self.lb.push(" ", st);
        }
    }

    /// A value longer than the window (a ROM's contents): its elements are
    /// under the row, or the part around the cursor when it is edited, else
    /// its start.
    fn long_value(&mut self, fi: usize, fd: &FieldDef, v: &str, room: usize, st: Style) {
        let (focused, len) = (self.focused(fi), v.chars().count());
        let list = if focused { None } else { crate::app::listedit::split_list(v) };
        if let Some((pre, elems, post)) = list {
            self.spot(self.lb.x, self.lb.x + 20, fi);
            self.lb.push(format!("{pre}( {} elements ↓ ){post}", elems.len()), st);
            self.lb.push("  ␣ce edits", italic(COMMENT));
            return;
        }
        let elems = if v.trim_start().starts_with('(') { v.matches("=>").count().max(v.matches(',').count() + 1) } else { 0 };
        let more = |n: usize| if elems > 1 { format!(" (+{n} chars, {elems} elements)") } else { format!(" (+{n} chars)") };
        let taken = if focused { 2 } else { more(len).chars().count() + 1 };
        let (start, end) = self.part(len, room.saturating_sub(taken), focused);
        if start > 0 {
            self.lb.push("…", Style::new().fg(COMMENT));
        }
        if focused {
            self.cursor = Some(self.lb.x + self.p.vw.cur.ch.saturating_sub(start));
        }
        self.fields.push(Spot { from: self.lb.x, to: self.lb.x + end - start + 1, field: fi, ch: start });
        let styles = self.text_styles(fi, fd, v, st);
        self.text(v, (start, end), &styles);
        if end < len {
            self.lb.push("…", Style::new().fg(COMMENT));
            if !focused {
                self.lb.push(more(len - end), italic(COMMENT));
            }
        }
    }

    /// The styles of field `fi`'s characters: operators in the colour of what
    /// they do, what is in parentheses a shade lighter; over that the places
    /// of the word under the cursor, and what is selected.
    fn text_styles(&self, fi: usize, fd: &FieldDef, v: &str, st: Style) -> Vec<Style> {
        let focused = self.focused(fi);
        let mut of = vec![st; v.chars().count()];
        // (nothing over the red of an error, over what was searched for)
        let plain = st.fg == Some(RED) || self.p.matches(v) || of.len() > LONGEST;
        if matches!(fd.kind, FieldKind::Expr) && self.p.vw.doc.lang == crate::lang::Lang::Vhdl && !plain {
            self.operators(v, focused, &mut of);
        }
        let sel = self.p.selected(self.ri, fi);
        match (&self.p.same, sel) {
            (_, Some((a, b))) => of.iter_mut().take(b).skip(a).for_each(|s| *s = Style::new().bg(MAGENTA).fg(BG_DARK)),
            (Some(w), None) if !focused && !self.p.matches(v) => {
                for (a, b) in words(v).filter(|(a, b)| v[*a..*b].eq_ignore_ascii_case(w)) {
                    let (a, n) = (v[..a].chars().count(), v[a..b].chars().count());
                    of[a..a + n].iter_mut().for_each(|s| *s = s.bg(SAME_WORD).add_modifier(Modifier::BOLD));
                }
            }
            _ => {}
        }
        of
    }

    /// The characters `from..to` of a value.
    fn text(&mut self, v: &str, (from, to): (usize, usize), of: &[Style]) {
        let mut run = String::new();
        for (i, c) in v.chars().enumerate().take(to).skip(from) {
            // (a line end, in a value too long for its lines)
            run.push(if c == '\n' { ' ' } else { c });
            if i + 1 == to || of[i + 1] != of[i] {
                self.lb.push(std::mem::take(&mut run), of[i]);
            }
        }
    }

    /// The styles of an expression's characters (`of`: the field's own).
    fn operators(&self, v: &str, focused: bool, of: &mut [Style]) {
        use crate::expr::{Does, Paint};
        // the field with the cursor, in the text layer: the operand it is on
        // (what `io` takes) keeps the line under it
        let typing = focused && self.p.insert;
        let chosen = focused && !typing;
        if chosen && self.p.app.textmode {
            let tree = expr::parse(v);
            if let Some((a, b)) = tree.has_ops().then(|| expr::operand(&tree, self.p.vw.cur.ch, 0, false)).flatten() {
                for (_, s) in of.iter_mut().enumerate().filter(|(i, _)| !(a..b).contains(i)) {
                    *s = s.remove_modifier(Modifier::UNDERLINED);
                }
            }
        }
        for (a, b, paint) in expr::paint(v) {
            for s in &mut of[a..b] {
                *s = match paint {
                    Paint::Operator(_) if chosen => s.bg(dim(self.col, 0.3)),
                    Paint::Operator(does) => {
                        let c = match does {
                            Does::Logic => MAGENTA,
                            Does::Compare => BLUE,
                            Does::Calculate => ORANGE,
                            Does::Join => TEAL,
                        };
                        let s = s.fg(c).add_modifier(Modifier::BOLD);
                        if self.p.app.blocks && !typing { s.bg(card_head(c)) } else { s }
                    }
                    Paint::Operand(n) if n > 0 && !focused && self.p.app.blocks => s.bg(lighten(CHIP, 12 * n.min(5) as u8)),
                    Paint::Operand(_) => *s,
                };
            }
        }
    }

    /// The comment at the end of a row (its `--` is implied): field `fi`.
    fn trail(&mut self, text: &str, fi: usize) {
        self.lb.push("  ", Style::new());
        let x0 = self.lb.x;
        let focused = self.focused(fi);
        if focused {
            self.cursor_here();
        }
        let st = italic(if self.p.app.blocks { COMMENT_LIGHT } else { COMMENT });
        let st = if focused && !self.p.insert { st.bg(CHIP_EDIT).fg(FG) } else { st };
        if !text.is_empty() {
            push_comment(&mut self.lb, text, st);
        } else if focused {
            self.lb.push("‹comment›", italic(GUTTER));
        }
        self.rest_is(x0, fi);
    }

    /// The line of the text that opens or closes body `bi`.
    fn fixed_line(&self, t: &'static Template, bi: usize) -> &'static str {
        let bd = &t.bodies[bi];
        let text = if self.row.kind == RowKind::Open(bi) { bd.open } else { bd.close };
        text.split('\n').nth(self.row.sub).unwrap_or("")
    }

    fn node_fields(&self) -> &'a [String] {
        match &self.node.kind {
            NodeKind::Block(b) => &b.fields,
            NodeKind::Raw(_) => &[],
        }
    }

    /// Block mode: the line that opens a body is a section label in the card,
    /// under the card's own bar.
    fn card_section(&mut self, t: &'static Template, bi: usize) {
        let fields = self.node_fields();
        let value = |n: Option<usize>| n.and_then(|n| fields.get(n)).map(|v| v.trim()).unwrap_or("");
        let full: String = pieces(self.fixed_line(t, bi)).into_iter().map(|(text, n)| format!("{text}{}", value(n))).collect();
        let tr = full.trim();
        let col = self.col;
        let label = italic(dim(col, 0.25));
        // an `if`'s own `else`: in the column of its IF (its bar is that column)
        if !(t.id == "if" && tr == "else") {
            self.lb.push("▌ ", Style::new().fg(dim(col, 0.35)).bg(card_body(col)));
        }
        // the `if`s a template holds as its own rows (a clocked process:
        // `if rising_edge(clk)`, `if (rst = '0')`, `else`) look like every
        // other `if`, nested as they are: the bar of each `if` around runs on
        // through them
        let depth = full.chars().take_while(|c| *c == ' ').count().saturating_sub(2) / 2;
        let ifcol = template::by_id("if").map(type_color).unwrap_or(col);
        let if_rails = |lb: &mut Lb| {
            for _ in 0..depth {
                lb.push("▌ ", Style::new().fg(dim(ifcol, 0.35)).bg(card_body(ifcol)));
            }
        };
        if is_seqproc(t) {
            // the two branches of a clocked process, by name
            self.lb.push(t.bodies[bi].label.to_string(), label);
        } else if let Some(cond) = tr.strip_prefix("if ").and_then(|c| c.strip_suffix(" then")) {
            if_rails(&mut self.lb);
            self.lb.push(" IF ", badge(ifcol));
            self.lb.push(" ", Style::new());
            self.lb.push(cond.to_string(), Style::new().fg(FG).bg(card_head(ifcol)));
        } else if tr == "else" {
            // a branch, as ELSIF is
            if_rails(&mut self.lb);
            self.lb.push(" ELSE ", badge(ifcol));
        } else {
            self.lb.push(section_label(&full), label);
        }
    }

    /// The line that opens or closes a body, as it is written; `{n}`
    /// references show the field's value, or its placeholder.
    fn body_line(&mut self, t: &'static Template, bi: usize) {
        self.lb.push(if self.row.sub == 0 { "├ " } else { "│ " }, Style::new().fg(self.col));
        let fields = self.node_fields();
        for (text, n) in pieces(self.fixed_line(t, bi)) {
            self.lb.push(text.to_string(), self.lit);
            let Some(n) = n else { continue };
            match fields.get(n).map(|v| v.trim()).filter(|v| !v.is_empty()) {
                Some(v) => self.lb.push(v.to_string(), Style::new().fg(FG)),
                None => {
                    let name = t.field_defs().nth(n).map(|f| f.name).unwrap_or("?");
                    self.lb.push(format!("‹{name}›"), italic(COMMENT));
                }
            }
        }
    }

    /// A body that is not there yet: `+ generics`.
    fn ghost(&mut self, t: &'static Template, bi: usize) {
        self.lb.push("  ", Style::new());
        self.lb.push(format!("+ {}", t.bodies[bi].label), italic(if self.is_cur { COMMENT } else { GUTTER }));
        if self.is_cur {
            self.lb.push("   i/o: add", Style::new().fg(GUTTER));
        }
    }

    /// `end process main;`
    fn footer(&mut self, b: &Block, t: &'static Template) {
        let mut s = String::new();
        for seg in t.footer {
            match seg {
                Seg::Lit(l) => s.push_str(l),
                Seg::Mirror(i, p) => {
                    if let Some(v) = b.fields.get(*i).filter(|v| !v.trim().is_empty()) {
                        s.push_str(p);
                        s.push_str(v.trim());
                    }
                }
                Seg::Field(_) | Seg::Ui(_) | Seg::Work | Seg::Body(..) => {}
            }
        }
        if self.p.app.blocks {
            self.lb.push("  ", Style::new());
            self.lb.push(s, italic(dim(self.col, 0.45)));
        } else {
            self.lb.push("╰ ", Style::new().fg(self.col));
            self.lb.push(s, Style::new().fg(dim(self.col, 0.35)));
        }
    }

    /// What it is at the waveform's cursor.
    fn values(&mut self) {
        use crate::live::notes::Is;
        let Some(n) = self.p.app.live.note(self.node.id, self.row.kind).filter(|n| !n.quiet || self.is_cur) else { return };
        // (of the lines before a body the last: `if (rst = '1') then`)
        if self.p.vw.rows.get(self.ri + 1).is_some_and(|r| (r.id, r.kind) == (self.row.id, self.row.kind)) {
            return;
        }
        let (sign, c) = match n.is {
            Is::Value => ("", CYAN),
            Is::Yes => ("✓ ", GREEN),
            Is::No => ("✗ ", RED),
            Is::Unknown => ("? ", COMMENT_LIGHT),
        };
        let c = if n.quiet { COMMENT } else { c };
        self.lb.push(format!("   {sign}"), Style::new().fg(c));
        self.lb.push(n.text.clone(), Style::new().fg(if n.is == Is::Value { dim(c, 0.15) } else { dim(FG_DARK, 0.25) }));
    }

    /// What is said about the row at its end: an addon's marks, the port it
    /// connects, its first diagnostic.
    fn notes(&mut self) {
        let (app, vw, id) = (self.p.app, self.p.vw, self.node.id);
        self.values();
        if self.row.kind == RowKind::Header && vw.focused {
            if let Some(m) = app.built.mark(id) {
                use crate::app::results::How;
                let c = match m.how {
                    How::Fails => RED,
                    How::Close => YELLOW,
                    How::Limits => COMMENT_LIGHT,
                };
                let old = if m.old { " (before the change)" } else { "" };
                self.lb.push(format!("  ◷ {}{old}", m.text), Style::new().fg(if m.old { dim(c, 0.45) } else { c }));
            }
            for (m, c) in crate::addon::marks(&app.addon, id).into_iter().chain(crate::addons::all().flat_map(|a| a.marks(app, id))) {
                self.lb.push(format!("  {m}"), Style::new().fg(c));
            }
        }
        // the selected port / generic map line: what the entity says about it
        if let Some((_, hint)) = app.port_hint.as_ref().filter(|(at, _)| self.is_cur && vw.focused && *at == id) {
            self.lb.push(format!("   {hint}"), italic(dim(CYAN, 0.35)));
        }
        // like neovim's virtual text; not on the line being typed
        if self.is_cur && self.p.insert {
            return;
        }
        if let Some(d) = self.diags.and_then(|v| v.first()).and_then(|(i, _)| vw.diags.get(*i)) {
            self.lb.push(format!("   ■ {}", d.msg.lines().next().unwrap_or("")), Style::new().fg(dim(sev_color(d.sev), 0.25)));
        }
    }

    /// Block mode: the background of the card the row is in. A card's header
    /// is its bar, its own fixed rows its body; anything else sits in the
    /// body of the card around it.
    fn tint(&self) -> Option<Color> {
        if !self.p.app.blocks {
            return None;
        }
        let around = rail_cards(self.p.vw, self.row).last().filter(|(_, flat)| !flat).map(|(c, _)| card_body(*c));
        let own = Some(card_body(node_color(self.node).unwrap_or(FG)));
        match (self.row.kind, self.card) {
            (RowKind::Header, true) => own,
            (RowKind::Header | RowKind::Ghost(_), _) | (_, false) => around,
            _ if self.tpl.is_some_and(flat_card) => None,
            _ => own,
        }
    }

    fn finish(mut self) -> Vec<Drawn> {
        let p = self.p;
        let tint = self.tint();
        let lit = self.is_cur && p.rows.is_none();
        let bg = if lit {
            Some(match tint {
                Some(t) => lighten(t, if p.vw.focused { 22 } else { 10 }),
                None if p.vw.focused => BG_HL,
                None => BG_RANGE,
            })
        } else if p.column.is_none() && p.rows.is_some_and(|(a, b)| (a..=b).contains(&self.ri)) {
            Some(VISUAL)
        } else if p.multi.iter().any(|(id, _)| *id == self.node.id) {
            Some(BG_RANGE)
        } else {
            tint
        };
        self.done.push((self.lb, self.cursor, self.fields));
        let drawn = |(lb, cursor, fields): (Lb, Option<usize>, Vec<Spot>)| {
            let line = Line::from(lb.spans);
            Drawn {
                line: match bg {
                    Some(bg) => line.style(Style::new().bg(bg)),
                    None => line,
                },
                width: lb.x,
                lit,
                cursor: cursor.filter(|_| lit),
                fields,
            }
        };
        self.done.into_iter().map(drawn).collect()
    }
}

/// The rails of the blocks around a row (block mode: the bars of the cards).
pub(super) fn push_rails(lb: &mut Lb, app: &App, vw: &View, row: &crate::doc::Row) {
    if app.blocks {
        return push_card_rails(lb, vw, row);
    }
    for c in &row.rails {
        lb.push("│ ", Style::new().fg(dim(cat_color(*c), 0.45)));
    }
}

/// The words of a text (bytes).
fn words(v: &str) -> impl Iterator<Item = (usize, usize)> + '_ {
    let mut at = 0;
    v.split(|c: char| !c.is_alphanumeric() && c != '_').filter_map(move |w| {
        let a = at + v[at..].find(w)?;
        at = a + w.len();
        (!w.is_empty()).then_some((a, at))
    })
}

/// A field value, with the characters `sel` (from, to) selected.
fn push_sel(lb: &mut Lb, v: &str, st: Style, sel: Option<(usize, usize)>) {
    match sel {
        None => lb.push(v.to_string(), st),
        Some((a, b)) => {
            let chars: Vec<char> = v.chars().collect();
            let (a, b) = (a.min(chars.len()), b.min(chars.len()));
            lb.push(chars[..a].iter().collect::<String>(), st);
            lb.push(chars[a..b].iter().collect::<String>(), Style::new().bg(MAGENTA).fg(BG_DARK));
            lb.push(chars[b..].iter().collect::<String>(), st);
        }
    }
}

/// Comment text with TODO / FIXME / NOTE… tags as coloured badges; the text
/// after a tag takes the tag's colour (todo-comments.nvim style).
pub(super) fn push_comment(lb: &mut Lb, text: &str, base: Style) {
    let tags = crate::highlight::tags(text);
    let mut last = 0;
    let mut after: Option<Color> = None;
    for (a, b, tag) in tags {
        if a > last {
            let st = match after {
                Some(c) => base.fg(c),
                None => base,
            };
            lb.push(text[last..a].to_string(), st);
        }
        let c = tag_color(tag);
        lb.push(text[a..b].to_string(), Style::new().bg(c).fg(BG_DARK).add_modifier(Modifier::BOLD));
        after = Some(c);
        last = b;
    }
    if last < text.len() {
        let st = match after {
            Some(c) => base.fg(c),
            None => base,
        };
        lb.push(text[last..].to_string(), st);
    }
}
