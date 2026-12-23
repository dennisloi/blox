//! `:simulate`: the files a testbench needs, the commands, the waveform.

use super::*;
use crate::order::{needed, File, Files};
use std::path::{Path, PathBuf};
use std::time::Instant;

fn ordered(files: &[(&str, &str)], libraries: &[(&str, &str, &str)], top: &str) -> Vec<String> {
    let text = |f: &Path| files.iter().map(|x| (x.0, x.1)).chain(libraries.iter().map(|x| (x.1, x.2))).find(|x| Path::new(x.0) == f).map(|x| x.1.to_string());
    let own = files.iter().map(|f| PathBuf::from(f.0)).collect();
    let libraries = libraries.iter().map(|(l, f, _)| (l.to_string(), vec![PathBuf::from(f)])).collect();
    let all: Vec<File> = needed(&Files { own, libraries, text: &text }, top, "lib");
    all.iter().map(|f| format!("{}:{}", f.library, f.path.display())).collect()
}

#[test]
fn the_files_a_testbench_needs_in_their_order() {
    let files = [
        ("tb.vhd", "library lib; use lib.p.all;\nentity tb is end;\narchitecture a of tb is begin u : entity lib.top port map (x => open); end;"),
        ("other.vhd", "entity other is end;\narchitecture a of other is begin end;"),
        ("top_rtl.vhd", "architecture rtl of top is\ncomponent leaf is port (x : in bit); end component;\nbegin\n-- u : entity work.other;\nu : leaf port map (x => x); v : prim port map (y => x);\nend;"),
        ("leaf.vhd", "use work.q.all; entity leaf is port (x : in bit); end; architecture a of leaf is begin end;"),
        ("top.vhd", "use work.p.all; entity top is port (x : in bit); end;"),
        ("p_body.vhd", "library lib; use lib.q.all; package body p is end package body;"),
        ("p.vhd", "package p is constant s : string := \"work.other\"; end package p;"),
        ("q.vhd", "library vend; use vend.parts.all; package q is end;"),
    ];
    let vendor = [("vend", "vend.vhd", "package parts is end; entity prim is end;")];
    let o = ordered(&files, &vendor, "tb");
    assert_eq!(o, ["lib:p.vhd", "vend:vend.vhd", "lib:q.vhd", "lib:p_body.vhd", "lib:top.vhd", "lib:top_rtl.vhd", "lib:tb.vhd", "lib:leaf.vhd"], "{o:?}");
    assert!(ordered(&files, &vendor, "nothing").is_empty());
    // a file that needs itself, two that need each other
    let round = [("a.vhd", "package a is end; use work.b.all; package body a is end;"), ("b.vhd", "use work.a.all; package b is end;")];
    assert_eq!(ordered(&round, &[], "b").len(), 2);
    // its library is what it calls it
    let named = |t: &str| crate::order::library_named(t, &[("vend".into(), vec![])]);
    assert_eq!(named("library ieee, vend, src_lib; use ieee.std_logic_1164.all; use vend.parts.all; u : entity src_lib.x;").as_deref(), Some("src_lib"));
    assert_eq!(named("u : entity work.x; r.valid <= '1';"), None);
}

#[test]
fn the_commands_of_both_simulators() {
    use crate::sim::{time, Config, Run, Simulator, Tool};
    assert_eq!(["10 us", "1ms", "3 s", "us", "5", "4 parsecs"].map(|t| time(t)), [Some("10us".into()), Some("1ms".into()), Some("3sec".into()), None, None, None]);
    let files = vec![File { library: "v".into(), path: "/v/a b.vhd".into() }, File { library: "l".into(), path: "/x.vhd".into() }, File { library: "l".into(), path: "/tb.vhd".into() }];
    let config = Config { options: "-Wno-hide".into(), ..Default::default() };
    for (tool, exe) in [(Tool::Ghdl, "/bin/ghdl"), (Tool::Nvc, "/bin/nvc")] {
        let simulator = Simulator { tool, exe: exe.into() };
        let run = Run { simulator: &simulator, top: "tb", library: "l", files: files.clone(), dir: Path::new("/p/.blox/sim/tb"), stop: "1ms", config: &config };
        let s = run.script();
        assert!(s.contains("--stop-time=1ms") && s.contains("-Wno-hide") && s.contains("'/v/a b.vhd'"), "{s}");
        assert_eq!(s.matches(" -a ").count(), 2, "one for each library: {s}");
        assert_eq!(run.wave().file_name().unwrap(), if tool == Tool::Ghdl { "wave.ghw" } else { "wave.vcd" });
        let v = run.vunit();
        assert!(v.contains("vu.library(\"l\").add_source_file(\"/tb.vhd\")") && v.contains("vu.main()"), "{v}");
    }
}

#[test]
fn what_a_running_simulation_reports() {
    use crate::tasks::{parse_line, MSev};
    let of = |l: &str| parse_line(l, 0).map(|m| (m.sev, m.line, m.msg, m.tool)).unwrap();
    let sim = || "simulation".to_string();
    assert_eq!(of("a_tb.vhd:4:31:@3ns:(report note): hello"), (MSev::Info, 3, "hello (3ns)".into(), sim()));
    assert_eq!(of("a_tb.vhd:4:47:@3ns:(assertion error): bad: value"), (MSev::Error, 3, "bad: value (3ns)".into(), sim()));
    assert_eq!(of("a_tb.vhd:4:145:@4ns:(report failure): stop").0, MSev::Error);
    assert_eq!(of("a_tb.vhd:4:31: note: 3ns+0: hello"), (MSev::Info, 3, "3ns+0: hello".into(), sim()));
    assert_eq!(of("a_tb.vhd:4:145: failure: 4ns+0: stop").0, MSev::Error);
    assert_eq!(of("bad.vhd:1:47: error: no visible declaration for Y"), (MSev::Error, 0, "no visible declaration for Y".into(), String::new()));
}

/// A project with tests/data/blinky.vhd and its testbench.
fn blinky(name: &str) -> PathBuf {
    let root = tmpdir(name);
    let data = data(name);
    for (f, d) in [("blinky.vhd", "hdl"), ("blinky_tb.vhd", "sim")] {
        std::fs::create_dir_all(root.join(d)).unwrap();
        std::fs::copy(data.join(f), root.join(d).join(f)).unwrap();
    }
    std::fs::create_dir_all(root.join(".blox")).unwrap();
    std::fs::write(root.join(".blox/project.toml"), "top = \"blinky\"\n").unwrap();
    root
}

fn finish(app: &mut App) {
    let from = Instant::now();
    while app.tasks.running().is_some() {
        assert!(from.elapsed().as_secs() < 60, "{:?}", app.tasks.last().map(|t| &t.lines));
        app.poll_background();
        std::thread::sleep(Duration::from_millis(20));
    }
    app.poll_background();
}

/// These run where there is a simulator.
fn no_simulator() -> bool {
    let none = crate::sim::find(None).is_err();
    if none {
        eprintln!("skipped: neither GHDL nor NVC here");
    }
    none
}

#[test]
fn a_simulation_runs_and_its_waveform_opens() {
    if no_simulator() {
        return;
    }
    let root = blinky("simulate");
    let mut app = App::new(Some(root.join("hdl/blinky.vhd").display().to_string()));
    cmd(&mut app, "simulate");
    assert!(app.tasks.running().is_some(), "{:?}", app.msg);
    finish(&mut app);
    let log = app.tasks.last().unwrap().lines.join("\n");
    let w = app.wave.as_ref().unwrap_or_else(|| panic!("{log}"));
    assert_eq!(w.data.time(w.data.samples.len() - 1).unwrap(), "240 ns", "{log}");
    assert!(log.contains("the end"), "{log}");
    assert!(app.msg.as_ref().is_some_and(|m| !m.1), "{:?}", app.msg);
    // git does not see any of it
    assert_eq!(std::fs::read_to_string(root.join(".blox/sim/.gitignore")).unwrap(), "*\n");
    // again, for less long, with the waveform closed: it stays closed and is
    // the new one, at the time it was
    typ(&mut app, "nnnnnnnnnnnn");
    let at = |w: &crate::app::waveview::WaveView| w.data.time(w.cursor).unwrap();
    let before = at(app.wave.as_ref().unwrap());
    typ(&mut app, "q");
    cmd(&mut app, "simulate 100 ns");
    finish(&mut app);
    assert!(app.wave.is_none());
    assert!(app.msg.as_ref().unwrap().0.contains("stopped at 100ns"), "{:?}", app.msg);
    let w = app.wave_kept.as_ref().unwrap();
    assert_eq!((at(w), w.data.time(w.data.samples.len() - 1).unwrap()), (before, "100 ns".into()));
}

#[test]
fn a_check_that_fails_is_where_the_waveform_opens() {
    if no_simulator() {
        return;
    }
    let root = blinky("simfail");
    let tb = root.join("sim/blinky_tb.vhd");
    let t = std::fs::read_to_string(&tb).unwrap().replace("wait for 200 ns;", "wait for 50 ns;\n    assert q_s = \"1111\" report \"not all ones\" severity error;\n    wait for 150 ns;");
    std::fs::write(&tb, t).unwrap();
    // two files of the same name, in their own folders
    std::fs::create_dir_all(root.join("hdl/sub")).unwrap();
    std::fs::write(root.join("hdl/sub/blinky.vhd"), "package spare is\nend package spare;\n").unwrap();
    let f = root.join("hdl/blinky.vhd");
    let text = std::fs::read_to_string(&f).unwrap();
    std::fs::write(&f, format!("use work.spare.all;\n{text}")).unwrap();
    let mut app = App::new(Some(tb.display().to_string()));
    cmd(&mut app, "simulate");
    finish(&mut app);
    let log = app.tasks.last().unwrap().lines.join("\n");
    let w = app.wave.as_ref().unwrap_or_else(|| panic!("{log}"));
    let (t, end) = (w.data.time(w.cursor).unwrap(), w.data.samples.len());
    assert_eq!(t, "90 ns", "the last change before 92 ns: {end} {log}");
    assert!(app.msg.as_ref().is_some_and(|m| m.1 && m.0.contains("not all ones")), "{:?}", app.msg);
    // one that does not compile: no waveform, the message on its line
    app.wave = None;
    std::fs::write(&f, text.replace("cnt_s + 1", "cnt_s + nothing_s")).unwrap();
    cmd(&mut app, "simulate");
    finish(&mut app);
    assert!(app.wave.is_none());
    let t = app.tasks.last().unwrap();
    assert!(t.messages.iter().any(|m| m.file.as_ref().is_some_and(|f| f.ends_with("hdl/blinky.vhd")) && m.msg.to_ascii_lowercase().contains("nothing_s")), "{:?}", t.lines);
}

#[test]
fn without_a_testbench_it_says_how_to_make_one() {
    let root = blinky("simnone");
    std::fs::remove_file(root.join("sim/blinky_tb.vhd")).unwrap();
    let mut app = App::new(Some(root.join("hdl/blinky.vhd").display().to_string()));
    cmd(&mut app, "simulate");
    assert!(app.tasks.list.is_empty() && app.msg.as_ref().unwrap().0.contains("␣BT"), "{:?}", app.msg);
    cmd(&mut app, "simulate no_such_tb");
    assert!(app.msg.as_ref().unwrap().0.contains("no entity no_such_tb"), "{:?}", app.msg);
}

#[test]
fn a_testbench_of_vunit_is_run_by_vunit() {
    let python = || std::process::Command::new("python3").args(["-c", "import vunit"]).output().is_ok_and(|o| o.status.success());
    if no_simulator() || !python() {
        eprintln!("skipped: no VUnit here");
        return;
    }
    let root = blinky("simvunit");
    let tb = root.join("sim/blinky_tb.vhd");
    let t = std::fs::read_to_string(&tb).unwrap();
    let t = t.replace("use std.env.all;", "library vunit_lib;\ncontext vunit_lib.vunit_context;").replace("entity blinky_tb is\n", "entity blinky_tb is\n  generic (runner_cfg : string);\n");
    let t = t.replace("    wait for 22 ns;", "    test_runner_setup(runner, runner_cfg);\n    while test_suite loop\n    wait for 22 ns;\n    if run(\"counts\") then\n      wait for 10 ns;\n    elsif run(\"fails\") then\n      wait for 30 ns;\n      check(false, \"it does\");\n    end if;");
    let t = t.replace("    report \"the end\";\n    finish;", "    end loop;\n    test_runner_cleanup(runner);");
    std::fs::write(&tb, t).unwrap();
    let mut app = App::new(Some(root.join("hdl/blinky.vhd").display().to_string()));
    cmd(&mut app, "simulate");
    finish(&mut app);
    let log = app.tasks.last().unwrap().lines.join("\n");
    if crate::sim::find(None).unwrap().tool == crate::sim::Tool::Nvc {
        assert!(app.wave.is_some(), "{log}");
        return;
    }
    // a waveform for each test, the one that failed first
    let p = app.picker.as_ref().unwrap_or_else(|| panic!("{:?} {log}", app.msg));
    let names: Vec<(&str, Option<&str>)> = p.items.iter().map(|i| (i.label.rsplit('.').next().unwrap(), i.tag)).collect();
    assert_eq!(names, [("fails", Some("FAIL")), ("counts", None)], "{log}");
    key(&mut app, KeyCode::Enter);
    assert!(app.wave.as_ref().is_some_and(|w| w.data.signals.iter().any(|s| s.0.ends_with("dut/state_s"))), "{:?}", app.msg);
}
