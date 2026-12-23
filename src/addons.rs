//! Addons next to each other: any number of them, each a small one that adds
//! something to blox, or to the vendor's addon it is built with.
//!
//! There are two kinds. *One* addon can take the place of src/addon.rs: a
//! vendor's tools, with their own kind of project, their views and reports.
//! The others are here: a type that implements [`Addon`], with only the
//! methods it needs, as `ADDON` in its `src/mod.rs`. build.rs puts them in
//! [`all`] in the order it is given them; the first that answers a question
//! has the last word.
//!
//! ```text
//! my-addon/src/mod.rs    pub static ADDON: Mine = Mine;
//!                        impl crate::addons::Addon for Mine { … }
//! my-addon/docs/src/     its pages (SUMMARY.md), shown by :doc with blox's
//! ```
//!
//! What one keeps while blox runs is in `App::addons` ([`States`]), what it
//! keeps in `.blox/board.toml` in the `rest` of boardcfg.rs. An addon that
//! can do something for another one says so with [`Addon::offers`].

use crate::app::leader::Binding;
use crate::app::picker::PickItem;
use crate::app::App;
use crate::project::Project;
use crate::scan::Found;
use crate::tasks::Spec;
use ratatui::style::Color;
use std::any::{Any, TypeId};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

// the modules, by the names build.rs is given, ADDONS, and WITH: the name,
// the folder and the commit of each addon, the vendor's too
include!(concat!(env!("OUT_DIR"), "/addons_mod.rs"));

pub fn all() -> impl Iterator<Item = &'static dyn Addon> {
    ADDONS.iter().copied()
}

/// The libraries of the vendor's addon, and those only the others have.
pub fn libraries() -> Vec<(String, Vec<PathBuf>)> {
    let mut out = crate::addon::vendor_libraries();
    for (name, files) in all().flat_map(|a| a.libraries()) {
        if !out.iter().any(|(n, _)| n.eq_ignore_ascii_case(&name)) {
            out.push((name, files));
        }
    }
    out
}

/// What an addon can do. Every method does nothing unless it is written.
#[allow(unused_variables)]
pub trait Addon: Sync {
    /// Before anything else: the arguments of the command line. Some: it was
    /// for the addon, blox ends with this exit status.
    fn start(&self, what: Option<&str>, rest: &[String]) -> Option<i32> {
        None
    }

    /// The project as blox and the vendor's addon have read it.
    fn load_project(&self, p: &mut Project) {}

    /// More of the project for `blox --project`, one line each.
    fn project_lines(&self, p: &Project) -> Vec<String> {
        vec![]
    }

    /// Libraries of its vendor's primitives for the analysis: name, files.
    /// (Of a name the vendor's addon has too, that one's are taken.)
    fn libraries(&self) -> Vec<(String, Vec<PathBuf>)> {
        vec![]
    }

    /// Leader keys, `:` commands and tables of the help screen: as in
    /// src/addon.rs.
    fn bindings(&self) -> &'static [Binding] {
        &[]
    }

    fn commands(&self) -> &'static [(&'static str, &'static str)] {
        &[]
    }

    fn help(&self) -> &'static [(&'static str, &'static [crate::ui::Key])] {
        &[]
    }

    /// A `:` command, before anything else looks at it. True: it was this
    /// addon's.
    fn command(&self, app: &mut App, name: &str, arg: Option<&str>) -> bool {
        false
    }

    /// The build. None: not this addon's; Some(None): it cannot be built,
    /// which was said.
    fn build_spec(&self, app: &mut App) -> Option<Option<Spec>> {
        None
    }

    /// The entries of `:tasks`.
    fn tasks(&self, app: &App, items: Vec<PickItem>) -> Vec<PickItem> {
        items
    }

    /// The reports of the last build, if there are any: for `:timing`,
    /// `:usage`, `:builds` and the slow paths on the rows (results.rs).
    fn reports(&self, app: &App) -> Option<crate::results::Source> {
        None
    }

    /// The document changed: its marks on the rows.
    fn refresh_marks(&self, app: &mut App) {}

    /// What is said at the end of the block with this id.
    fn marks(&self, app: &App, id: u64) -> Vec<(String, Color)> {
        vec![]
    }

    /// What to check about the plug on the project's board before its JTAG
    /// chain is scanned.
    fn jtag_note(&self, p: &Project) -> Option<String> {
        None
    }

    /// It reaches boards on other machines.
    fn machines(&self) -> Option<&dyn Machines> {
        None
    }

    /// Something for another addon, by the name that one asks for: a static
    /// of the type it says.
    fn offers(&self, what: &str) -> Option<&'static (dyn Any + Sync)> {
        None
    }
}

/// Cables and ports on other machines: `remotes` and the interfaces' `host`
/// in `.blox/board.toml`. blox shows them; an addon reaches them.
pub trait Machines: Sync {
    /// What is plugged in there.
    fn scan(&self, host: &str) -> Result<Vec<Found>, String>;

    /// Whether it can be tried at all (what is missing on this machine).
    fn reaches(&self, host: &str) -> Result<(), String>;

    /// The command that runs openFPGALoader there; `file`, a local one, last.
    fn ofl_cmd(&self, host: &str, args: &str, file: Option<&Path>) -> String;

    /// The command that runs `cmd` here with that serial port as its
    /// `BLOX_ADDON_PORT`.
    fn relay(&self, host: &str, port: &str, baud: &str, cmd: &str) -> String;

    /// `t` on it in the board view: does it have what is needed?
    fn check(&self, app: &mut App, host: &str);

    /// `D` on it.
    fn disconnect(&self, app: &mut App, host: &str);

    /// Run a program of blox's there, next to the cable, and wait for its
    /// answer. None: stopped before there was one.
    #[allow(dead_code)]
    fn run(&self, host: &str, job: There) -> Result<Option<String>, String>;
}

/// A program to run on another machine: `<program><version>-<arch>` from the
/// folders of bundled programs. It is started as `<it> capture <request>`,
/// reads `stop` and `manual` on its stdin, and prints lines: `S <status>`,
/// and one of `R <answer>`, `N` (stopped), `E <error>`.
#[allow(dead_code)]
pub struct There<'a> {
    pub program: &'a str,
    /// local files it needs
    pub files: &'a [&'a Path],
    /// the text of the request, from where those files are there
    pub request: &'a dyn Fn(&[String]) -> String,
    pub stop: Arc<AtomicBool>,
    pub manual: Arc<AtomicBool>,
    pub status: &'a dyn Fn(String),
}

/// The addon that reaches other machines.
pub fn machines() -> Option<&'static dyn Machines> {
    all().find_map(|a| a.machines())
}

/// The same for one of them, or why there is none.
pub fn reach(host: &str) -> Result<&'static dyn Machines, String> {
    machines().ok_or_else(|| format!("{host} is another machine, and this blox was built without the addon that reaches them"))
}

/// What the first addon that has it offers under this name.
#[allow(dead_code)]
pub fn offered<T: 'static>(what: &str) -> Option<&'static T> {
    all().find_map(|a| {
        let it: &'static dyn Any = a.offers(what)?;
        it.downcast_ref()
    })
}

/// What the addons keep while blox runs, each in a type of its own.
#[derive(Default)]
pub struct States(HashMap<TypeId, Box<dyn Any>>);

#[allow(dead_code)]
impl States {
    pub fn get<T: 'static>(&self) -> Option<&T> {
        self.0.get(&TypeId::of::<T>())?.downcast_ref()
    }

    pub fn of<T: Default + 'static>(&mut self) -> &mut T {
        self.0.entry(TypeId::of::<T>()).or_insert_with(|| Box::<T>::default()).downcast_mut().unwrap()
    }
}
