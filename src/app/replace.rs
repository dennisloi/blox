//! Search and replace, as in vim: `:s/old/new/[gi]` on the row,
//! `:%s/old/new/[gi]` on the buffer; `:S/old/new/[gi]` over the project's
//! files (a preview first, Enter applies). The pattern is a regular
//! expression (`\<` `\>` word edges), `&` / `\1` in the replacement.

use super::picker::{PickAct, PickItem};
use super::App;
use crate::doc::{Node, NodeKind, RowKind};
use regex::Regex;

#[derive(Clone, Debug)]
pub struct Sub {
    pub re: Regex,
    pub rep: String,
    pub global: bool,
    pub src: String,
}

/// `/old/new/flags` (any delimiter after the command): the parts.
pub fn parse(spec: &str) -> Result<Sub, String> {
    let mut cs = spec.chars();
    let d = cs.next().ok_or("s/old/new/: nothing to search")?;
    if d.is_alphanumeric() || d == ' ' || d == '\\' {
        return Err(format!("s{spec}: the pattern starts after a delimiter, s/old/new/"));
    }
    let mut parts = vec![String::new()];
    let mut esc = false;
    for c in cs {
        if esc {
            if c != d {
                parts.last_mut().unwrap().push('\\');
            }
            parts.last_mut().unwrap().push(c);
            esc = false;
        } else if c == '\\' {
            esc = true;
        } else if c == d && parts.len() < 3 {
            parts.push(String::new());
        } else {
            parts.last_mut().unwrap().push(c);
        }
    }
    if esc {
        parts.last_mut().unwrap().push('\\');
    }
    let pat = parts[0].clone();
    if pat.is_empty() {
        return Err("s//new/: an empty pattern".into());
    }
    let rep = parts.get(1).cloned().unwrap_or_default();
    let flags = parts.get(2).cloned().unwrap_or_default();
    if let Some(bad) = flags.chars().find(|c| !matches!(c, 'g' | 'i' | 'I' | 'c')) {
        return Err(format!("s: unknown flag {bad} (g all, i ignore case)"));
    }
    // vim's word edges; case as typed unless `i`
    let re_src = pat.replace("\\<", "\\b").replace("\\>", "\\b");
    let re_src = if flags.contains('i') { format!("(?i){re_src}") } else { re_src };
    let re = Regex::new(&re_src).map_err(|e| format!("s: {}", e.to_string().lines().last().unwrap_or("bad pattern")))?;
    Ok(Sub { re, rep: vim_rep(&rep), global: flags.contains('g'), src: format!("{pat} → {rep}") })
}

/// vim's replacement (`&` the match, `\1` a group, `\&` a `&`) as the
/// regex crate's (`${0}`, `${1}`, `$$`).
fn vim_rep(r: &str) -> String {
    let mut out = String::new();
    let mut cs = r.chars().peekable();
    while let Some(c) = cs.next() {
        match c {
            '\\' => match cs.next() {
                Some(d @ '0'..='9') => out.push_str(&format!("${{{d}}}")),
                Some('n') => out.push('\n'),
                Some('t') => out.push('\t'),
                Some(o) => out.push(o),
                None => out.push('\\'),
            },
            '&' => out.push_str("${0}"),
            '$' => out.push_str("$$"),
            c => out.push(c),
        }
    }
    out
}

impl Sub {
    /// `text` replaced (all, or only the first when `first` is still
    /// available); the count.
    fn apply(&self, text: &str, first: &mut bool) -> (String, usize) {
        if self.global {
            let n = self.re.find_iter(text).count();
            if n == 0 {
                return (text.to_string(), 0);
            }
            return (self.re.replace_all(text, self.rep.as_str()).into_owned(), n);
        }
        if !*first || !self.re.is_match(text) {
            return (text.to_string(), 0);
        }
        *first = false;
        (self.re.replace(text, self.rep.as_str()).into_owned(), 1)
    }

    /// One text line (a file not open).
    pub fn line(&self, text: &str) -> (String, usize) {
        let mut first = true;
        self.apply(text, &mut first)
    }
}

/// The rows of a node (its fields, its end comment), not its children.
fn sub_node(n: &mut Node, s: &Sub) -> usize {
    let mut first = true;
    let mut count = 0;
    match &mut n.kind {
        NodeKind::Raw(t) => {
            let (v, k) = s.apply(t, &mut first);
            *t = v;
            count += k;
        }
        NodeKind::Block(b) => {
            for f in b.fields.iter_mut() {
                let (v, k) = s.apply(f, &mut first);
                *f = v;
                count += k;
            }
            if let Some(tr) = b.trail.as_mut() {
                let (v, k) = s.apply(tr, &mut first);
                *tr = v;
                count += k;
            }
        }
    }
    count
}

fn sub_tree(list: &mut [Node], s: &Sub, rows: &mut usize) -> usize {
    let mut n = 0;
    for node in list {
        let k = sub_node(node, s);
        if k > 0 {
            *rows += 1;
        }
        n += k;
        if let NodeKind::Block(b) = &mut node.kind {
            for body in &mut b.bodies {
                n += sub_tree(body, s, rows);
            }
        }
    }
    n
}

impl App {
    /// `:s` / `:%s`: `whole` the buffer, else the row under the cursor.
    pub(crate) fn substitute(&mut self, whole: bool, spec: &str) {
        let s = match parse(spec) {
            Ok(s) => s,
            Err(e) => return self.error(e),
        };
        let (n, rows) = self.substitute_with(whole, &s);
        if n == 0 {
            self.error(format!("not found: {}", s.re.as_str()));
        } else {
            self.info(format!("{n} replaced on {rows} row{} ({}) · u undoes", if rows == 1 { "" } else { "s" }, s.src));
        }
    }

    fn substitute_with(&mut self, whole: bool, s: &Sub) -> (usize, usize) {
        self.checkpoint();
        let mut rows = 0;
        let n = if whole {
            sub_tree(&mut self.doc.root, s, &mut rows)
        } else {
            match self.row().cloned() {
                Some(r) if r.kind == RowKind::Header => {
                    let k = sub_node(self.doc.node_mut(&r.path), s);
                    rows = (k > 0) as usize;
                    k
                }
                _ => 0,
            }
        };
        if n > 0 {
            self.changed();
        }
        (n, rows)
    }

    /// `:S/old/new/`: the matches in the project's files, each with what it
    /// becomes; the first item applies them all.
    pub(crate) fn replace_in_project(&mut self, spec: &str, apply: bool) {
        let s = match parse(spec) {
            Ok(s) => s,
            Err(e) => return self.error(e),
        };
        let root = self.ws.project.as_ref().map(|p| p.root.clone()).unwrap_or_else(|| self.explorer.root.clone());
        let files = super::grep::text_files(&root);
        // (file, line, before, after)
        let mut hits: Vec<(std::path::PathBuf, usize, String, String)> = Vec::new();
        let mut per_file: Vec<std::path::PathBuf> = Vec::new();
        for f in files {
            let Some(text) = self.text_of_file(&f) else { continue };
            let mut any = false;
            for (i, l) in text.lines().enumerate() {
                let (after, k) = s.line(l);
                if k > 0 {
                    any = true;
                    hits.push((f.clone(), i, l.to_string(), after));
                }
            }
            if any {
                per_file.push(f);
            }
        }
        if hits.is_empty() {
            return self.error(format!("not found in {}: {}", root.display(), s.re.as_str()));
        }
        if apply {
            return self.apply_project(&s, &per_file);
        }
        let (n, m) = (hits.len(), per_file.len());
        let mut items = vec![PickItem {
            label: format!("⏎ replace all: {n} line(s) in {m} file(s)"),
            detail: s.src.clone(),
            tag: None,
            act: PickAct::Cmd(format!("S!{spec}")),
        }];
        for (f, ln, before, after) in hits.into_iter().take(2000) {
            let rel = f.strip_prefix(&root).map(|r| r.display().to_string()).unwrap_or_else(|_| f.display().to_string());
            items.push(PickItem { label: format!("{}  →  {}", before.trim(), after.trim()), detail: format!("{rel}:{}", ln + 1), tag: None, act: PickAct::Goto(f, ln as u32, 0) });
        }
        self.open_picker(&format!("replace {}: {n} line(s) in {m} file(s) · Enter on the first applies, on a line goes there", s.src), items);
    }

    fn apply_project(&mut self, s: &Sub, files: &[std::path::PathBuf]) {
        let start = self.active;
        let (mut total, mut on_disk, mut open) = (0, 0, 0);
        let mut failed = Vec::new();
        for f in files {
            let c = crate::workspace::canon(f);
            let buf = self.buffer_ids().into_iter().find(|&id| self.buffer_file(id).map(|x| crate::workspace::canon(x) == c).unwrap_or(false));
            match buf {
                // an open buffer: replaced there (u undoes it), not written
                Some(id) => {
                    if id != self.active {
                        self.switch_buffer(id);
                    }
                    total += self.substitute_with(true, s).0;
                    open += 1;
                }
                None => {
                    let Ok((text, format)) = crate::vhdfile::read(f) else { continue };
                    let mut n = 0;
                    let mut out: Vec<String> = Vec::new();
                    for l in text.split('\n') {
                        let (a, k) = s.line(l);
                        n += k;
                        out.push(a);
                    }
                    if n == 0 {
                        continue;
                    }
                    let text = out.join("\n");
                    match crate::vhdfile::write(f, &text, format) {
                        Ok(_) => {
                            total += n;
                            on_disk += 1;
                            // the index and the analysis see the new text
                            self.ws.saved(f, &text);
                            self.analyzer.send(crate::analysis::Req::Revert { path: c });
                        }
                        Err(e) => failed.push(format!("{}: {e}", f.display())),
                    }
                }
            }
        }
        if self.active != start && self.buffer_ids().contains(&start) {
            self.switch_buffer(start);
        }
        let done = format!("{total} replaced: {on_disk} file(s) written, {open} open buffer(s) changed (u undoes there)");
        if failed.is_empty() {
            self.info(done);
        } else {
            self.error(format!("{done} · not written: {}", failed.join(" · ")));
        }
    }
}
