//! What an addon can add to blox. This is the built-in one: it adds nothing,
//! and says what each hook is for.
//!
//! blox knows VHDL, constraint files, git, openFPGALoader and the commands a
//! project names. A vendor's tools (their kind of project, the messages they
//! print, their debug cores, their boards) belong in an addon: a package of
//! its own that is built together with blox and takes the place of this
//! module.
//!
//! ```text
//! my-addon/Cargo.toml    [[bin]] name = "blox", path = "blox/src/main.rs"; its dependencies and blox's
//! my-addon/build.rs      #[path = "blox/build.rs"] mod blox;
//!                        fn main() { blox::build(<my-addon>/blox, &[<my-addon>]) }
//! my-addon/blox/         this repository
//! my-addon/src/mod.rs    every item of this file, doing what it should
//! my-addon/docs/src/     its pages (SUMMARY.md), shown by :doc with blox's
//! ```
//!
//! It is part of the crate: `crate::app::App` and the rest are open to it.
//! Copy this file to start one; an item that is missing does not compile.
//!
//! (A *board addon* is something else: a program that drives one board,
//! board.rs.)

use crate::app::boardview::{BoardView, Row, Sec, Seen};
use crate::app::leader::Binding;
use crate::app::line::LineEdit;
use crate::app::picker::PickItem;
use crate::app::program::AskLine;
use crate::app::waveview::WaveView;
use crate::app::App;
use crate::boardcfg::BoardCfg;
use crate::device::Package;
use crate::tasks::{Message, Spec};
use crate::ui::Lb;
use ratatui::crossterm::event::KeyEvent;
use ratatui::layout::Rect;
use ratatui::style::Color;
use ratatui::Frame;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

/// What it keeps while blox runs: `App::addon`.
#[derive(Default)]
pub struct State;

/// Before anything else: the arguments of the command line. Some: it was for
/// the addon, blox ends with this exit status.
pub fn start(_what: Option<&str>, _rest: &[String]) -> Option<i32> {
    None
}

/// blox ends.
pub fn end() {}

// ------------------------------------------------------------ the project

/// What it knows of a project: `Project::addon`.
#[derive(Clone, Debug, Default)]
pub struct Project;

/// The folder of its kind of project, in `dirs` (a folder and all those above
/// it). Asked before blox looks for its own.
pub fn find_root(_dirs: &[&Path]) -> Option<PathBuf> {
    None
}

/// The project as blox has read it (`.blox/`, vhdl_ls.toml): the rest, from
/// its own files.
pub fn load_project(_p: &mut crate::project::Project) {}

/// More of the project for `blox --project`, one line each.
pub fn project_lines(_p: &crate::project::Project) -> Vec<String> {
    vec![]
}

/// A file (its name, lower case) the project is read from: read again when
/// it is saved.
pub fn is_project_file(_name: &str) -> bool {
    false
}

/// The entries of `:project`.
pub fn project_items(_p: &crate::project::Project, items: Vec<PickItem>) -> Vec<PickItem> {
    items
}

// ------------------------------------------------------------- the device

/// The pins of a package, for the constraint checks and suggestions.
pub fn package(_device: &str, _package: &str) -> Option<Package> {
    None
}

/// Third party libraries for the analysis: name, files.
pub fn vendor_libraries() -> Vec<(String, Vec<PathBuf>)> {
    Vec::new()
}

// ---------------------------------------------------- keys, commands, help

/// Leader keys. One blox has too takes its place, a new one goes after those
/// of its group.
pub const BINDINGS: &[Binding] = &[];

/// `:` commands, for the lists. One blox has too takes its place.
pub const COMMANDS: &[(&str, &str)] = &[];

/// The help screen's tables: title, keys.
pub const HELP: &[(&str, &[crate::ui::Key])] = &[];

/// A `:` command, before blox looks at it. True: it was the addon's.
pub fn command(_app: &mut App, _name: &str, _arg: Option<&str>) -> bool {
    false
}

// ------------------------------------------------------------------- tasks

/// Something done before a task's command runs.
#[derive(Clone, Debug)]
pub enum Prep {}

pub fn run_prep(p: &Prep) -> Result<(), String> {
    match *p {}
}

/// The message in a line (number `at`) of a task's output.
pub fn parse_line(_line: &str, _at: usize) -> Option<Message> {
    None
}

/// What a line of the output adds to the task's summary.
pub fn summarize(_line: &str, _summary: &mut String) {}

/// The build. None: the project's `build` command; Some(None): it cannot be
/// built, which was said.
pub fn build_spec(_app: &mut App) -> Option<Option<Spec>> {
    None
}

/// The entries of `:tasks`.
pub fn tasks(_app: &App, items: Vec<PickItem>) -> Vec<PickItem> {
    items
}

/// Tasks ended: before blox says so (their messages can still be added to).
pub fn tasks_done(_app: &mut App, _ids: &[usize]) {}

/// Task `id` ended, the last of its chain.
pub fn task_ended(_app: &mut App, _id: usize, _ok: bool) {}

/// Now and then: what came in from its threads. True: draw again.
pub fn poll(_app: &mut App) -> bool {
    false
}

// ----------------------------------------------------------------- editing

/// The document changed: its marks on the rows.
pub fn refresh_marks(_app: &mut App) {}

/// What is said at the end of the block with this id.
pub fn marks(_state: &State, _id: u64) -> Vec<(String, Color)> {
    Vec::new()
}

/// What the status line says besides.
pub fn draw_status(_line: &mut Lb, _app: &App) {}

// ------------------------------------------------------------------- views

/// Its full screen views, `ViewId::Addon`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum View {}

pub const VIEWS: &[View] = &[];

impl View {
    /// The name its drawing puts its keys under in `App::hints` (`?`).
    pub fn hints(self) -> &'static str {
        match self {}
    }

    /// Letters that do something with Ctrl.
    pub fn ctrl_keys(self) -> &'static str {
        match self {}
    }
}

/// Its page in the book (`F1`).
pub fn view_page(_app: &App, v: View) -> &'static str {
    match v {}
}

pub fn view_open(_app: &App, v: View) -> bool {
    match v {}
}

pub fn close_view(_app: &mut App, v: View) {
    match v {}
}

/// The line typed in it, if one is.
pub fn view_line(_app: &mut App, v: View) -> Option<&mut LineEdit> {
    match v {}
}

/// Every key is its own: a line is typed in it.
pub fn view_typing(_app: &App, v: View) -> bool {
    match v {}
}

/// Text was pasted into its line.
pub fn view_typed(_app: &mut App, v: View) {
    match v {}
}

/// A paste it takes itself. False: into its line.
pub fn view_paste(_app: &mut App, v: View, _text: &str) -> bool {
    match v {}
}

pub fn view_key(_app: &mut App, v: View, _k: KeyEvent) {
    match v {}
}

pub fn draw_view(_f: &mut Frame, _app: &mut App, v: View, _area: Rect) {
    match v {}
}

// --------------------------------------------------------------- the board

/// What it adds to `.blox/board.toml`. Without an addon: keys blox does not
/// know, kept as they are.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Keys(BTreeMap<String, toml::Value>);

/// Next to the interfaces ...
pub type Board = Keys;
/// ... in a JTAG interface ...
pub type Jtag = Keys;
/// ... and in a serial one.
pub type Serial = Keys;

impl Keys {
    /// The board's: the other machines interfaces can be on.
    pub fn hosts(&self) -> Vec<String> {
        Vec::new()
    }

    /// The board's: this is one of them, or this machine ("").
    pub fn knows(&self, _host: &str) -> bool {
        true
    }

    /// An interface's: the machine it is on ("": this one).
    pub fn host(&self) -> &str {
        ""
    }

    /// An interface's: the value of a field of the addon's.
    pub fn field(&self, _name: &str) -> String {
        String::new()
    }

    pub fn set(&mut self, _name: &str, _value: &str) {}

    /// An interface's: it was found by a scan, on this machine as this USB
    /// device (VID:PID).
    pub fn found(&mut self, _host: &str, _id: &str) {}

    /// A JTAG interface's: it programs with this, not with openFPGALoader.
    pub fn programmer(&self) -> Option<&'static str> {
        None
    }

    /// A JTAG interface's: the VID:PID of its cable, when it says so.
    pub fn usb_id(&self) -> Option<String> {
        None
    }

    /// A JTAG interface's: the line that describes it.
    pub fn summary(&self, line: String) -> String {
        line
    }
}

/// The fields it adds to an interface: name, what it is.
pub const JTAG_FIELDS: &[(&str, &str)] = &[];
pub const SERIAL_FIELDS: &[(&str, &str)] = &[];

/// Enter on one of its fields takes the next value ...
pub fn cycles(_field: &str) -> bool {
    false
}

/// ... of interface `i`.
pub fn cycle(_c: &mut BoardCfg, _jtag: bool, _i: usize, _field: &str) {}

/// Its rows in the board view.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum BoardRow {}

/// A line typed in the board view for it.
#[derive(Clone, Debug, PartialEq)]
pub enum BoardInput {}

impl BoardRow {
    /// The title of a section: not selected.
    pub fn is_header(self) -> bool {
        match self {}
    }
}

/// The rows above blox's and below them.
pub fn board_rows(_p: &crate::project::Project) -> (Vec<BoardRow>, Vec<BoardRow>) {
    (Vec::new(), Vec::new())
}

/// A key in the board view, before blox looks at it.
pub fn board_key(_app: &mut App, _row: Row, _section: Sec, _k: KeyEvent) -> bool {
    false
}

/// The keys it adds there.
pub const BOARD_KEYS: &str = "";

pub fn board_typed(_app: &mut App, t: BoardInput, _text: &str) {
    match t {}
}

pub fn draw_board_row(_line: &mut Lb, r: &BoardRow, _p: &crate::project::Project, _v: &BoardView) {
    match *r {}
}

/// What is plugged in, by machine ("": this one).
pub fn scan(_c: &BoardCfg) -> Seen {
    vec![(String::new(), crate::scan::local())]
}

/// More to choose from when an interface is added; Enter on `board add jtag
/// <what>` adds [`jtag_of`] `what`.
pub fn board_offers(_jtag: bool) -> Vec<PickItem> {
    Vec::new()
}

pub fn jtag_of(_what: &str) -> Option<crate::boardcfg::Jtag> {
    None
}

/// What to check about the plug on the project's board before its JTAG chain
/// is scanned.
pub fn jtag_note(_p: &crate::project::Project) -> Option<String> {
    None
}

/// The command that runs openFPGALoader for an interface that is not on this
/// machine.
pub fn ofl_cmd(_j: &crate::boardcfg::Jtag, _args: &str, _file: Option<&Path>) -> Option<String> {
    None
}

/// Whether that can work. None: it is on this machine.
pub fn reaches(_j: &crate::boardcfg::Jtag) -> Option<Result<(), String>> {
    None
}

/// The command of a board addon's action through this serial interface. None:
/// it cannot be reached.
pub fn relay(_s: &crate::boardcfg::Serial, cmd: String) -> Option<String> {
    Some(cmd)
}

// ------------------------------------------------------------- programming

/// Something of its own that goes on after the question before a load.
#[derive(Clone, Debug, PartialEq)]
pub enum Go {}

impl Go {
    /// It only looks at the JTAG chain.
    pub fn scan(&self) -> bool {
        match *self {}
    }

    /// It loads the design through the JTAG interface.
    pub fn loads(&self) -> bool {
        match *self {}
    }
}

/// The answer was yes.
pub fn go(_app: &mut App, g: Go) {
    match g {}
}

/// `:program` through an interface with a programmer of its own. True: done.
pub fn program(_app: &mut App, _j: &crate::boardcfg::Jtag) -> bool {
    false
}

/// What the card runs, looked up while the question is on screen.
#[derive(Default)]
pub struct Look;

impl Look {
    /// What the question says about it.
    pub fn lines(&self) -> Vec<AskLine> {
        Vec::new()
    }

    /// It is known, or never will be: a yes can go on.
    pub fn ready(&self) -> bool {
        true
    }
}

pub fn look(_app: &mut App) -> Look {
    Look
}

/// Answers about the card, before and after a load. True: draw again.
pub fn poll_card(_app: &mut App) -> bool {
    false
}

/// What was asked for has started; Some: it loads the card that was looked at.
pub fn loading(_app: &mut App, _card: Option<Look>) {}

// ---------------------------------------------------------------- waveforms

/// What it shows with a waveform: `WaveView::addon`.
#[derive(Default)]
pub struct Panel;

impl Panel {
    /// The line typed in it.
    pub fn line(&mut self) -> Option<&mut LineEdit> {
        None
    }

    pub fn typing(&self) -> bool {
        false
    }

    /// The name of its keys in `App::hints`, while it has them (Space too).
    pub fn hints(&self) -> Option<&'static str> {
        None
    }
}

/// The keys it adds to a waveform.
pub const WAVE_KEYS: &str = "";

/// The keys of its panel, into `App::hints`.
pub fn wave_hints(_hints: &mut HashMap<&'static str, String>) {}

/// A key in a waveform, before blox looks at it.
pub fn wave_key(_app: &mut App, _k: KeyEvent) -> bool {
    false
}

/// Its panel around the traces; what is left of the area.
pub fn draw_panel(_f: &mut Frame, _state: &State, _w: &WaveView, area: Rect) -> Rect {
    area
}

/// A capture is running: what it is doing.
pub fn capturing(_state: &State) -> Option<&str> {
    None
}

/// What a waveform without samples says while one is running, and the keys.
pub const WAITING: (&str, &str) = ("waiting for samples…", "");

/// The name of the clock the samples were taken with.
pub fn sample_clock(_app: &App) -> Option<String> {
    None
}

/// Where a waveform is saved, when not next to its file (in folder `at`).
pub fn save_dir(_app: &App, _at: Option<&Path>) -> Option<PathBuf> {
    None
}
