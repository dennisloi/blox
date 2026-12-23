//! What changed between two versions of a file, in blocks: `port ready_o
//! added`, `state STOP added`, `the condition of an if`, not lines. Spacing,
//! capitals and the order of declarations are no change; a name that is
//! another one everywhere is one change.

use crate::compile::compile;
use crate::doc::{Block, Doc, Node, NodeKind};
use crate::extract::rows;
use crate::template::{is_comment, Cat, Template};
use crate::app::rename::replace_ident;
use std::collections::{HashMap, HashSet};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sort {
    Added,
    Removed,
    Changed,
    Renamed,
    Moved,
}

impl Sort {
    /// In front of the line.
    pub fn sign(self) -> char {
        match self {
            Sort::Added => '+',
            Sort::Removed => '-',
            Sort::Changed => '~',
            Sort::Renamed => '=',
            Sort::Moved => '^',
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Change {
    pub sort: Sort,
    /// `port ready_o : out std_logic`, `state STOP`, `cnt_s <= …`
    pub what: String,
    /// `mode in → out`, `in state_t`
    pub how: String,
    /// `counter(rtl) › main › when RUN`
    pub within: String,
    /// its block in the new version; of what is no more, the block it was in
    pub at: Option<u64>,
}

impl Change {
    /// `~ port en_i: type std_logic → bit`
    pub fn line(&self) -> String {
        format!("{} {}{}{}", self.sort.sign(), self.what, if self.how.is_empty() { "" } else { ": " }, self.how)
    }
}

fn block(n: &Node) -> Option<&Block> {
    match &n.kind {
        NodeKind::Block(b) => Some(b),
        NodeKind::Raw(_) => None,
    }
}

/// Without what does not count: capitals and spaces outside of `"…"`, `'x'`.
fn plain(text: &str) -> String {
    let c: Vec<char> = text.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    let word = |c: char| c.is_alphanumeric() || c == '_';
    while i < c.len() {
        match c[i] {
            '"' => {
                let end = c[i + 1..].iter().position(|x| *x == '"').map_or(c.len(), |k| i + k + 2);
                out.extend(&c[i..end]);
                i = end;
            }
            '\'' if c.get(i + 2) == Some(&'\'') => {
                out.extend(&c[i..i + 3]);
                i += 3;
            }
            x if x.is_whitespace() => {
                while c.get(i).is_some_and(|x| x.is_whitespace()) {
                    i += 1;
                }
                // (between two words it is what parts them)
                if out.chars().next_back().is_some_and(word) && c.get(i).is_some_and(|x| word(*x)) {
                    out.push(' ');
                }
            }
            x => {
                out.extend(x.to_lowercase());
                i += 1;
            }
        }
    }
    out
}

/// In one line, and not a long one.
fn brief(text: &str) -> String {
    let t = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if t.chars().count() > 70 { t.chars().take(69).collect::<String>() + "…" } else { t }
}

/// `was → is`: of long ones only where they differ, with a word around it.
fn apart(was: &str, is: &str) -> String {
    const LONG: usize = 60;
    let one = |t: &str| -> Vec<char> { t.split_whitespace().collect::<Vec<_>>().join(" ").chars().collect() };
    let (a, b) = (one(was), one(is));
    let text = |c: &[char]| c.iter().collect::<String>();
    if a.len().max(b.len()) <= LONG || a.is_empty() || b.is_empty() {
        let shown = |c: &[char]| if c.is_empty() { "none".to_string() } else { brief(&text(c)) };
        return format!("{} → {}", shown(&a), shown(&b));
    }
    let start = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let end = a[start..].iter().rev().zip(b[start..].iter().rev()).take_while(|(x, y)| x == y).count();
    // (back to the start of a word, a little before it)
    let from = a[..start].iter().rposition(|c| *c == ' ').filter(|i| start - i < 20).map_or(start, |i| i + 1);
    let to = |c: &[char]| c[c.len() - end..].iter().position(|c| *c == ' ').filter(|k| *k < 20).map_or(c.len() - end, |k| c.len() - end + k);
    // (one that is only a piece of the other: as it is)
    if from == to(&a) || from == to(&b) {
        return format!("{} → {}", brief(&text(&a)), brief(&text(&b)));
    }
    let part = |c: &[char]| format!("{}{}{}", if from > 0 { "…" } else { "" }, brief(&text(&c[from..to(c)])), if to(c) < c.len() { "…" } else { "" });
    format!("{} → {}", part(&a), part(&b))
}

/// The first line of what a block compiles to.
fn head(n: &Node) -> String {
    let mut n = n.clone();
    if let NodeKind::Block(b) = &mut n.kind {
        b.trail = None;
    }
    let c = compile(&Doc { root: vec![n.clone()], ..Default::default() });
    // (a value over several lines is one)
    let (from, to) = c.map.get(&n.id).map_or((0, 0), |m| (m.header as usize, m.header_end as usize));
    brief(c.lines.get(from..=to).unwrap_or_default().join(" ").trim_end_matches([',', ';', ' ']))
}

/// How many rows are in it.
fn size(n: &Node) -> usize {
    1 + block(n).map_or(0, |b| b.bodies.iter().flatten().map(size).sum())
}

/// The literals of `(IDLE, RUN)`.
fn literals(text: &str) -> Vec<String> {
    let t = text.trim();
    let t = t.strip_prefix('(').and_then(|t| t.strip_suffix(')')).unwrap_or(t);
    t.split(',').map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).collect()
}

/// What it is known by, among its neighbours.
fn key(n: &Node) -> Option<String> {
    let (b, t) = (block(n)?, n.tpl()?);
    let f = |k: usize| b.fields.get(k).map(|f| plain(f)).filter(|f| !f.is_empty());
    match (t.id, t.cat) {
        ("attribute", _) => Some(format!("{} {}", f(0)?, f(1)?)),
        ("architecture", _) => Some(format!("{} of {}", f(0)?, f(1)?)),
        // the other forms of an assignment have the same target
        ("select", _) => f(1),
        ("case" | "when", _) | ("assoc", _) => f(0),
        ("if" | "elsif", _) => None,
        (_, Cat::Control) => None,
        _ => f(t.name),
    }
}

/// A block of more than one row (its text, what it is), of what came or went.
struct Part {
    text: String,
    head: String,
}

struct Diff {
    /// with the blocks in it, its own first
    out: Vec<(Change, Vec<Part>)>,
    /// names that are others now
    renamed: HashMap<String, String>,
    /// the same, as they are written
    spelled: Vec<(String, String)>,
    /// every field there is, before and after: what tells a new name from
    /// another thing
    before: Vec<String>,
    after: HashSet<String>,
    /// the texts of before with a word; the words there are now
    with: HashMap<String, Vec<usize>>,
    words: HashSet<String>,
    within: Vec<String>,
    at: Option<u64>,
}

fn texts(list: &[Node], out: &mut Vec<String>) {
    for n in list {
        match &n.kind {
            NodeKind::Raw(s) => out.push(plain(s)),
            NodeKind::Block(b) => {
                if n.tpl().is_some_and(|t| !is_comment(t)) {
                    out.extend(b.fields.iter().map(|f| plain(f)).filter(|f| !f.is_empty()));
                }
                b.bodies.iter().for_each(|l| texts(l, out));
            }
        }
    }
}

fn comments(list: &[Node], out: &mut Vec<String>) {
    for n in list {
        let Some(b) = block(n) else { continue };
        if n.tpl().is_some_and(|t| is_comment(t) || t.cat == Cat::Section) {
            out.push(b.fields.join(" ").split_whitespace().collect::<Vec<_>>().join(" "));
        }
        out.extend(b.trail.iter().map(|t| t.trim().to_string()));
        b.bodies.iter().for_each(|l| comments(l, out));
    }
}

/// The words of a text and how often, sorted; what `alike` compares.
fn bag(text: &str) -> Vec<(&str, i32)> {
    let mut w: Vec<&str> = text.split(|c: char| !(c.is_alphanumeric() || c == '_')).filter(|w| !w.is_empty()).collect();
    w.sort_unstable();
    let mut out: Vec<(&str, i32)> = Vec::new();
    for x in w {
        match out.last_mut() {
            Some((l, n)) if *l == x => *n += 1,
            _ => out.push((x, 1)),
        }
    }
    out
}

/// How much two blocks have in common: 1 is all.
fn alike(a: &[(&str, i32)], b: &[(&str, i32)]) -> f64 {
    let (mut i, mut j, mut both) = (0, 0, 0);
    while i < a.len() && j < b.len() {
        match a[i].0.cmp(b[j].0) {
            std::cmp::Ordering::Less => i += 1,
            std::cmp::Ordering::Greater => j += 1,
            std::cmp::Ordering::Equal => {
                both += a[i].1.min(b[j].1);
                (i, j) = (i + 1, j + 1);
            }
        }
    }
    let all: i32 = a.iter().chain(b).map(|x| x.1).sum();
    if all == 0 { 1.0 } else { 2.0 * both as f64 / all as f64 }
}

/// Every word of a text (`f` says what it is now), the rest as it is; not
/// in `"…"` and `'x'`.
fn worded(text: &str, f: &mut dyn FnMut(&str) -> Option<String>) -> String {
    let mut out = String::with_capacity(text.len());
    let word = |c: char| c.is_alphanumeric() || c == '_';
    let mut rest = text;
    while let Some(c) = rest.chars().next() {
        let n = if c == '"' {
            rest[1..].find('"').map_or(rest.len(), |k| k + 2)
        } else if c == '\'' && rest.chars().nth(2) == Some('\'') {
            rest.char_indices().nth(3).map_or(rest.len(), |x| x.0)
        } else if word(c) {
            rest.find(|c| !word(c)).unwrap_or(rest.len())
        } else {
            c.len_utf8()
        };
        let (one, after) = rest.split_at(n);
        match word(c).then(|| f(one)).flatten() {
            Some(new) => out.push_str(&new),
            None => out.push_str(one),
        }
        rest = after;
    }
    out
}

fn words_of(text: &str) -> HashSet<String> {
    let mut out = HashSet::new();
    worded(text, &mut |w| {
        out.insert(w.to_string());
        None
    });
    out
}

/// The longest list of pairs that are the same, in order. (What is the same
/// at both ends is taken first: a file has thousands of rows, a change few.)
fn common(a: &[String], b: &[String]) -> Vec<(usize, usize)> {
    let start = a.iter().zip(b).take_while(|(x, y)| x == y).count();
    let end = a[start..].iter().rev().zip(b[start..].iter().rev()).take_while(|(x, y)| x == y).count();
    let (ma, mb) = (&a[start..a.len() - end], &b[start..b.len() - end]);
    let mut out: Vec<(usize, usize)> = (0..start).map(|i| (i, i)).collect();
    if ma.len() * mb.len() < 4_000_000 {
        let mut t = vec![vec![0u32; mb.len() + 1]; ma.len() + 1];
        for i in (0..ma.len()).rev() {
            for j in (0..mb.len()).rev() {
                t[i][j] = if ma[i] == mb[j] { t[i + 1][j + 1] + 1 } else { t[i + 1][j].max(t[i][j + 1]) };
            }
        }
        let (mut i, mut j) = (0, 0);
        while i < ma.len() && j < mb.len() {
            if ma[i] == mb[j] {
                out.push((start + i, start + j));
                (i, j) = (i + 1, j + 1);
            } else if t[i + 1][j] >= t[i][j + 1] {
                i += 1;
            } else {
                j += 1;
            }
        }
    }
    out.extend((0..end).rev().map(|k| (a.len() - 1 - k, b.len() - 1 - k)));
    out
}

impl Diff {
    fn now(&self, text: &str) -> String {
        let t = plain(text);
        if self.renamed.is_empty() { t } else { worded(&t, &mut |w| self.renamed.get(w).cloned()) }
    }

    /// All a block says; of one of before with the names of now.
    fn whole(&self, n: &Node, old: bool) -> String {
        match &n.kind {
            NodeKind::Raw(s) => if old { self.now(s) } else { plain(s) },
            NodeKind::Block(b) => {
                let fields: Vec<String> = b.fields.iter().map(|f| if old { self.now(f) } else { plain(f) }).collect();
                let mut out = format!("{} {}", b.tpl, fields.join(" | "));
                for l in &b.bodies {
                    let mut all = Vec::new();
                    rows_and_text(l, &mut all);
                    out.push('{');
                    for x in all {
                        out.push_str(&self.whole(x, old));
                        out.push('\n');
                    }
                    out.push('}');
                }
                out
            }
        }
    }

    fn say(&mut self, sort: Sort, what: String, how: String, at: Option<u64>) {
        self.out.push((Change { sort, what, how, within: self.within.join(" › "), at: at.or(self.at) }, Vec::new()));
    }

    fn list(&mut self, old: &[Node], new: &[Node], ordered: bool) {
        let (mut a, mut b) = (Vec::new(), Vec::new());
        rows_and_text(old, &mut a);
        rows_and_text(new, &mut b);
        let mut sa: Vec<String> = a.iter().map(|n| self.whole(n, true)).collect();
        let sb: Vec<String> = b.iter().map(|n| self.whole(n, false)).collect();
        // `pair[j]`: what `b[j]` was
        let mut pair: Vec<Option<usize>> = vec![None; b.len()];
        let mut left: Vec<bool> = vec![true; a.len()];
        let mut same: HashSet<usize> = HashSet::new();
        for (i, j) in common(&sa, &sb) {
            (pair[j], left[i]) = (Some(i), false);
            same.insert(j);
        }
        // another place
        let mut moved = HashSet::new();
        for j in 0..b.len() {
            if pair[j].is_none() {
                if let Some(i) = (0..a.len()).find(|&i| left[i] && sa[i] == sb[j]) {
                    (pair[j], left[i]) = (Some(i), false);
                    moved.insert(j);
                }
            }
        }
        // the same name
        let ka: Vec<Option<String>> = a.iter().map(|n| key(n).map(|k| self.now(&k))).collect();
        let class = |n: &Node| n.tpl().map(|t| t.cat);
        let bb: Vec<Vec<(&str, i32)>> = sb.iter().enumerate().map(|(j, t)| if pair[j].is_none() { bag(t) } else { Vec::new() }).collect();
        let bags = |sa: &'_ [String], left: &[bool]| -> Vec<Vec<(String, i32)>> { sa.iter().zip(left).map(|(t, l)| if *l { bag(t).into_iter().map(|(w, n)| (w.to_string(), n)).collect() } else { Vec::new() }).collect() };
        let ab = bags(&sa, &left);
        let same_words = |ab: &[(String, i32)], j: usize| alike(&ab.iter().map(|(w, n)| (w.as_str(), *n)).collect::<Vec<_>>(), &bb[j]);
        for j in 0..b.len() {
            let Some(k) = key(b[j]).filter(|_| pair[j].is_none()) else { continue };
            let named = |i: &usize| left[*i] && ka[*i].as_ref() == Some(&k) && class(a[*i]) == class(b[j]);
            if let Some(i) = (0..a.len()).filter(named).map(|i| (i, same_words(&ab[i], j))).max_by(|x, y| x.1.total_cmp(&y.1).then(y.0.cmp(&x.0))).map(|x| x.0) {
                (pair[j], left[i]) = (Some(i), false);
            }
        }
        // another name
        for j in 0..b.len() {
            if pair[j].is_some() {
                continue;
            }
            let i = (0..a.len()).find(|&i| left[i] && self.is_renamed(a[i], b[j]));
            if let (Some(i), Some((da, db))) = (i, i.and_then(|i| Some((a[i].decl()?, b[j].decl()?)))) {
                self.say(Sort::Renamed, format!("{} {}", db.t.title, db.name), format!("it was {}", da.name), Some(b[j].id));
                let from = plain(da.name);
                self.renamed.insert(from.clone(), plain(db.name));
                self.spelled.push((da.name.to_string(), db.name.to_string()));
                (pair[j], left[i]) = (Some(i), false);
                // (everything that has it reads differently now)
                for (k, t) in sa.iter_mut().enumerate().filter(|(_, t)| t.contains(&from)) {
                    *t = self.whole(a[k], true);
                }
            }
        }
        // something like it, of the same kind and not named otherwise
        let ab = bags(&sa, &left);
        for j in 0..b.len() {
            if pair[j].is_some() {
                continue;
            }
            let like = |i: usize| match (key(a[i]), key(b[j])) {
                (Some(_), Some(_)) => 0.8,
                _ => 0.4,
            };
            let near = (0..a.len()).filter(|&i| left[i] && block(a[i]).map(|x| &x.tpl) == block(b[j]).map(|x| &x.tpl)).map(|i| (i, same_words(&ab[i], j))).filter(|(i, s)| *s >= like(*i));
            if let Some((i, _)) = near.max_by(|x, y| x.1.total_cmp(&y.1).then(y.0.cmp(&x.0))) {
                (pair[j], left[i]) = (Some(i), false);
            }
        }
        // in the order of now; what is no more where it was
        let mut gone = 0;
        for j in 0..=b.len() {
            let upto = b.get(j).map_or(Some(a.len()), |_| pair[j]);
            while let Some(i) = Some(gone).filter(|g| upto.is_some_and(|u| *g < u)) {
                if left[i] {
                    self.gone(a[i]);
                }
                gone += 1;
            }
            let Some(n) = b.get(j) else { break };
            match pair[j] {
                None => self.new(n),
                Some(_) if moved.contains(&j) => {
                    if ordered {
                        self.say(Sort::Moved, head(n), "in another place".into(), Some(n.id));
                    }
                }
                Some(i) if !same.contains(&j) => {
                    if self.whole(a[i], true) != sb[j] {
                        self.changed(a[i], n);
                    }
                }
                Some(_) => {}
            }
        }
    }

    /// Is `b` what `a` was, by another name? It is used where that was.
    fn is_renamed(&self, a: &Node, b: &Node) -> bool {
        let (Some(da), Some(db)) = (a.decl(), b.decl()) else { return false };
        let (from, to) = (plain(da.name), plain(db.name));
        if da.t.id != db.t.id || from.contains(',') || to.contains(',') || self.now(da.ty()) != plain(db.ty()) {
            return false;
        }
        if self.words.contains(&from) || self.with.contains_key(&to) {
            return false;
        }
        let used: Vec<&String> = self.with.get(&from).into_iter().flatten().map(|i| &self.before[*i]).filter(|t| **t != from).collect();
        let now = |t: &&&String| self.after.contains(&worded(t, &mut |w| if w == from { Some(to.clone()) } else { self.renamed.get(w).cloned() }));
        !used.is_empty() && 2 * used.iter().filter(now).count() >= used.len()
    }

    fn named(&self, n: &Node) -> String {
        match n.decl() {
            // (what is said of it is its type)
            Some(_) if n.tpl().is_some_and(|t| matches!(t.cat, Cat::Interface | Cat::Decl)) => {
                let h = head(n);
                let kind = n.tpl().map_or("", |t| t.title);
                if h.to_ascii_lowercase().starts_with(kind) { h } else { format!("{kind} {h}") }
            }
            _ => head(n),
        }
    }

    fn rows(n: &Node) -> String {
        match size(n) {
            1 => String::new(),
            k => format!("{k} rows"),
        }
    }

    fn new(&mut self, n: &Node) {
        self.say(Sort::Added, self.named(n), Self::rows(n), Some(n.id));
        self.keep_parts(n, false);
    }

    fn gone(&mut self, n: &Node) {
        self.say(Sort::Removed, self.named(n), Self::rows(n), None);
        self.keep_parts(n, true);
    }

    fn keep_parts(&mut self, n: &Node, old: bool) {
        fn walk(d: &Diff, n: &Node, old: bool, out: &mut Vec<Part>) {
            if size(n) > 1 {
                out.push(Part { text: d.whole(n, old), head: head(n) });
                block(n).into_iter().flat_map(|b| b.bodies.iter().flatten()).for_each(|x| walk(d, x, old, out));
            }
        }
        let mut parts = Vec::new();
        walk(self, n, old, &mut parts);
        if let Some(l) = self.out.last_mut() {
            l.1 = parts;
        }
    }

    /// What went in one place and came in another, moved; also into a block
    /// that is new, or out of one that is no more.
    fn moves(&mut self) {
        let mut drop = HashSet::new();
        for i in 0..self.out.len() {
            let Some(own) = self.out[i].1.first().map(|p| p.text.clone()) else { continue };
            let (sort, other) = match self.out[i].0.sort {
                Sort::Removed => (Sort::Removed, Sort::Added),
                Sort::Added => (Sort::Added, Sort::Removed),
                _ => continue,
            };
            let there = |k: &usize| *k != i && !drop.contains(k) && self.out[*k].0.sort == other;
            let Some((k, at)) = (0..self.out.len()).filter(there).find_map(|k| self.out[k].1.iter().position(|p| p.text == own).map(|at| (k, at))) else { continue };
            if at == 0 {
                // the same: said where it is now
                let (was, is) = if sort == Sort::Removed { (i, k) } else { (k, i) };
                let from = self.out[was].0.within.clone();
                let c = &mut self.out[is].0;
                (c.sort, c.how) = (Sort::Moved, format!("moved, it was in {from}"));
                drop.insert(was);
            } else {
                let c = self.out[k].1[0].head.clone();
                let how = if sort == Sort::Removed { format!("moved into {c}") } else { format!("moved out of {c}") };
                let me = &mut self.out[i].0;
                (me.sort, me.how) = (Sort::Moved, how);
            }
        }
        let mut i = 0;
        self.out.retain(|_| {
            i += 1;
            !drop.contains(&(i - 1))
        });
    }

    /// Two versions of one block.
    fn changed(&mut self, a: &Node, b: &Node) {
        let (Some(x), Some(y), Some(t)) = (block(a), block(b), b.tpl()) else {
            return self.say(Sort::Changed, head(b), format!("it was {}", head(a)), Some(b.id));
        };
        // (of a condition, both are said)
        let name = if matches!(t.id, "if" | "elsif" | "case") { t.title.to_string() } else { self.name(b, t) };
        if x.tpl != y.tpl {
            let was = a.tpl().map_or("", |t| t.title);
            let how = match t.cat {
                Cat::Assign => format!("it was {}", head(a)),
                _ => format!("a {} now, it was a {was}", t.title),
            };
            self.say(Sort::Changed, name, how, Some(b.id));
            // a process stays one, whatever its form
            if t.cat == Cat::Process && a.tpl().is_some_and(|t| t.cat == Cat::Process) && x.bodies.len() == y.bodies.len() {
                self.bodies(x, y, t, b);
            }
            return;
        }
        if t.id == "type" {
            return self.enumeration(x, y, b);
        }
        let mut how = Vec::new();
        for (k, f) in t.field_defs().enumerate() {
            let (was, is) = (x.fields.get(k).map_or("", |s| s.as_str()), y.fields.get(k).map_or("", |s| s.as_str()));
            if self.now(was) == plain(is) {
                continue;
            }
            let was = &self.spelled.iter().fold(was.to_string(), |t, (from, to)| replace_ident(&t, from, to).0);
            how.push(match (t.cat, f.name) {
                // (its name says which one it is)
                (Cat::Assign, _) | (Cat::Control, _) | (_, "actual") => apart(was, is),
                (_, field) => format!("{field} {}", apart(was, is)),
            });
        }
        if !how.is_empty() {
            self.say(Sort::Changed, name, how.join(", "), Some(b.id));
        }
        self.bodies(x, y, t, b);
    }

    fn bodies(&mut self, x: &Block, y: &Block, t: &'static Template, b: &Node) {
        let here = match t.id {
            "entity" => y.fields[0].trim().to_string(),
            "architecture" => format!("{}({})", y.fields[1].trim(), y.fields[0].trim()),
            _ => self.name(b, t),
        };
        self.within.push(here);
        let up = self.at.replace(b.id);
        for (k, (l, m)) in x.bodies.iter().zip(&y.bodies).enumerate() {
            use crate::template::Ctx;
            let ordered = t.bodies.get(k).is_some_and(|d| matches!(d.ctx, Ctx::Sequential));
            self.list(l, m, ordered);
        }
        self.at = up;
        self.within.pop();
    }

    /// What a block is called in a change of it.
    fn name(&self, n: &Node, t: &Template) -> String {
        let f = |k: usize| block(n).and_then(|b| b.fields.get(k)).map_or("", |f| f.trim()).to_string();
        match (t.id, t.cat) {
            ("select", _) => f(1),
            (_, Cat::Assign) => f(0),
            ("if", _) => brief(&format!("if {}", f(0))),
            ("elsif", _) => brief(&format!("elsif {}", f(0))),
            ("case", _) => format!("case {}", f(0)),
            ("when", _) => brief(&format!("when {}", f(0))),
            ("assoc", _) => f(0),
            (_, Cat::Control) => t.title.to_string(),
            ("attribute", _) => format!("attribute {} of {}", f(0), f(1)),
            _ if f(t.name).is_empty() => t.title.to_string(),
            (_, Cat::Instance | Cat::Process) => f(t.name),
            _ => format!("{} {}", t.title, f(t.name)),
        }
    }

    fn enumeration(&mut self, x: &Block, y: &Block, b: &Node) {
        let name = y.fields[0].trim().to_string();
        let low = name.to_ascii_lowercase();
        let what = if low.contains("state") || low.contains("fsm") { "state" } else { "value" };
        let (was, is) = (literals(&x.fields[1]), literals(&y.fields[1]));
        let has = |l: &[String], n: &String| l.iter().any(|x| x.eq_ignore_ascii_case(n));
        let (new, gone): (Vec<&String>, Vec<&String>) = (is.iter().filter(|l| !has(&was, l)).collect(), was.iter().filter(|l| !has(&is, l)).collect());
        for l in &new {
            self.say(Sort::Added, format!("{what} {l}"), format!("in {name}"), Some(b.id));
        }
        for l in &gone {
            self.say(Sort::Removed, format!("{what} {l}"), format!("in {name}"), Some(b.id));
        }
        if new.is_empty() && gone.is_empty() {
            self.say(Sort::Changed, format!("enum type {name}"), apart(&x.fields[1], &y.fields[1]), Some(b.id));
        }
    }
}

/// The blocks and the text of a list, those of its sections too.
fn rows_and_text<'a>(list: &'a [Node], out: &mut Vec<&'a Node>) {
    for n in list {
        match (&n.kind, n.tpl()) {
            (NodeKind::Raw(s), _) => {
                if !s.trim().is_empty() {
                    out.push(n);
                }
            }
            (NodeKind::Block(b), Some(t)) if t.cat == Cat::Section => rows_and_text(&b.bodies[0], out),
            _ => rows(std::slice::from_ref(n), out),
        }
    }
}

/// From one version of a file to the other. (Only the spacing: nothing.)
pub fn changes(old: &[Node], new: &[Node]) -> Vec<Change> {
    let (mut before, mut after) = (Vec::new(), Vec::new());
    texts(old, &mut before);
    texts(new, &mut after);
    let mut with: HashMap<String, Vec<usize>> = HashMap::new();
    for (i, t) in before.iter().enumerate() {
        words_of(t).into_iter().for_each(|w| with.entry(w).or_default().push(i));
    }
    let words = after.iter().flat_map(|t| words_of(t)).collect();
    let mut d = Diff { out: Vec::new(), renamed: HashMap::new(), spelled: Vec::new(), before, after: after.into_iter().collect(), with, words, within: Vec::new(), at: None };
    d.list(old, new, false);
    d.moves();
    let mut out: Vec<Change> = d.out.into_iter().map(|x| x.0).collect();
    let (mut a, mut b) = (Vec::new(), Vec::new());
    comments(old, &mut a);
    comments(new, &mut b);
    let more = |a: &[String], b: &[String]| {
        let mut left = b.to_vec();
        a.iter().filter(|c| left.iter().position(|x| x == *c).map(|i| left.swap_remove(i)).is_none()).count()
    };
    let n = more(&a, &b).max(more(&b, &a));
    if n > 0 {
        out.push(Change { sort: Sort::Changed, what: crate::results::plural(n, "comment"), how: String::new(), within: String::new(), at: None });
    }
    out
}

/// The units of a file, for one that is all new, or no more.
pub fn units(all: &[Node], sort: Sort) -> Vec<Change> {
    let named = |n: &&Node| n.tpl().is_some_and(|t| matches!(t.id, "entity" | "architecture" | "package" | "package_body")) || n.tpl().is_some_and(|t| t.cat == Cat::Unit);
    all.iter().filter(named).map(|n| Change { sort, what: head(n).trim_end_matches(" is").to_string(), how: Diff::rows(n), within: String::new(), at: Some(n.id) }).collect()
}

/// The lines for a text: under the unit they are in.
pub fn listed(all: &[Change]) -> String {
    let mut out = String::new();
    let mut last: Option<&str> = None;
    for c in all {
        if last != Some(c.within.as_str()) {
            if !c.within.is_empty() {
                out.push_str(&format!("  {}\n", c.within));
            }
            last = Some(&c.within);
        }
        out.push_str(&c.line());
        out.push('\n');
    }
    out
}

/// The blocks of a file's text, by its name.
pub fn parsed(text: &str, file: &std::path::Path) -> Vec<Node> {
    match crate::lang::Lang::of_path(file) {
        crate::lang::Lang::Vhdl => crate::import::import(text),
        lang => crate::constraints::import(text, lang),
    }
}

/// A file with blocks to compare.
pub fn has_blocks(file: &std::path::Path) -> bool {
    file.extension().is_some_and(|e| ["vhd", "vhdl", "lpf", "ldc"].iter().any(|x| e.eq_ignore_ascii_case(x)))
}
