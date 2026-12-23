//! `␣gM` / `:states drawing`: the state machine here as a drawing, and what
//! a waveform says about it: the state it is in at the cursor, how often it
//! was in each, the transitions that never came.
//!
//! j k  state · Tab S-Tab  its transitions · Enter o  the code of what is
//! selected · l h  the next / previous change of state in the waveform ·
//! W  why it is in this one · m  the next machine of the file · J K ^d ^u
//! H L  move the drawing · q  close

use super::views::ViewId;
use super::App;
use crate::diagram::states::{arrows, draw, Arrow, Drawing};
use crate::doc::{NodeKind, RowKind};
use crate::fsm::Machine;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

pub struct StatesView {
    all: Vec<Machine>,
    which: usize,
    pub arrows: Vec<Arrow>,
    pub d: Drawing,
    /// the state selected, and one of the arrows that touch it
    pub sel: usize,
    pub arrow: Option<usize>,
    pub ox: usize,
    pub oy: usize,
    /// size of the last frame
    pub w: usize,
    pub h: usize,
    /// from the waveform
    pub seen: Option<Seen>,
}

/// A run of the machine in a waveform.
#[derive(Clone, Debug, PartialEq)]
pub struct Seen {
    signal: usize,
    /// at the cursor (None: undefined), and the arrow that led there
    pub now: Option<usize>,
    pub by: Option<usize>,
    /// how often in each state, and for how much of the time
    pub states: Vec<(usize, f64)>,
    pub taken: Vec<usize>,
}

impl StatesView {
    pub fn machine(&self) -> &Machine {
        &self.all[self.which]
    }

    pub fn several(&self) -> Option<(usize, usize)> {
        (self.all.len() > 1).then_some((self.which + 1, self.all.len()))
    }

    /// The arrows out of the state selected, then those into it.
    fn touching(&self) -> Vec<usize> {
        let l = |f: &dyn Fn(&Arrow) -> bool| (0..self.arrows.len()).filter(|k| f(&self.arrows[*k])).collect::<Vec<_>>();
        [l(&|a| a.from == Some(self.sel)), l(&|a| a.to == self.sel)].concat()
    }

    fn redraw(&mut self) {
        let m = &self.all[self.which];
        self.arrows = arrows(m);
        let start = m.states.iter().position(|s| *s == m.start).unwrap_or(0);
        let share = |(n, part): &(usize, f64)| match n {
            0 => "never".to_string(),
            n => format!("{n}× · {:.0} %", part * 100.0),
        };
        let (seen, times) = match &self.seen {
            Some(s) => (s.states.iter().map(share).collect(), s.taken.iter().map(|n| Some(*n)).collect()),
            None => (vec![], vec![]),
        };
        self.d = draw(&m.states, start, &self.arrows, &seen, &times);
    }

    /// The state selected on screen.
    fn show(&mut self) {
        let Some(&(a, b)) = self.d.order.iter().position(|s| *s == self.sel).and_then(|i| self.d.at.get(i)) else { return };
        if a < self.oy + 1 || b + 2 > self.oy + self.h {
            self.oy = (a + b).saturating_sub(self.h) / 2;
        }
        self.oy = self.oy.min(self.d.canvas.len().saturating_sub(self.h));
    }

    fn move_sel(&mut self, by: isize) {
        let i = self.d.order.iter().position(|s| *s == self.sel).unwrap_or(0) as isize;
        self.sel = self.d.order[(i + by).clamp(0, self.d.order.len() as isize - 1) as usize];
        self.arrow = None;
        self.show();
    }
}

impl App {
    pub(crate) fn open_states(&mut self) {
        let _ = self.ws.index();
        let all = crate::fsm::machines(&self.doc, self.ws.index_now());
        if all.is_empty() {
            return self.error("no state machine here (a `case` on a signal of an enumeration)");
        }
        // the one of the process the cursor is in
        let here = self.row().and_then(|r| (1..=r.path.len()).rev().map(|k| self.doc.node(&r.path[..k]).id).find_map(|id| all.iter().position(|m| m.process == Some(id))));
        let d = Drawing { canvas: vec![], width: 0, order: vec![], at: vec![] };
        self.states_view = Some(StatesView { all, which: here.unwrap_or(0), arrows: vec![], d, sel: 0, arrow: None, ox: 0, oy: 0, w: 80, h: 24, seen: None });
        self.states_changed(true);
        self.raise_view(ViewId::States);
    }

    /// Another machine, or another moment of the waveform. `to`: the state it
    /// is in selected.
    fn states_changed(&mut self, to: bool) {
        self.states_seen();
        let Some(v) = self.states_view.as_mut() else { return };
        v.redraw();
        if to {
            let start = v.machine().states.iter().position(|s| *s == v.machine().start).unwrap_or(0);
            v.sel = v.seen.as_ref().and_then(|s| s.now).unwrap_or(start);
            v.arrow = v.seen.as_ref().and_then(|s| s.by);
        }
        v.show();
    }

    /// What the waveform has of the machine.
    fn states_seen(&mut self) {
        self.update_live();
        let Some(v) = self.states_view.as_ref() else { return };
        let (m, arrows) = (v.machine(), arrows(v.machine()));
        let seen = self.with_eval(|e, _| {
            let signal = m.names.iter().find_map(|n| e.read(n))?.signal;
            let (w, t) = (e.wave, e.wave.traces.get(signal)?);
            let state = |x: &crate::wave::Val| m.states.iter().position(|s| s.eq_ignore_ascii_case(&w.fmt(signal, x, 10)));
            let time = |k: usize| w.samples.get(k).map_or(w.samples.last().map_or(0, |s| s.t), |s| s.t);
            // from which to which: the arrow, else the one from any state
            let arrow = |from: Option<usize>, to: usize| arrows.iter().position(|a| a.from == from && a.to == to && from.is_some()).or_else(|| arrows.iter().position(|a| a.from.is_none() && a.to == to));
            let mut s = Seen { signal, now: None, by: None, states: vec![(0, 0.0); m.states.len()], taken: vec![0; arrows.len()] };
            let steps: Vec<(usize, Option<usize>)> = t.iter().map(|(k, x)| (k, state(x))).collect();
            let whole = time(usize::MAX).saturating_sub(time(0)).max(1) as f64;
            let mut before = None;
            for (i, (k, is)) in steps.iter().enumerate() {
                let end = steps.get(i + 1).map_or(usize::MAX, |n| n.0);
                let by = is.filter(|_| i > 0).and_then(|to| arrow(before, to));
                if let Some(is) = is {
                    s.states[*is].0 += 1;
                    s.states[*is].1 += time(end).saturating_sub(time(*k)) as f64 / whole;
                }
                if let Some(a) = by {
                    s.taken[a] += 1;
                }
                if (*k..end).contains(&e.k) {
                    (s.now, s.by) = (*is, by);
                }
                before = *is;
            }
            Some(s)
        });
        let seen = seen.flatten();
        if let Some(v) = self.states_view.as_mut() {
            v.seen = seen;
        }
    }

    pub(crate) fn states_key(&mut self, k: KeyEvent) {
        let ctrl = k.modifiers.contains(KeyModifiers::CONTROL);
        let Some(v) = self.states_view.as_mut() else { return };
        let page = (v.h / 2).max(1);
        let (low, wide) = (v.d.canvas.len().saturating_sub(4), v.d.width.saturating_sub(10));
        match k.code {
            KeyCode::Char('q') | KeyCode::Esc => return self.close_view(ViewId::States),
            KeyCode::Char('d') if ctrl => v.oy = (v.oy + page).min(low),
            KeyCode::Char('u') if ctrl => v.oy = v.oy.saturating_sub(page),
            KeyCode::Char('j') | KeyCode::Down => v.move_sel(1),
            KeyCode::Char('k') | KeyCode::Up => v.move_sel(-1),
            KeyCode::Char('g') | KeyCode::Home => v.move_sel(isize::MIN / 2),
            KeyCode::Char('G') | KeyCode::End => v.move_sel(isize::MAX / 2),
            KeyCode::Char('J') => v.oy = (v.oy + 2).min(low),
            KeyCode::Char('K') => v.oy = v.oy.saturating_sub(2),
            KeyCode::Char('L') => v.ox = (v.ox + 8).min(wide),
            KeyCode::Char('H') => v.ox = v.ox.saturating_sub(8),
            KeyCode::Tab | KeyCode::BackTab => {
                let l = v.touching();
                let i = v.arrow.and_then(|a| l.iter().position(|x| *x == a));
                let n = l.len();
                v.arrow = match (i, k.code == KeyCode::Tab) {
                    _ if n == 0 => None,
                    (None, on) => l.get(if on { 0 } else { n - 1 }).copied(),
                    (Some(i), on) => l.get(if on { (i + 1) % n } else { (i + n - 1) % n }).copied(),
                };
            }
            KeyCode::Char('m') => {
                v.which = (v.which + 1) % v.all.len();
                (v.ox, v.oy, v.arrow) = (0, 0, None);
                self.states_changed(true);
            }
            KeyCode::Char(c @ ('l' | 'h')) => self.states_step(c == 'l'),
            KeyCode::Right | KeyCode::Left => self.states_step(k.code == KeyCode::Right),
            KeyCode::Char('W') => {
                let Some(signal) = v.seen.as_ref().map(|s| s.signal) else { return self.error("no waveform of it (␣Bs simulates, :wave <file> opens one)") };
                if let Some(a) = self.ask_here(signal) {
                    self.why_of(a, true);
                }
            }
            KeyCode::Enter | KeyCode::Char('o') => {
                let row = match v.arrow {
                    Some(a) => v.arrows[a].rows[0],
                    None => self.state_row(),
                };
                self.jump_to(row, RowKind::Header);
            }
            _ => {}
        }
    }

    /// To the next / previous change of its state in the waveform.
    fn states_step(&mut self, on: bool) {
        let Some(signal) = self.states_view.as_ref().and_then(|v| v.seen.as_ref()).map(|s| s.signal) else { return self.error("no waveform of it (␣Bs simulates, :wave <file> opens one)") };
        let Some(w) = self.traces_mut() else { return };
        let t = &w.raw.traces[signal];
        let to = if on { t.next(w.cursor) } else { w.cursor.checked_sub(1).and_then(|k| t.since(k)) };
        let Some(k) = to else { return self.info(if on { "it stays in this state" } else { "it starts here" }) };
        w.cursor = k;
        w.follow();
        self.states_changed(true);
    }

    /// The `when` of the state selected, else the machine's declaration.
    fn state_row(&self) -> u64 {
        let v = self.states_view.as_ref().expect("in it");
        let m = v.machine();
        let state = &m.states[v.sel];
        let mut found = None;
        self.doc.walk(&mut |n| {
            let NodeKind::Block(b) = &n.kind else { return };
            if found.is_none() && b.tpl == "case" && m.names.iter().any(|x| x.eq_ignore_ascii_case(b.fields[0].trim())) {
                found = b.bodies[0].iter().find(|w| matches!(&w.kind, NodeKind::Block(w) if w.tpl == "when" && w.fields[0].split('|').any(|c| c.trim().eq_ignore_ascii_case(state)))).map(|w| w.id);
            }
        });
        found.unwrap_or(m.declared)
    }
}
