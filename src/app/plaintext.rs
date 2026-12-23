//! Plain text (`:text`): what a text editor does with lines that the block
//! editor does differently. Every row of a plain document is a raw row, a
//! line; the field-level vim keys (vimtext.rs) work inside a line, and these
//! work across lines.
//!
//! - insert: Enter splits the line (its indent kept), Backspace at the start
//!   joins it to the previous one, Delete at the end joins the next, Tab
//!   goes to the next even column with spaces, Shift-Tab unindents
//! - normal: `J` joins the next line, `>>` `<<` indent by two spaces, `o` `O`
//!   open a line with the same indent, `d` `y` `c` with `j` `k` `G` `gg`
//!   take whole lines (counts work)

use super::files::doc_of;
use super::{ide, App, Mode};
use crate::doc::{Node, NodeKind};
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

const INDENT: &str = "  ";

fn indent_of(s: &str) -> String {
    s.chars().take_while(|c| *c == ' ' || *c == '\t').collect()
}

fn byte_at(s: &str, ch: usize) -> usize {
    s.char_indices().nth(ch).map(|(b, _)| b).unwrap_or(s.len())
}

impl App {
    /// `:text` (`␣cB`): this buffer as plain text, a vim editor on its lines
    /// written exactly as they are (for a quick edit blocks do not cover);
    /// again (or `:blocks`): its blocks back, imported from the text.
    pub(crate) fn toggle_plain(&mut self) {
        let lang = self.doc.lang;
        if lang == crate::lang::Lang::Text {
            self.info("a text file: plain text already (no blocks)");
            return;
        }
        if self.mode == Mode::Insert {
            self.leave_field();
            self.stop_insert();
        }
        self.mode = Mode::Normal;
        self.checkpoint();
        if !self.doc.plain {
            // the file as it is when nothing changed, else what the blocks give
            let line = self.rows.get(self.cur.row).and_then(|r| self.compiled.map.get(&self.doc.node(&r.path).id)).map(|m| m.header as usize).unwrap_or(0);
            let text = match self.file.as_ref().filter(|_| !self.dirty).and_then(|f| crate::vhdfile::read(f).ok()) {
                Some((s, _)) => s,
                None => self.compiled.text.clone(),
            };
            // the cursor's line in that text (the blocks may write it elsewhere)
            let line = ide::map_line(&self.compiled.text, line, 0, &text);
            self.doc = doc_of(&text, lang, true).0;
            self.lossy = false;
            self.refresh();
            self.cur.row = line.min(self.rows.len().saturating_sub(1));
            self.cur.field = 0;
            self.cur.ch = 0;
            self.textmode = true;
            self.info("plain text: vim on the lines as they are, written as they are · ␣cB: block mode again");
        } else {
            let line = self.cur.row;
            let col = self.cur.ch;
            let text = self.compiled.text.clone();
            // imported as when the file is opened, and the same check
            let (doc, why) = doc_of(&text, lang, false);
            self.doc = doc;
            self.lossy = why.is_some();
            self.refresh();
            // that line where the blocks write it, then the row that writes it
            let line = ide::map_line(&text, line, col, &self.compiled.text);
            let target = (0..=line.min(self.compiled.owner.len().saturating_sub(1)))
                .rev()
                .filter_map(|l| self.compiled.owner.get(l))
                .find_map(|(id, kind, _)| self.rows.iter().position(|r| self.doc.node(&r.path).id == *id && r.kind == *kind));
            self.cur.row = target.unwrap_or(0);
            self.cur.field = 0;
            self.cur.ch = 0;
            self.textmode = false;
            match why {
                None => self.info("block mode again (from the text) · ␣cB: plain text"),
                Some(why) => self.error(format!("block mode again, but saving would change the text ({why}): not autosaved, check before :w (␣cB: plain text)")),
            }
        }
        self.clamp();
    }

    fn line(&self, i: usize) -> String {
        match self.doc.root.get(i).map(|n| &n.kind) {
            Some(NodeKind::Raw(s)) => s.clone(),
            _ => String::new(),
        }
    }

    fn set_line(&mut self, i: usize, s: String) {
        if let Some(n) = self.doc.root.get_mut(i) {
            n.kind = NodeKind::Raw(s);
        }
    }

    /// Lines a..=b as the row register (p puts them back), also in the clipboard.
    fn yank_lines(&mut self, a: usize, b: usize) {
        let b = b.min(self.doc.root.len().saturating_sub(1));
        self.register = self.doc.root[a..=b].to_vec();
        self.reg_is_text = false;
        let text: Vec<String> = (a..=b).map(|i| self.line(i)).collect();
        crate::clipboard::copy(&(text.join("\n") + "\n"));
    }

    fn delete_lines(&mut self, a: usize, b: usize) {
        let b = b.min(self.doc.root.len().saturating_sub(1));
        self.yank_lines(a, b);
        self.doc.root.drain(a..=b);
        if self.doc.root.is_empty() {
            self.doc.root.push(Node::raw(""));
        }
        self.changed();
        self.cur.row = a.min(self.doc.root.len() - 1);
        self.cur.ch = indent_of(&self.line(self.cur.row)).chars().count();
    }

    /// A key of normal mode in a plain document; true when handled.
    pub(crate) fn plain_key(&mut self, k: KeyEvent, n: usize) -> bool {
        if k.modifiers.intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) {
            return false;
        }
        let row = self.cur.row;
        let last = self.doc.root.len().saturating_sub(1);
        // an operator waiting for a motion over lines
        if matches!(self.op.as_str(), "d" | "y" | "c" | ">" | "<" | "dg" | "yg" | "cg") {
            let op = self.op.clone();
            let n = n * self.op_count.max(1);
            let range = match (op.as_str(), k.code) {
                (_, KeyCode::Char('j') | KeyCode::Down) if !op.ends_with('g') => Some((row, (row + n).min(last))),
                (_, KeyCode::Char('k') | KeyCode::Up) if !op.ends_with('g') => Some((row.saturating_sub(n), row)),
                (_, KeyCode::Char('G')) if !op.ends_with('g') => Some((row, last)),
                ("d" | "y" | "c", KeyCode::Char('g')) => {
                    self.op = format!("{op}g");
                    return true;
                }
                (_, KeyCode::Char('g')) if op.ends_with('g') => Some((0, row)),
                (">", KeyCode::Char('>')) | ("<", KeyCode::Char('<')) => Some((row, (row + n - 1).min(last))),
                _ => None,
            };
            let Some((a, b)) = range else {
                // not a line motion: the field-level operator has it
                if op.ends_with('g') {
                    self.op.clear();
                    return true;
                }
                return false;
            };
            self.op.clear();
            self.op_count = 1;
            // a yank changes nothing
            if !op.starts_with('y') {
                self.checkpoint();
            }
            match &op[..1] {
                "d" => self.delete_lines(a, b),
                "y" => {
                    self.yank_lines(a, b);
                    self.cur.row = a;
                    self.info(format!("{} lines yanked", b - a + 1));
                }
                "c" => {
                    let ind = indent_of(&self.line(a));
                    self.yank_lines(a, b);
                    self.doc.root.drain(a + 1..=b);
                    self.set_line(a, ind.clone());
                    self.changed();
                    self.cur.row = a;
                    self.cur.ch = ind.chars().count();
                    self.mode = Mode::Insert;
                    self.insert_changed = true;
                }
                ">" | "<" => {
                    for i in a..=b {
                        let l = self.line(i);
                        let new = if op == ">" {
                            if l.trim().is_empty() { l } else { format!("{INDENT}{l}") }
                        } else {
                            let strip = l.chars().take(INDENT.len()).take_while(|c| *c == ' ').count();
                            l.chars().skip(strip).collect()
                        };
                        self.set_line(i, new);
                    }
                    self.changed();
                    self.cur.row = a;
                    self.cur.ch = indent_of(&self.line(a)).chars().count();
                }
                _ => {}
            }
            return true;
        }
        if !self.op.is_empty() {
            return false;
        }
        match k.code {
            KeyCode::Char('>' | '<') => {
                self.op = if k.code == KeyCode::Char('>') { ">".into() } else { "<".into() };
                self.op_count = n;
                true
            }
            // J: the next line joined to this one (n lines)
            KeyCode::Char('J') => {
                if row >= last {
                    return true;
                }
                self.checkpoint();
                for _ in 0..n.max(1) {
                    if self.cur.row >= self.doc.root.len().saturating_sub(1) {
                        break;
                    }
                    let a = self.line(self.cur.row);
                    let b = self.line(self.cur.row + 1);
                    let at = a.trim_end().chars().count();
                    let joined = if b.trim().is_empty() { a.trim_end().to_string() } else if a.trim().is_empty() { b.trim_start().to_string() } else { format!("{} {}", a.trim_end(), b.trim_start()) };
                    self.set_line(self.cur.row, joined);
                    self.doc.root.remove(self.cur.row + 1);
                    self.cur.ch = at;
                }
                self.changed();
                true
            }
            // o / O: a line below / above with the same indent
            KeyCode::Char('o' | 'O') => {
                self.checkpoint();
                let ind = indent_of(&self.line(row));
                let at = if k.code == KeyCode::Char('o') { row + 1 } else { row };
                self.doc.root.insert(at, Node::raw(&ind));
                self.changed();
                self.cur.row = at;
                self.cur.field = 0;
                self.cur.ch = ind.chars().count();
                self.mode = Mode::Insert;
                self.insert_changed = true;
                true
            }
            _ => false,
        }
    }

    /// A key of insert mode in a plain document; true when handled.
    pub(crate) fn plain_insert_key(&mut self, k: KeyEvent) -> bool {
        if self.popup.is_some() || k.modifiers.intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) {
            return false;
        }
        let row = self.cur.row;
        let line = self.line(row);
        let ch = self.cur.ch.min(line.chars().count());
        match k.code {
            // split the line at the cursor, the indent kept
            KeyCode::Enter => {
                let b = byte_at(&line, ch);
                let (left, right) = line.split_at(b);
                let ind = indent_of(&line);
                let ind = if ind.len() > left.len() { indent_of(left) } else { ind };
                let new = format!("{ind}{}", right.trim_start());
                self.set_line(row, left.to_string());
                self.doc.root.insert(row + 1, Node::raw(&new));
                self.changed();
                self.insert_changed = true;
                self.cur.row = row + 1;
                self.cur.field = 0;
                self.cur.ch = ind.chars().count();
                true
            }
            // spaces up to the next even column
            KeyCode::Tab => {
                let n = 2 - ch % 2;
                let b = byte_at(&line, ch);
                self.set_line(row, format!("{}{}{}", &line[..b], " ".repeat(n), &line[b..]));
                self.changed();
                self.insert_changed = true;
                self.cur.ch = ch + n;
                true
            }
            // the line two columns to the left, as far as it is indented
            KeyCode::BackTab => {
                let n = line.chars().take(2).take_while(|c| *c == ' ').count();
                if n > 0 {
                    self.set_line(row, line[n..].to_string());
                    self.changed();
                    self.insert_changed = true;
                    self.cur.ch = ch.saturating_sub(n);
                }
                true
            }
            // at the start: joined to the line before
            KeyCode::Backspace if ch == 0 && row > 0 => {
                let prev = self.line(row - 1);
                let at = prev.chars().count();
                self.set_line(row - 1, format!("{prev}{line}"));
                self.doc.root.remove(row);
                self.changed();
                self.insert_changed = true;
                self.cur.row = row - 1;
                self.cur.ch = at;
                true
            }
            // at the end: the next line joined to this one
            KeyCode::Delete if ch >= line.chars().count() && row + 1 < self.doc.root.len() => {
                let next = self.line(row + 1);
                self.set_line(row, format!("{line}{next}"));
                self.doc.root.remove(row + 1);
                self.changed();
                self.insert_changed = true;
                true
            }
            _ => false,
        }
    }
}
