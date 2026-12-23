//! `:doc`: the book.

use super::theme::*;
use super::{draw_typed, hint_bar};
use crate::app::App;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Clear, Paragraph};
use ratatui::Frame;

/// `:doc`: a page of the book.
pub(super) fn draw_doc(f: &mut Frame, app: &mut App, area: Rect) {
    use crate::docs::K;
    const HINT: &str = " j k ^d ^u ^f ^b g G scroll · / n N search · Tab link · Enter follow · b back · [ ] page · t topics · q close ";
    app.hints.insert("docs", HINT.trim().to_string());
    let Some(v) = app.doc_view.as_mut() else { return };
    f.render_widget(Clear, area);
    let (path, title, part, _) = crate::docs::pages()[v.page];
    let n = crate::docs::pages().len();
    let block = Block::bordered()
        .border_type(BorderType::Rounded)
        .border_style(Style::new().fg(GREEN))
        .title(Span::styled(format!(" 📖 {part} › {title} "), Style::new().fg(GREEN).add_modifier(Modifier::BOLD)))
        .title_bottom(hint_bar(HINT, area.width));
    let inner = block.inner(area);
    let input_h: u16 = u16::from(v.typing.is_some());
    let body = Rect::new(inner.x + 1, inner.y, inner.width.saturating_sub(2), inner.height.saturating_sub(input_h));
    v.rows = body.height as usize;
    // a readable width: 110 columns at most
    v.layout((body.width as usize).min(110));
    let total = v.rendered.lines.len().max(1);
    let pct = ((v.scroll + v.rows).min(total) * 100) / total;
    let block = block.title(Line::from(Span::styled(format!(" {}/{n} · docs/src/{path} · {pct}% ", v.page + 1), Style::new().fg(COMMENT))).right_aligned());
    f.render_widget(block, area);
    let style = |k: K| match k {
        K::Text => Style::new().fg(FG),
        K::Bold => Style::new().fg(FG).add_modifier(Modifier::BOLD),
        K::Em => Style::new().fg(FG_DARK).add_modifier(Modifier::ITALIC),
        K::Code => Style::new().fg(ORANGE).bg(CHIP),
        K::Link => Style::new().fg(CYAN).add_modifier(Modifier::UNDERLINED),
        K::H1 => Style::new().fg(MAGENTA).add_modifier(Modifier::BOLD),
        K::H2 => Style::new().fg(BLUE).add_modifier(Modifier::BOLD),
        K::H3 => Style::new().fg(TEAL).add_modifier(Modifier::BOLD),
        K::CodeBlock => Style::new().fg(COMMENT_LIGHT).bg(BG_DARK),
        K::Rule => Style::new().fg(GUTTER),
        K::Bullet => Style::new().fg(YELLOW),
        K::TableHead => Style::new().fg(YELLOW).add_modifier(Modifier::BOLD),
    };
    let find = v.find.to_lowercase();
    let lines: Vec<Line> = v
        .rendered
        .lines
        .iter()
        .skip(v.scroll)
        .take(v.rows)
        .map(|l| {
            let spans: Vec<Span> = l
                .iter()
                .map(|p| {
                    let mut st = style(p.k);
                    if p.link.is_some() && p.link == v.link {
                        st = st.bg(BG_HL).add_modifier(Modifier::BOLD);
                    }
                    Span::styled(p.text.clone(), st)
                })
                .collect();
            let mut line = Line::from(spans);
            if !find.is_empty() && crate::docs::plain(l).to_lowercase().contains(&find) {
                line = line.style(Style::new().bg(BG_RANGE));
            }
            line
        })
        .collect();
    f.render_widget(Paragraph::new(lines).style(Style::new().bg(BG)), body);
    if let Some(t) = &v.typing {
        let y = inner.y + inner.height - 1;
        let at = draw_typed(f, Rect::new(inner.x, y, inner.width, 1), Span::styled(" / ", Style::new().fg(FG)), t);
        f.set_cursor_position(at);
    }
}
