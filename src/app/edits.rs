//! Edits of whole fields and rows (normal mode), and undo / redo.

use super::{parent_of, App, Mode, Snapshot};
use crate::doc::{NodeKind, RowKind};
use crate::template::FieldKind;

impl App {
    fn snapshot(&self) -> Snapshot {
        Snapshot { root: self.doc.root.clone(), cur: self.cur, plain: self.doc.plain, lossy: self.lossy }
    }

    /// Record the state before a change. One key = at most one undo step,
    /// however many edits it makes (`3p`, a code action, a snippet...).
    pub(super) fn checkpoint(&mut self) {
        if self.key_checkpointed {
            return;
        }
        self.key_checkpointed = true;
        self.undo.push(self.snapshot());
        if self.undo.len() > 500 {
            self.undo.remove(0);
        }
        self.redo.clear();
    }

    pub(super) fn undo(&mut self) {
        let Some(s) = self.undo.pop() else {
            self.info("already at oldest change");
            return;
        };
        self.redo.push(self.snapshot());
        self.restore(s);
    }

    pub(super) fn redo(&mut self) {
        let Some(s) = self.redo.pop() else {
            self.info("already at newest change");
            return;
        };
        self.undo.push(self.snapshot());
        self.restore(s);
    }

    fn restore(&mut self, s: Snapshot) {
        // from blocks to plain text or back: with its cursor
        if s.plain != self.doc.plain {
            self.textmode = s.plain;
        }
        self.doc.root = s.root;
        self.doc.plain = s.plain;
        self.lossy = s.lossy;
        self.cur = s.cur;
        self.dirty = true;
        self.last_edit = Some(std::time::Instant::now());
        self.refresh();
    }

    pub(super) fn cycle(&mut self, d: isize) {
        let Some(fd) = self.field_def(self.cur.row, self.cur.field) else {
            // text: the number under the cursor, or after it
            if self.nfields(self.cur.row) > 0 {
                self.step_expression(d);
            }
            return;
        };
        let FieldKind::Choice(opts) = &fd.kind else {
            return self.step_expression(d);
        };
        let cur = self.field_text(self.cur.row, self.cur.field).unwrap_or("").to_ascii_lowercase();
        let n = opts.len() as isize;
        let ni = match opts.iter().position(|o| *o == cur) {
            Some(i) => (i as isize + d).rem_euclid(n) as usize,
            None => 0,
        };
        if self.mode == Mode::Normal {
            self.checkpoint();
        }
        if let Some(f) = self.field_mut() {
            *f = opts[ni].to_string();
        }
        self.cur.ch = usize::MAX;
        self.changed();
    }

    pub(super) fn clear_field(&mut self) {
        if self.field_text(self.cur.row, self.cur.field).map(|s| s.is_empty()).unwrap_or(true) {
            return;
        }
        self.checkpoint();
        if let Some(f) = self.field_mut() {
            f.clear();
        }
        self.changed();
    }

    pub(super) fn change_field(&mut self) {
        if self.nfields(self.cur.row) == 0 {
            return;
        }
        self.checkpoint();
        if let Some(f) = self.field_mut() {
            f.clear();
        }
        self.changed();
        self.mode = Mode::Insert;
        self.cur.ch = 0;
    }

    pub(super) fn change_row(&mut self) {
        let Some(row) = self.row().cloned() else { return };
        if row.kind != RowKind::Header {
            return;
        }
        self.checkpoint();
        let t = self.doc.node(&row.path).tpl();
        match &mut self.doc.node_mut(&row.path).kind {
            NodeKind::Raw(s) => s.clear(),
            NodeKind::Block(b) => {
                if let Some(t) = t {
                    for (fd, v) in t.field_defs().zip(b.fields.iter_mut()) {
                        if !matches!(fd.kind, FieldKind::Choice(_)) {
                            v.clear();
                        }
                    }
                }
            }
        }
        self.changed();
        self.cur.field = t.map(|t| t.focus).unwrap_or(0);
        self.cur.ch = 0;
        self.mode = Mode::Insert;
    }

    pub(super) fn move_node(&mut self, d: isize) {
        let Some(row) = self.row() else { return };
        let p = row.path.clone();
        let (parent, b, i) = parent_of(&p);
        let len = self.doc.list(parent, b).len() as isize;
        let j = i as isize + d;
        if j < 0 || j >= len {
            return;
        }
        self.checkpoint();
        let parent = parent.to_vec();
        self.doc.list_mut(&parent, b).swap(i, j as usize);
        self.changed();
        let mut np = parent;
        np.push((b, j as usize));
        let f = self.cur.field;
        self.focus(&np, RowKind::Header, f, 0);
    }

    /// `J` / `K` on a line selection: the selected blocks together, one
    /// place down / up among their neighbours; the selection follows them.
    pub(crate) fn move_selection(&mut self, d: isize) {
        let Some((a, b)) = self.visual_range() else { return };
        // the outermost level the selection covers: its blocks move
        let Some(shallow) = self.rows[a..=b].iter().map(|r| r.path.clone()).min_by_key(|p| p.len()) else { return };
        let (parent, body, _) = parent_of(&shallow);
        let parent = parent.to_vec();
        let mut idx: Vec<usize> = self.rows[a..=b]
            .iter()
            .filter(|r| r.path.len() == parent.len() + 1 && r.path[..parent.len()] == parent[..] && r.path[parent.len()].0 == body)
            .map(|r| r.path[parent.len()].1)
            .collect();
        idx.sort();
        idx.dedup();
        let (Some(&lo), Some(&hi)) = (idx.first(), idx.last()) else { return };
        let len = self.doc.list(&parent, body).len();
        if (d > 0 && hi + 1 >= len) || (d < 0 && lo == 0) {
            return;
        }
        self.checkpoint();
        let list = self.doc.list_mut(&parent, body);
        if d > 0 {
            list[lo..=hi + 1].rotate_right(1);
        } else {
            list[lo - 1..=hi].rotate_left(1);
        }
        self.changed();
        let (nlo, nhi) = if d > 0 { (lo + 1, hi + 1) } else { (lo - 1, hi - 1) };
        let path_of = |i: usize| {
            let mut p = parent.clone();
            p.push((body, i));
            p
        };
        let (first, last) = (path_of(nlo), path_of(nhi));
        let start = self.rows.iter().position(|r| r.path == first && r.kind == RowKind::Header);
        let end = self.rows.iter().rposition(|r| r.path.len() >= last.len() && r.path[..last.len()] == last[..]);
        if let (Some(s0), Some(e0)) = (start, end) {
            // the selection keeps its direction
            if self.cur.row >= self.visual_anchor.unwrap_or(0) {
                self.visual_anchor = Some(s0);
                self.cur.row = e0;
            } else {
                self.visual_anchor = Some(e0);
                self.cur.row = s0;
            }
        }
    }
}
