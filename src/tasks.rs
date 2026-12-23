//! Background tasks: the project's commands (build, test ...), programming,
//! git, run as child processes; their output streams into a log pane and
//! their messages (GHDL and gcc's `f.vhd:3:5: ...`, ModelSim's
//! `** Error: f.vhd(3): ...`, an addon's) become problems mapped to the rows
//! of the files.

use regex::Regex;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Instant;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Build,
    Test,
    Simulation,
    /// programming the board (openFPGALoader, a board addon): run right
    /// after a build, its output goes on in the build's log
    Program,
    Other,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum MSev {
    Info,
    Warning,
    Error,
}

#[derive(Clone, Debug)]
pub struct Message {
    pub sev: MSev,
    /// the tool (`vsim`, `vunit` ...)
    pub tool: String,
    pub file: Option<PathBuf>,
    /// 0-based
    pub line: u32,
    pub msg: String,
    /// index of the log line
    pub at: usize,
}

pub struct Task {
    pub id: usize,
    pub name: String,
    pub cmd: String,
    pub kind: Kind,
    pub lines: Vec<String>,
    pub messages: Vec<Message>,
    pub running: bool,
    pub status: Option<i32>,
    pub started: Instant,
    pub secs: f64,
    pub summary: String,
    pid: Arc<Mutex<Option<u32>>>,
    /// when a stop was asked (SIGTERM sent; SIGKILL follows if it lingers)
    pub stop_at: Option<Instant>,
    killed: bool,
    /// run when this one succeeds (a chain: build, program)
    pub then: Option<Box<Spec>>,
    /// how long the last successful run of the same command took (s)
    pub estimate: Option<f64>,
    /// its last step loads the FPGA
    pub loads: bool,
    /// the command and where it runs: the key of its durations
    key: String,
}

/// What to run.
#[derive(Clone, Debug)]
pub struct Spec {
    pub name: String,
    pub kind: Kind,
    /// a shell command line (bash -c)
    pub cmd: String,
    pub cwd: PathBuf,
    pub env: Vec<(String, String)>,
    /// done in-process before the command runs
    pub before: Option<Prep>,
    pub then: Option<Box<Spec>>,
}

#[derive(Clone, Debug)]
pub enum Prep {
    /// a step of an addon
    #[allow(dead_code)]
    Addon(crate::addon::Prep),
    /// `detect` (`openFPGALoader <cable> --detect`) must
    /// find this IDCODE first
    /// (`note`: about the plug, for when nothing answers)
    CheckIdcode { detect: String, cable: String, idcode: String, note: Option<String> },
}

pub enum Msg {
    Line(usize, String),
    Done(usize, Option<i32>),
}

pub struct Tasks {
    pub list: Vec<Task>,
    tx: Sender<Msg>,
    rx: Receiver<Msg>,
    /// project root (to resolve file names in messages)
    pub root: Option<PathBuf>,
    /// project files, to map stale absolute paths (a moved project)
    pub files: Vec<PathBuf>,
}

impl Default for Tasks {
    fn default() -> Self {
        let (tx, rx) = channel();
        Tasks { list: Vec::new(), tx, rx, root: None, files: Vec::new() }
    }
}

struct Rx {
    modelsim: Regex,
    gcc: Regex,
    /// GHDL running: `f.vhd:12:5:@30ns:(assertion error): …`
    ghdl: Regex,
    vunit: Regex,
    /// yosys, nextpnr and others: `ERROR: …`, `Warning: …`
    plain: Regex,
}

fn rx() -> &'static Rx {
    static R: OnceLock<Rx> = OnceLock::new();
    R.get_or_init(|| Rx {
        modelsim: Regex::new(r"^\*\* (Error|Warning|Fatal|Note)(?: \([^)]*\))?: (?:(\S+?\.vhdl?)\((\d+)\):\s*)?(.*)$").unwrap(),
        gcc: Regex::new(r"^(\S+?\.(?:vhdl?|lpf|ldc)):(\d+):(?:\d+:)?\s*(error|warning|note|failure|fatal)?:?\s*(.*)$").unwrap(),
        ghdl: Regex::new(r"^(\S+?\.vhdl?):(\d+):\d+:(@\S+?):\((?:report|assertion) (note|warning|error|failure)\): (.*)$").unwrap(),
        vunit: Regex::new(r"^(pass|fail|skipped)\s+(\S+)").unwrap(),
        plain: Regex::new(r"^(?i:(error|warning)): (\S.*)$").unwrap(),
    })
}

/// Messages of one log line.
pub fn parse_line(l: &str, at: usize) -> Option<Message> {
    if let Some(m) = crate::addon::parse_line(l, at) {
        return Some(m);
    }
    let r = rx();
    if let Some(c) = r.modelsim.captures(l) {
        let sev = match &c[1] {
            "Error" | "Fatal" => MSev::Error,
            "Warning" => MSev::Warning,
            _ => MSev::Info,
        };
        return Some(Message {
            sev,
            tool: "vsim".into(),
            file: c.get(2).map(|m| PathBuf::from(m.as_str())),
            line: c.get(3).and_then(|m| m.as_str().parse::<u32>().ok()).map(|n| n.saturating_sub(1)).unwrap_or(0),
            msg: c[4].trim().to_string(),
            at,
        });
    }
    let sev = |word: &str| match word {
        "note" => MSev::Info,
        "warning" => MSev::Warning,
        _ => MSev::Error,
    };
    if let Some(c) = r.ghdl.captures(l) {
        let line = c[2].parse::<u32>().unwrap_or(1).saturating_sub(1);
        return Some(Message { sev: sev(&c[4]), tool: "simulation".into(), file: Some(PathBuf::from(&c[1])), line, msg: format!("{} ({})", c[5].trim(), c[3].trim_start_matches('@')), at });
    }
    if let Some(c) = r.gcc.captures(l) {
        // (NVC running: `30ns+0: …`)
        let running = c[4].split_once('+').is_some_and(|(t, _)| t.starts_with(|c: char| c.is_ascii_digit()) && t.ends_with('s'));
        return Some(Message {
            sev: sev(c.get(3).map_or("", |m| m.as_str())),
            tool: if running { "simulation".into() } else { String::new() },
            file: Some(PathBuf::from(&c[1])),
            line: c[2].parse::<u32>().unwrap_or(1).saturating_sub(1),
            msg: c[4].trim().to_string(),
            at,
        });
    }
    if let Some(c) = r.vunit.captures(l) {
        if &c[1] == "fail" {
            return Some(Message { sev: MSev::Error, tool: "vunit".into(), file: None, line: 0, msg: format!("test failed: {}", &c[2]), at });
        }
    }
    if let Some(c) = r.plain.captures(l) {
        let sev = if c[1].eq_ignore_ascii_case("error") { MSev::Error } else { MSev::Warning };
        return Some(Message { sev, tool: String::new(), file: None, line: 0, msg: c[2].trim().to_string(), at });
    }
    None
}

/// What has come in, and whether that was all: the thread at the other end
/// is gone. One that ends without its answer (it panicked) must not count as
/// running for ever.
pub fn drain<T>(rx: &Receiver<T>) -> (Vec<T>, bool) {
    let mut v = Vec::new();
    loop {
        match rx.try_recv() {
            Ok(m) => v.push(m),
            Err(e) => return (v, e == std::sync::mpsc::TryRecvError::Disconnected),
        }
    }
}

/// Every line of what a program writes, to its end. Bytes that are not
/// UTF-8 (a Latin-1 path, a message of a Windows tool) are replaced: giving
/// up on them would close the pipe and kill the program.
pub fn each_line(r: impl std::io::Read, mut f: impl FnMut(String)) {
    let mut r = BufReader::new(r);
    let mut buf = Vec::new();
    while matches!(r.read_until(b'\n', &mut buf), Ok(n) if n > 0) {
        let l = buf.strip_suffix(b"\n").unwrap_or(&buf);
        let l = l.strip_suffix(b"\r").unwrap_or(l);
        f(String::from_utf8_lossy(l).into_owned());
        buf.clear();
    }
}

impl Tasks {
    pub fn running(&self) -> Option<&Task> {
        self.list.iter().rev().find(|t| t.running)
    }

    pub fn last(&self) -> Option<&Task> {
        self.list.last()
    }

    /// The most recent finished (or running) task of a kind.
    pub fn latest(&self, kind: Kind) -> Option<&Task> {
        self.list.iter().rev().find(|t| t.kind == kind)
    }

    pub fn spawn(&mut self, spec: Spec) -> usize {
        let key = format!("{}\n{}", spec.cwd.display(), spec.cmd);
        let estimate = durations::last(&key);
        let loads = matches!(spec.before, Some(Prep::CheckIdcode { .. }));
        // programming after a build: on in the build's log (its warnings
        // stay in the message list)
        let join = self.list.last().filter(|t| spec.kind == Kind::Program && t.kind == Kind::Build && !t.running).map(|t| t.id);
        let id = join.unwrap_or(self.list.len());
        let pid = match join {
            Some(id) => self.list[id].pid.clone(),
            None => Arc::new(Mutex::new(None)),
        };
        if join.is_some() {
            let t = &mut self.list[id];
            // the action's name: the build is done, its output above in the log
            t.name = spec.name.clone();
            t.lines.push(String::new());
            t.lines.push(format!("$ {}", spec.cmd));
            t.lines.push(format!("  (in {})", spec.cwd.display()));
            t.running = true;
            t.status = None;
            t.started = Instant::now();
            t.secs = 0.0;
            t.stop_at = None;
            t.killed = false;
            t.then = spec.then.clone();
            t.loads = loads;
            t.estimate = estimate;
            t.key = key;
        } else {
            self.list.push(Task {
                id,
                name: spec.name.clone(),
                cmd: spec.cmd.clone(),
                kind: spec.kind,
                lines: vec![format!("$ {}", spec.cmd), format!("  (in {})", spec.cwd.display())],
                messages: Vec::new(),
                running: true,
                status: None,
                started: Instant::now(),
                secs: 0.0,
                summary: String::new(),
                pid: pid.clone(),
                stop_at: None,
                killed: false,
                then: spec.then.clone(),
                loads,
                estimate,
                key,
            });
        }
        let tx = self.tx.clone();
        log_info!("task", "#{id} {}: $ {} (in {}){}", spec.name, spec.cmd, spec.cwd.display(), if spec.env.is_empty() { String::new() } else { format!(" env {}", spec.env.iter().map(|(k, v)| format!("{k}={v}")).collect::<Vec<_>>().join(" ")) });
        std::thread::spawn(move || {
            if let Some(prep) = &spec.before {
                if let Err(e) = run_prep(prep) {
                    log_warn!("task", "#{id} before it: {e}");
                    let _ = tx.send(Msg::Line(id, format!("blox: {e}")));
                    let _ = tx.send(Msg::Done(id, Some(1)));
                    return;
                }
            }
            let mut cmd = Command::new("bash");
            cmd.arg("-c").arg(&spec.cmd).current_dir(&spec.cwd).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
            for (k, v) in &spec.env {
                cmd.env(k, v);
            }
            {
                use std::os::unix::process::CommandExt;
                cmd.process_group(0);
            }
            let mut child = match cmd.spawn() {
                Ok(c) => c,
                Err(e) => {
                    log_error!("task", "#{id} cannot start: {e}");
                    let _ = tx.send(Msg::Line(id, format!("blox: cannot start: {e}")));
                    let _ = tx.send(Msg::Done(id, None));
                    return;
                }
            };
            *pid.lock().unwrap() = Some(child.id());
            let out = child.stdout.take();
            let err = child.stderr.take();
            let t2 = tx.clone();
            let h = std::thread::spawn(move || {
                if let Some(e) = err {
                    each_line(e, |l| {
                        log_trace!("task", "#{id} ! {l}");
                        let _ = t2.send(Msg::Line(id, l));
                    });
                }
            });
            if let Some(o) = out {
                each_line(o, |l| {
                    log_trace!("task", "#{id} | {l}");
                    let _ = tx.send(Msg::Line(id, l));
                });
            }
            let _ = h.join();
            let code = child.wait().ok().and_then(|s| s.code());
            log_info!("task", "#{id} done: {}", code.map(|c| format!("exit {c}")).unwrap_or_else(|| "killed by a signal".into()));
            *pid.lock().unwrap() = None;
            let _ = tx.send(Msg::Done(id, code));
        });
        id
    }

    /// Stop the running task: SIGTERM to its whole process group (bash,
    /// make and what they started), SIGKILL 3 s later if
    /// anything is still there. The next steps of a chain are dropped.
    pub fn stop(&mut self) -> bool {
        let Some(t) = self.list.iter_mut().rev().find(|t| t.running) else { return false };
        t.then = None;
        t.stop_at = Some(Instant::now());
        log_info!("task", "#{} {}: stop", t.id, t.name);
        if let Some(pid) = *t.pid.lock().unwrap() {
            let _ = Command::new("kill").arg("-TERM").arg(format!("-{pid}")).status();
        }
        t.lines.push("blox: stopping (SIGTERM to the task's processes; SIGKILL in 3 s if needed)".into());
        true
    }

    /// SIGKILL for stopped tasks that are still running after 3 s.
    fn reap(&mut self) {
        for t in self.list.iter_mut().filter(|t| t.running && !t.killed) {
            let Some(at) = t.stop_at else { continue };
            if at.elapsed().as_secs_f64() < 3.0 {
                continue;
            }
            // (none: asked to stop before the process started)
            if let Some(pid) = *t.pid.lock().unwrap() {
                log_warn!("task", "#{} {}: still running 3 s after SIGTERM, SIGKILL", t.id, t.name);
                let _ = Command::new("kill").arg("-KILL").arg(format!("-{pid}")).status();
                t.lines.push("blox: killed (SIGKILL)".into());
                t.killed = true;
            }
        }
    }

    /// A file name from a message, as a project file (logs of a project that
    /// was moved still carry the old absolute paths).
    fn resolve(&self, f: &Path) -> Option<PathBuf> {
        let abs = if f.is_absolute() { f.to_path_buf() } else { self.root.as_ref().map(|r| r.join(f)).unwrap_or_else(|| f.to_path_buf()) };
        if abs.exists() {
            return Some(std::fs::canonicalize(&abs).unwrap_or(abs));
        }
        // the project file with the longest common tail
        let parts: Vec<_> = f.components().rev().collect();
        self.files
            .iter()
            .map(|p| (p.components().rev().zip(&parts).take_while(|(a, b)| a == *b).count(), p))
            .filter(|(n, _)| *n >= 1)
            .max_by_key(|(n, _)| *n)
            .map(|(_, p)| p.clone())
    }

    /// Run `s` after the running task's chain (its last step), if that
    /// chain succeeds. False with no task running. For addons.
    #[cfg_attr(not(blox_addon), allow(dead_code))]
    pub fn append_to_running(&mut self, s: Spec) -> bool {
        let Some(t) = self.list.iter_mut().find(|t| t.running) else { return false };
        let mut slot = &mut t.then;
        while let Some(next) = slot {
            slot = &mut next.then;
        }
        *slot = Some(Box::new(s));
        true
    }

    pub fn poll(&mut self) -> (bool, Vec<usize>) {
        self.reap();
        let mut any = false;
        let mut done = Vec::new();
        while let Ok(m) = self.rx.try_recv() {
            any = true;
            match m {
                Msg::Line(id, l) => {
                    let l = clean_line(&l);
                    let at = self.list[id].lines.len();
                    let msg = parse_line(&l, at).map(|mut m| {
                        m.file = m.file.as_ref().and_then(|f| self.resolve(f)).or(m.file);
                        m
                    });
                    let t = &mut self.list[id];
                    if let Some(m) = msg {
                        t.messages.push(m);
                    }
                    crate::addon::summarize(&l, &mut t.summary);
                    t.lines.push(l);
                    if t.lines.len() > 200_000 {
                        t.lines.drain(..50_000);
                    }
                }
                Msg::Done(id, code) => {
                    let t = &mut self.list[id];
                    t.running = false;
                    t.status = code;
                    t.secs = t.started.elapsed().as_secs_f64();
                    t.lines.push(format!("[{} after {:.1}s]", code.map(|c| format!("exit {c}")).unwrap_or_else(|| "killed".into()), t.secs));
                    done.push(id);
                }
            }
        }
        // a run without errors: how long the next one will take
        for &id in &done {
            let t = &self.list[id];
            if t.status == Some(0) && !t.messages.iter().any(|m| m.sev == MSev::Error) {
                durations::record(&t.key, t.secs);
            }
        }
        // chains: start the next step of a successful task
        for &id in &done {
            // (a script may exit 0 although a tool in it failed: no errors either)
            let errors = self.list[id].messages.iter().any(|m| m.sev == MSev::Error);
            if errors && self.list[id].then.is_some() {
                self.list[id].then = None;
                self.list[id].lines.push("blox: errors in the output: the next step is not run".into());
            }
            if self.list[id].status == Some(0) {
                if let Some(next) = self.list[id].then.take() {
                    self.spawn(*next);
                }
            }
        }
        (any, done)
    }
}

/// openFPGALoader's `--detect` found no FPGA: what its output says about
/// why, the likely one first. `note`: about the plug.
pub fn no_fpga(text: &str, note: Option<&str>) -> Vec<String> {
    let low = text.to_ascii_lowercase();
    let mut v = Vec::new();
    if ["unable to open", "device not found", "no device", "can't find"].iter().any(|x| low.contains(x)) {
        v.push("the cable was not opened: not plugged in, in use by another program, or no access to it (udev rule / group)");
    } else if low.contains("0xffffffff") {
        v.push("the cable answers, the chain reads all ones: nothing drives TDO. The board has no power, or the cable is on a connector that is not the FPGA's JTAG");
    } else if low.contains("0x00000000") {
        v.push("the cable answers, the chain reads all zeros: the board has no power, or TDO is not connected");
    } else {
        v.push("check that the board has power, and that the cable is on the FPGA's JTAG connector");
    }
    let mut v: Vec<String> = v.into_iter().map(String::from).collect();
    v.extend(note.map(String::from));
    v.push("look at the plug before trying again: a scan on another connector (a microcontroller's debug port) can reset the card".into());
    v
}

/// `--detect` listed an FPGA.
pub fn found_fpga(lines: &[String]) -> bool {
    lines.iter().any(|l| l.trim().starts_with("idcode "))
}

fn run_prep(p: &Prep) -> Result<(), String> {
    match p {
        Prep::CheckIdcode { detect, cable, idcode, note } => {
            let out = Command::new("bash").arg("-c").arg(format!("{detect} 2>&1")).output().map_err(|e| format!("openFPGALoader: {e}"))?;
            let text = String::from_utf8_lossy(&out.stdout).to_string();
            let found: Vec<String> = text.lines().filter_map(|l| l.trim().strip_prefix("idcode ")).map(|s| s.trim().to_ascii_lowercase()).collect();
            let want = idcode.trim().to_ascii_lowercase();
            if found.is_empty() {
                return Err(format!("no FPGA found on the JTAG chain ({cable}):\n{}\n{}", text.trim(), no_fpga(&text, note.as_deref()).join("\n")));
            }
            let norm = |s: &str| u64::from_str_radix(s.trim_start_matches("0x"), 16).ok();
            if !want.is_empty() && !found.iter().any(|f| norm(f) == norm(&want)) {
                return Err(format!("the chain has {} but the project's idcode is {idcode}: not programming", found.join(", ")));
            }
            Ok(())
        }
        Prep::Addon(p) => crate::addon::run_prep(p),
    }
}

/// A line as the terminal would leave it: `\r` progress bars keep their
/// last state, colour escapes and other control characters go.
pub fn clean_line(l: &str) -> String {
    let last = l.split('\r').rfind(|s| !s.trim().is_empty()).unwrap_or("");
    let mut out = String::new();
    let mut it = last.chars().peekable();
    while let Some(c) = it.next() {
        match c {
            '\x1b' => {
                // CSI: ESC [ ... final byte
                if it.peek() == Some(&'[') {
                    it.next();
                    for x in it.by_ref() {
                        if ('@'..='~').contains(&x) {
                            break;
                        }
                    }
                } else {
                    it.next();
                }
            }
            '\t' => out.push_str("    "),
            c if c.is_control() => {}
            c => out.push(c),
        }
    }
    out
}

/// Shell quoting for a path or argument.
pub fn q(s: &str) -> String {
    if !s.is_empty() && s.chars().all(|c| c.is_alphanumeric() || "/._-+=:,".contains(c)) {
        s.to_string()
    } else {
        format!("'{}'", s.replace('\'', "'\\''"))
    }
}

pub fn which(prog: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path).map(|d| d.join(prog)).find(|p| p.is_file())
}

/// A program by its name or path: on the PATH, else where the OSS CAD Suite
/// (GHDL, Yosys, nextpnr …) is usually unpacked.
pub fn program(name: &str) -> Option<PathBuf> {
    let home = std::env::var_os("HOME").map(PathBuf::from);
    if name.contains('/') {
        let p = match (name.strip_prefix("~/"), &home) {
            (Some(rest), Some(h)) => h.join(rest),
            _ => PathBuf::from(name),
        };
        return p.is_file().then_some(p);
    }
    let homes = home.iter().flat_map(|h| ["", "tools", "opt", ".local", ".local/share"].map(|d| h.join(d)));
    which(name).or_else(|| homes.chain(["/opt", "/usr/local", "/usr/lib"].map(PathBuf::from)).map(|d| d.join("oss-cad-suite/bin").join(name)).find(|p| p.is_file()))
}

impl Task {
    /// `45s · ~2m25s left` (from the last run), `3m20s · last took 3m10s`
    /// when it is over that, `45s` without a last run.
    pub fn progress(&self) -> String {
        let now = self.started.elapsed().as_secs_f64();
        match self.estimate {
            Some(e) if now < e => format!("{} · ~{} left", fmt_dur(now), fmt_dur(e - now)),
            Some(e) => format!("{} · last took {}", fmt_dur(now), fmt_dur(e)),
            None => fmt_dur(now),
        }
    }
}

/// `45s`, `3m10s`, `1h02m`.
pub fn fmt_dur(secs: f64) -> String {
    let s = secs.max(0.0).round() as u64;
    match s {
        s if s < 60 => format!("{s}s"),
        s if s < 3600 => format!("{}m{:02}s", s / 60, s % 60),
        s => format!("{}h{:02}m", s / 3600, (s % 3600) / 60),
    }
}

/// The durations of the last successful runs, by command and folder, kept in
/// `~/.cache/blox/durations.json` (a temporary file in the tests).
pub mod durations {
    use std::collections::BTreeMap;
    use std::path::PathBuf;

    fn file() -> Option<PathBuf> {
        if cfg!(test) {
            return Some(std::env::temp_dir().join(format!("blox-durations-{}.json", std::process::id())));
        }
        let cache = std::env::var_os("XDG_CACHE_HOME").map(PathBuf::from).or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".cache")))?;
        Some(cache.join("blox").join("durations.json"))
    }

    fn read() -> BTreeMap<String, f64> {
        file().and_then(|f| std::fs::read_to_string(f).ok()).and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
    }

    pub fn last(key: &str) -> Option<f64> {
        read().get(key).copied()
    }

    pub fn record(key: &str, secs: f64) {
        // a run that did nothing to speak of says nothing about the next
        if secs < 1.0 {
            return;
        }
        let Some(f) = file() else { return };
        let mut m = read();
        m.insert(key.to_string(), secs);
        if let Some(d) = f.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        if let Ok(t) = serde_json::to_string_pretty(&m) {
            let _ = std::fs::write(&f, t);
        }
    }
}
