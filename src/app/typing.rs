//! Insert mode: type it like text, get blocks.
//!
//! A row starts as raw text; once what is typed is the start of a construct
//! (`signal `, `if … then`) it becomes a block, the literals the block
//! already shows are swallowed when they are typed anyway, and Enter / `;` /
//! `end` move on to where the next row belongs.

use super::{b_name, balanced, byte_at, char_len, new_node_for, parent_of, App, Mode, PopupKind, TargetKind};
use crate::doc::{self, Node, NodeKind, Path, Row, RowKind};
use crate::template::{self, Ctx, Emit, FieldDef, FieldKind, Template};
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

impl App {
    pub(super) fn insert_key(&mut self, k: KeyEvent) {
        // plain text: lines split and joined
        if self.doc.plain && self.plain_insert_key(k) {
            return;
        }
        let ctrl = k.modifiers.contains(KeyModifiers::CONTROL);
        if !matches!(k.code, KeyCode::Char(_)) {
            self.fresh = false;
        }
        // swallowed characters keep the flag; anything else clears it
        if !matches!(k.code, KeyCode::Char(_)) {
            let auto_nl = std::mem::take(&mut self.auto_nl);
            if k.code == KeyCode::Enter && auto_nl && self.popup.is_none() {
                let empty = self.row().map(|r| r.kind == RowKind::Header && self.doc.node(&r.path).is_trivially_empty());
                if empty == Some(true) {
                    return;
                }
            }
        }
        let typed_word = self.word_before_cursor();
        if let Some(p) = &mut self.popup {
            let len = p.items.len().max(1);
            match k.code {
                KeyCode::Down => {
                    p.sel = (p.sel + 1) % len;
                    return;
                }
                KeyCode::Char('n' | 'j') if ctrl => {
                    p.sel = (p.sel + 1) % len;
                    return;
                }
                KeyCode::Up => {
                    p.sel = (p.sel + len - 1) % len;
                    return;
                }
                KeyCode::Char('p' | 'k') if ctrl => {
                    p.sel = (p.sel + len - 1) % len;
                    return;
                }
                KeyCode::Enter | KeyCode::Tab => {
                    // a type suggestion equal to what is typed: Enter keeps
                    // its normal meaning
                    let same = matches!(p.kind, PopupKind::Types | PopupKind::Names)
                        && p.items.get(p.sel).map(|(l, d)| l.eq_ignore_ascii_case(&typed_word) && !d.starts_with("＋ new ")).unwrap_or(false);
                    if !same {
                        self.accept_popup();
                        return;
                    }
                    self.popup = None;
                }
                KeyCode::Char('y') if ctrl => {
                    self.accept_popup();
                    return;
                }
                KeyCode::Esc => {
                    let auto = p.kind != PopupKind::Completion;
                    self.popup = None;
                    // completion menu: Esc only closes it; suggestions that
                    // pop up by themselves don't hold Esc back
                    if !auto {
                        return;
                    }
                }
                KeyCode::Char(_) | KeyCode::Backspace => {}
                _ => self.popup = None,
            }
        }
        // multi-row edit: only plain typing is mirrored; anything else ends it
        if self.multi.is_some() && !matches!(k.code, KeyCode::Char(_) | KeyCode::Backspace | KeyCode::Delete | KeyCode::Left | KeyCode::Right) {
            self.multi = None;
        }
        match k.code {
            KeyCode::Esc => {
                self.leave_field();
                self.stop_insert();
            }
            KeyCode::Tab => {
                self.swallow.clear();
                if !self.leave_field() {
                    self.next_field(true);
                }
                self.fresh = true;
            }
            KeyCode::BackTab => {
                self.leave_field();
                self.swallow.clear();
                self.prev_field(true);
                self.fresh = true;
            }
            // a port / generic map line: Enter is done with it (no new line)
            KeyCode::Enter if self.row().map(|r| r.kind == RowKind::Header && self.doc.node(&r.path).tpl().map(|t| t.id) == Some("assoc")).unwrap_or(false) => {
                self.swallow.clear();
                self.leave_field();
                self.stop_insert();
            }
            KeyCode::Enter => {
                self.swallow.clear();
                if !self.break_line() {
                    self.newline();
                }
            }
            KeyCode::Backspace => {
                self.swallow.clear();
                self.backspace();
            }
            KeyCode::Delete => {
                let ch = self.cur.ch;
                if let Some(f) = self.field_mut() {
                    if ch < char_len(f) {
                        let b = byte_at(f, ch);
                        f.remove(b);
                        self.changed();
                    }
                }
            }
            KeyCode::Left => {
                if self.cur.ch > 0 {
                    self.cur.ch -= 1;
                } else {
                    self.leave_field();
                    self.prev_field(false);
                }
            }
            KeyCode::Right => {
                let len = self.field_text(self.cur.row, self.cur.field).map(char_len).unwrap_or(0);
                if self.cur.ch < len {
                    self.cur.ch += 1;
                } else {
                    self.leave_field();
                    if self.next_field(false) {
                        self.cur.ch = 0;
                    }
                }
            }
            KeyCode::Home => self.cur.ch = 0,
            KeyCode::End => self.cur.ch = usize::MAX,
            KeyCode::Up => {
                self.leave_field();
                self.move_to_field_row(-1);
            }
            KeyCode::Down => {
                self.leave_field();
                self.move_to_field_row(1);
            }
            KeyCode::Char(' ') if ctrl => self.request_completion(),
            KeyCode::Char('n') if ctrl => self.request_completion(),
            KeyCode::Char('a') if ctrl => self.cycle(1),
            KeyCode::Char('x') if ctrl => self.cycle(-1),
            KeyCode::Char('w') if ctrl => {
                let ch = self.cur.ch;
                if let Some(f) = self.field_mut() {
                    let head: String = f.chars().take(ch).collect();
                    let tail: String = f.chars().skip(ch).collect();
                    let trimmed = head.trim_end();
                    let cut = trimmed
                        .char_indices()
                        .rev()
                        .find(|(_, c)| !(c.is_alphanumeric() || *c == '_'))
                        .map(|(i, c)| i + c.len_utf8())
                        .unwrap_or(0);
                    // after a sign, not a word: that sign
                    let cut = if cut == trimmed.len() { cut - trimmed.chars().next_back().map_or(0, char::len_utf8) } else { cut };
                    let new_head = head[..cut].to_string();
                    let new_ch = char_len(&new_head);
                    *f = new_head + &tail;
                    self.cur.ch = new_ch;
                    self.changed();
                }
            }
            KeyCode::Char('u') if ctrl => {
                let ch = self.cur.ch;
                if let Some(f) = self.field_mut() {
                    *f = f.chars().skip(ch).collect();
                    self.cur.ch = 0;
                    self.changed();
                }
            }
            KeyCode::Char(c) if !ctrl => self.type_char(c),
            _ => {}
        }
        if self.multi.is_some() {
            self.sync_multi();
            return;
        }
        if self.mode == Mode::Insert && matches!(k.code, KeyCode::Char(_) | KeyCode::Backspace) && !ctrl {
            match &self.popup {
                Some(p) if p.kind == PopupKind::Completion => self.refilter(),
                _ => self.update_keyword_popup(),
            }
        }
    }

    /// Replace the raw row at `path` with the nodes of a snippet.
    pub(super) fn apply_snippet(&mut self, path: &Path, sn: &'static crate::snippets::Snippet, arg: &str) {
        let (nodes, rel, field) = (sn.build)(arg);
        let (parent, b, i) = parent_of(path);
        let parent = parent.to_vec();
        self.doc_remove(path);
        for (k, n) in nodes.into_iter().enumerate() {
            self.doc_insert(&parent, b, i + k, n);
        }
        let mut focus = parent;
        focus.push((b, i + rel[0].1));
        focus.extend_from_slice(&rel[1..]);
        self.changed();
        self.focus(&focus, RowKind::Header, field, usize::MAX);
        self.fresh = true;
        self.mode = Mode::Insert;
        self.insert_changed = true;
    }

    pub(super) fn start_insert(&mut self, append: bool) {
        let Some(r) = self.row().cloned() else { return };
        self.checkpoint();
        self.swallow.clear();
        self.fresh = false;
        if r.kind != RowKind::Header || self.nfields(self.cur.row) == 0 {
            // Not on a field: create a row where it makes sense.
            self.open_row(true);
            return;
        }
        self.insert_changed = false;
        self.mode = Mode::Insert;
        self.cur.ch = if append { usize::MAX } else { 0 };
        self.clamp();
    }

    pub(super) fn stop_insert(&mut self) {
        self.mode = Mode::Normal;
        self.popup = None;
        self.swallow.clear();
        if !self.insert_changed {
            self.undo.pop();
        }
        self.clamp();
    }

    /// Fix up a field when the cursor leaves it.
    pub(super) fn leave_field(&mut self) -> bool {
        // plain text: the line stays as typed
        if self.doc.plain {
            return false;
        }
        let Some(r) = self.row().cloned() else { return false };
        if r.kind != RowKind::Header {
            return false;
        }
        // an end-of-row comment left empty disappears
        if let NodeKind::Block(b) = &mut self.doc.node_mut(&r.path).kind {
            if self.cur.field == b.fields.len() && b.trail.as_deref().map(|t| t.trim().is_empty()).unwrap_or(false) {
                b.trail = None;
                self.changed();
                self.cur.field = self.cur.field.saturating_sub(1);
                return false;
            }
        }
        let fi = self.cur.field;
        let fd = self.field_def(self.cur.row, fi);
        let mut modified = false;
        // trim, strip a trailing keyword the template already prints
        let kw = self.cur_tpl().and_then(|t| t.keyword_after(fi));
        let in_parens = self.cur_tpl().map(|t| t.field_in_parens(fi)).unwrap_or(false);
        if let Some(f) = self.field_mut() {
            let text = matches!(fd, Some(FieldDef { kind: FieldKind::Text, .. }));
            let mut v = if text { f.trim_end() } else { f.trim() }.to_string();
            if let Some(kw) = kw {
                let lower = v.to_ascii_lowercase();
                if lower.ends_with(&format!(" {kw}")) || lower == kw {
                    v.truncate(v.len() - kw.len());
                    v = v.trim_end().to_string();
                }
            }
            // `if (a = b) then` typed: the template writes the () itself
            if in_parens {
                v = crate::import::unparen(&v);
            }
            if let Some(FieldDef { kind: FieldKind::Choice(opts), .. }) = fd {
                if !v.is_empty() {
                    let lv = v.to_ascii_lowercase();
                    let m: Vec<_> = opts.iter().filter(|o| o.starts_with(&lv)).collect();
                    if m.len() == 1 || m.iter().any(|o| **o == lv) {
                        v = if m.iter().any(|o| **o == lv) { lv } else { m[0].to_string() };
                    }
                }
            }
            if *f != v {
                *f = v;
                modified = true;
            }
        }
        if modified {
            self.changed();
        }
        // assignment: `<=` vs `:=` follows what the target is
        {
            let node = self.doc.node(&r.path);
            if let (Some(t), NodeKind::Block(b)) = (node.tpl(), &node.kind) {
                if matches!(t.id, "assign" | "varassign") && fi == 0 {
                    let want = match self.target_kind(&b.fields[0]) {
                        Some(TargetKind::Variable) if self.doc.ctx_at(&r.path) == Ctx::Sequential => Some("varassign"),
                        Some(TargetKind::Signal) => Some("assign"),
                        _ => None,
                    };
                    if let Some(w) = want.filter(|w| *w != t.id) {
                        if let NodeKind::Block(b) = &mut self.doc.node_mut(&r.path).kind {
                            b.tpl = w.to_string();
                        }
                        self.changed();
                        self.info(format!("{} is a {}: using {}", b_name(&self.doc, &r.path), if w == "varassign" { "variable" } else { "signal" }, if w == "varassign" { ":=" } else { "<=" }));
                    }
                }
            }
        }
        // instance: fill port/generic map from the entity (this document or the project)
        let node = self.doc.node(&r.path);
        if let NodeKind::Block(b) = &node.kind {
            if b.is_instance() && fi == 1 && b.bodies.iter().all(|l| l.is_empty()) {
                let path = r.path.clone();
                return self.fill_instance(&path);
            }
        }
        false
    }

    /// The heart of the editor: a typed character either edits the field,
    /// or is recognised as structure (keyword, punctuation) and moves on.
    fn type_char(&mut self, c: char) {
        let Some(row) = self.row().cloned() else { return };
        if row.kind != RowKind::Header {
            return;
        }
        // 1. swallow literal text the template already shows
        if !self.swallow.is_empty() {
            if c == ' ' {
                // (a word swallowed whole: what comes next is another one)
                self.swallowed = Default::default();
                return;
            }
            let mut it = self.swallow.chars();
            if it.next().map(|s| s.eq_ignore_ascii_case(&c)).unwrap_or(false) {
                let before = self.swallow.to_ascii_lowercase();
                self.swallow = it.collect();
                // letters swallowed in a row (punctuation ends the guess)
                let (mut typed, after) = std::mem::take(&mut self.swallowed);
                if after != before {
                    typed.clear();
                }
                if c.is_alphabetic() && !self.swallow.is_empty() {
                    typed.push(c);
                    self.swallowed = (typed, self.swallow.to_ascii_lowercase());
                }
                return;
            }
            let (typed, after) = std::mem::take(&mut self.swallowed);
            let retype = !typed.is_empty() && after == self.swallow.to_ascii_lowercase();
            self.swallow.clear();
            if retype {
                for p in typed.chars() {
                    self.type_char(p);
                }
            }
        }
        let ctx = self.doc.ctx_at(&row.path);
        let text = self.field_text(self.cur.row, self.cur.field).unwrap_or("").to_string();
        // `std_logic_vector(7| downto 0)`, then `;`: the row is done
        let value = self.field_def(self.cur.row, self.cur.field).is_some_and(|f| matches!(f.kind, FieldKind::Type | FieldKind::Expr));
        if c == ';' && value && ctx.lang() == crate::lang::Lang::Vhdl && self.multi.is_none() && self.in_parens() && balanced(&text) && !in_string(&text, self.cur.ch) {
            self.popup = None;
            self.cur.ch = char_len(&text);
        }
        let at_end = self.cur.ch >= char_len(&text);
        // indentation is structural: ignore leading spaces, and the space
        // typed right after the editor moved us into a new field
        if c == ' ' && (text.is_empty() || self.fresh) {
            // (in a comment only the one after its `--`: more indent its text)
            let comment = self.doc.node(&row.path).tpl().is_some_and(template::is_comment);
            if !comment || std::mem::take(&mut self.fresh) {
                return;
            }
        }
        // `;` then `--`: the comment belongs to the row just finished, so the
        // first `-` must not forget that a newline was automatic
        if !(c == '-' && (text.is_empty() || text == "-")) {
            self.auto_nl = false;
        }
        let raw = matches!(self.doc.node(&row.path).kind, NodeKind::Raw(_));
        if self.multi.is_some() {
            let ch = self.cur.ch;
            if let Some(f) = self.field_mut() {
                let b = byte_at(f, ch);
                f.insert(b, c);
                self.cur.ch = ch + 1;
            }
            self.changed();
            return;
        }
        if raw && at_end && self.raw_structure(&row.path, ctx, &text, c) {
            return;
        }
        if !raw && self.block_structure(&row, ctx, &text, at_end, c) {
            return;
        }
        // plain character
        let fresh_choice = self.fresh && matches!(self.field_def(self.cur.row, self.cur.field).map(|f| &f.kind), Some(FieldKind::Choice(_)));
        self.fresh = false;
        let ch = self.cur.ch;
        if let Some(f) = self.field_mut() {
            if fresh_choice {
                f.clear();
                f.push(c);
                self.cur.ch = 1;
            } else {
                let b = byte_at(f, ch);
                f.insert(b, c);
                self.cur.ch = ch + 1;
            }
            self.changed();
            self.skip_choice();
        }
    }

    /// A word typed in an optional choice that is none of its words (`a :
    /// natural`, no mode): it belongs to the field after it.
    fn skip_choice(&mut self) {
        let fi = self.cur.field;
        let (Some(FieldDef { kind: FieldKind::Choice(opts), optional: true, .. }), Some(FieldDef { kind: FieldKind::Type, .. })) = (self.field_def(self.cur.row, fi), self.field_def(self.cur.row, fi + 1)) else { return };
        let typed = self.field_text(self.cur.row, fi).unwrap_or("").to_string();
        let low = typed.trim().to_ascii_lowercase();
        if low.is_empty() || opts.iter().any(|o| o.starts_with(&low)) {
            return;
        }
        if let Some(f) = self.field_mut() {
            f.clear();
        }
        self.cur.field = fi + 1;
        if let Some(f) = self.field_mut() {
            f.insert_str(0, &typed);
        }
        self.cur.ch = char_len(&typed);
        self.changed();
    }

    /// Structure recognition on raw rows. Returns true if handled.
    pub(super) fn raw_structure(&mut self, path: &Path, ctx: Ctx, text: &str, c: char) -> bool {
        let t = text.trim();
        if ctx == Ctx::Text {
            return false; // plain text: no structure
        }
        // constraints: `#` -> comment row (or, right after `;`, that row's comment)
        if ctx.lang().is_constraints() {
            if c == '#' && text.is_empty() {
                if self.auto_nl && self.attach_trail_to_previous(path) {
                    return true;
                }
                if let Some(tp) = template::comment_for(ctx) {
                    self.transform(path, tp, vec![], "");
                    return true;
                }
            }
            if c == ' ' {
                if let Some(tp) = template::find_trigger(t, ctx) {
                    self.transform(path, tp, vec![], t);
                    return true;
                }
            }
            return false;
        }
        // `procedure p;`, `procedure p (…);`: only declared, no body
        if c == ';' && t.is_empty() && path.len() > 1 {
            let parent = path[..path.len() - 1].to_vec();
            if self.declared_only(&parent) {
                self.continue_after(&parent);
                self.auto_nl = true;
                return true;
            }
        }
        // `generic (` / `port (` typed in the other list of the block
        if c == '(' {
            let (parent, own, _) = parent_of(path);
            let parent = parent.to_vec();
            let body = (!parent.is_empty()).then(|| self.doc.node(&parent).tpl()).flatten().and_then(|pt| pt.bodies.iter().position(|b| b.open.strip_suffix('(').is_some_and(|w| w.trim().eq_ignore_ascii_case(t))));
            if let Some(b) = body.filter(|b| *b != own) {
                self.doc_remove(path);
                self.first_row(&parent, b);
                self.auto_nl = true;
                return true;
            }
        }
        if c == ' ' {
            // `impure function `
            if ctx == Ctx::Decl && ["pure", "impure"].iter().any(|w| t.eq_ignore_ascii_case(w)) {
                let tp = template::by_id("function").expect("template");
                self.transform(path, tp, vec![(0, t.to_ascii_lowercase())], "");
                self.swallow = "function".into();
                return true;
            }
            // `keyword ` -> block
            if let Some(tp) = template::find_trigger(t, ctx) {
                self.transform(path, tp, vec![], t);
                return true;
            }
            // `module ` / `seq ` / `comb ` -> group of blocks
            if let Some(sn) = crate::snippets::find(t, ctx) {
                self.apply_snippet(path, sn, "");
                return true;
            }
            // `label: keyword ` -> labelled block
            if let Some((label, word)) = t.split_once(':') {
                let (label, word) = (label.trim(), word.trim());
                if !label.is_empty() && !label.contains(' ') {
                    if let Some(tp) = template::find_trigger(word, ctx) {
                        if tp.has_label_first() {
                            self.transform(path, tp, vec![(0, label.to_string())], word);
                            return true;
                        }
                    }
                }
            }
            // keyword that belongs to an enclosing region (`elsif`, `when`, `variable`)
            if !t.contains(' ') && template::find_trigger(t, ctx).is_none() {
                if let Some((parent, body, idx, Some(tp))) = self.hop_target(path, t, true) {
                    self.doc_remove(path);
                    let mut n = Node::new_block(tp);
                    n.id = doc::new_id();
                    let p = self.doc_insert(&parent, body, idx, n);
                    self.changed();
                    self.focus_new(&p);
                    self.swallow = tp.lit_after_trigger(t, tp.focus);
                    return true;
                }
            }
        }
        // `--` -> comment row (or, right after `;`, a comment on that row)
        if c == '-' && text == "-" {
            if self.auto_nl && self.attach_trail_to_previous(path) {
                return true;
            }
            let tp = template::comment_for(ctx).expect("comment template");
            self.transform(path, tp, vec![], "");
            return true;
        }
        if c == '=' && matches!(ctx, Ctx::Concurrent | Ctx::Sequential) {
            let (op, id) = if let Some(x) = text.strip_suffix('<') {
                (Some(x), "assign")
            } else if let Some(x) = text.strip_suffix(':').filter(|_| ctx == Ctx::Sequential) {
                (Some(x), "varassign")
            } else {
                (None, "")
            };
            if let Some(target) = op {
                let target = target.trim().to_string();
                if !target.is_empty() {
                    // the operator follows the target: variables take `:=`,
                    // signals and ports `<=`, whatever was typed
                    let id = match self.target_kind(&target) {
                        Some(TargetKind::Variable) if ctx == Ctx::Sequential => "varassign",
                        Some(TargetKind::Signal) => "assign",
                        _ => id,
                    };
                    let tp = template::by_id(id).expect("template");
                    self.transform(path, tp, vec![(0, target)], "");
                    return true;
                }
            }
        }
        // a statement written whole that has a block: `init(clk, rst);`
        if c == ';' && self.typed_statement(path, ctx, t) {
            return true;
        }
        // `end ...;` closes the enclosing block (the footer is generated)
        if c == ';' && (t.eq_ignore_ascii_case("end") || t.to_ascii_lowercase().starts_with("end ")) {
            let handled = self.typed_end(path, t);
            self.auto_nl = handled;
            return handled;
        }
        false
    }

    /// Structure recognition inside block fields. Returns true if handled.
    fn block_structure(&mut self, row: &Row, ctx: Ctx, text: &str, at_end: bool, c: char) -> bool {
        let Some(t) = self.doc.node(&row.path).tpl() else { return false };
        let fi = self.cur.field;
        let cst = ctx.lang().is_constraints();
        // constraints: `#` at the end of a field starts the row's comment
        if cst && c == '#' && at_end && !text.trim().is_empty() && !matches!(t.field_defs().nth(fi).map(|f| &f.kind), Some(FieldKind::Text)) && !template::is_comment(t) && fi < t.field_count() {
            self.open_trail(&row.path);
            return true;
        }
        // `--` typed at the end of a field: the comment at the end of this row
        if !cst && c == '-' && at_end && text.ends_with('-') && !text.trim_end_matches('-').trim().is_empty() && !matches!(t.field_defs().nth(fi).map(|f| &f.kind), Some(FieldKind::Text)) && !template::is_comment(t) && fi < t.field_count() {
            let ch = self.cur.ch;
            if let Some(f) = self.field_mut() {
                let b = byte_at(f, ch - 1);
                f.remove(b);
            }
            self.open_trail(&row.path);
            return true;
        }
        let Some(fd) = t.field_defs().nth(fi) else { return false };
        if matches!(fd.kind, FieldKind::Text) {
            // `---` (a third dash on a fresh comment, `##` in constraints) -> section banner
            if c == (if cst { '#' } else { '-' }) && template::is_comment(t) && text.is_empty() && self.fresh {
                if let Some(st) = template::section_for(ctx) {
                    self.make_section(&row.path, st);
                    return true;
                }
            }
            return false; // free text
        }
        // `--` on an auto-created row (a fresh port line): a comment instead,
        // or the comment of the previous row when that row just ended with `;`
        if !cst && c == '-' && text == "-" && fi == 0 && t.triggers.is_empty() {
            if self.auto_nl && self.attach_trail_to_previous(&row.path) {
                return true;
            }
            let id = self.doc.node(&row.path).id;
            let mut n = Node::new_block(template::comment_for(ctx).expect("comment"));
            n.id = id;
            *self.doc.node_mut(&row.path) = n;
            self.changed();
            self.focus(&row.path, RowKind::Header, 0, 0);
            self.fresh = true;
            return true;
        }
        // closing a separated list: `);` typed on an empty port row
        if self.doc.node(&row.path).is_trivially_empty() && row.path.len() > 1 {
            let (parent, b, _) = parent_of(&row.path);
            if let Some(pt) = self.doc.node(parent).tpl() {
                let close = pt.bodies[b].close.trim();
                if pt.bodies[b].sep.is_some() && close.starts_with(c) {
                    let rest: String = close.chars().skip(1).collect();
                    let parent = parent.to_vec();
                    self.doc_remove(&row.path);
                    self.changed();
                    self.list_done(&parent, b, rest);
                    return true;
                }
            }
        }
        // `function f (`: its parameters
        if c == '(' && at_end && !(t.name == fi && text.trim().is_empty()) {
            let free = matches!(fd.emit, Emit::Without(_)) && text.trim().is_empty();
            if let Some(b) = t.list_after_name().filter(|&b| (fi == t.name || free) && self.doc.list(&row.path, b).is_empty()) {
                self.leave_field();
                self.first_row(&row.path, b);
                self.auto_nl = true;
                return true;
            }
        }
        // `attribute a :` with nothing after the name yet: its declaration
        if at_end && text.trim().is_empty() && (t.id, c) == ("attribute", ':') {
            return self.recast_typed(row, t, fi, "", c);
        }
        if !at_end || text.trim().is_empty() || !balanced(text) {
            return false;
        }
        if self.recast_typed(row, t, fi, text.trim(), c) {
            return true;
        }
        if (c == ' ' || c == '(') && fi == t.focus {
            // the block's own keyword typed again (`when` on a fresh case
            // alternative): already there, swallow it
            if t.triggers.iter().any(|k| k.eq_ignore_ascii_case(text.trim())) {
                if let Some(f) = self.field_mut() {
                    f.clear();
                }
                self.cur.ch = 0;
                self.changed();
                return true;
            }
            // a reserved word can't be a name: on an auto-created row
            // (port, association...) it means the user is writing something
            // else, e.g. `end entity;` right after `entity e is`
            if fi == 0 && t.triggers.is_empty() && c == ' ' && crate::highlight::is_keyword(text.trim()) {
                let path = row.path.clone();
                let id = self.doc.node(&path).id;
                let word = text.trim().to_string();
                let open_word = row.path.len() > 1 && {
                    let (parent, b, _) = parent_of(&row.path);
                    self.doc.node(parent).tpl().and_then(|pt| pt.bodies[b].open.split_whitespace().next()).map(|w| w.eq_ignore_ascii_case(&word)).unwrap_or(false)
                };
                if !open_word {
                    *self.doc.node_mut(&path) = Node { id, kind: NodeKind::Raw(format!("{word} ")), folded: false };
                    self.changed();
                    self.focus(&path, RowKind::Header, 0, usize::MAX);
                    return true;
                }
            }
            // `port (` / `generic map (` typed on the first row of that list
            if row.path.len() > 1 {
                let (parent, b, _) = parent_of(&row.path);
                if let Some(pt) = self.doc.node(parent).tpl() {
                    let open = pt.bodies[b].open;
                    if let Some(w) = open.split_whitespace().next() {
                        if w.eq_ignore_ascii_case(text.trim()) {
                            let mut rest: String = open[w.len()..].chars().filter(|c| !c.is_whitespace()).collect();
                            if c != ' ' && rest.starts_with(c) {
                                rest.remove(0);
                            }
                            if let Some(f) = self.field_mut() {
                                f.clear();
                            }
                            self.cur.ch = 0;
                            self.changed();
                            self.swallow = rest;
                            self.auto_nl = c == '(' || !self.swallow.is_empty();
                            return true;
                        }
                    }
                }
            }
        }
        // the last field, or only empty optional ones after it (a port's
        // `:= default`): `;` / `,` ends the row there too
        let fields_now: Vec<String> = match &self.doc.node(&row.path).kind {
            NodeKind::Block(b) => b.fields.clone(),
            NodeKind::Raw(_) => Vec::new(),
        };
        let last = fi + 1 >= t.field_count() || t.field_defs().enumerate().skip(fi + 1).all(|(k, fd)| fd.optional && fields_now.get(k).map(|v| v.is_empty()).unwrap_or(true));
        // constraints: `;` ends the preference wherever the header ends with
        // one and only optional fields are left
        if cst && c == ';' && at_end && !text.trim().is_empty() {
            if let Some(rest) = t.tail_after(fi) {
                if let Some(i) = rest.find(';') {
                    self.leave_field();
                    self.newline();
                    self.swallow = rest[i + 1..].to_string();
                    self.auto_nl = true;
                    return true;
                }
            }
        }
        // `exit when `: the optional name before that word is left out
        if c == ' ' && fd.optional && matches!(fd.kind, FieldKind::Ident) {
            if let Some(&(_, to)) = t.words_after(fi).iter().find(|(w, _)| text.trim().eq_ignore_ascii_case(w)) {
                if let Some(f) = self.field_mut() {
                    f.clear();
                }
                self.changed();
                self.cur.field = to;
                self.cur.ch = usize::MAX;
                self.clamp();
                self.fresh = true;
                return true;
            }
        }
        if c == ' ' && matches!(fd.kind, FieldKind::Ident | FieldKind::Name | FieldKind::Choice(_)) {
            // identifiers can't contain spaces: next field
            self.leave_field();
            let lit = t.lit_after(fi);
            if !last {
                self.next_field(false);
                self.fresh = true;
            }
            self.swallow = lit;
            return true;
        }
        if c == ' ' && matches!(fd.kind, FieldKind::Expr) {
            // `a when `, `c else `: on to the field after that word
            let lower = text.to_ascii_lowercase();
            if let Some(&(w, to)) = t.words_after(fi).iter().find(|(w, _)| lower.ends_with(&format!(" {w}"))) {
                self.cut_word(w);
                self.leave_field();
                self.cur.field = to;
                self.cur.ch = usize::MAX;
                self.clamp();
                self.fresh = true;
                return true;
            }
            // `if a = b then ` -> strip the keyword the template prints
            if let Some(kw) = t.keyword_after(fi) {
                let lower = text.to_ascii_lowercase();
                if lower.ends_with(&format!(" {kw}")) {
                    self.leave_field();
                    if !last {
                        self.next_field(false);
                        self.fresh = true;
                    }
                    return true;
                }
            }
        }
        if !c.is_alphanumeric() && c != '_' && c != ' ' && c != '\'' && (c != '"' || cst) {
            if let Some((target, rest)) = t.follow(fi, c) {
                match target {
                    Some(nf) => {
                        self.leave_field();
                        self.cur.field = nf;
                        self.cur.ch = usize::MAX;
                        self.clamp();
                        self.fresh = true;
                        self.swallow = rest;
                    }
                    None => {
                        if t.bodies.iter().any(|b| matches!(b.ctx, Ctx::Param | Ctx::Branch)) {
                            // a declaration with parameters, a `when/else` with branches: past them
                            self.leave_field();
                            self.continue_after(&row.path);
                        } else {
                            self.newline();
                        }
                        self.swallow = rest;
                        self.auto_nl = true;
                    }
                }
                return true;
            }
            if last && row.path.len() > 1 {
                let (parent, b, _) = parent_of(&row.path);
                let pt = self.doc.node(parent).tpl();
                let sep = pt.and_then(|pt| pt.bodies[b].sep);
                let close = pt.filter(|pt| pt.bodies[b].sep.is_some()).map(|pt| pt.bodies[b].close.trim()).unwrap_or("");
                if sep.map(|s| s.starts_with(c)).unwrap_or(false) {
                    self.newline();
                    self.auto_nl = true;
                    return true;
                }
                if close.starts_with(c) {
                    // `)` after the last port: list done
                    let rest: String = close.chars().skip(1).collect();
                    self.leave_field();
                    let parent = parent.to_vec();
                    self.list_done(&parent, b, rest);
                    return true;
                }
            }
        }
        let _ = ctx;
        false
    }

    /// The list in body `b` of the block at `parent` was closed: on to what
    /// comes after it, `rest` of its closing text already on screen.
    fn list_done(&mut self, parent: &[(usize, usize)], b: usize, rest: String) {
        let Some(t) = self.doc.node(parent).tpl() else { return };
        if let Some(next) = (b + 1..t.bodies.len()).find(|&n| t.bodies[n].sep.is_some()) {
            // `generic (…);` is followed by `port (…);`
            self.first_row(parent, next);
            self.swallow = rest + &t.bodies[next].open.replace(' ', "");
            self.auto_nl = true;
        } else if t.bodies[b].ctx != Ctx::Param {
            self.continue_after(parent);
            self.swallow = rest;
            self.auto_nl = true;
        } else if let Some(fi) = t.field_defs().position(|f| f.emit == Emit::Without(b)) {
            // `) return t`: the type
            self.focus(parent, RowKind::Header, fi, usize::MAX);
            self.fresh = true;
            self.swallow = "return".into();
        } else if t.bodies.len() > b + 1 {
            // `) is`: the body
            self.first_row(parent, t.primary);
            self.swallow = "is".into();
            self.auto_nl = true;
        } else {
            self.continue_after(parent);
            self.swallow = rest;
            self.auto_nl = true;
        }
    }

    /// The cursor on an empty first row of body `b` of the block at `parent`
    /// (the one there is, else a new one).
    fn first_row(&mut self, parent: &[(usize, usize)], b: usize) {
        let mut p = parent.to_vec();
        if self.doc.list(parent, b).first().is_some_and(|n| n.is_trivially_empty()) {
            p.push((b, 0));
        } else {
            let ctx = self.doc.ctx_of(parent, b);
            p = self.doc_insert(parent, b, 0, new_node_for(ctx));
        }
        self.changed();
        self.focus_new(&p);
    }

    /// Take `word` off the end of the field the cursor is in.
    fn cut_word(&mut self, word: &str) {
        if let Some(f) = self.field_mut() {
            let keep = f.trim_end().len().saturating_sub(word.len());
            f.truncate(keep);
            let keep = f.trim_end().len();
            f.truncate(keep);
        }
        self.changed();
    }

    /// Make the block at `path` one of another template, with these fields
    /// (its id, comment and rows stay).
    fn recast(&mut self, path: &[(usize, usize)], id: &str, fields: Vec<String>, bodies: Vec<Vec<Node>>) {
        if let NodeKind::Block(b) = &mut self.doc.node_mut(path).kind {
            b.tpl = id.to_string();
            b.fields = fields;
            b.bodies = bodies;
        }
        self.doc.node_mut(path).normalize();
        self.changed();
    }

    /// The function or procedure at `path`, still without a body, becomes a
    /// declaration (`…;`). false: it is none, or has statements.
    fn declared_only(&mut self, path: &[(usize, usize)]) -> bool {
        let n = self.doc.node(path);
        let NodeKind::Block(b) = &n.kind else { return false };
        let id = match b.tpl.as_str() {
            "function" => "funcdecl",
            "procedure" => "procdecl",
            _ => return false,
        };
        if !b.bodies[1..].iter().flatten().all(|n| n.is_trivially_empty()) {
            return false;
        }
        let (fields, params) = (b.fields.clone(), b.bodies[0].clone());
        self.recast(path, id, fields, vec![params]);
        true
    }

    /// What is typed makes the block another one: `package body`, `type t is
    /// record`, `y <= a when`, a branch after `else`…
    fn recast_typed(&mut self, row: &Row, t: &'static Template, fi: usize, text: &str, c: char) -> bool {
        let path = row.path.clone();
        let NodeKind::Block(b) = &self.doc.node(&path).kind else { return false };
        let fields = b.fields.clone();
        let low = text.to_ascii_lowercase();
        // `a when` -> `a`
        let without = |w: &str| low.strip_suffix(w).filter(|r| r.ends_with(' ') && !r.trim().is_empty()).map(|r| text[..r.len()].trim().to_string());
        match (t.id, fi, c) {
            ("package", 0, ' ') if low == "body" => {
                self.recast(&path, "pkgbody", vec![String::new()], vec![vec![]]);
                self.focus(&path, RowKind::Header, 0, 0);
            }
            ("type", 1, ' ') if low == "record" => return self.typed_record(&path),
            // the types without a block of their own: text
            ("type", 1, ' ' | '(') if low == "array" => {
                self.recast(&path, "arraytype", vec![fields[0].clone()], vec![]);
                self.focus(&path, RowKind::Header, 1, 0);
                self.fresh = true;
                self.swallow = if c == ' ' { "(".into() } else { String::new() };
            }
            ("type", 1, ' ' | '(') if ["range", "access", "file"].contains(&low.as_str()) => {
                let id = self.doc.node(&path).id;
                let line = format!("type {} is {low}{}", fields[0].trim(), if c == '(' { " (" } else { " " });
                *self.doc.node_mut(&path) = Node { id, kind: NodeKind::Raw(line), folded: false };
                self.changed();
                self.focus(&path, RowKind::Header, 0, usize::MAX);
            }
            // `attribute a : string`
            ("attribute", 0, ':') if !low.trim().is_empty() => {
                self.recast(&path, "attrdecl", vec![text.trim().to_string()], vec![]);
                self.focus(&path, RowKind::Header, 1, 0);
                self.fresh = true;
            }
            ("attribute", 1, ':') if low.trim().is_empty() && !fields[0].trim().is_empty() => {
                self.recast(&path, "attrdecl", vec![fields[0].clone()], vec![]);
                self.focus(&path, RowKind::Header, 1, 0);
                self.fresh = true;
            }
            // `entity work.`: said already
            ("instance", 1, '.') if low == "work" => {
                if let Some(f) = self.field_mut() {
                    f.clear();
                }
                self.cur.ch = 0;
                self.changed();
            }
            ("select", 3, ',') | ("choice", 1, ',') if !self.in_parens() => {
                self.leave_field();
                let (parent, at) = if t.id == "choice" { (path[..path.len() - 1].to_vec(), path[path.len() - 1].1 + 1) } else { (path, 0) };
                let p = self.doc_insert(&parent, 0, at, new_node_for(Ctx::Choice));
                self.changed();
                self.focus_new(&p);
            }
            // `signal x`, `constant x`: what kind of parameter
            ("param", 1, ' ') if fields[0].is_empty() && ["signal", "constant", "variable", "file"].contains(&low.as_str()) => {
                if let NodeKind::Block(b) = &mut self.doc.node_mut(&path).kind {
                    b.fields[0] = low;
                    b.fields[1].clear();
                }
                self.cur.ch = 0;
                self.changed();
            }
            ("procedure", 0, ';') | ("function", 2, ';') => {
                self.leave_field();
                if !self.declared_only(&path) {
                    return false;
                }
                self.continue_after(&path);
                self.auto_nl = true;
            }
            ("assign" | "varassign", 1, ' ') => {
                let (v, to) = match (without("when"), without("after").filter(|_| t.id == "assign")) {
                    (Some(v), _) => (v, if t.id == "assign" { "condassign" } else { "condvar" }),
                    (_, Some(v)) => (v, "delayed"),
                    _ => return false,
                };
                self.recast(&path, to, vec![fields[0].clone(), v], vec![]);
                self.focus(&path, RowKind::Header, 2, 0);
                self.fresh = true;
            }
            // `… else b when`: a line per branch from here on
            ("condassign", 3, ' ') => {
                let Some(v) = without("when") else { return false };
                self.recast(&path, "condlist", fields[..3].to_vec(), vec![vec![Node::block("branch", &[&v], vec![])]]);
                let mut p = path;
                p.push((0, 0));
                self.focus(&p, RowKind::Header, 1, 0);
                self.fresh = true;
            }
            ("condlist", 2, ' ') | ("branch", 1, ' ') => {
                let Some(v) = without("else") else { return false };
                if let Some(f) = self.field_mut() {
                    *f = v;
                }
                self.changed();
                let (parent, body, at) = if t.id == "branch" { (path[..path.len() - 1].to_vec(), path[path.len() - 1].0, path[path.len() - 1].1 + 1) } else { (path, 0, 0) };
                let mut p = parent.clone();
                p.push((body, at));
                if at >= self.doc.list(&parent, body).len() {
                    p = self.doc_insert(&parent, body, at, new_node_for(Ctx::Branch));
                    self.changed();
                }
                self.focus_new(&p);
            }
            _ => return false,
        }
        true
    }

    /// `type t is record`: its elements.
    fn typed_record(&mut self, path: &[(usize, usize)]) -> bool {
        let NodeKind::Block(b) = &self.doc.node(path).kind else { return false };
        if b.tpl != "type" || !b.fields[1].trim().eq_ignore_ascii_case("record") {
            return false;
        }
        let name = b.fields[0].clone();
        self.recast(path, "record", vec![name], vec![vec![new_node_for(Ctx::Record)]]);
        let mut p = path.to_vec();
        p.push((0, 0));
        self.focus_new(&p);
        self.auto_nl = true;
        true
    }

    /// Start editing the end-of-row comment of the block at `path`.
    pub(super) fn open_trail(&mut self, path: &[(usize, usize)]) {
        let n = if let NodeKind::Block(b) = &mut self.doc.node_mut(path).kind {
            if b.trail.is_none() {
                b.trail = Some(String::new());
            }
            b.fields.len()
        } else {
            return;
        };
        self.changed();
        self.focus(path, RowKind::Header, n, usize::MAX);
        self.fresh = true;
    }

    /// `x <= y;` then `--`: remove the fresh row at `path` and continue in the
    /// trailing comment of the row before it.
    fn attach_trail_to_previous(&mut self, path: &[(usize, usize)]) -> bool {
        let (parent, b, i) = parent_of(path);
        if i == 0 {
            return false;
        }
        let parent = parent.to_vec();
        let prev_is_block = matches!(self.doc.list(&parent, b)[i - 1].kind, NodeKind::Block(_)) && self.doc.list(&parent, b)[i - 1].tpl().map(|t| !template::is_comment(t)).unwrap_or(false);
        if !prev_is_block || !self.doc.node(path).is_trivially_empty_but(1) {
            return false;
        }
        self.doc_remove(path);
        let mut prev = parent;
        prev.push((b, i - 1));
        self.auto_nl = false;
        self.open_trail(&prev);
        true
    }

    /// The cursor is on the banner (header row) of a section.
    pub(crate) fn on_section_banner(&self) -> bool {
        self.row().is_some_and(|r| r.kind == RowKind::Header && self.doc.node(&r.path).tpl().is_some_and(|t| t.cat == template::Cat::Section))
    }

    /// A section's banner removed, its blocks put where it was.
    pub(crate) fn remove_banner(&mut self) {
        let Some(path) = self.row().map(|r| r.path.clone()) else { return };
        self.checkpoint();
        let node = self.doc.node(&path).clone();
        let title = match &node.kind {
            NodeKind::Block(b) => b.fields.first().cloned().unwrap_or_default(),
            _ => return,
        };
        let inner: Vec<Node> = match node.kind {
            NodeKind::Block(b) => b.bodies.into_iter().flatten().collect(),
            _ => Vec::new(),
        };
        let n = inner.len();
        let (parent, b, i) = parent_of(&path);
        let parent = parent.to_vec();
        let list = self.doc.list_mut(&parent, b);
        list.remove(i);
        for (k, x) in inner.into_iter().enumerate() {
            list.insert(i + k, x);
        }
        let there = i < list.len();
        self.changed();
        // the cursor on what was first in it (else where the banner was)
        if there {
            let mut p = parent;
            p.push((b, i));
            self.focus(&p, RowKind::Header, 0, 0);
        }
        self.clamp();
        self.info(format!("banner {:?} removed, its {n} block{} kept (u undoes; V over the section and d deletes it all)", title.trim(), if n == 1 { "" } else { "s" }));
    }

    /// Turn the row at `path` into a section that takes in the following
    /// siblings up to the next section (that is what a banner comment means).
    pub(crate) fn make_section(&mut self, path: &[(usize, usize)], st: &'static Template) {
        let (parent, b, i) = parent_of(path);
        let parent = parent.to_vec();
        // sections don't nest: started inside one, it moves out after it and
        // takes the rest of that section's contents with it
        if !parent.is_empty() && self.doc.node(&parent).tpl().map(|t| t.cat == template::Cat::Section).unwrap_or(false) {
            let moved: Vec<Node> = self.doc.list_mut(&parent, b).drain(i..).collect();
            let (gp, gb, gi) = parent_of(&parent);
            let gp = gp.to_vec();
            for (k, n) in moved.into_iter().enumerate() {
                self.doc.list_mut(&gp, gb).insert(gi + 1 + k, n);
            }
            let mut np = gp;
            np.push((gb, gi + 1));
            return self.make_section(&np, st);
        }
        let list = self.doc.list_mut(&parent, b);
        let end = (i + 1..list.len()).find(|&j| list[j].tpl().map(|t| t.cat == template::Cat::Section).unwrap_or(false)).unwrap_or(list.len());
        let absorbed: Vec<Node> = list.drain(i + 1..end).collect();
        let id = list[i].id;
        let mut sec = Node::new_block(st);
        sec.id = id;
        if let NodeKind::Block(bl) = &mut sec.kind {
            bl.bodies[0] = absorbed;
        }
        list[i] = sec;
        self.changed();
        let p = {
            let mut p = parent;
            p.push((b, i));
            p
        };
        self.focus(&p, RowKind::Header, 0, usize::MAX);
        self.fresh = true;
        self.mode = Mode::Insert;
        self.insert_changed = true;
    }

    /// Replace the raw row at `path` by a block.
    pub(super) fn transform(&mut self, path: &Path, t: &'static Template, prefill: Vec<(usize, String)>, trigger: &str) {
        let t = self.fits_in(path, t);
        let id = self.doc.node(path).id;
        let mut n = Node::new_block(t);
        n.id = id;
        let filled: Vec<usize> = prefill.iter().map(|(i, _)| *i).collect();
        if let NodeKind::Block(b) = &mut n.kind {
            for (i, v) in prefill {
                if i < b.fields.len() {
                    b.fields[i] = v;
                }
            }
        }
        *self.doc.node_mut(path) = n;
        self.changed();
        self.focus_new(path);
        // skip prefilled fields (e.g. the label of `p_main : process`), not
        // choices that merely hold their default
        while filled.contains(&self.cur.field) && self.field_text(self.cur.row, self.cur.field).map(|s| !s.is_empty()).unwrap_or(false) {
            if !self.next_field(false) {
                break;
            }
        }
        // `loop`: its label is written before it, on to the statements
        if t.id == "loop" {
            self.first_row(path, 0);
            self.swallow.clear();
            self.auto_nl = true;
            return;
        }
        let f = self.cur.field;
        self.swallow = if trigger.is_empty() { String::new() } else { t.lit_after_trigger(trigger, f) };
    }

    /// A package holds declarations of functions, not their bodies.
    pub(super) fn fits_in(&self, path: &[(usize, usize)], t: &'static Template) -> &'static Template {
        let decl = match t.id {
            "function" => "funcdecl",
            "procedure" => "procdecl",
            _ => return t,
        };
        let around = (1..path.len()).rev().filter_map(|k| self.doc.node(&path[..k]).tpl()).find(|t| t.cat != template::Cat::Section);
        if around.is_some_and(|a| a.id == "package") {
            template::by_id(decl).unwrap_or(t)
        } else {
            t
        }
    }

    pub(super) fn doc_remove(&mut self, path: &[(usize, usize)]) -> Node {
        let (parent, b, i) = parent_of(path);
        let parent = parent.to_vec();
        self.doc.list_mut(&parent, b).remove(i)
    }

    pub(super) fn doc_insert(&mut self, parent: &[(usize, usize)], body: usize, idx: usize, n: Node) -> Path {
        let l = self.doc.list_mut(parent, body);
        let idx = idx.min(l.len());
        l.insert(idx, n);
        let mut p = parent.to_vec();
        p.push((body, idx));
        p
    }

    /// Remove the (empty) row at `path` and continue after its `levels`-th
    /// ancestor block.
    fn pop_out(&mut self, path: &Path, levels: usize) {
        if path.len() <= levels {
            return;
        }
        let anc = path[..path.len() - levels].to_vec();
        self.doc_remove(path);
        self.continue_after(&anc);
    }

    /// Put the cursor on a fresh row after the node at `p`, reusing an
    /// empty row that is already there.
    fn continue_after(&mut self, p: &[(usize, usize)]) {
        let (gp, b, i) = parent_of(p);
        let gp = gp.to_vec();
        let reuse = self.doc.list(&gp, b).get(i + 1).map(|n| n.is_trivially_empty()).unwrap_or(false);
        let np = if reuse {
            let mut np = gp.clone();
            np.push((b, i + 1));
            np
        } else {
            let ctx = self.doc.ctx_of(&gp, b);
            self.doc_insert(&gp, b, i + 1, new_node_for(ctx))
        };
        self.changed();
        self.focus_new(&np);
    }

    /// Where does `word` (a trigger, or a body opening word like `begin` /
    /// `else`) go when typed in the row at `path`? Searches the sibling
    /// bodies of the enclosing blocks, then the lists the blocks live in.
    fn hop_target(&self, path: &[(usize, usize)], word: &str, trigger: bool) -> Option<(Path, usize, usize, Option<&'static Template>)> {
        let mut k = path.len() - 1;
        let mut first = true;
        while k >= 1 {
            let a_path = &path[..k];
            let bi = path[k].0;
            let t = self.doc.node(a_path).tpl()?;
            for (bj, bd) in t.bodies.iter().enumerate() {
                if bj == bi || (!first && bj < bi) || (!trigger && bj < bi) {
                    continue;
                }
                if trigger {
                    if let Some(tt) = template::find_trigger(word, bd.ctx) {
                        let len = self.doc.list(a_path, bj).len();
                        return Some((a_path.to_vec(), bj, len, Some(tt)));
                    }
                } else if opened_by(bd.open, word) {
                    return Some((a_path.to_vec(), bj, 0, None));
                }
            }
            if trigger {
                let (gp, gb, gi) = parent_of(a_path);
                if let Some(tt) = template::find_trigger(word, self.doc.ctx_of(gp, gb)) {
                    return Some((gp.to_vec(), gb, gi + 1, Some(tt)));
                }
            }
            first = false;
            k -= 1;
        }
        None
    }

    /// A row typed as text, complete with its `;`: the block it is, if there
    /// is one for it.
    fn typed_statement(&mut self, path: &Path, ctx: Ctx, text: &str) -> bool {
        if !matches!(ctx, Ctx::Concurrent | Ctx::Sequential | Ctx::Decl) {
            return false;
        }
        // (not the end of a statement that is text on several rows)
        let (parent, b, i) = parent_of(path);
        let before = self.doc.list(parent, b)[..i].iter().rev().find(|n| !n.is_trivially_empty());
        if before.is_some_and(|n| matches!(&n.kind, NodeKind::Raw(s) if !s.trim_end().ends_with(';'))) {
            return false;
        }
        let mut nodes = crate::import::import_in(ctx, &format!("{text};"));
        if nodes.len() != 1 || matches!(nodes[0].kind, NodeKind::Raw(_)) || nodes[0].tpl().is_some_and(template::is_comment) {
            return false;
        }
        let id = self.doc.node(path).id;
        *self.doc.node_mut(path) = Node { id, ..nodes.remove(0) };
        self.changed();
        self.continue_after(path);
        self.auto_nl = true;
        true
    }

    /// `label : name` of a component (declared here, or known to the project),
    /// typed as text: the instance, with its map.
    fn typed_component(&mut self, path: &Path, text: &str) -> bool {
        let ident = |s: &str| s.starts_with(|c: char| c.is_ascii_alphabetic()) && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
        let Some((label, name)) = text.split_once(':').map(|(l, n)| (l.trim(), n.trim())).filter(|(l, n)| ident(l) && ident(n)) else { return false };
        let mut known = self.ws.index_now().entities.get(&name.to_ascii_lowercase()).is_some_and(|e| e.component);
        self.doc.walk(&mut |n| known |= matches!(&n.kind, NodeKind::Block(b) if b.tpl == "component" && b.fields[0].trim().eq_ignore_ascii_case(name)));
        if !known {
            return false;
        }
        let id = self.doc.node(path).id;
        *self.doc.node_mut(path) = Node { id, ..Node::block("plaininst", &[label, name], vec![]) };
        self.changed();
        self.fill_instance(path)
    }

    /// The cursor is inside parentheses that open in its field.
    fn in_parens(&self) -> bool {
        let text = self.field_text(self.cur.row, self.cur.field).unwrap_or("");
        let before = text.chars().take(self.cur.ch);
        before.fold(0, |n, c| n + i32::from(c == '(') - i32::from(c == ')')) > 0
    }

    /// `end [word] [name];` typed on a raw row.
    fn typed_end(&mut self, path: &Path, text: &str) -> bool {
        let known = |w: &str| template::TEMPLATES.iter().any(|t| t.footer_word() == Some(w));
        let kw = text.split_whitespace().nth(1).map(|w| w.trim_end_matches(';').to_ascii_lowercase()).unwrap_or_default();
        let kw = if known(&kw) { kw } else { String::new() };
        let (parent, b, i) = parent_of(path);
        let prev_footer = if i > 0 { self.doc.list(parent, b)[i - 1].tpl().and_then(|t| t.footer_word()) } else { None };
        let clear = |app: &mut App| {
            if let Some(f) = app.field_mut() {
                f.clear();
            }
            app.cur.ch = 0;
            app.changed();
            app.info("block already closed (footers are generated)");
        };
        if !kw.is_empty() && prev_footer == Some(kw.as_str()) {
            clear(self);
            return true;
        }
        for k in (1..path.len()).rev() {
            if let Some(fw) = self.doc.node(&path[..k]).tpl().and_then(|t| t.footer_word()) {
                if kw.is_empty() || fw == kw {
                    let levels = path.len() - k;
                    self.pop_out(path, levels);
                    return true;
                }
            }
        }
        if prev_footer.is_some() {
            clear(self);
            return true;
        }
        false
    }

    /// Enter: start a new row after the current one (or inside the block).
    fn newline(&mut self) {
        self.leave_field();
        let Some(row) = self.row().cloned() else { return };
        if row.kind == RowKind::Header && self.typed_record(&row.path) {
            return;
        }
        if row.kind == RowKind::Header && row.path.len() > 1 {
            let node = self.doc.node(&row.path);
            let trivially_empty = node.is_trivially_empty();
            let raw_word = match &node.kind {
                NodeKind::Raw(s) => Some(s.trim().to_string()),
                NodeKind::Block(_) => None,
            };
            // `u : name` of a component: its port map
            if let Some(text) = raw_word.as_deref().filter(|_| self.doc.ctx_at(&row.path) == Ctx::Concurrent) {
                if self.typed_component(&row.path, text) {
                    return;
                }
            }
            // `begin` / `else` typed as text: hop into that body
            if let Some(w) = raw_word {
                if !w.is_empty() {
                    let (parent, b, _) = parent_of(&row.path);
                    let own = self.doc.node(parent).tpl().is_some_and(|t| opened_by(t.bodies[b].open, &w));
                    if own {
                        if let Some(f) = self.field_mut() {
                            f.clear();
                        }
                        self.cur.ch = 0;
                        self.changed();
                        return;
                    }
                    if let Some((p, body, idx, None)) = self.hop_target(&row.path, &w, false) {
                        self.doc_remove(&row.path);
                        let ctx = self.doc.ctx_of(&p, body);
                        let np = self.doc_insert(&p, body, idx, new_node_for(ctx));
                        self.changed();
                        self.focus_new(&np);
                        return;
                    }
                }
            }
            // Enter on an empty last row: leave the block (Scratch style)
            let (parent, b, i) = parent_of(&row.path);
            if trivially_empty && i + 1 == self.doc.list(parent, b).len() {
                // ...but first visit the block's next (empty) section:
                // declarations -> statements, generics -> ports
                let parent_v = parent.to_vec();
                if let Some(pt) = self.doc.node(&parent_v).tpl() {
                    let next = (b + 1..pt.bodies.len()).find(|&bj| pt.bodies[bj].ghost && self.doc.list(&parent_v, bj).is_empty());
                    if let Some(bj) = next {
                        self.doc_remove(&row.path);
                        let np = self.doc_insert(&parent_v, bj, 0, new_node_for(pt.bodies[bj].ctx));
                        self.changed();
                        self.focus_new(&np);
                        return;
                    }
                }
                self.pop_out(&row.path, 1);
                return;
            }
        }
        self.open_row(true);
    }

    /// Where `o` / `O` / `p` put a new node.
    pub(super) fn insertion_point(&self, below: bool) -> Option<(Path, usize, usize)> {
        let row = self.row()?;
        let p = &row.path;
        let (parent, b, i) = parent_of(p);
        let node = self.doc.node(p);
        let body_len = |bi: usize| self.doc.list(p, bi).len();
        match row.kind {
            RowKind::Header => {
                if below {
                    if let Some(t) = node.tpl() {
                        // (a list the header goes on in, only if it is there)
                        let own = t.bodies.get(t.primary).is_some_and(|b| !matches!(b.ctx, Ctx::Param | Ctx::Branch) || body_len(t.primary) > 0);
                        if own && !node.folded {
                            return Some((p.clone(), t.primary, 0));
                        }
                    }
                    Some((parent.to_vec(), b, i + 1))
                } else {
                    Some((parent.to_vec(), b, i))
                }
            }
            RowKind::Open(bi) | RowKind::Ghost(bi) => Some((p.clone(), bi, 0)),
            RowKind::Close(bi) => Some((p.clone(), bi, body_len(bi))),
            RowKind::Footer => {
                if below {
                    Some((parent.to_vec(), b, i + 1))
                } else {
                    let lb = node.tpl()?.bodies.len().checked_sub(1)?;
                    Some((p.clone(), lb, body_len(lb)))
                }
            }
        }
    }

    pub(super) fn open_row(&mut self, below: bool) {
        let Some((parent, body, idx)) = self.insertion_point(below) else { return };
        let ctx = self.doc.ctx_of(&parent, body);
        let on_header = self.row().map(|r| r.kind == RowKind::Header && r.path == parent).unwrap_or(false);
        let reuse = below && on_header && idx == 0 && self.doc.list(&parent, body).first().map(|n| n.is_trivially_empty()).unwrap_or(false);
        let p = if reuse {
            let mut p = parent.clone();
            p.push((body, 0));
            p
        } else {
            self.doc_insert(&parent, body, idx, new_node_for(ctx))
        };
        self.changed();
        self.focus_new(&p);
        self.mode = Mode::Insert;
        self.insert_changed = true;
    }

    fn backspace(&mut self) {
        let ch = self.cur.ch;
        if ch > 0 {
            // the start of a line of the value: back onto the one before
            let joins = self.field_text(self.cur.row, self.cur.field).is_some_and(|f| f.chars().nth(ch - 1) == Some('\n'));
            if let Some(f) = self.field_mut() {
                let b = byte_at(f, ch - 1);
                f.remove(b);
                if joins {
                    f.insert(b, ' ');
                }
            }
            self.cur.ch -= usize::from(!joins);
            self.changed();
            return;
        }
        let Some(row) = self.row().cloned() else { return };
        let node = self.doc.node(&row.path);
        // `y <= a when ‹condition›`: back to `y <= a`
        if let NodeKind::Block(b) = &node.kind {
            if matches!(b.tpl.as_str(), "condassign" | "condvar") && self.cur.field == 2 && b.fields[2..].iter().all(|f| f.trim().is_empty()) {
                let fields = b.fields[..2].to_vec();
                let to = if b.tpl == "condvar" { "varassign" } else { "assign" };
                self.recast(&row.path, to, fields, vec![]);
                self.focus(&row.path, RowKind::Header, 1, usize::MAX);
                return;
            }
        }
        // (a new row starts at its name, what may stand before it is no field to go back to)
        let start = node.tpl().filter(|t| !t.default_in.is_empty() && node.is_trivially_empty()).map_or(0, |t| t.focus);
        if self.cur.field > start {
            self.leave_field();
            self.prev_field(false);
            return;
        }
        if row.kind != RowKind::Header {
            return;
        }
        let node = self.doc.node(&row.path);
        if !node.is_trivially_empty() {
            return;
        }
        // revert a fresh block back to its keyword ("pull the block apart")
        if let Some(trig) = node.tpl().and_then(|t| t.triggers.first()) {
            let id = node.id;
            *self.doc.node_mut(&row.path) = Node { id, kind: NodeKind::Raw(trig.to_string()), folded: false };
            self.changed();
            self.focus(&row.path, RowKind::Header, 0, usize::MAX);
            return;
        }
        // delete the empty row and continue at the end of the previous one
        let r = self.cur.row;
        self.doc_remove(&row.path);
        self.changed();
        self.cur.row = r;
        self.cur.field = 0;
        if !self.prev_field(true) {
            self.move_to_field_row(1);
        }
        self.cur.ch = usize::MAX;
        self.clamp();
        if self.nfields(self.cur.row) == 0 {
            self.stop_insert();
        }
    }
}

/// `typed` opens the body that starts with `open`: its first word (`else`),
/// or all of it (`else generate`).
fn opened_by(open: &str, typed: &str) -> bool {
    let words = |s: &str| s.split_whitespace().map(str::to_ascii_lowercase).collect::<Vec<_>>();
    let (open, typed) = (words(open), words(typed));
    !typed.is_empty() && (open == typed || open[..open.len().min(1)] == typed[..])
}

/// Is the character `at` of an expression in a string or a character?
fn in_string(text: &str, at: usize) -> bool {
    text.chars().take(at).filter(|c| *c == '"').count() % 2 == 1 || (text.chars().nth(at) == Some('\'') && at > 0 && text.chars().nth(at - 1) == Some('\''))
}
