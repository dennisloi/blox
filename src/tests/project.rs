//! The project model, the design index, `:sources`, go to.

use super::*;

/// The table of an addon this blox does not have is said, and the rest read.
#[test]
fn tables_for_addons() {
    let root = tmpdir("tables").canonicalize().unwrap();
    std::fs::create_dir_all(root.join(".blox")).unwrap();
    std::fs::write(root.join(".blox/project.toml"), "top = \"t\"\nspeed = \"8\"\n[nobodys]\nx = 1\n[tasks]\nbuild = \"make\"\n").unwrap();
    let p = crate::project::Project::load(&root);
    assert_eq!((p.top.as_deref(), p.target.speed.as_str(), p.task("build")), (Some("t"), "8", Some("make")));
    assert_eq!(p.settings["nobodys"].get("x").and_then(|x| x.as_integer()), Some(1));
    assert!(p.problems.iter().any(|x| x.msg.contains("[nobodys]") && x.sev == crate::project::PSev::Warning));
    // a mistake is still one
    for bad in ["tpo = \"t\"\n", "tpo = \"t\"\n[nobodys]\nx = 1\n"] {
        std::fs::write(root.join(".blox/project.toml"), bad).unwrap();
        let p = crate::project::Project::load(&root);
        assert!(p.problems.iter().any(|x| x.msg.contains("tpo") && x.sev == crate::project::PSev::Error), "{:?}", p.problems);
    }
}

#[test]
fn unused_signals_are_reported() {
    // the unused-declaration linter only speaks about the project's libraries
    let dir = temp().join(format!("blox_unused_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let f = dir.join("u.vhd");
    std::fs::write(&f, "").unwrap();
    let mut app = fresh();
    app.file = Some(f.clone());
    app.analyzer_send_project(vec![f.clone()]);
    typ(&mut app, "library ieee;\nuse ieee.std_logic_1164.all;\nentity u is\na : in std_logic;\nq : out std_logic);\nend entity;\narchitecture rtl of u is\nsignal dead_s : std_logic;\nbegin\nq <= a;\nend architecture;\n");
    let d = diags(&mut app);
    let _ = std::fs::remove_dir_all(&dir);
    assert!(d.iter().any(|m| m.contains("Unused") && m.contains("dead_s")), "{d:?}");
}

#[test]
fn project_model() {
    let root = fixture("model");
    let p = crate::project::Project::load(&root);
    assert_eq!(p.name, "demo");
    assert_eq!(p.top.as_deref(), Some("top"));
    assert_eq!(p.vhdl_files().len(), 2);
    assert!(p.lpf.is_some() && p.ldc.is_some());
    assert_eq!(p.top_file().map(|f| f.ends_with("src/top.vhd")), Some(true));
    assert_eq!((p.task("build"), p.task("nope")), (Some("echo built"), None));
    assert_eq!(p.target_text(), "LFE5UM5G-85F CABGA381");
    assert!(p.bitstream.as_ref().is_some_and(|b| b.ends_with("build/top.bit")), "where it will be");
    assert!(p.problems.is_empty(), "{:?}", p.problems);
    assert_eq!(crate::project::find_root(&root.join("src")), Some(std::fs::canonicalize(&root).unwrap()));
}

/// Without a file of blox's: vhdl_ls.toml, or only the VHDL there is.
#[test]
fn a_project_needs_no_settings() {
    let root = fixture("plain");
    std::fs::remove_dir_all(root.join(".blox")).unwrap();
    let mut ws = crate::workspace::Workspace::open(&root.join("src"));
    assert_eq!(ws.top_or_guess().as_deref(), Some("top"), "nothing instantiates it");
    assert_eq!(ws.top_file().map(|f| f.ends_with("src/top.vhd")), Some(true));
    // no list of files: those under the folder, builds left out
    std::fs::remove_file(root.join("vhdl_ls.toml")).unwrap();
    std::fs::create_dir_all(root.join("build")).unwrap();
    std::fs::write(root.join("build/copy.vhd"), "entity copy is end entity;\n").unwrap();
    std::fs::create_dir_all(root.join("sim")).unwrap();
    std::fs::write(root.join("sim/bench.vhd"), "entity bench is end entity;\narchitecture a of bench is\nbegin\n  u : entity work.top port map (clk_i => '0', led_o => open, lvds_o => open);\nend architecture;\n").unwrap();
    let mut app = App::new(Some(root.join("src/top.vhd").display().to_string()));
    app.explorer.root = root.clone();
    // :project init writes what is known, and opens it
    cmd(&mut app, "project init");
    let t = std::fs::read_to_string(root.join(".blox/project.toml")).unwrap();
    assert!(t.contains("top = \"top\"\n") && t.contains("lpf = \"constraints/top.lpf\"\n") && t.contains("[tasks]"), "{t}");
    assert!(app.file.as_ref().is_some_and(|f| f.ends_with(".blox/project.toml")));
    let p = app.ws.project.as_ref().expect("a project now");
    assert_eq!(p.top.as_deref(), Some("top"));
    assert_eq!(p.vhdl_files().len(), 3, "{:?}", p.vhdl_files());
    assert!(p.testbenches.len() == 1 && p.testbenches[0].ends_with("sim/bench.vhd"));
    assert!(p.problems.is_empty(), "{:?}", p.problems);
}

/// `build`, `test` and the rest: the commands of `[tasks]`.
#[test]
fn the_tasks_of_a_project_run() {
    let root = fixture("tasks");
    let mut app = App::new(Some(root.join("src/top.vhd").display().to_string()));
    for (c, want) in [("build", "built"), ("test", "tested")] {
        cmd(&mut app, c);
        let t0 = std::time::Instant::now();
        while app.tasks.running().is_some() && t0.elapsed().as_secs() < 10 {
            app.poll_background();
            std::thread::sleep(Duration::from_millis(10));
        }
        app.poll_background();
        let t = app.tasks.last().unwrap();
        assert!(t.status == Some(0) && t.lines.iter().any(|l| l == want), "{c}: {:?}", t.lines);
    }
    // one that is not there: said where it goes
    let n = app.tasks.list.len();
    cmd(&mut app, "clean");
    assert_eq!(app.tasks.list.len(), n);
    assert!(app.msg.as_ref().is_some_and(|m| m.1 && m.0.contains(".blox/project.toml")), "{:?}", app.msg);
    cmd(&mut app, "tasks");
    let labels: Vec<&str> = app.picker.as_ref().unwrap().items.iter().map(|i| i.label.as_str()).collect();
    assert!(labels.contains(&"build") && labels.contains(&"test"), "{labels:?}");
}

#[test]
fn project_problems() {
    let root = fixture("bad");
    let msgs = |text: &str| {
        std::fs::write(root.join(".blox/project.toml"), text).unwrap();
        crate::project::Project::load(&root).problems.iter().map(|x| x.msg.clone()).collect::<Vec<_>>()
    };
    let m = msgs("top = \"top\"\nldc = \"constraints/other.ldc\"\n");
    assert!(m.len() == 1 && m[0].contains("ldc = constraints/other.ldc: not found"), "{m:?}");
    // a key that is not one, and no TOML at all
    let m = msgs("tpo = \"top\"\n");
    assert!(m.len() == 1 && m[0].contains("tpo"), "{m:?}");
    assert!(msgs("top = \n")[0].starts_with(".blox/project.toml: "));
    std::fs::write(root.join("vhdl_ls.toml"), "[libraries.src]\nfiles = [\"src/*.vhd\", \"gone/*.vhd\"]\n").unwrap();
    let m = msgs("top = \"top\"\n");
    assert!(m.iter().any(|m| m.contains("gone/*.vhd matches no file")), "{m:?}");
}

#[test]
fn design_index_resolves_nets() {
    let root = fixture("index");
    let idx = index_of(&root);
    let ports = idx.ports("top").unwrap();
    assert_eq!(ports.len(), 3);
    assert_eq!(ports[1].shape, crate::design::Shape::Vec(3, 0));
    // the range of the module's counter: this instance's generic, the default
    let (unit, sig) = idx.resolve_net("top", "u_blink/cnt[7]").unwrap();
    assert_eq!(unit, "blinky");
    assert_eq!(sig.shape, crate::design::Shape::Vec(7, 0));
    assert!(idx.resolve_net("top", "u_blink/cnt[8]").unwrap_err().contains("no bit 8"));
    assert_eq!(idx.resolve_net("top", "gen_ch[1].u_cnt/cnt[23]").unwrap().1.shape, crate::design::Shape::Vec(23, 0));
    assert!(idx.resolve_net("top", "tick").is_ok());
    assert!(idx.resolve_net("top", "gen_ch[1].u_cnt/cnt[0]").is_ok());
    assert!(idx.resolve_net("top", "u_nope/x").is_err());
    let kids: Vec<String> = idx.net_children("top", "u_blink/").into_iter().map(|(l, _)| l).collect();
    assert!(kids.contains(&"u_blink/cnt".to_string()), "{kids:?}");
    let h = idx.hierarchy("top");
    assert_eq!(h.len(), 3, "{h:?}");
    assert_eq!(idx.instance_paths("top", "blinky"), vec!["u_blink", "gen_ch[0].u_cnt", "gen_ch[1].u_cnt"]);
}

#[test]
fn map_disk_lines_to_compiled() {
    let disk = "entity a is\n  port(x:in std_logic);\nend;\n\narchitecture r of a is\nbegin\nend;\n";
    let compiled = "entity a is\n  port (\n    x : in std_logic\n  );\nend entity a;\n\narchitecture r of a is\nbegin\nend architecture r;\n";
    assert_eq!(crate::app::ide::map_line(disk, 4, 0, compiled), 6);
    assert_eq!(crate::app::ide::map_line(disk, 0, 0, compiled), 0);
    // lines that are there many times: the one it is
    let p = |k: usize| format!("p{k} : process(clk) begin\nif clk = '1' then\nq <= d;\nend if;\nend process;\n");
    let many: String = (0..30).map(p).collect();
    let disk = format!("entity a is end;\narchitecture r of a is\nbegin\n{many}end;\n");
    let doc = crate::doc::Doc { root: crate::import::import(&disk), ..Default::default() };
    let compiled = crate::compile::compile(&doc);
    let of = |text: &str, line: usize| text.lines().take(line + 1).filter(|l| l.contains(": process")).count();
    for (i, _) in disk.lines().enumerate().filter(|(_, l)| *l == "q <= d;") {
        let to = crate::app::ide::map_line(&disk, i, 0, &compiled.text);
        assert_eq!((compiled.lines[to].trim(), of(&compiled.text, to)), ("q <= d;", of(&disk, i)));
    }
}

#[test]
fn instantiate_a_project_entity() {
    let root = fixture("inst");
    let mut app = App::new(Some(root.join("src/top.vhd").display().to_string()));
    let r = find_row(&app, &|b| b.tpl == "signal");
    app.cur.row = r;
    cmd(&mut app, "inst");
    assert!(app.picker.as_ref().map(|p| p.items.iter().any(|i| i.label == "blinky")).unwrap_or(false));
    key(&mut app, KeyCode::Esc);
    let assocs = |app: &App| app.rows.iter().filter(|r| matches!(&app.doc.node(&r.path).kind, crate::doc::NodeKind::Block(b) if b.tpl == "assoc")).count();
    let before = assocs(&app);
    cmd(&mut app, "inst blinky");
    let t = app.compiled.text.clone();
    assert!(t.contains("blinky_inst : entity work.blinky\n    generic map (\n      WIDTH => 24\n    )\n    port map ("), "{t}");
    // the port rows are there to fill in (left out of the output while empty)
    assert_eq!(assocs(&app), before + 4, "the new one's four");
    // the cursor waits on the first actual
    typ(&mut app, "a16\x1b");
    assert!(app.compiled.text.contains("WIDTH => 2416"), "{}", app.compiled.text);
}

#[test]
fn sources_manager_writes_vhdl_ls() {
    let root = fixture("sources");
    // a library module nobody needs
    std::fs::create_dir_all(root.join("libs/lib1/modules/unused/hdl")).unwrap();
    std::fs::write(root.join("libs/lib1/modules/unused/hdl/unused.vhd"), "entity unused is end entity;\n").unwrap();
    let mut app = App::new(Some(root.join("src/top.vhd").display().to_string()));
    cmd(&mut app, "sources");
    let v = app.sources.as_ref().expect("view");
    let labels: Vec<&str> = v.modules.iter().map(|m| m.label.as_str()).collect();
    assert!(labels.contains(&"src") && labels.contains(&"modules/blinky") && labels.contains(&"libs/lib1/modules/unused"), "{labels:?}");
    assert_eq!(v.needed.len(), 2);
    screen(&mut app, 150, 40);
    key(&mut app, KeyCode::Char('a'));
    key(&mut app, KeyCode::Char('w'));
    let t = std::fs::read_to_string(root.join("vhdl_ls.toml")).unwrap();
    assert!(t.contains("\"src/*.vhd\"") && t.contains("\"modules/blinky/hdl/*.vhd\"") && !t.contains("unused"), "{t}");
    // one file pattern per line
    assert!(t.lines().any(|l| l.trim() == "\"src/*.vhd\","), "{t}");
    assert!(!t.lines().any(|l| l.contains("Top/hdl") && l.contains("blinky")), "{t}");
    assert!(t.parse::<toml::Value>().is_ok());
    key(&mut app, KeyCode::Char('q'));
    assert!(app.sources.is_none());
}

#[test]
fn paths_complete_in_text_files() {
    let root = fixture("paths");
    std::fs::write(root.join("notes.txt"), "").unwrap();
    let mut app = App::new(Some(root.join("notes.txt").display().to_string()));
    assert_eq!(app.doc.lang, Lang::Text);
    typ(&mut app, "Go\nmo");
    let p = app.popup.as_ref().expect("popup");
    assert_eq!(p.items[0].0, "modules/");
    key(&mut app, KeyCode::Tab);
    let p = app.popup.as_ref().expect("popup after a folder");
    assert_eq!(p.items[0], ("modules/blinky/".to_string(), "module (hdl/)".to_string()));
}

#[test]
fn lsp_navigation() {
    let root = fixture("lspnav");
    let mut app = App::new(Some(root.join("src/top.vhd").display().to_string()));
    // the project analysed once
    let t0 = std::time::Instant::now();
    while app.project_files == 0 && t0.elapsed().as_secs() < 60 {
        app.poll_background();
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    // gd on the entity of an instance: the other file
    let r = find_row(&app, &|b| b.tpl == "instance");
    app.cur.row = r;
    app.cur.field = 1;
    app.cur.ch = 0;
    typ(&mut app, "gd");
    lsp_wait(&mut app);
    assert_eq!(app.file.as_ref().map(|f| f.ends_with("blinky.vhd")), Some(true), "{:?}", app.msg);
    // gi on the entity: its architecture
    let r = find_row(&app, &|b| b.tpl == "entity");
    app.cur.row = r;
    app.cur.field = 0;
    app.cur.ch = 0;
    typ(&mut app, "gi");
    lsp_wait(&mut app);
    let p = app.picker.as_ref().map(|p| p.items.len()).unwrap_or(0);
    let on_arch = app.row().map(|r| matches!(&app.doc.node(&r.path).kind, crate::doc::NodeKind::Block(b) if b.tpl == "architecture")).unwrap_or(false);
    assert!(p == 1 || on_arch, "{:?}", app.msg);
    key(&mut app, KeyCode::Esc);
    // gK (hover; K moves the row now) and gr on a signal
    let r = find_row(&app, &|b| b.tpl == "signal");
    app.cur.row = r;
    app.cur.field = 0;
    app.cur.ch = 0;
    typ(&mut app, "gK");
    lsp_wait(&mut app);
    assert!(app.msg.as_ref().map(|m| m.0.to_lowercase().contains("cnt")).unwrap_or(false), "{:?}", app.msg);
    typ(&mut app, "gr");
    lsp_wait(&mut app);
    let p = app.picker.as_ref().expect("references");
    assert!(p.items.len() >= 3, "{:?}", p.items.iter().map(|i| &i.label).collect::<Vec<_>>());
}

#[test]
fn space_space_finds_files() {
    let root = fixture("find");
    let mut app = App::new(Some(root.join("src/top.vhd").display().to_string()));
    key(&mut app, KeyCode::Char(' '));
    key(&mut app, KeyCode::Char(' '));
    let p = app.picker.as_ref().expect("file finder");
    assert!(p.fuzzy && p.title.starts_with("find a file"));
    // letters in order
    typ(&mut app, "blnk");
    let p = app.picker.as_ref().unwrap();
    let vis = p.visible();
    assert_eq!(p.items[vis[0]].label, "blinky.vhd");
    // a path word narrows too
    for _ in 0..4 {
        key(&mut app, KeyCode::Backspace);
    }
    typ(&mut app, "top lp");
    let p = app.picker.as_ref().unwrap();
    let vis = p.visible();
    assert_eq!(p.items[vis[0]].label, "top.lpf", "{:?}", vis.iter().map(|&i| &p.items[i].label).collect::<Vec<_>>());
    key(&mut app, KeyCode::Enter);
    assert_eq!(app.doc.lang, Lang::Lpf);
}

#[test]
fn grep_in_the_project() {
    let root = fixture("grep");
    std::fs::write(root.join("src/extra.vhd"), "-- nothing here\n-- the Magic_Word is here\n").unwrap();
    std::fs::create_dir_all(root.join("Build/demo")).unwrap();
    std::fs::write(root.join("Build/demo/out.vhd"), "magic_word in a build: skipped\n").unwrap();
    let mut app = App::new(Some(root.join("src/top.vhd").display().to_string()));
    // ␣/ opens the command line with :grep
    typ(&mut app, " /");
    assert_eq!(app.mode, crate::app::Mode::Command);
    assert_eq!(app.cmdline, "grep ");
    typ(&mut app, "magic_word\n");
    let p = app.picker.as_ref().expect("matches");
    assert_eq!(p.items.len(), 1, "Build/ skipped: {:?}", p.items.iter().map(|i| &i.detail).collect::<Vec<_>>());
    assert_eq!(p.items[0].detail, "src/extra.vhd:2");
    // smart case: a capital letter makes it exact
    app.picker = None;
    cmd(&mut app, "grep MAGIC_WORD");
    assert!(app.picker.is_none() && app.msg.as_ref().unwrap().0.contains("not found"), "{:?}", app.msg);
    // Enter goes there
    cmd(&mut app, "grep Magic_Word");
    key(&mut app, KeyCode::Enter);
    assert!(app.file.as_ref().map(|f| f.ends_with("extra.vhd")).unwrap_or(false));
}

#[test]
fn sources_view_pages_with_ctrl_d_u() {
    let root = fixture("srcpage");
    let mut app = App::new(Some(root.join("src/top.vhd").display().to_string()));
    cmd(&mut app, "sources");
    screen(&mut app, 160, 40);
    let checked = |app: &App| app.sources.as_ref().unwrap().modules.iter().map(|m| m.checked).collect::<Vec<_>>();
    let before = checked(&app);
    let n = app.sources.as_ref().unwrap().modules.len();
    assert!(n >= 2, "{n}");
    let ctrl = |app: &mut App, c: char| app.on_key(KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL));
    ctrl(&mut app, 'd');
    let v = app.sources.as_ref().unwrap();
    assert_eq!(v.sel, n - 1);
    assert!(!v.dirty, "^d changed the selection");
    assert_eq!(checked(&app), before);
    ctrl(&mut app, 'u');
    assert_eq!(app.sources.as_ref().unwrap().sel, 0);
    assert_eq!(checked(&app), before);
}

#[test]
fn ports_without_a_pin_are_flagged_in_the_top() {
    let root = fixture("pinwarn");
    let mut app = App::new(Some(root.join("src/top.vhd").display().to_string()));
    app.merge_diags();
    let warns: Vec<String> = app.diags.iter().filter(|d| d.msg.contains("no LOCATE")).map(|d| d.msg.clone()).collect();
    assert!(warns.iter().any(|m| m.starts_with("led_o[1–3] have no pin: no LOCATE in constraints/top.lpf")), "{warns:?}");
    assert!(warns.iter().any(|m| m.starts_with("lvds_o has no pin")), "{warns:?}");
    // on the port's row
    let d = app.diags.iter().find(|d| d.msg.starts_with("lvds_o")).unwrap();
    assert!(app.compiled.text.lines().nth(d.line as usize).unwrap().contains("lvds_o"), "{}", app.compiled.text);
    // another file of the project: nothing
    let mut other = App::new(Some(root.join("modules/blinky/hdl/blinky.vhd").display().to_string()));
    other.merge_diags();
    assert!(!other.diags.iter().any(|d| d.msg.contains("no LOCATE")));
}

/// One more file in vhdl_ls.toml: the rest stays as it is written.
#[test]
fn a_file_is_added_to_the_library() {
    let d = tmpdir("lib-add");
    let f = d.join("vhdl_ls.toml");
    let add = |t: &str| {
        std::fs::write(&f, t).unwrap();
        crate::project::add_library_file(&f, "src", "b/*.vhd").map(|t| t.unwrap_or("none".into()))
    };
    let lines = "# mine\nstandard = \"2008\"\n[libraries]\nsrc.files = [\n  # the top\n  \"top/*.vhd\",\n  \"a/*.vhd\", # used\n]\nother.files = []\n";
    assert_eq!(add(lines).unwrap(), lines.replace("  \"a/*.vhd\", # used\n", "  \"a/*.vhd\", # used\n  \"b/*.vhd\",\n"));
    assert_eq!(add("[libraries.src]\nfiles = [\"a.vhd\"]\n").unwrap(), "[libraries.src]\nfiles = [\"a.vhd\", \"b/*.vhd\"]\n");
    assert_eq!(add("[libraries.src]\nfiles = []\n").unwrap(), "[libraries.src]\nfiles = [\"b/*.vhd\"]\n");
    // no such library, no file, not TOML
    assert_eq!(add("[libraries.other]\nfiles = []\n").unwrap(), "none");
    assert!(add("[libraries.src\n").is_err());
    std::fs::remove_file(&f).unwrap();
    assert_eq!(crate::project::add_library_file(&f, "src", "x").unwrap(), None);
}
