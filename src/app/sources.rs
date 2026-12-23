//! `␣Pl` / `:sources`: which modules vhdl_ls (and blox's analysis) sees.
//!
//! Every module of the project and of its libraries (a folder with an
//! `hdl/` tree, or a folder of `.vhd` files such as an IP core) is a row
//! with a checkbox. The list says which ones are built and which ones the top needs (instances and packages, followed through
//! the hierarchy). `w` writes vhdl_ls.toml with the checked ones.
//!
//! j k ^d ^u ^f ^b g G  move · space  check · a  what the top needs · d  what is built ·
//! n  none · / filter · w  write · q Esc  close

use super::line::{LineEdit, LineKey};
use super::nav::list_key;
use super::views::ViewId;
use super::App;
use crate::design::FileIndex;
use ratatui::crossterm::event::{KeyCode, KeyEvent};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug)]
pub struct Module {
    pub dir: PathBuf,
    /// shown name, relative to the project root
    pub label: String,
    /// `project` or `libs/<lib>`
    pub area: String,
    pub files: Vec<PathBuf>,
    pub testbench: bool,
    pub entities: Vec<String>,
    pub packages: Vec<String>,
    /// units and packages it uses
    pub needs: Vec<String>,
    pub built: bool,
    pub checked: bool,
}

pub struct SourcesView {
    pub modules: Vec<Module>,
    pub sel: usize,
    pub scroll: usize,
    pub filter: LineEdit,
    pub filtering: bool,
    /// modules the top needs
    pub needed: HashSet<usize>,
    pub dirty: bool,
    pub rows: usize,
    pub note: String,
}

const SKIP: &[&str] = &["Build", "build", ".git", "vunit_out", "Documentation", "Software", "Scripts", "__pycache__", "node_modules", "target", "Debug"];

/// Modules under `dir`: folders with an `hdl/` tree, folders of `.vhd`.
fn find_modules(dir: &Path, root: &Path, area: &str, out: &mut Vec<Module>, depth: usize) {
    if depth > 12 {
        return;
    }
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    let mut entries: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
    entries.sort();
    let hdl = entries.iter().find(|p| p.is_dir() && p.file_name().map(|n| n == "hdl").unwrap_or(false)).cloned();
    let rel = |p: &Path| p.strip_prefix(root).map(|r| r.display().to_string()).unwrap_or_else(|_| relative(p, root));
    let mut push = |dir: &Path, files: Vec<PathBuf>, tb: bool| {
        if !files.is_empty() {
            out.push(Module {
                dir: dir.to_path_buf(),
                label: rel(dir),
                area: area.to_string(),
                files,
                testbench: tb,
                entities: vec![],
                packages: vec![],
                needs: vec![],
                built: false,
                checked: false,
            });
        }
    };
    let vhd_in = |d: &Path, rec: bool| -> Vec<PathBuf> {
        let mut v = Vec::new();
        let mut stack = vec![d.to_path_buf()];
        while let Some(x) = stack.pop() {
            if let Ok(rd) = std::fs::read_dir(&x) {
                for e in rd.flatten() {
                    let p = e.path();
                    if p.is_dir() && rec {
                        stack.push(p);
                    } else if p.extension().map(|e| e == "vhd" || e == "vhdl").unwrap_or(false) {
                        v.push(p);
                    }
                }
            }
        }
        v.sort();
        v
    };
    if let Some(h) = hdl {
        push(dir, vhd_in(&h, true), false);
        let sim = dir.join("sim");
        if sim.is_dir() {
            push(&sim, vhd_in(&sim, false), true);
        }
        return;
    }
    let here = vhd_in(dir, false);
    if !here.is_empty() && depth > 0 {
        let tb = dir.file_name().map(|n| n == "sim").unwrap_or(false);
        push(dir, here, tb);
    }
    for e in entries.into_iter().filter(|p| p.is_dir()) {
        let name = e.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        if name.starts_with('.') || SKIP.contains(&name.as_str()) {
            continue;
        }
        let area = if depth == 0 && name.eq_ignore_ascii_case("libs") { "libs".to_string() } else if area == "libs" { format!("libs/{name}") } else { area.to_string() };
        find_modules(&e, root, &area, out, depth + 1);
    }
}

impl App {
    pub(crate) fn open_sources(&mut self) {
        let Some(p) = self.ws.project.clone() else {
            self.error("no project");
            return;
        };
        let mut modules = Vec::new();
        find_modules(&p.root, &p.root, "project", &mut modules, 0);
        // `../libs` (outside, but used): listed too, so it can be unchecked
        if let Some(out) = p.root.parent().map(|d| d.join("libs")).filter(|d| d.is_dir() && p.ls_files.iter().any(|f| f.starts_with(d))) {
            find_modules(&out, &p.root, "../libs", &mut modules, 1);
        }
        let ls: HashSet<PathBuf> = p.ls_files.iter().map(|f| crate::workspace::canon(f)).collect();
        let built: HashSet<PathBuf> = p.built_files().into_iter().collect();
        for m in &mut modules {
            let mut idx = FileIndex::default();
            for f in &m.files {
                if let Ok((t, _)) = crate::vhdfile::read(f) {
                    let fi = crate::design::parse(&t, f);
                    idx.entities.extend(fi.entities);
                    idx.archs.extend(fi.archs);
                    idx.packages.extend(fi.packages);
                    idx.uses.extend(fi.uses);
                }
            }
            m.entities = idx.entities.iter().map(|e| e.name.clone()).collect();
            m.packages = idx.packages.iter().filter(|p| !p.body).map(|p| p.name.clone()).collect();
            let mut needs: BTreeSet<String> = idx.archs.iter().flat_map(|a| a.insts.iter().map(|i| i.unit.clone())).collect();
            needs.extend(idx.uses.iter().cloned());
            m.needs = needs.into_iter().collect();
            let c: Vec<PathBuf> = m.files.iter().map(|f| crate::workspace::canon(f)).collect();
            m.checked = c.iter().any(|f| ls.contains(f));
            m.built = c.iter().any(|f| built.contains(f));
        }
        let mut v = SourcesView { modules, sel: 0, scroll: 0, filter: LineEdit::default(), filtering: false, needed: HashSet::new(), dirty: false, rows: 20, note: String::new() };
        v.needed = needed_by(&v.modules, p.top.as_deref().unwrap_or(""));
        let n = v.modules.len();
        v.note = format!("{n} modules · {} checked · the top needs {}", v.modules.iter().filter(|m| m.checked).count(), v.needed.len());
        self.sources = Some(v);
        self.raise_view(ViewId::Sources);
    }

    pub(crate) fn sources_key(&mut self, k: KeyEvent) {
        let Some(v) = self.sources.as_mut() else { return };
        if v.filtering {
            match v.filter.key(k) {
                LineKey::Esc => {
                    v.filtering = false;
                    v.filter.clear();
                }
                LineKey::Enter | LineKey::Empty => v.filtering = false,
                LineKey::Changed => v.sel = 0,
                LineKey::Moved | LineKey::Other => {}
            }
            return;
        }
        let vis = v.visible();
        let n = vis.len().max(1);
        if let Some(to) = list_key(k, v.sel, n, v.rows) {
            v.sel = to;
            return;
        }
        match k.code {
            // Esc after a filter: the whole list again
            KeyCode::Esc if !v.filter.is_empty() => {
                v.filter.clear();
                v.sel = 0;
            }
            KeyCode::Char('q') | KeyCode::Esc => self.close_view(ViewId::Sources),
            KeyCode::Char(' ') | KeyCode::Char('x') => {
                if let Some(&i) = vis.get(v.sel) {
                    v.modules[i].checked = !v.modules[i].checked;
                    v.dirty = true;
                    v.sel = (v.sel + 1).min(n - 1);
                }
            }
            KeyCode::Char('a') => {
                for (i, m) in v.modules.iter_mut().enumerate() {
                    m.checked = v.needed.contains(&i);
                }
                v.dirty = true;
                v.note = "checked: what the top needs".into();
            }
            KeyCode::Char('d') => {
                for m in v.modules.iter_mut() {
                    m.checked = m.built;
                }
                v.dirty = true;
                v.note = "checked: what is built".into();
            }
            KeyCode::Char('t') => {
                // testbenches on / off together
                let on = !v.modules.iter().filter(|m| m.testbench).all(|m| m.checked);
                for m in v.modules.iter_mut().filter(|m| m.testbench) {
                    m.checked = on;
                }
                v.dirty = true;
            }
            KeyCode::Char('n') => {
                for m in v.modules.iter_mut() {
                    m.checked = false;
                }
                v.dirty = true;
            }
            KeyCode::Char('/') => {
                v.filtering = true;
                v.filter.clear();
            }
            KeyCode::Char('w') => self.write_sources(),
            KeyCode::Char('o') => {
                if let Some(&i) = vis.get(v.sel) {
                    let d = v.modules[i].dir.clone();
                    self.sources = None;
                    self.explorer.root = d;
                    self.explorer.visible = true;
                    self.explorer.focused = true;
                    self.explorer.rebuild();
                }
            }
            _ => {}
        }
    }

    /// vhdl_ls.toml with the checked modules (the rest of the file is kept,
    /// its comments too).
    fn write_sources(&mut self) {
        let (Some(v), Some(p)) = (self.sources.as_ref(), self.ws.project.as_ref()) else { return };
        let f = p.vhdl_ls.clone().unwrap_or_else(|| p.root.join("vhdl_ls.toml"));
        let lib = if p.library == "defaultlib" { "src".to_string() } else { p.library.clone() };
        let root = p.root.clone();
        let mut pats: Vec<String> = Vec::new();
        for m in v.modules.iter().filter(|m| m.checked) {
            let dirs: BTreeSet<PathBuf> = m.files.iter().filter_map(|f| f.parent().map(|d| d.to_path_buf())).collect();
            for d in dirs {
                let rel = crate::project::normalize(&d);
                let rel = rel.strip_prefix(&root).map(|r| r.display().to_string()).unwrap_or_else(|_| relative(&rel, &root));
                pats.push(format!("{rel}/*.vhd"));
            }
        }
        let text = match crate::project::set_library_files(&f, &p.library, &pats) {
            Ok(t) => t,
            Err(e) => return self.error(e),
        };
        if let Err(e) = crate::vhdfile::rewrite(&f, &text) {
            self.error(format!("{}: {e}", f.display()));
            return;
        }
        let n = pats.len();
        if let Some(v) = self.sources.as_mut() {
            v.dirty = false;
            v.note = format!("{} written: {n} folders in [libraries.{lib}]", f.display());
        }
        self.reload_project();
        if let Some(v) = self.sources.as_ref() {
            let note = v.note.clone();
            self.info(note);
        }
    }
}

impl SourcesView {
    pub fn visible(&self) -> Vec<usize> {
        let f = self.filter.to_ascii_lowercase();
        (0..self.modules.len()).filter(|&i| f.is_empty() || self.modules[i].label.to_ascii_lowercase().contains(&f) || self.modules[i].entities.iter().any(|e| e.contains(&f))).collect()
    }
}

/// Modules the top needs: its own, then the ones that define what those
/// instantiate or use, transitively.
fn needed_by(mods: &[Module], top: &str) -> HashSet<usize> {
    let top = top.to_ascii_lowercase();
    let mut defines: HashMap<String, usize> = HashMap::new();
    for (i, m) in mods.iter().enumerate().filter(|(_, m)| !m.testbench) {
        for u in m.entities.iter().chain(m.packages.iter()) {
            defines.entry(u.clone()).or_insert(i);
        }
    }
    let mut out = HashSet::new();
    let Some(&start) = defines.get(&top) else { return out };
    let mut stack = vec![start];
    while let Some(i) = stack.pop() {
        if !out.insert(i) {
            continue;
        }
        for n in &mods[i].needs {
            if let Some(&j) = defines.get(n) {
                stack.push(j);
            }
        }
    }
    out
}

fn relative(target: &Path, base: &Path) -> String {
    let t: Vec<_> = target.components().collect();
    let b: Vec<_> = base.components().collect();
    let common = t.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let mut out = PathBuf::new();
    for _ in common..b.len() {
        out.push("..");
    }
    for c in &t[common..] {
        out.push(c.as_os_str());
    }
    out.display().to_string()
}
