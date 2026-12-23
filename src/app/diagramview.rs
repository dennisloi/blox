//! `␣Pd` / `␣Pm` / `:diagram [here|<entity>]`: the block diagram (experimental).
//!
//! h j k l / arrows pan · H J K L pan more · Tab S-Tab next / previous box ·
//! Ctrl-h j k l the box in that direction ·
//! n N next / previous net (of the selected box, if any) · Enter into the box
//! (a process: its source) ·
//! Backspace / u up · o open the source · t the top · Esc clear · q close

use super::views::ViewId;
use super::App;
use crate::diagram::{self, Diagram};
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

pub struct DiagramView {
    pub d: Diagram,
    /// (unit, instance label) from where the diagram was opened down to here
    pub stack: Vec<(String, String)>,
    pub ox: usize,
    pub oy: usize,
    pub sel_box: Option<usize>,
    pub sel_net: Option<usize>,
    /// size of the last frame
    pub w: usize,
    pub h: usize,
}

impl DiagramView {
    fn net_name(&self) -> Option<String> {
        self.sel_net.and_then(|i| self.d.nets.get(i).cloned())
    }

    /// Ctrl-h j k l: the nearest box that way (none selected: the first).
    fn near_box(&self, boxes: &[usize], dx: i64, dy: i64) -> Option<usize> {
        let Some(cur) = self.sel_box else { return boxes.first().copied() };
        let n = &self.d.nodes[cur];
        let (cx, cy) = (n.x as i64 + n.w as i64 / 2, n.y as i64 + n.h as i64 / 2);
        boxes
            .iter()
            .copied()
            .filter(|&b| b != cur)
            .filter_map(|b| {
                let m = &self.d.nodes[b];
                let (mx, my) = (m.x as i64 + m.w as i64 / 2, m.y as i64 + m.h as i64 / 2);
                // that side of the box, not overlapping it
                let ahead = match (dx, dy) {
                    (1, _) => m.x as i64 >= (n.x + n.w) as i64,
                    (-1, _) => ((m.x + m.w) as i64) <= n.x as i64,
                    (_, 1) => m.y as i64 >= (n.y + n.h) as i64,
                    _ => ((m.y + m.h) as i64) <= n.y as i64,
                };
                // along the way counts once, sideways three times
                let (along, side) = if dx != 0 { ((mx - cx).abs(), (my - cy).abs()) } else { ((my - cy).abs(), (mx - cx).abs()) };
                ahead.then_some((along + 3 * side, b))
            })
            .min()
            .map(|(_, b)| b)
    }

    /// Bring the selected box into view.
    fn show_box(&mut self) {
        let Some(k) = self.sel_box else { return };
        let n = &self.d.nodes[k];
        if n.x < self.ox || n.x + n.w > self.ox + self.w {
            self.ox = n.x.saturating_sub(4);
        }
        if n.y < self.oy || n.y + n.h > self.oy + self.h {
            self.oy = n.y.saturating_sub(2);
        }
    }
}

impl App {
    /// The diagram of `unit` (or the top, or the module under the cursor).
    pub(crate) fn open_diagram(&mut self, what: Option<&str>) {
        if what == Some("back") {
            match self.diagram_saved.take() {
                Some(v) => {
                    self.diagram = Some(v);
                    self.raise_view(ViewId::Diagram);
                }
                None => self.error("no diagram to go back to"),
            }
            return;
        }
        let unit = match what {
            Some("here" | "module" | "this") => {
                let (e, a) = self.current_unit();
                match (e, a) {
                    (Some(e), _) => self.root_name(e, 0),
                    (None, Some(a)) => self.arch_entity(a),
                    _ => {
                        self.error("no module here");
                        return;
                    }
                }
            }
            Some(u) if !u.is_empty() && u != "top" => u.to_string(),
            _ => match self.ws.top_or_guess() {
                Some(t) => t,
                None => {
                    self.error("no top entity: open the project (or :diagram here)");
                    return;
                }
            },
        };
        let unit = unit.to_ascii_lowercase();
        let idx = self.ws.index();
        match diagram::build(idx, &unit, None, None) {
            Some(d) => {
                let n = d.nodes.len().saturating_sub(2);
                self.diagram = Some(DiagramView { d, stack: vec![(unit.clone(), unit.clone())], ox: 0, oy: 0, sel_box: None, sel_net: None, w: 80, h: 20 });
                self.raise_view(ViewId::Diagram);
                self.info(format!("diagram of {unit}: {n} instance(s) · Tab boxes · Enter into one · n nets · q close (experimental)"));
            }
            None => self.error(format!("no entity {unit} in the project")),
        }
    }

    fn diagram_redraw(&mut self) {
        let Some(mut v) = self.diagram.take() else { return };
        let net = v.net_name();
        let idx = self.ws.index();
        v.d.redraw(idx, net.as_deref(), v.sel_box);
        self.diagram = Some(v);
    }

    fn diagram_goto(&mut self, unit: &str, label: &str, push: bool) {
        let Some(mut v) = self.diagram.take() else { return };
        let idx = self.ws.index();
        match diagram::build(idx, unit, None, None) {
            Some(d) => {
                v.d = d;
                if push {
                    v.stack.push((unit.to_string(), label.to_string()));
                }
                v.ox = 0;
                v.oy = 0;
                v.sel_box = None;
                v.sel_net = None;
            }
            None => self.error(format!("{unit} is not in the project (a primitive or a black box)")),
        }
        self.diagram = Some(v);
    }

    pub(crate) fn diagram_key(&mut self, k: KeyEvent) {
        let Some(v) = self.diagram.as_mut() else { return };
        let shift_step = (v.w / 2).max(8);
        let boxes: Vec<usize> = (0..v.d.nodes.len()).filter(|&i| !v.d.nodes[i].pseudo).collect();
        let mut redraw = false;
        match k.code {
            KeyCode::Char('q') => return self.close_view(ViewId::Diagram),
            KeyCode::Esc => {
                if v.sel_net.is_some() || v.sel_box.is_some() {
                    v.sel_net = None;
                    v.sel_box = None;
                    redraw = true;
                } else {
                    return self.close_view(ViewId::Diagram);
                }
            }
            KeyCode::Char(c @ ('h' | 'j' | 'k' | 'l')) if k.modifiers.contains(KeyModifiers::CONTROL) => {
                let (dx, dy) = match c {
                    'h' => (-1, 0),
                    'l' => (1, 0),
                    'k' => (0, -1),
                    _ => (0, 1),
                };
                if let Some(b) = v.near_box(&boxes, dx, dy) {
                    v.sel_box = Some(b);
                    v.sel_net = None;
                    v.show_box();
                    redraw = true;
                }
            }
            KeyCode::Char('h') | KeyCode::Left => v.ox = v.ox.saturating_sub(4),
            KeyCode::Char('l') | KeyCode::Right => v.ox = (v.ox + 4).min(v.d.width.saturating_sub(10)),
            KeyCode::Char('k') | KeyCode::Up => v.oy = v.oy.saturating_sub(2),
            KeyCode::Char('j') | KeyCode::Down => v.oy = (v.oy + 2).min(v.d.height.saturating_sub(4)),
            KeyCode::Char('H') => v.ox = v.ox.saturating_sub(shift_step),
            KeyCode::Char('L') => v.ox = (v.ox + shift_step).min(v.d.width.saturating_sub(10)),
            KeyCode::Char('K') => v.oy = v.oy.saturating_sub(v.h / 2),
            KeyCode::Char('J') => v.oy = (v.oy + v.h / 2).min(v.d.height.saturating_sub(4)),
            KeyCode::Char('d') if k.modifiers.contains(KeyModifiers::CONTROL) => v.oy = (v.oy + v.h / 2).min(v.d.height.saturating_sub(4)),
            KeyCode::Char('u') if k.modifiers.contains(KeyModifiers::CONTROL) => v.oy = v.oy.saturating_sub(v.h / 2),
            KeyCode::Char('0') => v.ox = 0,
            KeyCode::Tab | KeyCode::BackTab => {
                if !boxes.is_empty() {
                    let cur = v.sel_box.and_then(|b| boxes.iter().position(|&x| x == b));
                    let next = match (cur, k.code == KeyCode::Tab) {
                        (None, _) => 0,
                        (Some(i), true) => (i + 1) % boxes.len(),
                        (Some(i), false) => (i + boxes.len() - 1) % boxes.len(),
                    };
                    v.sel_box = Some(boxes[next]);
                    v.sel_net = None;
                    v.show_box();
                    redraw = true;
                }
            }
            KeyCode::Char('n') | KeyCode::Char('N') => {
                // the nets of the selected box, else all of them
                let pool: Vec<usize> = match v.sel_box {
                    Some(b) => {
                        let names = v.d.nets_of(b);
                        (0..v.d.nets.len()).filter(|&i| names.contains(&v.d.nets[i])).collect()
                    }
                    None => (0..v.d.nets.len()).collect(),
                };
                if !pool.is_empty() {
                    let cur = v.sel_net.and_then(|n| pool.iter().position(|&x| x == n));
                    let fwd = k.code == KeyCode::Char('n');
                    let next = match cur {
                        None => 0,
                        Some(i) if fwd => (i + 1) % pool.len(),
                        Some(i) => (i + pool.len() - 1) % pool.len(),
                    };
                    v.sel_net = Some(pool[next]);
                    redraw = true;
                }
            }
            KeyCode::Enter | KeyCode::Char('o') if v.sel_box.and_then(|b| v.d.nodes[b].process).is_some() => {
                // a process: its source
                let line = v.sel_box.and_then(|b| v.d.nodes[b].process).unwrap_or(0);
                let label = v.sel_box.map(|b| v.d.nodes[b].label.clone()).unwrap_or_default();
                let file = self.ws.index().archs.get(&v.d.unit).map(|a| a.file.clone());
                if let Some(file) = file {
                    self.goto_location(&file, line, 0, "");
                    self.info(format!("process {label} · Ctrl-o (or ␣Pb) goes back to the diagram"));
                }
                return;
            }
            KeyCode::Enter => {
                if let Some(b) = v.sel_box {
                    let (unit, label) = (v.d.nodes[b].unit.clone(), v.d.nodes[b].label.clone());
                    self.diagram_goto(&unit, &label, true);
                    return;
                }
            }
            KeyCode::Backspace | KeyCode::Char('u') => {
                if v.stack.len() > 1 {
                    v.stack.pop();
                    let (unit, label) = v.stack.last().cloned().unwrap_or_default();
                    self.diagram_goto(&unit, &label, false);
                    return;
                }
            }
            KeyCode::Char('t') => {
                if let Some(t) = self.ws.top_or_guess() {
                    let v = self.diagram.as_mut().expect("diagram");
                    v.stack.clear();
                    v.stack.push((t.clone(), t.clone()));
                    self.diagram_goto(&t, &t, false);
                }
                return;
            }
            KeyCode::Char('o') => {
                let unit = match v.sel_box {
                    Some(b) => v.d.nodes[b].unit.clone(),
                    None => v.d.unit.clone(),
                };
                let idx = self.ws.index();
                if let Some(e) = idx.entities.get(&unit).cloned() {
                    // kept as it is (pan, selection, depth) for Ctrl-o / ␣Pb
                    self.goto_location(&e.file, e.line, 0, "");
                    self.info(format!("entity {unit} · Ctrl-o (or ␣Pb) goes back to the diagram"));
                }
                return;
            }
            _ => {}
        }
        if redraw {
            self.diagram_redraw();
        }
    }
}
