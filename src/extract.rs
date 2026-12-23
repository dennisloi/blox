//! Statements of an architecture as a module of their own: what they read
//! and drive becomes its ports, the constants its generics, and what only
//! they use goes along.

use crate::design::Index;
use crate::diagram::nets::{is_clock, is_reset};
use crate::doc::{Block, Doc, Node, NodeKind, Path};
use crate::drivers::{names, target_field};
use crate::template::Cat;
use std::collections::{BTreeSet, HashSet};

pub struct Module {
    /// the new file
    pub root: Vec<Node>,
    /// what goes in the place of the statements
    pub instance: Node,
    /// the declarations that went along
    pub gone: Vec<u64>,
    pub ports: usize,
    pub generics: usize,
}

/// The statements `range` of list `body` of the block at `list`.
pub struct Selection<'a> {
    pub doc: &'a Doc,
    pub idx: &'a Index,
    pub list: &'a Path,
    pub body: usize,
    pub range: std::ops::Range<usize>,
    /// the entity they are of, as written, and the library / use rows of its
    /// file
    pub entity: &'a Block,
    pub context: &'a [Node],
}

pub(crate) fn block(n: &Node) -> Option<&Block> {
    match &n.kind {
        NodeKind::Block(b) => Some(b),
        NodeKind::Raw(_) => None,
    }
}

/// The names a piece of code uses but does not declare, lower case.
#[derive(Default, Debug, Clone)]
pub(crate) struct Uses {
    pub reads: BTreeSet<String>,
    pub writes: BTreeSet<String>,
    /// in a procedure call, an entity that is not known, text: driven or not
    pub maybe: BTreeSet<String>,
    /// what that was
    pub unknown: Option<String>,
}

impl Uses {
    fn all(&self) -> impl Iterator<Item = &String> {
        self.reads.iter().chain(&self.writes).chain(&self.maybe)
    }

    pub fn has(&self, n: &str) -> bool {
        self.reads.contains(n) || self.writes.contains(n) || self.maybe.contains(n)
    }
}

pub(crate) struct Walk<'a> {
    idx: &'a Index,
    bound: Vec<HashSet<String>>,
    /// not looked at
    skip: &'a HashSet<u64>,
    /// blocks whose declarations are not theirs alone
    open: &'a HashSet<u64>,
    pub uses: Uses,
}

/// What a row declares, lower case: with the literals of an enumeration.
pub(crate) fn declared(n: &Node) -> Vec<String> {
    let mut out: Vec<String> = n.decl().map(|d| d.name.split(',').map(|x| x.trim().to_ascii_lowercase()).collect()).unwrap_or_default();
    match block(n) {
        Some(b) if b.tpl == "type" => out.extend(names(&b.fields[1])),
        Some(b) if b.tpl == "attrdecl" => out.push(b.fields[0].trim().to_ascii_lowercase()),
        _ => {}
    }
    out
}

impl<'a> Walk<'a> {
    pub fn new(idx: &'a Index, skip: &'a HashSet<u64>, open: &'a HashSet<u64>) -> Walk<'a> {
        Walk { idx, bound: vec![], skip, open, uses: Uses::default() }
    }

    fn free(&self, text: &str) -> Vec<String> {
        names(text).into_iter().filter(|n| !self.bound.iter().any(|b| b.contains(n))).collect()
    }

    fn read(&mut self, text: &str) {
        self.uses.reads.extend(self.free(text));
    }

    fn maybe(&mut self, text: &str) {
        self.uses.maybe.extend(self.free(text));
    }

    /// `q(i) <= …`, `(a, b) <= …`
    fn write(&mut self, text: &str) {
        let all = names(text);
        let first = if text.trim_start().starts_with('(') { all.len() } else { 1 };
        for (k, n) in all.into_iter().enumerate() {
            if self.free(&n).is_empty() {
                continue;
            }
            if k < first {
                self.uses.writes.insert(n);
            } else {
                self.uses.reads.insert(n);
            }
        }
    }

    fn bind(&mut self, names: impl IntoIterator<Item = String>) {
        if let Some(b) = self.bound.last_mut() {
            b.extend(names);
        }
    }

    pub fn decls(&mut self, list: &[Node]) {
        for n in list {
            let (Some(b), Some(t)) = (block(n), n.tpl()) else {
                if let NodeKind::Raw(s) = &n.kind {
                    self.maybe(s);
                }
                continue;
            };
            if crate::template::is_comment(t) {
                continue;
            }
            if t.cat == Cat::Section {
                self.decls(&b.bodies[0]);
                continue;
            }
            self.bind(declared(n));
            let name = t.declares().map(|_| t.name).or((t.id == "attrdecl").then_some(0));
            for (k, f) in b.fields.iter().enumerate().filter(|(k, _)| Some(*k) != name) {
                // (an attribute's class: `signal`)
                if !(t.id == "attribute" && k == 2 || t.id == "type") {
                    self.read(f);
                }
            }
            self.bound.push(HashSet::new());
            match t.id {
                "function" | "procedure" => {
                    self.decls(&b.bodies[0]);
                    self.decls(&b.bodies[1]);
                    self.list(&b.bodies[2]);
                }
                _ => b.bodies.iter().for_each(|l| self.decls(l)),
            }
            self.bound.pop();
        }
    }

    fn scope(&mut self, n: &Node, own: &str, decls: &[Node], list: &[Node]) {
        let open = self.open.contains(&n.id);
        if !open {
            self.bound.push(names(own).into_iter().collect());
            self.decls(decls);
        }
        self.list(list);
        if !open {
            self.bound.pop();
        }
    }

    pub fn list(&mut self, list: &[Node]) {
        for n in list.iter().filter(|n| !self.skip.contains(&n.id)) {
            let (Some(b), Some(t)) = (block(n), n.tpl()) else {
                if let NodeKind::Raw(s) = &n.kind {
                    self.read(s);
                    self.maybe(s);
                }
                continue;
            };
            let target = target_field(b).or(matches!(t.id, "varassign" | "condvar").then_some(0));
            match t.id {
                _ if crate::template::is_comment(t) => {}
                _ if t.cat == Cat::Section => self.list(&b.bodies[0]),
                _ if b.is_instance() => self.instance(b),
                _ if target.is_some() => {
                    for (k, f) in b.fields.iter().enumerate() {
                        if Some(k) == target {
                            self.write(f);
                        } else {
                            self.read(f);
                        }
                    }
                    self.list(&b.bodies.concat());
                }
                "process" | "seqproc" | "seqproc_all" => {
                    b.fields[1..].iter().for_each(|f| self.read(f));
                    self.scope(n, "", &b.bodies[0], &b.bodies[1..].concat());
                }
                "forgen" => {
                    self.read(&b.fields[2]);
                    self.scope(n, &b.fields[1], &b.bodies[0], &b.bodies[1]);
                }
                "for" => {
                    self.read(&b.fields[2]);
                    self.scope(n, &b.fields[1], &[], &b.bodies[0]);
                }
                "ifgen" => {
                    self.read(&b.fields[1]);
                    self.scope(n, "", &b.bodies[0], &b.bodies[1]);
                    for x in &b.bodies[2] {
                        if let Some(e) = block(x).filter(|e| e.bodies.len() == 2) {
                            e.fields.iter().for_each(|f| self.read(f));
                            self.scope(x, "", &e.bodies[0], &e.bodies[1]);
                        }
                    }
                    self.list(&b.bodies[3]);
                }
                "call" => {
                    let text = b.fields.join(" ");
                    self.read(&text);
                    self.maybe(&text);
                }
                _ => {
                    b.fields.iter().for_each(|f| self.read(f));
                    b.bodies.iter().for_each(|l| self.list(l));
                }
            }
        }
    }

    fn instance(&mut self, b: &Block) {
        if b.tpl != "instance" {
            self.read(&b.unit());
        }
        for x in b.bodies[0].iter().filter_map(block) {
            x.fields.iter().skip(1).for_each(|f| self.read(f));
        }
        let ports = self.idx.entities.get(&b.unit()).map(|e| &e.ports);
        if ports.is_none() {
            self.uses.unknown.get_or_insert(b.fields[1].trim().to_string());
        }
        for x in &b.bodies[1] {
            let Some(a) = block(x).filter(|a| a.tpl == "assoc") else {
                if let NodeKind::Raw(s) = &x.kind {
                    self.maybe(s);
                }
                continue;
            };
            let formal = names(&a.fields[0]);
            let dir = ports.and_then(|p| p.iter().find(|p| formal.iter().any(|f| *f == p.name))).map(|p| p.dir.as_str());
            match dir {
                Some("in") => self.read(&a.fields[1]),
                Some("out" | "buffer") => self.write(&a.fields[1]),
                Some(_) => {
                    self.write(&a.fields[1]);
                    self.read(&a.fields[1]);
                }
                None => {
                    self.read(&a.fields[1]);
                    self.maybe(&a.fields[1]);
                }
            }
        }
    }
}

/// The labels of the statements in a list.
pub(crate) fn labels(list: &[Node], out: &mut Vec<String>) {
    for n in list {
        let Some(b) = block(n) else { continue };
        if n.tpl().and_then(|t| t.field_defs().next()).is_some_and(|f| f.name == "label") {
            out.push(b.fields[0].trim().to_ascii_lowercase());
        }
        b.bodies.iter().for_each(|l| labels(l, out));
    }
}

/// An attribute of labels: `attribute loc of pll_inst : label is …`.
pub(crate) fn of_labels(n: &Node) -> bool {
    block(n).is_some_and(|b| b.tpl == "attribute" && b.fields[2].trim().eq_ignore_ascii_case("label"))
}

/// The rows of a declaration list, those in its sections too.
pub(crate) fn rows<'a>(list: &'a [Node], out: &mut Vec<&'a Node>) {
    for n in list {
        match (block(n), n.tpl()) {
            (Some(b), Some(t)) if t.cat == Cat::Section => rows(&b.bodies[0], out),
            (Some(_), Some(t)) if !crate::template::is_comment(t) => out.push(n),
            _ => {}
        }
    }
}

struct Item<'a> {
    node: &'a Node,
    id: &'static str,
    names: Vec<String>,
    uses: Uses,
}

/// `(7 downto 0)` of a type: its left, its right, and whether it goes down.
pub(crate) fn bounds(ty: &str) -> Option<(String, String, bool)> {
    let inside = ty[ty.find('(')? + 1..].trim_end().strip_suffix(')')?;
    let low = inside.to_ascii_lowercase();
    let (at, len, down) = low.find(" downto ").map(|i| (i, 8, true)).or(low.find(" to ").map(|i| (i, 4, false)))?;
    (!inside.contains(',')).then(|| (inside[..at].trim().to_string(), inside[at + len..].trim().to_string(), down))
}

impl Selection<'_> {
    fn object_type(&self, items: &[Item], name: &str) -> Option<String> {
        let item = items.iter().filter(|i| matches!(i.id, "signal" | "constant" | "variable")).find(|i| i.names.iter().any(|x| x == name)).map(|i| i.node);
        let port = || self.entity.bodies.iter().flatten().find(|n| n.decl().is_some_and(|d| d.is(name)));
        Some(item.or_else(port)?.decl()?.ty().to_string())
    }

    /// A type as it can be written in an entity: `x'range` of another signal
    /// is not allowed there.
    fn plain_type(&self, items: &[Item], ty: &str, depth: usize) -> Result<String, String> {
        let re = regex::Regex::new(r"(?i)\b([a-z]\w*)\s*'\s*(range|length|left|right|high|low)\b").expect("regex");
        let mut out = String::new();
        let mut last = 0;
        for c in re.captures_iter(ty) {
            let Some(of) = self.object_type(items, &c[1].to_ascii_lowercase()) else { continue };
            let of = if depth < 4 { self.plain_type(items, &of, depth + 1)? } else { of };
            let (l, r, down) = bounds(&of).ok_or_else(|| format!("how wide {} is cannot be written in an entity ({ty})", &c[1]))?;
            let (high, low) = if down { (&l, &r) } else { (&r, &l) };
            let plain = |x: &str| x.chars().all(|c| c.is_alphanumeric() || c == '_');
            let one = |x: &str| if plain(x) { x.to_string() } else { format!("({x})") };
            let is = match c[2].to_ascii_lowercase().as_str() {
                "range" => format!("{l} {} {r}", if down { "downto" } else { "to" }),
                "length" => format!("({} - {} + 1)", one(high), one(low)),
                "left" => one(&l),
                "right" => one(&r),
                "high" => one(high),
                _ => one(low),
            };
            let m = c.get(0).expect("all of it");
            out.push_str(&ty[last..m.start()]);
            out.push_str(&is);
            last = m.end();
        }
        out.push_str(&ty[last..]);
        Ok(out)
    }

    pub fn module(&self, name: &str) -> Result<Module, String> {
        let arch = &self.doc.root[self.list[0].1];
        let Some(ab) = block(arch).filter(|b| b.tpl == "architecture") else { return Err("statements of an architecture can be a module".into()) };
        let around: Vec<&Node> = (1..=self.list.len()).map(|k| self.doc.node(&self.list[..k])).collect();
        let list = &self.doc.list(self.list, self.body)[self.range.clone()];
        let chosen: HashSet<u64> = list.iter().map(|n| n.id).collect();
        let open: HashSet<u64> = around.iter().map(|n| n.id).collect();
        let none = HashSet::new();
        let uses = |f: &dyn Fn(&mut Walk), skip, open| {
            let mut w = Walk::new(self.idx, skip, open);
            f(&mut w);
            w.uses
        };
        let inside = uses(&|w| w.list(list), &none, &none);
        let outside = uses(&|w| w.list(&ab.bodies[1]), &chosen, &open);

        // what is declared around, the nearest first
        let mut all = Vec::new();
        for n in around.iter().rev() {
            if let Some(b) = block(n).filter(|b| b.bodies.len() > 1) {
                rows(&b.bodies[0], &mut all);
            }
        }
        let items: Vec<Item> = all.into_iter().filter_map(|n| Some(Item { node: n, id: n.tpl()?.id, names: declared(n), uses: uses(&|w| w.decls(std::slice::from_ref(n)), &none, &none) })).collect();
        let find = |n: &str| items.iter().position(|i| i.id != "attribute" && i.names.iter().any(|x| x == n));
        let said = |i: &Item| i.node.decl().map_or(i.names[0].clone(), |d| d.name.to_string());

        let mut mine = Vec::new();
        labels(list, &mut mine);

        // what the statements need, and what that needs
        let mut need: BTreeSet<usize> = BTreeSet::new();
        let mut outer: BTreeSet<String> = BTreeSet::new();
        let mut writes = inside.writes.clone();
        let mut open_names: Vec<String> = inside.all().cloned().collect();
        while let Some(n) = open_names.pop() {
            match find(&n) {
                Some(k) => {
                    if need.insert(k) {
                        open_names.extend(items[k].uses.all().cloned());
                    }
                    // (through another name for it)
                    if items[k].id == "alias" && writes.contains(&n) {
                        writes.extend(block(items[k].node).and_then(|b| names(&b.fields[2]).into_iter().next()));
                    }
                }
                None => {
                    outer.insert(n);
                }
            }
        }

        // what nothing else uses goes along; the attributes of those too
        let mut moved: BTreeSet<usize> = need.iter().copied().filter(|k| !items[*k].names.iter().any(|n| outside.has(n))).collect();
        let mut forced: BTreeSet<usize> = BTreeSet::new();
        let (ports, generics) = loop {
            let of = |i: &Item| block(i.node).map(|b| names(&b.fields[1])).unwrap_or_default();
            let specs: Vec<usize> = (0..items.len()).filter(|k| items[*k].id == "attribute").filter(|k| {
                let l = of(&items[*k]);
                let goes = |n: &String| if of_labels(items[*k].node) { mine.contains(n) } else { find(n).is_some_and(|k| moved.contains(&k)) };
                !l.is_empty() && l.iter().all(goes)
            }).collect();
            moved.extend(specs.iter().copied());
            for k in &specs {
                for n in items[*k].uses.all().filter_map(|n| find(n)) {
                    if need.insert(n) && !items[n].names.iter().any(|x| outside.has(x)) {
                        moved.insert(n);
                    }
                }
            }
            let stays: Vec<usize> = moved.iter().copied().filter(|k| forced.contains(k) || (0..items.len()).any(|o| !moved.contains(&o) && o != *k && items[*k].names.iter().any(|n| items[o].uses.has(n)))).collect();
            if !stays.is_empty() {
                stays.iter().for_each(|k| {
                    moved.remove(k);
                });
                continue;
            }

            let mut ports: Vec<Port> = Vec::new();
            let mut generics: Vec<Node> = Vec::new();
            let mut wanted: Vec<String> = Vec::new();
            for &k in need.iter().filter(|k| !moved.contains(k)) {
                let i = &items[k];
                let (Some(d), true) = (i.node.decl(), matches!(i.id, "signal" | "constant" | "variable")) else { continue };
                let ty = self.plain_type(&items, d.ty(), 0)?;
                wanted.extend(names(&ty));
                for n in d.name.split(',').map(str::trim).filter(|n| inside.has(&n.to_ascii_lowercase()) || writes.contains(&n.to_ascii_lowercase()) || need.iter().any(|k| items[*k].uses.has(&n.to_ascii_lowercase()))) {
                    let low = n.to_ascii_lowercase();
                    match i.id {
                        "constant" => generics.push(Node::block("generic", &[n, &ty, ""], vec![])),
                        "variable" => return Err(format!("the shared variable {n} is used outside of the selection too")),
                        _ => {
                            let there = outside.writes.contains(&low);
                            if writes.contains(&low) && there {
                                return Err(format!("{n} is driven in the selection and outside of it"));
                            }
                            if !writes.contains(&low) && inside.maybe.contains(&low) && !there && outside.maybe.contains(&low) {
                                let what = inside.unknown.as_deref().unwrap_or("what it is given to");
                                return Err(format!("whether {n} goes in or out is not known: {what} is not in the project"));
                            }
                            let drives = writes.contains(&low) || inside.maybe.contains(&low) && !there && !outside.maybe.contains(&low);
                            ports.push(Port { of: n.into(), mode: if drives { "out" } else { "in" }.into(), ty: ty.clone(), init: d.value().into(), trail: block(i.node).and_then(|b| b.trail.clone()), signal: true });
                        }
                    }
                }
            }
            let mut mine = Vec::new();
            self.entity.bodies.iter().for_each(|l| rows(l, &mut mine));
            for n in mine.iter().filter(|n| n.tpl().is_some_and(|t| t.id == "port")) {
                let Some(d) = n.decl() else { continue };
                for x in d.name.split(',').map(str::trim).filter(|x| outer.contains(&x.to_ascii_lowercase())) {
                    let low = x.to_ascii_lowercase();
                    let mode = d.mode().to_ascii_lowercase();
                    let drives = writes.contains(&low) || inside.maybe.contains(&low) && mode != "in" && !outside.writes.contains(&low);
                    if drives && outside.writes.contains(&low) && mode != "inout" {
                        return Err(format!("{x} is driven in the selection and outside of it"));
                    }
                    let ty = self.plain_type(&items, d.ty(), 0)?;
                    wanted.extend(names(&ty));
                    ports.push(Port { of: x.into(), mode: if drives { mode } else { "in".into() }, ty, init: String::new(), trail: block(n).and_then(|b| b.trail.clone()), signal: false });
                }
            }
            // (what the entity needs has to be a generic, or in a package)
            for n in &wanted {
                let Some(k) = find(n) else {
                    outer.insert(n.clone());
                    continue;
                };
                match items[k].id {
                    "constant" => {
                        need.insert(k);
                        forced.insert(k);
                    }
                    _ => return Err(format!("a port would be of {}, which is declared in the architecture: select what uses it too, or put it in a package", said(&items[k]))),
                }
            }
            if forced.iter().any(|k| moved.contains(k) || !generics.iter().any(|g| g.decl().is_some_and(|d| items[*k].names.contains(&d.name.to_ascii_lowercase())))) {
                // (a constant only the ports use)
                let missing: Vec<usize> = forced.iter().copied().filter(|k| !moved.contains(k)).collect();
                for k in &missing {
                    let Some(d) = items[*k].node.decl() else { continue };
                    if !generics.iter().any(|g| g.decl().is_some_and(|x| x.is(d.name))) {
                        generics.push(Node::block("generic", &[d.name, &self.plain_type(&items, d.ty(), 0)?, ""], vec![]));
                    }
                }
                if forced.iter().any(|k| moved.contains(k)) {
                    continue;
                }
            }
            for n in mine.iter().filter(|n| n.tpl().is_some_and(|t| t.id == "generic")) {
                let Some(d) = n.decl() else { continue };
                for x in d.name.split(',').map(str::trim).filter(|x| outer.contains(&x.to_ascii_lowercase())) {
                    // (a default of its own only when it stands alone)
                    let default = if names(d.value()).is_empty() { d.value() } else { "" };
                    generics.push(Node::block("generic", &[x, d.ty(), default], vec![]));
                }
            }
            for b in around.iter().filter_map(|n| block(n)).filter(|b| b.tpl == "forgen" && outer.contains(&b.fields[1].trim().to_ascii_lowercase())) {
                generics.push(Node::block("generic", &[b.fields[1].trim(), "natural", ""], vec![]));
            }
            break (ports, generics);
        };
        self.write(name, ab, &items, &need, &moved, ports, generics, &inside)
    }

    #[allow(clippy::too_many_arguments)]
    fn write(&self, name: &str, ab: &Block, items: &[Item], need: &BTreeSet<usize>, moved: &BTreeSet<usize>, mut ports: Vec<Port>, generics: Vec<Node>, inside: &Uses) -> Result<Module, String> {
        let mut list: Vec<Node> = self.doc.list(self.list, self.body)[self.range.clone()].to_vec();
        list.iter_mut().for_each(|n| n.reid());
        let order = |p: &Port| (if is_clock(&p.of) { 0 } else if is_reset(&p.of) { 1 } else if p.mode == "in" { 2 } else if p.mode == "inout" { 3 } else { 4 }, !p.signal as usize);
        ports.sort_by_key(|p| (order(p).0, 1 - order(p).1));

        // the declarations in the order they had: those nearest are last
        let mut decls: Vec<Node> = Vec::new();
        let mut places: Vec<usize> = need.iter().chain(moved).copied().collect::<BTreeSet<_>>().into_iter().filter(|k| moved.contains(k) || !matches!(items[*k].id, "signal" | "constant" | "variable")).collect();
        places.sort_by_key(|k| self.doc.path_of(items[*k].node.id));
        for k in places {
            let mut n = items[k].node.clone();
            n.reid();
            decls.push(n);
        }

        // `_i` and `_o` where the entity has them
        let mut taken: HashSet<String> = inside.all().cloned().chain(items.iter().flat_map(|i| i.names.clone())).chain(ports.iter().map(|p| p.of.to_ascii_lowercase())).collect();
        let theirs: Vec<String> = self.entity.bodies.get(1).into_iter().flatten().filter_map(|n| n.decl()).map(|d| d.name.to_ascii_lowercase()).collect();
        let suffixed = theirs.iter().filter(|n| ["_i", "_o", "_io"].iter().any(|e| n.ends_with(e))).count() * 2 >= theirs.len().max(1);
        let mut rows = Vec::new();
        let mut maps = Vec::new();
        let mut assigns = Vec::new();
        for p in &ports {
            let low = p.of.to_ascii_lowercase();
            let end = match p.mode.as_str() {
                "in" => "_i",
                "inout" => "_io",
                _ => "_o",
            };
            let stem = ["_s", "_i", "_o"].iter().find_map(|e| low.ends_with(e).then(|| &p.of[..p.of.len() - 2])).filter(|s| !s.is_empty()).unwrap_or(&p.of);
            let new = format!("{stem}{end}");
            let port = if suffixed && !low.ends_with(end) && taken.insert(new.to_ascii_lowercase()) { new } else { p.of.clone() };
            // one that is read too keeps its signal
            let own = port != p.of && p.mode != "in" && (inside.reads.contains(&low) || inside.maybe.contains(&low));
            if own {
                decls.push(Node::block("signal", &[&p.of, &p.ty, &p.init], vec![]));
                assigns.push(Node::block("assign", &[&port, &p.of], vec![]));
            } else if port != p.of {
                crate::app::rename::rename_in(&mut list, 0, &p.of, &port);
                crate::app::rename::rename_in(&mut decls, 0, &p.of, &port);
            }
            let init = if own || p.mode == "in" { "" } else { &p.init };
            let mut row = Node::block("port", &[&port, &p.mode, &p.ty, init], vec![]);
            if let NodeKind::Block(b) = &mut row.kind {
                b.trail = p.trail.clone();
            }
            rows.push(row);
            maps.push(Node::block("assoc", &[&port, &p.of], vec![]));
        }
        while list.last().is_some_and(|n| matches!(&n.kind, NodeKind::Raw(s) if s.trim().is_empty())) {
            list.pop();
        }
        if !assigns.is_empty() {
            list.push(Node::raw(""));
            list.extend(assigns);
        }

        let mut context: Vec<Node> = Vec::new();
        for n in self.context.iter().chain(&self.doc.root).filter(|n| n.tpl().is_some_and(|t| matches!(t.id, "library" | "use" | "context"))) {
            let same = |x: &Node| matches!((block(x), block(n)), (Some(a), Some(b)) if a.tpl == b.tpl && a.fields.iter().zip(&b.fields).all(|(a, b)| a.trim().eq_ignore_ascii_case(b.trim())));
            if !context.iter().any(same) {
                context.push(n.clone());
            }
        }
        if rows.is_empty() {
            return Err("nothing goes in or out of what is selected".into());
        }
        let count = (rows.len(), generics.len());
        let given = generics.iter().filter_map(|g| g.decl()).map(|d| Node::block("assoc", &[d.name, d.name], vec![])).collect();
        let mut root = context;
        if !root.is_empty() {
            root.push(Node::raw(""));
        }
        root.push(Node::block("entity", &[name], vec![generics, rows]));
        root.push(Node::raw(""));
        root.push(Node::block("architecture", &[ab.fields[0].trim(), name], vec![decls, list]));
        root.iter_mut().for_each(|n| n.reid());
        let instance = Node::block("instance", &[&label(ab, name), name], vec![given, maps]);
        Ok(Module { root, instance, gone: moved.iter().map(|k| items[*k].node.id).collect(), ports: count.0, generics: count.1 })
    }
}

struct Port {
    /// the signal or port it is connected to
    of: String,
    mode: String,
    ty: String,
    init: String,
    trail: Option<String>,
    signal: bool,
}

/// `u_name`, `name_inst`: as the other instances of the architecture.
fn label(ab: &Block, name: &str) -> String {
    let mut labels = Vec::new();
    fn all(list: &[Node], out: &mut Vec<String>) {
        for b in list.iter().filter_map(block) {
            if b.is_instance() {
                out.push(b.fields[0].trim().to_ascii_lowercase());
            }
            b.bodies.iter().for_each(|l| all(l, out));
        }
    }
    all(&ab.bodies[1], &mut labels);
    let starts = |x: &str| labels.iter().any(|l| l.starts_with(x));
    let ends = |x: &str| labels.iter().any(|l| l.ends_with(x));
    let new = if ends("_inst") && !starts("u_") {
        format!("{name}_inst")
    } else if starts("i_") && !starts("u_") {
        format!("i_{name}")
    } else {
        format!("u_{name}")
    };
    (0..).map(|n| if n == 0 { new.clone() } else { format!("{new}{}", n + 1) }).find(|l| !labels.contains(&l.to_ascii_lowercase())).unwrap_or(new)
}
