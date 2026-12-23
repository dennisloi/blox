//! The token scanner: reads a file that does not parse (half typed), where
//! [`super::tree`] gives up. It looks for declarations, instances, generates
//! and assignments and steps over the rest.

use super::{Arch, Assign, Entity, FileIndex, Gen, GenKind, Generic, Inst, Names, Package, Proc, Shape, Sig};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

// ------------------------------------------------------------- tokenizer

#[derive(Clone, Debug, PartialEq)]
pub(super) enum T {
    /// lower case
    Id(String),
    Num(String),
    /// a string or character literal, with its quotes
    Str(String),
    P(&'static str),
}

pub(super) struct Tok {
    pub t: T,
    pub line: u32,
    /// where it starts (in chars)
    pub pos: usize,
}

/// Words a character literal can follow (after another name, `'` is an
/// attribute or a qualified expression).
const BEFORE_CHAR: &[&str] = &["when", "is", "and", "or", "xor", "nand", "nor", "xnor", "not", "return", "else", "then", "if", "elsif", "select", "until", "to", "downto", "report", "case", "force"];

/// The tokens, and the identifiers not written in lower case as first written.
pub(super) fn tokenize(src: &str) -> (Vec<Tok>, HashMap<String, String>) {
    const PUNCT: &[&str] = &["<=", "=>", ":=", "/=", ">=", "**", "(", ")", ";", ":", ",", ".", "+", "-", "*", "/", "&", "'", "=", "<", ">", "|", "[", "]"];
    let cs: Vec<char> = src.chars().collect();
    let mut out = Vec::new();
    let mut spelling: HashMap<String, String> = HashMap::new();
    let (mut i, mut line) = (0, 0u32);
    let mut after_name = false;
    while i < cs.len() {
        let c = cs[i];
        if c == '\n' {
            line += 1;
            i += 1;
            continue;
        }
        if c.is_whitespace() {
            i += 1;
            continue;
        }
        if c == '-' && cs.get(i + 1) == Some(&'-') {
            while i < cs.len() && cs[i] != '\n' {
                i += 1;
            }
            continue;
        }
        if c == '/' && cs.get(i + 1) == Some(&'*') {
            i += 2;
            while i < cs.len() && !(cs[i] == '*' && cs.get(i + 1) == Some(&'/')) {
                line += (cs[i] == '\n') as u32;
                i += 1;
            }
            i += 2;
            continue;
        }
        if c == '"' {
            let st = i;
            i += 1;
            while i < cs.len() && cs[i] != '"' && cs[i] != '\n' {
                i += 1;
            }
            i = (i + 1).min(cs.len());
            out.push(Tok { t: T::Str(cs[st..i].iter().filter(|c| **c != '\n').collect()), line, pos: st });
            after_name = false;
            continue;
        }
        // character literal 'x' (not an attribute tick after a name)
        if c == '\'' && !after_name && cs.get(i + 2) == Some(&'\'') {
            out.push(Tok { t: T::Str(cs[i..i + 3].iter().collect()), line, pos: i });
            i += 3;
            continue;
        }
        if c.is_alphabetic() || c == '\\' {
            let st = i;
            if c == '\\' {
                // \an extended identifier\
                i += 1;
                while i < cs.len() && cs[i] != '\\' && cs[i] != '\n' {
                    i += 1;
                }
                i = (i + 1).min(cs.len());
            } else {
                while i < cs.len() && (cs[i].is_alphanumeric() || cs[i] == '_') {
                    i += 1;
                }
            }
            let raw: String = cs[st..i].iter().collect();
            let w = raw.to_ascii_lowercase();
            after_name = !BEFORE_CHAR.contains(&w.as_str());
            if raw != w {
                spelling.entry(w.clone()).or_insert(raw);
            }
            out.push(Tok { t: T::Id(w), line, pos: st });
            continue;
        }
        if c.is_ascii_digit() {
            let st = i;
            while i < cs.len() && (cs[i].is_alphanumeric() || cs[i] == '_' || cs[i] == '.' || cs[i] == '#') {
                i += 1;
            }
            out.push(Tok { t: T::Num(cs[st..i].iter().collect()), line, pos: st });
            after_name = false;
            continue;
        }
        if let Some(p) = PUNCT.iter().find(|p| cs[i..].iter().zip(p.chars()).filter(|(a, b)| **a == *b).count() == p.len()) {
            out.push(Tok { t: T::P(p), line, pos: i });
            i += p.len();
            after_name = *p == ")";
            continue;
        }
        i += 1;
    }
    (out, spelling)
}

pub(super) fn tokenize_plain(src: &str) -> Vec<T> {
    tokenize(src).0.into_iter().map(|t| t.t).collect()
}

/// Tokens as text: a space only where two words meet.
pub(super) fn join<'a>(toks: impl Iterator<Item = &'a T>) -> String {
    let word = |c: char| c.is_alphanumeric() || c == '_';
    let mut s = String::new();
    for t in toks {
        let w = match t {
            T::Id(x) | T::Num(x) | T::Str(x) => x.as_str(),
            T::P(p) => p,
        };
        if s.ends_with(word) && w.starts_with(word) {
            s.push(' ');
        }
        s.push_str(w);
    }
    s
}

// ---------------------------------------------------------------- parser

struct P<'a> {
    t: &'a [Tok],
    i: usize,
    file: PathBuf,
}

/// Something of an interface list or an object declaration.
struct Item {
    names: Vec<(String, u32)>,
    dir: String,
    ty: String,
    default: Option<String>,
}

/// A generate or a block around the statement being read.
struct Open {
    gen: usize,
    /// a case-generate: the expression, and whether a `when` came yet
    case: Option<(String, bool)>,
}

fn scope(open: &[Open]) -> Vec<usize> {
    open.iter().map(|o| o.gen).collect()
}

/// What a declarative part holds.
#[derive(Default)]
pub(super) struct Decls {
    pub names: Names,
    pub signals: Vec<Sig>,
    pub comps: Vec<Entity>,
}

/// `port (formal => …)`: the name of the port, out of an index, a slice or a
/// conversion around it.
pub(super) fn formal_name(words: &[&str]) -> Option<String> {
    let conv = |w: &str| matches!(w, "std_logic_vector" | "std_ulogic_vector" | "unsigned" | "signed" | "bit_vector" | "std_logic" | "std_ulogic") || w.starts_with("to_");
    words.iter().find(|w| !conv(w)).or(words.first()).map(|w| w.to_string())
}

impl P<'_> {
    fn at(&self, k: usize) -> Option<&T> {
        self.t.get(k).map(|t| &t.t)
    }
    fn peek(&self, k: usize) -> Option<&T> {
        self.at(self.i + k)
    }
    fn id_at(&self, k: usize) -> Option<&str> {
        match self.at(k) {
            Some(T::Id(s)) => Some(s),
            _ => None,
        }
    }
    fn id(&self, k: usize) -> Option<&str> {
        self.id_at(self.i + k)
    }
    fn is_at(&self, k: usize, p: &str) -> bool {
        matches!(self.at(k), Some(T::P(x)) if *x == p)
    }
    fn is(&self, k: usize, p: &str) -> bool {
        self.is_at(self.i + k, p)
    }
    fn kw(&self, k: usize, w: &str) -> bool {
        self.id(k) == Some(w)
    }
    fn line(&self) -> u32 {
        self.t.get(self.i).map(|t| t.line).unwrap_or(0)
    }
    /// Text of tokens [a, b) (for types and default values).
    fn text(&self, a: usize, b: usize) -> String {
        let b = b.min(self.t.len());
        join(self.t[a.min(b)..b].iter().map(|t| &t.t))
    }
    /// The first token from `k` that is one of `ps`, outside parentheses
    /// (a `)` too many ends it).
    fn find(&self, mut k: usize, ps: &[&str]) -> usize {
        let mut d = 0;
        while let Some(t) = self.at(k) {
            match t {
                T::P(p) if d == 0 && ps.contains(p) => return k,
                T::P("(") => d += 1,
                T::P(")") => {
                    d -= 1;
                    if d < 0 {
                        return k;
                    }
                }
                _ => {}
            }
            k += 1;
        }
        k
    }
    /// Past the `;` that ends what starts here.
    fn skip(&mut self) {
        self.i = self.find(self.i, &[";"]) + 1;
    }

    /// `( a, b : in std_logic; c : out t := x )` -> declarations.
    fn interface_list(&mut self) -> Vec<Item> {
        let mut out = Vec::new();
        if !self.is(0, "(") {
            return out;
        }
        self.i += 1;
        loop {
            let en = self.find(self.i, &[";"]);
            out.extend(self.item(self.i, en));
            self.i = en + 1;
            if !self.is_at(en, ";") {
                return out;
            }
        }
    }

    fn item(&self, st: usize, en: usize) -> Option<Item> {
        let colon = (st..en).find(|&k| self.is_at(k, ":"))?;
        let names = (st..colon).filter_map(|k| self.id_at(k).map(|n| (n, self.t[k].line))).filter(|(n, _)| !matches!(*n, "signal" | "constant" | "variable" | "shared")).map(|(n, l)| (n.to_string(), l)).collect();
        let mut k = colon + 1;
        let mut dir = String::new();
        if let Some(m @ ("in" | "out" | "inout" | "buffer" | "linkage")) = self.id_at(k) {
            dir = m.to_string();
            k += 1;
        }
        let def = (k..en).find(|&j| self.is_at(j, ":="));
        Some(Item { names, dir, ty: self.text(k, def.unwrap_or(en)), default: def.map(|d| self.text(d + 1, en)) })
    }

    fn object(&self, st: usize, en: usize, scope: &[usize], out: &mut Decls) {
        let is_const = self.id_at(st) == Some("constant");
        let Some(it) = self.item(st + 1, en) else { return };
        for (name, line) in it.names {
            if is_const {
                out.names.constant(&name, &it.ty, it.default.as_deref().unwrap_or(""));
            } else {
                out.names.objects.insert(name.clone(), it.ty.clone());
                out.signals.push(Sig { name, dir: String::new(), ty: it.ty.clone(), shape: Shape::Unknown, line, scope: scope.to_vec() });
            }
        }
    }

    /// Declarations up to `begin` (or `end`): signals, constants, types,
    /// components.
    fn declarations(&mut self, scope: &[usize], out: &mut Decls) {
        while let Some(t) = self.peek(0) {
            let T::Id(w) = t else {
                self.i += 1;
                continue;
            };
            match w.as_str() {
                "begin" | "end" => return,
                "type" | "subtype" if self.id(1).is_some() && self.kw(2, "is") => {
                    let name = self.id(1).unwrap_or("").to_string();
                    let st = self.i + 3;
                    // a record holds `;`: to `end record`; a protected type to `end protected`
                    let closer = self.id_at(st).filter(|w| matches!(*w, "record" | "protected")).map(String::from);
                    let en = match &closer {
                        Some(c) => (st..self.t.len()).find(|&k| self.id_at(k) == Some("end") && self.id_at(k + 1) == Some(c)).map_or(self.t.len(), |k| k + 2),
                        None => self.find(st, &[";"]),
                    };
                    if closer.as_deref() != Some("protected") {
                        out.names.types.insert(name, self.text(st, en));
                    }
                    self.i = en;
                    self.skip();
                }
                "signal" | "constant" => {
                    let en = self.find(self.i, &[";"]);
                    self.object(self.i, en, scope, out);
                    self.i = en + 1;
                }
                "component" => {
                    let mut e = Entity::new(self.id(1).unwrap_or(""), &self.file, self.line());
                    e.component = true;
                    self.i += 2;
                    self.unit_header(&mut e);
                    // to `end component;`
                    while self.peek(0).is_some() && !(self.kw(0, "end")) {
                        self.i += 1;
                    }
                    self.skip();
                    out.comps.push(e);
                }
                "pure" | "impure" => self.i += 1,
                "function" | "procedure" => self.subprogram(),
                _ => self.skip(),
            }
        }
    }

    /// A subprogram: its declaration to the `;`, its body to the `end` that
    /// closes it.
    fn subprogram(&mut self) {
        self.i += 1;
        let mut d = 0;
        while let Some(t) = self.peek(0) {
            match t {
                T::P("(") => d += 1,
                T::P(")") => d -= 1,
                T::P(";") if d <= 0 => {
                    self.i += 1;
                    return;
                }
                T::Id(w) if w == "is" && d <= 0 => break,
                _ => {}
            }
            self.i += 1;
        }
        if self.kw(1, "new") {
            return self.skip();
        }
        self.i += 1;
        let mut open = 1;
        while let Some(t) = self.peek(0) {
            if let T::Id(w) = t {
                match w.as_str() {
                    "end" => {
                        open -= 1;
                        if open == 0 {
                            return self.skip();
                        }
                        // `end if`
                        self.i += 1;
                    }
                    "if" | "case" | "loop" | "record" => open += 1,
                    "function" | "procedure" => {
                        self.subprogram();
                        continue;
                    }
                    _ => {}
                }
            }
            self.i += 1;
        }
    }

    /// `generic ( ... ); port ( ... );` of an entity or component.
    fn unit_header(&mut self, e: &mut Entity) {
        if self.kw(0, "is") {
            self.i += 1;
        }
        for _ in 0..2 {
            for (word, generic) in [("generic", true), ("port", false)] {
                if !(self.kw(0, word) && self.is(1, "(")) {
                    continue;
                }
                self.i += 1;
                for it in self.interface_list() {
                    for (name, line) in it.names {
                        if generic {
                            e.generics.push(Generic { name, ty: it.ty.clone(), default: it.default.clone() });
                        } else {
                            let dir = if it.dir.is_empty() { "in".to_string() } else { it.dir.clone() };
                            e.ports.push(Sig { name, dir, ty: it.ty.clone(), shape: Shape::Unknown, line, scope: vec![] });
                        }
                    }
                }
                if self.is(0, ";") {
                    self.i += 1;
                }
            }
        }
    }

    /// `<=` at token `self.i`: an assignment if the statement starts with its
    /// target (not `if a <= b`).
    fn assignment(&self, mut st: usize) -> Option<(Vec<String>, String)> {
        // `label :` before the target
        if self.id_at(st).is_some() && self.is_at(st + 1, ":") {
            st += 2;
        }
        let mut before = String::new();
        match self.at(st)? {
            T::P("(") => {}
            // `with s select x <=`: the target follows `select`
            T::Id(w) if w == "with" => {
                let sel = (st..self.i).find(|&j| self.id_at(j) == Some("select"))?;
                before = self.text(st + 1, sel) + ",";
                st = sel + 1;
            }
            T::Id(w) if !matches!(w.as_str(), "if" | "elsif" | "while" | "when" | "case" | "return" | "assert" | "report" | "wait" | "for" | "until" | "exit" | "next" | "process" | "variable" | "signal" | "constant") => {}
            _ => return None,
        }
        // `f(a <= b)`: inside parentheses it compares
        if self.find(st, &["<="]) != self.i {
            return None;
        }
        Some((targets(&self.text(st, self.i)), before + &self.text(self.i + 1, self.find(self.i + 1, &[";"]))))
    }

    /// `generic map ( … )` / `port map ( … )` of the instance whose header
    /// starts at `from`: `( a => x, b => y(3) )` -> [(Some(a), x), (Some(b), y(3))].
    fn map(&self, what: &str, from: usize) -> Vec<(Option<String>, String)> {
        // before the `;` that ends the instance
        let end = self.find(from, &[";"]);
        let Some(st) = (from..end).find(|&k| self.id_at(k) == Some(what) && self.id_at(k + 1) == Some("map") && self.is_at(k + 2, "(")) else { return vec![] };
        let mut out = Vec::new();
        let mut k = st + 3;
        loop {
            let en = self.find(k, &[","]);
            let arrow = self.find(k, &["=>", ","]);
            if self.is_at(arrow, "=>") {
                let words: Vec<&str> = (k..arrow).filter_map(|j| self.id_at(j)).collect();
                out.push((formal_name(&words), self.text(arrow + 1, en)));
            } else if en > k {
                out.push((None, self.text(k, en)));
            }
            if !self.is_at(en, ",") {
                return out;
            }
            k = en + 1;
        }
    }

    /// The condition of an if-generate, without its alternative label.
    fn condition(&self, mut st: usize, en: usize) -> String {
        if self.id_at(st).is_some() && self.is_at(st + 1, ":") {
            st += 2;
        }
        self.text(st, en)
    }

    /// Statements after `begin`: instances, generates, processes and
    /// assignments, up to the next design unit.
    fn statements(&mut self, a: &mut Arch, d: &mut Decls) {
        let mut open: Vec<Open> = Vec::new();
        let mut stmt = self.i;
        // the process being read: (index, token of its `end process`)
        let mut proc: Option<(usize, usize)> = None;
        while let Some(t) = self.peek(0) {
            if proc.is_some_and(|p| self.i > p.1) {
                proc = None;
            }
            let prev = self.i.checked_sub(1).and_then(|k| self.at(k));
            let after_end = matches!(prev, Some(T::Id(w)) if w == "end");
            // where a statement starts: after `;` `=>` and the keywords that open a body
            let starts = match prev {
                Some(T::P(";" | "=>")) => true,
                Some(T::Id(w)) => matches!(w.as_str(), "begin" | "then" | "else" | "generate" | "loop" | "is" | "block"),
                _ => false,
            };
            if starts {
                stmt = self.i;
            }
            if let T::P("<=") = t {
                if let Some((targets, rhs)) = self.assignment(stmt) {
                    a.assigns.push(Assign { targets, rhs, scope: scope(&open), process: proc.map(|p| p.0) });
                }
            }
            let Some(w) = self.id(0).map(String::from) else {
                self.i += 1;
                continue;
            };
            if proc.is_some() {
                self.i += 1;
                continue;
            }
            match w.as_str() {
                "process" if !after_end => {
                    let label = (self.i >= 2 && self.is_at(self.i - 1, ":")).then(|| self.id_at(self.i - 2)).flatten().map(String::from);
                    let end = (self.i + 1..self.t.len()).find(|&k| self.id_at(k) == Some("end") && matches!(self.id_at(k + 1), Some("process" | "postponed"))).unwrap_or(self.t.len());
                    a.procs.push(Proc { label, line: self.line(), scope: scope(&open), body: self.text(self.i + 1, end) });
                    proc = Some((a.procs.len() - 1, end));
                }
                "end" if matches!(self.id(1), Some("generate" | "block")) => {
                    open.pop();
                }
                // the next design unit
                "library" | "use" | "entity" | "architecture" | "package" | "configuration" | "context" if starts && !after_end => return,
                "signal" | "constant" if starts => {
                    let en = self.find(self.i, &[";"]);
                    self.object(self.i, en, &scope(&open), d);
                    self.i = en;
                }
                "type" | "subtype" | "component" | "function" | "procedure" | "pure" | "impure" | "attribute" if starts => {
                    let mut inner = Decls::default();
                    self.declarations(&scope(&open), &mut inner);
                    d.names.add(&inner.names);
                    d.signals.extend(inner.signals);
                    d.comps.extend(inner.comps);
                    continue;
                }
                // the next branch of an if- or a case-generate
                "elsif" | "else" | "when" if starts || w == "elsif" => {
                    let close = if w == "when" { "=>" } else { "generate" };
                    let end = self.to_word(self.i + 1, close);
                    if let (Some(o), Some(end)) = (open.last_mut(), end) {
                        if let Some(next) = self.branch(&w, end, a, o) {
                            self.i = next;
                        }
                    }
                }
                _ if self.is(1, ":") && starts => {
                    if let Some(next) = self.labelled(w, a, &mut open) {
                        self.i = next;
                        continue;
                    }
                }
                _ => {}
            }
            self.i += 1;
        }
    }

    /// `elsif … generate`, `else generate`, `when … =>`: the generate `o`
    /// goes on with its next branch. Where to go on.
    fn branch(&self, word: &str, end: usize, a: &mut Arch, o: &mut Open) -> Option<usize> {
        let GenKind::If { before, cond } = &a.gens[o.gen].kind else { return None };
        let mut before = before.clone();
        before.extend(cond.clone());
        let cond = match (&o.case, word) {
            (Some((on, _)), "when") => super::choice(on, &self.condition(self.i + 1, end)),
            (None, "elsif") => Some(self.condition(self.i + 1, end)),
            (None, "else") => None,
            _ => return None,
        };
        let kind = GenKind::If { before, cond };
        match &mut o.case {
            Some((_, any @ false)) => {
                *any = true;
                a.gens[o.gen].kind = kind;
            }
            _ => {
                let label = a.gens[o.gen].label.clone();
                a.gens.push(Gen { label, kind });
                o.gen = a.gens.len() - 1;
            }
        }
        Some(end)
    }

    /// The next `word` (or `=>`) before the end of the statement.
    fn to_word(&self, from: usize, word: &str) -> Option<usize> {
        (from..self.t.len()).take_while(|&k| !self.is_at(k, ";") && !matches!(self.id_at(k), Some("loop" | "process" | "then"))).find(|&k| self.id_at(k) == Some(word) || self.is_at(k, word))
    }

    /// `label : …`: an instance, a generate or a block. Where to go on.
    fn labelled(&mut self, label: String, a: &mut Arch, open: &mut Vec<Open>) -> Option<usize> {
        let st = self.i + 2;
        let what = self.id_at(st)?.to_string();
        let mut gen = |kind, case: Option<String>| {
            a.gens.push(Gen { label: label.clone(), kind });
            open.push(Open { gen: a.gens.len() - 1, case: case.map(|c| (c, false)) });
        };
        match what.as_str() {
            "for" => {
                let g = self.to_word(st, "generate")?;
                let var = self.id_at(st + 1).unwrap_or("").to_string();
                gen(GenKind::For { var, range: self.text(st + 3, g) }, None);
                return Some(g + 1);
            }
            "if" => {
                let g = self.to_word(st, "generate")?;
                gen(GenKind::If { before: vec![], cond: Some(self.condition(st + 1, g)) }, None);
                return Some(g + 1);
            }
            "case" => {
                let g = self.to_word(st, "generate")?;
                gen(GenKind::If { before: vec![], cond: None }, Some(self.text(st + 1, g)));
                return Some(g + 1);
            }
            "block" => {
                gen(GenKind::Block, None);
                return Some(st + 1);
            }
            _ => {}
        }
        // [entity | component | configuration] lib.name [(arch)] generic map … port map …
        let keyword = matches!(what.as_str(), "entity" | "component" | "configuration");
        let mut k = st + keyword as usize;
        let mut unit = self.id_at(k)?.to_string();
        while self.is_at(k + 1, ".") {
            unit = self.id_at(k + 2)?.to_string();
            k += 2;
        }
        k += 1;
        let mut arch = None;
        if what == "entity" && self.is_at(k, "(") {
            arch = self.id_at(k + 1).map(String::from);
            k += 3;
        }
        if !keyword && !(matches!(self.id_at(k), Some("generic" | "port")) && self.id_at(k + 1) == Some("map")) {
            return None;
        }
        a.insts.push(Inst { label, unit, arch, scope: scope(open), line: self.line(), generics: self.map("generic", k), ports: self.map("port", k) });
        Some(k)
    }
}

/// `x(3)`, `(a, b)` -> what is assigned.
pub(super) fn targets(t: &str) -> Vec<String> {
    match t.strip_prefix('(').and_then(|t| t.strip_suffix(')')) {
        Some(l) => l.split(',').map(|x| x.trim().to_string()).filter(|x| !x.is_empty()).collect(),
        None => vec![t.to_string()],
    }
}

pub(super) fn read(toks: &[Tok], file: &Path) -> FileIndex {
    let mut p = P { t: toks, i: 0, file: file.to_path_buf() };
    let mut out = FileIndex::default();
    // the `use` clauses of the next unit
    let mut uses: Vec<String> = Vec::new();
    while p.peek(0).is_some() {
        let line = p.line();
        if p.kw(0, "use") && p.is(2, ".") {
            if let (Some(lib), Some(pkg)) = (p.id(1), p.id(3)) {
                super::add_use(&mut uses, lib, pkg);
            }
            p.skip();
        } else if p.kw(0, "entity") && p.id(1).is_some() && p.kw(2, "is") {
            let mut e = Entity::new(p.id(1).unwrap_or(""), file, line);
            e.uses = std::mem::take(&mut uses);
            p.i += 2;
            p.unit_header(&mut e);
            let mut d = Decls::default();
            p.declarations(&[], &mut d);
            e.names = d.names.into();
            out.uses(&e.uses);
            out.entities.push(e);
            // its statement part, if any
            while p.peek(0).is_some() && !p.kw(0, "end") {
                p.i += 1;
            }
            p.skip();
        } else if p.kw(0, "architecture") && p.kw(2, "of") {
            let mut a = Arch::new(p.id(1).unwrap_or(""), p.id(3).unwrap_or(""), file);
            a.uses = std::mem::take(&mut uses);
            let mut d = Decls::default();
            p.i += 5;
            p.declarations(&[], &mut d);
            if p.kw(0, "begin") {
                a.begin_pos = Some(p.t[p.i].pos);
                p.i += 1;
                p.statements(&mut a, &mut d);
            }
            out.arch(a, d);
        } else if p.kw(0, "package") && p.id(1).is_some() {
            let body = p.kw(1, "body");
            let name = p.id(1 + body as usize).unwrap_or("").to_string();
            out.uses(&std::mem::take(&mut uses));
            p.i += 3 + body as usize;
            if p.kw(0, "new") {
                p.skip();
                continue;
            }
            let mut d = Decls::default();
            p.declarations(&[], &mut d);
            p.skip();
            out.package(Package { name, body, names: d.names }, d.comps);
        } else {
            p.i += 1;
        }
    }
    out
}
