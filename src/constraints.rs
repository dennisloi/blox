//! Lattice constraint files as block documents: `.lpf` (preferences) and
//! `.ldc` (SDC for LSE), plus plain text files (raw rows only).
//!
//! Import is generic: every template of the region becomes a regex (its
//! literals with flexible spacing, its fields as captures). A line that
//! matches is rebuilt from the template and compared token by token with
//! the source; only then is it a block. Anything else stays a raw row, so
//! saving never loses a preference.

use crate::compile::compile;
use crate::doc::{Doc, Node, NodeKind};
use crate::lang::Lang;
use crate::template::{self, Ctx, FieldKind, Seg, Template, TEMPLATES};
use regex::Regex;
use std::sync::OnceLock;

/// Regex for every constraint template: (template, regex).
fn matchers() -> &'static Vec<(&'static Template, Regex)> {
    static M: OnceLock<Vec<(&'static Template, Regex)>> = OnceLock::new();
    M.get_or_init(|| {
        TEMPLATES
            .iter()
            .filter(|t| t.ctxs.iter().any(|c| matches!(c, Ctx::Lpf | Ctx::Sdc)) && t.cat != template::Cat::Comment && t.cat != template::Cat::Section)
            .filter_map(|t| Regex::new(&pattern(t)).ok().map(|r| (t, r)))
            .collect()
    })
}

/// Literal text -> regex: spaces are optional next to punctuation and
/// required between words; letters match in any case.
fn lit_re(l: &str) -> String {
    let chars: Vec<char> = l.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c.is_whitespace() {
            let mut j = i;
            while j < chars.len() && chars[j].is_whitespace() {
                j += 1;
            }
            // a field (beyond the ends of the literal) counts as a word
            let word = |c: Option<&char>| c.map(|c| c.is_alphanumeric() || *c == '_').unwrap_or(true);
            let before = if i == 0 { None } else { chars.get(i - 1) };
            out.push_str(if word(before) && word(chars.get(j)) { r"\s+" } else { r"\s*" });
            i = j;
            continue;
        }
        if c.is_alphabetic() {
            out.push_str(&format!("[{}{}]", c.to_ascii_lowercase(), c.to_ascii_uppercase()));
        } else {
            out.push_str(&regex::escape(&c.to_string()));
        }
        i += 1;
    }
    out
}

fn pattern(t: &Template) -> String {
    let mut re = String::from(r"^\s*");
    for seg in t.header {
        match seg {
            Seg::Lit(l) => re.push_str(&lit_re(l)),
            Seg::Field(fd) if fd.optional => {
                re.push_str("(?:");
                re.push_str(&lit_re(fd.prefix));
                re.push_str("(.*?)");
                re.push_str(&lit_re(fd.suffix));
                re.push_str(")?");
            }
            Seg::Field(_) => re.push_str("(.+?)"),
            Seg::Mirror(..) | Seg::Ui(_) | Seg::Work | Seg::Body(..) => {}
        }
    }
    re.push_str(r"\s*$");
    re
}

/// Tokens for the round trip check: words, quoted strings and single
/// punctuation characters. Outside quotes and braces case doesn't matter.
pub fn tokens(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let cs: Vec<char> = s.chars().collect();
    let mut i = 0;
    let mut brace = 0;
    while i < cs.len() {
        let c = cs[i];
        if c.is_whitespace() {
            i += 1;
        } else if c == '"' {
            let mut j = i + 1;
            while j < cs.len() && cs[j] != '"' {
                j += 1;
            }
            out.push(cs[i..(j + 1).min(cs.len())].iter().collect());
            i = j + 1;
        } else if c.is_alphanumeric() || matches!(c, '_' | '.' | '-' | '=' | '/' | '*') {
            let mut j = i;
            while j < cs.len() && (cs[j].is_alphanumeric() || matches!(cs[j], '_' | '.' | '-' | '=' | '/' | '*')) {
                j += 1;
            }
            // `name[3]` is one token inside a name
            while j < cs.len() && cs[j] == '[' && brace > 0 {
                let mut k = j;
                while k < cs.len() && cs[k] != ']' {
                    k += 1;
                }
                j = (k + 1).min(cs.len());
            }
            let w: String = cs[i..j].iter().collect();
            out.push(if brace > 0 { w } else { w.to_ascii_lowercase() });
            i = j;
        } else {
            if c == '{' {
                brace += 1;
            } else if c == '}' {
                brace -= 1;
            }
            out.push(c.to_string());
            i += 1;
        }
    }
    out
}

/// Split `stmt # comment` (a `#` outside quotes and braces).
fn split_comment(line: &str) -> (&str, Option<&str>) {
    let mut q = false;
    let mut depth = 0i32;
    for (i, c) in line.char_indices() {
        match c {
            '"' => q = !q,
            '{' if !q => depth += 1,
            '}' if !q => depth -= 1,
            '#' if !q && depth == 0 => return (&line[..i], Some(&line[i + 1..])),
            _ => {}
        }
    }
    (line, None)
}

/// Text of one node as it would be saved (alone in a document).
fn regen(n: &Node, lang: Lang) -> String {
    let doc = Doc { root: vec![n.clone()], lang, plain: false };
    compile(&doc).text.trim_end().to_string()
}

/// Turn one statement line into a block, if a template reproduces it.
fn block_for(stmt: &str, ctx: Ctx, lang: Lang) -> Option<Node> {
    let want = tokens(stmt);
    for (t, re) in matchers().iter().filter(|(t, _)| t.ctxs.contains(&ctx)) {
        let Some(caps) = re.captures(stmt) else { continue };
        let mut n = Node::new_block(t);
        if let NodeKind::Block(b) = &mut n.kind {
            for (fi, fd) in t.field_defs().enumerate() {
                let v = caps.get(fi + 1).map(|m| m.as_str().trim()).unwrap_or("");
                // choice words in their canonical spelling (`mhz` -> `MHz`)
                let v = match &fd.kind {
                    FieldKind::Choice(opts) => opts.iter().find(|o| o.eq_ignore_ascii_case(v)).map(|o| o.to_string()).unwrap_or_else(|| v.to_string()),
                    _ => v.to_string(),
                };
                b.fields[fi] = v;
            }
        }
        if tokens(&regen(&n, lang)) == want {
            return Some(n);
        }
    }
    None
}

fn comment_node(text: &str, ctx: Ctx) -> Node {
    let t = template::comment_for(ctx).expect("comment template");
    let mut n = Node::new_block(t);
    if let NodeKind::Block(b) = &mut n.kind {
        b.fields[0] = text.to_string();
    }
    n
}

fn is_bar(l: &str) -> bool {
    let l = l.trim();
    l.len() >= 4 && l.chars().all(|c| c == '#')
}

/// `## TITLE ##` between two bars of the same length.
fn banner_title(lines: &[&str], i: usize) -> Option<String> {
    let (a, m, b) = (lines.get(i)?.trim(), lines.get(i + 1)?.trim(), lines.get(i + 2)?.trim());
    if !is_bar(a) || a != b || m.len() != a.len() {
        return None;
    }
    let inner = m.strip_prefix("## ")?.strip_suffix(" ##")?;
    (!inner.trim().is_empty() && !inner.contains('#')).then(|| inner.trim().to_string())
}

/// Import a constraint (or plain text) file into rows.
pub fn import(src: &str, lang: Lang) -> Vec<Node> {
    let ctx = lang.root_ctx();
    let lines: Vec<&str> = src.lines().collect();
    if lang == Lang::Text {
        return lines.iter().map(|l| Node::raw(l.trim_end())).collect();
    }
    let section = template::section_for(ctx);
    let mut out: Vec<Node> = Vec::new();
    // index in `out` of the open section (its body collects what follows)
    let mut open: Option<usize> = None;
    let mut i = 0;
    while i < lines.len() {
        let line = lines[i].trim_end();
        let node = if let (Some(st), Some(title)) = (section, banner_title(&lines, i)) {
            i += 3;
            let mut n = Node::new_block(st);
            if let NodeKind::Block(b) = &mut n.kind {
                b.fields[0] = title;
            }
            out.push(n);
            open = Some(out.len() - 1);
            continue;
        } else if let Some(rest) = line.trim_start().strip_prefix("# ") {
            if line.starts_with('#') {
                comment_node(rest.trim_end(), ctx)
            } else {
                Node::raw(line)
            }
        } else {
            let (stmt, comment) = split_comment(line);
            // an empty `#` at the end can't be a row comment: keep the line
            let empty_comment = comment.map(|c| c.trim().is_empty()).unwrap_or(false);
            match (stmt.trim().is_empty() || empty_comment, block_for(stmt, ctx, lang)) {
                (false, Some(mut n)) => {
                    if let (Some(c), NodeKind::Block(b)) = (comment, &mut n.kind) {
                        b.trail = Some(c.trim().to_string());
                    }
                    n
                }
                _ => Node::raw(line),
            }
        };
        i += 1;
        match open {
            Some(s) => {
                if let NodeKind::Block(b) = &mut out[s].kind {
                    b.bodies[0].push(node);
                }
            }
            None => out.push(node),
        }
    }
    out
}

/// The `--check` round trip for a constraint file: what was lost, if anything.
pub fn check_text(src: &str, lang: Lang) -> Result<(), String> {
    let doc = Doc { root: import(src, lang), lang, plain: false };
    let out = compile(&doc).text;
    let strip = |s: &str| -> Vec<String> { s.lines().flat_map(tokens).collect() };
    let (a, b) = (strip(src), strip(&out));
    if a != b {
        let k = a.iter().zip(&b).position(|(x, y)| x != y).unwrap_or(a.len().min(b.len()));
        return Err(format!("token {k}: {:?} became {:?}", a.get(k), b.get(k)));
    }
    let again = compile(&Doc { root: import(&out, lang), lang, plain: false }).text;
    if again != out {
        return Err("not stable: saving twice gives a different text".into());
    }
    Ok(())
}

pub fn stats(nodes: &[Node]) -> (usize, usize) {
    crate::import::stats(nodes)
}

