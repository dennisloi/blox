//! `:sources`: the modules `vhdl_ls.toml` lists.

use super::theme::*;
use super::{draw_typed, hint_bar, Lb};
use crate::app::App;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Clear, Paragraph};
use ratatui::Frame;

const KEYS: &str = " space check · j k ^d ^u g G move · a what the top needs · d what is built · t testbenches · n none · / filter · o open its file · w write · q close ";

/// `␣Pl`: the modules and what vhdl_ls.toml lists.
pub(super) fn draw_sources(f: &mut Frame, app: &mut App, area: Rect) {
    app.hints.insert("sources", KEYS.trim().to_string());
    let Some(v) = app.sources.as_mut() else { return };
    f.render_widget(Clear, area);
    let title = format!(" ▤ vhdl_ls.toml modules{} ", if v.dirty { " ● (w writes)" } else { "" });
    let block = Block::bordered()
        .border_type(BorderType::Rounded)
        .border_style(Style::new().fg(BLUE))
        .title(Span::styled(title, Style::new().fg(BLUE).add_modifier(Modifier::BOLD)))
        .title(Line::from(Span::styled(format!(" {} ", v.note), Style::new().fg(COMMENT))).right_aligned())
        .title_bottom(hint_bar(KEYS, area.width));
    let inner = block.inner(area);
    f.render_widget(block, area);
    let mut y0 = inner.y;
    if v.filtering || !v.filter.is_empty() {
        let at = draw_typed(f, Rect::new(inner.x, inner.y, inner.width, 1), Span::styled(" / ", Style::new().fg(BLUE)), &v.filter);
        if v.filtering {
            f.set_cursor_position(at);
        }
        y0 += 1;
    }
    let h = inner.bottom().saturating_sub(y0) as usize;
    v.rows = h;
    let vis = v.visible();
    // area headers take a row each: keep it simple, the selection on screen
    if v.sel < v.scroll {
        v.scroll = v.sel;
    }
    if h > 2 && v.sel >= v.scroll + h - 2 {
        v.scroll = v.sel + 3 - h;
    }
    let mut lines = Vec::new();
    let mut last_area = String::new();
    for (k, &i) in vis.iter().enumerate().skip(v.scroll) {
        if lines.len() >= h {
            break;
        }
        let m = &v.modules[i];
        if m.area != last_area {
            last_area = m.area.clone();
            lines.push(Line::from(Span::styled(format!(" {}", m.area), Style::new().fg(MAGENTA).add_modifier(Modifier::BOLD))));
            if lines.len() >= h {
                break;
            }
        }
        let sel = k == v.sel;
        let mut lb = Lb::new();
        lb.push(if m.checked { "  [x] " } else { "  [ ] " }, Style::new().fg(if m.checked { GREEN } else { GUTTER }));
        lb.push(format!("{:<56}", m.label), Style::new().fg(if m.checked { FG } else { FG_DARK }));
        lb.push(format!(" {:>3} files ", m.files.len()), Style::new().fg(COMMENT));
        if v.needed.contains(&i) {
            lb.push(" ★ needed ", Style::new().fg(YELLOW));
        }
        if m.built {
            lb.push(" ⚙ built ", Style::new().fg(CYAN));
        }
        if m.testbench {
            lb.push(" TB ", Style::new().fg(PURPLE));
        }
        let what: Vec<&str> = m.entities.iter().chain(m.packages.iter()).map(|s| s.as_str()).take(4).collect();
        lb.push(format!("  {}", what.join(", ")), Style::new().fg(dim(COMMENT, 0.2)));
        let mut line = Line::from(lb.spans);
        if sel {
            line = line.style(Style::new().bg(BG_HL));
        }
        lines.push(line);
    }
    f.render_widget(Paragraph::new(lines).style(Style::new().bg(BG)), Rect::new(inner.x, y0, inner.width, h as u16));
}
