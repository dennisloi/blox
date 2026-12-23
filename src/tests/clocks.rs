//! The clocks of an architecture, and what goes from one to another.

use super::*;

const SYNC: &str = "library ieee;
use ieee.std_logic_1164.all;

entity bit_sync is
  generic (
    FALLING : boolean := false
  );
  port (
    clk_i : in std_logic;
    input_i : in std_logic;
    output_o : out std_logic
  );
end entity bit_sync;

architecture rtl of bit_sync is
  signal meta_s, sync_s : std_logic;
begin
  output_o <= sync_s;
  g : if FALLING generate
    p : process (clk_i) is
    begin
      if falling_edge(clk_i) then
        sync_s <= meta_s;
        meta_s <= input_i;
      end if;
    end process p;
  else generate
    p : process (clk_i) is
    begin
      if rising_edge(clk_i) then
        sync_s <= meta_s;
        meta_s <= input_i;
      end if;
    end process p;
  end generate g;
end architecture rtl;
";

/// Registers on `clk_a` (`a_s`, `bus_s`), and `statements`.
fn unit(statements: &str) -> String {
    format!(
        "library ieee;
use ieee.std_logic_1164.all;

entity top is
  generic (
    MODE : natural
  );
  port (
    clk_a, clk_b : in std_logic;
    rst_i, d_i : in std_logic;
    q_o : out std_logic
  );
end entity top;

architecture rtl of top is
  signal clk_c, a_s, comb_s, b_s : std_logic;
  signal sync_s : std_logic_vector(1 downto 0);
  signal bus_s, bus_b_s : std_logic_vector(7 downto 0);
begin
  p_a : process (clk_a) is
  begin
    if rising_edge(clk_a) then
      a_s <= d_i;
      bus_s <= (others => d_i);
    end if;
  end process p_a;
{statements}end architecture rtl;
"
    )
}

fn on_b(body: &str) -> String {
    format!("  p_b : process (clk_b) is\n  begin\n    if rising_edge(clk_b) then\n{body}\n    end if;\n  end process p_b;\n")
}

fn crossings(statements: &str) -> Vec<String> {
    let mut ws = crate::workspace::Workspace::default();
    let text = unit(statements);
    ws.set_live(Path::new("/x/top.vhd"), &text);
    ws.set_live(Path::new("/x/bit_sync.vhd"), SYNC);
    let doc = crate::doc::Doc { root: crate::import::import(&text), ..Default::default() };
    let i = doc.root.iter().position(|n| n.tpl().is_some_and(|t| t.id == "architecture")).unwrap();
    let file = |f: &Path| f.ends_with("bit_sync.vhd").then(|| SYNC.to_string());
    let c = crate::clocks::of(&doc, i, ws.index(), &file);
    c.crossings.iter().map(|x| format!("{:?} {}: {} -> {} by {}", x.how, x.signal, x.from, x.to, x.by)).collect()
}

#[test]
fn what_goes_from_one_clock_to_another() {
    assert_eq!(crossings(&on_b("if a_s = '1' then\nb_s <= d_i;\nend if;")), ["Direct a_s: clk_a -> clk_b by p_b"]);
    // through an assignment; a register, a chain of them
    assert_eq!(crossings(&format!("  comb_s <= a_s and d_i;\n{}", on_b("b_s <= comb_s or b_s;"))), ["Direct comb_s: clk_a -> clk_b by p_b"]);
    assert_eq!(crossings(&on_b("b_s <= a_s;")), ["Register a_s: clk_a -> clk_b by p_b"]);
    assert_eq!(crossings(&on_b("sync_s <= sync_s(0) & a_s;")), ["Register a_s: clk_a -> clk_b by p_b"]);
    // two registers may see it differently; so may the bits of a vector
    assert_eq!(crossings(&on_b("b_s <= a_s;\nsync_s(0) <= a_s;")), ["Direct a_s: clk_a -> clk_b by p_b"]);
    assert_eq!(crossings(&on_b("bus_b_s <= bus_s;")), ["Bus bus_s: clk_a -> clk_b by p_b"]);
    assert_eq!(crossings(&on_b("b_s <= bus_s(3);")), ["Register bus_s: clk_a -> clk_b by p_b"]);
}

#[test]
fn an_instance_that_synchronises() {
    assert_eq!(crossings("  u_sync : entity work.bit_sync port map (clk_i => clk_b, input_i => a_s, output_o => b_s);\n"), ["Register a_s: clk_a -> clk_b by u_sync"]);
    // its output runs on its clock
    assert_eq!(crossings("  u_sync : entity work.bit_sync port map (clk_i => clk_a, input_i => d_i, output_o => comb_s);\n  p_b : process (clk_b) is\n  begin\n    if rising_edge(clk_b) then\n      b_s <= not comb_s;\n    end if;\n  end process p_b;\n"), ["Direct comb_s: clk_a -> clk_b by p_b"]);
}

#[test]
fn what_stays_on_one_clock() {
    let none = |s: &str| assert_eq!(crossings(s), Vec::<String>::new(), "{s}");
    // the same clock by another name
    none(&format!("  clk_c <= clk_a;\n{}", on_b("b_s <= not a_s;").replace("clk_b", "clk_c")));
    // one or the other is there
    let one = |clk: &str| format!("  p_{clk} : process ({clk}) is\n  begin\n    if rising_edge({clk}) then\n      b_s <= not b_s;\n    end if;\n  end process p_{clk};\n");
    none(&format!("  g : if MODE = 0 generate\n{}  else generate\n{}  end generate g;\n", one("clk_a"), one("clk_b")));
}

#[test]
fn the_list_of_clocks() {
    let mut app = fresh();
    let text = unit(&on_b("if a_s = '1' then\nb_s <= d_i;\nend if;"));
    app.doc.root = crate::import::import(&text);
    app.file = Some("/x/top.vhd".into());
    app.force_refresh();
    key(&mut app, KeyCode::Esc);
    app.ws.set_live(Path::new("/x/top.vhd"), &text);
    app.cur.row = app.rows.len() - 1;
    typ(&mut app, " gc");
    let p = app.picker.as_ref().unwrap_or_else(|| panic!("{:?}", app.msg));
    assert_eq!(p.title, "2 clocks, 1 signal from one to another");
    let rows: Vec<String> = p.items.iter().map(|i| format!("{} {} | {}", i.tag.unwrap_or("-"), i.label, i.detail)).collect();
    assert_eq!(rows, ["DIRECT a_s: clk_a → clk_b | used as it is · p_b", "CLOCK clk_a | runs 1: p_a", "CLOCK clk_b | runs 1: p_b"]);
    key(&mut app, KeyCode::Enter);
    let line = app.compiled.map[&app.rows[app.cur.row].id].header as usize;
    assert_eq!(app.compiled.lines[line].trim(), "if (a_s = '1') then");
}

/// The app on `unit(statements)`, the cursor on the row that has `at`.
fn on_row(statements: &str, at: &str) -> App {
    let mut app = fresh();
    let text = unit(statements);
    app.doc.root = crate::import::import(&text);
    app.file = Some("/x/top.vhd".into());
    app.ws.set_live(Path::new("/x/bit_sync.vhd"), SYNC);
    app.force_refresh();
    key(&mut app, KeyCode::Esc);
    let _ = app.ws.index();
    let row = app.rows.iter().position(|r| app.compiled.map.get(&r.id).is_some_and(|m| app.compiled.lines[m.header as usize].trim().starts_with(at)));
    app.cur.row = row.unwrap_or_else(|| panic!("no {at}\n{}", app.compiled.text));
    app
}

/// The actions of the row, and the text after the one that has `what`.
fn crossed(statements: &str, at: &str, what: &str) -> (Vec<String>, String) {
    let mut app = on_row(statements, at);
    let all: Vec<String> = app.code_actions().iter().filter(|i| i.tag == Some("CLOCKS")).map(|i| format!("{} · {}", i.label, i.detail.split(" · ").next().unwrap())).collect();
    typ(&mut app, " ca");
    let k = app.picker.as_ref().and_then(|p| p.items.iter().position(|i| i.label.contains(what))).unwrap_or_else(|| panic!("{all:?}"));
    (0..k).for_each(|_| key(&mut app, KeyCode::Down));
    key(&mut app, KeyCode::Enter);
    (all, app.compiled.text.clone())
}

/// What is left to cross in a text of `unit`, without its safe ones.
fn left(text: &str) -> Vec<String> {
    let mut app = fresh();
    app.doc.root = crate::import::import(text);
    app.file = Some("/x/top.vhd".into());
    app.force_refresh();
    let i = app.doc.root.iter().position(|n| n.tpl().is_some_and(|t| t.id == "architecture")).unwrap();
    crate::clocks::of(&app.doc, i, app.ws.index_now(), &|_| None).crossings.iter().map(|x| format!("{:?} {}", x.how, x.signal)).collect()
}

#[test]
fn a_level_and_pulses() {
    let read = on_b("if a_s = '1' then\nb_s <= d_i;\nend if;\nsync_s(0) <= not a_s;");
    let (all, text) = crossed(&read, "if (a_s", "registers");
    assert_eq!(all, ["a_s through two registers · clk_a → clk_b", "a_s as pulses · clk_a → clk_b"]);
    assert!(text.contains("  signal a_s      : std_logic;\n  signal a_meta_s : std_logic;\n  signal a_sync_s : std_logic;\n"), "{text}");
    assert!(text.contains("      a_meta_s <= a_s;\n      a_sync_s <= a_meta_s;\n"), "{text}");
    // all of its reads there, and nothing else
    assert!(text.contains("if (a_sync_s = '1') then") && text.contains("sync_s(0) <= not a_sync_s;") && text.contains("a_s   <= d_i;"), "{text}");
    assert_eq!(left(&text), ["Register a_s"]);
    let (_, text) = crossed(&read, "sync_s(0)", "pulses");
    assert!(text.contains("a_shift_s <= a_shift_s(1 downto 0) & a_toggle_s;") && text.contains("a_pulse_s <= a_shift_s(2) xor a_shift_s(1);"), "{text}");
    assert_eq!(left(&text), ["Register a_toggle_s"]);
    // one register, and logic behind it
    let once = on_b("b_s <= a_s;\nsync_s(0) <= not b_s;");
    assert_eq!(crossings(&once), ["Once a_s: clk_a -> clk_b by p_b"]);
    assert_eq!(left(&crossed(&once, "b_s", "registers").1), ["Register a_s"]);
}

#[test]
fn logic_gets_a_register_first() {
    let read = on_b("b_s <= not comb_s;");
    let (_, text) = crossed(&format!("  comb_s <= a_s and not a_s;\n{read}"), "b_s", "registers");
    assert!(text.contains("comb_reg_s <= comb_s;") && text.contains("comb_meta_s <= comb_reg_s;"), "{text}");
    assert_eq!(left(&text), ["Register comb_reg_s"]);
    // of both clocks: nothing makes that one safe
    let app = on_row(&format!("  comb_s <= a_s and b_s;\n{read}"), "b_s <=");
    assert!(app.code_actions().iter().all(|i| i.tag != Some("CLOCKS")));
}

#[test]
fn a_bus_whole_or_a_counter_in_gray_code() {
    let (all, text) = crossed(&on_b("bus_b_s <= bus_s;"), "bus_b_s", "handshake");
    assert_eq!(all, ["bus_s through a handshake · clk_a → clk_b"]);
    // the bus it holds is read when the request is there
    assert_eq!(left(&text), ["Register bus_req_s", "Register bus_ack_s", "Held bus_hold_s"]);
    // where it is declared: in a generate, with its clock's name there
    let count = |step: &str| format!("  g : for i in 0 to 1 generate\n    signal cnt_s, cnt_b_s : unsigned(3 downto 0);\n  begin\n    p_c : process (clk_a) is\n    begin\n      if rising_edge(clk_a) then\n        if rst_i = '1' then\n          cnt_s <= (others => '0');\n        else\n          cnt_s <= cnt_s + {step};\n        end if;\n      end if;\n    end process p_c;\n{}  end generate g;\n", on_b("cnt_b_s <= cnt_s;").replace("rising", "falling"));
    let (all, text) = crossed(&count("1"), "cnt_b_s", "gray");
    assert_eq!(all, ["cnt_s in gray code · clk_a → clk_b", "cnt_s through a handshake · clk_a → clk_b"]);
    assert!(text.contains("    signal cnt_s           : unsigned(3 downto 0);\n    signal cnt_gray_s      : unsigned(3 downto 0) := (others => '0');"), "{text}");
    assert!(text.contains("      if (rising_edge(clk_a)) then\n        cnt_gray_s <= cnt_s xor shift_right(cnt_s, 1);") && text.contains("      if (falling_edge(clk_b)) then\n        cnt_gray_meta_s <= cnt_gray_s;"), "{text}");
    assert_eq!(left(&text), ["Gray cnt_gray_s"]);
    // not when it goes by more
    let app = on_row(&count("3"), "cnt_b_s <=");
    assert!(app.code_actions().iter().all(|i| !i.label.contains("gray")));
}

#[test]
fn a_bus_that_crosses_bit_by_bit_is_said() {
    let said = |statements: &str| {
        let app = on_row(statements, "p_b");
        crate::clocks::check(&app.doc, &app.compiled, app.ws.index_now()).iter().map(|d| format!("{}: {}", app.compiled.lines[d.line as usize].trim(), d.msg)).collect::<Vec<_>>()
    };
    assert_eq!(said(&on_b("bus_b_s <= bus_s;")), ["bus_b_s <= bus_s;: bus_s comes from clk_a bit by bit: with clk_b its bits may arrive apart (␣ca)"]);
    // taken when a flag that crossed is there
    assert!(said(&on_b("sync_s <= sync_s(0) & a_s;\nif sync_s(1) = '1' then\nbus_b_s <= bus_s;\nend if;")).is_empty());
    // also through a synchroniser that is not looked into
    assert!(said(&format!("  u_sync : entity work.bit_sync port map (clk_i => clk_b, input_i => a_s, output_o => b_s);\n{}", on_b("if b_s = '1' then\nbus_b_s <= bus_s;\nend if;"))).is_empty());
    assert!(said(&format!("  (b_s, comb_s) <= sync_s;\n{}", on_b("sync_s <= sync_s(0) & a_s;\nif b_s = '1' then\nbus_b_s <= bus_s;\nend if;"))).is_empty());
    // nor when it is not known where the flag comes from
    assert!(said(&on_b("if d_i = '1' then\nbus_b_s <= bus_s;\nend if;")).is_empty());
    // (a flag of its own says nothing)
    assert_eq!(said(&on_b("b_s <= not b_s;\nif b_s = '1' then\nbus_b_s <= bus_s;\nend if;")).len(), 1);
}

/// All four ways put in with the app, and a run of them in a simulator.
#[test]
fn what_is_put_in_works() {
    if crate::tasks::program("ghdl").is_none() {
        return;
    }
    let d = data("crossed");
    std::fs::write(d.join("xing.vhd"), include_str!("data/xing.vhd")).unwrap();
    std::fs::write(d.join("xing_tb.vhd"), include_str!("data/xing_tb.vhd")).unwrap();
    let mut app = App::new(Some(d.join("xing.vhd").display().to_string()));
    for (at, what) in [("lvl_b_s", "two registers"), ("if (go_s", "pulses"), ("bus_b_s", "handshake"), ("cnt_b_s", "gray")] {
        let row = app.rows.iter().position(|r| app.compiled.map.get(&r.id).is_some_and(|m| app.compiled.lines[m.header as usize].trim().starts_with(at)));
        app.cur.row = row.unwrap_or_else(|| panic!("no {at}\n{}", app.compiled.text));
        typ(&mut app, " ca");
        let k = app.picker.as_ref().unwrap().items.iter().position(|i| i.label.contains(what)).unwrap_or_else(|| panic!("{what}"));
        (0..k).for_each(|_| key(&mut app, KeyCode::Down));
        key(&mut app, KeyCode::Enter);
    }
    cmd(&mut app, "w");
    let ghdl = |args: &[&str]| {
        let o = std::process::Command::new(crate::tasks::program("ghdl").unwrap()).args(args).current_dir(&d).output().unwrap();
        (o.status.success(), format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr)))
    };
    for f in ["xing.vhd", "xing_tb.vhd"] {
        let (ok, said) = ghdl(&["-a", "--std=08", f]);
        assert!(ok, "{said}\n{}", app.compiled.text);
    }
    let (ok, said) = ghdl(&["--elab-run", "--std=08", "xing_tb"]);
    assert!(ok && said.contains("all of it arrived"), "{said}\n{}", app.compiled.text);
}
