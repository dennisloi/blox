//! Instances and the entity they are of: the generic and port map lines
//! made from its declarations, and refreshed when it changes.

use super::App;
use crate::doc::{Node, NodeKind, RowKind};
use crate::template::{self, Ctx};
use std::collections::HashMap;

impl App {
    /// Generic and port maps of the instance at `path`, from its entity:
    /// generics get their default, ports an empty actual, in the groups
    /// (sections) the entity declares them in. The cursor goes to the first
    /// actual.
    pub(crate) fn fill_instance(&mut self, path: &[(usize, usize)]) -> bool {
        self.sync_instance(path, false)
    }

    /// The instance's maps follow its entity again: the actuals already
    /// there stay with their formals, new ports come in (in their group),
    /// formals the entity no longer has go.
    pub(crate) fn refresh_instance(&mut self, path: &[(usize, usize)]) -> bool {
        self.sync_instance(path, true)
    }

    fn sync_instance(&mut self, path: &[(usize, usize)], keep: bool) -> bool {
        let (name, component) = match &self.doc.node(path).kind {
            NodeKind::Block(b) => (b.unit(), b.tpl != "instance"),
            _ => return false,
        };
        // the entity as written (groups and all), else the flat interface
        let (gens, ports, from, count) = if let Some((g, p, from)) = self.entity_nodes(&name, component) {
            let old: Vec<HashMap<String, Node>> = match &self.doc.node(path).kind {
                NodeKind::Block(b) if keep => b.bodies.iter().map(|l| {
                    let mut m = HashMap::new();
                    collect_assocs(l, &mut m);
                    m
                }).collect(),
                _ => vec![HashMap::new(), HashMap::new()],
            };
            let mut count = 0;
            let g = assoc_nodes(&g, true, &old[0], &mut count);
            count = 0;
            let p = assoc_nodes(&p, false, &old[1], &mut count);
            (g, p, from, count)
        } else if let Some((gens, ports, from)) = self.entity_interface(&name) {
            let g: Vec<Node> = gens.iter().map(|(n, d)| Node::block("assoc", &[n.as_str(), d.as_deref().unwrap_or("")], vec![])).collect();
            let p: Vec<Node> = ports.iter().map(|(n, _)| Node::block("assoc", &[n.as_str(), ""], vec![])).collect();
            let c = p.len();
            (g, p, from, c)
        } else {
            return false;
        };
        let had_gens = !gens.is_empty();
        let (dropped, added) = if keep {
            let mut n_old = 0;
            let mut n_kept = 0;
            if let NodeKind::Block(b) = &self.doc.node(path).kind {
                for l in &b.bodies {
                    let mut m = HashMap::new();
                    collect_assocs(l, &mut m);
                    n_old += m.len();
                }
            }
            for l in [&gens, &ports] {
                let mut m = HashMap::new();
                collect_assocs(l, &mut m);
                n_kept += m.len();
            }
            (n_old, n_kept)
        } else {
            (0, 0)
        };
        self.checkpoint();
        if let NodeKind::Block(b) = &mut self.doc.node_mut(path).kind {
            b.bodies[0] = gens;
            b.bodies[1] = ports;
        }
        self.changed();
        if keep {
            self.info(format!("{name}: maps follow the entity again ({count} ports, {from}; {dropped} lines before, {added} now) · u undoes"));
            return true;
        }
        self.info(format!("port map filled from {} {name} ({count} ports, {from}) · Down moves along the actuals", if component { "component" } else { "entity" }));
        let body = if had_gens { 0 } else { 1 };
        if let Some(i) = self.rows.iter().position(|row| row.path.len() == path.len() + 1 && row.path.starts_with(path) && row.path.last().map(|l| l.0) == Some(body) && row.kind == RowKind::Header && matches!(self.doc.node(&row.path).tpl().map(|t| t.id), Some("assoc"))) {
            self.cur.row = i;
            self.cur.field = 1;
            self.cur.ch = usize::MAX;
            self.clamp();
            self.fresh = true;
        }
        true
    }

    /// The generics and ports of entity `name` as written: this document's,
    /// else the file the project's index finds it in (parsed again). Of a
    /// component: its declaration here first.
    fn entity_nodes(&mut self, name: &str, component: bool) -> Option<(Vec<Node>, Vec<Node>, String)> {
        let find = |root: &[Node]| -> Option<(Vec<Node>, Vec<Node>)> {
            root.iter().find_map(|n| match (n.tpl(), &n.kind) {
                (Some(t), NodeKind::Block(b)) if t.id == "entity" && b.fields[0].trim().eq_ignore_ascii_case(name) => Some((b.bodies[0].clone(), b.bodies[1].clone())),
                _ => None,
            })
        };
        fn declared(list: &[Node], name: &str) -> Option<(Vec<Node>, Vec<Node>)> {
            list.iter().find_map(|n| match &n.kind {
                NodeKind::Block(b) if b.tpl == "component" => b.fields[0].trim().eq_ignore_ascii_case(name).then(|| (b.bodies[0].clone(), b.bodies[1].clone())),
                NodeKind::Block(b) => b.bodies.iter().find_map(|l| declared(l, name)),
                NodeKind::Raw(_) => None,
            })
        }
        if let Some((g, p)) = component.then(|| declared(&self.doc.root, name)).flatten().or_else(|| find(&self.doc.root)) {
            return Some((g, p, "this file".into()));
        }
        let file = {
            let idx = self.ws.index();
            idx.entities.get(&name.to_ascii_lowercase())?.file.clone()
        };
        let text = self.text_of_file(&file)?;
        let nodes = crate::import::import(&text);
        let (g, p) = find(&nodes).or_else(|| declared(&nodes, name))?;
        Some((g, p, file.file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_default()))
    }

    /// Generics (with defaults) and ports (with mode and type) of entity
    /// `name`: from this document, else from the project's design index.
    #[allow(clippy::type_complexity)]
    fn entity_interface(&mut self, name: &str) -> Option<(Vec<(String, Option<String>)>, Vec<(String, String)>, String)> {
        for n in &self.doc.root {
            if let (Some(t), NodeKind::Block(b)) = (n.tpl(), &n.kind) {
                if t.id == "entity" && b.fields[0].trim().eq_ignore_ascii_case(name) {
                    let rows = |l: &Vec<Node>| -> Vec<Vec<String>> {
                        l.iter()
                            .filter_map(|c| match &c.kind {
                                NodeKind::Block(cb) if !cb.fields[0].trim().is_empty() && c.tpl().map(|t| !crate::template::is_comment(t)).unwrap_or(false) => Some(cb.fields.iter().map(|f| f.trim().to_string()).collect()),
                                _ => None,
                            })
                            .collect()
                    };
                    // generic: name, type, default; port: name, mode, type
                    let gens = rows(&b.bodies[0]).into_iter().flat_map(|f| split_names(&f[0]).into_iter().map(move |n| (n, f.get(2).filter(|d| !d.is_empty()).cloned()))).collect();
                    let ports = rows(&b.bodies[1]).into_iter().flat_map(|f| split_names(&f[0]).into_iter().map(move |n| (n, format!("{} {}", f.get(1).cloned().unwrap_or_default(), f.get(2).cloned().unwrap_or_default()).trim().to_string()))).collect();
                    return Some((gens, ports, "this file".into()));
                }
            }
        }
        let idx = self.ws.index();
        let e = idx.entities.get(&name.to_ascii_lowercase())?.clone();
        let spell = |n: &str| idx.spelling.get(n).cloned().unwrap_or_else(|| n.to_string());
        let file = e.file.file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_default();
        let gens = e.generics.iter().map(|g| (spell(&g.name), g.default.clone())).collect();
        let ports = e.ports.iter().map(|p| (spell(&p.name), format!("{} {}", p.dir, p.ty).trim().to_string())).collect();
        Some((gens, ports, file))
    }
}

/// The map lines of a list (sections looked into) by formal, lower case.
fn collect_assocs(list: &[Node], out: &mut HashMap<String, Node>) {
    for n in list {
        match (&n.kind, n.tpl()) {
            (NodeKind::Block(b), Some(t)) if t.id == "assoc" => {
                if let Some(f) = b.fields.first() {
                    out.insert(f.trim().to_ascii_lowercase(), n.clone());
                }
            }
            _ => {}
        }
    }
}

/// Map lines for the generics / ports of an entity's declarations, in the
/// same groups. A formal that has a line in `old` keeps its actual (and
/// its end-of-row comment); a generic else takes its default.
fn assoc_nodes(list: &[Node], generic: bool, old: &HashMap<String, Node>, count: &mut usize) -> Vec<Node> {
    let mut out = Vec::new();
    for n in list {
        // the blank rows between groups
        if matches!(&n.kind, NodeKind::Raw(r) if r.trim().is_empty()) && !out.is_empty() {
            out.push(Node::raw(""));
            continue;
        }
        let (NodeKind::Block(b), Some(t)) = (&n.kind, n.tpl()) else { continue };
        if template::is_comment(t) {
            // a group's title stays on top of its lines
            let Some(ct) = template::comment_for(Ctx::Assoc) else { continue };
            let mut c = Node::new_block(ct);
            if let NodeKind::Block(cb) = &mut c.kind {
                cb.fields = b.fields.clone();
            }
            out.push(c);
        } else if matches!(t.id, "port" | "generic") {
            for name in split_names(&b.fields[0]) {
                let default = if generic { b.fields.get(2).map(|d| d.trim().to_string()).unwrap_or_default() } else { String::new() };
                let mut node = Node::block("assoc", &[name.as_str(), default.as_str()], vec![]);
                if let Some(NodeKind::Block(ob)) = old.get(&name.to_ascii_lowercase()).map(|o| &o.kind) {
                    if let NodeKind::Block(nb) = &mut node.kind {
                        nb.fields[1] = ob.fields.get(1).cloned().unwrap_or_default();
                        nb.trail = ob.trail.clone();
                    }
                }
                *count += 1;
                out.push(node);
            }
        }
    }
    out
}

fn split_names(s: &str) -> Vec<String> {
    s.split(',').map(|x| x.trim().to_string()).filter(|x| !x.is_empty()).collect()
}
