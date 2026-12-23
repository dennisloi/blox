//! What a build made of the design, whatever tools made it: what each clock
//! reaches, the paths that decide it, what each instance takes. Who reads
//! the reports: nextpnr.rs, and the addons for the tools they know
//! ([`Source`]). app/results.rs shows it: `:timing`, `:usage`, `:builds`, and
//! the slack on the rows.

use crate::design::Index;
use serde::{Deserialize, Serialize};
use std::path::{Path as File, PathBuf};

/// The reports of a build, and what reads them (only when one is new).
pub struct Source {
    /// those there are
    pub files: Vec<PathBuf>,
    pub read: fn(&[PathBuf]) -> Results,
}

#[derive(Clone, Debug, Default)]
pub struct Results {
    /// what made it: `nextpnr`
    pub tool: String,
    /// its names have a `.` between everything (yosys): [`Results::spell`]
    pub dotted: bool,
    pub timing: Option<(PathBuf, Timing)>,
    /// the instances, each after the one it is in; the first is the top
    pub instances: Option<(PathBuf, Vec<Instance>)>,
    pub totals: Option<(PathBuf, Vec<Total>)>,
}

impl Results {
    /// The names in blox's spelling, now that the design is known.
    pub fn spell(&mut self, idx: &Index, top: &str) {
        if !std::mem::take(&mut self.dotted) {
            return;
        }
        let own = |n: &mut String| *n = spelled(idx, top, n);
        for g in self.timing.iter_mut().flat_map(|t| &mut t.1.goals) {
            own(&mut g.name);
            for p in &mut g.paths {
                [&mut p.from, &mut p.to, &mut p.from_clock, &mut p.to_clock].into_iter().for_each(own);
            }
        }
        for (from, to, _) in self.timing.iter_mut().flat_map(|t| &mut t.1.unrelated) {
            own(from);
            own(to);
        }
        for i in self.instances.iter_mut().flat_map(|i| &mut i.1) {
            own(&mut i.path);
        }
    }
}

/// A path from one register (or pin) to another.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Path {
    /// ns to spare (below 0: too long)
    pub slack: f64,
    pub from: String,
    pub from_clock: String,
    pub to: String,
    pub to_clock: String,
    pub delay: f64,
    /// how much of it is wire, in %
    pub route: f64,
    pub levels: usize,
    /// its line in the report
    pub line: u32,
}

/// What is asked of the timing, for setup or for hold.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Goal {
    /// `clk125` of a clock's, any other as it is written
    pub name: String,
    /// as the report has it: the setup and the hold of one goal are the same
    pub text: String,
    pub clock: bool,
    pub hold: bool,
    /// how many paths were looked at (0: not said), and how many are too long
    pub scored: usize,
    pub errors: usize,
    /// MHz
    pub wanted: Option<f64>,
    pub reaches: Option<f64>,
    /// the worst first
    pub paths: Vec<Path>,
    pub line: u32,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Timing {
    pub goals: Vec<Goal>,
    /// (from, to, line): clocks between which nothing is checked
    pub unrelated: Vec<(String, String, u32)>,
    /// (`6 outputs`, what would do, line): what has no constraint
    pub loose: Vec<(String, String, u32)>,
}

/// An instance, with everything in it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Instance {
    /// in blox's spelling: `u_a/gen[0].u_b` ("" = the top)
    pub path: String,
    /// how deep: 0 = the top
    pub depth: usize,
    /// what it is one of: `bit_sync`
    pub unit: String,
    pub luts: usize,
    pub registers: usize,
    pub memories: usize,
    pub multipliers: usize,
    /// its line in the report
    pub line: u32,
}

/// (what, used, of how many)
pub type Total = (String, usize, usize);

impl Goal {
    pub fn slack(&self) -> Option<f64> {
        self.paths.iter().map(|p| p.slack).min_by(f64::total_cmp)
    }
}

pub fn plural(n: usize, what: &str) -> String {
    format!("{n} {what}{}", if n == 1 { "" } else { "s" })
}

/// `125`, `81.4`
pub fn mhz(f: f64) -> String {
    let s = format!("{f:.1}");
    s.strip_suffix(".0").map(str::to_string).unwrap_or(s)
}

/// `a/b/c/d` → `…/c/d`: an instance and its signal are enough to know it.
pub fn short(name: &str) -> String {
    let parts: Vec<&str> = name.split('/').collect();
    if parts.len() > 2 {
        format!("…/{}", parts[parts.len() - 2..].join("/"))
    } else {
        name.to_string()
    }
}

/// The instance both are in (with its `/`).
pub fn shared<'a>(a: &'a str, b: &str) -> &'a str {
    let same = a.char_indices().zip(b.chars()).take_while(|((_, x), y)| x == y).last().map_or(0, |((i, c), _)| i + c.len_utf8());
    &a[..a[..same].rfind('/').map_or(0, |i| i + 1)]
}

// ------------------------------------------------------ names of the netlist

/// `data_s__i62`, `cnt_2327`, `x_i0_i3`: without what the synthesis added.
fn shorter(name: &str) -> Option<&str> {
    let short = name.trim_end_matches(|c: char| c.is_ascii_digit());
    let short = short.strip_suffix('i').filter(|s| s.ends_with('_')).unwrap_or(short);
    let short = short.trim_end_matches('_');
    (short.len() < name.len() && !short.is_empty() && !short.ends_with(['/', '.']) && name[short.len()..].starts_with('_')).then_some(short)
}

/// Where a register of the netlist is declared.
#[derive(Clone, Debug, PartialEq)]
pub struct Place {
    /// `u_x/data_s`
    pub name: String,
    /// the entity it is in
    pub unit: String,
    /// `data_s`; empty: only the instance is known
    pub object: String,
    pub file: PathBuf,
    pub line: u32,
}

/// A register's name in the netlist (`u_x/data_s__i62`, `sync_reg_s_10`): the
/// signal of the source, or the variable (`p_main.cnt_v_12`); else the
/// instance it is in.
pub fn place_of(idx: &Index, top: &str, cell: &str, text: crate::clocks::Text) -> Option<Place> {
    let whole = crate::design::plain_name(cell);
    let names = || std::iter::successors(Some(whole.as_str()), |n| shorter(n));
    for name in names() {
        if let Ok((unit, sig)) = idx.resolve_net(top, name) {
            let arch = idx.archs.get(&unit).filter(|a| a.signals.iter().any(|s| s.name == sig.name));
            let file = arch.map(|a| a.file.clone()).or_else(|| idx.entities.get(&unit).map(|e| e.file.clone()))?;
            return Some(Place { name: name.to_string(), unit, object: sig.name, file, line: sig.line });
        }
    }
    let path = whole.rsplit_once('/').map_or("", |(p, _)| p);
    let unit = idx.unit_at(top, path)?;
    let arch = idx.archs.get(&unit)?;
    let source = text(&arch.file).unwrap_or_default();
    for name in names() {
        let word = name.rsplit(['/', '.']).next().unwrap_or("");
        let declares = |l: &str| {
            let l = l.trim_start().to_ascii_lowercase();
            l.strip_prefix("variable ").or_else(|| l.strip_prefix("signal ")).and_then(|r| r.split(':').next()).is_some_and(|n| n.split(',').any(|n| n.trim() == word))
        };
        if let Some(line) = source.lines().position(declares) {
            return Some(Place { name: name.to_string(), unit, object: word.to_string(), file: arch.file.clone(), line: line as u32 });
        }
    }
    let line = source.chars().take(arch.begin_pos.unwrap_or(0)).filter(|c| *c == '\n').count() as u32;
    (!path.is_empty()).then(|| Place { name: format!("in {path}"), unit, object: String::new(), file: arch.file.clone(), line })
}

/// A name with a `.` between everything (`u_a.gen:2.u_b.cnt_s`) in blox's
/// spelling: `u_a/gen[1].u_b/cnt_s`. (GHDL numbers the iterations of a
/// generate from 1, in the order of its range.)
pub fn spelled(idx: &Index, top: &str, name: &str) -> String {
    let mut parts: Vec<&str> = name.split('.').collect();
    let last = parts.pop().unwrap_or_default();
    let mut at = idx.root(top);
    let mut env = at.env.clone();
    let (mut path, mut scope) = (String::new(), String::new());
    let below = |path: &str, scope: &str, p: &str| if path.is_empty() { format!("{scope}{p}") } else { format!("{path}/{scope}{p}") };
    for p in parts {
        if let Some((label, n)) = p.split_once(':').and_then(|(l, n)| Some((l, n.parse::<usize>().ok()?))) {
            let i = match at.arch.and_then(|a| a.iteration(label, n, &env)) {
                Some((i, inside)) => {
                    env = inside;
                    i
                }
                None => n as i64,
            };
            scope.push_str(&format!("{label}[{i}]."));
            continue;
        }
        let inst = below(&path, &scope, p);
        match idx.place_at(top, &inst) {
            Some(place) => {
                (path, scope) = (inst, String::new());
                env = place.env.clone();
                at = place;
            }
            None => {
                scope.push_str(p);
                scope.push('.');
            }
        }
    }
    below(&path, &scope, last)
}

// --------------------------------------------------------- one build, another

/// What is kept of a build, to compare the next one with: a line of
/// `.blox/builds/history.jsonl`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Build {
    pub tool: String,
    /// when its reports were written: seconds since 1970, and as one reads it
    pub time: u64,
    pub when: String,
    /// `a1b2c3d`, `a1b2c3d+` with changes on top; empty: not known
    pub commit: String,
    pub goals: Vec<Reached>,
    pub totals: Vec<Total>,
    /// path, LUTs, registers, memories, multipliers
    pub instances: Vec<(String, usize, usize, usize, usize)>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Reached {
    pub name: String,
    pub clock: bool,
    pub wanted: Option<f64>,
    pub reaches: Option<f64>,
    pub setup: Option<f64>,
    pub hold: Option<f64>,
    /// paths too long, for setup and for hold
    pub errors: (usize, usize),
}

/// ` (+3.2)`; nothing when it is the same.
pub fn change(now: f64, before: f64) -> String {
    let d = format!("{:+.1}", now - before);
    if matches!(d.as_str(), "+0.0" | "-0.0") { String::new() } else { format!(" ({})", d.trim_end_matches(".0")) }
}

impl Build {
    pub fn of(r: &Results) -> Build {
        let mut goals: Vec<Reached> = Vec::new();
        for g in r.timing.iter().flat_map(|t| &t.1.goals) {
            let k = goals.iter().position(|x| x.name == g.name).unwrap_or_else(|| {
                goals.push(Reached { name: g.name.clone(), clock: g.clock, ..Default::default() });
                goals.len() - 1
            });
            let x = &mut goals[k];
            if g.hold {
                (x.hold, x.errors.1) = (g.slack(), g.errors);
            } else {
                (x.setup, x.errors.0, x.wanted, x.reaches) = (g.slack(), g.errors, g.wanted, g.reaches);
            }
        }
        Build {
            tool: r.tool.clone(),
            goals,
            totals: r.totals.iter().flat_map(|t| t.1.clone()).collect(),
            instances: r.instances.iter().flat_map(|i| &i.1).map(|i| (i.path.clone(), i.luts, i.registers, i.memories, i.multipliers)).collect(),
            ..Default::default()
        }
    }

    pub fn goal(&self, name: &str) -> Option<&Reached> {
        self.goals.iter().find(|g| g.name == name)
    }

    pub fn total(&self, what: &str) -> Option<usize> {
        self.totals.iter().find(|t| t.0 == what).map(|t| t.1)
    }

    /// `timing met`, `2 setup paths and 1 hold path fail`; nothing without a
    /// timing report.
    pub fn verdict(&self) -> Option<String> {
        let (setup, hold) = self.goals.iter().fold((0, 0), |(s, h), g| (s + g.errors.0, h + g.errors.1));
        let all: Vec<String> = [(setup, "setup path"), (hold, "hold path")].iter().filter(|x| x.0 > 0).map(|(n, w)| plural(*n, w)).collect();
        (!self.goals.is_empty()).then(|| if all.is_empty() { "timing met".into() } else { format!("{} {}", all.join(" and "), if setup + hold == 1 { "fails" } else { "fail" }) })
    }

    /// The clock with the least to spare.
    fn tightest(&self) -> Option<&Reached> {
        let room = |g: &&Reached| Some(g.reaches? / g.wanted.filter(|w| *w > 0.0)?);
        self.goals.iter().filter(|g| g.clock && room(g).is_some()).min_by(|a, b| room(a).unwrap_or(0.0).total_cmp(&room(b).unwrap_or(0.0)))
    }

    /// In a line, with what changed: `timing met · clk125 131.2 MHz (-4.1) ·
    /// 3845 LUTs (+120)`.
    pub fn said(&self, before: Option<&Build>) -> String {
        let mut out: Vec<String> = self.verdict().into_iter().collect();
        if let Some((g, r)) = self.tightest().and_then(|g| Some((g, g.reaches?))) {
            let was = before.and_then(|b| b.goal(&g.name)?.reaches).map(|b| change(r, b)).unwrap_or_default();
            out.push(format!("{} {} MHz{was}", short(&g.name), mhz(r)));
        }
        for what in ["LUTs", "registers"] {
            let Some(n) = self.total(what) else { continue };
            let was = before.and_then(|b| b.total(what)).map(|b| change(n as f64, b as f64)).unwrap_or_default();
            out.push(format!("{n} {what}{was}"));
        }
        out.join(" · ")
    }
}

/// Builds kept of a project.
const KEPT: usize = 50;

fn history(root: &File) -> PathBuf {
    root.join(".blox/builds/history.jsonl")
}

/// The builds of a project, the last one last. (A line that is none is
/// nobody's business: it stays where it is.)
pub fn builds(root: &File) -> Vec<Build> {
    let text = crate::vhdfile::text(&history(root)).unwrap_or_default();
    text.lines().filter_map(|l| serde_json::from_str(l).ok()).collect()
}

pub fn keep(root: &File, b: &Build) -> std::io::Result<()> {
    let f = history(root);
    let dir = f.parent().unwrap_or(root);
    std::fs::create_dir_all(dir)?;
    // (of this machine: not for the repository)
    let ignore = dir.join(".gitignore");
    if !ignore.exists() {
        std::fs::write(ignore, "*\n")?;
    }
    let old = match std::fs::read_to_string(&f) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(e),
    };
    let mut lines: Vec<&str> = old.lines().collect();
    let new = serde_json::to_string(b)?;
    lines.push(&new);
    let from = lines.len().saturating_sub(KEPT);
    std::fs::write(&f, lines[from..].join("\n") + "\n")
}
