//! `:doc [topic]`, `␣H`, `F1`: the book (docs/src) inside blox, the pages
//! of this build (docs.rs).
//!
//! j k ^d ^u ^f ^b g G scroll · / n N search · Tab Shift-Tab a link · Enter follow
//! it · Backspace b back · [ ] the previous / next page · t topics · q close

use super::picker::{PickAct, PickItem};
use super::nav::list_key;
use super::line::{LineEdit, LineKey};
use super::views::ViewId;
use super::App;
use crate::docs::{self, Rendered};
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

pub struct DocView {
    pub page: usize,
    pub scroll: usize,
    /// the width it was rendered for
    pub width: usize,
    pub rendered: Rendered,
    /// the selected link (Tab), an index into `rendered.links`
    pub link: Option<usize>,
    /// (page, scroll) to go back to
    history: Vec<(usize, usize)>,
    /// a search being typed
    pub typing: Option<LineEdit>,
    pub find: String,
    /// the rows on screen (set when drawn)
    pub rows: usize,
    /// an anchor to scroll to once rendered
    pending_anchor: Option<String>,
    /// a place to go back to once rendered
    pending_scroll: Option<usize>,
}

impl DocView {
    fn new(page: usize, anchor: Option<String>) -> Self {
        DocView { page, scroll: 0, width: 0, rendered: Rendered::default(), link: None, history: Vec::new(), typing: None, find: String::new(), rows: 20, pending_anchor: anchor, pending_scroll: None }
    }

    pub fn path(&self) -> &'static str {
        docs::pages()[self.page].0
    }

    /// Render for this width (when it changed), then go to a pending anchor.
    pub fn layout(&mut self, width: usize) {
        if width != self.width {
            // keep the place: the same fraction of the page
            let frac = if self.rendered.lines.is_empty() { 0.0 } else { self.scroll as f64 / self.rendered.lines.len() as f64 };
            self.rendered = docs::render(docs::pages()[self.page].3, width);
            self.width = width;
            self.scroll = (frac * self.rendered.lines.len() as f64) as usize;
        }
        if let Some(s) = self.pending_scroll.take() {
            self.scroll = s;
        }
        if let Some(a) = self.pending_anchor.take() {
            if let Some((_, line)) = self.rendered.anchors.iter().find(|(x, _)| *x == a) {
                self.scroll = *line;
            }
        }
        self.clamp();
    }

    fn clamp(&mut self) {
        if self.rendered.lines.is_empty() {
            return;
        }
        let max = self.rendered.lines.len().saturating_sub(self.rows.max(1) / 2);
        self.scroll = self.scroll.min(max);
    }

    fn go(&mut self, page: usize, anchor: Option<String>) {
        if page != self.page || anchor.is_some() {
            self.history.push((self.page, self.scroll));
        }
        if page != self.page {
            self.page = page;
            self.width = 0;
            self.rendered = Rendered::default();
            self.scroll = 0;
            self.link = None;
        }
        self.pending_anchor = anchor.filter(|a| !a.is_empty());
    }

    /// The next line (from `from`, forwards or back) with the search.
    fn find_line(&self, from: usize, back: bool) -> Option<usize> {
        let w = self.find.to_lowercase();
        if w.is_empty() {
            return None;
        }
        let n = self.rendered.lines.len();
        let has = |i: usize| docs::plain(&self.rendered.lines[i]).to_lowercase().contains(&w);
        if back {
            (0..from.min(n)).rev().find(|&i| has(i))
        } else {
            (from.min(n)..n).find(|&i| has(i))
        }
    }
}

impl App {
    /// `:doc [topic]`: a page by a word of its title or path, else the pages
    /// that have the word; nothing: the start (`t` lists the pages).
    pub(crate) fn doc_command(&mut self, arg: Option<&str>) {
        let Some(a) = arg.map(str::trim).filter(|a| !a.is_empty()) else {
            return self.open_doc_page(0, None);
        };
        // a path as links give them (`board/setup.md#anchor`)
        let (file, frag) = a.split_once('#').unwrap_or((a, ""));
        if let Some(i) = docs::index_of(file).or_else(|| docs::find(file)) {
            return self.open_doc_page(i, Some(frag.to_string()));
        }
        let hits = docs::search(a);
        if hits.is_empty() {
            self.error(format!("no page about {a:?} (:doc, then t lists them)"));
            return;
        }
        let items = hits
            .into_iter()
            .map(|(i, line)| {
                let p = docs::pages()[i];
                PickItem { label: p.1.to_string(), detail: format!("{} · {line}", p.2), tag: Some("DOC"), act: PickAct::Cmd(format!("doc {}", p.0)) }
            })
            .collect();
        self.open_picker(&format!("pages with {a:?}"), items);
    }

    pub(crate) fn open_doc_page(&mut self, page: usize, anchor: Option<String>) {
        match self.doc_view.as_mut() {
            Some(v) => v.go(page, anchor),
            None => self.doc_view = Some(DocView::new(page, anchor.filter(|a| !a.is_empty()))),
        }
        self.raise_view(ViewId::Doc);
    }

    /// `F1`, or `d` in a view's key list: the page of what is on screen.
    pub(crate) fn doc_here(&mut self) {
        let page = match self.top_view() {
            Some(v) => self.view_page(v),
            None if self.log.focused => "projects/log.md",
            None if self.explorer.focused => "getting-started/basics.md",
            None => "editing/normal-mode.md",
        };
        self.doc_view_for(page);
    }

    fn doc_view_for(&mut self, path: &str) {
        let i = docs::index_of(path).unwrap_or(0);
        self.open_doc_page(i, None);
    }

    pub(crate) fn doc_key(&mut self, k: KeyEvent) {
        let Some(v) = self.doc_view.as_mut() else { return };
        let ctrl = k.modifiers.contains(KeyModifiers::CONTROL);
        if let Some(t) = v.typing.as_mut() {
            match t.key(k) {
                LineKey::Esc | LineKey::Empty => v.typing = None,
                LineKey::Enter => {
                    v.find = v.typing.take().unwrap_or_default().take();
                    match v.find_line(v.scroll, false) {
                        Some(i) => v.scroll = i,
                        None => {
                            let f = v.find.clone();
                            self.info(format!("{f:?} is not on this page (:doc {f} looks in every page)"));
                        }
                    }
                }
                _ => {}
            }
            return;
        }
        // the page moves like a list: its first line on screen is the row
        if let Some(to) = list_key(k, v.scroll, v.rendered.lines.len().saturating_sub(v.rows) + 1, v.rows) {
            v.scroll = to;
            return;
        }
        match k.code {
            KeyCode::Char('q') | KeyCode::Esc => self.close_view(ViewId::Doc),
            _ if ctrl => {}
            KeyCode::Char('/') => v.typing = Some(LineEdit::default()),
            KeyCode::Char('n') => {
                if let Some(i) = v.find_line(v.scroll + 1, false) {
                    v.scroll = i;
                }
            }
            KeyCode::Char('N') => {
                if let Some(i) = v.find_line(v.scroll, true) {
                    v.scroll = i;
                }
            }
            KeyCode::Tab | KeyCode::BackTab => {
                let n = v.rendered.links.len();
                if n == 0 {
                    return self.info("no links on this page");
                }
                // from the selection, else from the top of the screen
                let next = match (v.link, k.code == KeyCode::BackTab) {
                    (Some(l), false) => (l + 1) % n,
                    (Some(l), true) => (l + n - 1) % n,
                    (None, false) => v.rendered.links.iter().position(|x| x.1 >= v.scroll).unwrap_or(0),
                    (None, true) => v.rendered.links.iter().rposition(|x| x.1 < v.scroll + v.rows).unwrap_or(n - 1),
                };
                v.link = Some(next);
                let line = v.rendered.links[next].1;
                if line < v.scroll || line >= v.scroll + v.rows {
                    v.scroll = line.saturating_sub(v.rows / 3);
                }
            }
            KeyCode::Enter => {
                let Some(l) = v.link else {
                    return self.info("Tab selects a link, Enter follows it");
                };
                let target = v.rendered.links[l].0.clone();
                if target.starts_with("http") {
                    let how = crate::clipboard::copy(&target);
                    return self.info(format!("{target} (copied: {how})"));
                }
                match docs::resolve(v.path(), &target) {
                    Some((page, frag)) => v.go(page, Some(frag)),
                    None => self.error(format!("{target}: not a page of the book")),
                }
            }
            KeyCode::Backspace | KeyCode::Char('b') | KeyCode::Char('h') => {
                if let Some((page, scroll)) = v.history.pop() {
                    if page != v.page {
                        v.page = page;
                        v.width = 0;
                        v.rendered = Rendered::default();
                    }
                    v.link = None;
                    // after the layout of the next draw
                    v.pending_scroll = Some(scroll);
                }
            }
            KeyCode::Char(']') | KeyCode::Char('L') => {
                let n = docs::pages().len();
                let p = (v.page + 1) % n;
                v.go(p, None);
            }
            KeyCode::Char('[') | KeyCode::Char('H') => {
                let n = docs::pages().len();
                let p = (v.page + n - 1) % n;
                v.go(p, None);
            }
            KeyCode::Char('t') | KeyCode::Char('o') => {
                let cur = v.page;
                let items = docs::pages()
                    .iter()
                    .enumerate()
                    .map(|(i, p)| PickItem { label: format!("{}{}", if i == cur { "▸ " } else { "" }, p.1), detail: format!("{} · {}", p.2, p.0), tag: Some("DOC"), act: PickAct::Cmd(format!("doc {}", p.0)) })
                    .collect();
                self.open_picker("the book: pages", items);
            }
            _ => {}
        }
        if let Some(v) = self.doc_view.as_mut() {
            v.clamp();
        }
    }
}
