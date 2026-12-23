//! `␣/` / `:grep <text>`: the text in the project's files, in a picker
//! (Enter goes there). Smart case: a capital letter makes it exact.

use super::picker::{PickAct, PickItem};
use super::App;
use std::path::{Path, PathBuf};

/// Folders not searched: builds, tools' output, version control.
const SKIP_DIRS: &[&str] = &[".git", "build", "target", "vunit_out", "node_modules", "__pycache__", ".venv"];
/// Files not searched: binaries and dumps.
const SKIP_EXT: &[&str] = &["vcd", "bit", "bin", "jed", "mcs", "ngd", "ngo", "ncd", "prf", "twr", "png", "jpg", "pdf", "zip", "gz", "so", "o", "a", "ans", "svf", "xpm"];
const MAX_HITS: usize = 2000;

/// The project's text files (not binary, under 2 MB) and their text, whatever
/// their encoding, in order; `f` says whether to go on.
fn each_file(root: &Path, mut f: impl FnMut(&Path, String) -> bool) {
    let mut stack = vec![root.to_path_buf()];
    while let Some(p) = stack.pop() {
        if p.is_dir() {
            let Ok(rd) = std::fs::read_dir(&p) else { continue };
            let mut entries: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
            entries.retain(|e| {
                let name = e.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                !e.is_dir() || !(name.starts_with('.') || SKIP_DIRS.contains(&name.to_ascii_lowercase().as_str()) || crate::workspace::loops_back(e))
            });
            entries.sort();
            stack.extend(entries.into_iter().rev());
            continue;
        }
        let ext = p.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
        // (a pipe or a device would never end)
        if SKIP_EXT.contains(&ext.as_str()) || p.metadata().map(|m| !m.is_file() || m.len() > 2_000_000).unwrap_or(true) {
            continue;
        }
        let Some(text) = crate::vhdfile::text(&p) else { continue };
        if !text.bytes().take(8192).any(|b| b == 0) && !f(&p, text) {
            return;
        }
    }
}

/// What a project-wide replace may change: the files `search` looks in.
pub fn text_files(root: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    each_file(root, |p, _| {
        out.push(p.to_path_buf());
        true
    });
    out.sort();
    out
}

/// (file, line 0-based, column 0-based, the line) of every match.
pub fn search(root: &Path, pat: &str) -> Vec<(PathBuf, usize, usize, String)> {
    let exact = pat.chars().any(|c| c.is_uppercase());
    let needle = if exact { pat.to_string() } else { pat.to_lowercase() };
    let mut out = Vec::new();
    each_file(root, |p, text| {
        for (ln, line) in text.lines().enumerate() {
            let hay = if exact { line.to_string() } else { line.to_lowercase() };
            if let Some(b) = hay.find(&needle) {
                let col = line.get(..b).map(|s| s.chars().count()).unwrap_or(0);
                out.push((p.to_path_buf(), ln, col, line.to_string()));
                if out.len() >= MAX_HITS {
                    return false;
                }
            }
        }
        true
    });
    out.sort_by(|a, b| (&a.0, a.1).cmp(&(&b.0, b.1)));
    out
}

impl App {
    pub(crate) fn grep(&mut self, pat: Option<&str>) {
        let Some(pat) = pat.map(str::trim).filter(|p| !p.is_empty()) else {
            self.prompt_command("grep ");
            return;
        };
        let root = self.ws.project.as_ref().map(|p| p.root.clone()).unwrap_or_else(|| self.explorer.root.clone());
        let hits = search(&root, pat);
        if hits.is_empty() {
            self.error(format!("{pat}: not found in {}", root.display()));
            return;
        }
        let n = hits.len();
        let items = hits
            .into_iter()
            .map(|(f, ln, col, line)| {
                let rel = f.strip_prefix(&root).map(|r| r.display().to_string()).unwrap_or_else(|_| f.display().to_string());
                // the part around the match (a ROM line is long)
                let chars: Vec<char> = line.trim_end().chars().collect();
                let from = col.saturating_sub(40);
                let shown: String = chars.iter().skip(from).take(140).collect();
                let label = format!("{}{}", if from > 0 { "…" } else { "" }, shown.trim_start());
                PickItem { label, detail: format!("{rel}:{}", ln + 1), tag: None, act: PickAct::Goto(f, ln as u32, col as u32) }
            })
            .collect();
        self.open_picker(&format!("/{pat}: {n}{} match(es) · type to narrow · Enter goes there", if n >= MAX_HITS { "+" } else { "" }), items);
    }
}
