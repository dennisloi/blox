//! A waveform, full screen: one row per signal, a cursor, zoom, jumps to the
//! next change.
//!
//! h l / ← →  cursor · H L  page · 0 $  ends · t  trigger · j k  signal ·
//! n N  next / previous change of the signal · + -  zoom ·
//! r  radix of the signal · R  radix of all · s  1-bit style (edges / filled) ·
//! q Esc  close (kept as it is: `:wave` opens it there again)
//! c  the sample clock drawn under the ruler · o Enter  open / close a bus
//! (one row per bit) · W  why it has this value (why.rs) · p  full paths of the signals (else the shortest
//! unique end) · w  save as .vcd
//! x X  measuring markers A / B · [ ]  go to them · f  the sample clock's
//! frequency (else from its name: clk125 → 125 MHz) · ^h ^l  a tenth of a page
//!
//! `:wave <file>` opens one; an addon that captures (addon.rs) shows its
//! samples here too, and has keys of its own.

use super::line::{LineEdit, LineKey};
use super::views::ViewId;
use super::App;
use crate::wave::{Val, WaveData};
use std::collections::HashMap;
use std::path::PathBuf;

/// How 1-bit signals are drawn.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum BitStyle {
    /// two rows, real edges: `──┘ └──` under `┌──┐`
    Edges,
    /// one row: high is a solid bar, low a thin line
    Filled,
}
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

pub struct WaveView {
    /// what is shown: `raw` with the open buses' bits under them
    pub data: WaveData,
    /// the capture as it came
    pub raw: WaveData,
    /// open buses (by name: kept when armed again)
    pub open: std::collections::HashSet<String>,
    /// per shown row: the bit of a bus it is (a row under an open bus)
    pub bit_of: Vec<Option<usize>>,
    /// `p`: full paths in the name column
    pub full: bool,
    pub cursor: usize,
    /// first sample on screen
    pub off: usize,
    /// > 0: characters per sample; < 0: samples per character
    pub zoom: i32,
    pub sel: usize,
    /// first signal row on screen
    pub top: usize,
    /// radix of every signal without its own
    pub radix: u32,
    /// `r`: the radix of one signal (by name: kept when armed again)
    pub radixes: HashMap<String, u32>,
    pub style: BitStyle,
    /// width of the trace area in the last frame (samples per page)
    pub cols: usize,
    pub rows: usize,
    /// blank rows between two traces (`g` toggles 1 / 0)
    pub gap: usize,
    /// `c`: a drawn sample clock under the ruler (one period per sample)
    pub clock: bool,
    /// what an addon shows with it
    pub addon: crate::addon::Panel,
    /// `x` / `X`: measuring markers A and B (samples)
    pub marks: [Option<usize>; 2],
    /// the sample clock's name, and its frequency (from the name or set with `f`)
    pub clk_name: Option<String>,
    pub clk_mhz: Option<f64>,
    /// the frequency was set by hand (`f`), not read from the name
    pub clk_set: bool,
    /// `/`: a value searched on a signal (n / N go through it)
    pub search: Option<WaveSearch>,
    /// `/` being typed
    pub sinput: Option<LineEdit>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct WaveSearch {
    /// the signal's name (its row may move when a bus is opened)
    pub sig: String,
    pub text: String,
    pub value: Val,
}

impl WaveView {
    pub fn new(data: WaveData) -> WaveView {
        let cursor = data.trigger_index().unwrap_or(0);
        let mut v = WaveView { data: WaveData::default(), raw: WaveData::default(), open: Default::default(), bit_of: vec![], full: false, cursor, off: 0, zoom: 2, sel: 0, top: 0, radix: 16, radixes: HashMap::new(), style: BitStyle::Edges, cols: 80, rows: 20, gap: 0, clock: false, addon: Default::default(), marks: [None, None], clk_name: None, clk_mhz: None, clk_set: false, search: None, sinput: None };
        v.set_data(data);
        v
    }

    /// A new capture (or the same with buses opened / closed).
    pub fn set_data(&mut self, raw: WaveData) {
        let mut signals = Vec::new();
        let mut bit_of = Vec::new();
        let mut traces = Vec::new();
        for ((name, width), t) in raw.signals.iter().zip(raw.traces.iter().map(Some).chain(std::iter::repeat(None))) {
            let t = t.cloned().unwrap_or_default();
            signals.push((name.clone(), *width));
            bit_of.push(None);
            traces.push(t.clone());
            if *width > 1 && self.open.contains(name) {
                for b in (0..(*width).min(128)).rev() {
                    signals.push((format!("{name}[{b}]"), 1));
                    bit_of.push(Some(b));
                    traces.push(std::sync::Arc::new(t.bit(b)));
                }
            }
        }
        // a bit of a state is a plain bit
        self.data = WaveData { signals, traces, samples: raw.samples.clone(), note: raw.note.clone(), source: raw.source.clone(), enums: raw.enums.clone(), fs: raw.fs };
        self.bit_of = bit_of;
        self.raw = raw;
    }

    /// `o`: open the bus on the selected row, or close the one it is in.
    pub fn toggle_bus(&mut self) {
        let Some(sel) = self.data.signals.get(self.sel).cloned() else { return };
        // a bit row: its bus is the row above the bits
        let bus = if self.bit_of.get(self.sel).copied().flatten().is_some() { (0..self.sel).rev().find(|&k| self.bit_of[k].is_none()) } else { Some(self.sel) };
        let Some(b) = bus else { return };
        let (name, width) = self.data.signals[b].clone();
        if width < 2 && sel.1 < 2 && self.bit_of[self.sel].is_none() {
            return;
        }
        if !self.open.remove(&name) {
            self.open.insert(name);
        }
        self.sel = b;
        let raw = std::mem::take(&mut self.raw);
        self.set_data(raw);
    }

    /// The name shown for row `i`: a bit as `[3]`, a bus with ▸ / ▾, the
    /// full path (`p`) or its shortest end that no other signal shares.
    pub fn label(&self, i: usize) -> String {
        if let Some(b) = self.bit_of.get(i).copied().flatten() {
            return format!("[{b}]");
        }
        let Some((name, width)) = self.data.signals.get(i) else { return String::new() };
        let mark = if *width > 1 { if self.open.contains(name) { "▾ " } else { "▸ " } } else { "" };
        if self.full {
            return format!("{mark}{name}");
        }
        // the ends of the path, shortest first: `s`, `inst/s`, `top/inst/s`
        // (in a simulation's a `.` is a record's)
        let dots = self.data.fs.is_none();
        let seps: Vec<usize> = name.char_indices().filter(|(_, c)| *c == '/' || (dots && *c == '.')).map(|(k, _)| k).collect();
        for &k in seps.iter().rev() {
            let end = &name[k + 1..];
            let shared = self.raw.signals.iter().any(|(n, _)| n != name && (n == end || n.ends_with(&format!("/{end}")) || n.ends_with(&format!(".{end}"))));
            if !shared {
                return format!("{mark}{end}");
            }
        }
        format!("{mark}{name}")
    }

    pub fn radix_of(&self, i: usize) -> u32 {
        self.data.signals.get(i).and_then(|(n, _)| self.radixes.get(n).copied()).unwrap_or(self.radix)
    }

    /// Screen rows of signal `i` (gap not counted).
    pub fn height(&self, i: usize) -> usize {
        let bit = self.data.signals.get(i).map(|s| s.1 == 1).unwrap_or(false);
        if bit && self.style == BitStyle::Edges {
            2
        } else {
            1
        }
    }

    /// Signals from `top` that fit in `rows` screen rows.
    pub fn fitting(&self, top: usize, rows: usize) -> usize {
        let mut used = 0;
        let mut k = 0;
        for i in top..self.data.signals.len() {
            let h = self.height(i) + if k > 0 { self.gap } else { 0 };
            if used + h > rows {
                break;
            }
            used += h;
            k += 1;
        }
        k.max(1)
    }

    pub fn per_char(&self) -> f64 {
        if self.zoom > 0 {
            1.0 / self.zoom as f64
        } else {
            (-self.zoom) as f64
        }
    }

    /// Samples visible in `cols` characters.
    pub fn span(&self) -> usize {
        ((self.cols as f64) * self.per_char()).floor().max(1.0) as usize
    }

    /// Keep the cursor on screen.
    pub fn follow(&mut self) {
        let n = self.data.samples.len();
        self.cursor = self.cursor.min(n.saturating_sub(1));
        let span = self.span();
        if self.cursor < self.off {
            self.off = self.cursor;
        }
        if self.cursor >= self.off + span {
            self.off = self.cursor + 1 - span;
        }
        self.sel = self.sel.min(self.data.signals.len().saturating_sub(1));
        if self.sel < self.top {
            self.top = self.sel;
        }
        if self.rows > 0 && self.sel >= self.top + self.rows {
            self.top = self.sel + 1 - self.rows;
        }
    }

    /// `text` as a value of signal `i`: a state's name, `0x..` `0b..` `0d..`,
    /// or digits in the signal's radix.
    pub fn parse_value(&self, i: usize, text: &str) -> Option<Val> {
        let (name, width) = self.data.signals.get(i)?;
        let t = text.trim();
        if let Some(l) = self.data.enums.get(name) {
            if let Some(k) = l.iter().position(|x| x.eq_ignore_ascii_case(t)) {
                return Some(Val::Bits(k as u128));
            }
        }
        let integer = |v: &Val| matches!(v, Val::Int(_));
        if self.data.traces.get(i).is_some_and(|t| t.iter().next().is_some_and(|(_, v)| integer(v))) {
            return t.parse().ok().map(Val::Int);
        }
        // a name or a number as the simulator wrote it
        if let Some(v) = self.data.traces.get(i).and_then(|x| x.iter().map(|(_, v)| v).find(|v| matches!(v, Val::Text(x) if x.eq_ignore_ascii_case(t)))) {
            return Some(v.clone());
        }
        // `U`, `XX`: all of them
        let mut undefined = t.chars().map(|c| c.to_ascii_uppercase());
        if let Some(c) = undefined.next().filter(|c| "UXZW-".contains(*c) && undefined.all(|d| d == *c)) {
            return Some(Val::Text(c.to_string().repeat(*width).into()));
        }
        let low = t.to_ascii_lowercase().replace('_', "");
        let (digits, radix) = if let Some(h) = low.strip_prefix("0x") {
            (h.to_string(), 16)
        } else if let Some(b) = low.strip_prefix("0b") {
            (b.to_string(), 2)
        } else if let Some(d) = low.strip_prefix("0d") {
            (d.to_string(), 10)
        } else if *width == 1 {
            (low.clone(), 2)
        } else {
            (low.clone(), self.radix_of(i))
        };
        u128::from_str_radix(&digits, radix).ok().map(Val::Bits)
    }

    /// Where the searched value starts on its signal: (row, first samples).
    pub fn search_hits(&self) -> Option<(usize, Vec<usize>)> {
        let s = self.search.as_ref()?;
        let i = self.data.signals.iter().position(|x| x.0 == s.sig)?;
        Some((i, self.data.traces[i].iter().filter(|(_, v)| **v == s.value).map(|(k, _)| k).collect()))
    }

    /// n / N with a search: the next / previous place it starts.
    fn jump_search(&mut self, fwd: bool) -> Option<String> {
        let (i, hits) = self.search_hits()?;
        let total = hits.len();
        let next = if fwd { hits.iter().copied().find(|&k| k > self.cursor) } else { hits.iter().rev().copied().find(|&k| k < self.cursor) };
        let text = self.search.as_ref().map(|s| s.text.clone()).unwrap_or_default();
        match next {
            Some(k) => {
                self.cursor = k;
                self.sel = i;
                let n = hits.iter().position(|&h| h == k).unwrap_or(0) + 1;
                Some(format!("/{text}: {n} of {total}"))
            }
            None if total == 0 => Some(format!("/{text}: not found")),
            None => Some(format!("/{text}: no more {} (of {total})", if fwd { "after" } else { "before" })),
        }
    }

    fn jump_change(&mut self, fwd: bool) {
        let Some(t) = self.data.traces.get(self.sel) else { return };
        let to = match fwd {
            true => t.next(self.cursor),
            // where the value before this one began
            false => t.since(self.cursor).and_then(|k| k.checked_sub(1)).map(|k| t.since(k).unwrap_or(k)),
        };
        self.cursor = to.unwrap_or(self.cursor);
    }
}

impl App {
    /// The closed waveform back on screen (zoom, cursor, radixes, open buses
    /// as they were).
    pub(crate) fn unkeep_wave(&mut self) {
        if self.wave.is_none() {
            self.wave = self.wave_kept.take();
        }
    }

    pub(crate) fn open_wave(&mut self, w: WaveData) {
        self.wave_kept = None;
        if w.samples.is_empty() {
            self.error("the waveform has no samples");
            return;
        }
        self.popup = None;
        self.wave = Some(WaveView::new(w));
        self.raise_view(ViewId::Wave);
        self.wave_clock();
        self.wave_types();
    }

    /// The sample clock, and its frequency: set with `f` / `:wave freq`,
    /// else read from its name (`clk125` → 125 MHz).
    pub(crate) fn wave_clock(&mut self) {
        let name = crate::addon::sample_clock(self);
        let set = self.wave_mhz;
        if let Some(w) = self.wave.as_mut() {
            w.clk_mhz = set.or_else(|| name.as_deref().and_then(crate::wave::mhz_from_name));
            w.clk_set = set.is_some();
            w.clk_name = name;
        }
    }

    /// An enumeration shows its literals, an integer its value in decimal
    /// (from the VHDL, by the signal's path).
    pub(crate) fn wave_types(&mut self) {
        use crate::values::{of, Values};
        let top = self.ws.top_or_guess().unwrap_or_default();
        let Some(w) = self.wave.as_ref() else { return };
        let (names, simulated): (Vec<String>, bool) = (w.raw.signals.iter().map(|s| s.0.clone()).collect(), w.raw.fs.is_some());
        let idx = self.ws.index();
        // of a simulation: from the testbench on; else a VCD may write `.`
        // for `/`
        let kind = |n: &str| match n.split_once('/').filter(|_| simulated) {
            Some((root, rest)) => of(idx, &root.to_ascii_lowercase(), rest),
            None => of(idx, &top, &n.replace('.', "/")),
        };
        let kinds: Vec<Option<Values>> = names.iter().map(|n| kind(n)).collect();
        // (GHDL has the literals in lower case)
        let spelled = |l: &Vec<String>| l.iter().map(|x| idx.spelling.get(x).unwrap_or(x).clone()).collect();
        let written: Vec<(String, Vec<String>)> = w.raw.enums.iter().map(|(n, l)| (n.clone(), spelled(l))).collect();
        let Some(w) = self.wave.as_mut() else { return };
        let mut raw = std::mem::take(&mut w.raw);
        raw.enums.extend(written);
        for (i, (n, k)) in names.into_iter().zip(kinds).enumerate() {
            match k {
                Some(Values::Names(l)) => {
                    // (a simulator that writes the names: their positions)
                    let position = |v: &Val| match v {
                        Val::Text(t) => l.iter().position(|x| x.eq_ignore_ascii_case(t)).map_or_else(|| v.clone(), |p| Val::Bits(p as u128)),
                        v => v.clone(),
                    };
                    if let Some(t) = raw.traces.get_mut(i).filter(|t| t.iter().any(|(_, v)| matches!(v, Val::Text(_)))) {
                        *t = std::sync::Arc::new(t.map(position));
                        raw.signals[i].1 = (usize::BITS - (l.len() - 1).leading_zeros()).max(2) as usize;
                    }
                    // (as the design writes them)
                    raw.enums.insert(n, l);
                }
                Some(Values::Integer) => {
                    w.radixes.entry(n).or_insert(10);
                }
                None => {}
            }
        }
        w.set_data(raw);
    }

    /// The measurement: A→B, or A (or B) → the cursor; samples, and the
    /// time when the clock is known.
    pub fn measure(w: &WaveView) -> Option<String> {
        let (from, to, what) = match w.marks {
            [Some(a), Some(b)] => (a, b, "A→B"),
            [Some(a), None] => (a, w.cursor, "A→cursor"),
            [None, Some(b)] => (b, w.cursor, "B→cursor"),
            [None, None] => return None,
        };
        let n = to as i64 - from as i64;
        if let (Some(fs), Some(a), Some(b)) = (w.data.fs, w.data.samples.get(from), w.data.samples.get(to)) {
            let ns = (b.t as f64 - a.t as f64) * fs as f64 / 1e6;
            return Some(format!("{what} {}{}", if ns > 0.0 { "+" } else { "" }, crate::wave::fmt_ns(ns)));
        }
        let samples = format!("{what} {n:+} sample{}", if n.abs() == 1 { "" } else { "s" });
        Some(match w.clk_mhz {
            Some(f) => {
                let t = crate::wave::fmt_time(n as f64, f);
                let t = if n > 0 { format!("+{t}") } else { t };
                let mhz = if f.fract() == 0.0 { format!("{f:.0}") } else { format!("{f}") };
                format!("{samples} = {t} @ {mhz} MHz{}", if w.clk_set { "" } else { " (from the name)" })
            }
            None => format!("{samples} (clock unknown: f sets it)"),
        })
    }

    /// `:wave [file.vcd | save [path] | freq <MHz>]`: open a waveform, or the
    /// one closed last, as it was.
    pub(crate) fn wave_command(&mut self, arg: Option<&str>) {
        let (what, rest) = arg.map_or(("", ""), |a| a.split_once(' ').unwrap_or((a, "")));
        let rest = Some(rest.trim()).filter(|r| !r.is_empty());
        match what {
            "save" | "save!" => self.save_wave(rest, what == "save!"),
            "freq" => self.wave_freq(rest),
            "" if self.wave.is_some() || self.wave_kept.is_some() => {
                self.popup = None;
                self.unkeep_wave();
                self.raise_view(ViewId::Wave);
            }
            "" => self.prompt_command("wave "),
            _ => {
                let mut f = PathBuf::from(arg.unwrap_or_default());
                if let (true, Some(p)) = (f.is_relative() && !f.exists(), &self.ws.project) {
                    f = p.root.join(f);
                }
                match crate::wave::read(&f) {
                    Ok(w) => self.open_wave(w),
                    Err(e) => self.error(e),
                }
            }
        }
    }

    /// `:wave freq <MHz | 8ns | auto>`: the sample clock's frequency.
    pub(crate) fn wave_freq(&mut self, freq: Option<&str>) {
        match freq {
            None | Some("auto" | "off") => {
                self.wave_mhz = None;
                self.wave_clock();
                let w = self.wave.as_ref().and_then(|w| w.clk_mhz);
                self.info(match w {
                    Some(f) => format!("sample clock: {f} MHz, from its name"),
                    None => "sample clock: unknown (the name says nothing): measurements in samples".to_string(),
                });
            }
            Some(t) => match crate::wave::parse_freq(t) {
                Some(f) => {
                    self.wave_mhz = Some(f);
                    self.wave_clock();
                    self.info(format!("sample clock: {f} MHz (:wave freq auto: from the name again)"));
                }
                None => self.error(format!("{t}: a frequency (125, 125MHz, 50k) or a period (8ns)")),
            },
        }
    }

    /// `:wave save [path]` (`w` in the waveform): the one shown, as a
    /// VCD. Without a path, the command line opens with one to edit.
    pub(crate) fn save_wave(&mut self, path: Option<&str>, overwrite: bool) {
        let Some(w) = self.wave.as_ref().filter(|w| !w.raw.samples.is_empty()) else {
            self.error("no waveform to save (:wave <file> opens one)");
            return;
        };
        let raw = w.raw.clone();
        let root = self.ws.project.as_ref().map(|p| p.root.clone()).unwrap_or_else(|| self.explorer.root.clone());
        let Some(path) = path else {
            let name = raw.source.as_ref().and_then(|s| s.file_name()).map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| "wave.vcd".into());
            let there = raw.source.as_ref().and_then(|s| s.parent()).map(|d| d.to_path_buf());
            let dir = crate::addon::save_dir(self, there.as_deref()).or(there).unwrap_or_else(|| root.clone());
            let shown = dir.strip_prefix(&root).map(|d| d.join(&name)).unwrap_or_else(|_| dir.join(&name));
            self.prompt_command(&format!("wave save {}", shown.display()));
            return;
        };
        let mut f = PathBuf::from(path);
        if let Some(rest) = path.strip_prefix("~/") {
            if let Some(h) = std::env::var_os("HOME") {
                f = PathBuf::from(h).join(rest);
            }
        }
        if f.is_relative() {
            f = root.join(f);
        }
        if f.is_dir() {
            f = f.join(raw.source.as_ref().and_then(|s| s.file_name()).map(|n| n.to_os_string()).unwrap_or_else(|| "wave.vcd".into()));
        }
        if f.extension().is_none() {
            f.set_extension("vcd");
        }
        let src = raw.source.clone().filter(|s| s.is_file());
        if src.as_ref().map(|s| crate::workspace::canon(s) == crate::workspace::canon(&f)).unwrap_or(false) {
            self.info(format!("already on disk: {}", f.display()));
            return;
        }
        if f.exists() && !overwrite {
            self.error(format!("{} exists (:wave save! {} replaces it)", f.display(), path));
            return;
        }
        if let Some(d) = f.parent() {
            if let Err(e) = std::fs::create_dir_all(d) {
                self.error(format!("{}: {e}", d.display()));
                return;
            }
        }
        // its own file: every bit, the names as they came (another format is
        // written anew)
        let r = match src.as_ref().filter(|s| s.extension() == f.extension()) {
            Some(s) => std::fs::copy(s, &f).map(|_| ()).map_err(|e| format!("{}: {e}", f.display())),
            None => crate::wave::write_vcd(&raw, &f),
        };
        match r {
            Ok(()) => self.info(format!("saved {} ({} samples)", f.display(), raw.samples.len())),
            Err(e) => self.error(e),
        }
    }

    /// Keys while the waveform is shown.
    pub(crate) fn wave_key(&mut self, k: KeyEvent) {
        // `/`: the value being typed
        if let Some(w) = self.wave.as_mut() {
            if let Some(mut text) = w.sinput.take() {
                match text.key(k) {
                    LineKey::Esc => {}
                    LineKey::Enter => {
                        let t = text.trim().to_string();
                        if t.is_empty() {
                            w.search = None;
                            self.info("search cleared · n/N: the next change again");
                            return;
                        }
                        let i = w.sel;
                        match w.parse_value(i, &t) {
                            Some(value) => {
                                let sig = w.data.signals[i].0.clone();
                                w.search = Some(WaveSearch { sig, text: t, value });
                                let msg = w.jump_search(true).unwrap_or_default();
                                w.follow();
                                self.info(format!("{msg} · n/N next / previous · / then Enter clears"));
                            }
                            None => {
                                let name = w.data.signals.get(i).map(|s| s.0.clone()).unwrap_or_default();
                                self.error(format!("{t}: not a value of {name} (0x.., 0b.., digits in its radix, a state's name)"));
                            }
                        }
                    }
                    _ => w.sinput = Some(text),
                }
                return;
            }
        }
        if crate::addon::wave_key(self, k) {
            return;
        }
        match k.code {
            // y: the selected signal's value at the cursor, as shown
            KeyCode::Char('y') => {
                let Some(w) = self.wave.as_ref() else { return };
                let i = w.sel;
                let value = w.data.value(i, w.cursor);
                let Some((name, width)) = w.data.signals.get(i).filter(|_| value.is_some()) else {
                    self.error("no value under the cursor");
                    return;
                };
                let radix = if *width == 1 { 2 } else { w.radix_of(i) };
                let text = value.map(|v| w.data.fmt(i, v, radix)).unwrap_or_default();
                let (name, cursor) = (name.clone(), w.cursor);
                let how = crate::clipboard::copy(&text);
                let base = match radix {
                    2 => "binary",
                    10 => "decimal",
                    _ => "hex",
                };
                let when = w.data.time(cursor).unwrap_or_else(|| format!("sample {cursor}"));
                self.info(format!("copied {name} = {text} ({base}, {when}) · {how}"));
                return;
            }
            KeyCode::Char('w') => return self.save_wave(None, false),
            // why is it this? in the code
            KeyCode::Char('W') => return self.why(),
            KeyCode::Char('f') => {
                let cur = self.wave.as_ref().and_then(|w| w.clk_mhz).map(|f| format!("{f}")).unwrap_or_default();
                self.prompt_command(&format!("wave freq {cur}"));
                return;
            }
            _ => {}
        }
        let Some(w) = self.wave.as_mut() else { return };
        let page = w.span().max(2) - 1;
        let n = w.data.samples.len();
        match k.code {
            // kept as it is: :wave opens it there again
            KeyCode::Char('q') | KeyCode::Esc => return self.close_view(ViewId::Wave),
            // no samples yet: nothing to move over
            _ if n == 0 => return,
            // ^h / ^l: a tenth of the screen (^h may come as Backspace)
            KeyCode::Char('h') if k.modifiers.contains(KeyModifiers::CONTROL) => w.cursor = w.cursor.saturating_sub((w.span() / 10).max(2)),
            KeyCode::Backspace => w.cursor = w.cursor.saturating_sub((w.span() / 10).max(2)),
            KeyCode::Char('l') if k.modifiers.contains(KeyModifiers::CONTROL) => w.cursor = (w.cursor + (w.span() / 10).max(2)).min(n - 1),
            // one column: a sample, or all the samples a column shows when zoomed out
            KeyCode::Char('h') | KeyCode::Left => w.cursor = w.cursor.saturating_sub(w.per_char().ceil().max(1.0) as usize),
            KeyCode::Char('l') | KeyCode::Right => w.cursor = (w.cursor + w.per_char().ceil().max(1.0) as usize).min(n - 1),
            KeyCode::Char('/') => w.sinput = Some(w.search.as_ref().filter(|s| w.data.signals.get(w.sel).map(|x| x.0 == s.sig).unwrap_or(false)).map(|s| s.text.clone()).unwrap_or_default().into()),
            KeyCode::Char('H') | KeyCode::PageUp => w.cursor = w.cursor.saturating_sub(page),
            KeyCode::Char('L') | KeyCode::PageDown => w.cursor = (w.cursor + page).min(n - 1),
            KeyCode::Char('0') | KeyCode::Home => w.cursor = 0,
            KeyCode::Char('$') | KeyCode::End => w.cursor = n - 1,
            KeyCode::Char('t') => {
                if let Some(t) = w.data.trigger_index() {
                    w.cursor = t;
                }
            }
            KeyCode::Char('j') | KeyCode::Down => w.sel += 1,
            KeyCode::Char('k') | KeyCode::Up => w.sel = w.sel.saturating_sub(1),
            KeyCode::Char('g') => w.gap = if w.gap == 0 { 1 } else { 0 },
            KeyCode::Char('c') => w.clock = !w.clock,
            KeyCode::Char('n') | KeyCode::Char('N') if w.search.is_some() => {
                if let Some(m) = w.jump_search(k.code == KeyCode::Char('n')) {
                    w.follow();
                    self.info(m);
                    return;
                }
            }
            KeyCode::Char('n') => w.jump_change(true),
            KeyCode::Char('N') => w.jump_change(false),
            KeyCode::Char('+') | KeyCode::Char('=') => {
                w.zoom = match w.zoom {
                    z if z < -2 => z / 2,
                    -2 => 1,
                    z if z > 0 => (z * 2).min(16),
                    _ => 1,
                };
                // keep the cursor where it was on screen: centre it
                w.off = w.cursor.saturating_sub(w.span() / 2);
            }
            KeyCode::Char('-') => {
                w.zoom = match w.zoom {
                    z if z > 1 => z / 2,
                    1 => -2,
                    z => (z * 2).max(-(w.data.samples.len() as i32 / 32).max(64)),
                };
                w.off = w.cursor.saturating_sub(w.span() / 2);
            }
            KeyCode::Char('r') => {
                if let Some((name, width)) = w.data.signals.get(w.sel).cloned() {
                    if width > 1 {
                        // back at the radix of all: no radix of its own
                        let r = next_radix(w.radix_of(w.sel));
                        if r == w.radix {
                            w.radixes.remove(&name);
                        } else {
                            w.radixes.insert(name, r);
                        }
                    }
                }
            }
            KeyCode::Char('R') => {
                w.radix = next_radix(w.radix);
                w.radixes.clear();
            }
            // measuring markers: again at the same sample removes it
            KeyCode::Char('x') => w.marks[0] = if w.marks[0] == Some(w.cursor) { None } else { Some(w.cursor) },
            KeyCode::Char('X') => w.marks[1] = if w.marks[1] == Some(w.cursor) { None } else { Some(w.cursor) },
            KeyCode::Char('[') => {
                if let Some(a) = w.marks[0] {
                    w.cursor = a.min(n - 1);
                }
            }
            KeyCode::Char(']') => {
                if let Some(b) = w.marks[1] {
                    w.cursor = b.min(n - 1);
                }
            }
            KeyCode::Char('o') | KeyCode::Enter => w.toggle_bus(),
            KeyCode::Char('p') => w.full = !w.full,
            KeyCode::Char('s') => {
                w.style = match w.style {
                    BitStyle::Edges => BitStyle::Filled,
                    BitStyle::Filled => BitStyle::Edges,
                }
            }
            _ => {}
        }
        w.follow();
    }
}

fn next_radix(r: u32) -> u32 {
    match r {
        16 => 10,
        10 => 2,
        _ => 16,
    }
}
