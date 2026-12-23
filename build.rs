//! Embeds the git commit and the build date, so `blox --version` and the
//! title bar say which build is running, and the book's pages.
//!
//! An addon (src/addon.rs) is a package of its own with this repository in a
//! folder of it: its `Cargo.toml` has `[[bin]] path = "<folder>/src/main.rs"`
//! and its build script calls [`build`] here with the folder of its code. That
//! package can be extended by another one in the same way.
use std::path::{Path, PathBuf};
use std::process::Command;

#[allow(dead_code)]
fn main() {
    // read when it runs, not env!: a build script compiled before the folder
    // was moved is reused, and would look for the pages in the old place
    build(Path::new(&std::env::var("CARGO_MANIFEST_DIR").unwrap()), &[]);
}

/// blox from its repository at `blox`. `addon`: the packages of an addon, the
/// first with its code in `src/mod.rs`, the last the one that is being built;
/// the pages of each are in its `docs/src`.
pub fn build(blox: &Path, addon: &[&Path]) {
    let built = *addon.last().unwrap_or(&blox);
    let git = |args: &[&str]| Command::new("git").arg("-C").arg(built).args(args).output().ok().filter(|o| o.status.success()).map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string());
    let hash = git(&["rev-parse", "--short", "HEAD"]).unwrap_or_else(|| "nogit".into());
    let dirty = git(&["status", "--porcelain", "--untracked-files=no"]).map(|s| !s.is_empty()).unwrap_or(false);
    let date = Command::new("date").arg("+%Y-%m-%d %H:%M").output().ok().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default();
    println!("cargo:rustc-env=BLOX_GIT={hash}{}", if dirty { "+dirty" } else { "" });
    println!("cargo:rustc-env=BLOX_BUILT={date}");
    // where its logs and reports go, and (for the tests) this repository
    println!("cargo:rustc-env=BLOX_SOURCE={}", built.display());
    println!("cargo:rustc-env=BLOX_REPO={}", blox.display());
    println!("cargo:rustc-check-cfg=cfg(blox_addon)");
    let mut books = vec![blox.join("docs/src")];
    for dir in std::iter::once(blox).chain(addon.iter().copied()) {
        for f in [".git/HEAD", ".git/index", "src"] {
            println!("cargo:rerun-if-changed={}", dir.join(f).display());
        }
    }
    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap());
    if let Some(a) = addon.first() {
        println!("cargo:rustc-cfg=blox_addon");
        std::fs::write(out.join("addon_mod.rs"), format!("#[path = {:?}]\nmod addon;\n", a.join("src/mod.rs").display().to_string())).unwrap();
        books.extend(addon.iter().map(|a| a.join("docs/src")).filter(|b| b.join("SUMMARY.md").is_file()));
    }
    std::fs::write(out.join("docs_pages.rs"), pages(&books)).unwrap();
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
