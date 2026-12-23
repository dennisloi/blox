//! File explorer on the left (`<space>e`), neo-tree style.

use super::line::{LineEdit, LineKey};
use super::nav::list_key;
use super::App;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use std::collections::HashSet;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug)]
pub struct Entry {
    pub path: PathBuf,
    pub name: String,
    pub depth: usize,
    pub dir: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PromptKind {
    Add,
    AddDir,
    Rename,
    Move,
    Copy,
    Delete,
}

/// The line typed for a file operation (shown on the command line).
#[derive(Clone, Debug)]
pub struct Prompt {
    pub kind: PromptKind,
    pub text: LineEdit,
    /// the entry the operation is about (or the folder to create in)
    pub target: PathBuf,
}

impl Prompt {
    pub fn label(&self) -> String {
        let name = self.target.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        match self.kind {
            PromptKind::Add => "New file (end with / for a folder): ".into(),
            PromptKind::AddDir => "New folder: ".into(),
            PromptKind::Rename => format!("Rename {name} to: "),
            PromptKind::Move => format!("Move {name} to: "),
            PromptKind::Copy => format!("Copy {name} to: "),
            PromptKind::Delete => format!("Delete {name}{}? (y/n) ", if self.target.is_dir() { " and everything in it" } else { "" }),
        }
    }
}

#[derive(Default)]
pub struct Explorer {
    pub prompt: Option<Prompt>,
    pub visible: bool,
    pub focused: bool,
    pub root: PathBuf,
    pub open: HashSet<PathBuf>,
    pub entries: Vec<Entry>,
    pub sel: usize,
    pub scroll: usize,
    /// the buffer's file the selection was last put on
    pub synced: Option<PathBuf>,
}

const SKIP: &[&str] = &["target", "node_modules", "__pycache__"];

impl Explorer {
    pub fn rebuild(&mut self) {
        let mut out = Vec::new();
        fn go(dir: &Path, depth: usize, open: &HashSet<PathBuf>, out: &mut Vec<Entry>) {
            let Ok(rd) = std::fs::read_dir(dir) else { return };
            let mut items: Vec<(bool, String, PathBuf)> = rd
                .flatten()
                .filter_map(|e| {
                    let name = e.file_name().to_string_lossy().to_string();
                    if name.starts_with('.') || SKIP.contains(&name.as_str()) {
                        return None;
                    }
                    let dir = e.file_type().map(|t| t.is_dir()).unwrap_or(false);
                    Some((dir, name, e.path()))
                })
                .collect();
            // folders first, then names
            items.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.to_lowercase().cmp(&b.1.to_lowercase())));
            for (dir, name, path) in items {
                let expanded = dir && open.contains(&path);
                out.push(Entry { path: path.clone(), name, depth, dir });
                if expanded {
                    go(&path, depth + 1, open, out);
                }
            }
        }
        go(&self.root, 0, &self.open, &mut out);
        self.entries = out;
        self.sel = self.sel.min(self.entries.len().saturating_sub(1));
    }
}

fn rel(root: &Path, p: &Path) -> String {
    p.strip_prefix(root).map(|r| r.display().to_string()).unwrap_or_else(|_| p.display().to_string())
}

fn abs(p: &Path) -> PathBuf {
    std::path::absolute(p).unwrap_or_else(|_| p.to_path_buf())
}

fn copy_rec(from: &Path, to: &Path) -> std::io::Result<()> {
    if from.is_dir() {
        std::fs::create_dir_all(to)?;
        for e in std::fs::read_dir(from)? {
            let e = e?;
            copy_rec(&e.path(), &to.join(e.file_name()))?;
        }
        Ok(())
    } else {
        std::fs::copy(from, to).map(|_| ())
    }
}

impl App {
    fn prompt_key(&mut self, k: KeyEvent) {
        let Some(p) = self.explorer.prompt.as_mut() else { return };
        if p.kind == PromptKind::Delete {
            let p = self.explorer.prompt.take().expect("prompt");
            if matches!(k.code, KeyCode::Char('y' | 'Y')) {
                self.file_op(p);
            } else {
                self.info("not deleted");
            }
            return;
        }
        match p.text.key(k) {
            LineKey::Esc => self.explorer.prompt = None,
            LineKey::Enter => {
                let p = self.explorer.prompt.take().expect("prompt");
                if !p.text.trim().is_empty() {
                    self.file_op(p);
                }
            }
            _ => {}
        }
    }

    /// Carry out an explorer file operation, then fix up open buffers.
    fn file_op(&mut self, p: Prompt) {
        let root = self.explorer.root.clone();
        let text = p.text.trim().to_string();
        let res: Result<(String, Option<PathBuf>), String> = (|| {
            match p.kind {
                PromptKind::Add | PromptKind::AddDir => {
                    let dest = p.target.join(&text);
                    if p.kind == PromptKind::AddDir || text.ends_with('/') {
                        std::fs::create_dir_all(&dest).map_err(|e| e.to_string())?;
                        Ok((format!("created {}/", rel(&root, &dest).trim_end_matches('/')), Some(dest)))
                    } else {
                        if dest.exists() {
                            return Err(format!("{} already exists", rel(&root, &dest)));
                        }
                        if let Some(parent) = dest.parent() {
                            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
                        }
                        std::fs::write(&dest, "").map_err(|e| e.to_string())?;
                        Ok((format!("created {}", rel(&root, &dest)), Some(dest)))
                    }
                }
                PromptKind::Rename | PromptKind::Move | PromptKind::Copy => {
                    let mut dest = if p.kind == PromptKind::Rename { p.target.parent().unwrap_or(&root).join(&text) } else { root.join(&text) };
                    // moving onto a folder puts it inside
                    if dest.is_dir() && p.kind != PromptKind::Rename {
                        dest = dest.join(p.target.file_name().unwrap_or_default());
                    }
                    // before anything is made: a copy into itself has no end
                    let (from, to) = (crate::workspace::canon(&p.target), crate::workspace::canon(&dest));
                    if p.target.is_dir() && to != from && to.starts_with(&from) {
                        return Err(format!("{}: inside {} itself", rel(&root, &dest), rel(&root, &p.target)));
                    }
                    if dest.exists() {
                        return Err(format!("{} already exists", rel(&root, &dest)));
                    }
                    if let Some(parent) = dest.parent() {
                        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
                    }
                    if p.kind == PromptKind::Copy {
                        copy_rec(&p.target, &dest).map_err(|e| e.to_string())?;
                        Ok((format!("copied to {}", rel(&root, &dest)), Some(dest)))
                    } else {
                        let (old, new) = (abs(&p.target), abs(&dest));
                        std::fs::rename(&p.target, &dest).map_err(|e| e.to_string())?;
                        let n = self.retarget_buffers(&old, &new);
                        let follow = if n > 0 { format!(" · {n} open buffer(s) follow") } else { String::new() };
                        Ok((format!("{} -> {}{follow}", rel(&root, &p.target), rel(&root, &dest)), Some(dest)))
                    }
                }
                PromptKind::Delete => {
                    let old = abs(&p.target);
                    if p.target.is_dir() {
                        std::fs::remove_dir_all(&p.target).map_err(|e| e.to_string())?;
                    } else {
                        std::fs::remove_file(&p.target).map_err(|e| e.to_string())?;
                    }
                    let n = self.orphan_buffers(&old);
                    self.note_deleted();
                    let note = if n > 0 { format!(" · {n} open buffer(s) kept, :w writes them again") } else { String::new() };
                    Ok((format!("deleted {}{note}", rel(&root, &p.target)), None))
                }
            }
        })();
        match res {
            Ok((msg, select)) => {
                if let Some(sel) = &select {
                    // reveal the new / moved entry
                    let mut d = sel.parent().map(|p| p.to_path_buf());
                    while let Some(x) = d {
                        if !x.starts_with(&root) || x == root {
                            break;
                        }
                        self.explorer.open.insert(x.clone());
                        d = x.parent().map(|p| p.to_path_buf());
                    }
                }
                self.explorer.rebuild();
                if let Some(sel) = select {
                    if let Some(i) = self.explorer.entries.iter().position(|e| e.path == sel) {
                        self.explorer.sel = i;
                    }
                }
                self.info(msg);
            }
            Err(e) => self.error(e),
        }
    }

    /// Buffers whose file is `old` (or inside it) now point to `new`.
    fn retarget_buffers(&mut self, old: &Path, new: &Path) -> usize {
        let fix = |f: &mut Option<PathBuf>| -> bool {
            let Some(p) = f.as_ref() else { return false };
            let a = abs(p);
            match a.strip_prefix(old) {
                Ok(rest) => {
                    *f = Some(if rest.as_os_str().is_empty() { new.to_path_buf() } else { new.join(rest) });
                    true
                }
                Err(_) => false,
            }
        };
        let mut n = fix(&mut self.file) as usize;
        for b in self.bufs.iter_mut().flatten() {
            n += fix(&mut b.file) as usize;
        }
        n
    }

    /// Buffers of deleted files stay open, marked modified.
    fn orphan_buffers(&mut self, old: &Path) -> usize {
        let hit = |f: &Option<PathBuf>| f.as_ref().map(|p| abs(p).starts_with(old)).unwrap_or(false);
        let mut n = 0;
        if hit(&self.file) {
            self.dirty = true;
            n += 1;
        }
        for b in self.bufs.iter_mut().flatten() {
            if hit(&b.file) {
                b.dirty = true;
                n += 1;
            }
        }
        n
    }

    pub(crate) fn toggle_explorer(&mut self) {
        self.show_editor();
        let e = &mut self.explorer;
        if e.visible && e.focused {
            e.visible = false;
            e.focused = false;
            return;
        }
        if e.root.as_os_str().is_empty() {
            e.root = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
        }
        e.visible = true;
        e.focused = true;
        e.rebuild();
        self.reveal_in_explorer();
    }

    /// `z` in the explorer: every folder closed but those holding an open
    /// file; the current file selected.
    pub(crate) fn collapse_to_open_files(&mut self) {
        let root = std::fs::canonicalize(&self.explorer.root).unwrap_or_else(|_| self.explorer.root.clone());
        let files: Vec<PathBuf> = self.buffer_ids().iter().filter_map(|&b| self.buffer_file(b).and_then(|p| std::fs::canonicalize(p).ok())).collect();
        let mut open = std::collections::HashSet::new();
        for f in &files {
            let mut p = f.parent().map(|p| p.to_path_buf());
            while let Some(d) = p {
                if !d.starts_with(&root) || d == root {
                    break;
                }
                open.insert(d.clone());
                p = d.parent().map(|p| p.to_path_buf());
            }
        }
        // the tree keeps the spelling it walked (not canonical) paths
        let keep: std::collections::HashSet<PathBuf> = self.explorer.open.iter().filter(|d| std::fs::canonicalize(d).map(|c| open.contains(&c)).unwrap_or(false)).cloned().collect();
        self.explorer.open = open.into_iter().chain(keep).collect();
        self.explorer.rebuild();
        self.explorer.synced = None;
        self.reveal_in_explorer();
        self.info(format!("explorer: the folders of the {} open file(s)", files.len()));
    }

    /// The explorer shows the file of the current buffer: its folders
    /// opened, it selected. Done whenever that file changes.
    pub(crate) fn sync_explorer(&mut self) {
        if !self.explorer.visible || self.explorer.prompt.is_some() {
            return;
        }
        let f = self.file.clone();
        if f == self.explorer.synced {
            return;
        }
        self.explorer.synced = f;
        self.reveal_in_explorer();
    }

    fn reveal_in_explorer(&mut self) {
        self.explorer.synced = self.file.clone();
        if let Some(f) = self.file.clone().and_then(|f| std::fs::canonicalize(f).ok()) {
            let root = std::fs::canonicalize(&self.explorer.root).unwrap_or_default();
            let mut p = f.parent().map(|p| p.to_path_buf());
            while let Some(d) = p {
                if !d.starts_with(&root) || d == root {
                    break;
                }
                self.explorer.open.insert(d.clone());
                p = d.parent().map(|p| p.to_path_buf());
            }
            self.explorer.rebuild();
            if let Some(i) = self.explorer.entries.iter().position(|e| std::fs::canonicalize(&e.path).ok().as_ref() == Some(&f)) {
                self.explorer.sel = i;
            }
        }
    }

    /// Keys while the explorer has the focus. False: a key of the editor
    /// that works from here too.
    pub(crate) fn explorer_key(&mut self, k: KeyEvent) -> bool {
        if self.explorer.prompt.is_some() {
            self.prompt_key(k);
            return true;
        }
        let ctrl = k.modifiers.contains(KeyModifiers::CONTROL);
        // file operations (neo-tree keys)
        if !ctrl {
            let sel = self.explorer.entries.get(self.explorer.sel).cloned();
            let root = self.explorer.root.clone();
            let dir_of = |e: &Option<Entry>| match e {
                Some(e) if e.dir => e.path.clone(),
                Some(e) => e.path.parent().map(|p| p.to_path_buf()).unwrap_or_else(|| root.clone()),
                None => root.clone(),
            };
            let prompt = match (k.code, &sel) {
                (KeyCode::Char('a'), _) => Some(Prompt { kind: PromptKind::Add, text: LineEdit::default(), target: dir_of(&sel) }),
                (KeyCode::Char('A'), _) => Some(Prompt { kind: PromptKind::AddDir, text: LineEdit::default(), target: dir_of(&sel) }),
                (KeyCode::Char('r'), Some(e)) => Some(Prompt { kind: PromptKind::Rename, text: LineEdit::new(e.name.clone()), target: e.path.clone() }),
                (KeyCode::Char('m'), Some(e)) => Some(Prompt { kind: PromptKind::Move, text: LineEdit::new(rel(&root, &e.path)), target: e.path.clone() }),
                (KeyCode::Char('c'), Some(e)) => Some(Prompt { kind: PromptKind::Copy, text: LineEdit::new(rel(&root, &e.path)), target: e.path.clone() }),
                (KeyCode::Char('d'), Some(e)) => Some(Prompt { kind: PromptKind::Delete, text: LineEdit::default(), target: e.path.clone() }),
                _ => None,
            };
            if prompt.is_some() {
                self.explorer.prompt = prompt;
                return true;
            }
            // y: the path of the file or folder here; Y: from the project's root
            if let (KeyCode::Char(c @ ('y' | 'Y')), Some(e)) = (k.code, &sel) {
                let text = if c == 'y' { e.path.display().to_string() } else { rel(&root, &e.path) };
                let text = if e.dir && !text.ends_with('/') { format!("{text}/") } else { text };
                let how = crate::clipboard::copy(&text);
                self.info(format!("copied {text} ({how})"));
                return true;
            }
        }
        // z: only the folders of the open files stay open
        if k.code == KeyCode::Char('z') && !ctrl {
            self.collapse_to_open_files();
            return true;
        }
        if ctrl {
            // the windows are to its right, the log below
            match k.code {
                KeyCode::Char('l') => {
                    self.explorer.focused = false;
                    return true;
                }
                KeyCode::Char('j') if self.log.visible => {
                    self.focus_log();
                    return true;
                }
                KeyCode::Char('w') => return false,
                _ => {}
            }
        }
        let page = (self.click.explorer.height as usize).saturating_sub(2);
        let e = &mut self.explorer;
        if let Some(to) = list_key(k, e.sel, e.entries.len(), page) {
            e.sel = to;
            return true;
        }
        match k.code {
            _ if ctrl => {}
            KeyCode::Char('?') => self.show_keys("explorer"),
            // the search is in the editor, and the buffers are its
            KeyCode::Char('/') => {
                e.focused = false;
                return false;
            }
            KeyCode::Char('H' | 'L') => return false,
            KeyCode::Esc => e.focused = false,
            KeyCode::Char('q') => {
                e.visible = false;
                e.focused = false;
            }
            KeyCode::Char('R') => e.rebuild(),
            KeyCode::Char('h') | KeyCode::Left => {
                // collapse, or go to the parent folder
                if let Some(cur) = e.entries.get(e.sel).cloned() {
                    if cur.dir && e.open.remove(&cur.path) {
                        e.rebuild();
                    } else if let Some(parent) = cur.path.parent() {
                        if let Some(i) = e.entries.iter().position(|x| x.path == parent) {
                            e.sel = i;
                        }
                    }
                }
            }
            KeyCode::Enter | KeyCode::Char('l' | 'o') | KeyCode::Right => {
                let Some(cur) = e.entries.get(e.sel).cloned() else { return true };
                if cur.dir {
                    if !e.open.remove(&cur.path) {
                        e.open.insert(cur.path.clone());
                    }
                    e.rebuild();
                } else {
                    e.focused = false;
                    let name = cur.path.display().to_string();
                    self.open_file(&name);
                }
            }
            // not a key of the explorer: nothing (it must not edit the
            // document next to it)
            _ => {}
        }
        true
    }
}
