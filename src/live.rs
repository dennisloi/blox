//! The code at a moment of a waveform: what its names are there, and what an
//! expression makes of them. What cannot be worked out is None, never a
//! guess.

use crate::design::{base_of, eval, groups, range_of, truth, Env, Index, Range};
use crate::doc::{Doc, NodeKind};
use crate::expr::{self, Expr, Kind, Level};
use crate::wave::{Val, WaveData};
use std::collections::HashMap;

pub mod notes;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Sign {
    /// `std_logic_vector`, a literal
    Plain,
    Unsigned,
    Signed,
}

/// A value of VHDL.
#[derive(Clone, Debug, PartialEq)]
pub enum V {
    Bit(char),
    /// leftmost first
    Bits(String, Sign),
    Int(i128),
    Bool(bool),
    /// a literal of an enumeration, lower case
    Word(String),
    /// `(others => '0')`
    Fill(char),
}

/// An instance, and its signals in a waveform.
#[derive(Clone, Debug, Default)]
pub struct Scope {
    /// as the waveform has it: `blinky_tb/dut`; "" for the top of a capture
    pub path: String,
    /// lower case, in the order they were declared
    names: Vec<(String, usize)>,
    at: HashMap<String, usize>,
}

impl Scope {
    pub fn new(w: &WaveData, path: &str) -> Scope {
        let mut s = Scope { path: path.to_string(), ..Default::default() };
        for (i, (name, _)) in w.signals.iter().enumerate() {
            let Some(own) = below(name, path).filter(|n| !n.contains('/')) else { continue };
            let own = own.to_ascii_lowercase();
            s.at.entry(own.clone()).or_insert(i);
            s.names.push((own, i));
        }
        s
    }

    pub fn is_empty(&self) -> bool {
        self.names.is_empty()
    }

    pub fn signals(&self) -> impl Iterator<Item = (&str, usize)> {
        self.names.iter().map(|(n, i)| (n.as_str(), *i))
    }

    /// `name` as seen inside the generates `gens` (`a_gen[0].b_gen.`).
    fn signal(&self, gens: &str, name: &str) -> Option<usize> {
        let mut outer = gens;
        loop {
            if let Some(i) = self.at.get(&format!("{outer}{name}")) {
                return Some(*i);
            }
            let rest = outer.strip_suffix('.')?;
            outer = &outer[..rest.rfind('.').map_or(0, |k| k + 1)];
        }
    }

    /// The parts of a record or an array: (`.valid`, its signal).
    fn parts(&self, gens: &str, name: &str) -> Vec<(&str, usize)> {
        let of = |outer: &str| {
            let whole = format!("{outer}{name}");
            self.names.iter().filter_map(|(n, i)| n.strip_prefix(whole.as_str()).filter(|r| r.starts_with(['.', '(', '['])).map(|r| (r, *i))).collect::<Vec<_>>()
        };
        let mut outer = gens;
        loop {
            let l = of(outer);
            let Some(rest) = outer.strip_suffix('.').filter(|_| l.is_empty()) else { return l };
            outer = &outer[..rest.rfind('.').map_or(0, |k| k + 1)];
        }
    }

    /// Its iterations with signals in them (`a_gen[0].b_gen`).
    pub fn turns(&self, gen: &str) -> Vec<i64> {
        let start = format!("{gen}[");
        let mut all: Vec<i64> = self.names.iter().filter_map(|(n, _)| n.strip_prefix(start.as_str())?.split(']').next()?.parse().ok()).collect();
        all.sort_unstable();
        all.dedup();
        all
    }
}

/// The rest of `name` under `path`, whatever their case.
fn below<'a>(name: &'a str, path: &str) -> Option<&'a str> {
    if path.is_empty() {
        return Some(name);
    }
    let (head, rest) = (name.get(..path.len())?, name.get(path.len()..)?);
    rest.strip_prefix('/').filter(|_| head.eq_ignore_ascii_case(path))
}

/// Where `unit` is in a waveform: (its path there, the unit the waveform
/// starts from, the path below that).
pub fn places(w: &WaveData, idx: &Index, top: &str, unit: &str) -> Vec<(String, String, String)> {
    let has = |path: &str| w.signals.iter().any(|(n, _)| below(n, path).is_some_and(|r| !r.is_empty()));
    if w.fs.is_none() {
        // a capture: from the top on, which it does not name
        return idx.instance_paths(top, unit).into_iter().filter(|p| has(p)).map(|p| (p.clone(), top.to_ascii_lowercase(), p)).collect();
    }
    let mut roots: Vec<&str> = w.signals.iter().filter_map(|(n, _)| n.split_once('/').map(|x| x.0)).collect();
    roots.sort_unstable();
    roots.dedup();
    let mut out = Vec::new();
    for r in roots {
        for p in idx.instance_paths(&r.to_ascii_lowercase(), unit) {
            let path = if p.is_empty() { r.to_string() } else { format!("{r}/{p}") };
            if has(&path) {
                out.push((path, r.to_ascii_lowercase(), p));
            }
        }
    }
    out
}

/// `path` of a document, seen with `e` (of its architecture): what is
/// visible there, the generates around it.
pub fn at_path<'a>(doc: &Doc, path: &[(usize, usize)], mut e: Eval<'a>, turns: &HashMap<String, i64>) -> Eval<'a> {
    for d in 1..=path.len() {
        let n = doc.node(&path[..d]);
        e.env = crate::widths::inside(n, &e.env);
        let NodeKind::Block(b) = &n.kind else { continue };
        if d == path.len() {
            break;
        }
        let label = || b.fields[0].trim().to_ascii_lowercase();
        match b.tpl.as_str() {
            "ifgen" => e.gens += &format!("{}.", label()),
            "forgen" => {
                let key = format!("{}{}", e.gens, label());
                let all = turns_of(&e, &key, &b.fields[2]);
                let Some(i) = turns.get(&key).filter(|i| all.contains(i)).or(all.first()).copied() else { continue };
                let mut var = crate::design::Names::default();
                var.constant(&b.fields[1].trim().to_ascii_lowercase(), "integer", &i.to_string());
                (e.env, e.gens) = (e.env.with(var), format!("{key}[{i}]."));
            }
            _ => {}
        }
    }
    e
}

/// The turns of a for-generate (`a_gen[0].b_gen`): those with signals in the
/// waveform, else all there are.
pub fn turns_of(e: &Eval, gen: &str, range: &str) -> Vec<i64> {
    let seen = e.scope.turns(gen);
    if !seen.is_empty() {
        return seen;
    }
    range_of(range, &e.env).map(|r| (r.low()..=r.high()).take(256).collect()).unwrap_or_default()
}

/// A signal that an expression names, as it is written there.
pub struct Named {
    pub text: String,
    /// where (characters)
    pub at: std::ops::Range<usize>,
    pub read: Read,
}

/// A signal, or a part of one.
pub struct Read {
    pub signal: usize,
    /// only some of its bits
    pub part: bool,
    pub value: Option<V>,
}

/// An expression's names at sample `k`.
#[derive(Clone)]
pub struct Eval<'a> {
    pub wave: &'a WaveData,
    pub scope: &'a Scope,
    pub k: usize,
    pub env: Env,
    /// the generates around it: `a_gen[0].`
    pub gens: String,
}

const DEEP: usize = 16;
const EDGES: &[&str] = &["rising_edge", "falling_edge"];

/// Does a condition wait for an edge?
pub fn on_edge(condition: &str) -> bool {
    let low = condition.to_ascii_lowercase();
    EDGES.iter().any(|e| low.contains(e)) || low.contains("'event")
}

impl Eval<'_> {
    pub fn value(&self, text: &str) -> Option<V> {
        self.at_depth(text, 0)
    }

    /// Of a condition: None is not known (an edge, a variable).
    pub fn truth(&self, text: &str) -> Option<bool> {
        match self.value(text)? {
            V::Bool(b) => Some(b),
            // (VHDL-2008)
            V::Bit(c) => Some(matches!(c, '1' | 'H')),
            _ => None,
        }
    }

    fn at_depth(&self, text: &str, depth: usize) -> Option<V> {
        let c: Vec<char> = text.chars().collect();
        self.of(&c, &expr::parse(text), depth)
    }

    fn of(&self, c: &[char], e: &Expr, depth: usize) -> Option<V> {
        if depth > DEEP {
            return None;
        }
        match &e.kind {
            Kind::Hole => None,
            Kind::Group(x) => self.of(c, x, depth + 1),
            Kind::Unary(op, x) => unary(&op.text, self.of(c, x, depth + 1)?),
            Kind::Chain(level, ops, args) => {
                let mut v = self.of(c, &args[0], depth + 1);
                for (o, x) in ops.iter().zip(&args[1..]) {
                    let r = self.of(c, x, depth + 1);
                    v = if *level == Level::Logical { logical(&o.text, v, r) } else { binary(&o.text, v?, r?) };
                }
                v
            }
            Kind::Leaf | Kind::List(_) => self.name(&c[e.a..e.b].iter().collect::<String>(), depth),
        }
    }

    /// A name with what follows it, a literal, a call.
    fn name(&self, text: &str, depth: usize) -> Option<V> {
        let text = text.trim();
        let first = text.chars().next()?;
        if first == '\'' {
            return text.chars().nth(1).map(|c| V::Bit(c.to_ascii_uppercase()));
        }
        if let Some((pre, digits)) = text.strip_suffix('"').and_then(|t| t.split_once('"')) {
            return literal(pre, digits);
        }
        if first.is_ascii_digit() {
            return eval(text, &self.env).map(|v| V::Int(v as i128));
        }
        if first == '(' {
            // only `(others => '0')`: how long it is says what it goes into
            let inside: String = text.strip_prefix('(')?.strip_suffix(')')?.split_whitespace().collect();
            let c = inside.to_ascii_lowercase().strip_prefix("others=>'").and_then(|r| r.chars().next())?;
            return (inside.ends_with('\'')).then_some(V::Fill(c.to_ascii_uppercase()));
        }
        let n = ident(text);
        let (word, rest) = (text[..n].to_ascii_lowercase(), text[n..].trim_start());
        if EDGES.contains(&word.as_str()) || rest.to_ascii_lowercase().ends_with("'event") {
            return None;
        }
        if let Some(r) = self.read(text) {
            return r.value;
        }
        if rest.starts_with('\'') {
            // `unsigned'("0011")`, `x'length`
            return match rest[1..].strip_prefix('(').and_then(|r| r.strip_suffix(')')) {
                Some(x) => call(&word, vec![self.at_depth(x, depth + 1)?]),
                None => eval(text, &self.env).map(|v| V::Int(v as i128)),
            };
        }
        if let Some((value, env)) = self.env.value_at(&word) {
            let of = Eval { env, ..self.clone() }.at_depth(&value, depth + 1);
            if rest.is_empty() {
                return of.or_else(|| self.constant(text)).map(|v| typed(v, base_of(&word, &self.env)));
            }
            let range = base_of(&word, &self.env).and_then(|b| b.1);
            return self.select(of?, range, rest);
        }
        if rest.is_empty() {
            return match word.as_str() {
                "true" => Some(V::Bool(true)),
                "false" => Some(V::Bool(false)),
                // (a variable has no value here)
                _ if self.env.object_type(&word).is_some() => None,
                _ => Some(V::Word(word)),
            };
        }
        let args = groups(rest);
        if args.len() == 1 && rest.ends_with(')') {
            let given = split(&args[0]).iter().map(|a| self.at_depth(a, depth + 1)).collect::<Option<Vec<_>>>();
            if let Some(v) = given.and_then(|a| call(&word, a)) {
                return Some(v);
            }
        }
        self.constant(text)
    }

    fn constant(&self, text: &str) -> Option<V> {
        eval(text, &self.env).map(|v| V::Int(v as i128)).or_else(|| truth(text, &self.env).map(V::Bool))
    }

    /// The signal a name is in the waveform: `cnt_s`, `r.valid`, `rows_s(i)(3)`.
    pub fn read(&self, text: &str) -> Option<Read> {
        let text = text.trim();
        let n = ident(text);
        let mut name = text[..n].to_ascii_lowercase();
        let mut rest = text[n..].trim_start();
        loop {
            if let Some(signal) = self.scope.signal(&self.gens, &name) {
                let value = self.now(signal, &name);
                if rest.is_empty() {
                    return Some(Read { signal, part: false, value });
                }
                if !rest.starts_with('(') {
                    return None;
                }
                let range = base_of(&name, &self.env).and_then(|b| b.1);
                return Some(Read { signal, part: true, value: value.and_then(|v| self.select(v, range, rest)) });
            }
            if let Some(r) = rest.strip_prefix('.') {
                let n = ident(r);
                name = format!("{name}.{}", r[..n].to_ascii_lowercase());
                rest = r[n..].trim_start();
            } else {
                let g = rest.strip_prefix('(').and_then(|_| groups(rest).into_iter().next())?;
                let V::Int(i) = self.value(&g)? else { return None };
                name = format!("{name}({i})");
                rest = rest.get(g.len() + 2..)?.trim_start();
            }
        }
    }

    /// `(3)`, `(7 downto 4)` of a vector.
    fn select(&self, v: V, range: Option<Range>, rest: &str) -> Option<V> {
        let V::Bits(bits, sign) = v else { return None };
        let g = groups(rest);
        let [g] = &g[..] else { return None };
        let range = range.filter(|r| r.len() == bits.len()).unwrap_or(Range { left: bits.len() as i64 - 1, right: 0, down: true });
        if let Some(s) = range_of(g, &self.env) {
            let (a, b) = (range.pos(s.left)?, range.pos(s.right)?);
            return bits.get(a..=b).map(|x| V::Bits(x.to_string(), sign));
        }
        let V::Int(i) = self.value(g)? else { return None };
        bits.chars().nth(range.pos(i as i64)?).map(V::Bit)
    }

    /// Signal `i`, called `name` here, as a value of its type.
    fn now(&self, i: usize, name: &str) -> Option<V> {
        let v = self.wave.value(i, self.k)?;
        let width = self.wave.signals[i].1;
        if let Some(l) = self.wave.enums.get(&self.wave.signals[i].0) {
            return Some(match v {
                Val::Text(t) => V::Word(t.to_ascii_lowercase()),
                v => V::Word(l.get(v.bits()? as usize)?.to_ascii_lowercase()),
            });
        }
        let ty = base_of(name, &self.env);
        let is = ty.as_ref().map_or("", |t| t.0.as_str());
        if let Val::Int(n) = v {
            return Some(V::Int(*n as i128));
        }
        let number = matches!(is, "integer" | "natural" | "positive");
        if number {
            return v.bits().map(|b| V::Int(b as i128));
        }
        let Some(bits) = v.logic(width) else {
            let Val::Text(t) = v else { return None };
            return match t.to_ascii_lowercase().as_str() {
                "true" => Some(V::Bool(true)),
                "false" => Some(V::Bool(false)),
                t => (is == "enum").then(|| V::Word(t.into())),
            };
        };
        Some(match is {
            "boolean" => V::Bool(bits == "1"),
            "enum" | "record" | "array" => return None,
            "std_logic" | "std_ulogic" | "bit" => V::Bit(bits.chars().next()?),
            "" if width == 1 => V::Bit(bits.chars().next()?),
            _ => typed(V::Bits(bits, Sign::Plain), ty),
        })
    }

    /// The signals an expression reads.
    pub fn reads(&self, text: &str) -> Vec<Named> {
        let c: Vec<char> = text.chars().collect();
        let mut out = Vec::new();
        self.look(&c, &expr::parse(text), &mut out);
        out
    }

    fn look(&self, c: &[char], e: &Expr, out: &mut Vec<Named>) {
        if matches!(e.kind, Kind::Leaf | Kind::List(_)) {
            let text: String = c[e.a..e.b].iter().collect();
            if text.starts_with(|c: char| c.is_alphabetic()) {
                if let Some(read) = self.read(&text) {
                    out.push(Named { text, at: e.a..e.b, read });
                    return;
                }
            }
        }
        for x in e.args() {
            self.look(c, x, out);
        }
    }

    /// What a signal, or its part, is now, as the waveform shows it.
    pub fn show(&self, r: &Read, radix: &dyn Fn(usize) -> u32) -> String {
        match (r.part, &r.value) {
            (true, Some(v)) => self.shown(v, None, radix(r.signal)),
            (true, None) => "?".into(),
            (_, Some(V::Bool(b))) => b.to_string(),
            _ => self.wave.value(r.signal, self.k).map_or("?".into(), |v| self.wave.fmt(r.signal, v, radix(r.signal))),
        }
    }

    /// A signal's value in hexadecimal.
    pub fn shown_signal(&self, i: usize) -> String {
        self.wave.value(i, self.k).map_or("?".into(), |v| self.wave.fmt(i, v, 16))
    }

    /// Another value, as if signal `of` had it.
    pub fn shown(&self, v: &V, of: Option<usize>, radix: u32) -> String {
        match v {
            V::Bit(c) => c.to_string(),
            V::Bool(b) => b.to_string(),
            V::Int(n) => match of.map(|i| self.wave.signals[i].1) {
                Some(w) if radix != 10 && *n >= 0 => Val::Bits(*n as u128).show(w, radix),
                _ => n.to_string(),
            },
            V::Word(w) => of.and_then(|i| self.wave.enums.get(&self.wave.signals[i].0)).and_then(|l| l.iter().find(|x| x.eq_ignore_ascii_case(w))).unwrap_or(w).clone(),
            V::Bits(b, _) => Val::of_logic(b).show(b.len(), radix),
            V::Fill(c) => match of.map(|i| self.wave.signals[i].1) {
                Some(w) => Val::of_logic(&c.to_string().repeat(w)).show(w, radix),
                None => format!("others {c}"),
            },
        }
    }

    /// Everything called `name`, also a record or an array: (`.valid`, its
    /// signal); `("", …)` for a plain one.
    pub fn whole(&self, name: &str) -> Vec<(String, usize)> {
        let name = name.trim().to_ascii_lowercase();
        match self.scope.signal(&self.gens, &name) {
            Some(i) => vec![(String::new(), i)],
            None => self.scope.parts(&self.gens, &name).into_iter().map(|(p, i)| (p.to_string(), i)).collect(),
        }
    }

    /// Is `choice` of a `when` (or a `with … select`) this value?
    pub fn chosen(&self, choice: &str, v: &V) -> Option<bool> {
        let mut unknown = false;
        for c in choice.split('|').map(str::trim) {
            if c.eq_ignore_ascii_case("others") {
                return Some(true);
            }
            let one = match (range_of(c, &self.env), v) {
                (Some(r), V::Int(n)) if eval(c, &self.env).is_none() => Some((r.low() as i128..=r.high() as i128).contains(n)),
                _ => match self.value(c).and_then(|x| binary("=", v.clone(), x)) {
                    Some(V::Bool(b)) => Some(b),
                    _ => None,
                },
            };
            match one {
                Some(true) => return Some(true),
                None => unknown = true,
                _ => {}
            }
        }
        (!unknown).then_some(false)
    }
}

fn ident(s: &str) -> usize {
    s.find(|c: char| !(c.is_alphanumeric() || c == '_')).unwrap_or(s.len())
}

/// `a, f(b, c)`: its arguments.
fn split(text: &str) -> Vec<&str> {
    let (mut out, mut from, mut deep, mut quoted) = (Vec::new(), 0, 0, false);
    for (i, c) in text.char_indices() {
        match c {
            '"' => quoted = !quoted,
            '(' if !quoted => deep += 1,
            ')' if !quoted => deep -= 1,
            ',' if !quoted && deep == 0 => {
                out.push(&text[from..i]);
                from = i + 1;
            }
            _ => {}
        }
    }
    out.push(&text[from..]);
    out
}

/// `x"A5"`, `"0011"`.
fn literal(prefix: &str, digits: &str) -> Option<V> {
    let digits: String = digits.chars().filter(|c| *c != '_').collect();
    let each = match prefix.to_ascii_lowercase().as_str() {
        "" | "b" | "ub" => 1,
        "x" | "ux" => 4,
        "o" | "uo" => 3,
        _ => return None,
    };
    let mut out = String::new();
    for c in digits.chars() {
        match c.to_digit(1 << each) {
            Some(d) if each > 1 => out += &format!("{d:0each$b}"),
            // (`x"Z"`: four of them)
            _ => out.extend(std::iter::repeat_n(c.to_ascii_uppercase(), each)),
        }
    }
    Some(V::Bits(out, Sign::Plain))
}

/// A value of an object of this type.
fn typed(v: V, ty: Option<(String, Option<Range>)>) -> V {
    let sign = match ty.as_ref().map(|t| t.0.as_str()) {
        Some("unsigned") => Sign::Unsigned,
        Some("signed") => Sign::Signed,
        Some("std_logic_vector" | "std_ulogic_vector" | "bit_vector") => Sign::Plain,
        _ => return v,
    };
    match (v, ty.and_then(|t| t.1)) {
        (V::Bits(b, _), _) => V::Bits(b, sign),
        (V::Fill(c), Some(r)) => V::Bits(c.to_string().repeat(r.len()), sign),
        (v, _) => v,
    }
}

fn known(bits: &str) -> bool {
    bits.chars().all(|c| matches!(c, '0' | '1' | 'L' | 'H'))
}

/// The number a vector is; None with an `X` or a `U` in it.
fn number(bits: &str, sign: Sign) -> Option<i128> {
    if !known(bits) || bits.len() > 120 {
        return None;
    }
    let v = bits.chars().fold(0i128, |v, c| v << 1 | i128::from(matches!(c, '1' | 'H')));
    let negative = sign == Sign::Signed && bits.starts_with(['1', 'H']);
    Some(if negative { v - (1 << bits.len()) } else { v })
}

fn vector(n: i128, width: usize, sign: Sign) -> Option<V> {
    (1..=120).contains(&width).then(|| V::Bits(format!("{:0width$b}", n & ((1 << width) - 1)), sign))
}

fn undefined(width: usize, sign: Sign) -> V {
    V::Bits("X".repeat(width), sign)
}

/// `not x`, `-x`, `or x` (all the bits of a vector together).
fn unary(op: &str, v: V) -> Option<V> {
    let not = |c: char| match c {
        '0' | 'L' => '1',
        '1' | 'H' => '0',
        'U' => 'U',
        _ => 'X',
    };
    Some(match (op, v) {
        ("not", V::Bool(b)) => V::Bool(!b),
        ("not", V::Bit(c)) => V::Bit(not(c)),
        ("not", V::Bits(b, s)) => V::Bits(b.chars().map(not).collect(), s),
        ("??", V::Bit(c)) => V::Bool(matches!(c, '1' | 'H')),
        ("+", v @ (V::Int(_) | V::Bits(..))) => v,
        ("-", V::Int(n)) => V::Int(-n),
        ("abs", V::Int(n)) => V::Int(n.abs()),
        ("-" | "abs", V::Bits(b, Sign::Signed)) => match number(&b, Sign::Signed) {
            Some(n) => vector(if op == "-" { -n } else { n.abs() }, b.len(), Sign::Signed)?,
            None => undefined(b.len(), Sign::Signed),
        },
        ("and" | "or" | "xor" | "nand" | "nor" | "xnor", V::Bits(b, _)) => {
            let base = match op {
                "nand" => "and",
                "nor" => "or",
                "xnor" => "xor",
                o => o,
            };
            let all = b.chars().reduce(|a, c| gate(base, a, c))?;
            V::Bit(if base == op { all } else { not(all) })
        }
        _ => return None,
    })
}

/// Of two std_logic.
fn gate(op: &str, a: char, b: char) -> char {
    let is = |c: char| match c {
        '1' | 'H' => Some(true),
        '0' | 'L' => Some(false),
        _ => None,
    };
    let (x, y) = (is(a), is(b));
    let v = match op {
        "and" | "nand" if x == Some(false) || y == Some(false) => Some(false),
        "or" | "nor" if x == Some(true) || y == Some(true) => Some(true),
        _ => x.zip(y).map(|(x, y)| match op {
            "and" | "nand" => x && y,
            "or" | "nor" => x || y,
            _ => x != y,
        }),
    };
    match v {
        Some(v) if v != matches!(op, "nand" | "nor" | "xnor") => '1',
        Some(_) => '0',
        None if a == 'U' || b == 'U' => 'U',
        None => 'X',
    }
}

/// `and`, `or`…: one side may be enough.
fn logical(op: &str, a: Option<V>, b: Option<V>) -> Option<V> {
    if let (Some(V::Bool(x)), None) | (None, Some(V::Bool(x))) = (&a, &b) {
        return match (op, x) {
            ("and", false) => Some(V::Bool(false)),
            ("nand", false) => Some(V::Bool(true)),
            ("or", true) => Some(V::Bool(true)),
            ("nor", true) => Some(V::Bool(false)),
            _ => None,
        };
    }
    Some(match (a?, b?) {
        (V::Bool(x), V::Bool(y)) => V::Bool(match op {
            "and" => x && y,
            "or" => x || y,
            "xor" => x != y,
            "nand" => !(x && y),
            "nor" => !(x || y),
            _ => x == y,
        }),
        (V::Bit(x), V::Bit(y)) => V::Bit(gate(op, x, y)),
        (V::Bits(x, s), V::Bits(y, t)) if x.len() == y.len() => V::Bits(x.chars().zip(y.chars()).map(|(x, y)| gate(op, x, y)).collect(), if s == Sign::Plain { t } else { s }),
        (V::Bits(x, s), V::Bit(y)) | (V::Bit(y), V::Bits(x, s)) => V::Bits(x.chars().map(|x| gate(op, x, y)).collect(), s),
        _ => return None,
    })
}

fn binary(op: &str, a: V, b: V) -> Option<V> {
    use std::cmp::Ordering;
    let relation = |o: Ordering| {
        Some(V::Bool(match op {
            "=" => o.is_eq(),
            "/=" => o.is_ne(),
            "<" => o.is_lt(),
            "<=" => o.is_le(),
            ">" => o.is_gt(),
            ">=" => o.is_ge(),
            _ => return None,
        }))
    };
    let same = |y: bool| match op {
        "=" => Some(V::Bool(y)),
        "/=" => Some(V::Bool(!y)),
        _ => None,
    };
    if op == "&" {
        let part = |v: &V| match v {
            V::Bit(c) => Some((c.to_string(), Sign::Plain)),
            V::Bits(b, s) => Some((b.clone(), *s)),
            _ => None,
        };
        let ((x, s), (y, t)) = (part(&a)?, part(&b)?);
        return Some(V::Bits(x + &y, if s == Sign::Plain { t } else { s }));
    }
    if let Some(op) = op.strip_prefix('?').filter(|o| matches!(*o, "=" | "/=")) {
        let (V::Bits(x, _), V::Bits(y, _)) = (&a, &b) else { return None };
        let eq = x.len() == y.len() && x.chars().zip(y.chars()).all(|(x, y)| x == '-' || y == '-' || x == y);
        return Some(V::Bit(if eq == (op == "=") { '1' } else { '0' }));
    }
    match (a, b) {
        (V::Int(x), V::Int(y)) => {
            if let Some(r) = relation(x.cmp(&y)) {
                return Some(r);
            }
            Some(V::Int(match op {
                "+" => x.checked_add(y)?,
                "-" => x.checked_sub(y)?,
                "*" => x.checked_mul(y)?,
                "/" => x.checked_div(y)?,
                "rem" => x.checked_rem(y)?,
                "mod" => ((x.checked_rem(y)?) + y) % y,
                "**" => x.checked_pow(u32::try_from(y).ok()?)?,
                _ => return None,
            }))
        }
        (V::Bool(x), V::Bool(y)) => relation(x.cmp(&y)),
        (V::Bit(x), V::Bit(y)) => same(x == y),
        (V::Word(x), V::Word(y)) => same(x == y),
        // equal means the same bits
        (V::Bits(x, Sign::Plain), V::Bits(y, Sign::Plain)) if matches!(op, "=" | "/=") => same(x == y),
        (a @ V::Bits(..), b @ (V::Bits(..) | V::Int(_))) | (a @ V::Int(_), b @ V::Bits(..)) => numeric(op, a, b),
        _ => None,
    }
}

/// `unsigned` and `signed` with each other and with integers.
fn numeric(op: &str, a: V, b: V) -> Option<V> {
    let sign = match (&a, &b) {
        (V::Bits(_, s), V::Bits(_, t)) => if *s == Sign::Plain { *t } else { *s },
        (V::Bits(_, s), _) | (_, V::Bits(_, s)) => *s,
        _ => return None,
    };
    let of = |v: &V| match v {
        V::Bits(b, _) => (number(b, sign), b.len()),
        V::Int(n) => (Some(*n), 0),
        _ => (None, 0),
    };
    let ((x, m), (y, n)) = (of(&a), of(&b));
    let width = m.max(n);
    let relation = matches!(op, "=" | "/=" | "<" | "<=" | ">" | ">=");
    let (Some(x), Some(y)) = (x, y) else {
        if width > 120 {
            return None;
        }
        // (numeric_std: a comparison with an `X` in it is false, `/=` true)
        return Some(if relation { V::Bool(op == "/=") } else { undefined(width, sign) });
    };
    if relation {
        return binary(op, V::Int(x), V::Int(y));
    }
    match op {
        "+" | "-" => vector(if op == "+" { x + y } else { x - y }, width, sign),
        "*" => vector(x.checked_mul(y)?, if m == 0 || n == 0 { 2 * width } else { m + n }, sign),
        "/" | "rem" | "mod" => {
            let V::Int(r) = binary(op, V::Int(x), V::Int(y))? else { return None };
            vector(r, if op == "/" { if m > 0 { m } else { n } } else if n > 0 { n } else { m }, sign)
        }
        "sll" | "srl" => shift(a, if op == "sll" { y } else { -y }),
        _ => None,
    }
}

/// To the left by `n` (to the right by `-n`).
fn shift(v: V, n: i128) -> Option<V> {
    let V::Bits(b, s) = v else { return None };
    let by = (n.unsigned_abs() as usize).min(b.len());
    let fill = |c: char| c.to_string().repeat(by);
    Some(V::Bits(if n >= 0 { b[by..].to_string() + &fill('0') } else { fill(if s == Sign::Signed { b.chars().next()? } else { '0' }) + &b[..b.len() - by] }, s))
}

/// The functions of the standard packages.
fn call(f: &str, mut a: Vec<V>) -> Option<V> {
    Some(match (f, a.as_slice()) {
        ("unsigned", [V::Bits(b, _)]) => V::Bits(b.clone(), Sign::Unsigned),
        ("signed", [V::Bits(b, _)]) => V::Bits(b.clone(), Sign::Signed),
        ("std_logic_vector" | "std_ulogic_vector" | "bit_vector" | "to_stdlogicvector" | "to_stdulogicvector" | "to_slv" | "to_bitvector", [V::Bits(b, _)]) => V::Bits(b.clone(), Sign::Plain),
        ("std_logic" | "std_ulogic" | "to_stdulogic" | "to_bit" | "to_x01" | "to_01" | "to_ux01", [V::Bit(_) | V::Bits(..)]) => a.remove(0),
        ("integer" | "natural" | "positive", [V::Int(_)]) => a.remove(0),
        ("to_integer" | "conv_integer", [V::Bits(b, s)]) => V::Int(number(b, *s)?),
        ("to_unsigned" | "conv_unsigned" | "conv_std_logic_vector", [V::Int(n), V::Int(w)]) => vector(*n, usize::try_from(*w).ok()?, if f.contains("logic") { Sign::Plain } else { Sign::Unsigned })?,
        ("to_signed" | "conv_signed", [V::Int(n), V::Int(w)]) => vector(*n, usize::try_from(*w).ok()?, Sign::Signed)?,
        ("resize", [V::Bits(b, s), V::Int(w)]) => {
            let w = usize::try_from(*w).ok().filter(|w| *w <= 4096 && !b.is_empty())?;
            let first = if *s == Sign::Signed { &b[..1] } else { "0" };
            V::Bits(
                match w.checked_sub(b.len()) {
                    Some(more) => first.repeat(more) + b,
                    // (a signed one keeps its sign)
                    None if *s == Sign::Signed && w > 0 => first.to_string() + &b[b.len() - w + 1..],
                    None => b[b.len() - w..].to_string(),
                },
                *s,
            )
        }
        ("shift_left" | "shift_right", [V::Bits(..), V::Int(n)]) => {
            let n = if f == "shift_left" { *n } else { -*n };
            shift(a.remove(0), n)?
        }
        ("and_reduce" | "or_reduce" | "xor_reduce" | "nand_reduce" | "nor_reduce" | "xnor_reduce", [V::Bits(..)]) => unary(f.trim_end_matches("_reduce"), a.remove(0))?,
        ("maximum" | "minimum", [V::Int(x), V::Int(y)]) => V::Int(if f == "maximum" { *x.max(y) } else { *x.min(y) }),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `text` where `cnt_s` is 5, `slv_s` "10U0", `state_s` run, `r.valid` 1…
    fn of(text: &str) -> Option<V> {
        let mut w = WaveData { signals: [("cnt_s", 4), ("low_s", 4), ("slv_s", 4), ("state_s", 2), ("r.valid", 1), ("rows_s(1)", 8), ("n_s", 32), ("go_s", 1), ("up_s", 4)].map(|(n, w)| (n.to_string(), w)).to_vec(), ..Default::default() };
        w.push(crate::wave::Row { v: vec![5, 0b1110, 0, 1, 1, 0xa5, 7, 1, 0b1000], ..Default::default() });
        std::sync::Arc::make_mut(&mut w.traces[2]).set(0, Val::of_logic("10U0"));
        w.enums.insert("state_s".into(), vec!["Idle".into(), "Run".into()]);
        let mut n = crate::design::Names::default();
        for (name, ty) in [("cnt_s", "unsigned(3 downto 0)"), ("low_s", "signed(3 downto 0)"), ("slv_s", "std_logic_vector(3 downto 0)"), ("state_s", "state_t"), ("r", "r_t"), ("rows_s", "rows_t"), ("n_s", "integer"), ("go_s", "boolean"), ("up_s", "std_logic_vector(0 to 3)"), ("i_v", "integer")] {
            n.objects.insert(name.into(), ty.into());
        }
        n.types.insert("state_t".into(), "(Idle, Run)".into());
        n.types.insert("r_t".into(), "record valid : std_logic; end record".into());
        n.types.insert("rows_t".into(), "array (0 to 1) of std_logic_vector(7 downto 0)".into());
        n.constant("LAST".to_lowercase().as_str(), "unsigned(3 downto 0)", "to_unsigned(9, 4)");
        n.constant("one", "natural", "1");
        let scope = Scope::new(&w, "");
        Eval { wave: &w, scope: &scope, k: 0, env: Env::default().with(n), gens: String::new() }.value(text)
    }

    #[test]
    fn conditions_with_the_values_of_a_waveform() {
        for (text, is) in [
            ("cnt_s = 5", true),
            ("cnt_s + 1 = 6 and state_s = Run", true),
            ("cnt_s < last", true),
            ("cnt_s(0) = '1' and cnt_s(1) = '0'", true),
            ("cnt_s(3 downto 2) = \"01\"", true),
            ("low_s = -2", true),
            ("low_s < 0 or i_v = 3", true),
            ("state_s /= idle", true),
            ("r.valid = '1'", true),
            ("not (r.valid = '0')", true),
            ("rows_s(one) = x\"A5\"", true),
            ("rows_s(1)(7 downto 4) = x\"a\"", true),
            ("slv_s(1) = 'U'", true),
            ("slv_s = \"10U0\"", true),
            ("unsigned(slv_s) = 8", false),
            ("unsigned(slv_s) /= 8", true),
            ("up_s(0) = '1'", true),
            ("n_s mod 4 = 3", true),
            ("go_s", true),
            ("cnt_s + 11 = 0", true),
            ("resize(cnt_s, 8) & '1' = \"000001011\"", true),
            ("shift_left(cnt_s, 1) = 10", true),
            ("to_integer(unsigned(rows_s(1))) = 165", true),
            ("rising_edge(clk) and go_s = false", false),
            ("std_logic_vector(cnt_s) = \"0101\"", true),
            ("(or slv_s) = '1'", true),
        ] {
            assert_eq!(of(text), Some(V::Bool(is)), "{text}");
        }
        // not known: said as such
        for text in ["i_v = 3", "rising_edge(clk)", "rising_edge(clk) and go_s", "my_function(cnt_s) = 3", "rows_s(i_v) = x\"A5\"", "cnt_s = "] {
            assert_eq!(of(text), None, "{text}");
        }
        assert_eq!(of("(others => '0')"), Some(V::Fill('0')));
        assert_eq!(of("cnt_s and \"0100\""), Some(V::Bits("0100".into(), Sign::Unsigned)));
    }
}
