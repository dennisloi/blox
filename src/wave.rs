//! Waveforms: what a simulation or a capture saw. Each signal has the places
//! where it changes, not a value for every moment: a long simulation fits.
//! [`vcd`] and [`ghw`] read the files simulators write.

use std::path::{Path, PathBuf};
use std::sync::Arc;

mod ghw;
mod vcd;

pub use vcd::{read_vcd, write_vcd};

/// A moment: a clock of a capture, or a time at which a simulation changed
/// something.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Sample {
    /// in sample clocks, or in units of [`WaveData::fs`]
    pub t: u64,
    /// segment (trigger) number
    pub seg: usize,
    pub trig: bool,
}

/// A sample with a value for each signal, for [`WaveData::push`].
#[derive(Clone, Debug, Default)]
#[allow(dead_code)] // (for the addons that capture)
pub struct Row {
    pub t: u64,
    pub seg: usize,
    pub trig: bool,
    /// one value per signal (wider signals are truncated to 128 bits)
    pub v: Vec<u128>,
}

/// What a signal is at one moment.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Val {
    /// every bit known; the position in an enumeration
    Bits(u128),
    Int(i64),
    /// as the simulator says it: `UU0X`, more than 128 bits, a state's name,
    /// a real number
    Text(Box<str>),
}

/// What std_logic has beside 0 and 1.
fn is_logic(c: char) -> bool {
    matches!(c, '0' | '1' | 'U' | 'X' | 'Z' | 'W' | 'L' | 'H' | '-')
}

impl Val {
    /// Of the bits as a simulator writes them, the first the leftmost.
    pub fn of_logic(text: &str) -> Val {
        let mut v = 0u128;
        for c in text.chars() {
            let bit = match c {
                '0' | 'L' | 'l' => 0,
                '1' | 'H' | 'h' => 1,
                _ => return Val::Text(text.to_ascii_uppercase().into()),
            };
            if v >> 127 != 0 {
                return Val::Text(text.into());
            }
            v = v << 1 | bit;
        }
        Val::Bits(v)
    }

    pub fn bits(&self) -> Option<u128> {
        match self {
            Val::Bits(v) => Some(*v),
            Val::Int(n) => u128::try_from(*n).ok(),
            Val::Text(_) => None,
        }
    }

    /// The bits, leftmost first, when it is made of them.
    pub fn logic(&self, width: usize) -> Option<String> {
        match self {
            Val::Bits(v) => Some(format!("{v:0width$b}")),
            Val::Text(t) if !t.is_empty() && t.chars().all(is_logic) => Some(t.to_string()),
            _ => None,
        }
    }

    /// In `radix` (2, 10, 16), of so many bits.
    pub fn show(&self, width: usize, radix: u32) -> String {
        let v = match self {
            Val::Text(t) => return if radix == 2 { t.to_string() } else { hex_of_logic(t).unwrap_or_else(|| t.to_string()) },
            Val::Int(n) if radix == 10 || *n < 0 => return n.to_string(),
            Val::Int(n) => *n as u128,
            Val::Bits(v) => *v,
        };
        match radix {
            2 => format!("{v:0w$b}", w = width.min(128)),
            10 => v.to_string(),
            _ => format!("{v:0d$x}", d = width.div_ceil(4).clamp(1, 32)),
        }
    }

    /// One of its bits (0 the rightmost).
    pub fn bit(&self, b: usize) -> Val {
        match self {
            Val::Bits(v) => Val::Bits(if b < 128 { v >> b & 1 } else { 0 }),
            Val::Int(n) => Val::Bits((n >> b.min(63) & 1) as u128),
            Val::Text(t) => {
                let c = t.len().checked_sub(b + 1).and_then(|k| t.get(k..k + 1)).unwrap_or("X");
                Val::of_logic(c)
            }
        }
    }
}

/// A signal's values: from which sample on it has which.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Trace {
    at: Vec<u32>,
    val: Vec<Val>,
}

impl Trace {
    /// From sample `k` on (not before the last one given).
    pub fn set(&mut self, k: usize, v: Val) {
        if self.at.last() == Some(&(k as u32)) {
            self.at.pop();
            self.val.pop();
        }
        if self.val.last() != Some(&v) {
            self.at.push(k as u32);
            self.val.push(v);
        }
    }

    /// Which of its values it has at sample `k`.
    fn nth(&self, k: usize) -> Option<usize> {
        self.at.partition_point(|a| *a as usize <= k).checked_sub(1)
    }

    pub fn get(&self, k: usize) -> Option<&Val> {
        self.nth(k).map(|n| &self.val[n])
    }

    /// Since which sample it has the value it has at `k`.
    pub fn since(&self, k: usize) -> Option<usize> {
        self.nth(k).map(|n| self.at[n] as usize)
    }

    /// Its first change after sample `k`.
    pub fn next(&self, k: usize) -> Option<usize> {
        self.at.get(self.nth(k).map_or(0, |n| n + 1)).map(|a| *a as usize)
    }

    /// How often it changes at these samples.
    pub fn changes(&self, at: std::ops::Range<usize>) -> usize {
        let before = |k: usize| self.at.partition_point(|a| (*a as usize) < k);
        // (the first value is no change)
        before(at.end.max(at.start)).max(1) - before(at.start).max(1)
    }

    pub fn iter(&self) -> impl DoubleEndedIterator<Item = (usize, &Val)> {
        self.at.iter().map(|a| *a as usize).zip(&self.val)
    }

    /// Each of its values made into another.
    pub fn map(&self, f: impl Fn(&Val) -> Val) -> Trace {
        let mut out = Trace::default();
        self.iter().for_each(|(k, v)| out.set(k, f(v)));
        out
    }

    /// One bit of each of its values.
    pub fn bit(&self, b: usize) -> Trace {
        self.map(|v| v.bit(b))
    }

    /// The samples have other numbers.
    fn moved(&mut self, to: impl Fn(usize) -> usize) {
        self.at.iter_mut().for_each(|a| *a = to(*a as usize) as u32);
    }
}

#[derive(Clone, Debug, Default)]
pub struct WaveData {
    /// name (its path, `/` between the instances) and width
    pub signals: Vec<(String, usize)>,
    pub samples: Vec<Sample>,
    /// the values of each signal (names of one net share theirs)
    pub traces: Vec<Arc<Trace>>,
    pub note: String,
    pub source: Option<PathBuf>,
    /// signals whose values are an enumeration's positions: name -> literals
    pub enums: std::collections::HashMap<String, Vec<String>>,
    /// of a simulation: the femtoseconds in one unit of the samples' `t`
    /// (they are the moments something changed at, not evenly apart)
    pub fs: Option<u64>,
}

impl WaveData {
    pub fn trigger_index(&self) -> Option<usize> {
        self.samples.iter().position(|s| s.trig)
    }

    /// One more sample.
    #[allow(dead_code)] // (for the addons that capture)
    pub fn push(&mut self, r: Row) {
        let k = self.samples.len();
        self.samples.push(Sample { t: r.t, seg: r.seg, trig: r.trig });
        self.traces.resize_with(self.signals.len().max(r.v.len()), Default::default);
        for (t, v) in self.traces.iter_mut().zip(r.v) {
            Arc::make_mut(t).set(k, Val::Bits(v));
        }
    }

    /// Signal `i` at sample `k`.
    pub fn value(&self, i: usize, k: usize) -> Option<&Val> {
        self.traces.get(i).filter(|_| k < self.samples.len()).and_then(|t| t.get(k))
    }

    /// Every signal at sample `k` (0: not known).
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn row(&self, k: usize) -> Vec<u128> {
        (0..self.signals.len()).map(|i| self.value(i, k).and_then(Val::bits).unwrap_or(0)).collect()
    }

    /// A value of signal `i` in `radix` (2, 10, 16).
    pub fn fmt(&self, i: usize, v: &Val, radix: u32) -> String {
        // an enumeration: the literal
        if let (Some(l), Some(v)) = (self.signals.get(i).and_then(|s| self.enums.get(&s.0)), v.bits()) {
            return l.get(v as usize).cloned().unwrap_or_else(|| format!("?{v}"));
        }
        v.show(self.signals.get(i).map_or(1, |s| s.1), radix)
    }

    /// The time of sample `k` of a simulation.
    pub fn time(&self, k: usize) -> Option<String> {
        let s = self.samples.get(k)?;
        Some(fmt_ns(s.t as f64 * self.fs? as f64 / 1e6))
    }
}

/// `UUUU00X1` as hexadecimal digits: `U` / `X` / `Z` for four of them, `x`
/// for a digit that is not known in part.
fn hex_of_logic(t: &str) -> Option<String> {
    let c: Vec<char> = t.chars().collect();
    if c.len() < 2 || !c.iter().all(|c| is_logic(*c)) {
        return None;
    }
    let digit = |d: &[char]| {
        let known = d.iter().try_fold(0, |v, c| match c {
            '0' | 'L' => Some(v * 2),
            '1' | 'H' => Some(v * 2 + 1),
            _ => None,
        });
        match known {
            Some(v) => char::from_digit(v, 16).unwrap_or('x'),
            None if d.iter().all(|c| *c == d[0]) => d[0],
            None => 'x',
        }
    };
    let first = c.len() % 4;
    let head = (first > 0).then(|| digit(&c[..first]));
    Some(head.into_iter().chain(c[first..].chunks(4).map(digit)).collect())
}

/// Read a waveform: what a simulator wrote (.vcd, .ghw; .fst with `fst2vcd`)
/// or a logic analyzer.
pub fn read(path: &Path) -> Result<WaveData, String> {
    let mut head = Vec::new();
    let file = std::fs::File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let _ = std::io::Read::read_to_end(&mut std::io::Read::take(file, 9), &mut head);
    if head == b"GHDLwave\n" {
        return ghw::read_ghw(path);
    }
    if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("fst")) {
        return read_fst(path);
    }
    read_vcd(path)
}

fn read_fst(path: &Path) -> Result<WaveData, String> {
    let to = std::env::temp_dir().join(format!("blox-{}.vcd", std::process::id()));
    let run = std::process::Command::new("fst2vcd").arg("-f").arg(path).arg("-o").arg(&to).stdin(std::process::Stdio::null()).output();
    let r = match run {
        Ok(o) if o.status.success() => read_vcd(&to),
        Ok(o) => Err(format!("{}: fst2vcd: {}", path.display(), String::from_utf8_lossy(&o.stderr).trim())),
        Err(_) => Err(format!("{}: an .fst is read with GTKWave's fst2vcd, which is not on the PATH (a .vcd or a .ghw needs nothing)", path.display())),
    };
    let _ = std::fs::remove_file(&to);
    r.map(|w| WaveData { note: w.note.replace(&to.display().to_string(), &path.display().to_string()), source: Some(path.to_path_buf()), ..w })
}

/// The frequency in MHz a clock's name tells: `clk125` / `clk_125m` /
/// `clk_100mhz` / `sys_clk_50` → MHz, `clk_32k` / `32khz` → kHz,
/// `clk_1g` → GHz, `clk_62p5` → 62.5. A number with a unit wins over one
/// without; multiples and dividers (`clk2x`, `x2`, `div2`) are not
/// frequencies. None when the name says nothing (`clk_i`).
pub fn mhz_from_name(name: &str) -> Option<f64> {
    let last = name.rsplit(['/', '.']).next().unwrap_or(name).to_ascii_lowercase();
    let num = regex::Regex::new(r"\d+(?:p\d+)?").ok()?;
    let mut plain = None;
    for m in num.find_iter(&last) {
        let before = &last[..m.start()];
        let after = &last[m.end()..];
        if before.ends_with('x') || before.ends_with("div") || before.ends_with("div_") || after.starts_with('x') {
            continue;
        }
        let Ok(v) = m.as_str().replace('p', ".").parse::<f64>() else { continue };
        // the letters right after the number, up to `_` / a digit / the end
        let unit: String = after.chars().take_while(|c| c.is_ascii_alphabetic()).collect();
        let mhz = match unit.as_str() {
            "mhz" | "m" => Some(v),
            "khz" | "k" => Some(v / 1e3),
            "ghz" | "g" => Some(v * 1e3),
            "hz" => Some(v / 1e6),
            "" => None,
            // `125n` (an active-low reset?) or a word: not a unit
            _ => continue,
        };
        match mhz {
            Some(f) if f > 0.0 && f <= 5000.0 => return Some(f),
            Some(_) => continue,
            None if plain.is_none() && v > 0.0 && v <= 5000.0 => plain = Some(v),
            None => {}
        }
    }
    plain
}

/// `n` samples at `mhz` as a time (`296 ns`, `1.25 µs`, `3.2 ms`).
pub fn fmt_time(n: f64, mhz: f64) -> String {
    fmt_ns(n * 1e3 / mhz)
}

/// Nanoseconds as a time.
pub fn fmt_ns(ns: f64) -> String {
    let (v, unit) = match ns.abs() {
        x if x < 1.0 && x > 0.0 => (ns * 1e3, "ps"),
        x if x < 1e3 => (ns, "ns"),
        x if x < 1e6 => (ns / 1e3, "µs"),
        x if x < 1e9 => (ns / 1e6, "ms"),
        _ => (ns / 1e9, "s"),
    };
    // 3 significant digits, no trailing zeros
    let dec = if v.abs() >= 100.0 { 1 } else if v.abs() >= 10.0 { 2 } else { 3 };
    let mut t = format!("{v:.dec$}");
    if t.contains('.') {
        t = t.trim_end_matches('0').trim_end_matches('.').to_string();
    }
    format!("{t} {unit}")
}

/// A frequency typed by hand: `125`, `125MHz`, `50 k`, `1.5GHz`, or a
/// period `8ns` / `20 ns` / `1us`. MHz.
pub fn parse_freq(s: &str) -> Option<f64> {
    let t = s.trim().to_ascii_lowercase().replace(' ', "");
    let re = regex::Regex::new(r"^(\d+(?:\.\d+)?)(mhz|khz|ghz|hz|m|k|g|ns|us|µs|ps|ms)?$").ok()?;
    let c = re.captures(&t)?;
    let v: f64 = c[1].parse().ok()?;
    let mhz = match c.get(2).map(|u| u.as_str()) {
        Some("khz") | Some("k") => v / 1e3,
        Some("ghz") | Some("g") => v * 1e3,
        Some("hz") => v / 1e6,
        Some("ns") => 1e3 / v,
        Some("us") | Some("µs") => 1.0 / v,
        Some("ms") => 1e-3 / v,
        Some("ps") => 1e6 / v,
        _ => v,
    };
    (mhz.is_finite() && mhz > 0.0).then_some(mhz)
}
