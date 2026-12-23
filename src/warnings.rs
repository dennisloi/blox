//! Build warnings: the same warning repeated with other numbers (`Bit 60 of
//! Register …`, `Bit 61 of …`) as one group, and the warnings a project
//! ignores, kept in `.blox/warnings.toml`:
//!
//! ```toml
//! [[ignore]]
//! code = "SYN-5013"                                # a message code
//! [[ignore]]
//! message = "Bit # of Register \\x/y.z is stuck"   # the text, any number for #
//! [[ignore]]
//! under = "spi_inst/config_inst/"                  # anything about that instance
//! ```
//!
//! A rule with several keys needs all of them; `reason = "…"` says why it
//! is there (it does not match anything). Errors are never ignored.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rule {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub under: Option<String>,
    /// why it is ignored (free text, shown with the rule and its warnings)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

impl Rule {
    pub fn matches(&self, msg: &str) -> bool {
        if self.code.is_none() && self.message.is_none() && self.under.is_none() {
            return false;
        }
        self.code.as_ref().map(|c| code(msg).map(|m| m.eq_ignore_ascii_case(c)).unwrap_or(false)).unwrap_or(true)
            && self.message.as_ref().map(|m| shape(msg) == shape(m)).unwrap_or(true)
            && self.under.as_ref().map(|u| paths(msg).iter().any(|p| p.starts_with(u.as_str()))).unwrap_or(true)
    }

    pub fn describe(&self) -> String {
        let mut parts = Vec::new();
        if let Some(c) = &self.code {
            parts.push(format!("code {c}"));
        }
        if let Some(m) = &self.message {
            parts.push(format!("“{m}”"));
        }
        if let Some(u) = &self.under {
            parts.push(format!("under {u}"));
        }
        parts.join(", ")
    }
}

#[derive(Default, Serialize, Deserialize)]
struct File {
    #[serde(default)]
    ignore: Vec<Rule>,
}

/// The project's rules (none without a project or a file).
#[derive(Clone, Debug, Default)]
pub struct Rules {
    pub path: Option<PathBuf>,
    pub list: Vec<Rule>,
}

pub fn file_of(root: &Path) -> PathBuf {
    root.join(".blox").join("warnings.toml")
}

impl Rules {
    pub fn load(root: Option<&Path>) -> Result<Rules, String> {
        let Some(root) = root else { return Ok(Rules::default()) };
        let path = file_of(root);
        let list = match crate::vhdfile::if_there(&path)? {
            Some(t) => toml::from_str::<File>(&t).map_err(|e| format!("{}: {e}", path.display()))?.ignore,
            None => Vec::new(),
        };
        Ok(Rules { path: Some(path), list })
    }

    pub fn save(&self) -> Result<(), String> {
        let Some(path) = &self.path else { return Err("no project: nowhere to keep the rules".into()) };
        // rules that cannot be read are not written over
        if let Some(t) = crate::vhdfile::if_there(path)? {
            toml::from_str::<File>(&t).map_err(|e| format!("not written, put it right first: {}: {e}", path.display()))?;
        }
        if let Some(d) = path.parent() {
            std::fs::create_dir_all(d).map_err(|e| format!("{}: {e}", d.display()))?;
        }
        let body = toml::to_string(&File { ignore: self.list.clone() }).map_err(|e| e.to_string())?;
        let text = format!("# Build warnings blox does not list (i in the build messages adds one, H shows them).\n# code: a message code · message: the text, # for any number · under: an instance path\n\n{body}");
        std::fs::write(path, text).map_err(|e| format!("{}: {e}", path.display()))
    }

    /// The rule that hides this warning, if one does.
    pub fn hiding(&self, msg: &str) -> Option<usize> {
        self.list.iter().position(|r| r.matches(msg))
    }

    /// A new rule, or a new reason for the same rule.
    pub fn add(&mut self, r: Rule) -> bool {
        let same = |a: &Rule| a.code == r.code && a.message == r.message && a.under == r.under;
        if let Some(old) = self.list.iter_mut().find(|a| same(a)) {
            if r.reason.is_some() {
                old.reason = r.reason;
            }
            return false;
        }
        self.list.push(r);
        true
    }

    /// Drop every rule that hides this warning; how many.
    pub fn remove_for(&mut self, msg: &str) -> usize {
        let n = self.list.len();
        self.list.retain(|r| !r.matches(msg));
        n - self.list.len()
    }
}

/// The message with every number as `#`: the same warning for other bits,
/// registers, lines.
pub fn shape(msg: &str) -> String {
    let mut out = String::new();
    let mut in_num = false;
    for c in msg.trim().chars() {
        if c.is_ascii_digit() {
            if !in_num {
                out.push('#');
            }
            in_num = true;
        } else {
            in_num = false;
            out.push(c);
        }
    }
    out
}

/// A message code at the end: `… is stuck at Zero. SYN-5013`.
pub fn code(msg: &str) -> Option<String> {
    msg.split_whitespace().rev().find_map(|w| {
        let w = w.trim_matches(|c: char| !c.is_alphanumeric() && c != '-');
        let (a, b) = w.split_once('-')?;
        (a.len() >= 2 && a.len() <= 6 && a.chars().all(|c| c.is_ascii_uppercase()) && b.len() >= 3 && b.len() <= 6 && b.chars().all(|c| c.is_ascii_digit())).then(|| w.to_string())
    })
}

/// Instance paths a message names (`Register \a/b/c_93`, `"a/b/net[0]"`):
/// each without its last part (the register or net itself), with a `/`.
pub fn paths(msg: &str) -> Vec<String> {
    msg.split(|c: char| c.is_whitespace() || c == '"' || c == '\'')
        .map(|w| w.trim_start_matches('\\').trim_end_matches(['.', ',', ':', ';']))
        .filter(|w| w.contains('/'))
        .filter_map(|w| w.rsplit_once('/').map(|(d, _)| format!("{d}/")))
        .collect()
}

/// The instance prefixes `i` offers for a message, the deepest first.
pub fn prefixes(msg: &str) -> Vec<String> {
    let Some(p) = paths(msg).into_iter().next() else { return Vec::new() };
    let parts: Vec<&str> = p.trim_end_matches('/').split('/').collect();
    (1..=parts.len()).rev().map(|n| format!("{}/", parts[..n].join("/"))).collect()
}

/// Members of a group, one text: the numbers that differ as `a–b` (or
/// `a, b, c` when they are not a run), the others as they are.
pub fn summary(msgs: &[&str]) -> String {
    let Some(first) = msgs.first() else { return String::new() };
    let nums = |m: &str| -> Vec<String> {
        let mut v = Vec::new();
        let mut cur = String::new();
        for c in m.trim().chars() {
            if c.is_ascii_digit() {
                cur.push(c);
            } else if !cur.is_empty() {
                v.push(std::mem::take(&mut cur));
            }
        }
        if !cur.is_empty() {
            v.push(cur);
        }
        v
    };
    let all: Vec<Vec<String>> = msgs.iter().map(|m| nums(m)).collect();
    let n = all[0].len();
    if all.iter().any(|v| v.len() != n) {
        return first.trim().to_string();
    }
    let shown: Vec<String> = (0..n)
        .map(|k| {
            let mut vals: Vec<String> = all.iter().map(|v| v[k].clone()).collect();
            vals.dedup();
            let mut uniq = vals.clone();
            uniq.sort();
            uniq.dedup();
            if uniq.len() == 1 {
                return uniq[0].clone();
            }
            let ints: Option<Vec<u64>> = uniq.iter().map(|s| s.parse().ok()).collect();
            match ints {
                Some(mut v) => {
                    v.sort();
                    if v.windows(2).all(|w| w[1] == w[0] + 1) {
                        format!("{}–{}", v[0], v[v.len() - 1])
                    } else if v.len() <= 4 {
                        v.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(",")
                    } else {
                        format!("{}…{}", v[0], v[v.len() - 1])
                    }
                }
                None => "#".into(),
            }
        })
        .collect();
    let mut out = String::new();
    let mut k = 0;
    let mut in_num = false;
    for c in first.trim().chars() {
        if c.is_ascii_digit() {
            if !in_num {
                out.push_str(&shown[k]);
                k += 1;
            }
            in_num = true;
        } else {
            in_num = false;
            out.push(c);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn groups_and_rules() {
        let a = "Bit 60 of Register \\spi_inst/config_inst/sm_p.tx_buffer_v is stuck at Zero. SYN-5013";
        let b = "Bit 61 of Register \\spi_inst/config_inst/sm_p.tx_buffer_v is stuck at Zero. SYN-5013";
        assert_eq!(shape(a), shape(b));
        assert_eq!(code(a).as_deref(), Some("SYN-5013"));
        assert_eq!(prefixes(a), vec!["spi_inst/config_inst/".to_string(), "spi_inst/".to_string()]);
        assert_eq!(summary(&[a, b]), "Bit 60–61 of Register \\spi_inst/config_inst/sm_p.tx_buffer_v is stuck at Zero. SYN-5013");
        assert!(Rule { code: Some("SYN-5013".into()), ..Default::default() }.matches(b));
        assert!(Rule { message: Some(a.into()), ..Default::default() }.matches(b));
        assert!(Rule { under: Some("spi_inst/".into()), ..Default::default() }.matches(b));
        assert!(!Rule { under: Some("other_inst/".into()), ..Default::default() }.matches(b));
        assert!(!Rule::default().matches(b));
        let dir = crate::tests::temp().join(format!("blox_warn_rules_{}", std::process::id()));
        let mut r = Rules::load(Some(&dir)).unwrap();
        assert!(r.add(Rule { code: Some("SYN-5013".into()), ..Default::default() }));
        // the same rule again: only its reason changes
        assert!(!r.add(Rule { code: Some("SYN-5013".into()), reason: Some("tied off on purpose".into()), ..Default::default() }));
        assert_eq!(r.list.len(), 1);
        assert_eq!(r.list[0].reason.as_deref(), Some("tied off on purpose"));
        r.save().unwrap();
        let back = Rules::load(Some(&dir)).unwrap();
        assert_eq!(back.list, r.list);
        assert_eq!(back.hiding(a), Some(0));
        std::fs::remove_dir_all(&dir).ok();
    }
}
