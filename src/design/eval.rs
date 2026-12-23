//! Constant expressions: vector ranges, generate bounds and conditions, the
//! generics of an instance.
//!
//! What cannot be worked out is None, never a guess: a width that is not
//! known is shown as such.

use super::scan::{tokenize_plain, T};
use super::Shape;
use std::collections::HashMap;
use std::sync::Arc;

/// A constant or a generic as written.
#[derive(Clone, Debug, Default)]
pub struct Value {
    pub ty: String,
    /// "" = not known (a deferred constant, a generic without a default)
    pub text: String,
    /// where its text is read: an instance's generic map belongs to the
    /// architecture around the instance (None: where the name was found)
    pub env: Option<Env>,
}

/// What one declarative region (a package, an entity, an architecture)
/// declares, by lower-case name.
#[derive(Clone, Debug, Default)]
pub struct Names {
    pub values: HashMap<String, Value>,
    /// types and subtypes: the definition as written
    pub types: HashMap<String, String>,
    /// ports and signals: their type
    pub objects: HashMap<String, String>,
    /// what an instance gives the entity in the next region (its generics,
    /// the ranges of its open ports): that entity's declarations see it
    pub given: bool,
}

impl Names {
    pub fn constant(&mut self, name: &str, ty: &str, text: &str) {
        self.values.insert(name.to_string(), Value { ty: ty.to_string(), text: text.to_string(), env: None });
    }

    pub fn add(&mut self, other: &Names) {
        self.values.extend(other.values.iter().map(|(k, v)| (k.clone(), v.clone())));
        self.types.extend(other.types.iter().map(|(k, v)| (k.clone(), v.clone())));
        self.objects.extend(other.objects.iter().map(|(k, v)| (k.clone(), v.clone())));
    }
}

/// The names visible somewhere, innermost region first.
#[derive(Clone, Debug, Default)]
pub struct Env {
    layers: Vec<Arc<Names>>,
}

impl Env {
    pub fn new(layers: Vec<Arc<Names>>) -> Env {
        Env { layers }
    }

    /// This one with a region inside it.
    pub fn with(&self, inner: Names) -> Env {
        let mut layers = vec![Arc::new(inner)];
        layers.extend(self.layers.iter().cloned());
        Env { layers }
    }

    /// The regions of an entity (`own`: 1 with its architecture around them)
    /// for one instance of it.
    pub fn given(&self, own: usize, mut names: Names) -> Env {
        names.given = true;
        let mut layers = self.layers.clone();
        layers.insert(own.min(layers.len()), Arc::new(names));
        Env { layers }
    }

    /// `f` of the innermost region that has the name, and what is visible there.
    fn find<'a, X>(&'a self, f: impl Fn(&'a Names) -> Option<X>) -> Option<(X, Env)> {
        self.layers.iter().enumerate().find_map(|(k, n)| {
            f(n).map(|x| {
                let from = if k > 0 && self.layers[k - 1].given { k - 1 } else { k };
                (x, Env { layers: self.layers[from..].to_vec() })
            })
        })
    }

    /// A constant or a generic (not a signal).
    pub fn is_constant(&self, name: &str) -> bool {
        self.layers.iter().find_map(|n| if n.values.contains_key(name) { Some(true) } else { n.objects.contains_key(name).then_some(false) }).unwrap_or(false)
    }

    /// The definition of a type, as written.
    pub fn type_def(&self, name: &str) -> Option<&str> {
        self.layers.iter().find_map(|n| n.types.get(name)).map(|s| s.as_str())
    }

    /// The type of a port or a signal here (a port without a range of its
    /// own: with that of what is connected to it).
    pub fn object_type(&self, name: &str) -> Option<&str> {
        self.layers.iter().find_map(|n| n.objects.get(name)).map(|s| s.as_str())
    }

    /// The definition of a type, and what is visible there.
    pub(super) fn type_def_at(&self, name: &str) -> Option<(String, Env)> {
        self.find(|n| n.types.get(name)).map(|(d, there)| (d.clone(), there))
    }

    /// The type of a signal, a port, a constant or a generic, and what is
    /// visible where it is declared.
    pub(super) fn object_at(&self, name: &str) -> Option<(String, Env)> {
        self.find(|n| n.objects.get(name).or_else(|| n.values.get(name).map(|v| &v.ty))).map(|(t, there)| (t.clone(), there))
    }

    /// The value of a constant or a generic, and what it is read with.
    pub fn value_at(&self, name: &str) -> Option<(String, Env)> {
        self.find(|n| n.values.get(name)).map(|(v, there)| (v.text.clone(), v.env.clone().unwrap_or(there)))
    }

    pub(super) fn has_object(&self, name: &str) -> bool {
        self.layers.iter().any(|n| n.objects.contains_key(name) || n.values.contains_key(name))
    }

    /// Is it a literal of an enumeration?
    pub(super) fn is_literal(&self, word: &str) -> bool {
        self.layers.iter().any(|n| n.types.values().any(|d| d.starts_with('(') && d.trim_matches(['(', ')']).split(',').any(|l| l.trim().eq_ignore_ascii_case(word))))
    }
}

/// `left to right` / `left downto right`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Range {
    pub left: i64,
    pub right: i64,
    pub down: bool,
}

impl Range {
    pub fn len(&self) -> usize {
        let n = if self.down { self.left - self.right } else { self.right - self.left };
        (n + 1).max(0) as usize
    }
    pub fn low(&self) -> i64 {
        if self.down { self.right } else { self.left }
    }
    pub fn high(&self) -> i64 {
        if self.down { self.left } else { self.right }
    }
    /// The index of the element at `pos` from the left.
    pub fn at(&self, pos: i64) -> i64 {
        if self.down { self.left - pos } else { self.left + pos }
    }
    pub fn pos(&self, i: i64) -> Option<usize> {
        let p = if self.down { self.left - i } else { i - self.left };
        (p >= 0 && (p as usize) < self.len()).then_some(p as usize)
    }
    /// As VHDL: `7 downto 0`.
    pub fn text(&self) -> String {
        format!("{} {} {}", self.left, if self.down { "downto" } else { "to" }, self.right)
    }
}

#[derive(Clone, Debug, PartialEq)]
enum Val {
    Int(i64),
    Real(f64),
    Bool(bool),
    /// a character or an enumeration literal
    Word(String),
    /// an array, left to right
    List(Vec<Val>),
}

pub(super) const VECTORS: &[&str] = &["std_logic_vector", "std_ulogic_vector", "unsigned", "signed", "bit_vector"];
pub(super) const BITS: &[&str] = &["std_logic", "std_ulogic", "bit", "boolean"];
/// Longest array worked out element by element.
const MAX: usize = 4096;
const DEEP: usize = 24;

/// Integer value of a constant expression.
pub fn eval(e: &str, env: &Env) -> Option<i64> {
    match value(e, env, None, 0)? {
        Val::Int(v) => Some(v),
        _ => None,
    }
}

/// Value of a condition (`rx_enable_g(i) and not fast_g`).
pub fn truth(e: &str, env: &Env) -> Option<bool> {
    match value(e, env, None, 0)? {
        Val::Bool(v) => Some(v),
        _ => None,
    }
}

/// A range as written: `7 downto 0`, `data_i'range`, `0 to n - 1`, a subtype.
pub fn range_of(r: &str, env: &Env) -> Option<Range> {
    range_at(r, env, 0)
}

/// The type name of a subtype indication, without its library and package
/// (`work.pkg.t(0 to 3)` -> `t`), and what follows it (`(0 to 3)`).
pub fn split_type(ty: &str) -> (String, String) {
    let ty = ty.trim();
    let end = ty.find(|c: char| !(c.is_alphanumeric() || c == '_' || c == '.')).unwrap_or(ty.len());
    let name = ty[..end].rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    (name, ty[end..].trim().to_string())
}

/// The parenthesised groups at the start of `s`: `(0 to 3)(7 downto 0)`.
pub fn groups(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = s.trim_start();
    while rest.starts_with('(') {
        let Some(end) = closing(rest) else {
            out.push(rest[1..].to_string());
            break;
        };
        out.push(rest[1..end].to_string());
        rest = rest[end + 1..].trim_start();
    }
    out
}

/// Where the parenthesis `s` starts with is closed.
pub(super) fn closing(s: &str) -> Option<usize> {
    let (mut d, mut quoted) = (0, false);
    for (k, c) in s.char_indices() {
        match c {
            '"' => quoted = !quoted,
            '(' if !quoted => d += 1,
            ')' if !quoted => {
                d -= 1;
                if d == 0 {
                    return Some(k);
                }
            }
            _ => {}
        }
    }
    None
}

/// The shape of a subtype indication.
pub fn shape_of(ty: &str, env: &Env) -> Shape {
    shape_at(ty, env, 0)
}

fn shape_at(ty: &str, env: &Env, depth: usize) -> Shape {
    let (name, rest) = split_type(ty);
    if BITS.contains(&name.as_str()) {
        return Shape::Bit;
    }
    if VECTORS.contains(&name.as_str()) {
        let Some(r) = groups(&rest).first().and_then(|g| range_at(g, env, depth)) else { return Shape::Unknown };
        return if r.len() == 0 { Shape::Empty } else { Shape::Vec(r.left, r.right) };
    }
    // a subtype of one of these, with the constraint here or there
    match env.find(|n| n.types.get(&name)) {
        Some((def, there)) if depth < DEEP => {
            let (base, _) = split_type(def);
            if !BITS.contains(&base.as_str()) && !VECTORS.contains(&base.as_str()) && there.type_def(&base).is_none() {
                return Shape::Unknown;
            }
            match rest.starts_with('(') {
                true => shape_at(&format!("{base}{rest}"), env, depth + 1),
                false => shape_at(def, &there, depth + 1),
            }
        }
        _ => Shape::Unknown,
    }
}

/// Where ` downto ` / ` to ` is, outside parentheses.
pub(super) fn direction(r: &str) -> Option<(usize, usize, bool)> {
    let low = r.to_ascii_lowercase();
    let b = low.as_bytes();
    let word = |k: usize| k < b.len() && (b[k].is_ascii_alphanumeric() || b[k] == b'_');
    let mut d = 0;
    for k in 0..b.len() {
        match b[k] {
            b'(' => d += 1,
            b')' => d -= 1,
            _ if d == 0 && (k == 0 || !word(k - 1)) => {
                for (w, down) in [("downto", true), ("to", false)] {
                    if low[k..].starts_with(w) && !word(k + w.len()) {
                        return Some((k, k + w.len(), down));
                    }
                }
            }
            _ => {}
        }
    }
    None
}

fn range_at(r: &str, env: &Env, depth: usize) -> Option<Range> {
    if depth > DEEP {
        return None;
    }
    let r = r.trim();
    if let Some((a, b, down)) = r.is_ascii().then(|| direction(r)).flatten() {
        // `natural range 0 to 3`
        let left = match r[..a].to_ascii_lowercase().find("range ") {
            Some(k) if r[..k].trim().chars().all(|c| c.is_alphanumeric() || c == '_' || c == '.') => &r[k + 6..a],
            _ => &r[..a],
        };
        let int = |e: &str| match value(e, env, None, depth + 1)? {
            Val::Int(v) => Some(v),
            _ => None,
        };
        return Some(Range { left: int(left)?, right: int(&r[b..])?, down });
    }
    if let Some((of, attr)) = r.rsplit_once('\'') {
        let x = range_of_name(of.trim(), env, depth + 1)?;
        return match attr.trim().to_ascii_lowercase().as_str() {
            "range" => Some(x),
            "reverse_range" => Some(Range { left: x.right, right: x.left, down: !x.down }),
            _ => None,
        };
    }
    // a discrete type: `for i in channel_t generate`
    type_range(r, env, depth + 1)
}

/// The index range of an object (a signal, a port, a constant) or a type.
pub(super) fn range_of_name(name: &str, env: &Env, depth: usize) -> Option<Range> {
    let (n, rest) = split_type(name);
    if let Some((v, there)) = env.find(|l| l.values.get(&n)) {
        if rest.is_empty() {
            return value_range(v, &there, depth);
        }
    }
    if let Some((ty, there)) = env.find(|l| l.objects.get(&n)) {
        // a slice of it: its own range
        if let Some(g) = groups(&rest).first() {
            return direction(g).and_then(|_| range_at(g, env, depth));
        }
        return type_range(ty, &there, depth);
    }
    type_range(name, env, depth)
}

/// The range of a constant: its type's, that of the constant it is given
/// (`generic map (enable_g => ENABLE_C)`), else as many as its value has.
fn value_range(v: &Value, there: &Env, depth: usize) -> Option<Range> {
    if depth > DEEP {
        return None;
    }
    let from = v.env.as_ref().unwrap_or(there);
    type_range(&v.ty, there, depth).or_else(|| actual_at(&v.text, from, depth + 1)).or_else(|| match value(&v.text, from, None, depth + 1)? {
        Val::List(l) => Some(Range { left: 0, right: l.len() as i64 - 1, down: false }),
        _ => None,
    })
}

/// An array type without a range of its own (`std_logic_vector`).
pub fn is_open_array(ty: &str, env: &Env) -> bool {
    let (name, rest) = split_type(ty);
    rest.is_empty() && (VECTORS.contains(&name.as_str()) || env.type_def(&name).is_some_and(|d| d.starts_with("array") && d.contains("<>")))
}

/// The range of what a port map connects: a name or a slice of one, in a
/// conversion or not. A port without a range of its own takes it.
pub fn actual_range(actual: &str, env: &Env) -> Option<Range> {
    actual_at(actual, env, 0)
}

fn actual_at(actual: &str, env: &Env, depth: usize) -> Option<Range> {
    let (name, rest) = split_type(actual);
    let whole = rest.is_empty() || (rest.starts_with('(') && closing(&rest) == Some(rest.len() - 1));
    if !whole || depth > DEEP {
        return None;
    }
    if VECTORS.contains(&name.as_str()) {
        return actual_at(groups(&rest).first()?, env, depth + 1);
    }
    let known = env.find(|n| (n.values.contains_key(&name) || n.objects.contains_key(&name)).then_some(())).is_some();
    known.then(|| range_of_name(actual, env, depth + 1)).flatten()
}

/// The index range of an array type (or a discrete type's own range).
fn type_range(ty: &str, env: &Env, depth: usize) -> Option<Range> {
    if depth > DEEP {
        return None;
    }
    let (name, rest) = split_type(ty);
    if let Some(g) = groups(&rest).first() {
        return range_at(g, env, depth + 1);
    }
    if direction(&rest).is_some() && rest.to_ascii_lowercase().starts_with("range") {
        return range_at(&rest[5..], env, depth + 1);
    }
    let (def, there) = env.find(|l| l.types.get(&name))?;
    let low = def.to_ascii_lowercase();
    if low.starts_with('(') {
        return Some(Range { left: 0, right: groups(def).first()?.split(',').count() as i64 - 1, down: false });
    }
    if let Some(r) = low.strip_prefix("array") {
        let g = groups(r);
        let g = g.first()?;
        return if g.contains("<>") { None } else { range_at(g, &there, depth + 1) };
    }
    if low.starts_with("range") {
        return range_at(&def[5..], &there, depth + 1);
    }
    if low.starts_with("record") || low.starts_with("access") {
        return None;
    }
    type_range(def, &there, depth + 1)
}

/// The value of an expression; `ty`: the type it is given (for the bounds of
/// an aggregate with `others`).
fn value(e: &str, env: &Env, ty: Option<(&str, &Env)>, depth: usize) -> Option<Val> {
    if depth > DEEP || e.trim().is_empty() {
        return None;
    }
    let toks: Vec<T> = tokenize_plain(e);
    let range = ty.and_then(|(t, te)| type_range(t, te, depth + 1));
    let mut p = Parser { t: &toks, k: 0, env, range, depth };
    let v = p.logical()?;
    (p.k == toks.len()).then_some(v)
}

struct Parser<'a> {
    t: &'a [T],
    k: usize,
    env: &'a Env,
    /// of the array the whole expression makes
    range: Option<Range>,
    depth: usize,
}

impl Parser<'_> {
    fn op(&self) -> Option<&str> {
        match self.t.get(self.k)? {
            T::P(p) => Some(p),
            T::Id(w) => Some(w),
            _ => None,
        }
    }

    fn take(&mut self, p: &str) -> bool {
        let yes = matches!(self.t.get(self.k), Some(T::P(x)) if *x == p);
        self.k += yes as usize;
        yes
    }

    fn logical(&mut self) -> Option<Val> {
        let mut v = self.relation()?;
        while let Some(op) = self.op().filter(|o| matches!(*o, "and" | "or" | "xor" | "nand" | "nor" | "xnor")).map(String::from) {
            self.k += 1;
            let r = self.relation()?;
            v = logic(&op, &v, &r)?;
        }
        Some(v)
    }

    fn relation(&mut self) -> Option<Val> {
        let a = self.sum()?;
        let Some(op) = self.op().filter(|o| matches!(*o, "=" | "/=" | "<" | "<=" | ">" | ">=")).map(String::from) else { return Some(a) };
        self.k += 1;
        let b = self.sum()?;
        let ord = match (&a, &b) {
            (Val::Int(x), Val::Int(y)) => x.partial_cmp(y),
            (Val::Real(x), Val::Real(y)) => x.partial_cmp(y),
            (Val::Bool(x), Val::Bool(y)) => x.partial_cmp(y),
            // the order of words is their type's: only the same or not
            (Val::Word(_), Val::Word(_)) | (Val::List(_), Val::List(_)) if matches!(op.as_str(), "=" | "/=") => Some(if a == b { std::cmp::Ordering::Equal } else { std::cmp::Ordering::Less }),
            _ => None,
        }?;
        Some(Val::Bool(match op.as_str() {
            "=" => ord.is_eq(),
            "/=" => ord.is_ne(),
            "<" => ord.is_lt(),
            "<=" => ord.is_le(),
            ">" => ord.is_gt(),
            _ => ord.is_ge(),
        }))
    }

    fn sum(&mut self) -> Option<Val> {
        let minus = self.take("-");
        if !minus {
            self.take("+");
        }
        let mut v = self.term()?;
        if minus {
            v = match v {
                Val::Int(x) => Val::Int(x.checked_neg()?),
                Val::Real(x) => Val::Real(-x),
                _ => return None,
            };
        }
        while let Some(op) = self.op().filter(|o| matches!(*o, "+" | "-" | "&")).map(String::from) {
            self.k += 1;
            let r = self.term()?;
            v = match (op.as_str(), v, r) {
                ("+", Val::Int(a), Val::Int(b)) => Val::Int(a.checked_add(b)?),
                ("-", Val::Int(a), Val::Int(b)) => Val::Int(a.checked_sub(b)?),
                ("+", Val::Real(a), Val::Real(b)) => Val::Real(a + b),
                ("-", Val::Real(a), Val::Real(b)) => Val::Real(a - b),
                ("&", a, b) => {
                    let list = |x: Val| match x {
                        Val::List(l) => l,
                        one => vec![one],
                    };
                    let mut l = list(a);
                    l.extend(list(b));
                    Val::List(l)
                }
                _ => return None,
            };
        }
        Some(v)
    }

    fn term(&mut self) -> Option<Val> {
        let mut v = self.factor()?;
        while let Some(op) = self.op().filter(|o| matches!(*o, "*" | "/" | "mod" | "rem")).map(String::from) {
            self.k += 1;
            let r = self.factor()?;
            v = match (op.as_str(), v, r) {
                ("*", Val::Int(a), Val::Int(b)) => Val::Int(a.checked_mul(b)?),
                ("/", Val::Int(a), Val::Int(b)) => Val::Int(a.checked_div(b)?),
                // `mod` has the sign of the right operand, `rem` of the left
                ("mod", Val::Int(a), Val::Int(b)) => {
                    let m = a.checked_rem(b)?;
                    Val::Int(if m != 0 && (m < 0) != (b < 0) { m + b } else { m })
                }
                ("rem", Val::Int(a), Val::Int(b)) => Val::Int(a.checked_rem(b)?),
                ("*", Val::Real(a), Val::Real(b)) => Val::Real(a * b),
                ("/", Val::Real(a), Val::Real(b)) => Val::Real(a / b),
                ("*", Val::Real(a), Val::Int(b)) | ("*", Val::Int(b), Val::Real(a)) => Val::Real(a * b as f64),
                ("/", Val::Real(a), Val::Int(b)) => Val::Real(a / b as f64),
                _ => return None,
            };
        }
        Some(v)
    }

    fn factor(&mut self) -> Option<Val> {
        match self.op() {
            Some("not") => {
                self.k += 1;
                return match self.primary()? {
                    Val::Bool(b) => Some(Val::Bool(!b)),
                    Val::List(l) => l.into_iter().map(|x| logic("xor", &x, &Val::Bool(true))).collect::<Option<Vec<_>>>().map(Val::List),
                    w => logic("nand", &w, &w),
                };
            }
            Some("abs") => {
                self.k += 1;
                return match self.primary()? {
                    Val::Int(a) => Some(Val::Int(a.checked_abs()?)),
                    Val::Real(a) => Some(Val::Real(a.abs())),
                    _ => None,
                };
            }
            // `or(list)`: all its elements together
            Some(w @ ("and" | "or" | "xor" | "nand" | "nor" | "xnor")) => {
                let w = w.to_string();
                self.k += 1;
                let Val::List(l) = self.primary()? else { return None };
                let mut it = l.into_iter();
                let first = it.next()?;
                let base = w.trim_start_matches('n').replace("xnor", "xor");
                let v = it.try_fold(first, |a, b| logic(&base, &a, &b))?;
                return if base == w { Some(v) } else { logic("nand", &v, &v) };
            }
            _ => {}
        }
        let v = self.primary()?;
        if !self.take("**") {
            return Some(v);
        }
        match (v, self.primary()?) {
            (Val::Int(a), Val::Int(b)) => Some(Val::Int(a.checked_pow(u32::try_from(b).ok()?)?)),
            (Val::Real(a), Val::Int(b)) => Some(Val::Real(a.powi(i32::try_from(b).ok()?))),
            (Val::Real(a), Val::Real(b)) => Some(Val::Real(a.powf(b))),
            _ => None,
        }
    }

    fn primary(&mut self) -> Option<Val> {
        let t = self.t.get(self.k)?.clone();
        self.k += 1;
        match t {
            T::Num(n) => number(&n),
            T::Str(s) => match s.strip_prefix('\'') {
                Some(c) => Some(Val::Word(c.trim_end_matches('\'').to_string())),
                None => Some(Val::List(s.trim_matches('"').chars().map(|c| Val::Word(c.to_string())).collect())),
            },
            T::P("(") => {
                let end = self.close()?;
                let inside = &self.t[self.k..end];
                // an aggregate: a list, or named elements
                let v = if has(inside, ",") || has(inside, "=>") {
                    self.aggregate(inside)?
                } else {
                    let mut p = Parser { t: inside, k: 0, env: self.env, range: None, depth: self.depth };
                    let v = p.logical()?;
                    if p.k != inside.len() {
                        return None;
                    }
                    v
                };
                self.k = end + 1;
                Some(v)
            }
            T::Id(w) => self.name(w),
            _ => None,
        }
    }

    /// The `)` of the parenthesis just opened.
    fn close(&self) -> Option<usize> {
        let mut d = 0;
        (self.k..self.t.len()).find(|&j| {
            match self.t[j] {
                T::P("(") => d += 1,
                T::P(")") => d -= 1,
                _ => {}
            }
            d < 0
        })
    }

    fn sub(&self, t: &[T]) -> Option<Val> {
        let mut p = Parser { t, k: 0, env: self.env, range: None, depth: self.depth + 1 };
        if p.depth > DEEP {
            return None;
        }
        let v = p.logical()?;
        (p.k == t.len()).then_some(v)
    }

    /// `(true, false, others => false)`, for the range of the whole.
    fn aggregate(&self, inside: &[T]) -> Option<Val> {
        let parts = split(inside, ",");
        let range = match self.range {
            Some(r) => r,
            // only a positional one says its own length
            None if parts.iter().all(|p| !has(p, "=>")) => Range { left: 0, right: parts.len() as i64 - 1, down: false },
            None => return None,
        };
        if range.len() > MAX {
            return None;
        }
        let mut out: Vec<Option<Val>> = vec![None; range.len()];
        let mut others = None;
        for (n, part) in parts.iter().enumerate() {
            let named = split(part, "=>");
            if named.len() == 1 {
                *out.get_mut(n)? = Some(self.sub(part)?);
                continue;
            }
            let v = self.sub(named[1])?;
            for choice in split(named[0], "|") {
                if matches!(choice, [T::Id(w)] if w == "others") {
                    others = Some(v.clone());
                    continue;
                }
                let r = match self.sub(choice) {
                    Some(Val::Int(i)) => Range { left: i, right: i, down: false },
                    _ => range_at(&text(choice), self.env, self.depth + 1)?,
                };
                for i in r.low()..=r.high().min(r.low() + MAX as i64) {
                    out[range.pos(i)?] = Some(v.clone());
                }
            }
        }
        out.into_iter().map(|x| x.or_else(|| others.clone())).collect::<Option<Vec<_>>>().map(Val::List)
    }

    /// A name: a constant (with an index or a slice), an attribute, a call.
    fn name(&mut self, first: String) -> Option<Val> {
        let start = self.k - 1;
        let mut w = first;
        // `work.pkg.constant`
        while matches!(self.t.get(self.k), Some(T::P("."))) {
            let Some(T::Id(n)) = self.t.get(self.k + 1) else { return None };
            w = n.clone();
            self.k += 2;
        }
        let mut arg = None;
        if self.take("(") {
            let end = self.close()?;
            arg = Some(&self.t[self.k..end]);
            self.k = end + 1;
        }
        if self.take("'") {
            // `type'(value)`: the value
            if self.take("(") {
                let end = self.close()?;
                let v = self.sub(&self.t[self.k..end]);
                self.k = end + 1;
                return v;
            }
            let of = text(&self.t[start..self.k - 1]);
            let Some(T::Id(a)) = self.t.get(self.k) else { return None };
            self.k += 1;
            let r = range_of_name(&of, self.env, self.depth + 1);
            return match a.as_str() {
                "length" => r.map(|r| Val::Int(r.len() as i64)),
                "left" => r.map(|r| Val::Int(r.left)),
                "right" => r.map(|r| Val::Int(r.right)),
                "high" => r.map(|r| Val::Int(r.high())),
                "low" => r.map(|r| Val::Int(r.low())),
                "ascending" => r.map(|r| Val::Bool(!r.down)),
                _ => None,
            };
        }
        if let Some((v, there)) = self.env.find(|n| n.values.get(&w)) {
            let from = v.env.as_ref().unwrap_or(&there);
            let val = value(&v.text, from, Some((&v.ty, &there)), self.depth + 1)?;
            let Some(arg) = arg else { return Some(val) };
            let Val::List(l) = val else { return None };
            let r = value_range(v, &there, self.depth + 1)?;
            if let Some(Val::Int(i)) = self.sub(arg) {
                return l.get(r.pos(i)?).cloned();
            }
            let s = range_at(&text(arg), self.env, self.depth + 1)?;
            if s.len() == 0 {
                return Some(Val::List(vec![]));
            }
            return (s.len() <= MAX).then(|| (0..s.len() as i64).map(|p| l.get(r.pos(s.at(p))?).cloned()).collect::<Option<Vec<_>>>()).flatten().map(Val::List);
        }
        match (w.as_str(), arg) {
            ("true", None) => Some(Val::Bool(true)),
            ("false", None) => Some(Val::Bool(false)),
            // a signal has no value here
            (_, None) if self.env.object_type(&w).is_some() => None,
            (_, None) => self.env.is_literal(&w).then_some(Val::Word(w)),
            (f, Some(a)) => {
                let args = split(a, ",").into_iter().map(|a| self.sub(a)).collect::<Option<Vec<_>>>()?;
                call(f, args)
            }
        }
    }
}

/// The functions packages of all kinds agree on, by name. One that is not
/// here, or whose definitions differ for its argument, is not known.
fn call(f: &str, mut a: Vec<Val>) -> Option<Val> {
    let int = |v: &Val| match v {
        Val::Int(i) => Some(*i),
        _ => None,
    };
    Some(match (f, a.as_slice()) {
        ("integer" | "natural" | "positive", [Val::Int(_)]) => a.remove(0),
        // rounds to the nearest (halfway: either way, so not known)
        ("integer" | "natural" | "positive", [Val::Real(x)]) if (x.fract().abs() - 0.5).abs() > 1e-9 && x.abs() < 1e15 => Val::Int(x.round() as i64),
        ("real", [Val::Int(i)]) => Val::Real(*i as f64),
        ("real", [Val::Real(_)]) => a.remove(0),
        ("ceil", [Val::Real(x)]) => Val::Real(x.ceil()),
        ("floor" | "trunc", [Val::Real(x)]) if *x >= 0.0 || f == "floor" => Val::Real(x.floor()),
        ("round", [Val::Real(x)]) => Val::Real(x.round()),
        ("sqrt", [Val::Real(x)]) if *x >= 0.0 => Val::Real(x.sqrt()),
        ("log2", [Val::Real(x)]) if *x > 0.0 => Val::Real(x.log2()),
        ("log10", [Val::Real(x)]) if *x > 0.0 => Val::Real(x.log10()),
        // a log2 of integers rounds up in one package and down in the next
        ("log2" | "flog2" | "log2_floor", [Val::Int(n)]) if *n > 0 && n.count_ones() == 1 => Val::Int(n.trailing_zeros() as i64),
        // (of 1: 0 in one package, 1 in the next)
        ("clog2" | "ceil_log2" | "ceillog2" | "log2ceil" | "log2_ceil" | "log2c" | "log2up" | "ceil_log2_int", [Val::Int(n)]) if *n > 1 => Val::Int(64 - (*n - 1).leading_zeros() as i64),
        ("maximum" | "max" | "imax" | "minimum" | "min" | "imin", [_, ..]) => {
            let l = match a.as_slice() {
                [Val::List(l)] => l.clone(),
                _ => a.clone(),
            };
            let l = l.iter().map(int).collect::<Option<Vec<_>>>()?;
            Val::Int(if f.contains("max") { l.into_iter().max()? } else { l.into_iter().min()? })
        }
        ("ternary_if" | "ternary" | "if_then_else" | "ite" | "iif" | "sel" | "choose", [Val::Bool(c), _, _]) => {
            let k = if *c { 1 } else { 2 };
            a.swap_remove(k)
        }
        // a conversion keeps the elements
        (t, [Val::List(_)]) if VECTORS.contains(&t) => a.remove(0),
        _ => return None,
    })
}

fn logic(op: &str, a: &Val, b: &Val) -> Option<Val> {
    let bit = |v: &Val| match v {
        Val::Bool(b) => Some((*b, true)),
        Val::Word(w) if w == "1" => Some((true, false)),
        Val::Word(w) if w == "0" => Some((false, false)),
        _ => None,
    };
    if let (Val::List(x), Val::List(y)) = (a, b) {
        return (x.len() == y.len()).then(|| x.iter().zip(y).map(|(p, q)| logic(op, p, q)).collect::<Option<Vec<_>>>()).flatten().map(Val::List);
    }
    let ((x, kind), (y, _)) = (bit(a)?, bit(b)?);
    let v = match op {
        "and" => x && y,
        "or" => x || y,
        "xor" => x != y,
        "nand" => !(x && y),
        "nor" => !(x || y),
        _ => x == y,
    };
    Some(if kind { Val::Bool(v) } else { Val::Word(if v { "1" } else { "0" }.into()) })
}

/// `1_000`, `16#ff#`, `1e3`, `2.5`.
fn number(n: &str) -> Option<Val> {
    let n = n.replace('_', "").to_ascii_lowercase();
    if let Some((base, rest)) = n.split_once('#') {
        let base = base.parse().ok().filter(|b| (2..=16).contains(b))?;
        let (digits, exp) = rest.split_once('#')?;
        let v = i64::from_str_radix(digits, base).ok()?;
        let e = exp.trim_start_matches('e').trim_start_matches('+');
        let e: u32 = if e.is_empty() { 0 } else { e.parse().ok()? };
        return Some(Val::Int(v.checked_mul((base as i64).checked_pow(e)?)?));
    }
    if n.contains('.') {
        return n.parse().ok().map(Val::Real);
    }
    if let Some((m, e)) = n.split_once('e') {
        return Some(Val::Int(m.parse::<i64>().ok()?.checked_mul(10i64.checked_pow(e.parse().ok()?)?)?));
    }
    n.parse().ok().map(Val::Int)
}

fn text(t: &[T]) -> String {
    super::scan::join(t.iter())
}

/// Is `p` in there, outside parentheses?
fn has(t: &[T], p: &str) -> bool {
    split(t, p).len() > 1
}

fn split<'a>(t: &'a [T], p: &str) -> Vec<&'a [T]> {
    let (mut out, mut st, mut d) = (Vec::new(), 0, 0);
    for (k, x) in t.iter().enumerate() {
        match x {
            T::P("(") => d += 1,
            T::P(")") => d -= 1,
            T::P(q) if d == 0 && *q == p => {
                out.push(&t[st..k]);
                st = k + 1;
            }
            _ => {}
        }
    }
    out.push(&t[st..]);
    out
}
