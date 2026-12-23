//! Which files a unit needs, each in its library, in the order they have to
//! be compiled in: what a simulator or a synthesis is given. Read from the
//! words of the files (units, `use`, `entity lib.x`, components), so that a
//! file that does not compile is still in its place.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

/// Libraries every tool has itself.
const STANDARD: &[&str] = &["std", "ieee", "vunit_lib", "osvvm"];

#[derive(Clone, Debug, PartialEq)]
pub struct File {
    pub library: String,
    pub path: PathBuf,
}

/// What a file has and needs, lower case.
#[derive(Debug, Default)]
struct Words {
    /// its entities, packages, contexts and configurations
    gives: Vec<String>,
    /// the entities it has an architecture of, the packages it has the body of
    bodies: Vec<String>,
    /// (library, unit)
    needs: Vec<(String, String)>,
    /// the components it has, by name
    parts: Vec<String>,
}

/// The names and signs of a VHDL text, lower case, without its comments and
/// its strings.
pub(crate) fn words(text: &str) -> Vec<String> {
    let c: Vec<char> = text.chars().collect();
    let at = |i: usize| c.get(i).copied().unwrap_or('\n');
    let mut out: Vec<String> = Vec::new();
    let mut i = 0;
    while i < c.len() {
        match c[i] {
            '-' if at(i + 1) == '-' => {
                while i < c.len() && c[i] != '\n' {
                    i += 1;
                }
            }
            '/' if at(i + 1) == '*' => {
                i += 2;
                while i < c.len() && !(c[i] == '*' && at(i + 1) == '/') {
                    i += 1;
                }
                i += 2;
            }
            '"' => {
                i += 1;
                while i < c.len() && c[i] != '"' {
                    i += 1;
                }
                i += 1;
            }
            '\'' if at(i + 2) == '\'' => i += 3,
            x if x.is_alphanumeric() || x == '_' => {
                let from = i;
                while i < c.len() && (c[i].is_alphanumeric() || c[i] == '_') {
                    i += 1;
                }
                out.push(c[from..i].iter().collect::<String>().to_ascii_lowercase());
            }
            x if x.is_whitespace() => i += 1,
            x => {
                out.push(x.to_string());
                i += 1;
            }
        }
    }
    out
}

fn read(text: &str) -> Words {
    let w = words(text);
    let at = |i: usize| w.get(i).map_or("", |x| x);
    let mut out = Words::default();
    let mut libraries: HashSet<&str> = HashSet::from(["work"]);
    for i in 0..w.len() {
        let before = if i > 0 { at(i - 1) } else { "" };
        match at(i) {
            "library" if matches!(before, "" | ";") => libraries.extend(w[i + 1..].iter().take_while(|x| *x != ";").map(|x| x.as_str())),
            "entity" | "package" | "context" if at(i + 2) == "is" && before != "end" => out.gives.push(at(i + 1).into()),
            "package" if at(i + 1) == "body" && before != "end" => out.bodies.push(at(i + 2).into()),
            "architecture" if at(i + 2) == "of" => out.bodies.push(at(i + 3).into()),
            "configuration" if at(i + 2) == "of" => {
                out.gives.push(at(i + 1).into());
                out.needs.push(("work".into(), at(i + 3).into()));
            }
            "component" if !matches!(before, "end" | ":") => out.parts.push(at(i + 1).into()),
            // `u_x : component x`, `u_x : x port map`
            ":" if at(i + 1) == "component" => out.parts.push(at(i + 2).into()),
            ":" if matches!(at(i + 2), "port" | "generic") && at(i + 3) == "map" => out.parts.push(at(i + 1).into()),
            "." if libraries.contains(before) => out.needs.push((before.into(), at(i + 1).into())),
            _ => {}
        }
    }
    out
}

/// The files to look in.
pub struct Files<'a> {
    /// the project's; of a unit two of them have, the last wins
    pub own: Vec<PathBuf>,
    /// others, by library
    pub libraries: Vec<(String, Vec<PathBuf>)>,
    pub text: &'a dyn Fn(&Path) -> Option<String>,
}

struct Walk<'a> {
    words: Vec<(PathBuf, Words)>,
    /// who has a unit, by (library, unit): the project's files are in any
    gives: HashMap<(Option<&'a str>, String), usize>,
    bodies: HashMap<(Option<&'a str>, String), Vec<usize>>,
    /// the library a file is of (None: the project's)
    of: Vec<Option<&'a str>>,
    seen: HashSet<(usize, String)>,
    out: Vec<File>,
    parts: Vec<(usize, String)>,
}

impl Walk<'_> {
    fn find(&self, library: &str, unit: &str) -> Option<usize> {
        let named = self.of.iter().flatten().find(|l| **l == library).copied();
        self.gives.get(&(named, unit.to_string())).copied()
    }

    fn file(&mut self, i: usize, library: &str) {
        if !self.seen.insert((i, library.to_string())) {
            return;
        }
        let own = |l: &str| if l == "work" { library.to_string() } else { l.to_string() };
        let w = &self.words[i].1;
        let mut first: Vec<(String, String)> = w.needs.iter().filter(|(l, _)| !STANDARD.contains(&l.as_str())).map(|(l, u)| (own(l), u.clone())).collect();
        // what it has the body of comes before it
        first.extend(w.bodies.iter().map(|u| (library.to_string(), u.clone())));
        let (gives, parts) = (w.gives.clone(), w.parts.clone());
        for (l, u) in first {
            if let Some(k) = self.find(&l, &u) {
                self.file(k, &l);
            }
        }
        self.out.push(File { library: library.into(), path: self.words[i].0.clone() });
        for u in gives {
            for k in self.bodies.get(&(self.of[i], u)).cloned().unwrap_or_default() {
                self.file(k, library);
            }
        }
        self.parts.extend(parts.into_iter().map(|p| (i, p)));
        // (a component's entity can be compiled at any time)
    }
}

/// The files `top` needs, with its own in `library`; empty when none has it.
pub fn needed(files: &Files, top: &str, library: &str) -> Vec<File> {
    let mut w = Walk { words: Vec::new(), gives: HashMap::new(), bodies: HashMap::new(), of: Vec::new(), seen: HashSet::new(), out: Vec::new(), parts: Vec::new() };
    let all = files.libraries.iter().flat_map(|(l, f)| f.iter().map(move |f| (Some(l.as_str()), f))).chain(files.own.iter().map(|f| (None, f)));
    for (l, f) in all {
        let Some(text) = (files.text)(f) else { continue };
        let words = read(&text);
        let i = w.words.len();
        for u in &words.gives {
            w.gives.insert((l, u.clone()), i);
        }
        for u in &words.bodies {
            w.bodies.entry((l, u.clone())).or_default().push(i);
        }
        w.words.push((f.clone(), words));
        w.of.push(l);
    }
    let Some(i) = w.gives.get(&(None, top.to_ascii_lowercase())).copied() else { return Vec::new() };
    w.file(i, library);
    while let Some((_, p)) = w.parts.pop() {
        // (a component without an entity in the project: a vendor's)
        if let Some(k) = w.gives.get(&(None, p)).copied() {
            w.file(k, library);
        }
    }
    w.out
}

/// The library a file calls its project's: the first of its own that is
/// not a tool's (`src_lib.pkg`, `entity src_lib.x`).
pub fn library_named(text: &str, others: &[(String, Vec<PathBuf>)]) -> Option<String> {
    let known = |l: &str| l == "work" || STANDARD.contains(&l) || others.iter().any(|(o, _)| o.eq_ignore_ascii_case(l));
    read(text).needs.into_iter().map(|(l, _)| l).find(|l| !known(l))
}
