//! How many bits an expression has (`a & b(3 downto 0)`), by the rules of
//! std_logic_1164 and numeric_std, and where the widths in it do not go
//! together.
//!
//! What cannot be worked out is None, and nothing is said about it.

use super::eval::{closing, direction, eval, groups, range_of, range_of_name, split_type, Env, Range, BITS, VECTORS};
use crate::expr::{self, Expr, Kind, Level};

/// What a vector is, for the operators that depend on it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Of {
    /// `std_logic_vector`: equal means the same bits, as many of them
    Bits,
    /// `unsigned`, `signed`: a number, compared by its value
    Number,
    /// `"0011"`: what the other side is
    Literal,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Width {
    /// one std_logic
    Bit,
    Vec(usize, Of),
    /// an integer, a boolean, an enumeration
    Plain,
    /// `(others => '0')`: as wide as it has to be
    Any,
}

impl Width {
    /// The bits of a vector.
    pub fn bits(self) -> Option<usize> {
        match self {
            Width::Vec(n, _) => Some(n),
            _ => None,
        }
    }
}

const NUMBERS: &[&str] = &["integer", "natural", "positive", "real", "time", "boolean", "character", "severity_level"];
const DEEP: usize = 24;

/// A type while a name is followed: `mem(3)(7 downto 0)`.
struct Ty {
    text: String,
    env: Env,
    /// as many elements, when a slice says so
    len: Option<usize>,
}

/// The type one step down from the subtype it is given as (`word_t` ->
/// `std_logic_vector(7 downto 0)`): None for one of the packages' own.
fn below(ty: &str, env: &Env) -> Option<(String, Env)> {
    let (name, rest) = split_type(ty);
    let (def, there) = env.type_def_at(&name)?;
    // `subtype_t(3 downto 0)`: the constraint is of what it stands for
    let open = !def.trim_start().to_ascii_lowercase().starts_with("array") && groups(split_type(&def).1.as_str()).is_empty();
    Some((if open && rest.starts_with('(') { format!("{def}{rest}") } else { def }, there))
}

impl Ty {
    fn new(text: &str, env: &Env) -> Ty {
        Ty { text: text.trim().to_string(), env: env.clone(), len: None }
    }

    /// Follow subtypes down to a definition (`array …`, `record …`, `(a, b)`)
    /// or a type of the packages.
    fn base(&self) -> Option<Ty> {
        let mut t = Ty { text: self.text.clone(), env: self.env.clone(), len: self.len };
        for _ in 0..DEEP {
            let low = t.text.to_ascii_lowercase();
            let (name, _) = split_type(&t.text);
            if low.starts_with('(') || low.starts_with("array") || low.starts_with("record") || low.starts_with("range") || BITS.contains(&name.as_str()) || VECTORS.contains(&name.as_str()) || NUMBERS.contains(&name.as_str()) {
                return Some(t);
            }
            let (def, env) = below(&t.text, &t.env)?;
            // `mem_t(0 to 3)` of an open array: as many as it says
            if def.trim_start().to_ascii_lowercase().starts_with("array") && t.len.is_none() {
                if let Some(g) = groups(&split_type(&t.text).1).first() {
                    t.len = Some(range_of(g, &t.env)?.len());
                }
            }
            (t.text, t.env) = (def, env);
        }
        None
    }

    fn width(&self) -> Option<Width> {
        let b = self.base()?;
        let low = b.text.to_ascii_lowercase();
        let (name, rest) = split_type(&b.text);
        if low.starts_with('(') || low.starts_with("range") || NUMBERS.contains(&name.as_str()) || name == "boolean" {
            return Some(Width::Plain);
        }
        if BITS.contains(&name.as_str()) {
            return Some(Width::Bit);
        }
        if VECTORS.contains(&name.as_str()) {
            let n = match self.len {
                Some(n) => n,
                None => range_of(groups(&rest).first()?, &b.env)?.len(),
            };
            return Some(Width::Vec(n, if matches!(name.as_str(), "unsigned" | "signed") { Of::Number } else { Of::Bits }));
        }
        None
    }

    /// The type of an element: `mem(3)`.
    fn element(&self) -> Option<Ty> {
        let b = self.base()?;
        let (name, _) = split_type(&b.text);
        if VECTORS.contains(&name.as_str()) {
            return Some(Ty::new("std_logic", &b.env));
        }
        let low = b.text.to_ascii_lowercase();
        let after = low.strip_prefix("array").map(|r| low.len() - r.trim_start().len())?;
        let close = after + closing(b.text.get(after..)?)?;
        let of = b.text.get(close + 1..)?.trim_start();
        Some(Ty::new(of.get(..2).filter(|w| w.eq_ignore_ascii_case("of")).and(of.get(2..))?, &b.env))
    }

    /// The type of a record's element: `.valid`.
    fn part(&self, name: &str) -> Option<Ty> {
        let b = self.base()?;
        let def = b.text.get(6..).filter(|_| b.text[..6].eq_ignore_ascii_case("record"))?;
        def.split(';').find_map(|e| {
            let (names, ty) = e.split_once(':')?;
            names.split(',').any(|n| n.trim().eq_ignore_ascii_case(name)).then(|| Ty::new(ty.split(":=").next().unwrap_or(ty), &b.env))
        })
    }
}

/// The type of an object as it is named: `state_s`, `chan(3).mode`.
fn object_ty(text: &str, env: &Env) -> Option<Ty> {
    let text = text.trim();
    let n = ident(text);
    let (ty, there) = env.object_at(&text[..n].to_ascii_lowercase())?;
    let (mut ty, mut rest) = (Ty { text: ty, env: there, len: None }, text[n..].trim_start());
    while !rest.is_empty() {
        if rest.starts_with('(') {
            let end = closing(rest)?;
            ty = ty.element().filter(|_| direction(&rest[1..end]).is_none())?;
            rest = rest[end + 1..].trim_start();
        } else {
            let r = rest.strip_prefix('.')?;
            let n = ident(r);
            ty = ty.part(&r[..n])?;
            rest = r[n..].trim_start();
        }
    }
    Some(ty)
}

/// The type an object is made of (`unsigned`, `std_logic`, `integer`; `enum`,
/// `record`, `array`), and the range of a vector's index.
pub fn base_of(object: &str, env: &Env) -> Option<(String, Option<Range>)> {
    let b = object_ty(object, env)?.base()?;
    let (name, rest) = split_type(&b.text);
    let name = match name.as_str() {
        "" => "enum".to_string(),
        "range" => "integer".into(),
        _ => name,
    };
    let range = groups(&rest).first().filter(|_| VECTORS.contains(&name.as_str())).and_then(|g| range_of(g, &b.env)).or_else(|| range_of_name(object, env, 0));
    Some((name.clone(), range.filter(|_| VECTORS.contains(&name.as_str()))))
}

/// The elements of the record an object is, with their types: `packet_s`,
/// `chan(3).cfg`.
pub fn elements_of(object: &str, env: &Env) -> Option<Vec<(String, String)>> {
    let b = object_ty(object, env)?.base()?;
    let def = b.text.get(6..).filter(|_| b.text[..6].eq_ignore_ascii_case("record"))?;
    let mut out = Vec::new();
    for e in def.split(';') {
        let Some((names, ty)) = e.split_once(':') else { continue };
        out.extend(names.split(',').map(|n| (n.trim().to_string(), ty.trim().to_string())));
    }
    Some(out)
}

/// The literals of enumeration type `ty`, as they are declared. None: it is
/// no enumeration, only a part of one (`range A to B`), or not known.
pub fn literals(ty: &str, env: &Env) -> Option<Vec<String>> {
    literals_in(Ty::new(ty, env))
}

/// The same of the type of an object: `state_s`, `chan(3).mode`.
pub fn literals_of(object: &str, env: &Env) -> Option<Vec<String>> {
    literals_in(object_ty(object, env)?)
}

fn literals_in(mut t: Ty) -> Option<Vec<String>> {
    for _ in 0..DEEP {
        if let Some(list) = t.text.trim().strip_prefix('(') {
            return list.trim_end().strip_suffix(')').map(|l| l.split(',').map(|x| x.trim().to_string()).collect());
        }
        let (name, rest) = split_type(&t.text);
        if name == "boolean" && rest.is_empty() {
            return Some(vec!["false".into(), "true".into()]);
        }
        if !rest.trim().is_empty() {
            return None;
        }
        let (def, env) = below(&t.text, &t.env)?;
        (t.text, t.env) = (def, env);
    }
    None
}

fn ident(s: &str) -> usize {
    s.find(|c: char| !(c.is_alphanumeric() || c == '_')).unwrap_or(s.len())
}

/// The width of a type: `std_logic_vector(W - 1 downto 0)`.
pub fn width_of_type(ty: &str, env: &Env) -> Option<Width> {
    Ty::new(ty.split(":=").next().unwrap_or(ty), env).width()
}

/// The width of an expression.
pub fn width_of(text: &str, env: &Env) -> Option<Width> {
    let c: Vec<char> = text.chars().collect();
    Widths { c: &c, env, depth: 0 }.of(&expr::parse(text))
}

/// Operators whose two sides have different widths where they must not:
/// (from, to, what to say). `numbers`: vectors are compared by value.
pub fn conflicts(text: &str, env: &Env, numbers: bool) -> Vec<(usize, usize, String)> {
    let c: Vec<char> = text.chars().collect();
    let w = Widths { c: &c, env, depth: 0 };
    let mut out = Vec::new();
    w.look(&expr::parse(text), numbers, &mut out);
    out
}

/// The parts of a concatenation, each with its width (for a hint): None
/// unless it is one and all are known.
pub fn parts_of(text: &str, env: &Env) -> Option<Vec<usize>> {
    let c: Vec<char> = text.chars().collect();
    let w = Widths { c: &c, env, depth: 0 };
    let e = expr::parse(text);
    let Kind::Chain(Level::Adding, ops, args) = &e.kind else { return None };
    if ops.iter().any(|o| o.text != "&") {
        return None;
    }
    args.iter().map(|a| w.of(a).and_then(many)).collect()
}

fn many(w: Width) -> Option<usize> {
    match w {
        Width::Bit => Some(1),
        Width::Vec(n, _) => Some(n),
        _ => None,
    }
}

/// What two vectors together are.
fn both(a: Of, b: Of) -> Of {
    match (a, b) {
        (Of::Literal, x) | (x, Of::Literal) => x,
        (Of::Number, _) | (_, Of::Number) => Of::Number,
        _ => Of::Bits,
    }
}

struct Widths<'a> {
    c: &'a [char],
    env: &'a Env,
    depth: usize,
}

impl Widths<'_> {
    fn text(&self, e: &Expr) -> String {
        self.c[e.a..e.b].iter().collect()
    }

    fn of(&self, e: &Expr) -> Option<Width> {
        match &e.kind {
            Kind::Hole => None,
            Kind::Group(x) => self.of(x),
            Kind::Unary(op, x) => match op.text.as_str() {
                "not" | "-" | "+" | "abs" => self.of(x),
                "??" => Some(Width::Plain),
                // all bits of a vector
                _ => Some(Width::Bit),
            },
            Kind::Chain(level, ops, args) => {
                let mut w = self.of(&args[0]);
                for (o, x) in ops.iter().zip(&args[1..]) {
                    w = self.operation(*level, &o.text, w, self.of(x));
                }
                w
            }
            Kind::Leaf | Kind::List(_) => self.name(&self.text(e)),
        }
    }

    fn operation(&self, level: Level, op: &str, a: Option<Width>, b: Option<Width>) -> Option<Width> {
        use Width::*;
        if level == Level::Relation {
            return Some(if op.starts_with('?') { Bit } else { Plain });
        }
        let (a, b) = (a?, b?);
        Some(match (level, op, a, b) {
            (_, "&", ..) => {
                let of = match (a, b) {
                    (Vec(_, x), Vec(_, y)) => both(x, y),
                    (Vec(_, x), _) | (_, Vec(_, x)) => x,
                    _ => Of::Literal,
                };
                Vec(many(a)? + many(b)?, of)
            }
            (Level::Shift, _, w, _) => w,
            (Level::Misc, ..) => Plain,
            (_, _, Plain, Plain) => Plain,
            (Level::Logical, _, Bit, Bit) => Bit,
            // (different: said by `conflicts`)
            (Level::Logical, _, Vec(m, x), Vec(n, y)) if m == n => Vec(m, both(x, y)),
            (Level::Logical, _, Vec(m, x), Bit) | (Level::Logical, _, Bit, Vec(m, x)) => Vec(m, x),
            (Level::Adding, _, Vec(m, x), Vec(n, y)) => Vec(m.max(n), both(x, y)),
            (Level::Adding, _, Vec(m, x), Plain | Bit) | (Level::Adding, _, Plain | Bit, Vec(m, x)) => Vec(m, x),
            (_, "*", Vec(m, x), Vec(n, y)) => Vec(m + n, both(x, y)),
            (_, "*", Vec(m, x), Plain) | (_, "*", Plain, Vec(m, x)) => Vec(2 * m, x),
            (_, "/", Vec(m, x), Vec(..) | Plain) | (_, "/", Plain, Vec(m, x)) => Vec(m, x),
            (_, "mod" | "rem", _, Vec(n, y)) => Vec(n, y),
            (_, "mod" | "rem", Vec(m, x), Plain) => Vec(m, x),
            _ => return None,
        })
    }

    fn look(&self, e: &Expr, numbers: bool, out: &mut Vec<(usize, usize, String)>) {
        if let Kind::Chain(level @ (Level::Logical | Level::Relation), ops, args) = &e.kind {
            for (i, o) in ops.iter().enumerate() {
                let (Some(Width::Vec(m, x)), Some(Width::Vec(n, y))) = (self.of(&args[i]), self.of(&args[i + 1])) else { continue };
                let must = match level {
                    Level::Logical => true,
                    // `unsigned = unsigned` compares values
                    _ => !numbers && matches!(o.text.as_str(), "=" | "/=") && both(x, y) == Of::Bits,
                };
                if must && m != n {
                    let what = match (level, o.text.as_str()) {
                        (Level::Logical, op) => format!("`{op}` of {m} and {n} bits: they must be as many"),
                        (_, "=") => format!("{m} bits compared with {n}: never equal"),
                        _ => format!("{m} bits compared with {n}: always different"),
                    };
                    out.push((args[i].a, args[i + 1].b, what));
                }
            }
        }
        for x in e.args() {
            self.look(x, numbers, out);
        }
    }

    /// A name, a literal, a call, an aggregate.
    fn name(&self, text: &str) -> Option<Width> {
        let text = text.trim();
        let first = text.chars().next()?;
        if first == '\'' {
            return Some(Width::Bit);
        }
        if let Some((pre, digits)) = text.strip_suffix('"').and_then(|t| t.split_once('"')) {
            return literal(pre, digits);
        }
        if first.is_ascii_digit() {
            return Some(Width::Plain);
        }
        if first == '(' {
            return self.aggregate(text);
        }
        if self.depth > DEEP {
            return None;
        }
        let mut at = ident(text);
        let mut word = text[..at].to_ascii_lowercase();
        // `work.pkg.name`: the name
        while !self.env.has_object(&word) && text[at..].starts_with('.') {
            let n = ident(&text[at + 1..]);
            word = text[at + 1..at + 1 + n].to_ascii_lowercase();
            at += 1 + n;
        }
        let rest = &text[at..];
        if let Some((ty, there)) = self.env.object_at(&word) {
            return self.object(&word, Ty { text: ty, env: there, len: None }, rest);
        }
        if let Some(x) = rest.strip_prefix('\'') {
            // `unsigned'("0011")`; `x'length`
            return if x.starts_with('(') { self.inner(&x[1..closing(x)?]) } else { Some(Width::Plain) };
        }
        if rest.starts_with('(') && closing(rest)? == rest.len() - 1 {
            return self.call(&word, &rest[1..rest.len() - 1]);
        }
        (rest.is_empty() && (matches!(word.as_str(), "true" | "false") || self.env.is_literal(&word))).then_some(Width::Plain)
    }

    fn inner(&self, text: &str) -> Option<Width> {
        let c: Vec<char> = text.chars().collect();
        Widths { c: &c, env: self.env, depth: self.depth + 1 }.of(&expr::parse(text))
    }

    /// An object, with what follows its name: `(3 downto 0)`, `(i)`, `.valid`.
    fn object(&self, name: &str, mut ty: Ty, mut rest: &str) -> Option<Width> {
        // a constant without a range of its own: that of its value
        if rest.is_empty() && ty.width().is_none() && ty.element().is_some_and(|e| e.width() == Some(Width::Bit)) {
            let of = if matches!(split_type(&ty.base()?.text).0.as_str(), "unsigned" | "signed") { Of::Number } else { Of::Bits };
            let n = range_of_name(name, self.env, 0).map(|r| r.len()).or_else(|| {
                let (text, env) = self.env.value_at(name).filter(|_| self.depth < DEEP)?;
                let c: Vec<char> = text.chars().collect();
                Widths { c: &c, env: &env, depth: self.depth + 1 }.of(&expr::parse(&text))?.bits()
            });
            return Some(Width::Vec(n?, of));
        }
        while !rest.is_empty() {
            if rest.starts_with('(') {
                let end = closing(rest)?;
                let g = rest[1..end].trim();
                let slice = direction(g).is_some() || g.to_ascii_lowercase().ends_with("range");
                if slice {
                    // (a null range or one the wrong way: not a width)
                    ty.len = Some(range_of(g, self.env)?.len()).filter(|n| *n > 0);
                    ty.len?;
                } else {
                    ty = ty.element()?;
                }
                rest = rest[end + 1..].trim_start();
            } else if let Some(r) = rest.strip_prefix('.') {
                let n = ident(r);
                ty = ty.part(&r[..n])?;
                rest = r[n..].trim_start();
            } else {
                // `'length`, `'event`; `'range` is no value
                return rest.starts_with('\'').then_some(Width::Plain);
            }
        }
        ty.width()
    }

    fn call(&self, f: &str, inside: &str) -> Option<Width> {
        let args = arguments(inside);
        let of = |i: usize| args.get(i).and_then(|a| self.inner(a));
        Some(match f {
            "unsigned" | "signed" | "std_logic_vector" | "std_ulogic_vector" | "to_stdlogicvector" | "to_stdulogicvector" | "to_slv" | "to_bitvector" | "to_01" | "to_x01" | "to_ux01" if args.len() == 1 => {
                let number = matches!(f, "unsigned" | "signed");
                Width::Vec(of(0)?.bits()?, if number { Of::Number } else if f == "to_01" { Of::Literal } else { Of::Bits })
            }
            "shift_left" | "shift_right" | "rotate_left" | "rotate_right" => of(0).filter(|w| matches!(w, Width::Vec(..)))?,
            "resize" | "to_unsigned" | "to_signed" | "conv_std_logic_vector" | "conv_unsigned" | "conv_signed" if args.len() == 2 => {
                // the length: a number, or a vector as long
                let n = match eval(&args[1], self.env) {
                    Some(n) => usize::try_from(n).ok()?,
                    None => of(1)?.bits()?,
                };
                let kind = match f {
                    "conv_std_logic_vector" => Of::Bits,
                    // (of a std_logic_vector: with numeric_std_unsigned)
                    "resize" => match of(0) {
                        Some(Width::Vec(_, k)) => k,
                        _ => Of::Literal,
                    },
                    _ => Of::Number,
                };
                Width::Vec(n, kind)
            }
            "to_integer" | "conv_integer" | "rising_edge" | "falling_edge" | "is_x" | "integer" | "natural" | "real" => Width::Plain,
            "to_stdulogic" | "to_bit" => Width::Bit,
            _ => return None,
        })
    }

    /// `(others => '0')` fits anything; `(a, b, c)` has as many as it lists.
    fn aggregate(&self, text: &str) -> Option<Width> {
        let end = closing(text)?;
        if end + 1 != text.len() {
            return None;
        }
        let items = arguments(&text[1..end]);
        if items.iter().any(|i| i.contains("=>")) {
            let others = items.iter().any(|i| i.trim_start().get(..6).is_some_and(|w| w.eq_ignore_ascii_case("others")));
            return others.then_some(Width::Any);
        }
        items.iter().all(|i| self.inner(i) == Some(Width::Bit)).then_some(Width::Vec(items.len(), Of::Literal))
    }
}

/// The comma-separated parts of what is in parentheses.
fn arguments(s: &str) -> Vec<String> {
    let (mut out, mut from, mut depth, mut quoted) = (Vec::new(), 0, 0, false);
    for (i, c) in s.char_indices() {
        match c {
            '"' => quoted = !quoted,
            '(' if !quoted => depth += 1,
            ')' if !quoted => depth -= 1,
            ',' if !quoted && depth == 0 => {
                out.push(s[from..i].trim().to_string());
                from = i + 1;
            }
            _ => {}
        }
    }
    out.push(s[from..].trim().to_string());
    out
}

/// `x"0F"`, `"0011"`, `12x"FFF"`.
fn literal(pre: &str, digits: &str) -> Option<Width> {
    let n = digits.chars().filter(|c| *c != '_').count();
    let pre = pre.to_ascii_lowercase();
    let base = pre.trim_start_matches(|c: char| c.is_ascii_digit());
    let sized = pre[..pre.len() - base.len()].parse().ok();
    let each = match base {
        "" | "b" | "ub" | "sb" => 1,
        "o" | "uo" | "so" => 3,
        "x" | "ux" | "sx" => 4,
        // `d"15"`: as many as the number needs
        _ => return sized.map(|n| Width::Vec(n, Of::Literal)),
    };
    Some(Width::Vec(sized.unwrap_or(n * each), Of::Literal))
}
