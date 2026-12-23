//! The project's flows as background tasks, and their messages.

use super::nav::list_key;
use super::picker::{PickAct, PickItem};
use super::App;
use crate::analysis::{Diag, Sev};
use crate::tasks::{q, Kind, MSev, Spec};
use std::path::{Path, PathBuf};

#[derive(Default)]
pub struct LogPane {
    pub visible: bool,
    /// lines scrolled back from the end (0 = follow)
    pub back: usize,
    /// the task shown (None = the last one)
    pub task: Option<usize>,
    /// lines selected with the mouse (anchor, end), in log line numbers
    pub sel: Option<(usize, usize)>,
    pub dragging: bool,
    /// keys go to the log
    pub focused: bool,
    /// cursor line (log line number) while focused
    pub cur: usize,
    /// 0: the output, 1: the message list
    pub pane: usize,
    pub msel: usize,
    /// the first message shown in the list (the wheel moves it)
    pub mtop: usize,
    /// `V`: line selection anchor
    pub anchor: Option<usize>,
    /// the ignored warnings listed too (dimmed)
    pub show_ignored: bool,
    /// groups opened into their members (by group key)
    pub open: std::collections::HashSet<String>,
    /// `.blox/warnings.toml` as last read: (file, its time, the rules)
    pub rules: std::cell::RefCell<Option<(PathBuf, Option<std::time::SystemTime>, crate::warnings::Rules)>>,
}

/// A line of the build message list: a message, a group of the same message
/// with other numbers (`count` > 1), or a member of an opened group.
#[derive(Clone, Debug)]
pub struct LogRow {
    pub sev: MSev,
    pub at: String,
    pub msg: String,
    pub file: Option<PathBuf>,
    pub line: u32,
    pub count: usize,
    pub key: String,
    pub member: bool,
    pub ignored: bool,
    /// why (the reason of the rule that hides it)
    pub reason: Option<String>,
    /// the first member's message as the tool wrote it
    pub first: String,
}

impl App {
    pub fn log_task(&self) -> Option<&crate::tasks::Task> {
        self.log.task.and_then(|i| self.tasks.list.get(i)).or_else(|| self.tasks.last())
    }

    /// The project's ignored-warning rules (read again when the file changes).
    pub(crate) fn warn_rules(&self) -> crate::warnings::Rules {
        let Some(root) = self.ws.project.as_ref().map(|p| p.root.clone()) else { return Default::default() };
        let path = crate::warnings::file_of(&root);
        let time = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
        let mut cache = self.log.rules.borrow_mut();
        if let Some((p, t, r)) = cache.as_ref() {
            if *p == path && *t == time {
                return r.clone();
            }
        }
        let r = crate::warnings::Rules::load(Some(&root)).unwrap_or_else(|_| crate::warnings::Rules { path: Some(path.clone()), list: Vec::new() });
        *cache = Some((path, time, r.clone()));
        r
    }

    /// A warning the project ignores (errors never are).
    pub(crate) fn ignored(&self, m: &crate::tasks::Message) -> bool {
        m.sev == MSev::Warning && self.warn_rules().hiding(&m.msg).is_some()
    }

    /// The message list of the task in the log: errors first, the same
    /// message with other numbers as one group, ignored warnings left out
    /// (last and marked when they are shown).
    pub fn log_rows(&self) -> Vec<LogRow> {
        let Some(t) = self.log_task() else { return Vec::new() };
        let rules = self.warn_rules();
        let rel = |f: &std::path::Path| self.ws.project.as_ref().map(|p| p.rel_path(f)).unwrap_or_else(|| f.display().to_string());
        let name = |f: &std::path::Path| rel(f).rsplit('/').next().unwrap_or("").to_string();
        let at = |m: &crate::tasks::Message| match &m.file {
            Some(f) => format!("{}:{}", name(f), m.line + 1),
            None => m.tool.clone(),
        };
        // groups in the order they first appear
        let mut keys: Vec<String> = Vec::new();
        let mut groups: std::collections::HashMap<String, Vec<&crate::tasks::Message>> = std::collections::HashMap::new();
        for m in t.messages.iter().filter(|m| m.sev >= MSev::Warning) {
            let place = m.file.as_ref().map(|f| f.display().to_string()).unwrap_or_else(|| m.tool.clone());
            let key = format!("{:?}|{place}|{}", m.sev, crate::warnings::shape(&m.msg));
            let g = groups.entry(key.clone()).or_default();
            if g.is_empty() {
                keys.push(key);
            }
            g.push(m);
        }
        let mut heads: Vec<(LogRow, Vec<&crate::tasks::Message>)> = keys
            .into_iter()
            .map(|key| {
                let ms = groups.remove(&key).unwrap_or_default();
                let first = ms[0];
                let texts: Vec<&str> = ms.iter().map(|m| m.msg.as_str()).collect();
                let rule = if first.sev == MSev::Warning { rules.hiding(&first.msg) } else { None };
                let ignored = rule.is_some();
                let reason = rule.and_then(|k| rules.list[k].reason.clone());
                let row = LogRow {
                    sev: first.sev,
                    at: at(first),
                    msg: if ms.len() > 1 { crate::warnings::summary(&texts) } else { first.msg.clone() },
                    file: first.file.clone(),
                    line: first.line,
                    count: ms.len(),
                    key,
                    member: false,
                    ignored,
                    reason,
                    first: first.msg.clone(),
                };
                (row, ms)
            })
            .filter(|(r, _)| !r.ignored || self.log.show_ignored)
            .collect();
        heads.sort_by_key(|(r, _)| (std::cmp::Reverse(r.sev), r.ignored));
        let mut out = Vec::new();
        for (row, ms) in heads {
            let open = row.count > 1 && self.log.open.contains(&row.key);
            let (key, ignored, reason) = (row.key.clone(), row.ignored, row.reason.clone());
            out.push(row);
            if open {
                for m in ms {
                    out.push(LogRow { sev: m.sev, at: at(m), msg: m.msg.clone(), file: m.file.clone(), line: m.line, count: 1, key: key.clone(), member: true, ignored, reason: reason.clone(), first: m.msg.clone() });
                }
            }
        }
        out
    }

    /// How many warnings of the task in the log the project ignores.
    pub fn log_ignored(&self) -> usize {
        let Some(t) = self.log_task() else { return 0 };
        t.messages.iter().filter(|m| self.ignored(m)).count()
    }

    /// `i` on a message: the rules that would hide it, to pick from (on an
    /// ignored one: the rules hiding it go).
    fn ignore_picker(&mut self, r: &LogRow) {
        if r.sev != MSev::Warning {
            self.error("errors are not ignored, only warnings");
            return;
        }
        if r.ignored {
            let mut rules = self.warn_rules();
            let n = rules.remove_for(&r.first);
            match rules.save() {
                Ok(()) => self.info(format!("{n} rule{} dropped: listed again", if n == 1 { "" } else { "s" })),
                Err(e) => self.error(e),
            }
            return;
        }
        let what = if r.count > 1 { format!("these {} warnings", r.count) } else { "this warning".to_string() };
        let mut items = vec![PickItem { label: format!("{what}, and the same with any numbers"), detail: crate::warnings::shape(&r.first), tag: Some("TEXT"), act: PickAct::Prompt(format!("warnings ignore message {} :: ", r.first.trim())) }];
        if let Some(c) = crate::warnings::code(&r.first) {
            items.push(PickItem { label: format!("every {c}"), detail: "this message code, whatever it is about".into(), tag: Some("CODE"), act: PickAct::Prompt(format!("warnings ignore code {c} :: ")) });
        }
        for p in crate::warnings::prefixes(&r.first) {
            items.push(PickItem { label: format!("every warning about {p}"), detail: "this instance and everything in it".into(), tag: Some("INST"), act: PickAct::Prompt(format!("warnings ignore under {p} :: ")) });
        }
        self.open_picker("ignore · then the reason after :: (Enter alone: none)", items);
    }

    /// How many warnings of the task in the log a rule hides.
    fn rule_hides(&self, rule: &crate::warnings::Rule) -> usize {
        self.log_task().map(|t| t.messages.iter().filter(|m| m.sev == MSev::Warning && rule.matches(&m.msg)).count()).unwrap_or(0)
    }

    /// `:warnings`: the rules, to manage; `:warnings ignore code|message|under
    /// … [:: reason]`; `:warnings rule|remove|hides N`, `:warnings reason N
    /// text`; `:warnings edit` (the file); `:warnings show` lists the ignored
    /// ones too (or no longer).
    pub(crate) fn warnings_command(&mut self, arg: Option<&str>) {
        let Some(root) = self.ws.project.as_ref().map(|p| p.root.clone()) else {
            self.error("no project: ignored warnings are kept in its .blox/warnings.toml");
            return;
        };
        let mut rules = match crate::warnings::Rules::load(Some(&root)) {
            Ok(r) => r,
            Err(e) => {
                self.error(e);
                return;
            }
        };
        match arg.map(|a| a.split_once(' ').map(|(a, b)| (a, b.trim())).unwrap_or((a, ""))) {
            None => {
                let mut items: Vec<PickItem> = rules
                    .list
                    .iter()
                    .enumerate()
                    .map(|(k, r)| {
                        let n = self.rule_hides(r);
                        PickItem {
                            label: r.describe(),
                            detail: format!("{} · hides {n} in the last run", r.reason.as_deref().unwrap_or("no reason given")),
                            tag: Some("RULE"),
                            act: PickAct::Cmd(format!("warnings rule {k}")),
                        }
                    })
                    .collect();
                items.push(PickItem { label: "edit .blox/warnings.toml".into(), detail: "the rules as text".into(), tag: None, act: PickAct::Cmd("warnings edit".into()) });
                let title = format!("ignored warnings · {} rule{} · Enter: see, change the reason, remove", rules.list.len(), if rules.list.len() == 1 { "" } else { "s" });
                self.open_picker(&title, items);
            }
            Some(("edit", _)) => {
                let path = crate::warnings::file_of(&root);
                if !path.exists() {
                    if let Err(e) = rules.save() {
                        self.error(e);
                        return;
                    }
                }
                self.open_file(&path.display().to_string());
            }
            Some((op @ ("rule" | "remove" | "hides" | "reason"), rest)) => {
                let (num, text) = rest.split_once(' ').map(|(a, b)| (a, b.trim())).unwrap_or((rest, ""));
                let Some(k) = num.parse::<usize>().ok().filter(|&k| k < rules.list.len()) else {
                    self.error(format!("warnings {op} <rule number> (:warnings lists them)"));
                    return;
                };
                let what = rules.list[k].describe();
                match op {
                    "rule" => {
                        let r = &rules.list[k];
                        let n = self.rule_hides(r);
                        let items = vec![
                            PickItem { label: format!("list the {n} warning{} it hides", if n == 1 { "" } else { "s" }), detail: "in the build messages, dimmed".into(), tag: None, act: PickAct::Cmd(format!("warnings hides {k}")) },
                            PickItem { label: "change the reason".into(), detail: r.reason.clone().unwrap_or_else(|| "none yet".into()), tag: None, act: PickAct::Prompt(format!("warnings reason {k} {}", r.reason.clone().unwrap_or_default())) },
                            PickItem { label: "remove the rule".into(), detail: "its warnings are listed again".into(), tag: None, act: PickAct::Cmd(format!("warnings remove {k}")) },
                        ];
                        self.open_picker(&what, items);
                        return;
                    }
                    "hides" => {
                        let rule = rules.list[k].clone();
                        self.log.show_ignored = true;
                        self.focus_log();
                        self.log.pane = 1;
                        let rows = self.log_rows();
                        self.log.msel = rows.iter().position(|r| r.ignored && rule.matches(&r.first)).unwrap_or(0);
                        self.info(format!("{what}: its warnings are listed (dimmed) · H hides the ignored ones again"));
                        return;
                    }
                    "remove" => {
                        rules.list.remove(k);
                    }
                    _ => rules.list[k].reason = Some(text.to_string()).filter(|t| !t.is_empty()),
                }
                if let Err(e) = rules.save() {
                    self.error(e);
                    return;
                }
                self.log.msel = self.log.msel.min(self.log_rows().len().saturating_sub(1));
                self.info(if op == "remove" { format!("{what}: removed, its warnings are listed again") } else { format!("{what}: reason saved") });
            }
            Some(("show", _)) => {
                self.log.show_ignored = !self.log.show_ignored;
                self.info(if self.log.show_ignored { "ignored warnings listed (dimmed) · i on one lists it again" } else { "ignored warnings hidden" });
            }
            Some(("ignore", rest)) => {
                // `… :: why` (the last `::`: the message itself may hold one)
                let (rest, reason) = match rest.rsplit_once("::") {
                    Some((r, why)) => (r.trim(), Some(why.trim().to_string()).filter(|w| !w.is_empty())),
                    None => (rest, None),
                };
                let (kind, v) = rest.split_once(' ').map(|(a, b)| (a, b.trim().to_string())).unwrap_or((rest, String::new()));
                if v.is_empty() {
                    self.error("warnings ignore code <CODE> | message <text> | under <instance/path/>");
                    return;
                }
                let rule = match kind {
                    "code" => crate::warnings::Rule { code: Some(v), ..Default::default() },
                    "message" => crate::warnings::Rule { message: Some(crate::warnings::shape(&v)), ..Default::default() },
                    "under" => crate::warnings::Rule { under: Some(if v.ends_with('/') { v } else { format!("{v}/") }), ..Default::default() },
                    _ => {
                        self.error("warnings ignore code <CODE> | message <text> | under <instance/path/>");
                        return;
                    }
                };
                let what = rule.describe();
                rules.add(crate::warnings::Rule { reason, ..rule });
                if let Err(e) = rules.save() {
                    self.error(e);
                    return;
                }
                let n = self.log_ignored();
                self.log.msel = self.log.msel.min(self.log_rows().len().saturating_sub(1));
                self.info(format!("ignoring {what} · {n} warning{} hidden · H in the messages shows them", if n == 1 { "" } else { "s" }));
            }
            Some(_) => self.error("warnings [ignore code|message|under … :: reason | rule|remove|hides N | reason N text | edit | show]"),
        }
    }

    pub(crate) fn focus_log(&mut self) {
        if self.tasks.list.is_empty() {
            self.error("no task has run yet (:tasks)");
            return;
        }
        self.show_editor();
        self.log.visible = true;
        self.log.focused = true;
        self.explorer.focused = false;
        let n = self.log_task().map(|t| t.lines.len()).unwrap_or(0);
        self.log.cur = n.saturating_sub(1 + self.log.back);
        self.info("log: j k move · ^d ^u page · g G · n N errors · V select · y copy · Y all · Tab messages · Enter go there · q back");
    }

    /// Keys while the log has the focus.
    pub(crate) fn log_key(&mut self, k: ratatui::crossterm::event::KeyEvent) {
        use ratatui::crossterm::event::{KeyCode, KeyModifiers};
        let ctrl = k.modifiers.contains(KeyModifiers::CONTROL);
        let n = self.log_task().map(|t| t.lines.len()).unwrap_or(0).max(1);
        let page = (self.click.log_text.height as usize).max(2);
        let rows = self.log_rows();
        let nmsg = rows.len();
        // another task's log can be shorter
        self.log.cur = self.log.cur.min(n - 1);
        self.log.msel = self.log.msel.min(nmsg.saturating_sub(1));
        if k.code == KeyCode::Char('?') {
            return self.show_keys("log");
        }
        match k.code {
            KeyCode::Char('q') | KeyCode::Esc => {
                if self.log.anchor.take().is_none() {
                    self.log.focused = false;
                }
                return;
            }
            KeyCode::Char('k') if ctrl => {
                self.log.focused = false;
                return;
            }
            // stop the running task from the log
            KeyCode::Char('x') | KeyCode::Char('c') if ctrl || k.code == KeyCode::Char('x') => {
                if self.tasks.stop() {
                    self.info("stopping the task…");
                } else {
                    self.error("nothing running");
                }
                return;
            }
            // the divider between the output and the messages
            KeyCode::Char('<') | KeyCode::Char('>') => return self.log_split(k.code == KeyCode::Char('>')),
            KeyCode::Tab | KeyCode::BackTab => self.log.pane = if nmsg > 0 { 1 - self.log.pane } else { 0 },
            KeyCode::Char('l') if ctrl => self.log.pane = if nmsg > 0 { 1 } else { 0 },
            KeyCode::Char('h') if ctrl => {
                if self.log.pane == 0 {
                    self.log.focused = false;
                    self.explorer.focused = self.explorer.visible;
                } else {
                    self.log.pane = 0;
                }
            }
            _ => {}
        }
        if self.log.pane == 1 {
            if let Some(i) = list_key(k, self.log.msel, nmsg, page) {
                self.log.msel = i;
                return;
            }
            match k.code {
                KeyCode::Char('y') => {
                    if let Some(r) = rows.get(self.log.msel) {
                        let how = crate::clipboard::copy(&format!("{}: {}\n", r.at, r.msg));
                        self.info(format!("copied the message ({how})"));
                    }
                }
                KeyCode::Enter => {
                    if let Some(r) = rows.get(self.log.msel).cloned() {
                        if let Some(f) = r.file {
                            self.log.focused = false;
                            self.goto_location(&f, r.line, 0, &r.msg);
                        }
                    }
                }
                // a group: its members (again: closed)
                KeyCode::Char(' ') | KeyCode::Char('l') | KeyCode::Right => {
                    if let Some(r) = rows.get(self.log.msel) {
                        if r.member || self.log.open.contains(&r.key) {
                            self.log.open.remove(&r.key);
                            self.log.msel = rows.iter().position(|x| x.key == r.key).unwrap_or(0);
                        } else if r.count > 1 {
                            self.log.open.insert(r.key.clone());
                        }
                    }
                }
                KeyCode::Char('h') | KeyCode::Left => {
                    if let Some(r) = rows.get(self.log.msel) {
                        if self.log.open.remove(&r.key) {
                            self.log.msel = rows.iter().position(|x| x.key == r.key).unwrap_or(0);
                        }
                    }
                }
                KeyCode::Char('i') => {
                    if let Some(r) = rows.get(self.log.msel).cloned() {
                        self.ignore_picker(&r);
                    }
                }
                KeyCode::Char('H') => self.warnings_command(Some("show")),
                // the rules: see them, their reasons, remove one
                KeyCode::Char('I') => self.warnings_command(None),
                _ => {}
            }
            return;
        }
        match k.code {
            _ if list_key(k, self.log.cur, n, page).is_some() => self.log.cur = list_key(k, self.log.cur, n, page).unwrap_or(0),
            KeyCode::Char(c @ ('n' | 'N')) => {
                let cur = self.log.cur;
                let mut at: Vec<usize> = self.log_task().map(|t| t.messages.iter().filter(|m| m.sev >= MSev::Warning).map(|m| m.at).collect()).unwrap_or_default();
                at.sort();
                let i = if c == 'n' { at.into_iter().find(|i| *i > cur) } else { at.into_iter().rfind(|i| *i < cur) };
                match i {
                    Some(i) => self.log.cur = i,
                    None => self.info(if c == 'n' { "no error or warning below" } else { "no error or warning above" }),
                }
            }
            KeyCode::Char('V') | KeyCode::Char('v') => {
                self.log.anchor = match self.log.anchor {
                    Some(_) => None,
                    None => Some(self.log.cur),
                }
            }
            KeyCode::Char('y') => {
                let a = self.log.anchor.take().unwrap_or(self.log.cur);
                self.copy_log(Some((a, self.log.cur)));
            }
            KeyCode::Char('Y') => self.copy_log(None),
            KeyCode::Enter => {
                // a message line: go there
                let t = self.log_task().and_then(|t| t.messages.iter().find(|m| m.at == self.log.cur).cloned());
                if let Some(m) = t {
                    if let Some(f) = m.file {
                        self.log.focused = false;
                        self.goto_location(&f, m.line, 0, &m.msg);
                        return;
                    }
                }
            }
            _ => {}
        }
        // keep the cursor line on screen
        let h = page;
        let end = n.saturating_sub(self.log.back);
        if self.log.cur < end.saturating_sub(h) {
            self.log.back = n.saturating_sub(self.log.cur + h);
        } else if self.log.cur >= end {
            self.log.back = n - 1 - self.log.cur;
        }
        self.log.sel = self.log.anchor.map(|a| (a, self.log.cur));
    }

    /// `:log copy`: the whole log of the shown task to the clipboard.
    pub(crate) fn copy_log(&mut self, range: Option<(usize, usize)>) {
        let Some(t) = self.log_task() else {
            self.error("no task log");
            return;
        };
        if t.lines.is_empty() {
            self.error("the log is empty");
            return;
        }
        let last = t.lines.len() - 1;
        let (a, b) = range.map(|(a, b)| (a.min(b).min(last), a.max(b).min(last))).unwrap_or((0, last));
        let text = t.lines[a..=b].join("\n") + "\n";
        let how = crate::clipboard::copy(&text);
        self.info(format!("copied {} log line(s) ({how})", b + 1 - a));
    }
}

impl App {
    pub(crate) fn spec(&self, name: &str, kind: Kind, cmd: String) -> Option<Spec> {
        let root = self.ws.project.as_ref()?.root.clone();
        Some(Spec { name: name.into(), kind, cmd, cwd: root, env: Vec::new(), before: None, then: None })
    }

    pub(crate) fn start_task(&mut self, s: Spec) {
        if let Some(t) = self.tasks.running() {
            let n = t.name.clone();
            self.error(format!("{n} is still running (:stop)"));
            return;
        }
        // build output refers to project files
        if let Some(p) = &self.ws.project {
            self.tasks.root = Some(p.root.clone());
            self.tasks.files = p.vhdl_files();
            for f in [&p.lpf, &p.ldc].into_iter().flatten() {
                self.tasks.files.push(crate::workspace::canon(f));
            }
        }
        let name = s.name.clone();
        let id = self.tasks.spawn(s);
        self.log.task = Some(id);
        self.log.back = 0;
        self.log.visible = true;
        self.info(format!("{name} started · :log hides the output · :stop"));
    }

    pub(crate) fn need_project(&mut self) -> Option<crate::project::Project> {
        match &self.ws.project {
            Some(p) => Some(p.clone()),
            None => {
                self.error("no project here (.blox/project.toml or vhdl_ls.toml; :project init makes one)");
                None
            }
        }
    }

    /// The build as a task: an addon's, else the project's `build` command.
    pub(crate) fn build_spec(&mut self) -> Option<Spec> {
        let own = crate::addon::build_spec(self).or_else(|| crate::addons::all().find_map(|a| a.build_spec(self)));
        own.unwrap_or_else(|| self.task_spec("build"))
    }

    /// One of the project's commands (`.blox/project.toml`, `[tasks]`).
    fn task_spec(&mut self, name: &str) -> Option<Spec> {
        let p = self.need_project()?;
        let Some(cmd) = p.task(name) else {
            self.error(match &p.config {
                Some(f) => format!("no {name} command: {}, [tasks] {name} = \"…\"", p.rel_path(f)),
                None => format!("no {name} command: :project init writes a {} to put it in", crate::project::FILE),
            });
            return None;
        };
        let kind = if name.ends_with("build") { Kind::Build } else if name.ends_with("test") { Kind::Test } else { Kind::Other };
        self.spec(name, kind, cmd.to_string())
    }

    pub(crate) fn run_build(&mut self) {
        if !self.save_for_task() {
            return;
        }
        if let Some(s) = self.build_spec() {
            self.start_task(s);
        }
    }

    /// `:test`, `:clean`, `:task <name>`.
    pub(crate) fn run_named(&mut self, name: &str) {
        if !self.save_for_task() {
            return;
        }
        if let Some(s) = self.task_spec(name) {
            self.start_task(s);
        }
    }

    /// The bitstream of the last build, if it is there.
    pub(crate) fn bitstream(&self) -> Option<PathBuf> {
        self.ws.project.as_ref()?.bitstream.clone().filter(|f| f.is_file())
    }

    /// The JTAG interface in use (`.blox/board.toml`), or an error saying
    /// how to set one up.
    pub(crate) fn jtag(&mut self) -> Option<crate::boardcfg::Jtag> {
        let p = self.need_project()?;
        match p.board.jtag_in_use() {
            Some(j) => Some(j.clone()),
            None => {
                self.error(if p.board.jtag.is_empty() { "no programming interface yet: :board setup (␣Bi) adds one" } else { "no programming interface in use: :board setup (␣Bi), Enter on one" });
                None
            }
        }
    }

    /// A board addon's action as a task, through the serial interface in
    /// use (None: it cannot be reached as it is set up).
    pub(crate) fn board_spec(&self, exe: &Path, action: &str, args: Option<&str>) -> Option<Spec> {
        let sr = self.ws.project.as_ref()?.board.serial_in_use()?.clone();
        self.board_spec_for(&sr, exe, action, args)
    }

    /// The same through this serial interface.
    pub(crate) fn board_spec_for(&self, sr: &crate::boardcfg::Serial, exe: &Path, action: &str, args: Option<&str>) -> Option<Spec> {
        let mut p = self.ws.project.clone()?;
        // its settings in the environment
        p.board.serial_in_use = sr.name.clone();
        let sr = sr.clone();
        let bit = self.bitstream();
        let mut cmd = format!("{} {}", q(&exe.display().to_string()), q(action));
        if let Some(a) = args {
            cmd.push(' ');
            cmd.push_str(a);
        }
        let cmd = relay(&sr, cmd)?;
        let mut s = self.spec(&format!("{} {action}", sr.name), Kind::Program, cmd)?;
        s.env = crate::board::env(&p, bit.as_deref());
        Some(s)
    }

    /// `:board [setup | action [args]]`: the board addon of the serial
    /// interface in use; without an action, a picker of what it can do
    /// (the board view when there is no serial interface yet).
    pub(crate) fn board(&mut self, arg: Option<&str>) {
        match arg {
            Some("setup") => self.open_board_view(),
            Some(a) if a.starts_with("add ") => self.board_add(&a[4..]),
            Some(a) => {
                let (action, rest) = match a.split_once(' ') {
                    Some((x, r)) => (x, Some(r.trim()).filter(|r| !r.is_empty())),
                    None => (a, None),
                };
                self.board_action(action, rest);
            }
            None => {
                if self.ws.project.as_ref().is_some_and(|p| p.board.serial_in_use().is_none()) {
                    self.open_board_view();
                    self.info("no serial interface in use: add or choose one here");
                    return;
                }
                let Some(addon) = self.board_addon() else { return };
                let items = addon
                    .actions
                    .iter()
                    .filter(|a| !a.hidden)
                    .map(|a| PickItem {
                        label: a.name.clone(),
                        detail: match &a.args {
                            Some(x) => format!("{} · {x}", a.help),
                            None => a.help.clone(),
                        },
                        tag: Some("BOARD"),
                        act: if a.args.is_some() { PickAct::Prompt(format!("board {} ", a.name)) } else { PickAct::Cmd(format!("board {}", a.name)) },
                    })
                    .collect();
                self.open_picker(&format!("board: {}", addon.name), items);
            }
        }
    }

    /// The board addon of the serial interface in use, described (errors shown).
    fn board_addon(&mut self) -> Option<crate::board::Addon> {
        let p = self.need_project()?;
        let r = crate::board::find(&p).and_then(|exe| crate::board::describe(&exe));
        match r {
            Ok(a) => Some(a),
            Err(e) => {
                self.error(e);
                None
            }
        }
    }

    pub(crate) fn board_action(&mut self, action: &str, args: Option<&str>) {
        let Some(addon) = self.board_addon() else { return };
        let Some(a) = addon.action(action).cloned() else {
            let names: Vec<&str> = addon.actions.iter().map(|a| a.name.as_str()).collect();
            self.error(format!("{} has no action {action} (it has: {})", addon.name, names.join(", ")));
            return;
        };
        if a.bitstream && self.need_bitstream().is_none() {
            return;
        }
        // it writes this project's design to the card
        if a.bitstream {
            return self.ask_addon_load(action, args);
        }
        self.board_action_now(action, args);
    }

    pub(crate) fn board_action_now(&mut self, action: &str, args: Option<&str>) {
        let Some(p) = self.need_project() else { return };
        let exe = match crate::board::find(&p) {
            Ok(e) => e,
            Err(e) => return self.error(e),
        };
        match self.board_spec(&exe, action, args) {
            Some(s) => self.start_task(s),
            None => self.error("the serial interface has no port: :board setup, e on it"),
        }
    }

    /// `:tasks`: what can be run, and the past runs (Enter shows the log).
    pub(crate) fn task_picker(&mut self) {
        let mut items = Vec::new();
        let p = self.ws.project.clone();
        let mut cmd = |label: &str, detail: String, c: &str| items.push(PickItem { label: label.into(), detail, tag: Some("RUN"), act: PickAct::Cmd(c.into()) });
        for (n, c) in p.iter().flat_map(|p| &p.tasks) {
            cmd(n, c.clone(), &match n.as_str() {
                "build" | "test" | "clean" => n.clone(),
                _ => format!("task {n}"),
            });
        }
        let jt = p.as_ref().and_then(|p| p.board.jtag_in_use()).map(|j| format!("{} on {}", j.name, crate::boardcfg::machine(j.host()))).unwrap_or_else(|| "no JTAG interface in use".into());
        cmd("program", format!("openFPGALoader into the SRAM · {jt}"), "program");
        cmd("program flash", "the same into the SPI flash (kept at power-up)".into(), "program flash");
        cmd("detect", "openFPGALoader --detect: what is on the JTAG chain".into(), "program detect");
        cmd("board setup", "the interfaces to the board: JTAG, serial (.blox/board.toml)".into(), "board setup");
        if let Some(sr) = p.as_ref().and_then(|p| p.board.serial_in_use()) {
            cmd("board", format!("{}: the actions of its addon ({})", sr.name, crate::boardcfg::machine(sr.host())), "board");
        }
        let mut items = crate::addons::all().fold(crate::addon::tasks(self, items), |items, a| a.tasks(self, items));
        for t in self.tasks.list.iter().rev() {
            let st = if t.running { "running".to_string() } else { t.status.map(|c| if c == 0 { "ok".to_string() } else { format!("exit {c}") }).unwrap_or_else(|| "killed".into()) };
            items.push(PickItem { label: format!("log: {}", t.name), detail: format!("{st} · {:.0}s · {} · {}", t.secs, t.summary, t.cmd), tag: Some("LOG"), act: PickAct::Cmd(format!("log {}", t.id)) });
        }
        self.open_picker("tasks", items);
    }

    /// Called when tasks finished.
    pub(crate) fn tasks_done(&mut self, ids: &[usize]) {
        crate::addon::tasks_done(self, ids);
        // a fetch / pull / push / submodule update: the git view shows what it changed
        self.git_reload();
        // a test of an interface, or the card came back: what is plugged in now
        self.board_reload();
        for &id in ids {
            let t = &self.tasks.list[id];
            let errs = t.messages.iter().filter(|m| m.sev == MSev::Error).count();
            let warns = t.messages.iter().filter(|m| m.sev == MSev::Warning && !self.ignored(m)).count();
            let hidden = t.messages.iter().filter(|m| self.ignored(m)).count();
            let ok = t.status == Some(0) && errs == 0;
            // a scan that found nothing: why that can be
            let nothing = t.kind == Kind::Program && t.name.starts_with("detect ·") && t.stop_at.is_none() && !crate::tasks::found_fpga(&t.lines);
            // the next step running: in a task of its own, or on in this one (programming)
            let chained = t.status == Some(0) && (t.running || self.tasks.list.len() > id + 1 && self.tasks.list[id + 1].running);
            let mut msg = format!("{} {} in {:.0}s · {errs} errors, {warns} warnings", t.name, if ok { "done" } else { "FAILED" }, t.secs);
            if hidden > 0 {
                msg.push_str(&format!(" ({hidden} ignored)"));
            }
            if !t.summary.is_empty() {
                msg.push_str(&format!(" · {}", t.summary));
            }
            if chained {
                self.log.task = Some(if t.running { id } else { id + 1 });
                continue;
            }
            if nothing {
                let note = self.ws.project.as_ref().and_then(|p| {
                    let j = p.board.jtag.iter().find(|j| t.name.ends_with(&format!("· {}", j.name)))?;
                    crate::board::jtag_note(p, j)
                });
                let why = crate::tasks::no_fpga(&t.lines.join("\n"), note.as_deref());
                let first = why[0].clone();
                self.tasks.list[id].lines.extend(why.into_iter().map(|l| format!("blox: {l}")));
                self.error(format!("no FPGA found on the JTAG chain: {first} · :log"));
                continue;
            }
            if ok && t.kind == Kind::Build {
                if let Some(s) = self.build_ended() {
                    msg.push_str(&format!(" · {s}"));
                }
            }
            if ok {
                self.info(format!("{msg} · ␣xx problems"));
            } else {
                self.error(format!("{msg} · ␣xx problems · :log"));
            }
            self.simulated(id);
            crate::addon::task_ended(self, id, ok);
        }
        self.merge_diags();
    }

    /// Messages of the latest build and test runs.
    fn task_messages(&self) -> Vec<&crate::tasks::Message> {
        let mut out = Vec::new();
        for kind in [Kind::Build, Kind::Test, Kind::Simulation] {
            if let Some(t) = self.tasks.latest(kind) {
                // a chained build: messages of every step of the chain
                out.extend(t.messages.iter());
            }
        }
        out
    }

    pub(crate) fn task_problem_items(&self) -> Vec<PickItem> {
        let rel = |f: &std::path::Path| self.ws.project.as_ref().map(|p| p.rel_path(f)).unwrap_or_else(|| f.display().to_string());
        let mut ms: Vec<&crate::tasks::Message> = self.task_messages().into_iter().filter(|m| m.sev >= MSev::Warning && !self.ignored(m)).collect();
        ms.sort_by_key(|m| std::cmp::Reverse(m.sev));
        ms.into_iter()
            .map(|m| PickItem {
                label: m.msg.clone(),
                detail: match &m.file {
                    Some(f) => format!("{} {}:{}", m.tool, rel(f), m.line + 1),
                    None => m.tool.clone(),
                },
                tag: Some(if m.sev == MSev::Error { "BUILD" } else { "BWARN" }),
                act: match &m.file {
                    Some(f) => PickAct::Goto(f.clone(), m.line, 0),
                    None => PickAct::Cmd("log".into()),
                },
            })
            .collect()
    }

    /// Build / test messages on the live buffer's rows.
    pub(crate) fn build_diags(&self) -> Vec<Diag> {
        let Some(f) = self.file.as_ref().map(|f| crate::workspace::canon(f)) else { return Vec::new() };
        let ms: Vec<&crate::tasks::Message> = self.task_messages().into_iter().filter(|m| m.sev >= MSev::Warning && m.file.as_ref() == Some(&f) && !self.ignored(m)).collect();
        if ms.is_empty() {
            return Vec::new();
        }
        let disk = crate::vhdfile::text(&f).unwrap_or_default();
        ms.into_iter()
            .map(|m| {
                let line = super::ide::map_line(&disk, m.line as usize, 0, &self.compiled.text) as u32;
                Diag { line, col: 0, end_line: line, end_col: 0, msg: format!("{}: {}", if m.tool.is_empty() { "build" } else { &m.tool }, m.msg), sev: if m.sev == MSev::Error { Sev::Error } else { Sev::Warning } }
            })
            .collect()
    }

    /// The top's ports without a pin in the project's LPF (only when it
    /// places anything: as its own check): a warning on their declaration.
    pub(crate) fn pin_diags(&mut self) -> Vec<Diag> {
        if self.doc.lang != crate::lang::Lang::Vhdl {
            return Vec::new();
        }
        let Some(p) = self.ws.project.clone() else { return Vec::new() };
        let (Some(lpf), Some(top_file), Some(f)) = (p.lpf.clone(), self.ws.top_file(), self.file.as_ref().map(|f| crate::workspace::canon(f))) else { return Vec::new() };
        if crate::workspace::canon(&top_file) != f {
            return Vec::new();
        }
        let Some(lpf_text) = self.text_of_file(&lpf) else { return Vec::new() };
        if !lpf_text.lines().any(|l| l.split('#').next().unwrap_or("").to_ascii_uppercase().contains("LOCATE")) {
            return Vec::new();
        }
        let Some(top) = self.ws.top_or_guess() else { return Vec::new() };
        let missing = crate::cstcheck::unlocated_ports(&lpf_text, self.ws.index(), &top);
        if missing.is_empty() {
            return Vec::new();
        }
        // by port: the bits that have no pin
        let mut by_port: Vec<(String, Vec<i64>)> = Vec::new();
        for m in &missing {
            let (name, bit) = match m.split_once('[') {
                Some((n, b)) => (n.to_string(), b.trim_end_matches(']').parse::<i64>().ok()),
                None => (m.clone(), None),
            };
            match by_port.iter_mut().find(|(n, _)| n.eq_ignore_ascii_case(&name)) {
                Some((_, bits)) => bits.extend(bit),
                None => by_port.push((name, bit.into_iter().collect())),
            }
        }
        let rel = p.rel_path(&lpf);
        let text = self.compiled.text.clone();
        let mut out = Vec::new();
        for (name, mut bits) in by_port {
            let re = regex::Regex::new(&format!(r"(?im)^(\s*)({})\s*:\s*(in|out|inout|buffer)\b", regex::escape(&name))).unwrap();
            let Some(c) = re.captures(&text) else { continue };
            let m = c.get(2).unwrap();
            let line = text[..m.start()].matches('\n').count() as u32;
            let col = c.get(1).map(|x| x.as_str().chars().count()).unwrap_or(0) as u32;
            bits.sort();
            // a vector partly placed: which bits (runs: 1–3)
            let what = if bits.is_empty() {
                format!("{name} has no pin")
            } else {
                let mut runs: Vec<(i64, i64)> = Vec::new();
                for b in bits {
                    match runs.last_mut() {
                        Some((_, e)) if *e + 1 == b => *e = b,
                        _ => runs.push((b, b)),
                    }
                }
                let r: Vec<String> = runs.iter().map(|(a, b)| if a == b { a.to_string() } else { format!("{a}–{b}") }).collect();
                format!("{name}[{}] {} no pin", r.join(", "), if runs.len() == 1 && runs[0].0 == runs[0].1 { "has" } else { "have" })
            };
            out.push(Diag {
                line,
                col,
                end_line: line,
                end_col: col + name.chars().count() as u32,
                msg: format!("{what}: no LOCATE in {rel}, the tools pick one (␣cl there adds the rows)"),
                sev: Sev::Warning,
            });
        }
        out
    }

    pub(crate) fn toggle_log(&mut self, which: Option<usize>) {
        match which {
            Some(id) if id < self.tasks.list.len() => {
                self.log.task = Some(id);
                self.log.visible = true;
                self.log.back = 0;
            }
            _ => self.log.visible = !self.log.visible,
        }
        self.log.sel = None;
    }

    /// A one-line status of the running / last task for the status line.
    pub fn task_status(&self) -> Option<String> {
        let t = self.tasks.running().or_else(|| self.tasks.last())?;
        Some(if t.running {
            let spin = ["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"][(t.started.elapsed().as_millis() / 120) as usize % 10];
            if t.stop_at.is_some() {
                format!("{spin} stopping {}", t.name)
            } else {
                format!("{spin} {} {} · ␣Bk stops", t.name, t.progress())
            }
        } else if t.status == Some(0) {
            format!("✓ {}", t.name)
        } else {
            format!("✗ {}", t.name)
        })
    }
}

/// openFPGALoader with these arguments (and a local file last), on the
/// machine the cable is on.
pub(crate) fn ofl_cmd(j: &crate::boardcfg::Jtag, args: &str, file: Option<&Path>) -> String {
    if !j.host.is_empty() {
        return crate::addons::reach(&j.host).map_or_else(|e| cannot(&e), |m| m.ofl_cmd(&j.host, args, file));
    }
    format!("openFPGALoader {args}{}", file.map(|f| format!(" {}", q(&f.display().to_string()))).unwrap_or_default())
}

/// The command of a board addon's action through this serial interface. None:
/// it has no port.
fn relay(s: &crate::boardcfg::Serial, cmd: String) -> Option<String> {
    if s.host.is_empty() {
        return Some(cmd);
    }
    let there = |m: &dyn crate::addons::Machines| m.relay(&s.host, &s.port, &s.baud(), &cmd);
    (!s.port.trim().is_empty()).then(|| crate::addons::reach(&s.host).map_or_else(|e| cannot(&e), there))
}

/// A command that says why it cannot be done. Never the one for this
/// machine: another board is plugged in here.
fn cannot(why: &str) -> String {
    format!("echo {} >&2; exit 1", q(&format!("blox: {why}")))
}
