//! State machines: signals (and variables) of an enumeration, and what moves
//! them from one of its literals to another, under which conditions.

use crate::design::{literals_of, Env, Index};
use crate::diagram::nets::{is_clock, is_reset};
use crate::doc::{Block, Doc, Node, NodeKind};
use crate::expr::{self, Kind, Level};
use crate::template::Cat;
use crate::widths::{architecture, entity_of, inside, spelled};

pub struct Machine {
    /// The register, and the signal with its next value if there is one.
    pub names: Vec<String>,
    pub states: Vec<String>,
    /// What it starts in: its first value, else the first literal.
    pub start: String,
    pub moves: Vec<Move>,
    /// Everything that gives it a value is known.
    pub known: bool,
    /// The row of its declaration, the process with its `case`.
    pub declared: u64,
    pub process: Option<u64>,
}

impl Move {
    /// All of its conditions, as one.
    pub fn condition(&self) -> String {
        let one = |c: &String| match expr::parse(c).kind {
            Kind::Chain(Level::Logical, ..) if self.when.len() > 1 => format!("({c})"),
            _ => c.clone(),
        };
        if self.when.is_empty() { "always".into() } else { self.when.iter().map(one).collect::<Vec<_>>().join(" and ") }
    }
}

pub struct Move {
    /// The states it is in before (none: any).
    pub from: Vec<String>,
    pub to: String,
    pub when: Vec<String>,
    /// The assignment.
    pub row: u64,
}

impl Machine {
    pub fn moves_to(&self, state: &str) -> bool {
        self.moves.iter().any(|m| m.to == state)
    }

    /// Nothing leads there, and it does not start there.
    pub fn never_entered(&self) -> Vec<&String> {
        self.states.iter().filter(|s| self.known && **s != self.start && !self.moves_to(s)).collect()
    }

    /// Nothing but a reset leads out of it.
    pub fn never_left(&self) -> Vec<&String> {
        self.states.iter().filter(|s| self.known && !self.moves.iter().any(|m| m.from.contains(s))).collect()
    }
}

impl Machine {
    pub fn title(&self) -> String {
        format!("{}: {} states, {} transitions, starts in {}", self.names[0], self.states.len(), self.moves.len(), self.start)
    }

    /// What there is to say of it, a line each: (a word when something is
    /// wrong, `IDLE → RUN`, when, the row).
    pub fn listed(&self) -> Vec<(Option<&'static str>, String, String, u64)> {
        let dead = self.never_entered().into_iter().map(|s| (Some("DEAD"), format!("nothing leads to {s}"), "it does not start there either".to_string(), self.declared));
        let end = self.never_left().into_iter().map(|s| (Some("END"), format!("nothing leads out of {s}"), "but what holds in any state (a reset)".to_string(), self.declared));
        // those from any state first, then state by state
        let mut moves: Vec<&Move> = self.moves.iter().collect();
        moves.sort_by_key(|x| x.from.first().and_then(|f| self.states.iter().position(|s| s == f)).map_or(0, |i| i + 1));
        let moves = moves.into_iter().map(|x| {
            let from = if x.from.is_empty() { "any".to_string() } else { x.from.join(", ") };
            (None, format!("{from} → {}", x.to), x.condition(), x.row)
        });
        dead.chain(end).chain(moves).collect()
    }
}

fn block(n: &Node) -> Option<&Block> {
    match &n.kind {
        NodeKind::Block(b) => Some(b),
        NodeKind::Raw(_) => None,
    }
}

/// The machines of a file, in the order they are declared.
pub fn machines(doc: &Doc, idx: &Index) -> Vec<Machine> {
    let mut out = Vec::new();
    for (i, n) in doc.root.iter().enumerate() {
        let Some(b) = block(n).filter(|b| b.tpl == "architecture") else { continue };
        let env = architecture(n, &entity_of(doc, b, i), idx);
        let mut found = Vec::new();
        declared(&b.bodies[0], &env, None, &mut found);
        processes(&b.bodies[1], &mut |p, pb| declared(&pb.bodies[0], &inside(p, &env), Some(p.id), &mut found));
        // `state_s <= next_s`: one machine
        let mut pairs = Vec::new();
        copies(&b.bodies[1], &mut pairs);
        for (to, from) in pairs {
            let at = |m: &[Machine], x: &str| m.iter().position(|m| m.names.iter().any(|n| n.eq_ignore_ascii_case(x)));
            if let (Some(a), Some(b)) = (at(&found, &to), at(&found, &from)) {
                if a != b && found[a].states == found[b].states {
                    let next = found.remove(b);
                    let a = if b < a { a - 1 } else { a };
                    found[a].names.extend(next.names);
                }
            }
        }
        for mut m in found {
            let mut w = Walk { m: &mut m, process: None };
            w.list(&b.bodies[1], &At::default());
            // (a mode that is set once and then looked at is no machine)
            if m.process.is_none() || m.moves.iter().all(|x| x.from.is_empty()) {
                continue;
            }
            // as their type writes them
            let spell = |l: &mut String| *l = spelled(l, doc, idx);
            m.states.iter_mut().chain([&mut m.start]).for_each(spell);
            m.moves.iter_mut().for_each(|m| m.from.iter_mut().chain([&mut m.to]).for_each(spell));
            out.push(m);
        }
    }
    out
}

/// The signals / variables of an enumeration (not of `boolean`).
fn declared(list: &[Node], env: &Env, process: Option<u64>, out: &mut Vec<Machine>) {
    for n in list {
        if let Some(b) = block(n).filter(|_| n.tpl().is_some_and(|t| t.cat == Cat::Section)) {
            declared(&b.bodies[0], env, process, out);
        }
        let Some(d) = n.decl().filter(|d| matches!(d.t.id, "signal" | "variable")) else { continue };
        for name in d.name.split(',').map(str::trim).filter(|x| !x.is_empty()) {
            let Some(l) = literals_of(name, env).filter(|l| l.len() > 1 && !d.ty().eq_ignore_ascii_case("boolean")) else { continue };
            let start = l.iter().find(|l| l.eq_ignore_ascii_case(d.value())).unwrap_or(&l[0]).clone();
            out.push(Machine { names: vec![name.into()], states: l, start, moves: Vec::new(), known: true, declared: n.id, process });
        }
    }
}

fn processes<'a>(list: &'a [Node], f: &mut dyn FnMut(&'a Node, &'a Block)) {
    for n in list {
        let Some(b) = block(n) else { continue };
        if matches!(b.tpl.as_str(), "process" | "seqproc" | "seqproc_all") {
            f(n, b);
        } else {
            b.bodies.iter().for_each(|l| processes(l, f));
        }
    }
}

/// `a <= b` between names: (a, b).
fn copies(list: &[Node], out: &mut Vec<(String, String)>) {
    for b in list.iter().filter_map(block) {
        if matches!(b.tpl.as_str(), "assign" | "varassign") {
            out.push((b.fields[0].trim().to_string(), b.fields[1].trim().to_string()));
        }
        b.bodies.iter().for_each(|l| copies(l, out));
    }
}

/// What is true where a statement is.
#[derive(Clone, Default)]
struct At {
    from: Vec<String>,
    when: Vec<String>,
}

struct Walk<'m> {
    m: &'m mut Machine,
    process: Option<u64>,
}

/// The parts of `a and (b and c)`.
fn all_of(text: &str) -> Vec<String> {
    let c: Vec<char> = text.chars().collect();
    let part = |e: &expr::Expr| c[e.a..e.b].iter().collect::<String>();
    let mut e = expr::parse(text);
    while let Kind::Group(x) = e.kind {
        e = *x;
    }
    match &e.kind {
        Kind::Chain(Level::Logical, ops, args) if ops.iter().all(|o| o.text == "and") => args.iter().flat_map(|a| all_of(&part(a))).collect(),
        _ => vec![expr::joined(part(&e).trim())],
    }
}

impl Walk<'_> {
    fn is(&self, name: &str) -> bool {
        self.m.names.iter().any(|n| n.eq_ignore_ascii_case(name.trim()))
    }

    fn state(&self, text: &str) -> Option<String> {
        self.m.states.iter().find(|s| s.eq_ignore_ascii_case(text.trim())).cloned()
    }

    /// Where `condition` holds: `state_s = IDLE` says which state it is in.
    fn given(&self, at: &At, condition: &str) -> At {
        let mut at = at.clone();
        for c in all_of(condition) {
            if let Some((a, b)) = c.split_once('=').filter(|(a, _)| !a.ends_with(['/', '<', '>', '?', ':'])) {
                if let Some(s) = self.is(a).then(|| self.state(b)).flatten() {
                    at.from = vec![s];
                    continue;
                }
            }
            let low = c.to_ascii_lowercase();
            if !low.contains("_edge(") && !low.contains("'event") && !at.when.contains(&c) {
                at.when.push(c);
            }
        }
        at
    }

    /// Where it does not.
    fn otherwise(&self, at: &At, condition: &str) -> At {
        let mut at = at.clone();
        // (that there is no reset goes without saying)
        let c = expr::joined(condition.trim());
        let first: String = c.trim_start_matches(['(', ' ']).trim_start_matches("not ").chars().take_while(|c| c.is_alphanumeric() || *c == '_').collect();
        if !is_reset(&first) && !is_clock(&first) && !c.contains("_edge") {
            at.when.push(expr::negate(&c).unwrap_or_else(|| format!("not ({c})")));
        }
        at
    }

    fn to(&mut self, n: &Node, value: &str, at: &At) {
        if self.is(value) {
            return;
        }
        let Some(to) = self.state(value) else {
            self.m.known = false;
            return;
        };
        if at.from == [to.clone()] {
            return;
        }
        let from = at.from.iter().filter(|s| **s != to).cloned().collect();
        self.m.moves.push(Move { from, to, when: at.when.clone(), row: n.id });
    }

    fn list(&mut self, list: &[Node], at: &At) {
        for n in list {
            let b = match &n.kind {
                NodeKind::Block(b) => b,
                NodeKind::Raw(s) => {
                    self.text(s);
                    continue;
                }
            };
            match b.tpl.as_str() {
                "assign" | "varassign" | "delayed" if self.is(&b.fields[0]) => self.to(n, &b.fields[1], at),
                "condassign" | "condvar" | "condlist" if self.is(&b.fields[0]) => {
                    let mut rest = at.clone();
                    let mut one = |me: &mut Self, value: &str, condition: &str| {
                        let here = if condition.trim().is_empty() { rest.clone() } else { me.given(&rest, condition) };
                        me.to(n, value, &here);
                        rest = me.otherwise(&rest, condition);
                    };
                    one(self, &b.fields[1], &b.fields[2]);
                    if b.tpl == "condlist" {
                        b.bodies[0].iter().filter_map(block).filter(|x| x.tpl == "branch").for_each(|x| one(self, &x.fields[0], &x.fields[1]));
                    } else if !b.fields[3].trim().is_empty() {
                        one(self, &b.fields[3], "");
                    }
                }
                "select" if self.is(&b.fields[1]) => self.m.known = false,
                "process" | "seqproc" | "seqproc_all" => {
                    self.process = Some(n.id);
                    if b.tpl == "process" {
                        self.list(&b.bodies[1], at);
                    } else {
                        let mut reset = at.clone();
                        reset.when.push(format!("{} = {}", b.fields[2].trim(), b.fields[3].trim()));
                        self.list(&b.bodies[1], &reset);
                        self.list(&b.bodies[2], at);
                    }
                    self.process = None;
                }
                "if" => {
                    self.list(&b.bodies[0], &self.given(at, &b.fields[0]));
                    let mut rest = self.otherwise(at, &b.fields[0]);
                    for x in b.bodies[1].iter().filter_map(block).filter(|x| x.tpl == "elsif") {
                        self.list(&x.bodies[0], &self.given(&rest, &x.fields[0]));
                        rest = self.otherwise(&rest, &x.fields[0]);
                    }
                    self.list(&b.bodies[2], &rest);
                }
                "case" => {
                    let own = self.is(&b.fields[0]);
                    if own {
                        self.m.process = self.m.process.or(self.process);
                    }
                    let mut left = self.m.states.clone();
                    for w in b.bodies[0].iter().filter_map(block).filter(|w| w.tpl == "when") {
                        let choice = expr::joined(w.fields[0].trim());
                        let mut here = at.clone();
                        if own {
                            // (`others` after all of them: for the tools)
                            if left.is_empty() {
                                continue;
                            }
                            let named: Vec<String> = choice.split('|').filter_map(|c| self.state(c)).collect();
                            here.from = if choice.eq_ignore_ascii_case("others") { left.clone() } else { named };
                            left.retain(|s| !here.from.contains(s));
                            // (a range of them)
                            if here.from.is_empty() && !choice.eq_ignore_ascii_case("others") {
                                self.m.known = false;
                            }
                        } else {
                            here.when.push(format!("{} is {choice}", expr::joined(b.fields[0].trim())));
                        }
                        self.list(&w.bodies[0], &here);
                    }
                }
                "call" => self.text(&b.fields.join(" ")),
                // (another entity may drive it)
                "assoc" if self.is(&b.fields[1]) => self.m.known = false,
                _ => b.bodies.iter().for_each(|l| self.list(l, at)),
            }
        }
    }

    /// Text with one of the names in it: anything can happen.
    fn text(&mut self, text: &str) {
        if text.split(|c: char| !(c.is_alphanumeric() || c == '_')).any(|w| self.is(w)) {
            self.m.known = false;
        }
    }
}
