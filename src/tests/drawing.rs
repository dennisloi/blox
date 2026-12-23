//! `:states drawing`: the state machine drawn, with and without a waveform.

use super::live::seen;
use super::*;

/// The drawing alone, without its colours and the spaces around it.
fn drawn(app: &App) -> Vec<String> {
    let l: Vec<String> = app.states_view.as_ref().unwrap_or_else(|| panic!("{:?}", app.msg)).d.canvas.iter().map(|r| r.iter().map(|c| c.ch).collect::<String>().trim_end().to_string()).collect();
    l
}

fn state(app: &App) -> &str {
    let v = app.states_view.as_ref().unwrap();
    &v.machine().states[v.sel]
}

#[test]
fn with_a_waveform_where_it_is_and_was() {
    let mut app = seen("drawn", "blinky.vhd", "blinky.ghw");
    typ(&mut app, "7]c");
    cmd(&mut app, "states drawing");
    let want = "
     any state
         │ rst_i = '1'  0×
         ▼
  ╭─────────────╮
  │   IDLE      │◀──────────────╮
  │   2× · 23 % │               │
  ╰──────┬──────╯               │
         │ en_i = '1'  2×       │
         ▼                      │
  ╭─────────────╮               │
  │   RUN       │               │
  │   2× · 73 % │               │
  ╰──────┬──────╯               │
         │ cnt_s = LAST  1×     │
         ▼                      │
  ╭─────────────╮               │
  │   DONE      ├─ always  1× ──╯
  │   1× · 4 %  │
  ╰─────────────╯";
    let got: Vec<String> = drawn(&app).into_iter().filter(|l| !l.is_empty()).collect();
    assert_eq!(got.join("\n"), want.trim_start_matches('\n'), "{}", got.join("\n"));
    assert_eq!(state(&app), "RUN");
    // through the waveform, state by state
    typ(&mut app, "l");
    assert_eq!(state(&app), "DONE");
    assert!(screen(&mut app, 110, 30).contains("RUN → DONE  when cnt_s = LAST"));
    typ(&mut app, "l");
    assert_eq!(state(&app), "IDLE");
    typ(&mut app, "hh");
    assert_eq!(state(&app), "RUN");
    // a transition that never came
    typ(&mut app, "g");
    key(&mut app, KeyCode::Tab);
    key(&mut app, KeyCode::Tab);
    assert!(screen(&mut app, 110, 30).contains("any state → IDLE  when rst_i = '1'   never taken in this waveform"), "{}", screen(&mut app, 110, 30));
    key(&mut app, KeyCode::Tab);
    assert!(screen(&mut app, 110, 30).contains("DONE → IDLE  always"));
    // to the code of it, of a state, and why
    key(&mut app, KeyCode::Enter);
    assert!(app.states_view.is_none());
    assert_eq!(app.field_text(app.cur.row, 0).as_deref(), Some("state_s"));
    cmd(&mut app, "states drawing");
    typ(&mut app, "gjo");
    assert_eq!(app.field_text(app.cur.row, 0).as_deref(), Some("RUN"));
    cmd(&mut app, "states drawing");
    typ(&mut app, "W");
    assert!(app.picker.as_ref().is_some_and(|p| p.title.starts_with("state_s IDLE → RUN at 45 ns")), "{:?}", app.msg);
}

const RX: &str = "library ieee;
use ieee.std_logic_1164.all;
entity rx is
  port (clk, rst, start, tick, bad, stop : in std_logic);
end entity rx;
architecture rtl of rx is
  type st_t is (IDLE, START_BIT, DATA, PARITY, STOP_BIT, BREAK_S, ERR, LOST);
  signal st : st_t;
  signal n : integer range 0 to 7;
begin
  main : process (clk) is
  begin
    if rising_edge(clk) then
      case st is
        when IDLE => if start = '1' then st <= START_BIT; end if;
        when START_BIT => if tick = '1' then if bad = '1' then st <= IDLE; else st <= DATA; end if; end if;
        when DATA => if tick = '1' and n = 7 then st <= PARITY; end if; if bad = '1' then st <= ERR; end if;
        when PARITY => if bad = '1' then st <= ERR; elsif tick = '1' then st <= STOP_BIT; end if;
        when STOP_BIT => if tick = '1' then if stop = '1' then st <= IDLE; else st <= BREAK_S; end if; end if;
        when BREAK_S => if stop = '1' then st <= IDLE; end if;
        when ERR => if stop = '1' then st <= IDLE; end if;
        when LOST => null;
      end case;
      if rst = '1' then
        st <= IDLE;
      end if;
    end if;
  end process main;
end architecture rtl;
";

#[test]
fn lanes_cross_without_joining() {
    let d = tmpdir("drawnbig");
    std::fs::write(d.join("rx.vhd"), RX).unwrap();
    let mut app = App::new(Some(d.join("rx.vhd").display().to_string()));
    cmd(&mut app, "states drawing");
    let l = drawn(&app);
    let find = |t: &str| l.iter().find(|r| r.contains(t)).unwrap_or_else(|| panic!("{t}\n{}", l.join("\n"))).as_str();
    // DATA goes to ERR and PARITY joins it there; STOP_BIT's crosses that one
    assert!(find("DATA ").ends_with("bad = '1' ──────────────────╮  │"));
    assert!(find("PARITY ").ends_with("bad = '1' ──────────────────┤  │"));
    assert!(find("STOP_BIT ").ends_with("tick = '1' and stop = '1' ──┼──┤"));
    assert!(find("ERR ").contains("ERR       │◀──") && find("ERR ").ends_with("╯  │"));
    // every lane ends: no line leaves a character into nothing
    let at = |x: usize, y: usize| l.get(y).and_then(|r| r.chars().nth(x)).unwrap_or(' ');
    for (y, row) in l.iter().enumerate() {
        for (x, c) in row.chars().enumerate() {
            if "│├┤┬╮╭┼".contains(c) {
                assert!("│├┤┴╯╰┼▼┬".contains(at(x, y + 1)), "{c} at {x},{y} goes down to {:?}\n{}", at(x, y + 1), l.join("\n"));
            }
        }
    }
    // said about the state selected
    typ(&mut app, "G");
    assert_eq!(state(&app), "LOST");
    let s = screen(&mut app, 130, 40);
    assert!(s.contains("LOST  0 out, 0 in   nothing leads to it   nothing leads out of it"), "{s}");
    typ(&mut app, "l");
    assert!(app.msg.as_ref().unwrap().0.contains("no waveform of it"));
    typ(&mut app, "q");
    assert!(app.states_view.is_none());
    // nothing to draw
    let mut app = seen("drawnnone", "blinky_tb.vhd", "blinky.ghw");
    cmd(&mut app, "states drawing");
    assert!(app.states_view.is_none() && app.msg.as_ref().unwrap().0.contains("no state machine here"), "{:?}", app.msg);
}
