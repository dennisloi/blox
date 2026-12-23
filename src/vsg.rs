//! VHDL Style Guide (https://github.com/jeremiah-c-leary/vhdl-style-guide).
//!
//! `vsg` is run in the background on the compiled VHDL (`--stdin`, JSON
//! report); its violations become diagnostics on the rows that produced the
//! lines. `:w` can additionally run `vsg --fix` on the written file.
//!
//! Executable: `$BLOX_VSG`, else `vsg` on the PATH.
//! Configuration: `$BLOX_VSG_CONFIG`, else the first of `vsg.yaml`,
//! `vsg_config.yaml`, `.vsg.yaml`, `vsg.json` in the working directory.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::thread;
use std::time::{Duration, Instant};

pub enum VsgResp {
    Status(String),
    /// (line, rule, solution, `vsg --fix` corrects it)
    Violations { gen: u64, items: Vec<(u32, String, String, bool)>, ms: f64 },
}

pub struct Vsg {
    tx: Sender<(String, u64)>,
    pub rx: Receiver<VsgResp>,
}

pub fn executable() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("BLOX_VSG") {
        return Some(PathBuf::from(p));
    }
    // (no test needs a run of it: half a second each)
    if cfg!(test) {
        return None;
    }
    std::env::var_os("PATH").and_then(|path| std::env::split_paths(&path).map(|d| d.join("vsg")).find(|p| p.is_file()))
}

pub fn config() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("BLOX_VSG_CONFIG") {
        return Some(PathBuf::from(p));
    }
    ["vsg.yaml", "vsg_config.yaml", ".vsg.yaml", "vsg.json"].iter().map(PathBuf::from).find(|p| p.is_file())
}

fn base_command(exe: &Path) -> Command {
    let mut c = Command::new(exe);
    if let Some(cfg) = config() {
        c.arg("-c").arg(cfg);
    }
    c
}

/// The rules `vsg --fix` corrects, from the configuration it prints
/// (`-oc`, every rule with its `fixable` flag).
fn fixable_rules(exe: &Path, tmp: &Path) -> std::collections::HashSet<String> {
    let _ = std::fs::remove_file(tmp);
    let ok = base_command(exe).arg("-oc").arg(tmp).stdout(Stdio::null()).stderr(Stdio::null()).status().map(|s| s.success()).unwrap_or(false);
    let text = if ok { std::fs::read_to_string(tmp).unwrap_or_default() } else { String::new() };
    let _ = std::fs::remove_file(tmp);
    let v: serde_json::Value = serde_json::from_str(&text).unwrap_or_default();
    v["rule"].as_object().into_iter().flatten().filter(|(_, c)| c["fixable"].as_bool() == Some(true)).map(|(r, _)| r.clone()).collect()
}

/// `vsg -f <file> --fix`; returns a short report.
pub fn fix_file(file: &Path) -> Result<String, String> {
    let exe = executable().ok_or("vsg not found")?;
    let out = base_command(&exe).arg("-f").arg(file).arg("--fix").arg("-of").arg("summary").output().map_err(|e| e.to_string())?;
    let text = String::from_utf8_lossy(&out.stdout).to_string() + &String::from_utf8_lossy(&out.stderr);
    if text.contains("Traceback") {
        return Err(text.lines().last().unwrap_or("vsg failed").to_string());
    }
    let summary = text.lines().find(|l| !l.trim().is_empty()).unwrap_or("done").trim().to_string();
    Ok(summary)
}

fn lint(exe: &Path, text: &str, report: &Path) -> Result<Vec<(u32, String, String)>, String> {
    let _ = std::fs::remove_file(report);
    let mut child = base_command(exe)
        .arg("--stdin")
        .arg("-js")
        .arg(report)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| e.to_string())?;
    child.stdin.take().ok_or("no stdin")?.write_all(text.as_bytes()).map_err(|e| e.to_string())?;
    let out = child.wait_with_output().map_err(|e| e.to_string())?;
    let json = std::fs::read_to_string(report).map_err(|_| {
        let err = String::from_utf8_lossy(&out.stderr);
        err.lines().last().unwrap_or("vsg produced no report").to_string()
    })?;
    let _ = std::fs::remove_file(report);
    let v: serde_json::Value = serde_json::from_str(&json).map_err(|e| e.to_string())?;
    let mut items = Vec::new();
    for f in v["files"].as_array().into_iter().flatten() {
        for viol in f["violations"].as_array().into_iter().flatten() {
            let line = viol["linenumber"].as_u64().unwrap_or(1) as u32;
            let rule = viol["rule"].as_str().unwrap_or("?").to_string();
            let sol = viol["solution"].as_str().unwrap_or("").to_string();
            items.push((line.saturating_sub(1), rule, sol));
        }
    }
    Ok(items)
}

impl Vsg {
    pub fn spawn() -> Vsg {
        let (tx, wrx) = channel::<(String, u64)>();
        let (wtx, rx) = channel();
        thread::Builder::new()
            .name("vsg".into())
            .spawn(move || {
                let Some(exe) = executable() else {
                    let _ = wtx.send(VsgResp::Status("vsg: not found".into()));
                    return;
                };
                let report = std::env::temp_dir().join(format!("blox-vsg-{}.json", std::process::id()));
                let mut ok = false;
                let fixable = fixable_rules(&exe, &std::env::temp_dir().join(format!("blox-vsg-{}-rules.json", std::process::id())));
                while let Ok(mut job) = wrx.recv() {
                    // debounce: vsg takes ~0.5 s, only the latest text matters
                    thread::sleep(Duration::from_millis(350));
                    while let Ok(j) = wrx.try_recv() {
                        job = j;
                    }
                    let t = Instant::now();
                    match lint(&exe, &job.0, &report) {
                        Ok(items) => {
                            if !ok {
                                ok = true;
                                let cfg = config().map(|c| format!(" · {}", c.display())).unwrap_or_default();
                                let _ = wtx.send(VsgResp::Status(format!("vsg{cfg}")));
                            }
                            let ms = t.elapsed().as_secs_f64() * 1000.0;
                            let items = items.into_iter().map(|(l, r, s)| {
                                let f = fixable.contains(&r);
                                (l, r, s, f)
                            });
                            let _ = wtx.send(VsgResp::Violations { gen: job.1, items: items.collect(), ms });
                        }
                        Err(e) => {
                            let _ = wtx.send(VsgResp::Status(format!("vsg: {e}")));
                        }
                    }
                }
            })
            .expect("spawn vsg thread");
        Vsg { tx, rx }
    }

    pub fn send(&self, text: String, gen: u64) {
        let _ = self.tx.send((text, gen));
    }
}
