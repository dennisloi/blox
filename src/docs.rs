//! The book (docs/src, mdBook) inside blox: its pages compiled in by
//! build.rs, rendered for the terminal (`:doc`, `F1`, docview.rs).
//!
//! The renderer knows the Markdown the book uses: headings, paragraphs,
//! lists (nested, with code blocks inside), fenced code, tables, inline
//! code, bold, emphasis, links (`[text](page.md#anchor)`), `\` escapes and
//! the `&lt;` `&gt;` `&amp;` entities; HTML comments are left out.

use unicode_width::UnicodeWidthStr;

include!(concat!(env!("OUT_DIR"), "/docs_pages.rs"));

type Page = (&'static str, &'static str, &'static str, &'static str);

/// A page: (path in docs/src, title, part, text).
pub fn pages() -> &'static [Page] {
    static ALL: std::sync::OnceLock<Vec<Page>> = std::sync::OnceLock::new();
    // the keys are those of this blox: each addon adds some
    ALL.get_or_init(|| PAGES.iter().map(|p| if p.0 == KEYS { (p.0, p.1, p.2, &*crate::app::leader::reference_md().leak()) } else { *p }).collect())
}

/// The page `blox --doc-keys` writes.
pub const KEYS: &str = "reference/keys.md";

pub fn index_of(path: &str) -> Option<usize> {
    pages().iter().position(|p| p.0 == path)
}

/// A page by a word of its path or title (`setup`, `configs`, `wide values`).
pub fn find(word: &str) -> Option<usize> {
    let w = word.trim().to_lowercase();
    if w.is_empty() {
        return None;
    }
    let stem = |p: &str| p.rsplit('/').next().unwrap_or(p).trim_end_matches(".md").to_lowercase();
    pages()
        .iter()
        .position(|p| stem(p.0) == w || p.0.trim_end_matches(".md") == w)
        .or_else(|| pages().iter().position(|p| p.1.to_lowercase() == w))
        .or_else(|| pages().iter().position(|p| p.1.to_lowercase().contains(&w) || stem(p.0).contains(&w)))
}

/// The pages whose text has the word: (page, the first line with it).
pub fn search(word: &str) -> Vec<(usize, String)> {
    let w = word.to_lowercase();
    pages()
        .iter()
        .enumerate()
        .filter_map(|(i, p)| p.3.lines().find(|l| l.to_lowercase().contains(&w)).map(|l| (i, l.trim().chars().take(100).collect())))
        .collect()
}

/// A link of a page to another one: (its index, the anchor).
pub fn resolve(from: &str, target: &str) -> Option<(usize, String)> {
    let (file, frag) = target.split_once('#').unwrap_or((target, ""));
    if file.is_empty() {
        return index_of(from).map(|i| (i, frag.to_string()));
    }
    let mut parts: Vec<&str> = from.split('/').collect();
    parts.pop();
    for seg in file.split('/') {
        match seg {
            "." | "" => {}
            ".." => {
                parts.pop();
            }
            s => parts.push(s),
        }
    }
    index_of(&parts.join("/")).map(|i| (i, frag.to_string()))
}

/// What a piece of text is (the viewer gives each its style).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum K {
    Text,
    Bold,
    Em,
    Code,
    Link,
    H1,
    H2,
    H3,
    CodeBlock,
    Rule,
    Bullet,
    TableHead,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Piece {
    pub text: String,
    pub k: K,
    /// the link it is (an index into `Rendered::links`)
    pub link: Option<usize>,
}

fn piece(text: impl Into<String>, k: K) -> Piece {
    Piece { text: text.into(), k, link: None }
}

#[derive(Clone, Debug, Default)]
pub struct Rendered {
    pub lines: Vec<Vec<Piece>>,
    /// (target, the line it is on)
    pub links: Vec<(String, usize)>,
    /// (anchor, line) of the headings
    pub anchors: Vec<(String, usize)>,
}

/// mdBook's anchor of a heading.
pub fn anchor(heading: &str) -> String {
    heading
        .trim()
        .to_lowercase()
        .chars()
        .filter_map(|c| if c.is_alphanumeric() || c == '-' || c == '_' { Some(c) } else if c == ' ' { Some('-') } else { None })
        .collect()
}

/// Inline Markdown into pieces (`base`: the style of plain text).
fn inline(s: &str, base: K, links: &mut Vec<String>) -> Vec<Piece> {
    let s = s.replace("&lt;", "<").replace("&gt;", ">").replace("&amp;", "&");
    let ch: Vec<char> = s.chars().collect();
    let mut out: Vec<Piece> = Vec::new();
    let mut cur = String::new();
    let (mut bold, mut em) = (false, false);
    let style = |bold: bool, em: bool| if bold { K::Bold } else if em { K::Em } else { base };
    let flush = |cur: &mut String, out: &mut Vec<Piece>, k: K| {
        if !cur.is_empty() {
            out.push(piece(std::mem::take(cur), k));
        }
    };
    let mut i = 0;
    while i < ch.len() {
        let c = ch[i];
        if c == '\\' && i + 1 < ch.len() && "\\`*_[]()#|<>-!.".contains(ch[i + 1]) {
            cur.push(ch[i + 1]);
            i += 2;
            continue;
        }
        if c == '`' {
            // a run of n backticks, up to the next run of n
            let n = ch[i..].iter().take_while(|x| **x == '`').count();
            let close = (i + n..ch.len()).find(|&j| ch[j..].iter().take_while(|x| **x == '`').count() == n && (j == 0 || ch[j - 1] != '`'));
            if let Some(j) = close {
                flush(&mut cur, &mut out, style(bold, em));
                let code: String = ch[i + n..j].iter().collect();
                let code = if n > 1 { code.trim().to_string() } else { code };
                out.push(piece(code.replace("\\|", "|"), K::Code));
                i = j + n;
                continue;
            }
        }
        if c == '*' && i + 1 < ch.len() && ch[i + 1] == '*' {
            flush(&mut cur, &mut out, style(bold, em));
            bold = !bold;
            i += 2;
            continue;
        }
        if c == '*' && (em || (i + 1 < ch.len() && !ch[i + 1].is_whitespace() && ch[i + 1..].contains(&'*'))) {
            flush(&mut cur, &mut out, style(bold, em));
            em = !em;
            i += 1;
            continue;
        }
        if c == '[' {
            // [text](target)
            if let Some(close) = (i + 1..ch.len()).find(|&j| ch[j] == ']') {
                if ch.get(close + 1) == Some(&'(') {
                    if let Some(end) = (close + 2..ch.len()).find(|&j| ch[j] == ')') {
                        flush(&mut cur, &mut out, style(bold, em));
                        let text: String = ch[i + 1..close].iter().collect();
                        let target: String = ch[close + 2..end].iter().collect();
                        links.push(target);
                        let idx = links.len() - 1;
                        for mut p in inline(&text, K::Link, &mut Vec::new()) {
                            if p.k == K::Text {
                                p.k = K::Link;
                            }
                            p.link = Some(idx);
                            out.push(p);
                        }
                        i = end + 1;
                        continue;
                    }
                }
            }
        }
        cur.push(c);
        i += 1;
    }
    flush(&mut cur, &mut out, style(bold, em));
    out
}

fn width(s: &str) -> usize {
    UnicodeWidthStr::width(s)
}

/// Pieces into lines of at most `w` columns: `first` before the first
/// line, `rest` before the others.
fn wrap(pieces: &[Piece], w: usize, first: Vec<Piece>, rest: Vec<Piece>) -> Vec<Vec<Piece>> {
    let lead = |v: &Vec<Piece>| v.iter().map(|p| width(&p.text)).sum::<usize>();
    let mut lines: Vec<Vec<Piece>> = vec![first.clone()];
    let mut x = lead(&first);
    let start_x = |n: usize| if n == 0 { lead(&first) } else { lead(&rest) };
    for p in pieces {
        // words, each with the spaces after it
        let mut words: Vec<String> = Vec::new();
        let mut cur = String::new();
        for c in p.text.chars() {
            cur.push(c);
            if c == ' ' {
                words.push(std::mem::take(&mut cur));
            }
        }
        if !cur.is_empty() {
            words.push(cur);
        }
        for mut word in words {
            loop {
                let ww = width(word.trim_end());
                let at_start = x == start_x(lines.len() - 1);
                if x + ww <= w || at_start && ww <= w.saturating_sub(x) {
                    let last = lines.last_mut().unwrap();
                    match last.last_mut() {
                        Some(q) if q.k == p.k && q.link == p.link => q.text.push_str(&word),
                        _ => last.push(Piece { text: word.clone(), k: p.k, link: p.link }),
                    }
                    x += width(&word);
                    break;
                }
                if at_start {
                    // longer than a line: cut it
                    let room = w.saturating_sub(x).max(1);
                    let cut: String = word.chars().take(room).collect();
                    let tail: String = word.chars().skip(room).collect();
                    lines.last_mut().unwrap().push(Piece { text: cut, k: p.k, link: p.link });
                    lines.push(rest.clone());
                    x = lead(&rest);
                    word = tail;
                    if word.is_empty() {
                        break;
                    }
                    continue;
                }
                lines.push(rest.clone());
                x = lead(&rest);
                if word.trim().is_empty() {
                    break;
                }
            }
        }
    }
    // the spaces at line ends
    for l in &mut lines {
        if let Some(p) = l.last_mut() {
            let t = p.text.trim_end().to_string();
            p.text = t;
        }
    }
    lines
}

/// Table cells: split on `|` outside code spans and escapes.
fn cells(line: &str) -> Vec<String> {
    let t = line.trim();
    let t = t.strip_prefix('|').unwrap_or(t);
    let t = t.strip_suffix('|').unwrap_or(t);
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut in_code = false;
    let mut prev = ' ';
    for c in t.chars() {
        if c == '`' {
            in_code = !in_code;
        }
        if c == '|' && !in_code && prev != '\\' {
            out.push(cur.trim().to_string());
            cur.clear();
        } else {
            cur.push(c);
        }
        prev = c;
    }
    out.push(cur.trim().to_string());
    out
}

fn is_separator(line: &str) -> bool {
    let t = line.trim();
    t.starts_with('|') && t.contains('-') && t.chars().all(|c| "|-: ".contains(c))
}

fn list_item(line: &str) -> Option<(usize, String, String)> {
    let indent = line.len() - line.trim_start().len();
    let t = line.trim_start();
    if let Some(r) = t.strip_prefix("- ").or_else(|| t.strip_prefix("* ")) {
        return Some((indent, "•".into(), r.to_string()));
    }
    let digits: String = t.chars().take_while(|c| c.is_ascii_digit()).collect();
    if !digits.is_empty() {
        if let Some(r) = t[digits.len()..].strip_prefix(". ") {
            return Some((indent, format!("{digits}."), r.to_string()));
        }
    }
    None
}

/// A page for a terminal `w` columns wide.
pub fn render(md: &str, w: usize) -> Rendered {
    let w = w.max(20);
    let mut r = Rendered::default();
    let mut links: Vec<String> = Vec::new();
    let lines: Vec<&str> = md.lines().collect();
    let mut i = 0;
    let push = |r: &mut Rendered, l: Vec<Piece>| r.lines.push(l);
    let blank = |r: &mut Rendered| {
        if r.lines.last().is_some_and(|l| !l.is_empty()) {
            r.lines.push(Vec::new());
        }
    };
    while i < lines.len() {
        let line = lines[i];
        let t = line.trim();
        if t.starts_with("<!--") {
            while i < lines.len() && !lines[i].contains("-->") {
                i += 1;
            }
            i += 1;
            continue;
        }
        if t.is_empty() {
            blank(&mut r);
            i += 1;
            continue;
        }
        if t.starts_with("```") {
            let indent = line.len() - line.trim_start().len();
            i += 1;
            while i < lines.len() && !lines[i].trim().starts_with("```") {
                let l = lines[i];
                let l = if l.len() >= indent && l[..indent].trim().is_empty() { &l[indent..] } else { l.trim_start() };
                push(&mut r, vec![piece(format!("{}  ", " ".repeat(indent)), K::Text), piece(format!(" {l}"), K::CodeBlock)]);
                i += 1;
            }
            i += 1;
            blank(&mut r);
            continue;
        }
        if t.starts_with('#') {
            let level = t.chars().take_while(|c| *c == '#').count();
            let text = t[level..].trim();
            let k = match level {
                1 => K::H1,
                2 => K::H2,
                _ => K::H3,
            };
            blank(&mut r);
            r.anchors.push((anchor(text), r.lines.len()));
            let ps = inline(text, k, &mut links);
            let ps: Vec<Piece> = ps.into_iter().map(|mut p| {
                if p.k == K::Text || p.k == K::Bold {
                    p.k = k;
                }
                p
            }).collect();
            for l in wrap(&ps, w, vec![], vec![]) {
                push(&mut r, l);
            }
            if level <= 2 {
                push(&mut r, vec![piece("─".repeat(width(text).clamp(4, w)), K::Rule)]);
            }
            blank(&mut r);
            i += 1;
            continue;
        }
        if t.starts_with('|') && lines.get(i + 1).is_some_and(|n| is_separator(n)) {
            let head = cells(t);
            let mut rows = Vec::new();
            i += 2;
            while i < lines.len() && lines[i].trim().starts_with('|') {
                rows.push(cells(lines[i]));
                i += 1;
            }
            table(&mut r, &head, &rows, w, &mut links);
            blank(&mut r);
            continue;
        }
        if let Some((indent, marker, first)) = list_item(line) {
            // the item and the lines that go on under it
            let mut text = first;
            i += 1;
            while i < lines.len() {
                let n = lines[i];
                let nt = n.trim();
                let ni = n.len() - n.trim_start().len();
                if nt.is_empty() || nt.starts_with("```") || list_item(n).is_some() || ni <= indent {
                    break;
                }
                text.push(' ');
                text.push_str(nt);
                i += 1;
            }
            let pad = " ".repeat(indent + 2);
            let ps = inline(&text, K::Text, &mut links);
            let first = vec![piece(pad.clone(), K::Text), piece(format!("{marker} "), K::Bullet)];
            let rest = vec![piece(format!("{pad}{}", " ".repeat(width(&marker) + 1)), K::Text)];
            for l in wrap(&ps, w, first, rest) {
                push(&mut r, l);
            }
            continue;
        }
        // a paragraph: up to a blank line or another block
        let mut text = String::from(t);
        i += 1;
        while i < lines.len() {
            let n = lines[i].trim();
            if n.is_empty() || n.starts_with('#') || n.starts_with("```") || n.starts_with('|') || list_item(lines[i]).is_some() || n.starts_with("<!--") {
                break;
            }
            text.push(' ');
            text.push_str(n);
            i += 1;
        }
        let ps = inline(&text, K::Text, &mut links);
        for l in wrap(&ps, w, vec![piece(" ", K::Text)], vec![piece(" ", K::Text)]) {
            push(&mut r, l);
        }
    }
    // where each link is
    for (k, target) in links.iter().enumerate() {
        let line = r.lines.iter().position(|l| l.iter().any(|p| p.link == Some(k))).unwrap_or(0);
        r.links.push((target.clone(), line));
    }
    r
}

/// A table in box characters, the cells wrapped in their column.
fn table(r: &mut Rendered, head: &[String], rows: &[Vec<String>], w: usize, links: &mut Vec<String>) {
    let ncol = head.len().max(rows.iter().map(|r| r.len()).max().unwrap_or(0));
    let parse = |c: &str, links: &mut Vec<String>, k: K| inline(c, k, links);
    let head_p: Vec<Vec<Piece>> = (0..ncol).map(|c| parse(head.get(c).map(String::as_str).unwrap_or(""), links, K::TableHead)).collect();
    let rows_p: Vec<Vec<Vec<Piece>>> = rows.iter().map(|row| (0..ncol).map(|c| parse(row.get(c).map(String::as_str).unwrap_or(""), links, K::Text)).collect()).collect();
    let natural = |ps: &Vec<Piece>| ps.iter().map(|p| width(&p.text)).sum::<usize>();
    let mut cw: Vec<usize> = (0..ncol).map(|c| std::iter::once(&head_p[c]).chain(rows_p.iter().map(|r| &r[c])).map(natural).max().unwrap_or(1).max(1)).collect();
    // fit: 3 columns of borders per cell, 2 for the margin
    let room = w.saturating_sub(3 * ncol + 2);
    while cw.iter().sum::<usize>() > room {
        let (k, m) = cw.iter().enumerate().max_by_key(|(_, v)| **v).map(|(k, v)| (k, *v)).unwrap();
        if m <= 6 {
            break;
        }
        cw[k] = m - 1;
    }
    let border = |l: &str, m: &str, rr: &str| piece(format!(" {l}{}{rr}", cw.iter().map(|c| "─".repeat(c + 2)).collect::<Vec<_>>().join(m)), K::Rule);
    let row_lines = |cellsp: &Vec<Vec<Piece>>| -> Vec<Vec<Piece>> {
        let wrapped: Vec<Vec<Vec<Piece>>> = cellsp.iter().enumerate().map(|(c, ps)| wrap(ps, cw[c], vec![], vec![])).collect();
        let h = wrapped.iter().map(|x| x.len()).max().unwrap_or(1);
        (0..h)
            .map(|y| {
                let mut l = vec![piece(" │", K::Rule)];
                for (c, cell) in wrapped.iter().enumerate() {
                    l.push(piece(" ", K::Text));
                    let ps = cell.get(y).cloned().unwrap_or_default();
                    let used: usize = ps.iter().map(|p| width(&p.text)).sum();
                    l.extend(ps);
                    l.push(piece(" ".repeat(cw[c].saturating_sub(used) + 1), K::Text));
                    l.push(piece("│", K::Rule));
                }
                l
            })
            .collect()
    };
    r.lines.push(vec![border("┌", "┬", "┐")]);
    let header_empty = head.iter().all(|h| h.trim().is_empty());
    if !header_empty {
        for l in row_lines(&head_p) {
            r.lines.push(l);
        }
        r.lines.push(vec![border("├", "┼", "┤")]);
    }
    for row in &rows_p {
        for l in row_lines(row) {
            r.lines.push(l);
        }
    }
    r.lines.push(vec![border("└", "┴", "┘")]);
}

/// A rendered line as plain text (search, tests).
pub fn plain(l: &[Piece]) -> String {
    l.iter().map(|p| p.text.as_str()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_book_is_in() {
        assert!(pages().len() > 30, "build.rs compiled the pages in");
        assert_eq!(pages()[0].0, "introduction.md");
        let setup = find("setup").unwrap();
        assert_eq!(pages()[setup].0, "board/setup.md");
        assert_eq!(resolve("projects/waveform.md", "../board/setup.md"), Some((setup, String::new())));
        assert_eq!(resolve("board/overview.md", "addons.md#writing-one").map(|x| x.1), Some("writing-one".into()));
        assert!(!search("BOARD.TOML").is_empty());
    }

    #[test]
    fn markdown_for_a_terminal() {
        let md = "# Title here\n\nSome **bold** and `code` and a [link](other.md#x) in a paragraph that goes on for a while.\n\n- one\n  goes on\n- two\n\n```sh\nmake all\n```\n\n| key | does |\n|---|---|\n| `a\\|b` | adds |\n\n<!-- hidden -->\n";
        let r = render(md, 40);
        let text: Vec<String> = r.lines.iter().map(|l| plain(l)).collect();
        assert_eq!(text[0], "Title here");
        assert!(text.iter().any(|l| l.starts_with(" Some bold and code and a link in")), "{text:#?}");
        assert!(text.iter().all(|l| width(l) <= 40), "{text:#?}");
        assert!(text.iter().any(|l| l == "  • one goes on"), "{text:#?}");
        assert!(text.iter().any(|l| l.contains(" make all")));
        assert!(text.iter().any(|l| l.contains("a|b") && l.contains("adds") && l.contains('│')), "{text:#?}");
        assert!(!text.iter().any(|l| l.contains("hidden")));
        assert_eq!(r.links, vec![("other.md#x".to_string(), r.links[0].1)]);
        assert_eq!(r.anchors[0], ("title-here".into(), 0));
        let bold = r.lines.iter().flatten().find(|p| p.text == "bold").unwrap();
        assert_eq!(bold.k, K::Bold);
    }

    #[test]
    fn every_page_renders() {
        for (path, _, _, text) in pages() {
            for w in [60, 100] {
                let r = render(text, w);
                assert!(!r.lines.is_empty(), "{path}");
                // code blocks are not wrapped: every other line fits
                let too_wide: Vec<String> = r.lines.iter().filter(|l| !l.iter().any(|p| p.k == K::CodeBlock)).map(|l| plain(l)).filter(|l| width(l) > w).collect();
                assert!(too_wide.is_empty(), "{path} at {w}: {too_wide:#?}");
                for (t, _) in &r.links {
                    if !t.starts_with("http") {
                        assert!(resolve(path, t).is_some(), "{path}: {t}");
                    }
                }
            }
        }
    }
}
