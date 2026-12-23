//! Buffers, windows, the explorer, reading and writing files.

use super::*;

#[test]
fn import_roundtrip_demo() {
    let doc = crate::doc::demo();
    let text = crate::compile::compile(&doc).text;
    let back = crate::compile::compile(&crate::doc::Doc { root: crate::import::import(&text), ..Default::default() }).text;
    assert_eq!(back, text);
}

#[test]
fn import_realistic_file() {
    let src = std::fs::read_to_string(concat!(env!("BLOX_REPO"), "/tests/data/frame_gen.vhd")).unwrap();
    let nodes = crate::import::import(&src);
    let (blocks, raws) = crate::import::stats(&nodes);
    let doc = crate::doc::Doc { root: nodes, ..Default::default() };
    let out = crate::compile::compile(&doc).text;
    eprintln!("{blocks} blocks, {raws} raw\n{out}");
    // structure
    let mut ids = std::collections::BTreeMap::new();
    doc.walk(&mut |n| {
        if let Some(t) = n.tpl() {
            *ids.entry(t.id).or_insert(0) += 1;
        }
    });
    assert_eq!(ids.get("port"), Some(&7), "en_i, start_i split, one of the component: {ids:?}");
    assert_eq!(ids.get("seqproc"), Some(&1), "{ids:?}");
    assert_eq!(ids.get("section"), Some(&2), "{ids:?}");
    assert_eq!(ids.get("case"), Some(&1), "{ids:?}");
    assert_eq!(ids.get("instance"), Some(&1), "{ids:?}");
    assert_eq!(ids.get("assoc"), Some(&8), "{ids:?}");
    // comments kept, on their rows
    assert!(out.contains("    clk_i    : in    std_logic;                             -- System clock\n    rstn_i   : in    std_logic;                             -- Active low synchronous reset"), "{out}");
    assert!(out.contains("    marker_o : out   std_logic                              -- Frame marker\n  );"), "{out}");
    assert!(out.contains("      clk_i    => clk_i,   -- same clock\n      rstn_i   => rstn_i,"), "{out}");
    assert!(out.contains("  signal state   : state_t;\n  signal cnt     : unsigned(7 downto 0);  -- frame counter\n  constant C_MAX : natural := 200;"), "{out}");
    assert!(out.contains("cnt <= cnt + 1;  -- wraps"), "{out}");
    assert!(out.contains("-- TODO: make the frame length a generic"), "{out}");
    assert!(out.contains("  ----------------------------------------\n  -- FRAME COUNTER AND MARKER GENERATOR --\n  ----------------------------------------\n  p_count : process (clk_i) is"), "{out}");
    assert_eq!(raws, 1, "the `null;`");
    assert!(out.contains("  marker_o <= '1' when state = DONE else '0';"), "{out}");
    assert!(out.contains("  gen_regs : for i in 0 to 3 generate\n    signal r : std_logic;\n  begin\n    r <= en_i;\n  end generate gen_regs;"), "{out}");
    assert!(out.contains("  function parity (\n    v : std_logic_vector\n  ) return std_logic is\n    variable p : std_logic := '0';\n  begin\n"), "{out}");
    assert!(out.contains("      p := p xor v(i);"), "{out}");
    // and it all still compiles: analyse the regenerated text
    let mut app = fresh();
    app.doc = doc;
    app.force_refresh();
    let d = diags(&mut app);
    assert!(d.is_empty(), "{d:#?}\n{out}");
}

#[test]
fn save_is_plain_vhdl_and_reopens() {
    let dir = temp().join(format!("blox-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let f = dir.join("counter.vhd");
    let mut app = App::new(None);
    typ(&mut app, &format!(":w {}\n", f.display()));
    let written = std::fs::read_to_string(&f).unwrap();
    assert_eq!(written, app.compiled.text);
    assert!(!dir.join("counter.blox").exists());
    let mut again = App::new(Some(f.display().to_string()));
    assert_eq!(again.compiled.text, written, "open + save is the identity");
    assert!(!again.msg.as_ref().map(|m| m.1).unwrap_or(false), "{:?}", again.msg);
    // CRLF files stay CRLF
    let g = dir.join("crlf.vhd");
    std::fs::write(&g, written.replace('\n', "\r\n")).unwrap();
    let mut c = App::new(Some(g.display().to_string()));
    typ(&mut c, ":w\n");
    assert!(std::fs::read_to_string(&g).unwrap().contains("\r\n"));
    let _ = std::fs::remove_dir_all(&dir);
    again.force_refresh();
}

#[test]
fn buffers_switch_and_keep_their_state() {
    let d = tmpdir("bufs");
    let a = d.join("a.vhd");
    let b = d.join("b.vhd");
    std::fs::write(&a, "entity a is\nend entity a;\n").unwrap();
    std::fs::write(&b, "entity b is\nend entity b;\n").unwrap();
    let mut app = App::new(Some(a.display().to_string()));
    typ(&mut app, &format!(":e {}\n", b.display()));
    assert_eq!(app.buffer_ids().len(), 2);
    assert!(app.compiled.text.contains("entity b is"));
    // edit b, go back to a (H): a is untouched, b keeps its edit + undo
    typ(&mut app, "Go-- edited\x1b");
    assert!(app.dirty);
    typ(&mut app, "H");
    assert!(app.compiled.text.contains("entity a is") && !app.compiled.text.contains("edited"));
    assert!(!app.dirty);
    typ(&mut app, "u");
    assert!(app.compiled.text.contains("entity a is"), "undo in a does nothing to b");
    typ(&mut app, "L");
    assert!(app.compiled.text.contains("-- edited"));
    typ(&mut app, "u");
    assert!(!app.compiled.text.contains("edited"), "b's own undo history");
    // :bd on a modified buffer needs !, then closes it
    typ(&mut app, "o-- x\x1b:bd\n");
    assert_eq!(app.buffer_ids().len(), 2);
    typ(&mut app, ":bd!\n");
    assert_eq!(app.buffer_ids().len(), 1);
    assert!(app.compiled.text.contains("entity a is"));
    // opening an already open file switches to it
    typ(&mut app, &format!(":e {}\n", a.display()));
    assert_eq!(app.buffer_ids().len(), 1);
}

#[test]
fn windows_split_focus_close() {
    let d = tmpdir("wins");
    let a = d.join("a.vhd");
    std::fs::write(&a, "entity a is\nend entity a;\n").unwrap();
    let mut app = App::new(None); // demo
    typ(&mut app, " |");
    assert_eq!(app.window_ids().len(), 2);
    typ(&mut app, &format!(":e {}\n", a.display()));
    // left window: demo, right window: a.vhd
    let screen = render(&mut app);
    assert!(screen.contains("◆ a.vhd") && screen.contains("◆ [no name]"), "{screen}");
    // own cursors: move in this window, switch, the other is where it was
    typ(&mut app, "G");
    let here = app.cur.row;
    app.on_key(KeyEvent::new(KeyCode::Char('w'), KeyModifiers::CONTROL));
    typ(&mut app, "w");
    assert!(app.compiled.text.contains("entity counter"));
    assert_eq!(app.cur.row, 0);
    app.on_key(KeyEvent::new(KeyCode::Char('w'), KeyModifiers::CONTROL));
    typ(&mut app, "w");
    assert_eq!(app.cur.row, here);
    // :q closes a window, not the editor
    typ(&mut app, ":q\n");
    assert_eq!(app.window_ids().len(), 1);
    assert!(!app.quit);
    typ(&mut app, " -");
    assert_eq!(app.window_ids().len(), 2);
    typ(&mut app, " wo");
    assert_eq!(app.window_ids().len(), 1);
}

#[test]
fn entities_resolve_across_buffers() {
    let d = tmpdir("xbuf");
    let sub = d.join("sub.vhd");
    let top = d.join("top.vhd");
    std::fs::write(&sub, "library ieee;\nuse ieee.std_logic_1164.all;\nentity sub is\n  port (\n    x : in std_logic\n  );\nend entity sub;\n").unwrap();
    std::fs::write(&top, "library ieee;\nuse ieee.std_logic_1164.all;\nentity top is\n  port (\n    a : in std_logic\n  );\nend entity top;\narchitecture rtl of top is\nbegin\n  u : entity work.sub\n    port map (\n      x => a\n    );\nend architecture rtl;\n").unwrap();
    let mut app = App::new(Some(sub.display().to_string()));
    let _ = diags(&mut app);
    typ(&mut app, &format!(":e {}\n", top.display()));
    let d = diags(&mut app);
    assert!(d.is_empty(), "work.sub comes from the other buffer: {d:?}");
}

#[test]
fn explorer_opens_files() {
    let d = tmpdir("explorer");
    std::fs::create_dir_all(d.join("rtl")).unwrap();
    std::fs::write(d.join("rtl").join("core.vhd"), "entity core is\nend entity core;\n").unwrap();
    let mut app = App::new(None);
    app.explorer.root = d.clone();
    typ(&mut app, " e");
    assert!(app.explorer.visible && app.explorer.focused);
    assert_eq!(app.explorer.entries.len(), 1, "rtl/");
    typ(&mut app, "l"); // expand rtl
    typ(&mut app, "j\n"); // core.vhd
    assert!(!app.explorer.focused);
    assert!(app.compiled.text.contains("entity core is"), "{}", app.compiled.text);
    assert_eq!(app.buffer_ids().len(), 2);
    let screen = render(&mut app);
    assert!(screen.contains("core.vhd ●"), "{screen}");
    // ␣e again: focus the explorer, ␣e once more: close it
    typ(&mut app, " e");
    assert!(app.explorer.focused);
    typ(&mut app, " e");
    assert!(!app.explorer.visible);
}

#[test]
fn explorer_file_operations() {
    let d = tmpdir("fileops");
    let mut app = App::new(None);
    app.explorer.root = d.clone();
    typ(&mut app, " e");
    // a: new file (and folders on the way)
    typ(&mut app, "artl/core.vhd\n");
    assert!(d.join("rtl/core.vhd").is_file(), "{:?}", app.msg);
    assert_eq!(app.explorer.entries[app.explorer.sel].name, "core.vhd");
    // A: new folder
    typ(&mut app, "Asim\n");
    assert!(d.join("rtl/sim").is_dir());
    // open core.vhd, then rename it: the buffer follows
    let i = app.explorer.entries.iter().position(|e| e.name == "core.vhd").unwrap();
    app.explorer.sel = i;
    typ(&mut app, "\n");
    assert!(app.file.as_ref().unwrap().ends_with("rtl/core.vhd"));
    typ(&mut app, " e");
    typ(&mut app, "r");
    for _ in 0.."core.vhd".len() {
        app.on_key(KeyEvent::from(KeyCode::Backspace));
    }
    typ(&mut app, "engine.vhd\n");
    assert!(d.join("rtl/engine.vhd").is_file() && !d.join("rtl/core.vhd").exists());
    assert!(app.file.as_ref().unwrap().ends_with("rtl/engine.vhd"), "buffer follows the rename: {:?}", app.file);
    // m: move into another folder (typing a folder moves it inside)
    for _ in 0.."rtl/engine.vhd".len() {
        typ(&mut app, "");
    }
    typ(&mut app, "m");
    let len = app.explorer.prompt.as_ref().unwrap().text.len();
    for _ in 0..len {
        app.on_key(KeyEvent::from(KeyCode::Backspace));
    }
    typ(&mut app, "rtl/sim\n");
    assert!(d.join("rtl/sim/engine.vhd").is_file(), "{:?}", app.msg);
    assert!(app.file.as_ref().unwrap().ends_with("rtl/sim/engine.vhd"));
    // c: copy; refusing to overwrite
    typ(&mut app, "c");
    let len = app.explorer.prompt.as_ref().unwrap().text.len();
    for _ in 0..len {
        app.on_key(KeyEvent::from(KeyCode::Backspace));
    }
    typ(&mut app, "engine_copy.vhd\n");
    assert!(d.join("engine_copy.vhd").is_file());
    typ(&mut app, "c");
    let len = app.explorer.prompt.as_ref().unwrap().text.len();
    for _ in 0..len {
        app.on_key(KeyEvent::from(KeyCode::Backspace));
    }
    typ(&mut app, "engine_copy.vhd\n");
    assert!(app.msg.as_ref().map(|m| m.1 && m.0.contains("already exists")).unwrap_or(false), "{:?}", app.msg);
    // d + n: kept; d + y: deleted, the open buffer stays (modified)
    let i = app.explorer.entries.iter().position(|e| e.name == "engine.vhd").unwrap();
    app.explorer.sel = i;
    typ(&mut app, "dn");
    assert!(d.join("rtl/sim/engine.vhd").exists());
    typ(&mut app, "dy");
    assert!(!d.join("rtl/sim/engine.vhd").exists());
    assert!(app.dirty, "the buffer of a deleted file is kept as modified");
    // folders delete recursively
    let i = app.explorer.entries.iter().position(|e| e.name == "rtl").unwrap();
    app.explorer.sel = i;
    typ(&mut app, "dy");
    assert!(!d.join("rtl").exists());
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn vsg_fixable_hidden_while_fix_on_write() {
    let mut app = fresh();
    app.vsg_lint = true;
    app.vsg_items = vec![(0, "process_024".into(), "Add 1 space(s)".into(), true), (1, "constant_015".into(), "not fixable".into(), false)];
    app.vsg_fix = true;
    app.show_vsg();
    let vsg = |app: &App| app.diags.iter().filter(|d| d.msg.starts_with("vsg ")).map(|d| d.msg.clone()).collect::<Vec<_>>();
    assert_eq!(vsg(&app), vec!["vsg constant_015: not fixable"]);
    assert!(app.vsg_status.contains("1 fixed at :w"), "{}", app.vsg_status);
    // ␣cf off: everything again
    app.toggle_vsg_fix();
    assert_eq!(vsg(&app).len(), 2);
}

#[test]
fn autosave_after_a_pause() {
    let root = fixture("autosave");
    let f = root.join("constraints/top.lpf");
    let mut app = App::new(Some(f.display().to_string()));
    typ(&mut app, "Go\x1b");
    typ(&mut app, "cBLOCK RESETPATHS;\x1b");
    assert!(app.dirty);
    std::thread::sleep(std::time::Duration::from_millis(950));
    app.poll_background();
    assert!(!app.dirty);
    assert!(std::fs::read_to_string(&f).unwrap().contains("BLOCK RESETPATHS ;"));
}

#[test]
fn autosave_vhdl_after_typing_and_undo() {
    let root = fixture("autosave_vhd");
    let f = root.join("src/top.vhd");
    let mut app = App::new(Some(f.display().to_string()));
    let r = app.rows.iter().position(|r| matches!(&app.doc.node(&r.path).kind, crate::doc::NodeKind::Block(b) if b.tpl == "signal")).unwrap();
    app.cur.row = r;
    app.cur.field = 0;
    typ(&mut app, "A_x\x1b");
    assert!(app.dirty);
    std::thread::sleep(std::time::Duration::from_millis(950));
    app.poll_background();
    assert!(!app.dirty, "{:?}", app.msg);
    assert!(std::fs::read_to_string(&f).unwrap().contains("_x"));
    // an undo is saved too
    typ(&mut app, "u");
    std::thread::sleep(std::time::Duration::from_millis(950));
    app.poll_background();
    assert!(!app.dirty, "{:?}", app.msg);
    assert!(!std::fs::read_to_string(&f).unwrap().contains("_x"));
}

#[test]
fn explorer_z_keeps_the_open_files_folders() {
    let root = fixture("explz");
    let top = root.join("src/top.vhd");
    let mut app = App::new(Some(top.display().to_string()));
    app.explorer.root = root.clone();
    typ(&mut app, " e");
    // open every folder, then z
    let dirs: Vec<std::path::PathBuf> = app.explorer.entries.iter().filter(|e| e.dir).map(|e| e.path.clone()).collect();
    for d in dirs {
        app.explorer.open.insert(d);
    }
    app.explorer.rebuild();
    let all = app.explorer.entries.len();
    key(&mut app, KeyCode::Char('z'));
    assert!(app.explorer.entries.len() < all);
    assert!(app.explorer.entries.iter().any(|e| e.path.ends_with("top.vhd")), "the open file is still shown");
    assert!(!app.explorer.entries.iter().any(|e| e.path.ends_with("blinky.vhd")), "other folders closed");
    // the keys, on two lines when narrow
    let s = screen(&mut app, 70, 30);
    assert!(s.contains("z open files only"), "{s}");
}

#[test]
fn a_file_changed_on_disk_is_reloaded_or_never_written_over() {
    let root = fixture("disk");
    let f = root.join("constraints/top.lpf");
    let mut app = App::new(Some(f.display().to_string()));
    let before = std::fs::read_to_string(&f).unwrap();
    // unmodified here: changed on disk, reloaded
    std::fs::write(&f, format!("{before}# from another program\n")).unwrap();
    app.disk.checked = None;
    assert!(app.poll_disk());
    assert!(app.compiled.text.contains("# from another program"), "{}", app.compiled.text);
    // modified here and on disk: a conflict, :w refuses, autosave waits
    cmd(&mut app, "%s/from another/edited in/");
    assert!(app.dirty);
    std::fs::write(&f, format!("{before}# changed again outside, longer\n")).unwrap();
    app.disk.checked = None;
    assert!(app.poll_disk());
    assert!(app.msg.as_ref().is_some_and(|m| m.0.contains("changed on disk")), "{:?}", app.msg);
    cmd(&mut app, "w");
    assert!(std::fs::read_to_string(&f).unwrap().contains("changed again outside"), "not written over");
    assert!(app.dirty);
    // :w! writes ours over it
    cmd(&mut app, "w!");
    let now = std::fs::read_to_string(&f).unwrap();
    assert!(now.contains("edited in") && !now.contains("changed again outside"), "{now}");
    assert!(!app.dirty);
    // nothing changed since: no conflict left
    app.disk.checked = None;
    assert!(!app.poll_disk());
}

/// What a comment says stays as it is: how it is indented (lists, drawings),
/// `--!` (Doxygen), lines of dashes.
#[test]
fn comments_are_kept_as_they_are() {
    let src = "--------\n--! @brief x\n-- !x\n-- ----\n--\n-- a list\n--   - one\n--     more\nlibrary a;  --!< docs\nlibrary bc; -- plain\n";
    let doc = crate::doc::Doc { root: crate::import::import(src), ..Default::default() };
    let text = crate::compile::compile(&doc).text;
    assert_eq!(text.replace("a;   --", "a;  --").replace("bc;  --", "bc; --"), src);
    let src = "#   a list\n#     - x\n# ----\n";
    let doc = crate::doc::Doc { root: crate::constraints::import(src, crate::lang::Lang::Lpf), lang: crate::lang::Lang::Lpf, ..Default::default() };
    assert_eq!(crate::compile::compile(&doc).text, src);
}

/// Leaving a comment with the cursor does not take its indentation away.
#[test]
fn a_comment_keeps_its_indentation_when_edited() {
    let mut app = fresh();
    typ(&mut app, "-- a list:\n--   - one\n-- - two");
    key(&mut app, KeyCode::Esc);
    assert!(app.compiled.text.starts_with("-- a list:\n--   - one\n-- - two"), "{}", app.compiled.text);
    app.doc.root = crate::import::import("--   - one\nlibrary a;\n");
    app.force_refresh();
    app.cur = Default::default();
    typ(&mut app, "A x");
    key(&mut app, KeyCode::Esc);
    typ(&mut app, "j");
    assert!(app.compiled.text.starts_with("--   - one x\n"), "{}", app.compiled.text);
}
