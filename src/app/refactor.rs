//! `:extract` / `:inline`: statements to a module of their own (extract.rs),
//! and an instance's back in its place (inline.rs).

use super::App;
use crate::doc::{Block, Node, NodeKind, Path, RowKind};
use crate::extract::{block, Selection};
use crate::inline::Instance;

fn n_of(n: usize, what: &str) -> String {
    format!("{n} {what}{}", if n == 1 { "" } else { "s" })
}

/// What the instances in a list are of.
fn instances(list: &[Node], out: &mut Vec<String>) {
    for b in list.iter().filter_map(block) {
        if b.is_instance() {
            out.push(b.unit());
        }
        b.bodies.iter().for_each(|l| instances(l, out));
    }
}

impl App {
    /// `:extract <name>`: the selected statements (else the one at the
    /// cursor) of an architecture.
    pub(super) fn extract(&mut self, name: Option<&str>) {
        let rows = self.visual_range().unwrap_or((self.cur.row, self.cur.row));
        let Some(name) = name.map(str::trim).filter(|n| !n.is_empty()) else {
            // (the selection stays while the name is typed)
            return self.prompt_command("extract ");
        };
        self.stop_visual();
        let ident = name.chars().next().is_some_and(|c| c.is_ascii_alphabetic()) && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
        if !ident {
            return self.error(format!("{name} is no name for an entity"));
        }
        let Some((list, body, range)) = self.statements_in(rows.0, rows.1) else { return self.error("no statements of an architecture selected (a process, an assignment, an instance …)") };
        let _ = self.ws.index();
        if self.ws.index_now().entities.contains_key(&name.to_ascii_lowercase()) {
            return self.error(format!("there is an entity {name} already"));
        }
        let Some((entity, context)) = self.entity_of_arch(list[0].1) else { return self.error("the entity of this architecture is not known: open the project") };
        let made = Selection { doc: &self.doc, idx: self.ws.index_now(), list: &list, body, range: range.clone(), entity: &entity, context: &context }.module(name);
        let m = match made {
            Ok(m) => m,
            Err(e) => return self.error(e),
        };
        let to = self.file.as_ref().map(|f| f.with_file_name(format!("{name}.vhd")));
        if to.as_ref().is_some_and(|t| t.exists()) {
            return self.error(format!("{name}.vhd is there already"));
        }

        // (two files that each need the other have no order to compile in)
        let mut units = Vec::new();
        instances(&m.root, &mut units);
        let circle = units.into_iter().find(|u| self.doc.root.iter().filter_map(block).any(|b| b.tpl == "entity" && b.fields[0].trim().eq_ignore_ascii_case(u)));

        self.checkpoint();
        let id = m.instance.id;
        self.doc.list_mut(&list, body).splice(range, [m.instance]);
        for id in &m.gone {
            if let Some(p) = self.doc.path_of(*id) {
                self.doc_remove(&p);
            }
        }
        self.changed();
        if let Some(p) = self.doc.path_of(id) {
            self.focus(&p, RowKind::Header, 0, 0);
        }
        // the new file: a buffer, written with :w
        let here = self.active;
        match &to {
            Some(t) => self.open_file(&t.display().to_string()),
            None => {
                self.new_buffer();
            }
        }
        self.checkpoint();
        self.doc.root = m.root;
        self.changed();
        self.switch_buffer(here);
        let along = if m.gone.is_empty() { String::new() } else { format!(", {} went along", n_of(m.gone.len(), "declaration")) };
        let listed = match (&self.ws.project, &to) {
            (Some(p), Some(_)) if p.vhdl_ls.is_some() => " (␣Pl has the project's files)",
            _ => "",
        };
        let both = if self.autosave { "" } else { " · :wa writes both" };
        let made = to.as_ref().and_then(|t| t.file_name()).map_or("a new buffer".into(), |f| f.to_string_lossy().to_string());
        let circle = circle.map(|u| format!(" · it uses {u}, of this file: {u} needs a file of its own to compile them in order")).unwrap_or_default();
        self.info(format!("{made}: {}, {}{along} · gi goes there{both}{listed}{circle}", n_of(m.ports, "port"), n_of(m.generics, "generic")));
    }

    /// The statements of an architecture (or of a generate in it) that rows
    /// `a` to `b` are in: their list, and which.
    fn statements_in(&self, a: usize, b: usize) -> Option<(Path, usize, std::ops::Range<usize>)> {
        let concurrent = |p: &Path| {
            (2..=p.len()).rev().map(|k| p[..k].to_vec()).find(|p| {
                let (list, body) = (&p[..p.len() - 1], p[p.len() - 1].0);
                block(self.doc.node(list)).is_some_and(|b| matches!((b.tpl.as_str(), body), ("architecture" | "forgen" | "ifgen" | "elsifgen" | "elsegen", 1) | ("ifgen", 3)))
            })
        };
        let all: Vec<Path> = self.nodes_in_rows(a, b).iter().map(concurrent).collect::<Option<_>>()?;
        let first = all.first()?;
        let (list, body) = (first[..first.len() - 1].to_vec(), first[first.len() - 1].0);
        // (all in one list: that of the outermost)
        let at: Option<Vec<usize>> = all.iter().map(|p| p.starts_with(&list).then(|| p[list.len()]).filter(|x| x.0 == body).map(|x| x.1)).collect();
        let at = at?;
        let (mut from, mut to) = (*at.iter().min()?, *at.iter().max()? + 1);
        let nodes = self.doc.list(&list, body);
        while to > from + 1 && nodes[to - 1].is_trivially_empty() {
            to -= 1;
        }
        while from + 1 < to && nodes[from].is_trivially_empty() {
            from += 1;
        }
        nodes[from..to].iter().any(|n| n.tpl().is_some_and(|t| !crate::template::is_comment(t))).then_some((list, body, from..to))
    }

    /// The entity of the architecture that is root node `i`, as written, and
    /// the library and use rows of its file.
    fn entity_of_arch(&self, i: usize) -> Option<(Block, Vec<Node>)> {
        let ab = block(&self.doc.root[i]).filter(|b| b.tpl == "architecture")?;
        let name = crate::widths::entity_of(&self.doc, ab, i);
        let of = |root: &[Node]| root.iter().filter_map(block).find(|b| b.tpl == "entity" && b.fields[0].trim().eq_ignore_ascii_case(&name)).cloned();
        if let Some(e) = of(&self.doc.root) {
            return Some((e, vec![]));
        }
        let file = self.ws.index_now().entities.get(&name).filter(|e| !e.component)?.file.clone();
        let root = crate::import::import(&self.text_of_file(&file)?);
        let e = of(&root)?;
        Some((e, root.into_iter().filter(|n| matches!(&n.kind, NodeKind::Block(b) if matches!(b.tpl.as_str(), "library" | "use" | "context"))).collect()))
    }

    /// `:inline`: the instance at the cursor, its module's declarations and
    /// statements in its place.
    pub(super) fn inline(&mut self) {
        let Some(path) = self.row().and_then(|r| (1..=r.path.len()).rev().map(|k| r.path[..k].to_vec()).find(|p| self.doc.node(p).is_instance())) else { return self.error("no instance here") };
        let _ = self.ws.index();
        let unit = block(self.doc.node(&path)).map(|b| b.unit()).unwrap_or_default();
        let Some((entity, arch, context)) = self.module_of(&unit) else { return self.error(format!("the architecture of {unit} is not known: a primitive, or not in the project")) };
        let made = Instance { doc: &self.doc, idx: self.ws.index_now(), path: &path, entity: &entity, arch: &arch }.inline();
        let m = match made {
            Ok(m) => m,
            Err(e) => return self.error(format!("{unit}: {e}")),
        };
        self.checkpoint();
        let first = m.statements.iter().find(|n| n.tpl().is_some_and(|t| !crate::template::is_comment(t))).map(|n| n.id);
        let (body, at) = path[path.len() - 1];
        let list = path[..path.len() - 1].to_vec();
        self.doc.list_mut(&list, body).splice(at..=at, m.statements);
        // the declarations: of the generate it is in, else the architecture's
        let region = (1..=list.len()).rev().map(|k| list[..k].to_vec()).find(|p| {
            let k = p.len();
            let last = if k == list.len() { body } else { list[k].0 };
            last == 1 && block(self.doc.node(p)).is_some_and(|b| matches!(b.tpl.as_str(), "architecture" | "forgen" | "ifgen" | "elsifgen" | "elsegen"))
        });
        if let Some(r) = region {
            let l = self.doc.list_mut(&r, 0);
            let end = l.iter().rposition(|n| !n.is_trivially_empty()).map_or(0, |i| i + 1);
            l.splice(end..end, m.decls);
        }
        // what its file uses and this one does not
        let is_context = |n: &Node| n.tpl().is_some_and(|t| matches!(t.id, "library" | "use" | "context"));
        let same = |a: &Node, b: &Node| matches!((block(a), block(b)), (Some(a), Some(b)) if a.tpl == b.tpl && a.fields.iter().zip(&b.fields).all(|(a, b)| a.trim().eq_ignore_ascii_case(b.trim())));
        for mut n in context {
            if !self.doc.root.iter().any(|x| same(x, &n)) {
                let at = self.doc.root[..list[0].1].iter().rposition(is_context).map_or(0, |i| i + 1);
                n.reid();
                self.doc.root.insert(at, n);
            }
        }
        self.changed();
        if let Some(p) = first.and_then(|id| self.doc.path_of(id)) {
            self.focus(&p, RowKind::Header, 0, 0);
        }
        let mut said = vec![format!("{unit} is in its place")];
        if !m.renamed.is_empty() {
            said.push(format!("in use already: {}", m.renamed.iter().map(|(a, b)| format!("{a} is {b}")).collect::<Vec<_>>().join(", ")));
        }
        if m.between > 0 {
            said.push(format!("{} in between", n_of(m.between, "signal")));
        }
        let _ = self.ws.index();
        let others: usize = self.ws.index_now().archs.values().flat_map(|a| &a.insts).filter(|i| i.unit == unit).count();
        said.push(if others == 0 { "nothing else uses it".into() } else { format!("{} of it left", n_of(others, "instance")) });
        self.info(format!("{} · u undoes it", said.join(" · ")));
    }

    /// An entity and its architecture as written, and what their files use.
    fn module_of(&self, unit: &str) -> Option<(Block, Block, Vec<Node>)> {
        let idx = self.ws.index_now();
        let (e, a) = (idx.entities.get(unit).filter(|e| !e.component)?, idx.archs.get(unit)?);
        let read = |f: &std::path::Path| Some(crate::import::import(&self.text_of_file(f)?));
        let mut root = read(&e.file)?;
        if a.file != e.file {
            root.extend(read(&a.file)?);
        }
        let entity = root.iter().filter_map(block).find(|b| b.tpl == "entity" && b.fields[0].trim().eq_ignore_ascii_case(unit))?.clone();
        let arch = root.iter().filter_map(block).filter(|b| b.tpl == "architecture" && b.fields[1].trim().eq_ignore_ascii_case(unit)).find(|b| b.fields[0].trim().eq_ignore_ascii_case(&a.name))?.clone();
        root.retain(|n| n.tpl().is_some_and(|t| matches!(t.id, "library" | "use" | "context")));
        Some((entity, arch, root))
    }
}
