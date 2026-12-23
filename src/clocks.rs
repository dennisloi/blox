//! The clocks of an architecture, and the signals that go from what one of
//! them clocks to what another one does. What a single clock runs: a clocked
//! process, an instance with one clock connected. Assignments and processes
//! without a clock pass on what they read.

use crate::analysis::{Diag, Sev};
use crate::compile::Compiled;
use crate::design::{width_of, Env, Index, Width};
use crate::diagram::nets::{is_clock, is_reset};
use crate::doc::{Block, Doc, Node, NodeKind};
use crate::drivers::{names, target_field};
use crate::template::Cat;
use crate::widths::{architecture, entity_of, inside};
use std::collections::{BTreeMap, BTreeSet, HashMap};

/// How a signal arrives at the other clock.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum How {
    /// used as it is
    Direct,
    /// several bits, into registers of their own: they may arrive apart
    Bus,
    /// one register takes it, and what that has is used at once
    Once,
    /// one register takes it, and nothing else reads it
    Register,
    /// a bus that changes one bit at a time
    Gray,
    /// read only when something that crossed before it says so
    Held,
}

impl How {
    /// A word when there is something wrong with it, and what it is.
    pub fn says(self) -> (Option<&'static str>, &'static str) {
        match self {
            How::Direct => (Some("DIRECT"), "used as it is"),
            How::Bus => (Some("BUS"), "into registers, but its bits may arrive apart"),
            How::Once => (Some("ONCE"), "into one register only: a second lets it settle"),
            How::Register => (None, "into a register first"),
            How::Gray => (None, "gray code, into registers"),
            How::Held => (None, "taken when a signal that crossed says so"),
        }
    }
}

/// What drives a signal that crosses.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Source {
    /// registers (or an instance)
    Clocked,
    /// logic behind registers of that clock
    Logic,
    /// logic of several clocks
    Mixed,
}

pub struct Crossing {
    pub signal: String,
    pub from: String,
    pub to: String,
    pub how: How,
    /// what reads it, and the row where
    pub by: String,
    pub row: u64,
    /// all of those rows, and the processes / instances they are in
    pub rows: Vec<u64>,
    pub readers: Vec<u64>,
    pub source: Source,
    /// it is read under a condition of no known clock: that may make it safe
    pub unsure: bool,
    /// the clocks as they are called there, and their edges
    pub clocks: [Edge; 2],
}

/// `rising_edge(clk_i)`
#[derive(Clone, Debug, PartialEq)]
pub struct Edge {
    pub clock: String,
    pub falling: bool,
}

pub struct Clock {
    pub name: String,
    /// the processes and instances it runs, by name
    pub runs: Vec<String>,
    /// one of them
    pub row: u64,
}

#[derive(Default)]
pub struct Clocks {
    pub clocks: Vec<Clock>,
    pub crossings: Vec<Crossing>,
}

/// A process, an instance or an assignment.
struct Part {
    name: String,
    row: u64,
    clock: Option<String>,
    falling: bool,
    instance: bool,
    reads: Vec<Read>,
    writes: BTreeSet<String>,
    under: Under,
}

struct Read {
    signal: String,
    row: u64,
    how: How,
    /// what it goes into (nothing: a condition, or an instance)
    into: Vec<String>,
    /// the signals in the conditions around
    when: Vec<String>,
}

/// The branches of if-generates something is in: (which, its branch).
type Under = Vec<(u64, usize)>;

/// Can two things be there at the same time?
fn together(a: &Under, b: &Under) -> bool {
    a.iter().all(|x| b.iter().all(|y| x.0 != y.0 || x.1 == y.1))
}

fn block(n: &Node) -> Option<&Block> {
    match &n.kind {
        NodeKind::Block(b) => Some(b),
        NodeKind::Raw(_) => None,
    }
}

fn base(text: &str) -> String {
    text.trim().chars().take_while(|c| c.is_alphanumeric() || *c == '_').collect::<String>().to_ascii_lowercase()
}

/// `rising_edge(clk)`, `clk'event`: the clocks in a condition.
fn edges(text: &str) -> Vec<String> {
    let low = text.to_ascii_lowercase();
    let mut out: Vec<String> = Vec::new();
    for w in ["rising_edge", "falling_edge"] {
        out.extend(low.match_indices(w).filter_map(|(i, _)| low[i + w.len()..].trim_start().strip_prefix('(')).map(base));
    }
    out.extend(low.match_indices("'event").map(|(i, _)| low[..i].rsplit(|c: char| !(c.is_alphanumeric() || c == '_')).next().unwrap_or("").to_string()));
    out.retain(|c| !c.is_empty());
    out
}

/// How the entity takes each of its inputs.
type Inputs = HashMap<String, How>;

/// The text of a file, as it is now.
pub type Text<'a> = &'a dyn Fn(&std::path::Path) -> Option<String>;

struct Reader<'a> {
    idx: &'a Index,
    env: Env,
    text: Text<'a>,
    /// instances inside instances, so far
    depth: usize,
    entities: HashMap<String, Inputs>,
    /// signals and ports, as written
    signals: HashMap<String, String>,
    parts: Vec<Part>,
    under: Under,
    /// the signals in the conditions around, and what is being assigned
    when: Vec<String>,
    into: Vec<String>,
    /// signals that are given a gray code
    gray: BTreeSet<String>,
    /// `clk_s <= clk_i`: the same clock
    same: HashMap<String, String>,
}

impl Reader<'_> {
    fn declared(&mut self, list: &[Node]) {
        for n in list {
            if let Some(b) = block(n).filter(|_| n.tpl().is_some_and(|t| t.cat == Cat::Section)) {
                self.declared(&b.bodies[0]);
            }
            let Some(d) = n.decl().filter(|d| matches!(d.t.id, "signal" | "port")) else { continue };
            self.signals.extend(d.name.split(',').map(|x| (x.trim().to_ascii_lowercase(), x.trim().to_string())));
        }
    }

    fn read(&self, text: &str, row: u64, how: How, p: &mut Part) {
        for n in names(text).into_iter().filter(|n| self.signals.contains_key(n)) {
            // (`q(0) & x`: how wide `x` is)
            let wide = || text.split('&').any(|x| base(x) == n && matches!(width_of(x.trim(), &self.env), Some(Width::Vec(k, _)) if k > 1));
            let how = if how == How::Register && wide() { How::Bus } else { how };
            p.reads.push(Read { signal: n, row, how, into: self.into.clone(), when: self.when.clone() });
        }
    }

    /// How the entity of an instance takes an input: from its architecture.
    fn takes(&mut self, unit: &str, port: &str) -> How {
        if !self.entities.contains_key(unit) {
            let found = self.inputs(unit).unwrap_or_default();
            self.entities.insert(unit.to_string(), found);
        }
        self.entities[unit].get(port).copied().unwrap_or(How::Direct)
    }

    fn inputs(&self, unit: &str) -> Option<Inputs> {
        let e = self.idx.entities.get(unit).filter(|e| !e.component && self.depth < 4)?;
        let doc = Doc { root: crate::import::import(&(self.text)(&e.file)?), ..Default::default() };
        let i = (0..doc.root.len()).find(|&i| block(&doc.root[i]).is_some_and(|b| b.tpl == "architecture" && b.fields[1].trim().eq_ignore_ascii_case(unit)))?;
        let mut r = Reader::new(&doc, i, self.idx, self.text, self.depth + 1)?;
        r.statements(&block(&doc.root[i])?.bodies[1]);
        let mut out = Inputs::new();
        for (x, _, how) in r.parts.iter().flat_map(|p| p.reads.iter().map(move |x| (&x.signal, x.row, if p.clock.is_none() { How::Direct } else { x.how }))) {
            out.entry(x.clone()).and_modify(|h| *h = how.min(*h)).or_insert(how);
        }
        Some(out)
    }

    /// The statements of a process.
    fn body(&mut self, list: &[Node], p: &mut Part, clocks: &mut Vec<String>) {
        for n in list {
            let Some(b) = block(n) else { continue };
            b.fields.iter().for_each(|f| clocks.extend(edges(f)));
            p.falling |= b.fields.iter().any(|f| f.to_ascii_lowercase().contains("falling_edge"));
            let outside = self.when.len();
            let to = target_field(b);
            if let Some(f) = to {
                let name = base(&b.fields[f]);
                // (`(a, b) <= x`: all of them)
                self.into = if b.fields[f].trim_start().starts_with('(') { names(&b.fields[f]) } else { vec![name.clone()] };
                self.into.retain(|t| self.signals.contains_key(t));
                let low = b.fields[1].to_ascii_lowercase();
                if low.contains("gray") || low.contains("xor") && ["shift_right", "srl", "downto 1"].iter().any(|w| low.contains(w)) {
                    self.gray.insert(name.clone());
                }
                // `q <= x`, `q(0) <= x`, `q <= q(0) & x`
                let copy = b.tpl == "assign" && {
                    let from = names(&b.fields[1]);
                    let others: Vec<&String> = from.iter().filter(|x| **x != name && !matches!(x.as_str(), "to" | "downto")).collect();
                    others.len() == 1 && b.fields[1].chars().all(|c| c.is_alphanumeric() || "_ &()".contains(c))
                };
                for (k, x) in b.fields.iter().enumerate().filter(|(k, _)| *k != f) {
                    self.read(x, n.id, if copy && k == 1 { How::Register } else { How::Direct }, p);
                }
                names(&b.fields[f]).iter().filter(|x| !self.into.contains(x)).for_each(|x| self.read(x, n.id, How::Direct, p));
                p.writes.extend(self.into.iter().cloned());
            } else if b.tpl == "varassign" || b.tpl == "condvar" {
                b.fields[1..].iter().for_each(|x| self.read(x, n.id, How::Direct, p));
            } else {
                b.fields.iter().for_each(|x| self.read(x, n.id, How::Direct, p));
                self.when.extend(b.fields.iter().flat_map(|x| names(x)).filter(|x| self.signals.contains_key(x) && !is_clock(x) && !is_reset(x)));
            }
            self.into.clear();
            b.bodies.iter().for_each(|l| self.body(l, p, clocks));
            self.when.truncate(outside);
        }
    }

    fn statements(&mut self, list: &[Node]) {
        for n in list {
            let Some(b) = block(n) else { continue };
            let outside = matches!(b.tpl.as_str(), "forgen" | "ifgen").then(|| {
                let env = inside(n, &self.env);
                std::mem::replace(&mut self.env, env)
            });
            let label = b.fields.first().map(|f| f.trim().to_string()).unwrap_or_default();
            let mut p = Part { name: label, row: n.id, clock: None, falling: false, instance: b.is_instance(), reads: Vec::new(), writes: BTreeSet::new(), under: self.under.clone() };
            match b.tpl.as_str() {
                "process" | "seqproc" | "seqproc_all" => {
                    if p.name.is_empty() {
                        p.name = "a process".into();
                    }
                    let mut clocks = if b.tpl == "process" { Vec::new() } else { vec![base(&b.fields[1])] };
                    b.bodies[1..].iter().for_each(|l| self.body(l, &mut p, &mut clocks));
                    clocks.sort();
                    clocks.dedup();
                    // (on two clocks: a model)
                    if clocks.len() < 2 {
                        p.clock = clocks.pop();
                        self.parts.push(p);
                    }
                }
                _ if b.is_instance() => {
                    let Some(e) = self.idx.entities.get(&b.unit()) else { continue };
                    let mut clocks = BTreeSet::new();
                    for a in b.bodies[1].iter() {
                        let Some(x) = block(a).filter(|x| x.tpl == "assoc") else { continue };
                        let formal = base(&x.fields[0]);
                        match e.ports.iter().find(|q| q.name == formal).map(|q| q.dir.as_str()) {
                            Some("in") if is_clock(&formal) => {
                                clocks.insert(base(&x.fields[1]));
                            }
                            Some("in") => {
                                let how = self.takes(&b.unit(), &formal);
                                self.read(&x.fields[1], a.id, how, &mut p);
                            }
                            Some("out" | "buffer") if self.signals.contains_key(&base(&x.fields[1])) => {
                                p.writes.insert(base(&x.fields[1]));
                            }
                            _ => {}
                        }
                    }
                    // (with two: it is made to go between them)
                    if clocks.len() == 1 {
                        p.clock = clocks.pop_first();
                        self.parts.push(p);
                    }
                }
                _ if target_field(b).is_some() => {
                    if b.tpl == "assign" && b.fields.iter().all(|f| f.trim().chars().all(|c| c.is_alphanumeric() || c == '_')) {
                        self.same.insert(base(&b.fields[0]), base(&b.fields[1]));
                    }
                    self.body(std::slice::from_ref(n), &mut p, &mut Vec::new());
                    self.parts.push(p);
                }
                "forgen" => {
                    self.declared(&b.bodies[0]);
                    self.statements(&b.bodies[1]);
                }
                "ifgen" => {
                    self.declared(&b.bodies[0]);
                    let others: Vec<&Block> = b.bodies[2].iter().filter_map(block).filter(|x| x.bodies.len() == 2).collect();
                    others.iter().for_each(|x| self.declared(&x.bodies[0]));
                    for (k, l) in [&b.bodies[1], &b.bodies[3]].into_iter().chain(others.iter().map(|x| &x.bodies[1])).enumerate() {
                        self.under.push((n.id, k));
                        self.statements(l);
                        self.under.pop();
                    }
                }
                _ => b.bodies.iter().for_each(|l| self.statements(l)),
            }
            if let Some(e) = outside {
                self.env = e;
            }
        }
    }

    /// The name a clock comes from.
    fn clock(&self, name: &str) -> String {
        let mut at = name;
        for _ in 0..self.same.len() {
            match self.same.get(at) {
                Some(x) => at = x,
                None => break,
            }
        }
        self.signals.get(at).cloned().unwrap_or_else(|| at.to_string())
    }
}

impl<'a> Reader<'a> {
    /// For the architecture that is root node `i` of the file.
    fn new(doc: &Doc, i: usize, idx: &'a Index, text: Text<'a>, depth: usize) -> Option<Reader<'a>> {
        let n = &doc.root[i];
        let b = block(n).filter(|b| b.tpl == "architecture")?;
        let entity = entity_of(doc, b, i);
        let mut r = Reader { idx, env: architecture(n, &entity, idx), text, depth, entities: HashMap::new(), signals: HashMap::new(), parts: Vec::new(), under: Under::new(), when: Vec::new(), into: Vec::new(), gray: BTreeSet::new(), same: HashMap::new() };
        match doc.root.iter().filter_map(block).find(|e| e.tpl == "entity" && e.fields[0].trim().eq_ignore_ascii_case(&entity)) {
        Some(e) => r.declared(&e.bodies[1]),
        None => r.signals.extend(idx.entities.get(&entity).into_iter().flat_map(|e| e.ports.iter().map(|p| (p.name.clone(), p.name.clone())))),
        }
        r.declared(&b.bodies[0]);
        Some(r)
    }
}

/// Does an entity take an input into a register of its own, and use only that
/// (a synchroniser)? For addons.
#[cfg_attr(not(blox_addon), allow(dead_code))]
pub fn synchronises(unit: &str, idx: &Index, text: Text) -> bool {
    let r = Reader { idx, env: Env::default(), text, depth: 0, entities: HashMap::new(), signals: HashMap::new(), parts: Vec::new(), under: Under::new(), when: Vec::new(), into: Vec::new(), gray: BTreeSet::new(), same: HashMap::new() };
    r.inputs(unit).is_some_and(|i| i.values().any(|h| *h == How::Register))
}

/// The clocks of the architecture that is root node `i` of the file.
pub fn of(doc: &Doc, i: usize, idx: &Index, text: Text) -> Clocks {
    let (Some(mut r), Some(b)) = (Reader::new(doc, i, idx, text, 0), block(&doc.root[i])) else { return Clocks::default() };
    r.statements(&b.bodies[1]);
    let clocks: Vec<Option<String>> = r.parts.iter().map(|p| p.clock.as_ref().map(|c| r.clock(c))).collect();

    // which clocks a signal comes from
    let mut from: HashMap<&str, BTreeSet<(&str, Under)>> = HashMap::new();
    for (p, c) in r.parts.iter().zip(&clocks) {
        if let Some(c) = c {
            p.writes.iter().for_each(|w| {
                from.entry(w).or_default().insert((c, p.under.clone()));
            });
        }
    }
    loop {
        let mut more = false;
        for (p, _) in r.parts.iter().zip(&clocks).filter(|(_, c)| c.is_none()) {
            let mut all: BTreeSet<(&str, Under)> = BTreeSet::new();
            for (c, u) in p.reads.iter().filter_map(|x| from.get(x.signal.as_str())).flatten().filter(|(_, u)| together(u, &p.under)) {
                let mut u: Under = u.iter().chain(&p.under).copied().collect();
                u.sort();
                u.dedup();
                all.insert((c, u));
            }
            for w in &p.writes {
                let has = from.entry(w).or_default();
                let before = has.len();
                has.extend(all.iter().cloned());
                more |= has.len() > before;
            }
        }
        if !more {
            break;
        }
    }

    let mut out = Clocks::default();
    for (p, c) in r.parts.iter().zip(&clocks) {
        let Some(c) = c else { continue };
        match out.clocks.iter_mut().find(|x| x.name == *c) {
            Some(x) => x.runs.push(p.name.clone()),
            None => out.clocks.push(Clock { name: c.clone(), runs: vec![p.name.clone()], row: p.row }),
        }
    }
    // each signal once for each pair of clocks: the worst way it is read
    let sees = Sees { r: &r, clocks: &clocks, from: &from };
    let mut all: BTreeMap<(String, String, String), Crossing> = BTreeMap::new();
    let mut arrived: HashMap<(String, String), BTreeSet<&str>> = HashMap::new();
    for (p, c) in r.parts.iter().zip(&clocks) {
        let Some(c) = c else { continue };
        for x in p.reads.iter().filter(|x| !is_clock(&x.signal) && !is_reset(&x.signal)) {
            for (a, _) in from.get(x.signal.as_str()).into_iter().flatten().filter(|(a, u)| *a != c && together(u, &p.under)) {
                let safe = arrived.entry((a.to_string(), c.clone())).or_insert_with(|| sees.arrived(a, c));
                let held = |x: &Read| x.how != How::Register && x.when.iter().any(|w| safe.contains(w.as_str()));
                // (read once in all that this clock runs)
                let times = || sees.on(c).filter(|q| together(&q.under, &p.under)).flat_map(|q| &q.reads).filter(|y| y.signal == x.signal && !held(y)).count();
                let how = match x.how {
                    _ if held(x) => How::Held,
                    _ if times() != 1 => How::Direct,
                    How::Bus if r.gray.contains(&x.signal) || x.signal.contains("gray") => How::Gray,
                    How::Register if sees.used_at_once(x, c) => How::Once,
                    how => how,
                };
                let entry = all.entry((x.signal.clone(), a.to_string(), c.clone())).or_insert_with(|| {
                    let (source, clock) = sees.source(&x.signal, a);
                    let to = Edge { clock: p.clock.clone().unwrap_or_default(), falling: p.falling };
                    Crossing { signal: r.signals[&x.signal].clone(), from: a.to_string(), to: c.clone(), how, by: p.name.clone(), row: x.row, rows: vec![], readers: vec![], unsure: false, source, clocks: [clock, to].map(|e| Edge { clock: r.signals.get(&e.clock).cloned().unwrap_or(e.clock), ..e }) }
                });
                entry.how = entry.how.min(how);
                entry.unsure |= x.when.iter().any(|w| from.get(w.as_str()).is_none_or(|l| l.is_empty()));
                entry.rows.push(x.row);
                if !entry.readers.contains(&p.row) {
                    entry.readers.push(p.row);
                }
            }
        }
    }
    out.crossings = all.into_values().collect();
    out.crossings.sort_by(|a, b| (a.how, &a.from, &a.to, &a.signal).cmp(&(b.how, &b.from, &b.to, &b.signal)));
    out
}

/// The parts of an architecture and what is known of their clocks.
struct Sees<'a> {
    r: &'a Reader<'a>,
    clocks: &'a [Option<String>],
    from: &'a HashMap<&'a str, BTreeSet<(&'a str, Under)>>,
}

impl<'a> Sees<'a> {
    /// What a clock runs.
    fn on(&self, clock: &'a str) -> impl Iterator<Item = &'a Part> + '_ {
        self.r.parts.iter().zip(self.clocks).filter(move |(_, c)| c.as_deref() == Some(clock)).map(|(p, _)| p)
    }

    /// The signals of clock `to` that come from one of `from` through a
    /// register: a request, an acknowledge.
    fn arrived(&self, from: &str, to: &str) -> BTreeSet<&'a str> {
        let mut out: BTreeSet<&str> = BTreeSet::new();
        let parts: Vec<&Part> = self.r.parts.iter().zip(self.clocks).filter(|(_, c)| c.as_deref().is_none_or(|c| c == to)).map(|(p, _)| p).collect();
        loop {
            let before = out.len();
            for p in &parts {
                for x in &p.reads {
                    // (an instance that is not looked into: taken for a synchroniser)
                    let crosses = (x.how == How::Register || p.instance && x.how != How::Bus) && p.clock.is_some() && self.from.get(x.signal.as_str()).is_some_and(|l| l.iter().any(|(c, _)| *c == from));
                    if crosses || out.contains(x.signal.as_str()) {
                        // (a condition says nothing)
                        let to = if p.instance { Vec::from_iter(&p.writes) } else { Vec::from_iter(&x.into) };
                        out.extend(to.into_iter().filter_map(|t| self.r.signals.get_key_value(t)).map(|(k, _)| k.as_str()));
                    }
                }
            }
            if out.len() == before {
                return out;
            }
        }
    }

    /// Is the register that takes it read by more than the next register?
    fn used_at_once(&self, x: &Read, clock: &str) -> bool {
        let [t] = &x.into[..] else { return false };
        if !matches!(width_of(t, &self.r.env), Some(Width::Bit)) {
            return false;
        }
        let reads = self.r.parts.iter().zip(self.clocks).flat_map(|(p, c)| p.reads.iter().filter(|y| y.signal == *t).map(move |y| c.as_deref() == Some(clock) && y.how == How::Register));
        reads.fold(false, |bad, fine| bad || !fine)
    }

    /// What drives a signal, and with which clock.
    fn source(&self, signal: &str, from: &str) -> (Source, Edge) {
        let drives = |p: &&(&Part, &Option<String>)| p.0.writes.contains(signal);
        let all: Vec<(&Part, &Option<String>)> = self.r.parts.iter().zip(self.clocks).collect();
        let source = if all.iter().filter(drives).all(|p| p.1.is_some()) {
            Source::Clocked
        } else if self.from.get(signal).is_some_and(|l| l.iter().all(|(c, _)| *c == from)) {
            Source::Logic
        } else {
            Source::Mixed
        };
        let mine = |p: &&(&Part, &Option<String>)| p.1.as_deref() == Some(from);
        let by = all.iter().filter(mine).find(drives).or(all.iter().find(mine));
        (source, Edge { clock: by.and_then(|p| p.0.clock.clone()).unwrap_or(from.to_string()), falling: by.is_some_and(|p| p.0.falling) })
    }
}

/// Buses that go from one clock to another bit by bit.
pub fn check(doc: &Doc, compiled: &Compiled, idx: &Index) -> Vec<Diag> {
    let mut out = Vec::new();
    for i in 0..doc.root.len() {
        // (inside the instances is not looked at: too slow for every key)
        for x in of(doc, i, idx, &|_| None).crossings.iter().filter(|x| x.how == How::Bus && !x.unsure) {
            let Some(nl) = compiled.map.get(&x.row) else { continue };
            let (Some((line, col)), Some((end_line, end_col))) = (nl.place(1, 0), nl.place(1, usize::MAX)) else { continue };
            out.push(Diag { line, col, end_line, end_col, msg: format!("{} comes from {} bit by bit: with {} its bits may arrive apart (␣ca)", x.signal, x.from, x.to), sev: Sev::Warning });
        }
    }
    out
}
