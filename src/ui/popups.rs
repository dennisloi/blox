//! What opens over the rest: suggestions, pickers, the leader's keys, the
//! key list of a view and the help screen.

use super::help::help;
use super::theme::*;
use super::typed_part;
use crate::app::App;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Clear, Paragraph};
use ratatui::Frame;

/// The question before the FPGA is programmed or its chain scanned.
pub(super) fn draw_ask(f: &mut Frame, app: &App) {
    let Some(a) = &app.ask else { return };
    let screen = f.area();
    let w = 96.min(screen.width.saturating_sub(2));
    let room = (w as usize).saturating_sub(4 + LABEL);
    const LABEL: usize = 10;
    let mut lines = vec![Line::raw("")];
    for (what, text, warn) in a.lines.iter().cloned().chain(a.look.lines()) {
        for (i, l) in wrap_words(&text, room).into_iter().enumerate() {
            let head = if i == 0 { what } else { "" };
            lines.push(Line::from(vec![Span::styled(format!(" {head:<LABEL$}"), Style::new().fg(COMMENT)), Span::styled(l, Style::new().fg(if warn { YELLOW } else { FG }))]));
        }
    }
    lines.push(Line::raw(""));
    let scan = a.go.scan();
    let keys = if a.yes {
        " waiting for the card's answer… · n no "
    } else if scan {
        " y yes, scan · n no "
    } else {
        " y yes · a yes, and don't ask again until blox is closed · n no "
    };
    let h = (lines.len() as u16 + 2).min(screen.height);
    let r = Rect::new(screen.x + (screen.width - w) / 2, screen.y + (screen.height - h) / 3, w, h);
    let block = Block::bordered()
        .border_type(BorderType::Rounded)
        .border_style(Style::new().fg(ORANGE))
        .title(Span::styled(format!(" ⚡ {} ", a.title), Style::new().fg(ORANGE).add_modifier(Modifier::BOLD)))
        .title_bottom(Line::from(Span::styled(keys, Style::new().fg(FG_DARK).add_modifier(Modifier::BOLD))).right_aligned());
    f.render_widget(Clear, r);
    f.render_widget(Paragraph::new(lines).block(block).style(Style::new().bg(BG_DARK)), r);
}

/// Words packed into lines of `width` columns.
fn wrap_words(text: &str, width: usize) -> Vec<String> {
    let mut out = vec![String::new()];
    for w in text.split(' ') {
        let cur = out.last_mut().expect("a line");
        if !cur.is_empty() && cur.chars().count() + 1 + w.chars().count() > width {
            out.push(w.to_string());
        } else {
            if !cur.is_empty() {
                cur.push(' ');
            }
            cur.push_str(w);
        }
    }
    out
}

/// `?` in a view: all of its keys, in columns.
pub(super) fn draw_keys(f: &mut Frame, view: &str, text: &str) {
    let items: Vec<&str> = text.split(" · ").map(|s| s.trim()).filter(|s| !s.is_empty()).collect();
    let area = f.area();
    let colw = items.iter().map(|s| s.chars().count()).max().unwrap_or(10) + 4;
    let cols = ((area.width.saturating_sub(6) as usize) / colw).clamp(1, 4);
    let rows = items.len().div_ceil(cols);
    let w = ((colw * cols + 4) as u16).min(area.width);
    let h = ((rows + 2) as u16).min(area.height);
    let r = Rect::new(area.x + (area.width - w) / 2, area.y + (area.height - h) / 2, w, h);
    let lines: Vec<Line> = (0..rows)
        .map(|y| {
            let mut spans = Vec::new();
            for c in 0..cols {
                if let Some(it) = items.get(c * rows + y) {
                    let (k, what) = it.split_once(' ').unwrap_or((it, ""));
                    spans.push(Span::styled(format!(" {k}"), Style::new().fg(YELLOW).add_modifier(Modifier::BOLD)));
                    spans.push(Span::styled(format!(" {what:<w$}", w = colw.saturating_sub(k.chars().count() + 3)), Style::new().fg(FG)));
                }
            }
            Line::from(spans)
        })
        .collect();
    let block = Block::bordered().border_type(BorderType::Rounded).border_style(Style::new().fg(YELLOW)).title(Span::styled(format!(" {view}: keys "), Style::new().fg(YELLOW).add_modifier(Modifier::BOLD))).title_bottom(Line::from(Span::styled(" d: its page in the docs · any key to close ", Style::new().fg(COMMENT))).right_aligned());
    f.render_widget(Clear, r);
    f.render_widget(Paragraph::new(lines).block(block).style(Style::new().bg(BG_DARK)), r);
}

pub(super) fn draw_popup(f: &mut Frame, app: &App, x: u16, y: u16) {
    let Some(p) = &app.popup else { return };
    let screen = f.area();
    // under the cursor, else over it, else where there is more room
    let (below, above) = (screen.bottom().saturating_sub(y + 1), y.saturating_sub(screen.y));
    let want = p.items.len().min(10) as u16 + 2;
    let under = want <= below || (want > above && below >= above);
    let h = want.min(if under { below } else { above });
    if h < 3 {
        return;
    }
    let visible = h as usize - 2;
    let lw = p.items.iter().map(|(l, _)| l.chars().count()).max().unwrap_or(0);
    let dw = p.items.iter().map(|(_, d)| d.chars().count()).max().unwrap_or(0);
    let w = ((lw + dw + 5).clamp(16, 64) as u16).min(screen.width);
    let py = if under { y + 1 } else { y - h };
    let px = x.min(screen.right().saturating_sub(w));
    let rect = Rect::new(px, py, w, h);
    let start = p.sel.saturating_sub(visible.saturating_sub(1));
    let mut lines = Vec::new();
    for (i, (l, d)) in p.items.iter().enumerate().skip(start).take(visible) {
        let sel = i == p.sel;
        let bg = if sel { CHIP_EDIT } else { BG_DARK };
        let pad = (w as usize).saturating_sub(2 + l.chars().count() + d.chars().count() + 2);
        lines.push(Line::from(vec![
            Span::styled(format!(" {l}"), Style::new().fg(if sel { FG } else { FG_DARK }).bg(bg).add_modifier(if sel { Modifier::BOLD } else { Modifier::empty() })),
            Span::styled(" ".repeat(pad), Style::new().bg(bg)),
            Span::styled(format!("{d} "), Style::new().fg(COMMENT).bg(bg)),
        ]));
    }
    f.render_widget(Clear, rect);
    let title = format!(" {} / {} ", p.sel + 1, p.items.len());
    let block = Block::bordered()
        .border_type(BorderType::Rounded)
        .border_style(Style::new().fg(BLUE))
        .title_bottom(Line::from(Span::styled(title, Style::new().fg(COMMENT))).right_aligned())
        .style(Style::new().bg(BG_DARK));
    f.render_widget(Paragraph::new(lines).block(block), rect);
}

/// Telescope-ish list: filter line on top, items below.
pub(super) fn draw_picker(f: &mut Frame, app: &mut App) {
    let Some(p) = &mut app.picker else { return };
    let screen = f.area();
    let w = (screen.width * 7 / 10).max(40).min(screen.width);
    let h = (screen.height * 6 / 10).max(8).min(screen.height);
    let mut rect = Rect::new(screen.x + (screen.width - w) / 2, screen.y + (screen.height - h) / 3, w, h);
    if p.low {
        let h = (p.items.len() as u16 + 4).min(screen.height * 4 / 10).max(6).min(screen.height);
        rect = Rect { y: screen.height.saturating_sub(h + 2), height: h, ..rect };
    }
    let h = rect.height;
    let vis = p.visible();
    let list_h = (h as usize).saturating_sub(4);
    p.page = list_h.max(2) - 1;
    let start = p.sel.saturating_sub(list_h.saturating_sub(1));
    let (typed, at) = typed_part(&p.filter, (w as usize).saturating_sub(5));
    // inside the border, after the arrow
    let cursor = (rect.x + 4 + at as u16, rect.y + 1);
    let mut lines = vec![
        Line::from(vec![
            Span::styled(" ❯ ", Style::new().fg(ORANGE).add_modifier(Modifier::BOLD)),
            Span::styled(typed, Style::new().fg(FG)),
        ]),
        Line::from(Span::styled("─".repeat(w as usize), Style::new().fg(GUTTER))),
    ];
    for (k, &i) in vis.iter().enumerate().skip(start).take(list_h) {
        let it = &p.items[i];
        let sel = k == p.sel;
        let bg = if sel { BG_HL } else { BG_DARK };
        let mut spans = vec![Span::styled(if sel { " ▶ " } else { "   " }, Style::new().fg(ORANGE).bg(bg))];
        if let Some(tag) = it.tag {
            let c = match tag {
                "ERROR" => RED,
                "WARN" => YELLOW,
                "INFO" => BLUE,
                "REFACTOR" => MAGENTA,
                t => tag_color(t),
            };
            spans.push(Span::styled(format!(" {tag} "), Style::new().bg(c).fg(BG_DARK).add_modifier(Modifier::BOLD)));
            spans.push(Span::styled(" ", Style::new().bg(bg)));
        }
        spans.push(Span::styled(it.label.clone(), Style::new().fg(if sel { FG } else { FG_DARK }).bg(bg).add_modifier(if sel { Modifier::BOLD } else { Modifier::empty() })));
        spans.push(Span::styled(format!("   {}", it.detail), Style::new().fg(COMMENT).bg(bg)));
        let used: usize = spans.iter().map(|s| s.width()).sum();
        spans.push(Span::styled(" ".repeat((w as usize).saturating_sub(used + 2)), Style::new().bg(bg)));
        lines.push(Line::from(spans));
    }
    f.render_widget(Clear, rect);
    let block = Block::bordered()
        .border_type(BorderType::Rounded)
        .border_style(Style::new().fg(ORANGE))
        .title(Span::styled(format!(" {} ", p.title), Style::new().fg(ORANGE).add_modifier(Modifier::BOLD)))
        .title_bottom(Line::from(Span::styled(format!(" {}/{} · Enter jump · Esc close ", vis.len(), p.items.len()), Style::new().fg(COMMENT))).right_aligned())
        .style(Style::new().bg(BG_DARK));
    f.render_widget(Paragraph::new(lines).block(block), rect);
    f.set_cursor_position(cursor);
}

/// which-key: the keys available after `<space>` + `prefix`.
pub(super) fn draw_whichkey(f: &mut Frame, prefix: &str, area: Rect) {
    let items = crate::app::leader::children(prefix);
    if items.is_empty() {
        return;
    }
    let cell = |b: &crate::app::leader::Binding| -> Vec<Span<'static>> {
        let key = match b.keys.chars().last().unwrap_or(' ') { ' ' => '␣', c => c };
        let group = b.action.is_none();
        vec![
            Span::styled(format!(" {key} "), Style::new().fg(ORANGE).add_modifier(Modifier::BOLD)),
            Span::styled("➜ ", Style::new().fg(GUTTER)),
            Span::styled(b.desc.to_string(), Style::new().fg(if group { MAGENTA } else { FG_DARK })),
        ]
    };
    // one column, bottom right (LazyVim's which-key)
    let width: usize = items.iter().map(|b| b.desc.chars().count() + 7).max().unwrap_or(10).max(24);
    let lines: Vec<Line> = items.iter().map(|b| Line::from(cell(b))).collect();
    let h = (lines.len() as u16 + 2).min(area.height);
    let w = (width as u16 + 2).min(area.width);
    let rect = Rect::new(area.right().saturating_sub(w + 1), area.bottom().saturating_sub(h), w, h);
    let title = if prefix.is_empty() { " <leader> ".to_string() } else { format!(" <leader>{prefix} ") };
    f.render_widget(Clear, rect);
    let block = Block::bordered()
        .border_type(BorderType::Rounded)
        .border_style(Style::new().fg(BLUE))
        .title(Span::styled(title, Style::new().fg(BLUE).add_modifier(Modifier::BOLD)))
        .style(Style::new().bg(BG_DARK));
    f.render_widget(Paragraph::new(lines).block(block), rect);
}

pub(super) fn draw_help(f: &mut Frame) {
    let screen = f.area();
    let col_w: u16 = 74;
    // the sections in as many columns as fit, filled top to bottom
    let ncols = (screen.width / col_w).clamp(1, 3) as usize;
    let help = help();
    let total: usize = help.iter().map(|(_, k)| k.len() + 2).sum();
    let per = total.div_ceil(ncols);
    let mut cols: Vec<Vec<Line>> = vec![Vec::new()];
    for (title, keys) in &help {
        let full = cols.last().map(|c| !c.is_empty() && c.len() + keys.len() + 2 > per).unwrap_or(false);
        if full && cols.len() < ncols {
            cols.push(Vec::new());
        }
        let c = cols.last_mut().expect("column");
        c.push(Line::from(Span::styled(format!(" {title}"), Style::new().fg(MAGENTA).add_modifier(Modifier::BOLD))));
        for (k, d) in keys {
            c.push(Line::from(vec![Span::styled(format!("   {k:<14}"), Style::new().fg(BLUE)), Span::styled(d.to_string(), Style::new().fg(FG_DARK))]));
        }
        c.push(Line::raw(""));
    }
    let rows = cols.iter().map(|c| c.len()).max().unwrap_or(0);
    let w = (col_w * cols.len() as u16 + 2).min(screen.width);
    let h = (rows as u16 + 2).min(screen.height);
    let rect = Rect::new(screen.x + (screen.width - w) / 2, screen.y + (screen.height - h) / 2, w, h);
    f.render_widget(Clear, rect);
    let block = Block::bordered()
        .border_type(BorderType::Rounded)
        .border_style(Style::new().fg(MAGENTA))
        .title(Span::styled(format!(" keys · blox {} ", crate::VERSION), Style::new().fg(MAGENTA).add_modifier(Modifier::BOLD)))
        .title_bottom(Line::from(Span::styled(" any key to close ", Style::new().fg(COMMENT))).right_aligned())
        .style(Style::new().bg(BG_DARK));
    let inner = block.inner(rect);
    f.render_widget(block, rect);
    let n = cols.len() as u32;
    let parts = Layout::horizontal((0..n).map(|_| Constraint::Ratio(1, n)).collect::<Vec<_>>()).split(inner);
    for (c, r) in cols.into_iter().zip(parts.iter()) {
        f.render_widget(Paragraph::new(c), *r);
    }
}
