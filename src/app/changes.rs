//! `:changes [rev]`: what changed in the design since a commit, in blocks
//! (changes.rs); the same in the git view, and `blox --changes`.

use super::picker::{PickAct, PickItem};
use super::App;
use crate::changes::{changes, has_blocks, listed, parsed, units, Change, Sort};
use crate::doc::{Doc, Node, Path as At, RowKind};
use crate::git;
use std::path::{Path, PathBuf};

/// Files of a commit that are compared in its preview: it has to be there
/// at once.
const SHOWN: usize = 12;

/// A file at a commit, or in the index (``). None: it is not there.
fn at(repo: &Path, rev: &str, file: &str) -> Option<String> {
    git::run(repo, &["show", &format!("{rev}:{file}")]).ok()
}

/// One file, in lines for a preview.
fn one(old: Option<String>, new: Option<String>, file: &Path) -> String {
    let tree = |t: Option<String>| t.map(|t| parsed(&t, file)).unwrap_or_default();
    let all = match (old, new) {
        (None, new) => units(&tree(new), Sort::Added),
        (old, None) => units(&tree(old), Sort::Removed),
        (old, new) => changes(&tree(old), &tree(new)),
    };
    if all.is_empty() { "  spacing, or the order of declarations\n".into() } else { listed(&all) }
}

/// The changes of a file in the work tree (or the index), before its diff.
pub(super) fn of_file(repo: &Path, c: &git::Change, staged: bool) -> Option<String> {
    let file = Path::new(&c.path);
    if !has_blocks(file) || c.sub.is_some() {
        return None;
    }
    let was = c.from.as_deref().unwrap_or(&c.path);
    let (old, new) = match (staged, c.x) {
        (_, '?') => return None,
        (true, _) => (at(repo, "HEAD", was), at(repo, "", &c.path)),
        (false, _) => (at(repo, "", &c.path), crate::vhdfile::text(&repo.join(&c.path))),
    };
    // (all of it is new, or gone: the diff says that)
    (old.is_some() && new.is_some()).then(|| format!("{}\n", one(old, new, file)))
}

/// (what happened: `M`, `A`, `D`, `R`; its name before; its name)
type File = (char, String, String);

/// The files with blocks that are others between two commits, or a commit
/// and the work tree.
fn files(repo: &Path, args: &[&str]) -> Result<Vec<File>, String> {
    let text = git::run(repo, &[&["diff", "--name-status", "-z", "-M"], args].concat())?;
    let mut it = text.split('\0');
    let mut out = Vec::new();
    while let Some(what) = it.next().and_then(|w| w.chars().next()) {
        let Some(from) = it.next().map(String::from) else { break };
        let to = if matches!(what, 'R' | 'C') { it.next().map(String::from).unwrap_or_default() } else { from.clone() };
        out.push((what, from, to));
    }
    out.retain(|(_, _, to)| has_blocks(Path::new(to)));
    Ok(out)
}

/// The changes of a commit, before its diff.
pub(super) fn of_commit(repo: &Path, hash: &str) -> Option<String> {
    let before = format!("{hash}^");
    let all = files(repo, &[&before, hash]).ok()?;
    if all.is_empty() {
        return None;
    }
    let mut out = String::new();
    for (what, from, to) in all.iter().take(SHOWN) {
        let name = if from == to { to.clone() } else { format!("{from} → {to}") };
        let old = at(repo, &before, from).filter(|_| *what != 'A');
        out.push_str(&format!("{name}\n{}", one(old, at(repo, hash, to), Path::new(to))));
    }
    if all.len() > SHOWN {
        out.push_str(&format!("(and {} more files: blox --changes {before}..{hash})\n", all.len() - SHOWN));
    }
    Some(out + "\n")
}

/// `blox --changes [rev | rev..rev] [folder]`.
pub fn run(args: &[String]) -> i32 {
    let (dirs, revs): (Vec<&String>, Vec<&String>) = args.iter().partition(|a| Path::new(a).is_dir());
    let dir = dirs.first().map_or(PathBuf::from("."), PathBuf::from);
    let Some(repo) = git::toplevel(&dir) else {
        eprintln!("{}: not in a git repository", dir.display());
        return 2;
    };
    let rev = revs.first().map_or("HEAD", |r| r.as_str());
    let (old, new) = match rev.split_once("..") {
        Some((a, b)) => (a, Some(b.trim_start_matches('.')).filter(|b| !b.is_empty()).or(Some("HEAD"))),
        None => (rev, None),
    };
    let list = match new {
        Some(n) => files(&repo, &[old, n]),
        None => files(&repo, &[old]),
    };
    let list = match list {
        Ok(l) => l,
        Err(e) => {
            eprintln!("{e}");
            return 2;
        }
    };
    for (_, from, to) in &list {
        let now = match new {
            Some(n) => at(&repo, n, to),
            None => crate::vhdfile::text(&repo.join(to)),
        };
        println!("{to}\n{}", one(at(&repo, old, from), now, Path::new(to)));
    }
    0
}

impl App {
    /// The blocks of a file as they are now: an open one's, else the disk's.
    fn tree_of(&self, f: &Path) -> Vec<Node> {
        let c = crate::workspace::canon(f);
        for id in self.buffer_ids() {
            if self.buffer_file(id).is_some_and(|x| crate::workspace::canon(x) == c) {
                let doc = if id == self.active { Some(&self.doc) } else { self.bufs[id].as_ref().map(|b| &b.doc) };
                match doc {
                    Some(d) if !d.plain => return d.root.clone(),
                    _ => break,
                }
            }
        }
        crate::vhdfile::text(f).map(|t| parsed(&t, f)).unwrap_or_default()
    }

    /// `:changes [rev]`: since then (the last commit), in the whole project.
    pub(crate) fn show_changes(&mut self, rev: Option<&str>) {
        let rev = rev.unwrap_or("HEAD");
        let start = self.ws.project.as_ref().map(|p| p.root.clone()).or_else(|| self.file.as_ref().and_then(|f| f.parent().map(Path::to_path_buf))).unwrap_or_else(|| PathBuf::from("."));
        let Some(repo) = git::toplevel(&start) else { return self.error(format!("{}: not in a git repository", start.display())) };
        let mut all = match files(&repo, &[rev]) {
            Ok(l) => l,
            Err(e) => return self.error(e.lines().next().unwrap_or("").to_string()),
        };
        // what is not saved yet counts too
        for id in self.buffer_ids() {
            let Some(f) = self.buffer_file(id).map(|f| crate::workspace::canon(f)) else { continue };
            let Ok(rel) = f.strip_prefix(crate::workspace::canon(&repo)).map(|r| r.display().to_string()) else { continue };
            if has_blocks(&f) && !all.iter().any(|x| x.2 == rel) {
                all.push(('M', rel.clone(), rel));
            }
        }
        // and what git does not know
        if let Ok(new) = git::run(&repo, &["ls-files", "--others", "--exclude-standard", "-z"]) {
            all.extend(new.split('\0').filter(|f| !f.is_empty() && has_blocks(Path::new(f)) && !all.iter().any(|x| x.2 == *f)).map(|f| ('A', f.to_string(), f.to_string())).collect::<Vec<_>>());
        }
        // the file here first
        let here = self.file.as_ref().map(|f| crate::workspace::canon(f));
        all.sort_by_key(|(_, _, to)| (here.as_ref() != Some(&crate::workspace::canon(&repo.join(to))), to.clone()));
        let mut items = Vec::new();
        let mut n = 0;
        for (what, from, to) in &all {
            let file = repo.join(to);
            let old = at(&repo, rev, from);
            // (an open file nobody changed)
            let (Some(old), true) = (old, *what != 'D') else {
                n += 1;
                let tag = if *what == 'D' { "GONE" } else { "NEW" };
                items.push(PickItem { label: to.clone(), detail: "the file".into(), tag: Some(tag), act: if *what == 'D' { PickAct::Cmd("git log".into()) } else { PickAct::Open(file) } });
                continue;
            };
            let doc = Doc { root: self.tree_of(&file), ..Default::default() };
            let list = changes(&parsed(&old, &file), &doc.root);
            if list.is_empty() {
                continue;
            }
            n += list.len();
            let name = file.file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_default();
            for c in &list {
                let act = match c.at.and_then(|id| doc.path_of(id)) {
                    Some(p) => PickAct::Block(file.clone(), p),
                    None => PickAct::Open(file.clone()),
                };
                items.push(PickItem { label: c.line(), detail: place(c, &name), tag: None, act });
            }
        }
        if items.is_empty() {
            return self.info(format!("the design is as it was at {rev}"));
        }
        self.open_picker(&format!("{} since {rev} · Enter: there", crate::results::plural(n, "change")), items);
    }

    /// The block at a path of a file: opened, the cursor on it.
    pub(super) fn go_to_block(&mut self, f: &Path, p: &At) {
        if self.file.as_deref().map(crate::workspace::canon) != Some(crate::workspace::canon(f)) {
            self.open_file(&f.display().to_string());
        }
        if let Some(id) = self.doc.node_at(p).map(|n| n.id) {
            self.jump_to(id, RowKind::Header);
        }
    }
}

fn place(c: &Change, file: &str) -> String {
    if c.within.is_empty() { file.to_string() } else { format!("{} · {file}", c.within) }
}
