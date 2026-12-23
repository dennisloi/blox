//! The values of a waveform next to the code.

use super::*;
use std::time::Instant;

/// `file` of tests/data/ open, with a waveform of the design closed (kept).
pub(super) fn seen(tag: &str, file: &str, wave: &str) -> App {
    let root = data(tag);
    std::fs::create_dir_all(root.join(".blox")).unwrap();
    std::fs::write(root.join(".blox/project.toml"), "top = \"blinky\"\n").unwrap();
    let mut app = App::new(Some(root.join(file).display().to_string()));
    cmd(&mut app, &format!("wave {}", root.join(wave).display()));
    assert!(app.wave.is_some(), "{:?}", app.msg);
    typ(&mut app, "q");
    app
}

/// What is after the code on the rows with `text`.
fn notes(app: &mut App, text: &str) -> Vec<String> {
    let s = screen(app, 150, 90);
    s.lines().filter_map(|l| l.split_once(text)).map(|(_, r)| r.trim_end_matches(['│', ' ']).trim().to_string()).collect()
}

/// To the first row with `text` in it, its field `field`.
fn on(app: &mut App, text: &str, field: usize) {
    let row = (0..app.rows.len()).find(|&r| (0..app.nfields(r)).any(|f| app.field_text(r, f).is_some_and(|t| t.contains(text)))).unwrap_or_else(|| panic!("no {text}"));
    (app.cur.row, app.cur.field, app.cur.ch) = (row, field, 0);
}

fn time(app: &App) -> String {
    let w = app.wave_kept.as_ref().or(app.wave.as_ref()).unwrap();
    w.raw.time(w.cursor).unwrap()
}

#[test]
fn the_values_of_a_simulation_are_next_to_the_code() {
    for wave in ["blinky.ghw", "blinky.vcd"] {
        let mut app = seen("live", "blinky.vhd", wave);
        // to where the count goes from 2 to 3
        on(&mut app, "cnt_s + 1", 0);
        while !app.msg.as_ref().is_some_and(|m| m.0.contains("cnt_s 2 → 3")) {
            let before = time(&app);
            typ(&mut app, "]v");
            assert_ne!(time(&app), before, "{:?}", app.msg);
        }
        assert_eq!(time(&app), "75 ns", "{wave}");
        app.cur.row = 0;
        let mut is = |text: &str, want: &[&str]| assert_eq!(notes(&mut app, text), want, "{wave}: {text}");
        is("en_i  : in    std_logic ‹default?›", &["= 1"]);
        is("signal state_s : state_t ‹init?›;", &["= RUN"]);
        is("signal cnt_s   : unsigned(3 downto 0) ‹init?›;", &["= 3"]);
        is("integer range -8 to 7 := -3;", &["= -3"]);
        is("signal pair_s  : pair_t ‹init?›;", &["= valid 1, level 3"]);
        is(":= (x\"a5\", x\"5a\");", &["= (0) a5, (1) 5a"]);
        is("signal busy_s  : boolean ‹init?›;", &["= true"]);
        // the reset is off; the state's `when`; the value that comes
        is("if (rst_i = '1') then", &["✗ rst_i 0"]);
        is("else", &["✓"]);
        is("case state_s is", &["= RUN"]);
        is("when RUN =>", &["✓"]);
        is("when IDLE =>", &[""]);
        is("cnt_s <= cnt_s + 1;", &["= 3 → 4"]);
        is("if ( cnt_s = LAST ) then", &["✗ cnt_s 3"]);
        is("state_s <= DONE;", &[""]);
        is("pair_s.level <= cnt_s(1 downto 0);", &["= 3"]);
        is("for i in 0 to 1 generate", &["i = 0"]);
        is("bit_s <= cnt_s(i);", &["= 1"]);
        is("◷ 75 ns · blinky_tb/dut", &["✓  vsg: not found vhdl_lang 0.0ms  1/66"]);
        // in what is not taken, only where the cursor is
        on(&mut app, "DONE", 0);
        let row = (0..app.rows.len()).rev().find(|&r| app.field_text(r, 1).is_some_and(|t| t == "DONE")).unwrap();
        app.cur.row = row;
        assert_eq!(notes(&mut app, "state_s <= DONE;"), ["= RUN"], "{wave}");
        // the generate's other turn
        on(&mut app, "cnt_s(i)", 0);
        cmd(&mut app, "values instance");
        let p = app.picker.as_ref().unwrap_or_else(|| panic!("{:?}", app.msg));
        assert_eq!(p.items.iter().map(|i| (i.label.as_str(), i.tag)).collect::<Vec<_>>(), [("blinky_tb/dut", Some("HERE")), ("echo_gen[0]", Some("HERE")), ("echo_gen[1]", None)]);
        key(&mut app, KeyCode::Esc);
        cmd(&mut app, "values turn echo_gen 1");
        typ(&mut app, "[v");
        assert_eq!(notes(&mut app, "for i in 0 to 1 generate"), ["i = 1"]);
        assert_eq!(app.msg.as_ref().unwrap().0, "65 ns: bit_s 0 → 1", "{wave}");
        // to the last state, and what a state does next
        on(&mut app, "LAST", 0);
        typ(&mut app, "9]v");
        cmd(&mut app, "values");
        assert_eq!(notes(&mut app, "case state_s is"), [""]);
        cmd(&mut app, "values on");
        assert_eq!(notes(&mut app, "case state_s is").len(), 1);
    }
}

#[test]
fn the_values_of_a_testbench_and_the_signal_in_the_waveform() {
    let mut app = seen("livetb", "blinky_tb.vhd", "blinky.ghw");
    typ(&mut app, "20]c");
    let is = |app: &mut App, text: &str| notes(app, text)[0].clone();
    assert_eq!(is(&mut app, "en_i  => en_s"), "= 1");
    assert!(is(&mut app, "q_o   => q_s").starts_with("= "));
    on(&mut app, "q_s", 0);
    cmd(&mut app, "values show");
    let w = app.wave.as_ref().unwrap();
    assert_eq!(w.data.signals[w.sel].0, "blinky_tb/q_s");
    // a file that is not in it
    typ(&mut app, "q");
    let other = app.file.as_ref().unwrap().with_file_name("other.vhd");
    std::fs::write(&other, "entity other is\nend entity other;\n").unwrap();
    cmd(&mut app, &format!("e {}", other.display()));
    typ(&mut app, "]v");
    assert!(app.msg.as_ref().unwrap().0.contains("nothing of other"), "{:?}", app.msg);
}

/// A capture names the signals from the top on, some of them.
#[test]
fn the_values_of_a_capture_are_those_of_the_instance_selected() {
    let root = data("livecap");
    let twice = "library ieee;\nuse ieee.std_logic_1164.all;\nentity twice is\n  port (clk : in std_logic);\nend entity twice;\narchitecture rtl of twice is\n  signal en_s : std_logic;\nbegin\n  u_a : entity work.blinky generic map (LAST => 2) port map (clk_i => clk, rst_i => '0', en_i => en_s, q_o => open);\n  u_b : entity work.blinky port map (clk_i => clk, rst_i => '0', en_i => en_s, q_o => open);\nend architecture rtl;\n";
    std::fs::write(root.join("twice.vhd"), twice).unwrap();
    std::fs::create_dir_all(root.join(".blox")).unwrap();
    std::fs::write(root.join(".blox/project.toml"), "top = \"twice\"\n").unwrap();
    let mut app = App::new(Some(root.join("blinky.vhd").display().to_string()));
    let mut w = crate::wave::WaveData { signals: vec![("en_s".into(), 1), ("u_a/cnt_s".into(), 4), ("u_b/cnt_s".into(), 4), ("u_b/state_s".into(), 2)], ..Default::default() };
    for (t, a, b) in [(0, 2, 5), (1, 3, 6)] {
        w.push(crate::wave::Row { t, v: vec![1, a, b, 1], ..Default::default() });
    }
    app.open_wave(w);
    typ(&mut app, "jq");
    // LAST is 2 in the first and 5 in the other
    assert_eq!(notes(&mut app, "if ( cnt_s = LAST ) then"), ["✓ cnt_s 2"]);
    assert_eq!(notes(&mut app, "if ( en_i = '1' ) then"), [""], "not captured");
    cmd(&mut app, "values instance u_b");
    assert_eq!(notes(&mut app, "if ( cnt_s = LAST ) then"), ["✓ cnt_s 5"]);
    assert_eq!(notes(&mut app, "when RUN =>"), ["✓"]);
    typ(&mut app, "]c");
    assert_eq!(notes(&mut app, "if ( cnt_s = LAST ) then"), ["✗ cnt_s 6"]);
    assert_eq!(notes(&mut app, "◷ sample 1 · u_b 2/2").len(), 1);
}

/// A long file, a waveform with many signals: drawing stays quick.
#[test]
fn values_in_a_long_file_are_quick() {
    let d = tmpdir("livelong");
    let mut t = String::from("library ieee;\nuse ieee.std_logic_1164.all;\nuse ieee.numeric_std.all;\nentity long is\n  port (clk : in std_logic);\nend entity long;\narchitecture rtl of long is\n");
    (0..800).for_each(|i| t += &format!("  signal s{i} : unsigned(7 downto 0);\n"));
    t += "begin\n";
    (0..800).for_each(|i| t += &format!("  p{i} : process (clk) is\n  begin\n    if rising_edge(clk) then\n      if s{i} = {} then\n        s{i} <= s{i} + 1;\n      end if;\n    end if;\n  end process p{i};\n", i % 9));
    t += "end architecture rtl;\n";
    std::fs::write(d.join("long.vhd"), t).unwrap();
    let mut app = App::new(Some(d.join("long.vhd").display().to_string()));
    let mut w = crate::wave::WaveData { signals: (0..800).map(|i| (format!("s{i}"), 8)).collect(), ..Default::default() };
    (0..40).for_each(|t| w.push(crate::wave::Row { t, v: (0..800).map(|i| (i as u128 + t as u128) & 7).collect(), ..Default::default() }));
    app.open_wave(w);
    typ(&mut app, "q");
    let _ = screen(&mut app, 120, 50);
    let from = Instant::now();
    for _ in 0..20 {
        typ(&mut app, "]c");
        app.update_live();
    }
    let each = from.elapsed() / 20;
    println!("{each:?} for {} rows", app.rows.len());
    assert!(app.wave_kept.as_ref().unwrap().cursor >= 20 && each.as_millis() < 250, "{each:?}");
}

/// The waveform has no signal in the generate: its turns are those of its
/// range.
#[test]
fn a_generate_without_signals_of_its_own() {
    let d = tmpdir("live-generate");
    let f = d.join("pick.vhd");
    std::fs::write(&f, "library ieee;\nuse ieee.std_logic_1164.all;\nentity pick is\n  port (d_i : in std_logic_vector(2 downto 1); q_o : out std_logic_vector(2 downto 1));\nend entity pick;\narchitecture rtl of pick is\nbegin\n  bits : for i in 1 to 2 generate\n    q_o(i) <= d_i(i);\n  end generate bits;\nend architecture rtl;\n").unwrap();
    let mut app = App::new(Some(f.display().to_string()));
    app.autosave = false;
    let mut w = crate::wave::WaveData { signals: vec![("d_i".into(), 2), ("q_o".into(), 2)], ..Default::default() };
    w.push(crate::wave::Row { t: 0, v: vec![1, 1], ..Default::default() });
    app.open_wave(w);
    typ(&mut app, "$q");
    assert_eq!((notes(&mut app, "for i in 1 to 2 generate"), notes(&mut app, "q_o(i) <= d_i(i);")), (vec!["i = 1".to_string()], vec!["= 1".to_string()]));
    cmd(&mut app, "values turn bits 2");
    assert_eq!((notes(&mut app, "for i in 1 to 2 generate"), notes(&mut app, "q_o(i) <= d_i(i);")), (vec!["i = 2".to_string()], vec!["= 0".to_string()]));
}
