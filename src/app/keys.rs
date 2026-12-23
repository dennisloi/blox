//! Where a key or a paste goes: the popups, the views, the panes, then the
//! editor by mode. And the normal mode keymap.

use super::views::ViewId;
use super::{byte_at, char_len, parent_of, App, Mode};
use crate::doc::RowKind;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};

impl App {
    pub fn on_key(&mut self, k: KeyEvent) {
        if k.kind == KeyEventKind::Release {
            return;
        }
        log_trace!("key", "{:?}{} · {:?}{} row {} field {} ch {}", k.code, if k.modifiers.is_empty() { String::new() } else { format!(" {:?}", k.modifiers) }, self.mode, if self.textmode { " text" } else { "" }, self.cur.row, self.cur.field, self.cur.ch);
        self.key_checkpointed = false;
        self.wheel_lock = false;
        self.sync_views();
        let ctrl = k.modifiers.contains(KeyModifiers::CONTROL);
        self.undo_key = (ctrl && matches!(k.code, KeyCode::Char('z' | 'Z' | 'r')))
            || (k.code == KeyCode::Char('u') && k.modifiers.is_empty() && self.mode == Mode::Normal && self.pending.is_empty() && self.op.is_empty());
        self.rename_track_start();
        // ---- what is over everything
        if self.show_help {
            self.show_help = false;
            return;
        }
        // a question about the board waits for its answer
        if self.ask.is_some() {
            return self.ask_key(k);
        }
        // a view's key list: d opens its page in the docs, any other key closes it
        if self.keys_popup.take().is_some() {
            if k.code == KeyCode::Char('d') {
                self.doc_here();
            }
            return;
        }
        let typed = self.typed_line().is_some();
        if typed && ctrl && k.code == KeyCode::Char('v') {
            return self.paste_clipboard();
        }
        // F1: the page of what is on screen
        if k.code == KeyCode::F(1) && self.mode == Mode::Normal && self.picker.is_none() {
            // again: closes it
            return if self.top_view() == Some(ViewId::Doc) { self.close_view(ViewId::Doc) } else { self.doc_here() };
        }
        if self.picker.is_some() && self.mode != Mode::Command {
            return self.picker_key(k);
        }
        if self.view_key(k) {
            return;
        }
        // ---- the editor and its panes are on screen
        // Ctrl-z / Ctrl-Shift-z: undo / redo, from insert and visual mode too
        if ctrl && matches!(k.code, KeyCode::Char('z' | 'Z')) && !typed && self.top_view().is_none() {
            let redo = k.code == KeyCode::Char('Z') || k.modifiers.contains(KeyModifiers::SHIFT);
            if self.mode == Mode::Insert {
                self.leave_field();
                self.stop_insert();
            }
            self.stop_visual();
            self.leader = None;
            if redo {
                self.redo();
            } else {
                self.undo();
            }
            self.clamp();
            return;
        }
        // Ctrl + arrows: resize the panes (explorer / output / log)
        if ctrl && matches!(k.code, KeyCode::Left | KeyCode::Right | KeyCode::Up | KeyCode::Down) && !typed {
            self.resize_pane(k.code);
            return;
        }
        // a pane has the focus: every key is its own but the ones of the
        // command line, the leader and the windows
        if self.mode == Mode::Normal && self.leader.is_none() && self.pending.is_empty() && self.top_view().is_none() {
            let plain = !k.modifiers.intersects(KeyModifiers::CONTROL | KeyModifiers::ALT);
            let everywhere = plain && matches!(k.code, KeyCode::Char(' ' | ':'));
            if self.log.focused && self.log.visible && !everywhere {
                return self.log_key(k);
            }
            if self.explorer.focused && (typed || !everywhere) && self.explorer_key(k) {
                return;
            }
        }
        self.out_sel = None;
        match self.mode {
            Mode::Normal => self.normal_key(k),
            Mode::Insert => self.insert_key(k),
            Mode::Command => self.command_key(k),
            Mode::Search => self.search_key(k),
            Mode::Visual => self.visual_key(k),
            Mode::VisualChar => self.visual_char_key(k),
        }
        self.clamp();
        // a new port / generic map line (o, Tab into it): its formals at once
        let empty_formal = self.mode == Mode::Insert
            && self.popup.is_none()
            && self.cur.field == 0
            && self.row().map(|r| r.kind == RowKind::Header && self.doc.node(&r.path).tpl().map(|t| t.id) == Some("assoc")).unwrap_or(false)
            && self.field_text(self.cur.row, 0).map(|t| t.is_empty()).unwrap_or(false);
        self.update_port_hint();
        self.sync_explorer();
        self.rename_track_end();
        let empty_value = self.mode == Mode::Insert
            && self.popup.is_none()
            && self.cur.field == 1
            && self.row().map(|r| r.kind == RowKind::Header && self.doc.node(&r.path).tpl().map(|t| t.id) == Some("assoc")).unwrap_or(false)
            && self.field_text(self.cur.row, 1).map(|t| t.is_empty()).unwrap_or(false);
        if empty_value {
            let _ = self.ws.index();
            if self.dont_care_items().map(|i| !i.is_empty()).unwrap_or(false) || !self.new_signal_items().is_empty() {
                self.update_keyword_popup();
            }
        }
        if empty_formal {
            // the other entity may have changed: the index as it is now
            let _ = self.ws.index();
            if self.formal_items("").map(|i| !i.is_empty()).unwrap_or(false) {
                self.update_keyword_popup();
            }
        }
    }

    pub fn on_paste(&mut self, s: &str) {
        self.sync_views();
        if self.paste_in_line(s) {
            return;
        }
        // several lines: rows, read as code where the cursor is
        let lines = s.replace("\r\n", "\n").replace('\r', "\n");
        if lines.trim_end_matches('\n').contains('\n') && matches!(self.mode, Mode::Insert | Mode::Normal) {
            self.paste_lines(&lines);
            return;
        }
        // one line: what ends it is not part of it
        let s = s.trim_end_matches(['\n', '\r']);
        if self.mode == Mode::Insert {
            let text: String = s.chars().map(|c| if c == '\n' || c == '\t' { ' ' } else { c }).filter(|c| *c != '\r').collect();
            let ch = self.cur.ch;
            if let Some(f) = self.field_mut() {
                let b = byte_at(f, ch);
                f.insert_str(b, &text);
                self.cur.ch += char_len(&text);
                self.changed();
            }
        }
    }

    /// Pasted lines: imported as rows of the list the cursor is in, in
    /// place of the row when it is empty, else after it.
    fn paste_lines(&mut self, text: &str) {
        let (parent, b, i, replace) = match self.row().cloned() {
            Some(r) if r.kind == RowKind::Header => {
                let (parent, b, i) = parent_of(&r.path);
                (parent.to_vec(), b, i, self.doc.node(&r.path).is_trivially_empty())
            }
            Some(r) => {
                // a closing / label row: after the block it belongs to
                let (parent, b, i) = parent_of(&r.path);
                (parent.to_vec(), b, i, false)
            }
            None => (Vec::new(), 0, 0, true),
        };
        let ctx = if parent.is_empty() && self.doc.root.is_empty() {
            self.doc.ctx_of(&[], 0)
        } else {
            let mut p = parent.clone();
            p.push((b, i.min(self.doc.list(&parent, b).len().saturating_sub(1))));
            if self.doc.list(&parent, b).is_empty() { self.doc.ctx_of(&parent, b) } else { self.doc.ctx_at(&p) }
        };
        let nodes = crate::import::import_in(ctx, text.trim_end_matches('\n'));
        if nodes.is_empty() {
            return;
        }
        self.checkpoint();
        let n = nodes.len();
        let list = self.doc.list_mut(&parent, b);
        let at = if list.is_empty() {
            0
        } else if replace {
            list.remove(i.min(list.len() - 1));
            i.min(list.len())
        } else {
            (i + 1).min(list.len())
        };
        for (k, nd) in nodes.into_iter().enumerate() {
            list.insert(at + k, nd);
        }
        self.mode = Mode::Normal;
        self.changed();
        let mut last = parent.clone();
        last.push((b, at + n - 1));
        self.focus(&last, RowKind::Header, 0, 0);
        self.info(format!("{n} rows pasted"));
    }

    fn normal_key(&mut self, k: KeyEvent) {
        let ctrl = k.modifiers.contains(KeyModifiers::CONTROL);
        let alt = k.modifiers.contains(KeyModifiers::ALT);
        if self.leader.is_some() {
            self.leader_key(k);
            return;
        }
        // `3yy`: the first y already yanked the 3 rows; the second repeats
        // them (it must not shrink the register to one row), any other key
        // goes on as usual
        if self.pending == "y" {
            self.pending.clear();
            if k.code == KeyCode::Char('y') && !ctrl {
                let n = self.count.max(1);
                self.count = 0;
                self.yank_rows(self.cur.row, self.cur.row + n - 1);
                return;
            }
            self.count = 0;
        }
        if !self.pending.is_empty() {
            let p = std::mem::take(&mut self.pending);
            let n = self.count.max(1);
            self.count = 0;
            match (p.as_str(), k.code) {
                ("g", KeyCode::Char('g')) => self.cur.row = n - 1,
                ("g", KeyCode::Char('d')) => self.goto_definition(),
                ("g", KeyCode::Char('r')) => self.lsp_request(crate::analysis::LspKind::References),
                ("g", KeyCode::Char('i')) => self.lsp_request(crate::analysis::LspKind::Implementation),
                ("g", KeyCode::Char('h')) => self.lsp_request(crate::analysis::LspKind::Hover),
                ("g", KeyCode::Char('K')) => self.hover(),
                // block layer: rows and whole fields
                // dd on a section's banner: the banner goes, its blocks stay
                ("d", KeyCode::Char('d')) if n == 1 && self.on_section_banner() => self.remove_banner(),
                ("d", KeyCode::Char('d')) => self.delete_rows(self.cur.row, self.cur.row + n - 1),
                ("r", KeyCode::Char(ch)) => {
                    self.checkpoint();
                    if let Some(f) = self.field_mut() {
                        *f = ch.to_string();
                    }
                    self.changed();
                }
                ("g", KeyCode::Char('c')) => self.pending = "gc".into(),
                ("gc", KeyCode::Char(c)) => self.comment_key(c),
                ("z", KeyCode::Char('a')) => self.fold(None),
                ("z", KeyCode::Char('c')) => self.fold(Some(true)),
                ("z", KeyCode::Char('o')) => self.fold(Some(false)),
                ("z", KeyCode::Char('M')) => self.fold_all(true),
                ("z", KeyCode::Char('R')) => self.fold_all(false),
                ("]", KeyCode::Char('b')) => self.cycle_buffer(1),
                ("[", KeyCode::Char('b')) => self.cycle_buffer(-1),
                // Ctrl-w window commands
                ("W", KeyCode::Char('v')) => self.split(true),
                ("W", KeyCode::Char('s')) => self.split(false),
                ("W", KeyCode::Char('q' | 'c')) => self.execute("q"),
                ("W", KeyCode::Char('o')) => self.only_window(),
                ("W", KeyCode::Char('w')) => self.next_window(),
                ("W", KeyCode::Char('h')) => self.window_dir(-1, 0),
                ("W", KeyCode::Char('l')) => self.window_dir(1, 0),
                ("W", KeyCode::Char('j')) => self.window_dir(0, 1),
                ("W", KeyCode::Char('k')) => self.window_dir(0, -1),
                ("]", KeyCode::Char('d')) => self.jump_diag(true),
                ("[", KeyCode::Char('d')) => self.jump_diag(false),
                ("]", KeyCode::Char('t')) => self.next_todo(true),
                ("[", KeyCode::Char('t')) => self.next_todo(false),
                ("]", KeyCode::Char('v')) => self.step_values(true, n, false),
                ("[", KeyCode::Char('v')) => self.step_values(false, n, false),
                ("]", KeyCode::Char('c')) => self.step_values(true, n, true),
                ("[", KeyCode::Char('c')) => self.step_values(false, n, true),
                ("]", KeyCode::Char(']')) => self.next_section(true),
                ("[", KeyCode::Char('[')) => self.next_section(false),
                _ => {}
            }
            return;
        }
        // after f / t / F / T / r the next key is a character, digits included
        if self.op.ends_with(['f', 't', 'F', 'T', 'r']) {
            let n = self.count.max(1);
            self.count = 0;
            self.vim_key(k, n);
            return;
        }
        if let KeyCode::Char(c @ '0'..='9') = k.code {
            if !ctrl && (c != '0' || self.count > 0) {
                // enough for any file, and a slip does not hang
                self.count = (self.count * 10 + (c as usize - '0' as usize)).min(99_999);
                return;
            }
        }
        let given = self.count;
        let n = given.max(1);
        self.count = 0;
        self.msg = None;
        // plain text: one normal mode, the character cursor always on
        if self.doc.plain {
            self.textmode = true;
            if k.code == KeyCode::Enter && self.op.is_empty() {
                // vim: the next line, its first non-blank
                self.move_rows(n as isize);
                self.cur.field = 0;
                self.cur.ch = self.field_text(self.cur.row, 0).map(|t| t.chars().position(|c| !c.is_whitespace()).unwrap_or(0)).unwrap_or(0);
                return;
            }
            if k.code == KeyCode::Esc && self.op.is_empty() {
                return;
            }
            if self.plain_key(k, n) {
                return;
            }
        }
        // text layer: vim editing inside the fields (Esc goes back up)
        if self.textmode {
            if k.code == KeyCode::Esc && self.op.is_empty() {
                self.textmode = false;
                return;
            }
            if self.vim_key(k, n) {
                return;
            }
        }
        match k.code {
            KeyCode::Char('r') if ctrl => self.redo(),
            KeyCode::Char('v') if ctrl => self.start_block(),
            KeyCode::Char('a') if ctrl => self.cycle(n as isize),
            KeyCode::Char('x') if ctrl => self.cycle(-(n as isize)),
            KeyCode::Char('d') if ctrl => self.move_rows(self.page_rows() / 2),
            KeyCode::Char('u') if ctrl => self.move_rows(-(self.page_rows() / 2)),
            KeyCode::Char('f') if ctrl => self.move_rows(self.page_rows()),
            KeyCode::Char('b') if ctrl => self.move_rows(-self.page_rows()),
            KeyCode::PageDown => self.move_rows(self.page_rows()),
            KeyCode::PageUp => self.move_rows(-self.page_rows()),
            // the text a line down / up, the cursor only to stay on screen (vim)
            KeyCode::Char('e') if ctrl => self.wheel(true, 1),
            KeyCode::Char('y') if ctrl => self.wheel(false, 1),
            KeyCode::Char('c') if ctrl => self.info("type :q to quit"),
            KeyCode::Char('h') if ctrl => self.window_dir(-1, 0),
            KeyCode::Char('l') if ctrl => self.window_dir(1, 0),
            KeyCode::Char('j') if ctrl => self.window_dir(0, 1),
            KeyCode::Char('k') if ctrl => self.window_dir(0, -1),
            KeyCode::Char('w') if ctrl => self.pending = "W".into(),
            KeyCode::Char('H') => self.cycle_buffer(-1),
            KeyCode::Char('L') => self.cycle_buffer(1),
            KeyCode::Char('j') if alt => self.move_node(1),
            KeyCode::Char('k') if alt => self.move_node(-1),
            KeyCode::Down if alt => self.move_node(1),
            KeyCode::Up if alt => self.move_node(-1),
            KeyCode::Char('j') | KeyCode::Down => self.move_lines(n as isize),
            KeyCode::Char('k') | KeyCode::Up => self.move_lines(-(n as isize)),
            KeyCode::Char('l') | KeyCode::Right => {
                for _ in 0..n {
                    self.next_field(false);
                }
            }
            KeyCode::Char('h') | KeyCode::Left => {
                for _ in 0..n {
                    self.prev_field(false);
                }
            }
            // Tab / Shift-Tab: the next / previous process or instance
            KeyCode::Tab => self.next_unit(true),
            KeyCode::BackTab => self.next_unit(false),
            KeyCode::Char('w') => {
                for _ in 0..n {
                    self.next_field(true);
                }
            }
            KeyCode::Char('b') => {
                for _ in 0..n {
                    self.prev_field(true);
                }
            }
            KeyCode::Char('0' | '^') | KeyCode::Home => self.cur.field = 0,
            KeyCode::Char('$') | KeyCode::End => {
                self.cur.field = self.nfields(self.cur.row).saturating_sub(1);
                self.want_end();
            }
            // 12G: row 12
            KeyCode::Char('G') => self.cur.row = if given > 0 { given - 1 } else { usize::MAX },
            KeyCode::Enter => {
                if !self.textmode && self.nfields(self.cur.row) > 0 {
                    // down into the field: classic vim normal mode
                    self.textmode = true;
                    self.cur.ch = 0;
                } else {
                    self.move_rows(1);
                    self.cur.field = 0;
                }
            }
            // `c`: the whole field, at once (S: the whole row)
            KeyCode::Char('c') => {
                if self.nfields(self.cur.row) == 0 {
                    self.change_row();
                } else {
                    self.change_field();
                }
            }
            // `r`: a one-character field (a '0', a bit) takes the next key
            KeyCode::Char('r') => {
                let len = self.field_text(self.cur.row, self.cur.field).map(|t| t.chars().count());
                match len {
                    Some(1) => self.pending = "r".into(),
                    Some(n) => self.info(format!("r replaces a one-character field (this one has {n}): c changes it, i edits inside")),
                    None => {}
                }
            }
            // y: the row's block with its body, at once (3y: three rows)
            KeyCode::Char('y') => {
                self.yank_rows(self.cur.row, self.cur.row + n - 1);
                self.pending = "y".into();
                self.count = if n > 1 { n } else { 0 };
            }
            KeyCode::Char(c @ ('g' | 'z' | ']' | '[' | 'd')) => {
                self.pending.push(c);
                self.count = if n > 1 { n } else { 0 };
            }
            KeyCode::Char(c @ (')' | '(')) => self.next_operand(c == ')', n),
            KeyCode::Char('&') if self.on_expression() => self.add_operator("&"),
            KeyCode::Char('+') if self.on_expression() => self.add_operator("+"),
            KeyCode::Char('-') if self.on_expression() => self.add_operator("-"),
            KeyCode::Char('=') if self.on_expression() => self.add_operator("="),
            KeyCode::Char('i') => self.start_insert(false),
            KeyCode::Char('a') => self.start_insert(true),
            KeyCode::Char('I') => {
                self.cur.field = 0;
                self.start_insert(false);
            }
            KeyCode::Char('A') => {
                self.cur.field = self.nfields(self.cur.row).saturating_sub(1);
                self.start_insert(true);
            }
            KeyCode::Char('s') => self.change_field(),
            KeyCode::Char('S') => self.change_row(),
            KeyCode::Char('x') => self.clear_field(),
            // Ctrl-o: back to the diagram left with `o`
            KeyCode::Char('o') if ctrl && self.diagram_saved.is_some() => {
                self.open_diagram(Some("back"));
            }
            KeyCode::Char('o') => {
                self.checkpoint();
                self.open_row(true);
            }
            KeyCode::Char('O') => {
                self.checkpoint();
                self.open_row(false);
            }
            KeyCode::Char('p') => self.paste_any(true, n),
            KeyCode::Char('P') => self.paste_any(false, n),
            KeyCode::Char('V') | KeyCode::Char('v') => self.start_visual(),
            // Y: the block around the cursor (2Y: the one around that)
            KeyCode::Char('Y') => self.yank_block(n),
            KeyCode::Char('u') => self.undo(),
            // J / K: the row's block one place down / up (as Alt-j / Alt-k); hover is gh
            KeyCode::Char('J') => self.move_node(1),
            KeyCode::Char('K') => self.move_node(-1),
            KeyCode::Char('?') => self.show_help = true,
            KeyCode::Char(':') => {
                self.mode = Mode::Command;
                self.cmdline.clear();
            }
            KeyCode::Char(' ') => self.leader = Some(String::new()),
            KeyCode::Char('/') => self.start_search(),
            KeyCode::Char('n') => self.search_next(true),
            KeyCode::Char('N') => self.search_next(false),
            KeyCode::Char('*') => self.search_word_under_cursor(true),
            KeyCode::Char('#') => self.search_word_under_cursor(false),
            KeyCode::Esc => {
                // LazyVim: Esc also clears the search highlight
                self.pending.clear();
                self.hlsearch = false;
                // a list edited one element per line (␣ce): saved, back to the code
                let in_list = self.list_edit.as_ref().map(|l| self.file.as_ref().map(|f| crate::workspace::canon(f) == crate::workspace::canon(&l.file)).unwrap_or(false)).unwrap_or(false);
                if in_list {
                    self.execute("wq");
                }
            }
            _ => {}
        }
    }
}
