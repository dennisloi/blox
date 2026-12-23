//! `:extract` and `:inline`: with a simulator, that it still does the same.

use super::*;

fn on(app: &mut App, at: &str) -> usize {
    app.rows.iter().position(|r| r.kind == crate::doc::RowKind::Header && app.compiled.map.get(&r.id).is_some_and(|m| app.compiled.lines[m.header as usize].trim().starts_with(at))).unwrap_or_else(|| panic!("no {at}\n{}", app.compiled.text))
}

/// A project of the test data with `parts.vhd`, and one of its files open.
fn project(tag: &str, file: &str) -> (std::path::PathBuf, App) {
    let d = data(tag);
    std::fs::create_dir_all(d.join(".blox")).unwrap();
    std::fs::write(d.join(".blox/project.toml"), "top = \"blinky\"\n").unwrap();
    std::fs::write(d.join("parts.vhd"), include_str!("data/parts.vhd")).unwrap();
    std::fs::write(d.join("lane.vhd"), include_str!("data/lane.vhd")).unwrap();
    std::fs::write(d.join("parts_tb.vhd"), include_str!("data/parts_tb.vhd")).unwrap();
    let app = App::new(Some(d.join(file).display().to_string()));
    (d, app)
}

/// `:extract name` of the rows from `a` to `b`.
fn extract(app: &mut App, a: &str, b: &str, name: &str) -> (String, bool) {
    app.cur.row = on(app, a);
    typ(app, "V");
    app.cur.row = on(app, b);
    cmd(app, &format!("extract {name}"));
    assert!(app.visual_anchor.is_none());
    app.msg.clone().unwrap()
}

/// What a testbench reports, all files of the folder analysed; None without
/// a simulator.
fn run(d: &Path, top: &str) -> Option<String> {
    let ghdl = crate::tasks::program("ghdl")?;
    let go = |args: &[String]| {
        let o = std::process::Command::new(&ghdl).args(args).current_dir(d).output().unwrap();
        (o.status.success(), format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr)))
    };
    let mut files: Vec<PathBuf> = std::fs::read_dir(d).unwrap().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "vhd")).collect();
    files.sort();
    let names = files.iter().map(|f| f.file_name().unwrap().to_string_lossy().to_string());
    let text = |f: &str| std::fs::read_to_string(d.join(f)).unwrap();
    let (ok, said) = go(&["-i", "--std=08"].map(String::from).into_iter().chain(names.clone()).collect::<Vec<_>>());
    assert!(ok, "{said}");
    let (ok, said) = go(&["-m", "--std=08", top].map(String::from));
    assert!(ok, "{said}\n{}", names.filter(|n| !n.ends_with("_tb.vhd")).map(|n| text(&n)).collect::<String>());
    let (_, said) = go(&["-r", "--std=08", top, "--stop-time=2100ns"].map(String::from));
    std::fs::remove_file(d.join("work-obj08.cf")).ok();
    Some(said.lines().filter_map(|l| l.split("report note): ").nth(1).or(l.split("(report note): ").nth(1))).collect::<Vec<_>>().join("\n"))
}

#[test]
fn a_part_of_an_architecture_is_a_module_and_back() {
    let (d, mut app) = project("extract", "blinky.vhd");
    let was = app.compiled.text.clone();
    let (msg, bad) = extract(&mut app, "main :", "busy_s ", "counter");
    assert!(!bad && msg.starts_with("counter.vhd: 5 ports, 1 generic, 5 declarations went along"), "{msg}");
    // what is left, and the instance in it
    let t = &app.compiled.text;
    assert!(t.contains("  u_counter : entity work.counter\n    generic map (\n      LAST => LAST\n    )\n    port map (\n      clk_i => clk_i,\n      rst_i => rst_i,\n      en_i  => en_i,\n      q_o   => q_o,\n      cnt_o => cnt_s\n    );"), "{t}");
    assert!(!t.contains("state_t") && !t.contains("busy_s") && t.contains("rows_t") && t.contains("signal cnt_s "), "{t}");
    // the module: `cnt_s` is read in it too, so it stays a signal
    let m = std::fs::read_to_string(d.join("counter.vhd")).unwrap();
    assert!(m.contains("entity counter is\n  generic (\n    LAST : natural := 5\n  );") && m.contains("cnt_o : out   unsigned(3 downto 0)\n") && m.contains("cnt_o <= cnt_s;") && m.contains("signal cnt_s "), "{m}");
    // in its place again
    app.cur.row = on(&mut app, "u_counter");
    cmd(&mut app, "inline");
    assert_eq!(app.msg.clone().unwrap().0, "counter is in its place · nothing else uses it · u undoes it");
    let statements = |t: &str| t[t.find("\nbegin\n").unwrap()..].split_whitespace().collect::<Vec<_>>().join(" ");
    assert_eq!(statements(&app.compiled.text), statements(&was));
    typ(&mut app, "uu");
    assert_eq!(app.compiled.text, was);
}

#[test]
fn it_still_does_the_same() {
    let (d, mut app) = project("same", "parts.vhd");
    let Some(want) = run(&d, "parts_tb") else { return };
    assert!(want.lines().count() == 100 && want.contains("any '1'"), "{want}");
    // the process with a constant, a type and a function; what is driven
    // through a slice stays
    let (msg, bad) = extract(&mut app, "count :", "out_o <=", "judge");
    assert!(!bad, "{msg}");
    let m = std::fs::read_to_string(d.join("judge.vhd")).unwrap();
    assert!(m.contains("attribute keep of hits_s") && m.contains("function any") && m.contains("LANES : natural\n") && m.contains("next_o  : out   unsigned(W - 1 downto 0)") || m.contains("next_v "), "{m}");
    cmd(&mut app, "wa");
    assert_eq!(run(&d, "parts_tb").unwrap(), want, "{m}");
    // from inside a generate: its index is a generic
    let (msg, bad) = extract(&mut app, "u_lane", "sum_s(i", "strip");
    assert!(!bad, "{msg}");
    cmd(&mut app, "wa");
    let m = std::fs::read_to_string(d.join("strip.vhd")).unwrap();
    assert!(m.contains("i : natural") || m.contains("i     : natural"), "{m}");
    assert_eq!(run(&d, "parts_tb").unwrap(), want, "{m}\n{}", app.compiled.text);
    // and all of it back, one after the other
    for unit in ["u_strip", "u_lane", "u_judge"] {
        app.cur.row = on(&mut app, unit);
        cmd(&mut app, "inline");
        assert!(!app.msg.as_ref().unwrap().1, "{:?}", app.msg);
        cmd(&mut app, "wa");
        // (a part of a signal is another name for it, not a signal of its own)
        assert!(unit != "u_lane" || app.compiled.text.contains("alias data_i ") && app.compiled.text.contains("signal on_i "), "{}", app.compiled.text);
        assert_eq!(run(&d, "parts_tb").unwrap(), want, "{unit}\n{}", app.compiled.text);
    }
    assert!(!app.compiled.text.contains("entity work."), "{}", app.compiled.text);
    // the whole of it in the testbench
    cmd(&mut app, "w");
    app.open_file(&d.join("parts_tb.vhd").display().to_string());
    app.cur.row = on(&mut app, "dut");
    cmd(&mut app, "inline");
    assert!(!app.msg.as_ref().unwrap().1, "{:?}", app.msg);
    cmd(&mut app, "wa");
    assert_eq!(run(&d, "parts_tb").unwrap(), want, "{}", app.compiled.text);
}

#[test]
fn what_cannot_be_a_module_is_said() {
    let (_, mut app) = project("cannot", "blinky.vhd");
    // the state would be a port
    assert_eq!(extract(&mut app, "main :", "main :", "fsm"), ("a port would be of state_t, which is declared in the architecture: select what uses it too, or put it in a package".into(), true));
    assert_eq!(extract(&mut app, "pair_s.valid", "pair_s.valid", "half"), ("pair_s is driven in the selection and outside of it".into(), true));
    assert_eq!(extract(&mut app, "main :", "busy_s", "blinky").0, "there is an entity blinky already");
    assert_eq!(extract(&mut app, "main :", "busy_s", "2nd").0, "2nd is no name for an entity");
    assert!(extract(&mut app, "signal cnt_s", "signal cnt_s", "x").0.starts_with("no statements of an architecture selected"));
    // the name is asked for, the selection stays
    app.cur.row = on(&mut app, "echo_gen");
    typ(&mut app, "V cx");
    assert_eq!(app.mode, Mode::Command);
    typ(&mut app, "echo");
    key(&mut app, KeyCode::Enter);
    assert!(app.compiled.text.contains("u_echo : entity work.echo\n    port map (\n      cnt_i => cnt_s\n    );"), "{:?}\n{}", app.msg, app.compiled.text);
    app.cur.row = 0;
    cmd(&mut app, "inline");
    assert_eq!(app.msg.clone().unwrap().0, "no instance here");
}

/// `m` in a `top` that has `connected` in its port map.
fn inlined(entity: &str, body: &str, connected: &str) -> (App, String, bool) {
    let mut app = fresh();
    let text = format!("library ieee;\nuse ieee.std_logic_1164.all;\n\nentity m is\n{entity}\nend entity m;\n\narchitecture rtl of m is\n{body}\nend architecture rtl;\n\nlibrary ieee;\nuse ieee.std_logic_1164.all;\n\nentity top is\n  port (a, b : in std_logic; w : in std_logic_vector(7 downto 0); q : out std_logic);\nend entity top;\n\narchitecture rtl of top is\n  signal s, x : std_logic;\nbegin\n  one : entity work.m {connected};\nend architecture rtl;\n");
    app.doc.root = crate::import::import(&text);
    app.file = Some("/x/top.vhd".into());
    app.force_refresh();
    key(&mut app, KeyCode::Esc);
    app.cur.row = on(&mut app, "one : entity");
    cmd(&mut app, "inline");
    let (msg, bad) = app.msg.clone().unwrap();
    let t = app.compiled.text.clone();
    (app, if bad { msg } else { t[t.find("rtl of top").unwrap()..].split_whitespace().collect::<Vec<_>>().join(" ") }, bad)
}

#[test]
fn what_is_connected_goes_where_the_ports_were() {
    let ports = "  generic (N : natural := 2);\n  port (a : in std_logic; b : in std_logic := '1'; c : in std_logic_vector(N - 1 downto 0) := \"00\"; q : out std_logic);";
    let body = "  signal s : std_logic;\nbegin\n  s <= a and b and c(0);\n  one : process (s) is\n  begin\n    q <= s;\n  end process one;";
    // swapped names, a default, a name in use, a part of a vector
    let (_, t, bad) = inlined(ports, body, "port map (a => b, b => a, c => w(4 downto 3), q => q)");
    assert!(!bad && t.contains("constant N : natural := 2;") && t.contains("alias c : std_logic_vector(N - 1 downto 0) is w(4 downto 3);") && t.contains("signal one_s : std_logic;"), "{t}");
    assert!(t.contains("one_s <= b and a and c(0); one : process (one_s) is begin q <= one_s; end process one;"), "{t}");
    // by place, an expression, nothing at an input with a default
    let (_, t, _) = inlined(ports, body, "generic map (N => 4) port map (a and b, open, w(7 downto 4), x)");
    assert!(t.contains("constant N : natural := 4;") && t.contains("signal one_a : std_logic;") && t.contains("constant one_b : std_logic := '1';") && t.contains("one_a <= a and b;") && t.contains("x <= one_s;"), "{t}");
    // in parts
    let (_, t, _) = inlined(ports, body, "port map (a => a, c(0) => b, c(1) => a, q => open)");
    assert!(t.contains("signal c : std_logic_vector(N - 1 downto 0)") && t.contains("c(0) <= b; c(1) <= a;") && t.contains("signal one_q : std_logic;"), "{t}");
    // what cannot be
    assert_eq!(inlined(ports, body, "port map (b => b, q => q)").1, "m: the input a is not connected");
    assert_eq!(inlined(ports, body, "port map (a => a, z => b)").1, "m: z is no port of m (or goes through a conversion)");
    assert_eq!(inlined("  port (v : in std_logic_vector);", "begin", "port map (v => w and w)").1, "m: how wide v is follows from w and w: connect a signal");
}

/// `body` in the architecture of a `top`, its row with `at` extracted to `m`.
fn extracted(body: &str, at: &str) -> (App, String, bool) {
    let mut app = fresh();
    let text = format!("library ieee;\nuse ieee.std_logic_1164.all;\n\nentity top is\n  port (a : in std_logic; q : out std_logic);\nend entity top;\n\narchitecture rtl of top is\n  signal s, x : std_logic;\n{body}\nend architecture rtl;\n");
    app.doc.root = crate::import::import(&text);
    app.file = Some("/x/top.vhd".into());
    app.force_refresh();
    key(&mut app, KeyCode::Esc);
    app.cur.row = on(&mut app, at);
    cmd(&mut app, "extract m");
    let (msg, bad) = app.msg.clone().unwrap();
    (app, msg, bad)
}

#[test]
fn an_entity_that_is_not_known_goes_along_only_if_the_direction_is_sure() {
    let one = "  attribute loc : string;\n  attribute loc of one : label is \"R1\";\nbegin\n  one : entity work.gone port map (i => a, o => s);\n";
    // nothing says whether s comes out of `one` or goes in
    let (_, msg, bad) = extracted(&format!("{one}  two : entity work.lost port map (i => s, o => q);"), "one : entity");
    assert!(bad && msg.contains("whether s goes in or out is not known") && msg.contains("gone is not in the project"), "{msg}");
    // here something else drives it
    let (app, msg, bad) = extracted(&format!("{one}  s <= a;\n  q <= s;"), "one : entity");
    assert!(!bad, "{msg}");
    // what is said about the instance's label goes with it
    assert!(!app.compiled.text.contains("of one : label"), "{}", app.compiled.text);
    // and a module without ports is none
    let (_, msg, bad) = extracted("begin\n  assert false report \"hello\";\n  q <= a;", "assert false");
    assert!(bad && msg.contains("nothing goes in or out"), "{msg}");
}
