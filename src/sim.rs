//! Simulations: the testbench and the files it needs, compiled and run by
//! GHDL or NVC, into a waveform. A testbench of VUnit is run by VUnit.

use crate::order::File;
use crate::tasks::q;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// `[simulation]` of `.blox/project.toml`.
#[derive(Clone, Debug, Default, PartialEq, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    /// `ghdl`, `nvc`, or where one is
    pub simulator: Option<String>,
    /// `2008`, `93`, `2019`
    pub std: Option<String>,
    /// the simulation ends there at the latest: `100 us`
    pub stop: Option<String>,
    /// more options for the analysis
    pub options: String,
}

/// Until when one runs that nothing ends.
pub const LONGEST: &str = "1 ms";

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Tool {
    Ghdl,
    Nvc,
}

#[derive(Clone, Debug)]
pub struct Simulator {
    pub tool: Tool,
    pub exe: PathBuf,
}

/// What the program says about itself: does it run at all?
fn works(exe: &Path) -> Result<(), String> {
    let out = Command::new(exe).arg("--version").stdin(Stdio::null()).output().map_err(|e| format!("{}: {e}", exe.display()))?;
    let said = String::from_utf8_lossy(&out.stderr).lines().next().unwrap_or("it does not start").to_string();
    if out.status.success() { Ok(()) } else { Err(said) }
}

/// The simulator asked for (`$BLOX_SIMULATOR`, the project's), else the
/// first that is there and starts.
pub fn find(asked: Option<&str>) -> Result<Simulator, String> {
    let env = std::env::var("BLOX_SIMULATOR").ok().filter(|v| !v.is_empty());
    let of = |name: &str| -> Result<Simulator, String> {
        let exe = crate::tasks::program(name).ok_or_else(|| format!("{name}: not found"))?;
        let tool = if exe.file_name().is_some_and(|n| n.to_string_lossy().contains("nvc")) { Tool::Nvc } else { Tool::Ghdl };
        works(&exe)?;
        Ok(Simulator { tool, exe })
    };
    if let Some(name) = env.as_deref().or(asked) {
        return of(name).map_err(|e| format!("the simulator: {e}"));
    }
    let tried = ["ghdl", "nvc"].map(of);
    let why: Vec<String> = tried.iter().filter_map(|r| r.as_ref().err().cloned()).collect();
    tried.into_iter().find_map(|r| r.ok()).ok_or_else(|| format!("no simulator: {} (GHDL or NVC on the PATH, or [simulation] simulator in {})", why.join(" · "), crate::project::FILE))
}

/// `10 us`, `10us`: as the simulators take it.
pub fn time(text: &str) -> Option<String> {
    let t = text.trim().to_ascii_lowercase().replace(' ', "");
    let unit = t.trim_start_matches(|c: char| c.is_ascii_digit());
    let n = &t[..t.len() - unit.len()];
    let unit = if unit == "s" { "sec" } else { unit };
    (!n.is_empty() && ["fs", "ps", "ns", "us", "ms", "sec"].contains(&unit)).then(|| format!("{n}{unit}"))
}

/// A run to come.
pub struct Run<'a> {
    pub simulator: &'a Simulator,
    /// the testbench, and its library
    pub top: &'a str,
    pub library: &'a str,
    pub files: Vec<File>,
    /// where everything it makes goes
    pub dir: &'a Path,
    pub stop: &'a str,
    pub config: &'a Config,
}

/// The files in runs of one library.
fn by_library(files: &[File]) -> Vec<(&str, Vec<&Path>)> {
    let mut out: Vec<(&str, Vec<&Path>)> = Vec::new();
    for f in files {
        match out.last_mut().filter(|(l, _)| *l == f.library) {
            Some((_, l)) => l.push(&f.path),
            None => out.push((&f.library, vec![&f.path])),
        }
    }
    out
}

fn quoted(p: &Path) -> String {
    q(&p.display().to_string())
}

impl Run<'_> {
    /// The file with the waveform.
    pub fn wave(&self) -> PathBuf {
        self.dir.join(if self.simulator.tool == Tool::Ghdl { "wave.ghw" } else { "wave.vcd" })
    }

    fn std(&self) -> &str {
        let s = self.config.std.as_deref().unwrap_or("2008");
        match (self.simulator.tool, s) {
            (Tool::Ghdl, "2008") => "08",
            (Tool::Ghdl, "2019") => "19",
            (Tool::Ghdl, "1993") => "93",
            (Tool::Nvc, "08") => "2008",
            (Tool::Nvc, "93") => "1993",
            _ => s,
        }
    }

    /// The commands, for the shell, in `dir`.
    pub fn script(&self) -> String {
        let (exe, std, top) = (quoted(&self.simulator.exe), self.std(), q(self.top));
        let mut o = format!("#!/bin/sh\n# The simulation of {}: blox writes this file (:simulate), and it can be\n# run by itself too.\nset -e\ncd {}\n", self.top, quoted(self.dir));
        let options = if self.config.options.is_empty() { String::new() } else { format!(" {}", self.config.options) };
        let list = |f: &[&Path]| f.iter().map(|f| format!(" \\\n  {}", quoted(f))).collect::<String>();
        match self.simulator.tool {
            Tool::Ghdl => {
                o += "rm -f ./*.cf ./*.o wave.ghw\n";
                for (l, f) in by_library(&self.files) {
                    o += &format!("{exe} -a --std={std} -frelaxed -fsynopsys --work={l} -P.{options}{}\n", list(&f));
                }
                o += &format!("{exe} --elab-run --std={std} -frelaxed -fsynopsys --work={} -P. {top} --wave=wave.ghw --stop-time={} --ieee-asserts=disable-at-0\n", self.library, self.stop);
            }
            Tool::Nvc => {
                let nvc = |l: &str| format!("{exe} --messages=compact --std={std} --work={l} -L. --ieee-warnings=off-at-0");
                let mut libraries: Vec<&str> = self.files.iter().map(|f| f.library.as_str()).collect();
                libraries.sort_unstable();
                libraries.dedup();
                o += &format!("rm -rf wave.vcd {}\n", libraries.join(" "));
                for (l, f) in by_library(&self.files) {
                    o += &format!("{} -a --relaxed{options}{}\n", nvc(l), list(&f));
                }
                o += &format!("{} -e {top} -r --format=vcd --wave=wave.vcd --dump-arrays=64 --stop-time={} {top}\n", nvc(self.library), self.stop);
            }
        }
        o
    }

    /// The same through VUnit: a run script for this testbench alone.
    /// (NVC's has the waveform of the last test: VUnit asks it for none.)
    pub fn vunit(&self) -> String {
        let py = |s: &str| format!("{s:?}");
        let mut o = format!("# The simulation of {}: blox writes this file (:simulate).\nfrom vunit import VUnit\n\nvu = VUnit.from_argv()\nif hasattr(vu, \"add_vhdl_builtins\"):\n    try:\n        vu.add_vhdl_builtins()\n    except Exception:  # (already there: before VUnit 5)\n        pass\n", self.top);
        let mut libraries: Vec<&str> = self.files.iter().map(|f| f.library.as_str()).collect();
        libraries.sort_unstable();
        libraries.dedup();
        for l in &libraries {
            o += &format!("vu.add_library({})\n", py(l));
        }
        for f in &self.files {
            o += &format!("vu.library({}).add_source_file({})\n", py(&f.library), py(&f.path.display().to_string()));
        }
        o += &match self.simulator.tool {
            Tool::Ghdl => "vu.add_compile_option(\"ghdl.a_flags\", [\"-frelaxed\", \"-fsynopsys\"])\nvu.set_sim_option(\"ghdl.elab_flags\", [\"-frelaxed\", \"-fsynopsys\"])\nvu.set_sim_option(\"ghdl.sim_flags\", [\"--ieee-asserts=disable-at-0\"])\n".to_string(),
            Tool::Nvc => format!("vu.add_compile_option(\"nvc.a_flags\", [\"--relaxed\"])\nvu.set_sim_option(\"nvc.sim_flags\", [\"--format=vcd\", {}, \"--dump-arrays=64\"])\n", py(&format!("--wave={}", self.dir.join("wave.vcd").display()))),
        };
        o + "vu.main()\n"
    }
}

/// The waveforms VUnit left under `out`: (the test, its file).
pub fn vunit_waves(out: &Path) -> Vec<(String, PathBuf)> {
    let tests = out.join("test_output");
    let names = std::fs::read_to_string(tests.join("test_name_to_path_mapping.txt")).unwrap_or_default();
    let name = |dir: &str| names.lines().find_map(|l| l.strip_prefix(dir)?.strip_prefix(' ').map(|n| n.trim().to_string())).unwrap_or_else(|| dir.to_string());
    let mut found: Vec<(String, PathBuf)> = Vec::new();
    for d in std::fs::read_dir(&tests).into_iter().flatten().flatten() {
        let dir = d.file_name().to_string_lossy().to_string();
        for f in ["ghdl/wave.ghw", "ghdl/wave.vcd", "nvc/wave.vcd", "nvc/wave.fst", "nvc/wave.ghw"] {
            let f = d.path().join(f);
            if f.is_file() {
                found.push((name(&dir), f));
            }
        }
    }
    found.sort();
    found
}
