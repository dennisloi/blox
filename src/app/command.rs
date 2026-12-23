//! The command line: its keys, and what each `:command` does.

use super::line::LineKey;
use super::{App, Mode};
use crate::doc;
use std::path::PathBuf;
use ratatui::crossterm::event::{KeyCode, KeyEvent};

impl App {
    pub(super) fn command_key(&mut self, k: KeyEvent) {
        match self.cmdline.key(k) {
            LineKey::Esc => {
                self.report_snap = None;
                self.leave_command();
                self.visual_anchor = None;
            }
            LineKey::Empty => {
                self.leave_command();
                self.visual_anchor = None;
            }
            LineKey::Enter => {
                let t = self.cmdline.take().trim().to_string();
                self.leave_command();
                if !t.is_empty() && self.cmd_history.last() != Some(&t) {
                    self.cmd_history.push(t.clone());
                }
                self.execute(&t);
                // (`:` on a selection: it was for this one)
                if matches!(self.mode, Mode::Normal | Mode::Insert) {
                    self.visual_anchor = None;
                }
            }
            LineKey::Changed | LineKey::Moved => {}
            // the commands run before, the newest first
            LineKey::Other if matches!(k.code, KeyCode::Up | KeyCode::Down) && !self.cmd_history.is_empty() => {
                let last = self.cmd_history.len() - 1;
                let next = match (self.cmd_hist_at, k.code == KeyCode::Up) {
                    (None, true) => Some(last),
                    (None, false) => None,
                    (Some(i), true) => Some(i.saturating_sub(1)),
                    (Some(i), false) => (i < last).then_some(i + 1),
                };
                self.cmd_hist_at = next;
                self.cmdline = next.map(|i| self.cmd_history[i].clone()).unwrap_or_default().into();
            }
            LineKey::Other => {}
        }
    }

    /// The argument of a command that switches something: `on`, `off`, or
    /// nothing for the other one. Anything else is said, and None.
    fn on_off(&mut self, cmd: &str, arg: Option<&str>, now: bool) -> Option<bool> {
        match arg.map(str::trim).unwrap_or("") {
            "" | "toggle" => Some(!now),
            "on" => Some(true),
            "off" => Some(false),
            a => {
                self.error(format!(":{cmd} {a}: on, off, or nothing for the other one"));
                None
            }
        }
    }

    fn leave_command(&mut self) {
        self.mode = Mode::Normal;
        self.cmdline.clear();
        self.cmd_hist_at = None;
    }

    pub(super) fn execute(&mut self, cmd: &str) {
        log_debug!("cmd", ":{cmd}");
        // search and replace: `s/a/b/`, `%s/a/b/g`, `S/a/b/` (the project)
        let t = cmd.trim_start();
        if let Some(spec) = t.strip_prefix("%s").filter(|r| r.starts_with(|c: char| !c.is_alphanumeric() && c != ' ')) {
            return self.substitute(true, spec);
        }
        if let Some(spec) = t.strip_prefix("S!").filter(|r| !r.is_empty()) {
            return self.replace_in_project(spec, true);
        }
        if let Some(spec) = t.strip_prefix('S').filter(|r| r.starts_with(|c: char| !c.is_alphanumeric() && c != ' ' && c != '!')) {
            return self.replace_in_project(spec, false);
        }
        if let Some(spec) = t.strip_prefix('s').filter(|r| r.starts_with(|c: char| !c.is_alphanumeric() && c != ' ')) {
            return self.substitute(false, spec);
        }
        let mut parts = t.splitn(2, ' ');
        let c = parts.next().unwrap_or("");
        let arg = parts.next().map(|s| s.trim()).filter(|s| !s.is_empty());
        self.sync_views();
        // what changes the document is done in sight of it
        if matches!(c, "module" | "mod" | "inst" | "instantiate" | "group" | "expand" | "list" | "locate" | "goto-signal" | "goto-instance") {
            self.show_editor();
        }
        if crate::addons::all().any(|a| a.command(self, c, arg)) || crate::addon::command(self, c, arg) {
            return;
        }
        match c {
            "" => {}
            "w" => {
                self.save_as(arg, false);
            }
            // over another file, or a version changed on disk
            "w!" => {
                self.save_as(arg, true);
            }
            "wq" | "x" => {
                // a list edited one element per line: back to the code, not out of blox
                let list = self.list_edit.as_ref().map(|l| self.file.as_ref().map(|f| crate::workspace::canon(f) == crate::workspace::canon(&l.file)).unwrap_or(false)).unwrap_or(false);
                if self.save_as(arg, false) {
                    if list {
                        self.list_edit = None;
                        if !self.close_window() {
                            self.alternate_buffer();
                        }
                    } else {
                        self.close_one(false);
                    }
                }
            }
            // :q closes the view on top, then the window; the last window quits
            "q" | "quit" | "close" => self.close_one(false),
            "q!" => self.close_one(true),
            "qa" | "qall" => {
                self.try_quit();
            }
            "qa!" => self.quit = true,
            "reload" | "restart" => self.reload_app(),
            "report" | "bug" | "suggest" => self.report(arg),
            "reports" => self.list_reports(),
            "recover" => self.recover_command(arg),
            "debuglog" | "dlog" => self.log_cmd(arg),
            "wa" | "wall" => {
                self.save_all();
            }
            "wqa" | "xa" => {
                if self.save_all() {
                    self.try_quit();
                }
            }
            "e" | "edit" => match arg {
                Some(a) => self.open_file(a),
                None => self.error("usage: :e <file.vhd>"),
            },
            "bd" | "bdelete" => self.delete_buffer(false),
            "bd!" => self.delete_buffer(true),
            "bn" | "bnext" => self.cycle_buffer(1),
            "bp" | "bprevious" | "bN" => self.cycle_buffer(-1),
            "b" | "buffer" => match arg.and_then(|a| a.parse::<usize>().ok()) {
                Some(n) => match self.buffer_ids().get(n.saturating_sub(1)) {
                    Some(&id) => self.switch_buffer(id),
                    None => self.error("no such buffer"),
                },
                None => self.buffer_picker(),
            },
            "ls" | "buffers" => self.buffer_picker(),
            "sp" | "split" => {
                self.split(false);
                if let Some(a) = arg {
                    self.open_file(a);
                }
            }
            "vs" | "vsplit" => {
                self.split(true);
                if let Some(a) = arg {
                    self.open_file(a);
                }
            }
            "only" | "on" => self.only_window(),
            "Ex" | "explore" | "Neotree" => self.toggle_explorer(),
            // the file again, as it is on disk; another file is just opened
            "e!" => {
                let same = |a: &str| self.file.as_ref().is_some_and(|f| crate::workspace::canon(f) == crate::workspace::canon(&super::files::vhd_path(PathBuf::from(a))));
                match (arg, self.file.clone()) {
                    (Some(a), _) if !same(a) => self.open_file(a),
                    (_, Some(f)) => {
                        self.show_editor();
                        self.load(&f.display().to_string());
                        self.refresh();
                    }
                    (_, None) => self.error("no file name (:e <file.vhd>)"),
                }
            }
            "export" => match arg {
                Some(a) => match crate::vhdfile::write(std::path::Path::new(a), &self.compiled.text, self.format) {
                    Ok(_) => self.info(format!("\"{a}\" {}L written", self.compiled.lines.len())),
                    Err(e) => self.error(format!("export failed: {e}")),
                },
                None => self.error("usage: :export <file.vhd>"),
            },
            "new" | "enew" => {
                self.new_buffer();
                self.refresh();
            }
            "module" | "mod" => self.insert_module(arg),
            // in a buffer of its own: not over the open file
            "demo" => {
                self.new_buffer();
                self.doc = doc::demo();
                self.refresh();
            }
            "help" | "h" => self.show_help = true,
            "vsg" => match arg.map(|a| a.split_once(' ').unwrap_or((a, ""))) {
                Some(("fix", a)) => {
                    if self.on_off("vsg fix", Some(a), self.vsg_fix).is_some_and(|on| on != self.vsg_fix) {
                        self.toggle_vsg_fix();
                    }
                }
                _ => {
                    if self.on_off("vsg", arg, self.vsg_lint).is_some_and(|on| on != self.vsg_lint) {
                        self.toggle_vsg_lint();
                    }
                }
            },
            "todo" | "todos" => {
                let items = self.todo_items();
                self.open_picker("TODOs", items);
            }
            "sections" => {
                let items = self.section_items();
                self.open_picker("sections", items);
            }
            // ------------------------------------------------ project / IDE
            "project" | "proj" => match arg {
                Some("reload") => self.reload_project(),
                Some("init") => self.project_init(),
                Some(a) if a.starts_with("files ") => {
                    self.explorer.root = PathBuf::from(a[6..].trim());
                    self.explorer.visible = true;
                    self.explorer.focused = true;
                    self.explorer.rebuild();
                }
                Some(dir) if std::path::Path::new(dir).is_dir() => {
                    self.ws = crate::workspace::Workspace::open(std::path::Path::new(dir));
                    self.send_project();
                    self.refresh();
                    self.project_picker();
                }
                _ => self.project_picker(),
            },
            "problems" | "pr" => {
                let items = self.problem_items();
                self.open_picker("problems", items);
            }
            "hier" | "hierarchy" => self.hierarchy_picker(),
            "sources" => self.open_sources(),
            "diagram" | "dia" => self.open_diagram(arg),
            "build" => match arg {
                Some("program" | "flash") => self.build_and_program(),
                _ => self.run_build(),
            },
            "test" | "tests" => self.run_named("test"),
            "clean" => self.run_named("clean"),
            "clocks" | "cdc" => self.show_clocks(),
            "states" | "fsm" => match arg {
                Some("drawing" | "draw") => self.open_states(),
                _ => self.show_states(),
            },
            "testbench" | "tb" => self.testbench(),
            "simulate" | "sim" => self.simulate(arg),
            "values" => self.values_command(arg),
            "extract" => self.extract(arg),
            "inline" => self.inline(),
            "changes" => self.show_changes(arg),
            "timing" => match arg {
                Some("marks") => self.toggle_slack(),
                _ => self.show_timing(),
            },
            "usage" => self.show_usage(),
            "builds" => self.show_builds(arg),
            "why" => if arg == Some("back") { self.why_back() } else { self.why() },
            "program" => self.program(arg),
            "wave" | "vcd" => self.wave_command(arg),
            "task" => match arg {
                Some(a) => self.run_named(a),
                None => self.task_picker(),
            },
            "tasks" => self.task_picker(),
            "theme" => self.theme_command(arg),
            "warnings" => self.warnings_command(arg),
            "git" => self.git_command(arg),
            "goto-instance" => self.goto_instance(),
            "goto-instance-split" => self.goto_instance_split(),
            "group" => self.group_map_lines(),
            "replace-word" | "replace-project" => {
                let w = self.word_under_cursor().map(|w| format!("\\<{}\\>", regex::escape(&w))).unwrap_or_default();
                let head = if c == "replace-word" { "%s" } else { "S" };
                self.prompt_command(&format!("{head}/{w}/"));
            }
            "goto-signal" => {
                if !self.goto_signal() {
                    self.goto(crate::app::leader::Goto::Signals);
                }
            }
            "grep" | "rg" | "search" => self.grep(arg),
            "expand" | "list" => self.expand_list(),
            // two modes: block mode and plain text (␣cB toggles)
            "blocks" | "text" | "plain" => {
                let blocks = if c == "blocks" { self.on_off(c, arg, !self.doc.plain) } else { self.on_off(c, arg, self.doc.plain).map(|on| !on) };
                let Some(blocks) = blocks else { return };
                self.show_editor();
                if blocks == self.doc.plain {
                    self.toggle_plain();
                }
                if !self.doc.plain {
                    self.blocks = true;
                    self.clamp();
                }
            }
            "board" => self.board(arg),
            "interfaces" | "boardsetup" => self.open_board_view(),
            "doc" | "docs" | "book" | "manual" => self.doc_command(arg),
            "stop" => {
                if self.tasks.stop() {
                    self.info("task stopped");
                } else {
                    self.error("nothing running");
                }
            }
            "keys" | "shortcuts" => self.keys_picker(),
            "find" | "files" | "ff" => self.find_files(),
            "version" | "ver" => self.info(format!("blox {}", crate::version())),
            "lsp" | "LspRestart" => self.restart_lsp(),
            "output" | "out" => {
                let Some(on) = self.on_off("output", arg, self.show_output) else { return };
                self.show_output = on;
                self.info(if on { "output shown" } else { "output hidden (␣o shows it)" });
            }
            "autosave" | "as" => {
                let Some(on) = self.on_off("autosave", arg, self.autosave) else { return };
                self.autosave = on;
                self.info(format!("autosave {}", if on { "on" } else { "off" }));
            }
            "log" => match arg {
                Some("copy") => self.copy_log(None),
                Some("focus") => self.focus_log(),
                a => self.toggle_log(a.and_then(|a| a.parse().ok())),
            },
            "locate" => self.add_missing_locates(),
            "inst" | "instantiate" => self.instantiate(arg),
            _ => {
                let row = if c == "$" { Some(usize::MAX) } else { c.parse::<usize>().ok().map(|n| n.saturating_sub(1)) };
                if let Some(row) = row {
                    self.show_editor();
                    self.cur.row = row;
                    self.clamp();
                } else {
                    self.error(format!("not an editor command: {c}"));
                }
            }
        }
    }
}
