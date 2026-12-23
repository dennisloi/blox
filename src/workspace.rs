//! What the IDE knows beyond the open buffers: the project, a design index
//! over all its VHDL files (open buffers override what is on disk) and the
//! device package.

use crate::design::{FileIndex, Index};
use crate::device::Package;
use crate::lang::Lang;
use crate::project::Project;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

#[derive(Default)]
pub struct Workspace {
    pub project: Option<Project>,
    disk: HashMap<PathBuf, FileIndex>,
    /// the project's files, in the order they are read: of a unit that is
    /// there twice, a built file's wins over one only vhdl_ls sees
    order: Vec<PathBuf>,
    /// open buffers, by canonical path (or a virtual one)
    live: HashMap<PathBuf, FileIndex>,
    index: Index,
    stale: bool,
    pub pkg: Option<Package>,
    /// component names of the vendor's primitive libraries (an addon's)
    pub primitives: std::collections::HashSet<String>,
}

/// A link to a folder it is in: following it would never end.
pub fn loops_back(dir: &Path) -> bool {
    dir.is_symlink() && matches!((dir.canonicalize(), dir.parent().map(|p| p.canonicalize())), (Ok(to), Some(Ok(from))) if from.starts_with(&to))
}

/// The one name of a file: absolute, without links and `..`. One that is
/// not there (new, deleted): its folders' as far as they are.
pub fn canon(p: &Path) -> PathBuf {
    if let Ok(c) = std::fs::canonicalize(p) {
        return c;
    }
    let p = crate::project::normalize(&std::path::absolute(p).unwrap_or_else(|_| p.to_path_buf()));
    let up = p.ancestors().skip(1).find_map(|up| std::fs::canonicalize(up).ok().map(|c| (c, up)));
    match up {
        Some((c, up)) => c.join(p.strip_prefix(up).unwrap_or(&p)),
        None => p,
    }
}

impl Workspace {
    /// The project at or above `start` (a file or a folder).
    pub fn open(start: &Path) -> Workspace {
        match crate::project::find_root(start) {
            Some(root) => Workspace::open_at(&root),
            None => Workspace { stale: true, ..Default::default() },
        }
    }

    /// This folder as a project, whether something says so or not.
    pub fn open_at(root: &Path) -> Workspace {
        let mut w = Workspace { stale: true, ..Default::default() };
        w.load(root);
        w
    }

    pub fn load(&mut self, root: &Path) {
        let p = Project::load(root);
        self.disk.clear();
        let built: std::collections::HashSet<PathBuf> = p.built_files().into_iter().collect();
        let (last, first): (Vec<PathBuf>, Vec<PathBuf>) = p.vhdl_files().into_iter().partition(|f| built.contains(f));
        self.order = first.into_iter().chain(last).collect();
        for f in self.order.clone() {
            if let Ok((text, _)) = crate::vhdfile::read(&f) {
                self.disk.insert(f.clone(), crate::design::parse(&text, &f));
            }
        }
        self.pkg = crate::addon::package(&p.target.device, &p.target.package);
        if self.primitives.is_empty() {
            for (_, files) in crate::addon::vendor_libraries() {
                for f in files {
                    if let Some(t) = crate::vhdfile::text(&f) {
                        self.primitives.extend(crate::design::units(&t, &f));
                    }
                }
            }
        }
        self.project = Some(p);
        self.stale = true;
    }

    pub fn reload(&mut self) {
        if let Some(root) = self.project.as_ref().map(|p| p.root.clone()) {
            self.load(&root);
        }
    }

    /// A VHDL buffer's current text.
    pub fn set_live(&mut self, path: &Path, text: &str) {
        self.live.insert(path.to_path_buf(), crate::design::parse(text, path));
        self.stale = true;
    }

    pub fn drop_live(&mut self, path: &Path) {
        if self.live.remove(path).is_some() {
            self.stale = true;
        }
    }

    /// The file was written: what is on disk now.
    pub fn saved(&mut self, path: &Path, text: &str) {
        let c = canon(path);
        if self.disk.contains_key(&c) || self.project.as_ref().map(|p| p.inside(&c)).unwrap_or(false) {
            self.disk.insert(c, crate::design::parse(text, path));
            self.stale = true;
        }
    }

    pub fn index(&mut self) -> &Index {
        if self.stale {
            // the project's in its order, then what else is known, by name
            let mut others: Vec<&PathBuf> = self.disk.keys().chain(self.live.keys()).filter(|f| !self.order.contains(f)).collect();
            others.sort();
            others.dedup();
            let files = self.order.iter().chain(others);
            self.index = Index::build(files.filter_map(|f| self.live.get(f).or_else(|| self.disk.get(f))));
            self.stale = false;
        }
        &self.index
    }

    /// The index as last built (no rebuild: for `&self` callers).
    pub fn index_now(&self) -> &Index {
        &self.index
    }

    pub fn top(&self) -> Option<String> {
        self.project.as_ref().and_then(|p| p.top.clone()).map(|t| t.to_ascii_lowercase())
    }

    /// The top entity, or the only entity without an instantiation when
    /// there is no project.
    pub fn top_or_guess(&mut self) -> Option<String> {
        if let Some(t) = self.top() {
            return Some(t);
        }
        let idx = self.index();
        // (one without ports is a testbench: neither the top nor a use of it)
        let bench = |u: &String| idx.entities.get(u).is_some_and(|e| e.ports.is_empty());
        let designs = idx.archs.iter().filter(|(u, _)| !bench(u) || idx.archs.len() == 1);
        let used: Vec<&String> = designs.clone().flat_map(|(_, a)| a.insts.iter().map(|i| &i.unit)).collect();
        let mut roots: Vec<&String> = designs.map(|(u, _)| u).filter(|u| !used.contains(u)).collect();
        roots.sort();
        (roots.len() == 1).then(|| roots[0].clone())
    }

    /// The file of the top entity.
    pub fn top_file(&mut self) -> Option<PathBuf> {
        let named = self.project.as_ref().and_then(|p| p.top_file());
        named.or_else(|| {
            let top = self.top_or_guess()?;
            self.index().entities.get(&top).map(|e| e.file.clone())
        })
    }

    /// The other constraint file of the project (LDC for an LPF ...).
    pub fn companion(&self, lang: Lang) -> Option<PathBuf> {
        let p = self.project.as_ref()?;
        match lang {
            Lang::Lpf => p.ldc.clone(),
            Lang::Ldc => p.lpf.clone(),
            _ => None,
        }
    }
}
