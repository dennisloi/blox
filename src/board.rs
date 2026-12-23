//! Board addons: boards blox does not know, managed by an executable that
//! lives outside blox (any language), found when it is needed.
//!
//! An addon drives a serial interface of the board setup
//! (`.blox/board.toml`, boardcfg.rs: the port, the addon's name and
//! settings), next to the JTAG interface; its actions are in the
//! `␣Ba` / `:board` menu. blox looks for `blox-board-<name>` in, in order:
//! the interface's path, `<project>/.blox/addons`, `$BLOX_ADDONS`
//! (`:`-separated), `~/.config/blox/addons`, `$PATH`.
//!
//! The contract (see docs/src/board/addons.md):
//! - `blox-board-<name> describe` prints JSON:
//!   `{"name": "Demo board", "actions": [{"name": "program", "help": "...", "bitstream": true, "args": "[cmd]"}]}`
//!   (`"hidden": true`: an action blox runs itself, left out of the menu)
//! - `blox-board-<name> <action> [args...]` does it, in the project root, its
//!   output streamed into the log, exit status 0 for success. The environment
//!   carries `BLOX_PROJECT`, `BLOX_NAME`, `BLOX_BITSTREAM` (when built),
//!   `BLOX_DEVICE`, `BLOX_PACKAGE`, `BLOX_IDCODE`, `BLOX_ADDON_PORT` (a
//!   /dev path), `BLOX_ADDON_BAUD`, and every setting as `BLOX_ADDON_<KEY>`.

use crate::boardcfg::{Jtag, Serial};
use crate::project::Project;
use serde::Deserialize;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

pub const PREFIX: &str = "blox-board-";

#[derive(Clone, Debug, Deserialize)]
pub struct Action {
    pub name: String,
    #[serde(default)]
    pub help: String,
    /// needs the bitstream (blox refuses before a build)
    #[serde(default)]
    pub bitstream: bool,
    /// takes arguments: the picker opens the command line for them
    #[serde(default)]
    pub args: Option<String>,
    /// run by blox itself, not in the `␣Ba` menu
    #[serde(default)]
    pub hidden: bool,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Addon {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub actions: Vec<Action>,
    #[serde(skip)]
    pub path: PathBuf,
}

impl Addon {
    pub fn action(&self, name: &str) -> Option<&Action> {
        self.actions.iter().find(|a| a.name == name)
    }
}

fn executable(p: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        p.metadata().map(|m| m.is_file() && m.permissions().mode() & 0o111 != 0).unwrap_or(false)
    }
    #[cfg(not(unix))]
    {
        p.is_file()
    }
}

/// The directories searched for `blox-board-<tool>` (after `Addon`).
pub fn search_dirs(root: &Path) -> Vec<PathBuf> {
    let mut d = vec![root.join(".blox").join("addons")];
    if let Some(v) = std::env::var_os("BLOX_ADDONS") {
        d.extend(std::env::split_paths(&v));
    }
    let config = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")));
    if let Some(c) = config {
        d.push(c.join("blox").join("addons"));
    }
    if let Some(v) = std::env::var_os("PATH") {
        d.extend(std::env::split_paths(&v));
    }
    d
}

/// The executable of the addon of the serial interface in use.
pub fn find(p: &Project) -> Result<PathBuf, String> {
    let Some(sr) = p.board.serial_in_use() else {
        return Err("no serial interface in use: :board setup".into());
    };
    find_for(&p.root, sr)
}

pub fn find_for(root: &Path, sr: &Serial) -> Result<PathBuf, String> {
    if !sr.path.is_empty() {
        let f = if Path::new(&sr.path).is_absolute() { PathBuf::from(&sr.path) } else { root.join(&sr.path) };
        return if executable(&f) { Ok(f) } else { Err(format!("{}: addon path {}: not an executable file", sr.name, sr.path)) };
    }
    if sr.addon.is_empty() {
        return Err(format!("{}: no board addon set (:board setup, e on it)", sr.name));
    }
    let exe = format!("{PREFIX}{}", sr.addon);
    search_dirs(root).into_iter().map(|d| d.join(&exe)).find(|f| executable(f)).ok_or_else(|| {
        format!("addon {}: no {exe} in .blox/addons, $BLOX_ADDONS, ~/.config/blox/addons or $PATH (or set its path)", sr.addon)
    })
}

/// What to check about the plug before a scan of the JTAG chain, on a board
/// where the wrong connector takes it down: the interface's `note`, or what
/// an addon of blox knows. Shown before a scan, and after one that found
/// nothing.
pub fn jtag_note(p: &Project, j: &Jtag) -> Option<String> {
    Some(j.note.trim().to_string()).filter(|n| !n.is_empty()).or_else(|| crate::addons::all().find_map(|a| a.jtag_note(p)))
}

/// The addons found (names, blox-board-<name>), for the board view.
pub fn installed(root: &Path) -> Vec<String> {
    let mut v: Vec<String> = search_dirs(root)
        .into_iter()
        .filter_map(|d| std::fs::read_dir(d).ok())
        .flat_map(|rd| rd.flatten().map(|e| e.path()).collect::<Vec<_>>())
        .filter(|f| executable(f))
        .filter_map(|f| f.file_name().and_then(|n| n.to_string_lossy().strip_prefix(PREFIX).map(str::to_string)))
        .collect();
    v.sort();
    v.dedup();
    v
}

/// Run `<addon> describe` (a few seconds at most).
pub fn describe(path: &Path) -> Result<Addon, String> {
    let mut child = Command::new(path)
        .arg("describe")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("{}: {e}", path.display()))?;
    let t0 = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if t0.elapsed() > Duration::from_secs(5) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("{} describe: no answer in 5 s", path.display()));
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(20)),
            Err(e) => return Err(format!("{}: {e}", path.display())),
        }
    }
    let out = child.wait_with_output().map_err(|e| format!("{}: {e}", path.display()))?;
    log_debug!("addon", "{} describe: {} in {} ms", path.display(), out.status, t0.elapsed().as_millis());
    if !out.status.success() {
        return Err(format!("{} describe: {}", path.display(), String::from_utf8_lossy(&out.stderr).trim()));
    }
    let mut a: Addon = serde_json::from_slice(&out.stdout).map_err(|e| format!("{} describe: not the JSON blox expects: {e}", path.display()))?;
    a.path = path.to_path_buf();
    if a.name.is_empty() {
        a.name = path.file_name().map(|n| n.to_string_lossy().trim_start_matches(PREFIX).to_string()).unwrap_or_default();
    }
    Ok(a)
}

/// The environment an action runs with.
pub fn env(p: &Project, bitstream: Option<&Path>) -> Vec<(String, String)> {
    let mut e = vec![
        ("BLOX_PROJECT".to_string(), p.root.display().to_string()),
        ("BLOX_NAME".to_string(), p.name.clone()),
        ("BLOX_DEVICE".to_string(), p.target.device.clone()),
        ("BLOX_PACKAGE".to_string(), p.target.package.clone()),
        ("BLOX_IDCODE".to_string(), p.target.idcode.clone()),
    ];
    if let Some(b) = bitstream {
        e.push(("BLOX_BITSTREAM".to_string(), b.display().to_string()));
    }
    if let Some(sr) = p.board.serial_in_use() {
        let mut set: Vec<(String, String)> = sr.settings.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
        // its /dev path (usb:VID:PID looked up); one that is not on this
        // machine is set by the addon that relays it
        if sr.host().is_empty() && !sr.port.is_empty() {
            set.push(("port".into(), crate::scan::port(&sr.port).unwrap_or_else(|| sr.port.clone())));
            // who the card is: the tty above is its name now, and Linux gives
            // the names again (a card restarted may come back as another one,
            // and its old name be another card's): an addon follows the card by it
            if sr.port.starts_with("usb:") {
                set.push(("port_usb".into(), sr.port.clone()));
            }
        }
        set.push(("baud".into(), sr.baud()));
        set.push(("name".into(), sr.addon.clone()));
        for (k, v) in set {
            let key: String = k.chars().map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_uppercase() } else { '_' }).collect();
            e.push((format!("BLOX_ADDON_{key}"), v));
        }
    }
    e
}
