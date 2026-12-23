//! Work that is on the screen but in no file, kept for the case that blox
//! ends without being asked to: a crash, a closed terminal, a power cut.
//!
//! Autosave writes most changes to their files. Not a buffer without a name,
//! not over a version changed on disk, not a file that saving would change
//! more than was edited, and not while a line is being typed. So every
//! couple of seconds the text of each modified buffer goes to a file of its
//! own in `$BLOX_RECOVER`, else `~/.local/state/blox/recover/`, readable by
//! the user only. It goes away when the buffer is saved or closed, and when
//! blox quits. What is there from a blox that is not running any more is
//! offered at the next start (`:recover`).

use super::picker::{PickAct, PickItem};
use super::App;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const EVERY: Duration = Duration::from_secs(2);

/// A buffer's text, as kept.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Kept {
    /// its file (None: it had no name yet)
    pub file: Option<PathBuf>,
    /// lines, not blocks (`:text`)
    pub plain: bool,
    /// when (seconds since 1970)
    pub at: u64,
    /// the blox that wrote it, and when that one was started
    pub pid: u32,
    pub born: u64,
    pub text: String,
}

#[derive(Default)]
pub struct Recover {
    /// None: nothing is kept (the tests, or no home folder)
    pub dir: Option<PathBuf>,
    /// this session: its files' names start with it
    session: String,
    /// per buffer: the text last written (its hash), and where
    wrote: HashMap<usize, (u64, PathBuf)>,
    checked: Option<Instant>,
    /// the folder cannot be written: said once, in the log
    failed: bool,
}

impl Recover {
    pub fn at(dir: Option<PathBuf>) -> Recover {
        let at = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
        Recover { dir, session: format!("{}-{at:x}", std::process::id()), ..Default::default() }
    }
}

/// Where unsaved work is kept.
pub fn default_dir() -> Option<PathBuf> {
    if cfg!(test) {
        return None;
    }
    if let Some(d) = std::env::var_os("BLOX_RECOVER") {
        return Some(PathBuf::from(d)).filter(|d| !d.as_os_str().is_empty());
    }
    let state = std::env::var_os("XDG_STATE_HOME").map(PathBuf::from).filter(|d| d.is_absolute());
    let state = state.or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/state")))?;
    Some(state.join("blox/recover"))
}

/// When a process was started (clock ticks since boot): with its number, who
/// it is. None: there is no such process.
fn born(pid: u32) -> Option<u64> {
    let s = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    // the name, in ( ), may hold anything
    s.rsplit_once(')')?.1.split_whitespace().nth(19)?.parse().ok()
}

impl Kept {
    /// The blox that wrote it is still running (and is not this one).
    fn in_use(&self) -> bool {
        self.pid != std::process::id() && born(self.pid) == Some(self.born)
    }

    /// The same as its file on disk: nothing is lost without it.
    fn on_disk(&self) -> bool {
        self.file.as_ref().and_then(|f| crate::vhdfile::read(f).ok()).is_some_and(|(t, _)| t == self.text)
    }

    fn name(&self) -> String {
        self.file.as_ref().map(|f| f.display().to_string()).unwrap_or_else(|| "without a name".into())
    }
}

/// What earlier sessions left (newest first), each with its file.
pub fn left(dir: &Path) -> Vec<(PathBuf, Kept)> {
    let Ok(rd) = std::fs::read_dir(dir) else { return vec![] };
    let mut v: Vec<(PathBuf, Kept)> = rd
        .flatten()
        .map(|e| e.path())
        .filter(|f| f.extension().is_some_and(|x| x == "json"))
        .filter_map(|f| serde_json::from_str::<Kept>(&std::fs::read_to_string(&f).ok()?).ok().map(|k| (f, k)))
        .filter(|(_, k)| !k.in_use())
        .collect();
    v.sort_by_key(|(_, k)| std::cmp::Reverse(k.at));
    v
}

/// Whole or not at all, and for the user's eyes only.
fn write(f: &Path, k: &Kept) -> std::io::Result<()> {
    use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
    if let Some(d) = f.parent() {
        std::fs::DirBuilder::new().recursive(true).mode(0o700).create(d)?;
    }
    let tmp = f.with_extension("tmp");
    let mut o = std::fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(&tmp)?;
    o.write_all(serde_json::to_string(k)?.as_bytes())?;
    o.sync_all()?;
    std::fs::rename(&tmp, f)
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

impl App {
    /// What earlier sessions left: not this one's.
    fn left_by_others(&self) -> Vec<(PathBuf, Kept)> {
        let mine = |f: &Path| self.recover.wrote.values().any(|(_, w)| w == f);
        self.recover.dir.as_deref().map(left).unwrap_or_default().into_iter().filter(|(f, _)| !mine(f)).collect()
    }

    /// A buffer's text, and whether it is plain lines.
    fn buffer_text(&self, id: usize) -> Option<(&str, bool)> {
        if id == self.active {
            return Some((&self.compiled.text, self.doc.plain));
        }
        self.bufs.get(id)?.as_ref().map(|b| (b.compiled.text.as_str(), b.doc.plain))
    }

    /// The modified buffers into the folder, every couple of seconds.
    pub(crate) fn poll_recover(&mut self) {
        if self.recover.checked.is_some_and(|t| t.elapsed() < EVERY) {
            return;
        }
        self.keep_unsaved();
    }

    /// Now: how many buffers are kept.
    pub fn keep_unsaved(&mut self) -> usize {
        self.recover.checked = Some(Instant::now());
        let Some(dir) = self.recover.dir.clone() else { return 0 };
        let pid = std::process::id();
        let dirty: Vec<usize> = self.buffer_ids().into_iter().filter(|&b| self.buffer_dirty(b)).collect();
        for id in &dirty {
            let Some((text, plain)) = self.buffer_text(*id) else { continue };
            let mut h = std::hash::DefaultHasher::new();
            text.hash(&mut h);
            let h = h.finish();
            if self.recover.wrote.get(id).is_some_and(|(was, _)| *was == h) {
                continue;
            }
            let file = self.buffer_file(*id).map(|f| std::path::absolute(f).unwrap_or_else(|_| f.clone()));
            let k = Kept { file, plain, at: now(), pid, born: born(pid).unwrap_or(0), text: text.to_string() };
            let f = dir.join(format!("{}-{id}.json", self.recover.session));
            match write(&f, &k) {
                Ok(()) => {
                    self.recover.wrote.insert(*id, (h, f));
                }
                Err(e) => {
                    if !std::mem::replace(&mut self.recover.failed, true) {
                        log_warn!("recover", "unsaved work cannot be kept: {}: {e}", f.display());
                    }
                }
            }
        }
        // saved, closed, or dropped on purpose
        self.recover.wrote.retain(|id, (_, f)| {
            let keep = dirty.contains(id);
            if !keep {
                let _ = std::fs::remove_file(f);
            }
            keep
        });
        self.recover.wrote.len()
    }

    /// blox was asked to quit: what is not saved was dropped on purpose.
    pub fn forget_unsaved(&mut self) {
        for (_, (_, f)) in self.recover.wrote.drain() {
            let _ = std::fs::remove_file(f);
        }
    }

    /// At the start: the work of a blox that ended without being asked to.
    pub fn offer_recovered(&mut self) {
        for (f, k) in self.left_by_others() {
            if k.on_disk() {
                let _ = std::fs::remove_file(f);
            }
        }
        if !self.left_by_others().is_empty() {
            self.recover_command(None);
        }
    }

    /// `:recover`: the list; `:recover <file>`: that one into a buffer;
    /// `:recover drop`: all of it away.
    pub(crate) fn recover_command(&mut self, arg: Option<&str>) {
        if self.recover.dir.is_none() {
            return self.error("nothing is kept: no folder for it ($BLOX_RECOVER)");
        }
        let all = self.left_by_others();
        if all.is_empty() {
            return self.info("no unsaved work of an earlier blox");
        }
        match arg {
            None => {
                let mut items: Vec<PickItem> = all
                    .iter()
                    .map(|(f, k)| {
                        let first = k.text.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("");
                        // (the name first: a long path is cut off)
                        let file = k.file.as_ref().and_then(|f| Some((f.file_name()?.to_string_lossy().to_string(), f.parent()?.display().to_string())));
                        let (label, last) = file.unwrap_or_else(|| (k.name(), first.to_string()));
                        PickItem {
                            label,
                            detail: format!("{} ago · {} lines · {last}", crate::tasks::fmt_dur(now().saturating_sub(k.at) as f64), k.text.lines().count()),
                            tag: Some("UNSAVED"),
                            act: PickAct::Cmd(format!("recover {}", f.file_name().unwrap_or_default().to_string_lossy())),
                        }
                    })
                    .collect();
                items.push(PickItem { label: "throw all of it away".into(), detail: format!("{} buffer(s)", all.len()), tag: Some("DROP"), act: PickAct::Cmd("recover drop".into()) });
                self.open_picker("unsaved work of a blox that ended · Esc keeps it for later (:recover)", items);
            }
            Some("drop") => {
                for (f, _) in &all {
                    let _ = std::fs::remove_file(f);
                }
                self.info(format!("{} unsaved buffer(s) thrown away", all.len()));
            }
            Some(name) => match all.into_iter().find(|(f, _)| f.file_name().is_some_and(|n| n == name)) {
                Some((f, k)) => self.recover_one(&f, k),
                None => self.error(format!("{name}: not among the unsaved work (:recover lists it)")),
            },
        }
    }

    /// Into a buffer, over the file's version there: `u` shows that one. It
    /// is not written by itself: the file may have changed since.
    fn recover_one(&mut self, kept: &Path, k: Kept) {
        match &k.file {
            Some(f) => {
                self.open_file(&f.display().to_string());
                if self.file.as_ref().map(|x| crate::workspace::canon(x)) != Some(crate::workspace::canon(f)) {
                    return; // it cannot be read (said): the text stays where it is
                }
            }
            None => {
                self.new_buffer();
            }
        }
        if self.dirty {
            return self.error(format!("{} has other changes here: :w or :e! first, then :recover", k.name()));
        }
        self.key_checkpointed = false;
        self.checkpoint();
        let lang = k.file.as_deref().map(crate::lang::Lang::of_path).unwrap_or_default();
        let (doc, lossy) = super::files::doc_of(&k.text, lang, k.plain);
        self.doc = doc;
        self.lossy |= lossy.is_some();
        self.textmode = k.plain;
        self.leave_modes();
        self.changed();
        self.clamp();
        if let Some(f) = &k.file {
            self.disk.conflict.insert(crate::workspace::canon(f));
        }
        // kept as this session's before the old one goes
        self.keep_unsaved();
        if self.recover.wrote.contains_key(&self.active) {
            let _ = std::fs::remove_file(kept);
        }
        let n = self.left_by_others().len();
        let more = if n > 0 { format!(" · {n} more: :recover") } else { String::new() };
        self.info(match &k.file {
            Some(_) => format!("recovered, not written yet: :w! writes it · u shows the file's version, :e! goes back to it{more}"),
            None => format!("recovered: :w <name> saves it{more}"),
        });
    }
}
