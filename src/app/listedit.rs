//! A long list value (a ROM's contents, a big aggregate) edited one element
//! per line: `␣ce` / `:expand` on it opens a split with a line per element,
//! `:w` there puts them back into the field as one value (`:wq` also closes).

use super::App;
use crate::doc::{NodeKind, RowKind};
use std::path::PathBuf;

/// A list being edited in its own buffer.
#[derive(Clone, Debug)]
pub struct ListEdit {
    /// the buffer with one element per line, and its file
    pub file: PathBuf,
    /// where it goes back: the buffer, the node, the field
    pub origin: usize,
    pub node: u64,
    pub field: usize,
    /// what stays around the list (`rom_content => ` … `,`)
    pub prefix: String,
    pub suffix: String,
}

/// `pre ( a, b, c ) post`: the text before the list, its elements, the text
/// after; when the list is most of the text and has 4 elements or more.
/// Nested parentheses, `"…"` strings and `'x'` characters stay whole.
pub fn split_list(text: &str) -> Option<(String, Vec<String>, String)> {
    let c: Vec<char> = text.chars().collect();
    let n = c.len();
    let quoted = |i: usize| -> Option<usize> {
        // where a literal that starts at i ends (its last char)
        match c[i] {
            '"' => (i + 1..n).find(|&j| c[j] == '"'),
            // 'x' (not an attribute tick: `cnt'length`)
            '\'' if i + 2 < n && c[i + 2] == '\'' && (i == 0 || !c[i - 1].is_alphanumeric()) => Some(i + 2),
            _ => None,
        }
    };
    let mut i = 0;
    let mut start = None;
    while i < n {
        if let Some(e) = quoted(i) {
            i = e + 1;
            continue;
        }
        if c[i] == '(' {
            start = Some(i);
            break;
        }
        i += 1;
    }
    let start = start?;
    let (mut depth, mut i, mut cut) = (0usize, start + 1, vec![start + 1]);
    let mut end = None;
    while i < n {
        if let Some(e) = quoted(i) {
            i = e + 1;
            continue;
        }
        match c[i] {
            '(' => depth += 1,
            ')' if depth == 0 => {
                end = Some(i);
                break;
            }
            ')' => depth -= 1,
            ',' if depth == 0 => cut.push(i + 1),
            _ => {}
        }
        i += 1;
    }
    let end = end?;
    if (end - start) * 10 < n * 6 {
        return None;
    }
    cut.push(end + 1);
    let elems: Vec<String> = cut.windows(2).map(|w| c[w[0]..w[1] - 1].iter().collect::<String>().trim().to_string()).filter(|e| !e.is_empty()).collect();
    if elems.len() < 4 {
        return None;
    }
    Some((c[..start].iter().collect(), elems, c[end + 1..].iter().collect()))
}

/// A value is drawn on the lines it is written on; a longer table shows as
/// its number of elements, with the first of them under the row.
pub fn on_its_lines(text: &str) -> bool {
    text.matches('\n').count() < GRID_MAX || split_list(text).is_none()
}

/// A list's grid is not longer than this.
pub const GRID_MAX: usize = 24;

/// A line without its `--` comment (one in a string is none).
fn code_of(l: &str) -> &str {
    let mut quoted = false;
    for (i, c) in l.char_indices() {
        match c {
            '"' => quoted = !quoted,
            '-' if !quoted && l[i..].starts_with("--") => return &l[..i],
            _ => {}
        }
    }
    l
}

/// The folder of this session's lists, removed when blox ends.
fn lists_dir() -> PathBuf {
    std::env::temp_dir().join(format!("blox-lists-{}", std::process::id()))
}

pub(crate) fn clean_lists() {
    let _ = std::fs::remove_dir_all(lists_dir());
}

/// The list as a value again: on lines as the one it was (`was`) had them.
fn put_together(le: &ListEdit, elems: &[String], was: &str) -> String {
    let (pre, post) = (&le.prefix, &le.suffix);
    let inner = was.get(pre.len() + 1..).unwrap_or("");
    let Some(first) = inner.trim_start().split('\n').next().filter(|_| inner.contains('\n')) else {
        return format!("{pre}( {} ){post}", elems.join(", "));
    };
    // as many on a line as there were on the first one
    let per = split_list(&format!("({},,,,)", first.trim_end().trim_end_matches(','))).map_or(1, |(_, e, _)| e.len().max(1));
    let lines: Vec<String> = elems.chunks(per).map(|l| l.join(", ")).collect();
    let gap = if inner.trim_start_matches(' ').starts_with('\n') { "\n" } else { "" };
    format!("{pre}({gap}{}{gap}){post}", lines.join(",\n"))
}

impl App {
    /// `␣ce` / `:expand`: the list under the cursor, one element per line in
    /// a split.
    pub(crate) fn expand_list(&mut self) {
        let Some(row) = self.row().cloned() else { return };
        if row.kind != RowKind::Header {
            self.error("on a row with a long list value");
            return;
        }
        let field = self.cur.field;
        let text = self.field_text(self.cur.row, field).unwrap_or("").to_string();
        let Some((prefix, elems, suffix)) = split_list(&text) else {
            self.error("no list here: a value `( a, b, c, … )` with 4 elements or more");
            return;
        };
        let name: String = match &self.doc.node(&row.path).kind {
            NodeKind::Block(b) => b.fields.first().map(|f| f.trim().to_string()).filter(|f| !f.is_empty()).unwrap_or_else(|| "list".into()),
            NodeKind::Raw(r) => r.split(|c: char| !c.is_alphanumeric() && c != '_').find(|w| !w.is_empty()).unwrap_or("list").to_string(),
        };
        let dir = lists_dir();
        let _ = std::fs::create_dir_all(&dir);
        // another list of that name may still be open
        let open: Vec<PathBuf> = self.buffer_ids().into_iter().filter_map(|b| self.buffer_file(b)).map(|f| crate::workspace::canon(f)).collect();
        let file = (1..).map(|k| dir.join(if k == 1 { format!("{name}.txt") } else { format!("{name}-{k}.txt") })).find(|f| !open.contains(&crate::workspace::canon(f))).expect("a free name");
        let mut body = format!("-- {name}: one element per line · :w puts them back, :wq goes back ({} elements)\n", elems.len());
        for e in &elems {
            body.push_str(e);
            body.push('\n');
        }
        if let Err(e) = std::fs::write(&file, body) {
            self.error(format!("{}: {e}", file.display()));
            return;
        }
        let origin = self.active;
        let node = row.id;
        self.split(true);
        self.open_file(&file.display().to_string());
        self.list_edit = Some(ListEdit { file: file.clone(), origin, node, field, prefix, suffix });
        self.info(format!("{name}: {} elements, one per line · :w puts them back · :wq goes back", elems.len()));
    }

    /// After `:w` of a list's buffer: its lines back into the field.
    pub(crate) fn list_written(&mut self) {
        let Some(le) = self.list_edit.clone() else { return };
        if self.file.as_ref().map(|f| crate::workspace::canon(f) != crate::workspace::canon(&le.file)).unwrap_or(true) {
            return;
        }
        let elems: Vec<String> = self
            .compiled
            .text
            .lines()
            .map(|l| code_of(l).trim().trim_end_matches(',').trim().to_string())
            .filter(|l| !l.is_empty())
            .collect();
        if elems.is_empty() {
            return self.error("no element left: the field is as it was");
        }
        let back = self.active;
        self.activate(le.origin);
        let path = self.rows.iter().find(|r| r.id == le.node && r.kind == RowKind::Header).map(|r| r.path.clone());
        let ok = match path {
            Some(p) => {
                self.checkpoint();
                match &mut self.doc.node_mut(&p).kind {
                    NodeKind::Block(b) => {
                        if let Some(f) = b.fields.get_mut(le.field) {
                            *f = put_together(&le, &elems, f);
                        }
                    }
                    NodeKind::Raw(s) => *s = put_together(&le, &elems, ""),
                }
                self.changed();
                true
            }
            None => false,
        };
        self.activate(back);
        if ok {
            self.info(format!("{} elements put back into the field (u there undoes it)", elems.len()));
        } else {
            self.error("the row the list came from is gone: nothing put back");
        }
    }
}
