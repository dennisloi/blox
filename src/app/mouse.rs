//! Mouse: click a field / an output line, wheel scrolls.

use super::{App, Mode};
use ratatui::crossterm::event::{KeyCode, KeyEvent, MouseButton, MouseEvent, MouseEventKind};
use ratatui::layout::Rect;

fn inside(r: Rect, x: u16, y: u16) -> bool {
    x >= r.x && x < r.x + r.width && y >= r.y && y < r.y + r.height
}

impl App {
    /// The task log: drag selects lines (copied on release), the wheel
    /// scrolls, a click on a message goes there. True if handled.
    fn log_mouse(&mut self, m: MouseEvent) -> bool {
        let (x, y) = (m.column, m.row);
        let in_text = inside(self.click.log_text, x, y);
        let in_msgs = inside(self.click.log_msgs, x, y);
        // below the last line of a short log: the last line
        let last = self.log_task().map(|t| t.lines.len().saturating_sub(1)).unwrap_or(0);
        let line = (self.click.log_first + y.saturating_sub(self.click.log_text.y) as usize).min(last);
        match m.kind {
            MouseEventKind::Down(MouseButton::Left) if in_text => {
                self.log.focused = true;
                self.log.pane = 0;
                self.log.cur = line;
                self.log.sel = Some((line, line));
                self.log.dragging = true;
                true
            }
            MouseEventKind::Drag(MouseButton::Left) if self.log.dragging => {
                let r = self.click.log_text;
                // dragging past the edges scrolls
                if y < r.y {
                    self.log.back += 1;
                } else if y >= r.y + r.height {
                    self.log.back = self.log.back.saturating_sub(1);
                }
                let yy = y.clamp(r.y, (r.y + r.height).saturating_sub(1));
                let line = (self.click.log_first + (yy - r.y) as usize).min(last);
                if let Some((a, _)) = self.log.sel {
                    self.log.sel = Some((a, line));
                }
                true
            }
            MouseEventKind::Up(MouseButton::Left) if self.log.dragging => {
                self.log.dragging = false;
                if let Some(s) = self.log.sel {
                    self.copy_log(Some(s));
                }
                true
            }
            MouseEventKind::Down(MouseButton::Left) if in_msgs => {
                let k = self.click.log_msg_rows.get(y.saturating_sub(self.click.log_msgs.y) as usize).copied();
                // a click selects the message (the list focused); on the selected one it goes there
                let again = self.log.focused && self.log.pane == 1 && k == Some(self.log.msel);
                if let Some(k) = k {
                    self.log.focused = true;
                    self.log.pane = 1;
                    self.log.msel = k;
                }
                if !again {
                    return true;
                }
                if let Some(crate::app::run::LogRow { msg, file: f, line: l, .. }) = k.and_then(|k| self.log_rows().get(k).cloned()) {
                    match f {
                        Some(f) => self.goto_location(&f, l, 0, &msg),
                        None => {
                            let how = crate::clipboard::copy(&msg);
                            self.info(format!("copied the message ({how})"));
                        }
                    }
                }
                true
            }
            // the message list: the view moves, the selection stays in it
            MouseEventKind::ScrollUp | MouseEventKind::ScrollDown if in_msgs => {
                let n = self.log_rows().len();
                let shown = (self.click.log_msgs.height as usize).max(1);
                let top = if m.kind == MouseEventKind::ScrollUp { self.log.mtop.saturating_sub(3) } else { (self.log.mtop + 3).min(n.saturating_sub(shown)) };
                self.log.mtop = top;
                self.log.msel = self.log.msel.clamp(top, (top + shown).saturating_sub(1).max(top)).min(n.saturating_sub(1));
                true
            }
            MouseEventKind::ScrollUp if in_text => {
                let n = self.log_task().map(|t| t.lines.len()).unwrap_or(0);
                self.log.back = (self.log.back + 3).min(n.saturating_sub(1));
                true
            }
            MouseEventKind::ScrollDown if in_text => {
                self.log.back = self.log.back.saturating_sub(3);
                true
            }
            _ => false,
        }
    }

    pub fn on_mouse(&mut self, m: MouseEvent) {
        self.sync_views();
        self.rename_track_start();
        if !matches!(m.kind, MouseEventKind::ScrollDown | MouseEventKind::ScrollUp | MouseEventKind::Moved) {
            self.wheel_lock = false;
        }
        self.on_mouse_in(m);
        self.rename_track_end();
        self.update_port_hint();
        self.sync_explorer();
    }

    /// A picker or a view covers the panes: the wheel is its up and down, and
    /// a click is not for what is under it. The buffer line stays in sight.
    fn mouse_over_editor(&mut self, m: MouseEvent) {
        let code = match m.kind {
            MouseEventKind::ScrollDown => KeyCode::Down,
            MouseEventKind::ScrollUp => KeyCode::Up,
            MouseEventKind::Down(MouseButton::Left) if m.row == 0 && self.typed_line().is_none() => {
                if let Some(id) = self.buffer_tab_at(m.column) {
                    self.switch_buffer(id);
                }
                return;
            }
            _ => return,
        };
        // not into a line being typed (↑ ↓ are the picker's own keys)
        if self.mode != Mode::Normal || (self.picker.is_none() && self.typed_line().is_some()) {
            return;
        }
        for _ in 0..3 {
            self.on_key(KeyEvent::from(code));
        }
    }

    fn on_mouse_in(&mut self, m: MouseEvent) {
        if self.show_help || self.keys_popup.is_some() || self.ask.is_some() {
            return;
        }
        let (x, y) = (m.column, m.row);
        if self.picker.is_some() || self.top_view().is_some() {
            return self.mouse_over_editor(m);
        }
        if self.log.visible && self.log_mouse(m) {
            return;
        }
        if matches!(m.kind, MouseEventKind::Down(_)) {
            self.log.focused = false;
        }
        match m.kind {
            MouseEventKind::Down(MouseButton::Left) => {
                self.popup = None;
                self.leader = None;
                self.out_sel = None;
                if matches!(self.mode, Mode::Visual | Mode::VisualChar) {
                    self.stop_visual();
                }
                // the buffer line: a click on a tab shows that buffer
                if y == 0 {
                    if let Some(id) = self.buffer_tab_at(x) {
                        if id != self.active {
                            self.switch_buffer(id);
                        }
                    }
                    return;
                }
                // explorer: click selects, a second click opens
                if inside(self.click.explorer, x, y) {
                    let row = (y.saturating_sub(self.click.explorer.y + 1)) as usize + self.explorer.scroll;
                    if row < self.explorer.entries.len() {
                        let again = self.explorer.sel == row && self.explorer.focused;
                        self.explorer.sel = row;
                        self.explorer.focused = true;
                        if again {
                            self.explorer_key(KeyEvent::from(KeyCode::Enter));
                        }
                    }
                    return;
                }
                // another window: focus it first
                if let Some(&(w, _)) = self.click.wins.iter().find(|(_, r)| inside(*r, x, y)) {
                    if w != self.win {
                        self.focus_win(w);
                        if let Some((_, rows)) = self.click.win_rows.iter().find(|(ww, _)| *ww == w) {
                            self.click.rows = rows.clone();
                        }
                        if let Some(&(_, r)) = self.click.wins.iter().find(|(ww, _)| *ww == w) {
                            self.click.editor = r;
                        }
                    }
                }
                self.explorer.focused = false;
                if inside(self.click.editor, x, y) {
                    let Some((_, ri, fields)) = self.click.rows.iter().find(|(ry, _, _)| *ry == y).cloned() else { return };
                    if self.mode == Mode::Insert {
                        self.leave_field();
                    }
                    self.cur.row = ri;
                    // the field under the click, else the closest one to its left
                    let hit = fields.iter().find(|s| (s.from..s.to).contains(&(x as usize))).or_else(|| fields.iter().rev().find(|s| x as usize >= s.from)).or(fields.first());
                    match hit {
                        Some(s) => {
                            self.cur.field = s.field;
                            // (not onto the next line of the field)
                            let end = crate::expr::lines(self.field_text(ri, s.field).unwrap_or("")).iter().find(|l| l.from == s.ch).map_or(usize::MAX, |l| l.b);
                            self.cur.ch = (s.ch + (x as usize).saturating_sub(s.from)).min(end);
                        }
                        None => self.cur.field = 0,
                    }
                    self.clamp();
                    if self.mode == Mode::Insert && self.nfields(self.cur.row) == 0 {
                        self.stop_insert();
                    }
                    if self.mode == Mode::Command || self.mode == Mode::Search {
                        self.mode = Mode::Normal;
                    }
                    self.drag = Some((false, self.cur.row));
                } else if inside(self.click.output, x, y) {
                    let line = self.click.out_scroll + (y - self.click.output.y) as usize;
                    self.drag = Some((true, line));
                    let Some(&(id, kind, sub)) = self.compiled.owner.get(line) else { return };
                    if let Some(i) = self.rows.iter().position(|r| r.id == id && r.kind == kind && r.sub == sub) {
                        if self.mode == Mode::Insert {
                            self.leave_field();
                            self.stop_insert();
                        }
                        self.cur.row = i;
                        self.cur.field = 0;
                        self.clamp();
                    }
                }
            }
            MouseEventKind::Drag(MouseButton::Left) => match self.drag {
                Some((false, start)) => {
                    // rows: visual line selection
                    let row = self.click.rows.iter().find(|(ry, _, _)| *ry == y).map(|(_, ri, _)| *ri).or_else(|| {
                        // dragged past the top / bottom: extend to the edge
                        let first = self.click.rows.first().map(|r| (r.0, r.1));
                        let last = self.click.rows.last().map(|r| (r.0, r.1));
                        match (first, last) {
                            (Some((fy, fr)), _) if y < fy => Some(fr.saturating_sub(1)),
                            (_, Some((ly, lr))) if y > ly => Some(lr + 1),
                            _ => None,
                        }
                    });
                    if let Some(row) = row {
                        if self.mode == Mode::Insert {
                            self.leave_field();
                            self.stop_insert();
                        }
                        if row != start || self.mode == Mode::Visual {
                            self.visual_anchor = Some(start);
                            self.mode = Mode::Visual;
                            self.cur.row = row.min(self.rows.len().saturating_sub(1));
                        }
                    }
                }
                Some((true, start)) => {
                    let top = self.click.output.y;
                    let line = self.click.out_scroll + y.saturating_sub(top) as usize;
                    let line = line.min(self.compiled.lines.len().saturating_sub(1));
                    self.out_sel = Some((start, line));
                }
                None => {}
            },
            MouseEventKind::Up(MouseButton::Left) => {
                match self.drag.take() {
                    Some((false, _)) if self.mode == Mode::Visual => {
                        // copy right away; the selection stays for y / d / I / A
                        if let Some((a, b)) = self.visual_range() {
                            let paths = self.nodes_in_rows(a, b);
                            let text = self.text_of(&paths);
                            let how = crate::clipboard::copy(&text);
                            self.info(format!("copied {} lines ({how}) · y d I A s act on the selection", text.lines().count()));
                        }
                    }
                    Some((true, _)) => {
                        if let Some((a, b)) = self.out_sel {
                            let (a, b) = (a.min(b), a.max(b));
                            let text = self.compiled.lines[a..=b.min(self.compiled.lines.len().saturating_sub(1))].join("\n") + "\n";
                            let how = crate::clipboard::copy(&text);
                            self.info(format!("copied output lines {}-{} ({how})", a + 1, b + 1));
                        }
                    }
                    _ => {}
                }
            }
            // the explorer: its list moves, the selection stays in view
            MouseEventKind::ScrollDown | MouseEventKind::ScrollUp if self.explorer.visible && inside(self.click.explorer, x, y) => {
                let n = self.explorer.entries.len();
                let shown = (self.click.explorer.height as usize).saturating_sub(2).max(1);
                let e = &mut self.explorer;
                e.scroll = if m.kind == MouseEventKind::ScrollUp { e.scroll.saturating_sub(3) } else { (e.scroll + 3).min(n.saturating_sub(shown)) };
                e.sel = e.sel.clamp(e.scroll, (e.scroll + shown).saturating_sub(1).max(e.scroll)).min(n.saturating_sub(1));
            }
            MouseEventKind::ScrollDown | MouseEventKind::ScrollUp => {
                if self.mode == Mode::Insert {
                    self.leave_field();
                    self.stop_insert();
                }
                self.wheel(m.kind == MouseEventKind::ScrollDown, 3);
            }
            _ => {}
        }
    }

    /// The wheel: the text moves first, the cursor only when the text is at
    /// its end (and to stay on screen, with the scrolloff of the drawing).
    pub(crate) fn wheel(&mut self, down: bool, step: usize) {
        self.wheel_lock = true;
        let n = self.rows.len();
        let h = (self.click.editor.height as usize).saturating_sub(2);
        if n == 0 {
            return;
        }
        if h == 0 {
            return self.move_rows(if down { step as isize } else { -(step as isize) });
        }
        // as far as the drawing goes with the cursor on the last row
        let so = 3.min(h / 2);
        let max = (n + so).saturating_sub(h).max(self.scroll);
        let before = self.scroll;
        let after = if down { (before + step).min(max) } else { before.saturating_sub(step) };
        let left = step - before.abs_diff(after);
        self.scroll = after;
        // keep the cursor inside what the drawing allows for this offset
        let lo = if after == 0 { 0 } else { after + so };
        let hi = (after + h).saturating_sub(1 + so).min(n - 1);
        let row = self.cur.row.clamp(lo.min(hi), hi);
        if row != self.cur.row {
            self.cur.row = row;
            self.clamp();
        }
        if left > 0 {
            self.move_rows(if down { left as isize } else { -(left as isize) });
        }
    }

    /// The buffer whose tab is at column `x` of the buffer line (laid out
    /// as `ui::draw_top` draws it).
    pub(crate) fn buffer_tab_at(&self, x: u16) -> Option<usize> {
        let w = |t: &str| ratatui::text::Span::raw(t.to_string()).width() as u16;
        let mut at = w(" ▣ blox ") + w(" ");
        for (k, id) in self.buffer_ids().into_iter().enumerate() {
            let name = super::bufwin::buf_name(self.buffer_file(id));
            let dirty = if self.buffer_dirty(id) { " ●" } else { "" };
            let tw = w(&format!(" {} {name}{dirty} ", k + 1));
            if x >= at && x < at + tw {
                return Some(id);
            }
            at += tw;
        }
        None
    }
}
