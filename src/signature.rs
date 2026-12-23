//! Functions and procedures as their declaration has them, for the argument
//! being typed: `to_unsigned(k, |` wants the size.

/// A function or a procedure.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Signature {
    pub name: String,
    /// the package that declares it ("": another place)
    pub package: String,
    /// (name, what it is: `in std_logic := '0'`)
    pub params: Vec<(String, String)>,
    /// the type of a function
    pub result: String,
}

/// An open `name(` before the cursor, and which argument the cursor is at.
#[derive(Debug, PartialEq)]
pub struct Call {
    pub name: String,
    pub at: usize,
    /// `size => |`
    pub named: Option<String>,
}

const STANDARD: &[&str] = &[
    "to_unsigned(arg : natural; size : natural) return unsigned",
    "to_signed(arg : integer; size : natural) return signed",
    "to_integer(arg : unsigned or signed) return integer",
    "resize(arg : unsigned or signed; new_size : natural) return its type",
    "shift_left(arg : unsigned or signed; count : natural) return its type",
    "shift_right(arg : unsigned or signed; count : natural) return its type",
    "rotate_left(arg : unsigned or signed; count : natural) return its type",
    "rotate_right(arg : unsigned or signed; count : natural) return its type",
    "std_match(l : a vector; r : a vector with '-') return boolean",
    "to_slv(value : a number) return std_logic_vector",
    "rising_edge(s : std_logic) return boolean",
    "falling_edge(s : std_logic) return boolean",
    "maximum(l : a value; r : a value) return the larger",
    "minimum(l : a value; r : a value) return the smaller",
    "ceil(x : real) return real",
    "floor(x : real) return real",
    "log2(x : real) return real",
];

/// One of ieee's that take something to think about.
pub fn standard(name: &str) -> Option<Signature> {
    let of = STANDARD.iter().find(|s| s.split('(').next().is_some_and(|n| n.eq_ignore_ascii_case(name)))?;
    read(&format!("function {of};")).pop()
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// The calls the end of `before` is inside, the innermost first.
pub fn calls(before: &str) -> Vec<Call> {
    // (word before the parenthesis, arguments passed, where this one starts)
    let mut open: Vec<(String, usize, usize)> = Vec::new();
    let c: Vec<char> = before.chars().collect();
    let (mut i, mut word) = (0, String::new());
    while i < c.len() {
        match c[i] {
            '"' => match c[i + 1..].iter().position(|x| *x == '"') {
                Some(n) => i += n + 1,
                // in a string
                None => return Vec::new(),
            },
            '\'' if c.get(i + 2) == Some(&'\'') => i += 2,
            '(' => open.push((std::mem::take(&mut word), 0, i + 1)),
            ')' => {
                open.pop();
                word.clear();
            }
            ',' => {
                if let Some(o) = open.last_mut() {
                    (o.1, o.2) = (o.1 + 1, i + 1);
                }
                word.clear();
            }
            x if is_word(x) || x == '.' => {
                if i > 0 && !is_word(c[i - 1]) && c[i - 1] != '.' {
                    word.clear();
                }
                word.push(x);
            }
            ' ' | '\n' => {}
            _ => word.clear(),
        }
        i += 1;
    }
    let named = |from: usize| {
        let text: String = c[from..].iter().collect();
        text.split_once("=>").map(|(n, _)| n.trim().to_string()).filter(|n| !n.is_empty() && n.chars().all(is_word))
    };
    let last = |w: String| w.rsplit('.').next().unwrap_or("").to_string();
    open.into_iter().rev().filter(|o| !o.0.is_empty()).map(|(w, at, from)| Call { name: last(w), at, named: named(from) }).collect()
}

/// `signal a, b : in bit := '0'; …`: each with what it is.
fn params(text: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for p in text.split(';') {
        let Some((names, what)) = p.split_once(':') else { continue };
        let what = what.split_whitespace().collect::<Vec<_>>().join(" ").trim_start_matches("in ").to_string();
        out.extend(names.split(',').filter_map(|n| n.split_whitespace().last()).map(|n| (n.to_string(), what.clone())));
    }
    out
}

/// The subprograms a text declares (a package; its body has them again).
pub fn read(text: &str) -> Vec<Signature> {
    let mut out: Vec<Signature> = Vec::new();
    let low = text.to_ascii_lowercase();
    if !low.contains("function") && !low.contains("procedure") {
        return out;
    }
    let text: String = text.lines().map(|l| l.split("--").next().unwrap_or("")).collect::<Vec<_>>().join("\n");
    let mut words = Words { text: &text, at: 0 };
    let mut before = "";
    let mut package = String::new();
    while let Some(w) = words.next() {
        if before.eq_ignore_ascii_case("package") {
            // (what only its body has is not seen from outside)
            package = if w.eq_ignore_ascii_case("body") { String::new() } else { w.to_ascii_lowercase() };
        }
        let function = w.eq_ignore_ascii_case("function");
        if (!function && !w.eq_ignore_ascii_case("procedure")) || before.eq_ignore_ascii_case("end") {
            before = w;
            continue;
        }
        before = w;
        let Some(name) = words.next().filter(|n| n.chars().next().is_some_and(|c| c.is_alphabetic())) else { continue };
        let mut s = Signature { name: name.to_string(), package: package.clone(), ..Default::default() };
        let rest = text[words.at..].trim_start();
        if rest.starts_with('(') {
            let mut depth = 0;
            let Some(close) = rest.char_indices().find_map(|(i, c)| {
                depth += (c == '(') as i32 - (c == ')') as i32;
                (depth == 0).then_some(i)
            }) else {
                break;
            };
            s.params = params(&rest[1..close]);
            words.at = text.len() - rest.len() + close + 1;
        }
        if function {
            if !words.next().is_some_and(|w| w.eq_ignore_ascii_case("return")) {
                continue;
            }
            let rest = &text[words.at..];
            let end = rest.find(';').unwrap_or(rest.len());
            let ty = rest[..end].split_whitespace().take_while(|w| !w.eq_ignore_ascii_case("is")).collect::<Vec<_>>().join(" ");
            s.result = ty;
        }
        if !out.iter().any(|x| x.same(&s)) {
            out.push(s);
        }
    }
    out
}

impl Signature {
    /// The same one: declared in a package, and in its body again.
    pub fn same(&self, other: &Signature) -> bool {
        self.name.eq_ignore_ascii_case(&other.name) && self.params == other.params && self.result == other.result
    }
}

struct Words<'a> {
    text: &'a str,
    at: usize,
}

impl<'a> Iterator for Words<'a> {
    type Item = &'a str;

    /// The next word, or a sign on its own.
    fn next(&mut self) -> Option<&'a str> {
        let rest = &self.text[self.at..];
        let from = self.at + rest.find(|c: char| !c.is_whitespace())?;
        let rest = &self.text[from..];
        let len = rest.find(|c: char| !is_word(c)).filter(|n| *n > 0).unwrap_or_else(|| if rest.starts_with(is_word) { rest.len() } else { rest.chars().next().map_or(0, char::len_utf8) });
        self.at = from + len;
        Some(&rest[..len])
    }
}

/// `size : natural · to_unsigned(arg, size) → unsigned`: the argument the
/// cursor is at. `known`: the ones of that name; the one it fits first.
pub fn describe(call: &Call, known: &[Signature]) -> Option<String> {
    let place = |s: &Signature| match &call.named {
        Some(n) => s.params.iter().position(|(p, _)| p.eq_ignore_ascii_case(n)),
        None => (call.at < s.params.len()).then_some(call.at),
    };
    let (s, k) = known.iter().find_map(|s| Some((s, place(s)?)))?;
    let (name, what) = &s.params[k];
    let all: Vec<&str> = s.params.iter().map(|p| p.0.as_str()).collect();
    let result = if s.result.is_empty() { String::new() } else { format!(" → {}", s.result) };
    Some(format!("{name} : {what} · {}({}){result}", s.name, all.join(", ")))
}
