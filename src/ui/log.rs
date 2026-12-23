//! The task log: its output and its messages.

use super::theme::*;
use super::hint_bar;
use crate::app::App;
use crate::tasks::MSev;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Paragraph};
use ratatui::Frame;

/// The output of the task shown in the log pane (left) and its errors and
/// warnings (right). Lines selected with the mouse are highlighted.
pub(super) fn draw_log(f: &mut Frame, app: &mut App, area: Rect) {
    let log_keys = if app.log.focused {
        if app.log.pane == 1 {
            " j k move · Enter go there · ␣/l open a group · h close it · i ignore (again: no longer) · H show ignored · I the rules · y copy · < > width · Tab log · q back "
        } else {
            " j k ^d ^u g G move · n N next error · V select · y copy · Y all · < > width · Tab messages · Enter go there · q back "
        }
    } else {
        " ^j or ␣L: move in the log · drag: copy lines · ␣By copy all · click a message · ␣Bv hide "
    };
    app.hints.insert("log", log_keys.trim().to_string());
    let t = app.log_task();
    let (title, status, st_color) = match t {
        Some(t) => {
            let st = if t.running && t.stop_at.is_some() {
                " stopping… ".to_string()
            } else if t.running {
                format!(" running {} · ␣Bk or x (in the log) stops ", t.progress())
            } else {
                match t.status {
                    Some(0) => format!(" ok · {:.0}s ", t.secs),
                    Some(c) => format!(" exit {c} · {:.0}s ", t.secs),
                    None => " stopped ".into(),
                }
            };
            let c = if t.running { CYAN } else if t.status == Some(0) { GREEN } else { RED };
            let summary = if t.summary.is_empty() { String::new() } else { format!(" {} ", t.summary) };
            (format!(" ▶ {} ", t.name), format!("{st}{summary}"), c)
        }
        None => (" ▶ log ".into(), " no task yet · :tasks ".into(), COMMENT),
    };
    let block = Block::bordered()
        .border_type(BorderType::Rounded)
        .border_style(Style::new().fg(if app.log.focused { BLUE } else { GUTTER }))
        .title(Span::styled(title, Style::new().fg(st_color).add_modifier(Modifier::BOLD)))
        .title(Line::from(Span::styled(status, Style::new().fg(st_color))).right_aligned())
        .title_bottom(hint_bar(log_keys, area.width));
    let inner = block.inner(area);
    f.render_widget(block, area);
    let msgs = app.log_rows();
    let hidden = app.log_ignored();
    let split = (!msgs.is_empty() || hidden > 0) && inner.width > 90;
    let (text_r, msg_r) = if split {
        let c = Layout::horizontal([Constraint::Percentage(100 - app.log_msgs_pct), Constraint::Percentage(app.log_msgs_pct)]).split(inner);
        (c[0], c[1])
    } else {
        (inner, Rect::default())
    };
    let Some(t) = app.log_task() else { return };
    let h = text_r.height as usize;
    let end = t.lines.len().saturating_sub(app.log.back);
    let start = end.saturating_sub(h);
    let sel = app.log.sel.map(|(a, b)| (a.min(b), a.max(b)));
    let mut lines = Vec::new();
    for (k, l) in t.lines[start..end].iter().enumerate() {
        let n = start + k;
        let said = t.messages.iter().filter(|m| m.at == n).map(|m| m.sev).max();
        let mut st = if said == Some(MSev::Error) || l.starts_with("ERROR") || l.starts_with("** Error") || l.starts_with("** Fatal") || l.starts_with("Traceback") || l.contains(" fail ") {
            Style::new().fg(RED)
        } else if said == Some(MSev::Warning) || l.starts_with("WARNING") || l.starts_with("CRITICAL WARNING") || l.starts_with("** Warning") {
            Style::new().fg(YELLOW)
        } else if l.starts_with("$ ") || l.starts_with('[') || l.starts_with("blox:") {
            Style::new().fg(BLUE)
        } else if l.starts_with("Timing errors") || l.contains("Number of") || l.starts_with("pass ") || l.contains("DONE") {
            Style::new().fg(GREEN)
        } else {
            Style::new().fg(FG_DARK)
        };
        if sel.map(|(a, b)| n >= a && n <= b).unwrap_or(false) {
            st = st.bg(VISUAL);
        } else if app.log.focused && app.log.pane == 0 && n == app.log.cur {
            st = st.bg(BG_HL);
        }
        lines.push(Line::from(Span::styled(l.clone(), st)));
    }
    f.render_widget(Paragraph::new(lines).style(Style::new().bg(BG_DARK)), text_r);
    let first = start;
    let mut msg_rows: Vec<usize> = Vec::new();
    if split {
        let mh = msg_r.height as usize;
        let mut ml = Vec::new();
        let count = |e: bool| msgs.iter().filter(|m| !m.member && !m.ignored && (m.sev == crate::tasks::MSev::Error) == e).map(|m| m.count).sum::<usize>();
        let mut head = format!(" {} errors · {} warnings", count(true), count(false));
        if hidden > 0 {
            head.push_str(&format!(" · {hidden} ignored ({})", if app.log.show_ignored { "listed: H hides" } else { "H shows" }));
        }
        ml.push(Line::from(Span::styled(head, Style::new().fg(COMMENT).add_modifier(Modifier::BOLD))));
        let list_h = mh.saturating_sub(1);
        // the selected message in full, wrapped under its location; the
        // others on one line each (cut at the edge)
        let text_w = (msg_r.width as usize).saturating_sub(1 + 2 + 23).max(10);
        let wrap = |msg: &str| -> Vec<String> {
            let chars: Vec<char> = msg.chars().collect();
            chars.chunks(text_w).map(|c| c.iter().collect()).collect()
        };
        let focused = app.log.focused && app.log.pane == 1;
        let height = |k: usize| if focused && k == app.log.msel { wrap(&msgs[k].msg).len().max(1) } else { 1 };
        // the first message shown: where the list is scrolled to (the
        // wheel), moved as little as needed for the selected one to fit
        let msel = app.log.msel.min(msgs.len().saturating_sub(1));
        let mut msg_first = app.log.mtop.min(msgs.len().saturating_sub(1)).min(msel);
        while msg_first < msel && (msg_first..=msel).map(height).sum::<usize>() > list_h {
            msg_first += 1;
        }
        // no empty space under the last one
        while msg_first > 0 && (msg_first - 1..msgs.len()).map(height).sum::<usize>() <= list_h {
            msg_first -= 1;
        }
        app.log.mtop = msg_first;
        for (k, m) in msgs.iter().enumerate().skip(msg_first) {
            if ml.len() > list_h {
                break;
            }
            let (sign, c) = match (m.member, m.sev == crate::tasks::MSev::Error) {
                (true, _) => ("  ", GUTTER),
                (_, true) => ("● ", RED),
                _ => ("▲ ", YELLOW),
            };
            let c = if m.ignored { dim(c, 0.5) } else { c };
            let sel = focused && k == app.log.msel;
            // a group: how many, and whether it is open
            let lead = if m.count > 1 { format!("{} ×{} ", if app.log.open.contains(&m.key) { "▾" } else { "▸" }, m.count) } else if m.member { "  · ".into() } else { String::new() };
            let mark = match (&m.reason, m.ignored && !m.member) {
                (Some(r), true) => format!("ignored ({r}) · "),
                (None, true) => "ignored · ".to_string(),
                _ => String::new(),
            };
            let text = format!("{lead}{mark}{}", m.msg);
            let parts = if sel { wrap(&text) } else { vec![text] };
            let fg = if m.ignored { COMMENT } else if sel { FG } else { FG_DARK };
            for (pi, part) in parts.into_iter().enumerate() {
                if ml.len() > list_h {
                    break;
                }
                let at = &m.at;
                let head = if pi == 0 { vec![Span::styled(sign, Style::new().fg(c)), Span::styled(format!("{at:<22} "), Style::new().fg(if m.ignored { COMMENT } else { BLUE }))] } else { vec![Span::raw(" ".repeat(2 + 23))] };
                let mut line = Line::from([head, vec![Span::styled(part, Style::new().fg(fg))]].concat());
                if sel {
                    line = line.style(Style::new().bg(BG_HL));
                }
                ml.push(line);
                msg_rows.push(k);
            }
        }
        let mb = Block::new().borders(ratatui::widgets::Borders::LEFT).border_style(Style::new().fg(GUTTER));
        f.render_widget(Paragraph::new(ml).block(mb).style(Style::new().bg(BG_DARK)), msg_r);
    }
    app.click.log_text = text_r;
    app.click.log_first = first;
    // the list starts one row down (its header)
    app.click.log_msgs = if split { Rect::new(msg_r.x, msg_r.y + 1, msg_r.width, msg_r.height.saturating_sub(1)) } else { Rect::default() };
    app.click.log_msg_rows = msg_rows;
}
