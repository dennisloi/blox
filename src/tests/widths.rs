//! How many bits an expression has, and what is said when they do not fit.

use super::*;
use crate::design::{width_of, Width};

const UNIT: &str = "library ieee;
use ieee.std_logic_1164.all;
use ieee.numeric_std.all;

entity sub is
  generic (
    W : natural := 4;
    MODE : natural := 1
  );
  port (
    d_i : in  std_logic_vector(W - 1 downto 0);
    q_o : out std_logic_vector(2 * W - 1 downto 0)
  );
end entity sub;

architecture rtl of sub is
  subtype byte_t is std_logic_vector(7 downto 0);
  type mem_t is array (0 to 15) of byte_t;
  type open_t is array (natural range <>) of std_logic_vector(5 downto 0);
  type state_t is (IDLE, BUSY);
  type rec_t is record
    data, mask : byte_t;
    valid : std_logic;
  end record rec_t;
  constant ROM_C : std_logic_vector := x\"123\";
  signal mem_s : mem_t;
  signal many_s : open_t(0 to 2);
  signal rec_s : rec_t;
  signal state_s : state_t;
  signal n_s : natural;
  signal byte_s : byte_t;
  signal bit_s : std_logic;
  signal u_s : unsigned(9 downto 0);
  signal v_s : unsigned(3 downto 0);
begin
STATEMENTS
end architecture rtl;
";

fn unit(statements: &str) -> String {
    UNIT.replace("STATEMENTS", statements)
}

#[test]
fn widths_of_expressions() {
    let mut ws = crate::workspace::Workspace::default();
    ws.set_live(Path::new("/x/sub.vhd"), &unit(""));
    let env = ws.index().env_for("sub");
    let bits = |t: &str| match width_of(t, &env) {
        Some(Width::Bit) => "bit".to_string(),
        Some(Width::Vec(n, _)) => n.to_string(),
        Some(Width::Plain) => "plain".to_string(),
        Some(Width::Any) => "any".to_string(),
        None => "?".to_string(),
    };
    for (text, want) in [
        ("d_i", "4"),
        ("q_o", "8"),
        ("q_o(W downto 1)", "4"),
        ("q_o(3)", "bit"),
        ("q_o(byte_s'range)", "8"),
        ("mem_s", "?"),
        ("mem_s(2)", "8"),
        ("mem_s(n_s)(3 downto 1)", "3"),
        ("many_s(1)", "6"),
        ("rec_s.data & rec_s.valid", "9"),
        ("rec_s.mask(1 downto 0)", "2"),
        ("ROM_C", "12"),
        ("x\"0F\" & \"01\" & '1'", "11"),
        ("12x\"F\"", "12"),
        ("o\"17\"", "6"),
        ("b\"1111_0000\"", "8"),
        ("(others => '0')", "any"),
        ("(bit_s, '1', bit_s)", "3"),
        ("(bit_s & '1') & d_i", "6"),
        ("not (d_i and \"0011\")", "4"),
        // numeric_std
        ("u_s + 1", "10"),
        ("u_s + v_s", "10"),
        ("v_s - 1 + n_s", "4"),
        ("u_s * v_s", "14"),
        ("v_s * 3", "8"),
        ("u_s / v_s", "10"),
        ("u_s mod v_s", "4"),
        ("u_s rem 3", "10"),
        ("resize(v_s, u_s'length) + u_s", "10"),
        ("resize(v_s, 2 * W + 1)", "9"),
        ("std_logic_vector(to_unsigned(n_s, W)) & bit_s", "5"),
        ("shift_right(u_s, 2)(3 downto 0)", "?"),
        ("unsigned'(\"0\" & v_s)", "5"),
        ("ieee.numeric_std.\"+\"(u_s, 1)", "?"),
        // no vector
        ("u_s = v_s", "plain"),
        ("n_s + 1", "plain"),
        ("BUSY", "plain"),
        ("byte_s'length", "plain"),
        ("to_integer(u_s)", "plain"),
        ("and byte_s", "bit"),
        // not known: never a guess
        ("nothing_s", "?"),
        ("my_func(d_i)", "?"),
        ("d_i & nothing_s", "?"),
        ("byte_s(n_s downto 0)", "?"),
        ("", "?"),
        ("d_i & ", "?"),
    ] {
        assert_eq!(bits(text), want, "{text}");
    }
}

/// What is said about these statements.
fn said(statements: &str) -> Vec<String> {
    let text = unit(statements);
    let mut ws = crate::workspace::Workspace::default();
    ws.set_live(Path::new("/x/sub.vhd"), &text);
    let doc = crate::doc::Doc { root: crate::import::import(&text), ..Default::default() };
    let c = crate::compile::compile(&doc);
    crate::widths::check(&doc, &c, ws.index()).into_iter().map(|d| format!("{}: {}", &c.lines[d.line as usize][d.col as usize..d.end_col as usize], d.msg)).collect()
}

#[test]
fn what_does_not_fit_is_said() {
    let one = |s: &str| {
        let v = said(s);
        assert!(v.len() < 2, "{s}: {v:?}");
        v.first().cloned().unwrap_or_default()
    };
    assert_eq!(one("  q_o <= d_i & d_i;"), "");
    assert_eq!(one("  q_o <= d_i & bit_s;"), "d_i & bit_s: 5 bits for the 8 of q_o");
    assert_eq!(one("  q_o <= d_i & d_i when bit_s = '1' else d_i;"), "d_i: 4 bits for the 8 of q_o");
    assert_eq!(one("  q_o <= d_i & d_i when bit_s = '1' else\n         byte_s when n_s = 1 else\n         \"000\";"), "\"000\": 3 bits for the 8 of q_o");
    assert_eq!(one("  u_s <= v_s + 1;"), "v_s + 1: 4 bits for the 10 of u_s");
    assert_eq!(one("  bit_s <= '1' when d_i = \"00011\" else '0';"), "d_i = \"00011\": 4 bits compared with 5: never equal");
    assert_eq!(one("  bit_s <= '1' when u_s = v_s else '0';"), "", "numbers, compared by value");
    assert_eq!(one("  q_o <= byte_s and (d_i & \"111\");"), "byte_s and (d_i & \"111\"): `and` of 8 and 7 bits: they must be as many");
    // an instance, with its own generic
    let inst = |w: u32, d: &str, q: &str| format!("  i_sub: entity work.sub\n    generic map (\n      W => {w}\n    )\n    port map (\n      d_i => {d},\n      q_o => {q}\n    );");
    assert_eq!(one(&inst(8, "byte_s", "open")), "");
    assert_eq!(one(&inst(5, "byte_s", "open")), "byte_s: 8 bits for the 5 of port d_i");
    assert_eq!(one(&inst(2, "\"01\"", "byte_s(3 downto 1)")), "byte_s(3 downto 1): 3 bits for the 4 of port q_o");
}

#[test]
fn in_a_process_with_its_own_names() {
    let p = |body: &str| format!("  p: process (all) is\n    variable byte_s : std_logic_vector(3 downto 0);\n  begin\n{body}\n  end process p;");
    assert_eq!(said(&p("    byte_s := d_i;")), Vec::<String>::new(), "the variable, not the signal");
    assert_eq!(said(&p("    for n_s in 0 to 3 loop\n      q_o <= d_i & n_s;\n    end loop;")), Vec::<String>::new());
    assert_eq!(said(&p("    case d_i is\n      when \"0001\" | \"001\" =>\n        null;\n      when others =>\n        null;\n    end case;")), ["\"0001\" | \"001\": 3 bits for a selector of 4"]);
    // a constant decides: what is not taken has the widths of the other case
    assert_eq!(said(&p("    if (MODE = 0) then\n      q_o <= d_i;\n    elsif (MODE = 1) then\n      q_o <= \"1\";\n    else\n      q_o <= \"11\";\n    end if;")), ["\"1\": 1 bit for the 8 of q_o"]);
    assert_eq!(said(&p("    case W is\n      when 3 =>\n        q_o <= d_i;\n      when 4 =>\n        q_o <= \"1\";\n    end case;")), ["\"1\": 1 bit for the 8 of q_o"]);
    // with these packages `=` is of numbers
    let text = unit("  bit_s <= '1' when d_i = \"00011\" else '0';").replace("numeric_std.all", "std_logic_unsigned.all");
    let doc = crate::doc::Doc { root: crate::import::import(&text), ..Default::default() };
    let mut ws = crate::workspace::Workspace::default();
    ws.set_live(Path::new("/x/sub.vhd"), &text);
    assert!(crate::widths::check(&doc, &crate::compile::compile(&doc), ws.index()).is_empty());
}

#[test]
fn widths_on_screen() {
    let file = tmpdir("widths").join("sub.vhd");
    std::fs::write(&file, unit("  q_o <= d_i & (d_i xor \"0011\");\n  byte_s <= d_i & bit_s;")).unwrap();
    let mut app = App::new(Some(file.display().to_string()));
    let all = diags(&mut app);
    assert_eq!(all.iter().filter(|d| d.contains("bits")).count(), 1, "{all:?}");
    app.cur.row = find_row(&app, &|b| b.tpl == "assign" && b.fields[0] == "q_o");
    let hint = |app: &App| app.port_hint.clone().map(|h| h.1).unwrap_or_default();
    typ(&mut app, "l");
    assert_eq!(hint(&app), "4 + 4 = 8 bits");
    typ(&mut app, ")");
    assert_eq!(hint(&app), "4 of 8 bits");
    typ(&mut app, "\x1b");
    typ(&mut app, "&'0'");
    assert_eq!(hint(&app), "4 + 4 + 1 = 9 bits for the 8 of q_o", "while it is typed");
    typ(&mut app, "\x1b\x1bh");
    assert_eq!(hint(&app), "8 bits");
    // a type, its constants worked out
    app.cur.row = find_row(&app, &|b| b.tpl == "port" && b.fields[0] == "q_o");
    typ(&mut app, "$h");
    assert_eq!(hint(&app), "8 bits");
    let s = screen(&mut app, 150, 60);
    assert!(s.contains("5 bits for the 8 of byte_s"), "{s}");
}
