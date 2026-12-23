//! ␣ca: `if … elsif …` on one object into a `case`, and back.

use super::*;

fn unit(statements: &str) -> String {
    format!(
        "library ieee;
use ieee.std_logic_1164.all;
use ieee.numeric_std.all;

entity e is
  generic (
    G : natural := 3
  );
end entity e;

architecture a of e is
  type state_t is (IDLE, RUN, STOP);
  constant CMD_RD : std_logic_vector(3 downto 0) := x\"1\";
  constant CMD_WR : std_logic_vector(3 downto 0) := x\"2\";
  signal state_s : state_t;
  signal cmd_s : std_logic_vector(3 downto 0);
  signal n_s : natural;
  signal cnt_s : unsigned(3 downto 0);
  signal a, b, c, x : std_logic;
begin
  p : process (all) is
  begin
{statements}  end process p;
end architecture a;
"
    )
}

/// The statements after ␣ca's change on the first row with `row` (None:
/// nothing offered).
fn turned(statements: &str, row: &str) -> Option<String> {
    let mut app = fresh();
    let text = unit(statements);
    app.doc.root = crate::import::import(&text);
    app.force_refresh();
    key(&mut app, KeyCode::Esc);
    app.ws.set_live(Path::new("/x/e.vhd"), &text);
    let _ = app.ws.index();
    let i = (0..app.rows.len()).find(|&i| app.compiled.map.get(&app.rows[i].id).is_some_and(|m| app.compiled.lines[m.header as usize].trim() == row));
    app.cur = crate::app::Cursor { row: i.unwrap_or_else(|| panic!("{row}: {}", app.compiled.text)), ..Default::default() };
    let actions = app.code_actions();
    let k = actions.iter().position(|a| a.detail.contains("instead of"))?;
    typ(&mut app, " ca");
    for _ in 0..k {
        key(&mut app, KeyCode::Down);
    }
    key(&mut app, KeyCode::Enter);
    let t = &app.compiled.text;
    let from = t.find("  begin\n").unwrap() + 8;
    Some(t[from..t.find("  end process").unwrap()].to_string())
}

const IF: &str = "    if (state_s = IDLE) then  -- waiting
      x <= a;
    elsif (state_s = RUN or state_s = STOP) then
      -- on the way
      x <= b;
    end if;
";

const CASE: &str = "    case state_s is
      when IDLE =>
        x <= a;
      when RUN | STOP =>
        -- on the way
        x <= b;
    end case;
";

#[test]
fn an_if_into_a_case() {
    // every literal is there: no `others`
    let said = turned(IF, "if (state_s = IDLE) then  -- waiting").unwrap();
    assert_eq!(said, CASE.replace("when IDLE =>", "when IDLE =>  -- waiting"));
    // from an `elsif`; with an `else`; without
    let s = "    if (cmd_s = CMD_RD) then\n      x <= a;\n    elsif (CMD_WR = cmd_s) then  -- write\n      x <= b;\n    else\n      x <= c;\n    end if;\n";
    let case = "    case cmd_s is\n      when CMD_RD =>\n        x <= a;\n      when CMD_WR =>  -- write\n        x <= b;\n      when others =>\n        x <= c;\n    end case;\n";
    assert_eq!(turned(s, "elsif (CMD_WR = cmd_s) then  -- write").unwrap(), case);
    let s = "    if (n_s = 1) then\n      x <= a;\n    elsif (n_s = 2) then\n      x <= b;\n    end if;\n";
    assert_eq!(turned(s, "if (n_s = 1) then").unwrap(), "    case n_s is\n      when 1 =>\n        x <= a;\n      when 2 =>\n        x <= b;\n      when others =>\n        null;\n    end case;\n");
}

#[test]
fn an_if_that_is_no_case() {
    for (one, other) in [
        // two objects, no comparison, the same twice, a generic, a number
        // for a vector, another length
        ("state_s = IDLE", "a = '1'"),
        ("state_s = IDLE", "state_s /= RUN"),
        ("state_s = IDLE", "state_s = idle"),
        ("state_s = IDLE", "state_s = RUN and a = '1'"),
        ("n_s = 1", "n_s = G"),
        ("cnt_s = 1", "cnt_s = 2"),
        ("cmd_s = \"0001\"", "cmd_s = \"010\""),
        ("n_s = 1", "n_s = 1 + 1"),
        ("a = b", "a = c"),
    ] {
        let s = format!("    if ({one}) then\n      x <= a;\n    elsif ({other}) then\n      x <= b;\n    end if;\n");
        assert_eq!(turned(&s, &format!("if ({one}) then")), None, "{one} / {other}");
    }
    assert_eq!(turned("    if (state_s = IDLE) then\n      x <= a;\n    end if;\n", "if (state_s = IDLE) then"), None);
}

#[test]
fn a_case_into_an_if() {
    let s = "    case cmd_s is  -- what to do
      when CMD_RD | CMD_WR =>
        x <= a;
      -- then
      when \"1111\" =>  -- all
        x <= b;
      when others =>
        null;
    end case;
";
    let want = "    if (cmd_s = CMD_RD or cmd_s = CMD_WR) then  -- what to do
      x <= a;
    elsif (cmd_s = \"1111\") then  -- all
      -- then
      x <= b;
    end if;
";
    assert_eq!(turned(s, "case cmd_s is  -- what to do").unwrap(), want);
    // no `others`: the last one is what is left
    let want = "    if (state_s = IDLE) then
      x <= a;
    else
      -- state_s = RUN or state_s = STOP
      -- on the way
      x <= b;
    end if;
";
    assert_eq!(turned(CASE, "when RUN | STOP =>").unwrap(), want);
    // parentheses around the object, a comment behind the first: and back
    let s = "    case (state_s) is
      when IDLE =>  -- waiting
        x <= a;
      when RUN =>
        x <= b;
      when others =>
        x <= c;
    end case;
";
    let want = "    if (state_s = IDLE) then  -- waiting
      x <= a;
    elsif (state_s = RUN) then
      x <= b;
    else
      x <= c;
    end if;
";
    assert_eq!(turned(s, "case (state_s) is").unwrap(), want);
    assert_eq!(turned(want, "elsif (state_s = RUN) then").unwrap(), s.replace("(state_s) is", "state_s is"));
    // a range is no comparison
    assert_eq!(turned("    case n_s is\n      when 1 to 3 =>\n        x <= a;\n      when others =>\n        x <= b;\n    end case;\n", "case n_s is"), None);
}
