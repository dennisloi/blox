//! The values of a waveform next to the code (live.rs has what they are):
//! at the waveform's cursor, also while the waveform is closed.

use super::picker::{PickAct, PickItem};
use super::views::ViewId;
use super::waveview::WaveView;
use super::{App, Mode};
use crate::doc::RowKind;
use crate::live::notes::{Note, Notes, Walk};
use crate::live::{at_path, places, Eval, Scope};
use std::collections::HashMap;
use std::hash::{Hash, Hasher};

#[derive(Default)]
pub struct Live {
    /// `␣vv`
    off: bool,
    /// the instance chosen, by unit
    pub(super) picked: HashMap<String, String>,
    /// the iterations chosen, by generate
    pub(super) turns: HashMap<String, i64>,
    /// what the notes were made from
    key: u64,
    notes: Notes,
    pub(super) seen: Option<Seen>,
    /// what was asked before (`:why`), to go back to
    pub(super) asked: Vec<super::why::Ask>,
}

/// The unit in the editor, in the waveform.
pub(super) struct Seen {
    pub unit: String,
    pub scope: Scope,
    /// the unit the waveform starts from, and the way from there
    pub root: String,
    pub below: String,
    /// how many instances of it there are, and which one this is
    of: usize,
    nth: usize,
}

impl Live {
    pub fn note(&self, id: u64, kind: RowKind) -> Option<&Note> {
        self.notes.get(&(id, kind))
    }
}

impl App {
    /// The waveform, open or closed.
    pub(super) fn traces(&self) -> Option<&WaveView> {
        self.wave.as_ref().or(self.wave_kept.as_ref())
    }

    pub(super) fn traces_mut(&mut self) -> Option<&mut WaveView> {
        self.wave.as_mut().or(self.wave_kept.as_mut())
    }

    /// Before each drawing: the notes, when something they come from changed.
    pub(crate) fn update_live(&mut self) {
        if self.live.off || self.traces().is_none_or(|w| w.raw.samples.is_empty()) || self.doc.plain || self.doc.lang != crate::lang::Lang::Vhdl {
            (self.live.notes, self.live.seen, self.live.key) = Default::default();
            return;
        }
        // (what is being typed is seen when it is done)
        if self.mode == Mode::Insert && self.live.key != 0 {
            return;
        }
        let Some(unit) = self.unit_here() else { return };
        let w = self.traces().expect("there is one");
        let mut h = std::collections::hash_map::DefaultHasher::new();
        (&unit, &self.compiled.text, w.cursor, w.radix, w.raw.samples.len()).hash(&mut h);
        w.raw.traces.first().map(std::sync::Arc::as_ptr).hash(&mut h);
        w.radixes.iter().map(|(n, r)| n.len() as u64 * *r as u64).sum::<u64>().hash(&mut h);
        self.doc.root.iter().for_each(|n| n.id.hash(&mut h));
        self.live.picked.get(&unit).hash(&mut h);
        self.live.turns.iter().map(|(n, i)| (n.len() as i64 + 1) * (i + 1)).sum::<i64>().hash(&mut h);
        let selected = w.data.signals.get(w.sel).map(|s| s.0.clone());
        selected.hash(&mut h);
        let key = h.finish().max(1);
        if key == self.live.key {
            return;
        }
        self.live.key = key;
        self.live.notes.clear();
        let unit = unit.to_ascii_lowercase();
        self.live.seen = self.find_scope(&unit, selected.as_deref());
        let notes = self.with_eval(|e, app| {
            let w = app.traces().expect("there is one");
            let radix = |i: usize| w.raw.signals.get(i).and_then(|s| w.radixes.get(&s.0)).copied().unwrap_or(w.radix);
            let mut walk = Walk { radix: &radix, turns: &app.live.turns, out: Notes::default() };
            let (entity, arch) = app.current_unit();
            for i in [entity, arch].into_iter().flatten() {
                walk.unit(&app.doc.root[i], e.clone());
            }
            walk.out
        });
        self.live.notes = notes.unwrap_or_default();
    }

    /// Where the unit is: the instance chosen, the one of the signal
    /// selected in the waveform, else the first.
    fn find_scope(&mut self, unit: &str, selected: Option<&str>) -> Option<Seen> {
        let top = self.ws.top_or_guess().unwrap_or_default();
        let idx = self.ws.index();
        let w = self.wave.as_ref().or(self.wave_kept.as_ref())?;
        let all = places(&w.raw, idx, &top, unit);
        let within = |path: &str| selected.is_some_and(|s| s.rsplit_once('/').map_or("", |x| x.0).eq_ignore_ascii_case(path));
        let picked = self.live.picked.get(unit);
        let nth = all.iter().position(|p| Some(&p.0) == picked).or_else(|| all.iter().position(|p| within(&p.0))).unwrap_or(0);
        let of = all.len();
        let (path, root, below) = all.into_iter().nth(nth)?;
        let scope = Scope::new(&w.raw, &path);
        (!scope.is_empty()).then(|| Seen { unit: unit.into(), scope, root, below, of, nth })
    }

    /// `f` with the values at the cursor, as the unit here sees them.
    pub(crate) fn with_eval<T>(&self, f: impl FnOnce(&Eval, &App) -> T) -> Option<T> {
        let (s, w) = (self.live.seen.as_ref()?, self.traces()?);
        let idx = self.ws.index_now();
        let env = idx.env_at(&s.root, &s.below).unwrap_or_else(|| idx.env_for(&s.unit));
        Some(f(&Eval { wave: &w.raw, scope: &s.scope, k: w.cursor, env, gens: String::new() }, self))
    }

    /// The signals of the waveform the cursor is on: a name, with the parts
    /// of a record.
    pub(crate) fn traced_here(&self) -> Vec<(String, usize)> {
        let Some(row) = self.row() else { return Vec::new() };
        let first = self.cur.field;
        let fields = std::iter::once(first).chain((0..self.nfields(self.cur.row)).filter(|f| *f != first));
        let texts: Vec<String> = fields.filter_map(|f| self.field_text(self.cur.row, f).map(|t| t.to_string())).collect();
        let word = self.word_under_cursor();
        self.with_eval(|e, app| {
            let e = at_path(&app.doc, &row.path, e.clone(), &app.live.turns);
            for (k, t) in texts.iter().enumerate() {
                let mut l = e.reads(t);
                if let Some(i) = l.iter().position(|n| k == 0 && n.at.contains(&app.cur.ch)) {
                    return vec![(l[i].text.clone(), l[i].read.signal)];
                }
                // a record as a whole
                if let Some(name) = word.as_ref().filter(|_| k == 0) {
                    let whole = e.whole(name);
                    if !whole.is_empty() {
                        return whole.into_iter().map(|(p, i)| (format!("{name}{p}"), i)).collect();
                    }
                }
                if !l.is_empty() {
                    let n = l.remove(0);
                    return vec![(n.text, n.read.signal)];
                }
            }
            Vec::new()
        })
        .unwrap_or_default()
    }

    /// `]v` `[v`: to the next / previous change of the signal here; `]c`
    /// `[c`: of anything in the unit but its clocks.
    pub(crate) fn step_values(&mut self, on: bool, times: usize, any: bool) {
        if self.values_missing() {
            return;
        }
        let here = if any { Vec::new() } else { self.traced_here() };
        let any = here.is_empty();
        let l: Vec<(String, usize)> = if any {
            let s = &self.live.seen.as_ref().expect("checked").scope;
            s.signals().filter(|(n, _)| !crate::diagram::nets::is_clock(n)).map(|(n, i)| (n.to_string(), i)).collect()
        } else {
            here
        };
        let w = self.traces_mut().expect("checked");
        let from = w.cursor;
        let mut k = from;
        for _ in 0..times.max(1) {
            let one = l.iter().filter_map(|(_, i)| w.raw.traces.get(*i));
            let to = if on { one.filter_map(|t| t.next(k)).min() } else { one.filter_map(|t| t.since(k.checked_sub(1)?)).max() };
            match to {
                Some(to) => k = to,
                None => break,
            }
        }
        let name = if any { "nothing here" } else { &l[0].0 };
        if k == from {
            let msg = format!("{name} {} {}", if any { "changes" } else { "does not change" }, if on { "after this" } else { "before this" });
            return self.info(msg);
        }
        w.cursor = k;
        w.follow();
        let at = w.raw.time(k).unwrap_or_else(|| format!("sample {k}"));
        let (raw, radix) = (&w.raw, w.radix);
        let show = |i: usize, k: usize| raw.value(i, k).map_or("?".into(), |v| raw.fmt(i, v, w.radixes.get(&raw.signals[i].0).copied().unwrap_or(radix)));
        let changed: Vec<String> = l.iter().filter(|(_, i)| raw.traces.get(*i).is_some_and(|t| t.since(k) == Some(k) || t.next(k.saturating_sub(1)) == Some(k))).map(|(n, i)| format!("{n} {} → {}", show(*i, k.saturating_sub(1)), show(*i, k))).collect();
        let more = if changed.len() > 3 { format!(" and {} more", changed.len() - 3) } else { String::new() };
        self.info(format!("{at}: {}{more}", changed.iter().take(3).cloned().collect::<Vec<_>>().join(", ")));
    }

    /// Without values to work with: said.
    pub(super) fn values_missing(&mut self) -> bool {
        if self.traces().is_none() {
            self.error("no waveform: ␣BS simulates the entity here, :wave <file> opens one");
            return true;
        }
        if self.doc.plain {
            self.error("the values are next to blocks: ␣cB goes back to them");
            return true;
        }
        self.live.off = false;
        self.update_live();
        if self.live.seen.is_none() {
            let unit = self.unit_here().unwrap_or_else(|| "this file".into());
            self.error(format!("the waveform has nothing of {unit}"));
        }
        self.live.seen.is_none()
    }

    /// `:values …`
    pub(crate) fn values_command(&mut self, arg: Option<&str>) {
        let words: Vec<&str> = arg.unwrap_or("").split_whitespace().collect();
        match words[..] {
            [] | ["on" | "off"] => {
                self.live.off = match words.first() {
                    Some(w) => *w == "off",
                    None => !self.live.off && self.live.seen.is_some(),
                };
                if self.live.off {
                    return self.info("values hidden (␣vv shows them)");
                }
                if !self.values_missing() {
                    let s = self.live_status().unwrap_or_default();
                    self.info(format!("the values at {s} · ]v [v the next / previous change of the signal here"));
                }
            }
            ["next"] => self.step_values(true, 1, false),
            ["previous" | "prev"] => self.step_values(false, 1, false),
            ["show"] => self.show_in_wave(),
            ["instance"] => self.pick_scope(),
            ["instance", path] => {
                if let Some(unit) = self.unit_here() {
                    self.live.picked.insert(unit.to_ascii_lowercase(), path.to_string());
                }
            }
            ["turn", gen, i] => {
                self.live.turns.insert(gen.to_string(), i.parse().unwrap_or(0));
            }
            _ => self.error(format!(":values {}: on, off, next, previous, show, instance", words.join(" "))),
        }
    }

    /// The signal here, selected in the waveform.
    fn show_in_wave(&mut self) {
        if self.values_missing() {
            return;
        }
        let Some((_, i)) = self.traced_here().into_iter().next() else { return self.error("no signal of the waveform here") };
        self.unkeep_wave();
        self.raise_view(ViewId::Wave);
        if let Some(w) = self.wave.as_mut() {
            let name = w.raw.signals[i].0.clone();
            w.sel = w.data.signals.iter().position(|s| s.0 == name).unwrap_or(w.sel);
            w.follow();
        }
    }

    /// `␣vi`: the instances of this unit, the turns of the generates around
    /// the cursor.
    fn pick_scope(&mut self) {
        if self.values_missing() {
            return;
        }
        let top = self.ws.top_or_guess().unwrap_or_default();
        let (Some(s), Some(w)) = (self.live.seen.as_ref(), self.traces()) else { return };
        let mut items: Vec<PickItem> = Vec::new();
        for (path, ..) in places(&w.raw, self.ws.index_now(), &top, &s.unit) {
            let now = path == s.scope.path;
            items.push(PickItem { label: if path.is_empty() { s.unit.clone() } else { path.clone() }, detail: String::new(), tag: now.then_some("HERE"), act: PickAct::Cmd(format!("values instance {path}")) });
        }
        let path = self.row().map(|r| r.path.clone()).unwrap_or_default();
        let gens = self.with_eval(|e, app| at_path(&app.doc, &path, e.clone(), &app.live.turns).gens).unwrap_or_default();
        // `a_gen[0].b_gen[1].`: each of them, with those before it
        for (at, _) in gens.match_indices('[') {
            let gen = &gens[..at];
            let now = gens[at + 1..].split(']').next().unwrap_or("");
            for i in s.scope.turns(gen) {
                items.push(PickItem { label: format!("{gen}[{i}]"), detail: "a turn of the generate".into(), tag: (now == i.to_string()).then_some("HERE"), act: PickAct::Cmd(format!("values turn {gen} {i}")) });
            }
        }
        if items.len() < 2 {
            return self.info(format!("only one of it in the waveform: {}", s.scope.path));
        }
        self.open_picker("the values of which one", items);
    }

    /// `125 ns · blinky_tb/dut 1/4`
    pub(crate) fn live_status(&self) -> Option<String> {
        let (s, w) = (self.live.seen.as_ref()?, self.traces()?);
        let at = w.raw.time(w.cursor).unwrap_or_else(|| format!("sample {}", w.cursor));
        let path = if s.scope.path.is_empty() { &s.unit } else { &s.scope.path };
        // (its end is what tells them apart)
        let short: String = if path.chars().count() > 30 { format!("…{}", path.chars().skip(path.chars().count() - 29).collect::<String>()) } else { path.clone() };
        Some(format!("{at} · {short}{}", if s.of > 1 { format!(" {}/{}", s.nth + 1, s.of) } else { String::new() }))
    }
}
