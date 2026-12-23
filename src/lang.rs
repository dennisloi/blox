//! The languages a buffer can hold. VHDL is the block editor proper; the
//! Lattice constraint files (LPF preferences, LDC = SDC for LSE) use the
//! same machinery with their own templates; anything else is plain text
//! (raw rows only).

use crate::template::Ctx;
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Hash, Serialize, Deserialize)]
pub enum Lang {
    #[default]
    Vhdl,
    /// Lattice preference file (`.lpf`): pins, IO types, frequencies.
    Lpf,
    /// Lattice design constraints (`.ldc` / `.sdc`): SDC for LSE.
    Ldc,
    /// Anything else: every line is a raw row.
    Text,
}

impl Lang {
    pub fn of_path(p: &Path) -> Lang {
        match p.extension().and_then(|e| e.to_str()).map(|e| e.to_ascii_lowercase()).as_deref() {
            Some("vhd" | "vhdl") => Lang::Vhdl,
            Some("lpf") => Lang::Lpf,
            Some("ldc" | "sdc") => Lang::Ldc,
            None => Lang::Vhdl,
            _ => Lang::Text,
        }
    }

    pub fn root_ctx(self) -> Ctx {
        match self {
            Lang::Vhdl => Ctx::Design,
            Lang::Lpf => Ctx::Lpf,
            Lang::Ldc => Ctx::Sdc,
            Lang::Text => Ctx::Text,
        }
    }

    /// Line comment marker.
    pub fn comment(self) -> &'static str {
        match self {
            Lang::Vhdl => "--",
            Lang::Lpf | Lang::Ldc | Lang::Text => "#",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Lang::Vhdl => "VHDL",
            Lang::Lpf => "LPF",
            Lang::Ldc => "LDC",
            Lang::Text => "text",
        }
    }

    pub fn is_constraints(self) -> bool {
        matches!(self, Lang::Lpf | Lang::Ldc)
    }
}

impl Ctx {
    pub fn lang(self) -> Lang {
        match self {
            Ctx::Lpf => Lang::Lpf,
            Ctx::Sdc => Lang::Ldc,
            Ctx::Text => Lang::Text,
            _ => Lang::Vhdl,
        }
    }
}
