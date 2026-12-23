//! `:testbench`: what is made from an entity, and where it goes.

use super::*;
use crate::testbench::{file_of, library_in, write, Setup};

const ADC: &str = "\
------------------------------------------------------------
-- @file   adc.vhd
-- @brief  Reads the ADC
--         over SPI.
-- @date   04/2025
-- @author Somebody Else
--
-- @copyright Copyright 2025
-- Licensed under the EUPL.
--
-- @details What it does,
-- at length.
------------------------------------------------------------

library ieee;
use ieee.std_logic_1164.all;
use ieee.numeric_std.all;
use work.globals.all;

entity adc is
  generic (
    bits_g  : natural := 12;
    depth_g : positive
  );
  port (
    -- clocks
    clk125_i : in std_logic;
    rstn_i   : in std_logic;
    -- data
    d_i, e_i : in std_logic_vector(bits_g - 1 downto 0);
    regs_i   : in regs_t;
    open_i   : in unsigned;
    sda      : inout std_logic;
    q_o      : out std_logic
  );
end entity adc;

architecture rtl of adc is
begin
end architecture rtl;
";

fn bench(src: &str, library: &str, vunit: bool) -> String {
    let root = crate::import::import(src);
    let at = root.iter().position(|n| n.tpl().is_some_and(|t| t.id == "entity")).unwrap();
    let text = write(&root, at, &Setup { library: library.into(), vunit, author: "Me".into(), date: "12/2026".into() }).unwrap();
    // as it is shown and saved: all in blocks
    let doc = crate::doc::Doc { root: crate::import::import(&text), ..Default::default() };
    // (an instance without a map is text)
    assert_eq!(crate::import::stats(&doc.root).1, usize::from(!text.contains("map (")), "{text}");
    crate::compile::compile(&doc).text
}

#[track_caller]
fn has(text: &str, part: &str) {
    assert!(text.contains(part), "\n--- wanted ---\n{part}\n--- got ---\n{text}");
}

#[test]
fn the_testbench_of_an_entity() {
    let t = bench(ADC, "test_lib", true);
    // its header: the licence stays, what is about the entity does not
    has(&t, "-- @file   adc_tb.vhd\n-- @brief  Testbench of adc\n-- @date   12/2026\n-- @author Me\n--\n-- @copyright Copyright 2025\n-- Licensed under the EUPL.\n------");
    assert!(!t.contains("SPI") && !t.contains("at length") && !t.contains("Somebody"), "{t}");
    has(&t, "library test_lib;\nuse test_lib.globals.all;\n\nlibrary vunit_lib;\ncontext vunit_lib.vunit_context;\n");
    has(&t, "entity adc_tb is\n  generic (\n    runner_cfg : string\n  );\nend entity adc_tb;\n");
    has(&t, "constant clk_period : time := 8 ns;");
    has(&t, "-- 125 MHz\n");
    has(&t, "  constant bits_g  : natural := 12;\n  constant depth_g : positive := 1;");
    has(&t, "signal clk125_i : std_logic := '0';\n");
    has(&t, "signal d_i      : std_logic_vector(bits_g - 1 downto 0) := (others => '0');\n");
    has(&t, "signal e_i      : ");
    has(&t, "signal regs_i   : regs_t;\n");
    has(&t, "signal open_i   : unsigned(7 downto 0) := (others => '0');");
    has(&t, "signal sda      : std_logic := 'Z';\n");
    has(&t, "\n  signal q_o : std_logic;\n");
    has(&t, "  clk125_i <= not clk125_i after clk_period / 2;\n\n  test_runner_watchdog(runner, 1 ms);\n");
    has(&t, "  dut : entity test_lib.adc\n    generic map (\n      bits_g  => bits_g,\n      depth_g => depth_g\n    )\n    port map (\n      clk125_i => clk125_i,\n");
    has(&t, "    test_runner_setup(runner, runner_cfg);\n\n    wait for 10 * clk_period;\n    rstn_i <= '1';\n    wait until rising_edge(clk125_i);\n\n    -- TODO: the test of adc\n");
    has(&t, "    test_runner_cleanup(runner);\n  end process main;\nend architecture bench;\n");
}

#[test]
fn without_vunit() {
    let src = "entity x is\n  port (\n    clk_a_i : in std_logic;\n    clk_b_i : in std_logic;\n    rst_i : in std_logic;\n    q : out bit\n  );\nend entity x;\n";
    let t = bench(src, "work", false);
    assert!(!t.contains("runner") && !t.contains("library work") && t.starts_with("library ieee;\n"), "{t}");
    // two clocks: a period each · a reset that is on at '1'
    has(&t, "clk_a_i <= not clk_a_i after clk_a_period / 2;\n  clk_b_i <= not clk_b_i after clk_b_period / 2;\n");
    has(&t, "signal rst_i   : std_logic := '1';\n");
    has(&t, "    rst_i <= '0';\n");
    has(&t, "    std.env.finish;\n");
    // nothing but a name
    let t = bench("entity x is\nend entity x;\n", "work", false);
    has(&t, "begin\n  dut : entity work.x;\n");
    has(&t, "wait for 100 ns;\n");
}

#[test]
fn where_it_goes() {
    let to = |f: &str| file_of(Path::new(f), "adc").display().to_string();
    assert_eq!(to("/p/modules/adc/hdl/adc.vhd"), "/p/modules/adc/sim/adc_tb.vhd");
    assert_eq!(to("/p/HDL/other.vhd"), "/p/sim/adc_tb.vhd");
    assert_eq!(to("adc.vhd"), "adc_tb.vhd");
    let texts = ["  dut : entity test_lib.a\n  u : entity work.b\n".to_string(), "x: ENTITY Test_Lib.c port map (".to_string()];
    assert_eq!(library_in(&texts).as_deref(), Some("test_lib"));
    assert_eq!(library_in(&[]), None);
}

#[test]
fn the_command_opens_it() {
    let dir = temp().join("testbench_cmd").join("adc");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("hdl")).unwrap();
    let f = dir.join("hdl/adc.vhd");
    std::fs::write(&f, ADC).unwrap();
    let mut app = fresh();
    app.open_file(&f.display().to_string());
    cmd(&mut app, "testbench");
    let tb = dir.join("sim/adc_tb.vhd");
    assert_eq!(app.file.as_deref(), Some(tb.as_path()), "{:?}", app.msg);
    has(&app.compiled.text, "entity adc_tb is\n");
    // the cursor is where the test goes; u takes it all back
    has(&render(&mut app), "TODO: the test of adc");
    assert!(app.field_text(app.cur.row, 0).is_some_and(|t| t.starts_with("TODO")));
    cmd(&mut app, "w");
    assert!(std::fs::read_to_string(&tb).unwrap().contains("dut : entity work.adc"));
    // once more: the one there is, untouched
    std::fs::write(&tb, "entity mine is\nend entity mine;\n").unwrap();
    let mut app = fresh();
    app.open_file(&f.display().to_string());
    cmd(&mut app, "tb");
    assert_eq!(app.file.as_deref(), Some(tb.as_path()));
    assert!(app.compiled.text.starts_with("entity mine is"), "{}", app.compiled.text);
    assert_eq!(std::fs::read_to_string(&tb).unwrap(), "entity mine is\nend entity mine;\n");
    // a testbench has none
    let mut app = fresh();
    key(&mut app, KeyCode::Esc);
    cmd(&mut app, "testbench");
    assert!(app.msg.as_ref().is_some_and(|m| m.0.contains("no entity")), "{:?}", app.msg);
}
