//! Importer: VHDL text -> block tree.
//!
//! A small recursive-descent parser for the constructs blox has templates
//! for. Everything else (selected assignments, labelled statements, ...)
//! is kept verbatim as raw rows, so nothing is lost: `compile(import(text))`
//! reproduces the code, normalised.
//!
//! Comments become comment rows, comments on the same line as a statement
//! become its end-of-row comment, and
//!     -----------
//!     -- TITLE --
//!     -----------
//! banners become sections holding the statements below them.

use crate::doc::{Block, Node, NodeKind};
use crate::template::{self, Cat, Ctx};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum K {
    Word,
    Num,
    Str,
    Comment,
    Op,
}

#[derive(Clone, Copy, Debug)]
struct Tok {
    k: K,
    s: usize,
    e: usize,
    line: usize,
}

fn tokenize(src: &str) -> Vec<Tok> {
    let b = src.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    let mut line = 0;
    while i < b.len() {
        let c = b[i];
        if c == b'\n' {
            line += 1;
            i += 1;
            continue;
        }
        if c.is_ascii_whitespace() {
            i += 1;
            continue;
        }
        let s = i;
        let k = if c == b'-' && b.get(i + 1) == Some(&b'-') {
            while i < b.len() && b[i] != b'\n' {
                i += 1;
            }
            K::Comment
        } else if c == b'"' {
            i += 1;
            while i < b.len() && b[i] != b'"' && b[i] != b'\n' {
                i += 1;
            }
            i = (i + 1).min(b.len());
            K::Str
        } else if c == b'\'' && b.get(i + 2) == Some(&b'\'') && i + 1 < b.len() {
            // character literal, but not the tick of an attribute (x'high)
            let prev_ident = out.last().map(|t: &Tok| t.k == K::Word || (t.k == K::Op && &src[t.s..t.e] == ")")).unwrap_or(false) && s > 0 && !b[s - 1].is_ascii_whitespace();
            if prev_ident {
                i += 1;
                K::Op
            } else {
                i += 3;
                K::Str
            }
        } else if c.is_ascii_digit() {
            while i < b.len() && (b[i].is_ascii_alphanumeric() || b[i] == b'_' || b[i] == b'.' || b[i] == b'#') {
                i += 1;
            }
            K::Num
        } else if c.is_ascii_alphabetic() || c == b'\\' {
            if c == b'\\' {
                i += 1;
                while i < b.len() && b[i] != b'\\' {
                    i += 1;
                }
                i += 1;
            } else {
                while i < b.len() && (b[i].is_ascii_alphanumeric() || b[i] == b'_') {
                    i += 1;
                }
                // bit string literal x"0F"
                if b.get(i) == Some(&b'"') && i - s <= 2 {
                    i += 1;
                    while i < b.len() && b[i] != b'"' {
                        i += 1;
                    }
                    i += 1;
                    out.push(Tok { k: K::Str, s, e: i.min(b.len()), line });
                    continue;
                }
            }
            K::Word
        } else {
            let two = if src.is_char_boundary((i + 2).min(src.len())) { &src[i..(i + 2).min(src.len())] } else { "" };
            i += if matches!(two, "<=" | ":=" | "=>" | "/=" | ">=" | "**" | "<>" | "??") { 2 } else { src[i..].chars().next().map(|c| c.len_utf8()).unwrap_or(1) };
            K::Op
        };
        out.push(Tok { k, s, e: i.min(b.len()), line });
    }
    out
}

struct P<'a> {
    src: &'a str,
    t: Vec<Tok>,
    i: usize,
}

type Items = Vec<Node>;

/// (without the blank that every comment starts with; the ones after it are
/// the writer's: a list, a drawing)
fn comment_node(text: &str) -> Node {
    let t = if crate::compile::tight(text.trim_start()) { text } else { text.strip_prefix(' ').unwrap_or(text) };
    Node::block("comment", &[t.trim_end()], vec![])
}

/// The text of a comment at the end of a row.
fn trail_text(text: &str) -> String {
    if crate::compile::tight(text.trim()) { text.trim_end() } else { text.trim() }.to_string()
}

impl<'a> P<'a> {
    fn txt(&self, i: usize) -> &'a str {
        let t = self.t[i];
        &self.src[t.s..t.e]
    }
    fn eof(&self) -> bool {
        self.i >= self.t.len()
    }
    fn kind(&self) -> Option<K> {
        self.t.get(self.i).map(|t| t.k)
    }
    /// Current token, skipping nothing.
    fn is_kw(&self, w: &str) -> bool {
        self.t.get(self.i).map(|t| t.k == K::Word && self.src[t.s..t.e].eq_ignore_ascii_case(w)).unwrap_or(false)
    }
    fn is_op(&self, o: &str) -> bool {
        self.t.get(self.i).map(|t| t.k == K::Op && &self.src[t.s..t.e] == o).unwrap_or(false)
    }
    fn kw_at(&self, i: usize, w: &str) -> bool {
        self.t.get(i).map(|t| t.k == K::Word && self.src[t.s..t.e].eq_ignore_ascii_case(w)).unwrap_or(false)
    }
    fn op_at(&self, i: usize, o: &str) -> bool {
        self.t.get(i).map(|t| t.k == K::Op && &self.src[t.s..t.e] == o).unwrap_or(false)
    }
    fn skip_comments(&mut self) {
        while self.kind() == Some(K::Comment) {
            self.i += 1;
        }
    }
    fn expect_kw(&mut self, w: &str) -> Option<()> {
        self.skip_comments();
        self.is_kw(w).then(|| self.i += 1)
    }
    fn expect_op(&mut self, o: &str) -> Option<()> {
        self.skip_comments();
        self.is_op(o).then(|| self.i += 1)
    }
    fn opt_kw(&mut self, w: &str) -> bool {
        self.skip_comments();
        let y = self.is_kw(w);
        if y {
            self.i += 1;
        }
        y
    }
    fn word(&mut self) -> Option<String> {
        self.skip_comments();
        let t = *self.t.get(self.i)?;
        (t.k == K::Word).then(|| {
            self.i += 1;
            self.src[t.s..t.e].to_string()
        })
    }
    fn line_of_prev(&self) -> Option<usize> {
        (0..self.i).rev().map(|j| self.t[j]).find(|t| t.k != K::Comment).map(|t| t.line)
    }

    /// Tokens a..b as normalised text (comments dropped, one space where the
    /// source had whitespace).
    fn text(&self, a: usize, b: usize) -> String {
        self.words(a, b, false)
    }

    /// The same for a value or a condition, which keeps the lines it is
    /// written on: those that end or start with an operator, the elements of
    /// a list, what is in parentheses that open at a line's end.
    fn expr(&self, a: usize, b: usize) -> String {
        self.words(a, b, true)
    }

    fn words(&self, a: usize, b: usize, lines: bool) -> String {
        let mut out = String::new();
        let mut prev: Option<usize> = None;
        let b = b.min(self.t.len());
        let lines = lines && a < b && self.t[a].line < self.t[b - 1].line;
        for j in a..b {
            let t = self.t[j];
            if t.k == K::Comment {
                continue;
            }
            if let Some(p) = prev {
                let ends = |j: usize| self.joins(a, j) || self.op_at(j, ",") || self.op_at(j, "(");
                if lines && t.line > self.t[p].line && (ends(p) || self.joins(a, j) || self.op_at(j, ")")) {
                    out.push('\n');
                } else {
                    let gap = &self.src[self.t[p].e..t.s];
                    // the `=>` of elements below each other are lined up
                    let column = lines && t.line == self.t[p].line && (self.op_at(j, "=>") || self.op_at(p, "=>"));
                    match gap.chars().filter(|c| c.is_whitespace()).count() {
                        0 => {}
                        n if column => out.push_str(&" ".repeat(n)),
                        _ => out.push(' '),
                    }
                }
            }
            out.push_str(&self.src[t.s..t.e]);
            prev = Some(j);
        }
        out
    }

    /// Token `j` of an expression that starts at `from` is an operator
    /// between two operands (no sign, no `not`).
    fn joins(&self, from: usize, j: usize) -> bool {
        let s = self.txt(j).to_ascii_lowercase();
        if matches!(self.t[j].k, K::Str | K::Num) || crate::expr::level_of(&s).is_none() {
            return false;
        }
        let before = (from..j).rev().find(|&i| self.t[i].k != K::Comment);
        before.is_some_and(|i| match self.t[i].k {
            // (`line_v.all & …`)
            K::Word => !crate::highlight::is_keyword(self.txt(i)) || self.txt(i).eq_ignore_ascii_case("all"),
            K::Op => self.txt(i) == ")",
            _ => true,
        })
    }

    /// First index >= i where `stop` holds at parenthesis depth 0.
    fn scan(&self, from: usize, stop: &dyn Fn(&Self, usize) -> bool) -> Option<usize> {
        let mut depth = 0i32;
        for j in from..self.t.len() {
            if self.t[j].k == K::Comment {
                continue;
            }
            if depth == 0 && stop(self, j) {
                return Some(j);
            }
            if self.op_at(j, "(") {
                depth += 1;
            } else if self.op_at(j, ")") {
                depth -= 1;
                if depth < 0 {
                    return if stop(self, j) { Some(j) } else { None };
                }
            }
        }
        None
    }

    /// Move to `end`, but stop before comments that precede it, so that a
    /// comment after the last element of a list still reaches `items`.
    fn settle(&mut self, end: usize) {
        let mut j = end;
        while j > self.i && self.t[j - 1].k == K::Comment {
            j -= 1;
        }
        self.i = j;
    }

    /// Text up to (not including) the next depth-0 `;`, which is consumed.
    fn until_semi(&mut self) -> Option<String> {
        let e = self.scan(self.i, &|p, j| p.op_at(j, ";"))?;
        let s = self.text(self.i, e);
        self.i = e + 1;
        Some(s)
    }

    // ---------------------------------------------------------- statements

    /// Index of the last token of the statement starting at `from`,
    /// following VHDL's `... end [x];` nesting for compound constructs.
    fn stmt_end(&self, from: usize) -> usize {
        let low = |j: usize| self.txt(j).to_ascii_lowercase();
        let first = low(from);
        let mut depth = 0i32;
        let mut paren = 0i32;
        let mut pending_if = false;
        let mut pending_case = false;
        // `else generate` / `elsif c generate`: another branch of the same
        // generate (one `end generate` for all of them)
        let mut branch = false;
        let mut pending_is = matches!(first.as_str(), "package" | "configuration" | "context" | "entity" | "architecture" | "function" | "procedure" | "pure" | "impure");
        let mut prev = String::new();
        let mut j = from;
        while j < self.t.len() {
            let t = self.t[j];
            if t.k == K::Comment {
                j += 1;
                continue;
            }
            let w = low(j);
            if t.k == K::Op {
                match w.as_str() {
                    "(" => paren += 1,
                    ")" => paren -= 1,
                    ";" if paren <= 0 => {
                        if depth <= 0 {
                            return j;
                        }
                        pending_if = false;
                        branch = false;
                    }
                    _ => {}
                }
            } else if t.k == K::Word && paren <= 0 {
                if w == "end" {
                    depth -= 1;
                    // skip to the `;` of `end ...;`
                    let mut k = j + 1;
                    while k < self.t.len() && !self.op_at(k, ";") {
                        k += 1;
                    }
                    if depth <= 0 {
                        return k.min(self.t.len() - 1);
                    }
                    j = k + 1;
                    prev = ";".into();
                    continue;
                }
                if prev != "end" {
                    match w.as_str() {
                        "generate" => {
                            if !branch {
                                depth += 1;
                            }
                            branch = false;
                            pending_if = false;
                            pending_case = false;
                        }
                        "else" | "elsif" => branch = true,
                        // `u : component x port map (…);` instantiates one: no `end`
                        "component" if prev == ":" => {}
                        "record" | "units" | "protected" | "component" | "block" | "process" | "loop" => depth += 1,
                        "if" => pending_if = true,
                        "then" if pending_if => {
                            depth += 1;
                            pending_if = false;
                            branch = false;
                        }
                        "then" => branch = false,
                        "case" => pending_case = true,
                        "function" | "procedure" => pending_is = true,
                        "is" => {
                            if pending_case {
                                depth += 1;
                                pending_case = false;
                            } else if pending_is {
                                if !self.kw_at(j + 1, "new") {
                                    depth += 1;
                                }
                                pending_is = false;
                            }
                        }
                        _ => {}
                    }
                }
            }
            prev = w;
            j += 1;
        }
        self.t.len().saturating_sub(1)
    }

    /// The statement at `i` as raw rows (verbatim source, relative
    /// indentation kept).
    fn raw_stmt(&mut self) -> Items {
        let from = self.i;
        let last = self.stmt_end(from);
        let (s, mut e) = (self.t[from].s, self.t[last].e);
        self.i = last + 1;
        // a comment on the same line belongs to the statement
        while self.i < self.t.len() && self.t[self.i].k == K::Comment && self.t[self.i].line == self.t[last].line {
            e = self.t[self.i].e;
            self.i += 1;
        }
        let text = &self.src[s..e];
        // indentation relative to the statement's first line is kept
        let line_start = self.src[..s].rfind('\n').map(|p| p + 1).unwrap_or(0);
        let first_indent = self.src[line_start..s].chars().count();
        text.lines()
            .enumerate()
            .map(|(k, l)| {
                if k == 0 {
                    Node::raw(l.trim().to_string())
                } else {
                    let ind = l.len() - l.trim_start().len();
                    Node::raw(format!("{}{}", " ".repeat(ind.saturating_sub(first_indent)), l.trim()))
                }
            })
            .collect()
    }

    /// A list element kept verbatim: tokens up to the depth-0 separator
    /// (consumed, not kept) or the list's closing `)` (not consumed, unless
    /// it is all there is).
    fn raw_elem(&mut self, sep: &str) -> Items {
        let from = self.i;
        let end = self.scan(from, &|p, j| p.op_at(j, sep) || p.op_at(j, ")")).unwrap_or(self.t.len());
        let mut last = end;
        while last > from && self.t[last - 1].k == K::Comment {
            last -= 1;
        }
        if last == from {
            // nothing before the separator (`a; ; b`): no element. A `)` that
            // closes no list here is kept as it is. (Always past it: the
            // caller asks again from there.)
            self.i = (end + 1).min(self.t.len());
            return if self.op_at(end, ")") { vec![Node::raw(")")] } else { Vec::new() };
        }
        // one row (the list puts its separator after it); comments inside
        // the element become comment rows in front of it
        let mut out: Items = inner_comments(self, from, last);
        out.push(Node::raw(self.text(from, last)));
        self.i = if self.op_at(end, sep) { end + 1 } else { last };
        out
    }

    /// A list of items in region `ctx` until `stop`: comment rows, blank
    /// rows, end-of-row comments, section banners and the items themselves
    /// (raw rows when `item` can't parse one).
    fn items(&mut self, ctx: Ctx, stop: &dyn Fn(&Self) -> bool, item: fn(&mut Self) -> Option<Items>) -> Items {
        let mut out: Items = Vec::new();
        let mut prev_line = self.line_of_prev();
        let mut last_was_item = false;
        while !self.eof() {
            let t = self.t[self.i];
            if t.k == K::Comment {
                let text = &self.src[t.s + 2..t.e];
                // `x <= y;  -- comment`: end-of-row comment of the item before
                if last_was_item && prev_line == Some(t.line) {
                    if let Some(Node { kind: NodeKind::Block(b), .. }) = out.last_mut() {
                        // (after an `end loop;`: a row of its own, not the header's)
                        let ends = template::by_id(&b.tpl).is_some_and(|t| !t.footer.is_empty());
                        if b.tpl != "comment" && b.trail.is_none() && !ends {
                            b.trail = Some(trail_text(text));
                            self.i += 1;
                            continue;
                        }
                    }
                }
                if prev_line.map(|p| t.line > p + 1).unwrap_or(false) && !out.is_empty() {
                    out.push(Node::raw(""));
                }
                // section banner: dashes / -- TITLE -- / dashes
                let dashes = |s: &str| s.trim().len() >= 2 && s.trim().chars().all(|c| c == '-');
                if dashes(text) && self.i + 2 < self.t.len() {
                    let (t1, t2) = (self.t[self.i + 1], self.t[self.i + 2]);
                    let mid = &self.src[t1.s..t1.e];
                    let low = &self.src[t2.s..t2.e];
                    if t1.k == K::Comment && t2.k == K::Comment && t1.line == t.line + 1 && t2.line == t.line + 2 && dashes(&low[2..]) && mid[2..].trim_end().ends_with("--") {
                        let title = mid[2..].trim_end().trim_end_matches('-').trim();
                        if let Some(st) = template::section_for(ctx).filter(|_| !title.is_empty()) {
                            out.push(Node::block(st.id, &[title], vec![vec![]]));
                            self.i += 3;
                            prev_line = Some(t2.line);
                            last_was_item = false;
                            continue;
                        }
                    }
                }
                out.push(comment_node(text));
                prev_line = Some(t.line);
                last_was_item = false;
                self.i += 1;
                continue;
            }
            if stop(self) {
                self.give_back(&mut out);
                break;
            }
            if prev_line.map(|p| t.line > p + 1).unwrap_or(false) && !out.is_empty() {
                out.push(Node::raw(""));
            }
            let start = self.i;
            let nodes = match item(self) {
                // keep the parse only if regenerating it loses nothing
                Some(n) if self.i > start && self.preserved(ctx, start, &n) => n,
                _ => {
                    self.i = start;
                    match ctx {
                        // an element of a `;` / `,` separated list: up to the
                        // separator (which the list regenerates) or the `)`
                        Ctx::Port | Ctx::Generic | Ctx::Param => self.raw_elem(";"),
                        Ctx::Assoc => self.raw_elem(","),
                        _ => self.raw_stmt(),
                    }
                }
            };
            out.extend(nodes);
            // (a `when` may end with a comment)
            prev_line = self.i.checked_sub(1).map(|j| self.t[j].line);
            last_was_item = true;
        }
        group_sections(out)
    }

    /// Comments above a `when`, an `elsif` or an `else`, in its column: about
    /// that branch, not the end of the one before it. Read again from there.
    fn give_back(&mut self, out: &mut Items) {
        if !["when", "elsif", "else"].iter().any(|w| self.is_kw(w)) {
            return;
        }
        // the column of the first thing on its line
        let column = |s: usize| {
            let line = self.src[..s].rfind('\n').map_or(0, |n| n + 1);
            self.src[line..s].trim().is_empty().then_some(s - line)
        };
        let Some(at) = column(self.t[self.i].s) else { return };
        let blank = |n: &Node| matches!(&n.kind, NodeKind::Raw(s) if s.is_empty());
        let (mut from, mut len) = (self.i, out.len());
        while from > 0 && self.t[from - 1].k == K::Comment && column(self.t[from - 1].s) == Some(at) {
            let k = (0..len).rev().find(|&k| !blank(&out[k]));
            let Some(k) = k.filter(|&k| out[k].tpl().is_some_and(|t| t.id == "comment")) else { break };
            (from, len) = (from - 1, k);
        }
        // (the list of the `when`s sees the empty row itself)
        if from < self.i && self.is_kw("when") {
            len = (0..len).rev().find(|&k| !blank(&out[k])).map_or(0, |k| k + 1);
        }
        out.truncate(len);
        self.i = from;
    }

    /// The comments given back before an `elsif` or an `else`.
    fn comments(&mut self) -> Items {
        let mut out = Vec::new();
        while let Some(t) = self.t.get(self.i).filter(|t| t.k == K::Comment) {
            out.push(comment_node(&self.src[t.s + 2..t.e]));
            self.i += 1;
        }
        out
    }

    /// Does the code generated for `nodes` keep every identifier, literal,
    /// operator and comment of the source tokens start..i? (Keywords the
    /// generator adds, like `is` or end labels, don't matter: the check is
    /// one-sided.)
    fn preserved(&self, ctx: Ctx, start: usize, nodes: &Items) -> bool {
        let src = &self.src[self.t[start].s..self.t[self.i - 1].e];
        let out = crate::compile::compile(&crate::doc::Doc { root: nodes.clone(), ..Default::default() }).text;
        let (a, ca) = signature(src);
        let (mut b, cb) = signature(&out);
        if ctx == Ctx::Branch {
            // between the branches, written by the list
            b.insert("else".into());
        }
        if !a.is_subset(&b) || ca != cb {
            return false;
        }
        // a statement by itself: its words in their order, each as often as
        // it was (`signal a, b : t` in two rows has them in another one)
        let single = |n: &Node| match &n.kind {
            NodeKind::Block(b) => b.bodies.iter().flatten().all(|x| x.tpl().is_some_and(|t| t.ctxs.iter().all(|c| matches!(c, Ctx::Assoc | Ctx::Branch | Ctx::Choice)))),
            NodeKind::Raw(_) => true,
        };
        nodes.len() != 1 || !single(&nodes[0]) || in_order(src, &out)
    }

    /// `end [word] [name] ;`
    fn end_stmt(&mut self, word: &str) -> Option<()> {
        self.expect_kw("end")?;
        self.skip_comments();
        if self.is_kw(word) {
            self.i += 1;
        }
        self.skip_comments();
        if self.kind() == Some(K::Word) {
            self.i += 1;
        }
        self.expect_op(";")
    }

    /// A comment right after the current position on the same line.
    fn same_line_comment(&mut self) -> Option<String> {
        let prev = self.line_of_prev()?;
        let t = *self.t.get(self.i)?;
        (t.k == K::Comment && t.line == prev).then(|| {
            self.i += 1;
            trail_text(&self.src[t.s + 2..t.e])
        })
    }
}

/// Lower-cased non-comment tokens, and the (normalised) comments, of a text.
pub fn signature(text: &str) -> (std::collections::HashSet<String>, Vec<String>) {
    let toks = tokenize(text);
    let mut set = std::collections::HashSet::new();
    let mut comments = Vec::new();
    for t in &toks {
        let s = &text[t.s..t.e];
        if t.k == K::Comment {
            let c = normalize_comment(&s[2..]);
            if !c.is_empty() {
                comments.push(c);
            }
        } else if s != ";" && s != "," {
            // list separators are regenerated by the enclosing list;
            // whitespace inside odd tokens (protected envelopes) doesn't count
            set.insert(s.split_whitespace().collect::<Vec<_>>().join(" ").to_ascii_lowercase());
        }
    }
    comments.sort();
    (set, comments)
}

/// `out` has every token of `src`, in the same order (the importer may add
/// words, never lose or swap any).
pub(crate) fn in_order(src: &str, out: &str) -> bool {
    let tokens = |text: &str| -> Vec<String> {
        let word = |t: &Tok| text[t.s..t.e].split_whitespace().collect::<Vec<_>>().join(" ").to_ascii_lowercase();
        tokenize(text).iter().filter(|t| t.k != K::Comment).map(word).collect()
    };
    let (mut a, mut b) = (tokens(src), tokens(out).into_iter());
    // (between the rows of a list: the list's own)
    if a.last().is_some_and(|t| [";", ",", "else"].contains(&t.as_str())) {
        a.pop();
    }
    a.iter().all(|x| b.any(|y| y == *x))
}

/// Where the words of a text blox wrote are in the text it was read from.
pub(crate) struct Origins {
    /// (line, column) there, and here
    words: Vec<((u32, u32), (u32, u32))>,
}

impl Origins {
    /// `out`: `src` read and written again. Its words are the same but for a
    /// few (`is`, the name after an `end`, a declaration for each name).
    pub(crate) fn of(src: &str, out: &str) -> Origins {
        let words = |text: &str| -> Vec<(String, (u32, u32))> {
            let place = |t: &Tok| {
                let from = text[..t.s].rfind('\n').map_or(0, |i| i + 1);
                (t.line as u32, text[from..t.s].chars().count() as u32)
            };
            tokenize(text).iter().filter(|t| t.k != K::Comment).map(|t| (text[t.s..t.e].to_ascii_lowercase(), place(t))).collect()
        };
        let (a, b) = (words(src), words(out));
        let mut found = Vec::new();
        let (mut i, mut j) = (0, 0);
        while i < a.len() && j < b.len() {
            let (pairs, to) = in_step(&a[i..], &b[j..], |x, y| x.0 == y.0);
            found.extend(pairs.into_iter().map(|(x, y)| (b[j + y].1, a[i + x].1)));
            (i, j) = (i + to.0, j + to.1);
        }
        Origins { words: found }
    }

    /// The place in the text read of one in the text written.
    pub(crate) fn place(&self, line: u32, col: u32) -> (u32, u32) {
        let k = self.words.partition_point(|w| w.0 <= (line, col));
        let Some(&((l, c), (line0, col0))) = k.checked_sub(1).and_then(|k| self.words.get(k)) else { return (0, 0) };
        (line0, if l == line { col0 + (col - c) } else { col0 })
    }
}

impl Origins {
    /// The place in the text written of one in the text read: of the word
    /// there, else of the next one on its line, or the one before.
    pub(crate) fn forth(&self, line: u32, col: u32) -> Option<(u32, u32)> {
        let on = |w: &&((u32, u32), (u32, u32))| w.1 .0 == line;
        let after = self.words.partition_point(|w| w.1 <= (line, col));
        let at = after.checked_sub(1).and_then(|k| self.words.get(k)).filter(on);
        at.or_else(|| self.words.get(after).filter(on)).map(|w| w.0)
    }
}

/// The next stretch of two texts with the fewest words added or left out
/// (Myers' greedy diff), up to where they agree for a while again: the pairs
/// that are the same, and how far that is.
fn in_step<T>(a: &[T], b: &[T], same: impl Fn(&T, &T) -> bool) -> (Vec<(usize, usize)>, (usize, usize)) {
    /// As many words the same: back in step.
    const AGREE: usize = 12;
    /// More differences than this in one place: not the same text.
    const MOST: i64 = 600;
    let (n, m) = (a.len() as i64, b.len() as i64);
    // how far in `a` with `d` changes, for each diagonal `k` (the place in
    // `a` less the one in `b`): at `k + d`
    let mut rounds: Vec<Vec<i64>> = Vec::new();
    // where diagonal `k` starts in round `d`: from the one above (a word of
    // `b` more) or below it (one of `a` left out)
    let start = |rounds: &[Vec<i64>], d: i64, k: i64| -> (i64, i64) {
        let Some(last) = rounds.get((d - 1) as usize).filter(|_| d > 0) else { return (0, 0) };
        let at = |k: i64| last.get((k + d - 1) as usize).copied();
        let above = if k < d - 1 { at(k + 1) } else { None };
        let below = if k > 1 - d { at(k - 1) } else { None };
        match (above, below) {
            (Some(x), Some(y)) if x > y => (x, k + 1),
            (Some(x), None) => (x, k + 1),
            (_, Some(y)) => (y + 1, k - 1),
            (None, None) => (0, k),
        }
    };
    for d in 0..=MOST.min(n + m) {
        let mut round = vec![0; (2 * d + 1) as usize];
        for k in (-d..=d).step_by(2) {
            let (from, _) = start(&rounds, d, k);
            let mut x = from;
            while x < n && x - k < m && same(&a[x as usize], &b[(x - k) as usize]) {
                x += 1;
            }
            round[(k + d) as usize] = x;
            let end = x >= n && x - k >= m;
            if !end && x - from < AGREE as i64 {
                continue;
            }
            // back along the way there
            let to = (x.min(n) as usize, (x - k).min(m) as usize);
            let (mut pairs, mut k) = (Vec::new(), k);
            for d in (0..=d).rev() {
                let (from, before) = start(&rounds, d, k);
                pairs.extend((from..x).rev().map(|x| (x as usize, (x - k) as usize)));
                x = if before > k { from } else { from - 1 };
                k = before;
            }
            pairs.reverse();
            return (pairs, to);
        }
        rounds.push(round);
    }
    (Vec::new(), (100, 100))
}

/// Comment text without decoration: banner dashes and spacing don't count.
pub fn normalize_comment(c: &str) -> String {
    c.trim().trim_matches('-').split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Move the items after each section marker into it (up to the next one).
fn group_sections(items: Items) -> Items {
    let is_sec = |n: &Node| n.tpl().map(|t| t.cat == Cat::Section).unwrap_or(false);
    if !items.iter().any(is_sec) {
        return items;
    }
    let mut out: Items = Vec::new();
    for n in items {
        if is_sec(&n) {
            // a blank row before a banner stays: the editor shows the gap
            out.push(n);
        } else if let Some(Node { kind: NodeKind::Block(b), .. }) = out.iter_mut().rev().find(|x| is_sec(x)).filter(|_| true) {
            b.bodies[0].push(n);
        } else {
            out.push(n);
        }
    }
    out
}

fn with_trail(mut n: Node, trail: Option<String>) -> Node {
    if let NodeKind::Block(b) = &mut n.kind {
        b.trail = trail;
    }
    n
}

// -------------------------------------------------------------- design

fn design_item(p: &mut P<'_>) -> Option<Items> {
    if p.is_kw("library") {
        p.i += 1;
        let s = p.until_semi()?;
        return Some(vec![Node::block("library", &[&s], vec![])]);
    }
    if p.is_kw("use") {
        p.i += 1;
        let s = p.until_semi()?;
        return Some(vec![Node::block("use", &[&s], vec![])]);
    }
    if p.is_kw("context") && p.op_at(p.i + 2, ".") {
        p.i += 1;
        let s = p.until_semi()?;
        return Some(vec![Node::block("context", &[&s], vec![])]);
    }
    if p.is_kw("entity") {
        return entity(p, "entity");
    }
    if p.is_kw("architecture") {
        return architecture(p);
    }
    if p.is_kw("package") && !p.kw_at(p.i + 1, "body") {
        p.i += 1;
        let name = p.word()?;
        p.expect_kw("is")?;
        if p.is_kw("new") {
            return None;
        }
        let trail = p.same_line_comment();
        let decls = p.items(Ctx::Decl, &|p| p.is_kw("end"), decl_item);
        p.end_stmt("package")?;
        return Some(vec![with_trail(Node::block("package", &[&name], vec![decls]), trail)]);
    }
    if p.is_kw("package") {
        p.i += 2;
        let name = p.word()?;
        p.expect_kw("is")?;
        let trail = p.same_line_comment();
        let decls = p.items(Ctx::Decl, &|p| p.is_kw("end"), decl_item);
        p.expect_kw("end")?;
        if p.opt_kw("package") {
            p.expect_kw("body")?;
        }
        if !p.is_op(";") {
            p.word()?;
        }
        p.expect_op(";")?;
        return Some(vec![with_trail(Node::block("pkgbody", &[&name], vec![decls]), trail)]);
    }
    None
}

/// An entity, or a component declaration (`word`): the same generics and
/// ports (a component may leave its `is` out).
fn entity(p: &mut P<'_>, word: &str) -> Option<Items> {
    p.expect_kw(word)?;
    let name = p.word()?;
    if word == "component" {
        p.opt_kw("is");
    } else {
        p.expect_kw("is")?;
    }
    let trail = p.same_line_comment();
    let mut gens = Vec::new();
    let mut ports = Vec::new();
    let mut pending: Items = Vec::new();
    loop {
        if p.kind() == Some(K::Comment) {
            let t = p.t[p.i];
            pending.push(comment_node(&p.src[t.s + 2..t.e]));
            p.i += 1;
            continue;
        }
        if p.is_kw("generic") || p.is_kw("port") {
            let generic = p.is_kw("generic");
            p.i += 1;
            p.expect_op("(")?;
            let ctx = if generic { Ctx::Generic } else { Ctx::Port };
            let mut list = std::mem::take(&mut pending);
            list.extend(p.items(ctx, &|p| p.is_op(")"), if generic { generic_item } else { port_item }));
            p.expect_op(")")?;
            p.expect_op(";")?;
            if generic {
                gens = list;
            } else {
                ports = list;
            }
            continue;
        }
        if p.is_kw("end") {
            p.end_stmt(word)?;
            break;
        }
        return None;
    }
    ports.extend(pending);
    Some(vec![with_trail(Node::block(word, &[&name], vec![gens, ports]), trail)])
}

/// The comments inside a list element: rows in front of it.
fn inner_comments(p: &P<'_>, from: usize, to: usize) -> Items {
    (from..to.min(p.t.len())).filter(|&j| p.t[j].k == K::Comment).map(|j| comment_node(&p.src[p.t[j].s + 2..p.t[j].e])).collect()
}

/// One `a, b : in std_logic := '0'` interface element -> one row per name.
fn interface(p: &mut P<'_>, port: bool) -> Option<Items> {
    let end = p.scan(p.i, &|p, j| p.op_at(j, ";") || p.op_at(j, ")"))?;
    let colon = p.scan(p.i, &|p, j| p.op_at(j, ":") || j >= end).filter(|&c| c < end)?;
    let start = p.i;
    let mut names_from = p.i;
    if ["signal", "constant", "variable"].iter().any(|w| p.kw_at(names_from, w)) {
        names_from += 1;
    }
    let names: Vec<String> = p.text(names_from, colon).split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect();
    let mut j = colon + 1;
    j = code_at(p, j);
    let mode = if port && ["in", "out", "inout", "buffer", "linkage"].iter().any(|m| p.kw_at(j, m)) {
        j += 1;
        p.txt(j - 1).to_ascii_lowercase()
    } else {
        "in".to_string()
    };
    if port && p.kw_at(j, "bus") {
        return None;
    }
    let assign = p.scan(j, &|p, k| p.op_at(k, ":=") || k >= end).filter(|&a| a < end);
    let ty = p.text(j, assign.unwrap_or(end));
    let default = assign.map(|a| p.expr(a + 1, end)).unwrap_or_default();
    if p.op_at(end, ";") {
        p.i = end + 1;
    } else {
        p.settle(end);
    }
    if names.is_empty() || ty.is_empty() {
        return None;
    }
    let mut out = inner_comments(p, start, p.i.min(end));
    out.extend(names.iter().map(|n| if port { Node::block("port", &[n, &mode, &ty, &default], vec![]) } else { Node::block("generic", &[n, &ty, &default], vec![]) }));
    Some(out)
}

fn port_item(p: &mut P<'_>) -> Option<Items> {
    interface(p, true)
}

fn generic_item(p: &mut P<'_>) -> Option<Items> {
    interface(p, false)
}

/// A parameter of a function or procedure: `[class] a, b : [mode] type
/// [:= default]`, one row per name (what is not written stays unwritten).
fn param_item(p: &mut P<'_>) -> Option<Items> {
    let end = p.scan(p.i, &|p, j| p.op_at(j, ";") || p.op_at(j, ")"))?;
    let colon = p.scan(p.i, &|p, j| p.op_at(j, ":") || j >= end).filter(|&c| c < end)?;
    let one_of = |j: usize, words: &[&str]| words.iter().find(|w| p.kw_at(j, w)).map(|w| w.to_string());
    let start = p.i;
    let mut from = p.i;
    let class = one_of(from, &["signal", "constant", "variable", "file"]).unwrap_or_default();
    from += usize::from(!class.is_empty());
    let names: Vec<String> = p.text(from, colon).split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect();
    let mut j = code_at(p, colon + 1);
    let mode = one_of(j, &["in", "out", "inout"]).unwrap_or_default();
    j += usize::from(!mode.is_empty());
    let assign = p.scan(j, &|p, k| p.op_at(k, ":=") || k >= end).filter(|&a| a < end);
    let ty = p.text(j, assign.unwrap_or(end));
    let default = assign.map(|a| p.expr(a + 1, end)).unwrap_or_default();
    if p.op_at(end, ";") {
        p.i = end + 1;
    } else {
        p.settle(end);
    }
    if names.is_empty() || ty.is_empty() || p.kw_at(end - 1, "bus") {
        return None;
    }
    let mut out = inner_comments(p, start, p.i.min(end));
    out.extend(names.iter().map(|n| Node::block("param", &[&class, n, &mode, &ty, &default], vec![])));
    Some(out)
}

/// A function or procedure, with a body or (`…;`) only declared.
fn subprogram(p: &mut P<'_>) -> Option<Items> {
    let purity = ["pure", "impure"].into_iter().find(|w| p.is_kw(w)).unwrap_or("");
    p.i += usize::from(!purity.is_empty());
    let func = p.opt_kw("function");
    if !func {
        p.expect_kw("procedure")?;
    }
    p.skip_comments();
    // a name, or an operator (`function "+"`)
    let name = matches!(p.kind()?, K::Word | K::Str).then(|| p.txt(p.i).to_string())?;
    p.i += 1;
    let mut trail = p.same_line_comment();
    let mut params = Vec::new();
    if p.is_op("(") {
        p.i += 1;
        trail = trail.or_else(|| p.same_line_comment());
        params = p.items(Ctx::Param, &|p| p.is_op(")"), param_item);
        p.expect_op(")")?;
    }
    let mut ret = String::new();
    if func {
        p.expect_kw("return")?;
        let e = p.scan(p.i, &|p, j| p.op_at(j, ";") || p.kw_at(j, "is"))?;
        ret = p.text(p.i, e);
        p.i = e;
    }
    let head: Vec<&str> = if func { vec![purity, &name, &ret] } else { vec![&name] };
    if p.is_op(";") {
        p.i += 1;
        return Some(vec![with_trail(Node::block(if func { "funcdecl" } else { "procdecl" }, &head, vec![params]), trail)]);
    }
    p.expect_kw("is")?;
    if p.is_kw("new") {
        return None;
    }
    trail = trail.or_else(|| p.same_line_comment());
    let decls = p.items(Ctx::Decl, &|p| p.is_kw("begin"), decl_item);
    p.expect_kw("begin")?;
    let stmts = p.items(Ctx::Sequential, &|p| p.is_kw("end"), seq_item);
    p.expect_kw("end")?;
    let word = if func { "function" } else { "procedure" };
    p.opt_kw(word);
    if !p.is_op(";") {
        p.i += 1;
    }
    p.expect_op(";")?;
    Some(vec![with_trail(Node::block(word, &head, vec![params, decls, stmts]), trail)])
}

/// `a, b : type;` of a record: one row per name.
fn element_item(p: &mut P<'_>) -> Option<Items> {
    let end = p.scan(p.i, &|p, j| p.op_at(j, ";"))?;
    let colon = p.scan(p.i, &|p, j| p.op_at(j, ":") || j >= end).filter(|&c| c < end)?;
    let ty = p.text(colon + 1, end);
    let names: Vec<String> = p.text(p.i, colon).split(',').map(|s| s.trim().to_string()).collect();
    p.i = end + 1;
    if ty.is_empty() || names.iter().any(|n| n.is_empty()) {
        return None;
    }
    Some(names.iter().map(|n| Node::block("element", &[n, &ty], vec![])).collect())
}

fn architecture(p: &mut P<'_>) -> Option<Items> {
    p.expect_kw("architecture")?;
    let name = p.word()?;
    p.expect_kw("of")?;
    let ent = p.word()?;
    p.expect_kw("is")?;
    let trail = p.same_line_comment();
    let decls = p.items(Ctx::Decl, &|p| p.is_kw("begin"), decl_item);
    p.expect_kw("begin")?;
    let stmts = p.items(Ctx::Concurrent, &|p| p.is_kw("end"), conc_item);
    p.end_stmt("architecture")?;
    Some(vec![with_trail(Node::block("architecture", &[&name, &ent], vec![decls, stmts]), trail)])
}

// --------------------------------------------------------- declarations

fn decl_item(p: &mut P<'_>) -> Option<Items> {
    for kw in ["signal", "constant", "variable"] {
        if p.is_kw(kw) {
            p.i += 1;
            let end = p.scan(p.i, &|p, j| p.op_at(j, ";"))?;
            let colon = p.scan(p.i, &|p, j| p.op_at(j, ":") || j >= end).filter(|&c| c < end)?;
            let names: Vec<String> = p.text(p.i, colon).split(',').map(|s| s.trim().to_string()).collect();
            let assign = p.scan(colon + 1, &|p, k| p.op_at(k, ":=") || k >= end).filter(|&a| a < end);
            if p.kw_at(colon + 1, "shared") {
                return None;
            }
            let ty = p.text(colon + 1, assign.unwrap_or(end));
            let init = assign.map(|a| p.expr(a + 1, end)).unwrap_or_default();
            if kw == "constant" && init.is_empty() {
                return None; // deferred constant: keep raw
            }
            p.i = end + 1;
            return Some(names.iter().map(|n| Node::block(kw, &[n, &ty, &init], vec![])).collect());
        }
    }
    if p.is_kw("alias") {
        // alias name [: subtype] is target;  (a character or operator alias stays text)
        let end = p.scan(p.i, &|p, j| p.op_at(j, ";"))?;
        let is = p.scan(p.i + 1, &|p, j| p.kw_at(j, "is") || j >= end).filter(|&j| j < end)?;
        let colon = p.scan(p.i + 1, &|p, j| p.op_at(j, ":") || j >= is).filter(|&c| c < is);
        let name = p.text(p.i + 1, colon.unwrap_or(is));
        let ty = colon.map(|c| p.text(c + 1, is)).unwrap_or_default();
        let target = p.text(is + 1, end);
        if name.is_empty() || target.is_empty() || name.starts_with('\'') || name.starts_with('"') || name.contains(' ') {
            return None;
        }
        p.i = end + 1;
        return Some(vec![Node::block("alias", &[&name, &ty, &target], vec![])]);
    }
    if p.is_kw("type") && p.op_at(p.i + 3, "(") && p.kw_at(p.i + 2, "is") {
        let name = p.txt(p.i + 1).to_string();
        let open = p.i + 3;
        let close = p.scan(open + 1, &|p, j| p.op_at(j, ")"))?;
        if !p.op_at(close + 1, ";") {
            return None;
        }
        let lits = p.expr(open + 1, close);
        p.i = close + 2;
        return Some(vec![Node::block("type", &[&name, &lits], vec![])]);
    }
    if p.is_kw("type") && p.kw_at(p.i + 2, "is") && p.kw_at(p.i + 3, "record") {
        let name = p.txt(p.i + 1).to_string();
        p.i += 4;
        let trail = p.same_line_comment();
        let elements = p.items(Ctx::Record, &|p| p.is_kw("end"), element_item);
        p.end_stmt("record")?;
        return Some(vec![with_trail(Node::block("record", &[&name], vec![elements]), trail)]);
    }
    if p.is_kw("type") && p.kw_at(p.i + 2, "is") && p.kw_at(p.i + 3, "array") && p.op_at(p.i + 4, "(") {
        let name = p.txt(p.i + 1).to_string();
        let close = p.scan(p.i + 5, &|p, j| p.op_at(j, ")"))?;
        let end = p.scan(close + 1, &|p, j| p.op_at(j, ";"))?;
        if !p.kw_at(close + 1, "of") {
            return None;
        }
        let (range, element) = (p.text(p.i + 5, close), p.text(close + 2, end));
        p.i = end + 1;
        return Some(vec![Node::block("arraytype", &[&name, &range, &element], vec![])]);
    }
    if p.is_kw("subtype") && p.kw_at(p.i + 2, "is") {
        let name = p.txt(p.i + 1).to_string();
        p.i += 3;
        let ty = p.until_semi()?;
        return Some(vec![Node::block("subtype", &[&name, &ty], vec![])]);
    }
    if p.is_kw("attribute") {
        return attribute(p);
    }
    if p.is_kw("component") {
        return entity(p, "component");
    }
    if ["function", "procedure", "pure", "impure"].iter().any(|w| p.is_kw(w)) {
        return subprogram(p);
    }
    if p.is_kw("use") {
        p.i += 1;
        let s = p.until_semi()?;
        return Some(vec![Node::block("use", &[&s], vec![])]);
    }
    None
}

/// `attribute a : string;`, `attribute a of x : signal is "…";`
fn attribute(p: &mut P<'_>) -> Option<Items> {
    let name = p.txt(p.i + 1).to_string();
    let end = p.scan(p.i, &|p, j| p.op_at(j, ";"))?;
    let of = p.i + 2;
    let node = if p.op_at(of, ":") {
        Node::block("attrdecl", &[&name, &p.text(of + 1, end)], vec![])
    } else if p.kw_at(of, "of") {
        let colon = p.scan(of, &|p, j| p.op_at(j, ":") || j >= end).filter(|&c| c < end)?;
        if !p.kw_at(colon + 2, "is") {
            return None;
        }
        let class = p.txt(colon + 1).to_ascii_lowercase();
        Node::block("attribute", &[&name, &p.text(of + 1, colon), &class, &p.expr(colon + 3, end)], vec![])
    } else {
        return None;
    };
    p.i = end + 1;
    Some(vec![node])
}

// ---------------------------------------------------- concurrent region

fn conc_item(p: &mut P<'_>) -> Option<Items> {
    let label = (p.kind() == Some(K::Word) && p.op_at(p.i + 1, ":")).then(|| p.txt(p.i).to_string());
    if let Some(l) = &label {
        if p.kw_at(p.i + 2, "process") {
            p.i += 2;
            return process(p, l);
        }
        if p.kw_at(p.i + 2, "entity") || p.kw_at(p.i + 2, "component") {
            p.i += 2;
            return instance(p, l);
        }
        if p.kw_at(p.i + 2, "for") || p.kw_at(p.i + 2, "if") {
            p.i += 2;
            return generate(p, l);
        }
        if maps_after_name(p, p.i + 2) {
            p.i += 2;
            return instance(p, l);
        }
        return None;
    }
    if p.is_kw("process") {
        return process(p, "");
    }
    if p.is_kw("assert") {
        return assert_stmt(p);
    }
    if p.is_kw("with") {
        return selected(p);
    }
    call(p).or_else(|| assignment(p, false))
}

/// `with s select y <= a when "00", b when others;`
fn selected(p: &mut P<'_>) -> Option<Items> {
    p.i += 1;
    let sel = p.scan(p.i, &|p, j| p.kw_at(j, "select"))?;
    let selector = p.expr(p.i, sel);
    // (`select?`)
    let op = p.scan(sel + 1, &|p, j| p.op_at(j, "<=") || p.op_at(j, "?") || p.op_at(j, ";")).filter(|&j| p.op_at(j, "<="))?;
    let target = p.text(sel + 1, op);
    p.i = op + 1;
    let mut first = choice_item(p)?;
    let NodeKind::Block(first) = first.pop()?.kind else { return None };
    let trail = p.same_line_comment();
    let mut rows = p.items(Ctx::Choice, &|p| p.is_op(";"), choice_item);
    p.expect_op(";")?;
    if rows.is_empty() {
        let node = Node::block("select", &[&selector, &target, &first.fields[0], &first.fields[1]], vec![vec![]]);
        return Some(vec![with_trail(node, trail)]);
    }
    if let Some(Node { kind: NodeKind::Block(b), .. }) = rows.last_mut().filter(|n| block_of(n, "choice").is_some_and(|b| b.trail.is_none())) {
        b.trail = p.same_line_comment();
    }
    if rows.iter().any(|n| matches!(&n.kind, NodeKind::Raw(s) if !s.trim().is_empty())) {
        return None;
    }
    Some(vec![with_trail(Node::block("select", &[&selector, &target, &first.fields[0], &first.fields[1]], vec![rows]), trail)])
}

/// `value when choice` up to its `,` (consumed) or the `;`.
fn choice_item(p: &mut P<'_>) -> Option<Items> {
    let end = p.scan(p.i, &|p, j| p.op_at(j, ",") || p.op_at(j, ";"))?;
    let when = p.scan(p.i, &|p, j| p.kw_at(j, "when") || j >= end).filter(|&w| w < end)?;
    let (value, choice) = (p.expr(p.i, when), p.expr(when + 1, end));
    if p.op_at(end, ",") {
        p.i = end + 1;
    } else {
        p.settle(end);
    }
    (!value.is_empty() && !choice.is_empty() && !value.to_ascii_lowercase().contains(" after ")).then(|| vec![Node::block("choice", &[&value, &choice], vec![])])
}

/// `name generic map` / `lib.name port map` at `j`: an instance without the
/// word `component`.
fn maps_after_name(p: &P<'_>, j: usize) -> bool {
    let name = |j: usize| p.t.get(j).is_some_and(|t| t.k == K::Word) && !crate::highlight::is_keyword(p.txt(j));
    let after = if p.op_at(j + 1, ".") && name(j + 2) { j + 3 } else { j + 1 };
    name(j) && (p.kw_at(after, "generic") || p.kw_at(after, "port")) && p.kw_at(after + 1, "map")
}

/// `name;`, `lib.pkg.name (a, b => c);`
fn call(p: &mut P<'_>) -> Option<Items> {
    let word = |j: usize| p.t.get(j).is_some_and(|t| t.k == K::Word) && !crate::highlight::is_keyword(p.txt(j));
    let mut j = p.i;
    while word(j) && p.op_at(j + 1, ".") {
        j += 2;
    }
    if !word(j) {
        return None;
    }
    let name = p.text(p.i, j + 1);
    let mut args = String::new();
    if p.op_at(j + 1, "(") {
        let close = p.scan(j + 2, &|p, k| p.op_at(k, ")"))?;
        args = p.expr(j + 2, close);
        // (`f();` is no VHDL)
        if args.is_empty() {
            return None;
        }
        j = close;
    }
    if !p.op_at(j + 1, ";") {
        return None;
    }
    p.i = j + 2;
    Some(vec![Node::block("call", &[&name, &args], vec![])])
}

/// `assert c report m severity s;`
fn assert_stmt(p: &mut P<'_>) -> Option<Items> {
    p.i += 1;
    let end = p.scan(p.i, &|p, j| p.op_at(j, ";"))?;
    let sev = p.scan(p.i, &|p, j| p.kw_at(j, "severity") || j >= end).unwrap_or(end).min(end);
    let msg = p.scan(p.i, &|p, j| p.kw_at(j, "report") || j >= sev).unwrap_or(sev).min(sev);
    let level = if sev < end { p.text(sev + 1, end).to_ascii_lowercase() } else { String::new() };
    let text = if msg < sev { p.expr(msg + 1, sev) } else { String::new() };
    let node = Node::block("assert", &[&p.expr(p.i, msg), &text, &level], vec![]);
    p.i = end + 1;
    Some(vec![node])
}

/// `target <= value;` / `target := value;`, `target <= a when c else b;`
/// (no `with … select`, no conditional `:=`).
fn assignment(p: &mut P<'_>, seq: bool) -> Option<Items> {
    // `loop x := …`, `with s select …`: another statement
    if p.kind() == Some(K::Word) && crate::highlight::is_keyword(p.txt(p.i)) {
        return None;
    }
    let end = p.scan(p.i, &|p, j| p.op_at(j, ";"))?;
    let op = p.scan(p.i, &|p, j| p.op_at(j, "<=") || (seq && p.op_at(j, ":=")) || j >= end).filter(|&o| o < end)?;
    let when = p.scan(op + 1, &|p, j| p.kw_at(j, "when") || j >= end).filter(|&w| w < end);
    if let Some(when) = when {
        return conditional(p, op, when, end);
    }
    let other = |p: &P<'_>, j: usize| ["when", "else", "select", "after", "transport", "reject", "inertial", "force", "release"].iter().any(|w| p.kw_at(j, w));
    // `x <= v after t;`: one of them
    if let Some(after) = (op..end).find(|&j| other(p, j)).filter(|&j| p.kw_at(j, "after") && p.op_at(op, "<=")) {
        if (after + 1..end).any(|j| other(p, j)) || p.scan(op + 1, &|p, j| p.op_at(j, ",") || j >= end) != Some(end) {
            return None;
        }
        let node = Node::block("delayed", &[&p.text(p.i, op), &p.expr(op + 1, after), &p.expr(after + 1, end)], vec![]);
        p.i = end + 1;
        return Some(vec![node]);
    }
    if (op..end).any(|j| other(p, j)) {
        return None;
    }
    let target = p.text(p.i, op);
    let value = p.expr(op + 1, end);
    let id = if p.op_at(op, ":=") { "varassign" } else { "assign" };
    p.i = end + 1;
    Some(vec![Node::block(id, &[&target, &value], vec![])])
}

/// `target <= value when c else value when c else value;`, the first `when`
/// at `when`. One condition on one line is a row of its own; otherwise a row
/// per branch, as it is written.
fn conditional(p: &mut P<'_>, op: usize, when: usize, end: usize) -> Option<Items> {
    if (op..end).any(|j| ["select", "transport", "reject", "inertial", "force", "release"].iter().any(|w| p.kw_at(j, w))) {
        return None;
    }
    let target = p.text(p.i, op);
    let value = p.expr(op + 1, when);
    let els = p.scan(when + 1, &|p, j| p.kw_at(j, "else") || j >= end).unwrap_or(end).min(end);
    let cond = p.expr(when + 1, els);
    let line = p.t[p.i].line;
    let more = els < end && p.scan(els + 1, &|p, j| p.kw_at(j, "when") || j >= end).is_some_and(|j| j < end);
    let var = p.op_at(op, ":=");
    if var && (more || p.t[end].line != line) {
        return None;
    }
    if els >= end || (!more && p.t[end].line == line) {
        let other = if els < end { p.expr(els + 1, end) } else { String::new() };
        if els < end && other.is_empty() {
            return None;
        }
        p.i = end + 1;
        return Some(vec![Node::block(if var { "condvar" } else { "condassign" }, &[&target, &value, &cond, &other], vec![])]);
    }
    p.i = els + 1;
    let trail = p.same_line_comment();
    let mut rows = p.items(Ctx::Branch, &|p| p.is_op(";"), branch_item);
    p.expect_op(";")?;
    // `c;  -- comment`: of the last branch
    if let Some(Node { kind: NodeKind::Block(b), .. }) = rows.last_mut().filter(|n| block_of(n, "branch").is_some_and(|b| b.trail.is_none())) {
        b.trail = p.same_line_comment();
    }
    if rows.iter().any(|n| matches!(&n.kind, NodeKind::Raw(s) if !s.trim().is_empty())) {
        return None;
    }
    // the last one, and only that one, has no condition
    let conds: Vec<bool> = rows.iter().filter_map(|n| block_of(n, "branch")).map(|b| !b.fields[1].is_empty()).collect();
    if conds.is_empty() || conds[..conds.len() - 1].contains(&false) {
        return None;
    }
    Some(vec![with_trail(Node::block("condlist", &[&target, &value, &cond], vec![rows]), trail)])
}

/// `value [when condition]` up to its `else` (consumed) or the `;`.
fn branch_item(p: &mut P<'_>) -> Option<Items> {
    let end = p.scan(p.i, &|p, j| p.kw_at(j, "else") || p.op_at(j, ";"))?;
    let when = p.scan(p.i, &|p, j| p.kw_at(j, "when") || j >= end).unwrap_or(end).min(end);
    let value = p.expr(p.i, when);
    let cond = if when < end { p.expr(when + 1, end) } else { String::new() };
    if p.kw_at(end, "else") {
        p.i = end + 1;
    } else {
        p.settle(end);
    }
    (!value.is_empty()).then(|| vec![Node::block("branch", &[&value, &cond], vec![])])
}

/// The words a declaration starts with (a generate's declarative part, as
/// opposed to its statements, which never do).
const DECL_WORDS: &[&str] = &["signal", "constant", "variable", "shared", "type", "subtype", "component", "attribute", "function", "procedure", "impure", "pure", "alias", "file", "use", "group", "disconnect"];

/// The first token from `j` that is not a comment.
fn code_at(p: &P<'_>, mut j: usize) -> usize {
    while p.t.get(j).map(|t| t.k == K::Comment).unwrap_or(false) {
        j += 1;
    }
    j
}

/// A generate's declarations and `begin`, when it has them (none: empty).
/// `begin` without declarations has no block form: None, kept as text.
fn gen_decls(p: &mut P<'_>) -> Option<Items> {
    let j = code_at(p, p.i);
    if p.kw_at(j, "begin") {
        return None;
    }
    if !DECL_WORDS.iter().any(|w| p.kw_at(j, w)) {
        return Some(Vec::new());
    }
    let decls = p.items(Ctx::Decl, &|p| p.is_kw("begin"), decl_item);
    p.expect_kw("begin")?;
    Some(decls)
}

/// `label : for i in r generate` / `label : if c generate … [else generate …]
/// end generate [label];` (no alternative labels).
fn generate(p: &mut P<'_>, label: &str) -> Option<Items> {
    let is_for = p.is_kw("for");
    p.i += 1;
    let gen = p.scan(p.i, &|p, j| p.kw_at(j, "generate"))?;
    let fields: Vec<String> = if is_for {
        let inn = p.scan(p.i, &|p, j| p.kw_at(j, "in") || j >= gen).filter(|&k| k < gen)?;
        vec![label.to_string(), p.text(p.i, inn), p.text(inn + 1, gen)]
    } else {
        vec![label.to_string(), p.expr(p.i, gen)]
    };
    if fields.iter().any(|f| f.is_empty()) {
        return None;
    }
    p.i = gen + 1;
    let trail = p.same_line_comment();
    let decls = gen_decls(p)?;
    let stmts = p.items(Ctx::Concurrent, &|p| p.is_kw("end") || (!is_for && (p.is_kw("else") || p.is_kw("elsif"))), conc_item);
    let mut bodies = vec![decls, stmts];
    if !is_for {
        let mut other = Vec::new();
        let mut elsifs = p.comments();
        while p.is_kw("elsif") {
            p.i += 1;
            let gen = p.scan(p.i, &|p, j| p.kw_at(j, "generate"))?;
            let cond = p.expr(p.i, gen);
            p.i = gen + 1;
            let trail = p.same_line_comment();
            let decls = gen_decls(p)?;
            let body = p.items(Ctx::Concurrent, &|p| ["end", "else", "elsif"].iter().any(|w| p.is_kw(w)), conc_item);
            elsifs.push(with_trail(Node::block("elsifgen", &[&cond], vec![decls, body]), trail));
            elsifs.extend(p.comments());
        }
        if p.is_kw("else") {
            p.i += 1;
            if !p.is_kw("generate") {
                return None;
            }
            p.i += 1;
            let trail = p.same_line_comment();
            let decls = gen_decls(p)?;
            other = p.items(Ctx::Concurrent, &|p| p.is_kw("end"), conc_item);
            // (one that is empty has no row to show it by)
            if trail.is_some() || !decls.is_empty() || other.is_empty() {
                elsifs.push(with_trail(Node::block("elsegen", &[], vec![decls, std::mem::take(&mut other)]), trail));
            }
        }
        bodies.extend([elsifs, other]);
    }
    p.end_stmt("generate")?;
    let f: Vec<&str> = fields.iter().map(|s| s.as_str()).collect();
    Some(vec![with_trail(Node::block(if is_for { "forgen" } else { "ifgen" }, &f, bodies), trail)])
}

fn process(p: &mut P<'_>, label: &str) -> Option<Items> {
    p.expect_kw("process")?;
    let mut sens = String::new();
    if p.is_op("(") {
        let close = p.scan(p.i + 1, &|p, j| p.op_at(j, ")"))?;
        sens = p.text(p.i + 1, close);
        p.i = close + 1;
    }
    p.opt_kw("is");
    let trail = p.same_line_comment();
    let decls = p.items(Ctx::Decl, &|p| p.is_kw("begin"), decl_item);
    p.expect_kw("begin")?;
    let stmts = p.items(Ctx::Sequential, &|p| p.is_kw("end"), seq_item);
    p.expect_kw("end")?;
    p.opt_kw("postponed");
    p.expect_kw("process")?;
    p.skip_comments();
    if p.kind() == Some(K::Word) {
        p.i += 1;
    }
    p.expect_op(";")?;
    if let Some(n) = as_seqproc(label, &sens, &decls, &stmts) {
        return Some(vec![with_trail(n, trail)]);
    }
    Some(vec![with_trail(Node::block("process", &[label, &sens], vec![decls, stmts]), trail)])
}

/// The clocked-process pattern, in `process (clk)` or `process (all)`:
///   if rising_edge(clk) then if (rst = '0' / '1') then A else B end if; end if;
fn as_seqproc(label: &str, sens: &str, decls: &Items, stmts: &Items) -> Option<Node> {
    let real: Vec<&Node> = stmts.iter().filter(|n| !matches!(&n.kind, NodeKind::Raw(s) if s.trim().is_empty())).collect();
    let [outer] = real.as_slice() else { return None };
    let ob = block_of(outer, "if")?;
    let clk = ob.fields[0].trim().strip_prefix("rising_edge(")?.strip_suffix(')')?.trim().to_string();
    let all = sens.trim().eq_ignore_ascii_case("all");
    if !(all || sens.trim().eq_ignore_ascii_case(&clk)) || !ob.bodies[1].is_empty() || !ob.bodies[2].is_empty() || ob.trail.is_some() {
        return None;
    }
    let inner_real: Vec<&Node> = ob.bodies[0].iter().filter(|n| !matches!(&n.kind, NodeKind::Raw(s) if s.trim().is_empty())).collect();
    let [inner] = inner_real.as_slice() else { return None };
    let ib = block_of(inner, "if")?;
    let cond = ib.fields[0].trim();
    let cond = cond.strip_prefix('(').and_then(|c| c.strip_suffix(')')).unwrap_or(cond);
    let (rst, lvl) = cond.split_once('=')?;
    let lvl = lvl.trim();
    // both paths: an `if` without `else` is not a reset (and the block
    // always writes its `else`)
    let normal = ib.bodies[2].iter().any(|n| !matches!(&n.kind, NodeKind::Raw(s) if s.trim().is_empty()));
    if !(lvl == "'0'" || lvl == "'1'") || rst.contains(['<', '>', '/']) || ib.bodies[1].iter().any(|n| n.tpl().is_none_or(|t| !template::is_comment(t))) || !normal || ib.trail.is_some() {
        return None;
    }
    Some(Node::block(if all { "seqproc_all" } else { "seqproc" }, &[label, &clk, rst.trim(), lvl], vec![decls.clone(), [&ib.bodies[0][..], &ib.bodies[1]].concat(), ib.bodies[2].clone()]))
}

fn block_of<'n>(n: &'n Node, id: &str) -> Option<&'n Block> {
    match &n.kind {
        NodeKind::Block(b) if b.tpl == id => Some(b),
        _ => None,
    }
}

fn instance(p: &mut P<'_>, label: &str) -> Option<Items> {
    let id = if p.is_kw("component") {
        "compinst"
    } else if p.is_kw("entity") {
        "instance"
    } else {
        "plaininst"
    };
    p.i += usize::from(id != "plaininst");
    let mut name = p.word()?;
    if p.is_op(".") {
        p.i += 1;
        let unit = p.word()?;
        // (`work.` is what an entity instance has by itself)
        name = if id == "instance" && name.eq_ignore_ascii_case("work") { unit } else { format!("{name}.{unit}") };
    } else if id == "instance" {
        return None;
    }
    // `entity work.x(rtl)`: the architecture
    if id == "instance" && p.is_op("(") && p.op_at(p.i + 2, ")") {
        name = format!("{name}({})", p.txt(p.i + 1));
        p.i += 3;
    }
    if p.is_op("(") || p.is_op(".") {
        return None;
    }
    let trail = p.same_line_comment();
    let mut gens = Vec::new();
    if p.opt_kw("generic") {
        p.expect_kw("map")?;
        p.expect_op("(")?;
        gens = p.items(Ctx::Assoc, &|p| p.is_op(")"), assoc_item);
        p.expect_op(")")?;
    }
    p.expect_kw("port")?;
    p.expect_kw("map")?;
    p.expect_op("(")?;
    let ports = p.items(Ctx::Assoc, &|p| p.is_op(")"), assoc_item);
    p.expect_op(")")?;
    p.expect_op(";")?;
    Some(vec![with_trail(Node::block(id, &[label, &name], vec![gens, ports]), trail)])
}

fn assoc_item(p: &mut P<'_>) -> Option<Items> {
    let end = p.scan(p.i, &|p, j| p.op_at(j, ",") || p.op_at(j, ")"))?;
    let arrow = p.scan(p.i, &|p, j| p.op_at(j, "=>") || j >= end).filter(|&a| a < end)?;
    let formal = p.text(p.i, arrow);
    let actual = p.expr(arrow + 1, end);
    if p.op_at(end, ",") {
        p.i = end + 1;
    } else {
        p.settle(end);
    }
    Some(vec![Node::block("assoc", &[&formal, &actual], vec![])])
}

// ---------------------------------------------------- sequential region

fn seq_item(p: &mut P<'_>) -> Option<Items> {
    let mut label = String::new();
    if p.kind() == Some(K::Word) && p.op_at(p.i + 1, ":") {
        // labelled loops; other labelled sequential statements stay raw
        if !["for", "while", "loop"].iter().any(|w| p.kw_at(p.i + 2, w)) {
            return None;
        }
        label = p.txt(p.i).to_string();
        p.i += 2;
    }
    if p.is_kw("while") {
        p.i += 1;
        let lp = p.scan(p.i, &|p, j| p.kw_at(j, "loop"))?;
        let cond = p.expr(p.i, lp);
        p.i = lp + 1;
        let trail = p.same_line_comment();
        let body = p.items(Ctx::Sequential, &|p| p.is_kw("end"), seq_item);
        p.end_stmt("loop")?;
        return Some(vec![with_trail(Node::block("while", &[&label, &cond], vec![body]), trail)]);
    }
    if p.is_kw("loop") {
        p.i += 1;
        let trail = p.same_line_comment();
        let body = p.items(Ctx::Sequential, &|p| p.is_kw("end"), seq_item);
        p.end_stmt("loop")?;
        return Some(vec![with_trail(Node::block("loop", &[&label], vec![body]), trail)]);
    }
    if !label.is_empty() && !p.is_kw("for") {
        return None;
    }
    if p.is_kw("if") {
        return if_stmt(p);
    }
    if p.is_kw("case") {
        return case_stmt(p);
    }
    if p.is_kw("for") {
        p.i += 1;
        let var = p.word()?;
        p.expect_kw("in")?;
        let lp = p.scan(p.i, &|p, j| p.kw_at(j, "loop"))?;
        let range = p.text(p.i, lp);
        p.i = lp + 1;
        let trail = p.same_line_comment();
        let body = p.items(Ctx::Sequential, &|p| p.is_kw("end"), seq_item);
        p.end_stmt("loop")?;
        return Some(vec![with_trail(Node::block("for", &[&label, &var, &range], vec![body]), trail)]);
    }
    if p.is_kw("wait") {
        p.i += 1;
        let end = p.scan(p.i, &|p, j| p.op_at(j, ";"))?;
        let (mut until, mut forr) = (String::new(), String::new());
        if p.kw_at(p.i, "on") {
            return None;
        }
        if p.kw_at(p.i, "until") {
            let f = p.scan(p.i + 1, &|p, j| p.kw_at(j, "for") || j >= end).unwrap_or(end).min(end);
            until = p.expr(p.i + 1, f);
            if f < end {
                forr = p.text(f + 1, end);
            }
        } else if p.kw_at(p.i, "for") {
            forr = p.text(p.i + 1, end);
        } else if p.i != end {
            return None;
        }
        p.i = end + 1;
        return Some(vec![Node::block("wait", &[&until, &forr], vec![])]);
    }
    if p.is_kw("report") {
        p.i += 1;
        let end = p.scan(p.i, &|p, j| p.op_at(j, ";"))?;
        let sev = p.scan(p.i, &|p, j| p.kw_at(j, "severity") || j >= end).filter(|&s| s < end);
        let msg = p.expr(p.i, sev.unwrap_or(end));
        let level = sev.map(|s| p.text(s + 1, end).to_ascii_lowercase()).unwrap_or_default();
        p.i = end + 1;
        return Some(vec![Node::block("report", &[&msg, &level], vec![])]);
    }
    if p.is_kw("return") {
        p.i += 1;
        let end = p.scan(p.i, &|p, j| p.op_at(j, ";"))?;
        let v = p.expr(p.i, end);
        p.i = end + 1;
        return Some(vec![Node::block("return", &[&v], vec![])]);
    }
    if p.is_kw("null") {
        return None;
    }
    for id in ["exit", "next"] {
        if p.is_kw(id) {
            let end = p.scan(p.i, &|p, j| p.op_at(j, ";"))?;
            let when = p.scan(p.i, &|p, j| p.kw_at(j, "when") || j >= end)?.min(end);
            let cond = if when < end { p.expr(when + 1, end) } else { String::new() };
            let node = Node::block(id, &[&p.text(p.i + 1, when), &cond], vec![]);
            p.i = end + 1;
            return Some(vec![node]);
        }
    }
    if p.is_kw("assert") {
        return assert_stmt(p);
    }
    call(p).or_else(|| assignment(p, true))
}

/// A condition without the () around all of it (the `if` template writes them).
pub fn unparen(c: &str) -> String {
    let t = c.trim();
    if !(t.starts_with('(') && t.ends_with(')')) {
        return t.to_string();
    }
    // the first ( must close at the very end: `(a) and (b)` keeps its own
    let b = t.as_bytes();
    let (mut i, mut depth) = (0usize, 0i32);
    while i < b.len() {
        match b[i] {
            b'"' => {
                i += 1;
                while i < b.len() && b[i] != b'"' {
                    i += 1;
                }
            }
            // a character literal ('(') is not a parenthesis (but the tick of
            // `t'('0')` starts none)
            b'\'' if b.get(i + 2) == Some(&b'\'') && !(i > 0 && (b[i - 1].is_ascii_alphanumeric() || matches!(b[i - 1], b'_' | b')'))) => i += 2,
            b'(' => depth += 1,
            b')' => {
                depth -= 1;
                if depth == 0 && i + 1 < b.len() {
                    return t.to_string();
                }
            }
            _ => {}
        }
        i += 1;
    }
    if depth != 0 {
        return t.to_string();
    }
    t[1..t.len() - 1].trim().to_string()
}

fn if_stmt(p: &mut P<'_>) -> Option<Items> {
    p.expect_kw("if")?;
    let th = p.scan(p.i, &|p, j| p.kw_at(j, "then"))?;
    let cond = unparen(&p.expr(p.i, th));
    p.i = th + 1;
    let trail = p.same_line_comment();
    let branch_end = |p: &P<'_>| p.is_kw("elsif") || p.is_kw("else") || p.is_kw("end");
    let then = p.items(Ctx::Sequential, &branch_end, seq_item);
    let mut elsifs = p.comments();
    while p.opt_kw("elsif") {
        let th = p.scan(p.i, &|p, j| p.kw_at(j, "then"))?;
        let c = unparen(&p.expr(p.i, th));
        p.i = th + 1;
        let tr = p.same_line_comment();
        let body = p.items(Ctx::Sequential, &branch_end, seq_item);
        elsifs.push(with_trail(Node::block("elsif", &[&c], vec![body]), tr));
        elsifs.extend(p.comments());
    }
    let els = if p.opt_kw("else") { p.items(Ctx::Sequential, &|p| p.is_kw("end"), seq_item) } else { Vec::new() };
    p.end_stmt("if")?;
    Some(vec![with_trail(Node::block("if", &[&cond], vec![then, elsifs, els]), trail)])
}

fn case_stmt(p: &mut P<'_>) -> Option<Items> {
    p.expect_kw("case")?;
    let is = p.scan(p.i, &|p, j| p.kw_at(j, "is"))?;
    let sel = p.text(p.i, is);
    p.i = is + 1;
    let trail = p.same_line_comment();
    let alts = p.items(Ctx::CaseAlt, &|p| p.is_kw("end"), when_item);
    p.end_stmt("case")?;
    Some(vec![with_trail(Node::block("case", &[&sel], vec![alts]), trail)])
}

fn when_item(p: &mut P<'_>) -> Option<Items> {
    p.expect_kw("when")?;
    let arrow = p.scan(p.i, &|p, j| p.op_at(j, "=>"))?;
    let choice = p.text(p.i, arrow);
    p.i = arrow + 1;
    let trail = p.same_line_comment();
    let body = p.items(Ctx::Sequential, &|p| p.is_kw("when") || p.is_kw("end"), seq_item);
    Some(vec![with_trail(Node::block("when", &[&choice], vec![body]), trail)])
}

/// Parse a VHDL file into blocks.
pub fn import(src: &str) -> Vec<Node> {
    let mut p = P { src, t: tokenize(src), i: 0 };
    let mut out = p.items(Ctx::Design, &|_| false, design_item);
    for n in &mut out {
        n.normalize();
    }
    out
}

/// Parse a fragment of VHDL that lives in region `ctx` (uncommenting code).
pub fn import_in(ctx: Ctx, src: &str) -> Vec<Node> {
    if matches!(ctx, Ctx::Lpf | Ctx::Sdc | Ctx::Text) {
        return crate::constraints::import(src, ctx.lang());
    }
    let mut p = P { src, t: tokenize(src), i: 0 };
    let item: fn(&mut P<'_>) -> Option<Items> = match ctx {
        Ctx::Design => design_item,
        Ctx::Decl => decl_item,
        Ctx::Concurrent => conc_item,
        Ctx::Sequential => seq_item,
        Ctx::Port => port_item,
        Ctx::Generic => generic_item,
        Ctx::Param => param_item,
        Ctx::Record => element_item,
        Ctx::Branch => branch_item,
        Ctx::Choice => choice_item,
        Ctx::Assoc => assoc_item,
        Ctx::CaseAlt => when_item,
        Ctx::Elsif | Ctx::GenElsif | Ctx::Lpf | Ctx::Sdc | Ctx::Text => |_| None,
    };
    let mut out = p.items(ctx, &|_| false, item);
    for n in &mut out {
        n.normalize();
    }
    out
}

/// (blocks, raw rows) in a tree, for the import report.
pub fn stats(nodes: &[Node]) -> (usize, usize) {
    let (mut b, mut r) = (0, 0);
    fn go(l: &[Node], b: &mut usize, r: &mut usize) {
        for n in l {
            match &n.kind {
                NodeKind::Raw(s) if !s.trim().is_empty() => *r += 1,
                NodeKind::Raw(_) => {}
                NodeKind::Block(bl) => {
                    *b += 1;
                    for c in &bl.bodies {
                        go(c, b, r);
                    }
                }
            }
        }
    }
    go(nodes, &mut b, &mut r);
    (b, r)
}
