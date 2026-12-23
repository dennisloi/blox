//! `<space>` leader key: a which-key style tree of commands.

use super::{App, Mode};
use crate::doc::{Node, NodeKind, Path, RowKind};
use crate::template::{self, Ctx};
use ratatui::crossterm::event::{KeyCode, KeyEvent};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Proc {
    Plain,
    Seq,
    Comb,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Goto {
    Entity,
    Generics,
    Ports,
    Architecture,
    Signals,
    Statements,
    NextProcess,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Module,
    Process(Proc),
    Add(&'static str),
    Goto(Goto),
    Write,
    Quit,
    Help,
    FoldAll,
    UnfoldAll,
    Todos,
    Sections,
    Diagnostics,
    CodeActions,
    Operator,
    VsgLint,
    VsgFix,
    Section,
    Comment,
    TrailComment,
    ToggleComment,
    Explorer,
    BufAlt,
    BufDelete,
    BufOthers,
    BufPick,
    BufNext,
    BufPrev,
    SplitV,
    SplitH,
    WinClose,
    WinOnly,
    WinNext,
    YankAll,
    DescribeBlock,
    RefreshInstance,
    /// run an ex command
    Cmd(&'static str),
}

impl Action {
    /// It changes the document, or the windows it is shown in.
    fn in_editor(self) -> bool {
        use Action::*;
        match self {
            Module | Process(_) | Add(_) | Goto(_) | FoldAll | UnfoldAll | CodeActions | Operator | Section | Comment | TrailComment | ToggleComment => true,
            BufDelete | BufOthers | BufNext | BufPrev | BufAlt | SplitV | SplitH | WinOnly | WinNext | YankAll | DescribeBlock | RefreshInstance | Explorer => true,
            Write | Quit | Help | Todos | Sections | Diagnostics | VsgLint | VsgFix | BufPick | WinClose | Cmd(_) => false,
        }
    }
}

#[derive(Clone, Copy)]
pub struct Binding {
    pub keys: &'static str,
    pub desc: &'static str,
    /// `None`: a group (`+process`).
    pub action: Option<Action>,
}

pub(crate) const fn b(keys: &'static str, desc: &'static str, action: Action) -> Binding {
    Binding { keys, desc, action: Some(action) }
}
pub(crate) const fn group(keys: &'static str, desc: &'static str) -> Binding {
    Binding { keys, desc, action: None }
}

/// Every binding: blox's own and an addon's, one of whose keys blox has too
/// in its place, a new one after those of its group.
pub fn bindings() -> &'static [Binding] {
    static ALL: std::sync::OnceLock<Vec<Binding>> = std::sync::OnceLock::new();
    ALL.get_or_init(|| {
        let mut all = BINDINGS.to_vec();
        for b in crate::addon::BINDINGS.iter().chain(crate::addons::all().flat_map(|a| a.bindings())) {
            if let Some(same) = all.iter_mut().find(|a| a.keys == b.keys) {
                *same = *b;
                continue;
            }
            let group = b.keys.chars().next();
            let at = all.iter().rposition(|a| a.keys.chars().next() == group).map_or(all.len(), |i| i + 1);
            all.insert(at, *b);
        }
        all
    })
}

static BINDINGS: &[Binding] = &[
    b(" ", "find a file in the project", Action::Cmd("find")),
    b("/", "search text in the project's files", Action::Cmd("grep")),
    b("_", "comment at the end of the row", Action::TrailComment),
    b("e", "explorer", Action::Explorer),
    b("L", "the log: move in it (j k n N V y, q back)", Action::Cmd("log focus")),
    b("o", "show / hide the compiled output", Action::Cmd("output")),
    b("!", "report a problem / a suggestion (with this screen)", Action::Cmd("report")),
    b("R", "reload blox (the binary just built; files saved, place kept)", Action::Cmd("reload")),
    b(",", "switch buffer", Action::BufPick),
    b("|", "split right", Action::SplitV),
    b("-", "split below", Action::SplitH),
    group("b", "+buffer"),
    b("bb", "other buffer", Action::BufAlt),
    b("bd", "delete buffer", Action::BufDelete),
    b("bo", "delete other buffers", Action::BufOthers),
    b("bn", "next buffer", Action::BufNext),
    b("bp", "previous buffer", Action::BufPrev),
    b("bl", "list buffers", Action::BufPick),
    group("y", "+yank"),
    b("ya", "yank the whole buffer to the clipboard", Action::YankAll),
    group("w", "+windows"),
    b("wd", "delete window (the log, when it is selected)", Action::WinClose),
    b("wv", "split right", Action::SplitV),
    b("ws", "split below", Action::SplitH),
    b("ww", "other window", Action::WinNext),
    b("wo", "only this window", Action::WinOnly),
    b("wt", "light ↔ dark theme (light: experimental)", Action::Cmd("theme")),
    b("m", "new module", Action::Module),
    group("p", "+process"),
    b("ps", "sequential (clocked)", Action::Process(Proc::Seq)),
    b("pc", "combinational (all)", Action::Process(Proc::Comb)),
    b("pp", "plain process", Action::Process(Proc::Plain)),
    group("a", "+add"),
    b("aR", "sequential (clocked, registers) process", Action::Process(Proc::Seq)),
    b("aC", "combinational process (all)", Action::Process(Proc::Comb)),
    b("aP", "plain process", Action::Process(Proc::Plain)),
    b("as", "signal", Action::Add("signal")),
    b("aa", "alias", Action::Add("alias")),
    b("ac", "constant", Action::Add("constant")),
    b("at", "enum type", Action::Add("type")),
    b("aT", "record type", Action::Add("record")),
    b("aA", "array type", Action::Add("arraytype")),
    b("af", "function (in a package: its declaration)", Action::Add("function")),
    b("aF", "procedure (in a package: its declaration)", Action::Add("procedure")),
    b("ak", "component declaration", Action::Add("component")),
    b("ap", "port", Action::Add("port")),
    b("ag", "generic", Action::Add("generic")),
    b("ai", "entity instance", Action::Add("instance")),
    b("ao", "operator on the operand here: & + - and or = …", Action::Operator),
    b("ar", "refresh the instance's ports from its entity (actuals stay)", Action::RefreshInstance),
    b("ae", "instantiate a project entity…", Action::Cmd("inst")),
    b("aS", "section banner (takes the blocks below)", Action::Section),
    b("a-", "comment", Action::Comment),
    b("ad", "describe the process / instance / function: a comment on top of it", Action::DescribeBlock),
    group("g", "+goto"),
    b("ge", "entity", Action::Goto(Goto::Entity)),
    b("gg", "generics", Action::Goto(Goto::Generics)),
    b("gp", "ports", Action::Goto(Goto::Ports)),
    b("ga", "architecture", Action::Goto(Goto::Architecture)),
    b("gs", "the declaration of the signal here (else: the signals)", Action::Cmd("goto-signal")),
    b("gi", "the entity of the instance here (a map line: its port)", Action::Cmd("goto-instance")),
    b("gI", "the same, in a new window on the right", Action::Cmd("goto-instance-split")),
    b("gb", "statements (begin)", Action::Goto(Goto::Statements)),
    b("gc", "clocks: what they run, and the signals between them", Action::Cmd("clocks")),
    b("gm", "state machine: its transitions and their conditions", Action::Cmd("states")),
    b("gM", "the state machine as a drawing (with the waveform: where it is)", Action::Cmd("states drawing")),
    b("gt", "timing: what each clock reaches, and the worst paths (of the last build)", Action::Cmd("timing")),
    b("gu", "usage: LUTs, registers and memories of each instance (of the last build)", Action::Cmd("usage")),
    b("gh", "the builds so far: what each changed", Action::Cmd("builds")),
    b("gn", "next process", Action::Goto(Goto::NextProcess)),
    b("gS", "section…", Action::Sections),
    group("s", "+search"),
    b("st", "TODO / FIXME / NOTE…", Action::Todos),
    b("ss", "sections", Action::Sections),
    b("sd", "diagnostics", Action::Diagnostics),
    group("c", "+code"),
    b("cc", "comment the row out / back in (V: the selection)", Action::ToggleComment),
    b("ca", "code actions: type conversions, operands swapped, conditions negated", Action::CodeActions),
    b("cx", "extract: the statements selected (V) or here as a module of their own", Action::Cmd("extract")),
    b("ci", "inline: the module of the instance here in its place", Action::Cmd("inline")),
    b("ce", "edit a long list value one element per line", Action::Cmd("expand")),
    b("sr", "replace in the buffer (:%s/the word here/…/g)", Action::Cmd("replace-word")),
    b("sR", "replace in the project's files (:S/…/…/g, a preview first)", Action::Cmd("replace-project")),
    b("cg", "group map lines, declarations or assignments under a title comment (V: the selection)", Action::Cmd("group")),
    b("cl", "LPF: LOCATE rows for unplaced ports", Action::Cmd("locate")),
    b("cv", "toggle vsg lint", Action::VsgLint),
    b("cf", "toggle vsg --fix on write", Action::VsgFix),
    b("cB", "block mode ↔ plain text (vim on the lines, written as they are)", Action::Cmd("blocks")),
    group("P", "+project"),
    b("Pp", "project files", Action::Cmd("project")),
    b("Ph", "instance hierarchy", Action::Cmd("hier")),
    b("Pd", "block diagram from the top (experimental)", Action::Cmd("diagram")),
    b("Pm", "block diagram of this module (experimental)", Action::Cmd("diagram here")),
    b("Pb", "back to the diagram (after o)", Action::Cmd("diagram back")),
    b("Px", "problems", Action::Cmd("problems")),
    b("Pr", "reload project", Action::Cmd("project reload")),
    b("Pl", "vhdl_ls.toml: choose the modules…", Action::Cmd("sources")),
    group("B", "+build"),
    b("Bb", "build", Action::Cmd("build")),
    b("BP", "build, then program if it succeeded", Action::Cmd("build program")),
    b("Bt", "tests", Action::Cmd("test")),
    b("BT", "testbench of this entity: made, or opened if there is one", Action::Cmd("testbench")),
    b("BS", "simulate the entity here: its testbench is run, the waveform opened", Action::Cmd("simulate")),
    b("Bp", "program the board (SRAM)", Action::Cmd("program")),
    b("Bf", "program the SPI flash", Action::Cmd("program flash")),
    b("Bd", "detect the JTAG chain", Action::Cmd("program detect")),
    b("Ba", "board addon: its actions (the serial interface in use)", Action::Cmd("board")),
    b("Bi", "board interfaces: JTAG, serial (.blox/board.toml)", Action::Cmd("board setup")),
    b("Bc", "clean", Action::Cmd("clean")),
    b("Bw", "the waveform closed last, or a .vcd, .ghw, .fst", Action::Cmd("wave")),
    b("Bk", "stop the running task", Action::Cmd("stop")),
    b("Bv", "show / hide the log", Action::Cmd("log")),
    b("By", "copy the log", Action::Cmd("log copy")),
    b("BB", "tasks…", Action::Cmd("tasks")),
    group("v", "+values (of the waveform, next to the code)"),
    b("vv", "show / hide them", Action::Cmd("values")),
    b("vn", "the next change of the signal here (]v; ]c: of anything here)", Action::Cmd("values next")),
    b("vp", "the previous one ([v; [c: of anything here)", Action::Cmd("values previous")),
    b("vw", "why is it this? the assignment that gave the signal here its value, and what that comes from", Action::Cmd("why")),
    b("vt", "show / hide the slow paths of the last build on the rows", Action::Cmd("timing marks")),
    b("vi", "which instance, which turn of a generate", Action::Cmd("values instance")),
    b("vs", "the signal here in the waveform", Action::Cmd("values show")),
    group("G", "+git"),
    b("Gg", "git: status, stage, commit…", Action::Cmd("git")),
    b("Gc", "changes since the last commit, in blocks: a port added, a state removed…", Action::Cmd("changes")),
    b("Gm", "git: the submodules (branch, version, update)", Action::Cmd("git sub")),
    b("Gl", "git: log", Action::Cmd("git log")),
    b("Gb", "git: branches", Action::Cmd("git branches")),
    b("Gf", "git fetch", Action::Cmd("git fetch")),
    b("Gp", "git pull (fast-forward only)", Action::Cmd("git pull")),
    b("GP", "git push", Action::Cmd("git push")),
    group("x", "+problems"),
    b("xx", "project problems", Action::Cmd("problems")),
    b("xd", "diagnostics of this file", Action::Diagnostics),
    group("z", "+fold"),
    b("zc", "fold all blocks", Action::FoldAll),
    b("zo", "unfold all", Action::UnfoldAll),
    b("W", "write", Action::Write),
    b("q", "quit", Action::Quit),
    b("?", "find a key or command…", Action::Cmd("keys")),
    b("h", "help screen", Action::Help),
    b("H", "the documentation (F1: the page of what is on screen)", Action::Cmd("doc")),
];

/// The `:` commands (the `␣?` picker, the docs' reference).
pub fn commands() -> &'static [(&'static str, &'static str)] {
    static ALL: std::sync::OnceLock<Vec<(&'static str, &'static str)>> = std::sync::OnceLock::new();
    ALL.get_or_init(|| {
        let name = |c: &str| c.split_whitespace().next().unwrap_or("").to_string();
        let mut all = COMMANDS.to_vec();
        for c in crate::addon::COMMANDS.iter().chain(crate::addons::all().flat_map(|a| a.commands())) {
            match all.iter_mut().find(|a| name(a.0) == name(c.0)) {
                Some(same) => *same = *c,
                None => all.push(*c),
            }
        }
        all
    })
}

static COMMANDS: &[(&str, &str)] = &[
    ("w [name] / wa / q / qa", "write · write all · close the view or window · quit"),
    ("wq / x / wqa", "write and close · write all and quit"),
    ("w! [name] / q! / qa! / bd!", "over a version changed on disk or another file · without saving"),
    ("e <file> / e!", "open a file (VHDL, LPF, LDC, text) · this one again, as it is on disk"),
    ("project [reload|init]", "project files · re-read · write a .blox/project.toml"),
    ("sources", "vhdl_ls.toml: choose the modules"),
    ("problems", "project problems, diagnostics of every file, build messages"),
    ("hier", "instance hierarchy"),
    ("clocks", "the clocks here, what each runs, and the signals that go from one to another"),
    ("states [drawing]", "the state machine of the process here (or all of the file's): its transitions, and when · as a drawing"),
    ("inst [entity]", "instantiate a project entity"),
    ("build [program]", "the project's build command · then program"),
    ("changes [rev]", "what changed in the design since a commit (the last one), in blocks: a port added, a state removed, a signal renamed"),
    ("timing [marks]", "the last build's timing: what each clock reaches, the paths that are too long, and what nothing checks · show / hide the slow paths on the rows"),
    ("usage", "the last build's area: LUTs, registers and memories of each instance"),
    ("builds", "the builds so far, and what each changed; Enter: compare the last one with it"),
    ("test", "the project's test command"),
    ("testbench", "a testbench of the entity here, in sim/ (made, or opened if there is one)"),
    ("values [on|off|next|previous|show|instance]", "the values of the waveform next to the code · the signal's next / previous change · it in the waveform · which instance"),
    ("extract [name]", "the statements selected (or here) as a module of their own, with its ports, and an instance of it"),
    ("inline", "the module of the instance here in its place"),
    ("why", "the assignment that gave the signal here its value at the waveform's cursor, and what that comes from"),
    ("simulate [testbench] [time]", "GHDL or NVC runs the testbench of the entity here (until `10 us` at the latest), then its waveform"),
    ("program [flash|detect]", "openFPGALoader through the JTAG interface in use"),
    ("board [setup|action]", "board setup (.blox/board.toml) · the serial interface's addon"),
    ("tasks / task <name>", "everything that can run · a command of the project (.blox/project.toml, [tasks])"),
    ("clean", "the project's clean command"),
    ("wave [<file>|save [path]|freq <MHz>]", "a waveform: the last one · this file · save it · its sample clock"),
    ("log [focus|copy|N]", "the task log"),
    ("theme [light|dark]", "the colours: dark, or light (experimental); alone: the other one, kept in ~/.config/blox/theme"),
    ("stop", "stop the running task"),
    ("lsp", "restart the analysis (vhdl_ls.toml, project)"),
    ("reload", "␣R: exec the binary again (after cargo build), files saved, place kept"),
    ("report", "␣!: a problem / a suggestion, saved with this screen"),
    ("reports", "the reports written so far"),
    ("recover [drop]", "unsaved work of a blox that ended by itself: into a buffer · away"),
    ("debuglog [level|topic=level,…|?]", "blox's own log (debugging blox); with a level: what it writes from now on"),
    ("output", "show / hide the compiled output"),
    ("autosave [on|off]", "save every change by itself; alone: the other one"),
    ("locate", "LPF: LOCATE rows for unplaced ports"),
    ("vsg [fix] [on|off]", "VHDL style guide lint / fix on write"),
    ("export <file>", "write the compiled VHDL elsewhere"),
    ("keys", "this list"),
    ("blocks [on|off] / text", "␣cB: block mode ↔ plain text (vim on the lines, written as they are)"),
    ("doc [topic]", "the documentation: a page by its name, or the pages with the word (F1: the page of the view)"),
];

/// The key and command reference of the docs (`blox --doc-keys` writes
/// docs/src/reference/keys.md; a test checks it is up to date).
pub fn reference_md() -> String {
    // text: no HTML; code: only the table's | escaped
    let cell = |s: &str| s.replace('|', "\\|").replace('<', "&lt;").replace('>', "&gt;");
    let code = |s: &str| s.replace('|', "\\|");
    let key = |k: &str| format!("`␣{}`", k.replace(' ', "␣").replace('|', "\\|"));
    let mut out = String::from("# Keys and commands\n\n<!-- written by `blox --doc-keys > docs/src/reference/keys.md`: do not edit by hand -->\n\n");
    out.push_str("Everything here is also in blox: `␣?` (`:keys`) lists it, searchable, and Enter runs what is picked; `␣h` is the help screen.\n\n");
    out.push_str("## Leader keys (`Space`)\n\n");
    let tops: Vec<&Binding> = bindings().iter().filter(|b| b.keys.chars().count() == 1).collect();
    out.push_str("| keys | does |\n|---|---|\n");
    for b in tops.iter().filter(|b| b.action.is_some()) {
        out.push_str(&format!("| {} | {} |\n", key(b.keys), cell(b.desc)));
    }
    for g in tops.iter().filter(|b| b.action.is_none()) {
        out.push_str(&format!("\n### {} {}\n\n| keys | does |\n|---|---|\n", key(g.keys), g.desc.trim_start_matches('+')));
        for b in bindings().iter().filter(|b| b.keys.starts_with(g.keys) && b.keys != g.keys) {
            let d = if b.action.is_none() { format!("**{}** …", b.desc.trim_start_matches('+')) } else { cell(b.desc) };
            out.push_str(&format!("| {} | {d} |\n", key(b.keys)));
        }
    }
    out.push_str("\n## Other keys\n");
    for (title, keys) in crate::ui::help() {
        out.push_str(&format!("\n### {title}\n\n| keys | does |\n|---|---|\n"));
        for (k, d) in keys {
            out.push_str(&format!("| `{}` | {} |\n", code(k), cell(d)));
        }
    }
    out.push_str("\n## Commands\n\n| command | does |\n|---|---|\n");
    for (c, d) in commands() {
        out.push_str(&format!("| `:{}` | {} |\n", code(c), cell(d)));
    }
    out
}

/// Entries directly below `prefix` (for the which-key popup).
pub fn children(prefix: &str) -> Vec<&'static Binding> {
    bindings()
        .iter()
        .filter(|b| b.keys.len() == prefix.len() + 1 && b.keys.starts_with(prefix))
        .collect()
}

impl App {
    pub(super) fn leader_key(&mut self, k: KeyEvent) {
        let Some(mut seq) = self.leader.take() else { return };
        let KeyCode::Char(c) = k.code else {
            return; // Esc or anything else cancels
        };
        seq.push(c);
        match bindings().iter().find(|b| b.keys == seq) {
            Some(Binding { action: Some(a), .. }) => self.run_action(*a),
            Some(_) => self.leader = Some(seq),
            None => self.info(format!("<space>{seq} is not mapped")),
        }
    }

    /// Run the binding `<space>keys`.
    pub(crate) fn run_leader(&mut self, keys: &str) {
        if let Some(a) = bindings().iter().find(|b| b.keys == keys).and_then(|b| b.action) {
            self.run_action(a);
        }
    }

    /// `␣?` / `:keys`: every key and command, searchable; Enter runs it.
    pub(crate) fn keys_picker(&mut self) {
        use super::picker::{PickAct, PickItem};
        let mut items = Vec::new();
        // where a binding sits in the tree: `+build`
        let group = |keys: &str| -> String {
            let first = &keys[..keys.char_indices().nth(1).map(|(i, _)| i).unwrap_or(keys.len())];
            bindings().iter().find(|b| b.keys == first && b.action.is_none()).map(|b| b.desc.trim_start_matches('+').to_string()).unwrap_or_default()
        };
        for b in bindings().iter().filter(|b| b.action.is_some()) {
            let g = group(b.keys);
            items.push(PickItem {
                label: format!("␣{:<6} {}", b.keys.replace(' ', "␣"), b.desc),
                detail: if g.is_empty() { "leader".into() } else { g },
                tag: Some("KEY"),
                act: PickAct::Leader(b.keys.to_string()),
            });
        }
        for (title, keys) in crate::ui::help() {
            for (k, d) in keys {
                if k.starts_with('␣') {
                    continue; // listed above
                }
                let act = if let Some(c) = k.strip_prefix(':') { PickAct::Cmd(c.split_whitespace().next().unwrap_or("").to_string()) } else { PickAct::Cmd(String::new()) };
                items.push(PickItem { label: format!("{k:<14} {d}"), detail: title.to_string(), tag: Some(if k.starts_with(':') { "CMD" } else { "KEY" }), act });
            }
        }
        for (c, d) in commands() {
            let first = c.split_whitespace().next().unwrap_or("");
            let act = if c.contains('<') || c.contains('[') || c.contains('|') { PickAct::Prompt(format!("{first} ")) } else { PickAct::Cmd(first.to_string()) };
            items.push(PickItem { label: format!(":{c:<28} {d}"), detail: "command".into(), tag: Some("CMD"), act });
        }
        items.push(PickItem { label: "Ctrl + ← → ↑ ↓   resize: explorer (when focused) / output / log (focused: output ↔ messages)".into(), detail: "panes".into(), tag: Some("KEY"), act: PickAct::Cmd(String::new()) });
        self.open_picker("keys and commands (type to search, Enter runs)", items);
    }

    fn run_action(&mut self, a: Action) {
        // what is done to the document is done in sight of it
        if a.in_editor() {
            self.show_editor();
        }
        match a {
            Action::Module => self.insert_module(None),
            Action::Process(p) => self.add_process(p),
            Action::Add(id) => self.add_block(id),
            Action::Goto(g) => self.goto(g),
            Action::Write => self.execute("w"),
            Action::Quit => self.execute("q"),
            Action::Help => self.show_help = true,
            Action::FoldAll => self.fold_all(true),
            Action::UnfoldAll => self.fold_all(false),
            Action::Todos => {
                let items = self.todo_items();
                self.open_picker("TODOs", items);
            }
            Action::Sections => {
                let items = self.section_items();
                self.open_picker("sections", items);
            }
            Action::Diagnostics => {
                let items = self.diagnostic_items();
                self.open_picker("diagnostics", items);
            }
            Action::CodeActions => self.show_code_actions(),
            Action::Operator => self.pick_operator(),
            Action::VsgLint => self.toggle_vsg_lint(),
            Action::VsgFix => self.toggle_vsg_fix(),
            Action::Section => self.add_section(),
            Action::Comment => self.add_comment(),
            Action::TrailComment => self.comment_key('A'),
            Action::ToggleComment => match self.visual_range() {
                Some((a, b)) => {
                    self.stop_visual();
                    self.toggle_comment(a, b);
                }
                None => self.toggle_comment(self.cur.row, self.cur.row),
            },
            Action::Explorer => self.toggle_explorer(),
            Action::BufAlt => self.alternate_buffer(),
            Action::BufDelete => self.delete_buffer(false),
            Action::BufOthers => self.delete_other_buffers(),
            Action::BufPick => self.execute("ls"),
            Action::BufNext => self.cycle_buffer(1),
            Action::BufPrev => self.cycle_buffer(-1),
            Action::SplitV => self.split(true),
            Action::SplitH => self.split(false),
            // the log pane selected: close it (the task goes on)
            Action::WinClose if self.log.focused && self.log.visible && self.top_view().is_none() => {
                self.log.visible = false;
                self.log.focused = false;
                self.log.sel = None;
            }
            Action::WinClose => self.execute("q"),
            Action::WinOnly => self.only_window(),
            Action::WinNext => self.next_window(),
            Action::DescribeBlock => self.describe_block(),
            Action::RefreshInstance => self.refresh_here(),
            Action::YankAll => {
                let last = self.rows.len().saturating_sub(1);
                self.yank_rows(0, last);
            }
            Action::Cmd(c) => self.execute(c),
        }
    }

    // ------------------------------------------------------------- units

    pub(crate) fn root_is(&self, i: usize, id: &str) -> bool {
        self.doc.root.get(i).and_then(|n| n.tpl()).map(|t| t.id == id).unwrap_or(false)
    }

    pub(crate) fn root_name(&self, i: usize, field: usize) -> String {
        match self.doc.root.get(i).map(|n| &n.kind) {
            Some(NodeKind::Block(b)) => b.fields.get(field).map(|s| s.trim().to_ascii_lowercase()).unwrap_or_default(),
            _ => String::new(),
        }
    }

    /// Entity of an architecture: its `of` field, or the entity above it.
    pub(crate) fn arch_entity(&self, a: usize) -> String {
        let e = self.root_name(a, 1);
        if e.is_empty() {
            self.doc.entity_before(a).map(|s| s.to_ascii_lowercase()).unwrap_or_default()
        } else {
            e
        }
    }

    /// The entity and architecture the cursor is "in": the unit under the
    /// cursor and its partner, else the nearest ones.
    pub(crate) fn current_unit(&self) -> (Option<usize>, Option<usize>) {
        let n = self.doc.root.len();
        let cur = self.row().map(|r| r.path[0].1).unwrap_or(0);
        let nearest = |id: &str| -> Option<usize> {
            (cur..n).find(|&i| self.root_is(i, id)).or_else(|| (0..cur).rev().find(|&i| self.root_is(i, id)))
        };
        if self.root_is(cur, "architecture") {
            let ent = self.arch_entity(cur);
            let e = (0..n).find(|&i| self.root_is(i, "entity") && self.root_name(i, 0) == ent);
            return (e.or_else(|| nearest("entity")), Some(cur));
        }
        let e = if self.root_is(cur, "entity") { Some(cur) } else { nearest("entity") };
        let a = match e {
            Some(e) => {
                let name = self.root_name(e, 0);
                (0..n).find(|&i| self.root_is(i, "architecture") && self.arch_entity(i) == name).or_else(|| nearest("architecture"))
            }
            None => nearest("architecture"),
        };
        (e, a)
    }

    /// Place a node at the end of body `body` of top level unit `unit`
    /// (re-using a trailing empty row) and start typing in it.
    fn append_into(&mut self, unit: usize, body: usize, node: Node, field: usize) {
        // the cursor in that list: right after what it is on
        if let Some(slot) = self.slot(unit, body) {
            return self.insert_at(unit, body, slot, node, field);
        }
        let parent: Path = vec![(0, unit)];
        if let Some(n) = self.doc.root.get_mut(unit) {
            n.folded = false;
        }
        let list = self.doc.list_mut(&parent, body);
        if list.last().map(|n| n.is_trivially_empty()).unwrap_or(false) {
            list.pop();
        }
        // keep a blank line between a new process / instance and what precedes
        let spaced = (node.is_instance() || matches!(node.tpl().map(|t| t.id), Some("process" | "seqproc" | "seqproc_all" | "function" | "procedure")))
            && list.last().map(|n| !n.is_trivially_empty()).unwrap_or(false);
        if spaced {
            list.push(Node::raw(""));
        }
        list.push(node);
        let idx = list.len() - 1;
        let mut p = parent;
        p.push((body, idx));
        self.changed();
        self.focus(&p, RowKind::Header, field, usize::MAX);
        self.fresh = true;
        self.mode = Mode::Insert;
        self.insert_changed = true;
    }

    fn add_process(&mut self, kind: Proc) {
        let (_, a) = self.current_unit();
        let Some(a) = a else {
            self.error("no architecture to put the process in (<space>m creates a module)");
            return;
        };
        self.checkpoint();
        let node = match kind {
            Proc::Seq => Node::new_block(template::by_id("seqproc").expect("seqproc")),
            Proc::Comb => Node::block("process", &["", "all"], vec![]),
            Proc::Plain => Node::new_block(template::by_id("process").expect("process")),
        };
        // the cursor starts on the process label
        self.append_into(a, 1, node, 0);
    }

    /// `:inst [entity]` / `␣ae`: an instance of a project entity at the end
    /// of the current architecture, its maps filled in. Without a name, a
    /// list of the entities to pick from.
    pub(super) fn instantiate(&mut self, name: Option<&str>) {
        let Some(name) = name else {
            let prims = self.ws.primitives.clone();
            let mut items: Vec<super::picker::PickItem> = self
                .ws
                .index()
                .entities
                .values()
                .filter(|e| !prims.contains(&e.name))
                .map(|e| super::picker::PickItem {
                    label: e.name.clone(),
                    detail: format!("{} generics · {} ports · {}", e.generics.len(), e.ports.len(), e.file.file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_default()),
                    tag: None,
                    act: super::picker::PickAct::Cmd(format!("inst {}", e.name)),
                })
                .collect();
            items.sort_by(|a, b| a.label.cmp(&b.label));
            self.open_picker("instantiate an entity", items);
            return;
        };
        let (_, a) = self.current_unit();
        let Some(a) = a else {
            self.error("no architecture here (<space>m creates a module)");
            return;
        };
        // a label that isn't taken: <entity>_inst, <entity>_inst1 ...
        let text = self.compiled.text.to_ascii_lowercase();
        let base = format!("{}_inst", name.to_ascii_lowercase());
        let label = (0..).map(|k| if k == 0 { base.clone() } else { format!("{base}{k}") }).find(|l| !text.contains(&format!("{l} :")) && !text.contains(&format!("{l}:"))).unwrap_or(base);
        self.checkpoint();
        let n = Node::block("instance", &[label.as_str(), name], vec![]);
        let id = n.id;
        self.append_into(a, 1, n, 0);
        if self.mode == Mode::Insert {
            self.leave_field();
            self.stop_insert();
        }
        self.mode = Mode::Normal;
        let Some(p) = self.doc.path_of(id) else { return };
        if !self.fill_instance(&p) {
            self.error(format!("no entity {name} in this file or the project"));
        }
    }

    fn add_block(&mut self, id: &'static str) {
        let (e, a) = self.current_unit();
        let (unit, body, what) = match id {
            "port" => (e, 1, "entity"),
            "generic" => (e, 0, "entity"),
            "instance" => (a, 1, "architecture"),
            _ => (a, 0, "architecture"),
        };
        // declarations in a package too
        let package = self.row().map(|r| r.path[0].1).filter(|&i| body == 0 && what == "architecture" && self.doc.root[i].tpl().is_some_and(|t| matches!(t.id, "package" | "pkgbody")));
        let Some(unit) = package.or(unit) else {
            self.error(format!("no {what} here (<space>m creates a module)"));
            return;
        };
        self.checkpoint();
        let t = self.fits_in(&[(0, unit), (body, 0)], template::by_id(id).expect("template"));
        self.append_into(unit, body, Node::new_block(t), t.name);
    }

    /// The cursor in list `body` of design unit `unit` (a signal among the
    /// declarations, a port among the ports, a statement or anything inside
    /// one): where a new item goes, after the item the cursor is in (on the
    /// list's opening row, `begin` / `port (`: first). (index, replace an
    /// empty row there)
    fn slot(&self, unit: usize, body: usize) -> Option<(usize, bool)> {
        let r = self.row()?;
        if r.path.first() != Some(&(0, unit)) {
            return None;
        }
        if r.path.len() == 1 {
            return (r.kind == RowKind::Open(body)).then_some((0, false));
        }
        let (b, i) = r.path[1];
        if b != body {
            return None;
        }
        let empty = r.path.len() == 2 && self.doc.node(&r.path).is_trivially_empty();
        Some(if empty { (i, true) } else { (i + 1, false) })
    }

    /// `node` as item `at` of list `body` of unit `unit` (processes and
    /// instances with a blank line around them), in insert mode on `field`.
    fn insert_at(&mut self, unit: usize, body: usize, (at, replace): (usize, bool), node: Node, field: usize) {
        let parent: Path = vec![(0, unit)];
        if let Some(n) = self.doc.root.get_mut(unit) {
            n.folded = false;
        }
        let spaced = node.is_instance() || matches!(node.tpl().map(|t| t.id), Some("process" | "seqproc" | "seqproc_all" | "function" | "procedure"));
        let list = self.doc.list_mut(&parent, body);
        let mut at = at.min(list.len());
        if replace {
            list.remove(at);
        }
        let blank = |n: &Node| n.is_trivially_empty();
        if spaced && at > 0 && !blank(&list[at - 1]) {
            list.insert(at, Node::raw(""));
            at += 1;
        }
        list.insert(at, node);
        if spaced && at + 1 < list.len() && !blank(&list[at + 1]) {
            list.insert(at + 1, Node::raw(""));
        }
        let mut p = parent;
        p.push((body, at));
        self.changed();
        self.focus(&p, RowKind::Header, field, usize::MAX);
        self.fresh = true;
        self.mode = Mode::Insert;
        self.insert_changed = true;
    }

    /// A section banner before the current statement (it takes in that
    /// statement and the following ones, up to the next section).
    fn add_section(&mut self) {
        let Some(r) = self.row().cloned() else { return };
        // the list the cursor's node lives in, climbing out of non-section-able regions
        let mut p = r.path.clone();
        loop {
            let ctx = self.doc.ctx_at(&p);
            if template::section_for(ctx).is_some() {
                break;
            }
            if p.len() == 1 {
                break;
            }
            p.pop();
        }
        let ctx = self.doc.ctx_at(&p);
        let Some(st) = template::section_for(ctx) else {
            self.error("sections go between design units, declarations or concurrent statements");
            return;
        };
        self.checkpoint();
        let (parent, b, i) = super::parent_of(&p);
        let parent = parent.to_vec();
        let at = self.doc_insert(&parent, b, i, Node::raw(""));
        self.make_section(&at, st);
    }

    /// A comment row below the cursor.
    fn add_comment(&mut self) {
        self.add_comment_row(true);
    }

    /// A comment row below / above the cursor, in insert mode.
    pub(super) fn add_comment_row(&mut self, below: bool) {
        self.checkpoint();
        self.open_row(below);
        if let Some(r) = self.row().cloned() {
            let id = self.doc.node(&r.path).id;
            let Some(ct) = template::comment_for(self.doc.ctx_at(&r.path)) else { return };
            let mut n = Node::new_block(ct);
            n.id = id;
            *self.doc.node_mut(&r.path) = n;
            self.changed();
            self.focus(&r.path, RowKind::Header, 0, 0);
        }
    }

    /// `␣ar`: the instance the cursor is in follows its entity again.
    pub(super) fn refresh_here(&mut self) {
        let Some(r) = self.row().cloned() else { return };
        let Some(k) = (1..=r.path.len()).rev().find(|&k| self.doc.node(&r.path[..k]).is_instance()) else {
            self.info("␣ar refreshes an instance: put the cursor in one");
            return;
        };
        let path = r.path[..k].to_vec();
        if !self.refresh_instance(&path) {
            self.error("the entity (or component) of this instance is not in this file or the project");
        }
    }

    /// `␣ad`: the comment on top of the process / instance / function the cursor is in
    /// (the one already there is edited, else a new one opens above it).
    pub(super) fn describe_block(&mut self) {
        let Some(r) = self.row().cloned() else { return };
        let ids = ["process", "seqproc", "seqproc_all", "instance", "compinst", "plaininst", "function", "funcdecl", "procedure", "procdecl", "record", "component"];
        let Some(k) = (1..=r.path.len()).rev().find(|&k| self.doc.node(&r.path[..k]).tpl().map(|t| ids.contains(&t.id)).unwrap_or(false)) else {
            self.info("␣ad describes a process, an instance, a function, a record or a component: put the cursor in one");
            return;
        };
        let path = r.path[..k].to_vec();
        let (parent, b, i) = super::parent_of(&path);
        let parent = parent.to_vec();
        self.checkpoint();
        let above = if i > 0 { self.doc.list(&parent, b)[i - 1].tpl().map(template::is_comment).unwrap_or(false) } else { false };
        let target = if above {
            let mut p = parent.clone();
            p.push((b, i - 1));
            p
        } else {
            let Some(ct) = template::comment_for(self.doc.ctx_at(&path)) else { return };
            let p = self.doc_insert(&parent, b, i, Node::new_block(ct));
            self.changed();
            p
        };
        self.focus(&target, RowKind::Header, 0, 0);
        self.insert_changed = false;
        self.mode = Mode::Insert;
        self.cur.ch = usize::MAX;
        self.clamp();
    }

    pub(super) fn insert_module(&mut self, name: Option<&str>) {
        let i = self.row().map(|r| r.path[0].1).unwrap_or(0);
        self.checkpoint();
        let empty = self.doc.root.get(i).map(|n| n.is_trivially_empty()).unwrap_or(false);
        let at = if empty {
            i
        } else {
            // a new design unit goes at the end of the file
            self.doc.root.push(Node::raw(""));
            self.doc.root.len() - 1
        };
        let sn = crate::snippets::find("module", Ctx::Design).expect("module snippet");
        self.apply_snippet(&vec![(0, at)], sn, name.unwrap_or(""));
    }

    // ------------------------------------------------------------- gotos

    pub(crate) fn goto(&mut self, g: Goto) {
        let (e, a) = self.current_unit();
        let (unit, body, what) = match g {
            Goto::Entity => (e, None, "entity"),
            Goto::Generics => (e, Some(0), "entity"),
            Goto::Ports => (e, Some(1), "entity"),
            Goto::Architecture => (a, None, "architecture"),
            Goto::Signals => (a, Some(0), "architecture"),
            Goto::Statements => (a, Some(1), "architecture"),
            Goto::NextProcess => return self.next_process(),
        };
        let Some(unit) = unit else {
            self.error(format!("no {what} in this file"));
            return;
        };
        if let Some(n) = self.doc.root.get_mut(unit) {
            n.folded = false;
        }
        self.refresh();
        let up: Path = vec![(0, unit)];
        let target = match body {
            None => self.rows.iter().position(|r| r.path == up && r.kind == RowKind::Header),
            Some(b) => {
                // first child, else the placeholder / opening row of the body
                let child = {
                    let mut p = up.clone();
                    p.push((b, 0));
                    p
                };
                self.rows
                    .iter()
                    .position(|r| r.path == child && r.kind == RowKind::Header)
                    .or_else(|| self.rows.iter().position(|r| r.path == up && (r.kind == RowKind::Ghost(b) || r.kind == RowKind::Open(b))))
            }
        };
        if let Some(i) = target {
            self.cur.row = i;
            self.cur.field = 0;
            self.clamp();
        }
    }

    /// Tab / Shift-Tab: the next / previous process or instance header
    /// (round the end of the file).
    pub(crate) fn next_unit(&mut self, fwd: bool) {
        // no wrapping: at the last (first) block it stays put and says so
        let n = self.rows.len();
        let order: Vec<usize> = if fwd { (self.cur.row + 1..n).collect() } else { (0..self.cur.row).rev().collect() };
        for ri in order {
            let r = &self.rows[ri];
            if r.kind == RowKind::Header && (self.doc.node(&r.path).is_instance() || matches!(self.doc.node(&r.path).tpl().map(|t| t.id), Some("process" | "seqproc" | "seqproc_all"))) {
                // a folded block's rows are not there: its header is
                self.cur.row = ri;
                self.cur.field = 0;
                self.cur.ch = 0;
                return;
            }
        }
        self.info(if fwd { "no later process or instance" } else { "no earlier process or instance" });
    }

    fn next_process(&mut self) {
        let n = self.rows.len();
        for k in 1..=n {
            let ri = (self.cur.row + k) % n;
            let r = &self.rows[ri];
            if r.kind == RowKind::Header && matches!(self.doc.node(&r.path).tpl().map(|t| t.id), Some("process" | "seqproc" | "seqproc_all")) {
                self.cur.row = ri;
                self.cur.field = 0;
                return;
            }
        }
        self.info("no process");
    }
}
