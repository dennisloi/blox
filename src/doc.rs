//! The document: a tree of nodes. A node is either a raw text row (the
//! escape hatch, compiled verbatim) or a block instantiated from a template.

use crate::template::{self, Cat, Ctx, Declares, FieldKind, Template};
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT_ID: AtomicU64 = AtomicU64::new(1);

pub fn new_id() -> u64 {
    NEXT_ID.fetch_add(1, Ordering::Relaxed)
}

fn is_false(b: &bool) -> bool {
    !*b
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Node {
    #[serde(skip, default = "new_id")]
    pub id: u64,
    pub kind: NodeKind,
    #[serde(default, skip_serializing_if = "is_false")]
    pub folded: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum NodeKind {
    Raw(String),
    Block(Block),
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Block {
    pub tpl: String,
    pub fields: Vec<String>,
    pub bodies: Vec<Vec<Node>>,
    /// Comment at the end of the row (`clk : in std_logic;  -- clock`).
    /// Edited as an extra field after the template's fields.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trail: Option<String>,
}

impl Block {
    /// Field `i` names a unit with its library (`test_lib.x`).
    pub fn own_library(&self, i: usize) -> bool {
        self.fields.get(i).is_some_and(|f| f.split('(').next().is_some_and(|f| f.contains('.')))
    }

    /// An instance, of an entity or of a component.
    pub fn is_instance(&self) -> bool {
        matches!(self.tpl.as_str(), "instance" | "compinst" | "plaininst")
    }

    /// The entity / component an instance is of, lower case: without its
    /// library, without the architecture named with it.
    pub fn unit(&self) -> String {
        let f = self.fields.get(1).map_or("", |f| f.split('(').next().unwrap_or(""));
        f.rsplit('.').next().unwrap_or("").trim().to_ascii_lowercase()
    }
}

/// A row that declares a name.
#[derive(Clone, Copy)]
pub struct Decl<'a> {
    pub node: &'a Node,
    pub t: &'static Template,
    /// As typed: `a` (or `a, b`).
    pub name: &'a str,
    fields: &'a [String],
}

impl<'a> Decl<'a> {
    pub fn is(&self, name: &str) -> bool {
        self.name.split(',').any(|x| x.trim().eq_ignore_ascii_case(name))
    }

    pub fn object(&self) -> bool {
        self.t.declares() == Some(Declares::Object)
    }

    pub fn ty(&self) -> &'a str {
        self.t.type_field().map_or("", |f| self.fields[f].trim())
    }

    /// The value it starts with (a default, a constant's value).
    pub fn value(&self) -> &'a str {
        self.t.type_field().and_then(|f| self.fields.get(f + 1)).map_or("", |v| v.trim())
    }

    /// `in` / `out` … of a port or parameter (`in` when nothing says).
    pub fn mode(&self) -> &'a str {
        crate::compile::mode_field(self.t).map(|f| self.fields[f].trim()).filter(|m| !m.is_empty()).unwrap_or("in")
    }

    /// What it is, in a word: `signal`, `port`, `variable`… (a parameter is
    /// what its class says; an output without one is a variable).
    pub fn kind(&self) -> &'a str {
        match self.t.id {
            "param" if !self.fields[0].trim().is_empty() => self.fields[0].trim(),
            "param" if self.mode() == "in" => "constant",
            "param" => "variable",
            id => id,
        }
    }
}

impl Node {
    /// The name this row declares, if it does.
    pub fn decl(&self) -> Option<Decl<'_>> {
        let (NodeKind::Block(b), Some(t)) = (&self.kind, self.tpl()) else { return None };
        t.declares()?;
        let name = b.fields[t.name].trim();
        (!name.is_empty()).then_some(Decl { node: self, t, name, fields: &b.fields })
    }

    pub fn raw(s: impl Into<String>) -> Node {
        Node { id: new_id(), kind: NodeKind::Raw(s.into()), folded: false }
    }

    pub fn is_instance(&self) -> bool {
        matches!(&self.kind, NodeKind::Block(b) if b.is_instance())
    }

    pub fn new_block(t: &'static Template) -> Node {
        let fields = t
            .field_defs()
            .map(|fd| match &fd.kind {
                FieldKind::Choice(opts) if !fd.optional => opts[0].to_string(),
                _ => String::new(),
            })
            .collect();
        Node {
            id: new_id(),
            kind: NodeKind::Block(Block {
                tpl: t.id.to_string(),
                fields,
                bodies: vec![Vec::new(); t.bodies.len()],
                trail: None,
            }),
            folded: false,
        }
    }

    /// Convenience constructor (demo document).
    pub fn block(id: &str, fields: &[&str], bodies: Vec<Vec<Node>>) -> Node {
        let t = template::by_id(id).expect("unknown template");
        let mut n = Node::new_block(t);
        if let NodeKind::Block(b) = &mut n.kind {
            for (i, f) in fields.iter().enumerate() {
                if i < b.fields.len() {
                    b.fields[i] = f.to_string();
                }
            }
            for (i, body) in bodies.into_iter().enumerate() {
                if i < b.bodies.len() {
                    b.bodies[i] = body;
                }
            }
        }
        n
    }

    pub fn tpl(&self) -> Option<&'static Template> {
        match &self.kind {
            NodeKind::Block(b) => template::by_id(&b.tpl),
            NodeKind::Raw(_) => None,
        }
    }

    pub fn field_count(&self) -> usize {
        match &self.kind {
            NodeKind::Raw(_) => 1,
            NodeKind::Block(b) => b.fields.len() + b.trail.is_some() as usize,
        }
    }

    pub fn has_bodies(&self) -> bool {
        self.tpl().map(|t| !t.bodies.is_empty()).unwrap_or(false)
    }

    /// Give this subtree fresh ids (after a paste).
    pub fn reid(&mut self) {
        self.id = new_id();
        if let NodeKind::Block(b) = &mut self.kind {
            for l in &mut b.bodies {
                for n in l {
                    n.reid();
                }
            }
        }
    }

    /// Trivially empty except for at most `n` characters typed (the `-` of a
    /// `--` that is being turned into a comment).
    pub fn is_trivially_empty_but(&self, n: usize) -> bool {
        match &self.kind {
            NodeKind::Raw(s) => s.trim().chars().count() <= n,
            NodeKind::Block(b) => {
                let Some(t) = self.tpl() else { return false };
                let typed: usize = t.field_defs().zip(&b.fields).filter(|(fd, _)| !matches!(fd.kind, FieldKind::Choice(_))).map(|(_, v)| v.trim().chars().count()).sum();
                typed <= n && b.bodies.iter().all(|l| l.is_empty())
            }
        }
    }

    /// Nothing typed yet (choice fields with their default don't count).
    pub fn is_trivially_empty(&self) -> bool {
        match &self.kind {
            NodeKind::Raw(s) => s.trim().is_empty(),
            NodeKind::Block(b) => {
                let Some(t) = self.tpl() else { return false };
                t.field_defs()
                    .zip(&b.fields)
                    .all(|(fd, v)| matches!(fd.kind, FieldKind::Choice(_)) || v.trim().is_empty())
                    && b.bodies.iter().all(|l| l.iter().all(|n| n.is_trivially_empty()))
            }
        }
    }

    /// An untouched auto-created row (empty port, association, case
    /// alternative): shown in the editor, left out of the output.
    pub fn is_placeholder(&self) -> bool {
        self.tpl().map(|t| !t.default_in.is_empty()).unwrap_or(false) && self.is_trivially_empty()
    }

    /// Repair a node loaded from disk against the current template table.
    pub fn normalize(&mut self) {
        let NodeKind::Block(b) = &mut self.kind else { return };
        match template::by_id(&b.tpl) {
            None => {
                let text = b.fields.join(" ");
                self.kind = NodeKind::Raw(text);
            }
            Some(t) => {
                b.fields.resize(t.field_count(), String::new());
                // a field added to the template since: a choice takes its first value
                for (v, fd) in b.fields.iter_mut().zip(t.field_defs()) {
                    if let FieldKind::Choice(opts) = &fd.kind {
                        if v.is_empty() && !fd.optional {
                            *v = opts[0].to_string();
                        }
                    }
                }
                b.bodies.resize(t.bodies.len(), Vec::new());
                for l in &mut b.bodies {
                    for n in l {
                        n.normalize();
                    }
                }
            }
        }
    }
}

/// Address of a node: a sequence of (body index, child index). The body
/// index of the first element is always 0 (the document root list).
pub type Path = Vec<(usize, usize)>;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Doc {
    pub root: Vec<Node>,
    /// What the document is (decides the context of the root list).
    #[serde(default)]
    pub lang: crate::lang::Lang,
    /// Plain text (`:text`): every line a raw row, typed as it is (no
    /// blocks made), written exactly; still VHDL for the analysis.
    #[serde(default)]
    pub plain: bool,
}

impl Doc {
    pub fn node(&self, p: &[(usize, usize)]) -> &Node {
        let (&(b, i), parent) = p.split_last().expect("empty path");
        &self.list(parent, b)[i]
    }

    /// The same, of a path that may lead nowhere.
    pub fn node_at(&self, p: &[(usize, usize)]) -> Option<&Node> {
        let mut l = &self.root;
        for (k, &(_, i)) in p.iter().enumerate() {
            let n = l.get(i)?;
            let Some(&(body, _)) = p.get(k + 1) else { return Some(n) };
            let NodeKind::Block(b) = &n.kind else { return None };
            l = b.bodies.get(body)?;
        }
        None
    }

    pub fn node_mut(&mut self, p: &[(usize, usize)]) -> &mut Node {
        let (&(b, i), parent) = p.split_last().expect("empty path");
        &mut self.list_mut(parent, b)[i]
    }

    /// The child list `body` of the block at `parent` (root if empty).
    pub fn list(&self, parent: &[(usize, usize)], body: usize) -> &Vec<Node> {
        if parent.is_empty() {
            return &self.root;
        }
        match &self.node(parent).kind {
            NodeKind::Block(b) => &b.bodies[body],
            NodeKind::Raw(_) => unreachable!("raw rows have no bodies"),
        }
    }

    pub fn list_mut(&mut self, parent: &[(usize, usize)], body: usize) -> &mut Vec<Node> {
        if parent.is_empty() {
            return &mut self.root;
        }
        match &mut self.node_mut(parent).kind {
            NodeKind::Block(b) => &mut b.bodies[body],
            NodeKind::Raw(_) => unreachable!("raw rows have no bodies"),
        }
    }

    pub fn ctx_of(&self, parent: &[(usize, usize)], body: usize) -> Ctx {
        if parent.is_empty() && self.plain {
            Ctx::Text
        } else if parent.is_empty() {
            self.lang.root_ctx()
        } else {
            self.node(parent).tpl().map(|t| t.bodies[body].ctx).unwrap_or(self.lang.root_ctx())
        }
    }

    /// Context of the list the node at `p` lives in.
    pub fn ctx_at(&self, p: &[(usize, usize)]) -> Ctx {
        let (&(b, _), parent) = p.split_last().expect("empty path");
        self.ctx_of(parent, b)
    }

    /// Name of the nearest entity above top level item `idx`: an
    /// architecture with an empty `of` field belongs to it.
    pub fn entity_before(&self, idx: usize) -> Option<&str> {
        self.root[..idx.min(self.root.len())].iter().rev().find_map(|n| match (&n.kind, n.tpl()) {
            (NodeKind::Block(b), Some(t)) if t.id == "entity" && !b.fields[0].trim().is_empty() => Some(b.fields[0].trim()),
            _ => None,
        })
    }


    /// The names that can be used at `path`, the nearest first: what the
    /// blocks around it declare, the entity of its architecture, the
    /// packages of this file.
    pub fn names_at(&self, path: &[(usize, usize)]) -> Vec<Decl<'_>> {
        fn list<'a>(l: &'a [Node], out: &mut Vec<Decl<'a>>) {
            for n in l {
                match (&n.kind, n.tpl()) {
                    (NodeKind::Block(b), Some(t)) if t.cat == Cat::Section => list(&b.bodies[0], out),
                    _ => out.extend(n.decl()),
                }
            }
        }
        fn block<'a>(n: &'a Node, out: &mut Vec<Decl<'a>>) {
            if let (NodeKind::Block(b), Some(t)) = (&n.kind, n.tpl()) {
                for (l, _) in b.bodies.iter().zip(t.bodies).filter(|(_, d)| t.cat != Cat::Section && matches!(d.ctx, Ctx::Generic | Ctx::Port | Ctx::Param | Ctx::Decl)) {
                    list(l, out);
                }
            }
        }
        let mut out = Vec::new();
        let Some(&(_, top)) = path.first() else { return out };
        for k in (1..=path.len()).rev() {
            block(self.node(&path[..k]), &mut out);
        }
        let named = |id: &str, name: &str| self.root.iter().find(|n| matches!(&n.kind, NodeKind::Block(b) if b.tpl == id && b.fields[0].trim().eq_ignore_ascii_case(name)));
        if let NodeKind::Block(b) = &self.root[top].kind {
            let outer = match b.tpl.as_str() {
                "architecture" => named("entity", Some(b.fields[1].trim()).filter(|e| !e.is_empty()).or(self.entity_before(top)).unwrap_or("")),
                _ => None,
            };
            if let Some(n) = outer {
                block(n, &mut out);
            }
        }
        for (i, n) in self.root.iter().enumerate() {
            if i != top && n.tpl().is_some_and(|t| t.id == "package") {
                block(n, &mut out);
            }
        }
        out
    }

    /// The declaration that `name` means at `path`.
    pub fn name_at(&self, path: &[(usize, usize)], name: &str) -> Option<Decl<'_>> {
        self.names_at(path).into_iter().find(|d| d.is(name))
    }

    /// Path of the node with the given id.
    pub fn path_of(&self, id: u64) -> Option<Path> {
        fn go(l: &[Node], body: usize, path: &mut Path, id: u64) -> bool {
            for (i, n) in l.iter().enumerate() {
                path.push((body, i));
                if n.id == id {
                    return true;
                }
                if let NodeKind::Block(b) = &n.kind {
                    for (bi, c) in b.bodies.iter().enumerate() {
                        if go(c, bi, path, id) {
                            return true;
                        }
                    }
                }
                path.pop();
            }
            false
        }
        let mut p = Vec::new();
        go(&self.root, 0, &mut p, id).then_some(p)
    }

    /// Unfold every block on the way to `p` (so the row is visible).
    pub fn reveal(&mut self, p: &[(usize, usize)]) {
        for k in 1..p.len() {
            self.node_mut(&p[..k]).folded = false;
        }
    }

    pub fn walk<'a>(&'a self, f: &mut dyn FnMut(&'a Node)) {
        fn go<'a>(l: &'a [Node], f: &mut dyn FnMut(&'a Node)) {
            for n in l {
                f(n);
                if let NodeKind::Block(b) = &n.kind {
                    for c in &b.bodies {
                        go(c, f);
                    }
                }
            }
        }
        go(&self.root, f);
    }
}

/// What a visible editor row shows.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum RowKind {
    /// The node itself: raw text or the block header with its fields.
    Header,
    /// `port (`, `begin`, `else` ... before body n.
    Open(usize),
    /// `);` after body n.
    Close(usize),
    /// Placeholder for an empty body n.
    Ghost(usize),
    /// `end ...;`
    Footer,
}

#[derive(Clone, Debug)]
pub struct Row {
    /// Node owning the row (for non-header rows: the block).
    pub path: Path,
    pub kind: RowKind,
    /// Colours of the enclosing blocks (one rail per nesting level).
    pub rails: Vec<Cat>,
    pub id: u64,
    /// Line index for multi-line open / close rows.
    pub sub: usize,
}

pub fn flatten(doc: &Doc) -> Vec<Row> {
    let mut out = Vec::new();
    let mut path = Vec::new();
    let mut rails = Vec::new();
    flat_list(&doc.root, 0, &mut path, &mut rails, &mut out);
    out
}

fn flat_list(list: &[Node], body: usize, path: &mut Path, rails: &mut Vec<Cat>, out: &mut Vec<Row>) {
    for (i, n) in list.iter().enumerate() {
        path.push((body, i));
        let row = |kind, rails: &Vec<Cat>, path: &Path| Row { path: path.clone(), kind, rails: rails.clone(), id: n.id, sub: 0 };
        let rows = |kind, text: &str, rails: &Vec<Cat>, path: &Path, out: &mut Vec<Row>| {
            for sub in 0..text.split('\n').count() {
                out.push(Row { path: path.clone(), kind, rails: rails.clone(), id: n.id, sub });
            }
        };
        out.push(row(RowKind::Header, rails, path));
        if let (NodeKind::Block(b), Some(t)) = (&n.kind, n.tpl()) {
            if !n.folded {
                for (bi, bd) in t.bodies.iter().enumerate() {
                    let children = &b.bodies[bi];
                    if children.is_empty() && bd.optional {
                        if bd.ghost {
                            rails.push(t.cat);
                            out.push(row(RowKind::Ghost(bi), rails, path));
                            rails.pop();
                        }
                        continue;
                    }
                    if !bd.open.is_empty() {
                        rows(RowKind::Open(bi), bd.open, rails, path, out);
                    }
                    // one rail per nesting level the body adds (3 for the
                    // branches of a sequential process)
                    // (sections compile flat, depth 0, but still show a rail)
                    let levels = if bd.inline { 0 } else { bd.depth.unwrap_or(1).max(1) };
                    for _ in 0..levels {
                        rails.push(t.cat);
                    }
                    if children.is_empty() {
                        out.push(row(RowKind::Ghost(bi), rails, path));
                    } else {
                        flat_list(children, bi, path, rails, out);
                    }
                    for _ in 0..levels {
                        rails.pop();
                    }
                    if !bd.close.is_empty() && bd.hang.is_none() {
                        rows(RowKind::Close(bi), bd.close, rails, path, out);
                    }
                }
                if !t.footer.is_empty() {
                    out.push(row(RowKind::Footer, rails, path));
                }
            }
        }
        path.pop();
    }
}

/// Starter document shown when blox is launched without a file.
pub fn demo() -> Doc {
    use Node as N;
    let port = |n: &str, m: &str, t: &str| N::block("port", &[n, m, t], vec![]);
    let assign = |a: &str, b: &str| N::block("assign", &[a, b], vec![]);
    Doc {
        root: vec![
            N::block("library", &["ieee"], vec![]),
            N::block("use", &["ieee.std_logic_1164.all"], vec![]),
            N::block("use", &["ieee.numeric_std.all"], vec![]),
            N::raw(""),
            N::block("comment", &["a free running counter with synchronous reset"], vec![]),
            N::block("comment", &["TODO: add a terminal count output"], vec![]),
            N::block(
                "entity",
                &["counter"],
                vec![
                    vec![N::block("generic", &["WIDTH", "natural", "8"], vec![])],
                    vec![
                        port("clk", "in", "std_logic"),
                        port("rst", "in", "std_logic"),
                        port("en", "in", "std_logic"),
                        port("count", "out", "std_logic_vector(WIDTH - 1 downto 0)"),
                    ],
                ],
            ),
            N::raw(""),
            N::block(
                "architecture",
                &["rtl", "counter"],
                vec![
                    vec![N::block("signal", &["cnt", "unsigned(WIDTH - 1 downto 0)", "(others => '0')"], vec![])],
                    vec![
                        N::block(
                            "process",
                            &["p_count", "clk"],
                            vec![
                                vec![],
                                vec![N::block(
                                    "if",
                                    &["rising_edge(clk)"],
                                    vec![
                                        vec![N::block(
                                            "if",
                                            &["rst = '1'"],
                                            vec![
                                                vec![assign("cnt", "(others => '0')")],
                                                vec![N::block(
                                                    "elsif",
                                                    &["en = '1'"],
                                                    vec![vec![assign("cnt", "cnt + 1")]],
                                                )],
                                                vec![],
                                            ],
                                        )],
                                        vec![],
                                        vec![],
                                    ],
                                )],
                            ],
                        ),
                        N::raw(""),
                        assign("count", "std_logic_vector(cnt)"),
                    ],
                ],
            ),
        ],
        lang: crate::lang::Lang::Vhdl,
        plain: false,
    }
}
