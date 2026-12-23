//! Functions, procedures, records, component declarations and `when/else`:
//! typed as text, read from a file, written back.

use super::*;

/// The text that opening `src` and saving it gives.
fn saved(src: &str) -> String {
    let doc = crate::doc::Doc { root: crate::import::import(src), ..Default::default() };
    crate::compile::compile(&doc).text
}

/// Raw rows (with something in them) left in `src` once it is in blocks.
fn raws(src: &str) -> usize {
    crate::import::stats(&crate::import::import(src)).1
}

pub(super) const PACKAGE: &str = "library ieee;
use ieee.std_logic_1164.all;
use ieee.numeric_std.all;

package util is
  type packet_t is record
    address : std_logic_vector(7 downto 0);  -- where
    valid   : std_logic;
  end record packet_t;
  component fifo is
    generic (
      DEPTH : natural := 16
    );
    port (
      clk_i : in    std_logic;
      q_o   : out   std_logic
    );
  end component fifo;
  function inverted (
    word : in std_logic_vector
  ) return std_logic_vector;
  procedure count (
    signal counter : inout unsigned;
    flag           : in    std_logic
  );
end package util;

package body util is
  -- every bit the other way
  function inverted (
    word : in std_logic_vector
  ) return std_logic_vector is
    variable all_v : std_logic_vector(word'range);
  begin
    for k in word'range loop
      all_v(k) := not word(k);
    end loop;
    return all_v;
  end function inverted;
  procedure count (
    signal counter : inout unsigned;
    flag           : in    std_logic
  ) is
  begin
    if (flag = '1') then
      counter <= counter + 1;
    end if;
  end procedure count;
  impure function answer return natural is
  begin
    return 42;
  end function answer;
end package body util;
";

#[test]
fn a_package_is_all_blocks_and_stays_as_it_is() {
    assert_eq!(saved(PACKAGE), PACKAGE);
    assert_eq!(raws(PACKAGE), 0);
}

#[test]
fn a_package_typed_as_text() {
    let mut app = fresh();
    typ(
        &mut app,
        "library ieee;
use ieee.std_logic_1164.all;
use ieee.numeric_std.all;
package util is
type packet_t is record
address : std_logic_vector(7 downto 0);
valid : std_logic;
end record;
component fifo is
generic (
DEPTH : natural := 16);
clk_i : in std_logic;
q_o : out std_logic);
end component;
function inverted (word : in std_logic_vector) return std_logic_vector;
procedure count (signal counter : inout unsigned; flag : in std_logic);
end package;
package body util is
function inverted (word : in std_logic_vector) return std_logic_vector is
variable all_v : std_logic_vector(word'range);
begin
for k in word'range loop
all_v(k) := not word(k);
end loop;
return all_v;
end function;
procedure count (signal counter : inout unsigned; flag : in std_logic) is
begin
if flag = '1' then
counter <= counter + 1;
end if;
end procedure;
impure function answer return natural is
return 42;
end function answer;
end package body;
",
    );
    let want: String = PACKAGE.lines().filter(|l| !l.trim_start().starts_with("--")).map(|l| l.split("  -- ").next().unwrap().to_string() + "\n").collect();
    let want = want.replace(";\n\npackage", ";\npackage");
    assert_eq!(app.compiled.text.trim_end(), want.trim_end(), "\n--- got ---\n{}", app.compiled.text);
    let d = diags(&mut app);
    assert!(d.is_empty(), "diagnostics: {d:#?}");
}

#[test]
fn declarations_and_bodies_without_parameters() {
    let src = "architecture rtl of e is\n  function f return natural is\n  begin\n    return 1;\n  end function f;\n  procedure p is\n  begin\n    null;\n  end procedure p;\n  function g return natural;\n  procedure q;\nbegin\nend architecture rtl;\n";
    assert_eq!(saved(src), src);
    let mut app = fresh();
    // in an architecture a `;` after the head makes it a declaration
    typ(&mut app, "architecture rtl of e is\nfunction f return natural is\nreturn 1;\nend function;\nprocedure p is\nnull;\nend procedure;\nfunction g return natural;\nprocedure q;\nbegin\n");
    assert_eq!(app.compiled.text.trim_end(), src.trim_end(), "\n--- got ---\n{}", app.compiled.text);
    let mut app = fresh();
    typ(&mut app, "architecture rtl of e is\nprocedure q (a : natural; b : in out_t);\nsignal s : bit;\n");
    assert!(app.compiled.text.contains("  procedure q (\n    a : natural;\n    b : in out_t\n  );\n  signal s : bit;\n"), "{}", app.compiled.text);
}

#[test]
fn when_else_on_one_line_and_on_many() {
    // as written: one condition on one line stays there, else a line per branch
    let src = "architecture rtl of e is\nbegin\n  a     <= b;\n  y     <= a when s = '1' else b;\n  clk   <= not clk after 4 ns when run;\n  y1(0) <= a when s = '1' else\n           b;\n  y2    <= a when s = '1' else  -- first\n           b when t = '1' else  -- then\n           c;                   -- else\nend architecture rtl;\n";
    assert_eq!(saved(src), src);
    assert_eq!(raws(src), 0);
    // comments between the branches, a conversion around, a selected assignment
    let src = "architecture rtl of e is\nbegin\n  y <= a when s = '1' else\n       -- the other\n       b;\n  z <= std_logic_vector(f(a, b)) when (c = \"when\") else (others => '0');\n  with s select\n    q <= a when '1',\n         b when others;\nend architecture rtl;\n";
    let got = saved(src);
    assert_eq!(got.replace("    q <=", "  q <=").split_whitespace().collect::<Vec<_>>(), src.split_whitespace().collect::<Vec<_>>());
    assert_eq!(raws(src), 0, "{got}");
}

#[test]
fn when_else_typed() {
    let mut app = fresh();
    typ(&mut app, "entity e is\nend entity;\narchitecture rtl of e is\nsignal a, b, c, s, y, z : bit;\nbegin\ny <= a when s = '1' else b;\nz <= a when s = '1' else b when y = '1' else c;\nc <= b;\n");
    let out = &app.compiled.text;
    assert!(out.contains("  y <= a when s = '1' else b;\n  z <= a when s = '1' else\n       b when y = '1' else\n       c;\n  c <= b;\n"), "{out}");
    // backspace on the empty condition takes the `when` back
    typ(&mut app, "y <= a when ");
    key(&mut app, KeyCode::Backspace);
    typ(&mut app, ";");
    assert!(app.compiled.text.contains("  y <= a;\n"), "{}", app.compiled.text);
}

#[test]
fn a_loop_without_a_scheme_is_not_an_assignment() {
    let src = "architecture rtl of e is\nbegin\n  p : process is\n  begin\n    loop\n      d := v / u;\n      exit when d = 0;\n    end loop;\n    w <= d;\n  end process p;\nend architecture rtl;\n";
    let out = saved(src);
    assert!(out.contains("    loop\n") && out.contains("    end loop;\n"), "{out}");
    assert_eq!(saved(&out), out);
}

#[test]
fn a_type_that_is_no_list_of_names_stays_text() {
    let mut app = fresh();
    typ(&mut app, "architecture rtl of e is\ntype mem_t is array (0 to 3) of bit;\ntype state_t is (idle, run);\nbegin\n");
    let out = &app.compiled.text;
    assert!(out.contains("  type mem_t is array (0 to 3) of bit;\n  type state_t is (idle, run);\n"), "{out}");
}

pub(super) const SCOPES: &str = "entity e is
  port (
    x : in    bit;
    q : out   bit
  );
end entity e;
architecture rtl of e is
  signal s : bit;
  function f (
    x : bit
  ) return bit is
    variable v : bit;
  begin
    v := x;
    return v;
  end function f;
  procedure p (
    signal t : out bit;
    v        : in  bit
  ) is
  begin
    t <= v;
  end procedure p;
begin
  s <= f(x);
  q <= s;
end architecture rtl;
";

/// The cursor on the row whose compiled line contains `line`.
fn on_line(app: &mut App, line: &str) {
    let l = app.compiled.lines.iter().position(|l| l.contains(line)).expect(line);
    let id = app.compiled.owner[l].0;
    app.cur.row = app.rows.iter().position(|r| r.id == id).expect(line);
    app.cur.field = 0;
    app.cur.ch = 0;
}

fn open_text(name: &str, text: &str) -> App {
    let f = temp().join(format!("blox-sub-{}-{name}.vhd", std::process::id()));
    std::fs::write(&f, text).unwrap();
    let app = App::new(Some(f.display().to_string()));
    let _ = std::fs::remove_file(&f);
    app
}

#[test]
fn a_rename_stays_where_the_name_is_visible() {
    // the parameter: in its function only
    let mut app = open_text("scope1", SCOPES);
    on_line(&mut app, "    x : bit");
    app.cur.field = 1;
    typ(&mut app, "cdata\x1b");
    let out = app.compiled.text.clone();
    assert!(out.contains("    data : bit\n") && out.contains("    v := data;\n") && out.contains("  s <= f(x);\n"), "{out}\n{:?}", app.msg);
    // the port: not where the function has its own `x`
    let mut app = open_text("scope2", SCOPES);
    on_line(&mut app, "    x : in    bit");
    typ(&mut app, "cx_i\x1b");
    let out = app.compiled.text.clone();
    assert!(out.contains("    v := x;\n") && out.contains("  s <= f(x_i);\n"), "{out}\n{:?}", app.msg);
    // the variable of one: the parameter of the other keeps its name
    let mut app = open_text("scope3", SCOPES);
    on_line(&mut app, "    variable v : bit;");
    typ(&mut app, "cres_v\x1b");
    let out = app.compiled.text.clone();
    assert!(out.contains("    res_v := x;\n    return res_v;\n") && out.contains("    t <= v;\n"), "{out}\n{:?}", app.msg);
}

#[test]
fn names_come_from_where_the_cursor_is() {
    use crate::app::TargetKind;
    let mut app = open_text("names", SCOPES);
    on_line(&mut app, "    t <= v;");
    assert_eq!(app.target_kind("t"), Some(TargetKind::Signal), "a parameter of class signal");
    assert_eq!(app.target_kind("v"), None, "an input");
    on_line(&mut app, "    v := x;");
    assert_eq!(app.target_kind("v"), Some(TargetKind::Variable));
    assert_eq!(app.symbol_types().get("x").map(|s| s.as_str()), Some("bit"));
    let names: Vec<String> = app.names_here().iter().map(|d| d.name.to_string()).collect();
    assert!(names.contains(&"f".into()) && names.contains(&"p".into()) && !names.contains(&"t".into()), "{names:?}");
    // gd's cheap cousin: the parameter, not the entity's port of that name
    app.cur.field = 1;
    typ(&mut app, " gs");
    let r = app.rows[app.cur.row].clone();
    assert_eq!(app.doc.node(&r.path).tpl().unwrap().id, "param", "{:?}", app.msg);
}

#[test]
fn the_elements_of_a_record_after_its_dot() {
    let mut app = fresh();
    typ(&mut app, "architecture rtl of e is\ntype in_t is record\nflag : bit;\nlevel : natural;\nend record;\ntype out_t is record\nhead : in_t;\nbody_x : bit;\nend record;\nsignal r : out_t;\nsignal q : bit;\nbegin\nq <= r.");
    let labels = |app: &App| app.popup.as_ref().map(|p| p.items.iter().map(|(l, _)| l.clone()).collect::<Vec<_>>()).unwrap_or_default();
    assert_eq!(labels(&app), ["head", "body_x"]);
    typ(&mut app, "head.l");
    assert_eq!(labels(&app), ["level"]);
    key(&mut app, KeyCode::Tab);
    assert!(app.compiled.text.contains("  q <= r.head.level;\n"), "{}", app.compiled.text);
}

#[test]
fn leader_a_adds_them_where_they_belong() {
    let mut app = open_text("add", "package p is\nend package p;\npackage body p is\nend package body p;\nentity e is\nend entity e;\narchitecture rtl of e is\nbegin\nend architecture rtl;\n");
    let at = |app: &mut App, line: &str| {
        on_line(app, line);
        app.mode = Mode::Normal;
    };
    at(&mut app, "package p is");
    typ(&mut app, " aff\x1b");
    at(&mut app, "package body p is");
    typ(&mut app, " aFq\x1b");
    at(&mut app, "architecture rtl");
    typ(&mut app, " aTr_t\x1b");
    let out = app.compiled.text.clone();
    assert!(out.contains("package p is\n  function f return ;\nend package p;"), "{out}");
    assert!(out.contains("package body p is\n  procedure q is\n  begin\n  end procedure q;\nend package body p;"), "{out}");
    assert!(out.contains("architecture rtl of e is\n  type r_t is record\n  end record r_t;\nbegin"), "{out}");
}

#[test]
fn a_new_signal_from_inside_a_function() {
    // declared above the function: the row being typed moves with it
    let mut app = fresh();
    typ(&mut app, "architecture rtl of e is\nfunction f return bit is\nnew_s");
    let p = app.popup.as_mut().expect("suggestions");
    p.sel = p.items.iter().position(|(_, d)| d.starts_with("＋ new signal")).expect("a new signal");
    key(&mut app, KeyCode::Tab);
    typ(&mut app, "'1';");
    assert!(app.compiled.text.contains("  begin\n    new_s <= '1';\n") && app.compiled.text.contains("  signal new_s : std_logic;\n"), "{}", app.compiled.text);
}
