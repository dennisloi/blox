//! The waveform.

use super::theme::*;
use super::{hint_bar, typed_part, Lb};
use crate::app::waveview::{BitStyle, WaveView};
use crate::app::App;
use crate::wave::Val;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Clear, Paragraph};
use ratatui::Frame;

const KEYS: &str = " h/l cursor · ^h/^l faster · H/L page · t trigger · x/X marker A/B · [/] go to it · f clock MHz · j/k signal · W why it has it (in the code) · y copy the value · / find a value · n/N next match / change · +/- zoom · r/R radix (signal/all) · o open bus · p paths · s 1-bit style · g spacing · c clock · w save .vcd";

fn bold(c: Color) -> Style {
    Style::new().fg(c).add_modifier(Modifier::BOLD)
}

/// The waveform of a capture over the main area.
pub(super) fn draw_wave(f: &mut Frame, app: &mut App, area: Rect) {
    let keys = format!("{KEYS}{} · q close ", crate::addon::WAVE_KEYS);
    app.hints.insert("waveform", keys.trim().to_string());
    crate::addon::wave_hints(&mut app.hints);
    // a capture running: what it is doing
    let running = crate::addon::capturing(&app.addon);
    let Some(w) = app.wave.as_mut() else { return };
    let inner = draw_frame(f, w, running, &keys, area);
    if inner.height < 3 || inner.width < 30 {
        return;
    }
    let inner = crate::addon::draw_panel(f, &app.addon, w, inner);
    if w.data.samples.is_empty() {
        return draw_empty(f, w, running.is_some(), inner);
    }
    let cols = Columns::new(w, inner.width as usize);
    fit(w, &cols, inner);
    let t = Traces::new(w, cols);
    let mut lines = vec![t.ruler()];
    if w.clock {
        let name = w.clk_name.as_ref().map(|c| c.rsplit('/').next().unwrap_or(c).to_string());
        lines.extend(t.clock(&name.unwrap_or_else(|| "clock".into())));
    }
    // the measurement (markers A / B), above the first signal
    let measure_row = lines.len() as u16;
    let (line, typed) = measure_line(w, &t, inner.width as usize);
    if let Some(x) = typed {
        f.set_cursor_position(((inner.x + x as u16).min(inner.right().saturating_sub(1)), inner.y + measure_row));
    }
    lines.push(line);
    for i in w.top..(w.top + w.rows).min(w.data.signals.len()) {
        if i > w.top {
            lines.extend((0..w.gap).map(|_| t.gap()));
        }
        if w.data.signals[i].1 == 1 {
            lines.extend(t.bit(i));
        } else {
            lines.push(t.bus(i));
        }
    }
    let used = (lines.len() as u16).min(inner.height);
    f.render_widget(Paragraph::new(lines).style(Style::new().bg(BG)), inner);
    t.markers(f, Rect { height: used, ..inner }, measure_row);
}

/// The frame: the capture's name, where the cursor is; the area inside it.
fn draw_frame(f: &mut Frame, w: &WaveView, running: Option<&str>, keys: &str, area: Rect) -> Rect {
    let n = w.data.samples.len();
    let (t, seg) = w.data.samples.get(w.cursor).map_or((0, 0), |s| (s.t, s.seg));
    let time = w.data.time(w.cursor);
    let pos = match (running, w.data.trigger_index()) {
        (None, _) if time.is_some() => format!(" {} · change {} / {n} ", time.unwrap_or_default(), w.cursor + 1),
        (Some(st), _) => format!(" ● {} ", st.chars().take(70).collect::<String>()),
        (None, Some(trig)) => format!(" sample {} / {n} · {:+} from the trigger · t={t} · seg {seg} ", w.cursor, w.cursor as i64 - trig as i64),
        (None, None) => format!(" sample {} / {n} · t={t} ", w.cursor),
    };
    // (of a long path its end, before it covers where the cursor is)
    let room = (area.width as usize).saturating_sub(pos.chars().count() + 7);
    let mut note = w.data.note.clone();
    let long = note.chars().count();
    if long > room {
        note = format!("…{}", note.chars().skip(long - room.saturating_sub(1).min(long)).collect::<String>());
    }
    let block = Block::bordered()
        .border_type(BorderType::Rounded)
        .border_style(Style::new().fg(MAGENTA))
        .title(Span::styled(format!(" ∿ {note} "), bold(MAGENTA)))
        .title(Line::from(Span::styled(pos, Style::new().fg(FG))).right_aligned())
        .title_bottom(hint_bar(keys, area.width));
    let inner = block.inner(area);
    f.render_widget(Clear, area);
    f.render_widget(block, area);
    inner
}

/// No samples (yet): the signals, and what an addon says to do.
fn draw_empty(f: &mut Frame, w: &WaveView, running: bool, area: Rect) {
    let (what, keys) = if running { crate::addon::WAITING } else { ("no samples", "") };
    let mut lines = vec![Line::from(Span::styled(what, bold(YELLOW))), Line::from(Span::styled(keys, Style::new().fg(COMMENT))), Line::from("")];
    for (name, width) in &w.data.signals {
        let bits = if *width > 1 { format!(" [{width}]") } else { String::new() };
        lines.push(Line::from(vec![Span::styled(format!("  {name}"), Style::new().fg(FG_DARK)), Span::styled(bits, Style::new().fg(COMMENT))]));
    }
    f.render_widget(Paragraph::new(lines), area);
}

/// The shades of a bus with bits that are neither 0 nor 1.
const UNDEFINED: [Color; 2] = [Color::Rgb(0x6e, 0x2a, 0x34), Color::Rgb(0x42, 0x1c, 0x24)];

/// `name value ` before the traces (the same on every row).
struct Columns {
    /// names: the shortest unique end of the path, or all of it (`p`)
    labels: Vec<String>,
    name: usize,
    value: usize,
}

impl Columns {
    fn new(w: &WaveView, width: usize) -> Columns {
        let labels: Vec<String> = (0..w.data.signals.len()).map(|i| w.label(i)).collect();
        let cap = if w.full { (width / 2).max(28) } else { 28 };
        // the widest value of each signal in its radix
        let widest = |(i, (n, wd)): (usize, &(String, usize))| match w.data.enums.get(n) {
            // a state machine: its longest state name
            Some(l) => l.iter().map(|x| x.chars().count()).max().unwrap_or(1).min(34),
            None if *wd == 1 => 1,
            None => {
                let all = Val::Bits(if *wd >= 128 { u128::MAX } else { (1u128 << wd) - 1 });
                // (integers, reals and texts: as long as they are)
                let texts = w.data.traces.get(i).filter(|t| !matches!(t.iter().next(), Some((_, Val::Bits(_))))).into_iter().flat_map(|t| t.iter().take(2000));
                let longest = texts.filter(|(_, v)| !matches!(v, Val::Bits(_))).map(|(_, v)| w.data.fmt(i, v, w.radix_of(i)).chars().count()).max();
                longest.unwrap_or_else(|| w.data.fmt(i, &all, w.radix_of(i)).len()).min(34)
            }
        };
        // (+ the radix letter of a signal with its own: `3fh`)
        let own_radix = w.radixes.values().any(|r| *r != w.radix);
        Columns {
            name: labels.iter().map(|n| n.chars().count()).max().unwrap_or(4).clamp(4, cap),
            value: w.data.signals.iter().enumerate().map(widest).max().unwrap_or(1) + 1 + usize::from(own_radix),
            labels,
        }
    }

    /// Where the traces start.
    fn traces(&self) -> usize {
        self.name + 1 + self.value
    }
}

/// How many samples and signals fit, scrolled so that the cursor and the
/// selected signal are on screen.
fn fit(w: &mut WaveView, cols: &Columns, area: Rect) {
    w.cols = (area.width as usize).saturating_sub(cols.traces());
    // the ruler, the measuring line above the first signal, and the drawn
    // sample clock
    let clock = if w.clock { (if w.style == BitStyle::Edges { 2 } else { 1 }) + w.gap } else { 0 };
    let room = (area.height as usize).saturating_sub(2 + clock);
    w.rows = w.fitting(w.top, room);
    w.follow();
    // 2-row signals: the selected one may still be below the screen
    while w.sel >= w.top + w.fitting(w.top, room) && w.top < w.sel {
        w.top += 1;
    }
    w.rows = w.fitting(w.top, room);
}

/// The line above the first signal: the value being searched (and the column
/// of its cursor), else what the markers A / B measure.
fn measure_line(w: &WaveView, t: &Traces, width: usize) -> (Line<'static>, Option<usize>) {
    let mut lb = Lb::new();
    let mut typed = None;
    let x0 = t.cols.traces();
    let dim_text = Style::new().fg(COMMENT);
    if let Some(text) = &w.sinput {
        // `/`: typing the value to find
        let name = w.data.signals.get(w.sel).map(|s| s.0.as_str()).unwrap_or_default();
        lb.push(format!("{:>x0$}", "find "), Style::new().fg(ORANGE));
        lb.push(format!(" /{name} = "), Style::new().fg(ORANGE));
        let (shown, at) = typed_part(text, width.saturating_sub(lb.x));
        typed = Some(lb.x + at);
        lb.push(shown, bold(FG));
        lb.push("   0xcc · 204 · 0b1100 · a state's name · Enter finds, n/N next · Esc", dim_text);
    } else {
        lb.push(format!("{:>x0$}", "measure "), dim_text);
        match App::measure(w) {
            Some(m) => {
                for (name, at, c) in [("A", w.marks[0], ORANGE), ("B", w.marks[1], CYAN)] {
                    if let Some(at) = at {
                        lb.push(format!(" {name}@{at} "), bold(c));
                    }
                }
                lb.push(format!(" {m}"), bold(FG));
            }
            None => lb.push(" x / X: markers A / B at the cursor · f: the sample clock's frequency", dim_text),
        }
        if let (Some(s), Some((_, hits))) = (&w.search, w.search_hits()) {
            lb.push(format!("   /{} = {}: {} place(s) · n/N", s.sig.rsplit('/').next().unwrap_or(&s.sig), s.text, hits.len()), Style::new().fg(ORANGE));
        }
    }
    (Line::from(lb.spans).style(Style::new().bg(BG_DARK)), typed)
}

/// The traces on screen: which samples are in which column.
struct Traces<'a> {
    w: &'a WaveView,
    cols: Columns,
    /// samples in the capture
    n: usize,
    cursor_col: usize,
    /// columns that have samples (the cursor's column runs through all rows)
    used: usize,
}

/// Columns of a bus that show one value (None: several in one column).
struct Run<'a> {
    from: usize,
    to: usize,
    value: Option<&'a Val>,
    /// the shade: neighbours differ
    odd: bool,
}

impl<'a> Traces<'a> {
    fn new(w: &'a WaveView, cols: Columns) -> Traces<'a> {
        let mut t = Traces { w, cols, n: w.data.samples.len(), cursor_col: 0, used: 0 };
        t.cursor_col = t.column(w.cursor.saturating_sub(w.off));
        t.used = (0..w.cols).take_while(|&c| t.samples(c).0 < t.n).count();
        t
    }

    fn column(&self, samples: usize) -> usize {
        (samples as f64 / self.w.per_char()).floor() as usize
    }

    /// The samples of column `c`: from, to (one at least).
    fn samples(&self, c: usize) -> (usize, usize) {
        let at = |c: usize| self.w.off + (c as f64 * self.w.per_char()).floor() as usize;
        (at(c), at(c + 1).max(at(c) + 1))
    }

    /// The value of signal `i` at sample `k`.
    fn value(&self, i: usize, k: usize) -> Option<&'a Val> {
        self.w.data.value(i, k)
    }

    /// How often signal `i` changes at these samples.
    fn changes(&self, i: usize, at: std::ops::Range<usize>) -> usize {
        self.w.data.traces.get(i).map_or(0, |t| t.changes(at))
    }

    /// Several values in column `c`.
    fn mixed(&self, i: usize, c: usize) -> bool {
        let (a, b) = self.samples(c);
        self.changes(i, a + 1..b.min(self.n)) > 0
    }

    /// The value just before the first column.
    fn before(&self, i: usize) -> Option<&'a Val> {
        self.w.off.checked_sub(1).and_then(|k| self.value(i, k))
    }

    /// The value at the end of column `c`.
    fn after(&self, i: usize, c: usize) -> Option<&'a Val> {
        self.value(i, self.samples(c).1.min(self.n).saturating_sub(1))
    }

    /// The first `len` columns, up to the traces.
    fn indent(&self) -> Lb {
        let mut lb = Lb::new();
        lb.push(" ".repeat(self.cols.traces()), Style::new());
        lb
    }

    /// Of a simulation: the largest unit all the times are whole in, (how
    /// many of theirs it is, its name).
    fn unit(&self) -> Option<(u64, &'static str)> {
        let d = &self.w.data;
        let fs = d.fs?;
        let shown = d.samples.iter().skip(self.w.off).take(self.w.span());
        let units = [(1_000_000_000_000, "ms"), (1_000_000_000, "µs"), (1_000_000, "ns"), (1_000, "ps")];
        units.into_iter().map(|(u, n)| (u / fs, n)).find(|(u, _)| *u > 0 && shown.clone().all(|s| s.t % u == 0) && shown.clone().any(|s| s.t > 0)).or(Some((1, if fs == 1 { "fs" } else { "" })))
    }

    /// Sample numbers or times, the trigger.
    fn ruler(&self) -> Line<'static> {
        let trig = self.w.data.trigger_index();
        let unit = self.unit();
        let mut lb = match unit {
            Some((_, name)) => {
                let mut lb = Lb::new();
                lb.push(format!("{name:>w$} ", w = self.cols.traces() - 1), Style::new().fg(COMMENT));
                lb
            }
            None => self.indent(),
        };
        // (as far apart as the longest of them needs)
        let longest = unit.and_then(|(u, _)| Some((self.w.data.samples.get((self.w.off + self.w.span()).min(self.n) - 1)?.t / u).to_string().len()));
        let every = longest.map_or(10, |l| (l + 2).div_ceil(10) * 10);
        let mut c = 0;
        while c < self.used {
            let (a, b) = self.samples(c);
            // the first column of the trigger sample only
            let first = c == 0 || self.samples(c - 1).0 != a;
            if first && trig.is_some_and(|t| (a..b).contains(&t)) {
                lb.push("▼", bold(RED));
                c += 1;
            } else if c % every == 0 {
                let label = match unit {
                    Some((u, _)) => format!("{}", self.w.data.samples[a].t / u),
                    None => format!("{a}"),
                };
                let l = label.len().min(self.w.cols - c);
                lb.push(label[..l].to_string(), Style::new().fg(COMMENT));
                c += l;
            } else {
                let here = c == self.cursor_col;
                lb.push(if here { "│" } else { "·" }, Style::new().fg(if here { YELLOW } else { GUTTER }));
                c += 1;
            }
        }
        Line::from(lb.spans)
    }

    /// The drawn sample clock, one period per sample: high the first half,
    /// low the second; with less than two columns per sample the edges don't
    /// fit (▒).
    fn clock(&self, name: &str) -> Vec<Line<'static>> {
        let two = self.w.style == BitStyle::Edges;
        let mut top = Lb::new();
        let mut bot = self.indent();
        let (nw, vw) = (self.cols.name, self.cols.value - 1);
        top.push(format!("{:>nw$} {:>vw$} ", name.chars().take(nw).collect::<String>(), "⏲"), Style::new().fg(COMMENT));
        let period = self.w.zoom.max(0) as usize;
        for c in 0..self.used {
            let bg = if c == self.cursor_col { BG_HL } else { BG };
            let st = Style::new().fg(dim(BLUE, 0.2)).bg(bg);
            let low = Style::new().fg(dim(BLUE, 0.6)).bg(bg);
            if period < 2 {
                top.push("▒", low);
                bot.push("▒", low);
                continue;
            }
            let phase = c % period;
            let high = phase < period / 2;
            if two {
                let (t, u) = match phase {
                    0 => ("┌", "┘"),
                    p if p == period / 2 => ("┐", "└"),
                    _ if high => ("─", " "),
                    _ => (" ", "─"),
                };
                top.push(t, st);
                bot.push(u, st);
            } else {
                top.push(if high { "█" } else { "▁" }, if high { st } else { low });
            }
        }
        let mut lines = vec![Line::from(top.spans)];
        if two {
            lines.push(Line::from(bot.spans));
        }
        lines.resize(lines.len() + self.w.gap, Line::from(""));
        lines
    }

    /// A blank line between two signals (the cursor's column goes on).
    fn gap(&self) -> Line<'static> {
        let mut lb = self.indent();
        if self.cursor_col < self.used {
            lb.push(" ".repeat(self.cursor_col), Style::new().bg(BG));
            lb.push(" ", Style::new().bg(BG_HL));
        }
        Line::from(lb.spans)
    }

    /// The name of signal `i` and its value at the cursor.
    fn name(&self, i: usize) -> Lb {
        let w = self.w;
        let (nw, vw) = (self.cols.name, self.cols.value - 1);
        let label = &self.cols.labels[i];
        let len = label.chars().count();
        // (a long one: its end)
        let shown = if len > nw { format!("…{}", label.chars().skip(len - (nw - 1)).collect::<String>()) } else { label.clone() };
        let is_bit = w.bit_of.get(i).copied().flatten().is_some();
        let st = if i == w.sel { bold(YELLOW) } else { Style::new().fg(if is_bit { COMMENT } else { FG_DARK }) };
        let (wide, radix) = (w.data.signals[i].1 > 1, w.radix_of(i));
        let value = self.value(i, w.cursor).map(|v| w.data.fmt(i, v, if wide { radix } else { 2 })).unwrap_or_default();
        // the radix, when the signal has its own
        let tag = match radix {
            _ if !wide || radix == w.radix || matches!(self.value(i, w.cursor), Some(Val::Int(_))) => "",
            2 => "b",
            10 => "d",
            _ => "h",
        };
        let mut lb = Lb::new();
        lb.push(format!("{shown:>nw$} "), st);
        lb.push(format!("{:>vw$} ", format!("{value}{tag}").chars().take(vw).collect::<String>()), Style::new().fg(CYAN));
        lb
    }

    /// The selected signal: its whole row a little lighter.
    fn row(&self, i: usize, lb: Lb) -> Line<'static> {
        let line = Line::from(lb.spans);
        if i == self.w.sel { line.style(Style::new().bg(SEL_ROW)) } else { line }
    }

    /// The background of signal `i` in column `c`.
    fn background(&self, i: usize, c: usize) -> Color {
        if c == self.cursor_col {
            BG_HL
        } else if i == self.w.sel {
            SEL_ROW
        } else {
            BG
        }
    }

    /// A one bit signal: two rows (edges) or one (filled).
    fn bit(&self, i: usize) -> Vec<Line<'static>> {
        let two = self.w.style == BitStyle::Edges;
        let mut top = self.name(i);
        let mut bot = self.indent();
        let mut prev = self.before(i);
        for c in 0..self.used {
            let bit = |v: Option<&Val>| v.and_then(Val::bits);
            let x = bit(self.value(i, self.samples(c).0));
            let mixed = self.mixed(i, c);
            // neither 0 nor 1: not driven yet or by two (red), by none
            let other = match self.value(i, self.samples(c).0) {
                Some(Val::Text(t)) if !mixed => Some(if **t == *"Z" { YELLOW } else { RED }),
                _ => None,
            };
            let green = |by: f32| Style::new().fg(if by > 0.0 { dim(GREEN, by) } else { GREEN }).bg(self.background(i, c));
            if let Some(color) = other {
                let st = Style::new().fg(dim(color, 0.3)).bg(self.background(i, c));
                top.push(if two { "▁" } else { "▬" }, st);
                bot.push("▔", st);
            } else if two {
                let (t, u) = match (bit(prev), x) {
                    _ if mixed => ("▒", "▒"),
                    (Some(0), Some(1)) => ("┌", "┘"),
                    (Some(1), Some(0)) => ("┐", "└"),
                    (_, Some(1)) => ("─", " "),
                    (_, Some(_)) => (" ", "─"),
                    _ => (" ", " "),
                };
                let st = green(if mixed { 0.5 } else { 0.0 });
                top.push(t, st);
                bot.push(u, st);
            } else if mixed {
                top.push("▒", green(0.6));
            } else if x == Some(1) {
                top.push("█", green(0.0));
            } else {
                top.push("▁", green(0.45));
            }
            prev = self.after(i, c);
        }
        let mut lines = vec![self.row(i, top)];
        if two {
            lines.push(self.row(i, bot));
        }
        lines
    }

    fn runs(&self, i: usize) -> Vec<Run<'a>> {
        let mut out = Vec::new();
        // the changes before the left edge
        let mut parity = self.changes(i, 1..self.w.off.clamp(1, self.n.max(1)));
        let mut last = self.before(i);
        let mut c = 0;
        while c < self.used {
            let (a, b) = self.samples(c);
            let x = self.value(i, a);
            parity += usize::from(last.is_some() && last != x);
            let mut end = c + 1;
            if self.mixed(i, c) {
                // the changes inside the column
                parity += self.changes(i, a + 1..b.min(self.n));
                out.push(Run { from: c, to: end, value: None, odd: false });
                last = self.after(i, c);
            } else {
                while end < self.used && !self.mixed(i, end) && self.value(i, self.samples(end).0) == x {
                    end += 1;
                }
                out.push(Run { from: c, to: end, value: x, odd: parity % 2 == 1 });
                last = x;
            }
            c = end;
        }
        out
    }

    /// A bus: every value a block with a background, alternating shades so
    /// neighbours are told apart; the value under the cursor stands out.
    fn bus(&self, i: usize) -> Line<'static> {
        // even / odd buses: blue / violet, so a row is easy to follow;
        // within a row two shades tell neighbouring values apart
        let violet = self.w.data.signals[..i].iter().filter(|s| s.1 > 1).count() % 2 == 1;
        let (shades, bright) = if violet {
            ([Color::Rgb(0x4a, 0x33, 0x72), Color::Rgb(0x26, 0x1e, 0x38)], Color::Rgb(0x7a, 0x5c, 0xc0))
        } else {
            ([Color::Rgb(0x26, 0x47, 0x6e), Color::Rgb(0x18, 0x24, 0x36)], Color::Rgb(0x48, 0x6e, 0xc0))
        };
        let mut lb = self.name(i);
        for r in self.runs(i) {
            let Some(x) = r.value else {
                let mixed = self.mixed(i, r.from);
                for c in r.from..r.to {
                    lb.push(if mixed { "▒" } else { " " }, Style::new().fg(dim(CYAN, 0.4)).bg(self.background(i, c)));
                }
                continue;
            };
            let current = (r.from..r.to).contains(&self.cursor_col) && self.value(i, self.w.cursor) == Some(x);
            // (bits that are not 0 or 1)
            let undefined = matches!(x, Val::Text(t) if self.w.data.signals[i].1 > 1 && x.logic(0).is_some() && !t.is_empty());
            let shade = if undefined { UNDEFINED[usize::from(r.odd)] } else { shades[usize::from(r.odd)] };
            let st = match current {
                true => bold(Color::Rgb(0xff, 0xff, 0xff)).bg(bright),
                false => Style::new().fg(FG).bg(if i == self.w.sel { lighten(shade, 10) } else { shade }),
            };
            // ` value ` when it fits, else as much as fits, `…` at the end
            let text = self.w.data.fmt(i, x, self.w.radix_of(i));
            let room = r.to - r.from;
            let body = if text.chars().count() + 2 <= room {
                format!(" {text}")
            } else if room >= 3 {
                format!("{}…", text.chars().take(room - 1).collect::<String>())
            } else {
                String::new()
            };
            let mut body = body.chars();
            for c in r.from..r.to {
                // the cursor's column: marked also inside the value it is on
                let st = match (c == self.cursor_col, current) {
                    (true, true) => st.fg(BG_DARK).bg(lighten(bright, 0x50)),
                    (true, false) => st.bg(BG_HL),
                    _ => st,
                };
                lb.push(body.next().unwrap_or(' ').to_string(), st);
            }
        }
        self.row(i, lb)
    }

    /// The markers: a letter on the ruler, their column tinted through the
    /// traces (`area`: the lines drawn).
    fn markers(&self, f: &mut Frame, area: Rect, measure_row: u16) {
        for (k, m) in self.w.marks.iter().enumerate() {
            let Some(m) = m.filter(|m| (self.w.off..self.n).contains(m)) else { continue };
            let col = self.column(m - self.w.off);
            let x = area.x + (self.cols.traces() + col) as u16;
            if col >= self.used || x >= area.right() {
                continue;
            }
            // on the cursor's column (just placed there): a brighter shade, so
            // both are seen
            let (letter, fg, bg) = match (k, col == self.cursor_col) {
                (0, false) => ("A", ORANGE, Color::Rgb(0x5c, 0x3c, 0x1a)),
                (0, true) => ("A", ORANGE, Color::Rgb(0x96, 0x60, 0x26)),
                (_, false) => ("B", CYAN, Color::Rgb(0x1a, 0x4a, 0x4a)),
                (_, true) => ("B", CYAN, Color::Rgb(0x26, 0x7c, 0x7c)),
            };
            let buf = f.buffer_mut();
            if let Some(c) = buf.cell_mut((x, area.y)) {
                c.set_symbol(letter);
                c.set_style(bold(fg));
            }
            for y in (area.y + 1..area.bottom()).filter(|y| *y != area.y + measure_row) {
                if let Some(c) = buf.cell_mut((x, y)) {
                    c.set_bg(bg);
                }
            }
        }
    }
}
