//! Doxygen-style comment headers (`-- @file`, `-- @brief`, `-- @details` …):
//! each comment row of such a run, classified for block mode to draw it as
//! a card of labelled fields.

use crate::doc::{Node, NodeKind};

#[derive(Debug, PartialEq)]
pub enum Row {
    /// the separator that opens the run: the card's title (`@file`)
    Head { file: Option<String> },
    /// a separator inside or at the end
    Rule,
    /// `@tag text`: the label column is `w` wide
    Tag { tag: String, text: String, w: usize },
    /// a line of the tag above (or free text): under the values
    Cont { text: String, w: usize },
    Blank,
}

fn comment_text(n: &Node) -> Option<&str> {
    match (&n.kind, n.tpl()) {
        (NodeKind::Block(b), Some(t)) if crate::template::is_comment(t) => b.fields.first().map(|s| s.strip_prefix('!').unwrap_or(s)),
        _ => None,
    }
}

/// `@tag rest` -> (tag, rest).
pub fn tag_of(text: &str) -> Option<(&str, &str)> {
    let t = text.trim_start();
    let rest = t.strip_prefix('@').or_else(|| t.strip_prefix('\\'))?;
    let end = rest.find(|c: char| !c.is_ascii_alphanumeric() && c != '_').unwrap_or(rest.len());
    if end == 0 || !rest.as_bytes()[0].is_ascii_alphabetic() {
        return None;
    }
    Some((&rest[..end], rest[end..].trim()))
}

fn is_rule(text: &str) -> bool {
    let t = text.trim();
    t.len() >= 3 && t.chars().all(|c| c == '-' || c == '=' || c == '*')
}

/// Row `i` of `list`, when it is part of a doxygen run of comment rows.
pub fn classify(list: &[Node], i: usize) -> Option<Row> {
    let here = comment_text(list.get(i)?)?;
    let mut a = i;
    while a > 0 && comment_text(&list[a - 1]).is_some() {
        a -= 1;
    }
    let mut b = i;
    while b + 1 < list.len() && comment_text(&list[b + 1]).is_some() {
        b += 1;
    }
    let run: Vec<&str> = list[a..=b].iter().filter_map(comment_text).collect();
    // a doxygen run: two tags at least (a lone `@see` in a comment is not one)
    let tags: Vec<&str> = run.iter().filter_map(|t| tag_of(t).map(|(g, _)| g)).collect();
    if tags.len() < 2 {
        return None;
    }
    let w = tags.iter().map(|g| g.len()).max().unwrap_or(0).min(12) + 1;
    if is_rule(here) {
        if i == a {
            let file = run.iter().filter_map(|t| tag_of(t)).find(|(g, _)| *g == "file").map(|(_, v)| v.to_string());
            return Some(Row::Head { file });
        }
        return Some(Row::Rule);
    }
    if let Some((g, rest)) = tag_of(here) {
        return Some(Row::Tag { tag: g.to_string(), text: rest.to_string(), w });
    }
    if here.trim().is_empty() {
        return Some(Row::Blank);
    }
    Some(Row::Cont { text: here.trim_end().to_string(), w })
}

/// Light markdown of a doc line: (text, bold, code) pieces; a leading `- `
/// is a bullet.
pub fn md(text: &str) -> Vec<(String, bool, bool)> {
    let mut out = Vec::new();
    let body = text.trim_start();
    let t = match body.strip_prefix("- ") {
        Some(r) => {
            out.push((format!("{}• ", &text[..text.len() - body.len()]), false, false));
            r
        }
        None => text,
    };
    let (mut bold, mut code) = (false, false);
    let mut cur = String::new();
    let cs: Vec<char> = t.chars().collect();
    let mut k = 0;
    while k < cs.len() {
        if !code && cs[k] == '*' && cs.get(k + 1) == Some(&'*') {
            if !cur.is_empty() {
                out.push((std::mem::take(&mut cur), bold, code));
            }
            bold = !bold;
            k += 2;
            continue;
        }
        if cs[k] == '`' {
            if !cur.is_empty() {
                out.push((std::mem::take(&mut cur), bold, code));
            }
            code = !code;
            k += 1;
            continue;
        }
        cur.push(cs[k]);
        k += 1;
    }
    if !cur.is_empty() {
        out.push((cur, bold, code));
    }
    out
}
