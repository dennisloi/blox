//! Visual line mode (`V`), row-range yank / delete / paste through the
//! system clipboard, and multi-row editing (`V` + `I` / `A` / `s`).

use super::{App, Mode};
use crate::doc::{Node, NodeKind, Path, RowKind};
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum MultiKind {
    /// `I`: text typed before every field
    Prefix,
    /// `A`: text typed after every field
    Append,
    /// `s` / `c`: every field replaced by the typed text
    Change,
    /// visual block `I` / `A` / `c`: text typed at this character column
    /// (clamped to each row's length)
    At(usize),
}

/// Several rows edited at once: what is typed into the primary field is
/// mirrored into the same field of the other rows. Rows by their node's id:
/// what is typed can add rows (a `;`), and paths move then.
pub struct Multi {
    pub kind: MultiKind,
    pub field: usize,
    pub primary: u64,
    pub primary_orig: String,
    pub targets: Vec<(u64, String)>,
}

impl App {
    /// Visual selection as an inclusive row range, of rows there are (the
    /// document can get shorter under it: a fold, a reload).
    pub fn visual_range(&self) -> Option<(usize, usize)> {
        let last = self.rows.len().checked_sub(1)?;
        let a = self.visual_anchor?.min(last);
        let b = self.cur.row.min(last);
        Some((a.min(b), a.max(b)))
    }

    pub(super) fn start_visual(&mut self) {
        self.visual_anchor = Some(self.cur.row);
        self.mode = Mode::Visual;
    }

    pub(super) fn stop_visual(&mut self) {
        self.visual_anchor = None;
        self.vchar = None;
        self.block = None;
        self.mode = Mode::Normal;
    }

    /// Ctrl-v: visual block, a column of characters over several rows.
    pub(super) fn start_block(&mut self) {
        if self.nfields(self.cur.row) == 0 {
            self.start_visual();
            return;
        }
        self.textmode = true;
        self.visual_anchor = Some(self.cur.row);
        self.block = Some((self.cur.field, self.cur.ch));
        self.mode = Mode::Visual;
    }

    /// Visual block columns: (field, first, last) — inclusive.
    pub fn block_cols(&self) -> Option<(usize, usize, usize)> {
        let (f, a) = self.block?;
        let b = self.cur.ch;
        Some((f, a.min(b), a.max(b)))
    }

    fn block_key(&mut self, k: KeyEvent, a: usize, b: usize) {
        let Some((f, c0, c1)) = self.block_cols() else { return };
        // r<char>: every selected character becomes it (vim)
        if self.op == "r" {
            self.op.clear();
            if let KeyCode::Char(c) = k.code {
                self.block_replace(a, b, f, c0, c1, c);
                self.stop_visual();
                self.cur.ch = c0;
                self.cur.field = f;
            }
            return;
        }
        match k.code {
            KeyCode::Char('r') => self.op = "r".into(),
            KeyCode::Esc | KeyCode::Char('v' | 'V') => self.stop_visual(),
            KeyCode::Char('j') | KeyCode::Down => self.move_rows(1),
            KeyCode::Char('k') | KeyCode::Up => self.move_rows(-1),
            KeyCode::Char('h') | KeyCode::Left => self.cur.ch = self.cur.ch.saturating_sub(1),
            KeyCode::Char('l') | KeyCode::Right => self.cur.ch += 1,
            KeyCode::Char('$') => self.cur.ch = usize::MAX / 2,
            KeyCode::Char('0') => self.cur.ch = 0,
            KeyCode::Char('o') => {
                let anchor = self.visual_anchor.unwrap_or(self.cur.row);
                self.visual_anchor = Some(self.cur.row);
                self.cur.row = anchor;
                if let Some(bk) = self.block.as_mut() {
                    std::mem::swap(&mut self.cur.ch, &mut bk.1);
                }
            }
            KeyCode::Char('I') => self.start_multi(a, b, MultiKind::At(c0)),
            KeyCode::Char('A') => self.start_multi(a, b, MultiKind::At(c1 + 1)),
            KeyCode::Char('c' | 's') => {
                self.block_delete(a, b, f, c0, c1);
                self.start_multi(a, b, MultiKind::At(c0));
            }
            KeyCode::Char('d' | 'x') => {
                self.block_delete(a, b, f, c0, c1);
                self.stop_visual();
                self.cur.ch = c0;
            }
            _ => {}
        }
        // stay on the block's field
        self.cur.field = f;
        let len = self.field_text(self.cur.row, f).map(|t| t.chars().count()).unwrap_or(0);
        if self.mode == Mode::Visual {
            self.cur.ch = self.cur.ch.min(len.saturating_sub(1).max(c0.min(self.cur.ch)));
        }
    }

    /// The columns c0..=c1 of field `f` on rows a..=b, each made `c`.
    fn block_replace(&mut self, a: usize, b: usize, f: usize, c0: usize, c1: usize, c: char) {
        self.checkpoint();
        let paths: Vec<Path> = self.rows[a..=b.min(self.rows.len() - 1)].iter().filter(|r| r.kind == RowKind::Header).map(|r| r.path.clone()).collect();
        let mut n = 0;
        for p in &paths {
            let text = match &self.doc.node(p).kind {
                NodeKind::Block(bl) => bl.fields.get(f).cloned(),
                NodeKind::Raw(s) => (f == 0).then(|| s.clone()),
            };
            if let Some(t) = text {
                let chars: Vec<char> = t.chars().enumerate().map(|(i, x)| if i >= c0 && i <= c1 { c } else { x }).collect();
                let new: String = chars.into_iter().collect();
                if new != t {
                    n += 1;
                    self.set_field_at(p, f, new);
                }
            }
        }
        self.changed();
        self.info(format!("{n} row{} changed (u undoes)", if n == 1 { "" } else { "s" }));
    }

    /// Delete the columns c0..=c1 of field `f` on rows a..=b.
    fn block_delete(&mut self, a: usize, b: usize, f: usize, c0: usize, c1: usize) {
        self.checkpoint();
        let paths: Vec<Path> = self.rows[a..=b.min(self.rows.len() - 1)].iter().filter(|r| r.kind == RowKind::Header).map(|r| r.path.clone()).collect();
        let mut cut = Vec::new();
        for p in &paths {
            let text = match &self.doc.node(p).kind {
                NodeKind::Block(bl) => bl.fields.get(f).cloned(),
                NodeKind::Raw(s) => (f == 0).then(|| s.clone()),
            };
            if let Some(t) = text {
                let mut chars: Vec<char> = t.chars().collect();
                let (x, y) = (c0.min(chars.len()), (c1 + 1).min(chars.len()));
                cut.push(chars.drain(x..y).collect::<String>());
                self.set_field_at(p, f, chars.into_iter().collect());
            }
        }
        self.changed();
        self.yank_text(cut.join("\n"));
    }

    pub(super) fn visual_key(&mut self, k: KeyEvent) {
        let ctrl = k.modifiers.contains(KeyModifiers::CONTROL);
        let Some((a, b)) = self.visual_range() else {
            self.stop_visual();
            return;
        };
        if self.block.is_some() {
            self.block_key(k, a, b);
            return;
        }
        // the leader keys work on the selection (␣cg)
        if self.leader.is_some() {
            self.leader_key(k);
            return;
        }
        if k.code == KeyCode::Char(' ') && self.op.is_empty() {
            self.leader = Some(String::new());
            return;
        }
        if self.op == "g" {
            self.op.clear();
            match k.code {
                KeyCode::Char('c') => {
                    self.stop_visual();
                    self.toggle_comment(a, b);
                }
                KeyCode::Char('g') => self.cur.row = 0,
                _ => {}
            }
            return;
        }
        match k.code {
            KeyCode::Char('g') => self.op = "g".into(),
            // a command for the selection
            KeyCode::Char(':') => self.prompt_command(""),
            // the selected blocks, one place down / up
            KeyCode::Char('J') => self.move_selection(1),
            KeyCode::Char('K') => self.move_selection(-1),
            KeyCode::Esc | KeyCode::Char('V') | KeyCode::Char('v') => self.stop_visual(),
            KeyCode::Char('c') if ctrl => self.stop_visual(),
            KeyCode::Char('j') | KeyCode::Down => self.move_rows(1),
            KeyCode::Char('k') | KeyCode::Up => self.move_rows(-1),
            KeyCode::Char('d') if ctrl => self.move_rows(self.page_rows() / 2),
            KeyCode::Char('u') if ctrl => self.move_rows(-(self.page_rows() / 2)),
            KeyCode::Char('f') if ctrl => self.move_rows(self.page_rows()),
            KeyCode::Char('b') if ctrl => self.move_rows(-self.page_rows()),
            KeyCode::PageDown => self.move_rows(self.page_rows()),
            KeyCode::PageUp => self.move_rows(-self.page_rows()),
            KeyCode::Char('G') => self.cur.row = self.rows.len().saturating_sub(1),
            KeyCode::Char('h') | KeyCode::Left => {
                self.cur.field = self.cur.field.saturating_sub(1);
            }
            KeyCode::Char('l') | KeyCode::Right => {
                self.cur.field += 1;
                self.clamp();
            }
            KeyCode::Char('o') => {
                let anchor = self.visual_anchor.unwrap_or(self.cur.row);
                self.visual_anchor = Some(self.cur.row);
                self.cur.row = anchor;
            }
            KeyCode::Char('y') | KeyCode::Enter => {
                self.yank_rows(a, b);
                self.stop_visual();
                self.cur.row = a;
            }
            KeyCode::Char('d' | 'x') => {
                self.stop_visual();
                self.delete_rows(a, b);
            }
            KeyCode::Char('I') => self.start_multi(a, b, MultiKind::Prefix),
            KeyCode::Char('A') => self.start_multi(a, b, MultiKind::Append),
            KeyCode::Char('s' | 'c') => self.start_multi(a, b, MultiKind::Change),
            KeyCode::Char('r') => self.info("r on several rows: in a visual block (Ctrl-v), r<char> replaces its column on every row; here s / A / I edit the field on every row"),
            _ => {}
        }
        self.clamp();
    }

    // ------------------------------------------------------- row ranges

    /// The nodes behind rows a..=b, outermost only, in document order. A
    /// block header, `begin` or footer row stands for the whole block.
    pub(super) fn nodes_in_rows(&self, a: usize, b: usize) -> Vec<Path> {
        let mut out: Vec<Path> = Vec::new();
        for r in self.rows.get(a..=b.min(self.rows.len().saturating_sub(1))).into_iter().flatten() {
            if matches!(r.kind, RowKind::Ghost(_)) {
                continue;
            }
            let p = r.path.clone();
            if out.iter().any(|q| p.starts_with(q)) {
                continue;
            }
            out.retain(|q| !q.starts_with(&p));
            out.push(p);
        }
        out
    }

    /// Compiled VHDL of some nodes, de-indented: what goes to the clipboard.
    pub(super) fn text_of(&self, paths: &[Path]) -> String {
        let mut lines: Vec<&str> = Vec::new();
        for p in paths {
            let n = self.doc.node(p);
            if let Some(m) = self.compiled.map.get(&n.id) {
                lines.extend(self.compiled.lines[m.first as usize..=m.last as usize].iter().map(|s| s.as_str()));
            } else if let NodeKind::Raw(s) = &n.kind {
                lines.push(s.as_str());
            }
        }
        let indent = lines.iter().filter(|l| !l.trim().is_empty()).map(|l| l.len() - l.trim_start().len()).min().unwrap_or(0);
        let mut out: String = lines.iter().map(|l| l.get(indent..).unwrap_or(l.trim_start())).collect::<Vec<_>>().join("\n");
        out.push('\n');
        out
    }

    /// `yb`: the block the cursor is in (its header to its end, with
    /// everything inside), the innermost one with a body; `3yb` the third
    /// one out.
    pub(super) fn yank_block(&mut self, n: usize) {
        let Some(r) = self.row().cloned() else { return };
        let with_body: Vec<usize> = (1..=r.path.len()).rev().filter(|&k| self.doc.node(&r.path[..k]).tpl().map(|t| !t.bodies.is_empty()).unwrap_or(false)).collect();
        let Some(&k) = with_body.get(n - 1).or(with_body.last()) else {
            self.yank_rows(self.cur.row, self.cur.row);
            return;
        };
        let path = r.path[..k].to_vec();
        let rows: Vec<usize> = self.rows.iter().enumerate().filter(|(_, x)| x.path.len() >= k && x.path[..k] == path[..]).map(|(i, _)| i).collect();
        let (Some(&a), Some(&b)) = (rows.first(), rows.last()) else { return };
        self.yank_rows(a, b);
        let what = self.doc.node(&path).tpl().map(|t| t.title).unwrap_or("block");
        self.info(format!("{what} yanked ({} rows) · p pastes it", b - a + 1));
    }

    pub(super) fn yank_rows(&mut self, a: usize, b: usize) {
        let paths = self.nodes_in_rows(a, b);
        if paths.is_empty() {
            return;
        }
        let text = self.text_of(&paths);
        self.register = paths.iter().map(|p| self.doc.node(p).clone()).collect();
        self.reg_is_text = false;
        let how = crate::clipboard::copy(&text);
        let lines = text.lines().count();
        self.info(format!("yanked {} row{} · {lines} lines of VHDL to the clipboard ({how})", paths.len(), if paths.len() == 1 { "" } else { "s" }));
    }

    pub(super) fn delete_rows(&mut self, a: usize, b: usize) {
        let paths = self.nodes_in_rows(a, b);
        if paths.is_empty() {
            return;
        }
        let text = self.text_of(&paths);
        self.checkpoint();
        let first_header = self.rows.iter().position(|r| r.path == paths[0] && r.kind == RowKind::Header).unwrap_or(a);
        self.register = paths.iter().map(|p| self.doc.node(p).clone()).collect();
        self.reg_is_text = false;
        // remove from the back so the earlier paths stay valid
        let mut sorted = paths.clone();
        sorted.sort();
        for p in sorted.iter().rev() {
            self.doc_remove(p);
        }
        crate::clipboard::copy(&text);
        self.info(format!("deleted {} row{} (p to paste, also in the clipboard)", paths.len(), if paths.len() == 1 { "" } else { "s" }));
        self.changed();
        self.cur.row = first_header;
        self.clamp();
    }

    /// `p` / `P`: the rows yanked, `times` over (`3p`).
    pub(super) fn paste_register(&mut self, below: bool, times: usize) {
        if self.register.is_empty() {
            self.info("nothing to paste");
            return;
        }
        let Some((parent, body, idx)) = self.insertion_point(below) else { return };
        let ctx = self.doc.ctx_of(&parent, body);
        if let Some(bad) = self.register.iter().find_map(|n| n.tpl().filter(|t| !t.ctxs.contains(&ctx))) {
            self.error(format!("a {} can't go into a {} region", bad.title, ctx.name()));
            return;
        }
        self.checkpoint();
        let once = self.register.clone();
        // a count too many does not fill the memory
        let times = times.clamp(1, (20_000 / once.len()).max(1));
        let mut last_copy = None;
        for (k, n) in std::iter::repeat_n(&once, times).flatten().enumerate() {
            let mut n = n.clone();
            n.reid();
            let p = self.doc_insert(&parent, body, idx + k, n);
            if k == (times - 1) * once.len() {
                last_copy = Some(p);
            }
        }
        self.changed();
        if let Some(p) = last_copy {
            self.focus(&p, RowKind::Header, 0, 0);
        }
    }

    /// `gcc` / visual `gc`: comment the rows out (their VHDL becomes
    /// comment rows), or, when they are all comments, parse them back.
    pub(super) fn toggle_comment(&mut self, a: usize, b: usize) {
        let mut paths = self.nodes_in_rows(a, b);
        let Some(first) = paths.first().cloned() else { return };
        let parent = first[..first.len() - 1].to_vec();
        paths.retain(|p| p[..p.len() - 1] == parent[..] && p.last().map(|l| l.0) == first.last().map(|l| l.0));
        let is_comment = |app: &App, p: &Path| app.doc.node(p).tpl().map(crate::template::is_comment).unwrap_or(false);
        let all_comments = paths.iter().all(|p| is_comment(self, p));
        let ctx = self.doc.ctx_at(&first);
        let nodes: Vec<Node> = if all_comments {
            let text: Vec<String> = paths
                .iter()
                .map(|p| match &self.doc.node(p).kind {
                    NodeKind::Block(b) => b.fields[0].clone(),
                    NodeKind::Raw(s) => s.clone(),
                })
                .collect();
            crate::import::import_in(ctx, &text.join("\n"))
        } else {
            match crate::template::comment_for(ctx) {
                Some(ct) => self.text_of(&paths).lines().map(|l| Node::block(ct.id, &[l], vec![])).collect(),
                None => self.text_of(&paths).lines().map(|l| Node::raw(format!("# {l}"))).collect(),
            }
        };
        if nodes.is_empty() {
            return;
        }
        self.checkpoint();
        let (b0, i0) = *first.last().expect("path");
        let mut sorted = paths.clone();
        sorted.sort();
        for p in sorted.iter().rev() {
            self.doc_remove(p);
        }
        let count = nodes.len();
        for (k, n) in nodes.into_iter().enumerate() {
            self.doc.list_mut(&parent, b0).insert(i0 + k, n);
        }
        self.changed();
        let mut fp = parent;
        fp.push((b0, i0));
        self.focus(&fp, RowKind::Header, 0, 0);
        self.info(if all_comments { format!("uncommented: {count} rows") } else { format!("commented out: {count} lines") });
    }

    // ------------------------------------------------------- multi-edit

    fn start_multi(&mut self, a: usize, b: usize, kind: MultiKind) {
        let Some(row) = self.row().cloned() else { return };
        let field = self.cur.field;
        let tid = |app: &App, p: &Path| match &app.doc.node(p).kind {
            NodeKind::Block(b) => b.tpl.clone(),
            NodeKind::Raw(_) => "raw".to_string(),
        };
        let want = tid(self, &row.path);
        let mut targets = Vec::new();
        for r in &self.rows[a..=b] {
            if r.kind != RowKind::Header || r.path == row.path || tid(self, &r.path) != want {
                continue;
            }
            let text = match &self.doc.node(&r.path).kind {
                NodeKind::Block(bl) => bl.fields.get(field).cloned(),
                NodeKind::Raw(s) => (field == 0).then(|| s.clone()),
            };
            if let Some(t) = text {
                targets.push((r.id, t));
            }
        }
        if row.kind != RowKind::Header || self.field_text(self.cur.row, field).is_none() {
            self.error("put the cursor on the field to edit (h / l)");
            return;
        }
        self.stop_visual();
        self.checkpoint();
        let orig = self.field_text(self.cur.row, field).unwrap_or("").to_string();
        if kind == MultiKind::Change {
            if let Some(f) = self.field_mut() {
                f.clear();
            }
            for (id, _) in &targets {
                self.set_field_of(*id, field, String::new());
            }
            self.changed();
        }
        let n = targets.len() + 1;
        self.multi = Some(Multi { kind, field, primary: row.id, primary_orig: if kind == MultiKind::Change { String::new() } else { orig.clone() }, targets });
        self.mode = Mode::Insert;
        self.insert_changed = true;
        self.cur.ch = match kind {
            MultiKind::Prefix | MultiKind::Change => 0,
            MultiKind::Append => orig.chars().count(),
            MultiKind::At(c) => c.min(orig.chars().count()),
        };
        self.info(format!("editing {n} rows at once · Esc to finish"));
    }

    /// The field of the node `id` (as the rows have it); nothing when it is gone.
    fn set_field_of(&mut self, id: u64, field: usize, text: String) {
        let Some(p) = self.rows.iter().find(|r| r.id == id && r.kind == RowKind::Header).map(|r| r.path.clone()) else { return };
        self.set_field_at(&p, field, text);
    }

    fn set_field_at(&mut self, p: &Path, field: usize, text: String) {
        match &mut self.doc.node_mut(p).kind {
            NodeKind::Block(b) => {
                if let Some(f) = b.fields.get_mut(field) {
                    *f = text;
                }
            }
            NodeKind::Raw(s) => *s = text,
        }
    }

    /// After a key in insert mode: copy what was typed to the other rows.
    pub(super) fn sync_multi(&mut self) {
        let Some(m) = self.multi.take() else { return };
        let still = self.row().map(|r| r.id == m.primary).unwrap_or(false) && self.cur.field == m.field && self.mode == Mode::Insert;
        if !still {
            return; // the edit is over
        }
        let cur = self.field_text(self.cur.row, m.field).unwrap_or("").to_string();
        let o = &m.primary_orig;
        let typed = match m.kind {
            MultiKind::Change => Some(cur.clone()),
            MultiKind::Append => cur.strip_prefix(o.as_str()).map(|s| s.to_string()),
            MultiKind::Prefix => cur.strip_suffix(o.as_str()).map(|s| s.to_string()),
            MultiKind::At(c) => {
                // primary = head + typed + tail
                let oc: Vec<char> = o.chars().collect();
                let c = c.min(oc.len());
                let head: String = oc[..c].iter().collect();
                let tail: String = oc[c..].iter().collect();
                cur.strip_prefix(head.as_str()).and_then(|r| r.strip_suffix(tail.as_str())).map(|s| s.to_string())
            }
        };
        let Some(typed) = typed else {
            self.info("multi-edit stopped (edited outside the typed text)");
            return;
        };
        for (id, orig) in &m.targets {
            let v = match m.kind {
                MultiKind::Change => typed.clone(),
                MultiKind::Append => format!("{orig}{typed}"),
                MultiKind::Prefix => format!("{typed}{orig}"),
                MultiKind::At(c) => {
                    let oc: Vec<char> = orig.chars().collect();
                    let c = c.min(oc.len());
                    format!("{}{typed}{}", oc[..c].iter().collect::<String>(), oc[c..].iter().collect::<String>())
                }
            };
            self.set_field_of(*id, m.field, v);
        }
        self.multi = Some(m);
        self.changed();
    }

    /// Rows mirrored by the running multi-edit (for highlighting).
    pub fn multi_rows(&self) -> Vec<(u64, usize)> {
        match &self.multi {
            Some(m) => m.targets.iter().map(|(id, _)| (*id, m.field)).collect(),
            None => Vec::new(),
        }
    }
}
