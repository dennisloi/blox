//! A state machine as a drawing: its states one under the other, an arrow
//! to the next one straight down, all others through lanes on the right, one
//! lane for each state they lead to. Where two lines only cross there is a
//! `┼`, a line never goes on from there.

use crate::fsm::Machine;

/// Whose a character is, for its colour.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Of {
    Nothing,
    Box(usize),
    Name(usize),
    /// what a waveform says about the state
    Seen(usize),
    /// an arrow's own part, with its condition
    Arrow(usize),
    /// the part it shares with the others to that state
    Lane(usize),
}

#[derive(Clone, Copy, Debug)]
pub struct Cell {
    pub ch: char,
    pub of: Of,
}

/// From a state to another, whatever the ways.
#[derive(Clone, Debug, PartialEq)]
pub struct Arrow {
    /// None: from any state
    pub from: Option<usize>,
    pub to: usize,
    /// the conditions, one for each way
    pub when: Vec<String>,
    /// the assignments
    pub rows: Vec<u64>,
}

impl Arrow {
    pub fn condition(&self) -> String {
        self.when.join("  or  ")
    }
}

pub struct Drawing {
    pub canvas: Vec<Vec<Cell>>,
    pub width: usize,
    /// the states from top to bottom, and the rows of each: (first, last)
    pub order: Vec<usize>,
    pub at: Vec<(usize, usize)>,
}

/// Longest condition written out.
const LONG: usize = 44;
/// Left of the boxes.
const X: usize = 2;

pub fn arrows(m: &Machine) -> Vec<Arrow> {
    let place = |s: &String| m.states.iter().position(|x| x == s);
    let mut out: Vec<Arrow> = Vec::new();
    for x in &m.moves {
        let Some(to) = place(&x.to) else { continue };
        let from: Vec<Option<usize>> = if x.from.is_empty() { vec![None] } else { x.from.iter().filter_map(place).map(Some).collect() };
        // (staying is no arrow)
        for f in from.into_iter().filter(|f| *f != Some(to)) {
            let (when, row) = (x.condition(), x.row);
            match out.iter_mut().find(|a| (a.from, a.to) == (f, to)) {
                Some(a) => {
                    a.rows.push(row);
                    if !a.when.contains(&when) {
                        a.when.push(when);
                    }
                }
                None => out.push(Arrow { from: f, to, when: vec![when], rows: vec![row] }),
            }
        }
    }
    out
}

/// The states so that many arrows only go to the next one: as declared, or
/// each followed by one it leads to.
fn order(n: usize, start: usize, arrows: &[Arrow]) -> Vec<usize> {
    let declared: Vec<usize> = std::iter::once(start).chain((0..n).filter(|s| *s != start)).collect();
    let mut chain = vec![start];
    while chain.len() < n {
        let last = chain[chain.len() - 1];
        let left = |s: &usize| !chain.contains(s);
        let next = arrows.iter().filter(|a| a.from == Some(last)).map(|a| a.to).filter(left).min();
        let reached = || (0..n).filter(left).find(|s| arrows.iter().any(|a| a.to == *s && a.from.is_some_and(|f| chain.contains(&f))));
        let s = next.or_else(reached).or_else(|| (0..n).find(left)).unwrap_or(start);
        chain.push(s);
    }
    let straight = |o: &[usize]| o.windows(2).filter(|w| arrows.iter().any(|a| a.from == Some(w[0]) && a.to == w[1])).count();
    if straight(&chain) > straight(&declared) { chain } else { declared }
}

/// Lines as the directions they leave a character in.
const UP: u8 = 1;
const DOWN: u8 = 2;
const LEFT: u8 = 4;
const RIGHT: u8 = 8;

fn line(mask: u8) -> char {
    match mask {
        m if m == UP | DOWN => '│',
        m if m == LEFT | RIGHT => '─',
        m if m == DOWN | LEFT => '╮',
        m if m == UP | LEFT => '╯',
        m if m == DOWN | RIGHT => '╭',
        m if m == UP | RIGHT => '╰',
        m if m == UP | DOWN | LEFT => '┤',
        m if m == UP | DOWN | RIGHT => '├',
        m if m == LEFT | RIGHT | DOWN => '┬',
        m if m == LEFT | RIGHT | UP => '┴',
        m if m == UP | DOWN | LEFT | RIGHT => '┼',
        m if m & (UP | DOWN) != 0 => '│',
        _ => '─',
    }
}

struct Paper(Vec<Vec<(Cell, u8)>>);

impl Paper {
    fn cell(&mut self, x: usize, y: usize) -> &mut (Cell, u8) {
        while self.0.len() <= y {
            self.0.push(Vec::new());
        }
        let row = &mut self.0[y];
        if row.len() <= x {
            row.resize(x + 1, (Cell { ch: ' ', of: Of::Nothing }, 0));
        }
        &mut row[x]
    }

    fn text(&mut self, x: usize, y: usize, t: &str, of: Of) {
        for (k, ch) in t.chars().enumerate() {
            *self.cell(x + k, y) = (Cell { ch, of }, 0);
        }
    }

    fn draw(&mut self, x: usize, y: usize, mask: u8, of: Of) {
        let c = self.cell(x, y);
        c.1 |= mask;
        // (a crossing keeps the colour of the lane)
        if !matches!(c.0.of, Of::Lane(_)) {
            c.0.of = of;
        }
        c.0.ch = line(c.1);
    }

    /// From `a` to `b` in row `y`, both ends of it only half.
    fn across(&mut self, y: usize, a: usize, b: usize, of: Of) {
        for x in a..=b {
            self.draw(x, y, if x > a { LEFT } else { 0 } | if x < b { RIGHT } else { 0 }, of);
        }
    }

    fn down(&mut self, x: usize, a: usize, b: usize, of: Of) {
        for y in a..=b {
            self.draw(x, y, if y > a { UP } else { 0 } | if y < b { DOWN } else { 0 }, of);
        }
    }
}

fn short(t: &str) -> String {
    if t.chars().count() > LONG { format!("{}…", t.chars().take(LONG - 1).collect::<String>()) } else { t.to_string() }
}

/// `seen`: a line about each state; `times`: how often each arrow was taken.
pub fn draw(states: &[String], start: usize, arrows: &[Arrow], seen: &[String], times: &[Option<usize>]) -> Drawing {
    let order = order(states.len(), start, arrows);
    // `any state` is on top, when something comes from there
    let any = arrows.iter().any(|a| a.from.is_none());
    let boxes: Vec<Option<usize>> = any.then_some(None).into_iter().chain(order.iter().map(|s| Some(*s))).collect();
    let place = |s: Option<usize>| boxes.iter().position(|b| *b == s).unwrap_or(0);
    let label = |k: usize| {
        let c = short(&arrows[k].condition());
        match times.get(k).copied().flatten() {
            Some(n) => format!("{c}  {n}×"),
            None => c,
        }
    };
    let name = |b: Option<usize>| b.map_or("any state", |s| states[s].as_str());
    let wide = |t: &str| t.chars().count();
    let w = boxes.iter().map(|b| wide(name(*b)) + 2).chain(seen.iter().map(|s| wide(s))).max().unwrap_or(4).max(9) + 4;
    let straight = |a: &Arrow| place(Some(a.to)) == place(a.from) + 1;

    // where each box is, its arrows out and the lane into it a row each
    let mut y = 0;
    let mut at: Vec<(usize, usize)> = Vec::new();
    let mut out: Vec<(usize, usize)> = Vec::new();
    let mut into: Vec<Option<usize>> = vec![None; states.len()];
    for (p, b) in boxes.iter().enumerate() {
        let leave: Vec<usize> = (0..arrows.len()).filter(|k| arrows[*k].from == *b && !straight(&arrows[*k])).collect();
        let comes: Vec<usize> = b.map(|s| arrows.iter().filter(|a| a.to == s && !straight(a)).map(|a| place(a.from)).collect()).unwrap_or_default();
        // from above it comes in at the top, else below what leaves
        let first = comes.iter().filter(|c| **c < p).count() * 2 > comes.len();
        let mut row = y + 1;
        if let Some(s) = b.filter(|_| !comes.is_empty() && first) {
            into[s] = Some(row);
            row += 1;
        }
        for k in leave {
            out.push((k, row));
            row += 1;
        }
        if let Some(s) = b.filter(|_| !comes.is_empty() && !first) {
            into[s] = Some(row);
            row += 1;
        }
        let inside = if b.is_some() && !seen.is_empty() { 2 } else { 1 };
        let last = row.max(y + 1 + inside);
        at.push((y, last));
        let next = boxes.get(p + 1).is_some_and(|n| arrows.iter().any(|a| a.from == *b && Some(a.to) == *n));
        y = last + if next { 3 } else { 2 };
    }

    // the lanes: those that overlap next to each other, short ones inside
    let mut lanes: Vec<(usize, usize, usize)> = (0..states.len()).filter_map(|s| into[s].map(|i| (s, i))).map(|(s, i)| {
        let rows = out.iter().filter(|(k, _)| arrows[*k].to == s).map(|o| o.1).chain([i]);
        (s, rows.clone().min().unwrap_or(i), rows.max().unwrap_or(i))
    }).collect();
    lanes.sort_by_key(|l| (l.2 - l.1, l.0));
    let mut taken: Vec<Vec<(usize, usize)>> = Vec::new();
    let mut lane = vec![0; states.len()];
    for (s, a, b) in lanes {
        let free = taken.iter().position(|t| t.iter().all(|(c, d)| b < *c || a > *d));
        let n = free.unwrap_or_else(|| {
            taken.push(Vec::new());
            taken.len() - 1
        });
        taken[n].push((a, b));
        lane[s] = n;
    }
    let side = out.iter().map(|(k, _)| wide(&label(*k))).max().unwrap_or(0);
    let below = (0..arrows.len()).filter(|k| straight(&arrows[*k])).map(|k| wide(&label(k))).max().unwrap_or(0);
    let first = (X + w + side + 5).max(X + w / 2 + below + 5);
    let lane_x = |s: usize| first + 3 * lane[s];

    let mut p = Paper(Vec::new());
    for (s, i) in into.iter().enumerate().filter_map(|(s, i)| i.map(|i| (s, i))) {
        let rows: Vec<usize> = out.iter().filter(|(k, _)| arrows[*k].to == s).map(|o| o.1).chain([i]).collect();
        let (a, b) = (rows.iter().min().copied().unwrap_or(i), rows.iter().max().copied().unwrap_or(i));
        p.down(lane_x(s), a, b, Of::Lane(s));
    }
    for (s, i) in into.iter().enumerate().filter_map(|(s, i)| i.map(|i| (s, i))) {
        p.across(i, X + w, lane_x(s), Of::Lane(s));
        *p.cell(X + w, i) = (Cell { ch: '◀', of: Of::Lane(s) }, 0);
    }
    for (k, row) in &out {
        p.across(*row, X + w - 1, lane_x(arrows[*k].to), Of::Arrow(*k));
        p.text(X + w + 1, *row, &format!(" {} ", label(*k)), Of::Arrow(*k));
    }
    for (b, (top, last)) in boxes.iter().zip(&at) {
        // (`any state` is none: no box around it)
        let Some(s) = b else {
            p.text(X + 3, top + 1, name(*b), Of::Nothing);
            continue;
        };
        let of = Of::Box(*s);
        p.text(X, *top, &format!("╭{}╮", "─".repeat(w - 2)), of);
        p.text(X, *last, &format!("╰{}╯", "─".repeat(w - 2)), of);
        for y in top + 1..*last {
            p.text(X, y, "│", of);
            let leaves = out.iter().any(|o| o.1 == y);
            p.text(X + w - 1, y, if leaves { "├" } else { "│" }, of);
        }
        p.text(X + 4, top + 1, name(*b), Of::Name(*s));
        if let Some(t) = seen.get(*s) {
            p.text(X + 4, top + 2, t, Of::Seen(*s));
        }
    }
    for (k, a) in arrows.iter().enumerate().filter(|(_, a)| straight(a)) {
        let (from, to) = (at[place(a.from)].1, at[place(Some(a.to))].0);
        let x = X + w / 2;
        if a.from.is_some() {
            p.text(x, from, "┬", Of::Arrow(k));
        }
        p.down(x, from + 1, to - 1, Of::Arrow(k));
        p.text(x, to - 1, "▼", Of::Arrow(k));
        p.text(x + 2, from + 1, &label(k), Of::Arrow(k));
    }
    let width = p.0.iter().map(|r| r.len()).max().unwrap_or(0);
    let canvas = p.0.into_iter().map(|r| r.into_iter().map(|c| c.0).collect()).collect();
    Drawing { canvas, width, at: at.into_iter().skip(any as usize).collect(), order }
}
