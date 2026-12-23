//! Checks for constraint files, against the design and the device:
//!
//! LPF: ports exist on the top entity (bit by bit for vectors), sites exist
//! in the package and aren't used twice, LVDS outputs sit on true LVDS
//! pairs, the IO standards of a bank agree on VCCIO, nets resolve through
//! the instance hierarchy, duplicate preferences, ports without a LOCATE.
//! LDC: `get_ports` / `get_nets` / `get_clocks` resolve, clock names are
//! unique, and clock periods agree with the LPF's FREQUENCY preferences.
//!
//! The checks run on the compiled text, so raw rows are checked too.

use crate::analysis::{Diag, Sev};
use crate::design::{range_text, split_index, Index, Shape};
use crate::device::Package;
use crate::lang::Lang;
use regex::Regex;
use std::collections::{BTreeMap, HashMap};
use std::sync::OnceLock;

pub struct Env<'a> {
    pub index: &'a Index,
    pub top: Option<&'a str>,
    pub pkg: Option<&'a Package>,
    /// the companion file (LDC when checking the LPF, and vice versa)
    pub other: Option<&'a str>,
}

fn re(s: &str) -> Regex {
    Regex::new(s).expect("regex")
}

struct Rx {
    locate: Regex,
    iobuf: Regex,
    timing: Regex,
    usenet: Regex,
    alias: Regex,
    bank: Regex,
    getter: Regex,
    clock: Regex,
    period: Regex,
    name: Regex,
    io_type: Regex,
}

fn rx() -> &'static Rx {
    static R: OnceLock<Rx> = OnceLock::new();
    R.get_or_init(|| Rx {
        locate: re(r#"(?i)^\s*LOCATE\s+COMP\s+"([^"]*)"\s+SITE\s+"([^"]*)""#),
        iobuf: re(r#"(?i)^\s*IOBUF\s+PORT\s+"([^"]*)"([^;]*)"#),
        timing: re(r#"(?i)^\s*(FREQUENCY|PERIOD|MAXDELAY)\s+(NET|PORT)\s+"([^"]*)"\s+([0-9.]+)\s*([a-z]+)"#),
        usenet: re(r#"(?i)^\s*USE\s+\w+\s+NET\s+"([^"]*)""#),
        alias: re(r#"(?i)^\s*RVL_ALIAS\s+"([^"]*)"\s+"([^"]*)""#),
        bank: re(r#"(?i)^\s*BANK\s+(\w+)\s+VCCIO\s+([0-9.]+)"#),
        getter: re(r"\[\s*(get_ports|get_nets|get_pins|get_clocks|get_cells)\s+(?:\{([^}]*)\}|([^\s\]]+))\s*\]"),
        clock: re(r"^\s*(create_clock|create_generated_clock)\b"),
        period: re(r"-period\s+([0-9.]+)"),
        name: re(r"-name\s+(?:\{\s*([^}\s]+)\s*\}|([^\s\[]+))"),
        io_type: re(r"(?i)IO_TYPE\s*=\s*(\w+)"),
    })
}

/// A statement line without its `#` comment.
fn code(line: &str) -> &str {
    let mut q = false;
    let mut depth = 0;
    for (i, c) in line.char_indices() {
        match c {
            '"' => q = !q,
            '{' if !q => depth += 1,
            '}' if !q && depth > 0 => depth -= 1,
            '#' if !q && depth == 0 => return &line[..i],
            _ => {}
        }
    }
    line
}

struct Out {
    diags: Vec<Diag>,
}

impl Out {
    fn at(&mut self, line: usize, s: usize, e: usize, sev: Sev, msg: impl Into<String>) {
        self.diags.push(Diag { line: line as u32, col: s as u32, end_line: line as u32, end_col: e as u32, msg: msg.into(), sev });
    }
}

/// MHz of `value unit` (FREQUENCY) or of a period in ns.
fn mhz(v: f64, unit: &str) -> Option<f64> {
    match unit.to_ascii_lowercase().as_str() {
        "mhz" => Some(v),
        "khz" => Some(v / 1e3),
        "hz" => Some(v / 1e6),
        "ns" => (v > 0.0).then(|| 1e3 / v),
        "ps" => (v > 0.0).then(|| 1e6 / v),
        "us" => (v > 0.0).then(|| 1.0 / v),
        _ => None,
    }
}

/// LPF FREQUENCY / PERIOD per target (lower case): MHz.
pub fn lpf_clocks(text: &str) -> HashMap<String, f64> {
    let mut m = HashMap::new();
    for line in text.lines() {
        if let Some(c) = rx().timing.captures(code(line)) {
            let kind = c[1].to_ascii_uppercase();
            if kind == "MAXDELAY" {
                continue;
            }
            if let (Ok(v), Some(_)) = (c[4].parse::<f64>(), Some(())) {
                if let Some(f) = mhz(v, &c[5]) {
                    m.insert(c[3].to_ascii_lowercase(), f);
                }
            }
        }
    }
    m
}

/// LDC create_clock per target (lower case): MHz, plus the clock names.
pub fn ldc_clocks(text: &str) -> HashMap<String, f64> {
    let mut m = HashMap::new();
    for line in text.lines() {
        let l = code(line);
        if !rx().clock.is_match(l) {
            continue;
        }
        let Some(p) = rx().period.captures(l).and_then(|c| c[1].parse::<f64>().ok()) else { continue };
        for g in rx().getter.captures_iter(l) {
            let items = g.get(2).or(g.get(3)).map(|m| m.as_str()).unwrap_or("");
            for it in items.split_whitespace() {
                if let Some(f) = mhz(p, "ns") {
                    m.insert(it.to_ascii_lowercase(), f);
                }
            }
        }
    }
    m
}

/// Top port bit `name` / `name[3]`: None = fine, Some(problem).
fn port_problem(idx: &Index, top: &str, name: &str) -> Option<String> {
    let ports = idx.ports(top)?;
    let (base, i) = split_index(name.trim());
    let base_l = base.to_ascii_lowercase();
    let Some(p) = ports.iter().find(|p| p.name == base_l) else {
        let near: Vec<&str> = ports.iter().filter(|p| p.name.contains(&base_l) || base_l.contains(&p.name)).map(|p| p.name.as_str()).take(3).collect();
        return Some(if near.is_empty() { format!("{top} has no port {base}") } else { format!("{top} has no port {base} (did you mean {}?)", near.join(", ")) });
    };
    match (&p.shape, i) {
        (Shape::Bit, Some(_)) => Some(format!("{base} is a single bit: no index")),
        (Shape::Vec(..), None) => Some(format!("{base} is a vector ({}): one preference per bit, e.g. {base}[0]", range_text(&p.shape))),
        (s @ Shape::Vec(..), Some(i)) if !s.contains(i) => Some(format!("{base}({}) has no bit {i}", range_text(s))),
        _ => None,
    }
}

fn dir_of(idx: &Index, top: &str, name: &str) -> String {
    let (base, _) = split_index(name);
    idx.ports(top).and_then(|ps| ps.iter().find(|p| p.name.eq_ignore_ascii_case(base))).map(|p| p.dir.clone()).unwrap_or_default()
}

/// The top's port bits no LOCATE puts on a pin (`located`: by lower-case
/// name, `bus[3]` for a bit). SERDES pins are left out: the DCU places them.
fn without_locate(index: &Index, top: &str, located: &dyn Fn(&str) -> bool) -> Vec<String> {
    let mut missing = Vec::new();
    let serdes = |n: &str| n.contains("hdin") || n.contains("hdout") || n.contains("refclk");
    for p in index.ports(top).unwrap_or(&[]).iter().filter(|p| !serdes(&p.name)) {
        match &p.shape {
            Shape::Vec(l, r) => {
                // (no device has more pins than that: a range that is wrong)
                for i in ((*l).min(*r)..=(*l).max(*r)).take(4096) {
                    let n = format!("{}[{i}]", p.name);
                    if !located(&n) {
                        missing.push(n);
                    }
                }
            }
            _ => {
                if !located(&p.name) {
                    missing.push(p.name.clone());
                }
            }
        }
    }
    missing
}

/// The same from an LPF's text: the top's ports without a pin (a build
/// lets the tools pick one).
pub fn unlocated_ports(text: &str, index: &Index, top: &str) -> Vec<String> {
    let r = rx();
    let located: std::collections::HashSet<String> = text
        .lines()
        .map(|l| l.split('#').next().unwrap_or(""))
        .filter_map(|l| r.locate.captures(l).map(|c| c[1].to_ascii_lowercase()))
        .collect();
    without_locate(index, top, &|n| located.contains(n))
}

pub fn check(text: &str, lang: Lang, env: &Env) -> Vec<Diag> {
    match lang {
        Lang::Lpf => check_lpf(text, env),
        Lang::Ldc => check_ldc(text, env),
        _ => Vec::new(),
    }
}

fn check_lpf(text: &str, env: &Env) -> Vec<Diag> {
    let r = rx();
    let mut o = Out { diags: Vec::new() };
    let top = env.top.filter(|t| env.index.ports(t).is_some());
    let mut sites: BTreeMap<String, Vec<(usize, usize, usize)>> = BTreeMap::new();
    let mut located: HashMap<String, (usize, String)> = HashMap::new();
    let mut seen: HashMap<String, usize> = HashMap::new();
    // (line, port, io type, start, end)
    let mut iobufs: Vec<(usize, String, String, usize, usize)> = Vec::new();
    let mut banks: HashMap<String, (usize, String)> = HashMap::new();
    let other = env.other.map(ldc_clocks).unwrap_or_default();
    for (ln, raw) in text.lines().enumerate() {
        let l = code(raw);
        let t = l.trim();
        if t.is_empty() {
            continue;
        }
        let norm: String = t.to_ascii_uppercase().split_whitespace().collect::<Vec<_>>().join(" ").replace(" ;", ";");
        if let Some(&first) = seen.get(&norm) {
            o.at(ln, 0, l.trim_end().len(), Sev::Warning, format!("duplicate of line {}", first + 1));
        } else {
            seen.insert(norm, ln);
        }
        if !t.ends_with(';') {
            o.at(ln, 0, l.trim_end().len(), Sev::Warning, "preference without `;`");
        }
        if let Some(c) = r.locate.captures(l) {
            let (pm, sm) = (c.get(1).unwrap(), c.get(2).unwrap());
            if let Some(top) = top {
                if let Some(p) = port_problem(env.index, top, pm.as_str()) {
                    o.at(ln, pm.start(), pm.end(), Sev::Error, p);
                }
            }
            let port = pm.as_str().to_ascii_lowercase();
            if let Some((prev, _)) = located.get(&port) {
                o.at(ln, pm.start(), pm.end(), Sev::Warning, format!("{} is already located on line {}", pm.as_str(), prev + 1));
            }
            located.insert(port, (ln, sm.as_str().to_ascii_uppercase()));
            let site = sm.as_str().to_ascii_uppercase();
            if let Some(pkg) = env.pkg {
                let known = pkg.pins.contains_key(&site) || pkg.pins.values().any(|p| p.site.eq_ignore_ascii_case(&site));
                if !known {
                    o.at(ln, sm.start(), sm.end(), Sev::Error, format!("{} has no pin {}", pkg.name, sm.as_str()));
                }
            }
            sites.entry(site).or_default().push((ln, sm.start(), sm.end()));
            continue;
        }
        if let Some(c) = r.iobuf.captures(l) {
            let pm = c.get(1).unwrap();
            if let Some(top) = top {
                if let Some(p) = port_problem(env.index, top, pm.as_str()) {
                    o.at(ln, pm.start(), pm.end(), Sev::Error, p);
                }
            }
            let attrs = c.get(2).unwrap();
            if let Some(t) = r.io_type.captures(attrs.as_str()) {
                let tm = t.get(1).unwrap();
                let (s, e) = (attrs.start() + tm.start(), attrs.start() + tm.end());
                if !crate::device::is_known_io_type(tm.as_str()) {
                    o.at(ln, s, e, Sev::Warning, format!("unknown IO_TYPE {} for ECP5", tm.as_str()));
                }
                iobufs.push((ln, pm.as_str().to_ascii_lowercase(), tm.as_str().to_ascii_uppercase(), s, e));
            }
            continue;
        }
        if let Some(c) = r.timing.captures(l) {
            let nm = c.get(3).unwrap();
            let kind = c[2].to_ascii_uppercase();
            if let Some(top) = env.top {
                if kind == "PORT" {
                    if top_known(env, top) {
                        if let Some(p) = port_problem(env.index, top, nm.as_str()) {
                            o.at(ln, nm.start(), nm.end(), Sev::Error, p);
                        }
                    }
                } else if top_known(env, top) {
                    match env.index.resolve_net(top, nm.as_str()) {
                        Err(e) => o.at(ln, nm.start(), nm.end(), Sev::Warning, format!("net {}: {e}", nm.as_str())),
                        Ok(_) => {
                            if let Some(n) = env.index.synth_name(top, nm.as_str()) {
                                o.at(ln, nm.start(), nm.end(), Sev::Warning, format!("{} is a port: after synthesis the net is named after what it connects to above, {n} (the tools would say it matches no net)", nm.as_str()));
                            }
                        }
                    }
                }
            }
            if !c[1].eq_ignore_ascii_case("MAXDELAY") {
                if let (Ok(v), Some(f_ldc)) = (c[4].parse::<f64>(), other.get(&nm.as_str().to_ascii_lowercase())) {
                    if let Some(f) = mhz(v, &c[5]) {
                        if (f - f_ldc).abs() > 1e-3 * f.max(*f_ldc) {
                            let vm = c.get(4).unwrap();
                            o.at(ln, vm.start(), c.get(5).unwrap().end(), Sev::Warning, format!("the LDC's create_clock says {f_ldc:.3} MHz ({:.3} ns)", 1e3 / f_ldc));
                        }
                    }
                }
            }
            continue;
        }
        if let Some(c) = r.usenet.captures(l).or_else(|| r.alias.captures(l).filter(|c| c.get(2).is_some())) {
            let nm = c.get(c.len() - 1).unwrap();
            if let Some(top) = env.top.filter(|t| top_known(env, t)) {
                match env.index.resolve_net(top, nm.as_str()) {
                    Err(e) => o.at(ln, nm.start(), nm.end(), Sev::Warning, format!("net {}: {e}", nm.as_str())),
                    Ok(_) => {
                        if let Some(n) = env.index.synth_name(top, nm.as_str()) {
                            o.at(ln, nm.start(), nm.end(), Sev::Warning, format!("{} is a port: after synthesis the net is named after what it connects to above, {n}", nm.as_str()));
                        }
                    }
                }
            }
            continue;
        }
        if let Some(c) = r.bank.captures(l) {
            banks.insert(c[1].to_string(), (ln, c[2].to_string()));
        }
    }
    // one site, one port
    for (site, uses) in &sites {
        if uses.len() > 1 {
            for &(ln, s, e) in uses {
                o.at(ln, s, e, Sev::Error, format!("site {site} is used {} times", uses.len()));
            }
        }
    }
    // IO standards: LVDS on true pairs, one VCCIO per bank
    if let Some(pkg) = env.pkg {
        let mut bank_v: BTreeMap<String, Vec<(usize, usize, usize, String, &'static str)>> = BTreeMap::new();
        for (ln, port, ty, s, e) in &iobufs {
            let Some((_, site)) = located.get(port) else { continue };
            let Some(pin) = pkg.pins.get(site).or_else(|| pkg.pins.values().find(|p| p.site.eq_ignore_ascii_case(site))) else { continue };
            let dir = env.top.map(|t| dir_of(env.index, t, port)).unwrap_or_default();
            let output = dir == "out" || dir == "inout";
            if ty == "LVDS" && output && !pin.true_lvds {
                o.at(*ln, *s, *e, Sev::Warning, format!("LVDS output on {} ({}): no true LVDS driver there", pin.name, pin.describe()));
            }
            if ty.starts_with("LVDS") && pin.diff.starts_with("Comp_OF") {
                o.at(*ln, *s, *e, Sev::Warning, format!("{} is the negative pin of its pair: locate the positive one", pin.name));
            }
            if output {
                if let Some(v) = crate::device::vccio_of(ty) {
                    bank_v.entry(pin.bank.clone()).or_default().push((*ln, *s, *e, ty.clone(), v));
                }
            }
        }
        for (bank, uses) in &bank_v {
            let mut vs: Vec<&str> = uses.iter().map(|u| u.4).collect();
            vs.sort();
            vs.dedup();
            if vs.len() > 1 {
                for (ln, s, e, ty, v) in uses {
                    o.at(*ln, *s, *e, Sev::Warning, format!("bank {bank} mixes VCCIO {} ({ty} needs {v} V)", vs.join(" / ")));
                }
            }
            if let Some((bl, bv)) = banks.get(bank) {
                for (ln, s, e, ty, v) in uses {
                    if bv.parse::<f64>().ok() != v.parse::<f64>().ok() {
                        o.at(*ln, *s, *e, Sev::Warning, format!("{ty} needs VCCIO {v} V, bank {bank} is {bv} V (line {})", bl + 1));
                    }
                }
            }
        }
    }
    // top ports without a pin (only when the file locates anything at all)
    if let (Some(top), false) = (top, located.is_empty()) {
        let missing = without_locate(env.index, top, &|n| located.contains_key(n));
        if !missing.is_empty() {
            let list: Vec<String> = missing.iter().take(6).cloned().collect();
            o.at(
                0,
                0,
                0,
                Sev::Info,
                format!("{} port bit(s) without LOCATE: {}{} (␣cl adds them)", missing.len(), list.join(", "), if missing.len() > 6 { ", …" } else { "" }),
            );
        }
    }
    o.diags.sort_by_key(|d| (d.line, d.col));
    o.diags
}

fn top_known(env: &Env, top: &str) -> bool {
    env.index.ports(top).is_some()
}

fn check_ldc(text: &str, env: &Env) -> Vec<Diag> {
    let r = rx();
    let mut o = Out { diags: Vec::new() };
    let top = env.top.filter(|t| top_known(env, t));
    // clock names first: get_clocks may come before the create_clock
    let mut clocks: HashMap<String, usize> = HashMap::new();
    for (ln, raw) in text.lines().enumerate() {
        let l = code(raw);
        if r.clock.is_match(l) {
            if let Some(c) = r.name.captures(l) {
                let m = c.get(1).or(c.get(2)).unwrap();
                if let Some(prev) = clocks.get(m.as_str()) {
                    o.at(ln, m.start(), m.end(), Sev::Error, format!("clock {} is already created on line {}", m.as_str(), prev + 1));
                } else {
                    clocks.insert(m.as_str().to_string(), ln);
                }
            }
        }
    }
    let lpf = env.other.map(lpf_clocks).unwrap_or_default();
    for (ln, raw) in text.lines().enumerate() {
        let l = code(raw);
        if l.trim().is_empty() {
            continue;
        }
        let is_clock = r.clock.is_match(l);
        if is_clock {
            match r.period.captures(l) {
                Some(c) => {
                    let m = c.get(1).unwrap();
                    let p: f64 = m.as_str().parse().unwrap_or(0.0);
                    if p <= 0.0 {
                        o.at(ln, m.start(), m.end(), Sev::Error, "the period must be positive");
                    }
                }
                None if l.trim_start().starts_with("create_clock") => o.at(ln, 0, l.trim_end().len(), Sev::Error, "create_clock without -period"),
                None => {}
            }
        }
        for g in r.getter.captures_iter(l) {
            let kind = &g[1];
            let Some(items) = g.get(2).or(g.get(3)) else { continue };
            // every name with its offset in the line
            let mut off = items.start();
            for it in items.as_str().split_whitespace() {
                let s = off + items.as_str()[off - items.start()..].find(it).unwrap_or(0);
                let e = s + it.len();
                off = e;
                if it.contains('*') || it.contains('?') {
                    continue;
                }
                match kind {
                    "get_ports" => {
                        if let Some(top) = top {
                            if let Some(p) = port_problem(env.index, top, it) {
                                // a whole vector is fine in SDC
                                if !p.contains("one preference per bit") {
                                    o.at(ln, s, e, Sev::Error, p);
                                }
                            }
                        }
                    }
                    "get_nets" => {
                        if let Some(top) = top {
                            if let Err(err) = env.index.resolve_net(top, it) {
                                o.at(ln, s, e, Sev::Warning, format!("net {it}: {err}"));
                            }
                        }
                    }
                    "get_clocks" if !clocks.contains_key(it) => {
                        let names: Vec<&String> = clocks.keys().take(4).collect();
                        o.at(ln, s, e, Sev::Error, format!("no clock {it} (created: {})", names.iter().map(|s| s.as_str()).collect::<Vec<_>>().join(", ")));
                    }
                    _ => {}
                }
                if is_clock && (kind == "get_ports" || kind == "get_nets") {
                    if let (Some(f_lpf), Some(p)) = (lpf.get(&it.to_ascii_lowercase()), r.period.captures(l).and_then(|c| c[1].parse::<f64>().ok())) {
                        if let Some(f) = mhz(p, "ns") {
                            if (f - f_lpf).abs() > 1e-3 * f.max(*f_lpf) {
                                o.at(ln, s, e, Sev::Warning, format!("the LPF's FREQUENCY says {f_lpf:.3} MHz ({:.3} ns), this is {p} ns", 1e3 / f_lpf));
                            }
                        }
                    }
                }
            }
        }
    }
    o.diags.sort_by_key(|d| (d.line, d.col));
    o.diags
}
