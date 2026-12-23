//! Vim editing *inside* fields: a character cursor in normal mode, motions,
//! operators with motions / text objects, charwise visual mode and a
//! charwise register. A row's fields play the role of a line: `h` / `l`
//! cross from one field to the next, `w` / `b` / `e` continue to the next
//! row, operators work within the field under the cursor.

use super::{App, Mode};
use crate::doc::{NodeKind, RowKind};
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

/// 0 blank, 1 word, 2 punctuation (vim's `iskeyword` classes).
fn class(c: char) -> u8 {
    if c.is_whitespace() {
        0
    } else if c.is_alphanumeric() || c == '_' {
        1
    } else {
        2
    }
}

/// `w`: start of the next word after `i`.
fn next_word(s: &[char], i: usize) -> Option<usize> {
    let mut j = i;
    if j < s.len() {
        let c = class(s[j]);
        while j < s.len() && class(s[j]) == c && c != 0 {
            j += 1;
        }
    }
    while j < s.len() && class(s[j]) == 0 {
        j += 1;
    }
    (j < s.len()).then_some(j)
}

/// `e`: end of the word at / after `i + 1`.
fn word_end(s: &[char], i: usize) -> Option<usize> {
    let mut j = i + 1;
    while j < s.len() && class(s[j]) == 0 {
        j += 1;
    }
    if j >= s.len() {
        return None;
    }
    let c = class(s[j]);
    while j + 1 < s.len() && class(s[j + 1]) == c {
        j += 1;
    }
    Some(j)
}

/// `b`: start of the word before `i`.
fn prev_word(s: &[char], i: usize) -> Option<usize> {
    if i == 0 {
        return None;
    }
    let mut j = i - 1;
    while j > 0 && class(s[j]) == 0 {
        j -= 1;
    }
    if class(s[j]) == 0 {
        return None;
    }
    let c = class(s[j]);
    while j > 0 && class(s[j - 1]) == c {
        j -= 1;
    }
    Some(j)
}

/// End of the word starting at 0.
fn first_word_end(s: &[char]) -> usize {
    if s.is_empty() || class(s[0]) == 0 {
        return word_end(s, 0).unwrap_or(0);
    }
    let mut j = 0;
    while j + 1 < s.len() && class(s[j + 1]) == class(s[0]) {
        j += 1;
    }
    j
}

/// `iw` / `aw` bounds (end exclusive).
fn word_object(s: &[char], i: usize, around: bool) -> Option<(usize, usize)> {
    if s.is_empty() {
        return None;
    }
    let i = i.min(s.len() - 1);
    let c = class(s[i]);
    let (mut a, mut b) = (i, i + 1);
    while a > 0 && class(s[a - 1]) == c {
        a -= 1;
    }
    while b < s.len() && class(s[b]) == c {
        b += 1;
    }
    if around {
        let b0 = b;
        while b < s.len() && class(s[b]) == 0 {
            b += 1;
        }
        if b == b0 {
            while a > 0 && class(s[a - 1]) == 0 {
                a -= 1;
            }
        }
    }
    Some((a, b))
}

/// `i(` / `a(` / `i"` ... bounds around `i` (end exclusive).
fn pair_object(s: &[char], i: usize, open: char, close: char, around: bool) -> Option<(usize, usize)> {
    if s.is_empty() {
        return None;
    }
    let (a, b) = if open == close {
        let a = (0..=i.min(s.len().saturating_sub(1))).rev().find(|&k| s[k] == open)?;
        let b = (a + 1..s.len()).find(|&k| s[k] == close)?;
        (a, b)
    } else {
        let mut depth = 0;
        let mut a = None;
        for k in (0..=i.min(s.len().saturating_sub(1))).rev() {
            if s[k] == close && k != i {
                depth += 1;
            } else if s[k] == open {
                if depth == 0 {
                    a = Some(k);
                    break;
                }
                depth -= 1;
            }
        }
        let a = a?;
        let mut depth = 0;
        let b = (a + 1..s.len()).find(|&k| {
            if s[k] == open {
                depth += 1;
            } else if s[k] == close {
                if depth == 0 {
                    return true;
                }
                depth -= 1;
            }
            false
        })?;
        (a, b)
    };
    Some(if around { (a, b + 1) } else { (a + 1, b) })
}

impl App {
    fn ftext(&self) -> Vec<char> {
        self.field_text(self.cur.row, self.cur.field).unwrap_or("").chars().collect()
    }

    fn set_ftext(&mut self, s: &[char]) {
        let text: String = s.iter().collect();
        if let Some(f) = self.field_mut() {
            *f = text;
        }
        self.changed();
    }

    fn has_field(&self) -> bool {
        self.nfields(self.cur.row) > 0
    }

    /// Put text in the charwise register (and the clipboard).
    pub(super) fn yank_text(&mut self, text: String) {
        if text.is_empty() {
            return;
        }
        crate::clipboard::copy(&text);
        self.text_reg = Some(text);
        self.reg_is_text = true;
    }

    // ------------------------------------------------------------- motions

    fn motion_l(&mut self) {
        let len = self.ftext().len();
        if self.cur.ch + 1 < len {
            self.cur.ch += 1;
        } else if self.cur.field + 1 < self.nfields(self.cur.row) {
            self.cur.field += 1;
            self.cur.ch = 0;
        }
    }

    fn motion_h(&mut self) {
        if self.cur.ch > 0 {
            self.cur.ch -= 1;
        } else if self.cur.field > 0 {
            self.cur.field -= 1;
            self.cur.ch = self.ftext().len().saturating_sub(1);
        }
    }

    fn motion_w(&mut self) {
        let s = self.ftext();
        match next_word(&s, self.cur.ch) {
            Some(j) => self.cur.ch = j,
            None => {
                if self.next_field(true) {
                    let s = self.ftext();
                    self.cur.ch = s.iter().position(|c| !c.is_whitespace()).unwrap_or(0);
                }
            }
        }
    }

    fn motion_e(&mut self) {
        let s = self.ftext();
        match word_end(&s, self.cur.ch) {
            Some(j) => self.cur.ch = j,
            None => {
                if self.next_field(true) {
                    let s = self.ftext();
                    self.cur.ch = first_word_end(&s);
                }
            }
        }
    }

    fn motion_b(&mut self) {
        let s = self.ftext();
        match prev_word(&s, self.cur.ch) {
            Some(j) => self.cur.ch = j,
            None => {
                if self.prev_field(true) {
                    let s = self.ftext();
                    self.cur.ch = prev_word(&s, s.len()).unwrap_or(0);
                }
            }
        }
    }

    /// `f` / `t` / `F` / `T`: like vim on a line, the row's fields count
    /// as one line (the search continues into the next / previous fields).
    fn find_char(&mut self, kind: char, c: char) -> bool {
        let nf = self.nfields(self.cur.row);
        let text = |app: &App, f: usize| -> Vec<char> { app.field_text(app.cur.row, f).unwrap_or("").chars().collect() };
        let fwd = matches!(kind, 'f' | 't');
        let till = matches!(kind, 't' | 'T');
        let (f0, i0) = (self.cur.field, self.cur.ch);
        let fields: Vec<usize> = if fwd { (f0..nf).collect() } else { (0..=f0).rev().collect() };
        for f in fields {
            let s = text(self, f);
            let hit = if fwd {
                let from = if f == f0 { i0 + 1 + till as usize } else { 0 };
                (from..s.len()).find(|&k| s[k] == c).map(|k| if till { k - 1 } else { k })
            } else {
                let to = if f == f0 { i0.saturating_sub(till as usize) } else { s.len() };
                (0..to).rev().find(|&k| s[k] == c).map(|k| if till { k + 1 } else { k })
            };
            if let Some(h) = hit {
                // `t` right at a field start: stay in the field before
                if till && f != f0 && ((fwd && h + 1 == 0) || (!fwd && h >= s.len())) {
                    return false;
                }
                self.cur.field = f;
                self.cur.ch = h;
                self.last_find = Some((kind, c));
                return true;
            }
        }
        false
    }

    /// A motion key in normal / visual mode. Returns true if it was one.
    fn motion(&mut self, k: KeyEvent, n: usize) -> bool {
        match k.code {
            KeyCode::Char('h') | KeyCode::Left => (0..n).for_each(|_| self.motion_h()),
            KeyCode::Char('l') | KeyCode::Right => (0..n).for_each(|_| self.motion_l()),
            KeyCode::Char('w' | 'W') => (0..n).for_each(|_| self.motion_w()),
            KeyCode::Char('e' | 'E') => (0..n).for_each(|_| self.motion_e()),
            KeyCode::Char('b' | 'B') => (0..n).for_each(|_| self.motion_b()),
            KeyCode::Char('0') | KeyCode::Home => {
                self.cur.field = 0;
                self.cur.ch = 0;
            }
            KeyCode::Char('^') => {
                self.cur.field = 0;
                self.cur.ch = self.ftext().iter().position(|c| !c.is_whitespace()).unwrap_or(0);
            }
            KeyCode::Char('$') | KeyCode::End => {
                self.cur.field = self.nfields(self.cur.row).saturating_sub(1);
                self.cur.ch = self.ftext().len().saturating_sub(1);
                self.want_end();
            }
            KeyCode::Char(';') | KeyCode::Char(',') => {
                if let Some((kind, c)) = self.last_find {
                    let kind = if k.code == KeyCode::Char(',') {
                        match kind {
                            'f' => 'F',
                            'F' => 'f',
                            't' => 'T',
                            _ => 't',
                        }
                    } else {
                        kind
                    };
                    let saved = self.last_find;
                    for _ in 0..n {
                        self.find_char(kind, c);
                    }
                    self.last_find = saved;
                }
            }
            _ => return false,
        }
        true
    }

    // ------------------------------------------------------------ normal

    /// Character-level normal mode keys. Returns true when handled.
    pub(super) fn vim_key(&mut self, k: KeyEvent, n: usize) -> bool {
        let ctrl = k.modifiers.contains(KeyModifiers::CONTROL) || k.modifiers.contains(KeyModifiers::ALT);
        if ctrl {
            return false;
        }
        // pending operator / find / replace
        if !self.op.is_empty() {
            let op = std::mem::take(&mut self.op);
            let n = n * self.op_count.max(1);
            self.op_count = 1;
            if let KeyCode::Char(c) = k.code {
                self.pending_char(&op, c, k, n);
            }
            return true;
        }
        let KeyCode::Char(c) = k.code else {
            return matches!(k.code, KeyCode::Left | KeyCode::Right | KeyCode::Home | KeyCode::End) && self.motion(k, n);
        };
        let field = self.has_field();
        match c {
            'h' | 'l' | 'w' | 'W' | 'e' | 'E' | 'b' | 'B' | '0' | '^' | '$' | ';' | ',' if field => {
                self.motion(k, n);
            }
            'f' | 'F' | 't' | 'T' | 'r' if field => {
                self.op = c.to_string();
                self.op_count = n;
            }
            'd' | 'c' | 'y' => {
                self.op = c.to_string();
                self.op_count = n;
            }
            'x' if field => self.delete_chars(n, false),
            'X' if field => self.delete_chars(n, true),
            '~' if field => {
                let mut s = self.ftext();
                if s.is_empty() {
                    return true;
                }
                self.checkpoint();
                for _ in 0..n {
                    if let Some(ch) = s.get_mut(self.cur.ch) {
                        *ch = if ch.is_uppercase() { ch.to_lowercase().next().unwrap_or(*ch) } else { ch.to_uppercase().next().unwrap_or(*ch) };
                    }
                    if self.cur.ch + 1 < s.len() {
                        self.cur.ch += 1;
                    }
                }
                self.set_ftext(&s);
            }
            's' if field => {
                self.delete_chars(n, false);
                self.enter_insert_at(self.cur.ch, false);
            }
            'D' if field => self.op_range('d', self.cur.ch, usize::MAX),
            'C' if field => self.op_range('c', self.cur.ch, usize::MAX),
            'i' if field => self.enter_insert_at(self.cur.ch, true),
            'a' if field => {
                let len = self.ftext().len();
                self.enter_insert_at((self.cur.ch + 1).min(len), true);
            }
            'I' if field => {
                self.cur.field = 0;
                let s = self.ftext();
                self.enter_insert_at(s.iter().position(|c| !c.is_whitespace()).unwrap_or(0), true);
            }
            'A' if field => {
                // end of the row (the last field; the end-of-row comment is gcA)
                let last = match &self.doc.node(&self.rows[self.cur.row].path).kind {
                    NodeKind::Block(b) => b.fields.len().saturating_sub(1),
                    NodeKind::Raw(_) => 0,
                };
                self.cur.field = last;
                let len = self.ftext().len();
                self.enter_insert_at(len, true);
            }
            'p' | 'P' => self.paste_any(c == 'p', n),
            'v' if field => {
                self.vchar = Some((self.cur.row, self.cur.field, self.cur.ch));
                self.mode = Mode::VisualChar;
            }
            _ => return false,
        }
        self.clamp();
        true
    }

    /// `p` / `P` with a count: text into the field, or rows.
    pub(super) fn paste_any(&mut self, after: bool, n: usize) {
        if self.reg_is_text {
            self.paste_text(after, n);
        } else {
            self.paste_register(after, n);
        }
    }

    fn enter_insert_at(&mut self, ch: usize, checkpoint: bool) {
        if checkpoint {
            self.checkpoint();
        }
        self.mode = Mode::Insert;
        self.insert_changed = !checkpoint;
        self.fresh = false;
        self.swallow.clear();
        self.cur.ch = ch;
    }

    fn delete_chars(&mut self, n: usize, before: bool) {
        let mut s = self.ftext();
        if s.is_empty() {
            return;
        }
        let (a, b) = if before { (self.cur.ch.saturating_sub(n), self.cur.ch) } else { (self.cur.ch, (self.cur.ch + n).min(s.len())) };
        if a == b {
            return;
        }
        self.checkpoint();
        let cut: String = s.drain(a..b).collect();
        self.yank_text(cut);
        self.cur.ch = a;
        self.set_ftext(&s);
    }

    /// The key after `d` / `c` / `y` / `f` / `t` / `r` / `di` ...
    fn pending_char(&mut self, op: &str, c: char, k: KeyEvent, n: usize) {
        let s = self.ftext();
        let i = self.cur.ch;
        match op {
            "f" | "F" | "t" | "T" => {
                let kind = op.chars().next().unwrap_or('f');
                for _ in 0..n {
                    self.find_char(kind, c);
                }
            }
            "r" => {
                if i + n <= s.len() {
                    self.checkpoint();
                    let mut s = s;
                    for ch in s.iter_mut().skip(i).take(n) {
                        *ch = c;
                    }
                    self.cur.ch = i + n - 1;
                    self.set_ftext(&s);
                }
            }
            "d" | "c" | "y" => {
                let o = op.chars().next().unwrap_or('d');
                match c {
                    // dd / yy: rows; cc: the field
                    _ if c == o => match o {
                        'd' => self.delete_rows(self.cur.row, self.cur.row + n - 1),
                        'y' => self.yank_rows(self.cur.row, self.cur.row + n - 1),
                        _ => self.op_range('c', 0, usize::MAX),
                    },
                    'i' | 'a' => {
                        self.op = format!("{op}{c}");
                        self.op_count = n;
                    }
                    'f' | 't' | 'F' | 'T' => {
                        self.op = format!("{op}{c}");
                        self.op_count = n;
                    }
                    'w' | 'W' if o == 'c' => {
                        // cw changes to the end of the word (vim), not to the next one
                        let mut e = if s.get(i).map(|ch| class(*ch) != 0).unwrap_or(false) { i + first_word_end(&s[i..]) } else { word_end(&s, i).unwrap_or(s.len().saturating_sub(1)) };
                        for _ in 1..n {
                            e = word_end(&s, e).unwrap_or(s.len().saturating_sub(1));
                        }
                        self.op_range('c', i, e + 1);
                    }
                    'w' | 'W' => {
                        let mut e = i;
                        for _ in 0..n {
                            e = next_word(&s, e).unwrap_or(s.len());
                        }
                        self.op_range(o, i, e);
                    }
                    'e' | 'E' => {
                        let mut e = i;
                        for _ in 0..n {
                            e = word_end(&s, e).unwrap_or(s.len().saturating_sub(1));
                        }
                        self.op_range(o, i, e + 1);
                    }
                    'b' | 'B' => {
                        let mut a = i;
                        for _ in 0..n {
                            a = prev_word(&s, a).unwrap_or(0);
                        }
                        self.op_range(o, a, i);
                    }
                    '$' => self.op_range(o, i, usize::MAX),
                    '0' | '^' => self.op_range(o, 0, i),
                    'h' => self.op_range(o, i.saturating_sub(n), i),
                    'l' => self.op_range(o, i, i + n),
                    _ => {}
                }
            }
            _ if op.len() == 2 && "dcy".contains(&op[..1]) => {
                let o = op.chars().next().unwrap_or('d');
                let m = op.chars().nth(1).unwrap_or('i');
                match m {
                    'i' | 'a' => {
                        let around = m == 'a';
                        let r = match c {
                            'w' | 'W' => word_object(&s, i, around),
                            '(' | ')' | 'b' => pair_object(&s, i, '(', ')', around),
                            '"' => pair_object(&s, i, '"', '"', around),
                            '\'' => pair_object(&s, i, '\'', '\'', around),
                            // the whole field
                            'f' => Some((0, s.len())),
                            'o' => self.operand_object(around, n),
                            _ => None,
                        };
                        if let Some((a, b)) = r {
                            self.op_range(o, a, b);
                        }
                    }
                    'f' | 't' | 'F' | 'T' => {
                        let start = self.cur.ch;
                        for _ in 0..n {
                            self.find_char(m, c);
                        }
                        let end = self.cur.ch;
                        self.cur.ch = start;
                        if end != start {
                            if end > start {
                                self.op_range(o, start, end + 1);
                            } else {
                                self.op_range(o, end, start);
                            }
                        }
                    }
                    _ => {}
                }
            }
            _ => {}
        }
        let _ = k;
        self.clamp();
    }

    /// Apply operator `o` to the chars a..b of the current field.
    fn op_range(&mut self, o: char, a: usize, b: usize) {
        if !self.has_field() {
            return;
        }
        let mut s = self.ftext();
        let b = b.min(s.len());
        let a = a.min(b);
        let text: String = s[a..b].iter().collect();
        match o {
            'y' => {
                let len = text.chars().count();
                self.yank_text(text);
                self.cur.ch = a;
                self.info(format!("yanked {len} chars"));
            }
            'd' | 'c' => {
                self.checkpoint();
                s.drain(a..b);
                self.yank_text(text);
                self.cur.ch = a;
                self.set_ftext(&s);
                if o == 'c' {
                    self.enter_insert_at(a, false);
                }
            }
            _ => {}
        }
    }

    fn paste_text(&mut self, after: bool, n: usize) {
        let Some(t) = self.text_reg.clone() else { return };
        if !self.has_field() {
            return;
        }
        let one: String = t.trim_end_matches('\n').replace('\n', " ");
        let text: Vec<char> = one.repeat(n.min(20_000 / one.len().max(1)).max(1)).chars().collect();
        let mut s = self.ftext();
        let at = if after && !s.is_empty() { (self.cur.ch + 1).min(s.len()) } else { self.cur.ch.min(s.len()) };
        self.checkpoint();
        self.cur.ch = at + text.len().saturating_sub(1);
        s.splice(at..at, text);
        self.set_ftext(&s);
    }

    // ----------------------------------------------------- charwise visual

    /// Selected chars of the field (row, field, a, b) — b exclusive.
    pub fn vchar_range(&self) -> Option<(usize, usize, usize, usize)> {
        let (r, f, a) = self.vchar?;
        if r != self.cur.row || f != self.cur.field {
            return Some((r, f, a, a + 1));
        }
        let b = self.cur.ch;
        Some((r, f, a.min(b), a.max(b) + 1))
    }

    pub(super) fn visual_char_key(&mut self, k: KeyEvent) {
        let Some((r, f, _)) = self.vchar else {
            self.mode = Mode::Normal;
            return;
        };
        if !self.op.is_empty() {
            // `f` / `t`, `io` / `ao` inside visual
            let op = std::mem::take(&mut self.op);
            if let ("i" | "a", KeyCode::Char('o')) = (op.as_str(), k.code) {
                // again: the operation around it
                let now = self.vchar_range().map(|(_, _, a, b)| (a, b));
                let next = (1..9).filter_map(|up| self.operand_object(op == "a", up)).find(|&(a, b)| b > a && now.is_none_or(|(x, y)| (a, b) != (x, y) && a <= x && b >= y));
                if let Some((a, b)) = next {
                    self.vchar = Some((r, f, a));
                    self.cur.ch = b - 1;
                }
            } else if op == "i" || op == "a" {
                self.info("i a: o, the operand under the cursor (again: the operation around it)");
            } else if let KeyCode::Char(c) = k.code {
                self.find_char(op.chars().next().unwrap_or('f'), c);
            }
            return;
        }
        let stop = |app: &mut App| {
            app.vchar = None;
            app.mode = Mode::Normal;
        };
        match k.code {
            KeyCode::Esc | KeyCode::Char('v') => stop(self),
            KeyCode::Char(c @ ('f' | 't' | 'F' | 'T' | 'i' | 'a')) => self.op = c.to_string(),
            KeyCode::Char(c @ ('y' | 'd' | 'x' | 'c' | 's' | '~' | 'U' | 'u')) => {
                let Some((_, _, a, b)) = self.vchar_range() else { return };
                stop(self);
                self.cur.row = r;
                self.cur.field = f;
                match c {
                    'y' => self.op_range('y', a, b),
                    'd' | 'x' => self.op_range('d', a, b),
                    'c' | 's' => self.op_range('c', a, b),
                    _ => {
                        let mut s = self.ftext();
                        self.checkpoint();
                        let end = b.min(s.len());
                        for ch in s.iter_mut().take(end).skip(a) {
                            *ch = match c {
                                'U' => ch.to_uppercase().next().unwrap_or(*ch),
                                'u' => ch.to_lowercase().next().unwrap_or(*ch),
                                _ if ch.is_uppercase() => ch.to_lowercase().next().unwrap_or(*ch),
                                _ => ch.to_uppercase().next().unwrap_or(*ch),
                            };
                        }
                        self.cur.ch = a;
                        self.set_ftext(&s);
                    }
                }
            }
            _ => {
                // motions stay inside the anchor's field
                match k.code {
                    KeyCode::Char('j') | KeyCode::Down => _ = self.move_in_field(1),
                    KeyCode::Char('k') | KeyCode::Up => _ = self.move_in_field(-1),
                    _ => {
                        self.motion(k, 1);
                    }
                }
                if self.cur.row != r || self.cur.field != f {
                    self.cur.row = r;
                    self.cur.field = f;
                }
                let len = self.ftext().len();
                self.cur.ch = self.cur.ch.min(len.saturating_sub(1));
            }
        }
    }

    // ----------------------------------------------------- comment keys

    /// `gcA`: comment at the end of the row; `gco` / `gcO`: comment row
    /// below / above; `gcc`: comment the row out, or back in.
    pub(super) fn comment_key(&mut self, c: char) {
        let Some(row) = self.row().cloned() else { return };
        match c {
            'A' => {
                if row.kind != RowKind::Header {
                    self.info("gcA works on a row with fields");
                    return;
                }
                self.checkpoint();
                if matches!(self.doc.node(&row.path).kind, NodeKind::Raw(_)) {
                    if let Some(f) = self.field_mut() {
                        if !f.contains("--") {
                            f.push_str("  -- ");
                        }
                    }
                    self.changed();
                    self.cur.field = 0;
                    self.cur.ch = usize::MAX;
                    self.mode = Mode::Insert;
                    self.insert_changed = true;
                    self.clamp();
                    return;
                }
                self.open_trail(&row.path);
                self.mode = Mode::Insert;
                self.insert_changed = true;
            }
            'o' | 'O' => {
                self.add_comment_row(c == 'o');
            }
            'c' => self.toggle_comment(self.cur.row, self.cur.row),
            _ => {}
        }
    }
}
