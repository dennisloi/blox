//! The git view (`␣Gg`, `:git`): the project's repository, full screen.
//!
//! Tabs: status (stage, discard, commit), submodules (their branch and
//! version against what the parent records; update, check out, pull,
//! record; Enter opens one as a git view of its own), log, branches. The
//! preview on the right shows the diff, the commit, the submodule's details.
//! Fetch, pull, push and submodule updates run as tasks (the log pane); the
//! view reloads when they end.

use super::picker::{PickAct, PickItem};
use super::line::{LineEdit, LineKey};
use super::nav::list_key;
use super::views::ViewId;
use super::App;
use crate::git::{self, Area, Branch, Commit, Status, Submodule};
use ratatui::crossterm::event::{KeyCode, KeyEvent};
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    Status,
    Submodules,
    Log,
    Branches,
}

pub const TABS: [Tab; 4] = [Tab::Status, Tab::Submodules, Tab::Log, Tab::Branches];

impl Tab {
    pub fn title(self) -> &'static str {
        match self {
            Tab::Status => "status",
            Tab::Submodules => "submodules",
            Tab::Log => "log",
            Tab::Branches => "branches",
        }
    }
    fn index(self) -> usize {
        TABS.iter().position(|t| *t == self).unwrap_or(0)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Input {
    Commit,
    Amend,
    NewBranch,
    /// y / n
    Confirm(Confirm),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Confirm {
    Discard(String, bool),
    DeleteBranch(String),
}

pub struct GitView {
    /// repositories: the project's, then submodules opened from it
    pub stack: Vec<PathBuf>,
    /// the project's folder inside the first repository (its submodules first)
    pub project: String,
    pub tab: Tab,
    pub status: Status,
    /// (area, index in status.changes), in display order
    pub rows: Vec<(Area, usize)>,
    pub subs: Vec<Submodule>,
    pub log: Vec<Commit>,
    pub branches: Vec<Branch>,
    pub sel: [usize; 4],
    pub preview: String,
    pub pscroll: usize,
    pub input: Option<(Input, LineEdit)>,
    /// list rows on screen (last frame)
    pub list_h: usize,
    pub err: Option<String>,
}

impl GitView {
    pub fn repo(&self) -> &Path {
        self.stack.last().map(|p| p.as_path()).unwrap_or(Path::new("."))
    }

    pub fn len(&self) -> usize {
        match self.tab {
            Tab::Status => self.rows.len(),
            Tab::Submodules => self.subs.len(),
            Tab::Log => self.log.len(),
            Tab::Branches => self.branches.len(),
        }
    }

    pub fn sel(&self) -> usize {
        self.sel[self.tab.index()]
    }

    fn set_sel(&mut self, i: usize) {
        let n = self.len();
        self.sel[self.tab.index()] = i.min(n.saturating_sub(1));
    }

    pub fn change(&self) -> Option<(&git::Change, Area)> {
        self.rows.get(self.sel()).and_then(|(a, i)| self.status.changes.get(*i).map(|c| (c, *a)))
    }

    pub fn sub(&self) -> Option<&Submodule> {
        self.subs.get(self.sel())
    }

    /// Reload everything from the repository.
    pub fn reload(&mut self) {
        let repo = self.repo().to_path_buf();
        self.err = None;
        match git::status(&repo) {
            Ok(s) => self.status = s,
            Err(e) => self.err = Some(e),
        }
        let order = [Area::Conflict, Area::Staged, Area::Unstaged, Area::Untracked];
        self.rows = order
            .iter()
            .flat_map(|a| self.status.changes.iter().enumerate().filter(move |(_, c)| c.areas().contains(a)).map(move |(i, _)| (*a, i)))
            .collect();
        self.subs = git::submodules(&repo).unwrap_or_default();
        // the project's own submodules first
        if self.stack.len() == 1 && !self.project.is_empty() {
            let p = format!("{}/", self.project);
            self.subs.sort_by_key(|s| !s.path.starts_with(&p));
        }
        self.log = git::log(&repo, 300, None).unwrap_or_default();
        self.branches = git::branches(&repo).unwrap_or_default();
        for t in TABS {
            let i = t.index();
            let n = match t {
                Tab::Status => self.rows.len(),
                Tab::Submodules => self.subs.len(),
                Tab::Log => self.log.len(),
                Tab::Branches => self.branches.len(),
            };
            self.sel[i] = self.sel[i].min(n.saturating_sub(1));
        }
        self.update_preview();
    }

    /// The right pane for the selection.
    pub fn update_preview(&mut self) {
        let repo = self.repo().to_path_buf();
        self.pscroll = 0;
        self.preview = match self.tab {
            Tab::Status => match self.change() {
                Some((c, a)) if c.sub.is_some() => {
                    let mut s = git::diff(&repo, c, a == Area::Staged);
                    if let Some(m) = self.subs.iter().find(|m| m.path == c.path) {
                        s = format!("{}\n{s}", sub_details(m));
                    }
                    s
                }
                Some((c, a)) => super::changes::of_file(&repo, c, a == Area::Staged).unwrap_or_default() + &git::diff(&repo, c, a == Area::Staged),
                None => "nothing to commit: the work tree is clean".into(),
            },
            Tab::Submodules => match self.sub() {
                Some(m) => {
                    let mut s = sub_details(m);
                    if m.inited {
                        let dir = repo.join(&m.path);
                        if let Ok(l) = git::log(&dir, 15, None) {
                            s.push_str("\nlast commits:\n");
                            for c in l {
                                s.push_str(&format!("  {} {} {}{}\n", c.short, c.date, c.subject, if c.refs.is_empty() { String::new() } else { format!("  ({})", c.refs) }));
                            }
                        }
                    }
                    s
                }
                None => "no submodules (.gitmodules)".into(),
            },
            Tab::Log => match self.log.get(self.sel()) {
                // what changed in the design goes between the message and the diff
                Some(c) => {
                    let all = git::show(&repo, &c.hash);
                    let at = all.find("\n---\n").map_or(all.len(), |i| i + 1);
                    format!("{}{}{}", &all[..at], super::changes::of_commit(&repo, &c.hash).unwrap_or_default(), &all[at..])
                }
                None => "no commits yet".into(),
            },
            Tab::Branches => match self.branches.get(self.sel()) {
                Some(b) => git::log(&repo, 30, Some(&if b.remote { format!("refs/remotes/{}", b.name) } else { format!("refs/heads/{}", b.name) }))
                    .map(|l| {
                        let mut s = format!("{}{}\n\n", b.name, if b.upstream.is_empty() { String::new() } else { format!(" → {} {}", b.upstream, b.track) });
                        for c in l {
                            s.push_str(&format!("{} {} {}  {}\n", c.short, c.date, c.author, c.subject));
                        }
                        s
                    })
                    .unwrap_or_else(|e| e),
                None => String::new(),
            },
        };
    }
}

/// A submodule, in words.
pub fn sub_details(m: &Submodule) -> String {
    let short = |h: &str| h.chars().take(10).collect::<String>();
    let mut s = format!("submodule {}\n  url       {}\n", m.path, m.url);
    s.push_str(&format!("  branch    {} (.gitmodules: {})\n", m.branch.clone().unwrap_or_else(|| "detached".into()), m.branch_cfg.clone().unwrap_or_else(|| "none".into())));
    if !m.inited {
        s.push_str("  NOT INITIALISED: u updates it (git submodule update --init)\n");
        s.push_str(&format!("  recorded  {}\n", short(&m.recorded)));
        return s;
    }
    s.push_str(&format!("  version   {}{}\n", m.describe, if m.tags.is_empty() { String::new() } else { format!("  (tags {})", m.tags.join(", ")) }));
    s.push_str(&format!("  checked   {}\n  recorded  {}{}\n", short(&m.head), short(&m.recorded), if m.moved() { "  ≠ not what the parent records (a: record it, u: back to it)" } else { "" }));
    if let Some(u) = &m.upstream {
        s.push_str(&format!("  upstream  {u}  ↑{} ↓{}\n", m.ahead, m.behind));
    }
    if m.branch.is_none() && !m.contained_in.is_empty() {
        s.push_str(&format!("  in        {}\n", m.contained_in.join(", ")));
    }
    if m.dirty > 0 {
        s.push_str(&format!("  changed   {} file(s) inside (Enter: its own status)\n", m.dirty));
    }
    if m.conflict {
        s.push_str("  CONFLICT  the merge left two commits for it: check one out, then a\n");
    }
    s
}

fn q(s: &str) -> String {
    crate::tasks::q(s)
}

impl App {
    /// `:git` / `␣Gg`: the git view of the project's repository.
    pub(crate) fn open_git(&mut self, tab: Option<Tab>) {
        let start = self.ws.project.as_ref().map(|p| p.root.clone()).or_else(|| self.file.as_ref().and_then(|f| f.parent().map(|p| p.to_path_buf()))).unwrap_or_else(|| PathBuf::from("."));
        let Some(top) = git::toplevel(&start) else {
            self.error(format!("{}: not in a git repository", start.display()));
            return;
        };
        let project = start.canonicalize().ok().and_then(|s| s.strip_prefix(top.canonicalize().unwrap_or(top.clone())).ok().map(|r| r.to_string_lossy().to_string())).unwrap_or_default();
        let mut v = GitView { stack: vec![top], project, tab: tab.unwrap_or(Tab::Status), status: Status::default(), rows: vec![], subs: vec![], log: vec![], branches: vec![], sel: [0; 4], preview: String::new(), pscroll: 0, input: None, list_h: 20, err: None };
        v.reload();
        self.git = Some(v);
        self.raise_view(ViewId::Git);
    }

    pub(crate) fn git_reload(&mut self) {
        if let Some(v) = self.git.as_mut() {
            v.reload();
        }
    }

    /// A git command here and now (local, quick): the view reloads after it.
    fn git_do(&mut self, dir: &Path, args: &[&str], ok: &str) -> bool {
        let r = git::run(dir, args);
        self.git_reload();
        match r {
            Ok(_) => {
                if !ok.is_empty() {
                    self.info(ok.to_string());
                }
                true
            }
            Err(e) => {
                self.error(e);
                false
            }
        }
    }

    /// A git command that may talk to a remote: a task, in the log pane.
    fn git_task(&mut self, name: &str, dir: &Path, cmd: String) {
        let s = crate::tasks::Spec {
            name: name.into(),
            kind: crate::tasks::Kind::Other,
            cmd,
            cwd: dir.to_path_buf(),
            // never wait for a password at a prompt nobody sees
            env: vec![("GIT_TERMINAL_PROMPT".into(), "0".into()), ("GIT_SSH_COMMAND".into(), std::env::var("GIT_SSH_COMMAND").unwrap_or_else(|_| "ssh -o BatchMode=yes".into()))],
            before: None,
            then: None,
        };
        self.start_task(s);
    }

    pub(crate) fn git_key(&mut self, k: KeyEvent) {
        let Some(mut v) = self.git.take() else { return };
        let keep = self.git_key_in(&mut v, k);
        if keep && self.git.is_none() {
            self.git = Some(v);
        }
    }

    /// Returns false when the view closes.
    fn git_key_in(&mut self, v: &mut GitView, k: KeyEvent) -> bool {
        // a question, or a line being typed
        if let Some((what, mut text)) = v.input.take() {
            if let Input::Confirm(c) = &what {
                if matches!(k.code, KeyCode::Char('y' | 'Y')) {
                    let repo = v.repo().to_path_buf();
                    self.git = Some(std::mem::replace(v, empty_view()));
                    match c {
                        Confirm::Discard(path, untracked) => {
                            if *untracked {
                                self.git_do(&repo, &["clean", "-f", "-q", "--", path], &format!("{path} deleted"));
                            } else {
                                self.git_do(&repo, &["checkout", "-q", "--", path], &format!("{path}: changes discarded"));
                            }
                        }
                        Confirm::DeleteBranch(b) => {
                            self.git_do(&repo, &["branch", "-d", b], &format!("branch {b} deleted"));
                        }
                    }
                    *v = self.git.take().unwrap_or_else(empty_view);
                } else {
                    self.info("cancelled");
                }
                return true;
            }
            match text.key(k) {
                LineKey::Esc => self.info("cancelled"),
                LineKey::Enter => {
                    let repo = v.repo().to_path_buf();
                    let t = text.trim().to_string();
                    if t.is_empty() {
                        self.error("empty: nothing done");
                        return true;
                    }
                    self.git = Some(std::mem::replace(v, empty_view()));
                    match what {
                        Input::Commit => {
                            self.git_do(&repo, &["commit", "-q", "-m", &t], "committed");
                        }
                        Input::Amend => {
                            self.git_do(&repo, &["commit", "-q", "--amend", "-m", &t], "commit amended");
                        }
                        Input::NewBranch => {
                            self.git_do(&repo, &["checkout", "-q", "-b", &t], &format!("on the new branch {t}"));
                        }
                        Input::Confirm(_) => {}
                    }
                    *v = self.git.take().unwrap_or_else(empty_view);
                }
                _ => v.input = Some((what, text)),
            }
            return true;
        }
        let repo = v.repo().to_path_buf();
        // moving and the tabs
        if let Some(to) = list_key(k, v.sel(), v.len(), v.list_h) {
            v.set_sel(to);
            v.update_preview();
            return true;
        }
        let moved = match k.code {
            KeyCode::Tab | KeyCode::BackTab => {
                let i = v.tab.index();
                let d = if k.code == KeyCode::Tab { 1 } else { TABS.len() - 1 };
                v.tab = TABS[(i + d) % TABS.len()];
                true
            }
            KeyCode::Char(c @ '1'..='4') => {
                v.tab = TABS[c as usize - '1' as usize];
                true
            }
            _ => false,
        };
        if moved {
            v.update_preview();
            return true;
        }
        match k.code {
            KeyCode::Char('J') => {
                v.pscroll += 3;
                return true;
            }
            KeyCode::Char('K') => {
                v.pscroll = v.pscroll.saturating_sub(3);
                return true;
            }
            KeyCode::Char('q') | KeyCode::Esc => {
                if v.stack.len() > 1 {
                    v.stack.pop();
                    v.tab = Tab::Submodules;
                    v.reload();
                    return true;
                }
                return false;
            }
            KeyCode::Char('r') => {
                v.reload();
                self.info("reloaded");
                return true;
            }
            KeyCode::Char('f') if v.tab != Tab::Submodules => {
                self.git_task("git fetch", &repo, "git fetch --all --prune --tags".into());
                return true;
            }
            KeyCode::Char('p') => {
                self.git_task("git pull", &repo, "git pull --ff-only".into());
                return true;
            }
            KeyCode::Char('P') => {
                // no upstream yet: push it and set it
                let cmd = match (&v.status.head.branch, &v.status.head.upstream) {
                    (Some(b), None) => format!("git push -u origin {}", q(b)),
                    _ => "git push".into(),
                };
                self.git_task("git push", &repo, cmd);
                return true;
            }
            KeyCode::Char('z') => {
                self.git = Some(std::mem::replace(v, empty_view()));
                self.git_do(&repo, &["stash", "push", "-u", "-q"], "changes stashed (Z brings them back)");
                *v = self.git.take().unwrap_or_else(empty_view);
                return true;
            }
            KeyCode::Char('Z') => {
                self.git = Some(std::mem::replace(v, empty_view()));
                self.git_do(&repo, &["stash", "pop", "-q"], "stash applied");
                *v = self.git.take().unwrap_or_else(empty_view);
                return true;
            }
            _ => {}
        }
        // the tab's own keys
        self.git = Some(std::mem::replace(v, empty_view()));
        let keep = match self.git.as_ref().map(|g| g.tab).unwrap_or(Tab::Status) {
            Tab::Status => self.git_status_key(k),
            Tab::Submodules => self.git_sub_key(k),
            Tab::Log => self.git_log_key(k),
            Tab::Branches => self.git_branch_key(k),
        };
        *v = self.git.take().unwrap_or_else(empty_view);
        keep
    }

    fn git_status_key(&mut self, k: KeyEvent) -> bool {
        let Some(v) = self.git.as_ref() else { return false };
        let repo = v.repo().to_path_buf();
        let cur = v.change().map(|(c, a)| (c.clone(), a));
        let head_born = !v.status.head.oid.is_empty() && v.status.head.oid != "(initial)";
        match (k.code, cur) {
            (KeyCode::Char('s'), Some((c, a))) => {
                match a {
                    Area::Staged if head_born => self.git_do(&repo, &["restore", "--staged", "--", &c.path], &format!("{} unstaged", c.path)),
                    Area::Staged => self.git_do(&repo, &["rm", "--cached", "-q", "--", &c.path], &format!("{} unstaged", c.path)),
                    Area::Conflict => self.git_do(&repo, &["add", "--", &c.path], &format!("{}: marked resolved", c.path)),
                    _ => self.git_do(&repo, &["add", "--", &c.path], &format!("{} staged", c.path)),
                };
            }
            (KeyCode::Char('a'), _) => {
                self.git_do(&repo, &["add", "-A"], "everything staged");
            }
            (KeyCode::Char('u'), _) if head_born => {
                self.git_do(&repo, &["reset", "-q"], "everything unstaged");
            }
            (KeyCode::Char('d'), Some((c, a))) => match a {
                Area::Staged | Area::Conflict => self.error(format!("{}: unstage it first (s)", c.path)),
                _ if c.sub.is_some() => self.error(format!("{}: a submodule: u in the submodules tab brings it back to the recorded commit", c.path)),
                _ => {
                    let untracked = a == Area::Untracked;
                    let what = if untracked { format!("delete {} (untracked)? y/n", c.path) } else { format!("discard the changes to {}? y/n", c.path) };
                    if let Some(v) = self.git.as_mut() {
                        v.input = Some((Input::Confirm(Confirm::Discard(c.path.clone(), untracked)), what.into()));
                    }
                }
            },
            (KeyCode::Char('c'), _) => {
                let staged = self.git.as_ref().map(|v| v.rows.iter().any(|(a, _)| *a == Area::Staged)).unwrap_or(false);
                if !staged {
                    self.error("nothing staged (s stages a file, a everything)");
                } else if let Some(v) = self.git.as_mut() {
                    v.input = Some((Input::Commit, LineEdit::default()));
                }
            }
            (KeyCode::Char('C'), _) => {
                if let Some(v) = self.git.as_mut() {
                    let last = v.log.first().map(|c| c.subject.clone()).unwrap_or_default();
                    v.input = Some((Input::Amend, last.into()));
                }
            }
            (KeyCode::Enter | KeyCode::Char('o'), Some((c, _))) => {
                if c.sub.is_some() {
                    if let Some(v) = self.git.as_mut() {
                        v.tab = Tab::Submodules;
                        if let Some(i) = v.subs.iter().position(|m| m.path == c.path) {
                            v.sel[Tab::Submodules.index()] = i;
                        }
                        v.update_preview();
                    }
                } else {
                    let f = repo.join(&c.path);
                    if f.is_file() {
                        self.git = None;
                        self.open_file(&f.display().to_string());
                        return false;
                    }
                }
            }
            _ => {}
        }
        true
    }

    fn git_sub_key(&mut self, k: KeyEvent) -> bool {
        let Some(v) = self.git.as_ref() else { return false };
        let repo = v.repo().to_path_buf();
        let Some(m) = v.sub().cloned() else {
            if k.code == KeyCode::Char('U') {
                self.git_task("submodules update", &repo, "git submodule update --init --recursive".into());
            }
            return true;
        };
        let dir = repo.join(&m.path);
        match k.code {
            KeyCode::Enter => {
                if !m.inited {
                    self.error(format!("{}: not initialised (u)", m.path));
                } else if let Some(v) = self.git.as_mut() {
                    v.stack.push(dir);
                    v.tab = Tab::Status;
                    v.sel = [0; 4];
                    v.reload();
                    self.info(format!("{}: its own repository · q back to the parent", m.path));
                }
            }
            KeyCode::Char('u') => self.git_task(&format!("update {}", m.path), &repo, format!("git submodule update --init -- {}", q(&m.path))),
            KeyCode::Char('U') => self.git_task("submodules update", &repo, "git submodule update --init --recursive".into()),
            KeyCode::Char('f') if m.inited => self.git_task(&format!("fetch {}", m.path), &dir, "git fetch --all --prune --tags".into()),
            KeyCode::Char('l') if m.inited => {
                // on a branch: pull it; detached: the branch .gitmodules sets first
                let cmd = match (&m.branch, m.branch_cfg.clone()) {
                    (Some(_), _) => "git pull --ff-only".to_string(),
                    (None, Some(b)) => format!("git checkout {} && git pull --ff-only", q(&b)),
                    (None, None) => {
                        self.error(format!("{}: detached, and no branch in .gitmodules (c checks one out)", m.path));
                        return true;
                    }
                };
                self.git_task(&format!("pull {}", m.path), &dir, cmd);
            }
            KeyCode::Char('a') => {
                self.git_do(&repo, &["add", "--", &m.path], &format!("{}: its commit recorded in the parent (staged; c commits)", m.path));
            }
            KeyCode::Char('c') if m.inited => {
                // a branch or a tag of the submodule
                let mut items = Vec::new();
                for b in git::branches(&dir).unwrap_or_default() {
                    items.push(PickItem {
                        label: b.name.clone(),
                        detail: format!("{}{} {} {}", if b.remote { "remote · " } else { "" }, b.short, b.track, b.subject),
                        tag: Some(if b.remote { "REMOTE" } else { "BRANCH" }),
                        act: PickAct::Cmd(format!("git checkout-sub {} {}", b.name, m.path)),
                    });
                }
                for t in git::tags(&dir) {
                    items.push(PickItem { label: t.clone(), detail: String::new(), tag: Some("TAG"), act: PickAct::Cmd(format!("git checkout-sub {} {}", t, m.path)) });
                }
                self.open_picker(&format!("check out in {}", m.path), items);
            }
            _ => {}
        }
        true
    }

    fn git_log_key(&mut self, k: KeyEvent) -> bool {
        let Some(v) = self.git.as_ref() else { return false };
        if let (KeyCode::Char('y'), Some(c)) = (k.code, v.log.get(v.sel())) {
            let h = c.hash.clone();
            let how = crate::clipboard::copy(&h);
            self.info(format!("{} copied ({how})", &h[..h.len().min(12)]));
        }
        true
    }

    fn git_branch_key(&mut self, k: KeyEvent) -> bool {
        let Some(v) = self.git.as_ref() else { return false };
        let repo = v.repo().to_path_buf();
        let b = v.branches.get(v.sel()).cloned();
        let locals: Vec<String> = v.branches.iter().filter(|x| !x.remote).map(|x| x.name.clone()).collect();
        match (k.code, b) {
            (KeyCode::Enter, Some(b)) if b.current => self.info(format!("already on {}", b.name)),
            (KeyCode::Enter, Some(b)) if !b.remote => {
                self.git_do(&repo, &["checkout", "-q", &b.name], &format!("on {}", b.name));
            }
            (KeyCode::Enter, Some(b)) => {
                // a remote branch: its local branch (made, tracking it, if missing)
                let local = b.name.split_once('/').map(|(_, n)| n.to_string()).unwrap_or(b.name.clone());
                if locals.contains(&local) {
                    self.git_do(&repo, &["checkout", "-q", &local], &format!("on {local}"));
                } else {
                    self.git_do(&repo, &["checkout", "-q", "--track", &b.name], &format!("on {local}, tracking {}", b.name));
                }
            }
            (KeyCode::Char('n'), _) => {
                if let Some(v) = self.git.as_mut() {
                    v.input = Some((Input::NewBranch, LineEdit::default()));
                }
            }
            (KeyCode::Char('D'), Some(b)) if !b.remote && !b.current => {
                if let Some(v) = self.git.as_mut() {
                    v.input = Some((Input::Confirm(Confirm::DeleteBranch(b.name.clone())), format!("delete the branch {}? y/n", b.name).into()));
                }
            }
            (KeyCode::Char('D'), Some(b)) if b.current => self.error("the current branch: check out another first"),
            _ => {}
        }
        true
    }

    /// `:git …`: the view, or what its pickers ask.
    pub(crate) fn git_command(&mut self, arg: Option<&str>) {
        let mut it = arg.unwrap_or("").splitn(3, ' ');
        match it.next().unwrap_or("") {
            "" | "status" => self.open_git(None),
            "sub" | "submodules" => self.open_git(Some(Tab::Submodules)),
            "log" => self.open_git(Some(Tab::Log)),
            "branches" => self.open_git(Some(Tab::Branches)),
            "fetch" | "pull" | "push" => {
                let what = arg.unwrap_or("fetch").split(' ').next().unwrap_or("fetch").to_string();
                let start = self.ws.project.as_ref().map(|p| p.root.clone()).unwrap_or_else(|| PathBuf::from("."));
                let Some(top) = git::toplevel(&start) else {
                    self.error("not in a git repository");
                    return;
                };
                let cmd = match what.as_str() {
                    "fetch" => "git fetch --all --prune --tags",
                    "pull" => "git pull --ff-only",
                    _ => "git push",
                };
                self.git_task(&format!("git {what}"), &top, cmd.into());
            }
            "checkout-sub" => {
                // the ref first: a path can have spaces
                let Some((r, path)) = arg.and_then(|a| a.split_once(' ')).and_then(|(_, a)| a.trim().split_once(' ')) else { return };
                let Some(repo) = self.git.as_ref().map(|v| v.repo().to_path_buf()) else { return };
                let dir = repo.join(path);
                // a remote branch: its local one (made, tracking it, if missing)
                let locals: Vec<String> = git::branches(&dir).unwrap_or_default().into_iter().filter(|b| !b.remote).map(|b| b.name).collect();
                let remote = git::branches(&dir).unwrap_or_default().into_iter().any(|b| b.remote && b.name == r);
                if remote {
                    let local = r.split_once('/').map(|(_, n)| n).unwrap_or(r);
                    if locals.iter().any(|l| l == local) {
                        self.git_do(&dir, &["checkout", "-q", local], &format!("{path}: on {local} (l pulls it, a records it)"));
                    } else {
                        self.git_do(&dir, &["checkout", "-q", "--track", r], &format!("{path}: on {local}, tracking {r} (a records it)"));
                    }
                } else {
                    self.git_do(&dir, &["checkout", "-q", r], &format!("{path}: on {r} (a records it in the parent)"));
                }
            }
            other => self.error(format!(":git {other}: status, sub, log, branches, fetch, pull, push")),
        }
    }
}

fn empty_view() -> GitView {
    GitView { stack: vec![], project: String::new(), tab: Tab::Status, status: Status::default(), rows: vec![], subs: vec![], log: vec![], branches: vec![], sel: [0; 4], preview: String::new(), pscroll: 0, input: None, list_h: 20, err: None }
}
