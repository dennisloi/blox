//! The colours: the dark palette (tokyonight), what is drawn in which of
//! them, and the light theme made from it.

use crate::analysis::Sev;
use crate::app::Mode;
use crate::highlight::Tok;
use crate::template::{self, Cat};
use ratatui::style::{Color, Modifier, Style};

pub(crate) const BG: Color = Color::Rgb(0x1a, 0x1b, 0x26);
pub(crate) const BG_DARK: Color = Color::Rgb(0x16, 0x16, 0x1e);
pub(crate) const BG_HL: Color = Color::Rgb(0x29, 0x2e, 0x42);
pub(crate) const BG_RANGE: Color = Color::Rgb(0x1f, 0x23, 0x35);
/// background of an editable field: just enough to see where it is
pub(crate) const CHIP: Color = Color::Rgb(0x1e, 0x20, 0x2d);
pub(crate) const CHIP_EDIT: Color = Color::Rgb(0x3b, 0x42, 0x61);
/// a raw / comment row under the cursor: clearly above the cursor line
pub(crate) const CHIP_FOCUS: Color = Color::Rgb(0x36, 0x3d, 0x5a);
pub(crate) const FG: Color = Color::Rgb(0xc0, 0xca, 0xf5);
pub(crate) const FG_DARK: Color = Color::Rgb(0xa9, 0xb1, 0xd6);
pub(crate) const COMMENT: Color = Color::Rgb(0x56, 0x5f, 0x89);
/// Block mode: comments stay readable on the cards' colours.
/// Block mode: doxygen headers.
pub(crate) const DOC_COL: Color = Color::Rgb(0x7d, 0xcf, 0xb6);
pub(crate) const COMMENT_LIGHT: Color = Color::Rgb(0x8e, 0x98, 0xc4);
pub(crate) const GUTTER: Color = Color::Rgb(0x3b, 0x42, 0x61);
pub(crate) const BLUE: Color = Color::Rgb(0x7a, 0xa2, 0xf7);
pub(crate) const CYAN: Color = Color::Rgb(0x7d, 0xcf, 0xff);
pub(crate) const GREEN: Color = Color::Rgb(0x9e, 0xce, 0x6a);
pub(crate) const ORANGE: Color = Color::Rgb(0xff, 0x9e, 0x64);
/// `if` / `elsif` / `else`: a quieter orange than loops and `case`
pub(crate) const IF_COL: Color = Color::Rgb(0xc8, 0x8c, 0x6a);
/// case / when: pink, away from the oranges of if and loops.
pub(crate) const CASE_COL: Color = Color::Rgb(0xf0, 0x7c, 0xc8);
pub(crate) const YELLOW: Color = Color::Rgb(0xe0, 0xaf, 0x68);
pub(crate) const MAGENTA: Color = Color::Rgb(0xbb, 0x9a, 0xf7);
pub(crate) const PURPLE: Color = Color::Rgb(0x9d, 0x7c, 0xd8);
pub(crate) const RED: Color = Color::Rgb(0xf7, 0x76, 0x8e);
pub(crate) const TEAL: Color = Color::Rgb(0x1a, 0xbc, 0x9c);
pub(crate) const SEARCH: Color = Color::Rgb(0x3d, 0x59, 0xa1);
/// other occurrences of the identifier under the cursor
pub(crate) const SAME_WORD: Color = Color::Rgb(0x30, 0x37, 0x52);
pub(crate) const VISUAL: Color = Color::Rgb(0x28, 0x34, 0x57);

/// Combinational processes (green) apart from clocked ones (yellow).
pub(crate) const COMB: Color = Color::Rgb(0x8c, 0xd0, 0x7a);

/// Blend a colour towards the background (for rails / footers).
/// The selected row of the waveform: a little lighter than BG.
pub(crate) const SEL_ROW: Color = Color::Rgb(0x21, 0x24, 0x35);

/// Block mode: a colour per kind of block.
pub(crate) fn type_color(t: &template::Template) -> Color {
    match t.id {
        "entity" => MAGENTA,
        "architecture" => BLUE,
        "package" | "pkgbody" => TEAL,
        "process" | "seqproc" | "seqproc_all" => YELLOW,
        "function" | "procedure" | "funcdecl" | "procdecl" => ORANGE,
        "instance" | "compinst" | "plaininst" | "component" => PURPLE,
        "if" | "elsif" => IF_COL,
        "for" | "while" | "loop" | "call" => ORANGE,
        "case" | "when" => CASE_COL,
        "port" | "generic" | "param" => CYAN,
        "signal" | "constant" | "variable" | "type" | "record" | "arraytype" | "subtype" | "element" | "alias" => TEAL,
        "assign" | "varassign" | "delayed" | "condassign" | "condvar" | "condlist" | "branch" | "select" | "choice" | "assoc" => GREEN,
        "library" | "use" | "context" | "attribute" | "attrdecl" => COMMENT,
        "report" | "assert" | "wait" | "return" | "exit" | "next" => RED,
        _ => cat_color(t.cat),
    }
}

pub(crate) fn cat_color(c: Cat) -> Color {
    match c {
        Cat::Library => CYAN,
        Cat::Unit => MAGENTA,
        Cat::Interface => BLUE,
        Cat::Decl => TEAL,
        Cat::Process => YELLOW,
        Cat::Control => ORANGE,
        Cat::Assign => GREEN,
        Cat::Instance => PURPLE,
        Cat::Comment => COMMENT,
        Cat::Section => FG,
    }
}

/// `c` with every channel `d` brighter.
pub(crate) fn lighten(c: Color, d: u8) -> Color {
    match c {
        Color::Rgb(r, g, b) => Color::Rgb(r.saturating_add(d), g.saturating_add(d), b.saturating_add(d)),
        c => c,
    }
}

pub(crate) fn dim(c: Color, amount: f32) -> Color {
    match (c, BG) {
        (Color::Rgb(r, g, b), Color::Rgb(br, bgc, bb)) => {
            let m = |a: u8, z: u8| (a as f32 * (1.0 - amount) + z as f32 * amount) as u8;
            Color::Rgb(m(r, br), m(g, bgc), m(b, bb))
        }
        _ => c,
    }
}

pub(crate) fn sev_color(s: Sev) -> Color {
    match s {
        Sev::Error => RED,
        Sev::Warning => YELLOW,
        Sev::Info => BLUE,
        Sev::Hint => TEAL,
    }
}

pub(crate) fn sev_sign(s: Sev) -> &'static str {
    match s {
        Sev::Error => "●",
        Sev::Warning => "▲",
        Sev::Info => "◆",
        Sev::Hint => "·",
    }
}

pub(crate) fn tok_style(t: Tok) -> Style {
    let s = Style::new();
    match t {
        Tok::Kw => s.fg(MAGENTA),
        Tok::Type => s.fg(CYAN),
        Tok::Ident => s.fg(FG),
        Tok::Num => s.fg(ORANGE),
        Tok::Str => s.fg(GREEN),
        Tok::Comment => s.fg(COMMENT).add_modifier(Modifier::ITALIC),
        Tok::Op => s.fg(BLUE),
        Tok::Space => s,
    }
}

pub(crate) fn mode_color(m: Mode) -> Color {
    match m {
        Mode::Normal => BLUE,
        Mode::Insert => GREEN,
        Mode::Command => YELLOW,
        Mode::Search => ORANGE,
        Mode::Visual | Mode::VisualChar => MAGENTA,
    }
}

/// The light theme (experimental): every colour of the frame drawn in the
/// dark palette, its lightness turned over and its hue kept. The dark
/// backgrounds become pale, the pale text dark, and the accents deeper
/// shades of themselves (readable on white: a coloured text at most 40 %
/// light). A curve (`L^1.3`) pushes the backgrounds towards white.
pub(crate) fn light_theme(buf: &mut ratatui::buffer::Buffer) {
    let mut seen: std::collections::HashMap<Color, Color> = std::collections::HashMap::new();
    for c in buf.content.iter_mut() {
        let fg = *seen.entry(c.fg).or_insert_with(|| light_color(c.fg, true));
        let bg = *seen.entry(c.bg).or_insert_with(|| light_color(c.bg, false));
        c.fg = fg;
        c.bg = bg;
    }
}

/// A colour of the dark palette in the light theme.
pub(crate) fn light_color(c: Color, fg: bool) -> Color {
    let (r, g, b) = match c {
        Color::Rgb(r, g, b) => (r, g, b),
        // the terminal's own: the palette's text / background
        Color::Reset => return light_color(if fg { FG } else { BG }, fg),
        other => return other,
    };
    let (r, g, b) = (r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0);
    let (max, min) = (r.max(g).max(b), r.min(g).min(b));
    let l = (max + min) / 2.0;
    let d = max - min;
    let (h, s) = if d < 1e-6 {
        (0.0, 0.0)
    } else {
        let s = d / (1.0 - (2.0 * l - 1.0).abs());
        let h = if max == r {
            ((g - b) / d).rem_euclid(6.0)
        } else if max == g {
            (b - r) / d + 2.0
        } else {
            (r - g) / d + 4.0
        };
        (h * 60.0, s.min(1.0))
    };
    let mut l2 = 1.0 - l.powf(1.3);
    // a coloured text (teal, green…) stays dark enough to read on the pale
    // backgrounds; the greys (comments, hints) keep their faintness
    if fg && s > 0.4 {
        l2 = l2.min(0.4);
    }
    // HSL back to RGB
    let c2 = (1.0 - (2.0 * l2 - 1.0).abs()) * s;
    let x = c2 * (1.0 - ((h / 60.0).rem_euclid(2.0) - 1.0).abs());
    let m = l2 - c2 / 2.0;
    let (r1, g1, b1) = match (h / 60.0) as u32 {
        0 => (c2, x, 0.0),
        1 => (x, c2, 0.0),
        2 => (0.0, c2, x),
        3 => (0.0, x, c2),
        4 => (x, 0.0, c2),
        _ => (c2, 0.0, x),
    };
    let (mut r2, mut g2, mut b2) = ((r1 + m).clamp(0.0, 1.0), (g1 + m).clamp(0.0, 1.0), (b1 + m).clamp(0.0, 1.0));
    // green and teal look lighter than their HSL lightness: dimmed by luma too
    let luma = 0.299 * r2 + 0.587 * g2 + 0.114 * b2;
    if fg && s > 0.4 && luma > 0.38 {
        let k = 0.38 / luma;
        (r2, g2, b2) = (r2 * k, g2 * k, b2 * k);
    }
    let to = |v: f32| (v * 255.0).round() as u8;
    Color::Rgb(to(r2), to(g2), to(b2))
}

pub(crate) fn tag_color(tag: &str) -> Color {
    match crate::highlight::tag_family(tag) {
        0 => BLUE,
        1 => RED,
        2 => YELLOW,
        3 => TEAL,
        _ => PURPLE,
    }
}
