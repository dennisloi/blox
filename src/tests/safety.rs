//! What must not happen: a document changed behind the user's back, a file
//! written over or lost, a panic, a hang.

use super::*;
use ratatui::crossterm::event::{MouseButton, MouseEvent, MouseEventKind};

fn ctrl(app: &mut App, c: char) {
    app.on_key(KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL));
}

fn mouse(app: &mut App, kind: MouseEventKind, x: u16, y: u16) {
    app.on_mouse(MouseEvent { kind, column: x, row: y, modifiers: KeyModifiers::NONE });
}

/// Two small files in a folder of their own, the first one open.
fn two_files(name: &str) -> (PathBuf, PathBuf, App) {
    let d = tmpdir(name);
    let (a, b) = (d.join("a.vhd"), d.join("b.vhd"));
    std::fs::write(&a, "library ieee;\nuse ieee.std_logic_1164.all;\n\nentity a is\nend entity a;\n").unwrap();
    std::fs::write(&b, "entity b is\nend entity b;\n").unwrap();
    let app = App::new(Some(a.display().to_string()));
    (a, b, app)
}

/// An edit of the open document: a new comment at its top.
fn edit(app: &mut App) {
    typ(app, "ggO-- edited\x1b");
    assert!(app.dirty && app.compiled.text.contains("edited"), "{}", app.compiled.text);
}

/// Each full screen view of a project, opened.
const VIEWS: &[(&str, &str)] = &[("doc", "doc"), ("sources", "sources"), ("board", "board setup"), ("diagram", "diagram")];

#[test]
fn keys_pastes_and_clicks_in_a_view_leave_the_document_alone() {
    let root = fixture("view-doc-alone");
    for (view, command) in VIEWS {
        let mut app = App::new(Some(root.join("src/top.vhd").display().to_string()));
        screen(&mut app, 120, 40);
        edit(&mut app);
        let text = app.compiled.text.clone();
        cmd(&mut app, command);
        screen(&mut app, 120, 40);
        app.on_paste("signal x : bit;\nsignal y : bit;\n");
        assert_eq!(app.compiled.text, text, "{view}: a paste");
        ctrl(&mut app, 'z');
        assert_eq!(app.compiled.text, text, "{view}: Ctrl-z");
        let cur = app.cur;
        mouse(&mut app, MouseEventKind::Down(MouseButton::Left), 60, 12);
        mouse(&mut app, MouseEventKind::Up(MouseButton::Left), 60, 12);
        for _ in 0..4 {
            mouse(&mut app, MouseEventKind::ScrollDown, 60, 12);
        }
        assert_eq!(app.cur, cur, "{view}: the mouse");
    }
}

#[test]
fn a_paste_goes_into_the_line_being_typed() {
    let (a, _, mut app) = two_files("paste-line");
    let text = app.compiled.text.clone();
    cmd(&mut app, "ls");
    app.on_paste("b.vhd\n");
    assert_eq!(app.picker.as_ref().unwrap().filter.to_string(), "b.vhd");
    key(&mut app, KeyCode::Esc);
    typ(&mut app, "/");
    app.on_paste("entity");
    assert_eq!(app.search.to_string(), "entity");
    key(&mut app, KeyCode::Esc);
    app.explorer.root = a.parent().unwrap().to_path_buf();
    typ(&mut app, " e");
    typ(&mut app, "a");
    app.on_paste("sub/new.vhd");
    key(&mut app, KeyCode::Enter);
    assert!(a.parent().unwrap().join("sub/new.vhd").is_file());
    assert_eq!(app.compiled.text, text);
}

#[test]
fn keys_the_explorer_does_not_know_do_not_edit() {
    let (a, _, mut app) = two_files("explorer-keys");
    app.explorer.root = a.parent().unwrap().to_path_buf();
    typ(&mut app, " e");
    assert!(app.explorer.focused);
    let (text, cur) = (app.compiled.text.clone(), app.cur);
    for c in ['x', 's', 'S', 'p', 'P', 'u', 'i', 'o', 'D', 'J', 'K', 'w', 'b', '>', '~'] {
        typ(&mut app, &c.to_string());
        assert_eq!(app.compiled.text, text, "{c}");
        assert_eq!(app.mode, Mode::Normal, "{c}");
        if !app.explorer.focused {
            typ(&mut app, " e");
        }
    }
    ctrl(&mut app, 'd');
    assert_eq!(app.cur, cur);
}

#[test]
fn wq_does_not_quit_over_other_unsaved_buffers() {
    let (a, b, mut app) = two_files("wq");
    app.autosave = false;
    edit(&mut app);
    cmd(&mut app, &format!("e {}", b.display()));
    edit(&mut app);
    cmd(&mut app, "wq");
    assert!(!app.quit, "a.vhd is not saved");
    assert!(std::fs::read_to_string(&b).unwrap().contains("edited"));
    assert!(!std::fs::read_to_string(&a).unwrap().contains("edited"));
    cmd(&mut app, "wqa");
    assert!(app.quit);
    assert!(std::fs::read_to_string(&a).unwrap().contains("edited"));
}

#[test]
fn wq_in_a_split_closes_the_window() {
    let (a, b, mut app) = two_files("wq-split");
    cmd(&mut app, &format!("vs {}", b.display()));
    edit(&mut app);
    cmd(&mut app, "wq");
    assert!(!app.quit);
    assert_eq!(app.window_ids().len(), 1);
    assert_eq!(app.file.as_ref().map(|f| f.file_name().unwrap().to_owned()), a.file_name().map(|n| n.to_owned()));
    cmd(&mut app, "wq");
    assert!(app.quit);
}

#[test]
fn the_demo_opens_in_a_buffer_of_its_own() {
    let (a, _, mut app) = two_files("demo-buf");
    let before = std::fs::read_to_string(&a).unwrap();
    cmd(&mut app, "demo");
    assert!(app.compiled.text.contains("entity counter"));
    assert!(app.file.is_none(), "the demo is not the open file");
    app.autosave_now();
    assert_eq!(std::fs::read_to_string(&a).unwrap(), before);
}

#[test]
fn a_file_that_cannot_be_read_is_not_a_new_one() {
    let (a, _, mut app) = two_files("unreadable");
    let dir = a.parent().unwrap().join("folder.vhd");
    std::fs::create_dir_all(&dir).unwrap();
    cmd(&mut app, &format!("e {}", dir.display()));
    let (m, err) = app.msg.clone().unwrap();
    assert!(err && !m.contains("[new]"), "{m}");
    assert_eq!(app.file.as_deref(), Some(a.as_path()), "still on the file that was open");
    // one that is not there is
    cmd(&mut app, &format!("e {}", a.parent().unwrap().join("c.vhd").display()));
    assert!(app.msg.clone().unwrap().0.contains("[new]"));
}

#[test]
fn undoing_plain_text_keeps_the_guard_of_a_file_saving_would_change() {
    let (_, _, mut app) = two_files("lossy-undo");
    app.lossy = true;
    app.toggle_plain();
    assert!(app.doc.plain && !app.lossy, "plain text is written as it is");
    typ(&mut app, "u");
    assert!(!app.doc.plain);
    assert!(app.lossy, "back to the blocks: not autosaved");
    ctrl(&mut app, 'r');
    assert!(app.doc.plain && !app.lossy);
}

#[test]
fn bd_with_a_bang_discards_the_changes() {
    let (a, b, mut app) = two_files("bd-bang");
    let before = std::fs::read_to_string(&a).unwrap();
    cmd(&mut app, &format!("e {}", b.display()));
    typ(&mut app, "H");
    edit(&mut app);
    cmd(&mut app, "bd!");
    assert_eq!(std::fs::read_to_string(&a).unwrap(), before);
}

#[test]
fn a_deleted_file_is_not_written_again_by_itself() {
    let (a, b, mut app) = two_files("deleted");
    app.explorer.root = a.parent().unwrap().to_path_buf();
    typ(&mut app, " e");
    typ(&mut app, "dy");
    assert!(!a.exists());
    typ(&mut app, "q");
    cmd(&mut app, &format!("e {}", b.display()));
    typ(&mut app, "H");
    assert!(!a.exists(), "leaving its buffer wrote it");
    cmd(&mut app, "w");
    assert!(a.exists(), ":w does");
}

#[test]
fn a_folder_is_not_copied_or_moved_into_itself() {
    let (a, _, mut app) = two_files("into-itself");
    let d = a.parent().unwrap().to_path_buf();
    std::fs::create_dir_all(d.join("rtl")).unwrap();
    std::fs::write(d.join("rtl/x.vhd"), "").unwrap();
    app.explorer.root = d.clone();
    typ(&mut app, " e");
    app.explorer.rebuild();
    app.explorer.sel = app.explorer.entries.iter().position(|e| e.name == "rtl").unwrap();
    for op in ["c", "m"] {
        typ(&mut app, op);
        typ(&mut app, "/sub\n");
        assert!(app.msg.clone().unwrap().1, "{op}: {:?}", app.msg);
        assert!(d.join("rtl/x.vhd").is_file() && !d.join("rtl/sub").exists(), "{op}");
    }
}

#[test]
fn w_does_not_write_over_another_file_unasked() {
    let (a, b, mut app) = two_files("w-other");
    let before = std::fs::read_to_string(&b).unwrap();
    cmd(&mut app, &format!("w {}", b.display()));
    assert!(app.msg.clone().unwrap().1, "{:?}", app.msg);
    assert_eq!(std::fs::read_to_string(&b).unwrap(), before);
    assert_eq!(app.file.as_deref(), Some(a.as_path()));
    cmd(&mut app, &format!("w! {}", b.display()));
    assert!(std::fs::read_to_string(&b).unwrap().contains("entity a is"));
}

#[test]
fn wa_says_what_it_could_not_write() {
    let (a, b, mut app) = two_files("wa-fails");
    app.autosave = false;
    edit(&mut app);
    cmd(&mut app, &format!("e {}", b.display()));
    // the folder of a parked buffer's file is gone
    let gone = a.parent().unwrap().join("gone/c.vhd");
    app.bufs[0].as_mut().unwrap().file = Some(gone);
    cmd(&mut app, "wa");
    let (m, err) = app.msg.clone().unwrap();
    assert!(err && m.contains("c.vhd"), "{m}");
    assert!(app.any_dirty());
}

#[test]
fn a_reload_from_disk_keeps_plain_text_and_the_selection_in_range() {
    let (a, b, mut app) = two_files("reload-plain");
    let secs = |n: u64| std::time::SystemTime::now() + Duration::from_secs(n);
    let rewrite = |f: &Path, t: &str, n: u64| {
        std::fs::write(f, t).unwrap();
        std::fs::File::options().write(true).open(f).unwrap().set_modified(secs(n)).unwrap();
    };
    cmd(&mut app, "text");
    assert!(app.doc.plain);
    typ(&mut app, "GV");
    rewrite(&a, "-- one line\n", 5);
    app.disk.checked = None;
    app.poll_disk();
    assert!(app.doc.plain, "still plain text");
    assert_eq!(app.compiled.text.trim_end(), "-- one line");
    screen(&mut app, 100, 30);
    typ(&mut app, "y\x1b");
    // parked, plain
    cmd(&mut app, &format!("e {}", b.display()));
    rewrite(&a, "-- another   line\n--  two\n", 9);
    app.disk.checked = None;
    app.poll_disk();
    typ(&mut app, "H");
    assert!(app.doc.plain);
    assert_eq!(app.compiled.text.trim_end(), "-- another   line\n--  two");
    screen(&mut app, 100, 30);
}

#[test]
fn text_objects_in_an_empty_field() {
    let (_, _, mut app) = two_files("empty-objects");
    typ(&mut app, "Gosignal \x1b");
    cmd(&mut app, "text");
    typ(&mut app, "Go\x1b");
    for keys in ["di(", "da(", "ci\"\x1b", "yi'", "vi(\x1b", "diw", "x", "~"] {
        typ(&mut app, keys);
    }
}

#[test]
fn a_huge_count_neither_overflows_nor_hangs() {
    let (_, _, mut app) = two_files("huge-count");
    for keys in ["99999999999999999999999j", "99999999999999999999999k", "99999999999999999999999G", "gg99999999999999999999999yy", "99999999999999999999999dd", "u", "99999999999999999999999x", "u", "99999999999999999999999w"] {
        typ(&mut app, keys);
    }
    assert!(app.cur.row < app.rows.len());
    cmd(&mut app, "text");
    for keys in ["99999999999999999999999dj", "u", "99999999999999999999999J", "u", "99999999999999999999999>>", "u", "99999999999999999999999l"] {
        typ(&mut app, keys);
    }
}

#[test]
fn searching_after_star_matches_while_typing() {
    let (_, _, mut app) = two_files("star-then-search");
    typ(&mut app, "gg\n*\x1bgg/std_log");
    let r = app.cur.row;
    assert!(app.field_text(r, app.cur.field).unwrap_or("").contains("std_logic"), "row {r}");
}

#[test]
fn yanking_lines_of_plain_text_keeps_redo() {
    let (_, _, mut app) = two_files("yank-redo");
    cmd(&mut app, "text");
    typ(&mut app, "ggx");
    let after = app.compiled.text.clone();
    typ(&mut app, "uyj");
    assert_ne!(app.compiled.text, after);
    ctrl(&mut app, 'r');
    assert_eq!(app.compiled.text, after, "redo after a yank");
}

#[test]
fn on_and_off_set_and_nothing_toggles() {
    let (_, _, mut app) = two_files("on-off");
    for (c, get) in [("autosave", (|a: &App| a.autosave) as fn(&App) -> bool), ("output", |a| a.show_output)] {
        for _ in 0..2 {
            cmd(&mut app, &format!("{c} on"));
            assert!(get(&app), "{c} on");
        }
        for _ in 0..2 {
            cmd(&mut app, &format!("{c} off"));
            assert!(!get(&app), "{c} off");
        }
        cmd(&mut app, c);
        assert!(get(&app), "{c} toggles");
        cmd(&mut app, &format!("{c} maybe"));
        assert!(app.msg.clone().unwrap().1 && get(&app), "{c} maybe");
    }
}

#[test]
fn q_closes_the_view_on_top() {
    let root = fixture("q-view");
    for (view, command) in VIEWS {
        let mut app = App::new(Some(root.join("src/top.vhd").display().to_string()));
        cmd(&mut app, "vs");
        cmd(&mut app, command);
        if *view == "sources" {
            // Space is a key of this one; `:` is not
        }
        cmd(&mut app, "q");
        assert!(!app.quit, "{view}");
        assert_eq!(app.window_ids().len(), 2, "{view}: the window under it stays");
        assert!(app.sources.is_none() && app.board_view.is_none() && app.diagram.is_none() && app.doc_view.is_none(), "{view}: closed");
    }
}

#[test]
fn the_last_view_opened_is_on_top_and_takes_the_keys() {
    let root = fixture("view-stack");
    let mut app = App::new(Some(root.join("src/top.vhd").display().to_string()));
    cmd(&mut app, "board setup");
    cmd(&mut app, "sources");
    let s = screen(&mut app, 120, 40);
    assert!(s.contains("vhdl_ls.toml"), "{s}");
    key(&mut app, KeyCode::Char('q'));
    assert!(app.sources.is_none() && app.board_view.is_some(), "q closes what is on screen");
    cmd(&mut app, "diagram");
    cmd(&mut app, "board setup");
    key(&mut app, KeyCode::Char('q'));
    assert!(app.board_view.is_none() && app.diagram.is_some());
}

#[test]
fn a_task_line_that_is_not_utf8_does_not_stop_the_log() {
    let d = tmpdir("task-latin1");
    let mut t = crate::tasks::Tasks::default();
    let cmd = "printf 'one\\nd\\351fault\\nthree\\n'; printf 'e\\351rr\\nlast\\n' >&2; seq 1 20000 | tail -1; exit 3".to_string();
    t.spawn(crate::tasks::Spec { name: "x".into(), kind: crate::tasks::Kind::Other, cmd, cwd: d, env: vec![], before: None, then: None });
    let t0 = std::time::Instant::now();
    while t.list[0].running && t0.elapsed().as_secs() < 20 {
        t.poll();
        std::thread::sleep(Duration::from_millis(5));
    }
    let l = &t.list[0].lines;
    assert_eq!(t.list[0].status, Some(3), "{l:?}");
    for w in ["three", "last", "20000", "d\u{fffd}fault"] {
        assert!(l.iter().any(|x| x == w), "{w}: {l:?}");
    }
}

#[test]
fn quitting_does_not_cut_off_a_running_task() {
    let root = fixture("quit-task");
    let mut app = App::new(Some(root.join("src/top.vhd").display().to_string()));
    let s = app.spec("flash", crate::tasks::Kind::Program, "sleep 20".into()).unwrap();
    app.start_task(s);
    for c in ["q", "qa", "wq", "wqa", "reload"] {
        cmd(&mut app, c);
        assert!(!app.quit, ":{c}");
        let (m, err) = app.msg.clone().unwrap();
        assert!(err && m.contains("flash"), ":{c}: {m}");
    }
    cmd(&mut app, "stop");
    let t0 = std::time::Instant::now();
    while app.tasks.running().is_some() && t0.elapsed().as_secs() < 10 {
        app.poll_background();
        app.tasks.poll();
        std::thread::sleep(Duration::from_millis(5));
    }
    cmd(&mut app, "qa");
    assert!(app.quit);
}

#[test]
fn a_question_to_vhdl_lang_does_not_drop_the_diagnostics_on_their_way() {
    let (_, _, mut app) = two_files("lsp-gen");
    app.force_refresh();
    let gen = app.gen();
    app.lsp_request(crate::analysis::LspKind::Hover);
    let d = crate::analysis::Diag { line: 0, col: 0, end_line: 0, end_col: 1, sev: crate::analysis::Sev::Error, msg: "here".into() };
    let path = crate::workspace::canon(app.file.as_ref().unwrap());
    app.on_analysis(Resp::Diags { path, gen, diags: vec![d], ms: 1.0 });
    assert!(app.diags.iter().any(|d| d.msg == "here"));
}

#[test]
fn files_in_latin_1_are_read_everywhere() {
    let (a, b, mut app) = two_files("latin1");
    let mut bytes = b"-- d\xe9faut\n\nentity   b   is\nend entity b;\n".to_vec();
    std::fs::write(&b, &bytes).unwrap();
    assert!(app.text_of_file(&b).unwrap().contains("défaut"));
    app.goto_location(&b, 2, 0, "");
    assert_eq!(app.field_text(app.cur.row, 0), Some("b"), "on the entity");
    edit(&mut app);
    cmd(&mut app, "w");
    bytes.splice(0..0, *b"-- edited\n");
    assert!(std::fs::read(&b).unwrap().starts_with(b"-- edited\n-- d\xe9faut\n"));
    let _ = a;
}

#[test]
fn closing_the_other_buffers_keeps_every_window_in_range() {
    let (_, b, mut app) = two_files("bo-windows");
    let long: String = (0..200).map(|i| format!("-- line {i}\n")).collect();
    std::fs::write(&b, long).unwrap();
    cmd(&mut app, &format!("vs {}", b.display()));
    screen(&mut app, 120, 40);
    typ(&mut app, "G");
    screen(&mut app, 120, 40);
    let wins = app.window_ids();
    app.focus_win(wins[0]);
    app.delete_other_buffers();
    screen(&mut app, 120, 40);
    app.focus_win(wins[1]);
    screen(&mut app, 120, 40);
    assert!(app.cur.row < app.rows.len());
}

#[test]
fn a_click_ends_the_character_selection() {
    let (_, _, mut app) = two_files("click-vchar");
    screen(&mut app, 120, 40);
    typ(&mut app, "gg\nv");
    assert_eq!(app.mode, Mode::VisualChar);
    let (y, _, _) = app.click.rows[1].clone();
    let x = app.click.editor.x + 30;
    mouse(&mut app, MouseEventKind::Down(MouseButton::Left), x, y);
    assert_eq!(app.mode, Mode::Normal);
}

#[test]
fn a_waveform_with_far_apart_times_is_refused_not_filled() {
    let d = tmpdir("vcd-sparse");
    let f = d.join("x.vcd");
    let head = "$timescale 1 ps $end\n$var wire 1 ! clk $end\n$enddefinitions $end\n";
    std::fs::write(&f, format!("{head}#0\n0!\n#1\n1!\n#900000000000\n0!\n")).unwrap();
    match crate::wave::read_vcd(&f) {
        Ok(w) => assert!(w.samples.len() < 3_000_000, "{}", w.samples.len()),
        Err(e) => assert!(e.contains("samples"), "{e}"),
    }
    // a time that goes back
    std::fs::write(&f, format!("{head}#10\n0!\n#5\n1!\n#20\n0!\n")).unwrap();
    let _ = crate::wave::read_vcd(&f);
}

#[test]
fn unsaved_work_outlives_a_crash() {
    use crate::app::recover::{left, Recover};
    let d = temp().join(format!("blox-recover-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    let dir = d.join("kept");
    std::fs::create_dir_all(&d).unwrap();
    let f = d.join("a.vhd");
    std::fs::write(&f, "entity a is\nend entity a;\n").unwrap();
    // a file changed here and on disk, and a buffer without a name
    let mut app = App::new(Some(f.display().to_string()));
    app.recover = Recover::at(Some(dir.clone()));
    typ(&mut app, "Go-- mine\x1b");
    std::fs::write(&f, "entity a is\nend entity a;\n-- theirs\n").unwrap();
    app.disk.checked = None;
    app.poll_disk();
    let mine = app.compiled.text.clone();
    assert!(mine.contains("-- mine"));
    app.new_buffer();
    typ(&mut app, "ientity nameless is\n\x1b");
    let nameless = app.compiled.text.clone();
    assert_eq!(app.keep_unsaved(), 2);
    // for the user only
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&dir), 0o700);
        for e in std::fs::read_dir(&dir).unwrap() {
            assert_eq!(mode(&e.unwrap().path()), 0o600);
        }
    }
    // a running blox's work is not offered; this one "crashes": no goodbye
    let init = r#"{"file":null,"plain":false,"at":1,"pid":1,"born":BORN,"text":"x"}"#;
    let stat = std::fs::read_to_string("/proc/1/stat").unwrap();
    let born = stat.rsplit_once(')').unwrap().1.split_whitespace().nth(19).unwrap().to_string();
    std::fs::write(dir.join("1-x-0.json"), init.replace("BORN", &born)).unwrap();
    std::fs::write(dir.join("broken.json"), "{").unwrap();
    assert_eq!(left(&dir).len(), 2);
    drop(app);
    let mut app = fresh();
    typ(&mut app, "\x1b");
    app.dirty = false;
    app.recover = Recover::at(Some(dir.clone()));
    app.offer_recovered();
    let s = render(&mut app);
    assert!(s.contains("unsaved work of a blox that ended") && s.contains("a.vhd") && s.contains("without a name") && s.contains("throw all of it away"), "{s}");
    // later: Esc keeps it
    key(&mut app, KeyCode::Esc);
    assert_eq!(left(&dir).len(), 2);
    let name = |has_file: bool| left(&dir).into_iter().find(|(_, k)| k.file.is_some() == has_file).map(|(f, _)| f.file_name().unwrap().to_string_lossy().to_string()).unwrap();
    let (a, b) = (name(true), name(false));
    cmd(&mut app, &format!("recover {a}"));
    assert_eq!(app.compiled.text, mine);
    assert!(app.dirty && app.msg.as_ref().unwrap().0.contains("recovered, not written yet") && app.msg.as_ref().unwrap().0.ends_with("1 more: :recover"), "{:?}", app.msg);
    // never over the file unasked: not by autosave, not by :w
    app.autosave = true;
    std::thread::sleep(Duration::from_millis(1000));
    app.poll_background();
    cmd(&mut app, "w");
    assert!(std::fs::read_to_string(&f).unwrap().contains("-- theirs"));
    // u: the file's version; Ctrl-r: the recovered one again
    typ(&mut app, "u");
    assert!(app.compiled.text.contains("-- theirs"), "{}", app.compiled.text);
    app.on_key(KeyEvent::new(KeyCode::Char('r'), KeyModifiers::CONTROL));
    assert_eq!(app.compiled.text, mine);
    cmd(&mut app, "w!");
    assert_eq!(std::fs::read_to_string(&f).unwrap(), mine);
    cmd(&mut app, &format!("recover {b}"));
    assert_eq!(app.compiled.text, nameless);
    assert!(app.file.is_none() && app.dirty);
    // saved buffers are not kept any more; quitting drops the rest
    assert_eq!(app.keep_unsaved(), 1);
    app.forget_unsaved();
    assert!(left(&dir).is_empty(), "{:?}", left(&dir));
    assert!(dir.join("1-x-0.json").exists(), "a running blox's stays");
    cmd(&mut app, "recover");
    assert!(app.msg.as_ref().unwrap().0.contains("no unsaved work"));
    let _ = std::fs::remove_dir_all(&d);
}
