//! The suggestions while typing: keywords and snippets, types, declared
//! names, whole values, paths, and vhdl_lang's completions (Ctrl-Space).

use super::{char_len, convert, App, CompReq, Mode, Popup, PopupKind, TargetKind};
use crate::analysis::Req;
use crate::doc::{Decl, NodeKind, RowKind};
use crate::template::{self, Ctx, Declares, FieldDef, FieldKind};
use std::path::PathBuf;

/// Hex words that stand out in a waveform (`x"DEADBEEF"`).
const FUN_HEX: &[&str] = &["DEADBEEF", "CAFEBABE", "FEEDFACE", "8BADF00D", "DEADC0DE", "BAADF00D", "C0FFEE", "DECADE", "C0DE", "BEEF", "CAFE", "F00D", "ACE", "BAD"];

/// Suggestions that declare the name on an empty statement row.
const NEW_SIGNAL: &str = "＋ new signal : ";
const NEW_VARIABLE: &str = "＋ new variable : ";

/// How a declared name is assigned to (None: it can't be).
fn target_of(d: &Decl<'_>) -> Option<TargetKind> {
    match (d.t.id, d.kind()) {
        ("port" | "param", _) if d.mode() == "in" => None,
        ("port", _) | (_, "signal") => Some(TargetKind::Signal),
        (_, "variable") => Some(TargetKind::Variable),
        _ => None,
    }
}

impl App {
    /// Keywords and snippets usable in `ctx` that match `prefix` (by the
    /// word itself or by a word of their description).
    fn keyword_items(ctx: Ctx, prefix: &str) -> Vec<(String, String)> {
        let p = prefix.to_ascii_lowercase();
        let title_match = |title: &str| title.split(|c: char| !c.is_alphanumeric() && c != '_').any(|w| w.to_ascii_lowercase().starts_with(&p));
        let mut direct = Vec::new();
        let mut by_title = Vec::new();
        for t in template::TEMPLATES.iter().filter(|t| t.ctxs.contains(&ctx)) {
            if let Some(w) = t.triggers.iter().find(|w| w.starts_with(&p)) {
                direct.push((w.to_string(), t.title.to_string()));
            } else if let Some(w) = t.triggers.first() {
                if title_match(t.title) {
                    by_title.push((w.to_string(), t.title.to_string()));
                }
            }
        }
        for sn in crate::snippets::SNIPPETS.iter().filter(|sn| sn.ctx == ctx) {
            if sn.word.starts_with(&p) {
                direct.push((sn.word.to_string(), format!("snippet · {}", sn.title)));
            } else if title_match(sn.title) {
                by_title.push((sn.word.to_string(), format!("snippet · {}", sn.title)));
            }
        }
        direct.extend(by_title);
        direct
    }

    /// While the first word of a raw row is being typed, offer the
    /// keywords it could become (`arch` -> architecture, Tab accepts).
    /// Suggestions that open by themselves: keywords while typing the first
    /// word of a raw row (`arch` -> architecture), subtypes in type fields.
    pub(super) fn update_keyword_popup(&mut self) {
        // text files (vhdl_ls.toml, .blox/project.toml ...): paths
        if self.mode == Mode::Insert && self.doc.lang == crate::lang::Lang::Text {
            let word = self.word_before_cursor();
            let items = self.path_items(&word);
            let only_exact = items.len() == 1 && items[0].0 == word;
            if !items.is_empty() && !only_exact && (!word.is_empty()) {
                let sel = match &self.popup {
                    Some(p) if p.kind == PopupKind::Names => p.items.get(p.sel).and_then(|(l, _)| items.iter().position(|(m, _)| m == l)).unwrap_or(0),
                    _ => 0,
                };
                self.popup = Some(Popup { kind: PopupKind::Names, all: items.clone(), items, sel });
            } else if self.popup.as_ref().map(|p| p.kind != PopupKind::Completion).unwrap_or(false) {
                self.popup = None;
            }
            return;
        }
        // constraint files: ports, nets, pins, IO standards
        if self.mode == Mode::Insert && self.doc.lang.is_constraints() {
            let fd = self.field_def(self.cur.row, self.cur.field).filter(|fd| matches!(fd.kind, FieldKind::Name | FieldKind::Expr));
            if let Some(fd) = fd {
                let word = self.word_before_cursor();
                let items = self.constraint_items(fd, &word);
                let only_exact = items.len() == 1 && items[0].0.eq_ignore_ascii_case(&word);
                if !items.is_empty() && !only_exact {
                    let sel = match &self.popup {
                        Some(p) if p.kind == PopupKind::Names => p.items.get(p.sel).and_then(|(l, _)| items.iter().position(|(m, _)| m == l)).unwrap_or(0),
                        _ => 0,
                    };
                    self.popup = Some(Popup { kind: PopupKind::Names, all: items.clone(), items, sel });
                } else if self.popup.as_ref().map(|p| p.kind != PopupKind::Completion).unwrap_or(false) {
                    self.popup = None;
                }
                return;
            }
        }
        let wanted = |app: &App| -> Option<(PopupKind, Vec<(String, String)>)> {
            let r = app.row()?;
            if r.kind != RowKind::Header || app.mode != Mode::Insert {
                return None;
            }
            match &app.doc.node(&r.path).kind {
                NodeKind::Raw(s) => {
                    if s.is_empty() || s.contains(char::is_whitespace) || app.cur.ch < char_len(s) {
                        return None;
                    }
                    let ctx = app.doc.ctx_at(&r.path);
                    let mut items = Self::keyword_items(ctx, s);
                    // assignment targets: `val` -> `value <= ` / `v_cnt := `
                    items.extend(app.target_items(ctx, s));
                    (!items.is_empty()).then_some((PopupKind::Keyword, items))
                }
                NodeKind::Block(_) => {
                    // an input's value in a port map: what to put when it doesn't matter
                    if let Some(items) = app.dont_care_items() {
                        let typed = app.field_text(app.cur.row, app.cur.field).unwrap_or("").trim().to_ascii_lowercase();
                        let mut items: Vec<(String, String)> = items.into_iter().filter(|(l, _)| l.to_ascii_lowercase().starts_with(&typed)).collect();
                        // the signals here that fit, before the values and new ones
                        if typed.is_empty() {
                            items.splice(0..0, app.existing_actuals());
                        }
                        items.extend(app.new_signal_items());
                        if !items.is_empty() && !(items.len() == 1 && items[0].0.eq_ignore_ascii_case(&typed)) {
                            return Some((PopupKind::Values, items));
                        }
                    }
                    // a port / generic map line: the entity's formals not used yet
                    let word = app.word_before_cursor();
                    if let Some(items) = app.formal_items(&word) {
                        let only_exact = items.len() == 1 && items[0].0.eq_ignore_ascii_case(&word);
                        return (!items.is_empty() && !only_exact).then_some((PopupKind::Names, items));
                    }
                    let fd = app.field_def(app.cur.row, app.cur.field)?;
                    if matches!(fd.kind, FieldKind::Expr | FieldKind::Name) {
                        let text = app.field_text(app.cur.row, app.cur.field)?;
                        let head: String = text.chars().take(app.cur.ch).collect();
                        let word = app.word_before_cursor();
                        // not inside a character / string literal or after a tick
                        let in_lit = head.matches('\'').count() % 2 == 1 || head.matches('"').count() % 2 == 1;
                        // `packet_s.`: the elements of its record
                        if let Some(items) = app.element_items(&head, &word).or_else(|| app.member_items(&head, &word, false)).filter(|_| !in_lit) {
                            let only_exact = items.len() == 1 && items[0].0.eq_ignore_ascii_case(&word);
                            return (!items.is_empty() && !only_exact).then_some((PopupKind::Names, items));
                        }
                        // a value, a comparison, a choice of an enumeration
                        let literals = if in_lit { Vec::new() } else { app.literal_items(&head, &word) };
                        let choice = matches!(fd.name, "choice");
                        if !literals.is_empty() && (!word.is_empty() || !choice) {
                            let only_exact = literals.len() == 1 && literals[0].0.eq_ignore_ascii_case(&word);
                            let mut items = literals;
                            if !choice && !word.is_empty() {
                                items.extend(app.name_items(&word, fd));
                            }
                            return (!only_exact).then_some((PopupKind::Names, items));
                        }
                        // an empty actual of a port map: the signal this port could be
                        if word.is_empty() && !in_lit && text.trim().is_empty() {
                            let mut items = app.existing_actuals();
                            items.extend(app.new_signal_items());
                            return (!items.is_empty()).then_some((PopupKind::Names, items));
                        }
                        if word.is_empty() || in_lit || head.ends_with(&format!("'{word}")) {
                            return None;
                        }
                        let mut items = app.name_items(&word, fd);
                        // nothing to complete when the only candidate is what is typed
                        let only_exact = items.len() == 1 && items[0].0.eq_ignore_ascii_case(&word);
                        let items = if only_exact { Vec::new() } else { std::mem::take(&mut items) };
                        // a port map's actual nothing declares: offer to declare it
                        let mut items = items;
                        items.extend(app.new_signal_items());
                        return (!items.is_empty()).then_some((PopupKind::Names, items));
                    }
                    if !matches!(fd.kind, FieldKind::Type) {
                        return None;
                    }
                    let text = app.field_text(app.cur.row, app.cur.field)?;
                    let word = app.word_before_cursor();
                    if text.contains('(') || app.cur.ch < char_len(text) {
                        return None;
                    }
                    let of = app.member_items(text, &word, true);
                    if of.is_none() && (word.is_empty() || text.contains('.')) {
                        return None;
                    }
                    let items = of.unwrap_or_else(|| app.type_items(&word));
                    let only_exact = items.len() == 1 && items[0].0.eq_ignore_ascii_case(&word);
                    (!items.is_empty() && !only_exact).then_some((PopupKind::Types, items))
                }
            }
        };
        match wanted(self) {
            Some((kind, items)) => {
                let sel = match &self.popup {
                    Some(p) if p.kind == kind => p.items.get(p.sel).and_then(|(l, _)| items.iter().position(|(m, _)| m == l)).unwrap_or(0),
                    _ => 0,
                };
                self.popup = Some(Popup { kind, all: items.clone(), items, sel });
            }
            None => {
                if self.popup.as_ref().map(|p| p.kind != PopupKind::Completion).unwrap_or(false) {
                    self.popup = None;
                }
            }
        }
    }

    /// Common subtypes plus the types declared in this document. `…` marks
    /// where the cursor goes after accepting.
    fn type_items(&self, prefix: &str) -> Vec<(String, String)> {
        const TYPES: &[(&str, &str)] = &[
            ("std_logic", "ieee.std_logic_1164"),
            ("std_logic_vector(… downto 0)", "ieee.std_logic_1164"),
            ("unsigned(… downto 0)", "ieee.numeric_std"),
            ("signed(… downto 0)", "ieee.numeric_std"),
            ("std_ulogic", "ieee.std_logic_1164"),
            ("std_ulogic_vector(… downto 0)", "ieee.std_logic_1164"),
            ("integer", "std"),
            ("integer range 0 to …", "std"),
            ("natural", "std"),
            ("positive", "std"),
            ("boolean", "std"),
            ("bit", "std"),
            ("bit_vector(… downto 0)", "std"),
            ("string", "std"),
            ("time", "std"),
            ("real", "std"),
        ];
        let p = prefix.to_ascii_lowercase();
        let mut out: Vec<(String, String)> = Vec::new();
        for d in self.names_here() {
            if d.t.declares() == Some(Declares::Type) && d.name.to_ascii_lowercase().starts_with(&p) {
                out.push((d.name.to_string(), format!("{} in this file", if d.t.id == "record" { "record" } else { "type" })));
            }
        }
        for package in self.used_packages() {
            for x in self.package_items(&package, prefix, true) {
                if !out.iter().any(|(l, _)| l.eq_ignore_ascii_case(x.0.split('(').next().unwrap_or(""))) {
                    out.push(x);
                }
            }
        }
        out.extend(TYPES.iter().filter(|(l, _)| l.starts_with(&p)).map(|(l, d)| (l.to_string(), d.to_string())));
        out
    }

    pub(super) fn accept_popup(&mut self) {
        match self.popup.as_ref().map(|p| p.kind) {
            Some(PopupKind::Keyword) => self.accept_keyword(),
            Some(PopupKind::Types | PopupKind::Names) => self.accept_type(),
            Some(PopupKind::Values) => self.accept_value(),
            _ => self.accept_completion(),
        }
    }

    /// In the formal of a port / generic map line: the instantiated entity's
    /// ports (generics) not yet used in that map, starting with `word`.
    pub(crate) fn formal_items(&self, word: &str) -> Option<Vec<(String, String)>> {
        let r = self.row()?;
        if r.kind != RowKind::Header || self.cur.field != 0 || r.path.len() < 2 {
            return None;
        }
        let me = self.doc.node(&r.path);
        if me.tpl().map(|t| t.id) != Some("assoc") {
            return None;
        }
        let parent_path = &r.path[..r.path.len() - 1];
        let body = r.path.last()?.0;
        let NodeKind::Block(inst) = &self.doc.node(parent_path).kind else { return None };
        if !inst.is_instance() {
            return None;
        }
        let ent = inst.unit();
        let idx = self.ws.index_now();
        let e = idx.entities.get(&ent)?;
        // the formals the other lines of this map already use
        let used: Vec<String> = inst.bodies.get(body)?.iter().filter(|n| n.id != me.id).filter_map(|n| match &n.kind {
            NodeKind::Block(b) => b.fields.first().map(|f| f.trim().to_ascii_lowercase()),
            _ => None,
        }).collect();
        let p = word.to_ascii_lowercase();
        // (the ones the map has already come last: a line may be meant for one again)
        // (while something is typed: with nothing, only the ones still free)
        let keep = |name: &str| name.to_ascii_lowercase().starts_with(&p) && (!p.is_empty() || !used.contains(&name.to_ascii_lowercase()));
        // the generic map is the instance's first body, the port map the second
        let items: Vec<(String, String)> = if body == 0 {
            e.generics.iter().filter(|g| keep(&g.name)).map(|g| (g.name.clone(), g.default.as_ref().map(|d| format!(":= {d}")).unwrap_or_else(|| "generic".into()))).collect()
        } else {
            e.ports.iter().filter(|s| keep(&s.name)).map(|s| (s.name.clone(), format!("{} {}", s.dir, s.ty))).collect()
        };
        // a port's default value (an input left out of the map takes it)
        let items: Vec<(String, String)> = if body == 0 {
            items
        } else {
            items.into_iter().map(|(n, d)| match self.port_default(&ent, &n) {
                Some(v) => (n, format!("{d} := {v}")),
                None => (n, d),
            }).collect()
        };
        // with what the entity's comment says about each
        let mut items: Vec<(String, String)> = items.into_iter().map(|(n, d)| match self.entity_doc(&ent, &n) {
            Some(doc) => (n, format!("{d} · {doc}")),
            None => (n, d),
        }).collect();
        let is_used = |n: &str| used.contains(&n.to_ascii_lowercase());
        items.sort_by_key(|(n, _)| is_used(n));
        for (n, d) in items.iter_mut() {
            if is_used(n) {
                *d = format!("{d} · already mapped");
            }
        }
        Some(items)
    }

    /// A whole value: the field becomes it.
    fn accept_value(&mut self) {
        let Some(p) = self.popup.take() else { return };
        let Some((label, detail)) = p.items.get(p.sel).cloned() else { return };
        if self.declare_from(&label, &detail) {
            return;
        }
        if let Some(f) = self.field_mut() {
            *f = label.clone();
            self.cur.ch = char_len(&label);
            self.changed();
        }
    }

    /// A suggestion that declares what it names (`＋ new signal : …`): the
    /// field takes the name and the declaration goes where it belongs.
    fn declare_from(&mut self, label: &str, detail: &str) -> bool {
        let kind = ["＋ new signal : ", "＋ new constant : ", "＋ new port : "].iter().find(|k| detail.starts_with(**k)).copied();
        let Some(kind) = kind else { return false };
        let rest = &detail[kind.len()..];
        if let Some(f) = self.field_mut() {
            *f = label.to_string();
            self.cur.ch = char_len(label);
            self.changed();
        }
        match kind {
            "＋ new signal : " => self.declare_signal(label, rest),
            "＋ new constant : " => {
                let (ty, v) = rest.split_once(" := ").unwrap_or((rest, ""));
                self.declare_constant(label, ty, v);
            }
            _ => {
                let (mode, ty) = rest.split_once(' ').unwrap_or(("in", rest));
                self.declare_port(label, mode, ty);
            }
        }
        true
    }

    /// In the value of a port map line whose port is an input: values to
    /// put when it doesn't matter, sized to the port (zeros, ones, patterns).
    pub(crate) fn dont_care_items(&self) -> Option<Vec<(String, String)>> {
        let r = self.row()?;
        if r.kind != RowKind::Header || self.cur.field != 1 || r.path.len() < 2 {
            return None;
        }
        let super::newsig::PortHere { port, env, .. } = self.port_here(&r.path)?;
        // an output nobody reads: left unconnected
        if matches!(port.dir.as_str(), "out" | "inout" | "buffer") {
            return Some(vec![("open".into(), "not connected".into())]);
        }
        if port.dir != "in" {
            return None;
        }
        let ty = port.ty.trim().to_ascii_lowercase();
        let base = ty.split('(').next().unwrap_or("").trim().to_string();
        let shape = crate::design::shape_of(&port.ty, &env);
        let mut out: Vec<(String, String)> = Vec::new();
        match base.as_str() {
            "std_logic" | "std_ulogic" | "bit" => {
                out.push(("'0'".into(), "0".into()));
                out.push(("'1'".into(), "1".into()));
            }
            "boolean" => {
                out.push(("false".into(), "boolean".into()));
                out.push(("true".into(), "boolean".into()));
            }
            "integer" | "natural" => out.push(("0".into(), base.clone())),
            "positive" => out.push(("1".into(), base.clone())),
            _ if base.starts_with("integer") => out.push(("0".into(), "integer".into())),
            _ => {
                out.push(("(others => '0')".into(), "all zeros, any width".into()));
                out.push(("(others => '1')".into(), "all ones, any width".into()));
                if let Some(w) = shape.width().filter(|w| *w > 1 && *w <= 256) {
                    let lit = |bits: &dyn Fn(usize) -> bool| -> String {
                        if w % 4 == 0 {
                            let hex: String = (0..w / 4).map(|k| {
                                let v: u32 = (0..4).map(|b| if bits(w - 1 - (k * 4 + b)) { 8 >> b } else { 0 }).sum();
                                std::char::from_digit(v, 16).unwrap().to_ascii_uppercase()
                            }).collect();
                            format!("x\"{hex}\"")
                        } else {
                            format!("\"{}\"", (0..w).map(|k| if bits(w - 1 - k) { '1' } else { '0' }).collect::<String>())
                        }
                    };
                    out.push((lit(&|_| false), format!("zeros, {w} bits")));
                    // patterns from the left (the MSB)
                    out.push((lit(&|i| (w - 1 - i) % 2 == 0), format!("1010… pattern, {w} bits")));
                    out.push((lit(&|i| (w - 1 - i) % 2 == 1), format!("0101… pattern, {w} bits")));
                    // easy to spot in a waveform: a hex word that fills it exactly
                    // (repeated when it is shorter), the longest ones first
                    if w % 4 == 0 {
                        let n = w / 4;
                        let mut words: Vec<&str> = FUN_HEX.iter().copied().filter(|h| n % h.len() == 0).collect();
                        words.sort_by_key(|h| std::cmp::Reverse(h.len()));
                        for h in words.into_iter().take(4) {
                            let v = h.repeat(n / h.len());
                            out.push((format!("x\"{v}\""), format!("{h}, easy to spot")));
                        }
                    }
                }
            }
        }
        Some(out)
    }

    fn accept_type(&mut self) {
        let Some(p) = self.popup.take() else { return };
        let Some((label, detail)) = p.items.get(p.sel).cloned() else { return };
        if self.declare_from(&label, &detail) {
            return;
        }
        let plen = char_len(&self.word_before_cursor());
        let ch = self.cur.ch;
        let marker = label.chars().position(|c| c == '…');
        let text: String = label.chars().filter(|c| *c != '…').collect();
        if let Some(f) = self.field_mut() {
            let mut head: String = f.chars().take(ch - plen).collect();
            let tail: String = f.chars().skip(ch).collect();
            // `(oth` + `(others => '0')`: don't double the parenthesis
            if text.starts_with('(') && head.ends_with('(') {
                head.pop();
            }
            let hl = char_len(&head);
            *f = format!("{head}{text}{tail}");
            self.cur.ch = hl + marker.unwrap_or(char_len(&text));
            self.changed();
        }
        // a folder: go on with what is in it
        if self.doc.lang == crate::lang::Lang::Text && text.ends_with('/') {
            self.update_keyword_popup();
        }
    }

    /// File system entries completing `typed` (a path relative to the
    /// project root, as vhdl_ls reads them; `~/` and absolute
    /// paths work too). Folders end with `/`; VHDL-ish files come first.
    fn path_items(&self, typed: &str) -> Vec<(String, String)> {
        if typed.is_empty() || typed.starts_with('#') {
            return Vec::new();
        }
        let base = self.ws.project.as_ref().map(|p| p.root.clone()).or_else(|| self.file.as_ref().and_then(|f| f.parent().map(|d| d.to_path_buf()))).unwrap_or_else(|| PathBuf::from("."));
        let (dir_part, name_part) = match typed.rfind('/') {
            Some(i) => (&typed[..i + 1], &typed[i + 1..]),
            None => ("", typed),
        };
        let dir = if let Some(rest) = dir_part.strip_prefix("~/") {
            std::env::var_os("HOME").map(|h| PathBuf::from(h).join(rest)).unwrap_or_default()
        } else if dir_part.starts_with('/') {
            PathBuf::from(dir_part)
        } else {
            base.join(dir_part)
        };
        let Ok(rd) = std::fs::read_dir(&dir) else { return Vec::new() };
        let low = name_part.to_ascii_lowercase();
        let mut v: Vec<(u8, String, String)> = rd
            .flatten()
            .filter_map(|e| {
                let name = e.file_name().to_string_lossy().to_string();
                if name.starts_with('.') && !name_part.starts_with('.') {
                    return None;
                }
                if !name.to_ascii_lowercase().starts_with(&low) {
                    return None;
                }
                let is_dir = e.path().is_dir();
                let ext = e.path().extension().map(|x| x.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
                let (rank, detail) = if is_dir {
                    let module = e.path().join("hdl").is_dir();
                    (if module { 0 } else { 1 }, if module { "module (hdl/)".to_string() } else { "folder".to_string() })
                } else if matches!(ext.as_str(), "vhd" | "vhdl" | "lpf" | "ldc" | "rvl") {
                    (0, ext.clone())
                } else {
                    (2, "file".into())
                };
                Some((rank, format!("{dir_part}{name}{}", if is_dir { "/" } else { "" }), detail))
            })
            .collect();
        v.sort();
        v.truncate(200);
        v.into_iter().map(|(_, l, d)| (l, d)).collect()
    }

    /// The packages of the project the file uses (`use work.util.all`).
    fn used_packages(&self) -> Vec<String> {
        let idx = self.ws.index_now();
        let mut out: Vec<String> = Vec::new();
        self.doc.walk(&mut |n| match &n.kind {
            NodeKind::Block(b) if b.tpl == "use" => {
                for u in b.fields[0].split(',') {
                    let mut parts = u.trim().split('.').skip(1).map(|p| p.trim().to_ascii_lowercase());
                    let (Some(p), Some(all)) = (parts.next(), parts.next()) else { continue };
                    if all == "all" && idx.packages.contains_key(&p) && !out.contains(&p) {
                        out.push(p);
                    }
                }
            }
            _ => {}
        });
        out
    }

    /// What a package of the project declares, starting with `word`: its
    /// constants and functions, or its types.
    fn package_items(&self, package: &str, word: &str, types: bool) -> Vec<(String, String)> {
        let idx = self.ws.index_now();
        let Some(names) = idx.packages.get(package) else { return Vec::new() };
        let p = word.to_ascii_lowercase();
        let spelled = |n: &String| idx.spelling.get(n).unwrap_or(n).clone();
        let mut out: Vec<(String, String)> = Vec::new();
        if types {
            for (n, def) in names.types.iter().filter(|(n, _)| n.starts_with(&p)) {
                let what = def.split(|c: char| !c.is_alphanumeric()).next().filter(|w| matches!(w.to_ascii_lowercase().as_str(), "record" | "array")).unwrap_or("type");
                let open = if def.contains("<>") { "(… downto 0)" } else { "" };
                out.push((format!("{}{open}", spelled(n)), format!("{} · {package}", what.to_ascii_lowercase())));
            }
        } else {
            for (n, v) in names.values.iter().filter(|(n, _)| n.starts_with(&p)) {
                let value = if v.text.is_empty() || v.text.chars().count() > 30 { String::new() } else { format!(" := {}", v.text) };
                out.push((spelled(n), format!("constant : {}{value} · {package}", v.ty)));
            }
            for s in idx.subprograms.iter().filter(|(n, _)| n.starts_with(&p)).flat_map(|(_, l)| l).filter(|s| s.package == package && !s.result.is_empty()) {
                let label = if s.params.is_empty() { s.name.clone() } else { format!("{}(…)", s.name) };
                out.push((label, format!("function → {} · {package}", s.result)));
            }
        }
        out.sort();
        out.dedup_by(|a, b| a.0 == b.0);
        out
    }

    /// After `util.` or `work.util.`: what the package declares.
    fn member_items(&self, head: &str, word: &str, types: bool) -> Option<Vec<(String, String)>> {
        let before = head.strip_suffix(word)?.strip_suffix('.')?;
        let package = before.rsplit(|c: char| !c.is_alphanumeric() && c != '_').next()?.to_ascii_lowercase();
        let of = before[..before.len() - package.len()].trim_end();
        // (`rec_s.util.`: an element)
        if of.ends_with('.') && !of.to_ascii_lowercase().ends_with("work.") {
            return None;
        }
        self.ws.index_now().packages.contains_key(&package).then(|| self.package_items(&package, word, types))
    }

    /// Names visible in the document, common numeric_std functions, and
    /// `(others => '0')` where a vector value is expected.
    fn name_items(&self, word: &str, fd: &FieldDef) -> Vec<(String, String)> {
        let p = word.to_ascii_lowercase();
        let starts = |l: &str| l.to_ascii_lowercase().starts_with(&p);
        let mut out: Vec<(String, String)> = Vec::new();
        if fd.name == "component" {
            // declared here, then the project's and the vendor's
            self.doc.walk(&mut |n| match &n.kind {
                NodeKind::Block(b) if b.tpl == "component" && starts(b.fields[0].trim()) => out.push((b.fields[0].trim().to_string(), format!("component · {} ports", b.bodies[1].iter().filter(|p| p.decl().is_some()).count()))),
                _ => {}
            });
            let idx = self.ws.index_now();
            let mut more: Vec<(String, String)> = idx
                .entities
                .values()
                .filter(|e| (e.component || self.ws.primitives.contains(&e.name)) && starts(&e.name) && !out.iter().any(|(l, _)| l.eq_ignore_ascii_case(&e.name)))
                .map(|e| (idx.spelling.get(&e.name).unwrap_or(&e.name).clone(), format!("component · {} ports · {}", e.ports.len(), e.file.file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_default())))
                .collect();
            more.sort();
            out.extend(more);
            return out;
        }
        let syms = self.local_symbols();
        if fd.name == "entity" {
            out.extend(syms.into_iter().filter(|(l, d)| d == "entity" && starts(l)));
            // every entity of the project
            let mut more: Vec<(String, String)> = self
                .ws
                .index_now()
                .entities
                .values()
                .filter(|e| starts(&e.name) && !out.iter().any(|(l, _)| l.eq_ignore_ascii_case(&e.name)) && !self.ws.primitives.contains(&e.name))
                .map(|e| (e.name.clone(), format!("entity · {} ports · {}", e.ports.len(), e.file.file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_default())))
                .collect();
            more.sort();
            out.extend(more);
            return out;
        }
        let names: Vec<(String, String)> = syms.into_iter().filter(|(_, d)| d != "entity" && d != "package").collect();
        out.extend(names.iter().filter(|(l, _)| starts(l)).cloned());
        // then the names with it further in (`100` → `rst100n`)
        if p.len() >= 2 {
            out.extend(names.iter().filter(|(l, _)| !starts(l) && l.to_ascii_lowercase().contains(&p)).cloned());
        }
        for package in self.used_packages() {
            for x in self.package_items(&package, word, false) {
                if !out.iter().any(|(l, _)| l.eq_ignore_ascii_case(x.0.trim_end_matches("(…)"))) {
                    out.push(x);
                }
            }
        }
        if matches!(fd.kind, FieldKind::Expr) {
            // a vector-valued slot: aggregate shorthands
            let target_ty = self.value_target_type();
            let vector = target_ty.map(|t| matches!(convert::ty_of(&t), convert::Ty::Slv | convert::Ty::Unsigned | convert::Ty::Signed)).unwrap_or(false);
            if vector && "others".starts_with(&p) {
                out.push(("(others => '0')".into(), "all zeros".into()));
                out.push(("(others => '1')".into(), "all ones".into()));
                out.push(("(others => 'Z')".into(), "high impedance".into()));
            }
            const FUNCS: &[(&str, &str)] = &[
                ("rising_edge(…)", "clock edge"),
                ("falling_edge(…)", "clock edge"),
                ("to_unsigned(…, )", "integer -> unsigned"),
                ("to_signed(…, )", "integer -> signed"),
                ("to_integer(…)", "unsigned/signed -> integer"),
                ("std_logic_vector(…)", "unsigned/signed -> slv"),
                ("unsigned(…)", "slv -> unsigned"),
                ("signed(…)", "slv -> signed"),
                ("resize(…, )", "change width"),
                ("shift_left(…, )", "numeric_std"),
                ("shift_right(…, )", "numeric_std"),
            ];
            if p.len() >= 2 {
                out.extend(FUNCS.iter().filter(|(l, _)| l.starts_with(&p)).map(|(l, d)| (l.to_string(), d.to_string())));
            }
        }
        out
    }

    /// After `a.b.` (`head` ends with it and `word`): the elements of the
    /// record it is, starting with `word`: one of this file's, else as the
    /// project's packages have it. None: not a record that is known.
    fn element_items(&self, head: &str, word: &str) -> Option<Vec<(String, String)>> {
        self.elements_here(head, word).or_else(|| {
            let object = super::states::name_at_end(head.strip_suffix(word)?.strip_suffix('.')?)?;
            let idx = self.ws.index_now();
            let all = crate::design::elements_of(&object, &crate::widths::env_at(&self.doc, &self.row()?.path, idx))?;
            let low = word.to_ascii_lowercase();
            Some(all.into_iter().filter(|(n, _)| n.starts_with(&low)).map(|(n, ty)| (idx.spelling.get(&n).cloned().unwrap_or(n), ty)).collect())
        })
    }

    fn elements_here(&self, head: &str, word: &str) -> Option<Vec<(String, String)>> {
        let head = head.strip_suffix(word)?.strip_suffix('.')?;
        // the names joined by dots before it, indices left out (`a(3).b`)
        let mut names: Vec<String> = Vec::new();
        let (mut name, mut depth) = (String::new(), 0);
        for c in head.chars().rev() {
            match c {
                ')' => depth += 1,
                '(' if depth > 0 => depth -= 1,
                _ if depth > 0 => {}
                '.' => names.push(std::mem::take(&mut name)),
                c if c.is_alphanumeric() || c == '_' => name.insert(0, c),
                _ => break,
            }
        }
        names.push(name);
        let here = self.names_here();
        let base = |ty: &str| ty.split(['(', ' ']).next().unwrap_or("").to_string();
        let elements = |ty: &str| -> Option<Vec<(String, String)>> {
            let NodeKind::Block(b) = &here.iter().find(|d| d.t.id == "record" && d.is(ty))?.node.kind else { return None };
            Some(b.bodies[0].iter().filter_map(|n| match &n.kind {
                NodeKind::Block(e) if e.tpl == "element" => Some((e.fields[0].trim().to_string(), e.fields[1].trim().to_string())),
                _ => None,
            }).collect())
        };
        let mut path = names.iter().rev();
        let first = path.next()?;
        let mut ty = base(here.iter().find(|d| d.object() && d.is(first))?.ty());
        for n in path {
            ty = base(&elements(&ty)?.iter().find(|(e, _)| e.eq_ignore_ascii_case(n))?.1);
        }
        let low = word.to_ascii_lowercase();
        Some(elements(&ty)?.into_iter().filter(|(n, _)| n.to_ascii_lowercase().starts_with(&low)).collect())
    }

    /// Type of what the value field of the current row is assigned to.
    fn value_target_type(&self) -> Option<String> {
        let r = self.row()?;
        let n = self.doc.node(&r.path);
        let (t, NodeKind::Block(b)) = (n.tpl()?, &n.kind) else { return None };
        match t.id {
            "assign" | "varassign" | "delayed" | "condassign" | "condvar" | "condlist" | "branch" if matches!((t.id, self.cur.field), ("branch", 0) | ("condassign" | "condvar", 3)) || (t.id != "branch" && self.cur.field == 1) => {
                // (a branch: the target is the block's around it)
                let NodeKind::Block(b) = &self.doc.node(if t.id == "branch" { &r.path[..r.path.len() - 1] } else { &r.path }).kind else { return None };
                let target: String = b.fields[0].trim().chars().take_while(|c| c.is_alphanumeric() || *c == '_').collect();
                self.symbol_types().get(&target.to_ascii_lowercase()).cloned()
            }
            _ if t.declares() == Some(Declares::Object) && t.type_field().is_some_and(|f| self.cur.field > f) => t.type_field().map(|f| b.fields[f].clone()),
            _ => None,
        }
    }

    /// Complete the word and expand it right away, as if followed by a space.
    fn accept_keyword(&mut self) {
        let Some(p) = self.popup.take() else { return };
        let Some((word, detail)) = p.items.get(p.sel).cloned() else { return };
        let Some(row) = self.row().cloned() else { return };
        let ctx = self.doc.ctx_at(&row.path);
        // a new name: declared, then the row assigns it
        for (kind, pre, id) in [("signal", NEW_SIGNAL, "assign"), ("variable", NEW_VARIABLE, "varassign")] {
            if let Some(rest) = detail.strip_prefix(pre) {
                let ty = rest.split(" · ").next().unwrap_or("std_logic").trim().to_string();
                if kind == "variable" {
                    self.declare_variable(&row.path, &word, &ty);
                } else {
                    self.declare("signal", &word, &ty, "");
                }
                let tp = template::by_id(id).expect("template");
                // (the declaration may have moved this row: a function's, in the same list)
                let Some(path) = self.doc.path_of(row.id) else { return };
                self.transform(&path, tp, vec![(0, word.clone())], "");
                self.mode = Mode::Insert;
                self.info(format!("{kind} {word} : {ty} declared (its type is a guess: change it there)"));
                return;
            }
        }
        if let Some(f) = self.field_mut() {
            *f = word.clone();
        }
        self.cur.ch = char_len(&word);
        self.changed();
        // a keyword or snippet expands; a name becomes an assignment to it
        let keyword = template::find_trigger(&word, ctx).is_some() || crate::snippets::find(&word, ctx).is_some();
        if !keyword {
            if let Some(kind) = self.target_kind(&word) {
                let id = if kind == TargetKind::Variable && ctx == Ctx::Sequential { "varassign" } else { "assign" };
                let tp = template::by_id(id).expect("template");
                self.transform(&row.path, tp, vec![(0, word.clone())], "");
                return;
            }
        }
        self.raw_structure(&row.path, ctx, &word, ' ');
    }

    /// What a name is, for assignments (None: unknown / not assignable).
    pub(crate) fn target_kind(&self, name: &str) -> Option<TargetKind> {
        let base: String = name.trim().chars().take_while(|c| c.is_alphanumeric() || *c == '_').collect();
        target_of(&self.doc.name_at(&self.row()?.path, &base)?)
    }

    /// Assignable names matching `prefix` for an empty statement row.
    fn target_items(&self, ctx: Ctx, prefix: &str) -> Vec<(String, String)> {
        if !matches!(ctx, Ctx::Concurrent | Ctx::Sequential) {
            return Vec::new();
        }
        let p = prefix.to_ascii_lowercase();
        let mut out = Vec::new();
        for d in self.names_here().into_iter().filter(|d| d.name.to_ascii_lowercase().starts_with(&p)) {
            let mode = if matches!(d.t.id, "port" | "param") { format!("{} ", d.mode()) } else { String::new() };
            let op = match target_of(&d) {
                Some(TargetKind::Signal) => "<=",
                Some(TargetKind::Variable) if ctx == Ctx::Sequential => ":=",
                _ => continue,
            };
            out.push((d.name.to_string(), format!("{} {mode}{} · {op}", d.t.title, d.ty())));
        }
        // a name nothing declares: declare it (a signal; in a process also a variable)
        let ident = prefix.chars().next().is_some_and(|c| c.is_ascii_alphabetic()) && prefix.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') && !crate::highlight::is_keyword(prefix);
        let declared = |want: &str| self.row().is_some_and(|r| self.doc.name_at(&r.path, want).is_some_and(|d| d.object()));
        if ident && template::find_trigger(prefix, ctx).is_none() && !declared(prefix) {
            out.push((prefix.to_string(), format!("{NEW_SIGNAL}std_logic · <=")));
            if ctx == Ctx::Sequential && self.row().is_some_and(|r| self.process_of(&r.path).is_some()) {
                out.push((prefix.to_string(), format!("{NEW_VARIABLE}std_logic · :=")));
            }
        }
        out
    }

    /// The process, function or procedure around `path` (its path), if any.
    pub(crate) fn process_of(&self, path: &[(usize, usize)]) -> Option<Vec<(usize, usize)>> {
        (1..path.len()).rev().map(|k| &path[..k]).find(|p| self.doc.node(p).tpl().is_some_and(|t| matches!(t.id, "process" | "seqproc" | "seqproc_all" | "function" | "procedure"))).map(|p| p.to_vec())
    }

    /// The declarations that can be used on the cursor's row, the nearest first.
    pub(crate) fn names_here(&self) -> Vec<Decl<'_>> {
        self.row().map(|r| self.doc.names_at(&r.path)).unwrap_or_default()
    }

    /// (name, what it is) of everything that can be named on the cursor's row.
    pub(super) fn local_symbols(&self) -> Vec<(String, String)> {
        let mut out: Vec<(String, String)> = Vec::new();
        let mut seen = std::collections::HashSet::new();
        for d in self.names_here().into_iter().filter(|d| seen.insert(d.name.to_ascii_lowercase())) {
            let detail = match d.t.id {
                "port" => format!("port {} {}", d.mode(), d.ty()),
                "generic" | "signal" | "constant" | "variable" => format!("{} {}", d.t.id, d.ty()),
                "param" => format!("parameter {}", d.ty()),
                "alias" => "alias".into(),
                "type" | "record" => "type".into(),
                "function" | "funcdecl" => format!("function → {}", d.ty()),
                "procedure" | "procdecl" => "procedure".into(),
                _ => continue,
            };
            out.push((d.name.to_string(), detail));
        }
        for n in &self.doc.root {
            if let NodeKind::Block(b) = &n.kind {
                if matches!(b.tpl.as_str(), "entity" | "package") && !b.fields[0].trim().is_empty() {
                    out.push((b.fields[0].trim().to_string(), b.tpl.clone()));
                }
            }
        }
        out
    }

    pub(super) fn request_completion(&mut self) {
        let ri = self.cur.row;
        let Some(row) = self.rows.get(ri) else { return };
        let id = row.id;
        if let Some(fd) = self.field_def(ri, self.cur.field) {
            if let FieldKind::Choice(opts) = &fd.kind {
                let items = opts.iter().map(|o| (o.to_string(), "choice".to_string())).collect();
                self.open_popup(items);
                return;
            }
        }
        let Some(nl) = self.compiled.map.get(&id) else { return };
        let Some((line, col)) = nl.place(self.cur.field, self.cur.ch) else { return };
        self.comp_req = Some(CompReq { gen: self.gen, id, field: self.cur.field });
        // under its own path: another one would be a second copy of the file
        let path = self.analysis_path(self.active);
        self.analyzer.send(Req::Complete { path, text: self.compiled.text.clone(), line, col, gen: self.gen });
    }

    pub(super) fn open_popup(&mut self, items: Vec<(String, String)>) {
        let mut seen = std::collections::HashSet::new();
        let mut all: Vec<(String, String)> = items.into_iter().filter(|(l, _)| seen.insert(l.to_ascii_lowercase())).collect();
        all.sort_by_key(|(l, _)| l.to_ascii_lowercase());
        self.popup = Some(Popup { kind: PopupKind::Completion, all, items: Vec::new(), sel: 0 });
        self.refilter();
        if self.popup.as_ref().map(|p| p.items.is_empty()).unwrap_or(true) {
            self.popup = None;
            self.info("no completions");
        }
    }

    /// Identifier characters right before the cursor.
    pub(super) fn word_before_cursor(&self) -> String {
        let text = self.field_text(self.cur.row, self.cur.field).unwrap_or("");
        let head: Vec<char> = text.chars().take(self.cur.ch).collect();
        // constraint names: `inst/sub/net[3]`, `IO_TYPE=LVDS`, `[get_clocks {c}]`
        let cst = self.doc.lang.is_constraints();
        // text files: paths
        let txt = self.doc.lang == crate::lang::Lang::Text;
        let word = |c: &char| c.is_alphanumeric() || *c == '_' || (cst && matches!(c, '/' | '[' | ']' | '.' | '=' | '{' | '}')) || (txt && matches!(c, '/' | '.' | '-' | '*' | '~'));
        let start = head.iter().rposition(|c| !word(c)).map(|i| i + 1).unwrap_or(0);
        head[start..].iter().collect()
    }

    pub(super) fn refilter(&mut self) {
        let prefix = self.word_before_cursor().to_ascii_lowercase();
        let Some(p) = &mut self.popup else { return };
        p.items = p.all.iter().filter(|(l, _)| l.to_ascii_lowercase().starts_with(&prefix)).take(200).cloned().collect();
        p.sel = p.sel.min(p.items.len().saturating_sub(1));
        if p.items.is_empty() {
            self.popup = None;
        }
    }

    fn accept_completion(&mut self) {
        let Some(p) = self.popup.take() else { return };
        let Some((label, _)) = p.items.get(p.sel).cloned() else { return };
        let plen = char_len(&self.word_before_cursor());
        let ch = self.cur.ch;
        if let Some(f) = self.field_mut() {
            let head: String = f.chars().take(ch - plen).collect();
            let tail: String = f.chars().skip(ch).collect();
            *f = format!("{head}{label}{tail}");
            self.cur.ch = ch - plen + char_len(&label);
            self.changed();
        }
    }
}
