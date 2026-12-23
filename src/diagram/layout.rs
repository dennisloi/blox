//! Where a diagram's boxes go and how its wires run: columns by data flow,
//! channels with a track per net between them, lanes above the boxes for the
//! nets that skip columns.

use super::{Edge, Node};
use std::collections::{HashMap, HashSet, VecDeque};

/// Nets over the boxes: past this many they are tagged (`◂net`).
const MAX_LANES: usize = 40;

pub(super) struct Layout {
    /// the nets (`node:port` of the driver), in the order of their first wire
    pub nets: Vec<String>,
    /// the tracks of the channel right of each column
    pub tracks: Vec<Vec<String>>,
    pub width: usize,
    pub height: usize,
    /// the wires: a direction mask per cell (N=1 E=2 S=4 W=8)
    pub mask: Vec<Vec<u8>>,
    /// net -> the cells it covers
    pub net_cells: HashMap<String, Vec<(usize, usize)>>,
}

/// Place the boxes and run the wires.
pub(super) fn lay_out(nodes: &mut [Node], edges: &[Edge]) -> Layout {
    let cols = columns(nodes.len(), edges);
    for (n, col) in nodes.iter_mut().zip(cols) {
        n.col = col;
    }
    let ch = Channels::new(nodes, edges);
    nodes.iter_mut().for_each(size);
    let grid = place(nodes, edges, &ch);
    let (mask, net_cells) = route(nodes, edges, &ch, &grid);
    Layout { nets: ch.nets, tracks: ch.tracks, width: grid.width, height: grid.height, mask, net_cells }
}

/// The column of each box: the longest path over the data flow. What is a
/// loop's way back is decided by the distance from the inputs (breadth
/// first): an edge is forward when it goes farther; so parallel paths (two
/// packet generators fed by the same box) share their columns, and the box
/// that closes a loop goes last, not in the middle of one of its paths.
fn columns(count: usize, edges: &[Edge]) -> Vec<usize> {
    // (the first box is the inputs, the last one the outputs)
    let last = count - 1;
    let mut succ: Vec<Vec<usize>> = vec![Vec::new(); count];
    for e in edges {
        if e.d < last && e.s > 0 && e.s < last && e.d != e.s && !succ[e.d].contains(&e.s) {
            succ[e.d].push(e.s);
        }
    }
    let forward = forward(&succ, &distances(&succ, last));
    // longest path over the forward edges (acyclic)
    let mut col = vec![1usize; count];
    col[0] = 0;
    until_still(count, || {
        let mut changed = false;
        for &(v, w) in &forward {
            if col[w] < col[v] + 1 {
                col[w] = col[v] + 1;
                changed = true;
            }
        }
        changed
    });
    col[last] = col[1..last].iter().max().copied().unwrap_or(0) + 1;
    // a block goes as far right as what it drives allows
    until_still(count, || {
        let mut changed = false;
        for k in (1..last).rev() {
            let limit = edges.iter().filter(|e| e.d == k && e.s != k).map(|e| col[e.s]).min();
            if let Some(l) = limit.filter(|l| *l > col[k] + 1) {
                col[k] = l - 1;
                changed = true;
            }
        }
        changed
    });
    col
}

/// `step` until it changes nothing (at most `max` times).
fn until_still(max: usize, mut step: impl FnMut() -> bool) {
    for _ in 0..max {
        if !step() {
            break;
        }
    }
}

/// How far each box is from the inputs.
fn distances(succ: &[Vec<usize>], last: usize) -> Vec<usize> {
    const FAR: usize = usize::MAX;
    let mut driven = vec![false; succ.len()];
    succ[1..].iter().flatten().for_each(|&k| driven[k] = true);
    let mut dist = vec![FAR; succ.len()];
    dist[0] = 0;
    let mut queue = VecDeque::from([0]);
    // what nothing inside drives starts next to the inputs too
    for k in 1..last {
        if !driven[k] && !succ[0].contains(&k) {
            dist[k] = 1;
            queue.push_back(k);
        }
    }
    loop {
        while let Some(v) = queue.pop_front() {
            for &w in &succ[v] {
                if dist[w] == FAR {
                    dist[w] = dist[v] + 1;
                    queue.push_back(w);
                }
            }
        }
        // a loop nothing reaches: from its first box
        let Some(k) = (1..last).find(|&k| dist[k] == FAR) else { return dist };
        dist[k] = 1;
        queue.push_back(k);
    }
}

/// The edges without the loops' ways back: those are in a loop (their target
/// reaches their source) and do not go farther from the inputs.
fn forward(succ: &[Vec<usize>], dist: &[usize]) -> Vec<(usize, usize)> {
    let reaches = |from: usize, to: usize| -> bool {
        let mut seen = vec![false; succ.len()];
        let mut stack = vec![from];
        while let Some(v) = stack.pop() {
            if v == to {
                return true;
            }
            if !std::mem::replace(&mut seen[v], true) {
                stack.extend(succ[v].iter().copied());
            }
        }
        false
    };
    let all = succ.iter().enumerate().flat_map(|(v, l)| l.iter().map(move |&w| (v, w)));
    all.filter(|&(v, w)| dist[w] > dist[v] || !reaches(w, v)).collect()
}

/// Wires run through the channel between neighbouring columns; a net that
/// skips columns (or goes back, a loop) runs up its channel to a lane of its
/// own above the boxes, along it, and down the channel before the box it
/// reaches.
struct Channels {
    nets: Vec<String>,
    tracks: Vec<Vec<String>>,
    lanes: Vec<String>,
}

impl Channels {
    fn new(nodes: &mut [Node], edges: &[Edge]) -> Channels {
        let ncols = nodes.last().map_or(0, |n| n.col) + 1;
        let mut ch = Channels { nets: Vec::new(), tracks: vec![Vec::new(); ncols], lanes: Vec::new() };
        let add = |list: &mut Vec<String>, net: &String| {
            if !list.contains(net) {
                list.push(net.clone());
            }
        };
        for e in edges {
            let net = e.net();
            add(&mut ch.nets, &net);
            let (from, to) = (nodes[e.d].col, nodes[e.s].col);
            if to == from + 1 {
                add(&mut ch.tracks[from], &net);
            } else if to >= 1 && (ch.lanes.contains(&net) || ch.lanes.len() < MAX_LANES) {
                add(&mut ch.lanes, &net);
                add(&mut ch.tracks[from], &net);
                add(&mut ch.tracks[to - 1], &net);
            } else {
                nodes[e.d].outputs[e.po].tag = true;
                nodes[e.s].inputs[e.pi].tag = true;
            }
        }
        ch
    }
}

/// A box's size (a tag adds `◂net` / `net▸` to the port's line).
fn size(n: &mut Node) {
    let len = |s: &String| s.chars().count();
    let widest = |ports: &[super::PortRef]| ports.iter().map(|p| len(&p.name) + p.net.as_ref().filter(|_| p.tag).map_or(0, |n| len(n) + 2)).max().unwrap_or(0);
    let (left, right) = (widest(&n.inputs), widest(&n.outputs));
    let rows = n.inputs.len().max(n.outputs.len());
    if n.pseudo {
        n.w = left.max(right) + 1;
        n.h = rows.max(1);
        return;
    }
    let badges = n.clocks.iter().chain(n.resets.iter()).map(|c| len(c) + 3).sum::<usize>();
    // (a process shows its kind instead of a unit)
    let kind = match n.process {
        Some(_) if n.clocks.is_empty() => 21,
        Some(_) => 15,
        None => len(&n.unit),
    };
    n.w = (left + right + 5).max(len(&n.label) + 4).max(kind + 4).max(badges + 2).min(100);
    n.h = 3 + rows + usize::from(n.has_badges());
}

/// The columns on the canvas: where they start, how wide they are.
struct Grid {
    x: Vec<usize>,
    w: Vec<usize>,
    width: usize,
    height: usize,
}

fn place(nodes: &mut [Node], edges: &[Edge], ch: &Channels) -> Grid {
    let ncols = ch.tracks.len();
    // a box without wires (clocks and resets only, `clk_rst`) goes to a
    // column that is as wide already, not widening the one it was in
    let wired: HashSet<usize> = edges.iter().flat_map(|e| [e.d, e.s]).collect();
    let lone: Vec<usize> = (0..nodes.len()).filter(|k| !nodes[*k].pseudo && !wired.contains(k)).collect();
    for &k in &lone {
        let width_of = |c: usize| nodes.iter().enumerate().filter(|(j, n)| n.col == c && !lone.contains(j)).map(|(_, n)| n.w).max().unwrap_or(0);
        if let Some(c) = (1..ncols - 1).min_by_key(|&c| (nodes[k].w.saturating_sub(width_of(c)), usize::MAX - width_of(c))) {
            nodes[k].col = c;
        }
    }
    let mut g = Grid { x: Vec::new(), w: vec![0; ncols], width: 0, height: 0 };
    for n in nodes.iter() {
        g.w[n.col] = g.w[n.col].max(n.w);
    }
    let mut x = 1;
    for (w, tracks) in g.w.iter().zip(&ch.tracks) {
        g.x.push(x);
        x += w + 3 + tracks.len() * 2;
    }
    g.width = x + 2;
    // the lanes, then a blank row, then the boxes
    let top = 1 + ch.lanes.len() + usize::from(!ch.lanes.is_empty());
    g.height = top;
    // down each column, column by column: a box level with what drives it
    // (the mean height of its drivers on the left), in that order; boxes
    // without wires at the bottom
    for c in 0..ncols {
        let level = |k: usize| -> usize {
            if lone.contains(&k) {
                return usize::MAX;
            }
            let ys: Vec<usize> = edges.iter().filter(|e| e.s == k && nodes[e.d].col < c).map(|e| nodes[e.d].y).collect();
            if ys.is_empty() { top } else { ys.iter().sum::<usize>() / ys.len() }
        };
        let mut order: Vec<(usize, usize)> = (0..nodes.len()).filter(|&k| nodes[k].col == c).map(|k| (level(k), k)).collect();
        order.sort();
        let mut y = top;
        for (want, k) in order {
            let n = &mut nodes[k];
            n.x = if n.pseudo && c == 0 { g.x[0] + g.w[0] - n.w } else { g.x[c] };
            n.y = if want == usize::MAX { y } else { y.max(want) };
            y = n.y + n.h + 2;
        }
        g.height = g.height.max(y);
    }
    g.height += 2;
    g
}

/// The wires on the canvas.
struct Wires {
    mask: Vec<Vec<u8>>,
    cells: HashMap<String, Vec<(usize, usize)>>,
}

impl Wires {
    /// A net through these corners.
    fn run(&mut self, net: String, corners: &[(usize, usize)]) {
        let cells = self.cells.entry(net).or_default();
        for c in corners.windows(2) {
            segment(&mut self.mask, cells, c[0], c[1]);
        }
    }
}

fn segment(mask: &mut [Vec<u8>], cells: &mut Vec<(usize, usize)>, (x0, y0): (usize, usize), (x1, y1): (usize, usize)) {
    // along the row, or up / down the column
    let flat = y0 == y1;
    let (from, to) = if flat { (x0.min(x1), x0.max(x1)) } else { (y0.min(y1), y0.max(y1)) };
    let (back, on) = if flat { (8, 2) } else { (1, 4) };
    for at in from..=to {
        let (x, y) = if flat { (at, y0) } else { (x0, at) };
        let Some(cell) = mask.get_mut(y).and_then(|r| r.get_mut(x)) else { continue };
        if at > from {
            *cell |= back;
        }
        if at < to {
            *cell |= on;
        }
        cells.push((x, y));
    }
}

fn route(nodes: &[Node], edges: &[Edge], ch: &Channels, g: &Grid) -> (Vec<Vec<u8>>, HashMap<String, Vec<(usize, usize)>>) {
    let mut wires = Wires { mask: vec![vec![0u8; g.width]; g.height], cells: HashMap::new() };
    // a net's track in the channel right of column `c`
    let track = |c: usize, net: &String| g.x[c] + g.w[c] + 2 + ch.tracks[c].iter().position(|n| n == net).unwrap_or(0) * 2;
    let ends = |e: &Edge| (nodes[e.d].pin(true, e.po), nodes[e.s].pin(false, e.pi));
    let next = |e: &Edge| nodes[e.s].col == nodes[e.d].col + 1;
    for e in edges.iter().filter(|e| next(e)) {
        let net = e.net();
        let x = track(nodes[e.d].col, &net);
        let (from, to) = ends(e);
        wires.run(net, &[from, (x, from.1), (x, to.1), to]);
    }
    // nets over a lane: up from the driver's channel, along, down to the target's
    for e in edges.iter().filter(|e| !next(e) && nodes[e.s].col > 0) {
        let net = e.net();
        let Some(lane) = ch.lanes.iter().position(|l| *l == net) else { continue };
        let (x0, x1, y) = (track(nodes[e.d].col, &net), track(nodes[e.s].col - 1, &net), 1 + lane);
        let (from, to) = ends(e);
        wires.run(net, &[from, (x0, from.1), (x0, y), (x1, y), (x1, to.1), to]);
    }
    (wires.mask, wires.cells)
}
