//! The full screen views (git, the board, a waveform …): which are open, which
//! one is on top, and what works the same in all of them.
//!
//! Each view keeps its state in an `Option` field of [`App`] and is open
//! while that is `Some`. `App::views` is their order, the one opened last on
//! top: that one is seen, takes the keys, the pastes and the wheel, and is
//! what `q`, `:q` and `F1` are about. A new view is added here and nowhere
//! else: its variant, and an arm in each of the matches below. Those of an
//! addon are `ViewId::Addon` (addon.rs).

use super::line::LineEdit;
use super::{App, Mode};
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ViewId {
    Sources,
    Git,
    Board,
    Diagram,
    States,
    Wave,
    Doc,
    Addon(crate::addon::View),
}

impl ViewId {
    pub fn all() -> impl Iterator<Item = ViewId> {
        [ViewId::Sources, ViewId::Git, ViewId::Board, ViewId::Diagram, ViewId::States, ViewId::Wave, ViewId::Doc].into_iter().chain(crate::addon::VIEWS.iter().map(|v| ViewId::Addon(*v)))
    }
}

/// Where a line is being typed.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum LineAt {
    Command,
    Search,
    Explorer,
    Picker,
    View(ViewId),
}

impl App {
    pub(crate) fn view_open(&self, v: ViewId) -> bool {
        self.view_busy == Some(v)
            || match v {
                ViewId::Sources => self.sources.is_some(),
                ViewId::Git => self.git.is_some(),
                ViewId::Board => self.board_view.is_some(),
                ViewId::Diagram => self.diagram.is_some(),
                ViewId::States => self.states_view.is_some(),
                ViewId::Wave => self.wave.is_some(),
                ViewId::Doc => self.doc_view.is_some(),
                ViewId::Addon(a) => crate::addon::view_open(self, a),
            }
    }

    /// `views` after views opened or closed: the closed ones out, the new
    /// ones on top.
    pub(crate) fn sync_views(&mut self) {
        let mut views = std::mem::take(&mut self.views);
        views.retain(|v| self.view_open(*v));
        for v in ViewId::all() {
            if self.view_open(v) && !views.contains(&v) {
                views.push(v);
            }
        }
        self.views = views;
    }

    /// Asked for (again): on top.
    pub(crate) fn raise_view(&mut self, v: ViewId) {
        self.views.retain(|x| *x != v);
        self.views.push(v);
    }

    /// The view on screen.
    pub fn top_view(&self) -> Option<ViewId> {
        self.views.iter().rev().copied().find(|v| self.view_open(*v))
    }

    /// `q`, `:q` and Esc in a view. The ones with a place to go back to
    /// (`:wave`) are kept as they are.
    pub(crate) fn close_view(&mut self, v: ViewId) {
        match v {
            ViewId::Sources => {
                if self.sources.take().is_some_and(|s| s.dirty) {
                    self.info("vhdl_ls.toml not written (changes dropped)");
                }
            }
            ViewId::Git => self.git = None,
            ViewId::Board => self.board_view = None,
            ViewId::Diagram => self.diagram = None,
            ViewId::States => self.states_view = None,
            ViewId::Wave => {
                if let Some(w) = self.wave.take() {
                    self.wave_kept = Some(w);
                }
            }
            ViewId::Doc => self.doc_view = None,
            ViewId::Addon(a) => crate::addon::close_view(self, a),
        }
        self.sync_views();
    }

    /// The editor on screen: something in it is what the user asked for.
    pub(crate) fn show_editor(&mut self) {
        // Ctrl-o goes back to a diagram left for a place in the code
        if let Some(d) = self.diagram.take() {
            self.diagram_saved = Some(d);
        }
        for v in ViewId::all() {
            if self.view_open(v) {
                self.close_view(v);
            }
        }
    }

    /// The line typed in a view, if one is.
    fn view_line(&mut self, v: ViewId) -> Option<&mut LineEdit> {
        match v {
            ViewId::Sources => self.sources.as_mut().filter(|v| v.filtering).map(|v| &mut v.filter),
            // a question (y / n) has nothing to type into
            ViewId::Git => self.git.as_mut()?.input.as_mut().filter(|i| !matches!(i.0, super::gitview::Input::Confirm(_))).map(|i| &mut i.1),
            ViewId::Board => self.board_view.as_mut()?.input.as_mut().map(|i| &mut i.text),
            ViewId::Diagram | ViewId::States => None,
            ViewId::Wave => {
                let w = self.wave.as_mut()?;
                w.sinput.as_mut().or(w.addon.line())
            }
            ViewId::Doc => self.doc_view.as_mut()?.typing.as_mut(),
            ViewId::Addon(a) => crate::addon::view_line(self, a),
        }
    }

    /// Every key is the view's own: a line is typed in it, or a question asked.
    fn view_takes_all(&self, v: ViewId) -> bool {
        match v {
            ViewId::Sources => self.sources.as_ref().is_some_and(|v| v.filtering),
            ViewId::Git => self.git.as_ref().is_some_and(|v| v.input.is_some()),
            ViewId::Board => self.board_view.as_ref().is_some_and(|v| v.input.is_some()),
            ViewId::Diagram | ViewId::States => false,
            ViewId::Wave => self.wave.as_ref().is_some_and(|w| w.sinput.is_some() || w.addon.typing()),
            ViewId::Doc => self.doc_view.as_ref().is_some_and(|v| v.typing.is_some()),
            ViewId::Addon(a) => crate::addon::view_typing(self, a),
        }
    }

    /// Space checks the row in the lists with checkboxes; elsewhere it is
    /// the leader.
    fn view_takes_space(&self, v: ViewId) -> bool {
        match v {
            ViewId::Sources => true,
            ViewId::Wave => self.wave.as_ref().is_some_and(|w| w.addon.hints().is_some()),
            _ => false,
        }
    }

    /// Its key list: the name its drawing puts it under in `hints`.
    pub(crate) fn view_hints(&self, v: ViewId) -> &'static str {
        match v {
            ViewId::Sources => "sources",
            ViewId::Git => "git",
            ViewId::Board => "board",
            ViewId::Diagram => "diagram",
            ViewId::States => "states",
            ViewId::Wave => self.wave.as_ref().and_then(|w| w.addon.hints()).unwrap_or("waveform"),
            ViewId::Doc => "docs",
            ViewId::Addon(a) => a.hints(),
        }
    }

    /// Its page in the book (`F1`).
    pub(crate) fn view_page(&self, v: ViewId) -> &'static str {
        match v {
            ViewId::Sources => "projects/projects.md",
            ViewId::Git => "projects/git.md",
            ViewId::Board => "board/setup.md",
            ViewId::Diagram => "projects/diagram.md",
            ViewId::States => "projects/states.md",
            ViewId::Wave => "projects/waveform.md",
            ViewId::Doc => "getting-started/basics.md",
            ViewId::Addon(a) => crate::addon::view_page(self, a),
        }
    }

    /// A key for the view on top. False: there is none, or the key is the
    /// command line's (`:`) or the leader's (Space), which work over it.
    pub(crate) fn view_key(&mut self, k: KeyEvent) -> bool {
        let Some(v) = self.top_view() else { return false };
        if self.mode != Mode::Normal || self.leader.is_some() || self.picker.is_some() {
            return false;
        }
        if !self.view_takes_all(v) {
            let plain = !k.modifiers.intersects(KeyModifiers::CONTROL | KeyModifiers::ALT);
            match k.code {
                KeyCode::Char('?') if plain => {
                    let hints = self.view_hints(v);
                    self.show_keys(hints);
                    return true;
                }
                KeyCode::Char(':') if plain => return false,
                KeyCode::Char(' ') if plain && !self.view_takes_space(v) => return false,
                // a letter with Ctrl is not the letter
                KeyCode::Char(c) if !plain && !self.view_ctrl_key(v, c, k.modifiers) => return true,
                _ => {}
            }
        }
        self.view_busy = Some(v);
        match v {
            ViewId::Sources => self.sources_key(k),
            ViewId::Git => self.git_key(k),
            ViewId::Board => self.board_view_key(k),
            ViewId::Diagram => self.diagram_key(k),
            ViewId::States => self.states_key(k),
            ViewId::Wave => self.wave_key(k),
            ViewId::Doc => self.doc_key(k),
            ViewId::Addon(a) => crate::addon::view_key(self, a, k),
        }
        self.view_busy = None;
        self.sync_views();
        true
    }

    /// Ctrl-`c` is a key of the view: a row, half pages and pages in all of
    /// them.
    fn view_ctrl_key(&self, v: ViewId, c: char, m: KeyModifiers) -> bool {
        let own = match v {
            ViewId::Wave => "hl",
            ViewId::Diagram => "hl",
            ViewId::Addon(a) => a.ctrl_keys(),
            _ => "",
        };
        !m.contains(KeyModifiers::ALT) && ("jkdufb".contains(c) || own.contains(c))
    }

    // ------------------------------------------------------ typed lines

    /// The line being typed, wherever it is.
    pub(crate) fn typed_line(&self) -> Option<LineAt> {
        if self.mode == Mode::Command {
            return Some(LineAt::Command);
        }
        if self.mode == Mode::Search {
            return Some(LineAt::Search);
        }
        if self.picker.is_some() {
            return Some(LineAt::Picker);
        }
        if let Some(v) = self.top_view() {
            return self.view_takes_all(v).then_some(LineAt::View(v));
        }
        (self.explorer.prompt.is_some()).then_some(LineAt::Explorer)
    }

    /// Text pasted while a line is typed, a view or a picker is on screen:
    /// into its line. False: the editor has the paste.
    pub(crate) fn paste_in_line(&mut self, s: &str) -> bool {
        let Some(at) = self.typed_line() else {
            // a view without a line to type into: not for the hidden document
            if self.top_view().is_some() || self.show_help || self.keys_popup.is_some() || self.ask.is_some() {
                self.info("nothing to paste into here");
                return true;
            }
            return false;
        };
        let line = match at {
            LineAt::Command => Some(&mut self.cmdline),
            LineAt::Search => Some(&mut self.search),
            LineAt::Explorer => self.explorer.prompt.as_mut().filter(|p| p.kind != super::explorer::PromptKind::Delete).map(|p| &mut p.text),
            LineAt::Picker => self.picker.as_mut().map(|p| &mut p.filter),
            LineAt::View(ViewId::Addon(a)) if crate::addon::view_paste(self, a, s) => return true,
            LineAt::View(v) => self.view_line(v),
        };
        let Some(line) = line else { return true };
        // a command is one line: the others would run into it
        line.paste(if at == LineAt::Command { s.trim_start().lines().next().unwrap_or("") } else { s });
        match at {
            LineAt::Search => self.incsearch(),
            LineAt::Picker => {
                if let Some(p) = self.picker.as_mut() {
                    p.sel = 0;
                }
            }
            LineAt::View(ViewId::Addon(a)) => crate::addon::view_typed(self, a),
            LineAt::View(ViewId::Sources) => {
                if let Some(v) = self.sources.as_mut() {
                    v.sel = 0;
                }
            }
            _ => {}
        }
        true
    }

    /// Ctrl-v: the clipboard's text, as if the terminal had pasted it.
    pub(crate) fn paste_clipboard(&mut self) {
        match crate::clipboard::paste() {
            Some(t) => self.on_paste(&t),
            None => self.info("no clipboard reader (wl-paste, xclip, xsel): paste with the terminal (Ctrl-Shift-V)"),
        }
    }
}
