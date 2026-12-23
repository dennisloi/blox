//! What a diagram shows: the boxes (the unit's own ports, its instances, its
//! processes) and which output reaches which input.

use super::nets::{base_of, guess_dir, is_clock, is_reset, net_name, nets_in, related, subst};
use super::{Edge, Node, PortRef};
use crate::design::{Arch, Assign, Entity, Env, Index, Turn};
use std::collections::{HashMap, HashSet};

/// More boxes than this for one instance say nothing: only the first then.
const MANY: usize = 64;

/// Assignments followed back from an input: not further than this many nets.
const FAR: usize = 256;

/// The first box is the unit's inputs, the last one its outputs.
pub(super) struct Boxes {
    pub nodes: Vec<Node>,
    pub edges: Vec<Edge>,
    /// clock -> domain colour
    pub domains: Vec<String>,
}

/// A net's name as the source writes it.
pub(super) fn spell(idx: &Index, n: &str) -> String {
    let base = base_of(n);
    idx.spelling.get(base).map(|b| format!("{b}{}", &n[base.len()..])).unwrap_or_else(|| n.to_string())
}

fn add(list: &mut Vec<String>, name: String) {
    if !list.contains(&name) {
        list.push(name);
    }
}

struct Unit<'a> {
    idx: &'a Index,
    ent: &'a Entity,
    arch: Option<&'a Arch>,
    env: Env,
    /// inputs that are named like a clock or a reset, but an instance takes
    /// them as data
    data: HashSet<String>,
}

pub(super) fn find(idx: &Index, unit: &str) -> Option<Boxes> {
    let ent = idx.entities.get(unit)?;
    let arch = idx.archs.get(unit);
    let env = idx.env_for(unit);
    let is_data = |f: &Option<String>| f.as_deref().is_none_or(|f| !is_clock(f) && !is_reset(f));
    let data = arch.iter().flat_map(|a| a.insts.iter()).flat_map(|i| i.ports.iter()).filter(|(f, _)| is_data(f)).filter_map(|(_, x)| net_name(x, &env)).collect();
    let u = Unit { idx, ent, arch, env, data };
    let mut domains = Vec::new();
    let mut nodes = vec![u.inputs()];
    u.instances(&mut nodes, &mut domains);
    u.processes(&mut nodes, &mut domains);
    u.clocks_by_use(&mut nodes[0], &domains);
    nodes.push(u.outputs());
    let feeds = u.feeds();
    // a signal a process writes and nothing else reads is its own register
    let read = Readers::new(&nodes, &feeds);
    for (k, n) in nodes.iter_mut().enumerate().filter(|(_, n)| n.process.is_some()) {
        n.outputs.retain(|p| read.by_another(p.net.as_deref().unwrap_or(""), k));
    }
    nodes.retain(|n| n.process.is_none() || !n.inputs.is_empty() || !n.outputs.is_empty());
    let edges = connect(&nodes, &feeds);
    Some(Boxes { nodes, edges, domains })
}

impl Unit<'_> {
    fn spell(&self, n: &str) -> String {
        spell(self.idx, n)
    }

    fn port(&self, net: &str) -> PortRef {
        PortRef { name: self.spell(net), net: Some(net.to_string()), tag: false }
    }

    fn assigns(&self) -> &[Assign] {
        self.arch.map(|a| a.assigns.as_slice()).unwrap_or(&[])
    }

    /// Every iteration of the generates around something, all their branches
    /// (which one is built depends on the instance).
    fn turns(&self, scope: &[usize]) -> Vec<Turn> {
        let mut all = self.arch.map(|a| a.turns(scope, &self.env, &|_| vec![])).unwrap_or_default();
        if all.len() > MANY {
            all.truncate(1);
        }
        all
    }

    /// The unit's inputs; its clocks and resets are badges, unless an
    /// instance takes them as data.
    fn inputs(&self) -> Node {
        let ports = &self.ent.ports;
        let names = |of: fn(&str) -> bool| ports.iter().filter(move |p| of(&p.name)).map(|p| self.spell(&p.name)).collect();
        Node {
            label: "inputs".into(),
            outputs: ports.iter().filter(|p| p.dir == "in" && (!(is_clock(&p.name) || is_reset(&p.name)) || self.data.contains(&p.name))).map(|p| self.port(&p.name)).collect(),
            clocks: names(is_clock),
            resets: names(|n| is_reset(n) && !is_clock(n)),
            pseudo: true,
            known: true,
            ..Default::default()
        }
    }

    fn outputs(&self) -> Node {
        let inputs = self.ent.ports.iter().filter(|p| p.dir != "in").map(|p| self.port(&p.name)).collect();
        Node { label: "outputs".into(), inputs, col: 1, pseudo: true, known: true, ..Default::default() }
    }

    /// A box per instance (and per value of the generates around it).
    fn instances(&self, nodes: &mut Vec<Node>, domains: &mut Vec<String>) {
        for i in self.arch.map(|a| a.insts.as_slice()).unwrap_or(&[]) {
            let of = self.idx.entities.get(&i.unit);
            let ports = of.map(|e| e.ports.as_slice()).unwrap_or(&[]);
            for Turn { prefix, vars, .. } in self.turns(&i.scope) {
                let mut n = Node { label: format!("{prefix}{}", i.label), unit: i.unit.clone(), col: 1, known: of.is_some(), ..Default::default() };
                for (k, (formal, actual)) in i.ports.iter().enumerate() {
                    let p = match formal {
                        Some(f) => ports.iter().find(|p| p.name == *f),
                        None => ports.get(k),
                    };
                    let name = formal.clone().or_else(|| p.map(|p| p.name.clone())).unwrap_or_else(|| format!("#{k}"));
                    let net = net_name(&subst(actual, &vars), &self.env);
                    if is_clock(&name) {
                        if let Some(c) = net.map(|c| self.spell(&c)) {
                            add(domains, c.clone());
                            add(&mut n.clocks, c);
                        }
                        continue;
                    }
                    if is_reset(&name) {
                        // a reset tied to a constant isn't one
                        if let Some(r) = net {
                            add(&mut n.resets, self.spell(&r));
                        }
                        continue;
                    }
                    // a unit without sources: the direction from the name
                    let dir = p.map(|p| p.dir.as_str()).unwrap_or_else(|| guess_dir(&name));
                    let list = if dir == "out" || dir == "buffer" { &mut n.outputs } else { &mut n.inputs };
                    list.push(PortRef { name: self.spell(&name), net, tag: false });
                }
                nodes.push(n);
            }
        }
    }

    /// A box per process: the signals it reads and those it drives.
    fn processes(&self, nodes: &mut Vec<Node>, domains: &mut Vec<String>) {
        let Some(arch) = self.arch else { return };
        let signals: HashSet<&str> = self.ent.ports.iter().map(|p| p.name.as_str()).chain(arch.signals.iter().map(|s| s.name.as_str())).collect();
        for (pk, pr) in arch.procs.iter().enumerate() {
            for Turn { prefix, vars, .. } in self.turns(&pr.scope) {
                let mut writes: Vec<String> = Vec::new();
                for t in arch.assigns.iter().filter(|a| a.process == Some(pk)).flat_map(|a| &a.targets) {
                    if let Some(n) = net_name(&subst(t, &vars), &self.env).filter(|n| signals.contains(base_of(n))) {
                        add(&mut writes, base_of(&n).to_string());
                    }
                }
                let body = subst(&pr.body, &vars);
                let mut clocks = self.edges_in(&body);
                let (mut reads, mut resets) = (Vec::new(), Vec::new());
                for n in nets_in(&body, &self.env) {
                    let b = base_of(&n);
                    if !signals.contains(b) || writes.iter().any(|w| w == b) || clocks.iter().any(|c| c.eq_ignore_ascii_case(b)) {
                        continue;
                    }
                    if is_clock(b) {
                        add(&mut clocks, self.spell(b));
                    } else if is_reset(b) {
                        add(&mut resets, self.spell(b));
                    } else {
                        add(&mut reads, b.to_string());
                    }
                }
                if reads.is_empty() && writes.is_empty() {
                    continue;
                }
                for c in &clocks {
                    add(domains, c.clone());
                }
                nodes.push(Node {
                    label: format!("{prefix}{}", pr.label.as_ref().map(|l| self.spell(l)).unwrap_or_else(|| format!("process@{}", pr.line))),
                    unit: "process".into(),
                    inputs: reads.iter().map(|n| self.port(n)).collect(),
                    outputs: writes.iter().map(|n| self.port(n)).collect(),
                    clocks,
                    resets,
                    col: 1,
                    known: true,
                    process: Some(pr.line),
                    ..Default::default()
                });
            }
        }
    }

    /// The signals whose edges a process waits for (`rising_edge(clk)`).
    fn edges_in(&self, body: &str) -> Vec<String> {
        let mut out = Vec::new();
        for w in ["rising_edge", "falling_edge"] {
            for (at, _) in body.match_indices(w) {
                let inner = body[at + w.len()..].trim_start().trim_start_matches('(');
                if let Some(n) = net_name(inner, &self.env) {
                    add(&mut out, self.spell(base_of(&n)));
                }
            }
        }
        out
    }

    /// Inputs that processes use as clocks (`rising_edge`) are badges too.
    fn clocks_by_use(&self, inputs: &mut Node, domains: &[String]) {
        let clock = |p: &PortRef| p.net.as_deref().is_some_and(|n| domains.iter().any(|c| c.eq_ignore_ascii_case(n)) && !self.data.contains(n));
        let (clocks, rest): (Vec<PortRef>, Vec<PortRef>) = std::mem::take(&mut inputs.outputs).into_iter().partition(clock);
        inputs.outputs = rest;
        for c in clocks {
            add(&mut inputs.clocks, c.name);
        }
    }

    /// The concurrent assignments: a net, and the nets of the expression (what
    /// processes assign is on their boxes).
    fn feeds(&self) -> Vec<(String, Vec<String>)> {
        let mut out = Vec::new();
        for a in self.assigns().iter().filter(|a| a.process.is_none()) {
            for Turn { vars, .. } in self.turns(&a.scope) {
                let from = nets_in(&subst(&a.rhs, &vars), &self.env);
                out.extend(a.targets.iter().filter_map(|t| net_name(&subst(t, &vars), &self.env)).map(|t| (t, from.clone())));
            }
        }
        out
    }
}

/// Who reads each net, by its base name: the net as it is read, and the box
/// (none: an assignment).
struct Readers(HashMap<String, Vec<(String, Option<usize>)>>);

impl Readers {
    fn new(nodes: &[Node], feeds: &[(String, Vec<String>)]) -> Readers {
        let mut all = Readers(HashMap::new());
        let mut add = |net: &String, by| all.0.entry(base_of(net).to_string()).or_default().push((net.clone(), by));
        for (k, n) in nodes.iter().enumerate() {
            n.inputs.iter().filter_map(|p| p.net.as_ref()).for_each(|net| add(net, Some(k)));
        }
        feeds.iter().flat_map(|(_, from)| from).for_each(|net| add(net, None));
        all
    }

    /// Something else than box `me` reads `net`.
    fn by_another(&self, net: &str, me: usize) -> bool {
        self.0.get(base_of(net)).is_some_and(|l| l.iter().any(|(n, by)| *by != Some(me) && related(n, net)))
    }
}

/// The connections: each input, and the outputs that drive its net (directly
/// or through any number of assignments).
fn connect(nodes: &[Node], feeds: &[(String, Vec<String>)]) -> Vec<Edge> {
    // what drives each net, and the assignments to it, by base name
    let mut drivers: HashMap<&str, Vec<(usize, &str, usize, usize)>> = HashMap::new();
    let outputs = nodes.iter().enumerate().flat_map(|(k, n)| n.outputs.iter().enumerate().map(move |(o, p)| (k, o, p)));
    for (at, (k, o, net)) in outputs.filter_map(|(k, o, p)| p.net.as_deref().map(|n| (k, o, n))).enumerate() {
        drivers.entry(base_of(net)).or_default().push((at, net, k, o));
    }
    let mut assigned: HashMap<&str, Vec<&(String, Vec<String>)>> = HashMap::new();
    for f in feeds {
        assigned.entry(base_of(&f.0)).or_default().push(f);
    }
    let drivers_of = |net: &str| -> Vec<(usize, usize)> {
        let mut seen: Vec<&str> = vec![net];
        let mut known: HashSet<&str> = HashSet::from([net]);
        let mut k = 0;
        while k < seen.len() && seen.len() < FAR {
            let cur = seen[k];
            for (_, from) in assigned.get(base_of(cur)).into_iter().flatten().filter(|(t, _)| related(t, cur)) {
                seen.extend(from.iter().map(|n| n.as_str()).filter(|n| known.insert(n)));
            }
            k += 1;
        }
        // in the order of the boxes
        let mut out: Vec<(usize, usize, usize)> = Vec::new();
        for x in seen {
            out.extend(drivers.get(base_of(x)).into_iter().flatten().filter(|(_, n, ..)| related(x, n)).map(|&(at, _, d, o)| (at, d, o)));
        }
        out.sort();
        out.dedup();
        out.into_iter().map(|(_, d, o)| (d, o)).collect()
    };
    let mut edges = Vec::new();
    for (s, n) in nodes.iter().enumerate() {
        for (i, net) in n.inputs.iter().enumerate().filter_map(|(i, p)| p.net.as_deref().map(|n| (i, n))) {
            edges.extend(drivers_of(net).into_iter().filter(|(d, _)| *d != s).map(|(d, o)| Edge { d, po: o, s, pi: i }));
        }
    }
    edges
}
