//! Suggestions in constraint fields: top ports (bit by bit), nets through
//! the instance hierarchy, package pins with their bank, IO standards.

use super::App;
use crate::doc::NodeKind;
use crate::template::FieldDef;

impl App {
    /// The sibling field named `name` of the current block.
    fn sibling(&self, name: &str) -> Option<String> {
        let r = self.row()?;
        let n = self.doc.node(&r.path);
        let (t, NodeKind::Block(b)) = (n.tpl()?, &n.kind) else { return None };
        let i = t.field_defs().position(|f| f.name == name)?;
        b.fields.get(i).cloned()
    }

    fn port_bits(&mut self) -> Vec<(String, String)> {
        let Some(top) = self.ws.top_or_guess() else { return Vec::new() };
        let mut out = Vec::new();
        for p in self.ws.index().ports(&top).unwrap_or(&[]) {
            let detail = format!("{} {}", p.dir, p.ty);
            match p.shape {
                crate::design::Shape::Vec(l, r) if (l - r).abs() < 256 => {
                    for i in l.min(r)..=l.max(r) {
                        out.push((format!("{}[{i}]", p.name), detail.clone()));
                    }
                }
                _ => out.push((p.name.clone(), detail)),
            }
        }
        out
    }

    /// Candidates for field `fd` with `typed` before the cursor.
    pub(crate) fn constraint_items(&mut self, fd: &FieldDef, typed: &str) -> Vec<(String, String)> {
        let low = typed.to_ascii_lowercase();
        let starts = |l: &str| l.to_ascii_lowercase().starts_with(&low);
        let lpf_text = self.compiled.text.to_ascii_lowercase();
        let mut out: Vec<(String, String)> = match fd.name {
            "port" => {
                let mut v = self.port_bits();
                // ports without a pin first
                if self.doc.lang == crate::lang::Lang::Lpf {
                    v.sort_by_key(|(n, _)| lpf_text.contains(&format!("comp \"{}\"", n.to_ascii_lowercase())));
                }
                v
            }
            "site" => {
                let used: std::collections::HashMap<String, String> = {
                    let re = regex::Regex::new(r#"(?i)comp\s+"([^"]*)"\s+site\s+"([^"]*)""#).unwrap();
                    re.captures_iter(&self.compiled.text).map(|c| (c[2].to_ascii_uppercase(), c[1].to_string())).collect()
                };
                let mut v: Vec<(String, String)> = self
                    .ws
                    .pkg
                    .as_ref()
                    .map(|p| {
                        p.pins
                            .values()
                            .map(|pin| {
                                let u = used.get(&pin.name.to_ascii_uppercase()).map(|x| format!(" · used by {x}")).unwrap_or_default();
                                (pin.name.clone(), format!("{}{u}", pin.describe()))
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                v.sort_by(|a, b| a.1.contains("used by").cmp(&b.1.contains("used by")).then(natural(&a.0).cmp(&natural(&b.0))));
                v
            }
            "name" | "net" | "target" => {
                let ports = self.sibling("kind").map(|k| k.eq_ignore_ascii_case("PORT")).unwrap_or(false) || self.sibling("getter").map(|g| g == "get_ports").unwrap_or(false);
                if ports {
                    self.port_bits()
                } else {
                    let top = self.ws.top_or_guess();
                    match top {
                        Some(t) => self.ws.index().net_children(&t, typed),
                        None => Vec::new(),
                    }
                }
            }
            "attributes" => {
                let mut v: Vec<(String, String)> = crate::device::IO_TYPES.iter().map(|(t, vcc)| (format!("IO_TYPE={t}"), if vcc.is_empty() { String::new() } else { format!("VCCIO {vcc} V") })).collect();
                v.extend(crate::device::IO_ATTRS.iter().map(|(a, d)| (a.to_string(), d.to_string())));
                v
            }
            "paths" => vec![
                ("JTAGPATHS".into(), "no timing on JTAG paths".into()),
                ("RESETPATHS".into(), "no timing on reset paths".into()),
                ("ASYNCPATHS".into(), "no timing on asynchronous paths".into()),
                ("INTERCLOCKDOMAIN PATHS".into(), "no timing between clock domains".into()),
            ],
            "from" | "to" | "clock" => {
                let re = regex::Regex::new(r"-name\s+\{?\s*([^\s}\[]+)").unwrap();
                re.captures_iter(&self.compiled.text).map(|c| (format!("[get_clocks {{{}}}]", &c[1]), "clock".to_string())).collect()
            }
            _ => Vec::new(),
        };
        out.retain(|(l, _)| starts(l));
        out.truncate(200);
        out
    }
}

/// `B12` < `B2`? Pins sort by letter, then by number.
fn natural(s: &str) -> (String, u32) {
    let letters: String = s.chars().take_while(|c| c.is_alphabetic()).collect();
    let num: u32 = s.chars().skip_while(|c| c.is_alphabetic()).collect::<String>().parse().unwrap_or(0);
    (letters, num)
}
