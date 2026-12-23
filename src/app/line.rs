//! A line being typed. The command line, `/`, the filter of a picker, a
//! commit message, a register's value, a file's new name: all of them are a
//! [`LineEdit`], so the same keys work in every one and a paste goes in at
//! the cursor.

use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

/// What a key did to the line. What it means is up to whoever asked for it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum LineKey {
    Enter,
    Esc,
    /// the text is another one
    Changed,
    /// only the cursor moved
    Moved,
    /// Backspace with no text left (vim leaves the command line on it)
    Empty,
    /// not a key of a line (Tab, ↑, Ctrl-n …)
    Other,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LineEdit {
    text: String,
    /// the cursor, a byte offset on a char's boundary
    at: usize,
}

impl LineEdit {
    /// `text`, the cursor at its end.
    pub fn new(text: impl Into<String>) -> LineEdit {
        let text = text.into();
        LineEdit { at: text.len(), text }
    }

    /// The text up to the cursor (its width is where the cursor is drawn).
    pub fn before(&self) -> &str {
        &self.text[..self.at]
    }

    pub fn clear(&mut self) {
        *self = LineEdit::default();
    }

    /// The text, taken out: the line is empty after it.
    pub fn take(&mut self) -> String {
        self.at = 0;
        std::mem::take(&mut self.text)
    }

    pub fn insert(&mut self, s: &str) {
        self.text.insert_str(self.at, s);
        self.at += s.len();
    }

    /// Pasted text: one line of it (line breaks and tabs become spaces).
    pub fn paste(&mut self, s: &str) {
        let one: Vec<&str> = s.split(['\n', '\r']).map(|l| l.trim_end()).filter(|l| !l.is_empty()).collect();
        let one: String = one.join(" ").chars().map(|c| if c == '\t' { ' ' } else { c }).filter(|c| !c.is_control()).collect();
        self.insert(&one);
    }

    fn left(&self) -> usize {
        self.before().char_indices().next_back().map(|(i, _)| i).unwrap_or(0)
    }

    fn right(&self) -> usize {
        self.text[self.at..].chars().next().map(|c| self.at + c.len_utf8()).unwrap_or(self.at)
    }

    /// The start of the word before the cursor (the spaces after it too).
    fn word_left(&self) -> usize {
        let b = self.before().trim_end_matches(' ');
        b.rfind(' ').map(|i| i + 1).unwrap_or(0)
    }

    fn word_right(&self) -> usize {
        let rest = &self.text[self.at..];
        let word = rest.trim_start_matches(' ');
        self.at + (rest.len() - word.len()) + word.find(' ').unwrap_or(word.len())
    }

    fn cut(&mut self, from: usize, to: usize) -> LineKey {
        if from == to {
            return LineKey::Moved;
        }
        self.text.replace_range(from..to, "");
        self.at = from;
        LineKey::Changed
    }

    fn go(&mut self, at: usize) -> LineKey {
        self.at = at;
        LineKey::Moved
    }

    pub fn key(&mut self, k: KeyEvent) -> LineKey {
        let ctrl = k.modifiers.contains(KeyModifiers::CONTROL);
        let alt = k.modifiers.contains(KeyModifiers::ALT);
        match k.code {
            KeyCode::Enter => LineKey::Enter,
            KeyCode::Esc => LineKey::Esc,
            KeyCode::Backspace if self.text.is_empty() => LineKey::Empty,
            KeyCode::Backspace if ctrl || alt => self.cut(self.word_left(), self.at),
            KeyCode::Backspace => self.cut(self.left(), self.at),
            KeyCode::Delete => self.cut(self.at, self.right()),
            KeyCode::Left if ctrl => self.go(self.word_left()),
            KeyCode::Right if ctrl => self.go(self.word_right()),
            KeyCode::Left => self.go(self.left()),
            KeyCode::Right => self.go(self.right()),
            KeyCode::Home => self.go(0),
            KeyCode::End => self.go(self.text.len()),
            KeyCode::Char(c) if ctrl => match c {
                'a' => self.go(0),
                'e' => self.go(self.text.len()),
                'b' => self.go(self.left()),
                'f' => self.go(self.right()),
                // some terminals send Ctrl-h for Backspace
                'h' if self.text.is_empty() => LineKey::Empty,
                'h' => self.cut(self.left(), self.at),
                'u' => self.cut(0, self.at),
                'w' => self.cut(self.word_left(), self.at),
                _ => LineKey::Other,
            },
            KeyCode::Char(c) if !alt => {
                self.insert(c.encode_utf8(&mut [0; 4]));
                LineKey::Changed
            }
            _ => LineKey::Other,
        }
    }
}

impl std::ops::Deref for LineEdit {
    type Target = str;
    fn deref(&self) -> &str {
        &self.text
    }
}

impl std::fmt::Display for LineEdit {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str(&self.text)
    }
}

impl From<&str> for LineEdit {
    fn from(s: &str) -> LineEdit {
        LineEdit::new(s)
    }
}

impl From<String> for LineEdit {
    fn from(s: String) -> LineEdit {
        LineEdit::new(s)
    }
}

impl PartialEq<&str> for LineEdit {
    fn eq(&self, s: &&str) -> bool {
        self.text == *s
    }
}

#[cfg(test)]
mod t {
    use super::*;

    fn keys(l: &mut LineEdit, codes: &[(KeyCode, KeyModifiers)]) -> LineKey {
        codes.iter().map(|&(c, m)| l.key(KeyEvent::new(c, m))).last().unwrap()
    }

    #[test]
    fn a_line_is_edited_at_its_cursor() {
        const N: KeyModifiers = KeyModifiers::NONE;
        const C: KeyModifiers = KeyModifiers::CONTROL;
        let mut l = LineEdit::new("naïve été");
        assert_eq!(keys(&mut l, &[(KeyCode::Left, N), (KeyCode::Left, N), (KeyCode::Backspace, N)]), LineKey::Changed);
        assert_eq!(l, "naïve té");
        assert_eq!(l.before(), "naïve ");
        l.insert("ü");
        assert_eq!(keys(&mut l, &[(KeyCode::Delete, N)]), LineKey::Changed);
        assert_eq!(l, "naïve üé");
        assert_eq!(keys(&mut l, &[(KeyCode::Char('w'), C)]), LineKey::Changed);
        assert_eq!(l, "naïve é");
        assert_eq!(keys(&mut l, &[(KeyCode::Left, C)]), LineKey::Moved);
        assert_eq!(l.before(), "");
        assert_eq!(keys(&mut l, &[(KeyCode::Right, C)]), LineKey::Moved);
        assert_eq!(l.before(), "naïve");
        // a letter with Ctrl or Alt held is not typed
        assert_eq!(keys(&mut l, &[(KeyCode::Char('x'), C)]), LineKey::Other);
        assert_eq!(keys(&mut l, &[(KeyCode::Char('x'), KeyModifiers::ALT)]), LineKey::Other);
        assert_eq!(keys(&mut l, &[(KeyCode::Char('u'), C)]), LineKey::Changed);
        assert_eq!(l, " é");
        assert_eq!(keys(&mut l, &[(KeyCode::Backspace, N)]), LineKey::Moved, "at the start: nothing to delete, still text");
        l.clear();
        assert_eq!(keys(&mut l, &[(KeyCode::Backspace, N)]), LineKey::Empty);
    }

    #[test]
    fn a_paste_is_one_line() {
        let mut l = LineEdit::new("ab");
        l.key(KeyEvent::new(KeyCode::Left, KeyModifiers::NONE));
        l.paste("one\r\n\r\n\ttwo\x1b\n");
        assert_eq!(l, "aone  twob");
        assert_eq!(l.before(), "aone  two");
    }
}
