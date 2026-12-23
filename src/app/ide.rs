//! Project-level actions: the project in the analyzer, problems, go to a
//! place in a file, go to definition, project commands.

use super::picker::{PickAct, PickItem};
use super::App;
use crate::analysis::Sev;
use crate::doc::RowKind;
use crate::project::PSev;
use std::path::{Path, PathBuf};

/// Lines compared for "the same line" (whitespace and case don't matter).
fn norm(l: &str) -> String {
    l.split_whitespace().collect::<Vec<_>>().join(" ").to_ascii_lowercase()
}

/// Line `line` of `disk` (a file as a tool saw it) in `compiled` (the same
/// file as blox writes it): the one with the same word of it. No word there
/// (a comment): the nearest line with the same content, else the nearest one
/// that has the word at `col`.
pub fn map_line(disk: &str, line: usize, col: usize, compiled: &str) -> usize {
    let dl: Vec<&str> = disk.lines().collect();
    let cl: Vec<&str> = compiled.lines().collect();
    if cl.is_empty() {
        return 0;
    }
    if disk == compiled {
        return line.min(cl.len() - 1);
    }
    if let Some((to, _)) = crate::import::Origins::of(disk, compiled).forth(line as u32, col as u32) {
        return to as usize;
    }
    let guess = if dl.is_empty() { 0 } else { line * cl.len() / dl.len().max(1) };
    let want = dl.get(line).map(|l| norm(l)).unwrap_or_default();
    let near = |pred: &dyn Fn(&str) -> bool| -> Option<usize> { (0..cl.len()).filter(|&i| pred(cl[i])).min_by_key(|&i| (i as isize - guess as isize).abs()) };
    if !want.is_empty() {
        // the same line, or a line that is a reformatted version of it
        if let Some(i) = near(&|l| norm(l) == want) {
            return i;
        }
        let words: Vec<&str> = want.split(|c: char| !c.is_alphanumeric() && c != '_').filter(|w| w.len() > 1).collect();
        if words.len() >= 2 {
            if let Some(i) = near(&|l| {
                let n = norm(l);
                words.iter().all(|w| n.contains(w))
            }) {
                return i;
            }
        }
        // the word under the column
        let src = dl.get(line).copied().unwrap_or("");
        let b = src.char_indices().nth(col).map(|(b, _)| b).unwrap_or(src.len());
        let start = src[..b].rfind(|c: char| !c.is_alphanumeric() && c != '_').map(|i| i + 1).unwrap_or(0);
        let end = src[b..].find(|c: char| !c.is_alphanumeric() && c != '_').map(|i| b + i).unwrap_or(src.len());
        let word = src[start..end].to_ascii_lowercase();
        if word.len() > 1 {
            if let Some(i) = near(&|l| l.to_ascii_lowercase().contains(&word)) {
                return i;
            }
        }
    }
    guess.min(cl.len() - 1)
}

impl App {
    /// Give the analyzer the project's files (or nothing without a project).
    pub(crate) fn send_project(&mut self) {
        if let Some(p) = &self.ws.project {
            // testbenches need their framework's libraries: analysed when opened, not project wide
            let files: Vec<PathBuf> = p.vhdl_files().into_iter().filter(|f| !p.is_testbench(f)).collect();
            self.analyzer.send(crate::analysis::Req::Project { files, library: p.library.clone(), vendor: crate::addon::vendor_libraries() });
        }
        if let Some(p) = &self.ws.project {
            let root = p.root.clone();
            self.explorer.root = root;
            self.explorer.rebuild();
        }
    }

    /// Is `f` one of the files that define the project (and the LSP)?
    pub(crate) fn is_project_file(&self, f: &Path) -> bool {
        let c = crate::workspace::canon(f);
        let name = c.file_name().map(|n| n.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
        (name == "vhdl_ls.toml" || c.ends_with(crate::project::FILE) || crate::addon::is_project_file(&name))
            && self.ws.project.as_ref().map(|p| c.starts_with(&p.root)).unwrap_or(true)
    }

    /// `␣R` / `:reload`: save, quit, and run the binary again (the new one
    /// after `cargo build`) on the same file, at the same line.
    pub(crate) fn reload_app(&mut self) {
        // what cannot be saved is said by it
        if self.any_dirty() && !self.save_all() {
            return;
        }
        if let Some(why) = self.quit_blocked() {
            return self.error(why);
        }
        let mut args = Vec::new();
        if let Some(f) = &self.file {
            args.push(f.display().to_string());
            // the compiled line of the cursor row: ids don't survive the exec
            if let Some(r) = self.rows.get(self.cur.row) {
                if let Some(l) = self.compiled.owner.iter().position(|&(id, k, sub)| id == r.id && k == r.kind && sub == r.sub) {
                    std::env::set_var("BLOX_RELOAD_LINE", l.to_string());
                }
            }
        } else if let Some(p) = &self.ws.project {
            args.push(p.root.display().to_string());
        }
        // the explorer: shown, focused, the selection, the open folders
        let ex = &self.explorer;
        let mut state = format!("{} {} {}", ex.visible as u8, ex.focused as u8, ex.sel);
        for d in &ex.open {
            state.push('\n');
            state.push_str(&d.display().to_string());
        }
        std::env::set_var("BLOX_RELOAD_EXPLORER", state);
        std::env::set_var("BLOX_RELOADED", "1");
        self.reload = Some(args);
        self.quit = true;
    }

    /// After a `:reload`: back to the line the cursor was on.
    pub(crate) fn restore_after_reload(&mut self) {
        if std::env::var_os("BLOX_RELOADED").is_none() {
            return;
        }
        std::env::remove_var("BLOX_RELOADED");
        if let Some(line) = std::env::var("BLOX_RELOAD_LINE").ok().and_then(|l| l.parse::<usize>().ok()) {
            std::env::remove_var("BLOX_RELOAD_LINE");
            if let Some(&(id, kind, _)) = self.compiled.owner.get(line.min(self.compiled.owner.len().saturating_sub(1))) {
                let kind = if matches!(kind, RowKind::Ghost(_)) { RowKind::Header } else { kind };
                self.jump_to(id, kind);
            }
        }
        if let Ok(state) = std::env::var("BLOX_RELOAD_EXPLORER") {
            std::env::remove_var("BLOX_RELOAD_EXPLORER");
            let mut lines = state.lines();
            let head: Vec<usize> = lines.next().unwrap_or("").split(' ').filter_map(|x| x.parse().ok()).collect();
            if let [visible, focused, sel] = head[..] {
                self.explorer.open.extend(lines.map(PathBuf::from));
                self.explorer.rebuild();
                self.explorer.visible = visible == 1;
                self.explorer.focused = visible == 1 && focused == 1;
                self.explorer.sel = sel.min(self.explorer.entries.len().saturating_sub(1));
            }
        }
        self.info(format!("reloaded · blox {}", crate::VERSION));
    }

    /// `:lsp`: a fresh analysis: the project re-read, a new vhdl_lang
    /// project, every open VHDL buffer sent again.
    pub(crate) fn restart_lsp(&mut self) {
        self.analyzer = crate::analysis::Analyzer::spawn();
        self.analysis_gone = false;
        self.sent_path.clear();
        self.project_diags.clear();
        if self.ws.project.is_some() {
            self.ws.reload();
        } else {
            let here = self.file.as_ref().and_then(|f| f.parent().map(|p| p.to_path_buf())).unwrap_or_else(|| PathBuf::from("."));
            self.ws = crate::workspace::Workspace::open(&here);
        }
        self.send_project();
        // parked buffers keep their edits in the new analysis
        for id in self.buffer_ids() {
            if id == self.active {
                continue;
            }
            let path = self.analysis_path(id);
            if let Some(Some(b)) = self.bufs.get(id) {
                if b.doc.lang == crate::lang::Lang::Vhdl {
                    let (text, gen) = (b.compiled.text.clone(), b.gen);
                    self.sent_path.insert(id, path.clone());
                    self.analyzer.send(crate::analysis::Req::Analyze { path, text, gen });
                }
            }
        }
        self.refresh();
        let what = self.ws.project.as_ref().map(|p| format!("{} files", p.vhdl_files().len())).unwrap_or_else(|| "no project".into());
        self.info(format!("analysis restarted · {what}"));
    }

    pub(crate) fn reload_project(&mut self) {
        if self.ws.project.is_none() {
            let here = self.file.as_ref().and_then(|f| f.parent().map(|p| p.to_path_buf())).unwrap_or_else(|| PathBuf::from("."));
            self.ws = crate::workspace::Workspace::open(&here);
        } else {
            self.ws.reload();
        }
        self.send_project();
        self.refresh();
        match &self.ws.project {
            Some(p) => {
                let n = p.problems.iter().filter(|x| x.sev >= PSev::Warning).count();
                let msg = format!("project {} · {} problem(s)", p.summary(), n);
                self.info(msg);
            }
            None => self.error("no project here (.blox/project.toml or vhdl_ls.toml; :project init makes one)"),
        }
    }

    /// Move to line / column `line`, `col` of `file` as the analyzer or a
    /// tool saw it (the file on disk, or the compiled text of its buffer).
    pub(crate) fn goto_location(&mut self, file: &Path, line: u32, col: u32, what: &str) {
        let c = crate::workspace::canon(file);
        let was_open = self.buffer_ids().iter().any(|&b| self.buffer_file(b).map(|f| crate::workspace::canon(f) == c).unwrap_or(false));
        let open_virtual = self.buffer_for_path(&c);
        if let Some(b) = open_virtual.filter(|_| !was_open) {
            self.switch_buffer(b);
        } else {
            self.open_file(&c.display().to_string());
        }
        // an open buffer is analysed as its compiled text; a file that was
        // just opened was seen as its text on disk
        let target = if was_open || open_virtual.is_some() {
            (line as usize).min(self.compiled.lines.len().saturating_sub(1))
        } else {
            let disk = crate::vhdfile::text(&c).unwrap_or_default();
            map_line(&disk, line as usize, col as usize, &self.compiled.text)
        };
        if let Some(&(id, kind, _)) = self.compiled.owner.get(target) {
            let kind = if matches!(kind, RowKind::Ghost(_)) { RowKind::Header } else { kind };
            self.jump_to(id, kind);
        }
        if !what.is_empty() {
            self.info(what.to_string());
        }
    }

    /// `gd`: the declaration of the name under the cursor (vhdl_lang).
    pub(crate) fn goto_definition(&mut self) {
        if self.doc.lang != crate::lang::Lang::Vhdl {
            self.constraint_definition();
            return;
        }
        self.lsp_request(crate::analysis::LspKind::Definition);
    }

    /// The name under the cursor, asked to vhdl_lang (`gd` `gr` `gi` `K`).
    pub(crate) fn lsp_request(&mut self, kind: crate::analysis::LspKind) {
        if self.doc.lang != crate::lang::Lang::Vhdl {
            self.error("in VHDL files");
            return;
        }
        let Some(r) = self.row().cloned() else { return };
        let Some(nl) = self.compiled.map.get(&r.id) else { return };
        let at = nl.place(self.cur.field, self.cur.ch).filter(|_| r.kind == RowKind::Header);
        let (line, col) = at.unwrap_or((nl.line_of(r.kind).unwrap_or(nl.header), 0));
        // a number of its own: the text is the same, its diagnostics still count
        self.req_gen += 1;
        self.def_req = Some(self.req_gen);
        let path = self.analysis_path(self.active);
        self.analyzer.send(crate::analysis::Req::Lsp { kind, path, text: self.compiled.text.clone(), line, col, gen: self.req_gen });
    }

    #[cfg_attr(not(test), allow(dead_code))]
    pub fn lsp_pending(&self) -> bool {
        self.def_req.is_some()
    }

    /// The answer to `gd` `gr` `gi` `K`.
    pub(crate) fn lsp_answer(&mut self, kind: crate::analysis::LspKind, at: Vec<(PathBuf, u32, u32)>, what: String) {
        use crate::analysis::LspKind as K;
        if at.is_empty() && kind != K::Hover {
            if what.is_empty() {
                self.error("nothing found for the name here");
            } else {
                self.info(format!("{what} (no source position)"));
            }
            return;
        }
        match kind {
            K::Hover => {
                let one: String = what.lines().map(|l| l.trim()).collect::<Vec<_>>().join(" ");
                if one.is_empty() {
                    self.error("nothing known about the name here");
                } else {
                    self.info(one);
                }
            }
            K::Definition if at.len() == 1 => {
                let (f, l, c) = at[0].clone();
                self.goto_location(&f, l, c, &what);
            }
            _ => {
                let rel = |f: &Path| self.ws.project.as_ref().map(|p| p.rel_path(f)).unwrap_or_else(|| f.display().to_string());
                let items: Vec<PickItem> = at
                    .iter()
                    .map(|(f, l, c)| {
                        let line = self.text_of_file(f).and_then(|t| t.lines().nth(*l as usize).map(|s| s.trim().to_string())).unwrap_or_default();
                        PickItem { label: line, detail: format!("{}:{}", rel(f), l + 1), tag: None, act: PickAct::Goto(f.clone(), *l, *c) }
                    })
                    .collect();
                let title = match kind {
                    K::References => format!("{} reference(s) to {what}", items.len()),
                    K::Implementation => format!("implementations of {what}"),
                    _ => what.clone(),
                };
                self.open_picker(&title, items);
            }
        }
    }

    /// `gd` in a constraint file: the declaration of the port / net.
    fn constraint_definition(&mut self) {
        let Some(text) = self.field_text(self.cur.row, self.cur.field).map(|s| s.trim().trim_matches('"').to_string()) else { return };
        let name = text.split_whitespace().next().unwrap_or("").to_string();
        let Some(top) = self.ws.top_or_guess() else {
            self.error("no top entity (no project)");
            return;
        };
        let idx = self.ws.index();
        let found = match idx.resolve_net(&top, &name) {
            Ok((unit, sig)) => idx.archs.get(&unit).filter(|a| a.signals.iter().any(|s| s.name == sig.name)).map(|a| (a.file.clone(), sig.line)).or_else(|| idx.entities.get(&unit).map(|e| (e.file.clone(), sig.line))),
            Err(e) => {
                self.error(e);
                return;
            }
        };
        if let Some((f, l)) = found {
            self.goto_location(&f, l, 0, &name);
        }
    }

    /// `:problems` / `␣xx`: the project (configuration) problems, then every
    /// diagnostic of every file.
    pub(crate) fn problem_items(&self) -> Vec<PickItem> {
        let mut out = Vec::new();
        if let Some(p) = &self.ws.project {
            for pr in &p.problems {
                out.push(PickItem {
                    label: pr.msg.clone(),
                    detail: pr.file.as_ref().map(|f| p.rel_path(f)).unwrap_or_else(|| "project".into()),
                    tag: Some(match pr.sev {
                        PSev::Error => "ERROR",
                        PSev::Warning => "WARN",
                        PSev::Info => "INFO",
                    }),
                    act: match &pr.file {
                        Some(f) => PickAct::Open(f.clone()),
                        None => PickAct::Cmd("project".into()),
                    },
                });
            }
        }
        let rel = |f: &Path| self.ws.project.as_ref().map(|p| p.rel_path(f)).unwrap_or_else(|| f.display().to_string());
        let mut diags: Vec<&(PathBuf, crate::analysis::Diag)> = self.project_diags.iter().filter(|(_, d)| d.sev >= Sev::Warning).collect();
        diags.sort_by_key(|(f, d)| (std::cmp::Reverse(d.sev), f.clone(), d.line));
        for (f, d) in diags {
            out.push(PickItem {
                label: d.msg.lines().next().unwrap_or("").to_string(),
                detail: format!("{}:{}", rel(f), d.line + 1),
                tag: Some(if d.sev == Sev::Error { "ERROR" } else { "WARN" }),
                act: PickAct::Goto(f.clone(), d.line, d.col),
            });
        }
        // build / task messages
        out.extend(self.task_problem_items());
        out
    }

    /// Error / warning counts per file (explorer marks).
    pub(crate) fn file_marks(&self) -> std::collections::HashMap<PathBuf, (usize, usize)> {
        let mut m: std::collections::HashMap<PathBuf, (usize, usize)> = std::collections::HashMap::new();
        for (f, d) in &self.project_diags {
            let e = m.entry(f.clone()).or_default();
            match d.sev {
                Sev::Error => e.0 += 1,
                Sev::Warning => e.1 += 1,
                _ => {}
            }
        }
        m
    }

    /// `:project init`: a `.blox/project.toml` to fill in, opened. In the
    /// project's folder, else in the explorer's.
    pub(crate) fn project_init(&mut self) {
        let root = self.ws.project.as_ref().map(|p| p.root.clone()).unwrap_or_else(|| crate::workspace::canon(&self.explorer.root));
        let f = root.join(crate::project::FILE);
        if f.is_file() {
            return self.open_file(&f.display().to_string());
        }
        let mut ws = crate::workspace::Workspace::open_at(&root);
        let top = ws.top_or_guess();
        let text = ws.project.as_ref().map(|p| crate::project::template(p, top.as_deref())).unwrap_or_default();
        let made = f.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|()| std::fs::write(&f, text));
        if let Err(e) = made {
            return self.error(format!("{}: {e}", f.display()));
        }
        self.ws = crate::workspace::Workspace::open(&root);
        self.send_project();
        self.open_file(&f.display().to_string());
        self.info(format!("{} written: what builds it goes in [tasks]", crate::project::FILE));
    }

    /// `:project`: a list of the project's files and actions.
    pub(crate) fn project_picker(&mut self) {
        let Some(p) = &self.ws.project else {
            self.error("no project here (.blox/project.toml or vhdl_ls.toml): :project init makes one");
            return;
        };
        let mut items = Vec::new();
        let mut file = |label: String, detail: String, f: &Path, tag: Option<&'static str>| {
            items.push(PickItem { label, detail, tag, act: PickAct::Open(f.to_path_buf()) });
        };
        if let Some(f) = p.top_file() {
            file(format!("top {}", p.top.clone().unwrap_or_default()), p.rel_path(&f), &f, Some("TOP"));
        }
        for (f, what) in [(&p.lpf, "pins (LPF)"), (&p.ldc, "timing (LDC)"), (&p.config, "project settings"), (&p.vhdl_ls, "vhdl_ls")] {
            if let Some(f) = f {
                file(what.to_string(), p.rel_path(f), f, None);
            }
        }
        for f in p.vhdl_files().iter().filter(|f| !p.testbenches.contains(f)) {
            file(f.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default(), p.rel_path(f), f, None);
        }
        for f in &p.testbenches {
            file(f.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default(), p.rel_path(f), f, Some("TB"));
        }
        let cmds: Vec<(&str, String)> = vec![("project reload", "re-read the project files".into()), ("problems", format!("{} project problem(s)", p.problems.len()))];
        for (c, d) in cmds {
            items.push(PickItem { label: format!(":{c}"), detail: d, tag: Some("CMD"), act: PickAct::Cmd(c.to_string()) });
        }
        let items = crate::addon::project_items(p, items);
        let title = format!("project {} · {}", p.summary(), p.target_text());
        self.open_picker(&title, items);
    }

    /// `␣ph`: the instance hierarchy from the top; Enter opens the entity.
    pub(crate) fn hierarchy_picker(&mut self) {
        let Some(top) = self.ws.top_or_guess() else {
            self.error("no top entity: name it in .blox/project.toml (:project init)");
            return;
        };
        let prims = self.ws.primitives.clone();
        let idx = self.ws.index();
        let items: Vec<PickItem> = idx
            .hierarchy(&top)
            .into_iter()
            .map(|crate::design::Row { depth, label, unit, off }| {
                let (mut detail, act) = match idx.entities.get(&unit) {
                    Some(e) => (format!("{unit} · {}", e.file.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()), PickAct::Goto(e.file.clone(), e.line, 0)),
                    None if prims.contains(&unit) => (format!("{unit} · vendor primitive"), PickAct::Cmd(String::new())),
                    None => (format!("{unit} · (not in the project)"), PickAct::Cmd(String::new())),
                };
                if let Some(why) = &off {
                    detail += &format!(" · {why}");
                }
                PickItem { label: format!("{}{label}", "  ".repeat(depth)), detail, tag: off.map(|_| "NOT BUILT"), act }
            })
            .collect();
        self.open_picker(&format!("hierarchy of {top}"), items);
    }
}

impl App {
    /// `␣cl` in an LPF: a `LOCATE COMP "port" SITE ""` row for every top
    /// port bit that has none (SERDES pins excepted), at the end.
    pub(crate) fn add_missing_locates(&mut self) {
        if self.doc.lang != crate::lang::Lang::Lpf {
            self.error("␣cl works in an .lpf buffer");
            return;
        }
        let Some(top) = self.ws.top_or_guess() else {
            self.error("no top entity (open the project)");
            return;
        };
        let text = self.compiled.text.to_ascii_lowercase();
        let ports: Vec<crate::design::Sig> = self.ws.index().ports(&top).map(|p| p.to_vec()).unwrap_or_default();
        let mut bits = Vec::new();
        for p in &ports {
            if p.name.contains("hdin") || p.name.contains("hdout") || p.name.contains("refclk") {
                continue;
            }
            match p.shape {
                crate::design::Shape::Vec(l, r) => {
                    for i in l.min(r)..=l.max(r) {
                        bits.push(format!("{}[{i}]", p.name));
                    }
                }
                _ => bits.push(p.name.clone()),
            }
        }
        let missing: Vec<String> = bits.into_iter().filter(|b| !text.contains(&format!("comp \"{b}\""))).collect();
        if missing.is_empty() {
            self.info(format!("every port of {top} has a LOCATE"));
            return;
        }
        self.checkpoint();
        let t = crate::template::by_id("lpf_locate").expect("lpf_locate");
        let first = self.doc.root.len();
        for b in &missing {
            let mut n = crate::doc::Node::new_block(t);
            if let crate::doc::NodeKind::Block(bl) = &mut n.kind {
                bl.fields[0] = b.clone();
            }
            self.doc.root.push(n);
        }
        self.changed();
        self.focus(&[(0, first)], RowKind::Header, 1, 0);
        self.info(format!("{} LOCATE rows added: fill in the sites (the popup lists the pins)", missing.len()));
    }
}
