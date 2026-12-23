//! The git view.

use super::theme::*;
use super::{draw_typed, pack_hints, Lb};
use crate::app::App;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Clear, Paragraph};
use ratatui::Frame;

/// A submodule's state in a few marks: (text, colour) pieces.
fn sub_marks(m: &crate::git::Submodule) -> Vec<(String, Color)> {
    let mut out = Vec::new();
    if !m.inited {
        out.push(("not initialised".into(), RED));
        return out;
    }
    if m.conflict {
        out.push(("conflict".into(), RED));
    }
    if m.moved() {
        out.push(("≠ recorded".into(), YELLOW));
    }
    if m.dirty > 0 {
        out.push((format!("~{} changed", m.dirty), YELLOW));
    }
    if m.ahead > 0 || m.behind > 0 {
        out.push((format!("↑{} ↓{}", m.ahead, m.behind), CYAN));
    }
    if out.is_empty() {
        out.push(("✓".into(), GREEN));
    }
    out
}

/// The git view over the main area.
pub(super) fn draw_git(f: &mut Frame, app: &mut App, area: Rect) {
    use crate::app::gitview::{Input, Tab, TABS};
    use crate::git::Area;
    let Some(v) = app.git.as_mut() else { return };
    f.render_widget(Clear, area);
    let name = |p: &std::path::Path| p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let mut crumbs: Vec<String> = Vec::new();
    for (k, p) in v.stack.iter().enumerate() {
        crumbs.push(if k == 0 { name(p) } else { p.strip_prefix(&v.stack[k - 1]).map(|r| r.display().to_string()).unwrap_or_else(|_| name(p)) });
    }
    let h = &v.status.head;
    let branch = match &h.branch {
        Some(b) => b.clone(),
        None => format!("detached at {}", h.oid.chars().take(8).collect::<String>()),
    };
    let ab = match (&h.upstream, h.ahead, h.behind) {
        (None, _, _) if h.branch.is_some() => " · no upstream".to_string(),
        (Some(u), a, b) => format!(" · {u} ↑{a} ↓{b}"),
        _ => String::new(),
    };
    let block = Block::bordered()
        .border_type(BorderType::Rounded)
        .border_style(Style::new().fg(ORANGE))
        .title(Span::styled(format!(" ⎇ git · {} · {branch}{ab} ", crumbs.join(" › ")), Style::new().fg(ORANGE).add_modifier(Modifier::BOLD)))
        .title(Line::from(Span::styled(if v.stack.len() > 1 { " a submodule: q back to the parent ".to_string() } else { String::new() }, Style::new().fg(COMMENT))).right_aligned());
    let inner = block.inner(area);
    f.render_widget(block, area);
    if inner.height < 6 || inner.width < 40 {
        return;
    }
    // the tabs
    let attention = v.subs.iter().filter(|m| !(sub_marks(m).len() == 1 && sub_marks(m)[0].1 == GREEN)).count();
    let mut tl = Lb::new();
    for (k, t) in TABS.iter().enumerate() {
        let n = match t {
            Tab::Status => v.rows.len(),
            Tab::Submodules => v.subs.len(),
            Tab::Log => v.log.len(),
            Tab::Branches => v.branches.iter().filter(|b| !b.remote).count(),
        };
        let warn = if *t == Tab::Submodules && attention > 0 { format!(" ⚠{attention}") } else { String::new() };
        let label = format!(" {} {} ({n}){warn} ", k + 1, t.title());
        let st = if *t == v.tab { Style::new().fg(BG).bg(ORANGE).add_modifier(Modifier::BOLD) } else { Style::new().fg(if warn.is_empty() { FG_DARK } else { YELLOW }) };
        tl.push(label, st);
        tl.push(" ", Style::new());
    }
    if let Some(e) = &v.err {
        tl.push(format!("  {e}"), Style::new().fg(RED));
    }
    f.render_widget(Paragraph::new(Line::from(tl.spans)).style(Style::new().bg(BG_DARK)), Rect::new(inner.x, inner.y, inner.width, 1));
    // the keys: this tab's, then the ones of every tab
    let keys = match v.tab {
        Tab::Status => "j/k move · s stage/unstage · a stage all · u unstage all · d discard · c commit · C amend · Enter open file / submodule",
        Tab::Submodules => "j/k move · Enter open it (its own git) · u update to the recorded commit · U all · c check out branch/tag · l pull its branch · f fetch · a record it",
        Tab::Log => "j/k move · the commit on the right · y copy its hash",
        Tab::Branches => "j/k move · Enter check out · n new branch · D delete",
    };
    let all = "Tab/1-4 tabs · J/K scroll the right · r reload · f fetch · p pull · P push · z stash · Z pop · : command · q back / close";
    app.hints.insert("git", format!("{keys} · {all}"));
    let hint = Rect::new(inner.x, inner.bottom() - 2, inner.width, 2);
    let line = |s: &str| {
        let s = pack_hints(s, inner.width as usize - 1, 1).into_iter().next().unwrap_or_default();
        Line::from(Span::styled(format!("{s} "), Style::new().fg(COMMENT))).right_aligned()
    };
    f.render_widget(Paragraph::new(vec![line(keys), line(all)]).style(Style::new().bg(BG_DARK)), hint);
    let input_h = u16::from(v.input.is_some());
    let body = Rect::new(inner.x, inner.y + 1, inner.width, inner.height.saturating_sub(3 + input_h));
    if let Some((what, text)) = &v.input {
        let label = match what {
            Input::Commit => "commit message: ",
            Input::Amend => "amend, message: ",
            Input::NewBranch => "new branch (from here): ",
            Input::Confirm(_) => "",
        };
        let r = Rect::new(inner.x, body.bottom(), inner.width, 1);
        if matches!(what, Input::Confirm(_)) {
            let question = Span::styled(text.to_string(), Style::new().fg(YELLOW).add_modifier(Modifier::BOLD));
            f.render_widget(Paragraph::new(question).style(Style::new().bg(BG_HL)), r);
        } else {
            let at = draw_typed(f, r, Span::styled(label, Style::new().fg(ORANGE)), text);
            f.set_cursor_position(at);
        }
    }
    let cols = Layout::horizontal([Constraint::Percentage(50), Constraint::Percentage(50)]).split(body);
    let (list, prev) = (cols[0], cols[1]);
    v.list_h = list.height as usize;
    // the list: lines, and the one of the selection
    let mut lines: Vec<Line> = Vec::new();
    let mut sel_line = 0usize;
    let w = list.width as usize;
    let sel = v.sel();
    match v.tab {
        Tab::Status => {
            let mut last: Option<Area> = None;
            for (k, (a, i)) in v.rows.iter().enumerate() {
                if last != Some(*a) {
                    let n = v.rows.iter().filter(|(x, _)| x == a).count();
                    let (t, c) = match a {
                        Area::Conflict => ("conflicts", RED),
                        Area::Staged => ("staged (c commits them)", GREEN),
                        Area::Unstaged => ("changes", YELLOW),
                        Area::Untracked => ("untracked", COMMENT),
                    };
                    lines.push(Line::from(Span::styled(format!(" {t} ({n})"), Style::new().fg(c).add_modifier(Modifier::BOLD))));
                    last = Some(*a);
                }
                let c = &v.status.changes[*i];
                let letter = match a {
                    Area::Staged => c.x,
                    Area::Unstaged => c.y,
                    Area::Untracked => '?',
                    Area::Conflict => 'U',
                };
                let col = match letter {
                    'M' => YELLOW,
                    'A' | '?' => GREEN,
                    'D' => RED,
                    'R' | 'C' => CYAN,
                    _ => RED,
                };
                let mut lb = Lb::new();
                lb.push(format!("   {letter} "), Style::new().fg(col).add_modifier(Modifier::BOLD));
                lb.push(c.path.clone(), Style::new().fg(FG));
                if let Some(f0) = &c.from {
                    lb.push(format!(" ← {f0}"), Style::new().fg(COMMENT));
                }
                if let Some((commit, modified, untracked)) = c.sub {
                    let mut what = Vec::new();
                    if commit {
                        what.push("new commit");
                    }
                    if modified {
                        what.push("changes inside");
                    }
                    if untracked {
                        what.push("untracked inside");
                    }
                    lb.push(format!("  ⎔ submodule: {}", what.join(", ")), Style::new().fg(MAGENTA));
                }
                let mut line = Line::from(lb.spans);
                if k == sel {
                    sel_line = lines.len();
                    line = line.style(Style::new().bg(BG_HL));
                }
                lines.push(line);
            }
            if v.rows.is_empty() {
                lines.push(Line::from(Span::styled(" nothing to commit: the work tree is clean", Style::new().fg(GREEN))));
            }
        }
        Tab::Submodules => {
            // the project's own (paths from it), then the rest of the repository
            let mine = format!("{}/", v.project);
            let grouped = v.stack.len() == 1 && !v.project.is_empty();
            let own = |m: &crate::git::Submodule| !grouped || m.path.starts_with(&mine);
            let shown_path = |m: &crate::git::Submodule| if grouped && own(m) { m.path[mine.len()..].to_string() } else { m.path.clone() };
            // the width of the project's own paths; longer ones end with …
            let pw = v.subs.iter().filter(|m| own(m)).map(|m| shown_path(m).chars().count()).max().unwrap_or(4).max(24).min(w / 2);
            let mut last_own: Option<bool> = None;
            for (k, m) in v.subs.iter().enumerate() {
                let own = own(m);
                if grouped && last_own != Some(own) {
                    let t = if own { format!(" this project ({})", v.project) } else { " elsewhere in the repository".to_string() };
                    lines.push(Line::from(Span::styled(t, Style::new().fg(if own { ORANGE } else { COMMENT }).add_modifier(Modifier::BOLD))));
                    last_own = Some(own);
                }
                let mut lb = Lb::new();
                lb.push(" ⎔ ", Style::new().fg(MAGENTA));
                let p = shown_path(m);
                let shown: String = if p.chars().count() > pw { format!("…{}", p.chars().rev().take(pw - 1).collect::<Vec<_>>().into_iter().rev().collect::<String>()) } else { p };
                lb.push(format!("{shown:<pw$} "), Style::new().fg(if own { FG } else { COMMENT }));
                let br = match (&m.branch, m.inited) {
                    (_, false) => "-".to_string(),
                    (Some(b), _) => b.clone(),
                    (None, _) => "detached".to_string(),
                };
                lb.push(format!("{br} "), Style::new().fg(if m.branch.is_some() { BLUE } else { FG_DARK }));
                if m.inited {
                    let ver = m.tags.first().cloned().unwrap_or_else(|| m.describe.clone());
                    lb.push(format!("{ver} "), Style::new().fg(CYAN));
                }
                for (t, c) in sub_marks(m) {
                    lb.push(format!("{t} "), Style::new().fg(c));
                }
                let mut line = Line::from(lb.spans);
                if k == sel {
                    sel_line = lines.len();
                    line = line.style(Style::new().bg(BG_HL));
                }
                lines.push(line);
            }
            if v.subs.is_empty() {
                lines.push(Line::from(Span::styled(" no submodules here (.gitmodules)", Style::new().fg(COMMENT))));
            }
        }
        Tab::Log => {
            for (k, c) in v.log.iter().enumerate() {
                let mut lb = Lb::new();
                lb.push(format!(" {} ", c.short), Style::new().fg(YELLOW));
                lb.push(format!("{} ", c.date), Style::new().fg(COMMENT));
                if !c.refs.is_empty() {
                    lb.push(format!("({}) ", c.refs), Style::new().fg(ORANGE));
                }
                lb.push(c.subject.clone(), Style::new().fg(FG));
                lb.push(format!("  {}", c.author), Style::new().fg(COMMENT));
                let mut line = Line::from(lb.spans);
                if k == sel {
                    sel_line = lines.len();
                    line = line.style(Style::new().bg(BG_HL));
                }
                lines.push(line);
            }
        }
        Tab::Branches => {
            for (k, b) in v.branches.iter().enumerate() {
                let mut lb = Lb::new();
                lb.push(if b.current { " * " } else { "   " }, Style::new().fg(GREEN).add_modifier(Modifier::BOLD));
                lb.push(format!("{} ", b.name), Style::new().fg(if b.current { GREEN } else if b.remote { COMMENT } else { FG }));
                if !b.upstream.is_empty() {
                    lb.push(format!("→ {} {} ", b.upstream, b.track), Style::new().fg(CYAN));
                }
                lb.push(format!("{} {}", b.short, b.subject), Style::new().fg(COMMENT));
                let mut line = Line::from(lb.spans);
                if k == sel {
                    sel_line = lines.len();
                    line = line.style(Style::new().bg(BG_HL));
                }
                lines.push(line);
            }
        }
    }
    let skip = sel_line.saturating_sub(list.height.saturating_sub(2) as usize);
    let shown: Vec<Line> = lines.into_iter().skip(skip).take(list.height as usize).collect();
    f.render_widget(Paragraph::new(shown).style(Style::new().bg(BG)), list);
    // the preview
    let pl: Vec<Line> = v
        .preview
        .lines()
        .skip(v.pscroll)
        .take(prev.height as usize)
        .map(|l| {
            let c = if l.starts_with("+++") || l.starts_with("---") || l.starts_with("diff ") || l.starts_with("commit ") || l.starts_with("submodule ") {
                FG
            } else if l.starts_with('+') {
                GREEN
            } else if l.starts_with('-') {
                RED
            } else if l.starts_with("~ ") || l.starts_with("^ ") {
                YELLOW
            } else if l.starts_with("@@") || l.starts_with("= ") {
                CYAN
            } else if l.contains('✗') || l.contains("NOT INITIALISED") || l.contains("CONFLICT") {
                RED
            } else if l.contains('≠') {
                YELLOW
            } else {
                FG_DARK
            };
            let bold = l.starts_with("diff ") || l.starts_with("commit ") || l.starts_with("submodule ");
            Line::from(Span::styled(format!(" {}", l.replace('\t', "    ")), Style::new().fg(c).add_modifier(if bold { Modifier::BOLD } else { Modifier::empty() })))
        })
        .collect();
    let pb = Block::new().borders(ratatui::widgets::Borders::LEFT).border_style(Style::new().fg(GUTTER));
    f.render_widget(Paragraph::new(pl).block(pb).style(Style::new().bg(BG_DARK)), prev);
}
