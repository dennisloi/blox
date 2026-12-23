//! Buffers and windows, as in neovim / LazyVim.
//!
//! The App's document fields are the *live* state of the active buffer;
//! the other buffers are parked in `bufs` and swapped in on switch. Windows
//! form a split tree; each shows a buffer with its own cursor and scroll.

use super::{App, Cursor, Mode, Snapshot};
use crate::analysis::Diag;
use crate::compile::Compiled;
use crate::doc::{Doc, Row, RowKind};
use std::collections::HashMap;
use std::path::PathBuf;

/// A buffer that is not the active one.
#[derive(Default)]
pub struct BufState {
    pub doc: Doc,
    pub rows: Vec<Row>,
    pub compiled: Compiled,
    pub cur: Cursor,
    pub(super) undo: Vec<Snapshot>,
    pub(super) redo: Vec<Snapshot>,
    pub file: Option<PathBuf>,
    pub(super) format: crate::vhdfile::Format,
    pub dirty: bool,
    pub diags: Vec<Diag>,
    pub diag_at: HashMap<(u64, RowKind, usize), Vec<(usize, Option<usize>)>>,
    pub(super) lang_diags: Vec<Diag>,
    pub(super) gen: u64,
    pub scroll: usize,
    pub out_scroll: usize,
    pub(super) lossy: bool,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Win {
    pub buf: usize,
    pub cur: Cursor,
    pub scroll: usize,
}

#[derive(Clone, Debug)]
pub enum Layout {
    Leaf(usize),
    /// `vertical`: side by side (`:vsplit`), else stacked (`:split`).
    Split { vertical: bool, kids: Vec<Layout> },
}

impl Layout {
    /// The window that identifies a subtree (its size weight is kept under it).
    pub fn first_leaf(&self) -> usize {
        match self {
            Layout::Leaf(w) => *w,
            Layout::Split { kids, .. } => kids.first().map(|k| k.first_leaf()).unwrap_or(0),
        }
    }

    fn contains(&self, w: usize) -> bool {
        let mut v = Vec::new();
        self.leaves(&mut v);
        v.contains(&w)
    }

    /// The innermost split of the given orientation holding window `w`:
    /// (the keys of its kids, the index of the kid holding `w`).
    pub fn split_of(&self, w: usize, vertical: bool) -> Option<(Vec<usize>, usize)> {
        let Layout::Split { vertical: v, kids } = self else { return None };
        let i = kids.iter().position(|k| k.contains(w))?;
        if let Some(inner) = kids[i].split_of(w, vertical) {
            return Some(inner);
        }
        (*v == vertical).then(|| (kids.iter().map(|k| k.first_leaf()).collect(), i))
    }

    fn leaves(&self, out: &mut Vec<usize>) {
        match self {
            Layout::Leaf(w) => out.push(*w),
            Layout::Split { kids, .. } => kids.iter().for_each(|k| k.leaves(out)),
        }
    }

    /// Insert `new` next to `at`.
    fn split(&mut self, at: usize, new: usize, vertical: bool) -> bool {
        match self {
            Layout::Leaf(w) if *w == at => {
                *self = Layout::Split { vertical, kids: vec![Layout::Leaf(at), Layout::Leaf(new)] };
                true
            }
            Layout::Leaf(_) => false,
            Layout::Split { vertical: v, kids } => {
                if let Some(i) = kids.iter().position(|k| matches!(k, Layout::Leaf(w) if *w == at)) {
                    if *v == vertical {
                        kids.insert(i + 1, Layout::Leaf(new));
                        return true;
                    }
                }
                kids.iter_mut().any(|k| k.split(at, new, vertical))
            }
        }
    }

    /// Remove window `w`; collapse splits left with one child.
    fn remove(&mut self, w: usize) {
        if let Layout::Split { kids, .. } = self {
            kids.retain(|k| !matches!(k, Layout::Leaf(x) if *x == w));
            for k in kids.iter_mut() {
                k.remove(w);
            }
            if kids.len() == 1 {
                *self = kids.pop().expect("one child");
            }
        }
    }
}

/// What one window shows (for drawing).
pub struct View<'a> {
    pub doc: &'a Doc,
    pub rows: &'a [Row],
    pub compiled: &'a Compiled,
    pub diags: &'a [Diag],
    pub diag_at: &'a HashMap<(u64, RowKind, usize), Vec<(usize, Option<usize>)>>,
    pub cur: Cursor,
    pub scroll: usize,
    pub focused: bool,
    pub file: Option<&'a PathBuf>,
    pub dirty: bool,
}

impl View<'_> {
    pub fn row_diags(&self, ri: usize) -> Option<&Vec<(usize, Option<usize>)>> {
        let r = self.rows.get(ri)?;
        self.diag_at.get(&(r.id, r.kind, r.sub))
    }
}

pub fn buf_name(file: Option<&PathBuf>) -> String {
    file.and_then(|f| f.file_name()).map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| "[no name]".into())
}

impl App {
    /// The analyzer's virtual path for a buffer (stable across renames).
    pub(super) fn vpath(id: usize) -> PathBuf {
        PathBuf::from(format!("/blox/buf{id}.vhd"))
    }

    pub(super) fn take_live(&mut self) -> BufState {
        BufState {
            doc: std::mem::take(&mut self.doc),
            rows: std::mem::take(&mut self.rows),
            compiled: std::mem::take(&mut self.compiled),
            cur: self.cur,
            undo: std::mem::take(&mut self.undo),
            redo: std::mem::take(&mut self.redo),
            file: self.file.take(),
            format: self.format,
            dirty: self.dirty,
            diags: std::mem::take(&mut self.diags),
            diag_at: std::mem::take(&mut self.diag_at),
            lang_diags: std::mem::take(&mut self.lang_diags),
            gen: self.gen,
            scroll: self.scroll,
            out_scroll: self.out_scroll,
            lossy: self.lossy,
        }
    }

    pub(super) fn put_live(&mut self, b: BufState) {
        self.doc = b.doc;
        self.rows = b.rows;
        self.compiled = b.compiled;
        self.cur = b.cur;
        self.undo = b.undo;
        self.redo = b.redo;
        self.file = b.file;
        self.format = b.format;
        self.dirty = b.dirty;
        self.diags = b.diags;
        self.diag_at = b.diag_at;
        self.lang_diags = b.lang_diags;
        self.gen = b.gen;
        self.scroll = b.scroll;
        self.out_scroll = b.out_scroll;
        self.lossy = b.lossy;
        self.last_edit = None;
        self.vsg_diags.clear();
        self.vsg_items.clear();
        // transient state belongs to the buffer that was left
        self.leave_modes();
        // a plain text buffer has the character cursor on
        self.textmode = self.doc.plain;
    }

    /// Make buffer `b` the live one (doesn't touch windows).
    pub(crate) fn activate(&mut self, b: usize) {
        if b == self.active || self.bufs.get(b).map(|s| s.is_none()).unwrap_or(true) {
            return;
        }
        // leaving a modified buffer: write it now
        if self.may_autosave() {
            self.autosave_now();
        }
        // leaving a file of the project (vhdl_ls.toml ...) after a change:
        // the analysis follows
        let left_project_file = !self.dirty && std::mem::take(&mut self.project_file_saved);
        let live = self.take_live();
        self.bufs[self.active] = Some(live);
        let nb = self.bufs[b].take().expect("parked buffer");
        self.alt = Some(self.active);
        self.active = b;
        self.put_live(nb);
        if left_project_file {
            self.restart_lsp();
        }
        self.refresh();
    }

    /// Show buffer `b` in the current window.
    pub(crate) fn switch_buffer(&mut self, b: usize) {
        self.show_editor();
        if b == self.active {
            return;
        }
        self.activate(b);
        if let Some(w) = self.wins.get_mut(self.win).and_then(|w| w.as_mut()) {
            w.buf = b;
        }
        let name = buf_name(self.file.as_ref());
        self.info(format!("\"{name}\" {}L", self.compiled.lines.len()));
    }

    fn sync_win(&mut self) {
        let (b, cur, scroll) = (self.active, self.cur, self.scroll);
        if let Some(w) = self.wins.get_mut(self.win).and_then(|w| w.as_mut()) {
            *w = Win { buf: b, cur, scroll };
        }
    }

    pub(crate) fn focus_win(&mut self, w: usize) {
        if w == self.win || self.wins.get(w).map(|x| x.is_none()).unwrap_or(true) {
            return;
        }
        if self.mode == Mode::Insert {
            self.leave_field();
            self.stop_insert();
        }
        self.sync_win();
        let target = self.wins[w].expect("window");
        self.activate(target.buf);
        self.win = w;
        self.cur = target.cur;
        self.scroll = target.scroll;
        self.mode = Mode::Normal;
        self.clamp();
    }

    /// `:e file`: switch to it if open, else open it in a new buffer.
    pub(crate) fn open_file(&mut self, name: &str) {
        let want = super::files::vhd_path(PathBuf::from(name));
        let canon = |p: &PathBuf| std::fs::canonicalize(p).unwrap_or_else(|_| p.clone());
        let found = (0..self.bufs.len()).find(|&i| {
            let f = if i == self.active { self.file.as_ref() } else { self.bufs[i].as_ref().and_then(|b| b.file.as_ref()) };
            f.map(|f| canon(f) == canon(&want)).unwrap_or(false)
        });
        if let Some(i) = found {
            self.switch_buffer(i);
            return;
        }
        // read first: what cannot be read opens nothing
        let read = match super::files::read_doc(&want, false) {
            Ok(d) => Some(d),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
            Err(e) => return self.error(format!("{}: {e}", want.display())),
        };
        self.new_buffer();
        self.show_file(want, read);
        self.refresh();
    }

    /// A new, empty buffer, made live in the current window.
    pub(crate) fn new_buffer(&mut self) -> usize {
        self.show_editor();
        let id = self.bufs.len();
        self.bufs.push(Some(BufState::default()));
        self.buf_order.push(id);
        self.activate(id);
        if let Some(w) = self.wins.get_mut(self.win).and_then(|w| w.as_mut()) {
            w.buf = id;
        }
        id
    }

    pub(crate) fn buffer_ids(&self) -> Vec<usize> {
        self.buf_order.clone()
    }

    pub(crate) fn buffer_file(&self, id: usize) -> Option<&PathBuf> {
        if id == self.active {
            self.file.as_ref()
        } else {
            self.bufs.get(id)?.as_ref()?.file.as_ref()
        }
    }

    pub(crate) fn buffer_dirty(&self, id: usize) -> bool {
        if id == self.active {
            self.dirty
        } else {
            self.bufs.get(id).and_then(|b| b.as_ref()).map(|b| b.dirty).unwrap_or(false)
        }
    }

    pub(crate) fn cycle_buffer(&mut self, d: isize) {
        let order = &self.buf_order;
        let Some(i) = order.iter().position(|&b| b == self.active) else { return };
        let n = order.len() as isize;
        let j = (i as isize + d).rem_euclid(n) as usize;
        let b = order[j];
        self.switch_buffer(b);
    }

    pub(crate) fn alternate_buffer(&mut self) {
        match self.alt.filter(|a| self.buf_order.contains(a)) {
            Some(a) => self.switch_buffer(a),
            None => self.info("no alternate buffer"),
        }
    }

    /// `:bd`: close the buffer; its windows show another one.
    pub(crate) fn delete_buffer(&mut self, force: bool) {
        if self.dirty && !force {
            self.error("unsaved changes (:bd! to discard)");
            return;
        }
        // dropped: not written on the way out either
        self.dirty = false;
        if let Some(c) = self.file.as_ref().map(|f| crate::workspace::canon(f)) {
            self.disk.conflict.remove(&c);
        }
        let gone = self.active;
        // tell vhdl_lang the file is what is on disk again
        self.release_path(gone);
        self.buf_order.retain(|&b| b != gone);
        if self.buf_order.is_empty() {
            // the last one: an empty buffer takes its place
            self.bufs.push(Some(BufState::default()));
            let id = self.bufs.len() - 1;
            self.buf_order.push(id);
        }
        let next = self.alt.filter(|a| self.buf_order.contains(a)).unwrap_or(self.buf_order[0]);
        self.activate(next);
        self.bufs[gone] = None;
        for w in self.wins.iter_mut().flatten() {
            if w.buf == gone {
                *w = Win { buf: next, cur: Cursor::default(), scroll: 0 };
            }
        }
        self.sync_win();
        self.alt = None;
        self.info(format!("buffer closed · {} open", self.buf_order.len()));
    }

    /// `␣bo`: close every other (saved) buffer.
    pub(crate) fn delete_other_buffers(&mut self) {
        let keep = self.active;
        let mut kept_dirty = 0;
        for b in self.buf_order.clone() {
            if b == keep {
                continue;
            }
            if self.bufs[b].as_ref().map(|s| s.dirty).unwrap_or(false) {
                kept_dirty += 1;
                continue;
            }
            self.release_path(b);
            self.bufs[b] = None;
            self.buf_order.retain(|&x| x != b);
            for w in self.wins.iter_mut().flatten() {
                if w.buf == b {
                    *w = Win { buf: keep, cur: self.cur, scroll: self.scroll };
                }
            }
        }
        self.info(if kept_dirty > 0 { format!("kept {kept_dirty} modified buffers") } else { "other buffers closed".into() });
    }

    pub(crate) fn any_dirty(&self) -> bool {
        self.dirty || self.bufs.iter().flatten().any(|b| b.dirty)
    }

    // ------------------------------------------------------------ windows

    pub(crate) fn split(&mut self, vertical: bool) {
        self.sync_win();
        let id = self.wins.len();
        self.wins.push(Some(Win { buf: self.active, cur: self.cur, scroll: self.scroll }));
        let at = self.win;
        if !self.layout.split(at, id, vertical) {
            self.layout = Layout::Split { vertical, kids: vec![self.layout.clone(), Layout::Leaf(id)] };
        }
        self.win = id;
    }

    pub(crate) fn window_ids(&self) -> Vec<usize> {
        let mut v = Vec::new();
        self.layout.leaves(&mut v);
        v
    }

    /// `:q` / `␣wd`: close the window (the last one quits).
    pub(crate) fn close_window(&mut self) -> bool {
        let wins = self.window_ids();
        if wins.len() <= 1 {
            return false;
        }
        let gone = self.win;
        self.sync_win();
        let i = wins.iter().position(|&w| w == gone).unwrap_or(0);
        let next = if i > 0 { wins[i - 1] } else { wins[1] };
        self.layout.remove(gone);
        self.focus_win(next);
        self.wins[gone] = None;
        true
    }

    pub(crate) fn only_window(&mut self) {
        self.sync_win();
        for w in self.window_ids() {
            if w != self.win {
                self.wins[w] = None;
            }
        }
        self.layout = Layout::Leaf(self.win);
    }

    pub(crate) fn next_window(&mut self) {
        let wins = self.window_ids();
        if let Some(i) = wins.iter().position(|&w| w == self.win) {
            self.focus_win(wins[(i + 1) % wins.len()]);
        }
    }

    /// Ctrl-h / j / k / l: the window (or the explorer) in that direction,
    /// from the geometry of the last frame.
    pub(crate) fn window_dir(&mut self, dx: i32, dy: i32) {
        let rects = self.click.wins.clone();
        let Some(&(_, me)) = rects.iter().find(|(w, _)| *w == self.win) else { return };
        let (cx, cy) = (me.x as i32 + me.width as i32 / 2, me.y as i32 + me.height as i32 / 2);
        let best = rects
            .iter()
            .filter(|(w, _)| *w != self.win)
            .filter(|(_, r)| {
                let (x, y) = (r.x as i32 + r.width as i32 / 2, r.y as i32 + r.height as i32 / 2);
                (dx < 0 && x < cx && r.x + r.width <= me.x) || (dx > 0 && x > cx && r.x >= me.x + me.width) || (dy < 0 && y < cy && r.y + r.height <= me.y) || (dy > 0 && y > cy && r.y >= me.y + me.height)
            })
            .min_by_key(|(_, r)| {
                let (x, y) = (r.x as i32 + r.width as i32 / 2, r.y as i32 + r.height as i32 / 2);
                (x - cx).abs() + (y - cy).abs()
            })
            .map(|(w, _)| *w);
        match best {
            Some(w) => self.focus_win(w),
            None if dx < 0 && self.explorer.visible => self.explorer.focused = true,
            None if dy > 0 && self.log.visible => self.focus_log(),
            None => {}
        }
    }

    /// Everything needed to draw window `w`.
    pub fn view(&self, w: usize) -> Option<View<'_>> {
        let win = (*self.wins.get(w)?)?;
        let focused = w == self.win;
        if win.buf == self.active {
            let (cur, scroll) = if focused { (self.cur, self.scroll) } else { (win.cur, win.scroll) };
            return Some(View {
                doc: &self.doc,
                rows: &self.rows,
                compiled: &self.compiled,
                diags: &self.diags,
                diag_at: &self.diag_at,
                cur,
                scroll,
                focused,
                file: self.file.as_ref(),
                dirty: self.dirty,
            });
        }
        let b = self.bufs.get(win.buf)?.as_ref()?;
        Some(View {
            doc: &b.doc,
            rows: &b.rows,
            compiled: &b.compiled,
            diags: &b.diags,
            diag_at: &b.diag_at,
            cur: win.cur,
            scroll: win.scroll,
            focused: false,
            file: b.file.as_ref(),
            dirty: b.dirty,
        })
    }

    pub fn set_win_scroll(&mut self, w: usize, scroll: usize) {
        if w == self.win {
            self.scroll = scroll;
        } else if let Some(Some(x)) = self.wins.get_mut(w) {
            x.scroll = scroll;
        }
    }

    /// Diagnostics for a parked buffer arrived.
    pub(super) fn parked_diags(&mut self, id: usize, gen: u64, diags: Vec<Diag>) {
        let Some(Some(b)) = self.bufs.get_mut(id) else { return };
        if b.gen != gen {
            return;
        }
        b.lang_diags = diags.clone();
        b.diags = diags;
        b.diag_at = super::diags::compute_diag_at(&b.compiled, &b.diags);
    }
}

impl App {
    /// The analyzer's path for a buffer: its file (so the project's copy of
    /// that file is replaced, not duplicated), else a virtual one.
    pub(super) fn analysis_path(&self, id: usize) -> PathBuf {
        match self.buffer_file(id) {
            Some(f) => crate::workspace::canon(f),
            None => Self::vpath(id),
        }
    }

    /// The buffer whose analysis path is `p`.
    pub(super) fn buffer_for_path(&self, p: &std::path::Path) -> Option<usize> {
        self.buf_order.iter().copied().find(|&b| self.sent_path.get(&b).map(|x| x == p).unwrap_or(false))
    }

    /// Before sending buffer `id` under `path`: release what it used before.
    pub(super) fn claim_path(&mut self, id: usize, path: &std::path::Path) {
        if let Some(old) = self.sent_path.get(&id).cloned() {
            if old != path {
                self.analyzer.send(crate::analysis::Req::Revert { path: old.clone() });
                self.ws.drop_live(&old);
            }
        }
        self.sent_path.insert(id, path.to_path_buf());
    }

    /// Buffer `id` is gone: its file is what is on disk again.
    pub(super) fn release_path(&mut self, id: usize) {
        if let Some(old) = self.sent_path.remove(&id) {
            self.analyzer.send(crate::analysis::Req::Revert { path: old.clone() });
            self.ws.drop_live(&old);
        }
    }

    /// The current text of a file: its buffer's if open, else from disk.
    pub(crate) fn text_of_file(&self, f: &std::path::Path) -> Option<String> {
        let c = crate::workspace::canon(f);
        for id in self.buffer_ids() {
            if self.buffer_file(id).map(|x| crate::workspace::canon(x) == c).unwrap_or(false) {
                return Some(if id == self.active { self.compiled.text.clone() } else { self.bufs[id].as_ref()?.compiled.text.clone() });
            }
        }
        crate::vhdfile::text(f)
    }

    /// LPF / LDC checks of the live buffer (cheap: done on every change).
    pub(super) fn check_constraints(&mut self) {
        let lang = self.doc.lang;
        let other = self.ws.companion(lang).and_then(|o| self.text_of_file(&o));
        let top = self.ws.top_or_guess();
        let pkg = self.ws.pkg.clone();
        let text = self.compiled.text.clone();
        let idx = self.ws.index();
        let env = crate::cstcheck::Env { index: idx, top: top.as_deref(), pkg: pkg.as_ref(), other: other.as_deref() };
        self.lang_diags = crate::cstcheck::check(&text, lang, &env);
        self.merge_diags();
    }
}

impl App {
    /// A file changed on disk behind the editor: reload its buffer, if open
    /// and unmodified.
    pub(crate) fn reload_open_file(&mut self, f: &std::path::Path) {
        let c = crate::workspace::canon(f);
        for id in self.buffer_ids() {
            if self.buffer_file(id).map(|x| crate::workspace::canon(x) == c).unwrap_or(false) {
                if self.buffer_dirty(id) {
                    self.error(format!("{} changed on disk and in its buffer: :e! to reload", f.display()));
                    return;
                }
                let plain = if id == self.active { self.doc.plain } else { self.bufs[id].as_ref().is_some_and(|b| b.doc.plain) };
                let d = match super::files::read_doc(&c, plain) {
                    Ok(d) => d,
                    Err(e) => return self.error(format!("{}: {e}", f.display())),
                };
                if id == self.active {
                    let (cur, scroll, name) = (self.cur, self.scroll, self.file.clone().unwrap_or(c.clone()));
                    self.show_file(name, Some(d));
                    self.refresh();
                    self.cur = cur;
                    self.scroll = scroll;
                    self.clamp();
                } else if let Some(Some(b)) = self.bufs.get_mut(id) {
                    b.compiled = crate::compile::compile(&d.doc);
                    b.rows = crate::doc::flatten(&d.doc);
                    b.doc = d.doc;
                    b.format = d.format;
                    b.lossy = d.lossy.is_some();
                    // steps of the text before it: an undo would bring that back
                    b.undo.clear();
                    b.redo.clear();
                    b.cur.row = b.cur.row.min(b.rows.len().saturating_sub(1));
                    self.note_disk(&c);
                }
            }
        }
    }
}
