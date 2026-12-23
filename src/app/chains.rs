//! `if … elsif …` on one object and the `case` that says the same: ␣ca makes
//! one of the other.

use super::picker::{Edit, PickAct, PickItem};
use super::App;
use crate::design::{literals_of, width_of, Env, Width};
use crate::doc::{Block, Node, NodeKind, Path, RowKind};
use crate::expr::{self, Kind, Level};
use crate::template;

fn block(n: &Node) -> Option<&Block> {
    match &n.kind {
        NodeKind::Block(b) => Some(b),
        NodeKind::Raw(_) => None,
    }
}

fn is_comment(n: &Node) -> bool {
    n.tpl().is_some_and(template::is_comment)
}

fn with_trail(mut n: Node, trail: Option<String>) -> Node {
    if let NodeKind::Block(b) = &mut n.kind {
        b.trail = trail;
    }
    n
}

/// `(state)` -> `state`: without the parentheses around all of it.
fn bare(text: &str) -> String {
    let c: Vec<char> = text.chars().collect();
    let mut e = expr::parse(text);
    while let Kind::Group(x) = e.kind {
        e = *x;
    }
    c[e.a..e.b].iter().collect::<String>().trim().to_string()
}

/// `state_s = IDLE or state_s = RUN`: each comparison, its two sides.
fn comparisons(condition: &str) -> Option<Vec<(String, String)>> {
    let c: Vec<char> = condition.chars().collect();
    let text = |e: &expr::Expr| expr::joined(c[e.a..e.b].iter().collect::<String>().trim());
    let mut e = expr::parse(condition);
    if (e.a, e.b) != (0, c.len()) {
        return None;
    }
    while let Kind::Group(x) = e.kind {
        e = *x;
    }
    match &e.kind {
        Kind::Chain(Level::Logical, ops, args) if ops.iter().all(|o| o.text == "or") => {
            let all: Option<Vec<_>> = args.iter().map(|a| comparisons(&text(a))).collect();
            Some(all?.concat())
        }
        Kind::Chain(Level::Relation, ops, args) if ops.len() == 1 && ops[0].text == "=" => Some(vec![(bare(&text(&args[0])), bare(&text(&args[1])))]),
        _ => None,
    }
}

impl App {
    pub(super) fn chain_actions(&self, path: &Path) -> Vec<PickItem> {
        let here = match self.doc.node(path).tpl().map(|t| t.id) {
            Some("if" | "case") => path.clone(),
            Some("elsif" | "when") if path.len() > 1 => path[..path.len() - 1].to_vec(),
            _ => return Vec::new(),
        };
        let Some(b) = block(self.doc.node(&here)) else { return Vec::new() };
        let made = match b.tpl.as_str() {
            "if" => self.as_case(b, &here).map(|n| (n, format!("instead of `if` and {} `elsif`", b.bodies[1].iter().filter(|n| !is_comment(n)).count()))),
            _ => as_if(b).map(|n| (n, "`if` and `elsif` instead of the `case`".to_string())),
        };
        let Some((node, detail)) = made else { return Vec::new() };
        let label = match block(&node) {
            Some(b) if b.tpl == "case" => format!("case {} is", b.fields[0]),
            Some(b) => format!("if ({}) then …", b.fields[0]),
            None => return Vec::new(),
        };
        vec![PickItem { label, detail, tag: None, act: PickAct::Apply(Edit::Replace { path: here, node: Box::new(node) }) }]
    }

    /// Can `text` be a choice in a `case` on `object`?
    fn is_choice(&self, text: &str, object: &str, env: &Env) -> bool {
        // (what a generic is, a `case` cannot know)
        let constant = || {
            let known = self.names_here().iter().find(|d| d.is(text)).map(|d| d.t.id == "constant");
            known.unwrap_or_else(|| self.ws.index_now().packages.values().any(|p| p.values.contains_key(&text.to_ascii_lowercase())))
        };
        if let Some(l) = literals_of(object, env) {
            return l.iter().any(|x| x.eq_ignore_ascii_case(text));
        }
        match width_of(object, env) {
            Some(Width::Bit) => text.starts_with('\''),
            Some(Width::Vec(n, _)) => (text.ends_with('"') && !text.contains(' ') || constant()) && matches!(width_of(text, env), Some(Width::Vec(m, _)) if m == n),
            Some(Width::Plain) => text.replace('_', "").parse::<i64>().is_ok() || constant(),
            _ => false,
        }
    }

    /// Every condition compares the same object with something else: a `case`.
    fn as_case(&self, b: &Block, path: &Path) -> Option<Node> {
        let env = crate::widths::env_at(&self.doc, path, self.ws.index_now());
        let mut object = String::new();
        let mut seen: Vec<String> = Vec::new();
        let mut choices = |condition: &str| -> Option<String> {
            let mut out = Vec::new();
            for (l, r) in comparisons(condition)? {
                let (o, v) = if self.is_choice(&r, &l, &env) { (l, r) } else { (r, l) };
                if object.is_empty() {
                    object = o.clone();
                }
                if !o.eq_ignore_ascii_case(&object) || !self.is_choice(&v, &object, &env) || seen.contains(&v.to_ascii_lowercase()) {
                    return None;
                }
                seen.push(v.to_ascii_lowercase());
                out.push(v);
            }
            Some(out.join(" | "))
        };
        let mut list = vec![with_trail(Node::block("when", &[&choices(&b.fields[0])?], vec![b.bodies[0].clone()]), b.trail.clone())];
        for n in b.bodies[1].iter().filter(|n| !n.is_trivially_empty()) {
            if is_comment(n) {
                list.push(n.clone());
                continue;
            }
            let e = block(n).filter(|e| e.tpl == "elsif")?;
            list.push(with_trail(Node::block("when", &[&choices(&e.fields[0])?], vec![e.bodies[0].clone()]), e.trail.clone()));
        }
        if list.iter().filter(|n| !is_comment(n)).count() < 2 {
            return None;
        }
        // all of an enumeration: no `others` needed
        let all = literals_of(&object, &env).is_some_and(|l| l.iter().all(|x| seen.contains(&x.to_ascii_lowercase())));
        let other = &b.bodies[2];
        if !other.is_empty() || !all {
            let body = if other.is_empty() { vec![Node::raw("null;")] } else { other.clone() };
            list.push(Node::block("when", &["others"], vec![body]));
        }
        Some(Node::block("case", &[&object], vec![list]))
    }

    pub(super) fn replace_node(&mut self, path: &Path, node: Node) {
        *self.doc.node_mut(path) = node;
        self.changed();
        self.focus(path, RowKind::Header, 0, 0);
    }
}

/// The `case` as an `if` with an `elsif` for each choice.
fn as_if(b: &Block) -> Option<Node> {
    let object = bare(&b.fields[0]);
    if object.is_empty() {
        return None;
    }
    let object = if expr::parse(&object).has_ops() { format!("({object})") } else { object };
    let condition = |choices: &str| -> Option<String> {
        let one = |c: &str| {
            let c = c.trim();
            let low = format!(" {} ", c.to_ascii_lowercase());
            (!c.is_empty() && !low.contains(" to ") && !low.contains(" downto ") && !low.contains("range")).then(|| format!("{object} = {c}"))
        };
        Some(choices.split('|').map(one).collect::<Option<Vec<_>>>()?.join(" or "))
    };
    let comment = |text: &str| Node::block("comment", &[text.trim()], vec![]);
    let (mut first, mut elsifs, mut other): (Option<Node>, Vec<Node>, Vec<Node>) = (None, Vec::new(), Vec::new());
    // comments between two choices: into the branch after them
    let mut above: Vec<Node> = Vec::new();
    let whens = b.bodies[0].iter().filter(|n| !is_comment(n) && !n.is_trivially_empty()).count();
    let mut k = 0;
    for n in b.bodies[0].iter().filter(|n| !n.is_trivially_empty()) {
        if is_comment(n) {
            above.push(n.clone());
            continue;
        }
        let w = block(n).filter(|w| w.tpl == "when")?;
        let others = w.fields[0].trim().eq_ignore_ascii_case("others");
        k += 1;
        let mut body = std::mem::take(&mut above);
        if others || (k == whens && k > 1) {
            // the last one: nothing else is left (else a value would be kept)
            let nothing = w.bodies[0].iter().all(|n| matches!(&n.kind, NodeKind::Raw(s) if s.trim().is_empty() || s.trim().eq_ignore_ascii_case("null;")));
            if others && nothing && body.is_empty() && w.trail.is_none() {
                continue;
            }
            if !others {
                body.push(comment(&condition(&w.fields[0])?));
            }
            body.extend(w.trail.as_deref().map(comment));
            body.extend(w.bodies[0].iter().cloned());
            other = body;
            continue;
        }
        body.extend(w.bodies[0].iter().cloned());
        let c = condition(&w.fields[0])?;
        match first {
            None => first = Some(with_trail(Node::block("if", &[&c], vec![body]), w.trail.clone())),
            Some(_) => elsifs.push(with_trail(Node::block("elsif", &[&c], vec![body]), w.trail.clone())),
        }
    }
    let mut n = first?;
    if let NodeKind::Block(i) = &mut n.kind {
        other.extend(above);
        if let Some(t) = &b.trail {
            match i.trail {
                None => i.trail = Some(t.clone()),
                Some(_) => i.bodies[0].insert(0, comment(t)),
            }
        }
        i.bodies[1] = elsifs;
        i.bodies[2] = other;
    }
    Some(n)
}
