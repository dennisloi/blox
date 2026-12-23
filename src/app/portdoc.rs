//! The comment of a port / generic where the entity declares it, shown on
//! an instance's map line when it is selected, and with the suggestions.

use super::App;
use crate::doc::{NodeKind, RowKind};
use crate::signature::Signature;

/// The line (0-based) declaring `name` in a declaration list from line
/// `from` on (`name : …`, or one of `a, name : …`).
pub fn decl_line(text: &str, from: usize, name: &str) -> Option<usize> {
    let want = name.to_ascii_lowercase();
    text.lines().enumerate().skip(from).find(|(_, l)| {
        let code = l.split("--").next().unwrap_or("").to_ascii_lowercase();
        let Some(colon) = code.find(':') else { return false };
        code[..colon].split([',', '(']).any(|n| n.split_whitespace().last() == Some(want.as_str()))
    }).map(|(i, _)| i)
}

/// The default value (`:= …`) of `name` in a declaration list from line
/// `from` on, as written (up to its `;`, or the list's closing `)`).
pub fn decl_default(text: &str, from: usize, name: &str) -> Option<String> {
    let i = decl_line(text, from, name)?;
    let code = text.lines().nth(i)?.split("--").next().unwrap_or("");
    let (_, rest) = code.split_once(":=")?;
    let mut depth = 0i32;
    let mut out = String::new();
    let mut quote = false;
    for c in rest.chars() {
        match c {
            '"' => quote = !quote,
            '(' if !quote => depth += 1,
            ')' if !quote => {
                depth -= 1;
                if depth < 0 {
                    break;
                }
            }
            ';' if !quote && depth == 0 => break,
            _ => {}
        }
        out.push(c);
    }
    let v = out.trim().to_string();
    (!v.is_empty()).then_some(v)
}

/// The type of `name` in a declaration list from line `from` on: what is
/// after its `:` (and its mode), up to `:=`, `;` or the list's `)`.
pub fn decl_type(text: &str, from: usize, name: &str) -> Option<String> {
    let i = decl_line(text, from, name)?;
    let code = text.lines().nth(i)?.split("--").next().unwrap_or("");
    let (_, rest) = code.split_once(':')?;
    let rest = rest.split(":=").next().unwrap_or(rest);
    let mut depth = 0i32;
    let mut out = String::new();
    for c in rest.chars() {
        match c {
            '(' => depth += 1,
            ')' => {
                depth -= 1;
                if depth < 0 {
                    break;
                }
            }
            ';' if depth == 0 => break,
            _ => {}
        }
        out.push(c);
    }
    let t = out.trim();
    let t = ["in ", "out ", "inout ", "buffer "].iter().find_map(|m| t.strip_prefix(m)).unwrap_or(t).trim();
    (!t.is_empty()).then(|| t.to_string())
}

/// The comment of `name` in a declaration list from line `from` on (0-based):
/// the `--` at the end of its line, else the comment lines just above it.
pub fn decl_doc(text: &str, from: usize, name: &str) -> Option<String> {
    let lines: Vec<&str> = text.lines().collect();
    let want = name.to_ascii_lowercase();
    let declares = |l: &str| {
        let code = l.split("--").next().unwrap_or("").to_ascii_lowercase();
        let Some(colon) = code.find(':') else { return false };
        code[..colon].split(',').any(|n| n.trim() == want || n.trim().trim_start_matches('(').trim() == want || n.trim().ends_with(&format!("({want}")))
    };
    let i = (from..lines.len()).find(|&i| declares(lines[i]))?;
    if let Some(c) = lines[i].split_once("--").map(|(_, c)| c.trim()).filter(|c| !c.is_empty()) {
        return Some(c.to_string());
    }
    // comment lines above it (not a dashed separator)
    let mut above: Vec<String> = Vec::new();
    let mut k = i;
    while k > 0 {
        k -= 1;
        let t = lines[k].trim();
        let Some(c) = t.strip_prefix("--") else { break };
        let c = c.trim();
        if c.chars().all(|ch| ch == '-' || ch == '=') {
            if above.is_empty() {
                continue;
            }
            break;
        }
        above.push(c.to_string());
    }
    above.reverse();
    let s = above.join(" ");
    (!s.is_empty()).then_some(s)
}

/// A function or a procedure of the file.
fn signature_of(n: &crate::doc::Node) -> Option<Signature> {
    let NodeKind::Block(b) = &n.kind else { return None };
    let d = n.decl().filter(|_| matches!(b.tpl.as_str(), "function" | "funcdecl" | "procedure" | "procdecl"))?;
    let params = b.bodies[0].iter().filter_map(|p| p.decl());
    let params = params.flat_map(|p| {
        let what = [p.mode(), p.ty()].join(" ").trim_start_matches("in ").to_string();
        let what = if p.value().is_empty() { what } else { format!("{what} := {}", p.value()) };
        p.name.split(',').map(move |x| (x.trim().to_string(), what.clone())).collect::<Vec<_>>()
    });
    Some(Signature { name: d.name.trim().to_string(), package: String::new(), params: params.collect(), result: if b.tpl.starts_with("func") { d.ty().to_string() } else { String::new() } })
}

impl App {
    /// The map line under the cursor: (formal, its doc, its type).
    pub(crate) fn map_line_doc(&self) -> Option<(String, Option<String>, String)> {
        let r = self.row()?;
        if r.kind != RowKind::Header || r.path.len() < 2 {
            return None;
        }
        let me = self.doc.node(&r.path);
        let NodeKind::Block(a) = &me.kind else { return None };
        if a.tpl != "assoc" {
            return None;
        }
        let body = r.path.last()?.0;
        let NodeKind::Block(inst) = &self.doc.node(&r.path[..r.path.len() - 1]).kind else { return None };
        if !inst.is_instance() {
            return None;
        }
        let formal = a.fields.first()?.trim().to_string();
        if formal.is_empty() {
            return None;
        }
        let ent = inst.unit();
        let e = self.ws.index_now().entities.get(&ent)?;
        let what = if body == 0 {
            e.generics.iter().find(|g| g.name.eq_ignore_ascii_case(&formal)).map(|g| g.default.as_ref().map(|d| format!("generic := {d}")).unwrap_or_else(|| "generic".into()))?
        } else {
            e.ports.iter().find(|p| p.name.eq_ignore_ascii_case(&formal)).map(|p| match self.port_default(&ent, &p.name) {
                Some(d) => format!("{} {} := {d}", p.dir, p.ty),
                None => format!("{} {}", p.dir, p.ty),
            })?
        };
        Some((formal.clone(), self.entity_doc(&ent, &formal), what))
    }

    /// The default value of a port `name` of entity `ent`.
    pub(crate) fn port_default(&self, ent: &str, name: &str) -> Option<String> {
        let e = self.ws.index_now().entities.get(ent)?;
        let text = self.text_of_file(&e.file)?;
        decl_default(&text, (e.line as usize).saturating_sub(1), name)
    }

    /// The comment of a port / generic `name` of entity `ent`.
    pub(crate) fn entity_doc(&self, ent: &str, name: &str) -> Option<String> {
        let e = self.ws.index_now().entities.get(ent)?;
        let text = self.text_of_file(&e.file)?;
        decl_doc(&text, (e.line as usize).saturating_sub(1), name)
    }

    /// The name under the cursor is a constant (or a generic) of this file:
    /// `ⓘ NAME : type := value` (and its comment), not on its own row.
    fn constant_hint(&self) -> Option<String> {
        let word = self.word_under_cursor()?;
        let here = self.row()?.id;
        let d = self.doc.name_at(&self.row()?.path, &word).filter(|d| d.node.id != here && matches!(d.t.id, "constant" | "generic"))?;
        let mut h = if d.value().is_empty() { format!("ⓘ {word} : {}", d.ty()) } else { format!("ⓘ {word} : {} := {}", d.ty(), d.value()) };
        let NodeKind::Block(b) = &d.node.kind else { return None };
        if let Some(c) = b.trail.as_deref().map(str::trim).filter(|c| !c.is_empty()) {
            h.push_str(&format!(" · {c}"));
        }
        Some(h)
    }

    /// Typing an argument of a function or a procedure: which one it is.
    fn argument_hint(&self) -> Option<String> {
        if self.mode != super::Mode::Insert || self.doc.lang != crate::lang::Lang::Vhdl {
            return None;
        }
        let r = self.row().filter(|r| r.kind == RowKind::Header)?;
        let mut before: String = self.field_text(self.cur.row, self.cur.field)?.chars().take(self.cur.ch).collect();
        // (a procedure call has its parentheses around the field)
        if let NodeKind::Block(b) = &self.doc.node(&r.path).kind {
            if b.tpl == "call" && self.cur.field == 1 {
                before = format!("{}({before}", b.fields[0].trim());
            }
        }
        let calls = crate::signature::calls(&before);
        if calls.is_empty() {
            return None;
        }
        let here = self.names_here();
        let h = calls.iter().find_map(|c| {
            let mine: Vec<Signature> = here.iter().filter(|d| d.is(&c.name)).filter_map(|d| signature_of(d.node)).collect();
            crate::signature::describe(c, &mine)
                .or_else(|| crate::signature::describe(c, self.ws.index_now().subprograms.get(&c.name.to_ascii_lowercase())?))
                .or_else(|| crate::signature::describe(c, &[crate::signature::standard(&c.name)?]))
        })?;
        Some(format!("ⓘ {h}"))
    }

    /// After a key or a click: the hint of the selected map line.
    pub(crate) fn update_port_hint(&mut self) {
        let id = self.row().map(|r| r.id);
        // on a map line: the index as it is now (the entity may have changed)
        let on_map = self.row().map(|r| r.kind == RowKind::Header && self.doc.node(&r.path).tpl().map(|t| t.id) == Some("assoc")).unwrap_or(false);
        if !on_map {
            self.port_hint = match (id, self.argument_hint().or_else(|| self.constant_hint()).or_else(|| self.width_hint())) {
                (Some(id), Some(h)) => Some((id, h)),
                _ => None,
            };
            self.cap_hint();
            return;
        }
        let _ = self.ws.index();
        let hint = self.map_line_doc().map(|(_, doc, what)| match doc {
            Some(d) => format!("ⓘ {d} · {what}"),
            None => format!("ⓘ {what}"),
        });
        self.port_hint = match (id, hint) {
            (Some(id), Some(h)) => Some((id, h)),
            _ => None,
        };
        self.cap_hint();
    }

    /// A hint stays short (a ROM constant's value would fill the row).
    fn cap_hint(&mut self) {
        if let Some((_, h)) = self.port_hint.as_mut() {
            if h.chars().count() > 140 {
                *h = format!("{}…", h.chars().take(139).collect::<String>());
            }
        }
    }
}
