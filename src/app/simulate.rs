//! `:simulate`: the testbench of the entity here is compiled and run, and
//! its waveform opened (sim.rs has the commands).

use super::picker::{PickAct, PickItem};
use super::views::ViewId;
use super::{App, Mode};
use crate::order::{self, Files};
use crate::sim::{self, Run, Tool};
use crate::tasks::{q, Kind, MSev, Spec};
use crate::wave::WaveData;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// The simulation that runs, or ran last.
pub struct Simulation {
    /// its task
    task: usize,
    /// the testbench (lower case)
    top: String,
    from: SystemTime,
    /// its waveform, or the folder where VUnit leaves one for each test
    wave: PathBuf,
    vunit: bool,
    /// it ends there at the latest
    stop: String,
}

impl App {
    /// The testbenches whose design has `unit` in it, the nearest first: the
    /// entities without ports.
    pub(crate) fn benches_of(&mut self, unit: &str) -> Vec<String> {
        let unit = unit.to_ascii_lowercase();
        let idx = self.ws.index();
        let bench = |u: &str| idx.entities.get(u).is_some_and(|e| e.ports.is_empty() && !e.component);
        if bench(&unit) {
            return vec![unit];
        }
        let mut found: Vec<(bool, usize, String)> = Vec::new();
        for b in idx.archs.keys().filter(|b| bench(b)) {
            // (how far down it is; its own by name first)
            if let Some(depth) = idx.instance_paths(b, &unit).iter().map(|p| p.matches('/').count()).min() {
                let own = *b == crate::testbench::name_of(&unit) || *b == format!("tb_{unit}");
                found.push((!own, depth, b.clone()));
            }
        }
        found.sort();
        found.into_iter().map(|f| f.2).collect()
    }

    /// `:simulate [testbench] [time]`
    pub(crate) fn simulate(&mut self, arg: Option<&str>) {
        if !self.save_for_task() {
            return;
        }
        let words: Vec<&str> = arg.unwrap_or("").split_whitespace().collect();
        // `10 us` at the end, or `10us`
        let (stop, name) = match words[..] {
            [ref n @ .., a, b] if sim::time(&format!("{a}{b}")).is_some() => (sim::time(&format!("{a}{b}")), n.first().copied()),
            [ref n @ .., a] if sim::time(a).is_some() => (sim::time(a), n.first().copied()),
            _ => (None, words.first().copied()),
        };
        let benches = match name {
            Some(n) if self.ws.index().entities.contains_key(&n.to_ascii_lowercase()) => vec![n.to_ascii_lowercase()],
            Some(n) => return self.error(format!("no entity {n} in the project")),
            None => {
                let Some(unit) = self.unit_here() else { return self.error("no entity in this file") };
                let mut b = self.benches_of(&unit);
                if b.is_empty() {
                    return self.error(format!("no testbench has {unit} in it: :testbench (␣BT) makes one"));
                }
                // the one that ran last, again
                if let Some(last) = self.simulation.as_ref().map(|s| s.top.clone()).filter(|l| b.contains(l)) {
                    b = vec![last];
                }
                b
            }
        };
        let [top] = &benches[..] else {
            let time = stop.map(|t| format!(" {t}")).unwrap_or_default();
            let items = benches.iter().map(|b| PickItem { label: b.clone(), detail: self.ws.index_now().entities[b].file.display().to_string(), tag: None, act: PickAct::Cmd(format!("simulate {b}{time}")) }).collect();
            return self.open_picker("which testbench", items);
        };
        match self.simulation_of(top, stop) {
            Ok((spec, s)) => {
                let task = self.tasks.list.len();
                self.start_task(spec);
                if self.tasks.list.len() > task {
                    self.simulation = Some(Simulation { task, ..s });
                }
            }
            Err(e) => self.error(e),
        }
    }

    /// The entity of the architecture the cursor is in, or the one it is on.
    pub(crate) fn unit_here(&self) -> Option<String> {
        use crate::doc::NodeKind;
        let field = |i: usize, f: usize| match &self.doc.root[i].kind {
            NodeKind::Block(b) => Some(b.fields.get(f)?.trim().to_string()).filter(|n| !n.is_empty()),
            NodeKind::Raw(_) => None,
        };
        let (e, a) = self.current_unit();
        a.and_then(|a| field(a, 1)).or_else(|| e.and_then(|e| field(e, 0)))
    }

    fn simulation_of(&mut self, top: &str, stop: Option<String>) -> Result<(Spec, Simulation), String> {
        let idx = self.ws.index();
        let entity = idx.entities.get(top).ok_or("no such testbench")?;
        let (file, vunit) = (entity.file.clone(), entity.generics.iter().any(|g| g.name == "runner_cfg"));
        let mut own: Vec<PathBuf> = idx.entities.values().map(|e| e.file.clone()).collect();
        own.sort();
        let project = self.ws.project.clone();
        let (root, config, library) = match &project {
            Some(p) => (p.root.clone(), p.simulation.clone(), p.library.clone()),
            None => (file.parent().unwrap_or(Path::new(".")).to_path_buf(), Default::default(), String::new()),
        };
        // the project's last: of a unit there twice, what is built
        own.extend(project.iter().flat_map(|p| p.vhdl_files().into_iter().chain(p.built_files())));
        let mut seen = std::collections::HashSet::new();
        let mut own: Vec<PathBuf> = own.into_iter().rev().map(|f| crate::workspace::canon(&f)).filter(|f| f.is_file() && seen.insert(f.clone())).collect();
        own.reverse();
        let simulator = sim::find(config.simulator.as_deref())?;

        let libraries = crate::addon::vendor_libraries();
        let text = crate::vhdfile::text(&file).unwrap_or_default();
        let library = order::library_named(&text, &libraries).unwrap_or(if library.is_empty() || library == "defaultlib" { "work".into() } else { library.to_ascii_lowercase() });
        // (`work` is what the library in use is called: not a name of one)
        let library = if library == "work" { "project".into() } else { library };
        let files = order::needed(&Files { own, libraries, text: &|f| crate::vhdfile::text(f) }, top, &library);
        if files.is_empty() {
            return Err(format!("{top}: its file is not there"));
        }
        let stop = match (stop, &config.stop) {
            (Some(s), _) => s,
            (None, Some(s)) => sim::time(s).ok_or_else(|| format!("{}: [simulation] stop = {s:?} is not a time (\"100 us\")", crate::project::FILE))?,
            (None, None) => sim::time(sim::LONGEST).unwrap_or_default(),
        };
        let dir = root.join(".blox/sim").join(top);
        let bad = |e: std::io::Error| format!("{}: {e}", dir.display());
        std::fs::create_dir_all(&dir).map_err(bad)?;
        // nothing of it is the project's
        std::fs::write(root.join(".blox/sim/.gitignore"), "*\n").map_err(bad)?;
        let files = distinct(files, &dir).map_err(bad)?;
        let run = Run { simulator: &simulator, top, library: &library, files, dir: &dir, stop: &stop, config: &config };
        let mut env = Vec::new();
        let (cmd, wave) = if vunit {
            let script = dir.join("run.py");
            std::fs::write(&script, run.vunit()).map_err(bad)?;
            let (name, var) = if simulator.tool == Tool::Ghdl { ("ghdl", "VUNIT_GHDL_PATH") } else { ("nvc", "VUNIT_NVC_PATH") };
            env.push(("VUNIT_SIMULATOR".to_string(), name.to_string()));
            env.extend(simulator.exe.parent().map(|d| (var.to_string(), d.display().to_string())));
            let out = dir.join("vunit_out");
            let wave = if simulator.tool == Tool::Ghdl { " --gtkwave-fmt ghw" } else { "" };
            let _ = std::fs::remove_dir_all(out.join("test_output"));
            (format!("python3 {} -o {}{wave} --no-color", q(&script.display().to_string()), q(&out.display().to_string())), if simulator.tool == Tool::Ghdl { out } else { run.wave() })
        } else {
            let script = dir.join("run.sh");
            std::fs::write(&script, run.script()).map_err(bad)?;
            (format!("sh {}", q(&script.display().to_string())), run.wave())
        };
        let spec = Spec { name: format!("simulation of {top}"), kind: Kind::Simulation, cmd, cwd: root, env, before: None, then: None };
        Ok((spec, Simulation { task: 0, top: top.into(), from: SystemTime::now(), wave, vunit: vunit && simulator.tool == Tool::Ghdl, stop }))
    }

    /// The task of a simulation ended: its waveform, also when a check in it
    /// failed (with the cursor there).
    pub(crate) fn simulated(&mut self, task: usize) {
        let Some(s) = self.simulation.as_ref().filter(|s| s.task == task) else { return };
        let new = |f: &Path| std::fs::metadata(f).and_then(|m| m.modified()).is_ok_and(|t| t >= s.from);
        let (wave, vunit) = (s.wave.clone(), s.vunit);
        if !vunit {
            // (none: it did not get that far, which was said)
            if new(&wave) {
                self.show_simulation(&wave);
            }
            return;
        }
        let log = &self.tasks.list[task].lines;
        let waves: Vec<(String, PathBuf)> = sim::vunit_waves(&wave).into_iter().filter(|(_, f)| new(f)).collect();
        let failed = |test: &str| log.iter().any(|l| l.trim_start().starts_with("fail") && l.split_whitespace().nth(1) == Some(test));
        match &waves[..] {
            [] => {
                if log.iter().any(|l| l.contains("No module named 'vunit'")) {
                    self.error("the testbench is VUnit's, and python3 does not have it (pip install vunit_hdl)");
                }
            }
            [(_, f)] => self.show_simulation(&f.clone()),
            _ => {
                let mut items: Vec<PickItem> = waves
                    .iter()
                    .map(|(t, f)| PickItem { label: t.clone(), detail: String::new(), tag: failed(t).then_some("FAIL"), act: PickAct::Cmd(format!("wave {}", f.display())) })
                    .collect();
                items.sort_by_key(|i| i.tag.is_none());
                if self.busy_typing() {
                    return self.info("the simulations are in: :simulate waves lists them");
                }
                self.open_picker("the waveform of which test", items);
            }
        }
    }

    /// The simulation was still running when its time was over.
    fn cut(&self, w: &WaveData) -> Option<String> {
        let s = self.simulation.as_ref()?;
        let log = &self.tasks.list.get(s.task)?.lines;
        let end = w.samples.last()?.t.checked_mul(w.fs?)?;
        (log.iter().any(|l| l.contains("--stop-time @")) || Some(end) == time_of(&s.stop)).then(|| s.stop.clone())
    }

    fn busy_typing(&self) -> bool {
        self.mode != Mode::Normal || self.typed_line().is_some()
    }

    /// The waveform of a simulation: at the time of the first check that
    /// failed. The one shown before it was run again: where it was, as it was
    /// (closed, too: the values in the code are the new ones).
    pub(crate) fn show_simulation(&mut self, file: &Path) {
        let w = match crate::wave::read(file) {
            Ok(w) if !w.samples.is_empty() => w,
            Ok(_) => return self.error("the simulation changed nothing: its waveform is empty"),
            Err(e) => return self.error(e),
        };
        let failed = self.simulation.as_ref().and_then(|s| self.tasks.list.get(s.task)).and_then(|t| t.messages.iter().find(|m| m.sev == MSev::Error && m.tool == "simulation")).and_then(|m| Some((m.msg.clone(), sample_at(&w, time_of(&m.msg)?))));
        let said = self.msg.clone().map(|(m, bad)| match self.cut(&w) {
            Some(at) if !bad => (format!("{m} · stopped at {at}, nothing ended it before (:simulate 10 us: later)"), bad),
            _ => (m, bad),
        });
        let same = |v: &super::waveview::WaveView| v.raw.source == w.source;
        let hidden = self.wave.is_none();
        if let Some(v) = self.wave.as_mut().or(self.wave_kept.as_mut()).filter(|v| same(v)) {
            let at = v.data.samples.get(v.cursor).map_or(0, |s| s.t);
            let cursor = sample_at(&w, at);
            v.set_data(w);
            v.marks = [None, None];
            v.cursor = failed.as_ref().map_or(cursor, |f| f.1);
            v.follow();
            if hidden {
                self.unkeep_wave();
                self.wave_types();
                self.wave_kept = self.wave.take();
                return self.info(format!("{} · the values are the new ones · ␣Bw: the waveform", said.map(|m| m.0).unwrap_or_default()));
            }
            self.wave_types();
        } else {
            let hide = self.busy_typing();
            self.open_wave(w);
            if let (Some(v), Some((_, k))) = (self.wave.as_mut(), &failed) {
                v.cursor = *k;
                v.off = k.saturating_sub(v.span() / 2);
            }
            if hide {
                self.close_view(ViewId::Wave);
                self.info("the simulation is in: ␣Bw shows it");
            }
        }
        match failed {
            Some((m, _)) => self.error(m),
            None => self.msg = said.filter(|m| !m.1).or_else(|| self.msg.take()),
        }
    }
}

/// `… (30ns)`, `30ns+0: …`: the time of a message, in femtoseconds.
fn time_of(msg: &str) -> Option<u64> {
    let re = regex::Regex::new(r"(?:^|\()(\d+)(fs|ps|ns|us|ms|sec)\b").ok()?;
    let c = re.captures_iter(msg).last()?;
    let unit = ["fs", "ps", "ns", "us", "ms", "sec"].iter().position(|u| *u == &c[2])?;
    c[1].parse::<u64>().ok()?.checked_mul(1000u64.pow(unit as u32))
}

/// The last sample not after a time in femtoseconds (that of its `t`, when
/// it has none).
fn sample_at(w: &WaveData, t: u64) -> usize {
    let fs = w.fs.unwrap_or(1).max(1);
    w.samples.partition_point(|s| s.t.saturating_mul(fs) <= t).saturating_sub(1)
}

/// Two files with the same name in one library would write the same object
/// file: the second one under a name of its own, a link.
fn distinct(mut files: Vec<order::File>, dir: &Path) -> std::io::Result<Vec<order::File>> {
    let mut seen = std::collections::HashMap::new();
    for f in &mut files {
        let Some(stem) = f.path.file_stem().map(|s| s.to_string_lossy().to_string()) else { continue };
        let n = seen.entry(stem.clone()).or_insert(0);
        *n += 1;
        if *n > 1 {
            let link = dir.join(format!("{stem}~{n}.vhd"));
            let _ = std::fs::remove_file(&link);
            std::os::unix::fs::symlink(&f.path, &link)?;
            f.path = link;
        }
    }
    Ok(files)
}
