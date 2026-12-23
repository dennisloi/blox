//! The size of the panes, the theme, and the key list of a view.

use super::App;
use ratatui::crossterm::event::KeyCode;
use std::path::PathBuf;

impl App {
    /// Ctrl-Left / Ctrl-Right: the explorer's width when it has the focus,
    /// else the divider between the editor and the output (in the log: its
    /// output and its message list); Ctrl-Up / Ctrl-Down: the log's height.
    pub(super) fn resize_pane(&mut self, k: KeyCode) {
        // a split holding the focused window moves first
        if !self.explorer.focused && !self.log.focused {
            let vertical = matches!(k, KeyCode::Left | KeyCode::Right);
            if let Some((keys, i)) = self.layout.split_of(self.win, vertical) {
                // the divider moves: Right / Down push it right / down
                let fwd = matches!(k, KeyCode::Right | KeyCode::Down);
                let (grow, shrink) = if i + 1 < keys.len() { if fwd { (i, i + 1) } else { (i + 1, i) } } else if fwd { (i - 1, i) } else { (i, i - 1) };
                let w = |app: &App, k: usize| app.win_weights.get(&keys[k]).copied().unwrap_or(10);
                if w(self, shrink) > 2 {
                    let (g, s) = (w(self, grow) + 1, w(self, shrink) - 1);
                    self.win_weights.insert(keys[grow], g);
                    self.win_weights.insert(keys[shrink], s);
                }
                return;
            }
        }
        match k {
            KeyCode::Left | KeyCode::Right if self.log.focused => self.log_split(k == KeyCode::Right),
            KeyCode::Left | KeyCode::Right => {
                let d: i32 = if k == KeyCode::Right { 4 } else { -4 };
                if self.explorer.focused && self.explorer.visible {
                    self.explorer_w = (self.explorer_w as i32 + d).clamp(16, 120) as u16;
                    self.info(format!("explorer {} columns", self.explorer_w));
                } else if self.show_output {
                    // the divider moves: right makes the output smaller
                    self.output_pct = (self.output_pct as i32 - d / 2 * 2).clamp(10, 80) as u16;
                    self.info(format!("output {}%", self.output_pct));
                } else {
                    self.info("the output is hidden (␣o shows it)");
                }
            }
            _ => {
                if !self.log.visible {
                    self.log.visible = true;
                }
                let d: i32 = if k == KeyCode::Up { 5 } else { -5 };
                self.log_pct = (self.log_pct as i32 + d).clamp(10, 85) as u16;
                self.info(format!("log {}%", self.log_pct));
            }
        }
    }

    /// `:theme [light|dark]`: alone, the other one; kept for the next start.
    pub(crate) fn theme_command(&mut self, arg: Option<&str>) {
        self.light = match arg.map(str::trim) {
            Some("light") => true,
            Some("dark") => false,
            None | Some("") | Some("toggle") => !self.light,
            Some(a) => return self.error(format!("theme {a}: light or dark")),
        };
        let name = if self.light { "light" } else { "dark" };
        log_info!("cmd", "theme {name}");
        let kept = theme_file().map(|f| {
            if let Some(d) = f.parent() {
                let _ = std::fs::create_dir_all(d);
            }
            std::fs::write(&f, format!("{name}\n")).map_err(|e| format!("{}: {e}", f.display()))
        });
        match kept {
            Some(Err(e)) => self.error(format!("{name} theme, not kept: {e}")),
            _ => self.info(if self.light { "light theme (experimental: the dark colours turned over) · :theme dark goes back" } else { "dark theme" }),
        }
    }

    /// The divider between the log's output and its message list: right
    /// makes the list narrower.
    pub(crate) fn log_split(&mut self, right: bool) {
        let d: i32 = if right { -4 } else { 4 };
        self.log_msgs_pct = (self.log_msgs_pct as i32 + d).clamp(14, 82) as u16;
        self.info(format!("messages {}% of the log (^← ^→ or < >)", self.log_msgs_pct));
    }

    /// `?` in a view: all its keys (the hints at its bottom may be cut).
    pub(crate) fn show_keys(&mut self, view: &str) {
        match self.hints.get(view) {
            Some(t) => self.keys_popup = Some((view.to_string(), t.clone())),
            None => self.show_help = true,
        }
    }
}

/// `~/.config/blox/theme` (`$XDG_CONFIG_HOME/blox/theme`): `light` or `dark`.
fn theme_file() -> Option<PathBuf> {
    // the tests leave the user's choice alone
    if cfg!(test) {
        return None;
    }
    let base = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).filter(|p| p.is_absolute()).or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))?;
    Some(base.join("blox/theme"))
}

/// The theme to start with: `$BLOX_THEME`, else the one `:theme` kept.
pub(super) fn theme_at_start() -> bool {
    let v = std::env::var("BLOX_THEME").ok().or_else(|| theme_file().and_then(|f| std::fs::read_to_string(f).ok())).unwrap_or_default();
    v.trim().eq_ignore_ascii_case("light")
}
