//! ␣ca: what a process clocks and its reset leaves out.

use super::*;

fn unit(process: &str) -> String {
    format!(
        "library ieee;
use ieee.std_logic_1164.all;
use ieee.numeric_std.all;

entity top is
  generic (
    W : natural
  );
  port (
    clk_i : in std_logic;
    rst_i : in std_logic;
    d_i : in std_logic_vector(W - 1 downto 0);
    q_o : out std_logic_vector(W - 1 downto 0)
  );
end entity top;

architecture rtl of top is
  type state_t is (IDLE, RUN);
  type mem_t is array (0 to 15) of std_logic_vector(7 downto 0);
  type rec_t is record
    valid : std_logic;
    count : unsigned(3 downto 0);
    state : state_t;
  end record rec_t;
  signal state_s : state_t;
  signal cnt_s : unsigned(3 downto 0) := x\"5\";
  signal wait_s : natural range 1 to 9;
  signal flag_s : std_logic;
  signal mem_s : mem_t;
  signal rec_s : rec_t;
begin
{process}end architecture rtl;
"
    )
}

const CLOCKED: &str = "state_s <= RUN;
if flag_s = '1' then
cnt_s <= cnt_s + 1;
wait_s <= 2;
end if;
flag_s <= not flag_s;
mem_s(3) <= x\"00\";
rec_s.valid <= '1';
rec_s.state <= RUN;
rec_s.valid <= '0';
q_o <= d_i;
";

/// On the row of the line `row`; what ␣ca offers there.
fn on(process: &str, row: &str) -> App {
    let mut app = fresh();
    let text = unit(process);
    app.doc.root = crate::import::import(&text);
    app.file = Some("/x/top.vhd".into());
    app.force_refresh();
    key(&mut app, KeyCode::Esc);
    app.ws.set_live(Path::new("/x/top.vhd"), &text);
    let _ = app.ws.index();
    let i = (0..app.rows.len()).find(|&i| app.compiled.map.get(&app.rows[i].id).is_some_and(|m| app.compiled.lines[m.header as usize].trim() == row));
    app.cur = crate::app::Cursor { row: i.unwrap_or_else(|| panic!("{row}: {}", app.compiled.text)), ..Default::default() };
    app
}

fn offered(app: &App) -> Vec<String> {
    app.code_actions().into_iter().map(|a| a.label).filter(|l| l.ends_with("in the reset") || l.starts_with("reset ")).collect()
}

const ALL: [&str; 8] = [
    "reset cnt_s, wait_s, flag_s, rec_s.valid, rec_s.state, q_o too",
    "cnt_s <= x\"5\"; in the reset",
    "wait_s <= 1; in the reset",
    "flag_s <= '0'; in the reset",
    "rec_s.valid <= '0'; in the reset",
    "rec_s.state <= IDLE; in the reset",
    "q_o <= (others => '0'); in the reset",
    "",
];

#[test]
fn the_reset_of_a_sequential_process() {
    let p = format!("p : process (clk_i) is\nbegin\nif rising_edge(clk_i) then\nif rst_i = '1' then\nstate_s <= IDLE;\nelse\n{CLOCKED}end if;\nend if;\nend process p;\n");
    let mut app = on(&p, "p : process (clk_i) is");
    assert_eq!(app.doc.node(&app.rows[app.cur.row].path).tpl().unwrap().id, "seqproc");
    assert_eq!(offered(&app), ALL[..7]);
    // in the reset too, not in what is clocked
    assert_eq!(offered(&on(&p, "state_s <= IDLE;")), ALL[..7]);
    assert_eq!(offered(&on(&p, "state_s <= RUN;")), Vec::<String>::new());
    let k = app.code_actions().iter().position(|a| a.label == ALL[0]).unwrap();
    typ(&mut app, " ca");
    for _ in 0..k {
        key(&mut app, KeyCode::Down);
    }
    key(&mut app, KeyCode::Enter);
    let text = app.compiled.text.clone();
    let squeezed = text.split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(squeezed.contains("state_s <= IDLE; cnt_s <= x\"5\"; wait_s <= 1; flag_s <= '0'; rec_s.valid <= '0'; rec_s.state <= IDLE; q_o <= (others => '0'); else"), "{text}");
    // nothing left; one undo takes it all back
    assert_eq!(offered(&on(&text[text.find("  p : process").unwrap()..text.find("end architecture rtl").unwrap()], "p : process (clk_i) is")), Vec::<String>::new());
    typ(&mut app, "u");
    assert!(!app.compiled.text.contains("cnt_s <= x\"5\";"), "{}", app.compiled.text);
}

#[test]
fn an_empty_reset() {
    let p = "p : process (clk_i) is\nbegin\nif rising_edge(clk_i) then\nif rst_i = '1' then\nelse\nflag_s <= not flag_s;\nend if;\nend if;\nend process p;\n";
    let mut app = on(p, "p : process (clk_i) is");
    let ghost = (0..app.rows.len()).find(|&i| app.rows[i].kind == crate::doc::RowKind::Ghost(1)).expect("a place for the reset");
    app.cur.row = ghost;
    assert_eq!(offered(&app), ["flag_s <= '0'; in the reset"]);
}

#[test]
fn the_reset_of_other_processes() {
    // asynchronous
    let p = "p : process (clk_i, rst_i) is\nbegin\nif rst_i = '1' then\nstate_s <= IDLE;\nelsif rising_edge(clk_i) then\nstate_s <= RUN;\nflag_s <= not flag_s;\nend if;\nend process p;\n";
    for row in ["p : process (clk_i, rst_i) is", "if (rst_i = '1') then", "state_s <= IDLE;"] {
        assert_eq!(offered(&on(p, row)), ["flag_s <= '0'; in the reset"], "{row}");
    }
    // on the other edge: not a sequential process block
    let p = "p : process (clk_i) is\nbegin\nif falling_edge(clk_i) then\nif rst_i = '1' then\nstate_s <= IDLE;\nelse\nflag_s <= not flag_s;\nend if;\nend if;\nend process p;\n";
    assert_eq!(offered(&on(p, "p : process (clk_i) is")), ["flag_s <= '0'; in the reset"]);
    // an enable is no reset
    let p = "p : process (clk_i) is\nbegin\nif falling_edge(clk_i) then\nif d_i(0) = '1' then\nstate_s <= IDLE;\nelse\nflag_s <= not flag_s;\nend if;\nend if;\nend process p;\n";
    assert_eq!(offered(&on(p, "p : process (clk_i) is")), Vec::<String>::new());
}

#[test]
fn a_value_in_the_range() {
    let z = crate::app::newsig::zero_of;
    let said: Vec<String> = ["natural range 1 to 8", "integer range 7 downto 2", "integer range -4 to 3", "natural range MIN to 9", "positive", "integer range 0 to N - 1", "natural range t'range"].iter().map(|t| z(t)).collect();
    assert_eq!(said, ["1", "2", "0", "min", "1", "0", "0"]);
    assert_eq!([z("unsigned(3 downto 0)"), z("array_slv8(0 to 3)")], ["(others => '0')", ""]);
}
