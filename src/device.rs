//! The target device, as the constraint checks see it: the pins of its
//! package (an addon knows where to read them from, addon.rs) and the ECP5's
//! IO standards.

use std::collections::HashMap;

#[derive(Clone, Debug, Default)]
pub struct Pin {
    pub name: String,
    pub site: String,
    pub bank: String,
    /// `True_OF_PL11B` / `Comp_OF_PL11A`
    pub diff: String,
    pub true_lvds: bool,
    pub pll: String,
}

impl Pin {
    pub fn describe(&self) -> String {
        let mut s = format!("bank {} · {}", self.bank, self.site);
        if self.diff.starts_with("True_OF") {
            s.push_str(if self.true_lvds { " · LVDS+" } else { " · diff+" });
        } else if self.diff.starts_with("Comp_OF") {
            s.push_str(if self.true_lvds { " · LVDS-" } else { " · diff-" });
        }
        if !self.pll.is_empty() {
            s.push_str(&format!(" · {}", self.pll));
        }
        s
    }
}

#[derive(Clone, Debug, Default)]
pub struct Package {
    pub name: String,
    /// by pin name, upper case (`B12`)
    pub pins: HashMap<String, Pin>,
    /// the file they are from
    pub file: std::path::PathBuf,
}

/// ECP5 sysIO standards: (IO_TYPE, VCCIO it needs for outputs, "" = any).
pub const IO_TYPES: &[(&str, &str)] = &[
    ("LVCMOS33", "3.3"),
    ("LVCMOS25", "2.5"),
    ("LVCMOS18", "1.8"),
    ("LVCMOS15", "1.5"),
    ("LVCMOS12", "1.2"),
    ("LVTTL33", "3.3"),
    ("LVCMOS33D", "3.3"),
    ("LVCMOS25D", "2.5"),
    ("LVDS", "2.5"),
    ("LVDS25E", "2.5"),
    ("BLVDS25", "2.5"),
    ("BLVDS25E", "2.5"),
    ("MLVDS25", "2.5"),
    ("MLVDS25E", "2.5"),
    ("LVPECL33", "3.3"),
    ("LVPECL33E", "3.3"),
    ("SLVS", ""),
    ("SUBLVDS", ""),
    ("HSUL12", "1.2"),
    ("HSUL12D", "1.2"),
    ("SSTL135_I", "1.35"),
    ("SSTL135_II", "1.35"),
    ("SSTL135D_I", "1.35"),
    ("SSTL135D_II", "1.35"),
    ("SSTL15_I", "1.5"),
    ("SSTL15_II", "1.5"),
    ("SSTL15D_I", "1.5"),
    ("SSTL15D_II", "1.5"),
    ("SSTL18_I", "1.8"),
    ("SSTL18_II", "1.8"),
    ("SSTL18D_I", "1.8"),
    ("SSTL18D_II", "1.8"),
];

/// Other IOBUF attributes and their values (for completion).
pub const IO_ATTRS: &[(&str, &str)] = &[
    ("PULLMODE=NONE", "no pull"),
    ("PULLMODE=UP", "pull-up"),
    ("PULLMODE=DOWN", "pull-down"),
    ("PULLMODE=KEEPER", "bus keeper"),
    ("DRIVE=4", "mA"),
    ("DRIVE=8", "mA"),
    ("DRIVE=12", "mA"),
    ("DRIVE=16", "mA"),
    ("SLEWRATE=FAST", ""),
    ("SLEWRATE=SLOW", ""),
    ("OPENDRAIN=ON", ""),
    ("CLAMP=ON", ""),
    ("DIFFRESISTOR=100", "input termination"),
    ("TERMINATION=50", ""),
    ("HYSTERESIS=ON", ""),
];

pub fn vccio_of(io_type: &str) -> Option<&'static str> {
    IO_TYPES.iter().find(|(t, _)| t.eq_ignore_ascii_case(io_type)).map(|(_, v)| *v).filter(|v| !v.is_empty())
}

pub fn is_known_io_type(t: &str) -> bool {
    IO_TYPES.iter().any(|(x, _)| x.eq_ignore_ascii_case(t))
}
