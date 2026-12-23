//! Block diagram of one level of the design (experimental).
//!
//! The architecture of a unit: its inputs on the left, its outputs on the
//! right, its instances as boxes in between, placed in columns by data flow
//! (a box goes right of everything that drives it). Each process is a box
//! too: it reads the signals of its body and drives those it assigns (that
//! someone else reads; the rest are its own registers). Concurrent
//! assignments are followed through, constants and literals are not wires.
//! Each net has a colour; with a box (or a net) selected, the other wires dim.
//! Clocks (`clk…`) and resets (`rst…` / `…reset…`) are not wired: each box
//! names its clock and reset in its header, and the boxes of one clock
//! domain share a colour. Other nets are routed in the channels between the
//! columns, one vertical track per net; nets that skip columns run along
//! lanes above the boxes.

mod boxes;
mod layout;
pub(crate) mod nets;
pub mod states;

use crate::design::Index;
use std::collections::{HashMap, HashSet};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ink {
    Box,
    BoxSel,
    Title,
    Unit,
    Port,
    /// a wire in colour n
    Net(u8),
    /// a wire away from the selection
    NetDim,
    WireSel,
    Clock,
    Reset,
    Pin,
    Dim,
    /// clock domain colour n
    Domain(u8),
    /// a process box's kind line: clocked / combinational
    ProcSeq,
    ProcComb,
}

#[derive(Clone, Copy, Debug)]
pub struct Cell {
    pub ch: char,
    pub ink: Ink,
}

#[derive(Clone, Debug)]
pub struct PortRef {
    pub name: String,
    pub net: Option<String>,
    /// the net goes further than the next column: a tag, not a wire
    pub tag: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Node {
    /// instance label (`in` / `out` for the unit's own ports)
    pub label: String,
    pub unit: String,
    pub inputs: Vec<PortRef>,
    pub outputs: Vec<PortRef>,
    pub clocks: Vec<String>,
    pub resets: Vec<String>,
    pub col: usize,
    /// position on the canvas
    pub x: usize,
    pub y: usize,
    pub w: usize,
    pub h: usize,
    pub pseudo: bool,
    pub known: bool,
    /// a process of this architecture: its line
    pub process: Option<u32>,
}

pub struct Diagram {
    pub unit: String,
    pub nodes: Vec<Node>,
    /// connections by driver (`node:port`), and how they are shown
    pub nets: Vec<String>,
    pub labels: Vec<String>,
    pub edges: Vec<Edge>,
    pub width: usize,
    pub height: usize,
    /// (net, cells it covers) for highlighting
    pub net_cells: HashMap<String, Vec<(usize, usize)>>,
    /// clock -> domain colour
    pub domains: Vec<String>,
    /// net -> its colour (neighbouring tracks differ)
    pub net_color: HashMap<String, u8>,
    pub canvas: Canvas,
}

impl Node {
    fn has_badges(&self) -> bool {
        !self.clocks.is_empty() || !self.resets.is_empty()
    }

    /// Where the wire of output / input `i` leaves the box.
    fn pin(&self, out: bool, i: usize) -> (usize, usize) {
        let y = if self.pseudo { self.y + i } else { self.y + 2 + usize::from(self.has_badges()) + i };
        (if out { self.x + self.w } else { self.x.saturating_sub(1) }, y)
    }
}

/// A connection: output `po` of node `d` reaches input `pi` of node `s`
/// (directly, or through assignments).
#[derive(Clone, Debug)]
pub struct Edge {
    pub d: usize,
    pub po: usize,
    pub s: usize,
    pub pi: usize,
}

impl Edge {
    /// What drives it (`node:port`): the net's name in the diagram.
    fn net(&self) -> String {
        format!("{}:{}", self.d, self.po)
    }
}

const DOMAIN_COLORS: u8 = 6;
/// how many wire colours the view has
pub const NET_COLORS: u8 = 8;

/// Build the diagram of `unit`'s architecture.
pub fn build(idx: &Index, unit: &str, sel_net: Option<&str>, sel_box: Option<usize>) -> Option<Diagram> {
    let unit = unit.to_ascii_lowercase();
    let boxes::Boxes { mut nodes, edges, domains } = boxes::find(idx, &unit)?;
    let l = layout::lay_out(&mut nodes, &edges);
    let labels = l.nets.iter().map(|k| net_label(idx, &nodes, k)).collect();
    // colours: by track in the channel, so the wires side by side differ;
    // tags (no track) by their order
    let mut net_color: HashMap<String, u8> = HashMap::new();
    for (i, k) in l.tracks.iter().flat_map(|t| t.iter().enumerate()) {
        net_color.insert(k.clone(), (i % NET_COLORS as usize) as u8);
    }
    for (i, k) in l.nets.iter().enumerate() {
        net_color.entry(k.clone()).or_insert((i % NET_COLORS as usize) as u8);
    }
    let mut d = Diagram { unit, nodes, nets: l.nets, labels, edges, width: l.width, height: l.height, net_cells: l.net_cells, domains, net_color, canvas: Vec::new() };
    d.canvas = render(&d, &l.mask, sel_net, sel_box);
    Some(d)
}

/// `net (box.port)` of a connection's driver (`node:port`).
fn net_label(idx: &Index, nodes: &[Node], key: &str) -> String {
    let (d, o) = key.split_once(':').map(|(a, b)| (a.parse().unwrap_or(0), b.parse().unwrap_or(0))).unwrap_or((0, 0));
    let n: &Node = &nodes[d];
    let port = n.outputs.get(o);
    let net = port.and_then(|p| p.net.clone()).unwrap_or_default();
    format!("{} ({}.{})", boxes::spell(idx, &net), n.label, port.map(|p| p.name.as_str()).unwrap_or_default())
}

/// The canvas: rows of cells.
pub type Canvas = Vec<Vec<Cell>>;

fn wire_char(m: u8) -> char {
    match m {
        0b0101 | 0b0001 | 0b0100 => '│',
        0b1010 | 0b0010 | 0b1000 => '─',
        0b0110 => '┌',
        0b1100 => '┐',
        0b0011 => '└',
        0b1001 => '┘',
        0b0111 => '├',
        0b1101 => '┤',
        0b1110 => '┬',
        0b1011 => '┴',
        0b1111 => '┼',
        _ => ' ',
    }
}

fn render(d: &Diagram, mask: &[Vec<u8>], sel_net: Option<&str>, sel_box: Option<usize>) -> Canvas {
    let blank = Cell { ch: ' ', ink: Ink::Dim };
    let mut c: Canvas = vec![vec![blank; d.width]; d.height];
    // what stays in colour: the selected net, or the nets of the selected box
    let active: Option<HashSet<String>> = match (sel_net, sel_box) {
        (Some(n), _) => Some([n.to_string()].into_iter().collect()),
        (None, Some(b)) => Some(d.nets_of(b).into_iter().collect()),
        _ => None,
    };
    // the ink of a net
    let net_ink = |key: &str| -> Ink {
        if Some(key) == sel_net {
            Ink::WireSel
        } else if active.as_ref().map(|a| !a.contains(key)).unwrap_or(false) {
            Ink::NetDim
        } else {
            Ink::Net(d.net_color.get(key).copied().unwrap_or(0))
        }
    };
    // cell -> its nets; where wires cross, the one in colour wins
    let mut owner: HashMap<(usize, usize), Vec<&str>> = HashMap::new();
    for (k, cells) in &d.net_cells {
        for cell in cells {
            owner.entry(*cell).or_default().push(k.as_str());
        }
    }
    let rank = |i: Ink| match i {
        Ink::WireSel => 0,
        Ink::Net(_) => 1,
        _ => 2,
    };
    for (y, row) in mask.iter().enumerate() {
        for (x, m) in row.iter().enumerate() {
            if *m != 0 {
                let mut keys = owner.get(&(x, y)).cloned().unwrap_or_default();
                keys.sort();
                let ink = keys.iter().map(|k| net_ink(k)).min_by_key(|i| rank(*i)).unwrap_or(Ink::NetDim);
                c[y][x] = Cell { ch: wire_char(*m), ink };
            }
        }
    }
    // the net at a port of node k (an output: the one it drives)
    let port_ink = |k: usize, out: bool, i: usize, idle: Ink| -> Ink {
        let key = d.edges.iter().find(|e| if out { e.d == k && e.po == i } else { e.s == k && e.pi == i }).map(|e| format!("{}:{}", e.d, e.po));
        match key {
            Some(key) => match net_ink(&key) {
                Ink::NetDim => Ink::Dim,
                i => i,
            },
            None if active.is_some() => Ink::Dim,
            None => idle,
        }
    };
    let put = |c: &mut Canvas, x: usize, y: usize, s: &str, ink: Ink| {
        for (k, ch) in s.chars().enumerate() {
            if y < c.len() && x + k < c[y].len() {
                c[y][x + k] = Cell { ch, ink };
            }
        }
    };
    let domain_of = |n: &Node| -> Ink {
        match n.clocks.first().and_then(|ck| d.domains.iter().position(|x| x == ck)) {
            Some(i) => Ink::Domain((i % DOMAIN_COLORS as usize) as u8),
            None => Ink::Box,
        }
    };
    for (k, n) in d.nodes.iter().enumerate() {
        if n.pseudo {
            let pin = |out: bool, i: usize| port_ink(k, out, i, Ink::Pin);
            for (i, p) in n.outputs.iter().enumerate() {
                put(&mut c, n.x + n.w - p.name.chars().count() - 1, n.y + i, &p.name, pin(true, i));
                put(&mut c, n.x + n.w - 1, n.y + i, if p.tag { "▸" } else { "▶" }, pin(true, i));
            }
            for (i, p) in n.inputs.iter().enumerate() {
                put(&mut c, n.x, n.y + i, if p.tag { "◂" } else { "▶" }, pin(false, i));
                put(&mut c, n.x + 1, n.y + i, &p.name, pin(false, i));
            }
            continue;
        }
        let ink = if Some(k) == sel_box { Ink::BoxSel } else { domain_of(n) };
        let (x, y, w, h) = (n.x, n.y, n.w, n.h);
        // frame: a process's is dashed (it is logic here, not a unit)
        let (hz, vt) = if n.process.is_some() { ("┄", "┆") } else { ("─", "│") };
        put(&mut c, x, y, &format!("╭{}╮", hz.repeat(w - 2)), ink);
        for r in 1..h - 1 {
            put(&mut c, x, y + r, vt, ink);
            put(&mut c, x + 1, y + r, &" ".repeat(w - 2), Ink::Dim);
            put(&mut c, x + w - 1, y + r, vt, ink);
        }
        put(&mut c, x, y + h - 1, &format!("╰{}╯", hz.repeat(w - 2)), ink);
        // title: label : unit
        let title: String = format!(" {} ", n.label).chars().take(w - 2).collect();
        put(&mut c, x + 1, y, &title, Ink::Title);
        let (unit, unit_ink) = match n.process {
            Some(_) if !n.clocks.is_empty() => ("clocked process".to_string(), Ink::ProcSeq),
            Some(_) => ("combinational process".to_string(), Ink::ProcComb),
            None => (n.unit.clone(), if n.known { Ink::Unit } else { Ink::Dim }),
        };
        let unit: String = unit.chars().take(w - 3).collect();
        put(&mut c, x + 2, y + 1, &unit, unit_ink);
        let mut row = y + 2;
        if !n.clocks.is_empty() || !n.resets.is_empty() {
            let mut xx = x + 2;
            for ck in &n.clocks {
                put(&mut c, xx, row, &format!("⏱{ck}"), Ink::Clock);
                xx += ck.chars().count() + 2;
            }
            for r in &n.resets {
                if xx + r.chars().count() + 1 < x + w - 1 {
                    put(&mut c, xx, row, &format!("⟲{r}"), Ink::Reset);
                    xx += r.chars().count() + 2;
                }
            }
            row += 1;
        }
        let tag_ink = |out: bool, i: usize| port_ink(k, out, i, Ink::Pin);
        for (i, p) in n.inputs.iter().enumerate() {
            put(&mut c, x, row + i, "┤", ink);
            let name: String = p.name.chars().take(w - 3).collect();
            put(&mut c, x + 1, row + i, &name, if p.net.is_some() { Ink::Port } else { Ink::Dim });
            if p.tag {
                let t = format!(" ◂{}", p.net.clone().unwrap_or_default());
                let right = n.outputs.get(i).map(|q| q.name.chars().count() + if q.tag { q.net.as_ref().map(|x| x.chars().count() + 2).unwrap_or(0) } else { 0 }).unwrap_or(0);
                let room = (w - 2).saturating_sub(right + name.chars().count() + 1);
                let t: String = t.chars().take(room).collect();
                put(&mut c, x + 1 + name.chars().count(), row + i, &t, tag_ink(false, i));
            }
        }
        for (i, p) in n.outputs.iter().enumerate() {
            put(&mut c, x + w - 1, row + i, "├", ink);
            let name: String = p.name.chars().take(w.saturating_sub(4)).collect();
            let nx = x + w - 1 - name.chars().count();
            put(&mut c, nx, row + i, &name, if p.net.is_some() { Ink::Port } else { Ink::Dim });
            if p.tag {
                let t = format!("{}▸ ", p.net.clone().unwrap_or_default());
                // what the input on this row takes
                let left = n.inputs.get(i).map(|q| q.name.chars().count() + if q.tag { q.net.as_ref().map(|x| x.chars().count() + 2).unwrap_or(0) } else { 0 }).unwrap_or(0);
                let room = (w - 2).saturating_sub(left + name.chars().count() + 1);
                let t: String = t.chars().rev().take(room).collect::<Vec<_>>().into_iter().rev().collect();
                put(&mut c, nx.saturating_sub(t.chars().count()), row + i, &t, tag_ink(true, i));
            }
        }
    }
    c
}

impl Diagram {
    /// Draw again with another selection (net / box).
    pub fn redraw(&mut self, idx: &Index, sel_net: Option<&str>, sel_box: Option<usize>) {
        if let Some(d) = build(idx, &self.unit, sel_net, sel_box) {
            *self = d;
        }
    }

    /// Connections of a box (as driver or as sink).
    pub fn nets_of(&self, k: usize) -> Vec<String> {
        let mut v: Vec<String> = Vec::new();
        for e in self.edges.iter().filter(|e| e.d == k || e.s == k) {
            let key = format!("{}:{}", e.d, e.po);
            if !v.contains(&key) {
                v.push(key);
            }
        }
        v
    }
}

