//! What is wrong with an expression that vhdl_lang says nothing about, and
//! the synthesis tools only once they build. Widths that do not go together: `q <= a & b`
//! where `q` is longer, an instance's port given a vector of another length, a
//! `when` of a length its `case` never has. And `a and b or c`.

use crate::analysis::{Diag, Sev};
use crate::compile::Compiled;
use crate::design::{conflicts, eval, literals_of, parts_of, truth, width_of, width_of_type, Env, Index, Names, Width};
use crate::expr;
use crate::doc::{Block, Doc, Node, NodeKind};
use crate::template::{Cat, Ctx, FieldKind};

/// What `list` declares, added to `names`.
fn declared(list: &[Node], names: &mut Names) {
    for n in list {
        if let NodeKind::Block(b) = &n.kind {
            if n.tpl().is_some_and(|t| t.cat == Cat::Section) {
                declared(&b.bodies[0], names);
            }
        }
        if let NodeKind::Block(b) = &n.kind {
            if b.tpl == "type" {
                names.types.insert(b.fields[0].trim().to_ascii_lowercase(), format!("({})", expr::joined(b.fields[1].trim())));
            }
        }
        let Some(d) = n.decl().filter(|d| d.object()) else { continue };
        for name in d.name.split(',').map(|x| x.trim().to_ascii_lowercase()) {
            match d.t.id {
                "constant" | "generic" => names.constant(&name, d.ty(), d.value()),
                _ => {
                    names.objects.insert(name, d.ty().to_string());
                }
            }
        }
    }
}

/// What is visible in the bodies of a block: `env` and what the block
/// declares.
pub fn inside(n: &Node, env: &Env) -> Env {
    let (NodeKind::Block(b), Some(t)) = (&n.kind, n.tpl()) else { return env.clone() };
    let mut names = Names::default();
    if matches!(t.id, "for" | "forgen") {
        names.objects.insert(b.fields[1].trim().to_ascii_lowercase(), "integer".into());
    }
    for (l, _) in b.bodies.iter().zip(t.bodies).filter(|(_, d)| matches!(d.ctx, Ctx::Decl | Ctx::Param)) {
        declared(l, &mut names);
    }
    if names.objects.is_empty() && names.values.is_empty() && names.types.is_empty() {
        return env.clone();
    }
    env.with(names)
}

/// The generics and ports of the entity an instance is of, as that instance
/// has them.
fn of_instance(b: &Block, idx: &Index, env: &Env) -> Option<Env> {
    let unit = b.unit();
    idx.entities.get(&unit)?;
    let map: Vec<(String, String)> = b.bodies[0].iter().filter_map(assoc).map(|(f, a)| (f.to_string(), a.to_string())).collect();
    Some(idx.env_of_instance(&unit, &map, env))
}

/// `formal => actual`
fn assoc(n: &Node) -> Option<(&str, &str)> {
    let NodeKind::Block(b) = &n.kind else { return None };
    (b.tpl == "assoc" && !b.fields[1].trim().is_empty()).then(|| (b.fields[0].trim(), b.fields[1].trim()))
}

/// Can the choice of a `when` be this number, as far as is known?
fn may_be(n: &Node, is: i64, env: &Env) -> bool {
    let NodeKind::Block(w) = &n.kind else { return true };
    w.tpl != "when" || w.fields[0].split('|').any(|c| eval(c.trim(), env).is_none_or(|v| v == is))
}

/// Does the file make numbers of `std_logic_vector`s (`"0011" = "011"`)?
fn vectors_are_numbers(doc: &Doc) -> bool {
    let of = |n: &Node| matches!(&n.kind, NodeKind::Block(b) if b.tpl == "use" && ["std_logic_unsigned", "std_logic_signed", "numeric_std_unsigned", "numeric_std_signed"].iter().any(|p| b.fields[0].to_ascii_lowercase().contains(p)));
    doc.root.iter().any(of)
}

fn bits(n: usize) -> String {
    if n == 1 { "1 bit".into() } else { format!("{n} bits") }
}

struct Check<'a> {
    doc: &'a Doc,
    idx: &'a Index,
    compiled: &'a Compiled,
    /// `=` of vectors compares values, whatever their lengths
    numbers: bool,
    out: Vec<Diag>,
}

impl Check<'_> {
    /// Say `msg` about the characters `at` of field `f` (None: all of it).
    fn say(&mut self, n: &Node, f: usize, at: Option<(usize, usize)>, msg: String) {
        let Some(nl) = self.compiled.map.get(&n.id) else { return };
        let (from, to) = at.unwrap_or((0, usize::MAX));
        let (Some((line, col)), Some((end_line, end_col))) = (nl.place(f, from), nl.place(f, to)) else { return };
        self.out.push(Diag { line, col, end_line, end_col, msg, sev: Sev::Warning });
    }

    fn list(&mut self, list: &[Node], env: &Env) {
        for n in list {
            let (NodeKind::Block(b), Some(t)) = (&n.kind, n.tpl()) else { continue };
            self.fields(n, b, env);
            match b.tpl.as_str() {
                _ if b.is_instance() => self.ports(b, env),
                "case" => {
                    self.choices(b, env);
                    self.covered(n, b, env);
                    if let Some(is) = eval(b.fields[0].trim(), env) {
                        // on a constant: only the choices it can take
                        for w in b.bodies.iter().flatten().filter(|w| may_be(w, is, env)) {
                            self.list(std::slice::from_ref(w), env);
                        }
                        continue;
                    }
                }
                "component" | "record" => continue,
                "if" | "ifgen" => {
                    self.branches(n, b, env);
                    continue;
                }
                _ => {}
            }
            if t.bodies.is_empty() {
                continue;
            }
            let env = inside(n, env);
            for l in &b.bodies {
                self.list(l, &env);
            }
        }
    }

    /// An `if` (or an if-generate) on constants (`if (MODE = FULL)`): the
    /// branches that are not taken often have the widths of the other case.
    fn branches(&mut self, n: &Node, b: &Block, env: &Env) {
        let inner = inside(n, env);
        let condition = if b.tpl == "ifgen" { 1 } else { 0 };
        let mut taken = truth(b.fields[condition].trim(), env);
        let (first, rest) = b.bodies.split_at(if b.tpl == "ifgen" { 2 } else { 1 });
        if taken != Some(false) {
            first.iter().for_each(|l| self.list(l, &inner));
        }
        for l in rest {
            for x in l {
                if taken == Some(true) {
                    return;
                }
                match &x.kind {
                    NodeKind::Block(e) if matches!(e.tpl.as_str(), "elsif" | "elsifgen") => {
                        self.fields(x, e, env);
                        taken = truth(e.fields[0].trim(), env);
                        if taken != Some(false) {
                            let inner = inside(x, &inner);
                            e.bodies.iter().for_each(|l| self.list(l, &inner));
                        }
                    }
                    _ => self.list(std::slice::from_ref(x), &inner),
                }
            }
        }
    }

    /// A block's own row: its expressions, and what it gives to what.
    fn fields(&mut self, n: &Node, b: &Block, env: &Env) {
        let Some(t) = n.tpl() else { return };
        for (f, _) in t.field_defs().enumerate().filter(|(_, d)| matches!(d.kind, FieldKind::Expr)) {
            // (vhdl_lang takes it, no synthesis tool does)
            if let Some((x, y, msg)) = expr::unclear(&expr::parse(b.fields[f].trim())) {
                self.say(n, f, Some((x, y)), msg);
                if let Some(d) = self.out.last_mut() {
                    d.sev = Sev::Error;
                }
            }
            for (x, y, msg) in conflicts(b.fields[f].trim(), env, self.numbers) {
                self.say(n, f, Some((x, y)), msg);
            }
        }
        match b.tpl.as_str() {
            "assign" | "varassign" | "delayed" => self.given(n, 0, 1, env),
            "condassign" | "condvar" => {
                self.given(n, 0, 1, env);
                self.given(n, 0, 3, env);
            }
            "condlist" => {
                self.given(n, 0, 1, env);
                let want = width_of(b.fields[0].trim(), env);
                for x in &b.bodies[0] {
                    if let NodeKind::Block(y) = &x.kind {
                        if y.tpl == "branch" {
                            self.fits(x, 0, want, &y.fields[0], b.fields[0].trim(), env);
                        }
                    }
                }
            }
            "select" => {
                self.given(n, 1, 2, env);
                let (want, sel) = (width_of(b.fields[1].trim(), env), width_of(b.fields[0].trim(), env));
                self.choice(n, 3, &b.fields[3], sel);
                for x in &b.bodies[0] {
                    if let NodeKind::Block(y) = &x.kind {
                        if y.tpl == "choice" {
                            self.fits(x, 0, want, &y.fields[0], b.fields[1].trim(), env);
                            self.choice(x, 1, &y.fields[1], sel);
                        }
                    }
                }
            }
            "signal" | "constant" | "variable" => {
                self.fits(n, 2, width_of_type(&b.fields[1], env), &b.fields[2], b.fields[0].trim(), env);
            }
            _ => {}
        }
    }

    /// Field `v` goes into what field `to` names.
    fn given(&mut self, n: &Node, to: usize, v: usize, env: &Env) {
        let NodeKind::Block(b) = &n.kind else { return };
        let to = b.fields[to].trim();
        self.fits(n, v, width_of(to, env), &b.fields[v], to, env);
    }

    fn fits(&mut self, n: &Node, f: usize, want: Option<Width>, value: &str, name: &str, env: &Env) {
        let value = value.trim();
        if value.is_empty() {
            return;
        }
        if let (Some(Width::Vec(want, _)), Some(Width::Vec(has, _))) = (want, width_of(value, env)) {
            if want != has {
                self.say(n, f, None, format!("{} for the {want} of {name}", bits(has)));
            }
        }
    }

    fn ports(&mut self, b: &Block, env: &Env) {
        let Some(there) = of_instance(b, self.idx, env) else { return };
        for n in &b.bodies[1] {
            let Some((formal, actual)) = assoc(n) else { continue };
            self.fits(n, 1, width_of(formal, &there), actual, &format!("port {formal}"), env);
        }
    }

    fn choices(&mut self, b: &Block, env: &Env) {
        let sel = width_of(b.fields[0].trim(), env);
        for n in b.bodies.iter().flatten() {
            if let NodeKind::Block(w) = &n.kind {
                if w.tpl == "when" {
                    self.choice(n, 0, &w.fields[0], sel);
                }
            }
        }
    }

    /// A `case` on an enumeration has a `when` for each of its literals, once.
    fn covered(&mut self, n: &Node, b: &Block, env: &Env) {
        let Some(c) = Choices::of(b, env) else { return };
        let spell = |l: &String| spelled(l, self.doc, self.idx);
        if let Some((w, choice)) = c.twice {
            let choice = spell(&choice);
            self.say(&b.bodies[0][w], 0, None, format!("{choice} has a `when` already"));
        } else if c.others.is_none() && !c.missing.is_empty() {
            let which: Vec<String> = c.missing.iter().map(spell).collect();
            self.say(n, 0, None, format!("no `when` for {} (␣ca adds {})", which.join(", "), if c.missing.len() == 1 { "it" } else { "them" }));
        } else {
            return;
        }
        // (no tool takes it)
        if let Some(d) = self.out.last_mut() {
            d.sev = Sev::Error;
        }
    }

    /// Field `f` has the choices `text` (`"00" | "01"`) of a selector.
    fn choice(&mut self, n: &Node, f: usize, text: &str, sel: Option<Width>) {
        let Some(Width::Vec(want, _)) = sel else { return };
        let wrong = text.split('|').filter_map(|c| width_of(c.trim(), &Env::default()).and_then(Width::bits)).find(|n| *n != want);
        if let Some(has) = wrong {
            self.say(n, f, None, format!("{} for a selector of {want}", bits(has)));
        }
    }
}

/// What a `case` on an enumeration has, and has not.
pub struct Choices {
    /// Literals without a `when`, as declared.
    pub missing: Vec<String>,
    /// Literals with one.
    pub there: Vec<String>,
    /// The row with `when others`.
    pub others: Option<usize>,
    /// A row with a literal another one before it has.
    twice: Option<(usize, String)>,
}

/// A literal as its type writes it: `doc`'s, else the project's (the index
/// keeps types in lower case).
pub fn spelled(l: &str, doc: &Doc, idx: &Index) -> String {
    let mut own = None;
    doc.walk(&mut |n| {
        if let (None, NodeKind::Block(b)) = (&own, &n.kind) {
            if b.tpl == "type" {
                own = b.fields[1].split(',').map(str::trim).find(|x| x.eq_ignore_ascii_case(l)).map(String::from);
            }
        }
    });
    own.or_else(|| idx.spelling.get(&l.to_ascii_lowercase()).cloned()).unwrap_or_else(|| l.to_string())
}

impl Choices {
    /// None: `b` is no `case` on an enumeration, or has a choice that is not
    /// one of its literals (a range, a constant, a row kept as text).
    pub fn of(b: &Block, env: &Env) -> Option<Choices> {
        let all = literals_of(b.fields.first()?, env)?;
        let mut c = Choices { missing: Vec::new(), there: Vec::new(), others: None, twice: None };
        for (i, n) in b.bodies[0].iter().enumerate() {
            let w = match &n.kind {
                NodeKind::Raw(s) if s.trim().is_empty() => continue,
                NodeKind::Block(w) if w.tpl == "when" => w,
                NodeKind::Block(_) if n.tpl().is_some_and(crate::template::is_comment) => continue,
                _ => return None,
            };
            for choice in w.fields[0].split('|').map(str::trim).filter(|x| !x.is_empty()) {
                if choice.eq_ignore_ascii_case("others") {
                    c.others = Some(i);
                    continue;
                }
                let l = all.iter().find(|l| l.eq_ignore_ascii_case(choice))?;
                if c.there.contains(l) {
                    c.twice.get_or_insert((i, l.clone()));
                } else {
                    c.there.push(l.clone());
                }
            }
        }
        c.missing = all.into_iter().filter(|l| !c.there.contains(l)).collect();
        Some(c)
    }
}

/// What the architecture `n` of `doc` sees: the index's names, and those of
/// the text as it is now.
pub fn architecture(n: &Node, entity: &str, idx: &Index) -> Env {
    inside(n, &idx.env_for(entity))
}

/// What is visible at `path`.
pub fn env_at(doc: &Doc, path: &[(usize, usize)], idx: &Index) -> Env {
    let Some(&(_, top)) = path.first() else { return Env::default() };
    let n = &doc.root[top];
    let mut env = match &n.kind {
        NodeKind::Block(b) if b.tpl == "architecture" => architecture(n, &entity_of(doc, b, top), idx),
        NodeKind::Block(b) if b.tpl == "entity" => inside(n, &idx.env_for(&b.fields[0].trim().to_ascii_lowercase())),
        _ => return Env::default(),
    };
    for k in 2..path.len() {
        env = inside(doc.node(&path[..k]), &env);
    }
    env
}

pub fn entity_of(doc: &Doc, b: &Block, i: usize) -> String {
    Some(b.fields[1].trim()).filter(|e| !e.is_empty()).or(doc.entity_before(i)).unwrap_or("").to_ascii_lowercase()
}

/// The width of what the cursor is on, in words: field `f` of the block at
/// `path`, or only its operand at the character `ch`.
pub fn hint(doc: &Doc, path: &[(usize, usize)], f: usize, ch: Option<usize>, idx: &Index) -> Option<String> {
    let n = doc.node(path);
    let (NodeKind::Block(b), Some(t)) = (&n.kind, n.tpl()) else { return None };
    let fd = t.field_defs().nth(f)?;
    let text = b.fields[f].trim();
    if text.is_empty() {
        return None;
    }
    let env = env_at(doc, path, idx);
    if matches!(fd.kind, FieldKind::Type) {
        return width_of_type(text, &env)?.bits().map(bits);
    }
    if !matches!(fd.kind, FieldKind::Expr) || path.len() < 2 {
        return None;
    }
    let all = width_of(text, &env)?.bits();
    if let Some(ch) = ch.filter(|_| expr::parse(text).has_ops()) {
        let (x, y) = expr::operand(&expr::parse(text), ch, 0, false)?;
        let part: String = text.chars().skip(x).take(y - x).collect();
        if part.chars().count() < text.chars().count() {
            let part = match width_of(&part, &env)? {
                Width::Bit => 1,
                w => w.bits()?,
            };
            return Some(match all {
                Some(all) => format!("{part} of {}", bits(all)),
                // (a condition: only a vector's is worth saying)
                None if part == 1 => return None,
                None => bits(part),
            });
        }
    }
    let all = all?;
    let sum = parts_of(text, &env).map(|p| p.iter().map(|n| n.to_string()).collect::<Vec<_>>().join(" + ") + " = ").unwrap_or_default();
    let to = match b.tpl.as_str() {
        "assign" | "varassign" | "condassign" | "condvar" | "condlist" | "delayed" if f == 1 || f == 3 => width_of(b.fields[0].trim(), &env).and_then(Width::bits),
        _ => None,
    };
    let to = to.filter(|n| *n != all).map(|n| format!(" for the {n} of {}", b.fields[0].trim())).unwrap_or_default();
    Some(format!("{sum}{}{to}", bits(all)))
}

pub fn check(doc: &Doc, compiled: &Compiled, idx: &Index) -> Vec<Diag> {
    let mut c = Check { doc, idx, compiled, numbers: vectors_are_numbers(doc), out: Vec::new() };
    for (i, n) in doc.root.iter().enumerate() {
        let NodeKind::Block(b) = &n.kind else { continue };
        if b.tpl != "architecture" {
            continue;
        }
        let env = architecture(n, &entity_of(doc, b, i), idx);
        for l in &b.bodies {
            c.list(l, &env);
        }
    }
    c.out
}
