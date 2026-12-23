//! The clocks of an architecture, and the signals that go from what one of
//! them clocks to what another one does. What a single clock runs: a clocked
//! process, an instance with one clock connected. Assignments and processes
//! without a clock pass on what they read.

use crate::design::{width_of, Env, Index, Width};
use crate::diagram::nets::{is_clock, is_reset};
use crate::doc::{Block, Doc, Node, NodeKind};
use crate::drivers::{names, target_field};
use crate::template::Cat;
use crate::widths::{architecture, entity_of};
use std::collections::{BTreeMap, BTreeSet, HashMap};

/// How a signal arrives at the other clock.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum How {
    /// used as it is
    Direct,
    /// several bits, into registers of their own: they may arrive apart
    Bus,
    /// one register takes it, and nothing else reads it
    Register,
}

pub struct Crossing {
    pub signal: String,
    pub from: String,
    pub to: String,
    pub how: How,
    /// what reads it, and the row where
    pub by: String,
    pub row: u64,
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
    /// (signal, the row, how)
    reads: Vec<(String, u64, How)>,
    writes: BTreeSet<String>,
    under: Under,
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
            p.reads.push((n, row, how));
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
        for (x, _, how) in r.parts.iter().flat_map(|p| p.reads.iter().map(move |x| if p.clock.is_none() { (&x.0, x.1, How::Direct) } else { (&x.0, x.1, x.2) })) {
            out.entry(x.clone()).and_modify(|h| *h = how.min(*h)).or_insert(how);
        }
        Some(out)
    }

    /// The statements of a process.
    fn body(&self, list: &[Node], p: &mut Part, clocks: &mut Vec<String>) {
        for n in list {
            let Some(b) = block(n) else { continue };
            b.fields.iter().for_each(|f| clocks.extend(edges(f)));
            let to = target_field(b);
            if let Some(f) = to {
                let name = base(&b.fields[f]);
                // `q <= x`, `q(0) <= x`, `q <= q(0) & x`
                let copy = b.tpl == "assign" && {
                    let from = names(&b.fields[1]);
                    let others: Vec<&String> = from.iter().filter(|x| **x != name).collect();
                    others.len() == 1 && b.fields[1].chars().all(|c| c.is_alphanumeric() || "_ &()".contains(c))
                };
                for (k, x) in b.fields.iter().enumerate().filter(|(k, _)| *k != f) {
                    self.read(x, n.id, if copy && k == 1 { How::Register } else { How::Direct }, p);
                }
                names(&b.fields[f]).iter().skip(1).for_each(|x| self.read(x, n.id, How::Direct, p));
                if self.signals.contains_key(&name) {
                    p.writes.insert(name);
                }
            } else if b.tpl == "varassign" || b.tpl == "condvar" {
                b.fields[1..].iter().for_each(|x| self.read(x, n.id, How::Direct, p));
            } else {
                b.fields.iter().for_each(|x| self.read(x, n.id, How::Direct, p));
            }
            b.bodies.iter().for_each(|l| self.body(l, p, clocks));
        }
    }

    fn statements(&mut self, list: &[Node]) {
        for n in list {
            let Some(b) = block(n) else { continue };
            let label = b.fields.first().map(|f| f.trim().to_string()).unwrap_or_default();
            let mut p = Part { name: label, row: n.id, clock: None, reads: Vec::new(), writes: BTreeSet::new(), under: self.under.clone() };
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
        let mut r = Reader { idx, env: architecture(n, &entity, idx), text, depth, entities: HashMap::new(), signals: HashMap::new(), parts: Vec::new(), under: Under::new(), same: HashMap::new() };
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
    let r = Reader { idx, env: Env::default(), text, depth: 0, entities: HashMap::new(), signals: HashMap::new(), parts: Vec::new(), under: Under::new(), same: HashMap::new() };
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
            for (c, u) in p.reads.iter().filter_map(|(x, ..)| from.get(x.as_str())).flatten().filter(|(_, u)| together(u, &p.under)) {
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
    let mut all: BTreeMap<(String, String, String), Crossing> = BTreeMap::new();
    for (p, c) in r.parts.iter().zip(&clocks) {
        let Some(c) = c else { continue };
        for (x, row, how) in &p.reads {
            if is_clock(x) || is_reset(x) {
                continue;
            }
            // (read once in all that this clock runs)
            let times = r.parts.iter().zip(&clocks).filter(|(q, k)| k.as_ref() == Some(c) && together(&q.under, &p.under)).flat_map(|(q, _)| &q.reads).filter(|(y, ..)| y == x).count();
            let how = if times == 1 { *how } else { How::Direct };
            for (a, _) in from.get(x.as_str()).into_iter().flatten().filter(|(a, u)| *a != c && together(u, &p.under)) {
                let new = Crossing { signal: r.signals[x].clone(), from: a.to_string(), to: c.clone(), how, by: p.name.clone(), row: *row };
                all.entry((x.clone(), a.to_string(), c.clone())).and_modify(|o| if how < o.how { o.how = how }).or_insert(new);
            }
        }
    }
    out.crossings = all.into_values().collect();
    out.crossings.sort_by(|a, b| (a.how, &a.from, &a.to, &a.signal).cmp(&(b.how, &b.from, &b.to, &b.signal)));
    out
}
