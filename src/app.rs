//! The state of the editor. What is done with it is in `app/`, one file per
//! job: `keys` says where a key goes, `typing` turns text into blocks,
//! `command` runs `:commands`, `files` reads and writes, and every full
//! screen view (git, registers, waveform ...) has a file of its own.

use crate::analysis::{Analyzer, Diag, Req};
use line::LineEdit;
use views::ViewId;
use crate::compile::{compile, Compiled};
use crate::doc::{self, flatten, Doc, Node, NodeKind, Row, RowKind};
use crate::template::{self, Ctx, FieldDef, FieldKind, Template};
use std::collections::HashMap;
use std::path::PathBuf;

pub mod boardview;
pub mod changes;
pub mod bufwin;
mod chains;
mod command;
mod crossing;
mod convert;
mod cstedit;
pub mod diagramview;
mod diags;
pub mod disk;
pub mod docview;
mod edits;
pub mod explorer;
mod files;
pub mod gitview;
pub mod gotodecl;
pub mod grep;
pub mod ide;
mod instance;
mod keys;
pub mod leader;
pub mod line;
pub mod listedit;
mod mouse;
mod moves;
pub(crate) mod nav;
pub mod newsig;
mod operate;
mod panes;
pub mod picker;
pub mod plaintext;
pub mod portdoc;
pub mod portgroup;
pub mod program;
pub mod recover;
mod refactor;
pub mod rename;
pub mod replace;
pub mod report;
pub mod results;
pub mod run;
pub mod search;
pub mod live;
pub mod statesview;
pub mod why;
pub mod simulate;
pub mod sources;
mod states;
mod suggest;
mod testbench;
mod typing;
pub mod views;
mod vimtext;
pub mod visual;
pub mod waveview;

/// A field (or the part of it that is shown) on a line of the screen.
#[derive(Clone, Copy, Debug)]
pub struct Spot {
    /// its columns
    pub from: usize,
    pub to: usize,
    pub field: usize,
    /// the character that is first there
    pub ch: usize,
}

/// The rows of a window: screen line, row, what is on it.
pub type ClickRows = Vec<(u16, usize, Vec<Spot>)>;

/// Screen geometry of the last frame, for mouse clicks.
#[derive(Default, Clone)]
pub struct ClickMap {
    pub editor: ratatui::layout::Rect,
    pub output: ratatui::layout::Rect,
    pub out_scroll: usize,
    pub rows: ClickRows,
    /// every window: (window id, its area), and the row spans of each
    pub wins: Vec<(usize, ratatui::layout::Rect)>,
    pub win_rows: Vec<(usize, ClickRows)>,
    pub explorer: ratatui::layout::Rect,
    /// task log: its text and the first line shown; its message list
    pub log_text: ratatui::layout::Rect,
    pub log_first: usize,
    pub log_msgs: ratatui::layout::Rect,
    /// the message on each line of the list (the selected one may take several)
    pub log_msg_rows: Vec<usize>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    Normal,
    Insert,
    Command,
    Search,
    Visual,
    VisualChar,
}

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct Cursor {
    pub row: usize,
    pub field: usize,
    /// Character offset inside the field (insert mode).
    pub ch: usize,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TargetKind {
    Signal,
    Variable,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PopupKind {
    /// vhdl_lang completions (Ctrl-Space)
    Completion,
    /// keywords / snippets while typing the first word of a raw row
    Keyword,
    /// subtype suggestions while typing in a type field
    Types,
    /// declared names (and `(others => '0')`) while typing an expression
    Names,
    /// whole values for a field (a port map input's "don't care": zeros, a pattern)
    Values,
}

pub struct Popup {
    pub kind: PopupKind,
    all: Vec<(String, String)>,
    pub items: Vec<(String, String)>,
    pub sel: usize,
}

struct CompReq {
    gen: u64,
    id: u64,
    field: usize,
}

struct Snapshot {
    root: Vec<Node>,
    cur: Cursor,
    /// plain text or blocks (`:text` is undone too)
    plain: bool,
    /// saving it would change the file
    lossy: bool,
}

pub struct App {
    pub doc: Doc,
    pub rows: Vec<Row>,
    pub compiled: Compiled,
    pub cur: Cursor,
    pub mode: Mode,
    pub cmdline: LineEdit,
    /// the commands run (↑ ↓ in the command line), and where ↑ is
    cmd_history: Vec<String>,
    cmd_hist_at: Option<usize>,
    pub msg: Option<(String, bool)>,
    pub pending: String,
    pub count: usize,
    undo: Vec<Snapshot>,
    redo: Vec<Snapshot>,
    /// Yanked / deleted nodes (`p` pastes them); the VHDL text goes to the
    /// system clipboard as well.
    register: Vec<Node>,
    pub visual_anchor: Option<usize>,
    pub multi: Option<visual::Multi>,
    /// Mouse drag in progress: (in the output pane?, start row / line)
    drag: Option<(bool, usize)>,
    /// Lines selected with the mouse in the output pane.
    pub out_sel: Option<(usize, usize)>,
    /// Pending operator / find / replace keys (`d`, `di`, `f`, `r`, ...).
    pub op: String,
    op_count: usize,
    last_find: Option<(char, char)>,
    /// Charwise register (`x`, `dw`, `yiw`...) and which register `p` uses.
    text_reg: Option<String>,
    reg_is_text: bool,
    /// Charwise visual anchor: (row, field, char).
    pub vchar: Option<(usize, usize, usize)>,
    /// Normal mode layer: false = block navigation (fields, rows), true =
    /// vim inside the fields (entered with Enter, left with Esc).
    pub textmode: bool,
    /// vim's curswant: where j / k landed and the (field, char) they aim
    /// for; kept while the cursor is still where they left it, so a short
    /// row on the way doesn't pull the column in for good. usize::MAX:
    /// the end (after `$`).
    want: Option<(Cursor, usize, usize)>,
    /// Visual block: (field, anchor column).
    pub block: Option<(usize, usize)>,
    pub file: Option<PathBuf>,
    /// encoding / line endings of the opened file, kept when writing
    format: crate::vhdfile::Format,
    pub dirty: bool,
    pub diags: Vec<Diag>,
    /// (node id, row kind, line) -> [(diag index, field index)]
    pub diag_at: HashMap<(u64, RowKind, usize), Vec<(usize, Option<usize>)>>,
    pub analysis_ms: f64,
    pub analyzer_status: String,
    analyzer: Analyzer,
    /// its thread crashed: when last, and that it was not started again
    analysis_died_at: Option<std::time::Instant>,
    analysis_gone: bool,
    gen: u64,
    pub popup: Option<Popup>,
    comp_req: Option<CompReq>,
    pub show_help: bool,
    /// each view's key hints in full, as last drawn (`?` shows them)
    pub hints: std::collections::HashMap<&'static str, String>,
    /// `?` in a view: its keys, one per line (title, the hints)
    pub keys_popup: Option<(String, String)>,
    pub scroll: usize,
    pub out_scroll: usize,
    pub quit: bool,
    /// `␣R` / `:reload`: quit, then exec the binary again with these
    /// arguments (main does the exec)
    pub reload: Option<Vec<String>>,
    /// size of the last frame (`:report` draws the screen again at it)
    pub screen_size: (u16, u16),
    /// `:report`: the screen when it was asked for, until the text comes
    pub report_snap: Option<ratatui::buffer::Buffer>,
    insert_changed: bool,
    /// a snapshot was already taken for the key being handled
    key_checkpointed: bool,
    /// Literal characters the template already provides and that the user
    /// is probably about to type (`:` after a port name, `is` after an
    /// entity name...). Typed characters matching it are swallowed.
    swallow: String,
    /// Letters swallowed so far and the swallow text left after them: if the
    /// next key doesn't match, they were the start of a name after all and
    /// are typed for real (`locate clk` instead of `locate COMP "clk"`).
    swallowed: (String, String),
    /// Just jumped into this field: the first typed char replaces a choice.
    fresh: bool,
    /// The last key already started a new row by itself (`;`, `)`, `=>`):
    /// a following Enter on that still-empty row is swallowed.
    auto_nl: bool,
    /// Keys typed after `<space>` (which-key).
    pub leader: Option<String>,
    /// `/` search being typed, last confirmed search, highlight on/off.
    pub search: LineEdit,
    pub last_search: String,
    pub hlsearch: bool,
    /// the last search came from `*` / `#`: whole words only
    pub search_word: bool,
    /// it, before the `/` being typed
    search_word_before: bool,
    search_origin: Cursor,
    pub picker: Option<picker::Picker>,
    pub click: ClickMap,
    /// diagnostics by source: vhdl_lang and vsg (merged into `diags`)
    lang_diags: Vec<Diag>,
    vsg_diags: Vec<Diag>,
    /// the last vsg report: (line, rule, solution, fixable), and its time
    pub(crate) vsg_items: Vec<(u32, String, String, bool)>,
    vsg_ms: f64,
    vsg: crate::vsg::Vsg,
    pub vsg_lint: bool,
    pub vsg_fix: bool,
    pub vsg_status: String,
    /// parked buffers by id (the active one is live in the fields above)
    pub(crate) bufs: Vec<Option<bufwin::BufState>>,
    pub active: usize,
    alt: Option<usize>,
    buf_order: Vec<usize>,
    /// windows by id and their split layout
    pub wins: Vec<Option<bufwin::Win>>,
    pub win: usize,
    pub layout: bufwin::Layout,
    pub explorer: explorer::Explorer,
    /// project, design index, device
    pub ws: crate::workspace::Workspace,
    /// the path each buffer was last analysed under
    pub(crate) sent_path: HashMap<usize, PathBuf>,
    /// diagnostics of every project file (vhdl_lang), for the problems list
    pub project_diags: Vec<(PathBuf, Diag)>,
    pub project_files: usize,
    def_req: Option<u64>,
    /// the last question's number
    req_gen: u64,
    pub tasks: crate::tasks::Tasks,
    /// the question before the FPGA is programmed
    pub ask: Option<program::Ask>,
    /// JTAG interfaces the user answered `a` for, and the ones whose plug
    /// they checked (by name, this session)
    pub(crate) program_ok: std::collections::HashSet<String>,
    pub(crate) plug_ok: std::collections::HashSet<String>,
    /// `:board setup`: the interfaces to the board
    pub board_view: Option<boardview::BoardView>,
    /// `:doc`: the book, over everything
    pub doc_view: Option<docview::DocView>,
    /// the open views, the one on top last
    views: Vec<ViewId>,
    /// the view whose key is being handled (its field may be empty meanwhile)
    view_busy: Option<ViewId>,
    /// save every modified buffer by itself (`:autosave` toggles)
    pub autosave: bool,
    /// the open files as blox last saw them on disk (changed behind it?)
    pub(crate) disk: disk::Disk,
    /// unsaved work, kept for the case that blox ends by itself
    pub recover: recover::Recover,
    /// pane sizes (Ctrl + arrows): explorer columns, output and log percent
    pub explorer_w: u16,
    pub output_pct: u16,
    pub log_pct: u16,
    /// the log's message list: its share of the log's width (%)
    pub log_msgs_pct: u16,
    /// the light theme (experimental): `:theme`, ␣wt (ui::light_theme)
    pub light: bool,
    /// the compiled output on the right (`␣o`)
    pub show_output: bool,
    /// size weights of the windows of splits (Ctrl + arrows), default 10
    pub win_weights: HashMap<usize, u32>,
    last_edit: Option<std::time::Instant>,
    /// the file's import check failed: saving would change it, so it is
    /// never saved behind the user's back
    pub(crate) lossy: bool,
    /// a project file was written: the analysis starts again when it is left
    project_file_saved: bool,
    pub log: run::LogPane,
    /// an addon's (addon.rs)
    pub addon: crate::addon::State,
    #[allow(dead_code)]
    pub addons: crate::addons::States,
    pub wave: Option<waveview::WaveView>,
    /// the waveform as it was closed (`q`): `:wave` brings it back
    pub wave_kept: Option<waveview::WaveView>,
    pub states_view: Option<statesview::StatesView>,
    /// the signals between clocks of (this buffer, as it was then)
    crossings: std::cell::RefCell<((usize, u64), std::rc::Rc<Vec<(usize, crate::clocks::Crossing)>>)>,
    pub simulation: Option<simulate::Simulation>,
    /// the values next to the code
    pub live: live::Live,
    /// what the last build reached
    pub built: results::Built,
    /// the sample clock's frequency set by hand (`:wave freq`); None: from
    /// the clock's name
    pub wave_mhz: Option<f64>,
    pub sources: Option<sources::SourcesView>,
    /// test feature (`:blocks`, ␣cB): blocks drawn as filled boxes in their
    /// colour; the cursor never stops on their fixed rows (`port (`, `);`, `end …`)
    pub blocks: bool,
    /// `␣ce`: a long list edited one element per line
    pub list_edit: Option<listedit::ListEdit>,
    /// the selected port / generic map line: (its node, its comment and type)
    pub port_hint: Option<(u64, String)>,
    /// a declaration whose name is being edited: (its node, the old name, typed into)
    pub rename_track: Option<(u64, String, bool)>,
    /// the key being handled is an undo / redo (a name it changes is not a rename)
    pub undo_key: bool,
    /// the last move was the wheel's: the drawing keeps its scroll
    pub wheel_lock: bool,
    /// the last name of every entity (by node): a rename goes to the architectures
    pub entity_names: std::collections::HashMap<u64, String>,
    /// `␣Gg` / `:git`: the repository, its submodules
    pub git: Option<gitview::GitView>,
    pub diagram: Option<diagramview::DiagramView>,
    /// the diagram left with `o`, for Ctrl-o / ␣Pb to come back to
    pub diagram_saved: Option<diagramview::DiagramView>,
}

fn char_len(s: &str) -> usize {
    s.chars().count()
}

fn byte_at(s: &str, ci: usize) -> usize {
    s.char_indices().nth(ci).map(|(b, _)| b).unwrap_or(s.len())
}

fn balanced(s: &str) -> bool {
    let mut depth = 0i32;
    let mut in_str = false;
    for c in s.chars() {
        match c {
            '"' => in_str = !in_str,
            '(' if !in_str => depth += 1,
            ')' if !in_str => depth -= 1,
            _ => {}
        }
    }
    depth == 0 && !in_str
}

fn parent_of(p: &[(usize, usize)]) -> (&[(usize, usize)], usize, usize) {
    let (&(b, i), parent) = p.split_last().expect("empty path");
    (parent, b, i)
}

fn b_name(doc: &Doc, p: &[(usize, usize)]) -> String {
    match &doc.node(p).kind {
        NodeKind::Block(b) => b.fields.first().map(|s| s.trim().to_string()).unwrap_or_default(),
        NodeKind::Raw(s) => s.clone(),
    }
}

fn new_node_for(ctx: Ctx) -> Node {
    match template::default_for(ctx) {
        Some(t) => Node::new_block(t),
        None => Node::raw(""),
    }
}

impl App {
    pub fn new(arg: Option<String>) -> App {
        let mut app = App {
            doc: Doc::default(),
            rows: Vec::new(),
            compiled: Compiled::default(),
            cur: Cursor::default(),
            mode: Mode::Normal,
            cmdline: LineEdit::default(),
            cmd_history: Vec::new(),
            cmd_hist_at: None,
            msg: None,
            pending: String::new(),
            count: 0,
            undo: Vec::new(),
            redo: Vec::new(),
            register: Vec::new(),
            visual_anchor: None,
            multi: None,
            drag: None,
            out_sel: None,
            op: String::new(),
            op_count: 1,
            last_find: None,
            text_reg: None,
            reg_is_text: false,
            vchar: None,
            textmode: false,
            want: None,
            block: None,
            file: None,
            format: crate::vhdfile::Format::default(),
            dirty: false,
            reload: None,
            screen_size: (0, 0),
            report_snap: None,
            diags: Vec::new(),
            diag_at: HashMap::new(),
            analysis_ms: 0.0,
            analyzer_status: String::new(),
            analyzer: Analyzer::spawn(),
            analysis_died_at: None,
            analysis_gone: false,
            gen: 0,
            popup: None,
            comp_req: None,
            show_help: false,
            scroll: 0,
            out_scroll: 0,
            quit: false,
            insert_changed: false,
            key_checkpointed: false,
            swallow: String::new(),
            swallowed: (String::new(), String::new()),
            fresh: false,
            auto_nl: false,
            leader: None,
            search: LineEdit::default(),
            search_word: false,
            search_word_before: false,
            last_search: String::new(),
            hlsearch: false,
            search_origin: Cursor::default(),
            picker: None,
            click: ClickMap::default(),
            lang_diags: Vec::new(),
            vsg_diags: Vec::new(),
            vsg_items: Vec::new(),
            vsg_ms: 0.0,
            vsg: crate::vsg::Vsg::spawn(),
            vsg_lint: crate::vsg::executable().is_some(),
            // a vsg configuration: `:w` formats the file with it (␣cf turns it off)
            vsg_fix: !cfg!(test) && crate::vsg::executable().is_some() && crate::vsg::config().is_some(),
            vsg_status: if crate::vsg::executable().is_some() { "vsg…".into() } else { "vsg: not found".into() },
            bufs: vec![None],
            active: 0,
            alt: None,
            buf_order: vec![0],
            wins: vec![Some(bufwin::Win::default())],
            win: 0,
            layout: bufwin::Layout::Leaf(0),
            explorer: explorer::Explorer::default(),
            ws: crate::workspace::Workspace::default(),
            sent_path: HashMap::new(),
            project_diags: Vec::new(),
            project_files: 0,
            def_req: None,
            req_gen: 0,
            tasks: crate::tasks::Tasks::default(),
            ask: None,
            program_ok: Default::default(),
            plug_ok: Default::default(),
            board_view: None,
            doc_view: None,
            views: Vec::new(),
            view_busy: None,
            autosave: true,
            disk: Default::default(),
            recover: recover::Recover::at(recover::default_dir()),
            explorer_w: 32,
            output_pct: 44,
            log_pct: 30,
            log_msgs_pct: 42,
            light: panes::theme_at_start(),
            show_output: false,
            win_weights: HashMap::new(),
            last_edit: None,
            lossy: false,
            project_file_saved: false,
            log: run::LogPane::default(),
            addon: Default::default(),
            addons: Default::default(),
            wave: None,
            wave_kept: None,
            states_view: None,
            crossings: Default::default(),
            simulation: None,
            live: Default::default(),
            built: Default::default(),
            wave_mhz: None,
            sources: None,
            git: None,
            entity_names: Default::default(),
            // block mode by default (the tests start in line mode, as written)
            blocks: !cfg!(test),
            hints: Default::default(),
            keys_popup: None,
            list_edit: None,
            port_hint: None,
            rename_track: None,
            undo_key: false,
            wheel_lock: false,
            diagram: None,
            diagram_saved: None,
        };
        let start = arg.as_ref().map(PathBuf::from).unwrap_or_else(|| PathBuf::from("."));
        app.ws = crate::workspace::Workspace::open(if start.is_dir() { &start } else { start.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(std::path::Path::new(".")) });
        app.send_project();
        // `blox <project folder>` (or no argument inside one): its top file
        let project_start = arg.as_ref().map(|a| PathBuf::from(a).is_dir()).unwrap_or(true) && app.ws.project.is_some();
        let arg = match arg {
            Some(a) if PathBuf::from(&a).is_dir() => app.ws.project.is_some().then(|| app.ws.top_file()).flatten().map(|f| f.display().to_string()),
            None => app.ws.project.is_some().then(|| app.ws.top_file()).flatten().map(|f| f.display().to_string()),
            a => a,
        };
        if project_start {
            app.explorer.visible = true;
        }
        match arg {
            Some(a) => {
                app.load(&a);
            }
            None => {
                app.doc = doc::demo();
                app.info("demo document · press ? for keys · :w <name>.vhd to save");
            }
        }
        app.refresh();
        // the version first thing (early alpha: is this the latest build?)
        let m = app.msg.as_ref().map(|m| m.0.clone()).unwrap_or_default();
        if !app.msg.as_ref().map(|m| m.1).unwrap_or(false) {
            app.info(format!("blox {} · {m}", crate::VERSION));
        }
        app
    }

    #[cfg(test)]
    pub fn field_text_at(&self, r: &Row, f: usize) -> Option<&str> {
        if r.kind != RowKind::Header {
            return None;
        }
        match &self.doc.node(&r.path).kind {
            NodeKind::Block(b) => b.fields.get(f).map(|s| s.as_str()).or_else(|| (f == b.fields.len()).then_some(b.trail.as_deref()).flatten()),
            NodeKind::Raw(s) => (f == 0).then_some(s.as_str()),
        }
    }

    #[cfg(test)]
    pub fn register_len(&self) -> usize {
        self.register.len()
    }

    #[cfg(test)]
    pub fn force_refresh(&mut self) {
        self.refresh();
    }

    #[cfg(test)]
    pub fn gen(&self) -> u64 {
        self.gen
    }

    #[cfg(test)]
    pub(crate) fn analyzer_send_project(&mut self, files: Vec<PathBuf>) {
        self.analyzer.send(crate::analysis::Req::Project { files, library: "work".into(), vendor: Vec::new() });
    }

    /// As if vhdl_lang had crashed.
    #[cfg(test)]
    pub fn crash_analyzer(&mut self) {
        self.analyzer.rx = std::sync::mpsc::channel().1;
    }

    #[cfg(test)]
    pub fn analyzer_rx(&self) -> &std::sync::mpsc::Receiver<crate::analysis::Resp> {
        &self.analyzer.rx
    }

    pub(crate) fn info(&mut self, s: impl Into<String>) {
        let s = s.into();
        log_debug!("msg", "{s}");
        self.msg = Some((s, false));
    }

    pub(crate) fn error(&mut self, s: impl Into<String>) {
        let s = s.into();
        log_warn!("msg", "{s}");
        self.msg = Some((s, true));
    }

    pub fn row(&self) -> Option<&Row> {
        self.rows.get(self.cur.row)
    }

    pub fn nfields(&self, ri: usize) -> usize {
        match self.rows.get(ri) {
            Some(r) if r.kind == RowKind::Header => self.doc.node(&r.path).field_count(),
            _ => 0,
        }
    }

    pub fn field_def(&self, ri: usize, f: usize) -> Option<&'static FieldDef> {
        let r = self.rows.get(ri)?;
        if r.kind != RowKind::Header {
            return None;
        }
        self.doc.node(&r.path).tpl()?.field_defs().nth(f)
    }

    pub fn field_text(&self, ri: usize, f: usize) -> Option<&str> {
        let r = self.rows.get(ri)?;
        if r.kind != RowKind::Header {
            return None;
        }
        match &self.doc.node(&r.path).kind {
            NodeKind::Raw(s) => (f == 0).then_some(s.as_str()),
            NodeKind::Block(b) => b.fields.get(f).map(|s| s.as_str()).or_else(|| (f == b.fields.len()).then_some(b.trail.as_deref()).flatten()),
        }
    }

    fn field_mut(&mut self) -> Option<&mut String> {
        let r = self.rows.get(self.cur.row)?;
        if r.kind != RowKind::Header {
            return None;
        }
        let path = r.path.clone();
        let f = self.cur.field;
        match &mut self.doc.node_mut(&path).kind {
            NodeKind::Raw(s) => (f == 0).then_some(s),
            NodeKind::Block(b) => {
                if f == b.fields.len() {
                    b.trail.as_mut()
                } else {
                    b.fields.get_mut(f)
                }
            }
        }
    }

    fn cur_tpl(&self) -> Option<&'static Template> {
        let r = self.row()?;
        self.doc.node(&r.path).tpl()
    }

    /// Context of the list the current row's node lives in.
    pub fn cur_ctx(&self) -> Ctx {
        match self.row() {
            Some(r) => self.doc.ctx_at(&r.path),
            None => Ctx::Design,
        }
    }

    /// "entity counter › architecture rtl › process p_count"
    pub fn breadcrumb(&self) -> Vec<String> {
        let Some(r) = self.row() else { return Vec::new() };
        let mut out = Vec::new();
        for k in 1..=r.path.len() {
            let n = self.doc.node(&r.path[..k]);
            if let (Some(t), NodeKind::Block(b)) = (n.tpl(), &n.kind) {
                let name = b.fields.first().map(|s| s.trim()).unwrap_or("");
                if name.is_empty() || !matches!(t.field_defs().next().map(|f| &f.kind), Some(FieldKind::Ident)) {
                    out.push(t.title.to_string());
                } else {
                    out.push(format!("{} {}", t.title, name));
                }
            }
        }
        out
    }

    fn refresh(&mut self) {
        if self.doc.root.is_empty() {
            self.doc.root.push(Node::raw(""));
        }
        self.keep_plain();
        self.sync_entity_names();
        self.rows = flatten(&self.doc);
        self.compiled = compile(&self.doc);
        self.gen += 1;
        match self.doc.lang {
            crate::lang::Lang::Vhdl => {
                let path = self.analysis_path(self.active);
                self.claim_path(self.active, &path);
                self.ws.set_live(&path, &self.compiled.text);
                self.analyzer.send(Req::Analyze { path, text: self.compiled.text.clone(), gen: self.gen });
                self.refresh_slack();
                crate::addon::refresh_marks(self);
                crate::addons::all().for_each(|a| a.refresh_marks(self));
                if self.vsg_lint {
                    self.vsg.send(self.compiled.text.clone(), self.gen);
                }
            }
            crate::lang::Lang::Lpf | crate::lang::Lang::Ldc => self.check_constraints(),
            crate::lang::Lang::Text => {
                self.lang_diags.clear();
                self.merge_diags();
            }
        }
        self.clamp();
    }

    /// A plain document is lines: a block put in it (`:module`, a section)
    /// becomes the text it stands for.
    fn keep_plain(&mut self) {
        if !self.doc.plain || self.doc.root.iter().all(|n| matches!(n.kind, NodeKind::Raw(_))) {
            return;
        }
        let lang = self.doc.lang;
        for n in std::mem::take(&mut self.doc.root) {
            match &n.kind {
                NodeKind::Raw(_) => self.doc.root.push(n),
                NodeKind::Block(_) => {
                    let text = compile(&Doc { root: vec![n], lang, plain: false }).text;
                    self.doc.root.extend(text.lines().map(Node::raw));
                }
            }
        }
    }

    fn changed(&mut self) {
        self.dirty = true;
        self.last_edit = Some(std::time::Instant::now());
        self.insert_changed = true;
        self.refresh();
    }

    fn clamp(&mut self) {
        if self.rows.is_empty() {
            self.cur = Cursor::default();
            return;
        }
        self.cur.row = self.cur.row.min(self.rows.len() - 1);
        // block mode: never on a fixed row (the next one that can be edited)
        if !self.row_stops(self.cur.row) {
            let n = self.rows.len();
            let down = (self.cur.row + 1..n).find(|&i| self.row_stops(i));
            let up = (0..self.cur.row).rev().find(|&i| self.row_stops(i));
            if let Some(i) = down.or(up) {
                self.cur.row = i;
            }
        }
        let n = self.nfields(self.cur.row);
        self.cur.field = if n == 0 { 0 } else { self.cur.field.min(n - 1) };
        let len = self.field_text(self.cur.row, self.cur.field).map(char_len).unwrap_or(0);
        // insert mode: between chars (up to the end); otherwise on a char
        let max = if self.mode == Mode::Insert || len == 0 { len } else { len - 1 };
        self.cur.ch = self.cur.ch.min(max);
    }

    fn focus(&mut self, path: &[(usize, usize)], kind: RowKind, field: usize, ch: usize) {
        if let Some(i) = self.rows.iter().position(|r| r.path == path && r.kind == kind) {
            self.cur.row = i;
        }
        self.cur.field = field;
        self.cur.ch = ch;
        self.clamp();
    }

    /// Focus a freshly created node on its template's focus field.
    fn focus_new(&mut self, path: &[(usize, usize)]) {
        let f = self.doc.node(path).tpl().map(|t| t.focus).unwrap_or(0);
        self.focus(path, RowKind::Header, f, usize::MAX);
        self.fresh = true;
    }
}
