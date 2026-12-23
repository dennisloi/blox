//! A testbench for an entity: a signal per port, a constant per generic, the
//! clocks, the reset, the instance and a process for the test itself. With
//! VUnit's calls when the project uses it.

use crate::diagram::nets::{is_clock, is_reset};
use crate::doc::{Block, Doc, Node, NodeKind};
use crate::doxy;
use crate::project::Project;
use std::fmt::Write;
use std::path::{Path, PathBuf};

pub struct Setup {
    /// The library the entity is in (`work`, `test_lib`).
    pub library: String,
    pub vunit: bool,
    /// For the file's header, if the entity's file has one.
    pub author: String,
    /// `12/2026`
    pub date: String,
}

impl Setup {
    /// As the testbenches of the project of `file` (or those next to where
    /// this one goes) are: with VUnit or not, the library of their entities.
    pub fn of(file: &Path, project: Option<&Project>) -> Setup {
        let mut near: Vec<PathBuf> = project.map(|p| p.testbenches.iter().take(40).cloned().collect()).unwrap_or_default();
        if near.is_empty() {
            let there = file_of(file, "x");
            let dir = there.parent().and_then(|d| std::fs::read_dir(d).ok());
            near = dir.into_iter().flatten().flatten().map(|e| e.path()).filter(|f| f.to_string_lossy().ends_with("_tb.vhd")).take(40).collect();
        }
        let texts: Vec<String> = near.iter().filter_map(|f| crate::vhdfile::text(f)).collect();
        let today = crate::log::today();
        let mut day = today.split('-');
        let (year, month) = (day.next().unwrap_or(""), day.next().unwrap_or(""));
        let dir = file.parent().filter(|d| !d.as_os_str().is_empty()).unwrap_or(Path::new("."));
        Setup {
            library: library_in(&texts).unwrap_or_else(|| "work".into()),
            vunit: project.is_some_and(|p| p.vunit) || texts.iter().any(|t| t.to_ascii_lowercase().contains("vunit_lib")),
            author: crate::git::run(dir, &["config", "user.name"]).map(|n| n.trim().to_string()).unwrap_or_default(),
            date: format!("{month}/{year}"),
        }
    }
}

/// The testbenches of the entities in `file`, for the command line.
pub fn of_file(file: &Path) -> Vec<String> {
    let Some(text) = crate::vhdfile::text(file) else { return Vec::new() };
    let dir = file.parent().filter(|d| !d.as_os_str().is_empty()).unwrap_or(Path::new("."));
    let project = crate::project::find_root(dir).map(|r| Project::load(&r));
    let setup = Setup::of(file, project.as_ref());
    let root = crate::import::import(&text);
    let benches = (0..root.len()).filter_map(|i| write(&root, i, &setup));
    benches.map(|t| crate::compile::compile(&Doc { root: crate::import::import(&t), ..Default::default() }).text).collect()
}

pub fn name_of(entity: &str) -> String {
    format!("{entity}_tb")
}

/// Where the testbench of an entity in `file` goes: into `sim` next to its
/// `hdl` folder, else next to the file.
pub fn file_of(file: &Path, entity: &str) -> PathBuf {
    let name = format!("{}.vhd", name_of(entity));
    let dir = file.parent().unwrap_or(Path::new(""));
    let hdl = dir.file_name().is_some_and(|n| ["hdl", "rtl", "src"].iter().any(|w| n.eq_ignore_ascii_case(w)));
    match dir.parent().filter(|_| hdl) {
        Some(up) => up.join("sim").join(name),
        None => dir.join(name),
    }
}

/// What the testbenches of a project call the library of their entity.
pub fn library_in(texts: &[String]) -> Option<String> {
    let re = regex::Regex::new(r"(?im)^\s*\w+\s*:\s*entity\s+(\w+)\.\w+").expect("regex");
    let mut count: Vec<(String, usize)> = Vec::new();
    for t in texts {
        for c in re.captures_iter(t) {
            let lib = c[1].to_ascii_lowercase();
            match count.iter_mut().find(|(l, _)| *l == lib) {
                Some((_, n)) => *n += 1,
                None => count.push((lib, 1)),
            }
        }
    }
    count.into_iter().max_by_key(|(_, n)| *n).map(|(l, _)| l)
}

/// A port or a generic, one per name.
struct Item {
    name: String,
    mode: String,
    ty: String,
    default: String,
}

fn items(list: &[Node], id: &str, out: &mut Vec<Item>) {
    for n in list {
        let NodeKind::Block(b) = &n.kind else { continue };
        if b.tpl != id {
            // (a section with rows in it)
            b.bodies.iter().for_each(|l| items(l, id, out));
            continue;
        }
        let f = |i: usize| b.fields.get(i).map(|s| s.split_whitespace().collect::<Vec<_>>().join(" ")).unwrap_or_default();
        let (mode, ty, default) = if id == "port" { (f(1).to_ascii_lowercase(), f(2), f(3)) } else { (String::new(), f(1), f(2)) };
        for name in f(0).split(',').map(str::trim).filter(|n| !n.is_empty()) {
            out.push(Item { name: name.to_string(), mode: mode.clone(), ty: ty.clone(), default: default.clone() });
        }
    }
}

/// `rstn_i`, `aresetn`, `rst_n`: active at '0'.
fn active_low(reset: &str) -> bool {
    let n = reset.to_ascii_lowercase();
    let n = n.strip_suffix("_i").unwrap_or(&n);
    n.ends_with("rstn") || n.ends_with("resetn") || n.ends_with("_n") || n.ends_with("_ni") || n.starts_with("nrst") || n.starts_with("nreset") || n.contains("rst_n") || n.contains("rstn_") || n.contains("resetn_")
}

const VECTORS: &[&str] = &["std_logic_vector", "std_ulogic_vector", "unsigned", "signed", "bit_vector", "u_unsigned", "u_signed"];

/// The type without its range, lower case.
fn base(ty: &str) -> String {
    let t = ty.split(['(', ' ']).next().unwrap_or("").to_ascii_lowercase();
    t.rsplit('.').next().unwrap_or("").to_string()
}

fn is_bit(ty: &str) -> bool {
    ["std_logic", "std_ulogic", "bit"].contains(&base(ty).as_str())
}

/// What a signal or constant of type `ty` can start with; "" when its type
/// is not one of the usual ones.
fn zero(ty: &str) -> &'static str {
    match base(ty).as_str() {
        "std_logic" | "std_ulogic" | "bit" => "'0'",
        "boolean" => "false",
        "integer" | "natural" => "0",
        "positive" => "1",
        "real" => "0.0",
        "time" => "1 ns",
        "string" => "\"\"",
        b if VECTORS.contains(&b) => "(others => '0')",
        _ => "",
    }
}

/// `std_logic_vector` alone: a signal of it needs a range.
fn open_range(ty: &str) -> bool {
    VECTORS.contains(&base(ty).as_str()) && !ty.contains('(')
}

/// The period of a clock named after its frequency (`clk125_i`: 8 ns), else
/// 10 ns.
fn period(clock: &str) -> (String, String) {
    let digits: String = clock.chars().skip_while(|c| !c.is_ascii_digit()).take_while(|c| c.is_ascii_digit()).collect();
    let mhz = digits.parse::<u32>().ok().filter(|f| (5..=1000).contains(f)).unwrap_or(100);
    let ns = format!("{:.3}", 1000.0 / f64::from(mhz));
    let ns = ns.trim_end_matches('0').trim_end_matches('.');
    (format!("{ns} ns"), format!("{mhz} MHz"))
}

/// The testbench of the entity `root[at]`, as VHDL. None: that is no entity.
pub fn write(root: &[Node], at: usize, s: &Setup) -> Option<String> {
    let NodeKind::Block(e) = &root.get(at)?.kind else { return None };
    let entity = e.fields.first().map(|n| n.trim()).filter(|n| !n.is_empty() && e.tpl == "entity")?;
    let tb = name_of(entity);
    let (mut generics, mut ports) = (Vec::new(), Vec::new());
    items(&e.bodies[0], "generic", &mut generics);
    items(&e.bodies[1], "port", &mut ports);
    let input = |p: &&Item| matches!(p.mode.as_str(), "" | "in");
    let clocks: Vec<&Item> = ports.iter().filter(input).filter(|p| is_bit(&p.ty) && is_clock(&p.name)).collect();
    let resets: Vec<&Item> = ports.iter().filter(input).filter(|p| is_bit(&p.ty) && is_reset(&p.name) && !is_clock(&p.name)).collect();
    // one clock: `clk_period`, more: each its own
    let period_of = |c: &Item| match clocks.len() {
        1 => "clk_period".to_string(),
        _ => format!("{}_period", c.name.strip_suffix("_i").unwrap_or(&c.name)),
    };

    let mut o = header(root, entity, s);
    context(&mut o, &root[..at], s);
    let _ = writeln!(o, "entity {tb} is");
    if s.vunit {
        o.push_str("generic (\nrunner_cfg : string\n);\n");
    }
    let _ = writeln!(o, "end entity {tb};\n\narchitecture bench of {tb} is\n");

    for c in &clocks {
        let (t, f) = period(&c.name);
        let _ = writeln!(o, "constant {} : time := {t}; -- {f}", period_of(c));
    }
    if !clocks.is_empty() {
        o.push('\n');
    }
    for g in &generics {
        let (v, note) = if g.default.is_empty() { (zero(&g.ty), " -- the entity gives no default") } else { (g.default.as_str(), "") };
        let _ = writeln!(o, "constant {} : {}{};{note}", g.name, g.ty, with(v));
    }
    if !generics.is_empty() {
        o.push('\n');
    }
    // the inputs, then what the entity drives
    for driven in [false, true] {
        for p in ports.iter().filter(|p| matches!(p.mode.as_str(), "out" | "buffer") == driven) {
            let (ty, note) = if open_range(&p.ty) { (format!("{}(7 downto 0)", p.ty), " -- the entity leaves its range open") } else { (p.ty.clone(), "") };
            let v = if driven {
                ""
            } else if resets.iter().any(|r| r.name == p.name) {
                level(p, true)
            } else if !p.default.is_empty() {
                &p.default
            } else if p.mode == "inout" {
                match base(&p.ty).as_str() {
                    "std_logic" | "std_ulogic" => "'Z'",
                    b if VECTORS.contains(&b) && b != "bit_vector" => "(others => 'Z')",
                    _ => "",
                }
            } else {
                zero(&p.ty)
            };
            let _ = writeln!(o, "signal {} : {ty}{};{note}", p.name, with(v));
        }
        o.push('\n');
    }

    o.push_str("begin\n\n");
    for c in &clocks {
        let _ = writeln!(o, "{0} <= not {0} after {1} / 2;", c.name, period_of(c));
    }
    if s.vunit {
        o.push_str("\ntest_runner_watchdog(runner, 1 ms);\n");
    }
    let alone = if generics.is_empty() && ports.is_empty() { ";" } else { "" };
    let _ = writeln!(o, "\ndut : entity {}.{entity}{alone}", s.library);
    let map = |o: &mut String, word: &str, l: &[Item], end: &str| {
        let rows: Vec<String> = l.iter().map(|i| format!("{0} => {0}", i.name)).collect();
        let _ = writeln!(o, "{word} map (\n{}\n){end}", rows.join(",\n"));
    };
    if !generics.is_empty() {
        map(&mut o, "generic", &generics, if ports.is_empty() { ";" } else { "" });
    }
    if !ports.is_empty() {
        map(&mut o, "port", &ports, ";");
    }

    o.push_str("\nmain : process is\nbegin\n\n");
    if s.vunit {
        o.push_str("test_runner_setup(runner, runner_cfg);\n\n");
    }
    let wait = clocks.first().map_or("wait for 100 ns;".to_string(), |c| format!("wait for 10 * {};", period_of(c)));
    let edge = clocks.first().map(|c| format!("wait until rising_edge({});\n", c.name)).unwrap_or_default();
    if !resets.is_empty() {
        let _ = writeln!(o, "{wait}");
        for r in &resets {
            let _ = writeln!(o, "{} <= {};", r.name, level(r, false));
        }
        o.push_str(&edge);
        o.push('\n');
    }
    let _ = writeln!(o, "-- TODO: the test of {entity}\n{wait}\n");
    o.push_str(if s.vunit { "test_runner_cleanup(runner);\n" } else { "report \"done\";\nstd.env.finish;\n" });
    let _ = writeln!(o, "\nend process main;\n\nend architecture bench;");
    Some(o)
}

fn with(value: &str) -> String {
    if value.is_empty() { String::new() } else { format!(" := {value}") }
}

/// The level of a reset, on or off.
fn level(r: &Item, on: bool) -> &'static str {
    if active_low(&r.name) == on { "'0'" } else { "'1'" }
}

/// The libraries and packages: the entity's own, that its ports' types come
/// from, then VUnit's.
fn context(o: &mut String, before: &[Node], s: &Setup) {
    // (from the last unit on: a file can have several)
    let from = before.iter().rposition(|n| n.tpl().is_some_and(|t| matches!(t.id, "entity" | "architecture" | "package" | "pkgbody"))).map_or(0, |i| i + 1);
    let mut uses = vec!["ieee.std_logic_1164.all".to_string(), "ieee.numeric_std.all".to_string()];
    let mut libs = vec!["ieee".to_string(), s.library.clone()];
    let blocks = before[from..].iter().filter_map(|n| match &n.kind {
        NodeKind::Block(b) => Some(b),
        NodeKind::Raw(_) => None,
    });
    fn all<'a>(b: &'a Block, out: &mut Vec<&'a Block>) {
        out.push(b);
        for n in b.bodies.iter().flatten() {
            if let NodeKind::Block(b) = &n.kind {
                all(b, out);
            }
        }
    }
    let mut flat = Vec::new();
    blocks.for_each(|b| all(b, &mut flat));
    for b in flat {
        for x in b.fields.first().map_or("", |f| f).split(',').map(|x| x.split_whitespace().collect::<String>()).filter(|x| !x.is_empty()) {
            let into = match b.tpl.as_str() {
                "library" => &mut libs,
                "use" => &mut uses,
                _ => continue,
            };
            let x = match x.split_once('.') {
                Some((l, rest)) if l.eq_ignore_ascii_case("work") => format!("{}.{rest}", s.library),
                _ => x,
            };
            if !into.iter().any(|y| y.eq_ignore_ascii_case(&x)) {
                into.push(x);
            }
        }
    }
    for l in libs {
        let named = l.eq_ignore_ascii_case("work") || l.eq_ignore_ascii_case("std");
        let own: Vec<&String> = uses.iter().filter(|u| u.split('.').next().is_some_and(|x| x.eq_ignore_ascii_case(&l))).collect();
        if named && own.is_empty() {
            continue;
        }
        if !named {
            let _ = writeln!(o, "library {l};");
        }
        own.iter().for_each(|u| {
            let _ = writeln!(o, "use {u};");
        });
        o.push('\n');
    }
    if s.vunit {
        o.push_str("library vunit_lib;\ncontext vunit_lib.vunit_context;\n\n");
    }
}

/// The header of the entity's file (`@file`, `@brief`, … the licence) for
/// the testbench. Empty when it has none.
fn header(root: &[Node], entity: &str, s: &Setup) -> String {
    if !matches!(doxy::classify(root, 0), Some(doxy::Row::Head { file: Some(_) })) {
        return String::new();
    }
    let mut rows: Vec<Node> = Vec::new();
    // (the lines under a tag that is written anew go with it)
    let mut own = true;
    for (i, n) in root.iter().enumerate() {
        let Some(row) = doxy::classify(root, i) else { break };
        let NodeKind::Block(b) = &n.kind else { break };
        let text = b.fields[0].as_str();
        match row {
            doxy::Row::Tag { tag, .. } => {
                let value = match tag.as_str() {
                    "file" => Some(format!("{}.vhd", name_of(entity))),
                    "brief" => Some(format!("Testbench of {entity}")),
                    "date" => Some(s.date.clone()),
                    "author" => Some(s.author.clone()),
                    "details" => Some(String::new()),
                    _ => None,
                };
                own = value.is_none();
                match value {
                    None => rows.push(n.clone()),
                    Some(_) if tag == "details" => {}
                    Some(v) => {
                        // the values stay lined up
                        let old = doxy::tag_of(text).map_or("", |(_, v)| v);
                        let label = text.trim_end().strip_suffix(old).unwrap_or(text);
                        let gap = if label.ends_with(' ') { "" } else { " " };
                        rows.push(Node::block("comment", &[format!("{label}{gap}{v}").trim_end()], vec![]));
                    }
                }
            }
            doxy::Row::Cont { .. } if !own => {}
            doxy::Row::Blank if !own && rows.last().is_some_and(blank) => {}
            _ => {
                if matches!(row, doxy::Row::Rule) && rows.last().is_some_and(blank) {
                    rows.pop();
                }
                rows.push(n.clone());
            }
        }
    }
    rows.push(Node::raw(""));
    crate::compile::compile(&Doc { root: rows, ..Default::default() }).text + "\n"
}

fn blank(n: &Node) -> bool {
    matches!(&n.kind, NodeKind::Block(b) if b.fields.first().is_some_and(|f| f.trim().is_empty()))
}
