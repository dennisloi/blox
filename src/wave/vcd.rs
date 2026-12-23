//! VCD files: what every simulator and logic analyzer writes (bits written
//! one per variable, `cnt[0]` .. `cnt[15]`, are put back together into
//! buses), and a capture written as one.

use super::{Sample, Trace, Val, WaveData};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::Path;
use std::sync::Arc;

/// What a capture may hold: samples (one every step of its clock).
const MAX_SAMPLES: u64 = 2_000_000;

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Logic,
    Int,
    Text,
}

struct Var<'a> {
    id: &'a str,
    name: String,
    width: usize,
    kind: Kind,
    /// where it is: `tb/dut/`
    scope: String,
}

/// The femtoseconds of `1 ns`, `10ps`.
fn femtoseconds(scale: &str) -> Option<u64> {
    let unit = scale.trim_start_matches(|c: char| c.is_ascii_digit() || c == ' ');
    let n: u64 = scale[..scale.len() - unit.len()].trim().parse().ok()?;
    Some(n * match unit.trim() {
        "fs" => 1,
        "ps" => 1_000,
        "ns" => 1_000_000,
        "us" => 1_000_000_000,
        "ms" => 1_000_000_000_000,
        "s" => 1_000_000_000_000_000,
        _ => return None,
    })
}

/// A value's bits, as many as the variable has: a shorter one goes on with
/// zeros, or with its `x` / `z`.
fn padded(bits: &str, width: usize) -> String {
    let fill = match bits.chars().next() {
        Some('0' | '1') | None => '0',
        Some(c) => c,
    };
    let short = width.saturating_sub(bits.len());
    std::iter::repeat_n(fill, short).chain(bits.chars()).collect()
}

/// Read a VCD file. With one scope and everything a step apart it is the
/// samples of a capture; else a simulation, with the times something changed.
pub fn read_vcd(path: &Path) -> Result<WaveData, String> {
    let (text, _) = crate::vhdfile::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut vars: Vec<Var> = Vec::new();
    let mut scope: Vec<(&str, String)> = Vec::new();
    let mut toks = text.split_whitespace().peekable();
    let mut timescale = String::new();
    while let Some(t) = toks.next() {
        match t {
            "$var" => {
                let kind = match toks.next() {
                    Some("integer") => Kind::Int,
                    Some("real" | "realtime" | "string") => Kind::Text,
                    _ => Kind::Logic,
                };
                let width: usize = toks.next().and_then(|x| x.parse().ok()).unwrap_or(1);
                let id = toks.next().unwrap_or("");
                let mut name = toks.next().unwrap_or("").to_string();
                // `name [3:0]` / `name [3]`
                if let Some(n) = toks.peek() {
                    if n.starts_with('[') {
                        name.push_str(n);
                        toks.next();
                    }
                }
                toks.by_ref().take_while(|x| *x != "$end").for_each(drop);
                // the elements of a record: names of it
                let record = scope.iter().rposition(|(k, _)| *k != "vhdl_record").map_or(0, |i| i + 1);
                name = scope[record..].iter().map(|x| format!("{}.", x.1)).collect::<String>() + &name;
                // (a generate, `gen(0)`: as the design's paths write it)
                let part = |(kind, name): &(&str, String)| match name.strip_suffix(')') {
                    _ if kind.contains("generate") => format!("{}.", name.replace('(', "[").replace(')', "]")),
                    Some(n) if n.contains('(') => format!("{}].", n.replace('(', "[")),
                    _ => format!("{name}/"),
                };
                vars.push(Var { id, name, width, kind, scope: scope[..record].iter().map(part).collect() });
            }
            "$scope" => {
                let words: Vec<&str> = toks.by_ref().take_while(|x| *x != "$end").collect();
                scope.push((words.first().copied().unwrap_or(""), words.last().copied().unwrap_or("").to_string()));
            }
            "$upscope" => {
                scope.pop();
            }
            "$timescale" => timescale = toks.by_ref().take_while(|x| *x != "$end").collect(),
            "$enddefinitions" => {
                toks.by_ref().take_while(|x| *x != "$end").for_each(drop);
                break;
            }
            _ => {}
        }
    }
    // the same name in several scopes (clk of the testbench, clk of the
    // design) is a signal of its own in each: with all of its path. One
    // scope: a capture's, whose names have theirs
    let one = vars.iter().map(|v| &v.scope).collect::<BTreeSet<_>>().len() < 2;
    if !one {
        // (`cnt[3:0]`: as the code calls it; `rows[2]`: an element)
        for v in &mut vars {
            if let Some((n, _)) = v.name.strip_suffix(']').and_then(|n| n.rsplit_once('[')).filter(|(_, r)| r.contains(':')) {
                v.name = n.replace('[', "(").replace(']', ")");
            }
        }
        vars.iter_mut().for_each(|v| v.name = format!("{}{}", v.scope, v.name));
    }

    // bits of one bus: name[i] with width 1 -> one signal
    let mut groups: BTreeMap<String, Vec<(i64, usize)>> = BTreeMap::new();
    let mut order: Vec<String> = Vec::new();
    for (k, v) in vars.iter().enumerate() {
        let bit = v.name.strip_suffix(']').filter(|_| v.width == 1).and_then(|n| n.rsplit_once('[')).and_then(|(n, i)| Some((n, i.parse::<i64>().ok()?)));
        let (key, i) = bit.map_or((v.name.as_str(), -1), |(n, i)| (n, i));
        if !groups.contains_key(key) {
            order.push(key.to_string());
        }
        groups.entry(key.to_string()).or_default().push((i, k));
    }
    // where the changes of each identifier go: a trace, or bits of buses
    // (one net can have several names)
    let mut whole: HashMap<&str, (usize, Kind, usize)> = HashMap::new();
    let mut parts: HashMap<&str, Vec<(usize, usize)>> = HashMap::new();
    let mut traces: Vec<Trace> = Vec::new();
    let mut buses: Vec<Vec<u8>> = Vec::new();
    let mut signals: Vec<(String, usize, usize)> = Vec::new();
    for key in order {
        let g = &groups[&key];
        if let [(-1, k)] = g[..] {
            let v = &vars[k];
            let (t, ..) = *whole.entry(v.id).or_insert_with(|| {
                traces.push(Trace::default());
                (traces.len() - 1, v.kind, v.width)
            });
            signals.push((key, v.width, t));
        } else {
            let lo = g.iter().map(|x| x.0).min().unwrap_or(0);
            let width = g.iter().map(|x| (x.0 - lo) as usize + 1).max().unwrap_or(1).min(4096);
            for &(i, k) in g {
                parts.entry(vars[k].id).or_default().push((traces.len(), ((i - lo) as usize).min(width - 1)));
            }
            signals.push((key, width, traces.len()));
            traces.push(Trace::default());
        }
        buses.resize(traces.len(), Vec::new());
        if let Some((_, w, t)) = signals.last().filter(|_| !g.iter().any(|x| x.0 < 0)) {
            buses[*t] = vec![b'0'; *w];
        }
    }

    let mut samples: Vec<Sample> = Vec::new();
    let mut time: Option<u64> = None;
    // a timestamp is a sample when something changes at it (the closing
    // timestamp of a dump has no changes)
    let mut changed = false;
    let mut touched: BTreeSet<usize> = BTreeSet::new();
    let finish = |time: Option<u64>, touched: &mut BTreeSet<usize>, traces: &mut Vec<Trace>, buses: &[Vec<u8>], samples: &mut Vec<Sample>| {
        for t in std::mem::take(touched) {
            let bits: String = buses[t].iter().rev().map(|b| *b as char).collect();
            traces[t].set(samples.len(), Val::of_logic(&bits));
        }
        samples.push(Sample { t: time.unwrap_or(0), ..Default::default() });
    };
    while let Some(t) = toks.next() {
        let (id, value) = match t.as_bytes()[0] {
            b'#' => {
                let n: u64 = t[1..].parse().unwrap_or(0);
                if let Some(prev) = time.filter(|p| n < *p) {
                    return Err(format!("{}: its time goes back, from #{prev} to #{n}", path.display()));
                }
                if changed && time != Some(n) {
                    finish(time, &mut touched, &mut traces, &buses, &mut samples);
                    changed = false;
                }
                time = Some(n);
                continue;
            }
            b'$' => continue,
            b'b' | b'B' | b'r' | b'R' | b's' | b'S' => (toks.next().unwrap_or(""), &t[1..]),
            _ if t.len() >= 2 && t.is_char_boundary(1) => (&t[1..], &t[..1]),
            _ => continue,
        };
        changed = true;
        let k = samples.len();
        if let Some(&(n, kind, width)) = whole.get(id) {
            let v = match kind {
                Kind::Logic => Val::of_logic(&padded(value, width)),
                // (32 bits, a negative one as its complement)
                Kind::Int => u64::from_str_radix(value, 2).map_or_else(|_| Val::Text(value.into()), |v| Val::Int(if width == 32 { i64::from(v as u32 as i32) } else { v as i64 })),
                Kind::Text => Val::Text(value.into()),
            };
            traces[n].set(k, v);
        }
        for &(n, bit) in parts.get(id).into_iter().flatten() {
            buses[n][bit] = value.as_bytes().last().copied().unwrap_or(b'x');
            touched.insert(n);
        }
    }
    if changed {
        finish(time, &mut touched, &mut traces, &buses, &mut samples);
    }

    // `true` / `false`: a bit
    let boolean = |t: &Trace| t.iter().count() > 0 && t.iter().all(|(_, v)| matches!(v, Val::Text(x) if matches!(&**x, "true" | "false")));
    for (n, t) in traces.iter_mut().enumerate().filter(|(_, t)| boolean(t)) {
        *t = t.map(|v| Val::Bits(u128::from(*v == Val::Text("true".into()))));
        signals.iter_mut().filter(|s| s.2 == n).for_each(|s| s.1 = 1);
    }
    for s in signals.iter_mut().filter(|s| s.1 == 0) {
        s.1 = 64;
    }
    // equal time steps of a capture -> sample numbers; the steps between two
    // changes become samples
    let step = samples.windows(2).map(|w| w[1].t - w[0].t).min().unwrap_or(1).max(1);
    let t0 = samples.first().map_or(0, |s| s.t);
    let n = samples.last().map_or(0, |s| (s.t - t0) / step + 1);
    let capture = one && n <= MAX_SAMPLES && samples.iter().all(|s| (s.t - t0) % step == 0);
    if capture {
        let at: Vec<usize> = samples.iter().map(|s| ((s.t - t0) / step) as usize).collect();
        traces.iter_mut().for_each(|t| t.moved(|k| at[k]));
        samples = (0..n).map(|t| Sample { t, ..Default::default() }).collect();
    }
    // a `trigger` signal marks the trigger
    let is_trigger = |n: &str| n.eq_ignore_ascii_case("trigger") || n.to_ascii_lowercase().ends_with("_trigger");
    if let Some((_, _, t)) = signals.iter().find(|s| s.1 == 1 && is_trigger(&s.0)).filter(|_| one) {
        if let Some((k, _)) = traces[*t].iter().find(|(_, v)| **v == Val::Bits(1)) {
            samples[k].trig = true;
        }
    }
    let traces: Vec<Arc<Trace>> = traces.into_iter().map(Arc::new).collect();
    Ok(WaveData {
        traces: signals.iter().map(|s| traces[s.2].clone()).collect(),
        signals: signals.into_iter().map(|s| (s.0, s.1)).collect(),
        samples,
        note: format!("{} · timescale {timescale}", path.display()),
        source: Some(path.to_path_buf()),
        enums: Default::default(),
        fs: if capture { None } else { femtoseconds(&timescale) },
    })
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
    let scale = match w.fs {
        Some(1_000) => "1 ps",
        Some(1) => "1 fs",
        _ => "1 ns",
    };
    let _ = writeln!(o, "$timescale {scale} $end\n$scope module capture $end");
    for (i, (name, width)) in w.signals.iter().enumerate() {
        let _ = writeln!(o, "$var wire {} {} {} $end", width.max(&1), id(i), clean(name));
    }
    let trig = id(w.signals.len());
    let _ = writeln!(o, "$var wire 1 {trig} trigger $end\n$upscope $end\n$enddefinitions $end");
    let text = |v: &Val, width: usize, i: usize| match v {
        Val::Bits(v) if width <= 1 => format!("{}{}", v & 1, id(i)),
        Val::Bits(v) => format!("b{v:b} {}", id(i)),
        Val::Int(n) => format!("b{:b} {}", *n as i32, id(i)),
        Val::Text(_) => match v.logic(width) {
            Some(t) if width <= 1 => format!("{t}{}", id(i)),
            Some(t) => format!("b{t} {}", id(i)),
            None => format!("bx {}", id(i)),
        },
    };
    let mut next: Vec<_> = w.traces.iter().map(|t| t.iter().peekable()).collect();
    let mut before: Option<&Sample> = None;
    for (k, s) in w.samples.iter().enumerate() {
        let mut lines = Vec::new();
        for (i, t) in next.iter_mut().enumerate() {
            while let Some((_, v)) = t.next_if(|(at, _)| *at <= k) {
                lines.push(text(v, w.signals[i].1, i));
            }
        }
        if before.is_none_or(|p| p.trig != s.trig) {
            lines.push(format!("{}{trig}", s.trig as u8));
        }
        if !lines.is_empty() {
            let _ = writeln!(o, "#{}\n{}", s.t, lines.join("\n"));
        }
        before = Some(s);
    }
    if let Some(l) = w.samples.last() {
        let _ = writeln!(o, "#{}", l.t + 1);
    }
    std::fs::write(path, o).map_err(|e| format!("{}: {e}", path.display()))
}
