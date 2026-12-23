//! `␣ca` where a signal is read by another clock than its own: a safe way
//! put in (cross.rs).

use super::picker::{Edit, PickAct, PickItem};
use super::App;
use crate::clocks::Crossing;
use crate::cross::{plans, read_as, Plan};
use crate::doc::{Node, NodeKind, Path, RowKind};
use crate::template::Ctx;
use std::rc::Rc;

impl App {
    /// Those of the file, with the architecture they are in. Kept until the
    /// text changes: the line below asks for the actions on every drawing.
    fn crossings_here(&self) -> Rc<Vec<(usize, Crossing)>> {
        let now = (self.active, self.gen);
        if self.crossings.borrow().0 != now {
            let of = |i| crate::clocks::of(&self.doc, i, self.ws.index_now(), &|f| self.text_of_file(f)).crossings.into_iter().map(move |x| (i, x));
            let all = (0..self.doc.root.len()).flat_map(of).collect();
            *self.crossings.borrow_mut() = (now, Rc::new(all));
        }
        self.crossings.borrow().1.clone()
    }

    /// On a row that reads such a signal, or its declaration.
    pub(super) fn cross_actions(&self, path: &Path) -> Vec<PickItem> {
        if self.doc.lang != crate::lang::Lang::Vhdl {
            return vec![];
        }
        let node = self.doc.node(path);
        let declares = |x: &Crossing| node.decl().is_some_and(|d| d.t.id == "signal" && d.is(&x.signal));
        let all = self.crossings_here();
        let here = all.iter().filter(|(i, x)| *i == path[0].1 && (x.rows.contains(&node.id) || declares(x)));
        here.flat_map(|(i, x)| plans(&self.doc, *i, x))
            .map(|p| {
                let (label, what) = p.says();
                PickItem { label, detail: format!("{} · {what}", p.way), tag: Some("CLOCKS"), act: PickAct::Apply(Edit::Cross(Box::new(p))) }
            })
            .collect()
    }

    pub(super) fn cross(&mut self, plan: &Plan) {
        // the readers first: the paths are those of before
        let mut n = 0;
        for p in plan.readers.iter().filter_map(|id| self.doc.path_of(*id)).collect::<Vec<_>>() {
            n += read_as(self.doc.node_mut(&p), &plan.signal, &plan.instead);
        }
        let new = crate::import::import_in(Ctx::Concurrent, &plan.statements);
        let first = new.iter().find(|n| matches!(&n.kind, NodeKind::Block(b) if b.tpl != "comment")).map(|n| n.id);
        let list = self.doc.list_mut(&plan.region, 1);
        // (above a comment of the statement they go before)
        let mut at = plan.before;
        while at > 0 && list[at - 1].tpl().is_some_and(crate::template::is_comment) {
            at -= 1;
        }
        if !matches!(new.last().map(|n| &n.kind), Some(NodeKind::Raw(s)) if s.trim().is_empty()) {
            list.insert(at, Node::raw(""));
        }
        list.splice(at..at, new);
        let signals = crate::import::import_in(Ctx::Decl, &plan.declarations);
        let (list, at) = match &plan.after {
            Some(p) => {
                let (body, i) = p[p.len() - 1];
                (self.doc.list_mut(&p[..p.len() - 1], body), i + 1)
            }
            None => {
                let l = self.doc.list_mut(&plan.region, 0);
                let end = l.iter().rposition(|n| !n.is_trivially_empty()).map_or(0, |i| i + 1);
                (l, end)
            }
        };
        list.splice(at..at, signals);
        self.changed();
        if let Some(p) = first.and_then(|id| self.doc.path_of(id)) {
            self.focus(&p, RowKind::Header, 0, 0);
        }
        self.info(format!("{}: {} read in {n} place{} instead of {} · u undoes it", plan.way, plan.instead, if n == 1 { "" } else { "s" }, plan.signal));
    }
}
