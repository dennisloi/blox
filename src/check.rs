//! `blox --check <files or directories>`: does opening and saving a file in
//! blox keep it intact? For each file:
//!   1. nothing lost: every identifier, literal, operator and comment of the
//!      original is in the regenerated code;
//!   2. stable: importing the regenerated code gives the same code again;
//!   3. no new syntax errors (vhdl_lang's parser) in the regenerated code.

use crate::compile::compile;
use crate::doc::Doc;
use crate::import::{import, signature, stats};
use std::path::{Path, PathBuf};
use std::time::Instant;
use vhdl_lang::{Diagnostic, Source, VHDLParser, VHDLStandard};

fn collect(p: &Path, out: &mut Vec<PathBuf>) {
    if p.is_dir() {
        if let Ok(rd) = std::fs::read_dir(p) {
            let mut v: Vec<_> = rd.flatten().map(|e| e.path()).collect();
            v.sort();
            for e in v {
                collect(&e, out);
            }
        }
    } else if matches!(p.extension().and_then(|e| e.to_str()).map(|e| e.to_ascii_lowercase()).as_deref(), Some("vhd" | "vhdl" | "lpf" | "ldc" | "sdc")) {
        out.push(p.to_path_buf());
    }
}

fn syntax_errors(parser: &VHDLParser, text: &str) -> usize {
    let src = Source::inline(Path::new("/blox/check.vhd"), text);
    let mut diags: Vec<Diagnostic> = Vec::new();
    let _ = parser.parse_design_source(&src, &mut diags);
    diags.len()
}

pub struct Outcome {
    pub ok: bool,
    pub why: String,
    pub blocks: usize,
    pub raws: usize,
}

pub fn check_text(parser: &VHDLParser, text: &str) -> Outcome {
    let nodes = import(text);
    let (blocks, raws) = stats(&nodes);
    let out1 = compile(&Doc { root: nodes, ..Default::default() }).text;
    let fail = |why: String| Outcome { ok: false, why, blocks, raws };
    // 1. nothing lost
    let (a, ca) = signature(text);
    let (b, cb) = signature(&out1);
    let lost: Vec<_> = a.difference(&b).take(5).cloned().collect();
    if !lost.is_empty() {
        return fail(format!("lost tokens: {lost:?}"));
    }
    if ca != cb {
        let missing: Vec<_> = ca.iter().filter(|c| !cb.contains(c)).take(2).cloned().collect();
        return fail(format!("comments differ ({} vs {}), missing {missing:?}", ca.len(), cb.len()));
    }
    // 2. stable
    let out2 = compile(&Doc { root: import(&out1), ..Default::default() }).text;
    if out2 != out1 {
        let line = out1.lines().zip(out2.lines()).position(|(x, y)| x != y).unwrap_or(0);
        return fail(format!(
            "not stable at line {}: {:?} -> {:?}",
            line + 1,
            out1.lines().nth(line).unwrap_or(""),
            out2.lines().nth(line).unwrap_or("")
        ));
    }
    // 3. no new syntax errors
    let (e0, e1) = (syntax_errors(parser, text), syntax_errors(parser, &out1));
    if e1 > e0 {
        return fail(format!("syntax errors {e0} -> {e1}"));
    }
    Outcome { ok: true, why: String::new(), blocks, raws }
}

pub fn run(args: &[String]) -> i32 {
    let mut files = Vec::new();
    for a in args {
        collect(Path::new(a), &mut files);
    }
    let verbose = std::env::var_os("BLOX_CHECK_VERBOSE").is_some();
    let parser = VHDLParser::new(VHDLStandard::VHDL2008);
    let t0 = Instant::now();
    let (mut ok, mut bad, mut blocks, mut raws, mut lines) = (0, 0, 0, 0, 0);
    for f in &files {
        let Ok((text, _)) = crate::vhdfile::read(f) else { continue };
        lines += text.lines().count();
        let lang = crate::lang::Lang::of_path(f);
        let o = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            if lang == crate::lang::Lang::Vhdl {
                check_text(&parser, &text)
            } else {
                let (blocks, raws) = crate::constraints::stats(&crate::constraints::import(&text, lang));
                match crate::constraints::check_text(&text, lang) {
                    Ok(()) => Outcome { ok: true, why: String::new(), blocks, raws },
                    Err(why) => Outcome { ok: false, why, blocks, raws },
                }
            }
        }))
        .unwrap_or(Outcome { ok: false, why: "PANIC".into(), blocks: 0, raws: 0 });
        blocks += o.blocks;
        raws += o.raws;
        if o.ok {
            ok += 1;
            if verbose {
                println!("ok    {} ({} blocks, {} raw)", f.display(), o.blocks, o.raws);
            }
        } else {
            bad += 1;
            println!("FAIL  {}: {}", f.display(), o.why);
        }
    }
    println!(
        "\n{} files, {lines} lines in {:.1}s: {ok} ok, {bad} failed · {blocks} blocks, {raws} raw rows",
        files.len(),
        t0.elapsed().as_secs_f64()
    );
    if bad > 0 {
        1
    } else {
        0
    }
}

/// Debug helper: the regenerated text of a file.
pub fn regenerate(path: &Path) -> Option<String> {
    let (text, _) = crate::vhdfile::read(path).ok()?;
    let lang = crate::lang::Lang::of_path(path);
    if lang != crate::lang::Lang::Vhdl {
        return Some(compile(&Doc { root: crate::constraints::import(&text, lang), lang, plain: false }).text);
    }
    Some(compile(&Doc { root: import(&text), ..Default::default() }).text)
}
