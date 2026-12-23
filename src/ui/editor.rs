//! The editor: one window's rows, as lines or as cards (block mode). `row.rs`
//! draws a row, `cards.rs` what makes blocks look like cards.

use super::cards::{card_chain, card_ends, card_widths, draw_ends, fill_cards, gap_before, hidden_row, push_card_rails};
use super::row::{push_rails, Pane};
use super::theme::*;
use super::Lb;
use crate::app::bufwin::{buf_name, View};
use crate::app::listedit::{on_its_lines, GRID_MAX};
use crate::app::{App, ClickRows, Mode, Spot};
use crate::doc::{NodeKind, RowKind};
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Paragraph};
use ratatui::Frame;

/// A row whose value is a list longer than the window: its elements (shown
/// as a grid under the row; `␣ce` edits them one per line).
pub(super) fn row_list(vw: &View, ri: usize, room: usize) -> Option<Vec<String>> {
    let r = vw.rows.get(ri)?;
    if r.kind != RowKind::Header {
        return None;
    }
    let vals: Vec<&str> = match &vw.doc.node(&r.path).kind {
        NodeKind::Block(b) => b.fields.iter().map(|f| f.as_str()).collect(),
        NodeKind::Raw(t) => vec![t.as_str()],
    };
    vals.into_iter().filter(|v| v.len() > room && (crate::expr::longest(v) > room || !on_its_lines(v))).find_map(|v| crate::app::listedit::split_list(v).map(|(_, e, _)| e))
}

/// The grid of a list: lines of cells, as many per line as fit in `width`.
fn list_grid(elems: &[String], width: usize) -> Vec<String> {
    let cell = elems.iter().map(|e| e.chars().count()).max().unwrap_or(1).min(48) + 3;
    let per = (width / cell).max(1);
    let mut out: Vec<String> = elems.chunks(per).map(|ch| ch.iter().map(|e| format!("{:<w$}", e.chars().take(cell - 3).collect::<String>(), w = cell)).collect::<String>().trim_end().to_string()).collect();
    if out.len() > GRID_MAX {
        let shown = (GRID_MAX - 1) * per;
        out.truncate(GRID_MAX - 1);
        out.push(format!("… {} more · ␣ce shows them all, one per line", elems.len() - shown));
    }
    out
}

/// A value longer than this is shown as a grid under its row.
pub(super) fn list_room(width: usize) -> usize {
    width.saturating_sub(24).max(40)
}

/// Rows kept in view above and below the cursor.
fn scrolloff(h: usize) -> usize {
    3.min(h / 2)
}

/// Screen lines of row `i` (a gap line before it, a list grid under it, or
/// none when block mode hides it); `top`: the first row shown.
fn row_lines(app: &App, vw: &View, i: usize, top: usize, width: usize) -> usize {
    if app.blocks && hidden_row(vw, i) {
        return 0;
    }
    let gap = app.blocks && i != top && gap_before(vw, i);
    let grid = row_list(vw, i, list_room(width)).map(|e| list_grid(&e, width.saturating_sub(20)).len()).unwrap_or(0);
    let several = vw.rows.get(i).is_some_and(|r| r.kind == RowKind::Header && matches!(&vw.doc.node(&r.path).kind, NodeKind::Block(b) if b.fields.iter().any(|f| f.contains('\n'))));
    let own = if several { Pane::new(app, vw, width).draw(i).len() } else { 1 };
    own + usize::from(gap) + grid
}

/// After the wheel: the row the cursor must go to so that it is on screen
/// with the scroll the wheel chose (None: it is already).
pub(super) fn wheel_fit(app: &App, vw: &View, area: Rect) -> Option<usize> {
    let (w, h) = (area.width.saturating_sub(2) as usize, area.height.saturating_sub(2) as usize);
    if h == 0 || vw.rows.is_empty() {
        return None;
    }
    let so = scrolloff(h);
    let top = vw.scroll.min(vw.rows.len() - 1);
    // the last row whose lines (and the scrolloff after it) fit
    let (mut used, mut last) = (0, top);
    for i in top..vw.rows.len() {
        used += row_lines(app, vw, i, top, w);
        if used + so > h && i > top {
            break;
        }
        last = i;
    }
    let first = if top == 0 { 0 } else { (top + so).min(last) };
    let row = vw.cur.row.clamp(first, last.max(first));
    (row != vw.cur.row).then_some(row)
}

/// The first row shown: the window's, moved so that the cursor's row (and
/// the scrolloff around it) is on screen.
fn scrolled(app: &App, vw: &View, width: usize, h: usize) -> usize {
    let mut scroll = vw.scroll;
    let cur = vw.cur.row;
    let so = scrolloff(h);
    // not right after the wheel: the text stays where the wheel put it, the
    // cursor was moved into it
    let wheel = app.wheel_lock && vw.focused;
    if cur < scroll + so && !wheel {
        scroll = cur.saturating_sub(so);
    }
    if cur + so >= scroll + h && !wheel {
        scroll = cur + so + 1 - h;
    }
    scroll = scroll.min(vw.rows.len().saturating_sub(1));
    if wheel || vw.rows.is_empty() {
        return scroll;
    }
    // the blank lines between cards and the grids of lists take room too
    let end = (cur + so).min(vw.rows.len() - 1);
    let heights: Vec<usize> = (scroll..=end).map(|i| row_lines(app, vw, i, usize::MAX, width)).collect();
    let mut rest: usize = heights.iter().sum();
    for own in heights {
        rest -= own;
        if scroll >= cur || row_lines(app, vw, scroll, scroll, width) + rest <= h {
            break;
        }
        scroll += 1;
    }
    scroll
}

/// The window's frame, with the file's name; the area inside it.
fn draw_frame(f: &mut Frame, app: &App, vw: &View, area: Rect) -> Rect {
    let plain = if vw.focused && app.doc.plain { " · plain text (␣cB: blocks)" } else { "" };
    let dirty = if vw.dirty { " ●" } else { "" };
    let unsaved = match (vw.focused && vw.dirty, app.autosave, app.lossy) {
        (true, false, _) => "  (autosave off: :w)",
        (true, true, true) => "  (not autosaved: saving would change it, :w after checking)",
        _ => "",
    };
    let active = vw.focused && app.mode != Mode::Command && !app.explorer.focused;
    let block = Block::bordered()
        .border_type(BorderType::Rounded)
        .border_style(Style::new().fg(if active { BLUE } else { GUTTER }))
        .title(Span::styled(format!(" ◆ {}{plain}{dirty}{unsaved} ", buf_name(vw.file)), Style::new().fg(if vw.focused { BLUE } else { COMMENT }).add_modifier(Modifier::BOLD)))
        .title_bottom(Line::from(Span::styled(" ? help ", Style::new().fg(COMMENT))).right_aligned());
    let inner = block.inner(area);
    f.render_widget(block, area);
    inner
}

/// A screen line of the window.
pub(super) struct Drawing {
    pub line: Line<'static>,
    /// columns its text takes
    pub width: usize,
    /// block mode: the cards it is in, innermost first, with their tints
    pub cards: Vec<(u64, Color)>,
    /// the cursor's line (its card is a little lighter there)
    pub lit: bool,
}

impl Drawing {
    /// A line between rows: the bars of the cards around `row` go on
    /// through it.
    fn between(app: &App, vw: &View, row: &crate::doc::Row, lb: Lb) -> Drawing {
        let mut cards = if app.blocks { card_chain(vw, row) } else { Vec::new() };
        cards.retain(|(id, _)| *id != row.id);
        Drawing { width: lb.x, line: Line::from(lb.spans), cards, lit: false }
    }
}

/// A long list: its elements as a grid under the row.
fn push_grid(lines: &mut Vec<Drawing>, app: &App, vw: &View, ri: usize, width: usize) {
    let Some(elems) = row_list(vw, ri, list_room(width)) else { return };
    let row = &vw.rows[ri];
    for g in list_grid(&elems, width.saturating_sub(6 + 2 * row.rails.len() + 4 + 2)) {
        let mut lb = Lb::new();
        lb.push("      ", Style::new().bg(BG));
        push_rails(&mut lb, app, vw, row);
        lb.push("  ┆ ", Style::new().fg(GUTTER));
        let st = if g.starts_with('…') { Style::new().fg(COMMENT).add_modifier(Modifier::ITALIC) } else { Style::new().fg(FG_DARK) };
        lb.push(g, st);
        lines.push(Drawing::between(app, vw, row, lb));
    }
}

/// One editor window. Returns the cursor position (focused window), the
/// new scroll offset and the clickable spans of its rows.
pub(super) fn draw_editor(f: &mut Frame, app: &App, vw: &View, area: Rect) -> (Option<(u16, u16)>, usize, ClickRows) {
    let inner = draw_frame(f, app, vw, area);
    let (width, h) = (inner.width as usize, inner.height as usize);
    if h == 0 {
        return (None, vw.scroll, Vec::new());
    }
    let scroll = scrolled(app, vw, width, h);
    let pane = Pane::new(app, vw, width);
    let mut lines: Vec<Drawing> = Vec::new();
    let mut clicks = Vec::new();
    let mut cursor = None;
    for (ri, row) in vw.rows.iter().enumerate().skip(scroll) {
        if lines.len() >= h {
            break;
        }
        if app.blocks && hidden_row(vw, ri) {
            continue;
        }
        if app.blocks && ri != scroll && gap_before(vw, ri) {
            let mut lb = Lb::new();
            lb.push("      ", Style::new().bg(BG));
            push_card_rails(&mut lb, vw, row);
            lines.push(Drawing::between(app, vw, row, lb));
            if lines.len() >= h {
                break;
            }
        }
        for r in pane.draw(ri) {
            if let Some(x) = r.cursor {
                // a row taller than the window: down to its line with the cursor
                if lines.len() >= h {
                    let gone = lines.len() + 1 - h;
                    lines.drain(..gone);
                    clicks.retain_mut(|c: &mut (u16, usize, Vec<Spot>)| (c.0 as usize >= inner.y as usize + gone).then(|| c.0 -= gone as u16).is_some());
                }
                cursor = Some(((inner.x as usize + x).min(inner.right().saturating_sub(1) as usize) as u16, inner.y + lines.len() as u16));
            }
            let x = inner.x as usize;
            clicks.push((inner.y + lines.len() as u16, ri, r.fields.iter().map(|s| Spot { from: x + s.from, to: x + s.to, ..*s }).collect()));
            lines.push(Drawing { line: r.line, width: r.width, cards: if app.blocks { card_chain(vw, row) } else { Vec::new() }, lit: r.lit });
        }
        push_grid(&mut lines, app, vw, ri, width);
        lines.truncate(h);
        clicks.retain(|c| (c.0 as usize) < inner.y as usize + h);
    }
    let mut ends = Vec::new();
    if app.blocks {
        // from every row of each card, on screen or not
        let widths = card_widths(vw, width);
        fill_cards(&mut lines, &widths, width);
        ends = card_ends(vw, &lines, &widths, inner);
    }
    let text: Vec<Line> = lines.into_iter().map(|l| l.line).collect();
    f.render_widget(Paragraph::new(text).style(Style::new().bg(BG)), inner);
    draw_ends(f.buffer_mut(), ends, inner);
    (cursor.filter(|_| vw.focused), scroll, clicks)
}
