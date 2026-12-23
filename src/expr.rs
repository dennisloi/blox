//! The operations in a field's text (`(a + b) & c`): what the operators and
//! their operands are, and where. Positions are characters, as the cursor's.
//!
//! Made for text being typed: whatever is written gives a tree, an operand
//! that is missing is a hole.

/// How tight an operator binds, loosest first (VHDL, 9.2).
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Level {
    Logical,
    Relation,
    Shift,
    Adding,
    Multiplying,
    /// `**`, `abs`, `not`
    Misc,
    Primary,
}

/// The operators that can stand in each other's place, by level: ^a / ^x
/// walks in one of these.
const FAMILIES: &[(Level, &[&str])] = &[
    (Level::Logical, &["and", "or", "xor", "nand", "nor", "xnor"]),
    (Level::Relation, &["=", "/=", "<", "<=", ">", ">="]),
    (Level::Relation, &["?=", "?/=", "?<", "?<=", "?>", "?>="]),
    (Level::Shift, &["sll", "srl", "sla", "sra", "rol", "ror"]),
    (Level::Adding, &["+", "-"]),
    (Level::Adding, &["&"]),
    (Level::Multiplying, &["*", "/"]),
    (Level::Multiplying, &["mod", "rem"]),
    (Level::Misc, &["**"]),
];

/// Words that end an expression without being an operator.
const BETWEEN: &[&str] = &["when", "else", "after", "to", "downto", "range", "then", "is", "loop", "generate", "severity", "report", "for", "until", "select", "with"];

pub fn level_of(op: &str) -> Option<Level> {
    FAMILIES.iter().find(|(_, f)| f.contains(&op)).map(|(l, _)| *l)
}

#[derive(Clone, Debug, PartialEq)]
pub struct Op {
    pub a: usize,
    pub b: usize,
    /// lower case
    pub text: String,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    /// A name, a literal.
    Leaf,
    /// Nothing where an operand belongs.
    Hole,
    /// Operands of one level side by side: `a + b - c`; an operator between
    /// each two.
    Chain(Level, Vec<Op>, Vec<Expr>),
    /// `not x`, `-x`, `abs x`
    Unary(Op, Box<Expr>),
    /// `( x )`
    Group(Box<Expr>),
    /// What is in the parentheses of a call or an aggregate, or several
    /// expressions with other words between them (`a when b else c`).
    List(Vec<Expr>),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Expr {
    pub a: usize,
    pub b: usize,
    pub kind: Kind,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum K {
    Word,
    Num,
    Text,
    Sym,
}

struct T {
    a: usize,
    b: usize,
    k: K,
    /// lower case
    s: String,
}

/// The text's tokens. `'` is an attribute's (`a'length`) after a name or `)`,
/// else it starts a character.
fn tokens(c: &[char]) -> Vec<T> {
    let mut out: Vec<T> = Vec::new();
    let mut i = 0;
    let at = |i: usize| c.get(i).copied().unwrap_or(' ');
    let until = |from: usize, q: char| (from..c.len()).find(|&j| c[j] == q).map_or(c.len(), |j| j + 1);
    while i < c.len() {
        let a = i;
        let word = |mut i: usize| {
            while i < c.len() && (c[i].is_alphanumeric() || c[i] == '_') {
                i += 1;
            }
            i
        };
        let k = match c[i] {
            ch if ch.is_whitespace() => {
                i += 1;
                continue;
            }
            '"' => {
                i = until(i + 1, '"');
                // `""` in a string is one `"`
                while at(i) == '"' && i < c.len() {
                    i = until(i + 1, '"');
                }
                K::Text
            }
            '\\' => {
                i = until(i + 1, '\\');
                K::Word
            }
            '\'' if at(i + 2) == '\'' && !out.last().is_some_and(|t| t.b == a && (t.k == K::Word || t.s == ")")) => {
                i += 3;
                K::Text
            }
            ch if ch.is_ascii_digit() => {
                // 16#FF#, 1.0e-3, 8x"FF"
                loop {
                    i = word(i);
                    let sign = matches!(at(i), '+' | '-') && matches!(at(i - 1), 'e' | 'E') && at(i + 1).is_ascii_digit() && !c[a..i].contains(&'#');
                    if (at(i) == '.' && at(i + 1).is_alphanumeric()) || at(i) == '#' || sign {
                        i += 1;
                    } else {
                        break;
                    }
                }
                if at(i) == '"' {
                    i = until(i + 1, '"');
                    K::Text
                } else {
                    K::Num
                }
            }
            ch if ch.is_alphabetic() => {
                i = word(i);
                let prefix = c[a..i].iter().collect::<String>().to_ascii_lowercase();
                if at(i) == '"' && ["x", "b", "o", "d", "ux", "ub", "uo", "sx", "sb", "so"].contains(&prefix.as_str()) {
                    i = until(i + 1, '"');
                    K::Text
                } else {
                    K::Word
                }
            }
            _ => {
                let long = ["?/=", "?<=", "?>=", "**", "/=", "<=", ">=", "=>", ":=", "??", "?=", "?<", "?>", "<>"];
                let n = long.iter().find(|s| s.chars().enumerate().all(|(k, ch)| at(i + k) == ch)).map_or(1, |s| s.len());
                i += n;
                K::Sym
            }
        };
        i = i.min(c.len());
        out.push(T { a, b: i, k, s: c[a..i].iter().collect::<String>().to_ascii_lowercase() });
    }
    out
}

struct Parser<'a> {
    c: &'a [char],
    t: Vec<T>,
    i: usize,
}

const LEVELS: [Level; 6] = [Level::Logical, Level::Relation, Level::Shift, Level::Adding, Level::Multiplying, Level::Misc];

impl Parser<'_> {
    fn sym(&self, s: &str) -> bool {
        self.t.get(self.i).is_some_and(|t| t.k == K::Sym && t.s == s)
    }

    /// The operator of `level` here.
    fn op(&mut self, level: Level) -> Option<Op> {
        let t = self.t.get(self.i).filter(|t| matches!(t.k, K::Word | K::Sym) && level_of(&t.s) == Some(level))?;
        let op = Op { a: t.a, b: t.b, text: t.s.clone() };
        self.i += 1;
        Some(op)
    }

    /// An operand that is not there: a blank after what stands before it.
    fn hole(&self) -> Expr {
        let from = if self.i > 0 { self.t[self.i - 1].b } else { 0 };
        let to = self.t.get(self.i).map_or(self.c.len(), |t| t.a);
        let at = if from > 0 { (from + 1).min(to) } else { from };
        Expr { a: at, b: at, kind: Kind::Hole }
    }

    fn chain(&mut self, l: usize) -> Expr {
        let Some(&level) = LEVELS.get(l) else { return self.primary() };
        let first = self.chain(l + 1);
        let (mut ops, mut args) = (Vec::new(), vec![first]);
        while let Some(op) = self.op(level) {
            ops.push(op);
            args.push(self.chain(l + 1));
        }
        if ops.is_empty() {
            return args.remove(0);
        }
        Expr { a: args[0].a.min(ops[0].a), b: args[args.len() - 1].b.max(ops[ops.len() - 1].b), kind: Kind::Chain(level, ops, args) }
    }

    fn primary(&mut self) -> Expr {
        let Some(t) = self.t.get(self.i) else { return self.hole() };
        let (a, b, k) = (t.a, t.b, t.k);
        // `-x` takes the term after it, `not x` only what follows; `and v`:
        // all its bits (VHDL-2008)
        let sign = k == K::Sym && matches!(t.s.as_str(), "+" | "-");
        let word = (k == K::Word && (matches!(t.s.as_str(), "not" | "abs") || level_of(&t.s) == Some(Level::Logical))) || (k == K::Sym && t.s == "??");
        // (an operator where an operand is missing: `a + & b`, `= b`)
        let first = self.i == 0 || self.t[self.i - 1].k == K::Sym || BETWEEN.contains(&self.t[self.i - 1].s.as_str()) || level_of(&self.t[self.i - 1].s).is_some();
        if (sign || word) && first {
            let op = Op { a, b, text: t.s.clone() };
            self.i += 1;
            let arg = if sign { self.chain(4) } else { self.primary() };
            return Expr { a, b: arg.b.max(b), kind: Kind::Unary(op, Box::new(arg)) };
        }
        match k {
            K::Sym if t.s == "(" => {
                self.i += 1;
                let (mut items, plain, end) = self.inside();
                let kind = if plain && items.len() == 1 { Kind::Group(Box::new(items.remove(0))) } else { Kind::List(items) };
                self.name(a, end, Some(kind))
            }
            K::Text => {
                self.i += 1;
                Expr { a, b, kind: Kind::Leaf }
            }
            K::Num => {
                self.i += 1;
                // `10 ns`
                let unit = self.t.get(self.i).filter(|t| t.k == K::Word && !BETWEEN.contains(&t.s.as_str()) && level_of(&t.s).is_none()).map(|t| t.b);
                self.i += usize::from(unit.is_some());
                Expr { a, b: unit.unwrap_or(b), kind: Kind::Leaf }
            }
            K::Word if level_of(&t.s).is_none() && !BETWEEN.contains(&t.s.as_str()) => {
                self.i += 1;
                self.name(a, b, None)
            }
            _ => self.hole(),
        }
    }

    /// What follows a name (or a parenthesis): `(…)`, `.x`, `'attr`.
    fn name(&mut self, a: usize, mut b: usize, mut kind: Option<Kind>) -> Expr {
        let mut args: Vec<Expr> = Vec::new();
        loop {
            if self.sym("(") && !matches!(kind, Some(Kind::Group(_))) {
                self.i += 1;
                let (items, _, end) = self.inside();
                args.extend(items);
                b = end;
            } else if self.sym(".") || self.sym("'") {
                b = self.t[self.i].b;
                self.i += 1;
                if let Some(t) = self.t.get(self.i).filter(|t| t.a == b && (t.k == K::Word || t.k == K::Text)) {
                    b = t.b;
                    self.i += 1;
                }
                // `(a & b)'length`: what is in it is still in it
                if let Some(Kind::Group(x)) = kind.take_if(|k| matches!(k, Kind::Group(_))) {
                    args.push(*x);
                }
            } else {
                break;
            }
        }
        match kind {
            Some(Kind::List(mut l)) => {
                l.extend(args);
                Expr { a, b, kind: Kind::List(l) }
            }
            Some(k) => Expr { a, b, kind: k },
            None if args.is_empty() => Expr { a, b, kind: Kind::Leaf },
            None => Expr { a, b, kind: Kind::List(args) },
        }
    }

    /// Past the word or sign between two expressions, the last from `from`
    /// on; past anything no expression has.
    fn skip_between(&mut self, from: usize) {
        let Some(t) = self.t.get(self.i) else { return };
        let starts = match t.k {
            K::Num | K::Text => true,
            K::Word => !BETWEEN.contains(&t.s.as_str()),
            K::Sym => t.s == "(",
        };
        if !starts || self.i == from {
            self.i += 1;
        }
    }

    /// After a `(`, up to its `)`: the expressions in it, whether there is
    /// just one, and where it ends.
    fn inside(&mut self) -> (Vec<Expr>, bool, usize) {
        let (mut items, mut plain) = (Vec::new(), true);
        loop {
            if self.sym(")") {
                let end = self.t[self.i].b;
                self.i += 1;
                return (items, plain, end);
            }
            if self.i >= self.t.len() {
                return (items, plain, self.c.len());
            }
            let from = self.i;
            items.push(self.chain(0));
            if self.i < self.t.len() && !self.sym(")") {
                // `,` `=>` `downto` …
                plain = false;
                self.skip_between(from);
            }
        }
    }
}

/// The tree of a text.
pub fn parse(text: &str) -> Expr {
    let c: Vec<char> = text.chars().collect();
    let mut p = Parser { t: tokens(&c), c: &c, i: 0 };
    let mut items = Vec::new();
    while p.i < p.t.len() {
        let from = p.i;
        let e = p.chain(0);
        if p.i > from {
            items.push(e);
        }
        p.skip_between(from);
    }
    match items.len() {
        0 => Expr { a: 0, b: 0, kind: Kind::Hole },
        1 => items.remove(0),
        _ => Expr { a: items[0].a, b: items[items.len() - 1].b, kind: Kind::List(items) },
    }
}

impl Expr {
    pub fn args(&self) -> Vec<&Expr> {
        match &self.kind {
            Kind::Leaf | Kind::Hole => vec![],
            Kind::Chain(_, _, a) | Kind::List(a) => a.iter().collect(),
            Kind::Unary(_, a) | Kind::Group(a) => vec![a],
        }
    }

    fn ops(&self) -> &[Op] {
        match &self.kind {
            Kind::Chain(_, ops, _) => ops,
            Kind::Unary(op, _) => std::slice::from_ref(op),
            _ => &[],
        }
    }

    /// How tight what it is holds together.
    fn level(&self) -> Level {
        match &self.kind {
            Kind::Chain(l, ..) => *l,
            Kind::Unary(op, _) if matches!(op.text.as_str(), "+" | "-") => Level::Adding,
            Kind::Unary(..) => Level::Misc,
            _ => Level::Primary,
        }
    }

    /// From this one down to the innermost with the character `ch` in it. A
    /// blank between an operand and an operator is the operand's.
    pub fn down_to(&self, mut ch: usize) -> Vec<&Expr> {
        let mut out = vec![self];
        loop {
            let e = out[out.len() - 1];
            if let Kind::Chain(_, ops, args) = &e.kind {
                for (i, o) in ops.iter().enumerate() {
                    if ch >= args[i].b && ch < o.a && args[i].b > args[i].a {
                        ch = args[i].b - 1;
                    } else if ch >= o.b && ch < args[i + 1].a {
                        ch = args[i + 1].a;
                    }
                }
            }
            match e.args().into_iter().find(|x| x.a <= ch && (ch < x.b || (x.a == x.b && ch == x.a))) {
                Some(x) => out.push(x),
                None => return out,
            }
        }
    }

    /// The operator the character is on (a blank next to it is not).
    fn op_at(&self, ch: usize) -> Option<&Op> {
        self.down_to(ch).into_iter().rev().find_map(|e| e.ops().iter().find(|o| (o.a..o.b).contains(&ch)))
    }

    fn walk<'a>(&'a self, f: &mut impl FnMut(&'a Expr)) {
        f(self);
        for x in self.args() {
            x.walk(f);
        }
    }

    /// Does it calculate anything?
    pub fn has_ops(&self) -> bool {
        let mut any = false;
        self.walk(&mut |e| any |= !e.ops().is_empty());
        any
    }
}

/// One line of a text that goes over several (`a &⏎b`): the characters
/// `a..b` without the blanks around them, `from` right after the break, and
/// how far in it stands: columns from where the text starts, or (`hang`) from
/// where its statement does.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Part {
    pub from: usize,
    pub a: usize,
    pub b: usize,
    pub indent: usize,
    pub hang: bool,
}

impl Part {
    /// Its column, for a text that starts at `text` in a statement that
    /// starts at `statement`.
    pub fn column(&self, text: usize, statement: usize) -> usize {
        self.indent + if self.hang { statement } else { text }
    }
}

/// The lines of a text: each starts under the first, or inside the
/// parenthesis it is in. What is on the lines after a `(` that ends its line
/// is a step in from the line with it, the `)` under that line's start.
pub fn lines(text: &str) -> Vec<Part> {
    lines_in(text, false)
}

/// The same; `below`: on several lines, it starts a step in on a line of its
/// own (the literals of an enumeration).
pub fn lines_in(text: &str, below: bool) -> Vec<Part> {
    if !text.contains('\n') {
        let n = text.chars().count();
        return vec![Part { from: 0, a: 0, b: n, indent: 0, hang: false }];
    }
    let c: Vec<char> = text.chars().collect();
    let blank = |i: &usize| c[*i].is_whitespace();
    // the open parentheses: where what is in them starts, and where a `)`
    // that starts a line goes
    type At = (bool, usize);
    let mut open: Vec<(At, At)> = Vec::new();
    let mut out: Vec<Part> = Vec::new();
    let mut from = 0;
    loop {
        let end = (from..c.len()).find(|&i| c[i] == '\n').unwrap_or(c.len());
        let a = (from..end).find(|i| !blank(i)).unwrap_or(end);
        let b = (a..end).rev().find(|i| !blank(i)).map_or(a, |i| i + 1);
        let (hang, indent) = match open.last() {
            Some(&(_, paren)) if c.get(a) == Some(&')') => paren,
            Some(&(inside, _)) => inside,
            None => (below, if below { STEP } else { 0 }),
        };
        let mut i = a;
        while i < b {
            match c[i] {
                '"' => i = (i + 1..b).find(|&j| c[j] == '"').unwrap_or(b),
                '\'' if i + 2 < b && c[i + 2] == '\'' && (i == 0 || !(c[i - 1].is_alphanumeric() || c[i - 1] == '_' || c[i - 1] == ')')) => i += 2,
                '(' => {
                    let col = indent + i - a;
                    // nothing after it on its line: a step in from that line
                    let inside = (i + 1..b).find(|j| !blank(j));
                    open.push(match inside {
                        Some(j) => ((hang, indent + j - a), (hang, col)),
                        None if out.is_empty() && !below => ((true, STEP), (true, 0)),
                        None => ((hang, indent + STEP), (hang, indent)),
                    });
                }
                ')' => {
                    open.pop();
                }
                _ => {}
            }
            i += 1;
        }
        out.push(Part { from, a, b, indent, hang });
        if end == c.len() {
            return out;
        }
        from = end + 1;
    }
}

/// How far in what is on lines of its own stands.
const STEP: usize = crate::compile::INDENT.len();

/// The columns the longest line takes.
pub fn longest(text: &str) -> usize {
    lines(text).iter().map(|l| l.indent + l.b - l.a).max().unwrap_or(0)
}

/// The text on one line: `(⏎a,⏎b⏎)` is `(a, b)`, and the `=>` that stood under
/// each other have one blank before them.
pub fn joined(text: &str) -> String {
    if !text.contains('\n') {
        return text.trim().to_string();
    }
    let mut out = String::new();
    for l in text.split('\n').map(str::trim).filter(|l| !l.is_empty()) {
        if !out.is_empty() && !out.ends_with('(') && !l.starts_with(')') {
            out.push(' ');
        }
        let mut string = false;
        for c in l.chars() {
            string ^= c == '"';
            if string || c != ' ' || !out.ends_with(' ') {
                out.push(c);
            }
        }
    }
    out
}

/// A line can end at `ch`: an operator is just before it or just after it, or
/// a `,` or a `(` before it, or the text ends there with a parenthesis still
/// open. The text broken there, and where the new line starts.
pub fn break_at(text: &str, ch: usize) -> Option<(String, usize)> {
    let c: Vec<char> = text.chars().collect();
    let blank = |a: usize, b: usize| a <= b && c[a..b].iter().all(|c| c.is_whitespace());
    let mut here = false;
    parse(text).walk(&mut |x| here |= x.ops().iter().any(|o| blank(o.b, ch) || blank(ch, o.a)));
    let before: String = c[..ch.min(c.len())].iter().collect();
    let after: String = c[ch.min(c.len())..].iter().collect();
    let t = tokens(&before.chars().collect::<Vec<_>>());
    let last = |s: &str| t.last().is_some_and(|t| t.k == K::Sym && t.s == s);
    let of = |s: &str| t.iter().filter(|t| t.k == K::Sym && t.s == s).count();
    let opens = last("(");
    let unfinished = after.trim().is_empty() && of("(") > of(")");
    if before.trim().is_empty() || !(here || opens || last(",") || unfinished) {
        return None;
    }
    let new = format!("{}\n", before.trim_end());
    let at = new.chars().count();
    // `(` and its `)`: that one on a line of its own too
    let after = after.trim_start();
    let gap = if opens && after.starts_with(')') { "\n" } else { "" };
    Some((new + gap + after, at))
}

/// Each operand of the (outermost) operation on a line of its own, the
/// operators at the ends of the lines.
pub fn spread(text: &str) -> Option<String> {
    let text = joined(text);
    let e = parse(&text);
    let mut x = &e;
    while let Kind::Group(y) = &x.kind {
        x = y;
    }
    let c: Vec<char> = text.chars().collect();
    let mut out = String::new();
    let mut from = 0;
    for o in x.ops() {
        out.extend(&c[from..o.b]);
        out.push('\n');
        from = (o.b..c.len()).find(|&i| !c[i].is_whitespace()).unwrap_or(c.len());
    }
    out.extend(&c[from..]);
    (from > 0).then_some(out)
}

/// An aggregate (`(a => x, b => y)`) with each element on a line of its own.
pub fn listed(text: &str) -> Option<String> {
    let text = joined(text);
    let c: Vec<char> = text.chars().collect();
    let t = tokens(&c);
    if t.first()?.s != "(" || t.last()?.s != ")" {
        return None;
    }
    let mut out = String::from("(\n");
    let (mut depth, mut from, mut n) = (0, t[0].b, 1);
    for (i, x) in t.iter().enumerate() {
        match x.s.as_str() {
            "(" => depth += 1,
            ")" => depth -= 1,
            "," if depth == 1 => {
                out.push_str(c[from..x.b].iter().collect::<String>().trim());
                out.push('\n');
                (from, n) = (x.b, n + 1);
            }
            _ => {}
        }
        // `(a) & (b)`
        if depth == 0 && i + 1 < t.len() {
            return None;
        }
    }
    out.push_str(c[from..t.last()?.a].iter().collect::<String>().trim());
    out.push_str("\n)");
    (n > 1).then_some(out)
}

/// Where the operands start that the cursor stops at: those of operators, and
/// what calls and aggregates are given.
pub fn stops(e: &Expr) -> Vec<usize> {
    let mut out = Vec::new();
    e.walk(&mut |x| {
        if !matches!(x.kind, Kind::Chain(..) | Kind::Group(_) | Kind::Unary(..)) {
            out.push(x.a);
        }
    });
    out.sort_unstable();
    out.dedup();
    out
}

/// The operand at `ch`, `up` levels out: the innermost expression there.
/// On an operator: its whole operation. `with`: also the operator that goes
/// when it is taken out (`b` of `a & b & c`: ` & b`, `a` of `a & b`: `a & `).
pub fn operand(e: &Expr, ch: usize, up: usize, with: bool) -> Option<(usize, usize)> {
    let mut at = e.down_to(ch);
    // what is in a parenthesis is the parenthesis's: no level of its own
    for _ in 0..up {
        if at.len() > 1 {
            at.pop();
            while at.len() > 1 && matches!(at[at.len() - 2].kind, Kind::Group(_)) {
                at.pop();
            }
        }
    }
    let x = at.pop()?;
    if !with {
        return Some((x.a, x.b));
    }
    // `(b)` goes with its parentheses
    let mut x = x;
    while let Some(Kind::Group(_)) = at.last().map(|p| &p.kind) {
        x = at.pop()?;
    }
    match at.last().map(|p| &p.kind) {
        Some(Kind::Chain(_, _, args)) => {
            let i = args.iter().position(|y| std::ptr::eq(y, x))?;
            Some(if i > 0 { (args[i - 1].b, x.b) } else { (x.a, args[1].a) })
        }
        Some(Kind::Unary(op, _)) => Some((op.a, x.b)),
        _ => Some((x.a, x.b)),
    }
}

fn replaced(text: &str, a: usize, b: usize, with: &str) -> String {
    let c: Vec<char> = text.chars().collect();
    c[..a].iter().chain(with.chars().collect::<Vec<_>>().iter()).chain(c[b.min(c.len())..].iter()).collect()
}

/// The next (`d` < 0: the previous) operator of its family in place of the
/// one at `ch`; without `ch`, of the only one there is.
pub fn cycle(text: &str, ch: Option<usize>, d: isize) -> Option<(String, usize)> {
    let e = parse(text);
    let op = match ch {
        Some(ch) => e.op_at(ch)?,
        None => {
            let mut all = Vec::new();
            e.walk(&mut |x| all.extend(x.ops()));
            (all.len() == 1).then(|| all[0])?
        }
    };
    let (_, family) = FAMILIES.iter().find(|(_, f)| f.contains(&op.text.as_str()))?;
    let i = family.iter().position(|f| *f == op.text)? as isize;
    let next = family[(i + d).rem_euclid(family.len() as isize) as usize];
    if next == op.text {
        return None;
    }
    let was: String = text.chars().skip(op.a).take(op.b - op.a).collect();
    let next = if was.chars().any(|c| c.is_ascii_uppercase()) { next.to_uppercase() } else { next.to_string() };
    Some((replaced(text, op.a, op.b, &next), op.a))
}

/// The number at `ch`, `d` more: `7`, `x"0F"`, `"0011"`, `'0'`, `true`.
/// A literal keeps its length (it starts again from 0).
pub fn step(text: &str, ch: usize, d: i64) -> Option<(String, usize)> {
    let c: Vec<char> = text.chars().collect();
    let t = tokens(&c).into_iter().find(|t| (t.a..t.b).contains(&ch))?;
    let was: String = c[t.a..t.b].iter().collect();
    let next = match (t.k, was.as_str()) {
        (K::Num, w) if w.chars().all(|c| c.is_ascii_digit()) => (w.parse::<i64>().ok()?.checked_add(d)?).max(0).to_string(),
        (K::Text, "'0'") => "'1'".into(),
        (K::Text, "'1'") => "'0'".into(),
        (K::Text, w) => {
            let (pre, digits) = w.split_once('"')?;
            let digits = digits.strip_suffix('"')?;
            let (radix, bits) = match pre.to_ascii_lowercase().as_str() {
                "" | "b" | "ub" | "sb" => (2, 1),
                "x" | "ux" | "sx" => (16, 4),
                "o" | "uo" | "so" => (8, 3),
                _ => return None,
            };
            let n = digits.len();
            if n == 0 || n * bits > 120 {
                return None;
            }
            let v = i128::from_str_radix(digits, radix).ok().filter(|_| digits.chars().all(|c| c.is_digit(radix)))?;
            let v = (v + i128::from(d)).rem_euclid(1 << (n * bits));
            let s = match radix {
                2 => format!("{v:0n$b}"),
                8 => format!("{v:0n$o}"),
                _ if digits.chars().any(|c| c.is_ascii_lowercase()) => format!("{v:0n$x}"),
                _ => format!("{v:0n$X}"),
            };
            format!("{pre}\"{s}\"")
        }
        (K::Word, w) if w.eq_ignore_ascii_case("true") => "false".into(),
        (K::Word, w) if w.eq_ignore_ascii_case("false") => "true".into(),
        _ => return None,
    };
    Some((replaced(text, t.a, t.b, &next), t.a))
}

/// The operand at `ch` (None: all of it) made one of an operation: `op` and
/// a place for the other operand after it, in parentheses where the operators
/// around it ask for them. The new text, and where that place is.
pub fn operate(text: &str, ch: Option<usize>, op: &str) -> Option<(String, usize)> {
    let e = parse(text);
    let mut at = ch.map_or(vec![&e], |ch| e.down_to(ch));
    let x = at.pop().filter(|x| x.kind != Kind::Hole)?;
    let level = level_of(op)?;
    let same = |l: Level, ops: &[Op]| l == level && (level == Level::Adding || level == Level::Multiplying || (level == Level::Logical && ops.iter().all(|o| o.text == op) && !matches!(op, "nand" | "nor")));
    // `a & b` with one more at its end, `a and b` in an `or`
    let (left_ok, joins) = match &x.kind {
        Kind::Chain(l, ops, _) => (*l > level || same(*l, ops), true),
        _ => (x.level() > level || (x.level() == Level::Adding && level == Level::Adding), false),
    };
    let around = match at.last().map(|p| &p.kind) {
        // one of the same kind: the new one goes in after it
        Some(Kind::Chain(l, ops, _)) if !joins && same(*l, ops) => false,
        Some(Kind::Chain(l, ..)) => level <= *l,
        Some(Kind::Unary(..)) => true,
        _ => false,
    };
    let was: String = text.chars().skip(x.a).take(x.b - x.a).collect();
    // one more of an operation with its operands on lines of their own
    let chain = match at.last().map(|p| (&p.kind, *p)) {
        _ if joins && left_ok => Some(x),
        Some((Kind::Chain(l, ops, _), p)) if !around && same(*l, ops) => Some(p),
        _ => None,
    };
    let broken = |a: usize, b: usize| text.chars().skip(a).take(b.saturating_sub(a)).any(|c| c == '\n');
    let (before, after) = match chain.map(|x| &x.kind) {
        Some(Kind::Chain(_, ops, args)) if ops.iter().zip(&args[1..]).any(|(o, y)| broken(o.b, y.a)) => (" ", "\n"),
        Some(Kind::Chain(_, ops, args)) if ops.iter().zip(args).any(|(o, y)| broken(y.b, o.a)) => ("\n", " "),
        _ => (" ", " "),
    };
    let left = if left_ok { was } else { format!("({was})") };
    let open = if around { "(" } else { "" };
    let new = format!("{open}{left}{before}{op}{after}");
    let hole = x.a + new.chars().count();
    let new = if around { format!("{new})") } else { new };
    Some((replaced(text, x.a, x.b, &new), hole))
}

/// The two operands of the operator at `ch` (else of the operand's own
/// operator) in each other's place: `a & b` -> `b & a`. A comparison turns
/// round with them.
pub fn swap(text: &str, ch: usize) -> Option<(String, usize)> {
    let e = parse(text);
    let at = e.down_to(ch);
    let (ops, args, i) = at.iter().rev().find_map(|x| {
        let Kind::Chain(_, ops, args) = &x.kind else { return None };
        let i = ops.iter().position(|o| (o.a..=o.b).contains(&ch)).or_else(|| args.iter().position(|y| y.a <= ch && ch <= y.b).map(|k| k.min(ops.len() - 1)))?;
        Some((ops, args, i))
    })?;
    let (l, r, op) = (&args[i], &args[i + 1], &ops[i]);
    let get = |a: usize, b: usize| text.chars().skip(a).take(b - a).collect::<String>();
    let turned = match op.text.as_str() {
        "<" => ">".to_string(),
        ">" => "<".to_string(),
        "<=" => ">=".to_string(),
        ">=" => "<=".to_string(),
        // not the same the other way round
        "-" | "/" | "mod" | "rem" | "**" | "sll" | "srl" | "sla" | "sra" | "rol" | "ror" => return None,
        _ => get(op.a, op.b),
    };
    if (i > 0 && matches!(ops[i - 1].text.as_str(), "-" | "/" | "mod" | "rem")) || l.kind == Kind::Hole || r.kind == Kind::Hole {
        return None;
    }
    let new = format!("{}{}{turned}{}{}", get(r.a, r.b), get(l.b, op.a), get(op.b, r.a), get(l.a, l.b));
    Some((replaced(text, l.a, r.b, &new), l.a))
}

/// The condition the other way round: `a = b` -> `a /= b`, `not x` -> `x`,
/// `a and b` -> `not (a and b)`.
pub fn negate(text: &str) -> Option<String> {
    let text = text.trim();
    let e = parse(text);
    if (e.a, e.b) != (0, text.chars().count()) || matches!(e.kind, Kind::Hole) {
        return None;
    }
    Some(match &e.kind {
        Kind::Chain(Level::Relation, ops, _) if ops.len() == 1 => {
            let other = match ops[0].text.as_str() {
                "=" => "/=",
                "/=" => "=",
                "<" => ">=",
                "<=" => ">",
                ">" => "<=",
                ">=" => "<",
                _ => return Some(format!("not ({text})")),
            };
            replaced(text, ops[0].a, ops[0].b, other)
        }
        Kind::Unary(op, x) if op.text == "not" => {
            let x = if let Kind::Group(y) = &x.kind { y } else { x };
            text.chars().skip(x.a).take(x.b - x.a).collect()
        }
        _ if e.level() == Level::Primary => format!("not {text}"),
        _ => format!("not ({text})"),
    })
}

/// What VHDL does not take without parentheses: `a and b or c`, `a nand b
/// nand c`. Where, and what to say.
pub fn unclear(e: &Expr) -> Option<(usize, usize, String)> {
    let mut out = None;
    e.walk(&mut |x| {
        let Kind::Chain(Level::Logical, ops, _) = &x.kind else { return };
        if out.is_some() || ops.len() < 2 {
            return;
        }
        let other = ops.iter().find(|o| o.text != ops[0].text);
        let msg = match other {
            Some(o) => format!("`{}` and `{}` side by side need parentheses (␣ca)", ops[0].text, o.text),
            None if matches!(ops[0].text.as_str(), "nand" | "nor") => format!("more than one `{}` needs parentheses (␣ca)", ops[0].text),
            None => return,
        };
        out = Some((x.a, x.b, msg));
    });
    out
}

/// The parentheses that `unclear` misses: around the `and`s first, as most
/// other languages read it.
pub fn clear(text: &str) -> Option<String> {
    let mut text = text.to_string();
    let mut changed = false;
    // (one pair or one kind of operator at a time)
    for _ in 0..16 {
        let e = parse(&text);
        if unclear(&e).is_none() {
            break;
        }
        let mut runs: Vec<(usize, usize)> = Vec::new();
        e.walk(&mut |x| {
            let Kind::Chain(Level::Logical, ops, args) = &x.kind else { return };
            let mixed = ops.iter().any(|o| o.text != ops[0].text);
            if !runs.is_empty() || ops.len() < 2 || (!mixed && !matches!(ops[0].text.as_str(), "nand" | "nor")) {
                return;
            }
            if !mixed {
                return runs.push((args[0].a, args[1].b));
            }
            let of = ops.iter().find(|o| o.text == "and").unwrap_or(&ops[0]).text.as_str();
            let mut i = 0;
            while i < ops.len() {
                let n = ops[i..].iter().take_while(|o| o.text == of).count();
                if n > 0 {
                    runs.push((args[i].a, args[i + n].b));
                }
                i += n.max(1);
            }
        });
        if runs.is_empty() {
            return None;
        }
        for (a, b) in runs.into_iter().rev() {
            let inner: String = text.chars().skip(a).take(b - a).collect();
            text = replaced(&text, a, b, &format!("({inner})"));
        }
        changed = true;
    }
    (changed && unclear(&parse(&text)).is_none()).then_some(text)
}

/// What an operator does, for its colour.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Does {
    Logic,
    Compare,
    Calculate,
    Join,
}

impl Op {
    fn does(&self) -> Does {
        match level_of(&self.text) {
            _ if self.text == "&" => Does::Join,
            Some(Level::Relation) => Does::Compare,
            Some(Level::Logical) => Does::Logic,
            None if matches!(self.text.as_str(), "not" | "??") => Does::Logic,
            _ => Does::Calculate,
        }
    }
}

/// How a part of the text is drawn.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Paint {
    /// an operand, in so many parentheses
    Operand(usize),
    /// an operator with the blanks around it
    Operator(Does),
}

/// The text in parts, for drawing: every character is in one.
pub fn paint(text: &str) -> Vec<(usize, usize, Paint)> {
    let c: Vec<char> = text.chars().collect();
    let mut of: Vec<Paint> = vec![Paint::Operand(0); c.len()];
    fn go(e: &Expr, depth: usize, c: &[char], of: &mut [Paint]) {
        for op in e.ops() {
            let blank = |i: &usize| c[*i].is_whitespace();
            let before = if matches!(e.kind, Kind::Chain(..)) { (0..op.a).rev().take_while(blank).count() } else { 0 };
            let after = (op.b..c.len()).take_while(blank).count();
            of[op.a - before..op.b + after].fill(Paint::Operator(op.does()));
        }
        let inner = if let Kind::Group(_) = e.kind {
            of[e.a..e.b].fill(Paint::Operand(depth + 1));
            depth + 1
        } else {
            depth
        };
        for x in e.args() {
            go(x, inner, c, of);
        }
    }
    go(&parse(text), 0, &c, &mut of);
    let mut out: Vec<(usize, usize, Paint)> = Vec::new();
    for (i, p) in of.into_iter().enumerate() {
        match out.last_mut() {
            Some((_, b, q)) if *q == p => *b = i + 1,
            _ => out.push((i, i + 1, p)),
        }
    }
    out
}
