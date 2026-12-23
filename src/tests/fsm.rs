//! State machines: what leads from one state to another, and when.

use super::*;

const TWO: &str = "entity e is
  port (
    clk_i, rst_i, go_i, stop_i : in bit;
    n_i : in natural
  );
end entity e;

architecture rtl of e is
  type state_t is (IDLE, RUN, HOLD, LOST);
  signal state_s, next_s : state_t := IDLE;
begin
  p_reg : process (clk_i) is
  begin
    if rising_edge(clk_i) then
      if rst_i = '1' then
        state_s <= IDLE;
      else
        state_s <= next_s;
      end if;
    end if;
  end process p_reg;

  p_next : process (all) is
  begin
    next_s <= state_s;
    case state_s is
      when IDLE =>
        if go_i = '1' and n_i > 3 then
          next_s <= RUN;
        end if;
      when RUN | HOLD =>
        if stop_i = '1' or n_i = 0 then
          next_s <= IDLE;
        elsif go_i = '0' then
          next_s <= HOLD;
        else
          next_s <= RUN;
        end if;
      when LOST =>
        next_s <= IDLE;
      when others =>
        next_s <= RUN;
    end case;
  end process p_next;
end architecture rtl;
";

fn machines(text: &str) -> Vec<crate::fsm::Machine> {
    let mut ws = crate::workspace::Workspace::default();
    ws.set_live(Path::new("/x/e.vhd"), text);
    let doc = crate::doc::Doc { root: crate::import::import(text), ..Default::default() };
    crate::fsm::machines(&doc, ws.index())
}

fn moves(m: &crate::fsm::Machine) -> Vec<String> {
    m.moves.iter().map(|x| format!("{} -> {}: {}", x.from.join(","), x.to, x.condition())).collect()
}

#[test]
fn a_machine_in_two_processes() {
    let all = machines(TWO);
    assert_eq!(all.len(), 1);
    let m = &all[0];
    assert_eq!((m.names.join(" "), m.states.join(" "), m.start.as_str(), m.known), ("state_s next_s".into(), "IDLE RUN HOLD LOST".into(), "IDLE", true));
    assert_eq!(
        moves(m),
        [
            " -> IDLE: rst_i = '1'",
            "IDLE -> RUN: go_i = '1' and n_i > 3",
            "RUN,HOLD -> IDLE: stop_i = '1' or n_i = 0",
            "RUN -> HOLD: not (stop_i = '1' or n_i = 0) and go_i = '0'",
            "HOLD -> RUN: not (stop_i = '1' or n_i = 0) and go_i /= '0'",
            "LOST -> IDLE: always",
        ]
    );
    assert_eq!(m.never_entered(), ["LOST"]);
    assert!(m.never_left().is_empty());
}

#[test]
fn a_machine_in_one_process() {
    let text = TWO.replace("next_s <= state_s;\n", "").replace("next_s", "state_s").replace("state_s, state_s", "state_s").replace("      else\n        state_s <= state_s;\n", "");
    let text = text.replace("case state_s is", "if state_s = HOLD and go_i = '1' then\nstate_s <= LOST;\nend if;\ncase state_s is").replace("when LOST =>\n        state_s <= IDLE;", "when LOST =>\n        null;");
    let all = machines(&text);
    let m = &all[0];
    assert!(moves(m).contains(&"HOLD -> LOST: go_i = '1'".to_string()), "{:?}", moves(m));
    assert!(m.never_entered().is_empty());
    assert_eq!(m.never_left(), ["LOST"]);
}

#[test]
fn nothing_is_claimed_when_not_all_is_known() {
    // from a port, from a procedure, by another entity
    for more in ["next_s <= other_i;", "advance(next_s);", "next_s <= f(state_s);"] {
        let all = machines(&TWO.replace("    next_s <= state_s;\n", &format!("    {more}\n")));
        assert!(!all[0].known && all[0].never_entered().is_empty(), "{more}");
    }
    // no `case`: an enumeration, no machine
    let text = TWO.replace("case state_s is", "case mode_i is");
    assert!(machines(&text).is_empty());
}

#[test]
fn the_list_of_states() {
    let mut app = fresh();
    app.doc.root = crate::import::import(TWO);
    app.file = Some("/x/e.vhd".into());
    app.force_refresh();
    key(&mut app, KeyCode::Esc);
    app.ws.set_live(Path::new("/x/e.vhd"), TWO);
    typ(&mut app, ":states");
    key(&mut app, KeyCode::Enter);
    let p = app.picker.as_ref().expect("the list");
    assert_eq!(p.title, "state_s: 4 states, 6 transitions, starts in IDLE");
    let rows: Vec<String> = p.items.iter().map(|i| format!("{} {} | {}", i.tag.unwrap_or("-"), i.label, i.detail)).collect();
    assert_eq!(rows[..3], ["DEAD nothing leads to LOST | it does not start there either", "- any → IDLE | rst_i = '1'", "- IDLE → RUN | go_i = '1' and n_i > 3"]);
    typ(&mut app, "hold /=");
    key(&mut app, KeyCode::Enter);
    let line = app.compiled.map[&app.rows[app.cur.row].id].header as usize;
    assert_eq!((app.compiled.lines[line].trim(), app.compiled.lines[line - 1].trim()), ("next_s <= RUN;", "else"));
    app.merge_diags();
    assert!(app.diags.iter().any(|d| d.msg == "nothing leads state_s to LOST"), "{:?}", app.diags);
}
