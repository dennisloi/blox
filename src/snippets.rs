//! Snippets: words that expand into a whole group of blocks (unlike a
//! template trigger, which creates one block).

use crate::doc::{Node, Path};
use crate::template::{self, Ctx};

pub struct Snippet {
    pub word: &'static str,
    pub title: &'static str,
    pub ctx: Ctx,
    /// Builds the nodes from an optional name. Returns the nodes, the path
    /// of the row to focus relative to the inserted list (its first element
    /// is `(0, index into the returned vec)`), and the field to focus.
    pub build: fn(&str) -> (Vec<Node>, Path, usize),
}

pub static SNIPPETS: &[Snippet] = &[
    Snippet { word: "module", title: "entity + ports + architecture rtl", ctx: Ctx::Design, build: module },
    Snippet { word: "comb", title: "combinational process (all)", ctx: Ctx::Concurrent, build: comb },
];

pub fn find(word: &str, ctx: Ctx) -> Option<&'static Snippet> {
    SNIPPETS.iter().find(|s| s.ctx == ctx && s.word.eq_ignore_ascii_case(word))
}

fn empty_port() -> Node {
    Node::new_block(template::by_id("port").expect("port template"))
}

/// library/use clauses, entity with an (empty) port list, architecture rtl.
/// The architecture's entity name is left empty: it is inferred from the
/// entity above it, so renaming the entity keeps them in sync.
fn module(name: &str) -> (Vec<Node>, Path, usize) {
    let nodes = vec![
        Node::block("library", &["ieee"], vec![]),
        Node::block("use", &["ieee.std_logic_1164.all"], vec![]),
        Node::block("use", &["ieee.numeric_std.all"], vec![]),
        Node::raw(""),
        Node::block("entity", &[name], vec![vec![], vec![empty_port()]]),
        Node::raw(""),
        Node::block("architecture", &["rtl", ""], vec![vec![], vec![]]),
    ];
    if name.is_empty() {
        (nodes, vec![(0, 4)], 0)
    } else {
        (nodes, vec![(0, 4), (1, 0)], 0)
    }
}

/// `process (all)`; the cursor starts on the (optional) label.
fn comb(_: &str) -> (Vec<Node>, Path, usize) {
    let p = Node::block("process", &["", "all"], vec![vec![], vec![]]);
    (vec![p], vec![(0, 0)], 0)
}
