//! Typing a name that is not declared yet as the actual of a port map line:
//! the suggestions offer to declare it, with the port's type (the instance's
//! generics put in), among the architecture's signals.

use super::App;
use crate::doc::{Node, NodeKind, RowKind};
use std::collections::HashMap;

/// A port of an instance, where its port map connects it.
pub(crate) struct PortHere {
    pub port: crate::design::Sig,
    /// the generics as this instance sets them, else their defaults (as written)
    pub generics: HashMap<String, String>,
    /// what the port's type sees
    pub env: crate::design::Env,
}

/// `ty` with the generics of `env` replaced by their values.
pub fn substitute(ty: &str, env: &HashMap<String, String>) -> String {
    let mut out = String::new();
    let mut word = String::new();
    let flush = |w: &mut String, out: &mut String| {
        if w.is_empty() {
            return;
        }
        match env.get(&w.to_ascii_lowercase()) {
            Some(v) if v.chars().all(|c| c.is_alphanumeric() || c == '_') => out.push_str(v),
            Some(v) => out.push_str(&format!("({v})")),
            None => out.push_str(w),
        }
        w.clear();
    };
    for c in ty.chars() {
        if c.is_alphanumeric() || c == '_' {
            word.push(c);
        } else {
            flush(&mut word, &mut out);
            out.push(c);
        }
    }
    flush(&mut word, &mut out);
    out
}

/// An integer expression of numbers, `+ - *` and parentheses, worked out.
fn eval(e: &str) -> Option<i64> {
    let cs: Vec<char> = e.chars().filter(|c| !c.is_whitespace()).collect();
    fn sum(cs: &[char], i: &mut usize) -> Option<i64> {
        let mut v = prod(cs, i)?;
        while *i < cs.len() && (cs[*i] == '+' || cs[*i] == '-') {
            let op = cs[*i];
            *i += 1;
            let r = prod(cs, i)?;
            v = if op == '+' { v.checked_add(r)? } else { v.checked_sub(r)? };
        }
        Some(v)
    }
    fn prod(cs: &[char], i: &mut usize) -> Option<i64> {
        let mut v = atom(cs, i)?;
        while *i < cs.len() && cs[*i] == '*' {
            *i += 1;
            v = v.checked_mul(atom(cs, i)?)?;
        }
        Some(v)
    }
    fn atom(cs: &[char], i: &mut usize) -> Option<i64> {
        if *i < cs.len() && cs[*i] == '(' {
            *i += 1;
            let v = sum(cs, i)?;
            if cs.get(*i) != Some(&')') {
                return None;
            }
            *i += 1;
            return Some(v);
        }
        let s = *i;
        while *i < cs.len() && cs[*i].is_ascii_digit() {
            *i += 1;
        }
        cs[s..*i].iter().collect::<String>().parse().ok()
    }
    let mut i = 0;
    let v = sum(&cs, &mut i)?;
    (i == cs.len()).then_some(v)
}

/// `type(a downto b)` with constant bounds worked out (`12-1` -> `11`);
/// bounds that are not constant stay as they are.
pub fn tidy_range(ty: &str) -> String {
    let (Some(open), Some(close)) = (ty.find('('), ty.rfind(')')) else { return ty.to_string() };
    let inner = &ty[open + 1..close];
    let low = inner.to_ascii_lowercase();
    let Some((dir, at)) = [" downto ", " to "].iter().find_map(|d| low.find(d).map(|p| (*d, p))) else { return ty.to_string() };
    let (a, b) = (&inner[..at], &inner[at + dir.len()..]);
    let show = |x: &str| eval(x).map(|v| v.to_string()).unwrap_or_else(|| x.trim().to_string());
    format!("{}({}{}{}){}", &ty[..open], show(a), dir, show(b), &ty[close + 1..])
}

/// A plain starting value for a constant of type `ty`.
pub(crate) fn zero_of(ty: &str) -> String {
    let base = ty.split('(').next().unwrap_or("").trim().to_ascii_lowercase();
    // `natural range 1 to 8`: 0 may not be in it
    if let Some((name, range)) = base.split_once(" range ").filter(|(n, _)| matches!(n.trim(), "integer" | "natural" | "positive")) {
        let low = range.split_once(" downto ").map(|(_, l)| l).or_else(|| range.split_once(" to ").map(|(l, _)| l)).unwrap_or("").trim();
        return match low.parse::<i64>() {
            Ok(l) if l > 0 => low.into(),
            Ok(_) => "0".into(),
            Err(_) if low.is_empty() || ty.contains('(') => zero_of(name),
            Err(_) => low.into(),
        };
    }
    match base.as_str() {
        "std_logic" | "std_ulogic" | "bit" => "'0'".into(),
        "boolean" => "false".into(),
        "integer" | "natural" => "0".into(),
        "positive" => "1".into(),
        "std_logic_vector" | "std_ulogic_vector" | "bit_vector" | "unsigned" | "signed" | "ufixed" | "sfixed" => "(others => '0')".into(),
        _ => String::new(),
    }
}

impl App {
    /// On the actual of a port map line: what it can declare, as
    /// (name, "＋ new signal : type"). A plain name nothing in this file
    /// declares can become a signal (a constant in capitals), a port when it
    /// ends in `_i` / `_o` / `_io`; and the port's own name with `_s` for
    /// `_i` / `_o` is offered as a new signal (also while nothing is typed).
    pub(crate) fn new_signal_items(&self) -> Vec<(String, String)> {
        let mut out = Vec::new();
        let Some(r) = self.row() else { return out };
        if r.kind != RowKind::Header || self.cur.field != 1 || r.path.len() < 2 {
            return out;
        }
        let generic_map = r.path.last().map(|l| l.0) == Some(0);
        let NodeKind::Block(a) = &self.doc.node(&r.path).kind else { return out };
        if a.tpl != "assoc" {
            return out;
        }
        let Some(name) = a.fields.get(1).map(|s| s.trim().to_string()) else { return out };
        let ident = |n: &str| n.chars().next().map(|c| c.is_ascii_alphabetic()).unwrap_or(false) && n.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') && !crate::highlight::is_keyword(n);
        if !name.is_empty() && (!ident(&name) || self.cur.ch < name.chars().count()) {
            return out;
        }
        let NodeKind::Block(inst) = &self.doc.node(&r.path[..r.path.len() - 1]).kind else { return out };
        if !inst.is_instance() {
            return out;
        }
        // declared here already (a signal, a port, a constant…)
        let known = |want: &str| self.doc.name_at(&r.path, want).is_some();
        let ent = inst.unit();
        let idx = self.ws.index_now();
        let Some(e) = idx.entities.get(&ent) else { return out };
        let Some(formal) = a.fields.first().map(|f| f.trim().to_ascii_lowercase()) else { return out };
        if generic_map {
            // a generic: a constant of its type, its default as the value
            if name.is_empty() || known(&name) {
                return out;
            }
            let Some(g) = e.generics.iter().find(|g| g.name == formal) else { return out };
            let Some(text) = self.text_of_file(&e.file) else { return out };
            let Some(ty) = super::portdoc::decl_type(&text, (e.line as usize).saturating_sub(1), &g.name) else { return out };
            let v = g.default.clone().unwrap_or_default();
            out.push((name, format!("＋ new constant : {ty} := {v}")));
            return out;
        }
        let Some(PortHere { port, generics, .. }) = self.port_here(&r.path) else { return out };
        let ty = tidy_range(&substitute(port.ty.trim(), &generics));
        if !name.is_empty() && !known(&name) {
            let low = name.to_ascii_lowercase();
            // a name made like a port is meant as one
            let mode = if low.ends_with("_io") { Some("inout") } else if low.ends_with("_i") { Some("in") } else if low.ends_with("_o") { Some("out") } else { None };
            if let Some(m) = mode {
                out.push((name.clone(), format!("＋ new port : {m} {ty}")));
            }
            // NAME in capitals: a constant (the naming convention), with a value
            let caps = name.chars().any(|c| c.is_ascii_alphabetic()) && !name.chars().any(|c| c.is_ascii_lowercase());
            // (an output is written: only a signal can take it)
            if caps && port.dir == "in" {
                out.push((name.clone(), format!("＋ new constant : {ty} := {}", zero_of(&ty))));
            } else {
                out.push((name.clone(), format!("＋ new signal : {ty}")));
            }
        }
        // the port's name, as a signal: `rx_sync_i` -> `rx_sync_s`
        let base = ["_io", "_i", "_o"].iter().find_map(|sfx| port.name.strip_suffix(sfx)).unwrap_or(&port.name);
        let sug = format!("{base}_s");
        if !known(&sug) && sug.to_ascii_lowercase().starts_with(&name.to_ascii_lowercase()) && !sug.eq_ignore_ascii_case(&name) {
            out.push((sug, format!("＋ new signal : {ty}")));
        }
        out
    }

    /// On a port map line's actual: the signals (and ports) declared here
    /// whose type fits the port, the names most like the port's first
    /// (`clk_i` → `clk100`), at most 12.
    pub(crate) fn existing_actuals(&self) -> Vec<(String, String)> {
        let Some(r) = self.row() else { return Vec::new() };
        if r.kind != RowKind::Header || self.cur.field != 1 {
            return Vec::new();
        }
        let Some((dir, ty, width)) = self.map_port_at(&r.path) else { return Vec::new() };
        let NodeKind::Block(a) = &self.doc.node(&r.path).kind else { return Vec::new() };
        let formal = a.fields.first().map(|f| f.trim().to_ascii_lowercase()).unwrap_or_default();
        let formal = ["_io", "_i", "_o", "_n"].iter().find_map(|x| formal.strip_suffix(x)).unwrap_or(&formal).to_string();
        let words: Vec<&str> = formal.split('_').filter(|w| w.len() >= 2).collect();
        let base = |t: &str| t.split('(').next().unwrap_or("").trim().to_ascii_lowercase();
        let want = base(&ty);
        // widths with the generics here, as the port's
        let here = self.ws.index_now().env_for(&self.arch_entity(r.path[0].1));
        let mut out: Vec<(usize, String, String)> = Vec::new();
        for (name, detail) in self.local_symbols() {
            let mut it = detail.splitn(2, ' ');
            let kind = it.next().unwrap_or("");
            let rest = it.next().unwrap_or("").trim().to_string();
            let sty = match kind {
                "signal" => rest,
                // a port of this entity: an input can't take an output
                "port" => {
                    let (mode, t) = rest.split_once(' ').unwrap_or(("in", &rest));
                    if mode.trim() == "in" && dir != "in" {
                        continue;
                    }
                    t.trim().to_string()
                }
                "constant" if dir == "in" => rest,
                _ => continue,
            };
            if base(&sty) != want {
                continue;
            }
            let w = crate::design::shape_of(&sty, &here).width();
            if let (Some(a), Some(b)) = (w, width) {
                if a != b {
                    continue;
                }
            }
            let low = name.to_ascii_lowercase();
            let score = words.iter().filter(|w| low.contains(**w)).count();
            out.push((score, name, format!("{kind} {sty}")));
        }
        out.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.len().cmp(&b.1.len())).then(a.1.cmp(&b.1)));
        out.into_iter().take(12).map(|(_, n, d)| (n, d)).collect()
    }

    /// The port a port map line at `path` connects.
    pub(crate) fn port_here(&self, path: &[(usize, usize)]) -> Option<PortHere> {
        if path.len() < 2 || path.last()?.0 != 1 {
            return None;
        }
        let NodeKind::Block(a) = &self.doc.node(path).kind else { return None };
        if a.tpl != "assoc" {
            return None;
        }
        let NodeKind::Block(inst) = &self.doc.node(&path[..path.len() - 1]).kind else { return None };
        if !inst.is_instance() {
            return None;
        }
        let ent = inst.unit();
        let idx = self.ws.index_now();
        let e = idx.entities.get(&ent)?;
        let formal = a.fields.first()?.trim().to_ascii_lowercase();
        let port = e.ports.iter().find(|p| p.name == formal)?.clone();
        let map: Vec<(String, String)> = inst
            .bodies
            .first()
            .into_iter()
            .flatten()
            .filter_map(|g| match &g.kind {
                NodeKind::Block(b) => Some((b.fields.first()?.trim().to_ascii_lowercase(), b.fields.get(1)?.trim().to_string())),
                _ => None,
            })
            .filter(|(_, v)| !v.is_empty())
            .collect();
        let outside = Some(self.arch_entity(path[0].1)).map(|u| idx.env_for(&u.to_ascii_lowercase())).unwrap_or_default();
        let env = idx.env_of_instance(&ent, &map, &outside);
        let mut generics: HashMap<String, String> = e.generics.iter().filter_map(|g| Some((g.name.clone(), g.default.clone()?))).collect();
        generics.extend(map);
        Some(PortHere { port, generics, env })
    }

    /// The same as text: (its mode, its type with this instance's generics
    /// put in, its width).
    pub(crate) fn map_port_at(&self, path: &[(usize, usize)]) -> Option<(String, String, Option<usize>)> {
        let PortHere { port, generics, env } = self.port_here(path)?;
        let width = crate::design::shape_of(&port.ty, &env).width();
        Some((port.dir, tidy_range(&substitute(port.ty.trim(), &generics)), width))
    }

    /// Declare `name : ty` after the last signal of the architecture the
    /// cursor is in (else at the end of its declarations).
    pub(crate) fn declare_signal(&mut self, name: &str, ty: &str) {
        self.declare("signal", name, ty, "");
    }

    /// Declare a constant: after the last constant, else before the first
    /// signal, else at the end of the declarations.
    pub(crate) fn declare_constant(&mut self, name: &str, ty: &str, value: &str) {
        self.declare("constant", name, ty, value);
    }

    /// Declare a port of the entity this architecture belongs to, at the end
    /// of its ports.
    pub(crate) fn declare_port(&mut self, name: &str, mode: &str, ty: &str) {
        let Some(path) = self.row().map(|r| r.path.clone()) else { return };
        let (field, ch) = (self.cur.field, self.cur.ch);
        let Some(e) = self.current_unit().0 else {
            self.error("no entity in this file: nowhere to declare the port");
            return;
        };
        let list = self.doc.list_mut(&[(0, e)], 1);
        let blank = |n: &Node| n.is_placeholder() || matches!(&n.kind, NodeKind::Raw(s) if s.trim().is_empty());
        let at = list.iter().rposition(|n| !blank(n)).map(|i| i + 1).unwrap_or(0);
        list.insert(at, Node::block("port", &[name, mode, ty, ""], vec![]));
        self.changed();
        self.mode = super::Mode::Normal;
        self.focus(&path, RowKind::Header, field, ch.saturating_sub(1));
        self.info(format!("port {name} : {mode} {ty} declared"));
    }

    /// A variable in the declarations of the process or function around `path` (after its variables).
    pub(crate) fn declare_variable(&mut self, path: &[(usize, usize)], name: &str, ty: &str) {
        let Some(pr) = self.process_of(path) else { return self.error("not in a process: nowhere to declare the variable") };
        let body = self.doc.node(&pr).tpl().and_then(|t| t.bodies.iter().position(|b| b.ctx == crate::template::Ctx::Decl)).unwrap_or(0);
        let list = self.doc.list_mut(&pr, body);
        let is_var = |n: &Node| n.tpl().map(|t| t.id == "variable").unwrap_or(false);
        let blank = |n: &Node| n.is_placeholder() || matches!(&n.kind, NodeKind::Raw(s) if s.trim().is_empty());
        let at = list.iter().rposition(is_var).map(|i| i + 1).unwrap_or_else(|| list.iter().rposition(|n| !blank(n)).map(|i| i + 1).unwrap_or(0));
        list.insert(at, Node::block("variable", &[name, ty, ""], vec![]));
        self.changed();
    }

    pub(crate) fn declare(&mut self, kind: &str, name: &str, ty: &str, value: &str) {
        let Some((id, path)) = self.row().map(|r| (r.id, r.path.clone())) else { return };
        let (field, ch) = (self.cur.field, self.cur.ch);
        let Some(k) = (1..=path.len()).rev().find(|&k| self.doc.node(&path[..k]).tpl().map(|t| t.id) == Some("architecture")) else {
            self.error("not in an architecture: nowhere to declare the signal");
            return;
        };
        let arch = path[..k].to_vec();
        let list = self.doc.list_mut(&arch, 0);
        let is = |n: &Node, id: &str| n.tpl().map(|t| t.id == id).unwrap_or(false);
        let blank = |n: &Node| n.is_placeholder() || matches!(&n.kind, NodeKind::Raw(s) if s.trim().is_empty());
        let end = list.iter().rposition(|n| !blank(n)).map(|i| i + 1).unwrap_or(0);
        let at = match (kind, list.iter().rposition(|n| is(n, kind))) {
            (_, Some(i)) => i + 1,
            ("constant", None) => list.iter().position(|n| is(n, "signal")).unwrap_or(end),
            _ => end,
        };
        // used in one of the declarations (a function): declared before it
        let at = path.get(k).filter(|p| p.0 == 0).map_or(at, |p| at.min(p.1));
        list.insert(at, Node::block(kind, &[name, ty, value], vec![]));
        self.changed();
        // back on the map line (its rows moved down by one), in normal mode
        self.mode = super::Mode::Normal;
        let path = self.doc.path_of(id).unwrap_or(path);
        self.focus(&path, RowKind::Header, field, ch.saturating_sub(1));
        let v = if value.is_empty() { String::new() } else { format!(" := {value}") };
        self.info(format!("{kind} {name} : {ty}{v} declared"));
    }
}
