//! Answers from the background: vhdl_lang (diagnostics, go to, completions)
//! and vsg, and the diagnostics on the rows that produced them.

use super::{App, Mode};
use crate::analysis::{Diag, Resp, Sev};
use crate::compile::Compiled;
use crate::doc::RowKind;
use std::collections::HashMap;

impl App {
    pub fn row_diags(&self, ri: usize) -> Option<&Vec<(usize, Option<usize>)>> {
        let r = self.rows.get(ri)?;
        self.diag_at.get(&(r.id, r.kind, r.sub))
    }

    pub(crate) fn merge_diags(&mut self) {
        let build = self.build_diags();
        let pins = self.pin_diags();
        let own = self.own_diags();
        self.diags = self.lang_diags.iter().chain(self.vsg_diags.iter()).cloned().chain(build).chain(pins).chain(own).collect();
        self.remap_diags();
    }

    /// What blox checks itself, with the project as it is now.
    fn own_diags(&mut self) -> Vec<Diag> {
        if self.doc.lang != crate::lang::Lang::Vhdl || self.doc.plain {
            return Vec::new();
        }
        let _ = self.ws.index();
        crate::lint::checks(&self.doc, &self.compiled, self.ws.index_now())
    }

    /// Drain both background workers; true if anything changed.
    pub fn poll_background(&mut self) -> bool {
        let mut any = false;
        if self.poll_disk() {
            any = true;
        }
        if self.autosave_due() {
            self.autosave_now();
            any = true;
        }
        self.poll_recover();
        let (changed, done) = self.tasks.poll();
        if changed || self.tasks.running().is_some() {
            any = true;
        }
        if !done.is_empty() {
            self.tasks_done(&done);
        }
        if self.poll_program() {
            any = true;
        }
        if self.poll_board_scan() {
            any = true;
        }
        if crate::addon::poll(self) {
            any = true;
        }
        let (answers, gone) = crate::tasks::drain(&self.analyzer.rx);
        for r in answers {
            self.on_analysis(r);
            any = true;
        }
        if gone && !self.analysis_gone {
            self.analysis_died();
            any = true;
        }
        while let Ok(r) = self.vsg.rx.try_recv() {
            any = true;
            match r {
                crate::vsg::VsgResp::Status(s) => self.vsg_status = s,
                crate::vsg::VsgResp::Violations { gen, items, ms } => {
                    if gen != self.gen || !self.vsg_lint {
                        continue; // stale: the newer text is queued
                    }
                    self.vsg_items = items;
                    self.vsg_ms = ms;
                    self.show_vsg();
                }
            }
        }
        any
    }

    /// The vsg report as diagnostics. With `vsg --fix` on write, what the
    /// fix corrects is left out: only what it leaves is shown.
    pub(crate) fn show_vsg(&mut self) {
        let hide = self.vsg_fix && self.doc.lang == crate::lang::Lang::Vhdl;
        self.vsg_diags = self
            .vsg_items
            .iter()
            .filter(|(_, _, _, fixable)| !(hide && *fixable))
            .map(|(line, rule, sol, _)| Diag { line: *line, col: 0, end_line: *line, end_col: 0, msg: format!("vsg {rule}: {sol}"), sev: Sev::Info })
            .collect();
        let n = self.vsg_diags.len();
        let fixed = self.vsg_items.len() - n;
        let ms = self.vsg_ms;
        let on_w = if fixed > 0 { format!(" · {fixed} fixed at :w") } else { String::new() };
        self.vsg_status = if n == 0 { format!("vsg ✓{on_w} · {ms:.0}ms") } else { format!("vsg {n}{on_w} · {ms:.0}ms") };
        self.merge_diags();
    }

    pub(crate) fn toggle_vsg_lint(&mut self) {
        if crate::vsg::executable().is_none() {
            self.error("vsg not found: install it (pip install vsg) or set BLOX_VSG");
            return;
        }
        self.vsg_lint = !self.vsg_lint;
        if !self.vsg_lint {
            self.vsg_diags.clear();
            self.vsg_items.clear();
            self.vsg_status = "vsg off".into();
            self.merge_diags();
        } else {
            self.refresh();
        }
        self.info(format!("vsg lint {}", if self.vsg_lint { "on" } else { "off" }));
    }

    pub(crate) fn toggle_vsg_fix(&mut self) {
        self.vsg_fix = !self.vsg_fix;
        if self.vsg_lint {
            self.show_vsg();
        }
        self.info(format!("vsg --fix on write {}", if self.vsg_fix { "on: :w formats the .vhd" } else { "off" }));
    }

    /// The analysis thread ended by itself: a panic in vhdl_lang (the log has
    /// it). Started again, once: when the same text ends it again it stays off
    /// until `:lsp`.
    fn analysis_died(&mut self) {
        let again = self.analysis_died_at.is_some_and(|t| t.elapsed().as_secs() < 60);
        self.analysis_died_at = Some(std::time::Instant::now());
        self.comp_req = None;
        self.def_req = None;
        if again {
            self.analysis_gone = true;
            self.analyzer_status = "vhdl_lang: off (:lsp starts it)".into();
            self.error("the analysis (vhdl_lang) crashed on this text again: off, :lsp starts it · ␣! reports it");
        } else {
            self.restart_lsp();
            self.error("the analysis (vhdl_lang) crashed and was started again · ␣! reports it");
        }
    }

    pub fn on_analysis(&mut self, r: Resp) {
        match r {
            Resp::Status(s) => {
                log_debug!("analysis", "{s}");
                self.analyzer_status = s
            }
            Resp::All { diags, files } => {
                log_debug!("analysis", "project: {files} files, {} diagnostics", diags.len());
                self.project_diags = diags;
                self.project_files = files;
            }
            Resp::Lsp { gen, kind, at, what } => {
                if self.def_req != Some(gen) {
                    return;
                }
                self.def_req = None;
                self.lsp_answer(kind, at, what);
            }
            Resp::Diags { path, gen, diags, ms } => {
                log_trace!("analysis", "{}: {} diagnostics in {ms:.0} ms (gen {gen})", path.display(), diags.len());
                // which buffer?
                let id = self.buffer_for_path(&path);
                if id.is_none() {
                    return;
                }
                if let Some(id) = id.filter(|&i| i != self.active) {
                    self.parked_diags(id, gen, diags);
                    return;
                }
                if gen != self.gen {
                    return; // a newer request is queued
                }
                self.analysis_ms = ms;
                self.lang_diags = diags;
                self.merge_diags();
            }
            Resp::Completions { gen, items } => {
                let Some(cr) = self.comp_req.take() else { return };
                let still_here = self.row().map(|r| r.id) == Some(cr.id) && self.cur.field == cr.field;
                if cr.gen != gen || !still_here || self.mode != Mode::Insert {
                    return;
                }
                let mut all = self.local_symbols();
                all.extend(items);
                self.open_popup(all);
            }
        }
    }

    fn remap_diags(&mut self) {
        self.diag_at = compute_diag_at(&self.compiled, &self.diags);
    }

    pub fn diag_counts(&self) -> (usize, usize) {
        let e = self.diags.iter().filter(|d| d.sev == Sev::Error).count();
        (e, self.diags.len() - e)
    }
}

/// Diagnostics -> (node, row kind, line) of the rows that produced them.
pub(crate) fn compute_diag_at(compiled: &Compiled, diags: &[Diag]) -> HashMap<(u64, RowKind, usize), Vec<(usize, Option<usize>)>> {
    let mut out: HashMap<(u64, RowKind, usize), Vec<(usize, Option<usize>)>> = HashMap::new();
    let owner = &compiled.owner;
    if owner.is_empty() {
        return out;
    }
    for (di, d) in diags.iter().enumerate() {
        let line = (d.line as usize).min(owner.len() - 1);
        let (id, kind, sub) = owner[line];
        let mut field = None;
        if kind == RowKind::Header {
            if let Some(nl) = compiled.map.get(&id) {
                field = nl.field_at(line as u32, d.col);
            }
        }
        out.entry((id, kind, sub)).or_default().push((di, field));
    }
    out
}
