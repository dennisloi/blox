//! A state machine drawn (app/statesview.rs).

use super::theme::*;
use super::{hint_bar, Lb};
use crate::app::App;
use crate::diagram::states::Of;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Clear, Paragraph};
use ratatui::Frame;

const KEYS: &str = "j/k state · Tab its transitions · Enter the code · l/h next / previous state in the waveform · W why · m next machine · HJKL ^d/^u move · q close";

pub(super) fn draw_states(f: &mut Frame, app: &mut App, area: Rect) {
    app.hints.insert("states", KEYS.to_string());
    let time = app.live_status();
    let Some(v) = app.states_view.as_mut() else { return };
    (v.w, v.h) = (area.width.saturating_sub(2) as usize, area.height.saturating_sub(3) as usize);
    let v = &*v;
    let bold = |c: Color| Style::new().fg(c).add_modifier(Modifier::BOLD);
    let m = v.machine();
    let which = v.several().map(|(i, n)| format!(" {i}/{n}")).unwrap_or_default();
    let title = format!(" ◉ {}{which} · {} states · {} transitions · starts in {} ", m.names[0], m.states.len(), v.arrows.len(), m.start);
    let right = match (&v.seen, time) {
        (Some(_), Some(t)) => format!(" ◷ {t} "),
        _ => String::new(),
    };
    let block = Block::bordered()
        .border_type(BorderType::Rounded)
        .border_style(Style::new().fg(TEAL))
        .title(Span::styled(title, bold(TEAL)))
        .title(Line::from(Span::styled(right, Style::new().fg(CYAN))).right_aligned())
        .title_bottom(hint_bar(KEYS, area.width));
    let inner = block.inner(area);
    f.render_widget(Clear, area);
    f.render_widget(block, area);
    let body = Rect { height: inner.height.saturating_sub(1), ..inner };

    let lanes = [CYAN, ORANGE, GREEN, MAGENTA, BLUE, YELLOW, TEAL];
    let (now, by) = v.seen.as_ref().map_or((None, None), |s| (s.now, s.by));
    let never = |a: usize| v.seen.as_ref().is_some_and(|s| s.taken[a] == 0);
    // of the arrows those that touch the state selected (or only the one)
    let lit = |a: usize| match v.arrow {
        Some(x) => x == a,
        None => v.arrows[a].from == Some(v.sel) || v.arrows[a].to == v.sel,
    };
    let style = |of: Of| match of {
        Of::Nothing => Style::new().fg(COMMENT_LIGHT),
        Of::Box(s) | Of::Name(s) if Some(s) == now => bold(GREEN),
        Of::Box(s) if s == v.sel => bold(FG),
        Of::Box(_) => Style::new().fg(COMMENT),
        Of::Name(s) if s == v.sel => bold(FG),
        Of::Name(s) if v.seen.as_ref().is_some_and(|x| x.states[s].0 == 0) => Style::new().fg(COMMENT),
        Of::Name(_) => Style::new().fg(FG_DARK),
        Of::Seen(_) => Style::new().fg(COMMENT_LIGHT),
        Of::Arrow(a) if Some(a) == by && v.arrow.is_none_or(|x| x == a) => bold(GREEN),
        Of::Arrow(a) if lit(a) => bold(lanes[v.arrows[a].to % lanes.len()]),
        Of::Arrow(a) if never(a) => Style::new().fg(COMMENT),
        Of::Arrow(a) => Style::new().fg(dim(lanes[v.arrows[a].to % lanes.len()], 0.45)),
        Of::Lane(s) => {
            let mine = (0..v.arrows.len()).filter(|a| v.arrows[*a].to == s);
            if by.is_some_and(|a| v.arrows[a].to == s) && v.arrow.is_none_or(|x| Some(x) == by) {
                bold(GREEN)
            } else if mine.clone().any(lit) {
                bold(lanes[s % lanes.len()])
            } else {
                Style::new().fg(dim(lanes[s % lanes.len()], 0.45))
            }
        }
    };
    let mut lines = Vec::new();
    for row in v.d.canvas.iter().skip(v.oy).take(v.h) {
        let mut lb = Lb::new();
        for c in row.iter().skip(v.ox).take(v.w) {
            lb.push(c.ch.to_string(), style(c.of));
        }
        lines.push(Line::from(lb.spans));
    }
    f.render_widget(Paragraph::new(lines).style(Style::new().bg(BG)), body);

    // in words: the arrow selected, else the state
    let name = |s: Option<usize>| s.map_or("any state", |s| m.states[s].as_str());
    let mut lb = Lb::new();
    match v.arrow.and_then(|a| v.arrows.get(a).map(|x| (a, x))) {
        Some((a, x)) => {
            lb.push(format!(" {} → {} ", name(x.from), name(Some(x.to))), bold(lanes[x.to % lanes.len()]));
            let when = if x.when.iter().any(|w| w == "always") { "always".into() } else { format!("when {}", x.condition()) };
            lb.push(format!(" {when}"), Style::new().fg(FG));
            if never(a) {
                lb.push("   never taken in this waveform", Style::new().fg(YELLOW));
            }
        }
        None => {
            let (out, into) = (v.arrows.iter().filter(|a| a.from == Some(v.sel)).count(), v.arrows.iter().filter(|a| a.to == v.sel).count());
            lb.push(format!(" {} ", name(Some(v.sel))), bold(FG));
            lb.push(format!(" {out} out, {into} in"), Style::new().fg(FG_DARK));
            let s = &m.states[v.sel];
            if m.never_entered().contains(&s) {
                lb.push("   nothing leads to it", Style::new().fg(YELLOW));
            }
            if m.never_left().contains(&s) {
                lb.push("   nothing leads out of it", Style::new().fg(YELLOW));
            }
        }
    }
    if inner.height > 1 {
        f.render_widget(Paragraph::new(Line::from(lb.spans)).style(Style::new().bg(BG_DARK)), Rect { y: inner.y + inner.height - 1, height: 1, ..inner });
    }
}
