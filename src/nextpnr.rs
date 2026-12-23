//! The report of nextpnr (`nextpnr-ecp5 --report report.json`, the same for
//! its other FPGAs): the worst path of each clock, and what is used.
//! `.blox/project.toml` says where it is: `reports = ["build/report.json"]`.

use crate::results::{Goal, Path, Results, Timing, Total};
use serde::Deserialize;
use std::collections::BTreeMap;
use std::path::PathBuf;

#[derive(Deserialize)]
struct Report {
    #[serde(default)]
    critical_paths: Vec<Critical>,
    #[serde(default)]
    fmax: BTreeMap<String, Fmax>,
    #[serde(default)]
    utilization: BTreeMap<String, Used>,
}

#[derive(Deserialize)]
struct Critical {
    from: String,
    to: String,
    path: Vec<Step>,
}

#[derive(Deserialize)]
struct Fmax {
    achieved: f64,
    constraint: f64,
}

#[derive(Deserialize)]
struct Used {
    available: usize,
    used: usize,
}

#[derive(Deserialize)]
struct Step {
    delay: f64,
    from: End,
    to: End,
    #[serde(default)]
    net: String,
    #[serde(rename = "type")]
    kind: String,
}

#[derive(Deserialize)]
struct End {
    cell: String,
}

/// `$glbnet$clk125$TRELLIS_IO_IN` -> `clk125`: a net without what nextpnr and
/// yosys put around its name.
pub fn net_name(net: &str) -> &str {
    let n = net.trim_start_matches("$glbnet$");
    let n = n.find("$TRELLIS_IO").or_else(|| n.find("$SB_IO")).or_else(|| n.find("$iob")).map_or(n, |i| &n[..i]);
    n.trim_start_matches('$')
}

/// `posedge $glbnet$clk125` -> (rising, `clk125`); an input or an output has
/// no clock.
fn edge(domain: &str) -> (bool, String) {
    match domain.split_once(' ') {
        Some((e, net)) => (e != "negedge", net_name(net).to_string()),
        None => (true, String::new()),
    }
}

/// The register a cell is, by the signal it holds: yosys names it
/// `<signal>_TRELLIS_FF_Q_3` (`_SB_DFF_Q`, `_DFF_Q`). Anything longer
/// (`x_LUT4_A_Z_…`) is a cell only found by the way from `x`: as it is.
pub fn register(cell: &str) -> &str {
    let plain = |s: &str| !["_LUT4_", "_TRELLIS_FF_", "_CCU2C_", "_SB_LUT4_", "_SB_CARRY_", "_PFUMX_", "_L6MUX21_"].iter().any(|k| s.contains(k));
    for kind in ["_TRELLIS_FF_Q", "_SB_DFF", "_DFF"] {
        if let Some((signal, _)) = cell.split_once(kind).filter(|(s, _)| plain(s)) {
            return signal;
        }
    }
    cell
}

fn path(c: &Critical, period: Option<f64>) -> Path {
    let ((rises, from_clock), (falls, to_clock)) = (edge(&c.from), edge(&c.to));
    let delay: f64 = c.path.iter().map(|s| s.delay).sum();
    let wire: f64 = c.path.iter().filter(|s| s.kind == "routing").map(|s| s.delay).sum();
    // what the register drives says more than what the register is called
    let out = c.path.iter().find(|s| s.kind == "routing").map(|s| s.net.as_str()).filter(|n| !n.contains("_TRELLIS_FF_Q") && !n.contains("_LUT4_"));
    let start = c.path.first().map_or("", |s| s.from.cell.as_str());
    let from = Some(register(start)).filter(|r| *r != start).or(out).unwrap_or(start);
    let to = c.path.last().map_or("", |s| s.to.cell.as_str());
    // from one edge to the other: half of it
    let room = period.map(|p| if rises == falls { p } else { p / 2.0 });
    Path {
        slack: room.map_or(0.0, |r| r - delay),
        from: net_name(from).to_string(),
        from_clock,
        to: net_name(register(to)).to_string(),
        to_clock,
        delay,
        route: if delay > 0.0 { 100.0 * wire / delay } else { 0.0 },
        levels: c.path.iter().filter(|s| s.kind == "logic").count(),
        line: 0,
    }
}

/// What the cells of a report are called elsewhere.
const CELLS: &[(&[&str], &str)] = &[
    (&["TRELLIS_COMB", "ICESTORM_LC", "LUT4", "OXIDE_COMB"], "LUTs"),
    (&["TRELLIS_FF", "DFF", "OXIDE_FF"], "registers"),
    (&["DP16KD", "ICESTORM_RAM", "BSRAM", "OXIDE_EBR"], "block RAMs"),
    (&["MULT18X18D", "ICESTORM_DSP"], "multipliers"),
    (&["EHXPLLL", "ICESTORM_PLL", "rPLL"], "PLLs"),
    (&["DCUA"], "DCUs"),
    (&["TRELLIS_IO", "SB_IO", "IOB"], "pins"),
];

pub fn read(text: &str) -> Result<(Timing, Vec<Total>), String> {
    let r: Report = serde_json::from_str(text).map_err(|e| e.to_string())?;
    let mut t = Timing::default();
    for (net, f) in &r.fmax {
        let period = (f.constraint > 0.0).then(|| 1000.0 / f.constraint);
        let name = net_name(net).to_string();
        let own = |c: &&Critical| c.from.ends_with(net.as_str()) && edge(&c.from).1 == name && edge(&c.to).1 == name;
        let mut paths: Vec<Path> = r.critical_paths.iter().filter(own).map(|c| path(c, period)).collect();
        paths.sort_by(|a, b| a.slack.total_cmp(&b.slack));
        t.goals.push(Goal { text: net.clone(), name, clock: true, errors: (f.achieved < f.constraint) as usize, wanted: Some(f.constraint), reaches: Some(f.achieved), paths, ..Default::default() });
    }
    for c in &r.critical_paths {
        let (from, to) = (edge(&c.from).1, edge(&c.to).1);
        if !from.is_empty() && !to.is_empty() && from != to && !t.unrelated.iter().any(|(f, x, _)| (f, x) == (&from, &to)) {
            t.unrelated.push((from, to, 0));
        }
    }
    let mut totals = Vec::new();
    for (cells, what) in CELLS {
        if let Some(u) = cells.iter().find_map(|c| r.utilization.get(*c)) {
            totals.push((what.to_string(), u.used, u.available));
        }
    }
    Ok((t, totals))
}

/// For [`crate::results::Source`]: the first of the files that is a report.
pub fn results(files: &[PathBuf]) -> Results {
    let mut out = Results { tool: "nextpnr".into(), dotted: true, ..Default::default() };
    for f in files {
        match crate::vhdfile::text(f).ok_or_else(|| "cannot be read".to_string()).and_then(|t| read(&t)) {
            Ok((t, totals)) if out.timing.is_none() => {
                out.timing = Some((f.clone(), t));
                out.totals = Some((f.clone(), totals));
            }
            Ok(_) => {}
            Err(e) => log_warn!("build", "{}: {e}", f.display()),
        }
    }
    out
}
