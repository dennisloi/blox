//! Git for the project: status, diff, log, branches, and the submodules
//! (their branch, their version, the commit the parent records), from the
//! `git` command line. Quick reads and local changes run here, at once;
//! what may talk to a remote (fetch, pull, push, submodule update) is run by
//! the caller as a task.

use std::path::{Path, PathBuf};
use std::process::Command;

/// `git <args>` in `dir`: its output, or the error it printed.
pub fn run(dir: &Path, args: &[&str]) -> Result<String, String> {
    let out = Command::new("git")
        .args(["-c", "color.ui=false", "-c", "core.quotepath=false"])
        .args(args)
        .current_dir(dir)
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_OPTIONAL_LOCKS", "0")
        // `*` and `[` in a file's name are not a pattern
        .env("GIT_LITERAL_PATHSPECS", "1")
        .output()
        .map_err(|e| format!("git: {e}"))?;
    log_trace!("git", "git {} (in {}): {}", args.join(" "), dir.display(), out.status);
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).to_string())
    } else {
        let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
        let err = if err.is_empty() { String::from_utf8_lossy(&out.stdout).trim().to_string() } else { err };
        Err(format!("git {}: {}", args.first().copied().unwrap_or(""), err))
    }
}

fn one(dir: &Path, args: &[&str]) -> Option<String> {
    run(dir, args).ok().map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
}

/// The repository `dir` is in (its top level).
pub fn toplevel(dir: &Path) -> Option<PathBuf> {
    one(dir, &["rev-parse", "--show-toplevel"]).map(PathBuf::from)
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Head {
    /// the branch, None when detached
    pub branch: Option<String>,
    pub oid: String,
    pub upstream: Option<String>,
    pub ahead: usize,
    pub behind: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Area {
    Staged,
    Unstaged,
    Untracked,
    Conflict,
}

/// A changed path. `x` / `y`: the index / work tree letters of
/// `git status` (`M`, `A`, `D`, `R`, `?`, `U`, `.` for none).
#[derive(Clone, Debug, PartialEq)]
pub struct Change {
    pub path: String,
    /// a rename's old path
    pub from: Option<String>,
    pub x: char,
    pub y: char,
    /// a submodule: (new commit, tracked changes inside, untracked inside)
    pub sub: Option<(bool, bool, bool)>,
}

impl Change {
    /// The areas it shows in (a file staged and changed again is in both).
    pub fn areas(&self) -> Vec<Area> {
        if self.x == '?' {
            return vec![Area::Untracked];
        }
        if self.x == 'U' || self.y == 'U' || (self.x == 'A' && self.y == 'A') || (self.x == 'D' && self.y == 'D') {
            return vec![Area::Conflict];
        }
        let mut a = Vec::new();
        if self.x != '.' {
            a.push(Area::Staged);
        }
        if self.y != '.' {
            a.push(Area::Unstaged);
        }
        a
    }
}

#[derive(Clone, Debug, Default)]
pub struct Status {
    pub head: Head,
    pub changes: Vec<Change>,
}

/// `git status --porcelain=v2 --branch -z`.
pub fn status(dir: &Path) -> Result<Status, String> {
    let text = run(dir, &["status", "--porcelain=v2", "--branch", "-z", "--untracked-files=all"])?;
    Ok(parse_status(&text))
}

pub fn parse_status(text: &str) -> Status {
    let mut st = Status::default();
    let mut it = text.split('\0').peekable();
    while let Some(rec) = it.next() {
        if rec.is_empty() {
            continue;
        }
        if let Some(h) = rec.strip_prefix("# ") {
            let (k, v) = h.split_once(' ').unwrap_or((h, ""));
            match k {
                "branch.oid" => st.head.oid = v.to_string(),
                "branch.head" => st.head.branch = (v != "(detached)").then(|| v.to_string()),
                "branch.upstream" => st.head.upstream = Some(v.to_string()),
                "branch.ab" => {
                    for p in v.split_whitespace() {
                        if let Some(n) = p.strip_prefix('+') {
                            st.head.ahead = n.parse().unwrap_or(0);
                        } else if let Some(n) = p.strip_prefix('-') {
                            st.head.behind = n.parse().unwrap_or(0);
                        }
                    }
                }
                _ => {}
            }
            continue;
        }
        let kind = rec.chars().next().unwrap_or(' ');
        let f: Vec<&str> = rec.splitn(match kind { '1' => 9, '2' => 10, 'u' => 11, _ => 2 }, ' ').collect();
        let sub = |s: &str| -> Option<(bool, bool, bool)> {
            let b: Vec<char> = s.chars().collect();
            (b.first() == Some(&'S')).then(|| (b.get(1) == Some(&'C'), b.get(2) == Some(&'M'), b.get(3) == Some(&'U')))
        };
        let xy = |s: &str| {
            let mut c = s.chars();
            (c.next().unwrap_or('.'), c.next().unwrap_or('.'))
        };
        match kind {
            '1' if f.len() == 9 => {
                let (x, y) = xy(f[1]);
                st.changes.push(Change { path: f[8].to_string(), from: None, x, y, sub: sub(f[2]) });
            }
            '2' if f.len() == 10 => {
                let (x, y) = xy(f[1]);
                let from = it.next().map(String::from);
                st.changes.push(Change { path: f[9].to_string(), from, x, y, sub: sub(f[2]) });
            }
            'u' if f.len() == 11 => {
                let (x, y) = xy(f[1]);
                st.changes.push(Change { path: f[10].to_string(), from: None, x, y, sub: sub(f[2]) });
            }
            '?' if f.len() == 2 => st.changes.push(Change { path: f[1].to_string(), from: None, x: '?', y: '?', sub: None }),
            _ => {}
        }
    }
    st
}

/// The diff of a path: staged (index against HEAD) or not (work tree
/// against the index); an untracked file is shown whole.
pub fn diff(dir: &Path, c: &Change, staged: bool) -> String {
    if c.x == '?' {
        return match crate::vhdfile::read(&dir.join(&c.path)) {
            Ok((t, _)) => t.lines().take(2000).map(|l| format!("+{l}\n")).collect(),
            Err(e) => format!("{}: {e}", c.path),
        };
    }
    let mut args = vec!["diff", "--no-ext-diff", "--submodule=log"];
    if staged {
        args.push("--cached");
    }
    args.extend(["--", c.path.as_str()]);
    run(dir, &args).unwrap_or_else(|e| e)
}

#[derive(Clone, Debug, PartialEq)]
pub struct Commit {
    pub hash: String,
    pub short: String,
    pub date: String,
    pub author: String,
    pub subject: String,
    /// `HEAD -> main, origin/main, tag: v1`
    pub refs: String,
}

pub fn log(dir: &Path, n: usize, rev: Option<&str>) -> Result<Vec<Commit>, String> {
    let count = format!("-n{n}");
    let mut args = vec!["log", count.as_str(), "--date=short", "--format=%H%x1f%h%x1f%ad%x1f%an%x1f%s%x1f%D%x1e"];
    if let Some(r) = rev {
        args.push(r);
    }
    let text = match run(dir, &args) {
        Ok(t) => t,
        // a repository without commits
        Err(e) if e.contains("does not have any commits") => String::new(),
        Err(e) => return Err(e),
    };
    Ok(text
        .split('\x1e')
        .filter_map(|r| {
            let f: Vec<&str> = r.trim_start_matches('\n').split('\x1f').collect();
            (f.len() == 6).then(|| Commit { hash: f[0].into(), short: f[1].into(), date: f[2].into(), author: f[3].into(), subject: f[4].into(), refs: f[5].trim().into() })
        })
        .collect())
}

pub fn show(dir: &Path, hash: &str) -> String {
    run(dir, &["show", "--stat", "--patch", "--no-ext-diff", "--submodule=log", "--format=commit %H%nAuthor: %an <%ae>%nDate:   %ad%n%n%B", hash]).unwrap_or_else(|e| e)
}

#[derive(Clone, Debug, PartialEq)]
pub struct Branch {
    pub name: String,
    pub remote: bool,
    pub current: bool,
    pub upstream: String,
    /// `[ahead 1, behind 2]`, `[gone]`
    pub track: String,
    pub short: String,
    pub subject: String,
}

pub fn branches(dir: &Path) -> Result<Vec<Branch>, String> {
    let text = run(dir, &["for-each-ref", "--sort=-committerdate", "--format=%(refname)%1f%(HEAD)%1f%(upstream:short)%1f%(upstream:track)%1f%(objectname:short)%1f%(contents:subject)", "refs/heads", "refs/remotes"])?;
    Ok(text
        .lines()
        .filter_map(|l| {
            let f: Vec<&str> = l.split('\x1f').collect();
            if f.len() != 6 || f[0].ends_with("/HEAD") {
                return None;
            }
            let (name, remote) = match (f[0].strip_prefix("refs/heads/"), f[0].strip_prefix("refs/remotes/")) {
                (Some(n), _) => (n.to_string(), false),
                (_, Some(n)) => (n.to_string(), true),
                _ => return None,
            };
            Some(Branch { name, remote, current: f[1] == "*", upstream: f[2].into(), track: f[3].into(), short: f[4].into(), subject: f[5].into() })
        })
        .collect())
}

pub fn tags(dir: &Path) -> Vec<String> {
    run(dir, &["tag", "--sort=-creatordate"]).map(|t| t.lines().map(String::from).collect()).unwrap_or_default()
}

/// A submodule of the repository, as `.gitmodules` declares it and as it is.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Submodule {
    pub name: String,
    /// relative to the repository's top level
    pub path: String,
    pub url: String,
    /// `branch = ` in `.gitmodules`
    pub branch_cfg: Option<String>,
    /// the commit the parent records (its index)
    pub recorded: String,
    pub inited: bool,
    /// checked out in it
    pub head: String,
    /// on a branch (None: detached)
    pub branch: Option<String>,
    /// tags on its commit
    pub tags: Vec<String>,
    /// `git describe --tags --always`
    pub describe: String,
    /// changed / untracked files inside
    pub dirty: usize,
    /// against its branch's upstream
    pub ahead: usize,
    pub behind: usize,
    pub upstream: Option<String>,
    /// detached: the branches that hold its commit
    pub contained_in: Vec<String>,
    pub conflict: bool,
}

impl Submodule {
    /// The checked-out commit is not the one the parent records.
    pub fn moved(&self) -> bool {
        self.inited && !self.recorded.is_empty() && self.head != self.recorded
    }
}

/// The submodules of the repository at `top` (one level; open one to see
/// its own).
pub fn submodules(top: &Path) -> Result<Vec<Submodule>, String> {
    if !top.join(".gitmodules").is_file() {
        return Ok(Vec::new());
    }
    let cfg = run(top, &["config", "-f", ".gitmodules", "-z", "--get-regexp", r"^submodule\..*\.(path|url|branch)$"]).unwrap_or_default();
    let mut subs: Vec<Submodule> = Vec::new();
    // key, line end, value (a name or a path can have spaces)
    for l in cfg.split('\0') {
        let Some((key, val)) = l.split_once('\n') else { continue };
        let Some(rest) = key.strip_prefix("submodule.") else { continue };
        let Some((name, field)) = rest.rsplit_once('.') else { continue };
        let i = match subs.iter().position(|s| s.name == name) {
            Some(i) => i,
            None => {
                subs.push(Submodule { name: name.to_string(), ..Default::default() });
                subs.len() - 1
            }
        };
        match field {
            "path" => subs[i].path = val.to_string(),
            "url" => subs[i].url = val.to_string(),
            "branch" => subs[i].branch_cfg = Some(val.to_string()),
            _ => {}
        }
    }
    // recorded commits: the index (gitlinks have mode 160000)
    let staged = run(top, &["ls-files", "--stage", "-z"]).unwrap_or_default();
    for rec in staged.split('\0') {
        let Some((meta, path)) = rec.split_once('\t') else { continue };
        let f: Vec<&str> = meta.split_whitespace().collect();
        if f.first() != Some(&"160000") {
            continue;
        }
        if let Some(s) = subs.iter_mut().find(|s| s.path == path) {
            if f.get(2) == Some(&"0") || s.recorded.is_empty() {
                s.recorded = f.get(1).unwrap_or(&"").to_string();
            }
            if f.get(2).is_some_and(|st| *st != "0") {
                s.conflict = true;
            }
        }
    }
    for s in &mut subs {
        fill(top, s);
    }
    Ok(subs)
}

fn fill(top: &Path, s: &mut Submodule) {
    let dir = top.join(&s.path);
    s.inited = dir.join(".git").exists() && one(&dir, &["rev-parse", "--show-toplevel"]).map(|t| Path::new(&t) == dir.canonicalize().unwrap_or(dir.clone())).unwrap_or(false);
    if !s.inited {
        return;
    }
    s.head = one(&dir, &["rev-parse", "HEAD"]).unwrap_or_default();
    s.branch = one(&dir, &["symbolic-ref", "-q", "--short", "HEAD"]);
    s.tags = run(&dir, &["tag", "--points-at", "HEAD"]).map(|t| t.lines().map(String::from).collect()).unwrap_or_default();
    s.describe = one(&dir, &["describe", "--tags", "--always"]).unwrap_or_default();
    s.dirty = run(&dir, &["status", "--porcelain"]).map(|t| t.lines().count()).unwrap_or(0);
    if s.branch.is_some() {
        s.upstream = one(&dir, &["rev-parse", "--abbrev-ref", "--symbolic-full-name", "@{u}"]);
        if s.upstream.is_some() {
            if let Some(ab) = one(&dir, &["rev-list", "--left-right", "--count", "HEAD...@{u}"]) {
                let mut n = ab.split_whitespace().map(|x| x.parse().unwrap_or(0));
                s.ahead = n.next().unwrap_or(0);
                s.behind = n.next().unwrap_or(0);
            }
        }
    } else {
        s.contained_in = run(&dir, &["branch", "-a", "--contains", "HEAD", "--format=%(refname:short)"])
            .map(|t| t.lines().filter(|l| !l.ends_with("/HEAD") && !l.starts_with('(')).map(String::from).collect())
            .unwrap_or_default();
    }
}
