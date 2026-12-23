//! The file explorer on the left.

use super::theme::*;
use super::{pack_hints, Lb};
use crate::app::App;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Paragraph};
use ratatui::Frame;

pub(super) fn draw_explorer(f: &mut Frame, app: &mut App, area: Rect) {
    let focused = app.explorer.focused;
    let mut root = app.explorer.root.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| app.explorer.root.display().to_string());
    if let Some(p) = &app.ws.project {
        let n = p.problems.iter().filter(|x| x.sev >= crate::project::PSev::Warning).count();
        root = format!("{} · {}{}", root, p.top.as_deref().unwrap_or("?"), if n > 0 { format!(" · ▲{n}") } else { String::new() });
    }
    let block = Block::bordered()
        .border_type(BorderType::Rounded)
        .border_style(Style::new().fg(if focused { BLUE } else { GUTTER }))
        .title(Span::styled(format!("  {root} "), Style::new().fg(if focused { BLUE } else { COMMENT }).add_modifier(Modifier::BOLD)));
    let inner = block.inner(area);
    f.render_widget(block, area);
    // the keys at the bottom, on as many lines as the width needs
    const KEYS: &str = "a add · A folder · r rename · m move · c copy · d del · z open files only · R reload · Enter open · h l close / open · y Y copy its path · / search · Esc the editor · q hide";
    app.hints.insert("explorer", KEYS.to_string());
    let nh = if focused { (inner.height as usize).saturating_sub(3).min(4) } else { 0 };
    let hint_lines = pack_hints(KEYS, (inner.width as usize).saturating_sub(1), nh);
    let nh = nh.min(hint_lines.len());
    if nh > 0 {
        let r = Rect { x: inner.x, y: inner.y + inner.height - nh as u16, width: inner.width, height: nh as u16 };
        let hl: Vec<Line> = hint_lines.iter().take(nh).map(|l| Line::from(Span::styled(format!(" {l}"), Style::new().fg(COMMENT)))).collect();
        f.render_widget(Paragraph::new(hl).style(Style::new().bg(BG_DARK)), r);
    }
    let inner = Rect { height: inner.height - nh as u16, ..inner };
    let h = inner.height as usize;
    let e = &mut app.explorer;
    if e.sel < e.scroll {
        e.scroll = e.sel;
    }
    if h > 0 && e.sel >= e.scroll + h {
        e.scroll = e.sel + 1 - h;
    }
    let open: Vec<std::path::PathBuf> = app.buffer_ids().iter().filter_map(|&b| app.buffer_file(b).and_then(|p| std::fs::canonicalize(p).ok())).collect();
    let marks = app.file_marks();
    let current = app.file.as_ref().and_then(|p| std::fs::canonicalize(p).ok());
    let e = &app.explorer;
    let mut lines = Vec::new();
    for (i, en) in e.entries.iter().enumerate().skip(e.scroll).take(h) {
        let sel = i == e.sel;
        let mut lb = Lb::new();
        lb.push(" ".repeat(en.depth * 2 + 1), Style::new());
        if en.dir {
            let expanded = e.open.contains(&en.path);
            lb.push(if expanded { "▾ " } else { "▸ " }, Style::new().fg(BLUE));
            lb.push(format!("{}/", en.name), Style::new().fg(BLUE));
        } else {
            let ext = en.path.extension().and_then(|x| x.to_str()).map(|x| x.to_ascii_lowercase());
            let vhd = matches!(ext.as_deref(), Some("vhd" | "vhdl"));
            let cst = matches!(ext.as_deref(), Some("lpf" | "ldc" | "sdc" | "rvl" | "rvs"));
            let canon = std::fs::canonicalize(&en.path).ok();
            let is_open = canon.as_ref().map(|c| open.contains(c)).unwrap_or(false);
            let is_cur = canon.is_some() && canon == current;
            lb.push("  ", Style::new());
            let st = if is_cur { Style::new().fg(ORANGE).add_modifier(Modifier::BOLD) } else if vhd { Style::new().fg(CYAN) } else if cst { Style::new().fg(MAGENTA) } else { Style::new().fg(FG_DARK) };
            lb.push(en.name.clone(), st);
            if is_open {
                lb.push(" ●", Style::new().fg(if is_cur { ORANGE } else { COMMENT }));
            }
            if let Some(&(e, w)) = canon.as_ref().and_then(|c| marks.get(c)) {
                if e > 0 {
                    lb.push(format!(" {e}"), Style::new().fg(RED));
                } else if w > 0 {
                    lb.push(format!(" {w}"), Style::new().fg(YELLOW));
                }
            }
        }
        let mut line = Line::from(lb.spans);
        if sel {
            line = line.style(Style::new().bg(if focused { BG_HL } else { BG_RANGE }));
        }
        lines.push(line);
    }
    f.render_widget(Paragraph::new(lines).style(Style::new().bg(BG_DARK)), inner);
}
