//! Why a signal is what it is: the assignment that gave it its value, by the
//! conditions that held then, and what both of them read.

use crate::design::{Index, Names};
use crate::doc::{Block, Doc, Node, NodeKind, Path};
use crate::drivers::target_field;
use crate::live::{on_edge, turns_of, Eval, V};
use crate::template::Cat;
use crate::widths::inside;
use std::collections::HashMap;

/// A condition on the way to an assignment.
#[derive(Clone, Debug)]
pub enum Cond {
    /// it holds, or must not
    If(String, bool),
    /// (what the `case` looks at, the choice, whether it is that one)
    When(String, String, bool),
}

impl Found {
    /// A line of a port map: `formal => value`.
    pub fn of_map(path: &Path, value: &str, k: usize, gens: &str) -> Found {
        Found { path: path.clone(), field: 1, target: String::new(), value: value.into(), conds: vec![], clocked: false, k, gens: gens.into(), is: Some(true), holding: 0, process: None }
    }

    /// The first of its conditions that does not hold, else its clock.
    pub fn waits(&self, e: &Eval) -> Option<String> {
        let e = Eval { gens: self.gens.clone(), k: self.k, ..e.clone() };
        self.conds.iter().find(|c| c.holds(&e) != Some(true)).map(|c| c.text()).or(self.clocked.then(|| "at the next edge".into()))
    }
}

impl Cond {
    fn holds(&self, e: &Eval) -> Option<bool> {
        match self {
            // (the edge is why there is a change at all)
            Cond::If(c, want) => match e.truth(c) {
                None if on_edge(c) => want.then_some(true),
                is => is.map(|is| is == *want),
            },
            Cond::When(s, c, want) => e.value(s).and_then(|v| e.chosen(c, &v)).map(|is| is == *want),
        }
    }

    /// What has to be, in words: `if en_s = '1'`, `not (rst_s = '1')`.
    pub fn text(&self) -> String {
        match self {
            Cond::If(c, true) => format!("if {c}"),
            Cond::If(c, false) => format!("not ({c})"),
            Cond::When(s, c, true) => format!("{s} is {c}"),
            Cond::When(s, c, false) => format!("{s} is not {c}"),
        }
    }

    fn reads(&self) -> &str {
        match self {
            Cond::If(c, _) | Cond::When(c, ..) => c,
        }
    }
}

/// An assignment that may have given the value.
#[derive(Clone, Debug)]
pub struct Found {
    pub path: Path,
    /// the field with the value
    pub field: usize,
    pub target: String,
    pub value: String,
    pub conds: Vec<Cond>,
    /// it takes the value with an edge: from what was there just before
    pub clocked: bool,
    /// the sample its inputs are read at
    pub k: usize,
    /// the generates around it, as they are for this one: `a_gen[0].`
    pub gens: String,
    /// its conditions hold; None: one of them is not known
    pub is: Option<bool>,
    /// how many are known to
    holding: usize,
    /// the process it is in, when its last assignment counts (not one that
    /// waits in between)
    process: Option<u64>,
}

/// Something the value comes from.
#[derive(Clone, Debug, PartialEq)]
pub struct Cause {
    pub name: String,
    pub signal: usize,
    /// what it was, and since which sample
    pub is: String,
    pub since: usize,
    pub undefined: bool,
    /// the condition that reads it; None: the value itself
    pub cond: Option<String>,
}

pub enum Origin {
    /// What gave it, the likeliest first.
    Assigned(Vec<Found>),
    /// An output of an instance: (its row, `gen[0].label`, its entity, the
    /// port).
    Instance { path: Path, label: String, unit: String, port: String },
    /// What would, when its conditions hold.
    Nothing(Vec<Found>),
}

struct Walk<'a> {
    idx: &'a Index,
    /// the signal, and the sample it got its value at
    signal: usize,
    /// its own name, for a target whose index is not known
    base: String,
    since: usize,
    conds: Vec<Cond>,
    clocked: bool,
    process: Option<u64>,
    found: Vec<Found>,
    instance: Option<Origin>,
}

fn block(n: &Node) -> Option<&Block> {
    match &n.kind {
        NodeKind::Block(b) => Some(b),
        NodeKind::Raw(_) => None,
    }
}

/// `cnt_s(3)`, `r.valid` → `cnt_s`, `r`
fn base(name: &str) -> String {
    name.trim().chars().take_while(|c| c.is_alphanumeric() || *c == '_').collect::<String>().to_ascii_lowercase()
}

/// `actual` of a formal, by name or by place.
pub fn associations<'n>(b: &'n Block, ports: &[crate::design::Sig]) -> Vec<(String, &'n str, usize)> {
    let mut out = Vec::new();
    for (i, n) in b.bodies[1].iter().enumerate() {
        let Some(a) = block(n).filter(|a| a.tpl == "assoc") else { continue };
        let formal = a.fields[0].trim();
        let name = if formal.is_empty() { ports.get(i).map(|p| p.name.clone()).unwrap_or_default() } else { formal.to_ascii_lowercase() };
        out.push((name, a.fields[1].trim(), i));
    }
    out
}

impl<'a> Walk<'a> {
    /// Does an assignment to `target` give the signal its value?
    /// Some(false): it may.
    fn hits(&self, e: &Eval, target: &str) -> Option<bool> {
        if let Some(r) = e.read(target) {
            return (r.signal == self.signal).then_some(true);
        }
        let whole = e.whole(target);
        if !whole.is_empty() {
            return whole.iter().any(|(_, i)| *i == self.signal).then_some(true);
        }
        (base(target) == self.base).then_some(false)
    }

    fn list(&mut self, l: &[Node], at: &Path, body: usize, e: &Eval<'a>) {
        for (i, n) in l.iter().enumerate() {
            let mut path = at.clone();
            path.push((body, i));
            if let Some(b) = block(n) {
                self.block(n, b, &path, e);
            }
        }
    }

    /// With one more condition.
    fn when(&mut self, c: Cond, f: impl FnOnce(&mut Self)) {
        self.conds.push(c);
        f(self);
        self.conds.pop();
    }

    fn give(&mut self, e: &Eval, path: &Path, field: usize, target: &str, value: &str) {
        let Some(sure) = self.hits(e, target) else { return };
        // a register takes what was there before the edge
        let k = if self.clocked { self.since.saturating_sub(1) } else { self.since };
        let at = Eval { k, ..e.clone() };
        let (mut is, mut holding) = (Some(true), 0);
        for c in &self.conds {
            match c.holds(&at) {
                Some(true) => holding += 1,
                Some(false) => is = Some(false),
                None => is = is.filter(|x| !x),
            }
        }
        let is = if sure { is } else { is.filter(|x| !x) };
        self.found.push(Found { path: path.clone(), field, target: target.trim().into(), value: value.trim().into(), conds: self.conds.clone(), clocked: self.clocked, k, gens: e.gens.clone(), is, holding, process: self.process });
    }

    fn block(&mut self, n: &Node, b: &Block, path: &Path, e: &Eval<'a>) {
        let field = |i: usize| b.fields.get(i).map_or("", |f| f.trim());
        let within = || Eval { env: inside(n, &e.env), ..e.clone() };
        if let Some(t) = target_field(b) {
            let target = field(t);
            if self.hits(e, target).is_none() {
                return;
            }
            return self.assignment(b, path, e, target);
        }
        match b.tpl.as_str() {
            "process" | "seqproc" | "seqproc_all" => {
                let e = within();
                (self.process, self.clocked) = (Some(n.id), b.tpl != "process");
                if b.tpl == "process" {
                    let waits: Vec<&Block> = b.bodies[1].iter().filter_map(block).filter(|w| w.tpl == "wait").collect();
                    self.clocked = waits.iter().any(|w| w.fields.iter().any(|f| on_edge(f)));
                    self.process = self.process.filter(|_| waits.len() < 2);
                    self.list(&b.bodies[1], path, 1, &e);
                } else {
                    let reset = format!("{} = {}", field(2), field(3));
                    for (body, on) in [(1, true), (2, false)] {
                        self.when(Cond::If(reset.clone(), on), |w| w.list(&b.bodies[body], path, body, &e));
                    }
                }
                (self.process, self.clocked) = (None, false);
            }
            "if" => {
                let (before, was) = (self.conds.len(), self.clocked);
                self.when(Cond::If(field(0).into(), true), |w| {
                    w.clocked |= on_edge(field(0));
                    w.list(&b.bodies[0], path, 0, e);
                    w.clocked = was;
                });
                self.conds.push(Cond::If(field(0).into(), false));
                for (i, x) in b.bodies[1].iter().enumerate() {
                    let Some(x) = block(x).filter(|x| x.tpl == "elsif") else { continue };
                    let mut here = path.clone();
                    here.push((1, i));
                    let c = x.fields[0].trim();
                    self.when(Cond::If(c.into(), true), |w| {
                        w.clocked |= on_edge(c);
                        w.list(&x.bodies[0], &here, 0, e);
                        w.clocked = was;
                    });
                    self.conds.push(Cond::If(c.into(), false));
                }
                self.list(&b.bodies[2], path, 2, e);
                self.conds.truncate(before);
            }
            "case" => {
                let before = self.conds.len();
                let whens: Vec<(usize, &Block)> = b.bodies[0].iter().enumerate().filter_map(|(i, w)| Some((i, block(w).filter(|w| w.tpl == "when")?))).collect();
                for (i, w) in &whens {
                    let choice = w.fields[0].trim();
                    // `others`: none of the rest
                    if choice.eq_ignore_ascii_case("others") {
                        self.conds.extend(whens.iter().filter(|(k, _)| k != i).map(|(_, o)| Cond::When(field(0).into(), o.fields[0].trim().into(), false)));
                    } else {
                        self.conds.push(Cond::When(field(0).into(), choice.into(), true));
                    }
                    let mut here = path.clone();
                    here.push((0, *i));
                    self.list(&w.bodies[0], &here, 0, e);
                    self.conds.truncate(before);
                }
            }
            "for" | "while" | "loop" => self.list(&b.bodies[0], path, 0, &within()),
            "forgen" => {
                let inner = within();
                let key = format!("{}{}", e.gens, field(0).to_ascii_lowercase());
                for i in turns_of(e, &key, field(2)) {
                    let mut var = Names::default();
                    var.constant(&field(1).to_ascii_lowercase(), "integer", &i.to_string());
                    let e = Eval { env: inner.env.with(var), gens: format!("{key}[{i}]."), ..inner.clone() };
                    self.list(&b.bodies[1], path, 1, &e);
                }
            }
            "ifgen" => {
                let e = Eval { gens: format!("{}{}.", e.gens, field(0).to_ascii_lowercase()), ..within() };
                let mut left = Some(true);
                let mut turn = |w: &mut Self, c: Option<&str>, l: &[Node], path: &Path, body: usize| {
                    let is = c.map_or(Some(true), |c| e.truth(c));
                    if left != Some(false) && is != Some(false) {
                        w.list(l, path, body, &e);
                    }
                    if is == Some(true) {
                        left = Some(false);
                    }
                };
                turn(self, Some(field(1)), &b.bodies[1], path, 1);
                for (i, x) in b.bodies[2].iter().enumerate() {
                    let Some(x) = block(x) else { continue };
                    let mut here = path.clone();
                    here.push((2, i));
                    turn(self, (x.tpl == "elsifgen").then(|| x.fields[0].trim()), &x.bodies[1], &here, 1);
                }
                turn(self, None, &b.bodies[3], path, 3);
            }
            "instance" | "compinst" | "plaininst" => {
                let unit = b.unit();
                let Some(entity) = self.idx.entities.get(&unit) else { return };
                for (formal, actual, i) in associations(b, &entity.ports) {
                    let port = entity.ports.iter().find(|p| p.name == base(&formal));
                    if port.is_none_or(|p| p.dir == "in") || self.hits(e, actual).is_none() || actual.eq_ignore_ascii_case("open") {
                        continue;
                    }
                    let mut path = path.clone();
                    path.push((1, i));
                    self.instance = Some(Origin::Instance { path, label: format!("{}{}", e.gens, field(0).to_ascii_lowercase()), unit: unit.clone(), port: formal });
                    return;
                }
            }
            _ if n.tpl().is_some_and(|t| t.cat == Cat::Section) => (0..b.bodies.len()).for_each(|k| self.list(&b.bodies[k], path, k, e)),
            _ => {}
        }
    }

    /// The values an assignment has, each with its condition.
    fn assignment(&mut self, b: &Block, path: &Path, e: &Eval, target: &str) {
        let field = |i: usize| b.fields.get(i).map_or("", |f| f.trim());
        let row = |i: usize| {
            let mut p = path.clone();
            p.push((0, i));
            p
        };
        let before = self.conds.len();
        match b.tpl.as_str() {
            "condassign" => {
                self.when(Cond::If(field(2).into(), true), |w| w.give(e, path, 1, target, field(1)));
                if !field(3).is_empty() {
                    self.when(Cond::If(field(2).into(), false), |w| w.give(e, path, 3, target, field(3)));
                }
            }
            "condlist" => {
                self.when(Cond::If(field(2).into(), true), |w| w.give(e, path, 1, target, field(1)));
                self.conds.push(Cond::If(field(2).into(), false));
                for (i, x) in b.bodies[0].iter().enumerate() {
                    let Some(x) = block(x).filter(|x| x.tpl == "branch") else { continue };
                    let c = x.fields[1].trim();
                    if c.is_empty() {
                        self.give(e, &row(i), 0, target, &x.fields[0]);
                        break;
                    }
                    self.when(Cond::If(c.into(), true), |w| w.give(e, &row(i), 0, target, &x.fields[0]));
                    self.conds.push(Cond::If(c.into(), false));
                }
            }
            "select" => {
                let others = b.bodies[0].iter().enumerate().filter_map(|(i, x)| block(x).filter(|x| x.tpl == "choice").map(|x| (row(i), 0, x.fields[0].as_str(), x.fields[1].trim())));
                let all: Vec<(Path, usize, &str, &str)> = std::iter::once((path.clone(), 2, b.fields[2].as_str(), field(3))).chain(others).collect();
                for (p, f, value, choice) in &all {
                    if choice.eq_ignore_ascii_case("others") {
                        self.conds.extend(all.iter().filter(|o| o.3 != *choice).map(|o| Cond::When(field(0).into(), o.3.into(), false)));
                    } else {
                        self.conds.push(Cond::When(field(0).into(), choice.to_string(), true));
                    }
                    self.give(e, p, *f, target, value);
                    self.conds.truncate(before);
                }
            }
            _ => self.give(e, path, 1, target, field(1)),
        }
        self.conds.truncate(before);
    }
}

/// What gave signal `signal`, called `name`, the value it has since sample
/// `since`, in architecture `arch` of `doc`, seen with `e`.
pub fn origin(doc: &Doc, arch: usize, idx: &Index, e: &Eval, name: &str, signal: usize, since: usize) -> Origin {
    let own = name.strip_prefix(&e.gens).unwrap_or(name);
    let own = own.rsplit_once("].").map_or(own, |x| x.1);
    let mut w = Walk { idx, signal, base: base(own), since, conds: vec![], clocked: false, process: None, found: vec![], instance: None };
    let n = &doc.root[arch];
    let Some(b) = block(n) else { return Origin::Nothing(vec![]) };
    let inner = Eval { env: inside(n, &e.env), k: since, ..e.clone() };
    w.list(&b.bodies[1], &vec![(0, arch)], 1, &inner);
    if let Some(i) = w.instance.filter(|_| !w.found.iter().any(|f| f.is == Some(true))) {
        return i;
    }
    let (mut found, others): (Vec<Found>, Vec<Found>) = w.found.into_iter().partition(|f| f.is != Some(false));
    // (what a register has from the start, no edge gave it)
    if since == 0 && found.iter().all(|f| f.clocked) {
        found.extend(others);
        return Origin::Nothing(found);
    }
    // in a process the last one counts
    let last: HashMap<u64, usize> = found.iter().enumerate().filter(|(_, f)| f.is == Some(true)).filter_map(|(i, f)| Some((f.process?, i))).collect();
    let mut k = 0;
    found.retain(|f| {
        k += 1;
        f.process.and_then(|p| last.get(&p)).is_none_or(|l| k > *l)
    });
    // of those that may be it, the ones that give another value are not
    let now = Eval { k: since, ..inner.clone() }.shown_signal(signal);
    let gives = |f: &Found| same_value(&inner, f, signal, &now) != Some(false);
    if found.iter().any(gives) {
        found.retain(gives);
    }
    found.sort_by_key(|f| (f.is.is_none(), std::cmp::Reverse(f.holding)));
    if found.is_empty() { Origin::Nothing(others) } else { Origin::Assigned(found) }
}

/// Does it give this value? None: not known.
fn same_value(e: &Eval, f: &Found, signal: usize, now: &str) -> Option<bool> {
    let v = Eval { k: f.k, gens: f.gens.clone(), ..e.clone() }.value(&f.value)?;
    if matches!(v, V::Fill(_)) || e.read(&f.target).is_none_or(|r| r.part) {
        return None;
    }
    Some(e.shown(&v, Some(signal), 16) == now)
}

/// What an assignment reads: undefined values first when the one asked about
/// is, then the latest to change.
pub fn causes(f: &Found, e: &Eval, asked: usize, radix: &dyn Fn(usize) -> u32) -> Vec<Cause> {
    let e = Eval { k: f.k, ..e.clone() };
    let mut out: Vec<Cause> = Vec::new();
    let mut add = |text: &str, cond: Option<String>| {
        for n in e.reads(text) {
            let i = n.read.signal;
            if out.iter().any(|c| c.signal == i) {
                continue;
            }
            let is = e.show(&n.read, radix);
            let undefined = undefined(&e, i);
            out.push(Cause { name: n.text, signal: i, is, since: e.wave.traces[i].since(e.k).unwrap_or(0), undefined, cond: cond.clone() });
        }
    };
    add(&f.value, None);
    // (the innermost conditions first)
    for c in f.conds.iter().rev().filter(|c| !matches!(c, Cond::If(t, _) if on_edge(t) && e.truth(t).is_none())) {
        add(c.reads(), Some(c.text()));
    }
    let bad = undefined(&Eval { k: if f.clocked { f.k + 1 } else { f.k }, ..e.clone() }, asked);
    out.sort_by_key(|c| (bad && !c.undefined, c.signal == asked, std::cmp::Reverse(c.since)));
    out
}

/// Something in it is neither 0 nor 1.
pub fn undefined(e: &Eval, signal: usize) -> bool {
    match e.wave.value(signal, e.k) {
        Some(crate::wave::Val::Text(t)) => t.chars().any(|c| matches!(c, 'U' | 'X' | 'W' | 'Z' | '-')) && t.chars().all(|c| "01UXWZLH-".contains(c)),
        _ => false,
    }
}

/// The instance `label` (`gen[0].u_x`) in an architecture: its row.
pub fn instance(doc: &Doc, arch: usize, label: &str) -> Option<Path> {
    let name = label.rsplit('.').next()?;
    // the labels of the generates around it
    let around: Vec<&str> = label.split('.').map(|g| g.split('[').next().unwrap_or(g)).collect();
    let mut found = None;
    doc.walk(&mut |n| {
        let Some(b) = block(n).filter(|b| matches!(b.tpl.as_str(), "instance" | "compinst" | "plaininst")) else { return };
        if found.is_some() || !b.fields[0].trim().eq_ignore_ascii_case(name) {
            return;
        }
        let Some(p) = doc.path_of(n.id).filter(|p| p[0].1 == arch) else { return };
        let labels = (1..p.len()).filter_map(|d| block(doc.node(&p[..d])).filter(|b| matches!(b.tpl.as_str(), "forgen" | "ifgen")).map(|b| b.fields[0].trim().to_ascii_lowercase()));
        if labels.eq(around[..around.len() - 1].iter().map(|s| s.to_string())) {
            found = Some(p);
        }
    });
    found
}

/// `a_gen[0].b_gen[1].` → the iteration of each.
pub fn turns(gens: &str) -> HashMap<String, i64> {
    gens.match_indices('[').filter_map(|(at, _)| Some((gens[..at].to_string(), gens[at + 1..].split(']').next()?.parse().ok()?))).collect()
}
