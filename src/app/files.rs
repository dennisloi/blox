//! Reading and writing the buffers' files: open, `:w`, `:wa`, autosave.

use super::{bufwin, disk, picker, App, Cursor, Mode};
use crate::doc::{Doc, Node};
use crate::lang::Lang;
use crate::vhdfile::Format;
use std::path::{Path, PathBuf};

/// A file as a document.
pub(super) struct FileDoc {
    pub doc: Doc,
    pub format: Format,
    pub text: String,
    /// why saving would change the file (it is not autosaved then)
    pub lossy: Option<String>,
}

/// `text` as a document: its lines (`plain`), or the blocks of its language
/// and, when writing them would not give the text back, why.
pub(super) fn doc_of(text: &str, lang: Lang, plain: bool) -> (Doc, Option<String>) {
    if plain {
        let mut root: Vec<Node> = text.split('\n').map(|l| Node::raw(l.strip_suffix('\r').unwrap_or(l))).collect();
        // the newline that ends the file is not a line of its own
        if text.ends_with('\n') {
            root.pop();
        }
        if root.is_empty() {
            root.push(Node::raw(""));
        }
        return (Doc { root, lang, plain }, None);
    }
    if lang == Lang::Vhdl {
        // the same check as `blox --check`
        let parser = vhdl_lang::VHDLParser::new(vhdl_lang::VHDLStandard::VHDL2008);
        let o = crate::check::check_text(&parser, text);
        return (Doc { root: crate::import::import(text), ..Default::default() }, (!o.ok).then_some(o.why));
    }
    (Doc { root: crate::constraints::import(text, lang), lang, plain }, crate::constraints::check_text(text, lang).err())
}

/// The file as a document: every way to open or reload one goes here.
pub(super) fn read_doc(path: &Path, plain: bool) -> std::io::Result<FileDoc> {
    let (text, format) = crate::vhdfile::read(path)?;
    let (doc, lossy) = doc_of(&text, Lang::of_path(path), plain);
    let lossy = lossy.or_else(|| format.mixed.then(|| "it mixes LF and CRLF line ends".to_string()));
    Ok(FileDoc { doc, format, text, lossy })
}

impl App {
    /// The live buffer may be written without being asked to: not one that
    /// saving would change, not over a version changed on disk, and not a
    /// file that was deleted.
    pub(super) fn may_autosave(&self) -> bool {
        let Some(f) = &self.file else { return false };
        let c = crate::workspace::canon(f);
        self.autosave && self.dirty && !self.lossy && !self.disk.conflict.contains(&c) && !self.disk.deleted(&c)
    }

    pub(super) fn autosave_due(&self) -> bool {
        self.dirty
            && !matches!(self.mode, Mode::Insert | Mode::Command | Mode::Search)
            && self.last_edit.map(|t| t.elapsed().as_millis() > 900).unwrap_or(false)
            && self.may_autosave()
    }

    /// Write the live buffer without disturbing the message line.
    pub(crate) fn autosave_now(&mut self) {
        let keep = self.msg.clone();
        let fix = std::mem::replace(&mut self.vsg_fix, false);
        let ok = self.save(None);
        self.vsg_fix = fix;
        if ok {
            self.msg = keep;
        }
        self.last_edit = None;
    }

    /// `:w name`: `name` is this buffer's file from now on. Not over
    /// another file unless `force`d (`:w!`), nor over one that is open.
    pub(super) fn save_as(&mut self, name: Option<&str>, force: bool) -> bool {
        let Some(path) = name.map(|n| vhd_path(PathBuf::from(n))).or_else(|| self.file.clone()) else {
            self.error("no file name (:w <name>.vhd)");
            return false;
        };
        let c = crate::workspace::canon(&path);
        let same = |f: Option<&PathBuf>| f.is_some_and(|f| crate::workspace::canon(f) == c);
        if !same(self.file.as_ref()) {
            if let Some(b) = self.buffer_ids().into_iter().find(|&b| same(self.buffer_file(b))) {
                self.error(format!("{} is open in another buffer ({})", path.display(), bufwin::buf_name(self.buffer_file(b))));
                return false;
            }
            if path.exists() && !force {
                self.error(format!("{} exists already: not written · :w! {} writes over it", path.display(), path.display()));
                return false;
            }
        }
        if force {
            self.note_disk(&path);
        }
        self.save(Some(&path.display().to_string()))
    }

    pub(super) fn save(&mut self, arg: Option<&str>) -> bool {
        let path = match arg.map(PathBuf::from).or_else(|| self.file.clone()) {
            Some(p) => vhd_path(p),
            None => {
                self.error("no file name (:w <name>.vhd)");
                return false;
            }
        };
        // changed on disk since blox read it: never written over unasked
        if self.disk_changed(&path) {
            self.disk.conflict.insert(crate::workspace::canon(&path));
            self.error(format!("{} changed on disk since it was read: not written · :w! writes yours over it · :e! loads the disk's", path.display()));
            return false;
        }
        match crate::vhdfile::write(&path, &self.compiled.text, self.format) {
            Ok(f) => self.format = f,
            Err(e) => {
                self.error(format!("write {} failed: {e}", path.display()));
                return false;
            }
        }
        let mut msg = format!("\"{}\" {}L written", path.display(), self.compiled.lines.len());
        if self.vsg_fix && self.doc.lang == crate::lang::Lang::Vhdl && !self.doc.plain {
            match crate::vsg::fix_file(&path) {
                Ok(r) => msg.push_str(&format!(" · vsg --fix: {r}")),
                Err(e) => msg.push_str(&format!(" · vsg --fix failed: {e}")),
            }
        }
        self.info(msg);
        self.note_disk(&path);
        self.ws.saved(&path, &self.compiled.text);
        // project files changed (.blox/project.toml, vhdl_ls.toml...)
        let pfile = self.is_project_file(&path);
        self.project_file_saved |= pfile;
        self.file = Some(path);
        self.dirty = false;
        if pfile && self.ws.project.is_some() {
            self.reload_project();
        }
        // a list edited one element per line: back into its field
        self.list_written();
        true
    }

    /// `:wa`: every modified buffer that has a file. False: some are still
    /// not saved, the message says which.
    pub(super) fn save_all(&mut self) -> bool {
        let (n, mut not) = self.write_all();
        let nameless = self.buffer_ids().into_iter().filter(|&b| self.buffer_dirty(b) && self.buffer_file(b).is_none()).count();
        if nameless > 0 {
            not.push(format!("{nameless} without a file (:w <name> in it)"));
        }
        let what = format!("{n} buffer{} written", if n == 1 { "" } else { "s" });
        if !not.is_empty() {
            self.error(format!("{what} · not saved: {}", not.join(" · ")));
            return false;
        }
        self.info(what);
        true
    }

    /// Before a task that reads the files (build, tests): what is
    /// open is written. False, and said: a file could not be, so the task
    /// would run on something else than what the editor shows.
    pub(crate) fn save_for_task(&mut self) -> bool {
        if !self.any_dirty() {
            return true;
        }
        let (_, not) = self.write_all();
        if !not.is_empty() {
            self.error(format!("not started, a file is not saved: {}", not.join(" · ")));
        }
        not.is_empty()
    }

    /// Every modified buffer that has a file: how many were written, and
    /// why the others were not.
    fn write_all(&mut self) -> (usize, Vec<String>) {
        let mut n = 0;
        let mut not = Vec::new();
        if self.dirty && self.file.is_some() {
            if self.save(None) {
                n += 1;
            } else if let Some((why, _)) = self.msg.take() {
                not.push(why);
            }
        }
        let mut written = Vec::new();
        for b in self.bufs.iter_mut().flatten().filter(|b| b.dirty) {
            let Some(f) = &b.file else { continue };
            let c = crate::workspace::canon(f);
            let name = bufwin::buf_name(Some(f));
            if self.disk.conflict.contains(&c) || self.disk.seen.get(&c).is_some_and(|s| disk::stamp(&c).is_some_and(|now| now != *s)) {
                self.disk.conflict.insert(c);
                not.push(format!("{name} changed on disk (:w! or :e! in it)"));
                continue;
            }
            match crate::vhdfile::write(f, &b.compiled.text, b.format) {
                Ok(format) => {
                    b.format = format;
                    b.dirty = false;
                    self.ws.saved(f, &b.compiled.text);
                    if let Some(s) = disk::stamp(&c) {
                        self.disk.seen.insert(c.clone(), s);
                    }
                    written.push(c);
                }
                Err(e) => not.push(format!("{name}: {e}")),
            }
        }
        n += written.len();
        if self.ws.project.is_some() && written.iter().any(|f| self.is_project_file(f)) {
            self.reload_project();
        }
        (n, not)
    }

    // ------------------------------------------------------------- quitting

    /// Why blox must not quit now: a task that would be cut off, or changes
    /// that are not saved.
    pub(super) fn quit_blocked(&self) -> Option<String> {
        if let Some(t) = self.tasks.running() {
            return Some(format!("{} is still running: :stop ends it, :qa! quits all the same", t.name));
        }
        let names: Vec<String> = self.buffer_ids().into_iter().filter(|&b| self.buffer_dirty(b)).map(|b| bufwin::buf_name(self.buffer_file(b))).collect();
        (!names.is_empty()).then(|| format!("unsaved changes in {} (:wa saves all, :qa! discards them)", names.join(", ")))
    }

    /// `:qa`. True: blox ends.
    pub(super) fn try_quit(&mut self) -> bool {
        match self.quit_blocked() {
            Some(why) => self.error(why),
            None => self.quit = true,
        }
        self.quit
    }

    /// `:q`: what is on screen closes: the view on top, else the window,
    /// and with the last window blox. `:q!` drops this buffer's changes.
    pub(super) fn close_one(&mut self, force: bool) {
        self.sync_views();
        if let Some(v) = self.top_view() {
            self.close_view(v);
        } else if !self.close_window() {
            if force {
                self.dirty = false;
            }
            self.try_quit();
        }
    }

    pub(super) fn buffer_picker(&mut self) {
        let items = self
            .buffer_ids()
            .iter()
            .enumerate()
            .map(|(k, &id)| picker::PickItem {
                label: format!("{} {}", k + 1, bufwin::buf_name(self.buffer_file(id))),
                detail: format!("{}{}", self.buffer_file(id).map(|f| f.display().to_string()).unwrap_or_default(), if self.buffer_dirty(id) { "  ●" } else { "" }),
                tag: (id == self.active).then_some("ACTIVE"),
                act: picker::PickAct::Buffer(id),
            })
            .collect();
        self.open_picker("buffers", items);
    }

    /// `name` into the live buffer. False: it cannot be read (said), and
    /// the buffer is as it was.
    pub(super) fn load(&mut self, name: &str) -> bool {
        let path = vhd_path(PathBuf::from(name));
        match read_doc(&path, false) {
            Ok(d) => self.show_file(path, Some(d)),
            // not there: a new one
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => self.show_file(path, None),
            Err(e) => {
                self.error(format!("{}: {e}", path.display()));
                return false;
            }
        }
        true
    }

    /// The live buffer shows `path`, read as `d` (None: a new file).
    pub(super) fn show_file(&mut self, path: PathBuf, d: Option<FileDoc>) {
        log_debug!("file", "open {}", path.display());
        let shown = path.display();
        self.lossy = false;
        match d {
            Some(d) => {
                let lines = d.text.lines().count();
                let lang = d.doc.lang;
                let (blocks, raws) = if lang == Lang::Vhdl { crate::import::stats(&d.doc.root) } else { crate::constraints::stats(&d.doc.root) };
                self.doc = d.doc;
                self.format = d.format;
                self.lossy = d.lossy.is_some();
                match d.lossy {
                    Some(why) => self.error(format!("\"{shown}\": saving would change it ({why}) — not autosaved, check before :w")),
                    None if self.doc.plain || lang == Lang::Text => self.info(format!("\"{shown}\" {lines}L")),
                    None if lang == Lang::Vhdl => self.info(format!("\"{shown}\" {lines}L · {blocks} blocks, {raws} raw rows kept verbatim")),
                    None => self.info(format!("\"{shown}\" {lines}L · {} · {blocks} blocks, {raws} raw rows kept verbatim", lang.name())),
                }
            }
            None => {
                self.doc = Doc { lang: Lang::of_path(&path), ..Default::default() };
                self.format = Format::default();
                self.info(format!("\"{shown}\" [new]"));
            }
        }
        self.note_disk(&path);
        self.file = Some(path);
        self.dirty = false;
        self.last_edit = None;
        self.undo.clear();
        self.redo.clear();
        self.cur = Cursor::default();
        self.leave_modes();
        self.textmode = self.doc.plain;
    }

    /// Normal mode, nothing selected, nothing popped up: the document is
    /// another one.
    pub(super) fn leave_modes(&mut self) {
        self.popup = None;
        self.multi = None;
        self.comp_req = None;
        self.out_sel = None;
        self.stop_visual();
    }
}

/// `name` -> `name.vhd` (any extension is kept: `.lpf`, `.ldc`, `.toml`...).
pub(crate) fn vhd_path(p: PathBuf) -> PathBuf {
    match p.extension() {
        Some(_) => p,
        None => p.with_extension("vhd"),
    }
}
