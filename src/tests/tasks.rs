//! Background tasks, the log pane, messages of the tools.

use super::*;

#[test]
fn task_messages() {
    use crate::tasks::{parse_line, MSev};
    // ghdl, and what else writes as gcc does
    let m = parse_line("/x/src/top.vhd:45:7:warning: declaration of \"a\" hides port \"a\"", 3).unwrap();
    assert_eq!((m.sev, m.line, m.at), (MSev::Warning, 44, 3));
    assert_eq!(m.file.as_deref(), Some(Path::new("/x/src/top.vhd")));
    let m = parse_line("src/top.vhd:3:1: entity 'x' was not analysed", 0).unwrap();
    assert_eq!((m.sev, m.line), (MSev::Error, 2));
    let m = parse_line("** Error: /p/sim/a_tb.vhd(12): (vcom-1136) Unknown identifier \"b\".", 0).unwrap();
    assert_eq!((m.sev, m.line), (MSev::Error, 11));
    // yosys and nextpnr
    let m = parse_line("ERROR: cell type 'EHXPLLL' is unsupported (instantiated as 'u_pll')", 0).unwrap();
    assert_eq!((m.sev, m.file.is_none()), (MSev::Error, true));
    assert_eq!(parse_line("Warning: Wire top.\\x is used but has no driver.", 0).unwrap().sev, MSev::Warning);
    let m = parse_line("ERROR: Max frequency for clock '$glbnet$clk': 81.37 MHz (FAIL at 125.00 MHz)", 0).unwrap();
    assert!(m.sev == MSev::Error && m.msg.contains("81.37 MHz"), "{}", m.msg);
    assert!(parse_line("Info: Max frequency for clock '$glbnet$clk': 181.37 MHz (PASS at 125.00 MHz)", 0).is_none());
    assert!(parse_line("Total CPU Time: 3 secs", 0).is_none());
}

#[test]
fn task_runs_and_maps_paths() {
    let root = fixture("task");
    let mut t = crate::tasks::Tasks::default();
    t.root = Some(root.clone());
    t.files = vec![std::fs::canonicalize(root.join("src/top.vhd")).unwrap()];
    // a log of the project when it lived somewhere else
    t.spawn(crate::tasks::Spec {
        name: "echo".into(),
        kind: crate::tasks::Kind::Build,
        cmd: "echo '/old/place/src/top.vhd:3:1:warning: something'; exit 0".into(),
        cwd: root.clone(),
        env: vec![],
        before: None,
        then: None,
    });
    let t0 = std::time::Instant::now();
    loop {
        let (_, done) = t.poll();
        if !done.is_empty() {
            break;
        }
        assert!(t0.elapsed().as_secs() < 20);
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    let task = t.last().unwrap();
    assert_eq!(task.status, Some(0));
    assert_eq!(task.messages.len(), 1);
    assert_eq!(task.messages[0].file.as_ref(), t.files.first());
}

#[test]
fn log_click_below_last_line() {
    use ratatui::crossterm::event::{MouseButton, MouseEvent, MouseEventKind};
    let root = fixture("logclick");
    let mut app = App::new(Some(root.join(".blox/project.toml").display().to_string()));
    app.start_task(crate::tasks::Spec { name: "short".into(), kind: crate::tasks::Kind::Other, cmd: "echo one; echo two".into(), cwd: root.clone(), env: vec![], before: None, then: None });
    let t0 = std::time::Instant::now();
    while app.tasks.running().is_some() && t0.elapsed().as_secs() < 10 {
        app.poll_background();
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    app.poll_background();
    screen(&mut app, 120, 40);
    let r = app.click.log_text;
    assert!(r.height > 4, "log pane on screen: {r:?}");
    let at = |kind, row| MouseEvent { kind, column: r.x + 2, row, modifiers: KeyModifiers::NONE };
    // well below the last of the few lines
    let below = r.y + r.height - 1;
    app.on_mouse(at(MouseEventKind::Down(MouseButton::Left), below));
    app.on_mouse(at(MouseEventKind::Drag(MouseButton::Left), below));
    app.on_mouse(at(MouseEventKind::Up(MouseButton::Left), below));
    let n = app.log_task().unwrap().lines.len();
    assert!(app.log.cur < n);
    // a range past the end straight into copy_log
    app.copy_log(Some((n + 3, n + 1)));
}

#[test]
fn program_goes_on_in_the_build_log() {
    use crate::tasks::{Kind, Spec, Tasks};
    let dir = temp();
    let spec = |name: &str, kind, cmd: &str| Spec { name: name.into(), kind, cmd: cmd.into(), cwd: dir.clone(), env: vec![], before: None, then: None };
    let wait = |t: &mut Tasks| {
        let t0 = std::time::Instant::now();
        while t0.elapsed().as_secs() < 10 {
            t.poll();
            if t.running().is_none() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
    };
    let mut t = Tasks::default();
    let b = t.spawn(spec("build", Kind::Build, "echo 'top.vhd:3:1:warning: a warning'"));
    wait(&mut t);
    // ␣Bp after the build: the same log, the build's warnings still there
    let p = t.spawn(spec("program", Kind::Program, "echo programmed"));
    assert_eq!(p, b);
    wait(&mut t);
    let task = &t.list[b];
    assert_eq!((t.list.len(), task.name.as_str(), task.status), (1, "program", Some(0)));
    assert!(task.lines.iter().any(|l| l.contains("a warning")) && task.lines.iter().any(|l| l == "programmed"), "{:?}", task.lines);
    assert_eq!(task.messages.len(), 1);
    // again: still that log
    assert_eq!(t.spawn(spec("program", Kind::Program, "true")), b);
    wait(&mut t);
    assert_eq!(t.list[b].name, "program");
    // something else in between: a log of its own
    t.spawn(spec("libs", Kind::Other, "true"));
    wait(&mut t);
    assert_eq!(t.spawn(spec("program", Kind::Program, "true")), 2);
    wait(&mut t);
    // build + program chained: one log
    let mut t = Tasks::default();
    let mut build = spec("build", Kind::Build, "echo built");
    build.then = Some(Box::new(spec("program", Kind::Program, "echo programmed")));
    t.spawn(build);
    wait(&mut t);
    std::thread::sleep(std::time::Duration::from_millis(50));
    wait(&mut t);
    assert_eq!(t.list.len(), 1);
    assert!(t.list[0].lines.iter().any(|l| l == "programmed"), "{:?}", t.list[0].lines);
}

#[test]
fn program_appended_to_a_build_chain() {
    let run = |first: &str| {
        let mut t = crate::tasks::Tasks::default();
        let dir = temp();
        let spec = |name: &str, kind, cmd: &str| crate::tasks::Spec { name: name.into(), kind, cmd: cmd.into(), cwd: dir.clone(), env: vec![], before: None, then: None };
        let mut build = spec("build", crate::tasks::Kind::Build, first);
        build.then = Some(Box::new(spec("pack", crate::tasks::Kind::Build, "echo bitstream")));
        t.spawn(build);
        assert!(t.append_to_running(spec("program", crate::tasks::Kind::Other, "echo programmed")));
        let t0 = std::time::Instant::now();
        while t0.elapsed().as_secs() < 10 {
            t.poll();
            if t.running().is_none() {
                std::thread::sleep(std::time::Duration::from_millis(50));
                t.poll();
                if t.running().is_none() {
                    break;
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        t.list.iter().map(|x| x.name.clone()).collect::<Vec<_>>()
    };
    // every step in order, the program step last
    assert_eq!(run("sleep 0.2"), vec!["build", "pack", "program"]);
    // a failed step: nothing after it
    assert_eq!(run("false"), vec!["build"]);
    // errors in the output (some tools exit 0 even then): nothing after it
    assert_eq!(run("echo 'top.vhd:3:1: bad'"), vec!["build"]);
    let mut t = crate::tasks::Tasks::default();
    assert!(!t.append_to_running(crate::tasks::Spec { name: "x".into(), kind: crate::tasks::Kind::Other, cmd: "true".into(), cwd: temp(), env: vec![], before: None, then: None }));
}

#[test]
fn build_time_estimate_from_the_last_run() {
    use crate::tasks::{fmt_dur, Kind, Spec, Tasks};
    assert_eq!(fmt_dur(45.2), "45s");
    assert_eq!(fmt_dur(190.0), "3m10s");
    assert_eq!(fmt_dur(3725.0), "1h02m");
    let dir = temp().join(format!("blox-est-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let run = |cmd: &str| {
        let mut t = Tasks::default();
        let id = t.spawn(Spec { name: "build".into(), kind: Kind::Build, cmd: cmd.into(), cwd: dir.clone(), env: vec![], before: None, then: None });
        let est = t.list[id].estimate;
        let progress = t.list[id].progress();
        let t0 = std::time::Instant::now();
        while t.list[id].running && t0.elapsed().as_secs() < 10 {
            t.poll();
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        (est, progress)
    };
    let (first, p) = run("sleep 1.2; echo built");
    assert_eq!(first, None);
    assert_eq!(p, "0s");
    let (second, p) = run("sleep 1.2; echo built");
    let e = second.expect("the first run's time");
    assert!((1.1..3.0).contains(&e), "{e}");
    assert!(p.contains("left"), "{p}");
    // a failed run says nothing: the estimate stays the last good one
    let (_, _) = run("sleep 1.2; exit 3");
    let (none, _) = run("sleep 1.2; exit 3");
    assert_eq!(none, None, "a different command (and it failed)");
    // another folder: its own estimate
    let other = dir.join("b");
    std::fs::create_dir_all(&other).unwrap();
    let mut t = Tasks::default();
    let id = t.spawn(Spec { name: "build".into(), kind: Kind::Build, cmd: "sleep 1.2; echo built".into(), cwd: other, env: vec![], before: None, then: None });
    assert_eq!(t.list[id].estimate, None);
    t.stop();
}

#[test]
fn space_w_d_closes_the_selected_log() {
    let root = fixture("wdlog");
    let mut app = App::new(Some(root.join("src/top.vhd").display().to_string()));
    app.start_task(crate::tasks::Spec { name: "echo".into(), kind: crate::tasks::Kind::Other, cmd: "echo hi".into(), cwd: root.clone(), env: vec![], before: None, then: None });
    assert!(app.log.visible);
    // selected (^j): ␣wd closes it, back in the editor
    app.focus_log();
    assert!(app.log.focused);
    typ(&mut app, " wd");
    assert!(!app.log.visible && !app.log.focused);
    assert!(!app.quit, "the log closed, not blox");
}

#[test]
fn progress_bars_and_colours_in_logs() {
    use crate::tasks::clean_line;
    assert_eq!(clean_line("Loading: [==   ] 38%\rLoading: [=====] 100.00%\r"), "Loading: [=====] 100.00%");
    assert_eq!(clean_line("\x1b[32mDONE\x1b[0m\tok"), "DONE    ok");
}

#[test]
fn log_navigation_and_layout() {
    let root = fixture("lognav");
    let mut app = App::new(Some(root.join("src/top.vhd").display().to_string()));
    app.start_task(crate::tasks::Spec {
        name: "x".into(),
        kind: crate::tasks::Kind::Build,
        cmd: "echo one; echo 'src/top.vhd:13:1:warning: w1'; echo two; echo 'ERROR: e1'; echo three".into(),
        cwd: root.clone(),
        env: vec![],
        before: None,
        then: None,
    });
    while app.tasks.running().is_some() {
        app.poll_background();
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    app.poll_background();
    screen(&mut app, 150, 40);
    // Ctrl-j from the editor goes into the log
    app.on_key(KeyEvent::new(KeyCode::Char('j'), KeyModifiers::CONTROL));
    assert!(app.log.focused);
    key(&mut app, KeyCode::Char('g'));
    key(&mut app, KeyCode::Char('n'));
    assert!(app.log_task().unwrap().lines[app.log.cur].contains("w1"));
    key(&mut app, KeyCode::Char('n'));
    assert!(app.log_task().unwrap().lines[app.log.cur].contains("e1"));
    key(&mut app, KeyCode::Tab);
    assert_eq!(app.log.pane, 1);
    key(&mut app, KeyCode::Tab);
    key(&mut app, KeyCode::Char('q'));
    assert!(!app.log.focused);
    // resizing and the output pane
    cmd(&mut app, "output");
    let before = app.output_pct;
    app.on_key(KeyEvent::new(KeyCode::Left, KeyModifiers::CONTROL));
    assert!(app.output_pct > before);
    app.on_key(KeyEvent::new(KeyCode::Up, KeyModifiers::CONTROL));
    assert_eq!(app.log_pct, 35);
    cmd(&mut app, "output");
    let s = screen(&mut app, 150, 40);
    assert!(!s.contains("VHDL · compiled"));
}

#[test]
fn stop_kills_a_stubborn_task() {
    let root = fixture("stop");
    let mut app = App::new(Some(root.join("src/top.vhd").display().to_string()));
    // a build that ignores SIGTERM, with a child process, and a next step
    let next = crate::tasks::Spec { name: "after".into(), kind: crate::tasks::Kind::Other, cmd: "echo should-not-run".into(), cwd: root.clone(), env: vec![], before: None, then: None };
    app.start_task(crate::tasks::Spec {
        name: "stubborn".into(),
        kind: crate::tasks::Kind::Build,
        cmd: "trap '' TERM; echo started; sleep 60; echo end".into(),
        cwd: root.clone(),
        env: vec![],
        before: None,
        then: Some(Box::new(next)),
    });
    let t0 = std::time::Instant::now();
    while !app.tasks.last().unwrap().lines.iter().any(|l| l == "started") {
        app.poll_background();
        std::thread::sleep(std::time::Duration::from_millis(10));
        assert!(t0.elapsed().as_secs() < 10);
    }
    // stopped from the focused log with x
    cmd(&mut app, "log focus");
    key(&mut app, KeyCode::Char('x'));
    let t0 = std::time::Instant::now();
    while app.tasks.running().is_some() {
        app.poll_background();
        std::thread::sleep(std::time::Duration::from_millis(20));
        assert!(t0.elapsed().as_secs() < 10, "still running");
    }
    let t = app.tasks.last().unwrap();
    assert_eq!(t.name, "stubborn", "the next step must not start");
    assert!(t.lines.iter().any(|l| l.contains("SIGKILL")), "{:?}", t.lines);
    assert!(!t.lines.iter().any(|l| l == "end"));
}

#[test]
fn a_selected_build_message_shows_in_full() {
    let root = fixture("screens");
    let mut app = App::new(Some(root.join("constraints/top.lpf").display().to_string()));
    let long = format!("Register \\\\a/very/long/path/{} is stuck at Zero THE_END", "x".repeat(150));
    app.start_task(crate::tasks::Spec { name: "warn".into(), kind: crate::tasks::Kind::Other, cmd: format!("echo 'Warning: {long}'; echo 'Warning: short one'"), cwd: root.clone(), env: vec![], before: None, then: None });
    let t0 = std::time::Instant::now();
    while app.tasks.running().is_some() && t0.elapsed().as_secs() < 10 {
        app.poll_background();
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    app.poll_background();
    assert_eq!(app.log_rows().len(), 2, "{:?}", app.tasks.list.last().map(|t| &t.lines));
    app.focus_log();
    key(&mut app, KeyCode::Tab);
    let k = app.log_rows().iter().position(|m| m.msg.contains("THE_END")).unwrap();
    app.log.msel = k;
    let s = screen(&mut app, 200, 50);
    assert!(s.contains("THE_END"), "the whole message, wrapped: {s}");
    // the other one, not selected: one line
    assert!(s.contains("short one"), "{s}");
    // and back to one cut line when another is selected
    app.log.msel = 1 - k;
    let s = screen(&mut app, 200, 50);
    assert!(!s.contains("THE_END"), "{s}");
    // a click on a message selects it (it doesn't jump away)
    let r = app.click.log_msgs;
    let dy = app.click.log_msg_rows.iter().position(|&m| m == k).unwrap() as u16;
    app.log.focused = false;
    {
        use ratatui::crossterm::event::{KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
        app.on_mouse(MouseEvent { kind: MouseEventKind::Down(MouseButton::Left), column: r.x + 2, row: r.y + dy, modifiers: KeyModifiers::NONE });
    }
    assert_eq!((app.log.msel, app.log.pane, app.log.focused), (k, 1, true));
}

#[test]
fn build_warnings_grouped_ignored_and_shown_again() {
    let root = fixture("warnings");
    let mut app = App::new(Some(root.join("src/top.vhd").display().to_string()));
    assert!(app.ws.project.is_some());
    let mut lines: Vec<String> = (60..72).map(|b| format!("Warning: Bit {b} of Register \\\\spi_inst/cfg_inst/sm_p.tx_v is stuck at Zero. SYN-5013")).collect();
    lines.push("Warning: Register \\\\other_inst/q_93 is stuck at Zero. SYN-5013".into());
    lines.push("Warning: Initial value found on net x will be ignored".into());
    let cmdline = lines.iter().map(|l| format!("echo '{l}'")).collect::<Vec<_>>().join("; ");
    app.start_task(crate::tasks::Spec { name: "build".into(), kind: crate::tasks::Kind::Other, cmd: cmdline, cwd: root.clone(), env: vec![], before: None, then: None });
    let t0 = std::time::Instant::now();
    while app.tasks.running().is_some() && t0.elapsed().as_secs() < 10 {
        app.poll_background();
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    app.poll_background();
    // the twelve bits are one row, their numbers as a range
    let rows = app.log_rows();
    assert_eq!(rows.len(), 3, "{rows:?}");
    let g = rows.iter().position(|r| r.count == 12).expect("a group of 12");
    assert!(rows[g].msg.contains("Bit 60–71 of Register"), "{}", rows[g].msg);
    app.focus_log();
    key(&mut app, KeyCode::Tab);
    app.log.msel = g;
    let s = screen(&mut app, 200, 50);
    assert!(s.contains("×12") && s.contains("14 warnings"), "{s}");
    // l opens it, h closes it
    key(&mut app, KeyCode::Char('l'));
    assert_eq!(app.log_rows().len(), 3 + 12);
    key(&mut app, KeyCode::Char('h'));
    assert_eq!(app.log_rows().len(), 3);
    // i: ignore every SYN-5013 (kept in .blox/warnings.toml)
    app.log.msel = g;
    key(&mut app, KeyCode::Char('i'));
    let k = app.picker.as_ref().expect("the rules to pick from").items.iter().position(|i| i.label == "every SYN-5013").unwrap();
    for _ in 0..k {
        key(&mut app, KeyCode::Down);
    }
    key(&mut app, KeyCode::Enter);
    // then the reason, on the command line
    assert_eq!(app.mode, Mode::Command);
    assert!(app.cmdline.ends_with(":: "), "{}", app.cmdline);
    typ(&mut app, "tied off on purpose\n");
    let file = std::fs::read_to_string(root.join(".blox/warnings.toml")).unwrap();
    assert!(file.contains("code = \"SYN-5013\"") && file.contains("reason = \"tied off on purpose\""), "{file}");
    let rows = app.log_rows();
    assert_eq!(rows.len(), 1, "only the other warning left: {rows:?}");
    assert_eq!(app.log_ignored(), 13);
    app.focus_log();
    app.log.pane = 1;
    let s = screen(&mut app, 200, 50);
    assert!(s.contains("1 warnings · 13 ignored (H shows)"), "{s}");
    // H lists them (marked), i on one drops its rule
    key(&mut app, KeyCode::Char('H'));
    let rows = app.log_rows();
    assert_eq!(rows.len(), 3);
    let s = screen(&mut app, 200, 50);
    assert!(s.contains("ignored (tied off on purpose) · "), "{s}");
    // the rules: listed with their reason and what they hide
    cmd(&mut app, "warnings");
    let p = app.picker.as_ref().expect("the rules");
    assert!(p.items.iter().any(|i| i.label == "code SYN-5013" && i.detail.contains("tied off on purpose") && i.detail.contains("hides 13")), "{:?}", p.items.iter().map(|i| (&i.label, &i.detail)).collect::<Vec<_>>());
    key(&mut app, KeyCode::Enter);
    let labels: Vec<String> = app.picker.as_ref().expect("what to do with it").items.iter().map(|i| i.label.clone()).collect();
    assert!(labels.iter().any(|l| l.starts_with("list the 13")) && labels.contains(&"change the reason".to_string()) && labels.contains(&"remove the rule".to_string()), "{labels:?}");
    key(&mut app, KeyCode::Esc);
    cmd(&mut app, "warnings reason 0 the SerDes are not used here");
    assert!(std::fs::read_to_string(root.join(".blox/warnings.toml")).unwrap().contains("reason = \"the SerDes are not used here\""));
    cmd(&mut app, "warnings hides 0");
    assert!(app.log.show_ignored && app.log.focused && app.log.pane == 1);
    assert!(app.log_rows()[app.log.msel].ignored);
    app.log.msel = rows.iter().position(|r| r.ignored).unwrap();
    key(&mut app, KeyCode::Char('i'));
    assert!(app.log_rows().iter().all(|r| !r.ignored));
    assert!(!std::fs::read_to_string(root.join(".blox/warnings.toml")).unwrap().contains("SYN-5013"));
    // an instance rule, by command
    cmd(&mut app, "warnings ignore under other_inst");
    assert!(app.log_rows().iter().any(|r| r.ignored && r.msg.contains("other_inst")));
    assert_eq!(app.log_ignored(), 1);
}

#[test]
fn the_wheel_scrolls_the_build_messages() {
    let root = fixture("wheelmsgs");
    let mut app = App::new(Some(root.join("src/top.vhd").display().to_string()));
    // sixty different warnings (no numbers: no groups)
    let words = |k: usize| format!("{}{}", ["alpha", "bravo", "charlie", "delta", "echo", "foxtrot"][k % 6], "x".repeat(k / 6 + 1));
    let cmdline = (0..60).map(|k| format!("echo 'Warning: net {} has no load.'", words(k))).collect::<Vec<_>>().join("; ");
    app.start_task(crate::tasks::Spec { name: "build".into(), kind: crate::tasks::Kind::Other, cmd: cmdline, cwd: root.clone(), env: vec![], before: None, then: None });
    let t0 = std::time::Instant::now();
    while app.tasks.running().is_some() && t0.elapsed().as_secs() < 10 {
        app.poll_background();
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    app.poll_background();
    assert_eq!(app.log_rows().len(), 60);
    let s = screen(&mut app, 200, 40);
    let first = words(0);
    assert!(s.contains(&format!("net {first} has")), "{s}");
    let r = app.click.log_msgs;
    assert!(r.height > 0, "the list is on screen");
    let wheel = |app: &mut App, down: bool| app.on_mouse(ratatui::crossterm::event::MouseEvent { kind: if down { ratatui::crossterm::event::MouseEventKind::ScrollDown } else { ratatui::crossterm::event::MouseEventKind::ScrollUp }, column: r.x + 5, row: r.y + 1, modifiers: KeyModifiers::NONE });
    for _ in 0..4 {
        wheel(&mut app, true);
    }
    let s = screen(&mut app, 200, 40);
    assert!(app.log.mtop >= 12, "{}", app.log.mtop);
    assert!(!s.contains(&format!("net {first} has")), "scrolled past the first: {s}");
    // the selection came along (still in view)
    assert!(app.log.msel >= app.log.mtop, "{} {}", app.log.msel, app.log.mtop);
    for _ in 0..10 {
        wheel(&mut app, false);
    }
    let s = screen(&mut app, 200, 40);
    assert_eq!(app.log.mtop, 0);
    assert!(s.contains(&format!("net {first} has")), "{s}");
}

#[test]
fn log_divider_moves() {
    let mut app = App::new(None);
    let p = app.log_msgs_pct;
    app.log.focused = true;
    app.log.visible = true;
    typ(&mut app, "<");
    assert_eq!(app.log_msgs_pct, p + 4, "< widens the message list");
    app.on_key(KeyEvent::new(KeyCode::Right, KeyModifiers::CONTROL));
    assert_eq!(app.log_msgs_pct, p, "Ctrl-→ narrows it");
    for _ in 0..40 {
        typ(&mut app, ">");
    }
    assert_eq!(app.log_msgs_pct, 14);
}
