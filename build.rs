//! Embeds the git commit and the build date, so `blox --version` and the
//! title bar say which build is running, and the book's pages.
//!
//! A blox with addons (src/addon.rs, src/addons.rs) is a package made by
//! `cargo addons` (xtask/): its `Cargo.toml` has `[[bin]] path =
//! "<blox>/src/main.rs"`, and its build script calls [`build`] here with the
//! folders of the addons.
use std::path::{Path, PathBuf};
use std::process::Command;

#[allow(dead_code)]
fn main() {
    // read when it runs, not env!: a build script compiled before the folder
    // was moved is reused, and would look for the pages in the old place
    let here = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    // (easily forgotten: this is the blox without them)
    let there = std::fs::read_dir(here.join("addons")).into_iter().flatten().flatten().filter(|e| e.path().join("addon.toml").is_file()).count();
    if there > 0 {
        println!("cargo:warning=this is blox without the {there} in addons/: `cargo addons install` is the one with them");
    }
    println!("cargo:rerun-if-changed={}", here.join("addons").display());
    build(&here, &here, None, &[]);
}

/// blox from its repository at `blox`, with its log and reports in `home`. An
/// addon is a name and a folder, with its code in `src/mod.rs` and its pages
/// in `docs/src`: `vendor` takes the place of src/addon.rs, the `addons` are
/// next to it, each `crate::addons::<name>` (src/addons.rs).
pub fn build(blox: &Path, home: &Path, vendor: Option<(&str, &Path)>, addons: &[(&str, &Path)]) {
    let real = |p: &Path| p.canonicalize().unwrap_or_else(|e| panic!("{}: {e}", p.display()));
    let (blox, home) = (real(blox), real(home));
    let addons: Vec<(&str, PathBuf)> = addons.iter().map(|(n, a)| (*n, real(a))).collect();
    let vendor = vendor.map(|(n, a)| (n, real(a)));
    let all: Vec<&(&str, PathBuf)> = vendor.iter().chain(&addons).collect();

    let commit = commit(&blox);
    let date = run("date", &["+%Y-%m-%d %H:%M"]).unwrap_or_default();
    println!("cargo:rustc-env=BLOX_GIT={commit}");
    println!("cargo:rustc-env=BLOX_BUILT={date}");
    // where its logs and reports go, and (for the tests) this repository
    println!("cargo:rustc-env=BLOX_SOURCE={}", home.display());
    println!("cargo:rustc-env=BLOX_REPO={}", blox.display());
    println!("cargo:rustc-check-cfg=cfg(blox_addon)");
    println!("cargo:rerun-if-changed={}", blox.join("src").display());
    for (_, a) in &all {
        println!("cargo:rerun-if-changed={}", a.join("src").display());
    }

    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let code = |a: &Path| a.join("src/mod.rs").display().to_string();
    if let Some((_, a)) = &vendor {
        println!("cargo:rustc-cfg=blox_addon");
        std::fs::write(out.join("addon_mod.rs"), format!("#[path = {:?}]\nmod addon;\n", code(a))).unwrap();
    }
    let mods: String = addons.iter().map(|(n, a)| format!("#[path = {:?}]\npub mod {n};\n", code(a))).collect();
    let list: Vec<String> = addons.iter().map(|(n, _)| format!("&{n}::ADDON")).collect();
    let with: Vec<String> = all.iter().map(|(n, a)| format!("({n:?}, {:?}, {:?})", a.display().to_string(), self::commit(a))).collect();
    std::fs::write(out.join("addons_mod.rs"), format!("{mods}static ADDONS: &[&dyn Addon] = &[{}];\npub static WITH: &[(&str, &str, &str)] = &[{}];\n", list.join(", "), with.join(", "))).unwrap();
    let mut books = vec![blox.join("docs/src")];
    books.extend(all.iter().map(|(_, a)| a.join("docs/src")).filter(|b| b.join("SUMMARY.md").is_file()));
    std::fs::write(out.join("docs_pages.rs"), pages(&books)).unwrap();
}

fn run(program: &str, args: &[&str]) -> Option<String> {
    Command::new(program).args(args).output().ok().filter(|o| o.status.success()).map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
}

/// The commit a folder is at, `+dirty` when something in it was changed.
fn commit(folder: &Path) -> String {
    let at = folder.display().to_string();
    let git = |args: &[&str]| run("git", &[&["-C", at.as_str()], args].concat());
    if let Some(dir) = git(&["rev-parse", "--absolute-git-dir"]) {
        for f in ["HEAD", "index"] {
            println!("cargo:rerun-if-changed={dir}/{f}");
        }
    }
    // (a copy without its .git in addons/ is not part of the repository around it)
    if git(&["ls-files", "--", "."]).is_none_or(|files| files.is_empty()) {
        return "nogit".into();
    }
    let Some(hash) = git(&["rev-parse", "--short", "HEAD"]) else { return "nogit".into() };
    let dirty = git(&["status", "--porcelain", "--untracked-files=no", "--", "."]).is_some_and(|s| !s.is_empty());
    hash + if dirty { "+dirty" } else { "" }
}

struct Page {
    path: String,
    title: String,
    part: String,
    file: PathBuf,
}

/// The books' pages (`docs/src`, in SUMMARY.md's order) compiled in, for
/// `:doc` (src/docs.rs): (path, title, part, text). A later book's page takes
/// the place of an earlier one's with its path, else goes after its part's.
fn pages(books: &[PathBuf]) -> String {
    let mut all: Vec<Page> = Vec::new();
    for root in books {
        let summary = std::fs::read_to_string(root.join("SUMMARY.md")).unwrap_or_else(|e| panic!("{}: SUMMARY.md: {e}", root.display()));
        println!("cargo:rerun-if-changed={}", root.display());
        for p in listed(&summary, root) {
            println!("cargo:rerun-if-changed={}", p.file.display());
            if let Some(same) = all.iter_mut().find(|a| a.path == p.path) {
                *same = p;
                continue;
            }
            let at = all.iter().rposition(|a| a.part == p.part).map_or(all.len(), |i| i + 1);
            all.insert(at, p);
        }
    }
    let mut out = String::from("pub static PAGES: &[(&str, &str, &str, &str)] = &[\n");
    for p in &all {
        out.push_str(&format!("    ({:?}, {:?}, {:?}, include_str!({:?})),\n", p.path, p.title, p.part, p.file.display().to_string()));
    }
    out + "];\n"
}

/// The pages a SUMMARY.md lists that are there.
fn listed(summary: &str, root: &Path) -> Vec<Page> {
    let mut out = Vec::new();
    let mut part = String::new();
    for line in summary.lines() {
        if let Some(p) = line.strip_prefix("# ") {
            if p != "Summary" {
                part = p.trim().to_string();
            }
            continue;
        }
        let (Some(start), Some(open)) = (line.find('['), line.find("](")) else { continue };
        let path = line[open + 2..].trim_end().trim_end_matches(')').to_string();
        let file = root.join(&path);
        if file.is_file() {
            out.push(Page { path, title: line[start + 1..open].to_string(), part: part.clone(), file });
        }
    }
    out
}
