//! `/` incremental search over the editor rows, `n` / `N`.

use super::line::LineKey;
use super::{App, Cursor, Mode};
use crate::doc::{NodeKind, RowKind};
use crate::template::{self, Seg};
use ratatui::crossterm::event::KeyEvent;

impl App {
    pub(super) fn start_search(&mut self) {
        self.mode = Mode::Search;
        self.search.clear();
        self.search_origin = self.cur;
        // `*` looks for whole words, what is typed for any text
        self.search_word_before = std::mem::take(&mut self.search_word);
    }

    /// Out of `/` with nothing looked for: everything as before it.
    fn cancel_search(&mut self) {
        self.mode = Mode::Normal;
        self.cur = self.search_origin;
        self.search.clear();
        self.search_word = self.search_word_before;
    }

    pub(super) fn search_key(&mut self, k: KeyEvent) {
        match self.search.key(k) {
            LineKey::Esc | LineKey::Empty => self.cancel_search(),
            LineKey::Enter if self.search.is_empty() => {
                // `/<Enter>` repeats the last search
                self.cancel_search();
                self.search_next(true);
            }
            LineKey::Enter => {
                self.mode = Mode::Normal;
                self.last_search = self.search.take();
                self.hlsearch = true;
                if self.find_from(self.search_origin, &self.last_search.clone(), true).is_none() {
                    self.error(format!("pattern not found: {}", self.last_search));
                }
            }
            LineKey::Changed => self.incsearch(),
            LineKey::Moved | LineKey::Other => {}
        }
    }

    pub(super) fn incsearch(&mut self) {
        let pat = self.search.to_string();
        if self.find_from(self.search_origin, &pat, true).is_none() {
            self.cur = self.search_origin;
        }
    }

    pub(super) fn search_next(&mut self, fwd: bool) {
        if self.last_search.is_empty() {
            self.info("no previous search");
            return;
        }
        self.hlsearch = true;
        let pat = self.last_search.clone();
        let from = self.cur;
        match self.find_from(from, &pat, fwd) {
            Some(wrapped) if wrapped => self.info(if fwd { "search hit BOTTOM, continuing at TOP" } else { "search hit TOP, continuing at BOTTOM" }),
            Some(_) => self.info(format!("/{pat}")),
            None => self.error(format!("pattern not found: {pat}")),
        }
    }

    /// Move to the next match after `from` (exclusive). Returns whether the
    /// search wrapped, or None when nothing matches.
    fn find_from(&mut self, from: Cursor, pat: &str, fwd: bool) -> Option<bool> {
        let n = self.rows.len();
        if n == 0 || pat.is_empty() {
            return None;
        }
        let pat = pat.to_ascii_lowercase();
        // the rest of the starting row first (fields after / before the cursor)
        if let Some(fields) = self.row_matches(from.row, &pat) {
            let f = if fwd { fields.into_iter().find(|&f| f > from.field) } else { fields.into_iter().rev().find(|&f| f < from.field) };
            if let Some(f) = f {
                self.cur.row = from.row;
                self.cur.field = f;
                return Some(false);
            }
        }
        for k in 1..=n {
            let ri = if fwd { (from.row + k) % n } else { (from.row + n - k) % n };
            if let Some(fields) = self.row_matches(ri, &pat) {
                let f = if fwd { fields[0] } else { *fields.last().unwrap_or(&0) };
                self.cur.row = ri;
                self.cur.field = f;
                self.clamp();
                let wrapped = if fwd { ri <= from.row } else { ri >= from.row };
                return Some(wrapped);
            }
        }
        None
    }

    /// Fields of row `ri` that contain `pat` (lower case). A match in the
    /// literal text of a row (a keyword) counts as field 0.
    fn row_matches(&self, ri: usize, pat: &str) -> Option<Vec<usize>> {
        let r = self.rows.get(ri)?;
        let node = self.doc.node(&r.path);
        let word = self.search_word;
        let hit = |s: &str| if word { has_word(s, pat) } else { s.to_ascii_lowercase().contains(pat) };
        let t = node.tpl();
        let fields: &[String] = match &node.kind {
            NodeKind::Block(b) => &b.fields,
            NodeKind::Raw(_) => &[],
        };
        match r.kind {
            RowKind::Header => match &node.kind {
                NodeKind::Raw(s) => hit(s).then(|| vec![0]),
                NodeKind::Block(b) => {
                    let mut v: Vec<usize> = b.fields.iter().enumerate().filter(|(_, f)| hit(f)).map(|(i, _)| i).collect();
                    if v.is_empty() {
                        let lits: String = t?
                            .header
                            .iter()
                            .filter_map(|s| match s {
                                Seg::Lit(l) => Some(*l),
                                _ => None,
                            })
                            .collect();
                        if hit(&lits) {
                            v.push(0);
                        }
                    }
                    (!v.is_empty()).then_some(v)
                }
            },
            RowKind::Open(b) | RowKind::Close(b) => {
                let bd = &t?.bodies[b];
                let text = if matches!(r.kind, RowKind::Open(_)) { bd.open } else { bd.close };
                let line = text.split('\n').nth(r.sub).unwrap_or("");
                hit(&template::subst(line, fields, &|_| String::new())).then(|| vec![0])
            }
            RowKind::Footer => {
                let lits: String = t?
                    .footer
                    .iter()
                    .filter_map(|s| match s {
                        Seg::Lit(l) => Some(*l),
                        _ => None,
                    })
                    .collect();
                hit(&lits).then(|| vec![0])
            }
            RowKind::Ghost(_) => None,
        }
    }

    /// The identifier under the cursor (normal mode): what `*` searches and
    /// what is highlighted everywhere it appears.
    pub fn word_under_cursor(&self) -> Option<String> {
        if !matches!(self.mode, Mode::Normal) {
            return None;
        }
        let text = self.field_text(self.cur.row, self.cur.field)?;
        let cs: Vec<char> = text.chars().collect();
        if cs.is_empty() {
            return None;
        }
        let is_w = |c: &char| c.is_alphanumeric() || *c == '_';
        let mut at = self.cur.ch.min(cs.len() - 1);
        // on a non-word char: the next word, as vim's `*` does
        while at < cs.len() && !is_w(&cs[at]) {
            at += 1;
        }
        if at >= cs.len() {
            return None;
        }
        let s = (0..=at).rev().take_while(|&i| is_w(&cs[i])).last().unwrap_or(at);
        let e = (at..cs.len()).take_while(|&i| is_w(&cs[i])).last().unwrap_or(at);
        let w: String = cs[s..=e].iter().collect();
        let ok = w.chars().next().map(|c| c.is_alphabetic()).unwrap_or(false) && !crate::highlight::is_keyword(&w);
        ok.then_some(w)
    }

    /// `*` / `#`: the next / previous occurrence of the word under the cursor.
    pub(super) fn search_word_under_cursor(&mut self, fwd: bool) {
        let Some(w) = self.word_under_cursor() else {
            self.error("no identifier under the cursor");
            return;
        };
        self.last_search = w.clone();
        self.search_word = true;
        self.hlsearch = true;
        let from = self.cur;
        match self.find_from(from, &w, fwd) {
            Some(true) => self.info(format!("{}\\<{w}\\> (wrapped)", if fwd { "/" } else { "?" })),
            Some(false) => self.info(format!("{}\\<{w}\\>", if fwd { "/" } else { "?" })),
            None => self.error(format!("pattern not found: {w}")),
        }
    }

    /// Pattern to highlight in the editor, if any.
    pub fn highlight_pattern(&self) -> Option<String> {
        if self.mode == Mode::Search && !self.search.is_empty() {
            return Some(self.search.to_ascii_lowercase());
        }
        (self.hlsearch && !self.last_search.is_empty()).then(|| self.last_search.to_ascii_lowercase())
    }
}

/// `pat` (lower case) as a whole identifier in `s`.
pub fn has_word(s: &str, pat: &str) -> bool {
    s.split(|c: char| !(c.is_alphanumeric() || c == '_')).any(|w| w.eq_ignore_ascii_case(pat))
}
