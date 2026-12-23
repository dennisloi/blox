//! The compiled output of the focused window.

use super::theme::*;
use super::Lb;
use super::row::push_comment;
use crate::app::App;
use crate::highlight::Tok;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Paragraph};
use ratatui::Frame;

pub(super) fn draw_output(f: &mut Frame, app: &mut App, area: Rect) {
    let same_word = app.word_under_cursor();
    let n = app.compiled.lines.len();
    let block = Block::bordered()
        .border_type(BorderType::Rounded)
        .border_style(Style::new().fg(GUTTER))
        .title(Span::styled(format!(" ◇ {} · {} ", app.doc.lang.name(), if app.doc.lang == crate::lang::Lang::Vhdl { "compiled" } else { "as saved" }), Style::new().fg(GREEN).add_modifier(Modifier::BOLD)))
        .title(Line::from(Span::styled(format!(" {n} lines "), Style::new().fg(COMMENT))).right_aligned());
    let inner = block.inner(area);
    f.render_widget(block, area);
    let h = inner.height as usize;
    if h == 0 {
        return;
    }

    // which output lines belong to the cursor row / its node
    let (range, focus) = match app.row() {
        Some(r) => match app.compiled.map.get(&r.id) {
            Some(m) => {
                let line = m.line_of(r.kind).unwrap_or(m.header) as usize;
                ((m.first as usize, m.last as usize), Some(line))
            }
            None => ((usize::MAX, 0), None),
        },
        None => ((usize::MAX, 0), None),
    };
    if let Some(t) = focus {
        let margin = 4.min(h / 3);
        if t < app.out_scroll + margin {
            app.out_scroll = t.saturating_sub(margin);
        }
        if t + margin >= app.out_scroll + h {
            app.out_scroll = t + margin + 1 - h;
        }
    }
    app.out_scroll = app.out_scroll.min(n.saturating_sub(1));

    let mut lines = Vec::new();
    for li in app.out_scroll..n.min(app.out_scroll + h) {
        let text = &app.compiled.lines[li];
        let ds: Vec<_> = app.diags.iter().filter(|d| d.line as usize <= li && d.end_line as usize >= li).collect();
        let worst = ds.iter().map(|d| d.sev).max();
        let mut lb = Lb::new();
        match worst {
            Some(s) => lb.push(format!("{} ", sev_sign(s)), Style::new().fg(sev_color(s))),
            None => lb.push("  ", Style::new()),
        }
        let num_style = if Some(li) == focus { Style::new().fg(ORANGE) } else { Style::new().fg(GUTTER) };
        lb.push(format!("{:>4} ", li + 1), num_style);
        for (a, b, t) in crate::highlight::lex_lang(text, app.doc.lang) {
            let mut st = tok_style(t);
            if t == Tok::Ident && same_word.as_ref().map(|w| w.eq_ignore_ascii_case(&text[a..b])).unwrap_or(false) {
                st = st.bg(SAME_WORD);
            }
            for d in &ds {
                let start = if d.line as usize == li { d.col as usize } else { 0 };
                let end = if d.end_line as usize == li { d.end_col as usize } else { usize::MAX };
                let (start, end) = if start == end { (start, start + 1) } else { (start, end) };
                if a < end && b > start && t != Tok::Space {
                    st = st.add_modifier(Modifier::UNDERLINED).underline_color(sev_color(d.sev));
                }
            }
            if t == Tok::Comment && !crate::highlight::tags(&text[a..b]).is_empty() {
                push_comment(&mut lb, &text[a..b], st);
            } else {
                lb.push(text[a..b].to_string(), st);
            }
        }
        let mut line = Line::from(lb.spans);
        if app.out_sel.map(|(a, b)| li >= a.min(b) && li <= a.max(b)).unwrap_or(false) {
            line = line.style(Style::new().bg(VISUAL));
        } else if Some(li) == focus {
            line = line.style(Style::new().bg(BG_HL));
        } else if li >= range.0 && li <= range.1 {
            line = line.style(Style::new().bg(BG_RANGE));
        }
        lines.push(line);
    }
    f.render_widget(Paragraph::new(lines).style(Style::new().bg(BG)), inner);
    app.click.output = inner;
    app.click.out_scroll = app.out_scroll;
}
