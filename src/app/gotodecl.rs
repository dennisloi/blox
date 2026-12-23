//! `␣gi`: the entity of the instance the cursor is in (on a map line: that
//! port / generic's declaration). `␣gs`: the declaration of the signal (port,
//! constant, variable, generic, type) named under the cursor.

use super::App;
use crate::doc::{NodeKind, RowKind};

impl App {
    /// `␣gi`: where the instantiated entity is declared; from a port / generic
    /// map line, that port / generic in it.
    pub(crate) fn goto_instance(&mut self) {
        let Some(row) = self.row().cloned() else { return };
        let path = row.path.clone();
        // the instance the cursor is in: its header, a map line, a label row
        let k = (1..=path.len()).rev().find(|&k| self.doc.node(&path[..k]).is_instance());
        let (ent, formal) = match k {
            Some(k) => {
                let NodeKind::Block(inst) = &self.doc.node(&path[..k]).kind else { return };
                let ent = inst.unit();
                // a map line of this instance: its formal, and which map
                let formal = if path.len() == k + 1 && row.kind == RowKind::Header {
                    match &self.doc.node(&path).kind {
                        NodeKind::Block(a) if a.tpl == "assoc" => a.fields.first().map(|f| (f.trim().to_string(), path[k].0 == 0)).filter(|(f, _)| !f.is_empty()),
                        _ => None,
                    }
                } else {
                    None
                };
                (ent, formal)
            }
            // not in an instance: the entity named under the cursor
            None => match self.word_under_cursor() {
                Some(w) => (w.to_ascii_lowercase(), None),
                None => {
                    self.error("not in an instance (␣gi goes to the entity it instantiates)");
                    return;
                }
            },
        };
        let found = self.ws.index().entities.get(&ent).map(|e| (e.file.clone(), e.line, e.ports.iter().map(|p| (p.name.to_ascii_lowercase(), p.line)).collect::<Vec<_>>()));
        let Some((file, line, ports)) = found else {
            self.error(format!("{ent}: no such entity in the project"));
            return;
        };
        let target = match &formal {
            // a port: its line; a generic: found in the text
            Some((f, false)) => ports.iter().find(|(n, _)| *n == f.to_ascii_lowercase()).map(|(_, l)| *l).unwrap_or(line),
            Some((f, true)) => self.text_of_file(&file).and_then(|t| super::portdoc::decl_line(&t, line as usize, f)).map(|l| l as u32).unwrap_or(line),
            None => line,
        };
        let what = match &formal {
            Some((f, g)) => format!("{ent}: {} {f}", if *g { "generic" } else { "port" }),
            None => format!("entity {ent}"),
        };
        self.goto_location(&file, target, 0, &what);
    }

    /// `␣gI`: as `␣gi`, in a new window on the right.
    pub(crate) fn goto_instance_split(&mut self) {
        self.split(true);
        self.goto_instance();
        // nothing found: no window for it
        if self.msg.as_ref().map(|m| m.1).unwrap_or(false) {
            let msg = self.msg.clone();
            self.close_window();
            self.msg = msg;
        }
    }

    /// `␣gs`: the declaration of the name under the cursor (on a map line:
    /// the signal it is connected to). Nothing named: the signals section.
    pub(crate) fn goto_signal(&mut self) -> bool {
        let Some(row) = self.row().cloned() else { return false };
        let name = match &self.doc.node(&row.path).kind {
            // `formal => actual`: the actual (the formal is the other entity's)
            NodeKind::Block(a) if a.tpl == "assoc" => a.fields.get(1).and_then(|v| v.split(|c: char| !(c.is_alphanumeric() || c == '_')).find(|w| !w.is_empty() && w.chars().next().map(|c| c.is_alphabetic()).unwrap_or(false))).map(String::from),
            _ => self.word_under_cursor(),
        };
        let Some(name) = name else { return false };
        let want = name.to_ascii_lowercase();
        // the one meant here, else any of that name in the file
        let mut hit: Option<u64> = self.doc.name_at(&row.path, &want).map(|d| d.node.id);
        if hit.is_none() {
            self.doc.walk(&mut |n| {
                if hit.is_none() && n.decl().is_some_and(|d| d.is(&want)) {
                    hit = Some(n.id);
                }
            });
        }
        // on its own declaration: nothing to go to (the signals section then)
        if hit == Some(row.id) || (hit.is_none() && self.doc.node(&row.path).decl().is_some()) {
            return false;
        }
        let Some(path) = hit.and_then(|id| self.doc.path_of(id)) else {
            // not a name of this file (a keyword, a function, a package's): the signals
            self.info(format!("{name}: not declared in this file · the signals (gd asks vhdl_lang where it is)"));
            return false;
        };
        // open what folds it away
        for k in 1..path.len() {
            self.doc.node_mut(&path[..k]).folded = false;
        }
        self.refresh();
        let field = self.doc.node(&path).tpl().map_or(0, |t| t.name);
        self.focus(&path, RowKind::Header, field, 0);
        self.info(format!("{name}: its declaration"));
        true
    }
}
