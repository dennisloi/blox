//! Drawing. This file lays out the screen (the panes, then the views over
//! them, then what pops up) and has what every part of it uses; each part is
//! drawn by a file of its own in `ui/`.

pub(crate) mod board;
mod cards;
mod diagram;
mod doc;
mod editor;
mod explorer;
mod git;
mod help;
mod log;
mod output;
mod popups;
mod row;
mod sources;
mod states;
pub(crate) mod theme;
mod wave;

pub(crate) use help::{help, Key};
#[cfg(test)]
pub(crate) use theme::light_color;

use theme::*;

use crate::app::bufwin::{buf_name, Layout as WinLayout};
use crate::app::line::LineEdit;
use crate::app::views::ViewId;
use crate::app::{App, Mode};
use crate::template::FieldKind;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Paragraph};
use ratatui::Frame;

/// Spans plus running display width.
pub(crate) struct Lb {
    pub(crate) spans: Vec<Span<'static>>,
    pub(crate) x: usize,
}

impl Lb {
    pub(crate) fn new() -> Lb {
        Lb { spans: Vec::new(), x: 0 }
    }
    pub(crate) fn push(&mut self, text: impl Into<String>, style: Style) {
        let s = Span::styled(text.into(), style);
        self.x += s.width();
        self.spans.push(s);
    }
}

/// The smallest terminal blox draws in; in a smaller one it says so.
const MIN_SIZE: (u16, u16) = (30, 8);

pub fn draw(f: &mut Frame, app: &mut App) {
    let area = f.area();
    app.screen_size = (area.width, area.height);
    app.sync_views();
    app.update_live();
    if area.width < MIN_SIZE.0 || area.height < MIN_SIZE.1 {
        // nothing to click on
        app.click = Default::default();
        f.render_widget(Paragraph::new(format!("blox: {}×{} is too small", area.width, area.height)).wrap(ratatui::widgets::Wrap { trim: true }), area);
        return;
    }
    f.render_widget(Block::new().style(Style::new().bg(BG).fg(FG)), area);
    let v = Layout::vertical([Constraint::Length(1), Constraint::Min(3), Constraint::Length(1), Constraint::Length(1)]).split(area);
    draw_top(f, app, v[0]);
    // explorer | windows | compiled output of the focused window
    let main = if app.explorer.visible {
        let c = Layout::horizontal([Constraint::Length(app.explorer_w.min(v[1].width * 2 / 3)), Constraint::Min(10)]).split(v[1]);
        explorer::draw_explorer(f, app, c[0]);
        app.click.explorer = c[0];
        c[1]
    } else {
        app.click.explorer = Rect::default();
        v[1]
    };
    // the task log under the editor
    let main = if app.log.visible && main.height > 14 {
        let lh = (main.height * app.log_pct / 100).max(5).min(main.height.saturating_sub(6));
        let c = Layout::vertical([Constraint::Min(6), Constraint::Length(lh)]).split(main);
        log::draw_log(f, app, c[1]);
        c[0]
    } else {
        main
    };
    let h = if app.show_output {
        Layout::horizontal([Constraint::Percentage(100 - app.output_pct), Constraint::Percentage(app.output_pct)]).split(main)
    } else {
        Layout::horizontal([Constraint::Percentage(100), Constraint::Length(0)]).split(main)
    };
    let mut rects = Vec::new();
    layout_rects(&app.layout, h[0], &mut rects, &app.win_weights);
    let mut cursor = None;
    let mut results = Vec::new();
    for &(w, r) in &rects {
        // the wheel moved the text: the cursor goes where the text is (the
        // view does not jump back to it), onto a row that fits on screen
        if w == app.win && app.wheel_lock {
            let fix = app.view(w).and_then(|view| editor::wheel_fit(app, &view, r));
            if let Some(row) = fix {
                app.cur.row = row;
            }
        }
        if let Some(view) = app.view(w) {
            let (c, scroll, rows) = editor::draw_editor(f, app, &view, r);
            if c.is_some() {
                cursor = c;
            }
            results.push((w, r, scroll, rows));
        }
    }
    app.click.wins = rects.clone();
    app.click.win_rows.clear();
    for (w, r, scroll, rows) in results {
        app.set_win_scroll(w, scroll);
        if w == app.win {
            app.click.editor = r;
            app.click.rows = rows.clone();
        }
        app.click.win_rows.push((w, rows));
    }
    if app.show_output {
        output::draw_output(f, app, h[1]);
    } else {
        app.click.output = Rect::default();
    }
    draw_status(f, app, v[2]);
    let typed = draw_cmdline(f, app, v[3]);
    let view = app.top_view();
    if let Some((x, y)) = cursor.filter(|_| view.is_none()) {
        // a real cursor on the character, in normal mode too (block shape)
        if !app.explorer.focused && (matches!(app.mode, Mode::Insert | Mode::VisualChar) || (app.mode == Mode::Normal && app.textmode)) {
            f.set_cursor_position((x, y));
        }
        if app.mode == Mode::Insert && app.popup.is_some() {
            popups::draw_popup(f, app, x, y);
        }
    }
    // the view on top covers the panes (and the views under it)
    match view {
        Some(ViewId::Sources) => sources::draw_sources(f, app, v[1]),
        Some(ViewId::Git) => git::draw_git(f, app, v[1]),
        Some(ViewId::Board) => board::draw_board(f, app, v[1]),
        Some(ViewId::Diagram) => diagram::draw_diagram(f, app, v[1]),
        Some(ViewId::States) => states::draw_states(f, app, v[1]),
        Some(ViewId::Wave) => wave::draw_wave(f, app, v[1]),
        Some(ViewId::Doc) => doc::draw_doc(f, app, v[1]),
        Some(ViewId::Addon(a)) => crate::addon::draw_view(f, app, a, v[1]),
        None => {}
    }
    if let Some(c) = typed {
        f.set_cursor_position(c);
    }
    if let Some(prefix) = &app.leader {
        popups::draw_whichkey(f, prefix, v[1]);
    }
    if app.picker.is_some() {
        popups::draw_picker(f, app);
    }
    popups::draw_ask(f, app);
    if app.show_help {
        popups::draw_help(f);
    }
    if let Some((view, text)) = app.keys_popup.clone() {
        popups::draw_keys(f, &view, &text);
    }
    if app.light {
        light_theme(f.buffer_mut());
    }
}

/// Key hints (`key what · key what · …`) packed into at most `max` lines of
/// `width` characters. When they do not all fit, the last line ends with
/// `? all keys` (the whole list: `?` in the view).
pub(crate) fn pack_hints(text: &str, width: usize, max: usize) -> Vec<String> {
    let items: Vec<&str> = text.split(" · ").map(|s| s.trim()).filter(|s| !s.is_empty()).collect();
    let len = |s: &str| s.chars().count();
    let pack = |room_last: usize| -> (Vec<String>, usize) {
        let mut lines: Vec<String> = vec![String::new()];
        let mut used = 0;
        for it in &items {
            let room = if lines.len() == max { room_last } else { width };
            let cur = lines.last().unwrap();
            let need = if cur.is_empty() { len(it) } else { len(cur) + 3 + len(it) };
            if need <= room {
                let cur = lines.last_mut().unwrap();
                if !cur.is_empty() {
                    cur.push_str(" · ");
                }
                cur.push_str(it);
                used += 1;
            } else if lines.len() < max && !cur.is_empty() && len(it) <= width {
                lines.push(it.to_string());
                used += 1;
            } else {
                break;
            }
        }
        (lines, used)
    };
    let (lines, used) = pack(width);
    if used == items.len() || max == 0 {
        return lines;
    }
    const MORE: &str = "? all keys";
    let (mut lines, _) = pack(width.saturating_sub(MORE.len() + 3));
    let last = lines.last_mut().unwrap();
    if !last.is_empty() {
        last.push_str(" · ");
    }
    last.push_str(MORE);
    lines
}

/// A view's key hints in its bottom border: as many as fit in `width`.
pub(crate) fn hint_bar(text: &str, width: u16) -> Line<'static> {
    let s = pack_hints(text, (width as usize).saturating_sub(4), 1).into_iter().next().unwrap_or_default();
    Line::from(Span::styled(format!(" {s} "), Style::new().fg(COMMENT))).right_aligned()
}

fn draw_top(f: &mut Frame, app: &App, area: Rect) {
    // bufferline (LazyVim): one tab per buffer, H / L to move
    let mut lb = Lb::new();
    lb.push(" ▣ blox ", Style::new().bg(MAGENTA).fg(BG_DARK).add_modifier(Modifier::BOLD));
    lb.push(" ", Style::new());
    for (k, id) in app.buffer_ids().into_iter().enumerate() {
        let active = id == app.active;
        let name = buf_name(app.buffer_file(id));
        let dirty = if app.buffer_dirty(id) { " ●" } else { "" };
        let st = if active { Style::new().bg(BG_HL).fg(FG).add_modifier(Modifier::BOLD) } else { Style::new().fg(COMMENT) };
        lb.push(format!(" {} {name}{dirty} ", k + 1), st);
        if active {
            if let Some(s) = lb.spans.last_mut() {
                s.style = s.style.underline_color(BLUE).add_modifier(Modifier::UNDERLINED);
            }
        }
    }
    let status = format!("{} ", app.analyzer_status);
    let cols = Layout::horizontal([Constraint::Min(0), Constraint::Length(status.chars().count() as u16)]).split(area);
    f.render_widget(Paragraph::new(Line::from(lb.spans)).style(Style::new().bg(BG_DARK)), cols[0]);
    f.render_widget(Paragraph::new(Span::styled(status, Style::new().fg(COMMENT))).style(Style::new().bg(BG_DARK)), cols[1]);
}

/// The window tree -> one rectangle per window.
fn layout_rects(l: &WinLayout, area: Rect, out: &mut Vec<(usize, Rect)>, weights: &std::collections::HashMap<usize, u32>) {
    match l {
        WinLayout::Leaf(w) => out.push((*w, area)),
        WinLayout::Split { vertical, kids } => {
            let ws: Vec<u32> = kids.iter().map(|k| weights.get(&k.first_leaf()).copied().unwrap_or(10)).collect();
            let total: u32 = ws.iter().sum::<u32>().max(1);
            let cons: Vec<Constraint> = ws.iter().map(|w| Constraint::Ratio(*w, total)).collect();
            let parts = if *vertical { Layout::horizontal(cons).split(area) } else { Layout::vertical(cons).split(area) };
            for (k, r) in kids.iter().zip(parts.iter()) {
                layout_rects(k, *r, out, weights);
            }
        }
    }
}

fn draw_status(f: &mut Frame, app: &App, area: Rect) {
    let mc = if app.mode == Mode::Normal && app.textmode { TEAL } else { mode_color(app.mode) };
    let mode = match app.mode {
        Mode::Normal if app.textmode => " TEXT ",
        Mode::Normal => " NORMAL ",
        Mode::Insert => " INSERT ",
        Mode::Command => " COMMAND ",
        Mode::Search => " SEARCH ",
        Mode::Visual if app.block.is_some() => " V-BLOCK ",
        Mode::Visual => if app.multi.is_some() { " MULTI " } else { " V-LINE " },
        Mode::VisualChar => " VISUAL ",
    };
    let mut left = Lb::new();
    left.push(mode, Style::new().bg(mc).fg(BG_DARK).add_modifier(Modifier::BOLD));
    left.push(" ", Style::new().bg(BG_HL));
    let crumbs = app.breadcrumb();
    let crumb = if crumbs.is_empty() { app.cur_ctx().name().to_string() } else { crumbs.join(" › ") };
    left.push(format!("{crumb} "), Style::new().bg(BG_HL).fg(FG_DARK));

    let mut right = Lb::new();
    if let Some(fd) = app.field_def(app.cur.row, app.cur.field) {
        let kind = match &fd.kind {
            FieldKind::Ident => "ident",
            FieldKind::Type => "type",
            FieldKind::Expr => "expr",
            FieldKind::Choice(_) => "choice ^a/^x",
            FieldKind::Name => "name",
            FieldKind::Text => "text",
        };
        right.push(format!("‹{}› {kind}  ", fd.name), Style::new().fg(COMMENT));
    }
    if let Some(t) = app.live_status() {
        right.push(format!("◷ {t}  "), Style::new().fg(CYAN));
    }
    if let Some(t) = app.task_status() {
        let c = if t.starts_with('✓') { GREEN } else if t.starts_with('✗') { RED } else { CYAN };
        right.push(format!("{t}  "), Style::new().fg(c));
    }
    crate::addon::draw_status(&mut right, app);
    let (e, w) = app.diag_counts();
    if e > 0 {
        right.push(format!("● {e} "), Style::new().fg(RED));
    }
    if w > 0 {
        right.push(format!("▲ {w} "), Style::new().fg(YELLOW));
    }
    if e == 0 && w == 0 {
        right.push("✓ ", Style::new().fg(GREEN));
    }
    let vc = if app.vsg_status.starts_with("vsg ✓") { GREEN } else if app.vsg_status.starts_with("vsg:") { RED } else { COMMENT };
    right.push(format!(" {} ", app.vsg_status), Style::new().fg(vc).bg(BG_HL));
    right.push(format!("vhdl_lang {:.1}ms ", app.analysis_ms), Style::new().fg(COMMENT).bg(BG_HL));
    right.push(format!(" {}/{} ", app.cur.row + 1, app.rows.len()), Style::new().bg(mc).fg(BG_DARK).add_modifier(Modifier::BOLD));

    let rw = right.x as u16;
    let cols = Layout::horizontal([Constraint::Min(0), Constraint::Length(rw)]).split(area);
    f.render_widget(Paragraph::new(Line::from(left.spans)).style(Style::new().bg(BG_DARK)), cols[0]);
    f.render_widget(Paragraph::new(Line::from(right.spans)).style(Style::new().bg(BG_DARK)), cols[1]);
}

/// The part of a line being typed that fits in `room` columns, and the
/// column of the cursor in it: a long line moves along with its cursor.
pub(crate) fn typed_part(line: &LineEdit, room: usize) -> (String, usize) {
    let width = |s: &str| Span::raw(s).width();
    let before = line.before();
    let mut skip = 0;
    // the cursor needs a column too
    while width(&before[skip..]) >= room.max(1) {
        skip += before[skip..].chars().next().map(char::len_utf8).unwrap_or(1);
    }
    (line[skip..].to_string(), width(&before[skip..]))
}

/// A line being typed, after its label. Returns where the cursor is.
pub(crate) fn draw_typed(f: &mut Frame, area: Rect, label: Span<'static>, line: &LineEdit) -> (u16, u16) {
    let lw = label.width().min(area.width as usize);
    let (text, x) = typed_part(line, area.width as usize - lw);
    f.render_widget(Paragraph::new(Line::from(vec![label, Span::styled(text, Style::new().fg(FG))])).style(Style::new().bg(BG_HL)), area);
    ((area.x + (lw + x) as u16).min(area.right().saturating_sub(1)), area.y)
}

fn draw_cmdline(f: &mut Frame, app: &App, area: Rect) -> Option<(u16, u16)> {
    let fg = Style::new().fg(FG);
    if app.mode == Mode::Command {
        return Some(draw_typed(f, area, Span::styled(":", fg), &app.cmdline));
    }
    if app.mode == Mode::Search {
        return Some(draw_typed(f, area, Span::styled("/", fg), &app.search));
    }
    if let Some(p) = &app.explorer.prompt {
        return Some(draw_typed(f, area, Span::styled(p.label(), Style::new().fg(ORANGE)), &p.text));
    }
    let left = if let Some((m, err)) = &app.msg {
        Span::styled(m.clone(), Style::new().fg(if *err { RED } else { FG_DARK }))
    } else if let Some(d) = app.row_diags(app.cur.row).and_then(|v| v.first()).and_then(|(i, _)| app.diags.get(*i)) {
        let fixes = app.code_actions().len();
        let hint = if fixes > 0 { format!("   ␣ca: {fixes} fix{}", if fixes == 1 { "" } else { "es" }) } else { String::new() };
        Span::styled(format!("{}{hint}", d.msg.lines().next().unwrap_or("")), Style::new().fg(sev_color(d.sev)))
    } else {
        Span::raw("")
    };
    let showcmd = format!(
        "{}{}{}{} ",
        if app.count > 0 { app.count.to_string() } else { String::new() },
        app.pending,
        app.op,
        app.leader.as_ref().map(|l| format!("␣{l}")).unwrap_or_default()
    );
    let cols = Layout::horizontal([Constraint::Min(0), Constraint::Length(showcmd.len() as u16)]).split(area);
    f.render_widget(Paragraph::new(Line::from(left)).style(Style::new().bg(BG)), cols[0]);
    f.render_widget(Paragraph::new(Span::styled(showcmd, Style::new().fg(FG))).style(Style::new().bg(BG)), cols[1]);
    None
}
