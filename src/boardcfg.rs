//! `.blox/board.toml`: how blox reaches the project's board, set up in the
//! board view (`:board setup`, `␣Bi`).
//!
//! - JTAG interfaces: programming with openFPGALoader
//! - serial interfaces: a port driven by a board addon (blox-board-<name>,
//!   see board.rs)
//!
//! One of each is in use (`jtag_in_use`, `serial_in_use`: a name); a new
//! project has none. An interface can be on another machine (`host`, one of
//! `remotes`), which an addon reaches (addons.rs). What a vendor's addon
//! (addon.rs) adds is kept next to the rest, and so is every key that this
//! blox does not know.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

pub const FILE: &str = ".blox/board.toml";

pub type Rest = BTreeMap<String, toml::Value>;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct BoardCfg {
    /// the JTAG interface in use (its name; empty: none)
    pub jtag_in_use: String,
    /// the serial interface in use (its name; empty: none)
    pub serial_in_use: String,
    /// the other machines interfaces can be on
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub remotes: Vec<String>,
    pub jtag: Vec<Jtag>,
    pub serial: Vec<Serial>,
    #[serde(flatten)]
    #[allow(dead_code)]
    pub more: crate::addon::Board,
    /// what is not known here, kept: an addon's, a newer blox's
    #[serde(flatten)]
    pub rest: Rest,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Jtag {
    pub name: String,
    /// openFPGALoader -b (a board it knows) ...
    pub board: String,
    /// ... or -c (a cable)
    pub cable: String,
    /// JTAG Hz (empty: openFPGALoader's default)
    pub frequency: String,
    /// sram (empty) | flash
    pub memory: String,
    /// what to check about the plug before a scan (shown, asked once a
    /// session): for a board with a look-alike connector
    #[serde(skip_serializing_if = "String::is_empty")]
    pub note: String,
    /// the machine the cable is on (empty: this one)
    #[serde(skip_serializing_if = "String::is_empty")]
    pub host: String,
    #[serde(flatten)]
    pub more: crate::addon::Jtag,
    #[serde(flatten)]
    pub rest: Rest,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Serial {
    pub name: String,
    /// a /dev path, or usb:VID:PID[:SERIAL] (looked up when used: follows a card
    /// that comes back as another ttyACM)
    pub port: String,
    /// empty: 115200
    pub baud: String,
    /// the board addon: blox-board-<addon>
    pub addon: String,
    /// its executable, when not found by name
    pub path: String,
    /// more settings for the addon (BLOX_ADDON_<KEY>)
    pub settings: BTreeMap<String, String>,
    /// the machine the port is on (empty: this one)
    #[serde(skip_serializing_if = "String::is_empty")]
    pub host: String,
    #[serde(flatten)]
    pub more: crate::addon::Serial,
    #[serde(flatten)]
    pub rest: Rest,
}

impl Jtag {
    /// The machine the cable is on (empty: this one).
    pub fn host(&self) -> &str {
        &self.host
    }

    /// openFPGALoader's cable options (`-b ecp5_evn`, `-c ft2232 --freq ...`).
    pub fn cable_args(&self) -> String {
        let mut a = Vec::new();
        if !self.board.is_empty() {
            a.push(format!("-b {}", self.board));
        } else if !self.cable.is_empty() {
            a.push(format!("-c {}", self.cable));
        } else {
            a.push("-b ecp5_evn".to_string());
        }
        if !self.frequency.is_empty() {
            a.push(format!("--freq {}", self.frequency));
        }
        a.join(" ")
    }

    pub fn flash(&self) -> bool {
        self.memory.eq_ignore_ascii_case("flash")
    }

    /// One line: how it programs.
    pub fn summary(&self) -> String {
        let s = format!("{} · {}", self.cable_args(), if self.flash() { "flash" } else { "sram" });
        self.more.summary(s)
    }
}

impl Serial {
    /// The machine the port is on (empty: this one).
    pub fn host(&self) -> &str {
        &self.host
    }

    pub fn baud(&self) -> String {
        if self.baud.trim().is_empty() {
            "115200".into()
        } else {
            self.baud.trim().to_string()
        }
    }

    pub fn summary(&self) -> String {
        let addon = if self.addon.is_empty() && self.path.is_empty() { "no addon".to_string() } else if self.addon.is_empty() { self.path.clone() } else { format!("addon {}", self.addon) };
        format!("{} · {} baud · {addon}", if self.port.is_empty() { "no port" } else { &self.port }, self.baud())
    }
}

/// "this machine" or the host.
pub fn machine(host: &str) -> String {
    if host.is_empty() {
        "this machine".into()
    } else {
        host.to_string()
    }
}

impl BoardCfg {
    pub fn jtag_in_use(&self) -> Option<&Jtag> {
        self.jtag.iter().find(|j| !self.jtag_in_use.is_empty() && j.name == self.jtag_in_use)
    }

    pub fn serial_in_use(&self) -> Option<&Serial> {
        self.serial.iter().find(|s| !self.serial_in_use.is_empty() && s.name == self.serial_in_use)
    }

    /// It is this machine (""), or one of the list.
    pub fn knows(&self, host: &str) -> bool {
        host.is_empty() || self.remotes.iter().any(|r| r == host)
    }

    /// How many interfaces are on a machine.
    pub fn users(&self, host: &str) -> usize {
        self.jtag.iter().filter(|j| j.host == host).count() + self.serial.iter().filter(|s| s.host == host).count()
    }

    /// The serial interface already set to this port of this machine.
    pub fn serial_on(&self, host: &str, port: &str) -> Option<usize> {
        let port = port.trim();
        self.serial.iter().position(|s| !port.is_empty() && s.host() == host && s.port.trim().eq_ignore_ascii_case(port))
    }

    /// `base`, or `base (2)`... : a name no interface has.
    pub fn free_name(&self, base: &str) -> String {
        let taken = |n: &str| self.jtag.iter().any(|j| j.name == n) || self.serial.iter().any(|s| s.name == n);
        if !taken(base) {
            return base.to_string();
        }
        (2..).map(|i| format!("{base} ({i})")).find(|n| !taken(n)).unwrap()
    }

    /// Renaming an interface keeps it in use.
    pub fn rename(&mut self, old: &str, new: &str) {
        if self.jtag_in_use == old {
            self.jtag_in_use = new.to_string();
        }
        if self.serial_in_use == old {
            self.serial_in_use = new.to_string();
        }
    }
}

pub fn path(root: &Path) -> PathBuf {
    root.join(FILE)
}

/// The project's board setup (default: nothing), and what is wrong with the file.
pub fn load(root: &Path) -> (BoardCfg, Option<String>) {
    let read = crate::vhdfile::if_there(&path(root)).and_then(|t| match t {
        Some(t) => toml::from_str(&t).map_err(|e| format!("{FILE}: {e}")),
        None => Ok(BoardCfg::default()),
    });
    match read {
        Ok(c) => (c, None),
        Err(e) => (BoardCfg::default(), Some(e)),
    }
}

/// Not over a file that cannot be read: what is in it would be lost.
pub fn save(root: &Path, c: &BoardCfg) -> Result<(), String> {
    let f = path(root);
    if let Some(e) = load(root).1 {
        return Err(format!("not written, put it right first: {e}"));
    }
    if let Some(d) = f.parent() {
        std::fs::create_dir_all(d).map_err(|e| format!("{}: {e}", d.display()))?;
    }
    let body = toml::to_string(c).map_err(|e| e.to_string())?;
    let text = format!("# blox: how this project reaches its board (:board setup)\n\n{body}");
    std::fs::write(&f, text).map_err(|e| format!("{}: {e}", f.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_and_choices() {
        let dir = crate::tests::temp().join(format!("blox-boardcfg-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(load(&dir).0, BoardCfg::default(), "a new project: nothing set");
        let mut c = BoardCfg::default();
        c.jtag.push(Jtag { name: "bench cable".into(), cable: "ft2232".into(), ..Default::default() });
        c.serial.push(Serial { name: "console".into(), port: "usb:1209:0001".into(), addon: "demo".into(), settings: [("firmware".to_string(), "/opt/demo".to_string())].into(), ..Default::default() });
        c.jtag_in_use = "bench cable".into();
        save(&dir, &c).unwrap();
        let (back, err) = load(&dir);
        assert_eq!(err, None);
        assert_eq!(back, c);
        assert_eq!(back.jtag_in_use().unwrap().cable_args(), "-c ft2232");
        assert!(back.serial_in_use().is_none(), "the serial one is not in use");
        assert_eq!(back.free_name("console"), "console (2)");
        std::fs::write(path(&dir), "jtag = 3").unwrap();
        assert!(load(&dir).1.is_some());
    }

    /// Keys this blox does not know (an addon's, a newer version's) are still
    /// there after a change made here.
    #[test]
    fn unknown_keys_are_kept() {
        let dir = crate::tests::temp().join(format!("blox-boardkeys-{}", std::process::id()));
        std::fs::create_dir_all(dir.join(".blox")).unwrap();
        std::fs::write(path(&dir), "jtag_in_use = \"a\"\nplaces = [\"x\"]\n[[jtag]]\nname = \"a\"\nvia = \"x\"\n[[serial]]\nname = \"b\"\nvia = \"x\"\n[serial.settings]\nk = \"v\"\n").unwrap();
        let (mut c, err) = load(&dir);
        assert_eq!(err, None);
        c.jtag_in_use.clear();
        save(&dir, &c).unwrap();
        let text = std::fs::read_to_string(path(&dir)).unwrap();
        assert_eq!((text.matches("via = \"x\"").count(), text.contains("places = [\"x\"]"), text.contains("k = \"v\"")), (2, true, true), "{text}");
        assert_eq!(load(&dir).0, c);
    }
}
