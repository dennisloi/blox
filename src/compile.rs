//! Block tree -> VHDL text, plus a source map that ties every output line
//! (and every field's column span) back to the editor row it came from.

use crate::doc::{Block, Doc, Node, NodeKind, RowKind};
use crate::template::{self, Cat, Emit, Seg, Template};
use std::collections::HashMap;

pub const INDENT: &str = "  ";

#[derive(Clone, Debug, Default)]
pub struct NodeLines {
    pub header: u32,
    /// the last line of the header: a value can go over several
    pub header_end: u32,
    pub first: u32,
    pub last: u32,
    /// where the header's fields are, in their order
    pub parts: Vec<Part>,
    pub open: Vec<Option<u32>>,
    pub close: Vec<Option<u32>>,
    pub footer: Option<u32>,
}

/// A field (or one line of it) in the output: columns `from..to` of `line`,
/// from its character `at` on.
#[derive(Clone, Copy, Debug)]
pub struct Part {
    pub field: usize,
    pub line: u32,
    pub from: u32,
    pub to: u32,
    pub at: u32,
}

impl NodeLines {
    /// A row that is one field.
    fn row(line: u32, from: usize, len: usize) -> NodeLines {
        let part = Part { field: 0, line, from: from as u32, to: (from + len) as u32, at: 0 };
        NodeLines { header: line, header_end: line, first: line, last: line, parts: vec![part], ..Default::default() }
    }

    /// The line and column of character `ch` of a field.
    pub fn place(&self, field: usize, ch: usize) -> Option<(u32, u32)> {
        let ch = ch.min(u32::MAX as usize) as u32;
        let mut of = self.parts.iter().filter(|p| p.field == field);
        let first = of.next()?;
        let p = of.take_while(|p| p.at <= ch).last().unwrap_or(first);
        Some((p.line, p.from.saturating_add(ch.saturating_sub(p.at)).min(p.to)))
    }

    /// The field at a column of a line (or that ends there).
    pub fn field_at(&self, line: u32, col: u32) -> Option<usize> {
        let mut on = self.parts.iter().filter(|p| p.line == line);
        on.clone().find(|p| (p.from..p.to).contains(&col)).or_else(|| on.find(|p| p.to == col)).map(|p| p.field)
    }

    pub fn line_of(&self, kind: RowKind) -> Option<u32> {
        match kind {
            RowKind::Header => Some(self.header),
            RowKind::Open(b) => self.open.get(b).copied().flatten(),
            RowKind::Close(b) => self.close.get(b).copied().flatten(),
            RowKind::Footer => self.footer,
            RowKind::Ghost(_) => None,
        }
    }
}

#[derive(Default)]
pub struct Compiled {
    pub lines: Vec<String>,
    pub text: String,
    pub map: HashMap<u64, NodeLines>,
    /// For every output line: the node, row kind and line index (for
    /// multi-line open / close rows) that produced it.
    pub owner: Vec<(u64, RowKind, usize)>,
}

pub fn compile(doc: &Doc) -> Compiled {
    if doc.plain {
        return compile_plain(doc);
    }
    let mut e = Emitter { out: Compiled::default(), last_entity: None, align: None, cm: doc.lang.comment() };
    e.list(&doc.root, None, "", 0);
    let mut text = e.out.lines.join("\n");
    text.push('\n');
    e.out.text = text;
    e.out
}

/// Plain text (`:text`): each row a line, exactly as it is.
fn compile_plain(doc: &Doc) -> Compiled {
    let mut out = Compiled::default();
    for n in &doc.root {
        let s = match &n.kind {
            NodeKind::Raw(s) => s.clone(),
            NodeKind::Block(_) => String::new(),
        };
        let l = out.lines.len() as u32;
        out.map.insert(n.id, NodeLines::row(l, 0, s.chars().count()));
        out.lines.push(s);
        out.owner.push((n.id, RowKind::Header, 0));
    }
    out.text = out.lines.join("\n");
    out.text.push('\n');
    out
}

struct Emitter {
    out: Compiled,
    /// Column widths for the list being emitted (aligned port / generic
    /// declarations): name, mode.
    align: Option<(usize, usize)>,
    /// Last entity emitted at top level (architectures default to it).
    last_entity: Option<String>,
    /// line comment marker of the language (`--`, `#`)
    cm: &'static str,
}

/// Rows whose names (and port modes) line up in a run of them, on screen and in the file.
pub fn aligned_decl(id: &str) -> bool {
    matches!(id, "port" | "generic" | "param" | "element" | "signal" | "constant" | "variable" | "alias" | "assoc" | "assign" | "varassign" | "condassign" | "condvar" | "condlist" | "delayed")
}

/// The field with the mode of a port / parameter row.
pub fn mode_field(t: &Template) -> Option<usize> {
    matches!(t.id, "port" | "param").then_some(t.name + 1)
}

/// Per row of a list: the column widths (name, port mode) of the run of
/// declarations / map lines it is in. A comment, a blank line or any other
/// row ends a run, so each group lines up on its own.
pub fn align_runs(list: &[Node]) -> Vec<Option<(usize, usize)>> {
    let decl = |n: &Node| n.tpl().map(|t| aligned_decl(t.id)).unwrap_or(false);
    let mut out = vec![None; list.len()];
    let mut i = 0;
    while i < list.len() {
        if !decl(&list[i]) {
            i += 1;
            continue;
        }
        let start = i;
        // an untouched new row does not end a run (it is not written)
        while i < list.len() && (decl(&list[i]) || list[i].is_placeholder()) {
            i += 1;
        }
        let (mut nw, mut mw) = (0, 0);
        for n in list[start..i].iter().filter(|n| decl(n) && !n.is_placeholder()) {
            if let (NodeKind::Block(b), Some(t)) = (&n.kind, n.tpl()) {
                nw = nw.max(lead_len(n) + b.fields[t.name].trim().len());
                if let Some(m) = mode_field(t).map(|m| b.fields[m].trim().len()) {
                    // (a port: room for `inout`, as vsg port_007 to 009 have it)
                    mw = mw.max(if t.id == "port" && m > 0 { "inout".len() } else { m });
                }
            }
        }
        for o in &mut out[start..i] {
            *o = Some((nw, mw));
        }
    }
    out
}

/// The text before the name (`signal ` = 7): declarations of different kinds
/// still get their colons in one column.
pub fn lead_len(n: &Node) -> usize {
    let (NodeKind::Block(b), Some(t)) = (&n.kind, n.tpl()) else { return 0 };
    let (mut len, mut fi) = (0, 0);
    for seg in t.header {
        match seg {
            Seg::Lit(l) => len += l.len(),
            Seg::Field(_) if fi == t.name => break,
            Seg::Field(fd) => {
                let v = b.fields[fi].trim();
                if !v.is_empty() {
                    len += fd.prefix.len() + v.len() + fd.suffix.len();
                }
                fi += 1;
            }
            _ => {}
        }
    }
    len
}

/// Rows that take part in separator placement (comments / blank lines don't).
pub fn is_real(n: &Node) -> bool {
    match &n.kind {
        NodeKind::Raw(s) => {
            let t = s.trim();
            !t.is_empty() && !t.starts_with("--") && !t.starts_with('#')
        }
        NodeKind::Block(_) => !n.is_placeholder() && n.tpl().map(|t| !template::is_comment(t)).unwrap_or(true),
    }
}

fn mirror(s: &mut String, b: &Block, i: usize, prefix: &str) {
    if let Some(v) = b.fields.get(i) {
        let v = v.trim();
        if !v.is_empty() {
            s.push_str(prefix);
            s.push_str(&crate::expr::joined(v));
        }
    }
}

/// A comment that is written as it is, without a blank put after its `--`:
/// `--!` (Doxygen's), `--------`, an empty one.
pub fn tight(text: &str) -> bool {
    text.starts_with('!') || text.chars().all(|c| c == '-')
}

impl Emitter {
    fn push(&mut self, line: String, id: u64, kind: RowKind) -> u32 {
        self.push_sub(line, id, kind, 0)
    }

    fn push_sub(&mut self, line: String, id: u64, kind: RowKind, sub: usize) -> u32 {
        self.out.lines.push(line);
        self.out.owner.push((id, kind, sub));
        (self.out.lines.len() - 1) as u32
    }

    /// The rows of a list, `ind` columns in: `sep` after each but the last
    /// one, `end` after that one.
    fn list(&mut self, list: &[Node], sep: Option<&str>, end: &str, ind: usize) {
        let last_real = list.iter().rposition(is_real);
        // blank rows at the edges of a body carry no meaning: drop them
        // (blank rows between items are kept for spacing)
        let blank = |n: &Node| n.is_placeholder() || matches!(&n.kind, NodeKind::Raw(s) if s.trim().is_empty());
        let first = list.iter().position(|n| !blank(n)).unwrap_or(list.len());
        let last = list.iter().rposition(|n| !blank(n)).map(|i| i + 1).unwrap_or(0);
        // aligned columns for port / generic lists
        let saved_align = self.align.take();
        let runs = align_runs(list);
        let mut trails: Vec<(usize, String, bool)> = Vec::new();
        let mut leaf_lines: Vec<usize> = Vec::new();
        for (i, n) in list.iter().enumerate() {
            if n.is_placeholder() || (blank(n) && (i < first || i >= last)) {
                continue;
            }
            // the inner lists set their own
            self.align = runs[i];
            self.node(n, ind);
            if let NodeKind::Block(b) = &n.kind {
                if b.bodies.is_empty() && !n.tpl().map(template::is_comment).unwrap_or(false) {
                    leaf_lines.push(self.out.lines.len() - 1);
                }
                if let Some(tr) = b.trail.as_ref().map(|t| t.trim_end()).filter(|t| !t.is_empty()) {
                    // leaf rows: the comment goes after the separator, aligned
                    let leaf = b.bodies.is_empty();
                    let line = if leaf { self.out.lines.len() - 1 } else { self.out.map.get(&n.id).map(|m| m.header_end as usize).unwrap_or(0) };
                    trails.push((line, tr.to_string(), leaf));
                }
            }
            if let (Some(t), NodeKind::Block(b)) = (n.tpl(), &n.kind) {
                if t.id == "entity" && !b.fields[0].trim().is_empty() {
                    self.last_entity = Some(b.fields[0].trim().to_string());
                }
            }
            if let (Some(s), Some(lr)) = (sep, last_real) {
                if i <= lr && is_real(n) {
                    if let Some(l) = self.out.lines.last_mut() {
                        l.push_str(if i < lr { s } else { end });
                    }
                }
            }
        }
        // trailing comments of leaf rows share one column per list: after the
        // longest declaration / statement of the list
        let width = |l: &str| l.chars().count();
        let col = leaf_lines.iter().map(|&l| width(&self.out.lines[l])).max().unwrap_or(0) + 2;
        for (line, text, leaf) in trails {
            let l = &mut self.out.lines[line];
            let pad = if leaf { col.saturating_sub(width(l)) } else { 2 };
            l.push_str(&" ".repeat(pad));
            l.push_str(self.cm);
            if !(tight(text.trim()) && self.cm == "--") {
                l.push(' ');
            }
            l.push_str(&text);
        }
        self.align = saved_align;
    }

    /// Field `field`'s value after `s`, the text of its line so far: the
    /// lines it goes over but the last one are pushed, that one is returned.
    /// `at`: where its statement starts; `below`: on several lines, it starts
    /// on a line of its own.
    fn value(&mut self, mut s: String, v: &str, (id, field): (u64, usize), (at, below): (usize, bool), parts: &mut Vec<Part>) -> String {
        let start = s.chars().count();
        let mut chars = v.chars();
        let mut done = 0;
        let below = below && v.contains('\n');
        for (k, l) in crate::expr::lines_in(v, below).into_iter().enumerate() {
            if k > 0 && l.a == l.b {
                continue;
            }
            let col = l.column(start, at);
            if k > 0 || below {
                self.push(s, id, RowKind::Header);
                s = " ".repeat(col);
            }
            let (line, from) = (self.out.lines.len() as u32, col as u32);
            parts.push(Part { field, line, from, to: from + (l.b - l.a) as u32, at: l.a as u32 });
            s.extend(chars.by_ref().skip(l.a - done).take(l.b - l.a));
            done = l.b;
        }
        if below {
            self.push(s, id, RowKind::Header);
            s = " ".repeat(at);
        }
        s
    }

    fn node(&mut self, n: &Node, at: usize) {
        let ind = " ".repeat(at);
        match &n.kind {
            NodeKind::Raw(s) => {
                let s = s.trim_end();
                let line = if s.trim().is_empty() { String::new() } else { format!("{ind}{s}") };
                let l = self.push(line, n.id, RowKind::Header);
                self.out.map.insert(n.id, NodeLines::row(l, at, s.chars().count()));
            }
            NodeKind::Block(b) if n.tpl().map(|t| t.cat == Cat::Section).unwrap_or(false) => {
                // -----------------
                // -- SECTION TITLE --
                // -----------------
                let title = b.fields[0].trim();
                // `-- T --` between dashes in VHDL, `## T ##` between hashes
                let m = if self.cm == "#" { "##" } else { self.cm };
                let mid = format!("{m} {title} {m}");
                let bar = m[..1].repeat(mid.len());
                // breathing room before a banner (unless it opens its block)
                let prev = self.out.lines.last().map(|l| l.trim().to_string()).unwrap_or_default();
                if !prev.is_empty() && !matches!(prev.as_str(), "begin" | "is") && !prev.ends_with(" is") {
                    self.push(String::new(), n.id, RowKind::Ghost(0));
                }
                let first = self.push_sub(format!("{ind}{bar}"), n.id, RowKind::Header, 0);
                let header = self.push_sub(format!("{ind}{mid}"), n.id, RowKind::Header, 1);
                self.push_sub(format!("{ind}{bar}"), n.id, RowKind::Header, 2);
                self.list(&b.bodies[0], None, "", at);
                let last = (self.out.lines.len() - 1) as u32;
                let own = NodeLines::row(header, at + 3, title.chars().count());
                self.out.map.insert(n.id, NodeLines { first, last, open: vec![None], close: vec![None], ..own });
            }
            NodeKind::Block(b) => {
                let Some(t) = n.tpl() else { return };
                let mut s = ind.clone();
                let header = self.out.lines.len() as u32;
                let mut parts = Vec::new();
                let mut fi = 0;
                let filled = |bi: usize| b.bodies[bi].iter().any(is_real);
                let bare = template::is_comment(t) && b.fields.first().is_some_and(|f| tight(f.trim())) && self.cm == "--";
                for seg in t.header {
                    match seg {
                        Seg::Lit(l) => s.push_str(if bare { l.trim_end() } else { l }),
                        Seg::Body(bi, with, without) => s.push_str(if filled(*bi) { with } else { without }),
                        Seg::Field(fd) => {
                            let mut v = b.fields.get(fi).map(|v| v.trim()).unwrap_or("");
                            let entity = self.last_entity.clone().filter(|_| v.is_empty() && t.id == "architecture" && fi == 1);
                            if let Some(e) = &entity {
                                v = e;
                            }
                            let here = match fd.emit {
                                Emit::Header | Emit::Below => true,
                                Emit::Lines => false,
                                Emit::Without(bi) => !filled(bi),
                            };
                            let shown = here && !(fd.optional && v.is_empty());
                            // `assert c` / `  report …` / `  severity …;`
                            let prefix = match fd.prefix.strip_prefix('\n') {
                                Some(p) if shown => {
                                    self.push(std::mem::replace(&mut s, ind.clone()), n.id, RowKind::Header);
                                    p
                                }
                                _ => fd.prefix,
                            };
                            let (line, from) = (self.out.lines.len() as u32, s.chars().count() as u32);
                            if !shown {
                                parts.push(Part { field: fi, line, from, to: from, at: 0 });
                            } else {
                                s.push_str(prefix);
                                if template::is_comment(t) {
                                    // (what it is indented by belongs to it)
                                    v = b.fields[fi].trim_end();
                                    parts.push(Part { field: fi, line, from, to: from + v.chars().count() as u32, at: 0 });
                                    s.push_str(v);
                                } else {
                                    s = self.value(s, v, (n.id, fi), (at, fd.emit == Emit::Below), &mut parts);
                                }
                                s.push_str(fd.suffix);
                                // aligned declaration lists: pad name / mode
                                if let (Some((nw, mw)), true) = (self.align, aligned_decl(t.id)) {
                                    let w = if fi == t.name {
                                        nw.saturating_sub(lead_len(n))
                                    } else if mode_field(t) == Some(fi) {
                                        mw
                                    } else {
                                        0
                                    };
                                    s.push_str(&" ".repeat(w.saturating_sub(v.len())));
                                }
                            }
                            fi += 1;
                        }
                        Seg::Mirror(i, p) => mirror(&mut s, b, *i, p),
                        Seg::Work if b.own_library(fi) => {}
                        Seg::Work => s.push_str("work."),
                        Seg::Ui(_) => {}
                    }
                }
                let header_end = self.push(s, n.id, RowKind::Header);
                let mut open = vec![None; t.bodies.len()];
                let mut close = vec![None; t.bodies.len()];
                for (bi, bd) in t.bodies.iter().enumerate() {
                    let children = &b.bodies[bi];
                    if bd.optional && children.iter().all(|c| c.is_placeholder()) {
                        continue;
                    }
                    // an optional list holding only comments (`entity x is
                    // -- note end;`): the comments without `port (` `);`
                    if bd.optional && bd.sep.is_some() && !children.iter().any(is_real) {
                        self.list(children, None, "", at + INDENT.len());
                        continue;
                    }
                    // parenthesised lists (`port (` ... `);`) sit one level in
                    // (unless the body says how deep), a hanging one under its field
                    let step = INDENT.len();
                    if let Some(f) = bd.hang {
                        let under = parts.iter().find(|p| p.field == f).map_or(at, |p| p.from as usize);
                        self.list(children, bd.sep, bd.close, under);
                        continue;
                    }
                    let (oind, d) = match bd.depth {
                        _ if bd.inline => (ind.clone(), at),
                        None if bd.sep.is_some() => (" ".repeat(at + step), at + 2 * step),
                        deep => (ind.clone(), at + step * deep.unwrap_or(1)),
                    };
                    // open / close may span several lines and use `{n}`
                    let none = |_: usize| String::new();
                    if !bd.open.is_empty() {
                        for (li, l) in bd.open.split('\n').enumerate() {
                            let line = self.push_sub(format!("{oind}{}", template::subst(l, &b.fields, &none)), n.id, RowKind::Open(bi), li);
                            if li == 0 {
                                open[bi] = Some(line);
                            }
                        }
                    }
                    self.list(children, bd.sep, "", d);
                    if !bd.close.is_empty() {
                        for (li, l) in bd.close.split('\n').enumerate() {
                            let line = self.push_sub(format!("{oind}{}", template::subst(l, &b.fields, &none)), n.id, RowKind::Close(bi), li);
                            if li == 0 {
                                close[bi] = Some(line);
                            }
                        }
                    }
                }
                let footer = if t.footer.is_empty() {
                    None
                } else {
                    let mut s = ind.clone();
                    for seg in t.footer {
                        match seg {
                            Seg::Lit(l) => s.push_str(l),
                            Seg::Mirror(i, p) => mirror(&mut s, b, *i, p),
                            Seg::Field(_) | Seg::Ui(_) | Seg::Work | Seg::Body(..) => {}
                        }
                    }
                    Some(self.push(s, n.id, RowKind::Footer))
                };
                let last = (self.out.lines.len() - 1) as u32;
                self.out.map.insert(n.id, NodeLines { header, header_end, first: header, last, parts, open, close, footer });
            }
        }
    }
}
