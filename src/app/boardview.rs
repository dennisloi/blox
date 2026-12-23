//! `:board setup` / `␣Bi`: the interfaces to the board, kept in
//! `.blox/board.toml` (boardcfg.rs), in one list:
//!
//! - **JTAG** (programming): cables.
//! - **Serial** (the board addon): ports.
//!
//! One JTAG and one serial interface are in use (●, Enter chooses, `x`
//! none). `+ add` looks for cables / ports and offers what it found; `e`
//! edits an interface, `d` deletes, `t` tests (detect / the addon's
//! `detect`). Every change is saved at once. With an addon that reaches other
//! machines (addons.rs) they are listed above, and an interface can be on one
//! of them. A vendor's addon (addon.rs) can add rows of its own, and fields to
//! an interface.

use super::picker::{PickAct, PickItem};
use super::line::{LineEdit, LineKey};
use super::nav::list_key_over;
use super::views::ViewId;
use super::App;
use crate::addon::{BoardInput, BoardRow};
use crate::boardcfg::{machine, BoardCfg, Jtag, Serial};
use crate::project::Project;
use crate::scan::Found;
use ratatui::crossterm::event::{KeyCode, KeyEvent};
use std::sync::mpsc::Receiver;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Row {
    Header(Sec),
    /// this machine, those of the list, one more
    Local,
    Remote(usize),
    AddRemote,
    Jtag(usize),
    AddJtag,
    Serial(usize),
    AddSerial,
    Addon(BoardRow),
}

impl Row {
    fn is_header(self) -> bool {
        match self {
            Row::Header(_) => true,
            Row::Addon(r) => r.is_header(),
            _ => false,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sec {
    Machines,
    Jtag,
    Serial,
    Addon,
}

/// A line being typed: what it sets.
#[derive(Clone, Debug, PartialEq)]
pub enum Target {
    #[allow(dead_code)]
    Addon(BoardInput),
    /// a machine to add: its ssh destination
    Machine,
    Field(Sec, usize, &'static str),
}

pub struct Input {
    pub label: String,
    pub text: LineEdit,
    pub target: Target,
}

/// An interface's fields, being edited.
pub struct Form {
    pub sec: Sec,
    pub idx: usize,
    pub field: usize,
}

pub struct Scan {
    pub rx: Receiver<Seen>,
    pub sec: Sec,
}

/// What a probe found on each machine (by host; "" is this one).
pub type Seen = Vec<(String, Result<Vec<Found>, String>)>;

pub struct BoardView {
    /// what is plugged in, by machine: the last probe
    pub seen: Option<Seen>,
    pub probe: Option<Receiver<Seen>>,
    pub sel: usize,
    pub form: Option<Form>,
    pub input: Option<Input>,
    pub scan: Option<Scan>,
    pub note: String,
    /// rows on screen (set by the drawing)
    pub rows: usize,
}

const JTAG_FIELDS: &[(&str, &str)] = &[
    ("name", "its name in blox"),
    ("board", "openFPGALoader -b: a board it knows (openFPGALoader --list-boards)"),
    ("cable", "openFPGALoader -c: a cable (when no board): ft2232, ft232, ft4232…"),
    ("frequency", "JTAG Hz (empty: openFPGALoader's 6 MHz)"),
    ("memory", "Enter: sram (until power-off) | flash (kept)"),
    ("note", "what to check about the plug, asked before a scan (a board with a look-alike connector)"),
];

const SERIAL_FIELDS: &[(&str, &str)] = &[
    ("name", "its name in blox"),
    ("port", "a /dev path, or usb:VID:PID[:SERIAL] (found again when the card comes back as another tty)"),
    ("baud", "empty: 115200"),
    ("addon", "Enter: the next installed addon (blox-board-<name>)"),
    ("path", "the addon's executable, when it is not found by name"),
    ("settings", "more for the addon, key=value, key=value (BLOX_ADDON_<KEY>)"),
];

/// The fields of an interface and what they are: its name, an addon's, the
/// rest.
pub fn fields(sec: Sec) -> Vec<(&'static str, &'static str)> {
    let (own, more) = if sec == Sec::Jtag { (JTAG_FIELDS, crate::addon::JTAG_FIELDS) } else { (SERIAL_FIELDS, crate::addon::SERIAL_FIELDS) };
    let machine: &[(&str, &str)] = if crate::addons::machines().is_some() { &[("machine", "Enter: the next machine (this one, the others)")] } else { &[] };
    own[..1].iter().chain(machine).chain(more).chain(&own[1..]).copied().collect()
}

impl BoardView {
    pub fn new() -> Self {
        BoardView { seen: None, probe: None, sel: 0, form: None, input: None, scan: None, note: String::new(), rows: 20 }
    }

    /// The probe's answer about a machine ("": this one).
    pub fn seen_on(&self, host: &str) -> Option<&Result<Vec<Found>, String>> {
        self.seen.as_ref()?.iter().find(|(h, _)| h == host).map(|(_, r)| r)
    }
}

/// The rows of the list.
pub fn rows(p: &Project) -> Vec<Row> {
    let c = &p.board;
    let (before, after) = crate::addon::board_rows(p);
    let mut r: Vec<Row> = Vec::new();
    if crate::addons::machines().is_some() {
        r.extend([Row::Header(Sec::Machines), Row::Local]);
        r.extend((0..c.remotes.len()).map(Row::Remote));
        r.push(Row::AddRemote);
    }
    r.extend(before.into_iter().map(Row::Addon));
    r.push(Row::Header(Sec::Jtag));
    r.extend((0..c.jtag.len()).map(Row::Jtag));
    r.push(Row::AddJtag);
    r.push(Row::Header(Sec::Serial));
    r.extend((0..c.serial.len()).map(Row::Serial));
    r.push(Row::AddSerial);
    r.extend(after.into_iter().map(Row::Addon));
    r
}

/// The value of a field.
pub fn jtag_field(j: &Jtag, f: &str) -> String {
    match f {
        "name" => j.name.clone(),
        "board" => j.board.clone(),
        "cable" => j.cable.clone(),
        "frequency" => j.frequency.clone(),
        "memory" => if j.flash() { "flash".into() } else { "sram".into() },
        "note" => j.note.clone(),
        "machine" => machine(&j.host),
        _ => j.more.field(f),
    }
}

pub fn serial_field(s: &Serial, f: &str) -> String {
    match f {
        "name" => s.name.clone(),
        "port" => s.port.clone(),
        "baud" => s.baud.clone(),
        "addon" => s.addon.clone(),
        "path" => s.path.clone(),
        "machine" => machine(&s.host),
        "settings" => s.settings.iter().map(|(k, v)| format!("{k}={v}")).collect::<Vec<_>>().join(", "),
        _ => s.more.field(f),
    }
}

/// openFPGALoader's name of an FTDI cable, by product id.
pub(crate) fn ftdi_cable(id: &str) -> &'static str {
    match id.rsplit(':').next().unwrap_or("") {
        "6014" => "ft232",
        "6011" => "ft4232",
        "6001" => "ft232RL",
        _ => "ft2232",
    }
}

impl App {
    pub(crate) fn open_board_view(&mut self) {
        if self.need_project().is_none() {
            return;
        }
        self.board_view = Some(BoardView::new());
        self.raise_view(ViewId::Board);
        self.board_select_first();
        self.board_probe();
    }

    /// A task ended: the marks (plugged in, not found) as they are now.
    pub(crate) fn board_reload(&mut self) {
        if self.board_view.as_ref().is_some_and(|v| v.probe.is_none()) {
            self.board_probe();
        }
    }

    /// Look at what is plugged in, in the background.
    fn board_probe(&mut self) {
        if cfg!(test) {
            return;
        }
        let Some(p) = self.ws.project.as_ref() else { return };
        let board = p.board.clone();
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || tx.send(scan(&board)));
        if let Some(v) = self.board_view.as_mut() {
            v.probe = Some(rx);
        }
    }

    fn board_rows(&self) -> Vec<Row> {
        self.ws.project.as_ref().map(rows).unwrap_or_default()
    }

    fn board_select_first(&mut self) {
        let rows = self.board_rows();
        if let Some(v) = self.board_view.as_mut() {
            v.sel = rows.iter().position(|r| !r.is_header()).unwrap_or(0);
        }
    }

    /// Change the board setup, save it, keep the selection on `follow`.
    pub(crate) fn board_change(&mut self, f: impl FnOnce(&mut BoardCfg), follow: Option<Row>) {
        let Some(p) = self.ws.project.as_mut() else { return };
        let mut c = p.board.clone();
        f(&mut c);
        let root = p.root.clone();
        match crate::boardcfg::save(&root, &c) {
            Ok(()) => p.board = c,
            Err(e) => {
                self.error(e);
                return;
            }
        }
        let rows = self.board_rows();
        if let Some(v) = self.board_view.as_mut() {
            if let Some(i) = follow.and_then(|r| rows.iter().position(|x| *x == r)) {
                v.sel = i;
            }
            v.sel = v.sel.min(rows.len().saturating_sub(1));
            if rows.get(v.sel).is_some_and(|r| r.is_header()) {
                v.sel += 1;
            }
        }
    }

    pub(crate) fn board_view_key(&mut self, k: KeyEvent) {
        let Some(v) = self.board_view.as_mut() else { return };
        if v.input.is_some() {
            return self.board_input_key(k);
        }
        if v.form.is_some() {
            return self.board_form_key(k);
        }
        let rows = self.board_rows();
        let Some(v) = self.board_view.as_mut() else { return };
        let row = rows.get(v.sel).copied();
        if let Some(to) = list_key_over(k, v.sel, rows.len(), v.rows, |i| !rows[i].is_header()) {
            v.sel = to;
            return;
        }
        if row.is_some_and(|r| crate::addon::board_key(self, r, section_of(&rows, self.board_view.as_ref().map_or(0, |v| v.sel)), k)) {
            return;
        }
        let Some(v) = self.board_view.as_mut() else { return };
        match k.code {
            KeyCode::Char('q') | KeyCode::Esc => self.close_view(ViewId::Board),
            KeyCode::Char('r') => {
                self.board_probe();
                self.info("looking at what is plugged in…");
            }
            KeyCode::Tab => {
                // the next section's first row
                let here = section_of(&rows, v.sel);
                let next = (v.sel..rows.len()).chain(0..v.sel).find(|&i| !rows[i].is_header() && section_of(&rows, i) != here);
                if let Some(i) = next {
                    v.sel = i;
                }
            }
            KeyCode::Enter | KeyCode::Char(' ') => match row {
                Some(Row::Jtag(i)) => {
                    let n = self.ws.project.as_ref().map(|p| p.board.jtag[i].name.clone()).unwrap_or_default();
                    self.board_change(|c| c.jtag_in_use = n.clone(), None);
                    self.info(format!("JTAG: {n} in use (programming)"));
                }
                Some(Row::Serial(i)) => {
                    let n = self.ws.project.as_ref().map(|p| p.board.serial[i].name.clone()).unwrap_or_default();
                    self.board_change(|c| c.serial_in_use = n.clone(), None);
                    self.info(format!("serial: {n} in use (␣Ba, the board addon)"));
                }
                Some(Row::AddJtag) => self.board_scan(Sec::Jtag),
                Some(Row::AddSerial) => self.board_scan(Sec::Serial),
                Some(Row::Local) => self.info("this machine: cables and ports plugged in here"),
                Some(Row::Remote(i)) => self.board_machine(i, |m, app, h| m.check(app, h)),
                Some(Row::AddRemote) => self.board_type_machine(),
                _ => {}
            },
            KeyCode::Char('D') => {
                if let Some(Row::Remote(i)) = row {
                    self.board_machine(i, |m, app, h| m.disconnect(app, h));
                }
            }
            KeyCode::Char('x') => match row {
                Some(Row::Jtag(_)) => {
                    self.board_change(|c| c.jtag_in_use.clear(), None);
                    self.info("no JTAG interface in use");
                }
                Some(Row::Serial(_)) => {
                    self.board_change(|c| c.serial_in_use.clear(), None);
                    self.info("no serial interface in use");
                }
                _ => {}
            },
            KeyCode::Char('e') => match row {
                Some(Row::Jtag(i)) => v.form = Some(Form { sec: Sec::Jtag, idx: i, field: 0 }),
                Some(Row::Serial(i)) => v.form = Some(Form { sec: Sec::Serial, idx: i, field: 0 }),
                _ => {}
            },
            KeyCode::Char('a') => match row.map(|_| section_of(&rows, v.sel)) {
                Some(Sec::Jtag) => self.board_scan(Sec::Jtag),
                Some(Sec::Serial) => self.board_scan(Sec::Serial),
                Some(Sec::Machines) => self.board_type_machine(),
                Some(Sec::Addon) | None => {}
            },
            KeyCode::Char('d') => match row {
                Some(Row::Remote(i)) => {
                    let Some(b) = self.ws.project.as_ref().map(|p| &p.board) else { return };
                    let h = b.remotes[i].clone();
                    let used = b.users(&h);
                    self.board_change(
                        |c| {
                            c.remotes.remove(i);
                        },
                        None,
                    );
                    self.info(if used > 0 { format!("{h} removed · {used} interface(s) still name it") } else { format!("{h} removed") });
                }
                Some(Row::Jtag(i)) => {
                    self.board_change(|c| {
                        let j = c.jtag.remove(i);
                        if c.jtag_in_use == j.name {
                            c.jtag_in_use.clear();
                        }
                    }, None);
                }
                Some(Row::Serial(i)) => {
                    self.board_change(|c| {
                        let s = c.serial.remove(i);
                        if c.serial_in_use == s.name {
                            c.serial_in_use.clear();
                        }
                    }, None);
                }
                _ => {}
            },
            KeyCode::Char('t') => match row {
                Some(Row::Jtag(i)) => self.board_test_jtag(i),
                Some(Row::Serial(i)) => self.board_test_serial(i),
                Some(Row::Remote(i)) => self.board_machine(i, |m, app, h| m.check(app, h)),
                _ => {}
            },
            _ => {}
        }
    }

    fn board_input_key(&mut self, k: KeyEvent) {
        let Some(v) = self.board_view.as_mut() else { return };
        let Some(inp) = v.input.as_mut() else { return };
        match inp.text.key(k) {
            LineKey::Esc => v.input = None,
            LineKey::Enter => {
                let inp = v.input.take().unwrap();
                let text = inp.text.trim().to_string();
                match inp.target {
                    Target::Addon(t) => crate::addon::board_typed(self, t, &text),
                    Target::Machine => self.board_add_machine(&text),
                    Target::Field(sec, idx, f) => self.board_set_field(sec, idx, f, &text),
                }
            }
            _ => {}
        }
    }

    fn board_form_key(&mut self, k: KeyEvent) {
        let Some(v) = self.board_view.as_mut() else { return };
        let Some(form) = v.form.as_mut() else { return };
        let fields = fields(form.sec);
        match k.code {
            KeyCode::Esc | KeyCode::Char('q') => v.form = None,
            KeyCode::Char('j') | KeyCode::Down | KeyCode::Tab => form.field = (form.field + 1) % fields.len(),
            KeyCode::Char('k') | KeyCode::Up | KeyCode::BackTab => form.field = (form.field + fields.len() - 1) % fields.len(),
            KeyCode::Enter | KeyCode::Char('i') => {
                let (sec, idx, f) = (form.sec, form.idx, fields[form.field].0);
                match f {
                    f if k.code == KeyCode::Enter && (matches!(f, "machine" | "memory" | "addon") || crate::addon::cycles(f)) => self.board_cycle(sec, idx, f),
                    _ => {
                        let cur = self.ws.project.as_ref().map(|p| if sec == Sec::Jtag { jtag_field(&p.board.jtag[idx], f) } else { serial_field(&p.board.serial[idx], f) }).unwrap_or_default();
                        let help = fields.iter().find(|x| x.0 == f).map(|x| x.1).unwrap_or("");
                        if let Some(v) = self.board_view.as_mut() {
                            v.input = Some(Input { label: format!("{f}: {help}"), text: cur.into(), target: Target::Field(sec, idx, f) });
                        }
                    }
                }
            }
            KeyCode::Char('t') => {
                let (sec, idx) = (form.sec, form.idx);
                if sec == Sec::Jtag {
                    self.board_test_jtag(idx);
                } else {
                    self.board_test_serial(idx);
                }
            }
            _ => {}
        }
    }

    /// Enter on a field with a few values: the next one.
    fn board_cycle(&mut self, sec: Sec, idx: usize, f: &str) {
        let Some(p) = self.ws.project.as_ref() else { return };
        let addons = crate::board::installed(&p.root);
        let f = f.to_string();
        let mut machines = vec![String::new()];
        machines.extend(p.board.remotes.iter().cloned());
        self.board_change(
            |c| match (sec, f.as_str()) {
                (Sec::Jtag, "machine") => c.jtag[idx].host = next_of(&machines, &c.jtag[idx].host),
                (_, "machine") => c.serial[idx].host = next_of(&machines, &c.serial[idx].host),
                (Sec::Jtag, "memory") => c.jtag[idx].memory = if c.jtag[idx].flash() { "sram".into() } else { "flash".into() },
                (Sec::Serial, "addon") => c.serial[idx].addon = next_of(&addons, &c.serial[idx].addon),
                (_, f) => crate::addon::cycle(c, sec == Sec::Jtag, idx, f),
            },
            None,
        );
    }

    fn board_set_field(&mut self, sec: Sec, idx: usize, f: &str, text: &str) {
        if f == "name" {
            let Some(p) = self.ws.project.as_ref() else { return };
            let old = if sec == Sec::Jtag { p.board.jtag[idx].name.clone() } else { p.board.serial[idx].name.clone() };
            if text.is_empty() || (text != old && (p.board.jtag.iter().any(|j| j.name == text) || p.board.serial.iter().any(|s| s.name == text))) {
                self.error(format!("{text:?}: empty, or another interface has that name"));
                return;
            }
        }
        if f == "port" {
            let Some(p) = self.ws.project.as_ref() else { return };
            let other = p.board.serial.get(idx).and_then(|s| p.board.serial_on(s.host(), text)).filter(|i| *i != idx).map(|i| p.board.serial[i].name.clone());
            if let Some(n) = other {
                return self.error(format!("{text}: {n} is this port already"));
            }
        }
        if f == "settings" {
            let bad: Vec<&str> = text.split(',').map(str::trim).filter(|x| !x.is_empty() && !x.contains('=')).collect();
            if !bad.is_empty() {
                self.error(format!("settings are key=value: {}", bad.join(", ")));
                return;
            }
        }
        let (f, t) = (f.to_string(), text.to_string());
        self.board_change(
            |c| {
                if sec == Sec::Jtag {
                    let old = c.jtag[idx].name.clone();
                    let j = &mut c.jtag[idx];
                    match f.as_str() {
                        "name" => j.name = t.clone(),
                        "board" => j.board = t.clone(),
                        "cable" => j.cable = t.clone(),
                        "frequency" => j.frequency = t.clone(),
                        "note" => j.note = t.clone(),
                        f => j.more.set(f, &t),
                    }
                    if f == "name" {
                        c.rename(&old, &t);
                    }
                } else {
                    let old = c.serial[idx].name.clone();
                    let s = &mut c.serial[idx];
                    match f.as_str() {
                        "name" => s.name = t.clone(),
                        "port" => s.port = t.clone(),
                        "baud" => s.baud = t.clone(),
                        "path" => s.path = t.clone(),
                        "settings" => s.settings = t.split(',').filter_map(|x| x.split_once('=')).map(|(k, v)| (k.trim().to_ascii_lowercase(), v.trim().to_string())).filter(|(k, _)| !k.is_empty()).collect(),
                        f => s.more.set(f, &t),
                    }
                    if f == "name" {
                        c.rename(&old, &t);
                    }
                }
            },
            None,
        );
    }

    /// Something done with machine `i` of the list.
    fn board_machine(&mut self, i: usize, f: impl FnOnce(&dyn crate::addons::Machines, &mut App, &str)) {
        let Some(h) = self.ws.project.as_ref().and_then(|p| p.board.remotes.get(i).cloned()) else { return };
        match crate::addons::reach(&h) {
            Ok(m) => f(m, self, &h),
            Err(e) => self.error(e),
        }
    }

    fn board_type_machine(&mut self) {
        if let Some(v) = self.board_view.as_mut() {
            v.input = Some(Input { label: "ssh destination (a ~/.ssh/config host, user@host, ssh://user@host:port)".into(), text: Default::default(), target: Target::Machine });
        }
    }

    fn board_add_machine(&mut self, host: &str) {
        if host.is_empty() || host.starts_with('-') || host.contains(char::is_whitespace) {
            return self.error(format!("{host:?}: not an ssh destination"));
        }
        let Some(b) = self.ws.project.as_ref().map(|p| &p.board) else { return };
        let i = b.remotes.iter().position(|r| r == host).unwrap_or(b.remotes.len());
        self.board_change(
            |c| {
                if i == c.remotes.len() {
                    c.remotes.push(host.to_string());
                }
            },
            Some(Row::Remote(i)),
        );
        // what it offers, at once
        self.board_machine(i, |m, app, h| m.check(app, h));
    }

    /// `+ add`: look for them, in the background.
    fn board_scan(&mut self, sec: Sec) {
        let Some(p) = self.ws.project.as_ref() else { return };
        let board = p.board.clone();
        let mut places = vec![machine("")];
        places.extend(board.remotes.iter().cloned());
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || tx.send(scan(&board)));
        if let Some(v) = self.board_view.as_mut() {
            v.scan = Some(Scan { rx, sec });
            v.note = format!("looking for {} on {}…", if sec == Sec::Jtag { "cables" } else { "serial ports" }, places.join(", "));
        }
    }

    /// The scan is over: a picker of what it found, and the hand-made kinds.
    pub(crate) fn poll_board_scan(&mut self) -> bool {
        let Some(v) = self.board_view.as_mut() else { return false };
        if let Some(rx) = &v.probe {
            let (seen, gone) = crate::tasks::drain(rx);
            if gone || !seen.is_empty() {
                v.seen = seen.into_iter().next().or(v.seen.take());
                v.probe = None;
                return true;
            }
        }
        let Some(sc) = v.scan.as_ref() else { return false };
        let (found, gone) = crate::tasks::drain(&sc.rx);
        let found = match found.into_iter().next() {
            Some(f) => f,
            None if !gone => return true,
            // the hand-made kinds are still offered
            None => vec![(String::new(), Err("the scan ended without an answer (blox's log has why)".to_string()))],
        };
        let sec = sc.sec;
        v.scan = None;
        v.note.clear();
        // (the marks in the list too)
        v.seen = Some(found.clone());
        let mut items = Vec::new();
        let mut failed = Vec::new();
        let board = self.ws.project.as_ref().map(|p| p.board.clone()).unwrap_or_default();
        let set_up = |host: &str, port: &str| board.serial_on(host, port).map(|i| board.serial[i].name.clone());
        for (host, r) in &found {
            let m = machine(host);
            match r {
                Err(e) => failed.push(format!("{m}: {}", e.lines().next().unwrap_or(""))),
                Ok(list) => {
                    for f in list {
                        match (sec, f) {
                            (Sec::Jtag, Found::Jtag { id, product, ok }) => items.push(PickItem {
                                label: format!("{product} on {m}"),
                                detail: format!("FTDI {id} · -c {}{}", ftdi_cable(id), if *ok { "" } else { " · NO ACCESS (udev rule / group)" }),
                                tag: Some("CABLE"),
                                act: PickAct::Cmd(format!("board add jtag {host}|{id}|{product}")),
                            }),
                            (Sec::Serial, Found::Tty { dev, id, product, ok, serial }) => {
                                // the serial number tells apart cards with the same VID:PID
                                let sel = if serial.is_empty() { id.clone() } else { format!("{id}:{serial}") };
                                let here = set_up(host, &format!("usb:{sel}")).or_else(|| set_up(host, dev));
                                items.push(PickItem {
                                    label: format!("{product} on {m}"),
                                    detail: format!("{dev} · usb:{sel}{}{}", if *ok { "" } else { " · NO ACCESS (the dialout group?)" }, here.as_ref().map(|n| format!(" · already here as {n}")).unwrap_or_default()),
                                    tag: Some(if here.is_some() { "HERE" } else { "PORT" }),
                                    act: PickAct::Cmd(format!("board add serial {host}|{sel}|{product}")),
                                });
                            }
                            _ => {}
                        }
                    }
                    // by hand
                    if sec == Sec::Jtag {
                        items.push(PickItem { label: format!("a board openFPGALoader knows, on {m}"), detail: "-b ecp5_evn (e: the board's name)".into(), tag: Some("BY HAND"), act: PickAct::Cmd(format!("board add jtag {host}||")) });
                    } else {
                        items.push(PickItem { label: format!("a port by hand, on {m}"), detail: "e: its /dev path or usb:VID:PID[:SERIAL]".into(), tag: Some("BY HAND"), act: PickAct::Cmd(format!("board add serial {host}||")) });
                    }
                }
            }
        }
        items.extend(crate::addon::board_offers(sec == Sec::Jtag));
        self.open_picker(if sec == Sec::Jtag { "add a JTAG interface" } else { "add a serial interface" }, items);
        if !failed.is_empty() {
            self.error(format!("not scanned: {}", failed.join(" · ")));
        }
        true
    }

    /// `:board add jtag <host>|<VID:PID>|<product>` (from the scan's picker).
    pub(crate) fn board_add(&mut self, what: &str) {
        let Some(p) = self.ws.project.as_ref() else { return };
        let (kind, rest) = what.split_once(' ').unwrap_or((what, ""));
        let f: Vec<&str> = rest.splitn(3, '|').collect();
        let (host, id, product) = (f.first().copied().unwrap_or(""), f.get(1).copied().unwrap_or(""), f.get(2).copied().unwrap_or(""));
        let m = machine(host);
        match kind {
            "jtag" => {
                let mut j = crate::addon::jtag_of(rest).unwrap_or_else(|| {
                    let mut j = if id.is_empty() {
                        Jtag { name: format!("ecp5_evn on {m}"), board: "ecp5_evn".into(), ..Default::default() }
                    } else {
                        Jtag { name: format!("{product} on {m}"), cable: ftdi_cable(id).into(), ..Default::default() }
                    };
                    j.host = host.to_string();
                    j.more.found(id);
                    j
                });
                j.name = p.board.free_name(&j.name);
                let n = j.name.clone();
                let idx = p.board.jtag.len();
                let first = p.board.jtag_in_use.is_empty();
                self.board_change(
                    |c| {
                        c.jtag.push(j);
                        if first {
                            c.jtag_in_use = n.clone();
                        }
                    },
                    Some(Row::Jtag(idx)),
                );
                if let Some(v) = self.board_view.as_mut() {
                    v.form = Some(Form { sec: Sec::Jtag, idx, field: 0 });
                }
                self.info(format!("{n} added{} · check the fields, t tests it", if first { " and in use" } else { " · Enter on it to use it" }));
            }
            "serial" => {
                // the same card twice is one card: the one that is there
                if let Some(i) = p.board.serial_on(host, &format!("usb:{id}")).filter(|_| !id.is_empty()) {
                    let n = p.board.serial[i].name.clone();
                    let at = self.board_rows().iter().position(|r| *r == Row::Serial(i));
                    if let (Some(v), Some(at)) = (self.board_view.as_mut(), at) {
                        v.sel = at;
                    }
                    return self.info(format!("this port is already here: {n} · e changes it"));
                }
                let addons = crate::board::installed(&p.root);
                // the addon whose name is in the product (Demo board → demo), or the only one
                let addon = addons.iter().find(|a| product.to_ascii_lowercase().contains(&a.to_ascii_lowercase())).or(if addons.len() == 1 { addons.first() } else { None }).cloned().unwrap_or_default();
                let mut s = Serial {
                    name: if product.is_empty() { format!("serial on {m}") } else { format!("{product} on {m}") },
                    port: if id.is_empty() { String::new() } else { format!("usb:{id}") },
                    addon,
                    ..Default::default()
                };
                s.host = host.to_string();
                s.more.found(id);
                s.name = p.board.free_name(&s.name);
                let n = s.name.clone();
                let idx = p.board.serial.len();
                let first = p.board.serial_in_use.is_empty();
                self.board_change(
                    |c| {
                        c.serial.push(s);
                        if first {
                            c.serial_in_use = n.clone();
                        }
                    },
                    Some(Row::Serial(idx)),
                );
                if let Some(v) = self.board_view.as_mut() {
                    v.form = Some(Form { sec: Sec::Serial, idx, field: 0 });
                }
                self.info(format!("{n} added{} · check the addon and the port, t tests it", if first { " and in use" } else { " · Enter on it to use it" }));
            }
            _ => self.error(format!("board add {what}: jtag or serial")),
        }
    }

    /// `t` on a JTAG interface: openFPGALoader --detect through it.
    fn board_test_jtag(&mut self, i: usize) {
        if let Some(n) = self.ws.project.as_ref().map(|p| p.board.jtag[i].name.clone()) {
            self.detect(&n);
        }
    }

    /// `t` on a serial interface: its addon's `detect` (or `status`).
    fn board_test_serial(&mut self, i: usize) {
        let Some(p) = self.ws.project.clone() else { return };
        let sr = p.board.serial[i].clone();
        let r = crate::board::find_for(&p.root, &sr).and_then(|exe| crate::board::describe(&exe));
        let a = match r {
            Ok(a) => a,
            Err(e) => {
                self.error(e);
                return;
            }
        };
        let Some(action) = ["detect", "status"].into_iter().find(|x| a.action(x).is_some()) else {
            self.error(format!("{} has no detect or status action to test with", a.name));
            return;
        };
        match self.board_spec_for(&sr, &a.path, action, None) {
            Some(s) => self.start_task(s),
            None => self.error(format!("{}: no port set (e, port)", sr.name)),
        }
    }
}

/// What is plugged in, by machine.
fn scan(c: &BoardCfg) -> Seen {
    let there = |h: &String| (h.clone(), crate::addons::reach(h).and_then(|m| m.scan(h)));
    std::iter::once((String::new(), crate::scan::local())).chain(c.remotes.iter().map(there)).collect()
}

/// The section a row is in.
pub fn section_of(rows: &[Row], i: usize) -> Sec {
    let above = rows[..=i.min(rows.len().saturating_sub(1))].iter().rev().find(|r| r.is_header());
    if let Some(Row::Header(s)) = above { *s } else { Sec::Addon }
}

/// The value after `cur`, around; none: an empty one.
pub(crate) fn next_of(list: &[String], cur: &str) -> String {
    let at = list.iter().position(|x| x == cur).map_or(0, |i| (i + 1) % list.len());
    list.get(at).cloned().unwrap_or_default()
}

/// Whether a JTAG interface is plugged in, from what a probe found on its
/// machine: `Some(true)` plugged in and usable, `Some(false)` plugged in
/// without access (udev / group), `None` not there. `Err`: nothing to tell
/// (a programmer of its own, no way to look).
pub fn jtag_plugged(j: &Jtag, found: &[Found]) -> Result<Option<bool>, ()> {
    if j.more.programmer().is_some() {
        return Err(());
    }
    let want = j.more.usb_id();
    let hit = found.iter().find_map(|f| match f {
        Found::Jtag { id, ok, .. } if want.as_ref().is_none_or(|w| id.to_ascii_lowercase() == *w) => Some(*ok),
        _ => None,
    });
    Ok(hit)
}

/// The same for a serial interface: its port is a /dev path or
/// `usb:VID:PID[:SERIAL]`.
pub fn serial_plugged(s: &Serial, found: &[Found]) -> Result<Option<bool>, ()> {
    if s.port.trim().is_empty() {
        return Err(());
    }
    let hit = found.iter().find_map(|f| match f {
        Found::Tty { dev, id, ok, serial, .. } => {
            let m = match s.port.strip_prefix("usb:") {
                Some(u) => crate::scan::same_card(u, id, serial),
                None => *dev == s.port,
            };
            m.then_some(*ok)
        }
        _ => None,
    });
    Ok(hit)
}
