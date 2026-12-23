//! `:board setup`: the interfaces to the board.

use super::theme::*;
use super::{draw_typed, hint_bar, Lb};
use crate::app::boardview::BoardView;
use crate::app::App;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Clear, Paragraph};
use ratatui::Frame;

/// `:board setup`: the interfaces to the board.
pub(super) fn draw_board(f: &mut Frame, app: &mut App, area: Rect) {
    use crate::app::boardview::{fields, jtag_field, rows, serial_field, Row, Sec};
    use crate::boardcfg::machine;
    let list = format!(" Enter use · a add · e edit · t test · r look again · d delete · x none{} · Tab section · q close ", format!("{}{}", if crate::addons::machines().is_some() { " · D disconnect" } else { "" }, crate::addon::BOARD_KEYS));
    const FORM: &str = " j k field · Enter change · i type · t test · Esc back ";
    app.hints.insert("board", list.trim().to_string());
    let Some(p) = app.ws.project.clone() else { return };
    let Some(v) = app.board_view.as_ref() else { return };
    let c = &p.board;
    f.render_widget(Clear, area);
    let hint = if v.input.is_some() { " Enter set · Esc cancel " } else if v.form.is_some() { FORM } else { list.as_str() };
    let right = if v.scan.is_some() { format!(" ⟳ {} ", v.note) } else { format!(" {} ", crate::boardcfg::FILE) };
    let block = Block::bordered()
        .border_type(BorderType::Rounded)
        .border_style(Style::new().fg(ORANGE))
        .title(Span::styled(" ⚡ board interfaces ", Style::new().fg(ORANGE).add_modifier(Modifier::BOLD)))
        .title(Line::from(Span::styled(right, Style::new().fg(if v.scan.is_some() { YELLOW } else { COMMENT }))).right_aligned())
        .title_bottom(hint_bar(hint, area.width));
    let inner = block.inner(area);
    f.render_widget(block, area);
    let input_h: u16 = if v.input.is_some() { 2 } else { 0 };
    let body = Rect::new(inner.x, inner.y, inner.width, inner.height.saturating_sub(input_h));
    let (list_area, form_area) = if v.form.is_some() && body.width > 70 {
        let w = (body.width * 2 / 5).max(44).min(body.width - 20);
        (Rect::new(body.x, body.y, body.width - w, body.height), Some(Rect::new(body.x + body.width - w, body.y, w, body.height)))
    } else if v.form.is_some() {
        let h = (fields(Sec::Jtag).len() as u16 + 3).min(body.height / 2);
        (Rect::new(body.x, body.y, body.width, body.height - h), Some(Rect::new(body.x, body.y + body.height - h, body.width, h)))
    } else {
        (body, None)
    };
    let rs = rows(&p);
    // more than one machine to be on
    let places = !c.remotes.is_empty() || c.jtag.iter().any(|j| !j.host.is_empty()) || c.serial.iter().any(|s| !s.host.is_empty());
    let mut lines = Vec::new();
    for (i, r) in rs.iter().enumerate() {
        let sel = i == v.sel && v.form.is_none();
        let mut lb = Lb::new();
        let dot = |on: bool| if on { ("  ● ", Style::new().fg(GREEN).add_modifier(Modifier::BOLD)) } else { ("  ○ ", Style::new().fg(GUTTER)) };
        match r {
            Row::Header(s) => {
                if i > 0 {
                    lines.push(Line::from(""));
                }
                let (t, d) = match s {
                    Sec::Machines => ("Machines", "where the cables and ports are plugged in"),
                    Sec::Jtag => ("JTAG", "programming (openFPGALoader)"),
                    Sec::Serial => ("Serial", "the port the board addon talks through (␣Ba)"),
                    Sec::Addon => ("", ""),
                };
                lb.push(format!(" {t}  "), Style::new().fg(MAGENTA).add_modifier(Modifier::BOLD));
                lb.push(d, Style::new().fg(COMMENT));
            }
            Row::Jtag(k) => {
                let j = &c.jtag[*k];
                let (d, st) = dot(c.jtag_in_use == j.name);
                lb.push(d, st);
                lb.push(format!("{:<30}", j.name), Style::new().fg(FG).add_modifier(if c.jtag_in_use == j.name { Modifier::BOLD } else { Modifier::empty() }));
                if places {
                    lb.push(format!(" {:<16}", machine(j.host())), Style::new().fg(CYAN));
                }
                lb.push(format!(" {}", j.summary()), Style::new().fg(COMMENT_LIGHT));
                let r = v.seen_on(j.host()).and_then(|r| r.as_ref().ok()).map(|f| crate::app::boardview::jtag_plugged(j, f));
                plug(&mut lb, v, j.host(), r);
                away(&mut lb, c, &j.host);
            }
            Row::Serial(k) => {
                let sr = &c.serial[*k];
                let (d, st) = dot(c.serial_in_use == sr.name);
                lb.push(d, st);
                lb.push(format!("{:<30}", sr.name), Style::new().fg(FG).add_modifier(if c.serial_in_use == sr.name { Modifier::BOLD } else { Modifier::empty() }));
                if places {
                    lb.push(format!(" {:<16}", machine(sr.host())), Style::new().fg(CYAN));
                }
                lb.push(format!(" {}", sr.summary()), Style::new().fg(COMMENT_LIGHT));
                let r = v.seen_on(sr.host()).and_then(|r| r.as_ref().ok()).map(|f| crate::app::boardview::serial_plugged(sr, f));
                plug(&mut lb, v, sr.host(), r);
                if let Some(o) = c.serial_on(sr.host(), &sr.port).filter(|o| o != k) {
                    lb.push(format!("  (the same port as {})", c.serial[o].name), Style::new().fg(YELLOW));
                }
                away(&mut lb, c, &sr.host);
            }
            Row::Local => {
                lb.push("  ⌂ ", Style::new().fg(CYAN));
                lb.push("this machine", Style::new().fg(FG));
                plug(&mut lb, v, "", None);
            }
            Row::Remote(k) => {
                let h = &c.remotes[*k];
                let n = c.users(h);
                lb.push("  ⇄ ", Style::new().fg(CYAN));
                lb.push(format!("{h:<28}"), Style::new().fg(FG));
                lb.push(format!(" ssh · {n} interface{} · Enter / t check", if n == 1 { "" } else { "s" }), Style::new().fg(COMMENT));
                plug(&mut lb, v, h, None);
            }
            Row::AddRemote => lb.push("  + add a machine (ssh destination)", Style::new().fg(dim(GREEN, 0.3))),
            Row::AddJtag => lb.push("  + add: look for cables", Style::new().fg(dim(GREEN, 0.3))),
            Row::AddSerial => lb.push("  + add: look for serial ports", Style::new().fg(dim(GREEN, 0.3))),
            Row::Addon(r) => {
                if r.is_header() && i > 0 {
                    lines.push(Line::from(""));
                }
                crate::addon::draw_board_row(&mut lb, r, &p, v);
            }
        }
        let mut line = Line::from(lb.spans);
        if sel {
            line = line.style(Style::new().bg(BG_HL));
        }
        lines.push(line);
    }
    if c.jtag.is_empty() && c.serial.is_empty() {
        lines.push(Line::from(""));
        lines.push(Line::from(Span::styled("  Nothing set up yet: + add a JTAG or serial interface.", Style::new().fg(COMMENT))));
    }
    // the selection on screen
    let h = list_area.height as usize;
    let sel_line = lines.iter().position(|l| l.style.bg == Some(BG_HL)).unwrap_or(0);
    let scroll = sel_line.saturating_sub(h.saturating_sub(3));
    f.render_widget(Paragraph::new(lines).scroll((scroll as u16, 0)).style(Style::new().bg(BG)), list_area);
    // the form of the interface being edited
    if let (Some(fa), Some(fm)) = (form_area, v.form.as_ref()) {
        let fields = fields(fm.sec);
        let (title, vals): (String, Vec<String>) = match fm.sec {
            Sec::Jtag => match c.jtag.get(fm.idx) {
                Some(j) => (j.name.clone(), fields.iter().map(|(n, _)| jtag_field(j, n)).collect()),
                None => return,
            },
            _ => match c.serial.get(fm.idx) {
                Some(sr) => (sr.name.clone(), fields.iter().map(|(n, _)| serial_field(sr, n)).collect()),
                None => return,
            },
        };
        let fb = Block::bordered().border_type(BorderType::Rounded).border_style(Style::new().fg(BLUE)).title(Span::styled(format!(" ✎ {title} "), Style::new().fg(BLUE).add_modifier(Modifier::BOLD)));
        let fi = fb.inner(fa);
        f.render_widget(Clear, fa);
        f.render_widget(fb, fa);
        let mut fl = Vec::new();
        for (k, ((name, _), val)) in fields.iter().zip(&vals).enumerate() {
            let mut lb = Lb::new();
            lb.push(format!(" {name:<10}"), Style::new().fg(if k == fm.field { YELLOW } else { COMMENT_LIGHT }));
            lb.push(if val.is_empty() { "—".to_string() } else { val.clone() }, Style::new().fg(if val.is_empty() { GUTTER } else { FG }));
            let mut line = Line::from(lb.spans);
            if k == fm.field {
                line = line.style(Style::new().bg(BG_HL));
            }
            fl.push(line);
        }
        fl.push(Line::from(""));
        let help = fields.get(fm.field).map(|x| x.1).unwrap_or("");
        fl.push(Line::from(Span::styled(format!(" {help}"), Style::new().fg(COMMENT))));
        f.render_widget(Paragraph::new(fl).wrap(ratatui::widgets::Wrap { trim: false }).style(Style::new().bg(BG)), fi);
    }
    if let Some(inp) = &v.input {
        let y = inner.y + inner.height.saturating_sub(2);
        f.render_widget(Paragraph::new(Line::from(Span::styled(format!(" {}", inp.label), Style::new().fg(COMMENT)))), Rect::new(inner.x, y, inner.width, 1));
        let at = draw_typed(f, Rect::new(inner.x, y + 1, inner.width, 1), Span::styled(" › ", Style::new().fg(FG)), &inp.text);
        f.set_cursor_position(at);
    }
}

/// What is wrong with the machine an interface is on.
fn away(lb: &mut Lb, c: &crate::boardcfg::BoardCfg, host: &str) {
    if !host.is_empty() && crate::addons::machines().is_none() {
        lb.push("  (on another machine: this blox has no addon that reaches it)", Style::new().fg(RED));
    } else if !c.knows(host) {
        lb.push("  (machine not in the list)", Style::new().fg(YELLOW));
    }
}

/// ● plugged in · ○ not found · ? cannot tell. `r`: what the probe found of
/// an interface on `host` (None: nothing to say of one).
pub(crate) fn plug(lb: &mut Lb, v: &BoardView, host: &str, r: Option<Result<Option<bool>, ()>>) {
    let (txt, col) = match (v.seen_on(host), r) {
        (None, _) if v.probe.is_some() => ("  … looking".to_string(), COMMENT),
        (Some(Err(e)), _) => (format!("  ✗ {}{}", if host.is_empty() { "" } else { "machine unreachable: " }, e.lines().next().unwrap_or("")), RED),
        (Some(Ok(_)), Some(Ok(Some(true)))) => ("  ● plugged in".to_string(), GREEN),
        (Some(Ok(_)), Some(Ok(Some(false)))) => ("  ◐ plugged in, no access (udev rule / group)".to_string(), YELLOW),
        (Some(Ok(_)), Some(Ok(None))) => ("  ○ not found".to_string(), RED),
        _ => return,
    };
    lb.push(txt, Style::new().fg(col));
}
