//! Groups of map lines in an instance (and of declarations, assignments): a
//! comment on top names the group (`-- spi interface`), the lines under it
//! up to the next comment or blank line belong to it (and line up on their
//! own).

use super::{App, Mode};
use crate::doc::{Node, RowKind};
use crate::template;

impl App {
    /// `␣cg`: a group title above the map line(s) under the cursor (or the
    /// visual selection), typed at once.
    pub(crate) fn group_map_lines(&mut self) {
        let first = self.visual_range().map(|(a, _)| a).unwrap_or(self.cur.row);
        if self.mode == Mode::Visual {
            self.stop_visual();
        }
        let Some(row) = self.rows.get(first).cloned() else { return };
        let path = row.path.clone();
        let kind = self.doc.node(&path).tpl().map(|t| t.id).filter(|id| GROUPABLE.contains(id));
        if path.len() < 2 || kind.is_none() {
            self.error("␣cg groups port map lines, ports, generics, signals, constants, assignments: put the cursor on one (or select some with V)");
            return;
        }
        let kind = kind.unwrap();
        let (bi, i) = *path.last().unwrap();
        let parent = path[..path.len() - 1].to_vec();
        let Some(ct) = template::comment_for(self.doc.ctx_of(&parent, bi)) else {
            self.error("no comments here");
            return;
        };
        self.checkpoint();
        let list = self.doc.list_mut(&parent, bi);
        // a blank line between this group and the lines before it
        let after_line = i > 0 && list[i - 1].tpl().map(|t| t.id == kind).unwrap_or(false);
        let mut at = i;
        if after_line {
            list.insert(at, Node::raw(""));
            at += 1;
        }
        list.insert(at, Node::new_block(ct));
        self.changed();
        let mut p = parent;
        p.push((bi, at));
        self.focus(&p, RowKind::Header, 0, 0);
        self.fresh = true;
        self.mode = Mode::Insert;
        self.info("the group's name (Esc when done)");
    }
}

/// The kinds of rows a group title can head.
const GROUPABLE: &[&str] = &["assoc", "port", "generic", "param", "element", "signal", "constant", "variable", "assign", "varassign"];

/// A comment row heading a group: the number of rows of its group (those
/// under it up to the next comment or blank line). In a port / generic map
/// one line makes a group; in declarations (ports, generics, signals,
/// constants) and assignments two, so a comment about a single one stays a
/// comment.
pub fn group_size(doc: &crate::doc::Doc, path: &[(usize, usize)]) -> Option<usize> {
    let (bi, i) = *path.last()?;
    let list = doc.list(&path[..path.len() - 1], bi);
    let kind = |n: &crate::doc::Node| n.tpl().map(|t| t.id).filter(|id| GROUPABLE.contains(id));
    let first = kind(list.get(i + 1)?)?;
    let n = list[i + 1..].iter().take_while(|n| kind(n) == Some(first)).count();
    let need = if first == "assoc" { 1 } else { 2 };
    (n >= need).then_some(n)
}
