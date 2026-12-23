//! `:testbench`: a testbench of the entity here, in a buffer and file of its
//! own.

use super::App;
use crate::doc::{NodeKind, RowKind};
use crate::testbench::{self, Setup};

impl App {
    pub(super) fn testbench(&mut self) {
        let Some(at) = self.current_unit().0 else { return self.error("no entity in this file") };
        let entity = match &self.doc.root[at].kind {
            NodeKind::Block(b) => b.fields[0].trim().to_string(),
            NodeKind::Raw(_) => return,
        };
        if entity.is_empty() {
            return self.error("the entity has no name yet");
        }
        let Some(file) = self.file.clone() else { return self.error("no file name yet (:w <name>.vhd): the testbench goes next to it") };
        if entity.to_ascii_lowercase().ends_with("_tb") {
            return self.error(format!("{entity} is a testbench"));
        }
        let to = testbench::file_of(&file, &entity);
        let open = self.buffer_ids().into_iter().any(|b| self.buffer_file(b).is_some_and(|f| crate::workspace::canon(f) == crate::workspace::canon(&to)));
        if open || to.exists() {
            self.open_file(&to.display().to_string());
            return self.info(format!("{} is there already", to.display()));
        }
        let setup = Setup::of(&file, self.ws.project.as_ref());
        let Some(text) = testbench::write(&self.doc.root, at, &setup) else { return self.error("no entity here") };
        if let Some(dir) = to.parent().filter(|d| !d.as_os_str().is_empty() && !d.is_dir()) {
            if let Err(e) = std::fs::create_dir_all(dir) {
                return self.error(format!("{}: {e}", dir.display()));
            }
        }
        self.open_file(&to.display().to_string());
        self.checkpoint();
        self.doc.root = crate::import::import(&text);
        self.changed();
        // to where the test goes
        let todo = self.rows.iter().position(|r| r.kind == RowKind::Header && matches!(&self.doc.node(&r.path).kind, NodeKind::Block(b) if b.fields.first().is_some_and(|f| f.starts_with("TODO"))));
        if let Some(i) = todo {
            self.cur = super::Cursor { row: i, ..Default::default() };
            self.clamp();
        }
        self.info(format!("{}: a testbench of {}.{entity}{}", to.display(), setup.library, if setup.vunit { ", with VUnit" } else { "" }));
    }
}
