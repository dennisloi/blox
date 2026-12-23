//! Design index: entities with their ports, architectures with their
//! signals, instances and generates, over all files of the project.
//!
//! It resolves the names used in constraint files (`inst/sub_inst/net[3]`)
//! and completes them, and shows the instance hierarchy. A file is read from vhdl_lang's syntax tree ([`tree`]), a half
//! typed one by a token scanner ([`scan`]). Not an elaborator, but each
//! instance is seen with its own generics ([`eval`]).

mod eval;
mod index;
mod scan;
mod tree;
mod width;

pub use eval::{eval, groups, range_of, shape_of, split_type, truth, Env, Names, Range};
pub use width::{base_of, conflicts, elements_of, literals, literals_of, parts_of, width_of, width_of_type, Width};
pub use index::{Index, Row, Turn};
// (for addons)
#[cfg_attr(not(blox_addon), allow(unused_imports))]
pub use index::{plain_name, Net, Place};

use crate::signature::Signature;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

#[derive(Clone, Debug, PartialEq)]
pub enum Shape {
    Bit,
    /// (left, right) as declared: (7, 0) for `7 downto 0`
    Vec(i64, i64),
    /// a null range (`-1 downto 0`): no bits
    Empty,
    /// a vector whose range isn't a constant, a record, an array...
    Unknown,
}

impl Shape {
    pub fn width(&self) -> Option<usize> {
        match self {
            Shape::Bit => Some(1),
            Shape::Vec(l, r) => Some((l - r).unsigned_abs() as usize + 1),
            Shape::Empty => Some(0),
            Shape::Unknown => None,
        }
    }

    pub fn contains(&self, i: i64) -> bool {
        match self {
            Shape::Vec(l, r) => i >= (*l).min(*r) && i <= (*l).max(*r),
            Shape::Unknown => true,
            Shape::Bit | Shape::Empty => false,
        }
    }

    pub fn is_bit(&self) -> bool {
        *self == Shape::Bit
    }
}

#[derive(Clone, Debug)]
pub struct Sig {
    pub name: String,
    /// in / out / inout / buffer for ports, "" for signals
    pub dir: String,
    pub ty: String,
    pub shape: Shape,
    pub line: u32,
    /// declared in a generate or a block: those around it, outermost first
    /// (indices in [`Arch::gens`])
    pub scope: Vec<usize>,
}

#[derive(Clone, Debug)]
pub struct Generic {
    pub name: String,
    pub ty: String,
    pub default: Option<String>,
}

#[derive(Clone, Debug)]
pub struct Entity {
    pub name: String,
    pub file: PathBuf,
    pub line: u32,
    pub ports: Vec<Sig>,
    pub generics: Vec<Generic>,
    /// only a component declaration: the entity is elsewhere, or a black box
    pub component: bool,
    /// packages of its `use` clauses
    pub uses: Vec<String>,
    /// what it declares; with the generics and the ports after `Index::build`
    pub names: Arc<Names>,
    /// what it sees, its generics at their defaults (`Index::build`)
    pub env: Env,
}

impl Entity {
    fn new(name: &str, file: &Path, line: u32) -> Entity {
        Entity { name: name.to_string(), file: file.to_path_buf(), line, ports: vec![], generics: vec![], component: false, uses: vec![], names: Default::default(), env: Default::default() }
    }
}

#[derive(Clone, Debug)]
pub struct Inst {
    pub label: String,
    /// entity or component name (lower case)
    pub unit: String,
    /// `entity work.x(rtl)`: the architecture it names
    pub arch: Option<String>,
    /// the generates and blocks around it, outermost first (indices in
    /// [`Arch::gens`])
    pub scope: Vec<usize>,
    pub line: u32,
    /// generic map and port map: (formal, actual); formal None = positional
    pub generics: Vec<(Option<String>, String)>,
    pub ports: Vec<(Option<String>, String)>,
}

/// A for-generate, one branch of an if- or case-generate, or a block.
#[derive(Clone, Debug, PartialEq)]
pub struct Gen {
    pub label: String,
    pub kind: GenKind,
}

#[derive(Clone, Debug, PartialEq)]
pub enum GenKind {
    /// the loop variable and its range as written
    For { var: String, range: String },
    /// built when `cond` holds (None: `else`) and none of `before` does
    If { before: Vec<String>, cond: Option<String> },
    Block,
}

#[derive(Clone, Debug)]
pub struct Arch {
    pub name: String,
    pub entity: String,
    pub file: PathBuf,
    pub signals: Vec<Sig>,
    pub insts: Vec<Inst>,
    pub gens: Vec<Gen>,
    /// signal assignments (concurrent and in processes)
    pub assigns: Vec<Assign>,
    /// processes, in order
    pub procs: Vec<Proc>,
    /// where the statement part starts: the `begin` (in chars)
    pub begin_pos: Option<usize>,
    pub uses: Vec<String>,
    /// its constants, types and signals
    pub names: Arc<Names>,
    /// what it sees, the generics at their defaults (`Index::build`)
    pub env: Env,
}

impl Arch {
    pub fn new(name: &str, entity: &str, file: &Path) -> Arch {
        Arch {
            name: name.to_string(),
            entity: entity.to_string(),
            file: file.to_path_buf(),
            signals: vec![],
            insts: vec![],
            gens: vec![],
            assigns: vec![],
            procs: vec![],
            begin_pos: None,
            uses: vec![],
            names: Default::default(),
            env: Default::default(),
        }
    }
}

/// `target <= expression;` (targets: one, or the names of an aggregate)
#[derive(Clone, Debug)]
pub struct Assign {
    pub targets: Vec<String>,
    /// what it reads: the expression, with the selector of `with … select`
    pub rhs: String,
    pub scope: Vec<usize>,
    /// inside process n (else concurrent)
    pub process: Option<usize>,
}

/// A process: its label (if any) and what it reads (its body as written).
#[derive(Clone, Debug)]
pub struct Proc {
    pub label: Option<String>,
    pub line: u32,
    pub scope: Vec<usize>,
    /// from the sensitivity list to `end process`
    pub body: String,
}

/// A package's declarations; a body's too (the values of deferred constants).
#[derive(Clone, Debug)]
pub struct Package {
    pub name: String,
    pub body: bool,
    pub names: Names,
}

#[derive(Clone, Debug, Default)]
pub struct FileIndex {
    pub entities: Vec<Entity>,
    pub archs: Vec<Arch>,
    pub packages: Vec<Package>,
    /// packages used (`use <lib>.<pkg>.all`, not ieee / std)
    pub uses: Vec<String>,
    /// identifier (lower case) -> as first written (`WIDTH`)
    pub spelling: HashMap<String, String>,
    /// the functions and procedures of its packages
    pub subprograms: Vec<Signature>,
    /// from the syntax tree (else by the scanner: it has a syntax error)
    #[cfg_attr(not(test), allow(dead_code))]
    pub parsed: bool,
}

impl FileIndex {
    fn uses(&mut self, list: &[String]) {
        for u in list {
            if !self.uses.contains(u) {
                self.uses.push(u.clone());
            }
        }
    }

    fn arch(&mut self, mut a: Arch, d: scan::Decls) {
        a.signals = d.signals;
        a.names = d.names.into();
        self.uses(&a.uses);
        self.comps(d.comps);
        self.archs.push(a);
    }

    fn package(&mut self, p: Package, comps: Vec<Entity>) {
        self.comps(comps);
        self.packages.push(p);
    }

    /// Components describe the ports of a unit whose entity is not here.
    fn comps(&mut self, comps: Vec<Entity>) {
        for c in comps {
            if !self.entities.iter().any(|e| e.name == c.name) {
                self.entities.push(c);
            }
        }
    }
}

fn add_use(uses: &mut Vec<String>, lib: &str, pkg: &str) {
    if !matches!(lib, "ieee" | "std" | "vunit_lib" | "osvvm") && !uses.iter().any(|u| u == pkg) {
        uses.push(pkg.to_string());
    }
}

/// The condition of `when choices =>` in `case on generate` (None: others).
fn choice(on: &str, choices: &str) -> Option<String> {
    (choices.trim() != "others").then(|| choices.split('|').map(|c| format!("({on})=({})", c.trim())).collect::<Vec<_>>().join(" or "))
}

pub fn parse(text: &str, file: &Path) -> FileIndex {
    let (toks, spelling) = scan::tokenize(text);
    let mut out = tree::read(text, &toks, file).unwrap_or_else(|| scan::read(&toks, file));
    out.spelling = spelling;
    if !out.packages.is_empty() {
        out.subprograms = crate::signature::read(text);
    }
    out
}

/// The scanner alone, to compare the two.
#[cfg(test)]
pub fn scan_only(text: &str, file: &Path) -> FileIndex {
    scan::read(&scan::tokenize(text).0, file)
}

/// The names a file of a vendor library declares (large, and all of a kind:
/// the scanner is enough).
pub fn units(text: &str, file: &Path) -> Vec<String> {
    scan::read(&scan::tokenize(text).0, file).entities.into_iter().map(|e| e.name).collect()
}

pub fn range_text(s: &Shape) -> String {
    match s {
        Shape::Vec(l, r) if l >= r => format!("{l} downto {r}"),
        Shape::Vec(l, r) => format!("{l} to {r}"),
        Shape::Bit => "bit".into(),
        Shape::Empty => "empty".into(),
        Shape::Unknown => "?".into(),
    }
}

/// `name[3]` -> ("name", Some(3)); `name` -> ("name", None).
pub fn split_index(s: &str) -> (&str, Option<i64>) {
    match s.find('[') {
        Some(i) if s.ends_with(']') => (&s[..i], s[i + 1..s.len() - 1].trim().parse().ok()),
        _ => (s, None),
    }
}
