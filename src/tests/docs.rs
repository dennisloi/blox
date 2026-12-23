//! The docs, the key list, reports and the debug log.

use super::*;

/// The page of the keys: inside blox the ones of this build, whatever it was
/// built with; in the book those of blox alone, as `blox --doc-keys` writes it.
#[test]
fn docs_keys_up_to_date() {
    let page = crate::docs::pages().iter().find(|p| p.0 == crate::docs::KEYS).expect("the page of the keys");
    let keys = crate::app::leader::reference_md();
    assert!(page.3 == keys);
    if crate::addons::WITH.is_empty() {
        let book = std::fs::read_to_string(concat!(env!("BLOX_REPO"), "/docs/src/reference/keys.md")).unwrap();
        assert!(book == keys, "docs/src/reference/keys.md is out of date: cargo run -- --doc-keys > docs/src/reference/keys.md");
    }
}

/// Every page of the book's SUMMARY exists (mdbook would make it empty),
/// and every link between pages leads somewhere (anchors included).
#[test]
fn docs_links() {
    let link = regex::Regex::new(r"\]\(([^)\s]+)\)").unwrap();
    // blox's book, and those of the addons that have one
    let mut roots = vec![Path::new(env!("BLOX_REPO")).join("docs/src")];
    roots.extend(crate::addons::WITH.iter().map(|a| Path::new(a.1).join("docs/src")).filter(|d| d.is_dir()));
    for src in &roots {
        let summary = std::fs::read_to_string(src.join("SUMMARY.md")).unwrap();
        for c in link.captures_iter(&summary) {
            let text = std::fs::read_to_string(src.join(&c[1])).unwrap_or_else(|_| panic!("SUMMARY.md lists {}, which does not exist", &c[1]));
            assert!(text.lines().count() > 3, "{} is (nearly) empty", &c[1]);
        }
    }
    let anchor_of = |h: &str| -> String {
        h.trim_start_matches('#').trim().to_lowercase().chars().filter_map(|c| if c.is_alphanumeric() || c == '-' || c == '_' { Some(c) } else if c == ' ' { Some('-') } else { None }).collect()
    };
    let pages = crate::docs::pages();
    let mut bad = Vec::new();
    for (path, _, _, text) in pages {
        // links outside code blocks
        let mut in_code = false;
        for line in text.lines() {
            if line.trim_start().starts_with("```") {
                in_code = !in_code;
                continue;
            }
            if in_code {
                continue;
            }
            for c in link.captures_iter(line) {
                let target = &c[1];
                if target.starts_with("http") || target.starts_with("mailto:") {
                    continue;
                }
                let (file, frag) = target.split_once('#').unwrap_or((target, ""));
                let dest = if file.is_empty() { PathBuf::from(path) } else { crate::project::normalize(&Path::new(path).parent().unwrap().join(file)) };
                match pages.iter().find(|p| Path::new(p.0) == dest) {
                    None if !roots.iter().any(|r| r.join(&dest).is_file()) => bad.push(format!("{path}: {target}: no such page")),
                    Some(p) if !frag.is_empty() && !p.3.lines().filter(|l| l.starts_with('#')).any(|h| anchor_of(h) == frag) => bad.push(format!("{path}: {target}: no such heading")),
                    _ => {}
                }
            }
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}

#[test]
fn keys_picker_runs_commands() {
    let root = fixture("keys");
    let mut app = App::new(Some(root.join("src/top.vhd").display().to_string()));
    cmd(&mut app, "keys");
    typ(&mut app, "hierarchy");
    let p = app.picker.as_ref().unwrap();
    let vis = p.visible();
    assert!(p.items[vis[0]].label.contains("␣Ph"), "{}", p.items[vis[0]].label);
    key(&mut app, KeyCode::Enter);
    assert!(app.picker.as_ref().map(|p| p.title.starts_with("hierarchy")).unwrap_or(false));
}

#[test]
fn windows_log_lsp_and_reload() {
    let root = fixture("round4");
    let mut app = App::new(Some(root.join("src/top.vhd").display().to_string()));
    // the version is not in the tab line
    let s = screen(&mut app, 150, 40);
    assert!(!s.lines().next().unwrap().contains("alpha"), "{s}");
    // vertical split: Ctrl-Right grows the left window
    cmd(&mut app, "vs");
    let left = app.window_ids()[0];
    app.focus_win(left);
    for _ in 0..3 {
        app.on_key(KeyEvent::new(KeyCode::Right, KeyModifiers::CONTROL));
    }
    let s = screen(&mut app, 150, 40);
    let (a, b) = (app.click.wins[0].1.width, app.click.wins[1].1.width);
    assert!(a > b + 10, "{a} {b}\n{s}");
    cmd(&mut app, "only");
    // the leader works with the log focused
    app.start_task(crate::tasks::Spec { name: "x".into(), kind: crate::tasks::Kind::Other, cmd: "echo hi".into(), cwd: root.clone(), env: vec![], before: None, then: None });
    while app.tasks.running().is_some() {
        app.poll_background();
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    cmd(&mut app, "log focus");
    assert!(app.log.focused);
    key(&mut app, KeyCode::Char(' '));
    assert!(app.leader.is_some());
    key(&mut app, KeyCode::Esc);
    cmd(&mut app, "version");
    assert!(app.msg.as_ref().unwrap().0.contains("0.2.0"));
    // :lsp restarts the analysis
    cmd(&mut app, "lsp");
    assert!(app.msg.as_ref().unwrap().0.starts_with("analysis restarted"));
    // ␣R: quit to exec the binary again
    assert!(app.reload.is_none() && !app.quit);
    cmd(&mut app, "reload");
    assert!(app.reload.is_some() && app.quit);
    app.reload = None;
    app.quit = false;
    // ␣R keeps the explorer as it was
    app.explorer.visible = true;
    app.explorer.focused = true;
    let dir = app.explorer.root.clone();
    app.explorer.open.insert(dir.join("src"));
    cmd(&mut app, "reload");
    let mut fresh = App::new(None);
    fresh.explorer.root = dir.clone();
    fresh.restore_after_reload();
    assert!(fresh.explorer.visible && fresh.explorer.focused && fresh.explorer.open.contains(&dir.join("src")));
    app.reload = None;
    app.quit = false;
}

#[test]
fn report_with_the_screen() {
    let root = fixture("report");
    let dir = root.join("reports-out");
    // SAFETY: tests in this binary don't read BLOX_REPORTS concurrently except this one
    unsafe { std::env::set_var("BLOX_REPORTS", &dir) };
    let mut app = App::new(Some(root.join("src/top.vhd").display().to_string()));
    screen(&mut app, 120, 30);
    // ␣! : the screen kept, the prompt open
    key(&mut app, KeyCode::Char(' '));
    key(&mut app, KeyCode::Char('!'));
    assert_eq!(app.mode, Mode::Command);
    assert_eq!(app.cmdline, "report ");
    assert!(app.report_snap.is_some());
    let snap = crate::app::report::screen_text(app.report_snap.as_ref().unwrap());
    // the layout without the leader menu
    assert!(snap.contains("top.vhd") && !snap.contains("report a problem"), "{snap}");
    crate::log_warn!("test", "a log line for the report");
    typ(&mut app, "the explorer flickers\n");
    let files: Vec<_> = std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap().path()).collect();
    let md = files.iter().find(|p| p.extension().map(|x| x == "md").unwrap_or(false)).expect("a report");
    let text = std::fs::read_to_string(md).unwrap();
    assert!(text.contains("the explorer flickers") && text.contains("top.vhd") && text.contains("## Screen (120×30") && text.contains("```text"), "{text}");
    // the session's log lines
    assert!(text.contains("## Log (the last") && text.contains("WARN  test     a log line for the report"), "{text}");
    let ans = std::fs::read_to_string(md.with_extension("ans")).unwrap();
    assert!(ans.contains("\x1b[0;38;2;"), "colours");
    // Esc on the prompt: nothing kept
    key(&mut app, KeyCode::Char(' '));
    key(&mut app, KeyCode::Char('!'));
    key(&mut app, KeyCode::Esc);
    assert!(app.report_snap.is_none());
    unsafe { std::env::remove_var("BLOX_REPORTS") };
}

#[test]
fn docs_inside_blox() {
    let root = fixture("docview");
    let mut app = App::new(Some(root.join(".blox/project.toml").display().to_string()));
    // :doc <topic>: a page by its name
    cmd(&mut app, "doc setup");
    let s = screen(&mut app, 120, 40);
    assert!(s.contains("The board › The board setup") && s.contains("saved at every change"), "{s}");
    let page = |app: &App| crate::docs::pages()[app.doc_view.as_ref().unwrap().page].0;
    assert_eq!(page(&app), "board/setup.md");
    // Tab selects a link, Enter follows it, b comes back
    cmd(&mut app, "doc board/programming.md");
    let _ = screen(&mut app, 120, 40);
    let first_link = app.doc_view.as_ref().unwrap().rendered.links.iter().position(|l| !l.0.starts_with("http")).expect("a link");
    while app.doc_view.as_ref().unwrap().link != Some(first_link) {
        key(&mut app, KeyCode::Tab);
    }
    let target = app.doc_view.as_ref().unwrap().rendered.links[first_link].0.clone();
    key(&mut app, KeyCode::Enter);
    let _ = screen(&mut app, 120, 40);
    assert_eq!(crate::docs::resolve("board/programming.md", &target).map(|x| x.0), Some(app.doc_view.as_ref().unwrap().page));
    assert_ne!(page(&app), "board/programming.md");
    key(&mut app, KeyCode::Char('b'));
    let _ = screen(&mut app, 120, 40);
    assert_eq!(page(&app), "board/programming.md");
    cmd(&mut app, "doc setup");
    let _ = screen(&mut app, 120, 40);
    // / searches the page, ] goes to the next page, t lists them
    key(&mut app, KeyCode::Char('/'));
    for c in "serial number".chars() {
        key(&mut app, KeyCode::Char(c));
    }
    key(&mut app, KeyCode::Enter);
    let v = app.doc_view.as_ref().unwrap();
    assert!(crate::docs::plain(&v.rendered.lines[v.scroll]).to_lowercase().contains("serial number"));
    key(&mut app, KeyCode::Char(']'));
    let _ = screen(&mut app, 120, 40);
    assert_eq!(page(&app), "board/programming.md");
    key(&mut app, KeyCode::Char('t'));
    assert!(app.picker.as_ref().unwrap().items.len() > 30);
    app.picker = None;
    // an anchor: :doc page#heading scrolls there
    cmd(&mut app, "doc projects/building.md#a-testbench");
    let s = screen(&mut app, 120, 40);
    let v = app.doc_view.as_ref().unwrap();
    assert!(crate::docs::plain(&v.rendered.lines[v.scroll]).contains("A testbench"), "{s}");
    key(&mut app, KeyCode::Char('q'));
    assert!(app.doc_view.is_none());
    // F1 in a view: its page; ? then d: the same
    cmd(&mut app, "board setup");
    key(&mut app, KeyCode::F(1));
    assert_eq!(page(&app), "board/setup.md");
    key(&mut app, KeyCode::F(1));
    assert!(app.doc_view.is_none(), "F1 again closes it");
    let _ = screen(&mut app, 120, 40);
    key(&mut app, KeyCode::Char('?'));
    assert!(app.keys_popup.is_some());
    key(&mut app, KeyCode::Char('d'));
    assert_eq!(page(&app), "board/setup.md");
    key(&mut app, KeyCode::Char('q'));
    // a word no page title has: the pages with it
    cmd(&mut app, "doc udev");
    assert!(app.picker.as_ref().is_some_and(|p| p.items.iter().any(|i| i.label == "The board setup")));
}

#[test]
fn debug_log_level() {
    let before = crate::log::filter();
    let mut app = App::new(None);
    cmd(&mut app, "dlog warn,testtopic=trace");
    assert_eq!(crate::log::filter().spec(), "warn,testtopic=trace");
    assert!(!crate::log::enabled(crate::log::Level::Info, "cmd"));
    crate::log_trace!("testtopic", "a line for the report {}", 42);
    assert!(crate::log::recent(400).iter().any(|l| l.contains("TRACE testtopic a line for the report 42")));
    cmd(&mut app, "dlog loud=yes");
    assert!(app.msg.as_ref().is_some_and(|m| m.1), "not understood: an error");
    assert_eq!(crate::log::filter().spec(), "warn,testtopic=trace", "and the filter unchanged");
    crate::log::set_filter(before);
}
