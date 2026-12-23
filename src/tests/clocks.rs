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
