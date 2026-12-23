//! What the values of a signal stand for, by its declaration: an
//! enumeration's literals, or integers.

use crate::design::{groups, split_type, Env, Index};

#[derive(Clone, Debug, PartialEq)]
pub enum Values {
    /// the literals in declaration order (a trace has their positions)
    Names(Vec<String>),
    Integer,
}

/// Of the signal at `path` below `top`; None for a vector, a bit, and what
/// has several values in it (an array, a record).
pub fn of(idx: &Index, top: &str, path: &str) -> Option<Values> {
    let net = idx.resolve(top, path).ok()?;
    match of_type(&net.sig.ty, &net.env, 0)? {
        Values::Names(l) => Some(Values::Names(l.into_iter().map(|x| idx.spelling.get(&x).cloned().unwrap_or(x)).collect())),
        v => Some(v),
    }
}

fn of_type(ty: &str, env: &Env, depth: usize) -> Option<Values> {
    let (name, _) = split_type(ty);
    if matches!(name.as_str(), "integer" | "natural" | "positive") {
        return Some(Values::Integer);
    }
    let def = env.type_def(&name)?.trim();
    if def.starts_with('(') {
        let list: Vec<String> = groups(def).first()?.split(',').map(|x| x.trim().to_string()).collect();
        // (characters are not names)
        return (!list.iter().any(|l| l.is_empty() || l.starts_with('\''))).then_some(Values::Names(list));
    }
    let word = def.split(|c: char| !c.is_alphanumeric() && c != '_').next().unwrap_or("").to_ascii_lowercase();
    match word.as_str() {
        "range" => Some(Values::Integer),
        "array" | "record" => None,
        // a subtype: as its base
        _ if depth < 8 => of_type(def, env, depth + 1),
        _ => None,
    }
}
