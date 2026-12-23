//! Waveforms: the samples of a VCD file, or those an addon captured (bits
//! written one per variable, `cnt[0]` .. `cnt[15]`, are put back together
//! into buses).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Default)]
pub struct Sample {
    /// time in sample clocks
    pub t: u64,
    /// segment (trigger) number
    pub seg: usize,
    pub trig: bool,
    /// one value per signal (wider signals are truncated to 128 bits)
    pub v: Vec<u128>,
}

#[derive(Clone, Debug, Default)]
pub struct WaveData {
    pub signals: Vec<(String, usize)>,
    pub samples: Vec<Sample>,
    pub note: String,
    pub source: Option<PathBuf>,
    /// signals whose values are an enumeration's positions: name -> literals
    pub enums: std::collections::HashMap<String, Vec<String>>,
}

impl WaveData {
    pub fn trigger_index(&self) -> Option<usize> {
        self.samples.iter().position(|s| s.trig)
    }

    /// `value` of signal `i` in `radix` (2, 10, 16).
    pub fn fmt(&self, i: usize, v: u128, radix: u32) -> String {
        // an enumeration: the literal
        if let Some(l) = self.signals.get(i).and_then(|s| self.enums.get(&s.0)) {
            return l.get(v as usize).cloned().unwrap_or_else(|| format!("?{v}"));
        }
        let w = self.signals.get(i).map(|s| s.1).unwrap_or(1);
        match radix {
            2 => format!("{:0w$b}", v, w = w.min(128)),
            10 => v.to_string(),
            _ => {
                let digits = w.div_ceil(4).max(1);
                format!("{:0d$x}", v, d = digits.min(32))
            }
        }
    }
}

/// What a waveform may hold: samples, and values (samples × signals).
const MAX_SAMPLES: u64 = 2_000_000;
const MAX_VALUES: u64 = 64_000_000;

/// Read a VCD file (the subset most simulators and logic analyzers write).
pub fn read_vcd(path: &Path) -> Result<WaveData, String> {
    let (text, _) = crate::vhdfile::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    // id -> (name, width)
    let mut vars: Vec<(String, String, usize)> = Vec::new();
    // the scope each is in
    let mut scopes: Vec<String> = Vec::new();
    let mut scope: Vec<&str> = Vec::new();
    let mut toks = text.split_whitespace().peekable();
    let mut timescale_note = String::new();
    while let Some(t) = toks.next() {
        match t {
            "$var" => {
                let _kind = toks.next();
                let w: usize = toks.next().and_then(|x| x.parse().ok()).unwrap_or(1);
                let id = toks.next().unwrap_or("").to_string();
                let mut name = toks.next().unwrap_or("").to_string();
                // `name [3:0]` / `name [3]`
                if let Some(n) = toks.peek() {
                    if n.starts_with('[') {
                        name.push_str(n);
                        toks.next();
                    }
                }
                for x in toks.by_ref() {
                    if x == "$end" {
                        break;
                    }
                }
                vars.push((id, name, w));
                scopes.push(scope.join("/"));
            }
            "$scope" => {
                let words: Vec<&str> = toks.by_ref().take_while(|x| *x != "$end").collect();
                scope.push(words.last().copied().unwrap_or(""));
            }
            "$upscope" => {
                scope.pop();
            }
            "$timescale" => {
                for x in toks.by_ref() {
                    if x == "$end" {
                        break;
                    }
                    timescale_note.push_str(x);
                }
            }
            "$enddefinitions" => {
                for x in toks.by_ref() {
                    if x == "$end" {
                        break;
                    }
                }
                break;
            }
            _ => {}
        }
    }
    // the same name in several scopes (clk of the testbench, clk of the
    // design): signals of their own, told apart by the scope
    let mut seen: BTreeMap<&str, std::collections::BTreeSet<&str>> = BTreeMap::new();
    for ((_, name, _), s) in vars.iter().zip(&scopes) {
        seen.entry(name).or_default().insert(s);
    }
    let twice: Vec<bool> = vars.iter().map(|(_, name, _)| seen[name.as_str()].len() > 1).collect();
    for ((var, s), twice) in vars.iter_mut().zip(&scopes).zip(twice) {
        if twice && !s.is_empty() {
            var.1 = format!("{s}/{}", var.1);
        }
    }
    // bits of one bus: name[i] with width 1 -> one signal
    let mut groups: BTreeMap<String, Vec<(i64, usize)>> = BTreeMap::new();
    let mut order: Vec<String> = Vec::new();
    for (k, (_, name, w)) in vars.iter().enumerate() {
        let (base, idx) = match (name.find('['), name.ends_with(']')) {
            (Some(i), true) if *w == 1 => match name[i + 1..name.len() - 1].parse::<i64>() {
                Ok(n) => (name[..i].to_string(), Some(n)),
                Err(_) => (name.clone(), None),
            },
            _ => (name.clone(), None),
        };
        let key = if idx.is_some() { base.clone() } else { name.clone() };
        if !groups.contains_key(&key) {
            order.push(key.clone());
        }
        groups.entry(key).or_default().push((idx.unwrap_or(-1), k));
    }
    // signal index and bit position of every var
    let mut place: Vec<(usize, usize)> = vec![(0, 0); vars.len()];
    let mut signals = Vec::new();
    for (si, key) in order.iter().enumerate() {
        let g = &groups[key];
        if g.len() == 1 && g[0].0 < 0 {
            place[g[0].1] = (si, 0);
            signals.push((key.clone(), vars[g[0].1].2));
        } else {
            let lo = g.iter().map(|x| x.0).min().unwrap_or(0);
            for &(i, k) in g {
                place[k] = (si, (i - lo) as usize);
            }
            signals.push((key.clone(), g.len()));
        }
    }
    // one net can have several names
    let mut ids: std::collections::HashMap<&str, Vec<usize>> = Default::default();
    for (k, v) in vars.iter().enumerate() {
        ids.entry(v.0.as_str()).or_default().push(k);
    }
    let mut cur = vec![0u128; signals.len()];
    let mut samples: Vec<Sample> = Vec::new();
    let mut time: Option<u64> = None;
    let set = |cur: &mut Vec<u128>, k: usize, val: u128, w: usize| {
        let (si, bit) = place[k];
        if w == 1 && signals[si].1 > 1 {
            if bit < 128 {
                cur[si] = (cur[si] & !(1u128 << bit)) | ((val & 1) << bit);
            }
        } else {
            cur[si] = val;
        }
    };
    let mut rest = toks;
    // a timestamp is a sample when something changes at it (the closing
    // timestamp of a dump has no changes)
    let mut changed = false;
    while let Some(t) = rest.next() {
        if let Some(n) = t.strip_prefix('#') {
            let n: u64 = n.parse().unwrap_or(0);
            if let Some(prev) = time {
                if n < prev {
                    return Err(format!("{}: its time goes back, from #{prev} to #{n}", path.display()));
                }
                if n != prev && changed {
                    samples.push(Sample { t: prev, seg: 0, trig: false, v: cur.clone() });
                    changed = false;
                }
            }
            time = Some(n);
        } else if let Some(bits) = t.strip_prefix('b').or_else(|| t.strip_prefix('B')) {
            let id = rest.next().unwrap_or("");
            let val = u128::from_str_radix(&bits.replace(['x', 'X', 'z', 'Z'], "0"), 2).unwrap_or(0);
            for &k in ids.get(id).into_iter().flatten() {
                set(&mut cur, k, val, vars[k].2);
                changed = true;
            }
        } else if t.len() >= 2 && matches!(t.as_bytes()[0], b'0' | b'1' | b'x' | b'X' | b'z' | b'Z') {
            let val = (t.as_bytes()[0] == b'1') as u128;
            for &k in ids.get(&t[1..]).into_iter().flatten() {
                set(&mut cur, k, val, 1);
                changed = true;
            }
        }
    }
    if let (Some(prev), true) = (time, changed) {
        samples.push(Sample { t: prev, seg: 0, trig: false, v: cur.clone() });
    }
    // equal time steps -> sample numbers; a `trigger` signal marks the trigger
    if samples.len() > 1 {
        let step = samples.windows(2).map(|w| w[1].t - w[0].t).filter(|d| *d > 0).min().unwrap_or(1);
        let t0 = samples[0].t;
        // the steps between two changes become samples: not of a simulation
        // that has a few changes far apart
        let n = (samples[samples.len() - 1].t - t0) / step + 1;
        if n > MAX_SAMPLES || n * signals.len().max(1) as u64 > MAX_VALUES {
            return Err(format!("{}: {n} samples of {} signals, one every {step} × {timescale_note}: too many (it takes the changes of a sampled capture)", path.display(), signals.len()));
        }
        let mut filled = Vec::with_capacity(n as usize);
        for (i, s) in samples.iter().enumerate() {
            filled.push(Sample { t: (s.t - t0) / step, ..s.clone() });
            if let Some(next) = samples.get(i + 1) {
                let mut t = s.t + step;
                while t < next.t {
                    filled.push(Sample { t: (t - t0) / step, ..s.clone() });
                    t += step;
                }
            }
        }
        samples = filled;
    }
    let trig = signals.iter().position(|(n, w)| *w == 1 && (n.eq_ignore_ascii_case("trigger") || n.to_ascii_lowercase().ends_with("_trigger")));
    if let Some(ti) = trig {
        if let Some(s) = samples.iter_mut().find(|s| s.v[ti] == 1) {
            s.trig = true;
        }
    }
    Ok(WaveData { signals, samples, note: format!("{} · timescale {timescale_note}", path.display()), source: Some(path.to_path_buf()), enums: Default::default() })
}

/// Write a waveform as a VCD (one timestep per sample; a `trigger` bit marks
/// the trigger, as `read_vcd` expects).
pub fn write_vcd(w: &WaveData, path: &Path) -> Result<(), String> {
    use std::fmt::Write as _;
    // short identifiers from the printable range VCD allows
    let id = |mut n: usize| {
        let mut s = String::new();
        loop {
            s.push((b'!' + (n % 94) as u8) as char);
            n /= 94;
            if n == 0 {
                break s;
            }
            n -= 1;
        }
    };
    let clean = |n: &str| n.chars().map(|c| if c.is_whitespace() { '_' } else { c }).collect::<String>();
    let mut o = String::new();
    let _ = writeln!(o, "$comment {} $end", w.note.replace("$end", ""));
    let _ = writeln!(o, "$timescale 1 ns $end\n$scope module capture $end");
    for (i, (name, width)) in w.signals.iter().enumerate() {
        let _ = writeln!(o, "$var wire {} {} {} $end", width.max(&1), id(i), clean(name));
    }
    let trig = id(w.signals.len());
    let _ = writeln!(o, "$var wire 1 {trig} trigger $end\n$upscope $end\n$enddefinitions $end");
    let val = |v: u128, width: usize, i: usize| if width <= 1 { format!("{}{}", v & 1, id(i)) } else { format!("b{v:b} {}", id(i)) };
    let mut prev: Option<&Sample> = None;
    for s in &w.samples {
        let mut lines = Vec::new();
        for (i, (_, width)) in w.signals.iter().enumerate() {
            let v = s.v.get(i).copied().unwrap_or(0);
            if prev.map(|p| p.v.get(i).copied().unwrap_or(0) != v).unwrap_or(true) {
                lines.push(val(v, *width, i));
            }
        }
        if prev.map(|p| p.trig != s.trig).unwrap_or(true) {
            lines.push(format!("{}{trig}", s.trig as u8));
        }
        if !lines.is_empty() {
            let _ = writeln!(o, "#{}", s.t);
            for l in lines {
                let _ = writeln!(o, "{l}");
            }
        }
        prev = Some(s);
    }
    if let Some(l) = w.samples.last() {
        let _ = writeln!(o, "#{}", l.t + 1);
    }
    std::fs::write(path, o).map_err(|e| format!("{}: {e}", path.display()))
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
    let ns = n * 1e3 / mhz;
    let (v, unit) = match ns.abs() {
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
