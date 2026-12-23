//! Typing VHDL as text gives blocks: constructs, sections, end-of-row comments.

use super::*;

#[test]
fn typing_plain_vhdl_builds_blocks() {
    let mut app = fresh();
    typ(&mut app, TYPED);
    let out = app.compiled.text.trim_end().to_string() + "\n";
    // the trailing empty raw row compiles to a blank line
    assert_eq!(out, EXPECTED, "\n--- got ---\n{}", app.compiled.text);
    let d = diags(&mut app);
    assert!(d.is_empty(), "diagnostics: {d:#?}");
}

#[test]
fn demo_is_clean() {
    let mut app = App::new(None);
    let d = diags(&mut app);
    assert!(d.is_empty(), "diagnostics: {d:#?}\n{}", app.compiled.text);
}

#[test]
fn error_maps_to_field() {
    let mut app = fresh();
    typ(&mut app, "library ieee;\nuse ieee.std_logic_1164.all;\nentity e is\na : in std_logc);\n");
    let d = diags(&mut app);
    assert!(!d.is_empty(), "expected an error for std_logc\n{}", app.compiled.text);
    // the diagnostic lands on the port row, field 2 (type)
    let hit = app.diag_at.values().flatten().any(|(_, f)| *f == Some(2));
    assert!(hit, "{:?}", app.diag_at);
}

#[test]
fn case_and_instance() {
    let mut app = fresh();
    typ(
        &mut app,
        "library ieee;
use ieee.std_logic_1164.all;
entity sub is
x : in std_logic;
y : out std_logic);
end entity;
library ieee;
use ieee.std_logic_1164.all;
entity top is
a : in std_logic;
b : out std_logic);
end entity;
architecture rtl of top is
begin
u1: entity work.sub",
    );
    // Tab: autofill creates the port map and lands on the first actual
    typ(&mut app, "\ta");
    key(&mut app, KeyCode::Down);
    typ(&mut app, "b\x1b");
    let out = app.compiled.text.clone();
    assert!(out.contains("  u1 : entity work.sub\n    port map (\n      x => a,\n      y => b\n    );"), "{out}");
    let d = diags(&mut app);
    assert!(d.is_empty(), "diagnostics: {d:#?}\n{out}");
}

#[test]
fn case_statement() {
    let mut app = fresh();
    typ(
        &mut app,
        "entity e is
end entity;
architecture a of e is
signal s : integer := 0;
signal t : integer;
begin
process (s)
begin
case s is
when 0 =>
t <= 1;
when others =>
t <= 2;
end case;
end process;
",
    );
    let out = app.compiled.text.clone();
    assert!(
        out.contains("    case s is\n      when 0 =>\n        t <= 1;\n      when others =>\n        t <= 2;\n    end case;\n  end process;"),
        "{out}"
    );
    let d = diags(&mut app);
    assert!(d.is_empty(), "diagnostics: {d:#?}\n{out}");
}

#[test]
fn end_after_close_is_absorbed() {
    let mut app = fresh();
    typ(&mut app, "entity blink is\nclk : in bit);\nend entity;\narchitecture a of blink is\n");
    assert!(!app.compiled.text.contains("end entity\n"), "{}", app.compiled.text);
}

#[test]
fn leader_module_and_seq_process() {
    let mut app = fresh();
    // <space>m: module backbone, cursor on the entity name
    typ(&mut app, "\x1b m");
    assert_eq!(app.mode, Mode::Insert);
    typ(&mut app, "blink\nclk : in std_logic;\nrstn : in std_logic;\nd : in std_logic;\nq : out std_logic);\x1b");
    // <space>ps: sequential process, cursor on the label, clock/reset empty
    typ(&mut app, " ps");
    assert_eq!(app.mode, Mode::Insert);
    assert!(app.compiled.text.contains("  process () is\n  begin\n    if rising_edge() then\n      if ( = '0') then\n      else\n      end if;\n    end if;\n  end process;"), "{}", app.compiled.text);
    typ(&mut app, "p_reg\tclk\trstn\nq <= '0';\nelse\nq <= d;\x1b");
    let out = app.compiled.text.clone();
    let expected = "architecture rtl of blink is
begin
  p_reg : process (clk) is
  begin
    if rising_edge(clk) then
      if (rstn = '0') then
        q <= '0';
      else
        q <= d;
      end if;
    end if;
  end process p_reg;
end architecture rtl;";
    assert!(out.contains(expected), "{out}");
    let d = diags(&mut app);
    assert!(d.is_empty(), "{d:#?}\n{out}");
}

#[test]
fn leader_comb_process_and_add_signal() {
    let mut app = fresh();
    typ(&mut app, "\x1b:module m\n\x1b pc");
    typ(&mut app, "p_comb\x1b as");
    typ(&mut app, "s\tstd_logic\x1b");
    let out = app.compiled.text.clone();
    assert!(out.contains("architecture rtl of m is\n  signal s : std_logic;\nbegin\n  p_comb : process (all) is\n  begin\n  end process p_comb;"), "{out}");
}

#[test]
fn module_command_with_name() {
    let mut app = fresh();
    typ(&mut app, "\x1b:module top\n");
    assert_eq!(app.mode, Mode::Insert);
    let out = app.compiled.text.clone();
    assert!(out.contains("entity top is\nend entity top;\n\narchitecture rtl of top is\nbegin\nend architecture rtl;"), "{out}");
    let d = diags(&mut app);
    assert!(d.is_empty(), "{d:#?}\n{out}");
    // cursor is on the first port
    typ(&mut app, "a : in bit");
    assert!(app.compiled.text.contains("port (\n    a : in    bit\n  );"), "{}", app.compiled.text);
}

#[test]
fn comb_process() {
    let mut app = fresh();
    typ(&mut app, "entity e is\n");
    typ(&mut app, "\x1b:module x\n\x1b");
    let ghost = app.rows.iter().rposition(|r| matches!(r.kind, crate::doc::RowKind::Ghost(1))).expect("statements ghost");
    app.cur.row = ghost;
    typ(&mut app, "icomb ");
    assert!(app.compiled.text.contains("  process (all) is\n  begin\n  end process;"), "{}", app.compiled.text);
}

#[test]
fn comments_and_todos() {
    let mut app = fresh();
    typ(&mut app, "--TODO: wire the reset\n--plain note\nentity e is\n");
    let out = app.compiled.text.clone();
    assert!(out.starts_with("-- TODO: wire the reset\n-- plain note\nentity e is"), "{out}");
    let todos = app.todo_items();
    assert_eq!(todos.len(), 1);
    assert_eq!(todos[0].tag, Some("TODO"));
    typ(&mut app, "\x1bG]t");
    assert_eq!(app.field_text(app.cur.row, 0), Some("TODO: wire the reset"));
    let screen = render(&mut app);
    assert!(screen.contains("▏ TODO: wire the reset"), "{screen}");
}

#[test]
fn sections() {
    let mut app = counter_app();
    // a second process, then a section over both
    typ(&mut app, " pc");
    typ(&mut app, "p_comb\x1b");
    let first = app.rows.iter().position(|r| app.doc.node(&r.path).tpl().map(|t| t.id == "seqproc").unwrap_or(false)).unwrap();
    app.cur.row = first;
    typ(&mut app, " aS");
    typ(&mut app, "COUNTER LOGIC\x1b");
    let out = app.compiled.text.clone();
    assert!(out.contains("begin\n  -------------------\n  -- COUNTER LOGIC --\n  -------------------\n  process (clk_i) is"), "{out}");
    assert!(out.contains("end process p_comb;\nend architecture rtl;"), "{out}");
    assert_eq!(app.section_items().len(), 1);
    // `---` on an empty row: another section, empty for now
    typ(&mut app, "Go---TAIL\x1b");
    assert_eq!(app.section_items().len(), 2, "{}", app.compiled.text);
    typ(&mut app, "gg]]");
    assert_eq!(app.field_text(app.cur.row, 0), Some("COUNTER LOGIC"));
    typ(&mut app, "]]");
    assert_eq!(app.field_text(app.cur.row, 0), Some("TAIL"));
    // folding a section folds everything in it
    typ(&mut app, "[[za");
    let screen = render(&mut app);
    assert!(screen.contains("COUNTER LOGIC") && screen.contains("⋯ 2 items"), "{screen}");
    // dd on the banner: the banner goes, its processes stay (u brings it back)
    typ(&mut app, "za");
    typ(&mut app, "gg]]");
    assert_eq!(app.field_text(app.cur.row, 0), Some("COUNTER LOGIC"));
    typ(&mut app, "dd");
    let out = app.compiled.text.clone();
    assert!(!out.contains("COUNTER LOGIC") && out.contains("process (clk_i) is") && out.contains("end process p_comb;"), "{out}");
    assert_eq!(app.section_items().len(), 1, "TAIL is left");
    typ(&mut app, "u");
    assert!(app.compiled.text.contains("-- COUNTER LOGIC --") && app.compiled.text.contains("end process p_comb;"));
    // the empty one at the end too
    typ(&mut app, "G");
    while app.field_text(app.cur.row, 0) != Some("TAIL") {
        typ(&mut app, "k");
    }
    typ(&mut app, "dd");
    assert!(!app.compiled.text.contains("TAIL"), "{}", app.compiled.text);
}

#[test]
fn sections_do_not_nest() {
    let mut app = counter_app();
    typ(&mut app, " pc");
    typ(&mut app, "p_a\x1b pc");
    typ(&mut app, "p_b\x1b");
    let seq = app.rows.iter().position(|r| app.doc.node(&r.path).tpl().map(|t| t.id == "seqproc").unwrap_or(false)).unwrap();
    app.cur.row = seq;
    typ(&mut app, " aSONE\x1b");
    // a second section on p_b, which is inside ONE
    let pb = app.rows.iter().position(|r| app.field_text_at(r, 0) == Some("p_b")).unwrap();
    app.cur.row = pb;
    typ(&mut app, " aSTWO\x1b");
    let out = app.compiled.text.clone();
    // both banners at the same indentation, TWO holds p_b only
    assert!(out.contains("\n  -- ONE --\n"), "{out}");
    assert!(out.contains("end process p_a;\n\n  ---------\n  -- TWO --\n  ---------\n  p_b : process (all) is"), "{out}");
    let secs: Vec<_> = app.rows.iter().filter(|r| app.doc.node(&r.path).tpl().map(|t| t.cat == crate::template::Cat::Section).unwrap_or(false) && r.kind == crate::doc::RowKind::Header).map(|r| r.path.len()).collect();
    assert_eq!(secs, vec![2, 2], "sections are siblings");
}

#[test]
fn trailing_comments_on_ports() {
    let mut app = fresh();
    typ(&mut app, "\x1b:module m\n");
    typ(&mut app, "clk_i : in std_logic; -- system clock\nrstn_i : in std_logic;--Active low synchronous reset\nq : out std_logic_vector(7 downto 0)--result\x1b");
    let out = app.compiled.text.clone();
    let expect = "  port (
    clk_i  : in    std_logic;                    -- system clock
    rstn_i : in    std_logic;                    -- Active low synchronous reset
    q      : out   std_logic_vector(7 downto 0)  -- result
  );";
    assert!(out.contains(expect), "{out}");
    assert!(diags(&mut app).is_empty(), "{out}");
}

#[test]
fn names_on_new_rows_pick_the_operator() {
    let mut app = fresh();
    typ(&mut app, "\x1b:module m\n");
    typ(&mut app, "clk : in std_logic;\nled_o : out std_logic);\x1b");
    // a signal and a process with a variable
    typ(&mut app, " ass_reg\tstd_logic\x1b pc");
    typ(&mut app, "p\x1b");
    // variable in the process declarations
    let ghost = app.rows.iter().position(|r| r.kind == crate::doc::RowKind::Ghost(0) && app.doc.node(&r.path).tpl().map(|t| t.id == "process").unwrap_or(false)).unwrap();
    app.cur.row = ghost;
    typ(&mut app, "ivariable v_cnt : integer\x1b");
    // statements: `le` + Tab -> led_o <= ; `v_` + Tab -> v_cnt :=
    let ghost = app.rows.iter().position(|r| r.kind == crate::doc::RowKind::Ghost(1)).unwrap();
    app.cur.row = ghost;
    typ(&mut app, "ile");
    let p = app.popup.as_ref().expect("target suggestions");
    assert!(p.items.iter().any(|(l, d)| l == "led_o" && d.contains("<=")), "{:?}", p.items);
    assert!(!p.items.iter().any(|(l, _)| l == "clk"), "inputs are not targets");
    typ(&mut app, "\t'1';\nv_\t0;\ns_\t");
    // `<=` typed on a variable still becomes `:=`
    typ(&mut app, "'0';\nv_cnt <= 1;\x1b");
    let out = app.compiled.text.clone();
    assert!(out.contains("    led_o <= '1';\n    v_cnt := 0;\n    s_reg <= '0';\n    v_cnt := 1;"), "{out}");
    assert!(diags(&mut app).is_empty(), "{out}");
}

#[test]
fn clocked_if_without_else_is_not_a_reset() {
  for lvl in ["'0'", "'1'"] {
    let src = &format!("architecture rtl of x is\nbegin\n  index_p : process (clk) is\n  begin\n    if rising_edge(clk) then\n      if (sent_s = {lvl}) then\n        n <= n + 1;\n      end if;\n    end if;\n  end process index_p;\nend architecture rtl;\n");
    let nodes = crate::import::import(src);
    let doc = crate::doc::Doc { root: nodes, lang: crate::lang::Lang::Vhdl, plain: false };
    // stable: written, read back and written again, the same text
    let once = crate::compile::compile(&doc).text;
    let again = crate::compile::compile(&crate::doc::Doc { root: crate::import::import(&once), lang: crate::lang::Lang::Vhdl, plain: false }).text;
    assert_eq!(once, again);
    assert!(once.contains("      end if;\n    end if;") && !once.contains("else"), "{once}");
    let ids: Vec<String> = doc.root.iter().flat_map(|n| match &n.kind {
        crate::doc::NodeKind::Block(b) => b.bodies.iter().flatten().filter_map(|c| c.tpl().map(|t| t.id.to_string())).collect(),
        _ => vec![],
    }).collect();
    assert!(ids.contains(&"process".to_string()), "{ids:?}");
  }
}

#[test]
fn generates_component_instances_and_port_defaults() {
    let src = "entity g is
  port (
    a_i : in    std_logic := '0';
    q_o : out   std_logic
  );
end entity g;

architecture rtl of g is
begin
  hd_gen : if (n = 2) generate
    x <= y;
  else generate
    x <= z;
  end generate hd_gen;
  lamp_gen : for i in 0 to 1 generate
    attribute LOC of lamp_inst : label is \"BANK\" & integer'image(i);
  begin
    lamp_inst : component LEDDRV
      generic map (
        D_I => \"0b1\"
      )
      port map (
        LED_ANODE  => level(i),
        LED_FAULTS => open
      );
    inner : if c generate
      w <= v;
    end generate inner;
  end generate lamp_gen;
end architecture rtl;
";
    let nodes = crate::import::import(src);
    let doc = crate::doc::Doc { root: nodes, lang: crate::lang::Lang::Vhdl, plain: false };
    let mut ids = Vec::new();
    fn go(l: &[crate::doc::Node], ids: &mut Vec<String>) {
        for n in l {
            if let crate::doc::NodeKind::Block(b) = &n.kind {
                ids.push(b.tpl.clone());
                for body in &b.bodies { go(body, ids); }
            }
        }
    }
    go(&doc.root, &mut ids);
    for id in ["ifgen", "forgen", "compinst", "port"] {
        assert!(ids.iter().any(|i| i == id), "{id} in {ids:?}");
    }
    assert_eq!(ids.iter().filter(|i| *i == "ifgen").count(), 2, "{ids:?}");
    let out = crate::compile::compile(&doc).text;
    assert_eq!(out, src);
}

#[test]
fn aliases_are_blocks() {
    let src = "architecture rtl of x is\n  signal bus_s : std_logic_vector(7 downto 0);\n  alias hi_s : std_logic_vector(3 downto 0) is bus_s(7 downto 4);\n  alias lo_s is bus_s(3 downto 0);\nbegin\nend architecture rtl;\n";
    let doc = crate::doc::Doc { root: crate::import::import(src), lang: crate::lang::Lang::Vhdl, plain: false };
    let (blocks, raws) = crate::import::stats(&doc.root);
    assert_eq!(raws, 0, "aliases stay blocks");
    assert!(blocks >= 4);
    let once = crate::compile::compile(&doc).text;
    // lined up with the signal before them
    assert!(once.contains("alias hi_s   : std_logic_vector(3 downto 0) is bus_s(7 downto 4);"), "{once}");
    assert!(once.contains("alias lo_s   is bus_s(3 downto 0);"), "{once}");
}

#[test]
fn alias_of_a_slice_needs_its_subtype() {
    let t = "architecture a of e is\n  signal p : std_logic_vector(104 downto 0);\n  alias aps1_data_s is p(97 downto 49);\n  alias ok_s : std_logic_vector(48 downto 0) is p(97 downto 49);\n  alias bit_s is p(98);\n  alias all_s is p;\n  -- alias c_s is p(3 downto 0);\n  alias up_s is\n    p(2 to 5);\nbegin\nend;\n";
    let d = crate::analysis::alias_slices(t);
    assert_eq!(d.len(), 2, "{d:?}");
    assert_eq!((d[0].line, d[0].col), (2, 8));
    assert!(d[0].msg.contains("(97 downto 49)") && d[0].msg.contains("std_logic_vector(48 downto 0)"), "{}", d[0].msg);
    assert_eq!(d[1].line, 7);
    assert!(d[1].msg.contains("std_logic_vector(0 to 3)"), "{}", d[1].msg);
}

/// `;` inside parentheses that are closed already ends the row.
#[test]
fn a_semicolon_inside_a_finished_type() {
    let has = |app: &App, x: &str| assert!(app.compiled.text.contains(x), "{}", app.compiled.text);
    let mut app = fresh();
    typ(&mut app, "architecture a of e is\nsignal s : std_logic_v");
    key(&mut app, KeyCode::Tab);
    typ(&mut app, "7;signal n : natural range 0 to 3;\nbegin\ns <= f(a, b);\n");
    has(&app, "  signal s : std_logic_vector(7 downto 0);\n  signal n : natural range 0 to 3;\nbegin\n  s <= f(a, b);\n");
    // not one that is not closed yet, or in a string
    typ(&mut app, "s <= f(\";\", ';', c);\n");
    has(&app, "  s <= f(\";\", ';', c);\n");
}
