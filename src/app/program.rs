//! Programming the FPGA: the question before it, and the load.
//!
//! openFPGALoader checks the IDCODE, which tells one kind of FPGA from
//! another, not one card from another: a cable plugged into the wrong one of
//! two equal cards loads the design there. So first the user sees what goes
//! where. An addon that can read the card adds what it runs now, and looks
//! at it again after the load (addon.rs, `Look`).

use super::App;
use crate::board::jtag_note;
use crate::boardcfg::{machine, Jtag};
use crate::tasks::{fmt_dur, Kind, Prep, Spec};
use ratatui::crossterm::event::{KeyCode, KeyEvent};
use std::path::PathBuf;

/// A line of the question: what, the value, whether it is worth a warning.
pub type AskLine = (&'static str, String, bool);

/// What goes on when the question is answered with yes.
#[derive(Clone, Debug, PartialEq)]
pub enum Go {
    /// the bitstream there is, into the SRAM or the flash (true)
    Program(bool),
    /// `:build program`
    Build,
    /// a board addon's action that writes the bitstream, and its arguments
    Addon(String, Option<String>),
    /// a scan of the chain through this interface
    Detect(String),
    /// something of an addon of blox
    #[allow(dead_code)]
    Own(crate::addon::Go),
}

impl Go {
    /// It only looks at the chain: nothing is written.
    pub(crate) fn scan(&self) -> bool {
        match self {
            Go::Detect(_) => true,
            Go::Own(g) => g.scan(),
            _ => false,
        }
    }

    /// The JTAG interface loads the design.
    fn loads(&self) -> bool {
        match self {
            Go::Program(_) | Go::Build => true,
            Go::Own(g) => g.loads(),
            _ => false,
        }
    }
}

/// The question on screen (`y` `a` `n`).
pub struct Ask {
    pub title: String,
    pub lines: Vec<AskLine>,
    /// the JTAG interface it goes through (None: the card's own port)
    pub via: Option<String>,
    pub go: Go,
    /// what the card runs now, where that can be known
    pub look: crate::addon::Look,
    /// yes was the answer, while the card was still being read
    pub yes: bool,
}

impl App {
    // ------------------------------------------------------ the question

    /// The interface as the question shows it, and its connector.
    fn via_lines(&self, j: &Jtag) -> Vec<AskLine> {
        let how = j.more.programmer().map(str::to_string).unwrap_or_else(|| j.cable_args());
        let mut v = vec![("through", format!("{} · {} · {how}", j.name, machine(j.host())), false)];
        if let Some(n) = self.ws.project.as_ref().and_then(|p| jtag_note(p, j)) {
            v.push(("plug", n, true));
        }
        v
    }

    /// The bitstream there is, or that it is built first.
    pub(crate) fn design_line(&self, built: bool) -> AskLine {
        let name = self.ws.project.as_ref().map(|p| p.name.clone()).unwrap_or_default();
        if !built {
            return ("design", format!("{name}: built first, then loaded if there are no errors"), false);
        }
        let bit = self.bitstream();
        let age = bit.as_ref().and_then(|b| b.metadata().ok()?.modified().ok()?.elapsed().ok()).map(|d| d.as_secs_f64());
        let ago = match age {
            Some(s) if s >= 172_800.0 => format!(" · built {} days ago", (s / 86_400.0) as u64),
            Some(s) => format!(" · built {} ago", fmt_dur(s)),
            None => String::new(),
        };
        ("design", format!("{name} · {}{ago}", bit.and_then(|b| b.file_name().map(|n| n.to_string_lossy().to_string())).unwrap_or_default()), false)
    }

    /// Put the question; `via`: the JTAG interface. A yes that holds for the
    /// session (`a`) goes on at once.
    pub(crate) fn ask(&mut self, title: String, via: Option<&Jtag>, mut lines: Vec<AskLine>, go: Go) {
        if let Some(t) = self.tasks.running() {
            let n = t.name.clone();
            return self.error(format!("{n} is still running (:stop)"));
        }
        let look = if go.scan() { Default::default() } else { crate::addon::look(self) };
        if let Some(j) = via {
            lines.extend(self.via_lines(j));
        }
        let via = via.map(|j| j.name.clone());
        let known = self.program_ok.contains(via.as_deref().unwrap_or(""));
        self.ask = Some(Ask { title, lines, via, go, look, yes: known });
        self.poll_program();
    }

    /// A scan writes nothing, but where a wrong connector takes the card
    /// down the plug is asked about, once per interface and session.
    pub(crate) fn scan_allowed(&mut self, j: &Jtag, go: Go) -> bool {
        if j.more.programmer().is_some() || self.plug_ok.contains(&j.name) || self.ws.project.as_ref().and_then(|p| jtag_note(p, j)).is_none() {
            return true;
        }
        self.ask("is the JTAG cable on the FPGA's connector?".into(), Some(j), vec![], go);
        false
    }

    pub(crate) fn ask_key(&mut self, k: KeyEvent) {
        let Some(a) = self.ask.as_mut() else { return };
        match k.code {
            KeyCode::Char(c @ ('y' | 'Y' | 'a')) => {
                a.yes = true;
                let via = a.via.clone();
                if c == 'a' && !a.go.scan() {
                    self.program_ok.insert(via.clone().unwrap_or_default());
                }
                self.plug_ok.extend(via);
                self.poll_program();
            }
            KeyCode::Char('n' | 'N' | 'q') | KeyCode::Esc => {
                self.ask = None;
                self.info("nothing done");
            }
            _ => {}
        }
    }

    /// The question while the card is being read, and what is said of the
    /// card after a load. True: something changed.
    pub(crate) fn poll_program(&mut self) -> bool {
        let any = crate::addon::poll_card(self) || self.ask.is_some();
        // (the card has one port: a load through it waits for the read)
        if self.ask.as_ref().is_some_and(|a| a.yes && a.look.ready()) {
            let a = self.ask.take().expect("the question");
            self.go(a);
        }
        any
    }

    /// Yes.
    fn go(&mut self, a: Ask) {
        let look = a.go.loads().then_some(a.look);
        match a.go {
            Go::Program(flash) => {
                if let Some(s) = self.program_spec(Some(if flash { "flash" } else { "sram" })) {
                    self.start_task(s);
                }
            }
            Go::Build => self.build_and_program_now(),
            Go::Addon(action, args) => self.board_action_now(&action, args.as_deref()),
            Go::Detect(name) => self.detect(&name),
            Go::Own(g) => crate::addon::go(self, g),
        }
        crate::addon::loading(self, look);
    }

    // ------------------------------------------------------ the load

    /// `:program [flash|sram|detect]`: openFPGALoader through the JTAG
    /// interface in use.
    pub(crate) fn program(&mut self, arg: Option<&str>) {
        if arg == Some("setup") {
            return self.open_board_view();
        }
        if let Some(a) = arg.filter(|a| !matches!(*a, "flash" | "sram" | "detect")) {
            return self.error(format!("program {a}: sram | flash | detect | setup"));
        }
        if self.need_project().is_none() {
            return;
        }
        let Some(j) = self.jtag() else { return };
        if crate::addon::program(self, &j) {
            return;
        }
        if !self.can_ofl(&j) {
            return;
        }
        if arg == Some("detect") {
            return self.detect(&j.name);
        }
        if self.need_bitstream().is_none() {
            return;
        }
        let flash = match arg {
            Some("flash") => true,
            Some("sram") => false,
            _ => j.flash(),
        };
        let lines = vec![self.design_line(true), into_line(flash)];
        self.ask(if flash { "write the SPI flash?" } else { "program the FPGA?" }.into(), Some(&j), lines, Go::Program(flash));
    }

    /// `:program detect`, and `t` on a JTAG interface: what is on its chain.
    pub(crate) fn detect(&mut self, name: &str) {
        let Some(j) = self.ws.project.as_ref().and_then(|p| p.board.jtag.iter().find(|j| j.name == name)).cloned() else { return };
        if let Some(p) = j.more.programmer() {
            return self.info(format!("{p}: nothing to detect from blox"));
        }
        if !self.can_ofl(&j) || !self.scan_allowed(&j, Go::Detect(j.name.clone())) {
            return;
        }
        if let Some(s) = self.spec(&format!("detect · {}", j.name), Kind::Program, super::run::ofl_cmd(&j, &format!("{} --detect", j.cable_args()), None)) {
            self.start_task(s);
        }
    }

    /// The openFPGALoader task for the bitstream (which may not exist yet:
    /// `:build program` runs it after the build).
    pub(crate) fn program_spec(&self, arg: Option<&str>) -> Option<Spec> {
        let p = self.ws.project.clone()?;
        let j = p.board.jtag_in_use()?.clone();
        let cable = j.cable_args();
        let bit = p.bitstream.clone()?;
        let flash = match arg {
            Some("flash") => true,
            Some("sram") => false,
            _ => j.flash(),
        };
        let cmd = super::run::ofl_cmd(&j, &format!("{cable}{}", if flash { " -f" } else { "" }), Some(&bit));
        let what = if flash { "program flash" } else { "program" };
        let mut s = self.spec(&format!("{what} · {}", j.name), Kind::Program, cmd)?;
        let detect = super::run::ofl_cmd(&j, &format!("{cable} --detect"), None);
        s.before = Some(Prep::CheckIdcode { detect, cable, idcode: p.target.idcode.clone(), note: jtag_note(&p, &j) });
        Some(s)
    }

    /// The question of a build that ends in a load: now, not after minutes.
    pub(crate) fn ask_build_and_program(&mut self, go: Go) {
        let Some(j) = self.jtag() else { return };
        let lines = vec![self.design_line(false), into_line(j.flash())];
        self.ask("build, then program the FPGA?".into(), Some(&j), lines, go);
    }

    /// The question of a board addon's action that writes the bitstream.
    pub(crate) fn ask_addon_load(&mut self, action: &str, args: Option<&str>) {
        let Some(sr) = self.ws.project.as_ref().and_then(|p| p.board.serial_in_use()).cloned() else { return };
        let port = if sr.port.is_empty() { String::new() } else { format!(" · {}", sr.port) };
        let lines = vec![self.design_line(true), ("into", format!("{} · {}{port}", sr.name, machine(sr.host())), false)];
        self.ask(format!("{action} the card?"), None, lines, Go::Addon(action.into(), args.map(String::from)));
    }

    /// openFPGALoader can run for this interface.
    pub(crate) fn can_ofl(&mut self, j: &Jtag) -> bool {
        let r = if j.host.is_empty() {
            crate::tasks::which("openFPGALoader").map(|_| ()).ok_or_else(|| "openFPGALoader not found on this machine".to_string())
        } else {
            crate::addons::reach(&j.host).and_then(|m| m.reaches(&j.host)).map_err(|e| format!("{}: {e}", j.name))
        };
        if let Err(e) = &r {
            self.error(e.as_str());
        }
        r.is_ok()
    }

    /// The bitstream, or what is missing for there to be one.
    pub(crate) fn need_bitstream(&mut self) -> Option<PathBuf> {
        let p = self.need_project()?;
        match &p.bitstream {
            Some(b) if b.is_file() => return Some(b.clone()),
            Some(b) => self.error(format!("no bitstream yet ({}): :build first", p.rel_path(b))),
            None => self.error(format!("which file is the bitstream? {}: bitstream = \"build/top.bit\"", crate::project::FILE)),
        }
        None
    }

    /// `:build program`: build, and program the board if the build succeeded.
    pub(crate) fn build_and_program(&mut self) {
        let Some(j) = self.jtag() else { return };
        if let Some(p) = j.more.programmer() {
            return self.error(format!("build + program works with openFPGALoader, not with {p} (:board setup)"));
        }
        if self.ws.project.as_ref().is_some_and(|p| p.bitstream.is_none()) {
            self.need_bitstream();
            return;
        }
        if self.can_ofl(&j) {
            self.ask_build_and_program(Go::Build);
        }
    }

    fn build_and_program_now(&mut self) {
        if !self.save_for_task() {
            return;
        }
        let Some(mut b) = self.build_spec() else { return };
        let Some(p) = self.program_spec(None) else { return };
        b.name = format!("{} + program", b.name);
        // (the last step: a build may be a chain itself)
        let mut slot = &mut b.then;
        while let Some(next) = slot {
            slot = &mut next.then;
        }
        *slot = Some(Box::new(p));
        self.start_task(b);
    }
}

fn into_line(flash: bool) -> AskLine {
    ("into", if flash { "the SPI flash: kept at power-up" } else { "the FPGA's SRAM: until power-off" }.into(), false)
}
