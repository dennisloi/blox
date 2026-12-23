//! The same keys do the same thing in every view and pane, and odd input
//! (an accent, an empty element, a tiny terminal) is taken as it is.

use super::*;
use crate::app::views::ViewId;

fn ctrl(app: &mut App, c: char) {
    app.on_key(KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL));
}

fn open(root: &Path, rel: &str) -> App {
    App::new(Some(root.join(rel).display().to_string()))
}

#[test]
fn question_mark_lists_the_keys_of_every_view_and_pane() {
    let root = fixture("keys-everywhere");
    std::process::Command::new("git").args(["init", "-q"]).current_dir(&root).status().unwrap();
    for (command, name) in [("doc", "docs"), ("sources", "sources"), ("board setup", "board"), ("diagram", "diagram"), ("git", "git")] {
        let mut app = open(&root, "src/top.vhd");
        cmd(&mut app, command);
        assert!(app.top_view().is_some(), "{command}: {:?}", app.msg);
        screen(&mut app, 140, 40);
        typ(&mut app, "?");
        let (of, keys) = app.keys_popup.clone().unwrap_or_else(|| panic!("no key list in {command}"));
        assert_eq!(of, name);
        assert!(keys.contains("q "), "how to leave {name}: {keys}");
        let s = screen(&mut app, 140, 40);
        assert!(s.contains(&format!("{name}: keys")), "{s}");
        // any key closes the list, q then the view
        typ(&mut app, "x");
        assert!(app.keys_popup.is_none() && app.top_view().is_some());
        typ(&mut app, "q");
        assert!(app.top_view().is_none(), "q closes {name}");
    }
    let mut app = open(&root, "src/top.vhd");
    app.explorer.visible = true;
    app.explorer.focused = true;
    screen(&mut app, 140, 40);
    typ(&mut app, "?");
    assert_eq!(app.keys_popup.as_ref().map(|k| k.0.as_str()), Some("explorer"));
}

#[test]
fn every_view_has_its_page_in_the_docs() {
    let root = fixture("pages");
    let mut app = open(&root, "src/top.vhd");
    for v in ViewId::all() {
        assert!(crate::docs::index_of(app.view_page(v)).is_some(), "{v:?}: {}", app.view_page(v));
    }
    // F1 in the panes too: a page, never the first one for want of one
    app.explorer.focused = true;
    key(&mut app, KeyCode::F(1));
    assert_eq!(app.doc_view.as_ref().unwrap().path(), "getting-started/basics.md");
    app.close_view(ViewId::Doc);
    app.explorer.focused = false;
    key(&mut app, KeyCode::F(1));
    assert_eq!(app.doc_view.as_ref().unwrap().path(), "editing/normal-mode.md");
    // past the end and on: no overflow, and back from there
    typ(&mut app, "G");
    ctrl(&mut app, 'd');
    typ(&mut app, "jk");
    screen(&mut app, 100, 30);
}

#[test]
fn counts_and_pages_move_in_the_editor() {
    let d = tmpdir("pages-move");
    let f = d.join("long.txt");
    std::fs::write(&f, (1..=200).map(|i| format!("line {i}\n")).collect::<String>()).unwrap();
    let mut app = App::new(Some(f.display().to_string()));
    screen(&mut app, 100, 30);
    typ(&mut app, "12G");
    assert_eq!(app.cur.row, 11);
    typ(&mut app, "5gg");
    assert_eq!(app.cur.row, 4);
    typ(&mut app, "G");
    assert_eq!(app.cur.row, app.rows.len() - 1);
    typ(&mut app, "gg");
    ctrl(&mut app, 'f');
    let page = app.cur.row;
    assert!(page > 10, "a page: {page}");
    ctrl(&mut app, 'b');
    assert_eq!(app.cur.row, 0);
    ctrl(&mut app, 'd');
    assert_eq!(app.cur.row, page / 2);
    ctrl(&mut app, 'u');
    key(&mut app, KeyCode::PageDown);
    assert_eq!(app.cur.row, page);
    // the same with a selection
    typ(&mut app, "V");
    key(&mut app, KeyCode::PageUp);
    assert_eq!(app.visual_range(), Some((0, page)));
}

#[test]
fn an_empty_element_or_a_stray_parenthesis_does_not_hang_the_import() {
    let text = "entity e is\n  port (\n    a : in std_logic;;\n    b : in std_logic\n  );\nend entity e;\n";
    let out = crate::compile::compile(&crate::doc::Doc { root: crate::import::import(text), ..Default::default() }).text;
    assert!(out.contains("a : in    std_logic;\n") && out.contains("b : in    std_logic\n"), "{out}");
    for (ctx, t) in [(crate::template::Ctx::Port, "a : in std_logic);"), (crate::template::Ctx::Assoc, "a => b,, c => d)"), (crate::template::Ctx::Generic, ")")] {
        let n = crate::import::import_in(ctx, t);
        assert!(!n.is_empty(), "{t}");
    }
}

#[test]
fn accents_are_drawn_and_edited_in_every_language() {
    let d = tmpdir("accents");
    for (name, text) in [("a.lpf", "LOCATE COMP \"é\" SITE é日 ;\nFREQUENCY é 10 MHz ;\n"), ("a.ldc", "create_clock -name é [get_ports é]\n"), ("a.txt", "é日本\n"), ("a.vhd", "é : <= 日 ;\n")] {
        let f = d.join(name);
        std::fs::write(&f, text).unwrap();
        let mut app = App::new(Some(f.display().to_string()));
        assert!(screen(&mut app, 100, 20).contains('é'), "{name}");
        // ^w after a character of several bytes
        typ(&mut app, "A é·");
        ctrl(&mut app, 'w');
        ctrl(&mut app, 'w');
        screen(&mut app, 100, 20);
    }
}

#[test]
fn a_terminal_of_any_size_can_be_drawn() {
    let root = fixture("sizes");
    for command in ["", "doc", "sources", "board setup", "diagram", "tasks", "explorer"] {
        let mut app = open(&root, "src/top.vhd");
        cmd(&mut app, command);
        for (w, h) in [(1, 1), (10, 3), (29, 7), (30, 8), (31, 9), (45, 11), (60, 15), (250, 9), (30, 60)] {
            let s = screen(&mut app, w, h);
            assert_eq!(s.contains("too small"), w == 29, "{command} {w}x{h}: {s}");
        }
    }
    // suggestions near the bottom of a low window
    let mut app = open(&root, "src/top.vhd");
    typ(&mut app, "Go");
    ctrl(&mut app, 'n');
    for h in 8..16 {
        screen(&mut app, 60, h);
    }
}

#[test]
fn a_module_put_in_a_plain_text_file_is_its_lines() {
    let d = tmpdir("plain-module");
    let f = d.join("a.vhd");
    std::fs::write(&f, "-- one\n-- two\n").unwrap();
    let mut app = App::new(Some(f.display().to_string()));
    cmd(&mut app, "text");
    assert!(app.doc.plain);
    cmd(&mut app, "module m");
    typ(&mut app, "\x1b");
    assert!(app.doc.plain && app.compiled.text.contains("entity m is"), "{}", app.compiled.text);
    assert_eq!(app.rows.len(), app.doc.root.len(), "a row for each line");
    typ(&mut app, "GoX\x1bkJ");
    assert_eq!(app.rows.len(), app.doc.root.len());
}

#[test]
fn an_expanded_list_can_have_comments() {
    let d = tmpdir("expand-comments");
    let f = d.join("rom.vhd");
    std::fs::write(&f, "architecture rtl of rom is\n  constant ROM : t_rom := (x\"00\", x\"01\", x\"02\", x\"03\");\nbegin\nend architecture rtl;\n").unwrap();
    let mut app = App::new(Some(f.display().to_string()));
    let row = app.rows.iter().position(|r| app.field_text_at(r, 0) == Some("ROM")).unwrap();
    app.cur.row = row;
    app.cur.field = 2;
    cmd(&mut app, "expand");
    assert!(app.compiled.text.contains("4 elements"), "{:?} {}", app.msg, app.compiled.text);
    // a comment behind an element is no part of the value
    typ(&mut app, "ggjA, -- the first \"--\"\x1b");
    cmd(&mut app, "wq");
    let text = app.compiled.text.clone();
    assert!(text.contains("x\"00\", x\"01\", x\"02\", x\"03\"") && !text.contains("the first"), "{text}");
}

#[test]
fn vhdl_ls_toml_keeps_its_comments_and_is_not_replaced_when_broken() {
    let root = fixture("ls-comments");
    let f = root.join("vhdl_ls.toml");
    let text = "# our settings\nvhdl_standard = \"2008\" # for the board\n\n[libraries.src]\n# the top only\nfiles = [\"src/*.vhd\"]\n\n[libraries.vendor]\nfiles = [\"libs/x/*.vhd\"]\nis_third_party = true\n\n[lint]\nunused = false\n";
    std::fs::write(&f, text).unwrap();
    let mut app = open(&root, "src/top.vhd");
    cmd(&mut app, "sources");
    // what the top needs, written
    typ(&mut app, "aw");
    let now = std::fs::read_to_string(&f).unwrap();
    for keep in ["# our settings", "# for the board", "[libraries.vendor]", "is_third_party = true", "unused = false", "  \"modules/blinky/hdl/*.vhd\",\n"] {
        assert!(now.contains(keep), "{keep}: {now}");
    }
    typ(&mut app, "q");
    // not TOML: said, and left alone
    std::fs::write(&f, "[libraries.src\nfiles = \n").unwrap();
    cmd(&mut app, "sources");
    typ(&mut app, "w");
    assert!(app.msg.as_ref().is_some_and(|m| m.1), "{:?}", app.msg);
    assert_eq!(std::fs::read_to_string(&f).unwrap(), "[libraries.src\nfiles = \n");
}

#[test]
fn a_build_does_not_start_on_a_file_that_was_not_saved() {
    let root = fixture("build-unsaved");
    let f = root.join("src/top.vhd");
    // saved: they start
    for c in ["build", "test"] {
        let mut app = open(&root, "src/top.vhd");
        cmd(&mut app, c);
        assert_eq!(app.tasks.list.len(), 1, "{c}: {:?}", app.msg);
    }
    let mut app = open(&root, "src/top.vhd");
    typ(&mut app, "ggO-- edited\x1b");
    // changed by someone else in the meantime
    std::thread::sleep(Duration::from_millis(20));
    std::fs::write(&f, format!("{TOP}-- from outside\n")).unwrap();
    app.poll_disk();
    for c in ["build", "test"] {
        cmd(&mut app, c);
        assert!(app.tasks.list.is_empty(), "{c} started");
    }
    assert!(app.msg.as_ref().is_some_and(|m| m.1), "{:?}", app.msg);
    assert!(std::fs::read_to_string(&f).unwrap().contains("from outside"));
}

#[test]
fn a_waveform_tells_scopes_apart_and_shows_every_name_of_a_net() {
    let d = tmpdir("vcd-scopes");
    let f = d.join("a.vcd");
    std::fs::write(&f, "$timescale 1ns $end\n$scope module tb $end\n$var wire 1 ! clk $end\n$scope module dut $end\n$var wire 1 ! clk_i $end\n$var wire 1 # clk $end\n$upscope $end\n$upscope $end\n$enddefinitions $end\n#0\n0!\n1#\n#1\n1!\n0#\n").unwrap();
    let w = crate::wave::read_vcd(&f).unwrap();
    let names: Vec<&str> = w.signals.iter().map(|s| s.0.as_str()).collect();
    assert_eq!(names, ["tb/clk", "tb/dut/clk_i", "tb/dut/clk"]);
    let v: Vec<Vec<u128>> = (0..w.samples.len()).map(|k| w.row(k)).collect();
    assert_eq!(v, [[0, 0, 1], [1, 1, 0]]);
    // a file that goes back in time is not a capture
    std::fs::write(&f, "$var wire 1 ! a $end\n$enddefinitions $end\n#5\n1!\n#2\n0!\n").unwrap();
    assert!(crate::wave::read_vcd(&f).unwrap_err().contains("back"));
}

#[test]
fn the_search_reads_latin_1_and_does_not_follow_a_link_in_circles() {
    let d = tmpdir("grep-loop");
    std::fs::write(d.join("a.txt"), b"caf\xe9 needle\n").unwrap();
    std::fs::create_dir_all(d.join("x/y")).unwrap();
    std::os::unix::fs::symlink(&d, d.join("x/up")).unwrap();
    std::os::unix::fs::symlink(&d, d.join("x/y/up")).unwrap();
    let hits = crate::app::grep::search(&d, "café");
    assert_eq!(hits.len(), 1, "{hits:?}");
    assert_eq!(crate::app::grep::text_files(&d).len(), 1);
    assert_eq!(crate::app::newsig::tidy_range("std_logic_vector(9999999999*9999999999 downto 0)"), "std_logic_vector(9999999999*9999999999 downto 0)");
}

#[test]
fn rows_added_while_several_are_edited_do_not_move_the_others() {
    let mut app = fresh();
    typ(&mut app, "\x1b:module m\n");
    typ(&mut app, "a : in std_logic;\nb : in std_logic;\nc : in std_logic);\x1b");
    let first = app.rows.iter().position(|r| app.field_text_at(r, 0) == Some("a")).unwrap();
    app.cur.row = first;
    app.cur.field = 0;
    typ(&mut app, "VjA");
    assert!(app.multi.is_some());
    typ(&mut app, "_i;x\x1b");
    screen(&mut app, 100, 30);
    typ(&mut app, "\x1bu");
    screen(&mut app, 100, 30);
}

#[test]
fn settings_that_cannot_be_read_are_not_written_over() {
    let root = fixture("broken-settings");
    std::fs::create_dir_all(root.join(".blox")).unwrap();
    let broken = "jtag_in_use = tru\n# my interfaces\n[[jtag]]\nname = \"lab\"\n";
    let board = crate::boardcfg::path(&root);
    std::fs::write(&board, broken).unwrap();
    let (cfg, bad) = crate::boardcfg::load(&root);
    assert!(bad.is_some());
    assert!(crate::boardcfg::save(&root, &cfg).is_err());
    assert_eq!(std::fs::read_to_string(&board).unwrap(), broken);
    // none yet: made
    std::fs::remove_file(&board).unwrap();
    crate::boardcfg::save(&root, &cfg).unwrap();
    assert!(board.is_file());
}

#[test]
fn tab_indents_in_plain_text() {
    let root = fixture("plain-tab");
    let f = root.join("notes.vhd");
    std::fs::write(&f, "ab\ncd\n").unwrap();
    let mut app = App::new(Some(f.display().to_string()));
    cmd(&mut app, "text");
    app.cur.row = 0;
    app.cur.ch = 1;
    typ(&mut app, "i");
    key(&mut app, KeyCode::Tab);
    assert_eq!(app.compiled.lines, ["a b", "cd"], "to the next even column");
    key(&mut app, KeyCode::Tab);
    assert_eq!((app.compiled.lines[0].as_str(), app.cur.row, app.cur.ch), ("a   b", 0, 4));
    key(&mut app, KeyCode::Home);
    key(&mut app, KeyCode::Tab);
    assert!(app.compiled.lines[0].starts_with("  a") || app.cur.ch > 0);
    let before = app.compiled.lines[0].clone();
    key(&mut app, KeyCode::BackTab);
    key(&mut app, KeyCode::BackTab);
    assert_eq!(app.compiled.lines[0], before.trim_start(), "no further than the indent");
    typ(&mut app, "\x1b");
    typ(&mut app, "u");
    assert_eq!(app.compiled.lines, ["ab", "cd"], "one insert, one step");
}

#[test]
fn a_file_deleted_while_open_is_said_once_and_only_w_writes_it() {
    let root = fixture("deleted-open");
    let f = root.join("gone.vhd");
    std::fs::write(&f, "entity gone is\nend entity;\n").unwrap();
    let mut app = App::new(Some(f.display().to_string()));
    app.poll_disk();
    std::fs::remove_file(&f).unwrap();
    app.msg = None;
    app.disk.checked = None;
    assert!(app.poll_disk());
    assert!(app.msg.as_ref().is_some_and(|m| m.0.contains("was deleted on disk")), "{:?}", app.msg);
    app.msg = None;
    app.disk.checked = None;
    assert!(!app.poll_disk());
    assert!(app.msg.is_none(), "once");
    cmd(&mut app, "w");
    assert!(f.is_file());
}

#[test]
fn the_docs_are_right_about_e_bang_and_counts() {
    let root = fixture("docs-facts");
    let f = root.join("facts.vhd");
    std::fs::write(&f, "-- a\n-- b\n-- c\n-- d\n-- e\n").unwrap();
    let mut app = App::new(Some(f.display().to_string()));
    typ(&mut app, "3gg");
    assert_eq!(app.cur.row, 2);
    typ(&mut app, "4G");
    assert_eq!(app.cur.row, 3);
    typ(&mut app, "dd");
    assert!(app.dirty);
    cmd(&mut app, "e!");
    assert!(!app.dirty);
    let disk = app.compiled.lines.clone();
    assert_eq!(disk.len(), 5);
    typ(&mut app, "u");
    assert_eq!(app.compiled.lines, disk, "nothing before it to go back to");
}

/// Completion looks at the text of the file, it does not add a second one.
#[test]
fn completion_does_not_declare_the_file_twice() {
    let root = fixture("complete-once");
    let f = root.join("once.vhd");
    std::fs::write(&f, "library ieee;\nuse ieee.std_logic_1164.all;\n\nentity once is\n    port (\n        a : in  std_logic;\n        q : out std_logic\n    );\nend entity;\n\narchitecture rtl of once is\nbegin\n    q <= a;\nend architecture;\n").unwrap();
    let mut app = App::new(Some(f.display().to_string()));
    assert_eq!(diags(&mut app), Vec::<String>::new());
    let row = find_row(&app, &|b| b.tpl == "assign");
    app.cur = crate::app::Cursor { row, field: 1, ch: 0 };
    typ(&mut app, "i");
    app.on_key(KeyEvent::new(KeyCode::Char(' '), KeyModifiers::CONTROL));
    typ(&mut app, "\x1b");
    typ(&mut app, "o");
    typ(&mut app, "\x1b");
    assert_eq!(diags(&mut app), Vec::<String>::new());
}

#[test]
fn a_crashed_analysis_is_started_again_once() {
    let mut app = fresh();
    diags(&mut app);
    app.crash_analyzer();
    app.poll_background();
    assert!(app.msg.as_ref().is_some_and(|m| m.0.contains("started again")), "{:?}", app.msg);
    diags(&mut app);
    // at once again: off, said once, and `:lsp` brings it back
    app.crash_analyzer();
    app.poll_background();
    assert!(app.msg.as_ref().is_some_and(|m| m.0.contains(":lsp")), "{:?}", app.msg);
    app.msg = None;
    app.poll_background();
    assert!(app.msg.is_none());
    typ(&mut app, "\x1b");
    cmd(&mut app, "lsp");
    diags(&mut app);
}

/// `j` `k`, `^j` `^k` and the arrows are the same in every list.
#[test]
fn control_j_and_k_move_in_every_list() {
    let root = fixture("control-jk");
    // (two problems to list)
    std::fs::write(root.join("vhdl_ls.toml"), "[libraries.src]\nfiles = [\"src/*.vhd\", \"gone/*.vhd\", \"lost/*.vhd\"]\n").unwrap();
    set_board(&root, "[[jtag]]\nname = \"one\"\ncable = \"ft2232\"\n\n[[jtag]]\nname = \"two\"\ncable = \"ft2232\"\n");
    std::process::Command::new("git").args(["init", "-q"]).current_dir(&root).status().unwrap();
    const N: KeyModifiers = KeyModifiers::NONE;
    const C: KeyModifiers = KeyModifiers::CONTROL;
    // each list: how to get to it
    for (command, then) in [("doc", ""), ("sources", ""), ("board setup", ""), ("git", ""), ("find", ""), ("problems", ""), ("explorer", "")] {
        let mut app = open(&root, "src/top.vhd");
        if command == "explorer" {
            app.explorer.visible = true;
            app.explorer.focused = true;
        } else {
            cmd(&mut app, command);
        }
        screen(&mut app, 140, 40);
        typ(&mut app, then);
        let mut go = |c: KeyCode, m: KeyModifiers| {
            app.on_key(KeyEvent::new(c, m));
            screen(&mut app, 140, 40);
            let at = (
                app.picker.as_ref().map(|p| p.sel),
                app.sources.as_ref().map(|v| v.sel),
                app.board_view.as_ref().map(|v| v.sel),
                app.doc_view.as_ref().map(|v| v.scroll),
                app.git.as_ref().map(|v| v.sel()),
                app.explorer.sel,
            );
            format!("{at:?}")
        };
        let two = go(KeyCode::Down, N);
        let one = go(KeyCode::Up, N);
        assert_ne!(one, two, "{command}{then:?}: a list of more than one row");
        // (in a picker the letters are the filter's)
        for m in if matches!(command, "find" | "problems") { vec![C] } else { vec![C, N] } {
            assert_eq!(go(KeyCode::Char('j'), m), two, "j {m:?} in {command}{then:?}");
            assert_eq!(go(KeyCode::Char('k'), m), one, "k {m:?} in {command}{then:?}");
        }
    }
    // the explorer with the log under it: ^j is for the log (none has run
    // here), the row stays
    let mut app = open(&root, "src/top.vhd");
    app.explorer.visible = true;
    app.explorer.focused = true;
    app.log.visible = true;
    let row = app.explorer.sel;
    ctrl(&mut app, 'j');
    assert!(app.msg.as_ref().is_some_and(|m| m.0.contains("no task has run")), "{:?}", app.msg);
    assert_eq!(app.explorer.sel, row);
    std::fs::remove_dir_all(&root).ok();
}
