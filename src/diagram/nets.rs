//! Nets by name: what an expression reads or drives, and what a name says
//! about a port.

use crate::design::Env;

pub fn is_clock(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    n.starts_with("clk") || n.ends_with("_clk") || n.contains("_clk_") || n == "clock" || n.ends_with("clk_i") || n.starts_with("clock_")
}

pub fn is_reset(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    n.starts_with("rst") || n.contains("_rst") || n.contains("reset") || n.ends_with("_rst_n") || n == "rstn_i"
}

const KEYWORDS: &[&str] = &[
    "and", "or", "not", "xor", "nand", "nor", "xnor", "when", "else", "others", "open", "to", "downto", "mod", "rem", "abs", "sll", "srl", "sla", "sra", "rol", "ror", "null", "after", "select", "with",
    "rising_edge", "falling_edge", "to_unsigned", "to_signed", "to_integer", "unsigned", "signed", "std_logic_vector", "resize", "shift_left", "shift_right", "true", "false",
];

/// Replace the loop variables of generates by their values.
pub(super) fn subst(text: &str, vars: &[(String, i64)]) -> String {
    if vars.is_empty() {
        return text.to_string();
    }
    let mut out = String::new();
    let mut word = String::new();
    let flush = |out: &mut String, word: &mut String| {
        if !word.is_empty() {
            match vars.iter().find(|(v, _)| v.eq_ignore_ascii_case(word)) {
                Some((_, n)) => out.push_str(&n.to_string()),
                None => out.push_str(word),
            }
            word.clear();
        }
    };
    for c in text.chars() {
        if c.is_alphanumeric() || c == '_' {
            word.push(c);
        } else {
            flush(&mut out, &mut word);
            out.push(c);
        }
    }
    flush(&mut out, &mut word);
    out
}

/// The net an expression names: `x` or `x(3)` (a constant index), if any.
pub(super) fn net_name(text: &str, env: &Env) -> Option<String> {
    let a = text.trim();
    let base: String = a.chars().take_while(|c| c.is_alphanumeric() || *c == '_').collect();
    if base.is_empty() || base.chars().next().map(|c| c.is_ascii_digit()).unwrap_or(true) || KEYWORDS.contains(&base.to_ascii_lowercase().as_str()) {
        return None;
    }
    let base = base.to_ascii_lowercase();
    let rest = a[base.len()..].trim_start();
    // a constant or a generic is not a wire; x"0F" is a literal
    if env.is_constant(&base) || rest.starts_with('"') {
        return None;
    }
    if let Some(inner) = rest.strip_prefix('(') {
        // the first index group
        let mut d = 1;
        let mut end = None;
        for (k, c) in inner.char_indices() {
            match c {
                '(' => d += 1,
                ')' => {
                    d -= 1;
                    if d == 0 {
                        end = Some(k);
                        break;
                    }
                }
                _ => {}
            }
        }
        if let Some(e) = end {
            if let Some(n) = crate::design::eval(&inner[..e], env) {
                return Some(format!("{base}({n})"));
            }
        }
    }
    Some(base)
}

/// Every net an expression reads (`a and b(i)` -> a, b(i)).
pub(super) fn nets_in(text: &str, env: &Env) -> Vec<String> {
    let mut out = Vec::new();
    let cs: Vec<char> = text.chars().collect();
    let mut k = 0;
    let mut in_str = false;
    while k < cs.len() {
        let c = cs[k];
        if c == '"' {
            in_str = !in_str;
            k += 1;
            continue;
        }
        if in_str || c == '\'' {
            // 'x' literals and attributes ('length)
            if c == '\'' {
                k += 1;
                while k < cs.len() && (cs[k].is_alphanumeric() || cs[k] == '_') {
                    k += 1;
                }
                if k < cs.len() && cs[k] == '\'' {
                    k += 1;
                }
                continue;
            }
            k += 1;
            continue;
        }
        if c.is_alphabetic() {
            let st = k;
            while k < cs.len() && (cs[k].is_alphanumeric() || cs[k] == '_') {
                k += 1;
            }
            // with its index group, for the constant index
            let mut e = k;
            let mut j = k;
            while j < cs.len() && cs[j] == ' ' {
                j += 1;
            }
            if j < cs.len() && cs[j] == '(' {
                let mut d = 0;
                while j < cs.len() {
                    if cs[j] == '(' {
                        d += 1;
                    } else if cs[j] == ')' {
                        d -= 1;
                        if d == 0 {
                            e = j + 1;
                            break;
                        }
                    }
                    j += 1;
                }
            }
            // x"0F" b"01": a bit string literal
            if k < cs.len() && cs[k] == '"' {
                continue;
            }
            let piece: String = cs[st..e].iter().collect();
            if let Some(n) = net_name(&piece, env) {
                if !out.contains(&n) {
                    out.push(n);
                }
            }
            continue;
        }
        k += 1;
    }
    out
}

/// `x(3)` -> `x`.
pub(super) fn base_of(n: &str) -> &str {
    n.split('(').next().unwrap_or(n)
}

/// `x` (the whole vector) and `x(3)` are the same wire for drawing.
pub(super) fn related(a: &str, b: &str) -> bool {
    a == b || (base_of(a) == base_of(b) && (!a.contains('(') || !b.contains('(')))
}

/// The direction of a port of a unit without sources, from its name
/// (`…_o` / `…_out`, and the outputs of the vendor's primitives).
pub(super) fn guess_dir(name: &str) -> &'static str {
    let n = name.to_ascii_lowercase();
    let digits = |p: &str| n.strip_prefix(p).map(|r| r.chars().all(|c| c.is_ascii_digit())).unwrap_or(false);
    if n.ends_with("_o") || n.ends_with("_out") || n.ends_with("_ob") || matches!(n.as_str(), "z" | "q" | "qn" | "lock" | "cout" | "s0" | "s1" | "f0" | "f1" | "o" | "dout") || digits("do") || digits("q") || digits("dout") || n.starts_with("clkop") || n.starts_with("clkos") {
        "out"
    } else if n.ends_with("_io") || n.ends_with("_inout") {
        "inout"
    } else {
        "in"
    }
}
