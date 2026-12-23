//! A Telescope / fzf style list: TODOs, sections, diagnostics, code actions.

use super::line::{LineEdit, LineKey};
use super::{App, Mode};
use crate::doc::{NodeKind, Path, RowKind};
use crate::highlight;
use crate::template::Cat;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

#[derive(Clone, Debug)]
pub enum Edit {
    /// Replace the text of a field.
    SetField { path: Path, field: usize, text: String },
    /// Keep `name` (a std_logic_vector port) as an unsigned signal inside
    /// the architecture and drive the port from it.
    UnsignedShadow { name: String },
    /// Change the type of a signal from std_logic_vector to unsigned.
    RetypeSignal { path: Path },
    /// `name <= value;` first in the process at `path`.
    GiveFirst { path: Path, name: String, value: String },
    /// Another block in the place of the one at `path`.
    Replace { path: Path, node: Box<crate::doc::Node> },
    /// Assignments at the end of list `body` of a block: the reset.
    AddReset { path: Path, body: usize, values: Vec<(String, String)> },
    /// A `when` for each of `choices` in the case at `path`.
    AddChoices { path: Path, choices: Vec<String> },
    /// A signal another clock reads: a safe way there.
    Cross(Box<crate::cross::Plan>),
    /// A port map line: connect it to a new signal / constant `name`.
    Connect { path: Path, kind: &'static str, name: String, ty: String, value: String },
}

#[derive(Clone, Debug)]
pub enum PickAct {
    Jump(u64, RowKind),
    Apply(Edit),
    Buffer(usize),
    /// A place in a file (line / column of the text vhdl_lang or a tool saw).
    Goto(std::path::PathBuf, u32, u32),
    /// Open a file.
    Open(std::path::PathBuf),
    /// Put the operator on the operand under the cursor.
    Operator(&'static str),
    /// Run an ex command (`:build`, `:grep x` ...).
    Cmd(String),
    /// Open the command line with this text, for the rest to be typed.
    Prompt(String),
    /// Run the leader binding with these keys.
    Leader(String),
    /// The block at a path of a file.
    Block(std::path::PathBuf, crate::doc::Path),
    /// Why a signal is what it is at a sample (`:why`).
    Why(super::why::Ask),
}

#[derive(Clone, Debug)]
pub struct PickItem {
    pub label: String,
    pub detail: String,
    /// TODO / FIX / ... badge
    pub tag: Option<&'static str>,
    pub act: PickAct,
}

pub struct Picker {
    pub title: String,
    pub items: Vec<PickItem>,
    pub filter: LineEdit,
    pub sel: usize,
    /// letters in order (`utx` finds uart_tx), best matches first
    pub fuzzy: bool,
    /// rows on screen (set by the drawing)
    pub page: usize,
    /// at the bottom, as high as its items: the code stays in sight
    pub low: bool,
}

/// How well `w` matches `label` / `detail`: lower is better, None = no match.
fn fuzzy_score(label: &str, detail: &str, w: &str) -> Option<usize> {
    if label.starts_with(w) {
        return Some(0);
    }
    if label.contains(w) {
        return Some(1);
    }
    if detail.contains(w) {
        return Some(3);
    }
    // the letters in order, in the name, then in the path
    let sub = |hay: &str| {
        let mut it = hay.chars();
        w.chars().all(|c| it.any(|h| h == c))
    };
    if sub(label) {
        return Some(2);
    }
    sub(detail).then_some(4)
}

impl Picker {
    /// Indices of the items matching every word of the filter.
    pub fn visible(&self) -> Vec<usize> {
        let words: Vec<String> = self.filter.split_whitespace().map(|w| w.to_ascii_lowercase()).collect();
        if self.fuzzy && !words.is_empty() {
            let mut v: Vec<(usize, usize)> = self
                .items
                .iter()
                .enumerate()
                .filter_map(|(i, it)| {
                    let (l, d) = (it.label.to_ascii_lowercase(), it.detail.to_ascii_lowercase());
                    let mut total = 0;
                    for w in &words {
                        total += fuzzy_score(&l, &d, w)?;
                    }
                    Some((total, i))
                })
                .collect();
            v.sort();
            return v.into_iter().map(|(_, i)| i).collect();
        }
        self.items
            .iter()
            .enumerate()
            .filter(|(_, it)| {
                let hay = format!("{} {} {}", it.tag.unwrap_or(""), it.label, it.detail).to_ascii_lowercase();
                words.iter().all(|w| hay.contains(w.as_str()))
            })
            .map(|(i, _)| i)
            .collect()
    }
}

/// Comment text of a node (comment block or raw `--` row).
pub fn comment_text(n: &crate::doc::Node) -> Option<&str> {
    match &n.kind {
        NodeKind::Block(b) if n.tpl().map(crate::template::is_comment).unwrap_or(false) => Some(b.fields[0].as_str()),
        NodeKind::Raw(s) => s.find("--").map(|i| &s[i + 2..]).or_else(|| s.trim_start().strip_prefix('#')),
        _ => None,
    }
}

impl App {
    /// `␣␣` / `:find`: every file of the project (libraries included),
    /// fuzzy: letters in order, file names first.
    pub(crate) fn find_files(&mut self) {
        let root = self.ws.project.as_ref().map(|p| p.root.clone()).unwrap_or_else(|| self.explorer.root.clone());
        let root = if root.as_os_str().is_empty() { std::path::PathBuf::from(".") } else { root };
        const SKIP: &[&str] = &[".git", "Build", "build", "target", "vunit_out", "node_modules", "__pycache__", ".cache"];
        let mut files: Vec<std::path::PathBuf> = Vec::new();
        let mut stack = vec![root.clone()];
        while let Some(d) = stack.pop() {
            let Ok(rd) = std::fs::read_dir(&d) else { continue };
            for e in rd.flatten() {
                let p = e.path();
                let name = e.file_name().to_string_lossy().to_string();
                if name.starts_with('.') && name != ".vsg.yaml" {
                    continue;
                }
                if p.is_dir() {
                    if !SKIP.contains(&name.as_str()) {
                        stack.push(p);
                    }
                } else {
                    files.push(p);
                }
            }
            if files.len() > 50_000 {
                break;
            }
        }
        // sources first, then the rest, each by path
        let rank = |p: &std::path::Path| match p.extension().and_then(|e| e.to_str()).map(|e| e.to_ascii_lowercase()).as_deref() {
            Some("vhd" | "vhdl") => 0,
            Some("lpf" | "ldc" | "sdc" | "rvl" | "toml" | "cfg" | "txt") => 1,
            _ => 2,
        };
        files.sort_by(|a, b| rank(a).cmp(&rank(b)).then(a.cmp(b)));
        let open: Vec<std::path::PathBuf> = self.buffer_ids().iter().filter_map(|&b| self.buffer_file(b).map(|f| crate::workspace::canon(f))).collect();
        let items: Vec<PickItem> = files
            .iter()
            .map(|f| {
                let rel = f.strip_prefix(&root).map(|r| r.display().to_string()).unwrap_or_else(|_| f.display().to_string());
                PickItem {
                    label: f.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default(),
                    detail: rel,
                    tag: open.contains(&crate::workspace::canon(f)).then_some("OPEN"),
                    act: PickAct::Open(f.clone()),
                }
            })
            .collect();
        let n = items.len();
        self.open_picker(&format!("find a file · {n} in {}", root.file_name().map(|r| r.to_string_lossy().to_string()).unwrap_or_default()), items);
        if let Some(p) = self.picker.as_mut() {
            p.fuzzy = true;
        }
    }

    /// The command line, with `text` already typed.
    pub(crate) fn prompt_command(&mut self, text: &str) {
        self.picker = None;
        self.mode = Mode::Command;
        self.cmdline = text.into();
    }

    pub(crate) fn open_picker(&mut self, title: &str, items: Vec<PickItem>) {
        if items.is_empty() {
            self.info(format!("{title}: nothing found"));
            return;
        }
        self.popup = None;
        self.picker = Some(Picker { title: title.to_string(), items, filter: LineEdit::default(), sel: 0, fuzzy: false, page: 10, low: false });
    }

    pub(super) fn picker_key(&mut self, k: KeyEvent) {
        let ctrl = k.modifiers.contains(KeyModifiers::CONTROL);
        let Some(p) = &mut self.picker else { return };
        let n = p.visible().len().max(1);
        // up and down go round; the letters are the filter's
        match k.code {
            KeyCode::Down | KeyCode::Tab => p.sel = (p.sel + 1) % n,
            KeyCode::Up | KeyCode::BackTab => p.sel = (p.sel + n - 1) % n,
            KeyCode::Char('n' | 'j') if ctrl => p.sel = (p.sel + 1) % n,
            KeyCode::Char('p' | 'k') if ctrl => p.sel = (p.sel + n - 1) % n,
            KeyCode::PageDown => p.sel = (p.sel + p.page).min(n - 1),
            KeyCode::PageUp => p.sel = p.sel.saturating_sub(p.page),
            _ => match p.filter.key(k) {
                LineKey::Changed => p.sel = 0,
                LineKey::Esc => self.picker = None,
                LineKey::Enter => self.picker_enter(),
                LineKey::Moved | LineKey::Empty | LineKey::Other => {}
            },
        }
    }

    /// Enter: what the selected line does.
    fn picker_enter(&mut self) {
        let Some(p) = self.picker.take() else { return };
        // nothing matches the filter: still open
        let Some(act) = p.visible().get(p.sel).map(|&i| p.items[i].act.clone()) else {
            self.picker = Some(p);
            return;
        };
        match act {
            PickAct::Jump(id, kind) => self.jump_to(id, kind),
            PickAct::Apply(e) => self.apply_edit(e),
            PickAct::Operator(op) => self.add_operator(op),
            PickAct::Buffer(b) => self.switch_buffer(b),
            PickAct::Goto(f, l, c) => self.goto_location(&f, l, c, ""),
            PickAct::Open(f) => self.open_file(&f.display().to_string()),
            PickAct::Cmd(c) => self.execute(&c),
            PickAct::Prompt(c) => self.prompt_command(&c),
            PickAct::Leader(keys) => self.run_leader(&keys),
            PickAct::Block(f, p) => self.go_to_block(&f, &p),
            PickAct::Why(a) => self.why_of(a, true),
        }
    }

    /// Move the cursor to a node (unfolding what hides it).
    pub(super) fn jump_to(&mut self, id: u64, kind: RowKind) {
        let Some(p) = self.doc.path_of(id) else { return };
        self.show_editor();
        self.doc.reveal(&p);
        if kind != RowKind::Header {
            self.doc.node_mut(&p).folded = false;
        }
        self.refresh();
        self.mode = Mode::Normal;
        self.focus(&p, kind, 0, 0);
    }

    // ----------------------------------------------------------- sources

    fn crumb_of(&self, p: &[(usize, usize)]) -> String {
        let mut out = Vec::new();
        for k in 1..p.len() {
            let n = self.doc.node(&p[..k]);
            if let (Some(t), NodeKind::Block(b)) = (n.tpl(), &n.kind) {
                let name = b.fields.first().map(|s| s.trim()).unwrap_or("");
                out.push(if name.is_empty() || t.cat == Cat::Comment { t.title.to_string() } else { format!("{} {name}", t.title) });
            }
        }
        out.join(" › ")
    }

    pub(crate) fn todo_items(&self) -> Vec<PickItem> {
        let mut out = Vec::new();
        for r in self.rows_all() {
            let n = self.doc.node(&r);
            if let Some(text) = comment_text(n) {
                if let Some(&(_, _, tag)) = highlight::tags(text).first() {
                    out.push(PickItem {
                        label: text.trim().to_string(),
                        detail: self.crumb_of(&r),
                        tag: Some(tag),
                        act: PickAct::Jump(n.id, RowKind::Header),
                    });
                }
            }
        }
        out
    }

    pub(crate) fn section_items(&self) -> Vec<PickItem> {
        let mut out = Vec::new();
        for r in self.rows_all() {
            let n = self.doc.node(&r);
            if let (Some(t), NodeKind::Block(b)) = (n.tpl(), &n.kind) {
                if t.cat == Cat::Section {
                    let count = b.bodies[0].iter().filter(|c| !c.is_trivially_empty()).count();
                    out.push(PickItem {
                        label: b.fields[0].trim().to_string(),
                        detail: format!("{} · {count} items", self.crumb_of(&r)),
                        tag: None,
                        act: PickAct::Jump(n.id, RowKind::Header),
                    });
                }
            }
        }
        out
    }

    pub(super) fn diagnostic_items(&self) -> Vec<PickItem> {
        let mut out = Vec::new();
        for ((id, kind, _), v) in &self.diag_at {
            for (di, _) in v {
                if let Some(d) = self.diags.get(*di) {
                    out.push((
                        d.line,
                        PickItem {
                            label: d.msg.lines().next().unwrap_or("").to_string(),
                            detail: format!("line {}", d.line + 1),
                            tag: Some(match d.sev {
                                crate::analysis::Sev::Error => "ERROR",
                                crate::analysis::Sev::Warning => "WARN",
                                _ => "INFO",
                            }),
                            act: PickAct::Jump(*id, *kind),
                        },
                    ));
                }
            }
        }
        out.sort_by_key(|(l, _)| *l);
        out.into_iter().map(|(_, it)| it).collect()
    }

    /// Paths of every node in document order (folded ones included).
    pub(super) fn rows_all(&self) -> Vec<Path> {
        let mut out = Vec::new();
        fn go(l: &[crate::doc::Node], body: usize, path: &mut Path, out: &mut Vec<Path>) {
            for (i, n) in l.iter().enumerate() {
                path.push((body, i));
                out.push(path.clone());
                if let NodeKind::Block(b) = &n.kind {
                    for (bi, c) in b.bodies.iter().enumerate() {
                        go(c, bi, path, out);
                    }
                }
                path.pop();
            }
        }
        go(&self.doc.root, 0, &mut Vec::new(), &mut out);
        out
    }

    /// `]t` / `[t`: next / previous comment with a tag; `]]` / `[[`: sections.
    pub(super) fn jump_matching(&mut self, fwd: bool, pred: &dyn Fn(&crate::doc::Node) -> bool, what: &str) {
        let all = self.rows_all();
        let cur_path = self.row().map(|r| r.path.clone()).unwrap_or_default();
        let pos = all.iter().position(|p| *p == cur_path).unwrap_or(0);
        let n = all.len();
        for k in 1..=n {
            let i = if fwd { (pos + k) % n } else { (pos + n - k) % n };
            let node = self.doc.node(&all[i]);
            if pred(node) {
                let id = node.id;
                self.jump_to(id, RowKind::Header);
                return;
            }
        }
        self.info(format!("no {what}"));
    }

    pub(super) fn next_todo(&mut self, fwd: bool) {
        self.jump_matching(fwd, &|n| comment_text(n).map(|t| !highlight::tags(t).is_empty()).unwrap_or(false), "TODO comments");
    }

    pub(super) fn next_section(&mut self, fwd: bool) {
        self.jump_matching(fwd, &|n| n.tpl().map(|t| t.cat == Cat::Section).unwrap_or(false), "sections");
    }
}
