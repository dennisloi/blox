//! What a build reached: nextpnr's report, the lists, the slack on the rows,
//! and one build next to another.

use super::*;
use crate::app::picker::PickAct;
use crate::results::{Build, Results};

const TOP: &str = "library ieee;
use ieee.std_logic_1164.all;
use ieee.numeric_std.all;

entity top is
  port (
    clk : in std_logic;
    q_o : out std_logic
  );
end entity top;

architecture rtl of top is
  signal go_s : std_logic;
  signal sum_s : unsigned(7 downto 0);
begin
  main : process (clk) is
    variable cnt_v : unsigned(7 downto 0);
  begin
    if rising_edge(clk) then
      cnt_v := cnt_v + 1;
      sum_s <= sum_s + cnt_v;
      go_s <= cnt_v(7);
    end if;
  end process main;
  lanes : for i in 0 to 1 generate
    u_lane : entity work.lane
      port map (
        clk => clk,
        go_i => go_s,
        q_o => open
      );
  end generate lanes;
  q_o <= sum_s(7);
end architecture rtl;
";

const LANE: &str = "library ieee;
use ieee.std_logic_1164.all;

entity lane is
  port (
    clk : in std_logic;
    go_i : in std_logic;
    q_o : out std_logic
  );
end entity lane;

architecture rtl of lane is
  signal last_s : std_logic;
begin
  main : process (clk) is
  begin
    if rising_edge(clk) then
      last_s <= go_i;
      if go_i = '1' then
        last_s <= '0';
      end if;
    end if;
  end process main;
  q_o <= last_s;
end architecture rtl;
";

/// As nextpnr writes them: a path from `from` (its net) to `to`, `ns` long.
fn critical(from: (&str, &str), to: (&str, &str), ns: f64) -> String {
    format!(
        r#"{{"from": "posedge $glbnet${}", "to": "posedge $glbnet${}", "path": [
        {{"delay": 0.5, "from": {{"cell": "{f}_TRELLIS_FF_Q_1", "loc": [1, 2], "port": "Q"}}, "to": {{"cell": "{f}_TRELLIS_FF_Q_1", "port": "Q"}}, "type": "clk-to-q"}},
        {{"delay": {}, "from": {{"cell": "{f}_TRELLIS_FF_Q_1", "port": "Q"}}, "net": "{f}[3]", "to": {{"cell": "{t}_LUT4_Z", "port": "A"}}, "type": "routing"}},
        {{"delay": 0.25, "from": {{"cell": "{t}_LUT4_Z", "port": "A"}}, "to": {{"cell": "{t}_LUT4_Z", "port": "F"}}, "type": "logic"}},
        {{"delay": 0.25, "from": {{"cell": "{t}_LUT4_Z", "port": "F"}}, "net": "{t}_TRELLIS_FF_Q_1_DI", "to": {{"cell": "{t}_TRELLIS_FF_Q_1", "port": "DI"}}, "type": "setup"}}]}}"#,
        from.0,
        to.0,
        ns - 1.0,
        f = from.1,
        t = to.1
    )
}

fn report(clk: f64, ns: f64, luts: usize) -> String {
    let paths = [critical(("clk", "sum_s"), ("clk", "lanes:2.u_lane.last_s"), ns), critical(("clk", "sum_s"), ("rx_clk", "go_s"), 2.0)];
    format!(
        r#"{{"critical_paths": [{}], "fmax": {{"$glbnet$clk": {{"achieved": {}, "constraint": {clk}}}}},
        "utilization": {{"TRELLIS_COMB": {{"available": 1000, "used": {luts}}}, "TRELLIS_FF": {{"available": 1000, "used": 30}}, "DCUA": {{"available": 2, "used": 0}}}}}}"#,
        paths.join(","),
        1000.0 / ns
    )
}

fn project(name: &str) -> PathBuf {
    let d = tmpdir(name);
    std::fs::create_dir_all(d.join(".blox")).unwrap();
    std::fs::create_dir_all(d.join("build")).unwrap();
    std::fs::write(d.join("top.vhd"), TOP).unwrap();
    std::fs::write(d.join("lane.vhd"), LANE).unwrap();
    std::fs::write(d.join(".blox/project.toml"), "name = \"demo\"\ntop = \"top\"\nreports = [\"build/report.json\"]\n[tasks]\nbuild = \"cp next.json build/report.json\"\n").unwrap();
    d
}

/// `:build`, and what is said at its end.
fn build(app: &mut App) -> String {
    cmd(app, "build");
    let t0 = std::time::Instant::now();
    while app.tasks.running().is_some() && t0.elapsed().as_secs() < 20 {
        std::thread::sleep(std::time::Duration::from_millis(10));
        app.poll_background();
    }
    app.poll_background();
    app.msg.clone().unwrap().0
}

fn marked(app: &mut App) -> Vec<String> {
    let s = screen(app, 150, 60);
    s.lines().filter_map(|l| l.split_once('◷').map(|(row, m)| format!("{} ◷{}", row.trim_matches(|c: char| !c.is_ascii_alphabetic()).split(['<', ':']).next().unwrap().trim(), m.trim_end_matches(['│', ' '])))).collect()
}

#[test]
fn what_nextpnr_says() {
    let (t, totals) = crate::nextpnr::read(&report(125.0, 10.0, 200)).unwrap();
    let g = &t.goals[0];
    assert_eq!((g.name.as_str(), g.wanted, g.reaches, g.errors), ("clk", Some(125.0), Some(100.0), 1));
    let p = &g.paths[0];
    assert_eq!((p.from.as_str(), p.to.as_str(), p.levels, p.slack.round(), p.route.round()), ("sum_s", "lanes:2.u_lane.last_s", 1, -2.0, 90.0));
    assert_eq!(t.unrelated, [("clk".to_string(), "rx_clk".to_string(), 0)]);
    assert_eq!(totals, [("LUTs".to_string(), 200, 1000), ("registers".to_string(), 30, 1000), ("DCUs".to_string(), 0, 2)]);
    assert!(crate::nextpnr::read("{").is_err());
    // the names of cells and nets
    use crate::nextpnr::{net_name, register};
    assert_eq!([net_name("$glbnet$clk50_i$TRELLIS_IO_IN"), net_name("u_a.x")], ["clk50_i", "u_a.x"]);
    assert_eq!([register("u_a.cnt_s_TRELLIS_FF_Q_3"), register("x_SB_DFF_Q"), register("in_LUT4_B_Z_TRELLIS_FF_CE_Q")], ["u_a.cnt_s", "x", "in_LUT4_B_Z_TRELLIS_FF_CE_Q"]);
}

#[test]
fn slow_paths_are_on_the_rows() {
    let d = project("slack");
    let mut app = App::new(Some(d.join("top.vhd").display().to_string()));
    assert!(marked(&mut app).is_empty());
    cmd(&mut app, "timing");
    assert!(app.msg.clone().unwrap().0.starts_with("no report of a build"), "{:?}", app.msg);
    std::fs::write(d.join("next.json"), report(125.0, 10.0, 200)).unwrap();
    let said = build(&mut app);
    assert!(said.contains("build done") && said.contains("1 setup path fails · clk 100 MHz · 200 LUTs · 30 registers"), "{said}");
    // where it starts, and the instance it ends in
    assert_eq!(marked(&mut app), ["signal sum_s ◷ -2.000 ns to lanes[1].u_lane/last_s · 1 level", "u_lane ◷ -2.000 ns"]);
    // in the file it ends in: where it is declared, and what is put in it
    cmd(&mut app, &format!("e {}", d.join("lane.vhd").display()));
    assert_eq!(marked(&mut app), ["signal last_s ◷ -2.000 ns from sum_s · 1 level", "last_s ◷ -2.000 ns"]);
    // once the file is another, so may be the path
    app.cur.row = find_row(&app, &|b| b.tpl == "assign" && b.fields[0] == "q_o");
    typ(&mut app, "yyp");
    assert!(marked(&mut app).iter().all(|m| m.ends_with("(before the change)")), "{:?}", marked(&mut app));
    cmd(&mut app, "timing marks");
    assert!(marked(&mut app).is_empty());
    cmd(&mut app, "timing marks");
    assert_eq!(marked(&mut app).len(), 2);
    // the list, and from it to the register
    cmd(&mut app, "timing");
    let p = app.picker.as_ref().unwrap();
    let rows: Vec<String> = p.items.iter().map(|i| format!("{} {} | {}", i.tag.unwrap_or(""), i.label, i.detail)).collect();
    assert_eq!(rows, ["FAILS clk: 125 MHz, reaches 100 | setup -2.000 ns", "   -2.000 ns  sum_s → lanes[1].u_lane/last_s | 10.000 ns, 90% of it wire, 1 level", "LOOSE clk → rx_clk | not checked: the two clocks are unrelated"]);
    typ(&mut app, "last_s\n");
    assert!(app.file.as_ref().unwrap().ends_with("lane.vhd") && screen_row(&app).contains("last_s"));
}

fn screen_row(app: &App) -> String {
    app.compiled.lines[app.compiled.map[&app.doc.node(&app.row().unwrap().path).id].header as usize].clone()
}

#[test]
fn a_build_next_to_the_one_before() {
    let d = project("builds");
    let mut app = App::new(Some(d.join("top.vhd").display().to_string()));
    let mut run = |ns: f64, luts: usize| {
        std::fs::write(d.join("next.json"), report(125.0, ns, luts)).unwrap();
        // (their time, in seconds, is what tells them apart)
        std::thread::sleep(std::time::Duration::from_millis(1050));
        build(&mut app)
    };
    assert!(run(10.0, 200).ends_with("1 setup path fails · clk 100 MHz · 200 LUTs · 30 registers · ␣xx problems"));
    assert!(run(8.0, 260).ends_with("timing met · clk 125 MHz (+25) · 260 LUTs (+60) · 30 registers · ␣xx problems"));
    // met, but only just
    assert_eq!(marked(&mut app), ["signal sum_s ◷ +0.000 ns to lanes[1].u_lane/last_s · 1 level"]);
    cmd(&mut app, "timing");
    let p = app.picker.as_ref().unwrap();
    assert!(p.title.starts_with("timing met · (…): since 20") && p.items[0].label == "clk: 125 MHz, reaches 125 (+25)", "{} {}", p.title, p.items[0].label);
    key(&mut app, KeyCode::Esc);
    cmd(&mut app, "usage");
    assert_eq!(app.picker.as_ref().unwrap().items[0].label, "260 LUTs (26%, +60) · 30 registers (3%)");
    key(&mut app, KeyCode::Esc);
    cmd(&mut app, "builds");
    let p = app.picker.as_ref().unwrap();
    assert_eq!(p.items.iter().map(|i| i.tag.unwrap_or("")).collect::<Vec<_>>(), ["NOW", "SINCE"]);
    assert!(p.items[0].label.ends_with("timing met · clk 125 MHz (+25) · 260 LUTs (+60) · 30 registers"), "{}", p.items[0].label);
    // none of it is for the repository
    assert_eq!(std::fs::read_to_string(d.join(".blox/builds/.gitignore")).unwrap(), "*\n");
    // the same reports again are the same build
    key(&mut app, KeyCode::Esc);
    cmd(&mut app, "builds");
    assert_eq!(app.picker.as_ref().unwrap().items.len(), 2);
    // a line that cannot be read is left out, and left there
    let f = d.join(".blox/builds/history.jsonl");
    std::fs::write(&f, format!("nonsense\n{}", std::fs::read_to_string(&f).unwrap())).unwrap();
    assert_eq!(crate::results::builds(&d).len(), 2);
    crate::results::keep(&d, &Build { time: 1, ..Default::default() }).unwrap();
    assert!(std::fs::read_to_string(&f).unwrap().starts_with("nonsense\n") && crate::results::builds(&d).len() == 3);
}

#[test]
fn what_each_instance_takes() {
    use crate::results::Instance;
    let of = |path: &str, depth, luts, registers| Instance { path: path.into(), depth, unit: "x".into(), luts, registers, ..Default::default() };
    let was = Build::of(&Results { instances: Some((PathBuf::new(), vec![of("", 0, 100, 50), of("u_old", 1, 40, 8), of("u_old/u_in", 2, 4, 8), of("u_a", 1, 20, 10)])), ..Default::default() });
    assert_eq!(was.instances.len(), 4);
    assert_eq!(was.said(None), "");
    let d = project("usage");
    let mut app = App::new(Some(d.join("top.vhd").display().to_string()));
    std::fs::write(d.join("build/report.json"), report(100.0, 9.0, 90)).unwrap();
    crate::results::keep(&d, &Build { tool: "nextpnr".into(), time: 5, when: "then".into(), ..was }).unwrap();
    app.refresh_slack();
    app.built.put_instances(vec![of("", 0, 90, 60), of("lanes[0].u_lane", 1, 50, 10), of("u_a", 1, 20, 10)]);
    cmd(&mut app, "usage");
    let rows: Vec<String> = app.picker.as_ref().unwrap().items.iter().skip(1).map(|i| format!("{}|{}|{}", i.tag.unwrap_or(""), i.label.trim_end(), i.detail)).collect();
    assert_eq!(
        rows,
        [
            "|  LUTs              regs             mem  instance|",
            "|    90   -10 100%     60   +10 100%    ·  top|top",
            "NEW|    50        56%     10        17%    ·    lanes[0].u_lane|lane",
            "|    20        22%     10        17%    ·    u_a|x",
            "GONE|     ·   -40           ·    -8         ·  u_old|not there any more",
        ]
    );
    // Enter is at the entity, not above it
    let PickAct::Goto(file, line, _) = app.picker.as_ref().unwrap().items[2].act.clone() else { panic!() };
    assert!(std::fs::read_to_string(&file).unwrap().lines().nth(line as usize).is_some_and(|l| l.starts_with("entity top")), "{}:{line}", file.display());
}

/// GHDL's names: the iterations of a generate from 1, as its range goes.
#[test]
fn iterations_by_their_index() {
    let text = "entity leaf is port (q : out bit); end entity;
architecture rtl of leaf is signal r_s : bit; begin q <= r_s; end architecture;
entity mid is generic (N : natural := 2); end entity;
architecture rtl of mid is begin
  a_gen : for i in N + 1 downto N generate
    on_gen : if i > 0 generate
      b_gen : for k in i to i + 2 generate
        signal x_s : bit;
      begin
        u : entity work.leaf port map (q => x_s);
      end generate;
    end generate;
  end generate;
end architecture;
entity t is end entity;
architecture rtl of t is begin u_m : entity work.mid generic map (N => 4); end architecture;
";
    let d = tmpdir("iterations");
    std::fs::write(d.join("t.vhd"), text).unwrap();
    std::fs::write(d.join("vhdl_ls.toml"), "[libraries]\nwork.files = ['*.vhd']\n").unwrap();
    let mut app = App::new(Some(d.join("t.vhd").display().to_string()));
    let idx = app.ws.index();
    let own = |n: &str| crate::results::spelled(idx, "t", n);
    assert_eq!(own("u_m.a_gen:1.on_gen.b_gen:3.u.r_s"), "u_m/a_gen[5].on_gen.b_gen[7].u/r_s");
    assert_eq!(own("u_m.a_gen:2.on_gen.b_gen:1.x_s"), "u_m/a_gen[4].on_gen.b_gen[4].x_s");
    // and back
    let back = |n: &str| crate::design::dotted_name(idx, "t", n);
    assert_eq!(back("u_m/a_gen[5].on_gen.b_gen[7].u/r_s"), "u_m.a_gen:1.on_gen.b_gen:3.u.r_s");
    assert_eq!([back("u_m/a_gen[4].on_gen.b_gen[4].x_s[3]"), back("clk")], ["u_m.a_gen:2.on_gen.b_gen:1.x_s[3]", "clk"]);
    // what is not in the source stays
    assert_eq!(own("u_m.other:2.x_s"), "u_m/other[2].x_s");
    assert_eq!(idx.resolve_net("t", &own("u_m.a_gen:1.on_gen.b_gen:3.u.r_s")).unwrap().0, "leaf");
}
