//! What the last build made of the design (results.rs). `:timing`: the clocks
//! and the paths, and from a path to the registers at its ends. `:usage`:
//! what each instance takes. `:builds`: the builds before it, to compare
//! with. And on the rows: the registers the slowest paths end in.

use super::picker::{PickAct, PickItem};
use super::App;
use crate::doc::{Block, Node, NodeKind};
use crate::results::{change, mhz, place_of, plural, shared, short, Build, Goal, Path, Place, Results, Source, Timing};
use std::collections::HashMap;
use std::path::PathBuf;

/// Paths listed of a goal that fails.
const FAILING: usize = 10;
/// Of the period: less than this to spare is said in yellow.
const CLOSE: f64 = 0.05;

#[derive(Default)]
pub struct Built {
    /// `␣vt`
    hidden: bool,
    /// the reports that were read, and when they were written (ns)
    key: Vec<(PathBuf, u128)>,
    pub(super) now: Results,
    ends: Vec<End>,
    /// (entity, label) of the instances a path that is too long is in
    inside: HashMap<(String, String), f64>,
    marks: HashMap<u64, Mark>,
    /// the build `:builds` compares with, by its time
    against: Option<u64>,
}

/// One end of a path worth showing.
struct End {
    place: Place,
    is_to: bool,
    /// the register at the other end, from here
    other: String,
    slack: f64,
    hold: bool,
    levels: usize,
    how: How,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum How {
    Fails,
    Close,
    /// the worst path of a clock that is met
    Limits,
}

/// At the end of a row.
#[derive(Clone, Debug, PartialEq)]
pub struct Mark {
    slack: f64,
    pub text: String,
    pub how: How,
    /// the file has changed since the build
    pub old: bool,
}

fn modified(f: &std::path::Path) -> Option<u128> {
    std::fs::metadata(f).ok()?.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok().map(|d| d.as_nanos())
}

fn local(secs: u64) -> String {
    let out = std::process::Command::new("date").args(["-d", &format!("@{secs}"), "+%Y-%m-%d %H:%M"]).output();
    out.ok().filter(|o| o.status.success()).map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_else(|| format!("{secs} s"))
}

fn block(n: &Node) -> Option<&Block> {
    match &n.kind {
        NodeKind::Block(b) => Some(b),
        NodeKind::Raw(_) => None,
    }
}

impl Built {
    pub fn mark(&self, id: u64) -> Option<&Mark> {
        self.marks.get(&id)
    }

    fn time(&self) -> u64 {
        self.key.iter().map(|(_, t)| *t).max().map_or(0, |t| (t / 1_000_000_000) as u64)
    }
}

impl App {
    /// The reports of the build made last, by whoever can read them.
    fn reports(&self) -> Option<Source> {
        let p = self.ws.project.as_ref()?;
        let own = Source { files: p.reports.iter().filter(|f| f.is_file()).cloned().collect(), read: crate::nextpnr::results };
        let all = crate::addon::reports(self).into_iter().chain(crate::addons::all().filter_map(|a| a.reports(self))).chain([own]);
        all.filter(|s| !s.files.is_empty()).max_by_key(|s| s.files.iter().filter_map(|f| modified(f)).max())
    }

    /// Read them, if they are not those read before. False: there are none.
    fn read_results(&mut self) -> bool {
        let Some(s) = self.reports() else {
            self.built = Built { hidden: self.built.hidden, ..Default::default() };
            return false;
        };
        let key: Vec<(PathBuf, u128)> = s.files.iter().filter_map(|f| Some((f.clone(), modified(f)?))).collect();
        if key != self.built.key {
            self.built = Built { hidden: self.built.hidden, against: self.built.against, now: (s.read)(&s.files), key, ..Default::default() };
            self.find_ends();
        }
        true
    }

    /// Where the paths worth showing start and end.
    fn find_ends(&mut self) {
        let _ = self.ws.index();
        let top = self.ws.top_or_guess().unwrap_or_default();
        let idx = self.ws.index_now();
        self.built.now.spell(idx, &top);
        let read = |f: &std::path::Path| self.text_of_file(f);
        let mut ends = Vec::new();
        let mut inside: HashMap<(String, String), f64> = HashMap::new();
        for g in self.built.now.timing.iter().flat_map(|t| &t.1.goals) {
            let period = g.wanted.map(|w| 1000.0 / w);
            for (k, p) in g.paths.iter().enumerate() {
                let how = match p.slack {
                    s if s < 0.0 => How::Fails,
                    _ if k > 0 || g.hold || !g.clock => continue,
                    s if period.is_some_and(|t| s < CLOSE * t) => How::Close,
                    _ => How::Limits,
                };
                let at = [&p.from, &p.to].map(|c| place_of(idx, &top, c, &read));
                let name = |k: usize, cell: &str| at[k].as_ref().filter(|e: &&Place| !e.object.is_empty()).map_or(cell.to_string(), |e| e.name.clone());
                let names = [name(0, &p.from), name(1, &p.to)];
                let both = shared(&names[0], &names[1]).len();
                for (k, place) in at.into_iter().enumerate() {
                    if how == How::Fails {
                        // (the instances it is in, from the top down)
                        let path = names[k].rsplit_once('/').map_or("", |x| x.0);
                        let mut above = String::new();
                        for inst in path.split('/').filter(|s| !s.is_empty()) {
                            if let Some(unit) = idx.unit_at(&top, &above) {
                                let label = inst.rsplit('.').next().unwrap_or(inst).to_ascii_lowercase();
                                let s = inside.entry((unit, label)).or_insert(p.slack);
                                *s = s.min(p.slack);
                            }
                            above = if above.is_empty() { inst.to_string() } else { format!("{above}/{inst}") };
                        }
                    }
                    if let Some(place) = place.filter(|p| !p.object.is_empty()) {
                        ends.push(End { place, is_to: k == 1, other: short(&names[1 - k][both..]), slack: p.slack, hold: g.hold, levels: p.levels, how });
                    }
                }
            }
        }
        (self.built.ends, self.built.inside) = (ends, inside);
    }

    /// The marks on the rows of the file here: it changed, or the build did.
    pub(crate) fn refresh_slack(&mut self) {
        self.built.marks.clear();
        if self.built.hidden || self.doc.lang != crate::lang::Lang::Vhdl || self.doc.plain || !self.read_results() {
            return;
        }
        if self.built.ends.is_empty() && self.built.inside.is_empty() {
            return;
        }
        let then = self.built.key.iter().map(|k| k.1).max();
        let old = self.dirty || self.file.as_ref().and_then(|f| modified(f)) > then;
        let mut marks: HashMap<u64, Mark> = HashMap::new();
        for (i, n) in self.doc.root.iter().enumerate() {
            let unit = if self.root_is(i, "entity") {
                self.root_name(i, 0)
            } else if self.root_is(i, "architecture") {
                self.arch_entity(i)
            } else {
                continue;
            };
            let unit = unit.to_ascii_lowercase();
            let ends: Vec<&End> = self.built.ends.iter().filter(|e| e.place.unit == unit).collect();
            let mut add = |id: u64, slack: f64, how: How, text: String| {
                if marks.get(&id).is_none_or(|m| slack < m.slack) {
                    marks.insert(id, Mark { slack, text, how, old });
                }
            };
            let mut stack = vec![n];
            while let Some(x) = stack.pop() {
                let Some(b) = block(x) else { continue };
                stack.extend(b.bodies.iter().flatten());
                if b.is_instance() {
                    if let Some(s) = self.built.inside.get(&(unit.clone(), b.fields[0].trim().to_ascii_lowercase())) {
                        add(x.id, *s, How::Fails, format!("{s:+.3} ns"));
                    }
                    continue;
                }
                let declares: Vec<String> = match b.tpl.as_str() {
                    "signal" | "port" | "variable" => b.fields[0].split(',').map(|s| s.trim().to_ascii_lowercase()).collect(),
                    _ => Vec::new(),
                };
                let target = match b.tpl.as_str() {
                    "varassign" | "condvar" => Some(0),
                    _ => crate::drivers::target_field(b),
                };
                // (what is given a constant is not what takes long)
                let reads = b.fields.iter().enumerate().any(|(k, f)| Some(k) != target && crate::drivers::names(f).iter().any(|n| n != "others")) || !b.bodies.is_empty();
                let target = target.filter(|_| reads).and_then(|f| crate::drivers::names(&b.fields[f]).into_iter().next());
                for e in &ends {
                    let hold = if e.hold { "hold " } else { "" };
                    if declares.contains(&e.place.object) {
                        let levels = if e.levels > 0 && !e.hold { format!(" · {}", plural(e.levels, "level")) } else { String::new() };
                        add(x.id, e.slack, e.how, format!("{hold}{:+.3} ns {} {}{levels}", e.slack, if e.is_to { "from" } else { "to" }, e.other));
                    } else if e.is_to && e.how != How::Limits && target.as_ref() == Some(&e.place.object) {
                        add(x.id, e.slack, e.how, format!("{hold}{:+.3} ns", e.slack));
                    }
                }
            }
        }
        self.built.marks = marks;
    }

    /// `:timing marks`.
    pub(super) fn toggle_slack(&mut self) {
        self.built.hidden = !self.built.hidden;
        self.refresh_slack();
        match (self.built.hidden, self.built.marks.len()) {
            (true, _) => self.info("slow paths: not shown on the rows"),
            (_, 0) if self.built.key.is_empty() => self.info("slow paths: shown on the rows, once there is a timing report"),
            (_, n) => self.info(format!("slow paths: on {} of this file", plural(n, "row"))),
        }
    }

    // ------------------------------------------------ one build, another

    /// The build the reports are of, and the one it is compared with.
    fn compared(&self) -> (Build, Option<Build>) {
        let now = Build { time: self.built.time(), ..Build::of(&self.built.now) };
        let Some(p) = &self.ws.project else { return (now, None) };
        let all = crate::results::builds(&p.root);
        let now = all.iter().find(|b| b.time == now.time && b.tool == now.tool).cloned().unwrap_or(now);
        let before = all.iter().filter(|b| b.tool == now.tool && b.time < now.time).max_by_key(|b| b.time);
        let chosen = self.built.against.and_then(|t| all.iter().find(|b| b.time == t && b.time != now.time));
        let before = chosen.or(before).cloned();
        (now, before)
    }

    /// Put the build in the history, if it is not there. `here`: it ended
    /// just now, the sources are those it was made of.
    fn keep_build(&mut self, here: bool) {
        let Some(root) = self.ws.project.as_ref().map(|p| p.root.clone()) else { return };
        let mut b = Build { time: self.built.time(), ..Build::of(&self.built.now) };
        if b.goals.is_empty() && b.instances.is_empty() && b.totals.is_empty() || crate::results::builds(&root).iter().any(|x| x.time == b.time && x.tool == b.tool) {
            return;
        }
        b.when = local(b.time);
        if here {
            b.commit = crate::git::run(&root, &["describe", "--always", "--exclude=*", "--dirty=+"]).unwrap_or_default().trim().to_string();
        }
        if let Err(e) = crate::results::keep(&root, &b) {
            log_warn!("build", "the history of the builds: {e}");
        }
    }

    /// A build ended well: what it reached, and what changed.
    pub(super) fn build_ended(&mut self) -> Option<String> {
        let before = self.built.key.clone();
        self.refresh_slack();
        // (also with the marks hidden)
        if !self.read_results() || self.built.key == before && !before.is_empty() {
            return None;
        }
        self.keep_build(true);
        let (now, then) = self.compared();
        Some(now.said(then.as_ref())).filter(|s| !s.is_empty())
    }

    /// The reports, read again if there are new ones; an error if there are
    /// none.
    fn need_results(&mut self) -> bool {
        if self.need_project().is_none() {
            return false;
        }
        if !self.read_results() {
            self.error("no report of a build: `:build` makes it (nextpnr's: reports = [\"build/report.json\"] in .blox/project.toml)");
            return false;
        }
        if self.tasks.running().is_none() {
            self.keep_build(false);
        }
        self.refresh_slack();
        true
    }

    /// What a title says about the build it is of.
    fn of_build(&self, then: Option<&Build>, file: &std::path::Path) -> String {
        let mut s = String::new();
        if let Some(b) = then {
            s.push_str(&format!(" · (…): since {}", b.when));
            if !b.commit.is_empty() {
                s.push_str(&format!(", {}", b.commit));
            }
        }
        if self.newer_sources(file) {
            s.push_str(" · older than the sources");
        }
        s
    }

    /// Has a source of the project changed since `file` was written?
    fn newer_sources(&self, file: &std::path::Path) -> bool {
        let (Some(p), Some(then)) = (&self.ws.project, modified(file)) else { return false };
        p.vhdl_files().iter().chain(p.lpf.iter()).any(|f| modified(f).is_some_and(|t| t > then))
    }

    /// `:builds`: those before the last one; `:builds <time>`: compare with
    /// that one.
    pub(crate) fn show_builds(&mut self, arg: Option<&str>) {
        if !self.need_results() {
            return;
        }
        let root = self.ws.project.as_ref().map(|p| p.root.clone()).unwrap_or_default();
        let all = crate::results::builds(&root);
        if let Some(t) = arg {
            let Some(b) = t.parse().ok().and_then(|t: u64| all.iter().find(|b| b.time == t)) else { return self.error(format!("no build {t}: :builds lists them")) };
            self.built.against = Some(b.time);
            return self.info(format!("compared with the build of {} from now on (:timing, :usage)", b.when));
        }
        let (now, then) = self.compared();
        let items = all.iter().enumerate().rev().map(|(k, b)| {
            let before = all[..k].iter().rev().find(|x| x.tool == b.tool);
            let tag = if b.time == now.time { Some("NOW") } else if then.as_ref().is_some_and(|t| t.time == b.time) { Some("SINCE") } else { None };
            let detail = [&b.commit, &b.tool].into_iter().filter(|s| !s.is_empty()).cloned().collect::<Vec<_>>().join(" · ");
            PickItem { label: format!("{}  {}", b.when, b.said(before)), detail, tag, act: PickAct::Cmd(format!("builds {}", b.time)) }
        });
        let items: Vec<PickItem> = items.collect();
        self.open_picker("builds, each with what it changed · Enter: compare the last one with it", items);
    }

    // ------------------------------------------------------------ the lists

    pub(crate) fn show_timing(&mut self) {
        if !self.need_results() {
            return;
        }
        let Some((file, timing)) = self.built.now.timing.clone().filter(|t| !t.1.goals.is_empty()) else { return self.error("no timing in the reports of the last build") };
        let (now, then) = self.compared();
        let items = self.timing_items(&file, &timing, then.as_ref());
        let title = format!("{}{}", now.verdict().unwrap_or_default(), self.of_build(then.as_ref(), &file));
        self.open_picker(&title, items);
    }

    fn timing_items(&mut self, file: &std::path::Path, timing: &Timing, then: Option<&Build>) -> Vec<PickItem> {
        let _ = self.ws.index();
        let top = self.ws.top_or_guess().unwrap_or_default();
        let idx = self.ws.index_now();
        let read = |f: &std::path::Path| self.text_of_file(f);
        let place = |cell: &str| place_of(idx, &top, cell, &read);
        let at = |line: u32| PickAct::Goto(file.to_path_buf(), line, 0);
        let mut items: Vec<PickItem> = Vec::new();
        // setup and hold of one goal together, those that fail first
        let mut all: Vec<(&Goal, Option<&Goal>)> = timing.goals.iter().filter(|p| !p.hold).map(|p| (p, timing.goals.iter().find(|h| h.hold && h.text == p.text))).collect();
        let worst = |p: &(&Goal, Option<&Goal>)| [Some(p.0), p.1].into_iter().flatten().filter_map(Goal::slack).min_by(f64::total_cmp).unwrap_or(f64::MAX);
        let errors = |p: &(&Goal, Option<&Goal>)| p.0.errors + p.1.map_or(0, |h| h.errors);
        all.sort_by(|a, b| (errors(a) == 0).cmp(&(errors(b) == 0)).then(b.0.clock.cmp(&a.0.clock)).then(worst(a).total_cmp(&worst(b))));
        for pair in &all {
            let (p, hold) = *pair;
            // (a constraint nothing is under)
            if p.scored == 0 && p.reaches.is_none() && errors(pair) == 0 {
                continue;
            }
            let was = then.and_then(|b| b.goal(&p.name)?.reaches).zip(p.reaches).map(|(b, n)| change(n, b)).unwrap_or_default();
            let label = match (p.wanted, p.reaches) {
                (Some(w), Some(r)) => format!("{}: {} MHz, reaches {}{was}", short(&p.name), mhz(w), mhz(r)),
                (Some(w), None) => format!("{}: {} MHz", short(&p.name), mhz(w)),
                _ => p.name.clone(),
            };
            let mut said = Vec::new();
            for q in [Some(p), hold].into_iter().flatten() {
                let kind = if q.hold { "hold" } else { "setup" };
                let Some(s) = q.slack() else { continue };
                said.push(match q.errors {
                    n if n > 0 && q.scored > 0 => format!("{kind} {s:+.3} ns, {} of {}", n, plural(q.scored, "path")),
                    _ => format!("{kind} {s:+.3} ns"),
                });
            }
            items.push(PickItem { label, detail: said.join(" · "), tag: Some(if errors(pair) > 0 { "FAILS" } else { "MET" }), act: at(p.line) });
            for q in [Some(p), hold].into_iter().flatten() {
                let list: Vec<&Path> = if q.errors > 0 { q.paths.iter().filter(|x| x.slack < 0.0).take(FAILING).collect() } else { Vec::new() };
                // (one that fails has the paths; else the worst of its setup)
                let list = if list.is_empty() && !q.hold && errors(pair) == 0 && q.clock { q.paths.iter().take(1).collect() } else { list };
                // the bits of a vector are one line
                let mut seen: Vec<(String, String)> = Vec::new();
                for x in list {
                    let ends = [&x.from, &x.to].map(|c| place(c));
                    let [from, to] = [(&ends[0], &x.from), (&ends[1], &x.to)].map(|(e, c)| e.as_ref().filter(|e| !e.object.is_empty()).map_or(c.to_string(), |e| e.name.clone()));
                    if seen.contains(&(from.clone(), to.clone())) {
                        continue;
                    }
                    let clocks = match (x.from_clock.is_empty(), x.to_clock.is_empty()) {
                        (false, false) if x.from_clock != x.to_clock => format!("{} → {} · ", short(&x.from_clock), short(&x.to_clock)),
                        _ => String::new(),
                    };
                    let [_, d] = &ends;
                    let act = d.as_ref().or(ends[0].as_ref()).map_or_else(|| at(x.line), |e| PickAct::Goto(e.file.clone(), e.line, 0));
                    // into the first register of a synchroniser: not a path
                    // to make faster, one to leave out
                    let unit = || idx.unit_at(&top, to.rsplit_once('/')?.0);
                    let clocks = match clocks.is_empty() || !unit().is_some_and(|u| crate::clocks::synchronises(&u, idx, &read)) {
                        true => clocks,
                        false => format!("{clocks}into a synchroniser: for a constraint to leave out · "),
                    };
                    let both = shared(&from, &to);
                    let within = if both.is_empty() { String::new() } else { format!(" · in {}", both.trim_end_matches('/')) };
                    items.push(PickItem {
                        label: format!("  {}{:+.3} ns  {} → {}", if q.hold { "hold " } else { "" }, x.slack, short(&from[both.len()..]), short(&to[both.len()..])),
                        detail: format!("{clocks}{:.3} ns, {:.0}% of it wire, {}{within}", x.delay, x.route, plural(x.levels, "level")),
                        tag: None,
                        act,
                    });
                    seen.push((from, to));
                }
            }
        }
        for (what, how, line) in &timing.loose {
            items.push(PickItem { label: format!("{what} without a timing constraint"), detail: how.clone(), tag: Some("LOOSE"), act: at(*line) });
        }
        for (from, to, line) in &timing.unrelated {
            items.push(PickItem { label: format!("{} → {}", short(from), short(to)), detail: "not checked: the two clocks are unrelated".into(), tag: Some("LOOSE"), act: at(*line) });
        }
        items
    }

    /// `:usage`: what each instance takes of the FPGA.
    pub(crate) fn show_usage(&mut self) {
        if !self.need_results() {
            return;
        }
        let (_, then) = self.compared();
        let (instances, totals) = (self.built.now.instances.clone(), self.built.now.totals.clone());
        let Some(file) = instances.as_ref().map(|i| i.0.clone()).or_else(|| totals.as_ref().map(|t| t.0.clone())) else { return self.error("nothing about the area in the reports of the last build") };
        let idx = self.ws.index_now();
        let of = |n: usize, all: usize| if all == 0 || n == 0 { String::new() } else { format!("{}%", (100 * n + all / 2) / all) };
        let more = |n: usize, was: Option<usize>| match was {
            Some(w) if w != n => format!("{:+}", n as i64 - w as i64),
            _ => String::new(),
        };
        let mut items: Vec<PickItem> = Vec::new();
        if let Some((report, totals)) = totals.filter(|t| !t.1.is_empty()) {
            let was = |what: &str, n: usize| Some(more(n, then.as_ref().and_then(|b| b.total(what)))).filter(|m| !m.is_empty()).map(|m| format!(", {m}")).unwrap_or_default();
            let said: Vec<String> = totals.iter().filter(|t| t.1 > 0).map(|(what, n, all)| format!("{n} {what} ({}{})", of(*n, *all), was(what, *n))).collect();
            items.push(PickItem { label: said.join(" · "), detail: String::new(), tag: Some("DEVICE"), act: PickAct::Goto(report, 0, 0) });
        }
        let list = instances.map(|i| i.1).unwrap_or_default();
        if let Some(top) = list.first().cloned() {
            let before = |path: &str| then.as_ref().and_then(|b| b.instances.iter().find(|i| i.0 == path));
            // (a column for what changed, when something did)
            let wide = if list.iter().any(|x| before(&x.path).is_some_and(|b| b.1 != x.luts || b.2 != x.registers)) { 6 } else { 0 };
            let row = |l: &str, dl: &str, pl: &str, r: &str, dr: &str, pr: &str, m: &str| format!("{l:>6}{dl:>wide$} {pl:>4} {r:>6}{dr:>wide$} {pr:>4} {m:>4}  ");
            items.push(PickItem { label: format!("{}instance", row("LUTs", "", "", "regs", "", "", "mem")), detail: String::new(), tag: None, act: PickAct::Goto(file.clone(), 0, 0) });
            let name = self.ws.project.as_ref().and_then(|p| p.top.clone()).unwrap_or_else(|| top.unit.clone());
            let number = |n: usize| if n == 0 { "·".to_string() } else { n.to_string() };
            for x in &list {
                let unit = idx.unit_at(&name.to_ascii_lowercase(), &x.path).and_then(|u| idx.entities.get(&u));
                let last = if x.path.is_empty() { name.clone() } else { x.path.rsplit('/').next().unwrap_or("").to_string() };
                let was = before(&x.path);
                let label = format!(
                    "{}{}{last}",
                    row(&number(x.luts), &more(x.luts, was.map(|b| b.1)), &of(x.luts, top.luts), &number(x.registers), &more(x.registers, was.map(|b| b.2)), &of(x.registers, top.registers), &number(x.memories)),
                    "  ".repeat(x.depth)
                );
                let mut detail = unit.map_or(x.unit.clone(), |e| e.name.clone());
                if x.multipliers > 0 {
                    detail.push_str(&format!(" · {}", plural(x.multipliers, "multiplier")));
                }
                let new = then.as_ref().is_some_and(|b| !b.instances.is_empty()) && was.is_none();
                let act = unit.map_or_else(|| PickAct::Goto(file.clone(), x.line, 0), |e| PickAct::Goto(e.file.clone(), e.line.saturating_sub(1), 0));
                items.push(PickItem { label, detail, tag: new.then_some("NEW"), act });
            }
            // what is no more, without what was in it
            let gone: Vec<&(String, usize, usize, usize, usize)> = then.iter().flat_map(|b| &b.instances).filter(|i| !list.iter().any(|x| x.path == i.0)).collect();
            for g in gone.iter().filter(|g| !gone.iter().any(|o| g.0.starts_with(&format!("{}/", o.0)))) {
                items.push(PickItem { label: format!("{}{}", row("·", &format!("-{}", g.1), "", "·", &format!("-{}", g.2), "", "·"), g.0), detail: "not there any more".into(), tag: Some("GONE"), act: PickAct::Goto(file.clone(), 0, 0) });
            }
        }
        let title = format!("LUTs, registers and memories of each instance{}", self.of_build(then.as_ref(), &file));
        self.open_picker(&title, items);
    }
}

#[cfg(test)]
impl Built {
    pub fn put_instances(&mut self, list: Vec<crate::results::Instance>) {
        self.now.instances = Some((PathBuf::from("area"), list));
    }
}
