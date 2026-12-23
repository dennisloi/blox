//! Safe ways from one clock to another, as VHDL to put in: two registers for
//! a level, a toggle for pulses, a handshake for anything with several bits,
//! a gray code for counters.

use crate::clocks::{Crossing, Edge, How, Source};
use crate::diagram::nets::is_reset;
use crate::doc::{Block, Doc, Node, NodeKind, Path};
use crate::drivers::{names, target_field};
use crate::template::Cat;
use std::collections::HashSet;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum By {
    /// two registers
    Level,
    /// each clock it is '1' for is one there
    Pulse,
    Handshake,
    Gray,
}

/// What to put where.
#[derive(Clone, Debug)]
pub struct Plan {
    pub by: By,
    pub signal: String,
    /// what is read in its place
    pub instead: String,
    pub declarations: String,
    pub statements: String,
    /// the block that has the signal (its lists: declarations, statements),
    /// the declaration they go after (none: at the end), the statement they
    /// go before
    pub region: Path,
    pub after: Option<Path>,
    pub before: usize,
    /// the processes / instances that read it
    pub readers: Vec<u64>,
    /// `clk_a → clk_b`
    pub way: String,
}

fn block(n: &Node) -> Option<&Block> {
    match &n.kind {
        NodeKind::Block(b) => Some(b),
        NodeKind::Raw(_) => None,
    }
}

/// Where a signal is declared: the path of its row.
fn declared(list: &[Node], body: usize, at: &Path, name: &str) -> Option<Path> {
    list.iter().enumerate().find_map(|(i, n)| {
        let mut p = at.clone();
        p.push((body, i));
        match block(n) {
            Some(b) if n.tpl().is_some_and(|t| t.cat == Cat::Section) => declared(&b.bodies[0], 0, &p, name),
            _ => n.decl().filter(|d| d.t.id == "signal" && d.is(name)).map(|_| p),
        }
    })
}

/// Every name in a list, lower case.
fn used(list: &[Node], out: &mut HashSet<String>) {
    for n in list {
        match &n.kind {
            NodeKind::Raw(s) => out.extend(names(s)),
            NodeKind::Block(b) => {
                b.fields.iter().for_each(|f| out.extend(names(f)));
                b.bodies.iter().for_each(|l| used(l, out));
            }
        }
    }
}

/// Does a signal only count: `+ 1` or `- 1`, and to 0 in a reset?
fn counts(list: &[Node], name: &str, reset: bool, steps: &mut usize) -> bool {
    list.iter().filter_map(block).all(|b| {
        if let Some(f) = target_field(b) {
            let is = |x: &str| names(x).first().is_some_and(|x| x == name);
            if is(&b.fields[f]) {
                let v: String = b.fields[1].to_ascii_lowercase().chars().filter(|c| !c.is_whitespace()).collect();
                let step = v == format!("{name}+1") || v == format!("{name}-1");
                *steps += usize::from(step);
                return b.tpl == "assign" && (step || v == name || reset && v == "(others=>'0')");
            }
        }
        b.bodies.iter().enumerate().all(|(k, l)| {
            let off = match b.tpl.as_str() {
                "if" | "elsif" => k == 0 && names(&b.fields[0]).iter().any(|n| is_reset(n)),
                "seqproc" | "seqproc_all" => k == 1,
                _ => false,
            };
            counts(l, name, reset || off, steps)
        })
    })
}

/// The type of a signal, and whether it is one bit (`Some(true)`: a boolean).
struct Kind {
    ty: String,
    bit: Option<bool>,
}

fn kind(name: &str, ty: &str) -> Kind {
    let low = ty.trim().to_ascii_lowercase();
    let base = low.split('(').next().unwrap_or("").trim().rsplit('.').next().unwrap_or("").to_string();
    let bit = match base.as_str() {
        "std_logic" | "std_ulogic" | "bit" => Some(false),
        "boolean" => Some(true),
        _ => None,
    };
    let vector = matches!(base.as_str(), "std_logic_vector" | "std_ulogic_vector" | "unsigned" | "signed" | "bit_vector");
    // (a port may leave its range to what is connected)
    let ty = if vector && !low.contains('(') { format!("{}({name}'range)", ty.trim()) } else { ty.trim().to_string() };
    Kind { ty, bit }
}

/// The ways for a crossing in the architecture that is root node `i`, the
/// best first. None for one that is fine, or of logic that mixes clocks.
pub fn plans(doc: &Doc, i: usize, x: &Crossing) -> Vec<Plan> {
    let arch: Path = vec![(0, i)];
    if !matches!(x.how, How::Direct | How::Bus | How::Once) || x.source == Source::Mixed {
        return vec![];
    }
    let paths: Vec<Path> = x.readers.iter().filter_map(|id| doc.path_of(*id)).collect();
    let Some(first) = paths.first() else { return vec![] };
    // the innermost block around the readers that declares it
    let inner = (1..first.len()).rev().map(|k| first[..k].to_vec()).filter(|p| paths.iter().all(|q| q.starts_with(p)));
    let found = inner.filter_map(|p| block(doc.node(&p)).filter(|b| b.bodies.len() > 1).and_then(|b| declared(&b.bodies[0], 0, &p, &x.signal)).map(|d| (p, d))).next();
    let (region, after) = found.map_or((arch.clone(), None), |(p, d)| (p, Some(d)));
    let Some(decl) = doc.name_at(first, &x.signal) else { return vec![] };
    let k = kind(&x.signal, decl.ty());
    let init = Some(decl.value().trim()).filter(|v| !v.is_empty()).map(|v| format!(" := {v}")).unwrap_or_default();
    let Some(before) = paths.iter().map(|p| p[region.len()].1).min() else { return vec![] };

    let mut taken = HashSet::new();
    used(&doc.root, &mut taken);
    let mut counted = 0;
    let gray = k.ty.to_ascii_lowercase().starts_with("unsigned") && x.source == Source::Clocked && block(&doc.root[i]).is_some_and(|b| counts(&b.bodies[1], &x.signal.to_ascii_lowercase(), false, &mut counted)) && counted > 0;
    let ways: &[By] = match k.bit {
        Some(_) => &[By::Level, By::Pulse],
        None if gray => &[By::Gray, By::Handshake],
        None => &[By::Handshake],
    };
    // (a file of `bit`s has no std_logic)
    let ieee = ["std_logic", "std_ulogic", "std_logic_vector", "std_ulogic_vector", "unsigned", "signed"].iter().any(|t| taken.contains(*t));
    let bit = if ieee { "std_logic" } else { "bit" };
    ways.iter()
        .map(|by| {
            let w = Write { x, k: &k, init: &init, bit, stem: stem(x, *by, &taken) };
            let (instead, declarations, statements) = w.text(*by);
            Plan { by: *by, signal: x.signal.clone(), instead, declarations, statements, region: region.clone(), after: after.clone(), before, readers: x.readers.clone(), way: format!("{} → {}", x.from, x.to) }
        })
        .collect()
}

/// `data` of `data_s`, or more of a name when that one is in use.
fn stem(x: &Crossing, by: By, taken: &HashSet<String>) -> String {
    fn cut(name: &str) -> &str {
        ["_s", "_i", "_o", "_r", "_q"].iter().find_map(|e| name.strip_suffix(e)).filter(|s| !s.is_empty()).unwrap_or(name)
    }
    let own = cut(&x.signal).to_string();
    let to = cut(&x.to);
    let to = to.strip_prefix("clk_").or(to.strip_suffix("_clk")).unwrap_or(to);
    let free = |s: &String| new_names(by).iter().all(|n| !taken.contains(&format!("{s}_{n}").to_ascii_lowercase()) && !taken.contains(&format!("{s}_{n}_s").to_ascii_lowercase()));
    let more = (2..).map(|n| format!("{own}_{to}{n}"));
    [own.clone(), format!("{own}_{to}")].into_iter().chain(more).find(free).unwrap_or(own)
}

fn new_names(by: By) -> &'static [&'static str] {
    match by {
        By::Level => &["reg", "meta", "sync", "launch"],
        By::Pulse => &["toggle", "shift", "pulse", "send", "take"],
        By::Handshake => &["hold", "req", "ack", "req_shift", "ack_shift", "sync", "send", "take"],
        By::Gray => &["gray", "gray_meta", "gray_sync", "sync", "encode", "decode"],
    }
}

struct Write<'a> {
    x: &'a Crossing,
    k: &'a Kind,
    init: &'a str,
    bit: &'static str,
    stem: String,
}

impl Write<'_> {
    /// `data_sync_s` when the signals here end in `_s`, or `_i`, `_o`.
    fn name(&self, what: &str) -> String {
        let end = if ["_s", "_i", "_o"].iter().any(|e| self.x.signal.to_ascii_lowercase().ends_with(e)) { "_s" } else { "" };
        format!("{}_{what}{end}", self.stem)
    }

    fn process(&self, what: &str, clock: &Edge, declarations: &str, body: &str) -> String {
        let edge = if clock.falling { "falling_edge" } else { "rising_edge" };
        format!("{0}_{what} : process ({1}) is\n{declarations}begin\nif {edge}({1}) then\n{body}end if;\nend process {0}_{what};\n\n", self.stem, clock.clock)
    }

    /// (what is read instead, declarations, statements)
    fn text(&self, by: By) -> (String, String, String) {
        let (x, ty, init, bit) = (self.x, &self.k.ty, self.init, self.bit);
        let [from, to] = &x.clocks;
        let n = |what: &str| self.name(what);
        let s = &x.signal;
        match by {
            By::Level => {
                let (meta, sync) = (n("meta"), n("sync"));
                let mut decl = format!("signal {meta} : {ty}{init};\nsignal {sync} : {ty}{init};\n");
                let mut text = String::new();
                let mut start = s.clone();
                // logic may flicker: a register before it leaves its clock
                if x.source == Source::Logic {
                    start = n("reg");
                    decl = format!("signal {start} : {ty}{init};\n{decl}");
                    text = format!("-- {s} is logic: a register before it leaves {}\n{}", x.from, self.process("launch", from, "", &format!("{start} <= {s};\n")));
                }
                text += &format!("-- {s} into {}: two registers, the first may be metastable\n{}", x.to, self.process("sync", to, "", &format!("{meta} <= {start};\n{sync} <= {meta};\n")));
                (sync, decl, text)
            }
            By::Pulse => {
                let (toggle, shift, pulse) = (n("toggle"), n("shift"), n("pulse"));
                let boolean = self.k.bit == Some(true);
                let on = if boolean { s.clone() } else { format!("{s} = '1'") };
                let out = if boolean { format!("{shift}(2) /= {shift}(1)") } else { format!("{shift}(2) xor {shift}(1)") };
                let decl = format!("signal {toggle} : {bit} := '0';\nsignal {shift} : {bit}_vector(2 downto 0) := (others => '0');\nsignal {pulse} : {ty};\n");
                let text = format!(
                    "-- pulses of {s} into {}: each one a change of {toggle}\n{}{}{pulse} <= {out};\n\n",
                    x.to,
                    self.process("send", from, "", &format!("if {on} then\n{toggle} <= not {toggle};\nend if;\n")),
                    self.process("take", to, "", &format!("{shift} <= {shift}(1 downto 0) & {toggle};\n")),
                );
                (pulse, decl, text)
            }
            By::Handshake => {
                let (hold, req, ack, sync) = (n("hold"), n("req"), n("ack"), n("sync"));
                let (req_shift, ack_shift) = (n("req_shift"), n("ack_shift"));
                let decl = format!("signal {hold} : {ty}{init};\nsignal {sync} : {ty}{init};\nsignal {req} : {bit} := '0';\nsignal {ack} : {bit} := '0';\nsignal {req_shift} : {bit}_vector(1 downto 0) := (others => '0');\nsignal {ack_shift} : {bit}_vector(1 downto 0) := (others => '0');\n");
                let send = format!("{ack_shift} <= {ack_shift}(0) & {ack};\nif {ack_shift}(1) = {req} then\n{hold} <= {s};\n{req} <= not {req};\nend if;\n");
                let take = format!("{req_shift} <= {req_shift}(0) & {req};\nif {req_shift}(1) /= {ack} then\n{sync} <= {hold};\n{ack} <= {req_shift}(1);\nend if;\n");
                let text = format!("-- {s} into {}, whole: {hold} stays as it is until {} has taken it\n{}{}", x.to, x.to, self.process("send", from, "", &send), self.process("take", to, "", &take));
                (sync, decl, text)
            }
            By::Gray => {
                let (gray, meta, gsync, sync) = (n("gray"), n("gray_meta"), n("gray_sync"), n("sync"));
                let decl = format!("signal {gray} : {ty} := (others => '0');\nsignal {meta} : {ty} := (others => '0');\nsignal {gsync} : {ty} := (others => '0');\nsignal {sync} : {ty}{init};\n");
                let back = format!("{meta} <= {gray};\n{gsync} <= {meta};\nbit_v := '0';\nfor i in {gsync}'range loop\nbit_v := bit_v xor {gsync}(i);\n{sync}(i) <= bit_v;\nend loop;\n");
                let text = format!(
                    "-- {s} into {}: in gray code one bit changes for each step\n{}{}",
                    x.to,
                    self.process("encode", from, "", &format!("{gray} <= {s} xor shift_right({s}, 1);\n")),
                    self.process("decode", to, &format!("variable bit_v : {bit};\n"), &back),
                );
                (sync, decl, text)
            }
        }
    }
}

impl Plan {
    /// (what to call it, what it is good for)
    pub fn says(&self) -> (String, &'static str) {
        let s = &self.signal;
        match self.by {
            By::Level => (format!("{s} through two registers"), "a level: what is shorter than their clock may be missed"),
            By::Pulse => (format!("{s} as pulses"), "each clock it is on is one there; for pulses two of their clocks apart"),
            By::Handshake => (format!("{s} through a handshake"), "whole values, always the latest; those in between are skipped"),
            By::Gray => (format!("{s} in gray code"), "it counts by one: one bit changes at a time"),
        }
    }
}

/// `name` read as `to` in what is at `node`, but where it is assigned or a
/// formal, a label or the name of a declaration; how many were.
pub fn read_as(node: &mut Node, name: &str, to: &str) -> usize {
    let skip = node.tpl().and_then(|t| t.declares().is_some().then_some(t.name));
    let label = node.tpl().is_some_and(|t| t.id == "assoc" || matches!(t.id, "process" | "seqproc" | "seqproc_all" | "element" | "for" | "while" | "loop")) || node.is_instance();
    if node.tpl().is_some_and(crate::template::is_comment) {
        return 0;
    }
    let mut n = 0;
    match &mut node.kind {
        NodeKind::Raw(s) => {
            let (text, k) = crate::app::rename::replace_ident(s, name, to);
            (*s, n) = (text, k);
        }
        NodeKind::Block(b) => {
            for (f, text) in b.fields.iter_mut().enumerate() {
                if skip == Some(f) || label && f == 0 {
                    continue;
                }
                let (new, k) = crate::app::rename::replace_ident(text, name, to);
                (*text, n) = (new, n + k);
            }
            n += b.bodies.iter_mut().flatten().map(|x| read_as(x, name, to)).sum::<usize>();
        }
    }
    n
}
