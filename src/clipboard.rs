//! System clipboard: wl-copy (Wayland), xclip / xsel (X11), plus an OSC 52
//! escape sequence, which most terminals (and tmux with set-clipboard on)
//! turn into a clipboard write, also over SSH.

use std::io::Write;
use std::process::{Command, Stdio};

fn base64(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let b = [chunk[0], *chunk.get(1).unwrap_or(&0), *chunk.get(2).unwrap_or(&0)];
        let n = (b[0] as u32) << 16 | (b[1] as u32) << 8 | b[2] as u32;
        out.push(T[(n >> 18) as usize & 63] as char);
        out.push(T[(n >> 12) as usize & 63] as char);
        out.push(if chunk.len() > 1 { T[(n >> 6) as usize & 63] as char } else { '=' });
        out.push(if chunk.len() > 2 { T[n as usize & 63] as char } else { '=' });
    }
    out
}

fn pipe(cmd: &str, args: &[&str], text: &str) -> bool {
    let Ok(mut child) = Command::new(cmd).args(args).stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).spawn() else {
        return false;
    };
    if let Some(mut stdin) = child.stdin.take() {
        if stdin.write_all(text.as_bytes()).is_err() {
            return false;
        }
    }
    child.wait().map(|s| s.success()).unwrap_or(false)
}

/// Copy `text`; returns how (for the status message).
pub fn copy(text: &str) -> &'static str {
    if cfg!(test) {
        return "test";
    }
    // OSC 52 always: harmless where unsupported, the only way over SSH
    let _ = write!(std::io::stdout(), "\x1b]52;c;{}\x07", base64(text.as_bytes()));
    let _ = std::io::stdout().flush();
    if std::env::var_os("WAYLAND_DISPLAY").is_some() && pipe("wl-copy", &[], text) {
        return "wl-copy";
    }
    if std::env::var_os("DISPLAY").is_some() {
        if pipe("xclip", &["-selection", "clipboard"], text) {
            return "xclip";
        }
        if pipe("xsel", &["--clipboard", "--input"], text) {
            return "xsel";
        }
    }
    "OSC 52"
}

/// The clipboard's text (wl-paste, xclip, xsel), when one of them is there.
pub fn paste() -> Option<String> {
    if cfg!(test) {
        return None;
    }
    let read = |cmd: &str, args: &[&str]| {
        let out = Command::new(cmd).args(args).stdin(Stdio::null()).stderr(Stdio::null()).output().ok()?;
        out.status.success().then(|| String::from_utf8_lossy(&out.stdout).to_string())
    };
    if std::env::var_os("WAYLAND_DISPLAY").is_some() {
        if let Some(t) = read("wl-paste", &["--no-newline"]) {
            return Some(t);
        }
    }
    if std::env::var_os("DISPLAY").is_some() {
        return read("xclip", &["-selection", "clipboard", "-o"]).or_else(|| read("xsel", &["--clipboard", "--output"]));
    }
    None
}

#[cfg(test)]
mod t {
    #[test]
    fn b64() {
        assert_eq!(super::base64(b"hello"), "aGVsbG8=");
        assert_eq!(super::base64(b"ab"), "YWI=");
        assert_eq!(super::base64(b"abc"), "YWJj");
    }
}
