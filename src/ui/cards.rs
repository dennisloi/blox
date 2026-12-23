//! Block mode: blocks drawn as cards (a badge, a bar on the left, a filled
//! body as wide as the widest row in it, a closing line).

use super::editor::{row_list, Drawing};
use super::theme::*;
use super::Lb;
use crate::app::bufwin::View;
use crate::doc::{NodeKind, RowKind};
use crate::template::{self, Cat, Ctx};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Color, Style};
use ratatui::text::Span;
use std::collections::HashMap;

/// The closing line of a card, as thick as its `▌` bar.
const CARD_END: &str = "\u{1FB82}";
/// A bar's last bit, down to a closing line beside it (the
/// upper left sextant: as wide as `▌`, about as low as the closing line).
const BAR_END: &str = "\u{1FB00}";

/// A process that is not clocked: `process (all)`, or no clock edge in it.
pub(super) fn is_comb(n: &crate::doc::Node) -> bool {
    let NodeKind::Block(b) = &n.kind else { return false };
    if b.tpl != "process" {
        return false;
    }
    let mut clocked = false;
    fn go(l: &[crate::doc::Node], clocked: &mut bool) {
        for n in l {
            match &n.kind {
                NodeKind::Block(b) => {
                    if b.fields.iter().any(|f| {
                        let f = f.to_ascii_lowercase();
                        f.contains("rising_edge") || f.contains("falling_edge") || f.contains("'event")
                    }) {
                        *clocked = true;
                    }
                    for body in &b.bodies {
                        go(body, clocked);
                    }
                }
                NodeKind::Raw(t) => {
                    let t = t.to_ascii_lowercase();
                    if t.contains("rising_edge") || t.contains("falling_edge") {
                        *clocked = true;
                    }
                }
            }
        }
    }
    go(&b.bodies.concat(), &mut clocked);
    !clocked
}

/// The colour of a node's kind (a combinational process: green).
pub(super) fn node_color(n: &crate::doc::Node) -> Option<Color> {
    let t = n.tpl()?;
    Some(if is_comb(n) { COMB } else { type_color(t) })
}

/// A block with a body is a card (a badge, a header bar, a body).
pub(super) fn is_card(t: &template::Template) -> bool {
    !t.bodies.is_empty() && !crate::template::is_comment(t) && t.cat != Cat::Section && t.bodies.iter().all(|b| b.hang.is_none())
}

/// A card whose body is not filled (the architecture holds the
/// whole design: its bar on the left, its contents are the cards).
pub(super) fn flat_card(t: &template::Template) -> bool {
    t.id == "architecture"
}

/// A card's header bar and its body.
pub(super) fn card_head(c: Color) -> Color {
    dim(c, 0.62)
}

pub(super) fn card_body(c: Color) -> Color {
    dim(c, 0.9)
}

/// Per rail, the colour of the card it stands for and whether that card is
/// flat (the rails are per nesting level; a body may add several, e.g. a
/// process's branches).
pub(super) fn rail_cards(vw: &View, row: &crate::doc::Row) -> Vec<(Color, bool)> {
    let own = usize::from(matches!(row.kind, RowKind::Ghost(_)));
    let upto = (row.path.len() + own).saturating_sub(1);
    let anc_n: Vec<&crate::doc::Node> = (1..=upto).map(|k| vw.doc.node(&row.path[..k])).filter(|n| n.tpl().is_some()).collect();
    let anc: Vec<&'static template::Template> = anc_n.iter().filter_map(|n| n.tpl()).collect();
    let mut j = 0;
    let mut last: Option<(Color, bool)> = None;
    let mut seq = false;
    // blank rows after a section's last block are spacing, not the section
    let n = row.rails.len() - usize::from(section_tail(vw, row));
    row.rails[..n]
        .iter()
        .filter_map(|c| match (j..anc.len()).find(|&i| anc[i].cat == *c) {
            Some(i) => {
                j = i + 1;
                let col = (node_color(anc_n[i]).unwrap_or(FG), flat_card(anc[i]));
                last = Some(col);
                seq = is_seqproc(anc[i]);
                Some(col)
            }
            // a clocked process's `if` levels: no bar of their own
            None if seq => None,
            None => Some(last.unwrap_or((cat_color(*c), false))),
        })
        .collect()
}

/// A blank row with only blank rows after it in a section.
fn section_tail(vw: &View, row: &crate::doc::Row) -> bool {
    let blank = |n: &crate::doc::Node| matches!(&n.kind, NodeKind::Raw(t) if t.trim().is_empty());
    let Some((&(bi, i), up)) = row.path.split_last() else { return false };
    if row.kind != RowKind::Header || up.is_empty() || row.rails.is_empty() {
        return false;
    }
    let parent = vw.doc.node(up);
    match (&parent.kind, parent.tpl()) {
        (NodeKind::Block(b), Some(t)) if t.cat == Cat::Section => b.bodies[bi][i..].iter().all(blank),
        _ => false,
    }
}

/// The bars of the cards around a row.
pub(super) fn push_card_rails(lb: &mut Lb, vw: &View, row: &crate::doc::Row) {
    for card in rail_cards(vw, row) {
        lb.push("▌ ", Style::new().fg(dim(card.0, 0.35)).bg(rail_bg(card)));
    }
}

/// The background a rail's card gives (none for a flat one).
fn rail_bg((c, flat): (Color, bool)) -> Color {
    if flat {
        BG
    } else {
        card_body(c)
    }
}

/// Rows not drawn: a body's closing punctuation (`);`) and the
/// `end …;` line (the card shows where the block ends).
pub(super) fn hidden_row(vw: &View, ri: usize) -> bool {
    let Some(r) = vw.rows.get(ri) else { return false };
    if let RowKind::Open(1) = r.kind {
        // a clocked process: its `begin` and `if`s are the process itself,
        // only the reset branch's label is left (the `if (rst = ..)` row)
        if vw.doc.node(&r.path).tpl().map(is_seqproc).unwrap_or(false) && r.sub + 1 < 3 {
            return true;
        }
    }
    match r.kind {
        RowKind::Footer => true,
        // closing punctuation, and the `end if;` lines a template holds
        RowKind::Close(bi) => vw.doc.node(&r.path).tpl().and_then(|t| t.bodies.get(bi)).map(|bd| {
            let l = bd.close.split('\n').nth(r.sub).unwrap_or("").trim();
            // (`) return t is`: the type is on the function's own bar)
            bd.ctx == Ctx::Param || l.chars().all(|c| matches!(c, ')' | ';' | ' ' | ',')) || (l.starts_with("end ") && l.ends_with(';'))
        }).unwrap_or(false),
        _ => false,
    }
}

/// A clocked process (`process (clk)` or `process (all)`).
pub(super) fn is_seqproc(t: &template::Template) -> bool {
    matches!(t.id, "seqproc" | "seqproc_all")
}

/// A body's opening line as a section label (`port (` -> `ports`).
pub(super) fn section_label(text: &str) -> String {
    let t = text.trim().trim_end_matches('(').trim_end();
    let t = t.strip_suffix(" is").unwrap_or(t).trim();
    match t {
        "port" => "ports".into(),
        "generic" => "generics".into(),
        _ => t.to_string(),
    }
}

/// The cards a row sits in, innermost first: (card, the colour
/// its padding takes). A card's own rows are in it (the header on its bar).
pub(super) fn card_chain(vw: &View, row: &crate::doc::Row) -> Vec<(u64, Color)> {
    let mut out = Vec::new();
    let node = vw.doc.node(&row.path);
    if let Some(t) = node.tpl().filter(|t| is_card(t) && (row.kind == RowKind::Header || !flat_card(t))) {
        let c = node_color(node).unwrap_or(type_color(t));
        // the header too: no bar behind it, only its badge and fields stand out
        out.push((node.id, card_body(c)));
    }
    for k in (1..row.path.len()).rev() {
        let n = vw.doc.node(&row.path[..k]);
        if let Some(t) = n.tpl().filter(|t| is_card(t) && !flat_card(t)) {
            out.push((n.id, card_body(node_color(n).unwrap_or(type_color(t)))));
        }
    }
    out
}

/// How wide every card is, from all its rows (not only those
/// on screen: a card keeps its size while scrolling). A row is measured by
/// the VHDL line it makes (the badge stands for a keyword of about the same
/// length); a long list counts as its summary.
pub(super) fn card_widths(vw: &View, width: usize) -> HashMap<u64, usize> {
    // (the lines of one row from where its first one starts)
    let mut lens: HashMap<(u64, RowKind, usize), (usize, usize)> = HashMap::new();
    for (o, l) in vw.compiled.owner.iter().zip(vw.compiled.lines.iter()) {
        let e = lens.entry(*o).or_insert((l.len() - l.trim_start().len(), 0));
        e.1 = e.1.max(l.chars().count().saturating_sub(e.0));
    }
    let room = width.saturating_sub(24).max(40);
    let mut widths = HashMap::new();
    for (ri, row) in vw.rows.iter().enumerate() {
        if hidden_row(vw, ri) {
            continue;
        }
        let text = lens.get(&(row.id, row.kind, row.sub)).map_or(0, |l| l.1);
        let text = if row_list(vw, ri, room).is_some() { 48 } else { text.min(room) };
        let w = 6 + 2 * row.rails.len() + 4 + text;
        for (k, (id, _)) in card_chain(vw, row).iter().enumerate() {
            let e = widths.entry(*id).or_insert(0);
            *e = (*e).max(w + 2 + 2 * k);
        }
    }
    widths
}

/// A blank line before a row that starts a block next to
/// another one (cards apart; a comment stays with the block after it).
pub(super) fn gap_before(vw: &View, ri: usize) -> bool {
    let Some(r) = vw.rows.get(ri) else { return false };
    if r.kind != RowKind::Header || ri == 0 {
        return false;
    }
    let prev = &vw.rows[ri - 1];
    let p = &r.path;
    let blank = |n: &crate::doc::Node| matches!(&n.kind, NodeKind::Raw(t) if t.trim().is_empty());
    let comment = |n: &crate::doc::Node| n.tpl().map(crate::template::is_comment).unwrap_or(false);
    // a group of lines under a comment (map lines, ports, assignments): apart
    // from the lines before it, as the groups after a blank line are
    if let Some(&(bi, i)) = p.last() {
        if i > 0 && comment(vw.doc.node(p)) && crate::app::portgroup::group_size(vw.doc, p).is_some() {
            let before = &vw.doc.list(&p[..p.len() - 1], bi)[i - 1];
            if !blank(before) && !comment(before) {
                return true;
            }
        }
    }
    if prev.path.len() < p.len() || prev.path[..p.len() - 1] != p[..p.len() - 1] || prev.path[..p.len()] == p[..] {
        return false;
    }
    let sib = vw.doc.node(&prev.path[..p.len()]);
    let me = vw.doc.node(p);
    if blank(me) || blank(sib) || blank(vw.doc.node(&prev.path)) {
        return false;
    }
    let card = |n: &crate::doc::Node| n.tpl().map(is_card).unwrap_or(false);
    // the next branch of the same statement (`elsif` after `if`, `when` after
    // `when`): one structure, its bar goes on
    let branch = me.tpl().map(|t| matches!(t.id, "elsif" | "elsifgen" | "elsegen" | "when")).unwrap_or(false);
    !branch && !comment(sib) && (card(me) || card(sib))
}

/// The cards that get a closing line (entities, processes,
/// instances).
fn closed_card(t: &template::Template) -> bool {
    matches!(t.id, "entity" | "process" | "seqproc" | "seqproc_all" | "instance" | "compinst" | "plaininst" | "function" | "procedure")
}

/// Every line padded out to the right edge of each card it is in.
pub(super) fn fill_cards(lines: &mut [Drawing], widths: &HashMap<u64, usize>, max: usize) {
    for l in lines {
        let mut at = l.width;
        for (k, (id, tint)) in l.cards.iter().enumerate() {
            let to = widths.get(id).copied().unwrap_or(0).min(max);
            if to > at {
                let bg = if l.lit && k == 0 { lighten(*tint, 22) } else { *tint };
                l.line.spans.push(Span::styled(" ".repeat(to - at), Style::new().bg(bg)));
                at = to;
            }
        }
    }
}

/// Where the closing lines go: (line, from, to, colour), on the line after a
/// closed card's last line on screen (`area`: the lines there are; after the
/// last row of the file, the empty space below).
pub(super) fn card_ends(vw: &View, lines: &[Drawing], widths: &HashMap<u64, usize>, area: Rect) -> Vec<(usize, usize, usize, Color)> {
    let (width, h) = (area.width as usize, area.height as usize);
    let mut cards: HashMap<u64, (usize, Color)> = HashMap::new();
    for row in vw.rows.iter().filter(|r| r.kind == RowKind::Header) {
        let n = vw.doc.node(&row.path);
        if let Some(t) = n.tpl().filter(|t| closed_card(t)) {
            let c = node_color(n).unwrap_or(type_color(t));
            cards.insert(n.id, (6 + 2 * rail_cards(vw, row).len(), dim(c, 0.35)));
        }
    }
    let mut out = Vec::new();
    for l in 0..lines.len().min(h.saturating_sub(1)) {
        // below the last line drawn: only if that is the end of the file
        let next: &[(u64, Color)] = match lines.get(l + 1) {
            Some(m) => &m.cards,
            None if lines.len() < h => &[],
            None => break,
        };
        for (id, _) in &lines[l].cards {
            let Some(&(x0, c)) = cards.get(id) else { continue };
            let x1 = widths.get(id).copied().unwrap_or(0).min(width);
            if x1 > x0 && !next.iter().any(|(i, _)| i == id) {
                out.push((l + 1, x0, x1, c));
            }
        }
    }
    out
}

/// The closing lines (as thick as the cards' bars), where the line is blank.
pub(super) fn draw_ends(buf: &mut Buffer, ends: Vec<(usize, usize, usize, Color)>, area: Rect) {
    for (l, x0, x1, c) in ends {
        let y = area.y + l as u16;
        let xs = (area.x + x0 as u16)..(area.x + x1 as u16);
        if !xs.clone().all(|x| buf[(x, y)].symbol() == " ") {
            continue;
        }
        for x in xs {
            buf[(x, y)].set_symbol(CARD_END).set_fg(c);
        }
        // the bars around that end on the line above: down to the closing
        // line, so they do not stop short of it
        if y > area.y {
            for x in (area.x + 6..area.x + x0 as u16).step_by(2) {
                let above = buf[(x, y - 1)].clone();
                if above.symbol() == "▌" && buf[(x, y)].symbol() == " " {
                    buf[(x, y)].set_symbol(BAR_END).set_fg(above.fg);
                }
            }
        }
    }
}
