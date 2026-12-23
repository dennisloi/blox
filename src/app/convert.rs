//! Code actions (`<space>ca`) for the numeric_std conversion dance:
//! wrapping operands in `unsigned()`, `std_logic_vector()`, `to_integer()`…
//! and the structural fix, keeping a counter as `unsigned` inside the
//! architecture instead of converting at every use.

use super::picker::{Edit, PickAct, PickItem};
use super::App;
use crate::doc::{Node, NodeKind, Path, RowKind};
use crate::template;
use std::collections::HashMap;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Ty {
    Slv,
    Unsigned,
    Signed,
    Int,
    Bit,
    Other,
}

/// Kind of a subtype indication text (`std_logic_vector(7 downto 0)`).
pub fn ty_of(t: &str) -> Ty {
    let base: String = t.trim().chars().take_while(|c| c.is_alphanumeric() || *c == '_').collect::<String>().to_ascii_lowercase();
    match base.as_str() {
        "std_logic_vector" | "std_ulogic_vector" => Ty::Slv,
        "unsigned" => Ty::Unsigned,
        "signed" => Ty::Signed,
        "integer" | "natural" | "positive" => Ty::Int,
        "std_logic" | "std_ulogic" => Ty::Bit,
        _ => Ty::Other,
    }
}

/// Identifier tokens of an expression: (start, end) byte ranges, skipping
/// literals, attributes (`x'length`) and calls / indexing (`f(`).
fn idents(expr: &str) -> Vec<(usize, usize)> {
    let b = expr.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        if c == b'"' {
            i += 1;
            while i < b.len() && b[i] != b'"' {
                i += 1;
            }
            i += 1;
        } else if c == b'\'' && b.get(i + 2) == Some(&b'\'') {
            i += 3;
        } else if c.is_ascii_alphabetic() {
            let s = i;
            while i < b.len() && (b[i].is_ascii_alphanumeric() || b[i] == b'_') {
                i += 1;
            }
            let attr = s > 0 && b[s - 1] == b'\'';
            let mut j = i;
            while j < b.len() && b[j] == b' ' {
                j += 1;
            }
            let call = b.get(j) == Some(&b'(');
            if !attr && !call {
                out.push((s, i));
            }
        } else if c.is_ascii_digit() {
            while i < b.len() && (b[i].is_ascii_alphanumeric() || b[i] == b'_' || b[i] == b'#') {
                i += 1;
            }
        } else {
            i += 1;
        }
    }
    out
}

fn has_arith(expr: &str) -> bool {
    let mut in_chr = false;
    for c in expr.chars() {
        match c {
            '\'' => in_chr = !in_chr,
            '+' | '-' | '*' | '/' if !in_chr => return true,
            _ => {}
        }
    }
    let l = format!(" {} ", expr.to_ascii_lowercase());
    l.contains(" mod ") || l.contains(" rem ")
}

fn has_relational(expr: &str) -> bool {
    expr.contains('=') || expr.contains('<') || expr.contains('>')
}

fn is_int_literal(s: &str) -> bool {
    let s = s.trim();
    !s.is_empty() && s.chars().all(|c| c.is_ascii_digit() || c == '_')
}

/// Wrap every identifier of kind `from` in `wrap(...)`.
fn wrap_idents(expr: &str, types: &HashMap<String, String>, from: Ty, wrap: &str) -> (String, usize) {
    let mut out = String::new();
    let mut last = 0;
    let mut n = 0;
    for (s, e) in idents(expr) {
        let name = expr[s..e].to_ascii_lowercase();
        if types.get(&name).map(|t| ty_of(t)) == Some(from) {
            out.push_str(&expr[last..s]);
            out.push_str(&format!("{wrap}({})", &expr[s..e]));
            last = e;
            n += 1;
        }
    }
    out.push_str(&expr[last..]);
    (out, n)
}

/// `e` of kind `from` as kind `to`; `len` is the target's `'length`.
fn convert(e: &str, from: Ty, to: Ty, len: &str) -> Option<String> {
    use Ty::*;
    Some(match (from, to) {
        (Slv, Unsigned) => format!("unsigned({e})"),
        (Slv, Signed) => format!("signed({e})"),
        (Unsigned | Signed, Slv) => format!("std_logic_vector({e})"),
        (Unsigned, Signed) => format!("signed({e})"),
        (Signed, Unsigned) => format!("unsigned({e})"),
        (Int, Unsigned) => format!("to_unsigned({e}, {len})"),
        (Int, Signed) => format!("to_signed({e}, {len})"),
        (Int, Slv) => format!("std_logic_vector(to_unsigned({e}, {len}))"),
        (Unsigned | Signed, Int) => format!("to_integer({e})"),
        (Slv, Int) => format!("to_integer(unsigned({e}))"),
        _ => return None,
    })
}

/// Arithmetic on vectors (`a + 1`, `a - b`) into a target of kind `tty`:
/// the `std_logic_vector` operands as `unsigned` / `signed`, the result
/// converted back; integer arithmetic into a vector converted as a whole.
fn arith_fixes(v: &str, tty: Ty, len: &str, types: &HashMap<String, String>) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for wrap in ["unsigned", "signed"] {
        let (inner, n) = wrap_idents(v, types, Ty::Slv, wrap);
        if n == 0 {
            continue;
        }
        let text = match tty {
            Ty::Slv => format!("std_logic_vector({inner})"),
            Ty::Int => format!("to_integer({inner})"),
            _ => inner,
        };
        out.push((text, format!("numeric_std arithmetic ({wrap})")));
    }
    let all_int = idents(v).iter().all(|&(s, e)| types.get(&v[s..e].to_ascii_lowercase()).map(|t| ty_of(t) == Ty::Int).unwrap_or(false));
    if all_int && matches!(tty, Ty::Slv | Ty::Unsigned | Ty::Signed) {
        if let Some(c) = convert(&format!("({v})"), Ty::Int, tty, len) {
            out.push((c, "integer result into a vector".into()));
        }
    }
    out
}

/// Simple name of a target (`q(3 downto 0)` -> `q`).
fn simple_name(t: &str) -> String {
    t.trim().chars().take_while(|c| c.is_alphanumeric() || *c == '_').collect()
}

impl App {
    /// name (lower case) -> declared type text, of the ports, signals,
    /// parameters… that can be used on the cursor's row.
    pub(crate) fn symbol_types(&self) -> HashMap<String, String> {
        let mut m = HashMap::new();
        // (the nearest declaration of a name last: it is the one meant)
        for d in self.names_here().into_iter().rev().filter(|d| d.object() && !d.ty().is_empty()) {
            m.insert(d.name.to_ascii_lowercase(), d.ty().to_string());
        }
        m
    }

    /// Fixes offered for the row under the cursor.
    pub(crate) fn code_actions(&self) -> Vec<PickItem> {
        let Some(row) = self.row() else { return Vec::new() };
        if row.kind != RowKind::Header {
            return self.reset_actions(&row.path, row.kind);
        }
        let node = self.doc.node(&row.path);
        let (Some(t), NodeKind::Block(b)) = (node.tpl(), &node.kind) else { return Vec::new() };
        let types = self.symbol_types();
        let mut out = self.cross_actions(&row.path);
        let set = |field: usize, text: String, detail: &str| PickItem {
            label: text.clone(),
            detail: detail.to_string(),
            tag: None,
            act: PickAct::Apply(Edit::SetField { path: row.path.clone(), field, text }),
        };
        match t.id {
            "assign" | "varassign" | "delayed" | "condassign" | "condvar" => {
                let target = simple_name(&b.fields[0]);
                let tty = types.get(&target.to_ascii_lowercase()).map(|s| ty_of(s)).unwrap_or(Ty::Other);
                let v = b.fields[1].trim();
                let len = format!("{target}'length");
                if has_arith(v) {
                    for (text, detail) in arith_fixes(v, tty, &len, &types) {
                        out.push(set(1, text, &detail));
                    }
                } else {
                    // single value: convert it to the target's type
                    let from = if is_int_literal(v) {
                        Some(Ty::Int)
                    } else {
                        let ids = idents(v);
                        (ids.len() == 1 && ids[0] == (0, v.len())).then(|| types.get(&v.to_ascii_lowercase()).map(|s| ty_of(s))).flatten()
                    };
                    if let Some(from) = from {
                        if from != tty {
                            if let Some(c) = convert(v, from, tty, &len) {
                                out.push(set(1, c, "convert to the target type"));
                            }
                        }
                    }
                }
                // structural fix: counters as unsigned
                let target_lc = target.to_ascii_lowercase();
                if tty == Ty::Slv && has_arith(v) && idents(v).iter().any(|&(s, e)| v[s..e].eq_ignore_ascii_case(&target)) {
                    if let Some(p) = self.signal_path(&target_lc) {
                        out.push(PickItem {
                            label: format!("make signal {target} unsigned"),
                            detail: "change its declaration; no conversions needed for arithmetic".into(),
                            tag: Some("REFACTOR"),
                            act: PickAct::Apply(Edit::RetypeSignal { path: p }),
                        });
                    } else if self.is_port(&target_lc) {
                        out.push(PickItem {
                            label: format!("count in an unsigned {target}_u, drive {target} from it"),
                            detail: format!("signal {target}_u : unsigned; {target} <= std_logic_vector({target}_u)"),
                            tag: Some("REFACTOR"),
                            act: PickAct::Apply(Edit::UnsignedShadow { name: target.clone() }),
                        });
                    }
                }
            }
            "assoc" => out.extend(self.map_line_actions(&row.path, &types)),
            "if" | "elsif" | "when" | "wait" => {
                let fi = 0;
                let v = b.fields[fi].trim();
                // (the `if` template writes the () itself)
                if has_relational(v) || has_arith(v) {
                    for wrap in ["unsigned", "signed"] {
                        let (inner, n) = wrap_idents(v, &types, Ty::Slv, wrap);
                        if n > 0 {
                            out.push(set(fi, inner, &format!("compare as {wrap}")));
                        }
                    }
                }
            }
            _ => {}
        }
        out.extend(self.case_actions(&row.path));
        out.extend(self.latch_actions(&row.path));
        out.extend(self.chain_actions(&row.path));
        out.extend(self.reset_actions(&row.path, row.kind));
        out.extend(self.operation_actions(&row.path));
        out
    }

    /// A port map line: what fits the port. Nothing connected: `open` (an
    /// output), a value (an input), a new signal named after the port; a
    /// signal of another type (into an input): converted; an expression on
    /// an output (not allowed): `open` or a new signal.
    fn map_line_actions(&self, path: &Path, types: &HashMap<String, String>) -> Vec<PickItem> {
        let mut out = Vec::new();
        let Some((dir, pty, width)) = self.map_port_at(path) else { return out };
        let NodeKind::Block(b) = &self.doc.node(path).kind else { return out };
        let formal = b.fields[0].trim().to_string();
        let v = b.fields[1].trim().to_string();
        let set = |text: String, detail: String| PickItem { label: text.clone(), detail, tag: None, act: PickAct::Apply(Edit::SetField { path: path.to_vec(), field: 1, text }) };
        let output = matches!(dir.as_str(), "out" | "inout" | "buffer");
        // a signal named after the port: `data_o` -> `data_s`
        let stem = ["_o", "_i", "_io", "_b"].iter().find_map(|s| formal.strip_suffix(s)).unwrap_or(&formal).to_string();
        let new_name = (1..).map(|k| if k == 1 { format!("{stem}_s") } else { format!("{stem}_{k}_s") }).find(|n| !types.contains_key(&n.to_ascii_lowercase())).unwrap();
        let connect = |name: String, kind: &'static str, value: String| PickItem {
            label: format!("connect a new {kind} {name}"),
            detail: format!("{kind} {name} : {pty}{}", if value.is_empty() { String::new() } else { format!(" := {value}") }),
            tag: Some("NEW"),
            act: PickAct::Apply(Edit::Connect { path: path.to_vec(), kind, name, ty: pty.clone(), value }),
        };
        let simple = !v.is_empty() && v.chars().all(|c| c.is_alphanumeric() || c == '_') && v.chars().next().map(|c| c.is_alphabetic()).unwrap_or(false);
        if v.is_empty() {
            if output {
                out.push(set("open".into(), format!("not connected ({dir} {pty})")));
            } else {
                let z = super::newsig::zero_of(&pty);
                if !z.is_empty() {
                    out.push(set(z, format!("a fixed value ({dir} {pty})")));
                }
            }
            out.push(connect(new_name, "signal", String::new()));
            return out;
        }
        if output && !simple && !v.eq_ignore_ascii_case("open") {
            // an output drives a signal: an expression can't take it
            out.push(set("open".into(), format!("an output can't drive `{v}`: not connected")));
            out.push(connect(new_name, "signal", String::new()));
            return out;
        }
        if !simple && !output && has_arith(&v) {
            // `START_ADDRESS + 1` into a vector port
            let len = width.map(|w| w.to_string()).unwrap_or_else(|| format!("{formal}'length"));
            for (text, detail) in arith_fixes(&v, ty_of(&pty), &len, types) {
                out.push(set(text, format!("{detail} into the port ({pty})")));
            }
            return out;
        }
        if simple && !output {
            let pk = ty_of(&pty);
            if let Some(from) = types.get(&v.to_ascii_lowercase()).map(|t| ty_of(t)) {
                if from != pk && from != Ty::Other && pk != Ty::Other {
                    let len = width.map(|w| w.to_string()).unwrap_or_else(|| format!("{v}'length"));
                    if let Some(c) = convert(&v, from, pk, &len) {
                        out.push(set(c, format!("convert to the port's type ({pty})")));
                    }
                }
            }
        }
        out
    }

    fn signal_path(&self, name: &str) -> Option<Path> {
        self.rows_all().into_iter().find(|p| {
            let n = self.doc.node(p);
            matches!((n.tpl(), &n.kind), (Some(t), NodeKind::Block(b)) if t.id == "signal" && b.fields[0].trim().eq_ignore_ascii_case(name))
        })
    }

    fn is_port(&self, name: &str) -> bool {
        let mut found = false;
        self.doc.walk(&mut |n| {
            if let (Some(t), NodeKind::Block(b)) = (n.tpl(), &n.kind) {
                if t.id == "port" && b.fields[0].trim().eq_ignore_ascii_case(name) {
                    found = true;
                }
            }
        });
        found
    }

    pub(super) fn show_code_actions(&mut self) {
        // port map lines look at the instantiated entity: the index as it is now
        let _ = self.ws.index();
        let items = self.code_actions();
        if items.is_empty() {
            self.info("no code actions here");
            return;
        }
        self.open_picker("code actions", items);
    }

    pub(super) fn apply_edit(&mut self, e: Edit) {
        self.checkpoint();
        match e {
            Edit::SetField { path, field, text } => {
                if let NodeKind::Block(b) = &mut self.doc.node_mut(&path).kind {
                    b.fields[field] = text;
                }
                self.changed();
                self.focus(&path, RowKind::Header, field, usize::MAX);
            }
            Edit::Replace { path, node } => self.replace_node(&path, *node),
            Edit::AddReset { path, body, values } => self.add_reset(&path, body, &values),
            Edit::GiveFirst { path, name, value } => self.give_first(&path, &name, &value),
            Edit::AddChoices { path, choices } => self.add_choices(&path, &choices),
            Edit::Connect { path, kind, name, ty, value } => {
                if let NodeKind::Block(b) = &mut self.doc.node_mut(&path).kind {
                    b.fields[1] = name.clone();
                }
                self.changed();
                self.focus(&path, RowKind::Header, 1, usize::MAX);
                self.declare(kind, &name, &ty, &value);
            }
            Edit::RetypeSignal { path } => {
                if let NodeKind::Block(b) = &mut self.doc.node_mut(&path).kind {
                    let ty = b.fields[1].trim().to_string();
                    let lower = ty.to_ascii_lowercase();
                    let rest = lower.find('(').map(|i| &ty[i..]).unwrap_or("");
                    b.fields[1] = format!("unsigned{rest}");
                }
                self.changed();
                self.info("signal is unsigned now: arithmetic needs no conversion (␣ca on other rows for the rest)");
            }
            Edit::Cross(plan) => self.cross(&plan),
            Edit::UnsignedShadow { name } => self.unsigned_shadow(&name),
        }
    }

    /// `value` (an slv port) -> `value_u : unsigned` in the architecture,
    /// every use inside the statements renamed, `value <= std_logic_vector(value_u)`.
    fn unsigned_shadow(&mut self, name: &str) {
        let types = self.symbol_types();
        let Some(ty) = types.get(&name.to_ascii_lowercase()).cloned() else { return };
        let (_, Some(a)) = self.current_unit() else {
            self.error("no architecture");
            return;
        };
        let shadow = format!("{name}_u");
        let range = ty.find('(').map(|i| ty[i..].to_string()).unwrap_or_default();
        // rename uses inside the architecture statements
        fn rename(l: &mut [Node], from: &str, to: &str) {
            for n in l {
                if let NodeKind::Block(b) = &mut n.kind {
                    let tid = b.tpl.clone();
                    for (fi, f) in b.fields.iter_mut().enumerate() {
                        // keep declarations / labels / comments
                        if matches!(tid.as_str(), "comment" | "hcomment") || tid.starts_with("section") || (fi == 0 && matches!(tid.as_str(), "process" | "seqproc" | "seqproc_all" | "instance" | "compinst" | "plaininst")) {
                            continue;
                        }
                        let mut out = String::new();
                        let mut last = 0;
                        for (s, e) in idents(f) {
                            if f[s..e].eq_ignore_ascii_case(from) {
                                out.push_str(&f[last..s]);
                                out.push_str(to);
                                last = e;
                            }
                        }
                        out.push_str(&f[last..]);
                        *f = out;
                    }
                    for c in &mut b.bodies {
                        rename(c, from, to);
                    }
                }
            }
        }
        let arch: Path = vec![(0, a)];
        rename(self.doc.list_mut(&arch, 1), name, &shadow);
        let sig = Node::block("signal", &[&shadow, &format!("unsigned{range}"), ""], vec![]);
        self.doc.list_mut(&arch, 0).push(sig);
        let stmts = self.doc.list_mut(&arch, 1);
        while stmts.last().map(|n| n.is_trivially_empty()).unwrap_or(false) {
            stmts.pop();
        }
        stmts.push(Node::raw(""));
        stmts.push(Node::block("assign", &[name, &format!("std_logic_vector({shadow})")], vec![]));
        let _ = template::by_id("signal");
        self.changed();
        self.info(format!("{name} is now computed as unsigned {shadow}; one conversion at the port"));
    }
}
