//! `blox --lint <files or project folders>`: what blox checks itself, from
//! the command line. VHDL: widths that do not fit, choices a `case` misses,
//! signals with two drivers or none, latches.
//! Constraint files: against the project.

use crate::analysis::{Diag, Sev};
use crate::compile::Compiled;
use crate::design::Index;
use crate::doc::Doc;
use crate::lang::Lang;
use crate::project::find_root;
use crate::workspace::{canon, Workspace};
use std::path::{Path, PathBuf};

/// The exit status: 1 with an error among them, or a file that is not there.
pub fn run(args: &[String]) -> i32 {
    let (mut files, mut reported, mut bad) = (0, 0, 0);
    // (a project is read once for its files on the command line)
    let mut open: Option<(Option<PathBuf>, Workspace)> = None;
    for a in args {
        let path = Path::new(a);
        let root = find_root(path);
        if open.as_ref().is_none_or(|(r, _)| *r != root || root.is_none()) {
            open = Some((root.clone(), Workspace::open(path)));
        }
        let Some((_, ws)) = &mut open else { continue };
        let list = if path.is_dir() { of_project(ws) } else { vec![path.to_path_buf()] };
        if list.is_empty() {
            println!("{a}: no project at or above it");
            bad += 1;
        }
        for f in list {
            let name = f.strip_prefix(canon(path)).ok().filter(|r| !r.as_os_str().is_empty()).map_or(f.clone(), |r| path.join(r));
            let Some((about, diags)) = lint(&f, ws) else {
                println!("{}: cannot read", name.display());
                bad += 1;
                continue;
            };
            files += 1;
            reported += diags.len();
            bad += diags.iter().filter(|d| d.sev == Sev::Error).count();
            if let Some(about) = about.or((!diags.is_empty()).then(|| format!("{} reported", diags.len()))) {
                println!("{}: {about}", name.display());
            }
            for d in &diags {
                println!("  {}:{}: {:?}: {}", d.line + 1, d.col + 1, d.sev, d.msg);
            }
        }
    }
    println!("{files} file{}, {reported} reported", if files == 1 { "" } else { "s" });
    (bad > 0) as i32
}

/// The files of a project blox has something to say about.
fn of_project(ws: &Workspace) -> Vec<PathBuf> {
    let Some(p) = &ws.project else { return Vec::new() };
    p.vhdl_files().into_iter().chain(p.lpf.clone()).chain(p.ldc.clone()).collect()
}

/// What is said about a file (at its lines, not those blox would write),
/// after a line about it.
pub(crate) fn lint(path: &Path, ws: &mut Workspace) -> Option<(Option<String>, Vec<Diag>)> {
    let lang = Lang::of_path(path);
    let (text, _) = crate::vhdfile::read(path).ok()?;
    if lang.is_constraints() {
        let other = ws.companion(lang).and_then(|o| crate::vhdfile::text(&o));
        let top = ws.top_or_guess();
        let pkg = ws.pkg.clone();
        let idx = ws.index();
        let env = crate::cstcheck::Env { index: idx, top: top.as_deref(), pkg: pkg.as_ref(), other: other.as_deref() };
        let about = format!(
            "top {} · {} · {} entities indexed",
            top.as_deref().unwrap_or("?"),
            pkg.as_ref().map(|p| format!("{} ({} pins, {})", p.name, p.pins.len(), p.file.display())).unwrap_or_else(|| "no package data".into()),
            idx.entities.len()
        );
        return Some((Some(about), crate::cstcheck::check(&text, lang, &env)));
    }
    if lang != Lang::Vhdl {
        return Some((Some("not VHDL, nor a constraint file".into()), Vec::new()));
    }
    Some((None, vhdl(path, &text, ws)))
}

/// What blox itself says about a VHDL file, at the lines of `compiled`.
pub(crate) fn checks(doc: &Doc, compiled: &Compiled, idx: &Index) -> Vec<Diag> {
    let mut out = crate::widths::check(doc, compiled, idx);
    out.extend(crate::drivers::check(doc, compiled, idx));
    out.extend(crate::clocks::check(doc, compiled, idx));
    for m in crate::fsm::machines(doc, idx) {
        let dead = m.never_entered();
        let Some(nl) = compiled.map.get(&m.declared).filter(|_| !dead.is_empty()) else { continue };
        let (Some((line, col)), Some((end_line, end_col))) = (nl.place(0, 0), nl.place(0, usize::MAX)) else { continue };
        let states: Vec<&str> = dead.iter().map(|s| s.as_str()).collect();
        out.push(Diag { line, col, end_line, end_col, msg: format!("nothing leads {} to {}", m.names[0], states.join(", ")), sev: Sev::Warning });
    }
    out
}

pub(crate) fn vhdl(path: &Path, text: &str, ws: &mut Workspace) -> Vec<Diag> {
    // (one of the project's is in the index already)
    let known = ws.project.as_ref().is_some_and(|p| p.vhdl_files().contains(&canon(path)));
    if !known {
        ws.set_live(&canon(path), text);
    }
    let doc = crate::doc::Doc { root: crate::import::import(text), ..Default::default() };
    let compiled = crate::compile::compile(&doc);
    let mut diags = checks(&doc, &compiled, ws.index());
    if !known {
        ws.drop_live(&canon(path));
    }
    if !diags.is_empty() {
        let from = crate::import::Origins::of(text, &compiled.text);
        for d in &mut diags {
            (d.line, d.col) = from.place(d.line, d.col);
            (d.end_line, d.end_col) = from.place(d.end_line, d.end_col);
        }
    }
    diags.sort_by_key(|d| (d.line, d.col));
    diags
}
