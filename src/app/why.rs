//! `:why` (why.rs finds it): from a value in the waveform to the assignment
//! that gave it, in whichever file, and from there on to what it comes from.

use super::picker::{PickAct, PickItem};
use super::{App, Mode};
use crate::doc::{Doc, NodeKind, Path};
use crate::live::{Eval, Scope};
use crate::why::{associations, causes, instance, origin, turns, undefined, Cause, Found, Origin};
use std::path::PathBuf;

/// A signal at a moment, and where in the design it is.
#[derive(Clone, Debug, PartialEq)]
pub struct Ask {
    /// the instance, as the waveform has it
    path: String,
    /// the unit the waveform starts from, and the way from there
    root: String,
    below: String,
    /// its place among the waveform's signals
    signal: usize,
    k: usize,
}

/// Longest way through port maps followed at once.
const FAR: usize = 40;

/// Where the answer is, and what to say about it.
struct Answer {
    ask: Ask,
    file: PathBuf,
    unit: String,
    path: Path,
    field: usize,
    /// the sample it is seen at
    k: usize,
    gens: String,
    causes: Vec<Cause>,
    others: Vec<Found>,
    /// from the start: the assignments that have not come yet, and what for
    waits: Vec<(Path, String, String)>,
    sure: bool,
    /// what there is to say besides
    note: String,
}

/// `a/b[0].c` → (`a`, `b[0].c`)
fn up(path: &str) -> (&str, &str) {
    path.rsplit_once('/').unwrap_or(("", path))
}

impl App {
    /// The document of a file: as it is in its buffer, else as it is opened.
    fn doc_of_file(&self, file: &std::path::Path) -> Option<Doc> {
        let c = crate::workspace::canon(file);
        for id in self.buffer_ids() {
            if self.buffer_file(id).is_some_and(|f| crate::workspace::canon(f) == c) {
                return Some(if id == self.active { self.doc.clone() } else { self.bufs[id].as_ref()?.doc.clone() }).filter(|d| !d.plain);
            }
        }
        super::files::read_doc(file, false).ok().map(|d| d.doc)
    }

    /// `:why`, of the signal the cursor is on, or the one selected in the
    /// waveform.
    pub(crate) fn why(&mut self) {
        let ask = match &self.wave {
            Some(w) => {
                // (a bit row: its bus)
                let name = w.data.signals.get(w.sel).map(|s| s.0.as_str()).unwrap_or("");
                let name = if w.bit_of.get(w.sel).copied().flatten().is_some() { name.rsplit_once('[').map_or(name, |x| x.0) } else { name };
                let Some(signal) = w.raw.signals.iter().position(|s| s.0 == name) else { return self.error("no signal selected") };
                let (path, _) = up(name);
                let (root, below) = if w.raw.fs.is_some() {
                    path.split_once('/').map_or((path.to_string(), String::new()), |(r, b)| (r.to_string(), b.to_string()))
                } else {
                    (self.ws.top_or_guess().unwrap_or_default(), path.to_string())
                };
                Ask { path: path.into(), root: root.to_ascii_lowercase(), below, signal, k: w.cursor }
            }
            None => {
                if self.values_missing() {
                    return;
                }
                let Some((_, signal)) = self.traced_here().into_iter().next() else { return self.error("no signal of the waveform here") };
                let Some(ask) = self.ask_here(signal) else { return };
                ask
            }
        };
        self.live.asked.clear();
        self.why_of(ask, true);
    }

    /// Of a signal of the unit in the editor, at the waveform's cursor.
    pub(super) fn ask_here(&mut self, signal: usize) -> Option<Ask> {
        self.live.asked.clear();
        let (s, w) = (self.live.seen.as_ref()?, self.traces()?);
        Some(Ask { path: s.scope.path.clone(), root: s.root.clone(), below: s.below.clone(), signal, k: w.cursor })
    }

    pub(crate) fn why_of(&mut self, ask: Ask, remember: bool) {
        let _ = self.ws.index();
        let a = match self.answer(&ask) {
            Ok(a) => a,
            Err(e) => return self.error(e),
        };
        let back = self.live.asked.last().cloned();
        if remember {
            self.live.asked.push(ask.clone());
        }
        self.close_view(super::views::ViewId::Wave);
        // the code, seen from there and then
        self.live.picked.insert(a.unit.clone(), a.ask.path.clone());
        self.live.turns.extend(turns(&a.gens));
        self.open_file(&a.file.display().to_string());
        let w = self.traces_mut().expect("it was asked of one");
        w.cursor = a.k;
        let name = w.raw.signals[a.ask.signal].0.clone();
        w.sel = w.data.signals.iter().position(|s| s.0 == name).unwrap_or(w.sel);
        w.follow();
        let radix = w.radixes.get(&name).copied().unwrap_or(w.radix);
        // (what it was before, and since when it is this)
        let at = |k: usize| w.raw.time(k).unwrap_or_else(|| format!("sample {k}"));
        let show = |k: usize| w.raw.value(a.ask.signal, k).map_or("?".into(), |v| w.raw.fmt(a.ask.signal, v, radix));
        let since = w.raw.traces[a.ask.signal].since(a.ask.k).unwrap_or(0);
        let own = up(&name).1;
        let what = if since == 0 { format!("{own} {} from the start", show(0)) } else { format!("{own} {} → {} at {}", show(since - 1), show(since), at(since)) };
        let mut items: Vec<PickItem> = Vec::new();
        for f in &a.others {
            let conds: Vec<String> = f.conds.iter().rev().take(2).map(|c| c.text()).collect();
            items.push(PickItem { label: format!("{} <= {}", f.target, f.value), detail: conds.join(", "), tag: Some("PERHAPS"), act: PickAct::Jump(self.doc.node_at(&f.path).map_or(0, |n| n.id), crate::doc::RowKind::Header) });
        }
        for (path, label, wait) in &a.waits {
            items.push(PickItem { label: label.clone(), detail: wait.clone(), tag: Some("LATER"), act: PickAct::Jump(self.doc.node_at(path).map_or(0, |n| n.id), crate::doc::RowKind::Header) });
        }
        for c in &a.causes {
            let since = match c.since {
                0 => "from the start".to_string(),
                k => format!("since {}", self.traces().and_then(|w| w.raw.time(k)).unwrap_or_else(|| format!("sample {k}"))),
            };
            let detail = match &c.cond {
                Some(t) => format!("{since} · {t}"),
                None => since,
            };
            let ask = Ask { signal: c.signal, k: a.k, ..a.ask.clone() };
            items.push(PickItem { label: format!("{} = {}", c.name, c.is), detail, tag: Some(if c.cond.is_some() { "IF" } else { "VALUE" }), act: PickAct::Why(ask) });
        }
        if let Some(b) = back.filter(|_| remember) {
            let name = self.traces().map(|w| up(&w.raw.signals[b.signal].0).1.to_string()).unwrap_or_default();
            items.push(PickItem { label: format!("back to {name}"), detail: String::new(), tag: None, act: PickAct::Cmd("why back".into()) });
        }
        self.show_node(&a.path, a.field);
        let title = format!("{what}{}{}", if a.sure { "" } else { " · perhaps here" }, a.note);
        if a.causes.is_empty() && a.others.is_empty() && a.waits.is_empty() {
            return self.info(title);
        }
        self.info(format!("{what} · ␣vw on a name goes on from there"));
        self.open_picker(&title, items);
        if let Some(p) = self.picker.as_mut() {
            p.low = true;
        }
    }

    /// `:why back`: what was asked before this.
    pub(crate) fn why_back(&mut self) {
        self.live.asked.pop();
        match self.live.asked.pop() {
            Some(a) => self.why_of(a, true),
            None => self.info("nothing was asked before this"),
        }
    }

    /// The cursor on a node, high enough for what is under it.
    fn show_node(&mut self, path: &Path, field: usize) {
        self.show_editor();
        if self.doc.node_at(path).is_none() {
            return;
        }
        self.doc.reveal(path);
        self.refresh();
        self.mode = Mode::Normal;
        self.focus(path, crate::doc::RowKind::Header, field, 0);
        self.scroll = self.cur.row.saturating_sub(12);
    }

    /// Through the port maps, to what gave the signal its value.
    fn answer(&self, ask: &Ask) -> Result<Answer, String> {
        let idx = self.ws.index_now();
        let w = self.traces().ok_or("no waveform")?;
        let radix = |i: usize| w.raw.signals.get(i).and_then(|s| w.radixes.get(&s.0)).copied().unwrap_or(w.radix);
        let mut ask = ask.clone();
        let mut last: Option<Answer> = None;
        for _ in 0..FAR {
            let full = &w.raw.signals[ask.signal].0;
            let name = full.get(if ask.path.is_empty() { 0 } else { ask.path.len() + 1 }..).unwrap_or(full).to_ascii_lowercase();
            let since = w.raw.traces.get(ask.signal).and_then(|t| t.since(ask.k)).unwrap_or(0);
            let unit = idx.unit_at(&ask.root, &ask.below).ok_or_else(|| format!("{full}: {} is not in this project", if ask.path.is_empty() { &ask.root } else { &ask.path }))?;
            let env = idx.env_at(&ask.root, &ask.below).unwrap_or_else(|| idx.env_for(&unit));
            let scope = Scope::new(&w.raw, &ask.path);
            let e = Eval { wave: &w.raw, scope: &scope, k: since, env, gens: String::new() };
            let base: String = name.chars().take_while(|c| c.is_alphanumeric() || *c == '_').collect();
            let input = idx.entities.get(&unit).and_then(|x| x.ports.iter().find(|p| p.name == base)).is_some_and(|p| p.dir == "in");
            if input {
                // what the instance is given, in the architecture around it
                let (parent, comp) = up(&ask.below);
                if ask.below.is_empty() {
                    return last.ok_or_else(|| format!("{name} is an input of {unit}, the top: it comes from outside"));
                }
                let around = idx.unit_at(&ask.root, parent).ok_or("the instance around it is not known")?;
                let file = &idx.archs.get(&around).ok_or_else(|| format!("no architecture of {around}"))?.file;
                let doc = self.doc_of_file(file).ok_or_else(|| format!("{}: not read as blocks", file.display()))?;
                let arch = arch_of(&doc, &around).ok_or_else(|| format!("no architecture of {around}"))?;
                let row = instance(&doc, arch, comp).ok_or_else(|| format!("{around} has no instance {comp}"))?;
                let NodeKind::Block(b) = &doc.node(&row).kind else { return Err("no port map".into()) };
                let ports = idx.ports(&unit).unwrap_or_default();
                let Some((_, actual, i)) = associations(b, ports).into_iter().find(|(f, ..)| f.chars().take_while(|c| c.is_alphanumeric() || *c == '_').collect::<String>() == base) else {
                    return Err(format!("{base} of {comp} is not connected"));
                };
                let path = ask.path.rsplit_once('/').map_or("", |x| x.0).to_string();
                let outer = Ask { path: path.clone(), root: ask.root.clone(), below: parent.into(), signal: ask.signal, k: since };
                let scope = Scope::new(&w.raw, &path);
                let env = idx.env_at(&ask.root, parent).unwrap_or_else(|| idx.env_for(&around));
                let gens = comp.rsplit_once('.').map_or(String::new(), |x| format!("{}.", x.0)).to_ascii_lowercase();
                let e = Eval { wave: &w.raw, scope: &scope, k: since, env, gens: String::new() };
                let e = Eval { k: since, ..crate::live::at_path(&doc, &row, e, &turns(&gens)) };
                let mut map = row.clone();
                map.push((1, i));
                let found = Found::of_map(&map, actual, since, &gens);
                let found_causes = causes(&found, &e, ask.signal, &radix);
                let here = Answer { ask: outer.clone(), file: file.clone(), unit: around, path: map, field: 1, k: since, gens, causes: found_causes, others: vec![], waits: vec![], sure: true, note: format!(" · given to {comp}") };
                match e.read(actual) {
                    Some(r) if !r.part => {
                        ask = Ask { signal: r.signal, ..outer };
                        last = Some(here);
                        continue;
                    }
                    _ => return Ok(here),
                }
            }
            let Some(a) = idx.archs.get(&unit) else { return last.ok_or_else(|| format!("no architecture of {unit} here")) };
            let doc = self.doc_of_file(&a.file).ok_or_else(|| format!("{}: not read as blocks (␣cB)", a.file.display()))?;
            let arch = arch_of(&doc, &unit).ok_or_else(|| format!("no architecture of {unit}"))?;
            match origin(&doc, arch, idx, &e, &name, ask.signal, since) {
                Origin::Assigned(mut found) => {
                    let f = found.remove(0);
                    let first = Eval { k: f.k, ..crate::live::at_path(&doc, &f.path, e, &turns(&f.gens)) };
                    let causes = causes(&f, &first, ask.signal, &radix);
                    let sure = f.is == Some(true) && found.is_empty();
                    let note = if f.clocked { " · as it was before the edge" } else { "" };
                    return Ok(Answer { ask, file: a.file.clone(), unit, path: f.path.clone(), field: f.field, k: f.k, gens: f.gens.clone(), causes, others: found, waits: vec![], sure, note: note.into() });
                }
                Origin::Instance { path, label, unit: inner, port } => {
                    let below = if ask.below.is_empty() { label.clone() } else { format!("{}/{label}", ask.below) };
                    let sub = if ask.path.is_empty() { label.clone() } else { format!("{}/{label}", ask.path) };
                    let gens = label.rsplit_once('.').map_or(String::new(), |x| format!("{}.", x.0));
                    let here = Answer { ask: Ask { k: since, ..ask.clone() }, file: a.file.clone(), unit, path, field: 1, k: since, gens, causes: vec![], others: vec![], waits: vec![], sure: true, note: format!(" · from {port} of {label} ({inner})") };
                    // (an instance the waveform does not have, or a black box)
                    let scope = Scope::new(&w.raw, &sub);
                    let inside = Eval { wave: &w.raw, scope: &scope, k: since, env: idx.env_at(&ask.root, &below).unwrap_or_default(), gens: String::new() };
                    match inside.read(&port).filter(|r| !r.part && idx.archs.contains_key(&inner)) {
                        Some(r) => {
                            ask = Ask { path: sub, root: ask.root, below, signal: r.signal, k: since };
                            last = Some(here);
                        }
                        None => return Ok(here),
                    }
                }
                Origin::Nothing(others) => {
                    // it has it from its declaration
                    let bad = undefined(&e, ask.signal);
                    let mut row = None;
                    doc.walk(&mut |n| {
                        if row.is_none() && n.decl().is_some_and(|d| d.is(&base)) {
                            row = doc.path_of(n.id);
                        }
                    });
                    let Some(path) = row else { return last.ok_or_else(|| format!("{full}: nothing here gives it a value")) };
                    let waits = others.iter().map(|f| (f.path.clone(), format!("{} <= {}", f.target, f.value), f.waits(&e).unwrap_or_default())).collect();
                    let note = match (bad, others.is_empty()) {
                        (true, true) => " · nothing gives it a value",
                        (true, false) => " · nothing has given it a value yet",
                        _ => " · as it starts",
                    };
                    return Ok(Answer { ask, file: a.file.clone(), unit, path, field: 0, k: since, gens: String::new(), causes: vec![], others: vec![], waits, sure: true, note: note.into() });
                }
            }
        }
        last.ok_or_else(|| "too far through port maps".to_string())
    }
}

/// The architecture of `unit` in a document.
fn arch_of(doc: &Doc, unit: &str) -> Option<usize> {
    (0..doc.root.len()).find(|&i| matches!(&doc.root[i].kind, NodeKind::Block(b) if b.tpl == "architecture" && crate::widths::entity_of(doc, b, i) == unit))
}
