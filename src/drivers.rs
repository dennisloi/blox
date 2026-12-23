//! What drives a signal: two things at once, nothing at all, or a
//! combinational process that leaves it as it was in one of its branches (a
//! latch). vhdl_lang says nothing about these. Only what is certain is said:
//! a statement kept as text, a procedure, an entity that is not known count
//! as "maybe" for the names they mention.

use crate::analysis::{Diag, Sev};
use crate::compile::Compiled;
use crate::design::{eval, range_of, truth, Env, Index};
use crate::doc::{Block, Doc, Node, NodeKind};
use crate::template::Cat;
use crate::widths::{architecture, entity_of, inside};
use std::collections::HashMap;

/// How the message about a latch starts.
pub const LATCH: &str = "a latch: ";

/// One step from a signal to a part of it.
#[derive(Clone, Debug, PartialEq)]
enum Step {
    Field(String),
    /// indices, the low one first
    Range(i64, i64),
    /// not known here: as written
    Some(String),
}

type Part = Vec<Step>;

/// Do two parts of one signal have something in common? None: not known.
fn overlap(a: &[Step], b: &[Step]) -> Option<bool> {
    let mut known = Some(true);
    for (x, y) in a.iter().zip(b) {
        match (x, y) {
            (Step::Field(x), Step::Field(y)) if x != y => return Some(false),
            (Step::Range(a, b), Step::Range(c, d)) if b < c || d < a => return Some(false),
            (Step::Some(x), Step::Some(y)) if x == y => {}
            (Step::Some(_), _) | (_, Step::Some(_)) => known = None,
            _ => {}
        }
    }
    known
}

/// All of part `p` is in `q`.
fn covers(q: &[Step], p: &[Step]) -> bool {
    q.len() <= p.len()
        && q.iter().zip(p).all(|(q, p)| match (q, p) {
            (Step::Range(a, b), Step::Range(c, d)) => a <= c && d <= b,
            _ => q == p,
        })
}

struct Drive<'a> {
    /// the process, or the statement itself: one driver
    by: (u64, usize),
    who: String,
    node: &'a Node,
    field: usize,
    part: Part,
    /// the generates around it that may not be there: (which, its branch)
    under: Vec<(u64, usize)>,
}

struct Signal<'a> {
    node: &'a Node,
    name: String,
    /// an output of the entity
    output: bool,
    /// it has a value from the start
    init: bool,
    read: bool,
    /// something may drive it, or not
    maybe: bool,
    /// made to be driven by several: `'Z'`, an inout
    shared: bool,
    drives: Vec<Drive<'a>>,
}

struct Drivers<'a> {
    idx: &'a Index,
    signals: Vec<Signal<'a>>,
    /// what a name is, the innermost region last (None: not a signal)
    scopes: Vec<HashMap<String, Option<usize>>>,
    /// processes to look for latches in
    combinational: Vec<(&'a Node, Env)>,
}

/// Where a statement is.
#[derive(Clone, Default)]
struct At {
    by: Option<(u64, String)>,
    under: Vec<(u64, usize)>,
}

/// The names in an expression, lower case: no literals, attributes or
/// elements of records.
pub fn names(text: &str) -> Vec<String> {
    let c: Vec<char> = text.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < c.len() {
        match c[i] {
            '"' => {
                i += 1;
                while i < c.len() && c[i] != '"' {
                    i += 1;
                }
                i += 1;
            }
            '\'' if c.get(i + 2) == Some(&'\'') => i += 3,
            ch if ch.is_alphanumeric() || ch == '_' => {
                let from = i;
                while i < c.len() && (c[i].is_alphanumeric() || c[i] == '_') {
                    i += 1;
                }
                let after = c[..from].iter().rev().find(|c| !c.is_whitespace());
                if ch.is_alphabetic() && !matches!(after, Some('.' | '\'')) && c.get(i) != Some(&'"') {
                    out.push(c[from..i].iter().collect::<String>().to_lowercase());
                }
            }
            _ => i += 1,
        }
    }
    out
}

/// `'Z'`, `"ZZZZ"`, `'H'`: a value for a net with more than one driver.
fn weak(value: &str) -> bool {
    let c: Vec<char> = value.chars().collect();
    let is = |ch: char| matches!(ch.to_ascii_lowercase(), 'z' | 'h' | 'l' | 'w');
    let one = c.windows(3).any(|w| w[0] == '\'' && w[2] == '\'' && is(w[1]));
    one || value.split('"').skip(1).step_by(2).any(|s| s.chars().any(is) && s.chars().all(|c| is(c) || "01xXuU-_".contains(c)))
}

/// `data_s(7 downto 4)`, `bus_s.valid`: the signal and the part of it.
fn target(text: &str, env: &Env) -> Option<(String, Part)> {
    let text = text.trim();
    let n = text.find(|c: char| !(c.is_alphanumeric() || c == '_')).unwrap_or(text.len());
    let name = text[..n].to_ascii_lowercase();
    if !name.starts_with(|c: char| c.is_alphabetic()) {
        return None;
    }
    let mut rest = text[n..].trim_start();
    let mut part = Vec::new();
    while !rest.is_empty() {
        if let Some(r) = rest.strip_prefix('.') {
            let r = r.trim_start();
            let n = r.find(|c: char| !(c.is_alphanumeric() || c == '_')).unwrap_or(r.len());
            part.push(Step::Field(r[..n].to_ascii_lowercase()));
            rest = r[n..].trim_start();
            continue;
        }
        let g = crate::design::groups(rest).into_iter().next()?;
        rest = rest.get(g.len() + 2..)?.trim_start();
        let low = format!(" {} ", g.split_whitespace().collect::<Vec<_>>().join(" ").to_ascii_lowercase());
        let known = if low.contains(" downto ") || low.contains(" to ") || low.contains("'range") {
            range_of(&g, env).filter(|r| r.len() > 0).map(|r| Step::Range(r.left.min(r.right), r.left.max(r.right)))
        } else {
            eval(&g, env).map(|v| Step::Range(v, v))
        };
        part.push(known.unwrap_or_else(|| Step::Some(low.trim().to_string())));
    }
    Some((name, part))
}

/// A row kept as text, which may do anything (`null;` does nothing).
fn is_text(n: &Node) -> Option<&str> {
    match &n.kind {
        NodeKind::Raw(s) if s.trim().to_ascii_lowercase().strip_suffix(';').is_some_and(|x| x.trim() == "null") => None,
        NodeKind::Raw(s) if !s.trim().is_empty() && !s.trim_start().starts_with("--") => Some(s),
        _ => None,
    }
}

fn block(n: &Node) -> Option<&Block> {
    match &n.kind {
        NodeKind::Block(b) => Some(b),
        NodeKind::Raw(_) => None,
    }
}

/// The field with what a signal assignment drives.
pub fn target_field(b: &Block) -> Option<usize> {
    match b.tpl.as_str() {
        "assign" | "delayed" | "condassign" | "condlist" => Some(0),
        "select" => Some(1),
        _ => None,
    }
}

impl<'a> Drivers<'a> {
    fn find(&mut self, name: &str) -> Option<&mut Signal<'a>> {
        let k = self.scopes.iter().rev().find_map(|s| s.get(name).copied())??;
        self.signals.get_mut(k)
    }

    fn read(&mut self, text: &str) {
        for n in names(text) {
            if let Some(s) = self.find(&n) {
                s.read = true;
            }
        }
    }

    /// Text that may do anything with the names in it.
    fn maybe(&mut self, text: &str, shared: bool) {
        for n in names(text) {
            if let Some(s) = self.find(&n) {
                (s.read, s.maybe) = (true, true);
                s.shared |= shared;
            }
        }
    }

    fn drive(&mut self, node: &'a Node, field: usize, text: &str, env: &Env, at: &At, own: (u64, usize, String)) {
        let to = target(text, env);
        let Some((name, part)) = to.filter(|(n, _)| self.find(n).is_some()) else { return self.maybe(text, false) };
        // (its indices are read)
        names(text).iter().skip(1).for_each(|n| self.read(n));
        let (by, who) = match &at.by {
            Some((id, who)) => ((*id, 0), who.clone()),
            None => ((own.0, own.1), own.2),
        };
        let under = at.under.clone();
        if let Some(s) = self.find(&name) {
            s.drives.push(Drive { by, who, node, field, part, under });
        }
    }

    /// The declarations of a region: its signals, and names that hide others.
    fn declare(&mut self, list: &'a [Node], env: &Env, at: &At) {
        for n in list {
            if let Some(text) = is_text(n) {
                self.maybe(text, true);
            }
            let (Some(b), Some(t)) = (block(n), n.tpl()) else { continue };
            match t.id {
                _ if t.cat == Cat::Section => self.declare(&b.bodies[0], env, at),
                "component" | "record" | "attribute" | "attrdecl" => {}
                "function" | "procedure" => {
                    self.scopes.push(HashMap::new());
                    self.declare(&b.bodies[0], env, at);
                    self.declare(&b.bodies[1], env, at);
                    // (one in a process: what it drives, the process does)
                    let own = || (n.id, format!("{} {}", t.id, b.fields[t.name].trim()));
                    let at = At { by: Some(at.by.clone().unwrap_or_else(own)), under: at.under.clone() };
                    self.statements(&b.bodies[2], &inside(n, env), &at);
                    self.scopes.pop();
                }
                "alias" => self.maybe(&b.fields[2], true),
                _ => {
                    let Some(d) = n.decl() else { continue };
                    if d.object() {
                        self.read(d.value());
                    }
                    for name in d.name.split(',').map(str::trim).filter(|x| !x.is_empty()) {
                        let what = (t.id == "signal").then(|| {
                            self.signals.push(Signal { node: n, name: name.into(), output: false, init: !d.value().is_empty(), read: false, maybe: false, shared: weak(d.value()), drives: Vec::new() });
                            self.signals.len() - 1
                        });
                        if let Some(s) = self.scopes.last_mut() {
                            s.insert(name.to_ascii_lowercase(), what);
                        }
                    }
                }
            }
        }
    }

    fn statements(&mut self, list: &'a [Node], env: &Env, at: &At) {
        for n in list {
            if let Some(text) = is_text(n) {
                self.maybe(text, true);
            }
            let (Some(b), Some(t)) = (block(n), n.tpl()) else { continue };
            if let Some(f) = target_field(b) {
                self.drive(n, f, &b.fields[f], env, at, (n.id, 0, "another assignment".into()));
                let rest = b.fields.iter().enumerate().filter(|(i, _)| *i != f).map(|(_, x)| x.as_str());
                let rows = b.bodies.iter().flatten().filter_map(block).flat_map(|b| b.fields.iter().map(|x| x.as_str()));
                for x in rest.chain(rows) {
                    self.read(x);
                    if weak(x) {
                        if let Some(s) = target(&b.fields[f], env).and_then(|(n, _)| self.find(&n)) {
                            s.shared = true;
                        }
                    }
                }
                continue;
            }
            match t.id {
                _ if t.cat == Cat::Section => self.statements(&b.bodies[0], env, at),
                _ if crate::template::is_comment(t) => {}
                _ if b.is_instance() => self.instance(n, b, env, at),
                "process" | "seqproc" | "seqproc_all" => {
                    b.fields.iter().skip(1).for_each(|f| self.read(f));
                    self.scopes.push(HashMap::new());
                    let env = inside(n, env);
                    let label = b.fields[0].trim();
                    let who = if label.is_empty() { "another process".into() } else { format!("process {label}") };
                    let at = At { by: Some((n.id, who)), under: at.under.clone() };
                    self.declare(&b.bodies[0], &env, &at);
                    b.bodies[1..].iter().for_each(|l| self.statements(l, &env, &at));
                    self.scopes.pop();
                    if t.id == "process" {
                        self.combinational.push((n, env));
                    }
                }
                "ifgen" => self.if_generate(n, b, env, at),
                "forgen" | "for" => {
                    let range = b.fields[2].trim();
                    self.read(range);
                    let mut at = at.clone();
                    match range_of(range, env) {
                        Some(r) if r.len() == 0 => continue,
                        Some(_) => {}
                        None if t.id == "forgen" => at.under.push((n.id, 0)),
                        None => {}
                    }
                    self.scopes.push(HashMap::from([(b.fields[1].trim().to_ascii_lowercase(), None)]));
                    let env = inside(n, env);
                    if t.id == "forgen" {
                        self.declare(&b.bodies[0], &env, &at);
                    }
                    self.statements(b.bodies.last().map_or(&[], |l| l), &env, &at);
                    self.scopes.pop();
                }
                // (which of its arguments a procedure drives)
                "call" => self.maybe(&b.fields.join(" "), false),
                _ => {
                    b.fields.iter().for_each(|f| self.read(f));
                    b.bodies.iter().for_each(|l| self.statements(l, env, at));
                }
            }
        }
    }

    fn if_generate(&mut self, n: &'a Node, b: &'a Block, env: &Env, at: &At) {
        // (what a constant switches off still counts as a driver, under a
        // condition of its own)
        let branch = |me: &mut Self, k: usize, on: Option<bool>, n: &'a Node, decls: &'a [Node], list: &'a [Node]| {
            let mut at = at.clone();
            if on != Some(true) {
                at.under.push((b.bodies.as_ptr() as u64, k));
            }
            me.scopes.push(HashMap::new());
            let env = inside(n, env);
            me.declare(decls, &env, &at);
            me.statements(list, &env, &at);
            me.scopes.pop();
        };
        self.read(&b.fields[1]);
        let first = truth(b.fields[1].trim(), env);
        branch(self, 0, first, n, &b.bodies[0], &b.bodies[1]);
        for (k, e) in b.bodies[2].iter().enumerate() {
            if let Some(x) = block(e).filter(|x| x.bodies.len() == 2) {
                x.fields.iter().for_each(|f| self.read(f));
                branch(self, k + 1, None, e, &x.bodies[0], &x.bodies[1]);
            }
        }
        let other = if b.bodies[2].is_empty() { first.map(|x| !x) } else { None };
        branch(self, usize::MAX, other, n, &[], &b.bodies[3]);
    }

    fn instance(&mut self, n: &'a Node, b: &'a Block, env: &Env, at: &At) {
        for x in b.bodies[0].iter().filter_map(block) {
            x.fields.iter().skip(1).for_each(|f| self.read(f));
        }
        let ports = self.idx.entities.get(&b.unit()).map(|e| &e.ports);
        for (k, x) in b.bodies[1].iter().enumerate() {
            if let Some(text) = is_text(x) {
                self.maybe(text, true);
            }
            let Some(a) = block(x).filter(|a| a.tpl == "assoc") else { continue };
            let actual = a.fields[1].trim();
            let formal = a.fields[0].trim().to_ascii_lowercase();
            // (`q(3 downto 0)`; one through a conversion: not known)
            let port = formal.split(['(', '.']).next().unwrap_or("").trim();
            let dir = ports.and_then(|p| p.iter().find(|p| p.name.eq_ignore_ascii_case(port))).map(|p| p.dir.as_str());
            match dir {
                Some("in") => self.read(actual),
                Some("out" | "buffer") if actual.eq_ignore_ascii_case("open") => {}
                Some("out" | "buffer") => self.drive(x, 1, actual, env, at, (n.id, k, format!("port {port} of {}", b.fields[0].trim()))),
                Some(_) => self.maybe(actual, true),
                None => self.maybe(actual, false),
            }
        }
    }
}

// ------------------------------------------------------------------ latches

struct Latches<'a> {
    env: &'a Env,
}

type Given = (String, Part);

impl Latches<'_> {
    /// What the statements drive, whatever is true.
    fn always(&self, list: &[Node]) -> Vec<Given> {
        let mut out: Vec<Given> = Vec::new();
        for b in list.iter().filter_map(block) {
            if let Some(f) = target_field(b) {
                // (`q <= d when en = '1';` has no `else`)
                let whole = match b.tpl.as_str() {
                    "condassign" => !b.fields[3].trim().is_empty(),
                    "condlist" => b.bodies[0].iter().filter_map(block).rfind(|x| x.tpl == "branch").is_some_and(|x| x.fields[1].trim().is_empty()),
                    _ => true,
                };
                out.extend(target(&b.fields[f], self.env).filter(|_| whole));
                continue;
            }
            match self.branches(b) {
                Some(l) => out.extend(in_all(l.into_iter().map(|(_, l)| self.always(l)).collect())),
                None => b.bodies.iter().for_each(|l| out.extend(self.always(l))),
            }
        }
        out
    }

    /// The branches of an `if` or a `case`, and how each is called; an `if`
    /// without an `else` has an empty one.
    fn branches<'n>(&self, b: &'n Block) -> Option<Vec<(String, &'n [Node])>> {
        let mut out: Vec<(String, &[Node])> = Vec::new();
        match b.tpl.as_str() {
            "if" => {
                let elsifs = b.bodies[1].iter().filter_map(block).filter(|x| x.tpl == "elsif").map(|x| (x.fields[0].trim(), &x.bodies[0]));
                for (c, l) in [(b.fields[0].trim(), &b.bodies[0])].into_iter().chain(elsifs) {
                    match truth(c, self.env) {
                        Some(false) => {}
                        Some(true) => {
                            out.push((format!("if {c}"), l));
                            return Some(out);
                        }
                        None => out.push((format!("when {}", crate::expr::joined(c)), l)),
                    }
                }
                let other = &b.bodies[2];
                let what = match level(b.fields[0].trim()) {
                    Some(clk) => format!("while {clk} is low (rising_edge({clk}) makes registers)"),
                    None if other.is_empty() => "where the `if` has no `else`".into(),
                    None => "in the `else`".into(),
                };
                out.push((what, other));
            }
            "case" => out.extend(b.bodies[0].iter().filter_map(block).filter(|w| w.tpl == "when").map(|w| (format!("in `when {}`", crate::expr::joined(w.fields[0].trim())), w.bodies[0].as_slice()))),
            _ => return None,
        }
        Some(out)
    }

    /// Where `p` is driven in the list, in order: its rows.
    fn rows<'n>(&self, list: &'n [Node], name: &str, out: &mut Vec<(&'n Node, usize, Part)>) {
        for n in list {
            let Some(b) = block(n) else { continue };
            if let Some(f) = target_field(b) {
                out.extend(target(&b.fields[f], self.env).filter(|(x, _)| x == name).map(|(_, p)| (n, f, p)));
            }
            b.bodies.iter().for_each(|l| self.rows(l, name, out));
        }
    }

    /// The branch in which nothing is given to `p`.
    fn missing(&self, list: &[Node], (name, part): (&str, &Part)) -> Option<String> {
        let has = |l: &[Node]| self.always(l).iter().any(|(n, q)| n == name && covers(q, part));
        let touches = |l: &[Node]| {
            let mut rows = Vec::new();
            self.rows(l, name, &mut rows);
            rows.iter().any(|(_, _, q)| overlap(q, part) != Some(false))
        };
        for b in list.iter().rev().filter_map(block).filter(|b| b.bodies.iter().any(|l| touches(l))) {
            let Some(l) = self.branches(b) else {
                if let Some(x) = b.bodies.iter().find_map(|l| self.missing(l, (name, part))) {
                    return Some(x);
                }
                continue;
            };
            // (one without it first, then further in)
            if let Some((what, _)) = l.iter().find(|(_, l)| !has(l) && !touches(l)) {
                return Some(what.clone());
            }
            if let Some(x) = l.iter().filter(|(_, l)| !has(l)).find_map(|(_, l)| self.missing(l, (name, part))) {
                return Some(x);
            }
        }
        None
    }
}

/// `if clk then`, `if (clk = '1') then`: a clock taken as a condition.
pub fn level(condition: &str) -> Option<&str> {
    let mut c = condition.trim();
    while let Some(x) = c.strip_prefix('(').and_then(|x| x.strip_suffix(')')) {
        c = x.trim();
    }
    let name = c.split_once('=').filter(|(_, v)| v.trim() == "'1'").map_or(c, |(n, _)| n.trim());
    // (`clk`, `clk125_s`, `rx_clk_i`; not `clk_en_s`, `clk_valid`)
    let low = name.to_ascii_lowercase();
    let clock = |w: &str| w.trim_end_matches(|c: char| c.is_ascii_digit()) == "clk" || w == "clock";
    let words: Vec<&str> = low.split('_').collect();
    let other = |w: &&str| ["en", "ena", "enable", "valid", "ok", "good", "lock", "locked", "lost", "sel", "cnt", "count", "stop", "div", "on", "off", "tick", "old", "prev"].contains(w);
    (words.iter().any(|w| clock(w)) && !words.iter().any(other) && low.chars().all(|c| c.is_alphanumeric() || c == '_')).then_some(name)
}

/// What all of the branches give a value.
fn in_all(mut sets: Vec<Vec<Given>>) -> Vec<Given> {
    let mut out = Vec::new();
    for i in 0..sets.len() {
        let mine = std::mem::take(&mut sets[i]);
        out.extend(mine.iter().filter(|x| sets.iter().enumerate().all(|(j, s)| j == i || s.iter().any(|q| q.0 == x.0 && covers(&q.1, &x.1)))).cloned());
        sets[i] = mine;
    }
    out
}

/// A process without a clock whose statements are all known.
fn combinational(b: &Block) -> bool {
    fn fine(list: &[Node]) -> bool {
        list.iter().all(|n| {
            let edge = |x: &String| ["rising_edge", "falling_edge", "'event", "'stable", "'last_value"].iter().any(|w| x.to_ascii_lowercase().replace(' ', "").contains(w));
            is_text(n).is_none() && block(n).is_none_or(|b| !matches!(b.tpl.as_str(), "wait" | "exit" | "next" | "return") && !b.fields.iter().any(edge) && b.bodies.iter().all(|l| fine(l)))
        })
    }
    !b.fields[1].trim().is_empty() && fine(&b.bodies[1])
}

// -------------------------------------------------------------------- check

pub fn check(doc: &Doc, compiled: &Compiled, idx: &Index) -> Vec<Diag> {
    let mut out = Vec::new();
    let mut say = |n: &Node, f: usize, msg: String, sev: Sev| {
        let Some(nl) = compiled.map.get(&n.id) else { return };
        let (Some((line, col)), Some((end_line, end_col))) = (nl.place(f, 0), nl.place(f, usize::MAX)) else { return };
        out.push(Diag { line, col, end_line, end_col, msg, sev });
    };
    for (i, n) in doc.root.iter().enumerate() {
        let Some(b) = block(n).filter(|b| b.tpl == "architecture") else { continue };
        let entity = entity_of(doc, b, i);
        let env = architecture(n, &entity, idx);
        let mut d = Drivers { idx, signals: Vec::new(), scopes: vec![HashMap::new()], combinational: Vec::new() };
        // its ports, from the entity in this file or the project's
        let here = doc.root.iter().filter_map(block).find(|e| e.tpl == "entity" && e.fields[0].trim().eq_ignore_ascii_case(&entity));
        let mut ports = Vec::new();
        if let Some(e) = here {
            ports.extend(e.bodies[1].iter().filter_map(|p| p.decl()).flat_map(|p| p.name.split(',').map(move |x| (x.trim().to_string(), p.mode().to_ascii_lowercase(), !p.value().is_empty())).collect::<Vec<_>>()));
        } else if let Some(e) = idx.entities.get(&entity) {
            ports.extend(e.ports.iter().map(|p| (p.name.clone(), p.dir.clone(), true)));
        }
        let inert = ports.is_empty();
        for (name, dir, init) in ports {
            d.scopes[0].insert(name.to_ascii_lowercase(), Some(d.signals.len()));
            let output = dir == "out" || dir == "buffer";
            d.signals.push(Signal { node: n, name, output, init, read: false, maybe: !output, shared: dir == "inout", drives: Vec::new() });
        }
        d.scopes.push(HashMap::new());
        d.declare(&b.bodies[0], &env, &At::default());
        d.statements(&b.bodies[1], &env, &At::default());

        let empty = !b.bodies[1].iter().any(|n| is_text(n).is_some() || n.tpl().is_some_and(|t| !crate::template::is_comment(t)));
        for s in &d.signals {
            if s.drives.is_empty() && !s.init && !s.maybe {
                if s.output && !empty {
                    say(n, 0, format!("nothing drives the output {}", s.name), Sev::Warning);
                } else if s.read && !s.output {
                    say(s.node, 0, format!("nothing drives {}, and it is read", s.name), Sev::Warning);
                }
            }
            if s.shared {
                continue;
            }
            let two = s.drives.iter().enumerate().find_map(|(k, x)| s.drives[..k].iter().find(|y| y.by != x.by && y.under == x.under && overlap(&x.part, &y.part) == Some(true)).map(|y| (x, y)));
            if let Some((x, y)) = two {
                say(x.node, x.field, format!("{} is driven by {} too", s.name, y.who), Sev::Warning);
            }
        }
        // (a testbench's processes are not hardware)
        for (n, env) in d.combinational.iter().filter(|_| !inert) {
            let Some(b) = block(n).filter(|b| combinational(b)) else { continue };
            let l = Latches { env };
            let always = l.always(&b.bodies[1]);
            let mut done: Vec<String> = Vec::new();
            fn written<'n>(list: &'n [Node], out: &mut Vec<(&'n Node, usize)>) {
                for n in list {
                    let Some(b) = block(n) else { continue };
                    out.extend(target_field(b).map(|f| (n, f)));
                    b.bodies.iter().for_each(|l| written(l, out));
                }
            }
            let mut rows = Vec::new();
            written(&b.bodies[1], &mut rows);
            for (row, f) in rows {
                let text = block(row).map_or("", |b| b.fields[f].trim());
                let Some((name, part)) = target(text, env).filter(|(n, _)| !done.contains(n)) else { continue };
                if always.iter().any(|(n, q)| *n == name && overlap(q, &part) != Some(false)) {
                    continue;
                }
                let Some(why) = l.missing(&b.bodies[1], (&name, &part)) else { continue };
                done.push(name);
                say(row, f, format!("{LATCH}{} keeps its value {why}", crate::expr::joined(text)), Sev::Warning);
            }
        }
    }
    out
}
