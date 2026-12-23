//! `:diagram`: the block diagram of an architecture.

use super::theme::*;
use super::{hint_bar, Lb};
use crate::app::App;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Clear, Paragraph};
use ratatui::Frame;

/// The block diagram over the main area.
pub(super) fn draw_diagram(f: &mut Frame, app: &mut App, area: Rect) {
    app.hints.insert("diagram", " hjkl HJKL pan · Tab / ^hjkl box · n N net · Enter into · u up · t top · o source · Esc clear · q close ".trim().to_string());
    use crate::diagram::Ink;
    let Some(v) = app.diagram.as_mut() else { return };
    f.render_widget(Clear, area);
    let crumbs: Vec<String> = v.stack.iter().map(|(u, l)| if u == l { u.clone() } else { format!("{l} : {u}") }).collect();
    let net = v.sel_net.and_then(|i| v.d.labels.get(i)).map(|n| format!(" net {n} ")).unwrap_or_default();
    let block = Block::bordered()
        .border_type(BorderType::Rounded)
        .border_style(Style::new().fg(TEAL))
        .title(Span::styled(format!(" ▦ {} (experimental) ", crumbs.join(" › ")), Style::new().fg(TEAL).add_modifier(Modifier::BOLD)))
        .title(Line::from(Span::styled(net, Style::new().fg(YELLOW).add_modifier(Modifier::BOLD))).right_aligned())
        .title_bottom(hint_bar(" hjkl HJKL pan · Tab / ^hjkl box · n N net · Enter into · u up · t top · o source · Esc clear · q close ", area.width));
    let inner = block.inner(area);
    f.render_widget(block, area);
    // legend: clock domains
    let domain_colors = [CYAN, GREEN, ORANGE, MAGENTA, YELLOW, BLUE];
    // the wires (yellow is the selection's)
    let wire_colors = [CYAN, GREEN, ORANGE, MAGENTA, BLUE, TEAL, Color::Rgb(0xff, 0x7a, 0xc6), Color::Rgb(0xc3, 0xe8, 0x8d)];
    let mut lg = Lb::new();
    lg.push(" clock domains: ", Style::new().fg(COMMENT));
    for (i, c) in v.d.domains.iter().enumerate() {
        lg.push(format!("⏱{c} "), Style::new().fg(domain_colors[i % domain_colors.len()]));
    }
    lg.push(" ⟲ resets ", Style::new().fg(RED));
    if v.d.nodes.iter().all(|n| n.pseudo || n.process.is_some()) {
        lg.push("· no instances inside: a leaf module (u goes up) ", Style::new().fg(YELLOW));
    }
    f.render_widget(Paragraph::new(Line::from(lg.spans)).style(Style::new().bg(BG_DARK)), Rect::new(inner.x, inner.y, inner.width, 1));
    let body = Rect::new(inner.x, inner.y + 1, inner.width, inner.height.saturating_sub(1));
    v.w = body.width as usize;
    v.h = body.height as usize;
    let mut lines = Vec::new();
    for y in v.oy..(v.oy + v.h).min(v.d.canvas.len()) {
        let row = &v.d.canvas[y];
        let mut lb = Lb::new();
        let mut run = String::new();
        let mut run_style = Style::new();
        for x in v.ox..(v.ox + v.w).min(row.len()) {
            let c = row[x];
            let st = match c.ink {
                Ink::Box => Style::new().fg(FG_DARK),
                Ink::BoxSel => Style::new().fg(YELLOW).add_modifier(Modifier::BOLD),
                Ink::Title => Style::new().fg(FG).add_modifier(Modifier::BOLD),
                Ink::Unit => Style::new().fg(BLUE).add_modifier(Modifier::ITALIC),
                Ink::ProcSeq => Style::new().fg(YELLOW).add_modifier(Modifier::ITALIC),
                Ink::ProcComb => Style::new().fg(COMB).add_modifier(Modifier::ITALIC),
                Ink::Port => Style::new().fg(FG_DARK),
                Ink::Net(i) => Style::new().fg(wire_colors[i as usize % wire_colors.len()]),
                Ink::NetDim => Style::new().fg(GUTTER),
                Ink::WireSel => Style::new().fg(YELLOW).add_modifier(Modifier::BOLD),
                Ink::Clock => Style::new().fg(TEAL),
                Ink::Reset => Style::new().fg(RED),
                Ink::Pin => Style::new().fg(PURPLE),
                Ink::Dim => Style::new().fg(COMMENT),
                Ink::Domain(i) => Style::new().fg(domain_colors[i as usize % domain_colors.len()]),
            };
            if st != run_style && !run.is_empty() {
                lb.push(std::mem::take(&mut run), run_style);
            }
            run_style = st;
            run.push(c.ch);
        }
        if !run.is_empty() {
            lb.push(run, run_style);
        }
        lines.push(Line::from(lb.spans));
    }
    f.render_widget(Paragraph::new(lines).style(Style::new().bg(BG)), body);
}
