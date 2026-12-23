//! What each row of an architecture says at a moment of the waveform: the
//! value of what it declares or assigns, whether its condition holds, which
//! `when` is taken.

use super::{on_edge, turns_of, Eval, V};
use crate::design::Names;
use crate::doc::{Block, Node, NodeKind, RowKind};
use crate::template::Cat;
use crate::widths::inside;
use std::collections::HashMap;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Is {
    Value,
    /// its condition holds, it is the one taken
    Yes,
    No,
    /// a condition with something in it the waveform does not have
    Unknown,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Note {
    pub is: Is,
    pub text: String,
    /// in a branch that is not taken: only for the row the cursor is on
    pub quiet: bool,
}

pub type Notes = HashMap<(u64, RowKind), Note>;

/// Most values shown on a row.
const MANY: usize = 4;

/// Where in the code the walk is.
#[derive(Clone)]
struct At<'a> {
    e: Eval<'a>,
    /// its branch is taken, as far as is known
    on: bool,
    /// after an edge: what is assigned comes with the next one
    clocked: bool,
}

pub struct Walk<'a> {
    /// how signal `i` is shown
    pub radix: &'a dyn Fn(usize) -> u32,
    /// the iterations chosen, by generate (`a_gen[0].b_gen`)
    pub turns: &'a HashMap<String, i64>,
    pub out: Notes,
}

fn tick(is: Option<bool>) -> Is {
    match is {
        Some(true) => Is::Yes,
        Some(false) => Is::No,
        None => Is::Unknown,
    }
}

/// The blocks in a list that are one of these.
fn blocks<'n>(l: &'n [Node], of: &'static [&'static str]) -> impl Iterator<Item = (u64, &'n Block)> {
    l.iter().filter_map(move |n| match &n.kind {
        NodeKind::Block(b) if of.contains(&b.tpl.as_str()) => Some((n.id, b)),
        _ => None,
    })
}

impl<'a> Walk<'a> {
    /// An entity or an architecture, seen with `e`.
    pub fn unit(&mut self, n: &Node, e: Eval<'a>) {
        let NodeKind::Block(b) = &n.kind else { return };
        let at = At { e: Eval { env: inside(n, &e.env), ..e }, on: true, clocked: false };
        b.bodies.iter().for_each(|l| self.list(l, &at));
    }

    fn note(&mut self, id: u64, kind: RowKind, at: &At, is: Is, text: String) {
        self.out.insert((id, kind), Note { is, text, quiet: !at.on });
    }

    fn list(&mut self, l: &[Node], at: &At<'a>) {
        for n in l {
            if let NodeKind::Block(b) = &n.kind {
                self.block(n, b, at);
            }
        }
    }

    /// `05`, `valid 1, level 2`: a name, whatever is in it.
    fn named(&self, name: &str, at: &At) -> Option<String> {
        if let Some(r) = at.e.read(name) {
            return Some(at.e.show(&r, self.radix));
        }
        let parts = at.e.whole(name);
        let one = |(p, i): &(String, usize)| Some(format!("{} {}", p.trim_start_matches('.'), at.e.wave.fmt(*i, at.e.wave.value(*i, at.e.k)?, (self.radix)(*i))));
        let mut l: Vec<String> = parts.iter().take(MANY).filter_map(one).collect();
        if parts.len() > MANY {
            l.push("…".into());
        }
        (!l.is_empty()).then(|| l.join(", "))
    }

    /// `en_s 1, cnt_s 05`
    fn values(&self, condition: &str, at: &At) -> String {
        let mut out: Vec<String> = Vec::new();
        for n in at.e.reads(condition) {
            let one = format!("{} {}", n.text, at.e.show(&n.read, self.radix));
            if !out.contains(&one) {
                out.push(one);
            }
        }
        if out.len() > MANY {
            out.truncate(MANY);
            out.push("…".into());
        }
        out.join(", ")
    }

    /// The tick and the values of a condition, on its row.
    fn condition(&mut self, id: u64, text: &str, at: &At) -> Option<bool> {
        let (is, values) = (at.e.truth(text), self.values(text, at));
        // an edge: what waits for it is what comes next, taken or not
        if is.is_some() || (!on_edge(text) && !values.is_empty()) {
            self.note(id, RowKind::Header, at, tick(is), values);
        }
        is
    }

    /// The target's value; in a register, the one that comes too.
    fn assigned(&self, target: &str, value: Option<&str>, at: &At) -> Option<String> {
        let now = self.named(target, at)?;
        let next = value.filter(|_| at.clocked && at.on).and_then(|v| self.given(target, v, at));
        Some(match next.filter(|n| *n != now) {
            Some(n) => format!("= {now} → {n}"),
            None => format!("= {now}"),
        })
    }

    /// `value`, as `target` would show it.
    fn given(&self, target: &str, value: &str, at: &At) -> Option<String> {
        let (r, v) = (at.e.read(target)?, at.e.value(value)?);
        // `(others => '0')` of a slice: as long as it is
        let v = match (v, &r.value) {
            (V::Fill(c), Some(V::Bits(b, s))) => V::Bits(c.to_string().repeat(b.len()), *s),
            (V::Fill(_), _) => return None,
            (v, _) => v,
        };
        Some(at.e.shown(&v, Some(r.signal).filter(|_| !r.part), (self.radix)(r.signal)))
    }

    fn block(&mut self, n: &Node, b: &Block, at: &At<'a>) {
        let field = |i: usize| b.fields.get(i).map_or("", |f| f.trim());
        let within = || Eval { env: inside(n, &at.e.env), ..at.e.clone() };
        match b.tpl.as_str() {
            "signal" | "port" => {
                let l: Vec<String> = field(0).split(',').filter_map(|x| self.named(x, at)).collect();
                if !l.is_empty() {
                    self.note(n.id, RowKind::Header, at, Is::Value, format!("= {}", l.join(", ")));
                }
            }
            "assign" | "delayed" => {
                if let Some(t) = self.assigned(field(0), Some(field(1)), at) {
                    self.note(n.id, RowKind::Header, at, Is::Value, t);
                }
            }
            "condassign" => {
                let taken = at.e.truth(field(2));
                let value = taken.map(|t| field(if t { 1 } else { 3 })).filter(|v| !v.is_empty());
                let (now, values) = (self.assigned(field(0), value, at).unwrap_or_default(), self.values(field(2), at));
                let text = [now, values].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join(" · ");
                if !text.is_empty() {
                    self.note(n.id, RowKind::Header, at, tick(taken), text);
                }
            }
            "condlist" | "select" => self.alternatives(n.id, b, at),
            "process" => {
                // `wait until rising_edge(clk)`
                let clocked = blocks(&b.bodies[1], &["wait"]).any(|(_, w)| w.fields.iter().any(|f| on_edge(f)));
                self.list(&b.bodies[1], &At { e: within(), on: at.on, clocked });
            }
            "seqproc" | "seqproc_all" => {
                let reset = at.e.truth(&format!("{} = {}", field(2), field(3)));
                if reset.is_some() {
                    self.note(n.id, RowKind::Open(1), at, tick(reset), self.values(field(2), at));
                    self.note(n.id, RowKind::Open(2), at, tick(reset.map(|r| !r)), String::new());
                }
                for (body, off) in [(1, Some(false)), (2, Some(true))] {
                    self.list(&b.bodies[body], &At { e: within(), on: at.on && reset != off, clocked: true });
                }
            }
            "if" => {
                let elsif = blocks(&b.bodies[1], &["elsif"]).map(|(id, e)| (id, e.fields[0].trim(), &e.bodies[0]));
                // may one still come?
                let mut left = Some(true);
                for (id, c, body) in std::iter::once((n.id, field(0), &b.bodies[0])).chain(elsif) {
                    let here = At { on: at.on && left != Some(false), ..at.clone() };
                    let is = self.condition(id, c, &here);
                    self.list(body, &At { on: here.on && is != Some(false), clocked: at.clocked || on_edge(c), ..here });
                    left = after(left, is);
                }
                if left == Some(true) && !b.bodies[2].is_empty() {
                    self.note(n.id, RowKind::Open(2), at, Is::Yes, String::new());
                }
                self.list(&b.bodies[2], &At { on: at.on && left != Some(false), ..at.clone() });
            }
            "case" => {
                let v = at.e.value(field(0));
                if let Some(t) = self.named(field(0), at).or_else(|| v.as_ref().map(|v| at.e.shown(v, None, 16))) {
                    self.note(n.id, RowKind::Header, at, Is::Value, format!("= {t}"));
                }
                let mut left = v.is_some().then_some(true);
                for (id, w) in blocks(&b.bodies[0], &["when"]) {
                    let is = if left == Some(false) { Some(false) } else { v.as_ref().and_then(|v| at.e.chosen(&w.fields[0], v)) };
                    if is == Some(true) && left == Some(true) {
                        self.note(id, RowKind::Header, at, Is::Yes, String::new());
                    }
                    self.list(&w.bodies[0], &At { on: at.on && is != Some(false), ..at.clone() });
                    left = after(left, is);
                }
            }
            "while" => {
                self.condition(n.id, field(1), at);
                self.list(&b.bodies[0], at);
            }
            "for" => self.list(&b.bodies[0], &At { e: within(), ..at.clone() }),
            "loop" => self.list(&b.bodies[0], at),
            "instance" | "compinst" | "plaininst" => {
                for (id, x) in blocks(&b.bodies[1], &["assoc"]) {
                    let actual = x.fields[1].trim();
                    let made = || at.e.value(actual).filter(|v| !matches!(v, V::Word(_) | V::Fill(_))).map(|v| at.e.shown(&v, None, 16));
                    if let Some(t) = self.named(actual, at).or_else(made) {
                        self.note(id, RowKind::Header, at, Is::Value, format!("= {t}"));
                    }
                }
            }
            "forgen" => {
                let key = format!("{}{}", at.e.gens, field(0).to_ascii_lowercase());
                let all = turns_of(&at.e, &key, field(2));
                let Some(i) = self.turns.get(&key).filter(|i| all.contains(i)).or(all.first()).copied() else { return };
                let mut var = Names::default();
                var.constant(&field(1).to_ascii_lowercase(), "integer", &i.to_string());
                self.note(n.id, RowKind::Header, at, Is::Value, format!("{} = {i}", field(1)));
                let e = Eval { env: inside(n, &at.e.env).with(var), gens: format!("{key}[{i}]."), ..at.e.clone() };
                b.bodies.iter().for_each(|l| self.list(l, &At { e: e.clone(), ..at.clone() }));
            }
            "ifgen" => {
                let here = At { e: Eval { gens: format!("{}{}.", at.e.gens, field(0).to_ascii_lowercase()), ..within() }, ..at.clone() };
                let mut left = Some(true);
                let others = blocks(&b.bodies[2], &["elsifgen", "elsegen"]).map(|(_, e)| (if e.tpl == "elsegen" { "true" } else { e.fields[0].trim() }, &e.bodies[..]));
                for (c, bodies) in std::iter::once((field(1), &b.bodies[..2])).chain(others) {
                    // what is not built has no signals either
                    let is = if left == Some(false) { Some(false) } else { at.e.truth(c) };
                    bodies.iter().filter(|_| is != Some(false)).for_each(|l| self.list(l, &here));
                    left = after(left, is);
                }
                b.bodies[3].iter().filter(|_| left != Some(false)).for_each(|x| self.list(std::slice::from_ref(x), &here));
            }
            _ if n.tpl().is_some_and(|t| t.cat == Cat::Section) => b.bodies.iter().for_each(|l| self.list(l, at)),
            _ => {}
        }
    }

    /// `t <= a when c else …`, `with s select t <= …`: a row for each value.
    fn alternatives(&mut self, id: u64, b: &Block, at: &At<'a>) {
        let select = b.tpl == "select";
        // (the target, the first value and its condition)
        let [t, v, c] = if select { [1, 2, 3] } else { [0, 1, 2] };
        let more = blocks(&b.bodies[0], &["branch", "choice"]).map(|(id, r)| (id, r.fields[0].as_str(), r.fields[1].trim()));
        let rows: Vec<(u64, &str, &str)> = std::iter::once((id, b.fields[v].as_str(), b.fields[c].trim())).chain(more).collect();
        let selector = at.e.value(&b.fields[0]).filter(|_| select);
        let mut left = Some(true);
        let mut taken = None;
        for (id, value, c) in rows {
            if left == Some(false) {
                break;
            }
            let is = if select {
                selector.as_ref().and_then(|v| at.e.chosen(c, v))
            } else if c.is_empty() {
                Some(true)
            } else {
                self.condition(id, c, at)
            };
            if is == Some(true) && left == Some(true) {
                taken = Some(value);
                if select || c.is_empty() {
                    self.note(id, RowKind::Header, at, Is::Yes, String::new());
                }
            }
            left = after(left, is);
        }
        // the first row has the target too
        if let Some(t) = self.assigned(b.fields[t].trim(), taken, at) {
            let had = self.out.remove(&(id, RowKind::Header));
            let more = had.as_ref().map(|h| h.text.as_str()).filter(|t| !t.is_empty()).map(|t| format!(" · {t}")).unwrap_or_default();
            self.note(id, RowKind::Header, at, had.map_or(Is::Value, |h| h.is), format!("{t}{more}"));
        }
    }
}

/// May one of the next still be taken, after one that is or is not?
fn after(left: Option<bool>, is: Option<bool>) -> Option<bool> {
    match (left, is) {
        (Some(false), _) | (_, Some(true)) => Some(false),
        (l, Some(false)) => l,
        _ => None,
    }
}
