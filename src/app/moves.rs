//! Moving over rows and fields, folding, and what the message line says
//! about the place the cursor is at.

use super::{App, Mode};
use crate::doc::{Node, NodeKind, RowKind};
use crate::template::{self, FieldKind};

impl App {
    /// `$`: j / k keep to the end of the rows (vim's curswant at MAXCOL).
    pub(super) fn want_end(&mut self) {
        self.want = Some((self.cur, usize::MAX, usize::MAX));
    }

    /// The rows of a page (^f PageDown; ^d ^u half of it): what the last
    /// frame showed.
    pub(super) fn page_rows(&self) -> isize {
        match self.click.editor.height {
            0..=3 => 24,
            // without its border
            h => h as isize - 2,
        }
    }

    pub(super) fn move_rows(&mut self, d: isize) {
        let n = self.rows.len() as isize;
        if n == 0 {
            return;
        }
        let from = self.cur.row;
        let mut r = (self.cur.row as isize + d).clamp(0, n - 1);
        // block mode: over the fixed rows, in the direction of the move
        let step = d.signum();
        while step != 0 && !self.row_stops(r as usize) {
            let next = r + step;
            if next < 0 || next >= n {
                break;
            }
            r = next;
        }
        // nothing further that way (past the end, or only fixed rows): the
        // last row it can stop on in that direction, else stay
        while !self.row_stops(r as usize) && r != from as isize {
            r -= step;
        }
        let (wf, wc) = match self.want {
            Some((at, f, c)) if at == self.cur => (f, c),
            _ => (self.cur.field, self.cur.ch),
        };
        self.cur.row = r as usize;
        self.cur.field = wf;
        self.cur.ch = wc;
        self.clamp();
        self.want = Some((self.cur, wf, wc));
    }

    /// The line of the cursor's field it is on, of how many, and its column
    /// there; None when the field is on one line.
    fn field_line(&self) -> Option<(Vec<crate::expr::Part>, usize, usize)> {
        let text = self.field_text(self.cur.row, self.cur.field).filter(|t| t.contains('\n') && super::listedit::on_its_lines(t))?;
        let lines = crate::expr::lines(text);
        let k = lines.iter().rposition(|l| l.from <= self.cur.ch)?;
        let col = lines[k].indent + self.cur.ch - lines[k].from;
        Some((lines, k, col))
    }

    /// Onto line `k` of the cursor's field, in column `col` or near it.
    fn on_line(&mut self, lines: &[crate::expr::Part], k: usize, col: usize) {
        let l = lines[k];
        // (normal mode: on the line's last character, not behind it)
        let end = if self.mode == Mode::Insert { l.b } else { l.b.max(l.a + 1) - 1 };
        self.cur.ch = l.a.saturating_add(col.saturating_sub(l.indent)).min(end);
        self.want = Some((self.cur, self.cur.field, col));
    }

    /// j / k in a value on several lines: over these first. How many of the
    /// `d` lines are left to go when it leaves them.
    pub(super) fn move_in_field(&mut self, d: isize) -> isize {
        if !(self.textmode || self.mode == Mode::Insert) {
            return d;
        }
        let Some((lines, k, col)) = self.field_line() else { return d };
        let col = match self.want {
            Some((at, _, c)) if at == self.cur => c,
            _ => col,
        };
        let to = k as isize + d;
        if (0..lines.len() as isize).contains(&to) {
            self.on_line(&lines, to as usize, col);
            return 0;
        }
        self.want = Some((self.cur, self.cur.field, col));
        if d > 0 { to - lines.len() as isize + 1 } else { to }
    }

    /// j / k.
    pub(super) fn move_lines(&mut self, d: isize) {
        let left = self.move_in_field(d);
        let from = self.cur.row;
        if left == 0 {
            return;
        }
        self.move_rows(left);
        // into such a value: its first line from above, its last from below
        if self.cur.row != from && self.textmode {
            if let (Some((lines, _, _)), Some((_, _, col))) = (self.field_line(), self.want) {
                self.on_line(&lines, if d > 0 { 0 } else { lines.len() - 1 }, col);
            }
        }
    }

    /// The cursor may stop on the row: always, except in block mode on a
    /// block's fixed rows (`port (`, `begin`, `);`, `end entity …;`).
    pub fn row_stops(&self, ri: usize) -> bool {
        if !self.blocks {
            return true;
        }
        !matches!(self.rows.get(ri).map(|r| r.kind), Some(RowKind::Open(_) | RowKind::Close(_) | RowKind::Footer))
    }

    pub(super) fn next_field(&mut self, wrap: bool) -> bool {
        let n = self.nfields(self.cur.row);
        if self.cur.field + 1 < n {
            self.cur.field += 1;
            self.cur.ch = usize::MAX;
            self.clamp();
            return true;
        }
        if !wrap {
            return false;
        }
        for ri in self.cur.row + 1..self.rows.len() {
            if self.nfields(ri) > 0 {
                self.cur.row = ri;
                self.cur.field = 0;
                self.cur.ch = usize::MAX;
                self.clamp();
                return true;
            }
        }
        false
    }

    pub(super) fn prev_field(&mut self, wrap: bool) -> bool {
        if self.cur.field > 0 {
            self.cur.field -= 1;
            self.cur.ch = usize::MAX;
            self.clamp();
            return true;
        }
        if !wrap {
            return false;
        }
        for ri in (0..self.cur.row).rev() {
            let n = self.nfields(ri);
            if n > 0 {
                self.cur.row = ri;
                self.cur.field = n - 1;
                self.cur.ch = usize::MAX;
                self.clamp();
                return true;
            }
        }
        false
    }

    pub(super) fn move_to_field_row(&mut self, d: isize) {
        if self.move_in_field(d) == 0 {
            return;
        }
        let mut ri = self.cur.row as isize;
        loop {
            ri += d;
            if ri < 0 || ri >= self.rows.len() as isize {
                return;
            }
            if self.nfields(ri as usize) > 0 {
                self.cur.row = ri as usize;
                self.cur.ch = usize::MAX;
                self.clamp();
                return;
            }
        }
    }

    pub(super) fn jump_diag(&mut self, fwd: bool) {
        let n = self.rows.len();
        for k in 1..=n {
            let ri = if fwd { (self.cur.row + k) % n } else { (self.cur.row + n - k) % n };
            if let Some(v) = self.row_diags(ri) {
                let f = v[0].1;
                let msg = self.diags.get(v[0].0).map(|d| d.msg.clone());
                self.cur.row = ri;
                if let Some(f) = f {
                    self.cur.field = f;
                }
                if let Some(m) = msg {
                    self.info(m);
                }
                return;
            }
        }
        self.info("no diagnostics");
    }

    pub(super) fn hover(&mut self) {
        if let Some(v) = self.row_diags(self.cur.row) {
            let m: Vec<String> = v.iter().filter_map(|(i, _)| self.diags.get(*i)).map(|d| d.msg.clone()).collect();
            let m = m.join(" | ");
            self.info(m);
            return;
        }
        // a name: its declaration, from vhdl_lang
        if self.doc.lang == crate::lang::Lang::Vhdl && self.word_under_cursor().is_some() {
            self.lsp_request(crate::analysis::LspKind::Hover);
            return;
        }
        let ri = self.cur.row;
        let text = match (self.cur_tpl(), self.field_def(ri, self.cur.field)) {
            (Some(t), Some(fd)) => {
                let kind = match &fd.kind {
                    FieldKind::Ident => "identifier".to_string(),
                    FieldKind::Type => "subtype".to_string(),
                    FieldKind::Expr => "expression".to_string(),
                    FieldKind::Choice(o) => format!("one of {}", o.join(" | ")),
                    FieldKind::Name => "name (suggested while typing)".to_string(),
                    FieldKind::Text => "free text".to_string(),
                };
                let opt = if fd.optional { " (optional)" } else { "" };
                format!("{} › {}: {}{}", t.title, fd.name, kind, opt)
            }
            _ => format!(
                "raw row in {} region · keywords: {}",
                self.cur_ctx().name(),
                template::triggers_in(self.cur_ctx()).join(" ")
            ),
        };
        self.info(text);
    }

    pub(super) fn fold(&mut self, set: Option<bool>) {
        let Some(row) = self.row().cloned() else { return };
        let target = if self.doc.node(&row.path).has_bodies() {
            row.path.clone()
        } else if row.path.len() > 1 {
            row.path[..row.path.len() - 1].to_vec()
        } else {
            return;
        };
        let n = self.doc.node_mut(&target);
        n.folded = set.unwrap_or(!n.folded);
        self.refresh();
        self.focus(&target, RowKind::Header, 0, 0);
    }

    pub(super) fn fold_all(&mut self, folded: bool) {
        fn go(l: &mut [Node], folded: bool, depth: usize) {
            for n in l {
                if n.has_bodies() && depth > 0 {
                    n.folded = folded;
                }
                if let NodeKind::Block(b) = &mut n.kind {
                    for c in &mut b.bodies {
                        go(c, folded, depth + 1);
                    }
                }
            }
        }
        go(&mut self.doc.root, folded, 0);
        self.refresh();
    }
}
