//! `␣!` / `:report <text>`: a problem or a suggestion, written down from
//! inside blox with what was on the screen.
//!
//! `:report` alone opens the command line as `report ` and keeps the screen
//! as it is at that moment (without the leader menu or the command line on
//! it); Enter writes `<dir>/<date>_<time>.md` (the text, where you were, the
//! screen as text) and a `.ans` next to it (the same screen with its
//! colours: `cat` it in a terminal). `:reports` lists them.
//!
//! The folder: `$BLOX_REPORTS`, else `reports/` in the blox sources this
//! binary was built from (when they are on this machine), else
//! `~/.local/share/blox/reports`.

use super::views::ViewId;
use super::{App, Mode};
use crate::app::picker::{PickAct, PickItem};
use ratatui::buffer::Buffer;
use ratatui::style::{Color, Modifier};
use std::path::PathBuf;

pub fn reports_dir() -> PathBuf {
    if let Some(d) = std::env::var_os("BLOX_REPORTS") {
        return PathBuf::from(d);
    }
    let src = PathBuf::from(env!("BLOX_SOURCE"));
    if src.join("Cargo.toml").is_file() {
        return src.join("reports");
    }
    let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("."));
    home.join(".local/share/blox/reports")
}

/// The screen as plain text, one line per row (trailing blanks cut).
pub fn screen_text(b: &Buffer) -> String {
    let a = b.area;
    let mut out = String::new();
    for y in a.y..a.y + a.height {
        let mut line = String::new();
        let mut skip = 0;
        for x in a.x..a.x + a.width {
            // the second half of a wide character
            if skip > 0 {
                skip -= 1;
                continue;
            }
            let s = b[(x, y)].symbol();
            skip = unicode_width(s).saturating_sub(1);
            line.push_str(s);
        }
        out.push_str(line.trim_end());
        out.push('\n');
    }
    out
}

fn unicode_width(s: &str) -> usize {
    use unicode_width::UnicodeWidthStr;
    s.width().max(1)
}

fn sgr(c: Color, fg: bool) -> String {
    let base = if fg { 38 } else { 48 };
    match c {
        Color::Rgb(r, g, b) => format!("{base};2;{r};{g};{b}"),
        Color::Indexed(i) => format!("{base};5;{i}"),
        Color::Reset => (if fg { "39" } else { "49" }).to_string(),
        c => {
            // the 16 named colours
            let n = match c {
                Color::Black => 0,
                Color::Red => 1,
                Color::Green => 2,
                Color::Yellow => 3,
                Color::Blue => 4,
                Color::Magenta => 5,
                Color::Cyan => 6,
                Color::Gray => 7,
                Color::DarkGray => 8,
                Color::LightRed => 9,
                Color::LightGreen => 10,
                Color::LightYellow => 11,
                Color::LightBlue => 12,
                Color::LightMagenta => 13,
                Color::LightCyan => 14,
                _ => 15,
            };
            format!("{base};5;{n}")
        }
    }
}

/// The screen with its colours, as terminal escape codes.
pub fn screen_ansi(b: &Buffer) -> String {
    let a = b.area;
    let mut out = String::new();
    for y in a.y..a.y + a.height {
        let mut last = String::new();
        let mut skip = 0;
        for x in a.x..a.x + a.width {
            if skip > 0 {
                skip -= 1;
                continue;
            }
            let c = &b[(x, y)];
            let mut codes = vec!["0".to_string(), sgr(c.fg, true), sgr(c.bg, false)];
            if c.modifier.contains(Modifier::BOLD) {
                codes.push("1".into());
            }
            if c.modifier.contains(Modifier::ITALIC) {
                codes.push("3".into());
            }
            if c.modifier.contains(Modifier::UNDERLINED) {
                codes.push("4".into());
            }
            let code = format!("\x1b[{}m", codes.join(";"));
            if code != last {
                out.push_str(&code);
                last = code;
            }
            let s = c.symbol();
            skip = unicode_width(s).saturating_sub(1);
            out.push_str(s);
        }
        out.push_str("\x1b[0m\n");
    }
    out
}

/// Local date and time for the file name and the header (`date`, else seconds).
fn stamp() -> (String, String) {
    let run = |f: &str| std::process::Command::new("date").arg(f).output().ok().filter(|o| o.status.success()).map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string());
    match (run("+%Y-%m-%d_%H%M%S"), run("+%Y-%m-%d %H:%M:%S %z")) {
        (Some(a), Some(b)) => (a, b),
        _ => {
            let s = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
            (s.to_string(), format!("{s} (seconds since 1970)"))
        }
    }
}

impl App {
    /// The screen as it is now, drawn again without the leader menu and the
    /// command line (what the report is about, not how it was asked for).
    pub(crate) fn snapshot_screen(&mut self) -> Option<Buffer> {
        let (w, h) = self.screen_size;
        if w == 0 || h == 0 {
            return None;
        }
        let (leader, mode, cmdline) = (self.leader.take(), self.mode, std::mem::take(&mut self.cmdline));
        if mode == Mode::Command {
            self.mode = Mode::Normal;
        }
        let mut t = ratatui::Terminal::new(ratatui::backend::TestBackend::new(w, h)).ok()?;
        let buf = t.draw(|f| crate::ui::draw(f, self)).ok().map(|f| f.buffer.clone());
        self.leader = leader;
        self.mode = mode;
        self.cmdline = cmdline;
        self.screen_size = (w, h);
        buf
    }

    /// `:report [text]`.
    pub(crate) fn report(&mut self, text: Option<&str>) {
        let Some(text) = text.map(str::trim).filter(|t| !t.is_empty()) else {
            // Enter on an empty prompt: nothing to write
            if self.report_snap.take().is_some() {
                self.info("report: nothing written");
                return;
            }
            // the screen now, the words next
            self.report_snap = self.snapshot_screen();
            self.prompt_command("report ");
            self.info("report: describe the problem or the suggestion, Enter saves it with this screen (Esc: nothing)");
            return;
        };
        let snap = self.report_snap.take().or_else(|| self.snapshot_screen());
        let dir = reports_dir();
        if let Err(e) = std::fs::create_dir_all(&dir) {
            self.error(format!("report: {}: {e}", dir.display()));
            return;
        }
        let (file_stamp, when) = stamp();
        let md = dir.join(format!("{file_stamp}.md"));
        let mut s = format!("# blox report, {when}\n\n{text}\n\n## Where\n\n");
        s.push_str(&format!("- blox {} ({}, built {})\n", env!("CARGO_PKG_VERSION"), env!("BLOX_GIT"), env!("BLOX_BUILT")));
        if let Some(f) = &self.file {
            let line = self.rows.get(self.cur.row).map(|_| self.cur.row + 1).unwrap_or(0);
            s.push_str(&format!("- file: {} (row {line}, field {})\n", f.display(), self.cur.field));
        }
        if let Some(p) = self.ws.project.as_ref() {
            s.push_str(&format!("- project: {} ({})\n", p.name, p.root.display()));
        }
        s.push_str(&format!("- mode: {:?}\n", self.mode));
        // the one on top last
        let mut views: Vec<String> = self
            .views
            .iter()
            .map(|&v| match (v, &self.diagram, &self.wave) {
                (ViewId::Diagram, Some(d), _) => format!("diagram of {}", d.d.unit),
                (ViewId::Wave, _, Some(w)) => format!("waveform ({} signals, {} samples)", w.data.signals.len(), w.data.samples.len()),
                _ => self.view_hints(v).to_string(),
            })
            .collect();
        if self.explorer.focused {
            views.push("explorer (focused)".into());
        }
        if self.log.focused {
            views.push("log (focused)".into());
        }
        if self.picker.is_some() {
            views.push("picker".into());
        }
        if !views.is_empty() {
            s.push_str(&format!("- open: {}\n", views.join(", ")));
        }
        if let Some((m, err)) = &self.msg {
            if !m.starts_with("report:") {
                s.push_str(&format!("- last message{}: {m}\n", if *err { " (error)" } else { "" }));
            }
        }
        if let Some(b) = &snap {
            let ans = md.with_extension("ans");
            s.push_str(&format!("\n## Screen ({}×{}; with colours: `cat {}`)\n\n```text\n{}```\n", b.area.width, b.area.height, ans.display(), screen_text(b)));
            let _ = std::fs::write(&ans, screen_ansi(b));
        }
        // what blox did just before (the log lines of this session)
        let log = crate::log::recent(80);
        if !log.is_empty() {
            s.push_str(&format!("\n## Log (the last {} lines of this session; all of it: {})\n\n```text\n{}\n```\n", log.len(), crate::log::log_path().display(), log.join("\n")));
        }
        log_info!("report", "{}: {text}", md.display());
        match std::fs::write(&md, s) {
            Ok(()) => self.info(format!("report saved: {} · :reports lists them", md.display())),
            Err(e) => self.error(format!("report: {}: {e}", md.display())),
        }
    }

    /// `:reports`: the reports written so far, newest first.
    pub(crate) fn list_reports(&mut self) {
        let dir = reports_dir();
        let mut files: Vec<PathBuf> = std::fs::read_dir(&dir).map(|r| r.filter_map(|e| e.ok()).map(|e| e.path()).filter(|p| p.extension().map(|x| x == "md").unwrap_or(false)).collect()).unwrap_or_default();
        files.sort();
        files.reverse();
        let items = files
            .iter()
            .map(|p| {
                let text = std::fs::read_to_string(p).unwrap_or_default();
                let first = text.lines().skip(2).find(|l| !l.trim().is_empty()).unwrap_or("").to_string();
                PickItem { label: p.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default(), detail: first, tag: None, act: PickAct::Open(p.clone()) }
            })
            .collect();
        self.open_picker(&format!("reports in {}", dir.display()), items);
    }
}

impl App {
    /// `:debuglog` (`:dlog`): blox's own log file, at its end.
    /// `:debuglog <level | topic=level,...>`: what is written from now on
    /// (`:dlog debug`, `:dlog addon=trace`, `:dlog off`); `:dlog ?`: the
    /// setting and the file.
    pub(crate) fn log_cmd(&mut self, arg: Option<&str>) {
        let path = crate::log::log_path();
        match arg.map(str::trim).filter(|a| !a.is_empty()) {
            None => {
                if !path.is_file() {
                    self.error(format!("debuglog: no {} yet (:dlog debug writes more)", path.display()));
                    return;
                }
                self.open_file(&path.display().to_string());
                self.cur.row = self.rows.len().saturating_sub(1);
                self.clamp();
            }
            Some("?") => {
                let f = crate::log::filter();
                self.info(format!("debuglog: {} → {} (BLOX_LOG sets it at start)", f.spec(), path.display()));
            }
            Some(spec) => match crate::log::Filter::parse(spec) {
                Some(f) => {
                    let s = f.spec();
                    crate::log::set_filter(f);
                    log_info!("log", "now {s}");
                    self.info(format!("debuglog: {s} → {} · :dlog shows it", path.display()));
                }
                None => self.error(format!("debuglog: {spec}? a level (error warn info debug trace off) or topic=level, comma separated")),
            },
        }
    }
}
