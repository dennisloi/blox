//! Files changed on disk behind blox: each open file's modification time
//! and size as blox last read or wrote it, checked about once a second. An
//! unmodified buffer reloads by itself; a modified one is a conflict: blox
//! says so and never writes over the disk's version (autosave or `:w`) until
//! `:w!` (yours over it) or `:e!` (the disk's). A deleted one is said once:
//! its buffer stays, and only `:w` makes the file again.

use super::App;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

pub type Stamp = (SystemTime, u64);

pub fn stamp(p: &Path) -> Option<Stamp> {
    let m = std::fs::metadata(p).ok()?;
    Some((m.modified().ok()?, m.len()))
}

#[derive(Default)]
pub struct Disk {
    /// per file (canonical): how blox last saw it on disk
    pub seen: std::collections::HashMap<PathBuf, Stamp>,
    /// changed on disk while its buffer has changes of its own
    pub conflict: std::collections::HashSet<PathBuf>,
    /// deleted while open, and said so
    pub gone: std::collections::HashSet<PathBuf>,
    pub checked: Option<Instant>,
}

impl Disk {
    /// It was there and is not any more (`c`: canonical).
    pub fn deleted(&self, c: &Path) -> bool {
        self.seen.contains_key(c) && !c.exists()
    }
}

impl App {
    /// `p` as it is on disk now is what blox has (just read or written).
    pub(crate) fn note_disk(&mut self, p: &Path) {
        let c = crate::workspace::canon(p);
        self.disk.conflict.remove(&c);
        match stamp(&c) {
            Some(s) => {
                self.disk.seen.insert(c, s);
            }
            None => {
                self.disk.seen.remove(&c);
            }
        }
    }

    /// Open files blox itself just deleted (the explorer): nothing to tell.
    pub(crate) fn note_deleted(&mut self) {
        for id in self.buffer_ids() {
            let Some(f) = self.buffer_file(id).map(|f| crate::workspace::canon(f)) else { continue };
            if self.disk.deleted(&f) {
                self.disk.gone.insert(f);
            }
        }
    }

    /// Changed on disk since blox read or wrote it (or a conflict already).
    pub(crate) fn disk_changed(&self, p: &Path) -> bool {
        let c = crate::workspace::canon(p);
        if self.disk.conflict.contains(&c) {
            return true;
        }
        match (self.disk.seen.get(&c), stamp(&c)) {
            (Some(a), Some(b)) => *a != b,
            _ => false,
        }
    }

    /// The open files, against the disk (at most once a second). True if
    /// anything changed.
    pub(crate) fn poll_disk(&mut self) -> bool {
        if self.disk.checked.is_some_and(|t| t.elapsed() < Duration::from_secs(1)) {
            return false;
        }
        self.disk.checked = Some(Instant::now());
        let mut any = false;
        for id in self.buffer_ids() {
            let Some(f) = self.buffer_file(id).map(|f| crate::workspace::canon(f)) else { continue };
            let Some(now) = stamp(&f) else {
                if self.disk.deleted(&f) && self.disk.gone.insert(f.clone()) {
                    self.info(format!("{} was deleted on disk: its buffer stays, :w writes it again", f.display()));
                    any = true;
                }
                continue;
            };
            self.disk.gone.remove(&f);
            match self.disk.seen.get(&f) {
                None => {
                    self.disk.seen.insert(f, now);
                }
                Some(was) if *was != now => {
                    self.disk.seen.insert(f.clone(), now);
                    if self.disk.conflict.contains(&f) {
                        continue;
                    }
                    if self.buffer_dirty(id) {
                        self.disk.conflict.insert(f.clone());
                        self.error(format!("{} changed on disk, and here: not written over · :e! loads the disk's (yours dropped) · :w! writes yours over it", f.display()));
                    } else {
                        self.reload_open_file(&f);
                        self.info(format!("{} changed on disk: reloaded", f.display()));
                    }
                    any = true;
                }
                _ => {}
            }
        }
        any
    }
}
