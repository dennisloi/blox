//! Enumerations where they are used: the choices a `case` misses, and the
//! literals that fit where one is typed.

use super::picker::{Edit, PickAct, PickItem};
use super::App;
use crate::design::{elements_of, literals, literals_of, width_of_type, Env, Width};
use crate::doc::{Node, NodeKind, Path, RowKind};
use crate::template::Ctx;
use crate::widths::{env_at, spelled, Choices};

impl App {
    fn env_here(&self) -> Option<Env> {
        Some(env_at(&self.doc, &self.row()?.path, self.ws.index_now()))
    }

    /// ␣ca on a `case`, or one of its `when`: a `when` for each literal of
    /// the enumeration that has none.
    pub(super) fn case_actions(&self, path: &Path) -> Vec<PickItem> {
        let case = match &self.doc.node(path).kind {
            NodeKind::Block(b) if b.tpl == "case" => path.clone(),
            NodeKind::Block(b) if b.tpl == "when" && path.len() > 1 => path[..path.len() - 1].to_vec(),
            _ => return Vec::new(),
        };
        let NodeKind::Block(b) = &self.doc.node(&case).kind else { return Vec::new() };
        let Some(mut c) = self.env_here().and_then(|env| Choices::of(b, &env)).filter(|c| !c.missing.is_empty()) else { return Vec::new() };
        for l in &mut c.missing {
            *l = spelled(l, &self.doc, self.ws.index_now());
        }
        let what = c.missing.join(", ");
        let detail = match c.others {
            Some(_) => format!("instead of leaving them to `others`: {what}"),
            None => format!("no `when` yet: {what}"),
        };
        let label = match c.missing.len() {
            1 => format!("add `when {what}`"),
            n => format!("add the {n} missing choices"),
        };
        vec![PickItem { label, detail, tag: None, act: PickAct::Apply(Edit::AddChoices { path: case, choices: c.missing }) }]
    }

    /// The rows go before `when others`, else at the end.
    pub(super) fn add_choices(&mut self, path: &Path, choices: &[String]) {
        let list = self.doc.list_mut(path, 0);
        // (the empty row a new `case` starts with)
        list.retain(|n| !(n.is_trivially_empty() && n.tpl().is_some_and(|t| t.id == "when")));
        let others = list.iter().position(|n| matches!(&n.kind, NodeKind::Block(w) if w.tpl == "when" && w.fields[0].trim().eq_ignore_ascii_case("others")));
        let at = others.unwrap_or(list.len());
        for (k, c) in choices.iter().enumerate() {
            let body = vec![super::new_node_for(Ctx::Sequential)];
            list.insert(at + k, Node::block("when", &[c], vec![body]));
        }
        self.changed();
        // into the first of them
        let mut first = path.clone();
        first.extend([(0, at), (0, 0)]);
        self.focus(&first, RowKind::Header, 0, 0);
    }

    /// `:states`: the state machines of the file, or the one of the process
    /// the cursor is in: what leads from which state to which, and when.
    pub(super) fn show_states(&mut self) {
        let _ = self.ws.index();
        let mut all = crate::fsm::machines(&self.doc, self.ws.index_now());
        if all.is_empty() {
            return self.error("no state machine here (a `case` on a signal of an enumeration)");
        }
        let here = self.row().and_then(|r| (1..=r.path.len()).rev().map(|k| self.doc.node(&r.path[..k]).id).find(|id| all.iter().any(|m| m.process == Some(*id))));
        if let Some(p) = here {
            all.retain(|m| m.process == Some(p));
        }
        let several = all.len() > 1;
        let mut items = Vec::new();
        for m in &all {
            let own = |s: String| if several { format!("{}: {s}", m.names[0]) } else { s };
            let mut add = |label: String, detail: String, tag, id| items.push(PickItem { label: own(label), detail, tag, act: PickAct::Jump(id, RowKind::Header) });
            for s in m.never_entered() {
                add(format!("nothing leads to {s}"), "it does not start there either".into(), Some("DEAD"), m.declared);
            }
            for s in m.never_left() {
                add(format!("nothing leads out of {s}"), "but what holds in any state (a reset)".into(), Some("END"), m.declared);
            }
            // those from any state first, then state by state
            let mut moves: Vec<_> = m.moves.iter().collect();
            moves.sort_by_key(|x| x.from.first().and_then(|f| m.states.iter().position(|s| s == f)).map_or(0, |i| i + 1));
            for x in moves {
                let from = if x.from.is_empty() { "any".to_string() } else { x.from.join(", ") };
                add(format!("{from} → {}", x.to), x.condition(), None, x.row);
            }
        }
        let title = match &all[..] {
            [m] => format!("{}: {} states, {} transitions, starts in {}", m.names[0], m.states.len(), m.moves.len(), m.start),
            l => format!("{} state machines", l.len()),
        };
        self.open_picker(&title, items);
    }

    /// `:clocks`: the clocks of the architecture, what each of them runs, and
    /// the signals that go from one to another.
    pub(super) fn show_clocks(&mut self) {
        let _ = self.ws.index();
        let Some(a) = self.current_unit().1 else { return self.error("no architecture here") };
        let c = crate::clocks::of(&self.doc, a, self.ws.index_now(), &|f| self.text_of_file(f));
        if c.clocks.is_empty() {
            return self.error("nothing here runs on a clock");
        }
        use crate::clocks::How;
        let mut items: Vec<PickItem> = c
            .crossings
            .iter()
            .map(|x| {
                let (tag, how) = match x.how {
                    How::Direct => (Some("DIRECT"), "used as it is"),
                    How::Bus => (Some("BUS"), "into registers, but its bits may arrive apart"),
                    How::Once => (Some("ONCE"), "into one register only: a second lets it settle"),
                    How::Register => (None, "into a register first"),
                    How::Gray => (None, "gray code, into registers"),
                    How::Held => (None, "taken when a signal that crossed says so"),
                };
                PickItem { label: format!("{}: {} → {}", x.signal, x.from, x.to), detail: format!("{how} · {}", x.by), tag, act: PickAct::Jump(x.row, RowKind::Header) }
            })
            .collect();
        for k in &c.clocks {
            items.push(PickItem { label: k.name.clone(), detail: format!("runs {}: {}", k.runs.len(), k.runs.join(", ")), tag: Some("CLOCK"), act: PickAct::Jump(k.row, RowKind::Header) });
        }
        let n = |n: usize, what: &str| format!("{n} {what}{}", if n == 1 { "" } else { "s" });
        self.open_picker(&format!("{}, {} from one to another", n(c.clocks.len(), "clock"), n(c.crossings.len(), "signal")), items);
    }

    /// ␣ca on the assignment a latch is reported at: a value for the signal
    /// at the start of the process, whatever comes after.
    pub(super) fn latch_actions(&self, path: &Path) -> Vec<PickItem> {
        let latch = |m: &str| m.starts_with(crate::drivers::LATCH) && !m.contains("rising_edge");
        let here = self.row_diags(self.cur.row).is_some_and(|l| l.iter().any(|(k, _)| self.diags.get(*k).is_some_and(|d| latch(&d.msg))));
        let NodeKind::Block(b) = &self.doc.node(path).kind else { return Vec::new() };
        let Some(process) = self.process_of(path).filter(|_| here) else { return Vec::new() };
        let name = base_name(&b.fields[0]);
        let Some(env) = self.env_here() else { return Vec::new() };
        let Some(value) = self.zero_for(&name, &env) else { return Vec::new() };
        let label = format!("{name} <= {value}; at the start");
        vec![PickItem { label, detail: "a value in every case: no latch".into(), tag: None, act: PickAct::Apply(Edit::GiveFirst { path: process, name, value }) }]
    }

    /// A plain value for a signal, by its type.
    fn zero_for(&self, name: &str, env: &Env) -> Option<String> {
        let value = match literals_of(name, env) {
            Some(l) => spelled(l.first()?, &self.doc, self.ws.index_now()),
            None => zero_as(env.object_type(&name.to_ascii_lowercase())?, env)?,
        };
        (!value.is_empty()).then_some(value)
    }

    /// ␣ca on a process with a reset, or in the reset: a value there for what
    /// the process clocks and the reset leaves out. Not for a memory (with a
    /// reset it is registers).
    pub(super) fn reset_actions(&self, path: &Path, kind: RowKind) -> Vec<PickItem> {
        let process = match self.doc.node(path).tpl() {
            Some(t) if matches!(t.id, "process" | "seqproc" | "seqproc_all") => path.clone(),
            _ => match self.process_of(path) {
                Some(p) => p,
                None => return Vec::new(),
            },
        };
        let Some((at, clocked)) = self.reset_of(&process) else { return Vec::new() };
        // on the process, the `if`, or a statement of the reset
        let (owner, body) = at.clone();
        let on = match kind {
            RowKind::Header => *path == process || *path == owner || (path.len() == owner.len() + 1 && path.starts_with(&owner) && path[owner.len()].0 == body),
            RowKind::Open(k) | RowKind::Ghost(k) => *path == owner && k == body,
            _ => false,
        };
        let Some(env) = self.env_here().filter(|_| on) else { return Vec::new() };
        let (mut given, mut wanted) = (Vec::new(), Vec::new());
        let NodeKind::Block(b) = &self.doc.node(&owner).kind else { return Vec::new() };
        targets(&b.bodies[body], &mut given);
        clocked.iter().for_each(|l| targets(l, &mut wanted));
        let names = self.names_here();
        let mut items: Vec<(String, String)> = Vec::new();
        for target in wanted {
            let name = base_name(&target);
            let is = |x: &str| x.eq_ignore_ascii_case(&name);
            if name.is_empty() || given.iter().any(|g| is(&base_name(g))) || items.iter().any(|(n, _)| is(n)) {
                continue;
            }
            let start = names.iter().find(|d| d.object() && d.is(&name)).map(|d| d.value().to_string()).filter(|v| !v.is_empty());
            let memory = env.object_type(&name.to_ascii_lowercase()).is_some_and(|ty| is_array(ty, &env));
            if memory {
                continue;
            }
            if let Some(value) = start.or_else(|| self.zero_for(&name, &env)) {
                items.push((name, value));
                continue;
            }
            // a record without a value of its own: the element
            let Some((_, element)) = target.split_once('.').filter(|(r, e)| is(r.trim()) && base_name(e) == e.trim()) else { continue };
            let Some(ty) = elements_of(&name, &env).and_then(|l| l.into_iter().find(|(n, _)| n.eq_ignore_ascii_case(element.trim()))).map(|(_, ty)| ty) else { continue };
            let value = match literals(&ty, &env) {
                Some(l) => l.first().map(|l| spelled(l, &self.doc, self.ws.index_now())),
                None => zero_as(&ty, &env),
            };
            if let Some(value) = value.filter(|v| !v.is_empty() && !is_array(&ty, &env)) {
                let target = target.trim().to_string();
                if !items.iter().any(|(n, _)| n.eq_ignore_ascii_case(&target)) {
                    items.push((target, value));
                }
            }
        }
        let act = |values: Vec<(String, String)>| PickAct::Apply(Edit::AddReset { path: owner.clone(), body, values });
        let mut out = Vec::new();
        if items.len() > 1 {
            let label = format!("reset {} too", items.iter().map(|(n, _)| n.as_str()).collect::<Vec<_>>().join(", "));
            out.push(PickItem { label, detail: "clocked here, not in the reset".into(), tag: None, act: act(items.clone()) });
        }
        out.extend(items.into_iter().map(|(n, v)| PickItem { label: format!("{n} <= {v}; in the reset"), detail: "clocked here, not in the reset".into(), tag: None, act: act(vec![(n, v)]) }));
        out
    }

    /// Where a process has its reset (a block and which of its lists), and
    /// the statements it clocks otherwise.
    fn reset_of(&self, process: &Path) -> Option<((Path, usize), Vec<&[Node]>)> {
        let block = |n| -> Option<&crate::doc::Block> {
            match n {
                &Node { kind: NodeKind::Block(ref b), .. } => Some(b),
                _ => None,
            }
        };
        // the only statement of a list
        let only = |l: &[Node]| -> Option<usize> {
            let mut real = (0..l.len()).filter(|&k| l[k].tpl().is_none_or(|t| t.id != "comment"));
            real.next().filter(|_| real.next().is_none())
        };
        let b = block(self.doc.node(process))?;
        if b.tpl != "process" {
            return matches!(b.tpl.as_str(), "seqproc" | "seqproc_all").then(|| ((process.clone(), 1), vec![&b.bodies[2][..]]));
        }
        let edge = |c: &str| c.to_ascii_lowercase().contains("_edge");
        let reset = |c: &str| ["rst", "reset", "clr", "clear"].iter().any(|w| c.to_ascii_lowercase().contains(w)) && !edge(c);
        let mut at = process.clone();
        let k = only(&b.bodies[1])?;
        at.push((1, k));
        let mut i = block(&b.bodies[1][k]).filter(|i| i.tpl == "if")?;
        if edge(&i.fields[0]) {
            // if rising_edge(clk) then if rst then … else …
            let k = only(&i.bodies[0])?;
            at.push((0, k));
            i = block(&i.bodies[0][k]).filter(|i| i.tpl == "if")?;
        } else if !i.bodies[1].iter().filter_map(block).any(|e| edge(&e.fields[0])) {
            return None;
        }
        let mut clocked: Vec<&[Node]> = i.bodies[1].iter().filter_map(block).filter_map(|e| e.bodies.first()).map(|l| &l[..]).collect();
        clocked.push(&i.bodies[2]);
        reset(&i.fields[0]).then_some(((at, 0), clocked))
    }

    pub(super) fn add_reset(&mut self, path: &Path, body: usize, values: &[(String, String)]) {
        let list = self.doc.list_mut(path, body);
        let at = list.len();
        list.extend(values.iter().map(|(n, v)| Node::block("assign", &[n, v], vec![])));
        self.changed();
        let mut to = path.clone();
        to.push((body, at));
        self.focus(&to, RowKind::Header, 1, 0);
    }

    pub(super) fn give_first(&mut self, process: &Path, name: &str, value: &str) {
        let list = self.doc.list_mut(process, 1);
        // after the comments and values that are there already
        let at = list.iter().position(|n| !matches!(&n.kind, NodeKind::Block(b) if b.tpl == "assign")).unwrap_or(list.len());
        list.insert(at, Node::block("assign", &[name, value], vec![]));
        self.changed();
        let mut to = process.clone();
        to.push((1, at));
        self.focus(&to, RowKind::Header, 1, 0);
    }

    /// The literals of an enumeration for the word at the cursor: a value for
    /// a signal of that type, what one is compared with, a choice.
    pub(super) fn literal_items(&self, head: &str, word: &str) -> Vec<(String, String)> {
        let Some(row) = self.row() else { return Vec::new() };
        let NodeKind::Block(b) = &self.doc.node(&row.path).kind else { return Vec::new() };
        let before = head[..head.len() - word.len()].trim_end();
        let around = || match &self.doc.node(&row.path[..row.path.len() - 1]).kind {
            NodeKind::Block(b) if row.path.len() > 1 => Some(b),
            _ => None,
        };
        // the object whose type says which ones, or that type
        let (object, choices) = match (b.tpl.as_str(), self.cur.field) {
            ("when", 0) => (around().filter(|c| c.tpl == "case").map(|c| c.fields[0].clone()), around()),
            ("select", 3) => (Some(b.fields[0].clone()), None),
            ("choice", 1) => (around().map(|c| c.fields[0].clone()), None),
            _ => (compared(before), None),
        };
        let Some(env) = self.env_here() else { return Vec::new() };
        let found = match object {
            Some(o) => literals_of(&o, &env),
            // (a value whole, or a part of one after `else` and the like)
            None if before.is_empty() => self.value_type(&env),
            None => None,
        };
        // (the other rows: this one is being typed)
        let there = choices.and_then(|c| {
            let mut c = c.clone();
            c.bodies[0].remove(row.path.last()?.1);
            Choices::of(&c, &env)
        });
        let there = there.map(|c| c.there).unwrap_or_default();
        let low = word.to_ascii_lowercase();
        let fits = |l: &&String| !l.starts_with('\'') && l.to_ascii_lowercase().starts_with(&low);
        let mut out: Vec<(String, String)> = found.unwrap_or_default().iter().filter(fits).map(|l| (spelled(l, &self.doc, self.ws.index_now()), if there.contains(l) && !l.eq_ignore_ascii_case(word) { "has a `when`" } else { "" }.to_string())).collect();
        // the ones still missing first
        out.sort_by_key(|(_, d)| !d.is_empty());
        out
    }

    /// The literals of the type the value field at the cursor is of.
    fn value_type(&self, env: &Env) -> Option<Vec<String>> {
        let row = self.row()?;
        let NodeKind::Block(b) = &self.doc.node(&row.path).kind else { return None };
        let target = |b: &crate::doc::Block, i: usize| literals_of(&b.fields[i], env);
        match (b.tpl.as_str(), self.cur.field) {
            ("assign" | "varassign" | "delayed" | "condassign" | "condvar" | "condlist", 1) | ("condassign" | "condvar", 3) => target(b, 0),
            ("select", 2) => target(b, 1),
            ("branch" | "choice", 0) => match &self.doc.node(&row.path[..row.path.len() - 1]).kind {
                NodeKind::Block(up) => target(up, usize::from(b.tpl == "choice")),
                NodeKind::Raw(_) => None,
            },
            ("signal" | "constant" | "variable", 2) => literals(&b.fields[1], env),
            _ => None,
        }
    }
}

/// `q_s(3)`, `rec_s.valid`: the name of the signal.
fn base_name(target: &str) -> String {
    target.trim().chars().take_while(|c| c.is_alphanumeric() || *c == '_').collect()
}

/// What the signal assignments in a list are to.
fn targets(l: &[Node], out: &mut Vec<String>) {
    for n in l {
        if let NodeKind::Block(b) = &n.kind {
            out.extend(crate::drivers::target_field(b).map(|f| b.fields[f].clone()));
            b.bodies.iter().for_each(|l| targets(l, out));
        }
    }
}

/// An array type of the project's own (not a vector of bits).
fn is_array(ty: &str, env: &Env) -> bool {
    let name = base_name(ty).to_ascii_lowercase();
    !matches!(width_of_type(ty, env), Some(Width::Vec(..))) && env.type_def(&name).is_some_and(|d| d.trim_start().to_ascii_lowercase().starts_with("array"))
}

/// A plain value of a type.
fn zero_as(ty: &str, env: &Env) -> Option<String> {
    match width_of_type(ty, env) {
        _ if is_array(ty, env) => None,
        Some(Width::Vec(..)) => Some("(others => '0')".into()),
        Some(Width::Bit) => Some("'0'".into()),
        _ => Some(super::newsig::zero_of(ty)),
    }
}

/// `… and state_s =`: `state_s`.
fn compared(before: &str) -> Option<String> {
    let left = before.strip_suffix('=')?;
    let left = match left.strip_suffix('/') {
        Some(l) => l,
        None if left.ends_with(['<', '>', ':', '?']) => return None,
        None => left,
    };
    name_at_end(left)
}

/// The object a text ends in, with its indexes and elements: `chan(i).cfg`.
pub(super) fn name_at_end(text: &str) -> Option<String> {
    let left = text.trim_end();
    let mut depth = 0;
    let mut from = left.len();
    for (i, c) in left.char_indices().rev() {
        match c {
            ')' => depth += 1,
            '(' if depth == 0 => break,
            '(' => depth -= 1,
            _ if depth > 0 => {}
            c if c.is_alphanumeric() || c == '_' || c == '.' => {}
            _ => break,
        }
        from = i;
    }
    Some(left[from..].to_string()).filter(|n| !n.is_empty())
}
