//! Background semantic analysis with rust_hdl's `vhdl_lang` crate (the
//! engine behind vhdl_ls). The compiled VHDL is fed to an in-memory
//! `Project`; diagnostics and completions are sent back over a channel so the
//! UI thread never blocks.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::thread;
use std::time::Instant;
use vhdl_lang::{Config, NullMessages, Position, Project, Severity, SeverityMap, Source};

#[derive(Clone, Copy, PartialEq, Eq, Debug, PartialOrd, Ord)]
pub enum Sev {
    Hint,
    Info,
    Warning,
    Error,
}

#[derive(Clone, Debug)]
pub struct Diag {
    pub line: u32,
    pub col: u32,
    pub end_line: u32,
    pub end_col: u32,
    pub msg: String,
    pub sev: Sev,
}

/// Every open buffer is a file of the same vhdl_lang project (`path` is a
/// virtual path per buffer), so instances resolve entities of other buffers.
pub enum Req {
    Analyze { path: PathBuf, text: String, gen: u64 },
    Complete { path: PathBuf, text: String, line: u32, col: u32, gen: u64 },
    /// The project's files (from disk), in library `library`, plus
    /// third party libraries (a vendor's primitives).
    Project { files: Vec<PathBuf>, library: String, vendor: Vec<(String, Vec<PathBuf>)> },
    /// A buffer let go of `path`: back to what is on disk (or nothing).
    Revert { path: PathBuf },
    /// About the name at (line, col) of `path`: its declaration, references,
    /// implementation, or a description.
    Lsp { kind: LspKind, path: PathBuf, text: String, line: u32, col: u32, gen: u64 },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LspKind {
    Definition,
    References,
    Implementation,
    Hover,
}

pub enum Resp {
    Status(String),
    Diags { path: PathBuf, gen: u64, diags: Vec<Diag>, ms: f64 },
    Completions { gen: u64, items: Vec<(String, String)> },
    /// Diagnostics of every file of the project, after each analysis.
    All { diags: Vec<(PathBuf, Diag)>, files: usize },
    /// The places found (file, line, col) and a description of the name.
    Lsp { gen: u64, kind: LspKind, at: Vec<(PathBuf, u32, u32)>, what: String },
}

pub struct Analyzer {
    tx: Sender<Req>,
    pub rx: Receiver<Resp>,
}

impl Analyzer {
    pub fn spawn() -> Analyzer {
        let (tx, wrx) = channel();
        let (wtx, rx) = channel();
        thread::Builder::new()
            .name("vhdl_lang".into())
            .spawn(move || worker(wrx, wtx))
            .expect("spawn analysis thread");
        Analyzer { tx, rx }
    }

    pub fn send(&self, r: Req) {
        let _ = self.tx.send(r);
    }
}

/// Where rust_hdl's bundled std/ieee sources live.
fn find_libraries() -> Option<PathBuf> {
    let mut cands: Vec<PathBuf> = Vec::new();
    if let Some(p) = std::env::var_os("VHDL_LIBRARIES") {
        cands.push(PathBuf::from(p));
    }
    cands.push(PathBuf::from("vhdl_libraries"));
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            cands.push(dir.join("vhdl_libraries"));
            cands.push(dir.join("../../vhdl_libraries"));
            cands.push(dir.join("../share/vhdl_libraries"));
        }
    }
    // the sources it was built from
    cands.push(PathBuf::from(concat!(env!("BLOX_REPO"), "/vhdl_libraries")));
    cands.push(PathBuf::from("/usr/lib/rust_hdl/vhdl_libraries"));
    cands.push(PathBuf::from("/usr/local/lib/rust_hdl/vhdl_libraries"));
    cands
        .into_iter()
        .find(|d| d.join("vhdl_ls.toml").is_file())
        .map(|d| std::fs::canonicalize(&d).unwrap_or(d))
}

/// The vhdl_lang project with std/ieee loaded, or none when they are not
/// found: vhdl_lang cannot analyse anything without `std` (it panics).
fn setup() -> Option<(Project, SeverityMap, String, Config)> {
    let mut msgs = NullMessages;
    let dir = find_libraries()?;
    let mut config = Config::default();
    config.load_external_config(&mut msgs, Some(dir.to_string_lossy().into_owned()));
    let sev = *config.severities();
    let mut project = Project::from_config(config.clone(), &mut msgs);
    // unused signals, ports, constants...: off unless asked for
    project.enable_unused_declaration_detection();
    Some((project, sev, format!("std/ieee from {}", dir.display()), config))
}

/// No std/ieee: say so and answer every request with nothing.
fn idle(rx: Receiver<Req>, tx: Sender<Resp>) {
    let _ = tx.send(Resp::Status("vhdl_lang off: std/ieee not found (set VHDL_LIBRARIES)".into()));
    while let Ok(req) = rx.recv() {
        let _ = match req {
            Req::Analyze { path, gen, .. } => tx.send(Resp::Diags { path, gen, diags: Vec::new(), ms: 0.0 }),
            Req::Complete { gen, .. } => tx.send(Resp::Completions { gen, items: Vec::new() }),
            Req::Lsp { kind, gen, .. } => {
                tx.send(Resp::Lsp { gen, kind, at: Vec::new(), what: "no analysis: std/ieee not found".into() })
            }
            Req::Project { .. } | Req::Revert { .. } => Ok(()),
        };
    }
}

/// `[libraries.<lib>] files = [...]` for vhdl_lang.
fn project_config(files: &[PathBuf], library: &str, vendor: &[(String, Vec<PathBuf>)]) -> Option<Config> {
    let esc = |p: &Path| p.to_string_lossy().replace('\\', "\\\\").replace('"', "\\\"");
    let lib = if library.eq_ignore_ascii_case("work") || library.is_empty() { "defaultlib" } else { library };
    let mut s = format!("[libraries.{lib}]\nfiles = [\n");
    for f in files {
        s.push_str(&format!("  \"{}\",\n", esc(f)));
    }
    s.push_str("]\n");
    for (lib, fs) in vendor {
        s.push_str(&format!("[libraries.{lib}]\nis_third_party = true\nfiles = [\n"));
        for f in fs {
            s.push_str(&format!("  \"{}\",\n", esc(f)));
        }
        s.push_str("]\n");
    }
    Config::from_str(&s, Path::new("/")).ok()
}

struct State {
    project: Project,
    severities: SeverityMap,
    base: Config,
    /// files of the project config (diagnostics are reported for them)
    files: std::collections::HashSet<PathBuf>,
    /// per buffer path: the source and its text
    sources: std::collections::HashMap<PathBuf, (Source, String)>,
}

impl State {
    /// Analyse with `path` set to `text`. Returns its diagnostics and those
    /// of every project file.
    fn analyze(&mut self, path: &Path, text: String) -> (Vec<Diag>, Vec<(PathBuf, Diag)>) {
        let src = Source::inline(path, &text);
        self.project.update_source(&src);
        let raw = self.project.analyse();
        let mut out = Vec::new();
        let mut all = Vec::new();
        for d in raw {
            let Some(sev) = &self.severities[d.code] else { continue };
            let r = d.pos.range();
            let diag = Diag {
                line: r.start.line,
                col: r.start.character,
                end_line: r.end.line,
                end_col: r.end.character,
                msg: d.message.clone(),
                sev: match sev {
                    Severity::Error => Sev::Error,
                    Severity::Warning => Sev::Warning,
                    Severity::Info => Sev::Info,
                    Severity::Hint => Sev::Hint,
                },
            };
            let file = d.pos.file_name();
            if file == src.file_name() {
                out.push(diag.clone());
            }
            if self.files.contains(file) || file == src.file_name() || self.sources.contains_key(file) {
                all.push((file.to_path_buf(), diag));
            }
        }
        // blox's own: an alias of a slice without its subtype
        for d in alias_slices(&text) {
            all.push((path.to_path_buf(), d.clone()));
            out.push(d);
        }
        out.sort_by_key(|d| (d.line, d.col));
        all.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.line.cmp(&b.1.line)));
        self.sources.insert(path.to_path_buf(), (src, text));
        (out, all)
    }

    fn set_project(&mut self, files: Vec<PathBuf>, library: &str, vendor: &[(String, Vec<PathBuf>)]) {
        let mut msgs = NullMessages;
        let mut config = self.base.clone();
        if let Some(pc) = project_config(&files, library, vendor) {
            config.append(&pc, &mut msgs);
        }
        self.project.update_config(config, &mut msgs);
        self.files = files.into_iter().collect();
    }

    /// A buffer let go of `path`: what is on disk (project files), or nothing.
    fn revert(&mut self, path: &Path) {
        self.sources.remove(path);
        let text = if self.files.contains(path) { crate::vhdfile::text(path).unwrap_or_default() } else { String::new() };
        self.project.update_source(&Source::inline(path, &text));
    }

    fn lsp(&mut self, kind: LspKind, path: &Path, line: u32, col: u32) -> (Vec<(PathBuf, u32, u32)>, String) {
        let Some((src, _)) = self.sources.get(path) else { return (vec![], String::new()) };
        let src = src.clone();
        let cursor = Position::new(line, col);
        let at = |p: &vhdl_lang::SrcPos| {
            let r = p.range();
            (p.file_name().to_path_buf(), r.start.line, r.start.character)
        };
        match kind {
            LspKind::Implementation => {
                let ents = self.project.find_implementation(&src, cursor);
                let what = ents.first().map(|e| e.describe().to_string()).unwrap_or_default();
                (ents.iter().filter_map(|e| e.decl_pos().map(at)).collect(), what)
            }
            _ => {
                let Some(ent) = self.project.find_declaration(&src, cursor) else { return (vec![], String::new()) };
                let what = match kind {
                    LspKind::Hover => self.project.format_declaration(ent).unwrap_or_else(|| ent.describe().to_string()),
                    _ => ent.describe().to_string(),
                };
                let locs = match kind {
                    LspKind::References => self.project.find_all_references(ent).iter().map(at).collect(),
                    _ => ent.decl_pos().map(at).into_iter().collect(),
                };
                (locs, what)
            }
        }
    }

    fn complete(&mut self, path: &Path, line: u32, col: u32) -> Vec<(String, String)> {
        use vhdl_lang::CompletionItem as CI;
        let Some((src, _)) = self.sources.get(path) else { return Vec::new() };
        let items = self.project.list_completion_options(src, Position::new(line, col));
        let mut out = Vec::new();
        for item in items.iter() {
            #[allow(unreachable_patterns)]
            let pair = match item {
                CI::Simple(ent) | CI::Formal(ent) => (ent.designator().to_string(), ent.describe().to_string()),
                CI::Overloaded(d, n) => (d.to_string(), format!("{n} overloads")),
                CI::Keyword(k) => (vhdl_lang::kind_str(*k).to_string(), "keyword".to_string()),
                CI::Work => ("work".to_string(), "library".to_string()),
                CI::Instantiation(ent, _) => (ent.designator().to_string(), "entity".to_string()),
                CI::Attribute(a) => (a.to_string(), "attribute".to_string()),
                _ => continue,
            };
            // vhdl_lang reports designators upper case; VHDL is case
            // insensitive and most code is lower case
            let (label, detail) = pair;
            let label = if label.chars().any(|c| c.is_ascii_lowercase()) { label } else { label.to_ascii_lowercase() };
            out.push((label, detail));
        }
        out
    }
}

fn worker(rx: Receiver<Req>, tx: Sender<Resp>) {
    // (in the tests one after the other: hundreds of megabytes each, and most
    // are over before it is their turn)
    #[cfg(test)]
    let turn = {
        static LOADING: std::sync::Mutex<()> = std::sync::Mutex::new(());
        LOADING.lock().unwrap_or_else(|e| e.into_inner())
    };
    if tx.send(Resp::Status("vhdl_lang: loading std libraries…".into())).is_err() {
        return;
    }
    let t0 = Instant::now();
    let Some((project, severities, status, base)) = setup() else { return idle(rx, tx) };
    let mut st = State { project, severities, base, files: Default::default(), sources: std::collections::HashMap::new() };
    #[cfg(test)]
    drop(turn);
    let mut first = true;
    loop {
        let Ok(req) = rx.recv() else { return };
        // Coalesce: only the newest request per buffer matters.
        let mut analyze: Vec<(PathBuf, String, u64)> = Vec::new();
        let mut complete = None;
        let mut definition = None;
        let mut pending = vec![req];
        while let Ok(r) = rx.try_recv() {
            pending.push(r);
        }
        let mut all_diags = None;
        for r in pending {
            match r {
                Req::Analyze { path, text, gen } => {
                    analyze.retain(|(p, _, _)| *p != path);
                    analyze.push((path, text, gen));
                }
                Req::Complete { path, text, line, col, gen } => complete = Some((path, text, line, col, gen)),
                Req::Lsp { kind, path, text, line, col, gen } => definition = Some((kind, path, text, line, col, gen)),
                Req::Project { files, library, vendor } => {
                    let _ = tx.send(Resp::Status(format!("vhdl_lang: loading {} project files…", files.len())));
                    st.set_project(files, &library, &vendor);
                    if analyze.is_empty() {
                        // report the whole project once
                        let (_, all) = st.analyze(Path::new("/blox/empty.vhd"), String::new());
                        all_diags = Some(all);
                    }
                }
                Req::Revert { path } => {
                    analyze.retain(|(p, _, _)| *p != path);
                    st.revert(&path);
                }
            }
        }
        for (path, text, gen) in analyze {
            let t = Instant::now();
            let (diags, all) = st.analyze(&path, text);
            all_diags = Some(all);
            let ms = t.elapsed().as_secs_f64() * 1000.0;
            if first {
                first = false;
                let _ = tx.send(Resp::Status(format!(
                    "vhdl_lang · {status} · ready in {:.0} ms",
                    t0.elapsed().as_secs_f64() * 1000.0
                )));
            }
            let _ = tx.send(Resp::Diags { path, gen, diags, ms });
        }
        if let Some(all) = all_diags {
            let _ = tx.send(Resp::All { diags: all, files: st.files.len() });
        }
        if let Some((kind, path, text, line, col, gen)) = definition {
            if st.sources.get(&path).map(|(_, t)| t.as_str()) != Some(text.as_str()) {
                st.analyze(&path, text);
            }
            let (at, what) = st.lsp(kind, &path, line, col);
            let _ = tx.send(Resp::Lsp { gen, kind, at, what });
        }
        if let Some((path, text, line, col, gen)) = complete {
            if st.sources.get(&path).map(|(_, t)| t.as_str()) != Some(text.as_str()) {
                st.analyze(&path, text);
            }
            let items = st.complete(&path, line, col);
            let _ = tx.send(Resp::Completions { gen, items });
        }
    }
}

/// `alias x is y(97 downto 49);`: without a subtype the alias keeps the
/// slice's index range (97 downto 49), so `x(0)` or `x(48 downto 1)` are out
/// of range and synthesis only warns. A warning on each one, asking for its
/// subtype: `alias x : std_logic_vector(48 downto 0) is y(97 downto 49);`.
pub fn alias_slices(text: &str) -> Vec<Diag> {
    use std::sync::OnceLock;
    static RE: OnceLock<regex::Regex> = OnceLock::new();
    let re = RE.get_or_init(|| {
        regex::Regex::new(r"(?is)\balias\s+(\w+)\s+is\s+([\w.]+)\s*\(\s*([^;()]*?)\s+(downto|to)\s+([^;()]*?)\s*\)\s*;").unwrap()
    });
    // comments blanked (same length: the offsets stay)
    let code: String = text
        .lines()
        .map(|l| match l.find("--") {
            Some(i) => format!("{}{}", &l[..i], " ".repeat(l.len() - i)),
            None => l.to_string(),
        })
        .collect::<Vec<_>>()
        .join("\n");
    let pos = |off: usize| {
        let before = &code[..off];
        let line = before.matches('\n').count() as u32;
        let col = before.rsplit('\n').next().map(|l| l.chars().count()).unwrap_or(0) as u32;
        (line, col)
    };
    let mut out = Vec::new();
    for c in re.captures_iter(&code) {
        let (name, (l, r, dir)) = (&c[1], (c[3].trim(), c[5].trim(), c[4].to_ascii_lowercase()));
        let range = match (l.parse::<i64>(), r.parse::<i64>()) {
            (Ok(a), Ok(b)) => {
                let n = (a - b).abs();
                if dir == "downto" { format!("({n} downto 0)") } else { format!("(0 to {n})") }
            }
            _ => "(... downto 0)".to_string(),
        };
        let m = c.get(1).unwrap();
        let (line, col) = pos(m.start());
        let (end_line, end_col) = pos(m.end());
        out.push(Diag {
            line,
            col,
            end_line,
            end_col,
            msg: format!(
                "alias of a slice without its subtype: {name} keeps the index range ({l} {dir} {r}), so {name}(0) is out of range; give it one: alias {name} : std_logic_vector{range} is ..."
            ),
            sev: Sev::Warning,
        });
    }
    out
}
