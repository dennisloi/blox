//! `cargo addons`: blox built together with addons, any of them.
//!
//! ```text
//! cargo addons                      the addons in addons/, and what they are
//! cargo addons install              blox with all of them, on the PATH
//! cargo addons build --release      any other command of cargo, on that blox
//! cargo addons --with a,b test      with these only
//! cargo addons --package <folder> <addon's folder>…
//!                                   only writes the package, there: a preset
//! ```
//!
//! Cargo wants the dependencies of all of them in one `Cargo.toml`, so that
//! is what is made here: blox's own, and what each `addon.toml` adds.

use std::collections::BTreeMap;
use std::path::{Component, Path, PathBuf};
use std::process::{Command, ExitCode};
use toml_edit::{value, Array, DocumentMut, InlineTable, Item, Table, Value};

#[derive(Debug, Default)]
struct Addon {
    name: String,
    /// its folder, from the package's
    folder: String,
    /// it takes the place of src/addon.rs
    vendor: bool,
    /// addons it cannot do without
    needs: Vec<String>,
    dependencies: Table,
    features: Table,
}

fn main() -> ExitCode {
    let blox = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").expect("run by cargo")).parent().unwrap().to_path_buf();
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&blox, &args) {
        Ok(code) => ExitCode::from(code),
        Err(e) => {
            eprintln!("cargo addons: {e}");
            ExitCode::FAILURE
        }
    }
}

fn run(blox: &Path, args: &[String]) -> Result<u8, String> {
    if args.first().is_some_and(|a| a == "--package") {
        let (Some(to), Some(folders)) = (args.get(1), args.get(2..).filter(|f| !f.is_empty())) else { return Err("--package <folder> <addon's folder>…".into()) };
        let to = absolute(Path::new(to))?;
        let all = folders.iter().map(|f| read(&absolute(Path::new(f))?, &to)).collect::<Result<Vec<_>, _>>()?;
        let all = ordered(all)?;
        write(blox, &to, &to, &all)?;
        println!("{}: blox with {}", to.display(), names(&all));
        return Ok(0);
    }
    let (with, args) = match args {
        [a, list, rest @ ..] if a == "--with" => (Some(list.split(',').map(str::trim).filter(|n| !n.is_empty()).collect::<Vec<_>>()), rest),
        _ => (None, args),
    };
    if args.first().is_some_and(|a| a.starts_with('-')) {
        return Err(format!("{}: cargo addons [--with <name>,<name>] [<command of cargo> …]", args[0]));
    }
    let to = blox.join("addons");
    let there = found(&to)?;
    let Some((command, rest)) = args.split_first() else {
        list(&there);
        return Ok(0);
    };
    let all = ordered(picked(there, with)?)?;
    write(blox, &to, blox, &all)?;
    eprintln!("blox with {}", names(&all));

    let cargo = || {
        let mut c = Command::new(std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into()));
        // what blox alone was built with is there already
        if std::env::var_os("CARGO_TARGET_DIR").is_none() {
            c.env("CARGO_TARGET_DIR", blox.join("target"));
        }
        c
    };
    let mut c = cargo();
    if command == "install" {
        // first what Cargo.lock lacks: --locked takes it as it is, and without
        // that `install` would take other versions than were tested
        let done = cargo().args(["update", "--workspace", "--quiet", "--manifest-path"]).arg(to.join("Cargo.toml")).status().map_err(|e| format!("cargo: {e}"))?;
        if !done.success() {
            return Ok(1);
        }
        c.args(["install", "--locked", "--path"]).arg(&to);
    } else {
        c.arg(command).arg("--manifest-path").arg(to.join("Cargo.toml"));
    }
    let done = c.args(rest).status().map_err(|e| format!("cargo: {e}"))?;
    Ok(done.code().map_or(1, |c| c as u8))
}

fn names(all: &[Addon]) -> String {
    match all {
        [] => "no addon".into(),
        _ => all.iter().map(|a| a.name.as_str()).collect::<Vec<_>>().join(", "),
    }
}

fn list(all: &[Addon]) {
    if all.is_empty() {
        println!("no addon in addons/: clone one there, or link its folder (addons/README.md)");
        return;
    }
    for a in all {
        let mut about = vec![format!("addons/{}", a.folder)];
        about.extend(a.vendor.then(|| "a vendor's: one at a time".into()));
        about.extend((!a.needs.is_empty()).then(|| format!("needs {}", a.needs.join(", "))));
        println!("{:<12} {}", a.name, about.join(" · "));
    }
    println!("\ncargo addons install                 blox with all of them\ncargo addons --with <name>,<name> …  with these only");
}

/// The addons in `addons/`, by name.
fn found(dir: &Path) -> Result<Vec<Addon>, String> {
    let mut folders: Vec<PathBuf> = std::fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))?.flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect();
    folders.sort();
    let mut all = Vec::new();
    for f in folders {
        if f.join("addon.toml").is_file() {
            all.push(read(&f, dir)?);
        } else {
            eprintln!("cargo addons: {} has no addon.toml: left out", f.display());
        }
    }
    Ok(all)
}

/// The addon in `folder`, for a package in `package` (both absolute).
fn read(folder: &Path, package: &Path) -> Result<Addon, String> {
    let file = folder.join("addon.toml");
    let text = std::fs::read_to_string(&file).map_err(|e| format!("{}: {e}", file.display()))?;
    parse(&text, &relative(package, folder)).map_err(|e| format!("{}: {e}", file.display()))
}

fn parse(text: &str, folder: &str) -> Result<Addon, String> {
    let doc: DocumentMut = text.parse().map_err(|e| format!("{e}"))?;
    let mut a = Addon { folder: folder.into(), ..Default::default() };
    for (key, item) in doc.iter() {
        let table = || item.as_table().cloned().ok_or(format!("[{key}] is a table"));
        match key {
            "name" => a.name = item.as_str().unwrap_or_default().into(),
            "vendor" => a.vendor = item.as_bool().ok_or("vendor is true or false")?,
            "needs" => a.needs = item.as_array().and_then(|l| l.iter().map(|n| n.as_str().map(String::from)).collect()).ok_or("needs is a list of names")?,
            "dependencies" => a.dependencies = table()?,
            "features" => a.features = table()?,
            _ => return Err(format!("{key}: not one of name, vendor, needs, [dependencies], [features]")),
        }
    }
    // (it is the name of a module)
    if !a.name.starts_with(|c: char| c.is_ascii_lowercase()) || !a.name.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_') {
        return Err(format!("name = {:?}: small letters, digits and _", a.name));
    }
    Ok(a)
}

/// Those of `--with`, or all.
fn picked(all: Vec<Addon>, with: Option<Vec<&str>>) -> Result<Vec<Addon>, String> {
    let Some(with) = with else { return Ok(all) };
    if let Some(n) = with.iter().find(|n| !all.iter().any(|a| a.name == **n)) {
        return Err(format!("{n} is not in addons/ ({} there)", names(&all)));
    }
    Ok(all.into_iter().filter(|a| with.contains(&a.name.as_str())).collect())
}

/// They go together, each after those it needs.
fn ordered(mut left: Vec<Addon>) -> Result<Vec<Addon>, String> {
    let vendors: Vec<&str> = left.iter().filter(|a| a.vendor).map(|a| a.name.as_str()).collect();
    if vendors.len() > 1 {
        return Err(format!("{} are vendors' addons, and blox has room for one: --with", vendors.join(" and ")));
    }
    for (i, a) in left.iter().enumerate() {
        if let Some(b) = left[..i].iter().find(|b| b.name == a.name) {
            return Err(format!("two addons are called {}: {} and {}", a.name, b.folder, a.folder));
        }
        if let Some(n) = a.needs.iter().find(|n| !left.iter().any(|b| b.name == **n)) {
            return Err(format!("{} needs the addon {n}", a.name));
        }
    }
    let mut out: Vec<Addon> = Vec::new();
    while !left.is_empty() {
        let next = left.iter().position(|a| a.needs.iter().all(|n| out.iter().any(|b| b.name == *n)));
        out.push(left.remove(next.ok_or(format!("{} need each other", names(&left)))?));
    }
    Ok(out)
}

/// The package in `to`: `Cargo.toml`, `build.rs`, and `Cargo.lock` to start
/// from. `home` is where that blox keeps its log and its reports.
fn write(blox: &Path, to: &Path, home: &Path, all: &[Addon]) -> Result<(), String> {
    let read = |f: &Path| std::fs::read_to_string(f).map_err(|e| format!("{}: {e}", f.display()));
    let at = relative(to, blox);
    let put = |name: &str, text: String| {
        let f = to.join(name);
        // (a file that did not change is not built again)
        if std::fs::read_to_string(&f).is_ok_and(|t| t == text) {
            return Ok(());
        }
        std::fs::write(&f, text).map_err(|e| format!("{}: {e}", f.display()))
    };
    std::fs::create_dir_all(to).map_err(|e| format!("{}: {e}", to.display()))?;
    put("Cargo.toml", manifest(&read(&blox.join("Cargo.toml"))?, &at, all)?)?;
    put("build.rs", build_rs(&at, &relative(to, home), all))?;
    // the versions blox is tested with, again after it changed them
    let (from, lock) = (blox.join("Cargo.lock"), to.join("Cargo.lock"));
    let time = |f: &Path| f.metadata().and_then(|m| m.modified()).ok();
    if time(&lock) < time(&from) {
        put("Cargo.lock", read(&from)?)?;
        // (as new as it is, also when nothing was written)
        std::fs::File::options().append(true).open(&lock).and_then(|f| f.set_modified(std::time::SystemTime::now())).map_err(|e| format!("{}: {e}", lock.display()))?;
    }
    Ok(())
}

const MADE: &str = "written by `cargo addons`: do not edit";

/// blox's Cargo.toml, with what the addons add.
fn manifest(blox: &str, at: &str, all: &[Addon]) -> Result<String, String> {
    let mut doc: DocumentMut = blox.parse().map_err(|e| format!("Cargo.toml: {e}"))?;
    // a package on its own, wherever it is
    doc.insert("workspace", Item::Table(Table::new()));
    let package = doc["package"].as_table_mut().ok_or("Cargo.toml: no [package]")?;
    // the same name, or `cargo install` would not put one in the place of the
    // other; another version, or Cargo takes the two for one in target/
    let version = package.get("version").and_then(Item::as_str).ok_or("Cargo.toml: no version")?;
    package.insert("version", value(format!("{version}+addons")));
    package.insert("publish", value(false));
    package.insert("build", value("build.rs"));
    if !all.is_empty() {
        package.insert("description", value(format!("blox with {}", names(all))));
    }
    let mut bin = Table::new();
    bin.insert("name", value("blox"));
    bin.insert("path", value(format!("{at}/src/main.rs")));
    doc.insert("bin", Item::ArrayOfTables([bin].into_iter().collect()));

    // who asked for it first, for the message
    let mut whose: BTreeMap<String, &str> = BTreeMap::new();
    for a in all {
        let into = doc["dependencies"].or_insert(Item::Table(Table::new())).as_table_mut().ok_or("[dependencies] is a table")?;
        for (name, item) in a.dependencies.iter() {
            let mut new = dependency(item).ok_or(format!("{}: {name} is no dependency", a.name))?;
            if let Some(p) = new.get("path").and_then(Value::as_str).map(String::from) {
                new.insert("path", format!("{}/{p}", a.folder).into());
            }
            let Some(old) = into.get_mut(name) else {
                whose.insert(name.into(), &a.name);
                into.insert(name, value(new));
                continue;
            };
            let was = dependency(old).unwrap_or_default();
            let first = whose.get(name).copied().unwrap_or("blox");
            let new = both(&was, &new).ok_or_else(|| format!("{first} and {} want {name} in two versions: {} and {}", a.name, old.to_string().trim(), item.to_string().trim()))?;
            // (else it stays as it is written)
            if new.to_string() != was.to_string() {
                *old = value(new);
            }
        }
        let into = doc.entry("features").or_insert(Item::Table(Table::new())).as_table_mut().ok_or("[features] is a table")?;
        for (name, item) in a.features.iter() {
            let new = item.as_array().ok_or(format!("{}: the feature {name} is a list", a.name))?;
            let old = into.get(name).and_then(Item::as_array).cloned().unwrap_or_default();
            into.insert(name, value(union(&old, new)));
        }
    }
    if doc["features"].as_table().is_some_and(|t| t.is_empty()) {
        doc.remove("features");
    }
    Ok(format!("# {MADE}\n{}", doc.to_string().trim_start()))
}

/// `"1"` and `{ version = "1", … }` in one form.
fn dependency(item: &Item) -> Option<InlineTable> {
    match item.as_str() {
        Some(v) => Some([("version", v)].into_iter().collect()),
        None => item.as_table_like().map(|t| t.iter().filter_map(|(k, v)| Some((k.to_string(), v.as_value()?.clone().decorated(" ", "")))).collect()),
    }
}

/// One dependency for two that ask for the same thing: the features of both.
fn both(a: &InlineTable, b: &InlineTable) -> Option<InlineTable> {
    let same = |k: &str| a.get(k).map(|v| v.to_string().trim().to_string()) == b.get(k).map(|v| v.to_string().trim().to_string());
    let free = ["features", "optional", "default-features"];
    if !a.iter().chain(b.iter()).all(|(k, _)| free.contains(&k) || same(k)) {
        return None;
    }
    let mut out = a.clone();
    let list = |t: &InlineTable| t.get("features").and_then(Value::as_array).cloned().unwrap_or_default();
    let features = union(&list(a), &list(b));
    if !features.is_empty() {
        out.insert("features", features.into());
    }
    let is = |t: &InlineTable, k: &str, unless: bool| t.get(k).and_then(Value::as_bool).unwrap_or(unless);
    if !(is(a, "optional", false) && is(b, "optional", false)) {
        out.remove("optional");
    }
    if is(a, "default-features", true) || is(b, "default-features", true) {
        out.remove("default-features");
    }
    Some(out)
}

fn union(a: &Array, b: &Array) -> Array {
    let mut all: Vec<&str> = a.iter().filter_map(Value::as_str).collect();
    for x in b.iter().filter_map(Value::as_str) {
        if !all.contains(&x) {
            all.push(x);
        }
    }
    all.into_iter().collect()
}

/// Its build script: `build` of blox's, with the folders of the addons.
fn build_rs(at: &str, home: &str, all: &[Addon]) -> String {
    let one = |a: &Addon| format!("({:?}, &at({:?}))", a.name, a.folder);
    let vendor = all.iter().find(|a| a.vendor).map_or("None".to_string(), |a| format!("Some({})", one(a)));
    let small: String = all.iter().filter(|a| !a.vendor).map(|a| format!("\n        {},", one(a))).collect();
    let small = if small.is_empty() { small } else { small + "\n    " };
    format!(
        "// {MADE}\nuse std::path::PathBuf;\n\n#[allow(dead_code)]\n#[path = {:?}]\nmod blox;\n\nfn main() {{\n    let here = PathBuf::from(std::env::var(\"CARGO_MANIFEST_DIR\").unwrap());\n    let at = |folder: &str| here.join(folder);\n    blox::build(&at({at:?}), &at({home:?}), {vendor}, &[{small}]);\n}}\n",
        format!("{at}/build.rs")
    )
}

/// An absolute path without `.` and `..`; links stay what they are.
fn absolute(p: &Path) -> Result<PathBuf, String> {
    let mut out = PathBuf::new();
    for c in std::path::absolute(p).map_err(|e| format!("{}: {e}", p.display()))?.components() {
        match c {
            Component::ParentDir => {
                out.pop();
            }
            Component::CurDir => {}
            c => out.push(c),
        }
    }
    Ok(out)
}

/// `to` as seen from the folder `from` (both absolute).
fn relative(from: &Path, to: &Path) -> String {
    let (a, b): (Vec<_>, Vec<_>) = (from.components().collect(), to.components().collect());
    let same = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let mut out: Vec<String> = vec!["..".into(); a.len() - same];
    out.extend(b[same..].iter().map(|c| c.as_os_str().to_string_lossy().to_string()));
    if out.is_empty() {
        ".".into()
    } else {
        out.join("/")
    }
}

#[cfg(test)]
mod tests;
