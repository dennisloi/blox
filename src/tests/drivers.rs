//! What drives a signal: two things, nothing, or a process that leaves it
//! as it was in one of its branches.

use super::*;

fn unit(declarations: &str, statements: &str) -> String {
    format!(
        "library ieee;
use ieee.std_logic_1164.all;

entity leaf is
  port (
    a_i : in std_logic;
    q_o : out std_logic;
    v_o : out std_logic_vector(3 downto 0);
    io : inout std_logic
  );
end entity leaf;

architecture rtl of leaf is
begin
  q_o <= a_i;
  v_o <= (others => a_i);
end architecture rtl;

entity top is
  generic (
    G : natural
  );
  port (
    clk_i : in std_logic;
    a_i : in std_logic;
    sel_i : in std_logic_vector(1 downto 0);
    q_o : out std_logic
  );
end entity top;

architecture rtl of top is
  type state_t is (IDLE, RUN);
  type rec_t is record
    x, y : std_logic;
  end record rec_t;
  signal state_s : state_t := IDLE;
  signal next_s : state_t;
  signal s, t : std_logic;
  signal v : std_logic_vector(7 downto 0);
  signal r : rec_t;
{declarations}begin
  q_o <= a_i;
{statements}end architecture rtl;
"
    )
}

/// `line of the statement: message` for each thing said.
fn said_with(declarations: &str, statements: &str) -> Vec<String> {
    let mut ws = crate::workspace::Workspace::default();
    let text = unit(declarations, statements);
    ws.set_live(Path::new("/x/top.vhd"), &text);
    let doc = crate::doc::Doc { root: crate::import::import(&text), ..Default::default() };
    let compiled = crate::compile::compile(&doc);
    let d = crate::drivers::check(&doc, &compiled, ws.index());
    d.into_iter().map(|d| format!("{}: {}", compiled.lines[d.line as usize].split_whitespace().collect::<Vec<_>>().join(" "), d.msg)).collect()
}

fn said(statements: &str) -> Vec<String> {
    said_with("", statements)
}

const NOTHING: Vec<String> = Vec::new();

#[test]
fn two_drivers() {
    let p = |name: &str, body: &str| format!("{name} : process (clk_i) is\nbegin\nif rising_edge(clk_i) then\n{body}\nend if;\nend process {name};\n");
    assert_eq!(said(&format!("{}{}", p("p1", "s <= a_i;"), p("p2", "s <= '0';"))), ["s <= '0';: s is driven by process p1 too"]);
    assert_eq!(said("s <= a_i;\ns <= not a_i;\n"), ["s <= not a_i;: s is driven by another assignment too"]);
    assert_eq!(said("u : entity work.leaf port map (a_i => a_i, q_o => s, v_o => open, io => open);\ns <= a_i;\n"), ["s <= a_i;: s is driven by port q_o of u too"]);
    // a part of it, and all of it
    assert_eq!(said("v <= (others => '0');\nv(3) <= a_i;\n"), ["v(3) <= a_i;: v is driven by another assignment too"]);
    assert_eq!(said("v(7 downto 3) <= (others => '0');\nv(3 downto 0) <= (others => '1');\n"), ["v(3 downto 0) <= (others => '1');: v is driven by another assignment too"]);
    assert_eq!(said("r.x <= a_i;\nr.x <= '1';\n"), ["r.x <= '1';: r is driven by another assignment too"]);
}

#[test]
fn one_driver_in_parts() {
    // different parts; twice in one process; a net made for several
    assert_eq!(said("v(7 downto 4) <= (others => '0');\nv(3 downto 0) <= (others => '1');\nr.x <= a_i;\nr.y <= a_i;\n"), NOTHING);
    assert_eq!(said("p : process (all) is\nbegin\ns <= '0';\nif a_i then\ns <= '1';\nend if;\nend process p;\n"), NOTHING);
    assert_eq!(said("s <= a_i when sel_i(0) else 'Z';\ns <= a_i when sel_i(1) else 'Z';\n"), NOTHING);
    assert_eq!(said("u : entity work.leaf port map (a_i => a_i, q_o => open, v_o => open, io => s);\ns <= a_i;\n"), NOTHING);
    // one or the other of them is there; which index is not known
    assert_eq!(said("g1 : if G = 1 generate\ns <= a_i;\nelse generate\ns <= '0';\nend generate g1;\n"), NOTHING);
    assert_eq!(said("g1 : if G = 1 generate\ns <= a_i;\nend generate g1;\ng2 : if G /= 1 generate\ns <= '0';\nend generate g2;\n"), NOTHING);
    assert_eq!(said("g1 : for i in 0 to 6 generate\nv(i) <= a_i;\nend generate g1;\nv(7) <= '0';\n"), NOTHING);
    // a signal of the same name further in, a procedure of the process
    assert_eq!(said("s <= a_i;\ng1 : for i in 0 to 1 generate\nsignal s : std_logic;\nbegin\ns <= '1';\nend generate g1;\n"), NOTHING);
    assert_eq!(said("p : process is\nprocedure go is\nbegin\ns <= '1';\nend procedure go;\nbegin\ns <= '0';\ngo;\nwait;\nend process p;\n"), NOTHING);
}

#[test]
fn nothing_drives_it() {
    assert_eq!(said("t <= s;\n"), ["signal s : std_logic;: nothing drives s, and it is read"]);
    // a start value, a procedure, an entity that is not known, text
    assert_eq!(said_with("  signal c : std_logic := '1';\n", "t <= c;\n"), NOTHING);
    assert_eq!(said("t <= s;\ndrive(s);\n"), NOTHING);
    assert_eq!(said("t <= s;\nu : entity work.unknown port map (x => s);\n"), NOTHING);
    let text = unit("", "").replace("  q_o <= a_i;\nend architecture rtl;\n", "  s <= a_i;\nend architecture rtl;\n");
    let mut ws = crate::workspace::Workspace::default();
    let d = crate::lint::vhdl(Path::new("/x/top.vhd"), &text, &mut ws);
    assert_eq!(d.iter().map(|d| d.msg.as_str()).collect::<Vec<_>>(), ["nothing drives the output q_o"]);
}

fn comb(body: &str) -> String {
    format!("p : process (all) is\nbegin\n{body}end process p;\n")
}

#[test]
fn latches() {
    let one = |body: &str, want: &str| assert_eq!(said(&comb(body)), [want], "{body}");
    one("if a_i = '1' then\ns <= '1';\nend if;\n", "s <= '1';: a latch: s keeps its value where the `if` has no `else`");
    one("if a_i = '1' then\ns <= '1';\nelse\nt <= '1';\ns <= '0';\nend if;\n", "t <= '1';: a latch: t keeps its value when a_i = '1'");
    one("case state_s is\nwhen IDLE =>\nnext_s <= RUN;\nwhen others =>\nnull;\nend case;\n", "next_s <= RUN;: a latch: next_s keeps its value in `when others`");
    // further in
    one("case state_s is\nwhen IDLE =>\nif a_i = '1' then\nnext_s <= RUN;\nend if;\nwhen RUN =>\nnext_s <= IDLE;\nend case;\n", "next_s <= RUN;: a latch: next_s keeps its value where the `if` has no `else`");
    one("if a_i = '1' then\nv(3 downto 0) <= x\"0\";\nend if;\nv(7 downto 4) <= x\"0\";\n", "v(3 downto 0) <= x\"0\";: a latch: v(3 downto 0) keeps its value where the `if` has no `else`");
    one("if (clk_i) then\ns <= a_i;\nend if;\n", "s <= a_i;: a latch: s keeps its value while clk_i is low (rising_edge(clk_i) makes registers)");
}

#[test]
fn no_latch() {
    let fine = |body: &str| assert_eq!(said(&comb(body)), NOTHING, "{body}");
    fine("s <= '0';\nif a_i = '1' then\ns <= '1';\nend if;\n");
    fine("if a_i = '1' then\ns <= '1';\nelsif sel_i = \"00\" then\ns <= '0';\nelse\ns <= t;\nend if;\nt <= a_i;\n");
    fine("case sel_i is\nwhen \"00\" =>\ns <= '1';\nwhen others =>\ns <= '0';\nend case;\n");
    fine("v <= (others => '0');\nv(to_integer(unsigned(sel_i))) <= '1';\n");
    fine("if a_i = '1' then\nv <= x\"00\";\nelse\nv(7 downto 4) <= x\"0\";\nv(3 downto 0) <= x\"1\";\nend if;\n");
    fine("for i in v'range loop\nif a_i = '1' then\nv(i) <= '1';\nelse\nv(i) <= '0';\nend if;\nend loop;\n");
    // registers
    assert_eq!(said("p : process (clk_i) is\nbegin\nif rising_edge(clk_i) then\nif a_i = '1' then\ns <= '1';\nend if;\nend if;\nend process p;\n"), NOTHING);
    // a testbench: no hardware
    let text = unit("", &comb("if a_i = '1' then\ns <= '1';\nend if;\n"));
    let i = text.find("entity top is").unwrap();
    let tb = format!("{}entity top is\nend entity top;\n{}", &text[..i], &text[text.find("\narchitecture rtl of top").unwrap()..]);
    let d = crate::lint::vhdl(Path::new("/x/top.vhd"), &tb, &mut Default::default());
    assert!(!d.iter().any(|d| d.msg.contains("latch")), "{d:?}");
}

#[test]
fn a_latch_is_fixed_from_its_row() {
    let on = |statements: &str, row: &str| {
        let mut app = fresh();
        let text = unit("", statements);
        app.doc.root = crate::import::import(&text);
        app.file = Some("/x/top.vhd".into());
        app.force_refresh();
        key(&mut app, KeyCode::Esc);
        app.ws.set_live(Path::new("/x/top.vhd"), &text);
        app.merge_diags();
        let i = (0..app.rows.len()).find(|&i| app.compiled.map.get(&app.rows[i].id).is_some_and(|m| app.compiled.lines[m.header as usize].trim() == row)).expect("row");
        app.cur = crate::app::Cursor { row: i, ..Default::default() };
        app
    };
    let mut app = on(&comb("if a_i = '1' then\nnext_s <= RUN;\nend if;\n"), "next_s <= RUN;");
    let a = app.code_actions();
    let k = a.iter().position(|a| a.label == "next_s <= IDLE; at the start").unwrap_or_else(|| panic!("{a:?}"));
    assert_eq!(k, 0);
    typ(&mut app, " ca");
    key(&mut app, KeyCode::Enter);
    assert!(app.compiled.text.contains("  begin\n    next_s <= IDLE;\n    if (a_i = '1') then\n      next_s <= RUN;\n"), "{}", app.compiled.text);
    app.merge_diags();
    assert!(!app.diags.iter().any(|d| d.msg.contains("latch")), "{:?}", app.diags);
    // a level where an edge was meant
    let mut app = on(&comb("if clk_i then\ns <= a_i;\nend if;\n"), "if (clk_i) then");
    assert!(app.code_actions().iter().any(|a| a.label == "rising_edge(clk_i)"), "{:?}", app.code_actions());
    app = on(&comb("if clk_i then\ns <= a_i;\nend if;\n"), "s <= a_i;");
    assert!(!app.code_actions().iter().any(|a| a.label.contains("at the start")));
}
