//! Renaming a declaration (a signal, port, constant, variable, generic,
//! parameter): when its name has been edited, every use of it follows, where
//! it can be used (a variable: in its process, a parameter: in its function).

use super::{App, Mode};
use crate::doc::{Doc, Node, NodeKind, Path, RowKind};
use crate::template::{Cat, Ctx, Declares};

/// `text` with the identifier `from` (any case) replaced by `to`: not inside
/// strings / character literals / comments, not a record field (`.from`) or
/// an attribute (`'from`).
pub fn replace_ident(text: &str, from: &str, to: &str) -> (String, usize) {
    let b = text.as_bytes();
    let mut out = String::new();
    let (mut i, mut last, mut n) = (0, 0, 0);
    while i < b.len() {
        let c = b[i];
        if c == b'"' {
            i += 1;
            while i < b.len() && b[i] != b'"' {
                i += 1;
            }
            i += 1;
        } else if c == b'\\' {
            // an extended identifier: another name than the plain one
            i += 1;
            while i < b.len() && b[i] != b'\\' {
                i += 1;
            }
            i += 1;
        } else if c == b'-' && b.get(i + 1) == Some(&b'-') {
            break;
        } else if c == b'\'' && b.get(i + 2) == Some(&b'\'') {
            i += 3;
        } else if c.is_ascii_alphabetic() {
            let s = i;
            while i < b.len() && (b[i].is_ascii_alphanumeric() || b[i] == b'_') {
                i += 1;
            }
            let after_dot_or_tick = s > 0 && (b[s - 1] == b'.' || b[s - 1] == b'\'');
            if !after_dot_or_tick && text[s..i].eq_ignore_ascii_case(from) {
                out.push_str(&text[last..s]);
                out.push_str(to);
                last = i;
                n += 1;
            }
        } else if c.is_ascii_digit() {
            // based literals (16#FF#) are not names
            while i < b.len() && (b[i].is_ascii_alphanumeric() || b[i] == b'_' || b[i] == b'#') {
                i += 1;
            }
        } else {
            i += 1;
        }
    }
    out.push_str(&text[last..]);
    (out, n)
}

/// Does the block declare `name` itself (its parameters, declarations,
/// ports)? Then a use of it inside means that one.
fn declares(node: &Node, name: &str) -> bool {
    fn in_list(l: &[Node], name: &str) -> bool {
        l.iter().any(|n| match (&n.kind, n.tpl()) {
            (NodeKind::Block(b), Some(t)) if t.cat == Cat::Section => in_list(&b.bodies[0], name),
            _ => n.decl().is_some_and(|d| d.is(name)),
        })
    }
    let (NodeKind::Block(b), Some(t)) = (&node.kind, node.tpl()) else { return false };
    t.cat != Cat::Section && b.bodies.iter().zip(t.bodies).any(|(l, d)| matches!(d.ctx, Ctx::Generic | Ctx::Port | Ctx::Param | Ctx::Decl) && in_list(l, name))
}

/// The blocks the declaration at `path` can be used in (none: all of the
/// file, it is a package's).
fn scope_of(doc: &Doc, path: &[(usize, usize)]) -> Vec<Path> {
    let Some(k) = (1..path.len()).rev().find(|&k| doc.node(&path[..k]).tpl().is_some_and(|t| t.cat != Cat::Section)) else { return Vec::new() };
    let around = doc.node(&path[..k]);
    let NodeKind::Block(b) = &around.kind else { return Vec::new() };
    let mut out = vec![path[..k].to_vec()];
    match b.tpl.as_str() {
        "package" => return Vec::new(),
        // an entity's: its architectures too
        "entity" => {
            for (i, n) in doc.root.iter().enumerate() {
                if let NodeKind::Block(a) = &n.kind {
                    let of = a.fields.get(1).map(|f| f.trim()).filter(|f| !f.is_empty()).or(doc.entity_before(i));
                    if a.tpl == "architecture" && of.is_some_and(|e| e.eq_ignore_ascii_case(b.fields[0].trim())) {
                        out.push(vec![(0, i)]);
                    }
                }
            }
        }
        _ => {}
    }
    out
}

/// `rename_in` over a scope; the count of uses renamed.
fn rename_scope(doc: &mut Doc, scope: &[Path], skip: u64, from: &str, to: &str) -> usize {
    if scope.is_empty() {
        return rename_in(&mut doc.root, skip, from, to);
    }
    let mut n = 0;
    for p in scope {
        // (the architecture of a port's entity may have its own of that name)
        let node = doc.node(p);
        let own = matches!(&node.kind, NodeKind::Block(b) if b.tpl == "architecture") && p != &scope[0] && declares(node, from);
        if let (false, NodeKind::Block(b)) = (own, &mut doc.node_mut(p).kind) {
            for l in &mut b.bodies {
                n += rename_in(l, skip, from, to);
            }
        }
    }
    n
}

pub(crate) fn rename_in(list: &mut [Node], skip: u64, from: &str, to: &str) -> usize {
    let mut n = 0;
    for node in list {
        // its own declaration, a block with another one of that name
        if node.id == skip || declares(node, from) {
            continue;
        }
        let name = node.tpl().filter(|t| t.declares().is_some()).map(|t| t.name);
        let comment = node.tpl().map(crate::template::is_comment).unwrap_or(false);
        match &mut node.kind {
            NodeKind::Raw(s) => {
                let (t, k) = replace_ident(s, from, to);
                if k > 0 {
                    *s = t;
                    n += k;
                }
            }
            NodeKind::Block(b) => {
                if !comment {
                    let tpl = b.tpl.clone();
                    for (fi, f) in b.fields.iter_mut().enumerate() {
                        // other declarations' names and labels stay
                        if name == Some(fi) || fi == 0 && (matches!(tpl.as_str(), "element" | "process" | "seqproc" | "seqproc_all" | "combproc" | "instance" | "compinst" | "plaininst" | "entity" | "architecture")) {
                            continue;
                        }
                        // a port map's formal is the other entity's port
                        if fi == 0 && tpl == "assoc" {
                            continue;
                        }
                        let (t, k) = replace_ident(f, from, to);
                        if k > 0 {
                            *f = t;
                            n += k;
                        }
                    }
                }
                for body in &mut b.bodies {
                    n += rename_in(body, skip, from, to);
                }
            }
        }
    }
    n
}

impl App {
    /// An entity renamed: its architectures (`architecture rtl of <it>`)
    /// follow; `end entity <it>;` already shows its name. A name being
    /// retyped (empty for a moment) keeps the last one.
    pub(super) fn sync_entity_names(&mut self) {
        let block = |n: &Node, tpl: &str| match &n.kind {
            NodeKind::Block(b) if b.tpl == tpl => Some(b.fields.first().map(|f| f.trim().to_string()).unwrap_or_default()),
            _ => None,
        };
        let entities: Vec<(u64, String)> = self.doc.root.iter().filter_map(|n| block(n, "entity").map(|name| (n.id, name))).collect();
        for (id, name) in &entities {
            if name.is_empty() {
                continue;
            }
            if let Some(old) = self.entity_names.get(id).filter(|o| !o.eq_ignore_ascii_case(name)).cloned() {
                for n in self.doc.root.iter_mut() {
                    if let NodeKind::Block(b) = &mut n.kind {
                        if b.tpl == "architecture" && b.fields.get(1).map(|f| f.trim().eq_ignore_ascii_case(&old)).unwrap_or(false) {
                            b.fields[1] = name.clone();
                        }
                    }
                }
            }
            // node ids are unique over every buffer: kept across buffer switches
            self.entity_names.insert(*id, name.clone());
        }
    }

    /// The name field of a declaration under the cursor: (its node, the name).
    fn decl_name_here(&self) -> Option<(u64, String)> {
        let r = self.row()?;
        let n = self.doc.node(&r.path);
        let t = n.tpl().filter(|t| t.declares() == Some(Declares::Object))?;
        let NodeKind::Block(b) = &n.kind else { return None };
        (r.kind == RowKind::Header && self.cur.field == t.name).then(|| (n.id, b.fields[t.name].trim().to_string()))
    }

    /// Before a key: remember the name of the declaration being edited.
    pub(crate) fn rename_track_start(&mut self) {
        if self.rename_track.is_none() {
            self.rename_track = self.decl_name_here().filter(|(_, n)| !n.is_empty() && !n.contains(',')).map(|(id, n)| (id, n, false));
        }
    }

    /// After a key / click: done with that name (out of insert mode or off
    /// the field)? Then its uses follow the new one.
    pub(crate) fn rename_track_end(&mut self) {
        let Some((id, old, typed)) = self.rename_track.clone() else { return };
        let still = self.mode == Mode::Insert && self.decl_name_here().map(|(i, _)| i == id).unwrap_or(false);
        if still {
            // typed in: a rename when it is done
            self.rename_track = Some((id, old, true));
            return;
        }
        self.rename_track = None;
        // an undo / redo puts names back: nothing to follow. Otherwise a name
        // changed out of insert mode (r, x, ~, D, a visual u / U…) is a rename
        // like a typed one; a paste of rows or a move leaves the name as it is.
        if !typed && self.undo_key {
            return;
        }
        let Some(path) = self.doc.path_of(id) else { return };
        let new = self.doc.node(&path).decl().map(|d| d.name.to_string()).unwrap_or_default();
        let valid = new.chars().next().map(|c| c.is_ascii_alphabetic()).unwrap_or(false) && new.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
        // a new declaration has nothing to rename
        if new.eq_ignore_ascii_case(&old) || !valid || old.trim().is_empty() {
            return;
        }
        // a name something else here already has: left alone
        let scope = scope_of(&self.doc, &path);
        let mut taken = self.doc.names_at(&path).iter().any(|d| d.node.id != id && d.is(&new));
        for p in &scope {
            Doc { root: vec![self.doc.node(p).clone()], ..Default::default() }.walk(&mut |n| {
                taken |= n.id != id && n.decl().is_some_and(|d| d.object() && d.is(&new));
            });
        }
        if taken {
            self.error(format!("{new} is declared already: the uses of {old} were not renamed"));
            return;
        }
        // nothing uses it: no undo step of its own
        if rename_scope(&mut self.doc.clone(), &scope, id, &old, &new) == 0 {
            return;
        }
        self.checkpoint();
        let n = rename_scope(&mut self.doc, &scope, id, &old, &new);
        if n > 0 {
            self.changed();
            self.info(format!("{old} → {new}: {n} use{} renamed (u undoes)", if n == 1 { "" } else { "s" }));
        }
    }
}
