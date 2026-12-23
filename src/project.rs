//! The project: a folder of VHDL, and what blox knows about it.
//!
//! ```text
//! <root>/.blox/project.toml     name, top, constraints, bitstream, tasks (all optional)
//! <root>/.blox/board.toml       the interfaces to the board (boardcfg.rs)
//! <root>/vhdl_ls.toml           the sources, as vhdl_ls reads them
//! ```
//!
//! Either file makes a folder a project. Without a list of sources in
//! vhdl_ls.toml they are the VHDL files under the root. An addon can know
//! other kinds of project (addon.rs): it fills in the same fields.
//! Nothing is written by loading: every inconsistency found is a `Problem`.

use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Component, Path, PathBuf};

pub const FILE: &str = ".blox/project.toml";

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum PSev {
    #[cfg_attr(not(blox_addon), allow(dead_code))]
    Info,
    Warning,
    Error,
}

#[derive(Clone, Debug)]
pub struct Problem {
    pub sev: PSev,
    pub msg: String,
    pub file: Option<PathBuf>,
}

/// The FPGA. Its names are the constraint files' and the programmer's.
#[derive(Clone, Debug, Default)]
pub struct Target {
    pub device: String,
    pub package: String,
    /// its speed grade: `6` (what an addon builds with)
    #[allow(dead_code)]
    pub speed: String,
    /// what the board's JTAG chain must answer before it is programmed
    pub idcode: String,
    /// as the titles say it (empty: device and package)
    pub text: String,
}

/// `.blox/project.toml`.
#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Config {
    name: Option<String>,
    top: Option<String>,
    lpf: Option<String>,
    ldc: Option<String>,
    bitstream: Option<String>,
    device: String,
    package: String,
    speed: String,
    idcode: String,
    vunit: bool,
    tasks: BTreeMap<String, String>,
    simulation: crate::sim::Config,
    reports: Vec<String>,
}

#[derive(Clone, Debug, Default)]
pub struct Project {
    pub root: PathBuf,
    pub name: String,
    pub top: Option<String>,
    /// `.blox/project.toml`, when there is one
    pub config: Option<PathBuf>,
    pub lpf: Option<PathBuf>,
    pub ldc: Option<PathBuf>,
    pub target: Target,
    /// where the build puts the bitstream (it may not be there yet)
    pub bitstream: Option<PathBuf>,
    /// the shell commands of the project by name; `build`, `test` and
    /// `clean` have keys of their own
    pub tasks: Vec<(String, String)>,
    /// `.blox/board.toml`: the interfaces to the board (boardcfg.rs)
    pub board: crate::boardcfg::BoardCfg,
    pub vhdl_ls: Option<PathBuf>,
    /// library name in vhdl_ls.toml (`src`), `defaultlib` without one
    pub library: String,
    /// files listed by vhdl_ls.toml
    pub ls_files: Vec<PathBuf>,
    /// the files of the build, when something says which they are
    pub built: Vec<PathBuf>,
    /// where VHDL is looked for when nothing lists the files
    pub source_dirs: Vec<PathBuf>,
    pub testbenches: Vec<PathBuf>,
    /// the testbenches run under VUnit
    pub vunit: bool,
    /// the reports of its build (nextpnr.rs)
    pub reports: Vec<PathBuf>,
    /// how the testbenches are run by `:simulate`
    pub simulation: crate::sim::Config,
    /// the tables of `.blox/project.toml` that are for an addon: `[name]`
    pub settings: BTreeMap<String, toml::Value>,
    /// what an addon knows of it besides
    #[allow(dead_code)]
    pub addon: crate::addon::Project,
    pub problems: Vec<Problem>,
}

/// `a/./b/../c` -> `a/c` without touching the file system.
pub fn normalize(p: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for c in p.components() {
        match c {
            Component::ParentDir => {
                if !out.pop() {
                    out.push("..");
                }
            }
            Component::CurDir => {}
            c => out.push(c.as_os_str()),
        }
    }
    out
}

pub(crate) fn canon(p: &Path) -> PathBuf {
    std::fs::canonicalize(p).unwrap_or_else(|_| normalize(&std::path::absolute(p).unwrap_or_else(|_| p.to_path_buf())))
}

/// Folders without sources of the project in them.
const SKIP: &[&str] = &["build", "target", "node_modules", "vunit_out", "__pycache__"];

/// The files under `dir` that `want` takes, by name; hidden folders and
/// those of builds left out.
pub(crate) fn files_under(dir: &Path, want: &dyn Fn(&Path) -> bool, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    let mut v: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
    v.sort();
    for p in v {
        if p.is_dir() {
            let name = p.file_name().map(|n| n.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
            if !name.starts_with('.') && !SKIP.contains(&name.as_str()) && !crate::workspace::loops_back(&p) {
                files_under(&p, want, out);
            }
        } else if want(&p) {
            out.push(p);
        }
    }
}

pub(crate) fn is_vhdl(p: &Path) -> bool {
    p.extension().is_some_and(|e| e.eq_ignore_ascii_case("vhd") || e.eq_ignore_ascii_case("vhdl"))
}

/// The project folder at or above `start`: an addon's kind of project, else
/// the nearest folder with a `.blox/project.toml` or a `vhdl_ls.toml`.
pub fn find_root(start: &Path) -> Option<PathBuf> {
    let start = canon(start);
    let dirs: Vec<&Path> = start.ancestors().collect();
    if let Some(d) = crate::addon::find_root(&dirs) {
        return Some(d);
    }
    let ours = |d: &Path| d.join(FILE).is_file() || (d.join("vhdl_ls.toml").is_file() && !d.join("vhdl_libraries").is_dir());
    dirs.iter().find(|d| ours(d)).map(|d| d.to_path_buf())
}

impl Project {
    pub(crate) fn problem(&mut self, sev: PSev, msg: impl Into<String>, file: Option<&Path>) {
        self.problems.push(Problem { sev, msg: msg.into(), file: file.map(|f| f.to_path_buf()) });
    }

    pub fn rel_path(&self, p: &Path) -> String {
        let c = normalize(p);
        match c.strip_prefix(&self.root) {
            Ok(r) => r.display().to_string(),
            Err(_) => pathdiff(&c, &self.root),
        }
    }

    pub fn inside(&self, p: &Path) -> bool {
        normalize(p).starts_with(&self.root)
    }

    pub fn load(root: &Path) -> Project {
        let root = canon(root);
        let mut p = Project { root: root.clone(), library: "defaultlib".into(), source_dirs: vec![root.clone()], ..Default::default() };
        p.name = root.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        p.read_config();
        let (board, bad) = crate::boardcfg::load(&root);
        p.board = board;
        if let Some(e) = bad {
            p.problem(PSev::Error, e, Some(&crate::boardcfg::path(&root)));
        }
        p.read_vhdl_ls();
        crate::addon::load_project(&mut p);
        crate::addons::all().for_each(|a| a.load_project(&mut p));
        if p.testbenches.is_empty() {
            p.testbenches = p.vhdl_files().into_iter().filter(|f| p.is_testbench(f)).collect();
        }
        p.problems.sort_by_key(|a| std::cmp::Reverse(a.sev));
        p
    }

    /// blox's own part of the file; the tables with an addon's name go to
    /// `settings`, for it.
    fn parse_config(&mut self, text: &str) -> Result<Config, toml::de::Error> {
        let all: toml::Table = toml::from_str(text)?;
        let (addons, own): (toml::Table, toml::Table) = all.into_iter().partition(|(k, v)| v.is_table() && !["tasks", "simulation"].contains(&k.as_str()));
        for (name, v) in addons {
            if !crate::addons::WITH.iter().any(|(n, _, _)| *n == name) {
                self.problem(PSev::Warning, format!("{FILE}: [{name}] is not blox's, and this blox has no addon of that name"), Some(&self.root.join(FILE)));
            }
            self.settings.insert(name, v);
        }
        // (from the text, for the line of a mistake)
        if self.settings.is_empty() { toml::from_str(text) } else { own.try_into() }
    }

    fn read_config(&mut self) {
        let f = self.root.join(FILE);
        let c = match crate::vhdfile::if_there(&f).and_then(|t| t.map(|t| self.parse_config(&t).map_err(|e| format!("{FILE}: {e}"))).transpose()) {
            Ok(None) => return,
            Ok(Some(c)) => c,
            Err(e) => {
                self.config = Some(f.clone());
                return self.problem(PSev::Error, e, Some(&f));
            }
        };
        self.config = Some(f.clone());
        if let Some(n) = c.name {
            self.name = n;
        }
        self.top = c.top;
        let mut file = |key: &str, v: Option<String>| {
            let v = v?;
            let at = normalize(&self.root.join(&v));
            if !at.is_file() {
                self.problem(PSev::Error, format!("{FILE}: {key} = {v}: not found"), Some(&f));
                return None;
            }
            Some(at)
        };
        let (lpf, ldc) = (file("lpf", c.lpf), file("ldc", c.ldc));
        (self.lpf, self.ldc) = (lpf, ldc);
        self.target = Target { device: c.device, package: c.package, speed: c.speed, idcode: c.idcode, text: String::new() };
        self.bitstream = c.bitstream.map(|b| normalize(&self.root.join(b)));
        self.vunit = c.vunit;
        self.tasks = c.tasks.into_iter().collect();
        self.simulation = c.simulation;
        self.reports = c.reports.iter().map(|r| normalize(&self.root.join(r))).collect();
    }

    fn read_vhdl_ls(&mut self) {
        let f = self.root.join("vhdl_ls.toml");
        if !f.is_file() {
            return;
        }
        self.vhdl_ls = Some(f.clone());
        let Some(text) = crate::vhdfile::text(&f) else { return };
        let v: toml::Value = match text.parse() {
            Ok(v) => v,
            Err(e) => {
                self.problem(PSev::Error, format!("vhdl_ls.toml: {e}"), Some(&f));
                return;
            }
        };
        let Some(libs) = v.get("libraries").and_then(|l| l.as_table()) else { return };
        let mut first = true;
        for (name, lib) in libs {
            if first {
                self.library = name.clone();
                first = false;
            }
            for pat in lib.get("files").and_then(|x| x.as_array()).into_iter().flatten().filter_map(|x| x.as_str()) {
                let full = self.root.join(pat);
                let mut n = 0;
                if let Ok(g) = glob::glob(&full.to_string_lossy()) {
                    for e in g.flatten() {
                        if e.is_file() {
                            self.ls_files.push(normalize(&e));
                            n += 1;
                        }
                    }
                }
                if n == 0 {
                    self.problem(PSev::Warning, format!("vhdl_ls.toml: {pat} matches no file"), Some(&f));
                }
            }
        }
    }

    /// By its place (`sim/`, `tb/`) or its name (`x_tb.vhd`, `tb_x.vhd`).
    pub fn is_testbench(&self, f: &Path) -> bool {
        let rel = f.strip_prefix(&self.root).unwrap_or(f);
        let dir = rel.parent().is_some_and(|d| d.components().any(|c| ["sim", "tb", "testbench", "testbenches"].iter().any(|n| c.as_os_str().eq_ignore_ascii_case(n))));
        let stem = rel.file_stem().map(|s| s.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
        dir || stem.ends_with("_tb") || stem.starts_with("tb_")
    }

    /// Every VHDL file of the project: what is built, plus what vhdl_ls sees.
    pub fn vhdl_files(&self) -> Vec<PathBuf> {
        let mut set: BTreeSet<PathBuf> = BTreeSet::new();
        let mut out = Vec::new();
        // no file list at all: what there is
        let mut scanned = Vec::new();
        if self.built.is_empty() && self.ls_files.is_empty() {
            for d in &self.source_dirs {
                files_under(d, &is_vhdl, &mut scanned);
            }
        }
        for f in self.built.iter().chain(&self.ls_files).chain(&self.testbenches).chain(&scanned) {
            let c = canon(f);
            if set.insert(c.clone()) {
                out.push(c);
            }
        }
        out
    }

    /// Files of the build, when something lists them.
    pub fn built_files(&self) -> Vec<PathBuf> {
        self.built.iter().map(|f| canon(f)).collect()
    }

    /// The file that defines the top entity, if known.
    pub fn top_file(&self) -> Option<PathBuf> {
        let top = self.top.as_ref()?.to_ascii_lowercase();
        let re = regex::Regex::new(&format!(r"(?im)^\s*entity\s+{}\s+is\b", regex::escape(&top))).ok()?;
        self.vhdl_files().into_iter().find(|f| crate::vhdfile::text(f).is_some_and(|t| re.is_match(&t)))
    }

    /// The command of a task.
    pub fn task(&self, name: &str) -> Option<&str> {
        self.tasks.iter().find(|(n, _)| n == name).map(|(_, c)| c.as_str())
    }

    pub fn summary(&self) -> String {
        let mut v = vec![self.name.clone(), format!("top {}", self.top.as_deref().unwrap_or("?")), format!("{} {}", self.target.device, self.target.package).trim().to_string()];
        let (all, built) = (self.vhdl_files().len(), self.built.len());
        v.push(if built > 0 { format!("{all} VHDL files ({built} built)") } else { format!("{all} VHDL files") });
        v.retain(|x| !x.is_empty());
        v.join(" · ")
    }

    pub fn target_text(&self) -> String {
        let t = &self.target;
        if t.text.is_empty() { format!("{} {}", t.device, t.package).trim().to_string() } else { t.text.clone() }
    }
}

/// `:project init`: a `.blox/project.toml` to fill in, with what is known.
pub fn template(p: &Project, top: Option<&str>) -> String {
    let quoted = |s: &str| toml::Value::from(s).to_string();
    let constraint = |ext: &str| {
        let mut v = Vec::new();
        files_under(&p.root, &|f| f.extension().is_some_and(|e| e.eq_ignore_ascii_case(ext)), &mut v);
        v.first().map(|f| quoted(&p.rel_path(f)))
    };
    let mut o = String::from("# blox: this project (:project reload after a change)\n\n");
    o.push_str(&format!("name = {}\n", quoted(&p.name)));
    match top {
        Some(t) => o.push_str(&format!("top = {}\n", quoted(t))),
        None => o.push_str("# top = \"top\"\n"),
    }
    match constraint("lpf") {
        Some(f) => o.push_str(&format!("lpf = {f}\n")),
        None => o.push_str("# lpf = \"constraints/top.lpf\"\n"),
    }
    if let Some(f) = constraint("ldc") {
        o.push_str(&format!("ldc = {f}\n"));
    }
    o.push_str("# device = \"LFE5U-25F\"\n# package = \"CABGA256\"\n# speed = \"6\"\n");
    o.push_str("# what :program loads, once the build has written it\n# bitstream = \"build/top.bit\"\n\n");
    o.push_str("# shell commands, run in this folder: build (␣Bb), test (␣Bt), clean (␣Bc),\n# and any other name (:task <name>)\n[tasks]\n# build = \"make\"\n# test = \"make test\"\n# clean = \"make clean\"\n");
    o.push_str("\n# :simulate (␣BS): GHDL or NVC runs the testbench of the entity here\n# [simulation]\n# simulator = \"ghdl\"\n# stop = \"1 ms\"\n");
    o
}

/// The text of a vhdl_ls.toml with `pats` as the files of its library, one
/// per line; the rest, comments included, as it is. An error when the file
/// is there but not TOML: nothing to write then.
pub fn set_library_files(f: &Path, library: &str, pats: &[String]) -> Result<String, String> {
    use toml_edit::{Array, DocumentMut, Item, Table, Value};
    let old = match crate::vhdfile::if_there(f)? {
        Some(t) => t,
        None => "vhdl_standard = \"2008\"\npreferred_case = \"lower\"\n".into(),
    };
    let mut doc: DocumentMut = old.parse().map_err(|e| format!("{} is not written, it cannot be read as it is: {e}", f.display()))?;
    let lib = if library == "defaultlib" { "src" } else { library };
    let mut files = Array::new();
    for p in pats {
        let mut v = Value::from(p.as_str());
        v.decor_mut().set_prefix("\n  ");
        files.push_formatted(v);
    }
    files.set_trailing_comma(!pats.is_empty());
    files.set_trailing(if pats.is_empty() { "" } else { "\n" });
    let libs = doc.entry("libraries").or_insert_with(|| {
        let mut t = Table::new();
        t.set_implicit(true);
        Item::Table(t)
    });
    let libs = libs.as_table_like_mut().ok_or("vhdl_ls.toml: libraries is not a table")?;
    let entry = libs.entry(lib).or_insert_with(|| Item::Table(Table::new()));
    entry.as_table_like_mut().ok_or_else(|| format!("vhdl_ls.toml: libraries.{lib} is not a table"))?.insert("files", Item::Value(Value::Array(files)));
    Ok(doc.to_string())
}

/// The same with one more after those it has, laid out as they are. None:
/// there is no such file, or no list in it, and so nothing to add to.
#[allow(dead_code)]
pub fn add_library_file(f: &Path, library: &str, pat: &str) -> Result<Option<String>, String> {
    use toml_edit::{DocumentMut, Value};
    let Some(old) = crate::vhdfile::if_there(f)? else { return Ok(None) };
    let mut doc: DocumentMut = old.parse().map_err(|e| format!("{} is not written, it cannot be read as it is: {e}", f.display()))?;
    let list = doc.get_mut("libraries").and_then(|l| l.get_mut(library)).and_then(|l| l.get_mut("files")).and_then(|l| l.as_array_mut());
    let Some(list) = list else { return Ok(None) };
    let mut v = Value::from(pat);
    // a comment after the last one stays there
    let end = list.trailing().as_str().unwrap_or("").to_string();
    let (after, end) = end.rsplit_once('\n').filter(|e| e.0.contains('#')).map_or((String::new(), None), |(a, e)| (a.to_string(), Some(format!("\n{e}"))));
    match list.iter().last().and_then(|l| l.decor().prefix()).and_then(|p| p.as_str()) {
        // (what is before the last one: a comment there is that one's)
        Some(p) if p.contains('\n') => v.decor_mut().set_prefix(format!("{after}\n{}", p.rsplit('\n').next().unwrap_or(""))),
        _ if !list.is_empty() => v.decor_mut().set_prefix(" "),
        _ => {}
    }
    if let (Some(end), true) = (end, v.decor().prefix().and_then(|p| p.as_str()).is_some_and(|p| p.contains('\n'))) {
        list.set_trailing(end);
    }
    list.push_formatted(v);
    Ok(Some(doc.to_string()))
}

/// `target` relative to `base` (`../libs/x`).
fn pathdiff(target: &Path, base: &Path) -> String {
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
