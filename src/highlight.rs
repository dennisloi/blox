//! Tiny line based VHDL lexer for colouring the compiled output.

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tok {
    Kw,
    Type,
    Ident,
    Num,
    Str,
    Comment,
    Op,
    Space,
}

const KW: &[&str] = &[
    "abs", "access", "after", "alias", "all", "and", "architecture", "array", "assert", "attribute", "begin",
    "block", "body", "buffer", "bus", "case", "component", "configuration", "constant", "context", "downto",
    "else", "elsif", "end", "entity", "exit", "file", "for", "function", "generate", "generic", "if", "impure",
    "in", "inertial", "inout", "is", "label", "library", "loop", "map", "mod", "nand", "new", "next", "nor",
    "not", "null", "of", "on", "open", "or", "others", "out", "package", "port", "procedure", "process", "pure",
    "range", "record", "rem", "report", "return", "rol", "ror", "select", "severity", "signal", "shared", "sla",
    "sll", "sra", "srl", "subtype", "then", "to", "transport", "type", "until", "use", "variable", "wait",
    "when", "while", "with", "xnor", "xor",
];

const TYPES: &[&str] = &[
    "std_logic", "std_logic_vector", "std_ulogic", "std_ulogic_vector", "unsigned", "signed", "integer",
    "natural", "positive", "boolean", "bit", "bit_vector", "string", "character", "real", "time",
];

pub fn is_keyword(w: &str) -> bool {
    KW.iter().any(|k| k.eq_ignore_ascii_case(w))
}

/// Split a line into (start, end, token) byte ranges.
pub fn lex(line: &str) -> Vec<(usize, usize, Tok)> {
    let b = line.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        let start = i;
        let tok = if c == b'-' && b.get(i + 1) == Some(&b'-') {
            i = b.len();
            Tok::Comment
        } else if c == b'"' {
            i += 1;
            while i < b.len() && b[i] != b'"' {
                i += 1;
            }
            i = (i + 1).min(b.len());
            Tok::Str
        } else if c == b'\'' && b.get(i + 2) == Some(&b'\'') {
            i += 3;
            Tok::Str
        } else if c.is_ascii_digit() {
            while i < b.len() && (b[i].is_ascii_alphanumeric() || b[i] == b'_' || b[i] == b'.' || b[i] == b'#') {
                i += 1;
            }
            Tok::Num
        } else if c.is_ascii_alphabetic() {
            while i < b.len() && (b[i].is_ascii_alphanumeric() || b[i] == b'_') {
                i += 1;
            }
            // bit string literal x"FF" / b"0101"
            if i - start == 1 && b.get(i) == Some(&b'"') && matches!(c | 0x20, b'x' | b'b' | b'o') {
                i += 1;
                while i < b.len() && b[i] != b'"' {
                    i += 1;
                }
                i = (i + 1).min(b.len());
                Tok::Str
            } else {
                let w = &line[start..i];
                if is_keyword(w) {
                    Tok::Kw
                } else if TYPES.iter().any(|t| t.eq_ignore_ascii_case(w)) {
                    Tok::Type
                } else {
                    Tok::Ident
                }
            }
        } else if c.is_ascii_whitespace() {
            while i < b.len() && b[i].is_ascii_whitespace() {
                i += 1;
            }
            Tok::Space
        } else {
            // advance one UTF-8 character
            i += 1;
            while i < b.len() && (b[i] & 0xC0) == 0x80 {
                i += 1;
            }
            Tok::Op
        };
        out.push((start, i, tok));
    }
    out
}

/// todo-comments style tags inside comments.
pub const TAGS: &[&str] = &["TODO", "FIXME", "FIX", "BUG", "HACK", "WARNING", "WARN", "XXX", "NOTE", "INFO", "PERF", "TEST"];

/// Upper case tag words in `text`, as (start, end, tag) byte ranges.
pub fn tags(text: &str) -> Vec<(usize, usize, &'static str)> {
    let b = text.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        if b[i].is_ascii_uppercase() && (i == 0 || !b[i - 1].is_ascii_alphanumeric()) {
            let mut j = i;
            while j < b.len() && b[j].is_ascii_uppercase() {
                j += 1;
            }
            let word = &text[i..j];
            let boundary = j == b.len() || !b[j].is_ascii_alphanumeric();
            if boundary {
                if let Some(t) = TAGS.iter().find(|t| **t == word) {
                    out.push((i, j, *t));
                }
            }
            i = j.max(i + 1);
        } else {
            i += 1;
        }
    }
    out
}

/// Colour family of a tag: 0 todo, 1 fix, 2 hack/warn, 3 note, 4 perf/test.
pub fn tag_family(tag: &str) -> u8 {
    match tag {
        "TODO" => 0,
        "FIXME" | "FIX" | "BUG" => 1,
        "HACK" | "WARNING" | "WARN" | "XXX" => 2,
        "NOTE" | "INFO" => 3,
        _ => 4,
    }
}

const CST_KW: &[&str] = &[
    "locate", "comp", "site", "iobuf", "port", "net", "frequency", "period", "maxdelay", "block", "bank", "vccio", "sysconfig", "rvl_alias", "use",
    "primary", "secondary", "edge", "group", "pgroup", "ugroup", "prohibit", "input_setup", "clock_to_out", "multicycle", "clkport", "clknet",
    "jtagpaths", "resetpaths", "asyncpaths", "interclockdomain", "paths", "commercial", "industrial", "define", "allports", "hold", "mhz", "khz",
    "hz", "ns", "ps", "create_clock", "create_generated_clock", "set_false_path", "set_max_delay", "set_min_delay", "set_multicycle_path",
    "set_clock_groups", "set_input_delay", "set_output_delay", "ldc_set_location", "ldc_set_port", "ldc_set_vcc", "ldc_set_sysconfig",
];

/// Like `lex`, for a line of a constraint (or plain text) file.
pub fn lex_lang(line: &str, lang: crate::lang::Lang) -> Vec<(usize, usize, Tok)> {
    use crate::lang::Lang;
    match lang {
        Lang::Vhdl => return lex(line),
        Lang::Text => {
            let t = line.trim_start();
            let tok = if t.starts_with('#') || t.starts_with("//") || t.starts_with(';') { Tok::Comment } else { Tok::Ident };
            return if line.is_empty() { Vec::new() } else { vec![(0, line.len(), tok)] };
        }
        _ => {}
    }
    let b = line.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        let start = i;
        let tok = if c == b'#' {
            i = b.len();
            Tok::Comment
        } else if c == b'"' {
            i += 1;
            while i < b.len() && b[i] != b'"' {
                i += 1;
            }
            i = (i + 1).min(b.len());
            Tok::Str
        } else if c.is_ascii_digit() {
            while i < b.len() && (b[i].is_ascii_alphanumeric() || b[i] == b'.') {
                i += 1;
            }
            Tok::Num
        } else if c.is_ascii_alphabetic() || c == b'_' || (c == b'-' && b.get(i + 1).map(|x| x.is_ascii_alphabetic()).unwrap_or(false)) {
            i += 1;
            while i < b.len() && (b[i].is_ascii_alphanumeric() || b[i] == b'_' || b[i] == b'=') {
                i += 1;
            }
            let w = &line[start..i];
            if w.starts_with('-') || w.starts_with("get_") {
                Tok::Type
            } else if CST_KW.iter().any(|k| k.eq_ignore_ascii_case(w)) {
                Tok::Kw
            } else if w.contains('=') {
                Tok::Type
            } else {
                Tok::Ident
            }
        } else if c == b' ' || c == b'\t' {
            while i < b.len() && (b[i] == b' ' || b[i] == b'\t') {
                i += 1;
            }
            Tok::Space
        } else {
            // one character, whatever its length
            i += 1;
            while i < b.len() && (b[i] & 0xC0) == 0x80 {
                i += 1;
            }
            Tok::Op
        };
        out.push((start, i, tok));
    }
    out
}
