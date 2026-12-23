//! An instance's module in its place: its declarations and statements, with
//! what is connected where its ports were.

use crate::design::{eval, Index};
use crate::doc::{Block, Doc, Node, NodeKind, Path};
use crate::drivers::names;
use crate::extract::{block, bounds, declared, rows};
use crate::app::rename::{rename_in, replace_ident};
use std::collections::HashSet;

/// The instance at `path`, and what it is of, as written.
pub struct Instance<'a> {
    pub doc: &'a Doc,
    pub idx: &'a Index,
    pub path: &'a Path,
    pub entity: &'a Block,
    pub arch: &'a Block,
}

pub struct Inlined {
    pub decls: Vec<Node>,
    pub statements: Vec<Node>,
    /// names that were in use already: (as it was, as it is)
    pub renamed: Vec<(String, String)>,
    /// signals between a port and what it was connected to
    pub between: usize,
}

/// Every name in a list, but in the node `skip`; the labels too.
fn used(list: &[Node], skip: u64, out: &mut HashSet<String>) {
    for n in list.iter().filter(|n| n.id != skip) {
        match &n.kind {
            NodeKind::Raw(s) => out.extend(names(s)),
            NodeKind::Block(b) => {
                let formal = b.tpl == "assoc";
                b.fields.iter().skip(formal as usize).for_each(|f| out.extend(names(f)));
                b.bodies.iter().for_each(|l| used(l, skip, out));
            }
        }
    }
}

/// The names declared inside the statements: variables, loops, generates.
fn nested(list: &[Node], out: &mut HashSet<String>) {
    for n in list {
        let Some(b) = block(n) else { continue };
        out.extend(declared(n));
        if matches!(b.tpl.as_str(), "for" | "forgen") {
            out.insert(b.fields[1].trim().to_ascii_lowercase());
        }
        b.bodies.iter().for_each(|l| nested(l, out));
    }
}

fn is_name(t: &str) -> bool {
    !t.is_empty() && t.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') && t.starts_with(|c: char| c.is_ascii_alphabetic())
}

/// `clks_s(0)`, `rec_s.go`, `bus_s(7 downto 4)`: a signal or a part of one,
/// not an expression. (Whether it is one of a signal: its first name.)
fn is_part(t: &str) -> bool {
    let c: Vec<char> = t.chars().collect();
    let mut i = 0;
    let word = |i: &mut usize| {
        let from = *i;
        while c.get(*i).is_some_and(|c| c.is_ascii_alphanumeric() || *c == '_') {
            *i += 1;
        }
        *i > from && c[from].is_ascii_alphabetic()
    };
    if !word(&mut i) {
        return false;
    }
    while i < c.len() {
        match c[i] {
            ' ' => i += 1,
            '.' => {
                i += 1;
                if !word(&mut i) {
                    return false;
                }
            }
            '(' => {
                let mut depth = 0;
                while i < c.len() {
                    depth += match c[i] {
                        '(' => 1,
                        ')' => -1,
                        _ => 0,
                    };
                    i += 1;
                    if depth == 0 {
                        break;
                    }
                }
                if depth != 0 {
                    return false;
                }
            }
            _ => return false,
        }
    }
    true
}

fn has_range(ty: &str) -> bool {
    ty.contains('(')
}

fn vector(ty: &str) -> bool {
    let base = ty.split('(').next().unwrap_or("").trim().to_ascii_lowercase();
    matches!(base.rsplit('.').next().unwrap_or(""), "std_logic_vector" | "std_ulogic_vector" | "unsigned" | "signed" | "bit_vector")
}

fn scalar(ty: &str) -> bool {
    let base = ty.split(['(', ' ']).next().unwrap_or("").trim().to_ascii_lowercase();
    matches!(base.rsplit('.').next().unwrap_or(""), "std_logic" | "std_ulogic" | "bit" | "boolean" | "integer" | "natural" | "positive" | "time" | "real")
}

/// What replaces a name of the module, in two steps: one that nothing else
/// is called, then what it becomes (`a => b, b => a`).
struct Swap {
    name: String,
    marker: String,
    to: String,
}

impl Instance<'_> {
    fn same_type(&self, port: &str, actual: &str) -> bool {
        let flat = |t: &str| t.to_ascii_lowercase().split_whitespace().collect::<Vec<_>>().join(" ").replace(" (", "(");
        let base = |t: &str| flat(t).split('(').next().unwrap_or("").trim().rsplit('.').next().unwrap_or("").to_string();
        if flat(port) == flat(actual) || base(port) == base(actual) && (!vector(port) || !has_range(port)) {
            return true;
        }
        let env = crate::widths::env_at(self.doc, self.path, self.idx);
        let ends = |t: &str| bounds(t).and_then(|(l, r, down)| Some((eval(&l, &env)?, eval(&r, &env)?, down)));
        base(port) == base(actual) && matches!((ends(port), ends(actual)), (Some(a), Some(b)) if a == b)
    }

    pub fn inline(&self) -> Result<Inlined, String> {
        let me = self.doc.node(self.path);
        let ib = block(me).filter(|b| b.is_instance()).ok_or("no instance here")?;
        let label = ib.fields[0].trim();
        let stem = label.strip_prefix("u_").or(label.strip_prefix("i_")).or(label.strip_suffix("_inst")).unwrap_or(label);
        let mut taken = HashSet::new();
        // (the architecture and its entity: nothing else of the file is seen)
        let top = self.path[0].1;
        let of = block(&self.doc.root[top]).map(|b| crate::widths::entity_of(self.doc, b, top)).unwrap_or_default();
        for n in self.doc.root.iter().enumerate().filter(|(i, n)| *i == top || block(n).is_some_and(|b| b.tpl == "entity" && b.fields[0].trim().eq_ignore_ascii_case(&of))).map(|(_, n)| n) {
            used(std::slice::from_ref(n), me.id, &mut taken);
        }
        let mut inner = HashSet::new();
        nested(&self.arch.bodies[1], &mut inner);
        let fresh = |name: &str, taken: &mut HashSet<String>| {
            let mut new = name.to_string();
            let mut k = 1;
            while taken.contains(&new.to_ascii_lowercase()) || new != name && inner.contains(&new.to_ascii_lowercase()) {
                new = if k == 1 { format!("{stem}_{name}") } else { format!("{stem}{k}_{name}") };
                k += 1;
            }
            taken.insert(new.to_ascii_lowercase());
            new
        };

        let mut swaps: Vec<Swap> = Vec::new();
        let mut decls: Vec<Node> = Vec::new();
        let mut assigns: Vec<Node> = Vec::new();
        let mut renamed: Vec<(String, String)> = Vec::new();
        let swap = |swaps: &mut Vec<Swap>, name: &str, to: &str| {
            let marker = format!("blox_{}_{}", swaps.len(), name.to_ascii_lowercase());
            swaps.push(Swap { name: name.into(), marker, to: to.into() });
        };

        // the generics: a name for a name, else a constant
        let given = self.maps(&ib.bodies[0], &self.entity.bodies[0], "generic")?;
        let mut values: Vec<(String, String)> = Vec::new();
        for (name, ty, _, default) in objects(&self.entity.bodies[0]) {
            let value = match given.iter().find(|g| g.0.eq_ignore_ascii_case(&name)) {
                Some((_, part, _)) if !part.is_empty() => return Err(format!("the generic {name} is given in parts")),
                Some((_, _, v)) => v.clone(),
                None if !default.is_empty() => default.clone(),
                None => return Err(format!("the generic {name} has no value")),
            };
            if is_name(&value) && !inner.contains(&value.to_ascii_lowercase()) && given.iter().any(|g| g.0.eq_ignore_ascii_case(&name)) {
                swap(&mut swaps, &name, &value);
            } else {
                let new = fresh(&name, &mut taken);
                decls.push(Node::block("constant", &[&new, &ty, &value], vec![]));
                swap(&mut swaps, &name, &new);
            }
            values.push((name, value));
        }
        // (types: with the names they have here, and with their values)
        let with_names = |ty: &str| swaps.iter().fold(ty.to_string(), |t, s| replace_ident(&t, &s.name, &s.to).0);
        let types: Vec<String> = objects(&self.entity.bodies[1]).iter().map(|p| with_names(&p.1)).collect();
        let with_values = |ty: &str| values.iter().fold(ty.to_string(), |t, (n, v)| replace_ident(&t, n, &if is_name(v) || v.chars().all(|c| c.is_ascii_digit()) { v.clone() } else { format!("({v})") }).0);

        // the ports
        let maps = self.maps(&ib.bodies[1], &self.entity.bodies[1], "port")?;
        let mut between = 0;
        let mut merged: Vec<String> = Vec::new();
        let mut copies: Vec<u64> = Vec::new();
        for ((name, ty, mode, default), here) in objects(&self.entity.bodies[1]).into_iter().zip(types) {
            let mine: Vec<&(String, String, String)> = maps.iter().filter(|m| m.0.eq_ignore_ascii_case(&name) && !m.2.is_empty() && !m.2.eq_ignore_ascii_case("open")).collect();
            let input = mode == "in";
            let own = with_values(&ty);
            if let [(_, part, actual)] = &mine[..] {
                let clear = !names(actual).iter().any(|n| inner.contains(n));
                let theirs = is_name(actual).then(|| self.doc.name_at(self.path, actual).map(|d| d.ty().to_string())).flatten();
                let whole = is_name(actual) && theirs.is_some_and(|t| self.same_type(&own, &t));
                let of_signal = is_part(actual) && names(actual).first().is_some_and(|n| self.doc.name_at(self.path, n).is_some_and(|d| matches!(d.t.id, "signal" | "port")));
                // another name for it (an assignment would come a delta later)
                if part.is_empty() && of_signal && !(clear && (whole || scalar(&own))) {
                    let new = fresh(&name, &mut taken);
                    decls.push(Node::block("alias", &[&new, &here, actual], vec![]));
                    swap(&mut swaps, &name, &new);
                    continue;
                }
                if part.is_empty() && clear && (whole || scalar(&own) && of_signal) {
                    swap(&mut swaps, &name, actual);
                    // `q_o <= q_s;`: what is connected is that signal
                    if let Some((id, own)) = self.copy_of(&name, &ty, actual).filter(|c| mode != "in" && !merged.contains(&c.1)) {
                        swap(&mut swaps, &own, actual);
                        copies.push(id);
                        merged.push(own);
                    }
                    continue;
                }
            }
            if mode == "inout" && !mine.is_empty() {
                return Err(format!("{name} goes both ways, and is connected in parts"));
            }
            // something of its own in between
            match mine.first() {
                Some((_, _, actual)) if vector(&own) && !has_range(&own) => return Err(format!("how wide {name} is follows from {actual}: connect a signal")),
                _ => {}
            }
            let own = here;
            let new = fresh(&name, &mut taken);
            if input && mine.is_empty() {
                if default.is_empty() {
                    return Err(format!("the input {name} is not connected"));
                }
                decls.push(Node::block("constant", &[&new, &own, &default], vec![]));
            } else if input && matches!(&mine[..], [(_, part, actual)] if part.is_empty() && names(actual).iter().all(|n| self.doc.name_at(self.path, n).is_none_or(|d| matches!(d.t.id, "constant" | "generic")))) {
                decls.push(Node::block("constant", &[&new, &own, &mine[0].2], vec![]));
            } else {
                decls.push(Node::block("signal", &[&new, &own, if input { "" } else { &default }], vec![]));
                between += usize::from(!mine.is_empty());
                for (_, part, actual) in &mine {
                    let here = format!("{new}{part}");
                    let (to, from) = if input { (here.as_str(), actual.as_str()) } else { (actual.as_str(), here.as_str()) };
                    assigns.push(Node::block("assign", &[to, from], vec![]));
                }
            }
            swap(&mut swaps, &name, &new);
        }

        // what it declares: with another name where that one is in use
        let mut own = self.arch.bodies[0].clone();
        let mut statements = self.arch.bodies[1].clone();
        let mut there = Vec::new();
        self.doc.root.iter().filter_map(block).for_each(|b| b.bodies.iter().for_each(|l| rows(l, &mut there)));
        let again = |n: &Node| block(n).is_some_and(|b| matches!(b.tpl.as_str(), "component" | "attrdecl") && there.iter().any(|x| block(x).is_some_and(|x| x.tpl == b.tpl && x.fields[0].trim().eq_ignore_ascii_case(b.fields[0].trim()))));
        own.retain(|n| !again(n));
        statements.retain(|n| !copies.contains(&n.id));
        let gone = |n: &Node| n.decl().is_some_and(|d| d.t.id == "signal" && merged.iter().any(|m| d.name.trim().eq_ignore_ascii_case(m)));
        fn without(list: &mut Vec<Node>, gone: &dyn Fn(&Node) -> bool) {
            list.retain(|n| !gone(n));
            for n in list {
                let section = n.tpl().is_some_and(|t| t.cat == crate::template::Cat::Section);
                if let (true, NodeKind::Block(b)) = (section, &mut n.kind) {
                    without(&mut b.bodies[0], gone);
                }
            }
        }
        without(&mut own, &gone);
        let mut mine = Vec::new();
        rows(&own, &mut mine);
        for n in mine.iter().filter_map(|n| n.decl()) {
            for x in n.name.split(',').map(str::trim) {
                let new = fresh(x, &mut taken);
                if new != x {
                    renamed.push((x.to_string(), new.clone()));
                    swap(&mut swaps, x, &new);
                }
            }
        }
        for s in &swaps {
            rename_decl(&mut own, &s.name, &s.marker);
            rename_in(&mut own, 0, &s.name, &s.marker);
            rename_in(&mut statements, 0, &s.name, &s.marker);
        }
        for s in &swaps {
            rename_decl(&mut own, &s.marker, &s.to);
            rename_in(&mut own, 0, &s.marker, &s.to);
            rename_in(&mut statements, 0, &s.marker, &s.to);
        }
        // (the labels of its statements)
        for n in &mut statements {
            let has = n.tpl().is_some_and(|t| t.field_defs().next().is_some_and(|f| f.name == "label"));
            if let NodeKind::Block(b) = &mut n.kind {
                let l = b.fields[0].trim().to_string();
                if has && !l.is_empty() {
                    let new = fresh(&l, &mut taken);
                    let mut mine = Vec::new();
                    labelled(&mut own, &mut mine);
                    for f in mine.into_iter().filter(|_| new != l) {
                        *f = replace_ident(f, &l, &new).0;
                    }
                    b.fields[0] = new;
                }
            }
        }
        decls.extend(own);
        let blank = |n: &Node| matches!(&n.kind, NodeKind::Raw(s) if s.trim().is_empty());
        while statements.last().is_some_and(blank) {
            statements.pop();
        }
        while statements.first().is_some_and(blank) {
            statements.remove(0);
        }
        if !assigns.is_empty() {
            assigns.push(Node::raw(""));
        }
        assigns.extend(statements);
        decls.iter_mut().chain(&mut assigns).for_each(|n| n.reid());
        decls.retain(|n| !blank(n));
        Ok(Inlined { decls, statements: assigns, renamed, between })
    }

    /// The signal that an output is only a copy of, and the row that says
    /// so; `to`, a signal, can be that one then.
    fn copy_of(&self, port: &str, ty: &str, to: &str) -> Option<(u64, String)> {
        let outer = self.doc.name_at(self.path, to).filter(|d| d.t.id == "signal")?;
        let is = |t: &str| t.trim().eq_ignore_ascii_case(port);
        let mut rest = HashSet::new();
        let (row, own) = self.arch.bodies[1].iter().find_map(|n| block(n).filter(|b| b.tpl == "assign" && is(&b.fields[0]) && is_name(b.fields[1].trim())).map(|b| (n, b.fields[1].trim())))?;
        used(&self.arch.bodies[1], row.id, &mut rest);
        let mut mine = Vec::new();
        rows(&self.arch.bodies[0], &mut mine);
        let d = mine.iter().filter_map(|n| n.decl()).find(|d| d.t.id == "signal" && d.name.trim().eq_ignore_ascii_case(own))?;
        let flat = |t: &str| t.to_ascii_lowercase().split_whitespace().collect::<String>();
        (!rest.contains(&port.to_ascii_lowercase()) && flat(d.ty()) == flat(ty) && (d.value().is_empty() || flat(d.value()) == flat(outer.value()))).then(|| (row.id, own.to_string()))
    }

    /// The lines of a map: (formal, the part of it, actual).
    fn maps(&self, list: &[Node], formals: &[Node], what: &str) -> Result<Vec<(String, String, String)>, String> {
        let known = objects(formals);
        // (`port map (clk, d_s, q_s)` is kept as text)
        fn lines(list: &[Node], out: &mut Vec<(String, String)>) {
            for n in list {
                match &n.kind {
                    NodeKind::Raw(s) => out.extend(commas(s.split("--").next().unwrap_or("")).into_iter().map(|a| (String::new(), a))),
                    NodeKind::Block(b) if b.tpl == "assoc" => out.push((b.fields[0].trim().into(), b.fields[1].trim().into())),
                    NodeKind::Block(b) if n.tpl().is_some_and(|t| t.cat == crate::template::Cat::Section) => lines(&b.bodies[0], out),
                    NodeKind::Block(_) => {}
                }
            }
        }
        let mut all = Vec::new();
        lines(list, &mut all);
        all.retain(|(formal, actual)| !(formal.is_empty() && actual.is_empty()));
        let mut out = Vec::new();
        for (k, (formal, actual)) in all.into_iter().enumerate() {
            let formal = formal.as_str();
            // (without a name: by its place)
            let formal = if formal.is_empty() { known.get(k).map(|x| x.0.as_str()).unwrap_or("") } else { formal };
            let end = formal.find(['(', '.']).unwrap_or(formal.len());
            let (name, part) = (formal[..end].trim(), formal[end..].trim());
            if !known.iter().any(|x| x.0.eq_ignore_ascii_case(name)) {
                return Err(format!("{formal} is no {what} of {} (or goes through a conversion)", self.entity.fields[0].trim()));
            }
            out.push((name.to_string(), part.to_string(), actual));
        }
        Ok(out)
    }
}

/// What the attributes of labels are of.
fn labelled<'a>(list: &'a mut [Node], out: &mut Vec<&'a mut String>) {
    for n in list {
        let of = crate::extract::of_labels(n);
        let section = n.tpl().is_some_and(|t| t.cat == crate::template::Cat::Section);
        if let NodeKind::Block(b) = &mut n.kind {
            if section {
                labelled(&mut b.bodies[0], out);
            } else if of {
                out.push(&mut b.fields[1]);
            }
        }
    }
}

/// The parts of `a, f(b, c), d`.
fn commas(text: &str) -> Vec<String> {
    let mut out = vec![String::new()];
    let mut depth = 0;
    for c in text.chars() {
        match c {
            '(' => depth += 1,
            ')' => depth -= 1,
            _ => {}
        }
        if c == ',' && depth == 0 {
            out.push(String::new());
        } else if let Some(l) = out.last_mut() {
            l.push(c);
        }
    }
    out.into_iter().map(|t| t.trim().to_string()).collect()
}

/// The name of a declaration itself, which `rename_in` leaves alone.
fn rename_decl(list: &mut [Node], from: &str, to: &str) {
    for n in list {
        let field = n.tpl().and_then(|t| t.declares().map(|_| t.name));
        let section = n.tpl().is_some_and(|t| t.cat == crate::template::Cat::Section);
        if let NodeKind::Block(b) = &mut n.kind {
            if section {
                rename_decl(&mut b.bodies[0], from, to);
            } else if let Some(f) = field {
                b.fields[f] = replace_ident(&b.fields[f], from, to).0;
            }
        }
    }
}

/// (name, type, mode, default) of generics or ports.
fn objects(list: &[Node]) -> Vec<(String, String, String, String)> {
    let mut all = Vec::new();
    rows(list, &mut all);
    let of = |d: crate::doc::Decl| d.name.split(',').map(|n| (n.trim().to_string(), d.ty().to_string(), d.mode().to_ascii_lowercase(), d.value().to_string())).collect::<Vec<_>>();
    all.into_iter().filter_map(|n| n.decl()).flat_map(of).collect()
}
