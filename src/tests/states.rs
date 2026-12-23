//! Enumerations: a `case` that misses one of their literals, and the
//! literals offered where one is typed.

use super::*;
use crate::analysis::Sev;

fn unit(statements: &str) -> String {
    format!(
        "entity e is
  port (
    clk : in bit
  );
end entity e;

architecture rtl of e is
  type state_t is (IDLE, RUN, Stop);
  subtype some_t is state_t range IDLE to RUN;
  subtype same_t is state_t;
  type rec_t is record
    mode : state_t;
    n : natural;
  end record rec_t;
  type recs_t is array (0 to 3) of rec_t;
  signal state_s : state_t;
  signal some_s : some_t;
  signal same_s : same_t;
  signal recs_s : recs_t;
  signal on_s : boolean;
  signal n_s : natural;
begin
  p : process (clk) is
  begin
{statements}  end process p;
end architecture rtl;
"
    )
}

/// What the check says, `line: message`, and that it is an error.
fn said(statements: &str) -> Vec<String> {
    let mut ws = crate::workspace::Workspace::default();
    let text = unit(statements);
    ws.set_live(Path::new("/x/e.vhd"), &text);
    let doc = crate::doc::Doc { root: crate::import::import(&text), ..Default::default() };
    let compiled = crate::compile::compile(&doc);
    let d = crate::widths::check(&doc, &compiled, ws.index());
    assert!(d.iter().all(|d| d.sev == Sev::Error), "{d:?}");
    d.into_iter().map(|d| format!("{}: {}", compiled.lines[d.line as usize].trim(), d.msg)).collect()
}

fn case(sel: &str, whens: &[&str]) -> String {
    let rows: String = whens.iter().map(|w| format!("when {w} => n_s <= 1;\n")).collect();
    format!("case {sel} is\n{rows}end case;\n")
}

#[test]
fn a_case_that_misses_a_literal() {
    assert_eq!(said(&case("state_s", &["IDLE", "run"])), ["case state_s is: no `when` for Stop (␣ca adds it)"]);
    assert_eq!(said(&case("same_s", &["IDLE"])), ["case same_s is: no `when` for RUN, Stop (␣ca adds them)"]);
    assert_eq!(said(&case("recs_s(1).mode", &["IDLE | RUN"])), ["case recs_s(1).mode is: no `when` for Stop (␣ca adds it)"]);
    assert_eq!(said(&case("on_s", &["true"])), ["case on_s is: no `when` for false (␣ca adds it)"]);
    assert_eq!(said(&case("state_s", &["IDLE", "RUN | IDLE", "others"])), ["when RUN | IDLE =>: IDLE has a `when` already"]);
}

#[test]
fn a_case_that_is_fine_or_not_known() {
    let fine = |sel: &str, w: &[&str]| assert_eq!(said(&case(sel, w)), Vec::<String>::new(), "{sel} {w:?}");
    fine("state_s", &["IDLE", "RUN", "STOP"]);
    fine("state_s", &["IDLE | RUN | Stop"]);
    fine("state_s", &["IDLE", "others"]);
    // a range of them, part of an enumeration, no enumeration, not declared
    fine("state_s", &["IDLE to RUN", "Stop"]);
    fine("some_s", &["IDLE", "RUN"]);
    fine("n_s", &["1", "2"]);
    fine("what_s", &["A"]);
}

/// `blox --lint`: at the lines of the file, however it is written.
#[test]
fn lint_says_where_in_the_file() {
    let text = unit(&case("state_s", &["IDLE"])).replace("type rec_t", "\n\n-- a comment\n\ntype rec_t").replace("signal some_s : some_t;\n  signal same_s : same_t;", "signal some_s, other_s, third_s : some_t; signal same_s : same_t;");
    let mut ws = crate::workspace::Workspace::default();
    let d = crate::lint::vhdl(Path::new("/x/e.vhd"), &text, &mut ws);
    let at: Vec<String> = d.iter().map(|d| text.lines().nth(d.line as usize).unwrap().chars().skip(d.col as usize).take((d.end_col - d.col) as usize).collect()).collect();
    // (its declaration, which nothing drives, and the `case`)
    assert_eq!(at, ["state_s", "state_s"], "{d:?}");
}

/// The same in a text full of passages that are alike.
#[test]
fn lint_keeps_its_place() {
    let process = |k: usize| format!("  p{k} : process (clk) begin\n    if clk'event and clk = '1' then n_s <= n_s + 1; end if; -- {k}\n    case state_s is when IDLE => n_s <= {k}; when others => null; end case;\n  end process;\n\n");
    let many: String = (0..200).map(process).collect();
    let wrong = "  q : process (clk) begin\n    case state_s is when RUN => null; end case;\n  end process;\n";
    let text = unit("null;\n").replace("end architecture rtl;", &format!("{many}{wrong}{many}end architecture rtl;"));
    let d = crate::lint::vhdl(Path::new("/x/e.vhd"), &text, &mut Default::default());
    let at: Vec<&str> = d.iter().filter(|d| d.msg.contains("no `when`")).map(|d| text.lines().nth(d.line as usize).unwrap().trim()).collect();
    assert_eq!(at, ["case state_s is when RUN => null; end case;"], "{d:?}");
}

fn app_on(statements: &str, row: &str) -> App {
    let mut app = fresh();
    let text = unit(statements);
    app.doc.root = crate::import::import(&text);
    app.file = Some("/x/e.vhd".into());
    app.force_refresh();
    key(&mut app, KeyCode::Esc);
    app.ws.set_live(Path::new("/x/e.vhd"), &text);
    let _ = app.ws.index();
    let i = (0..app.rows.len()).find(|&i| app.compiled.map.get(&app.rows[i].id).is_some_and(|m| app.compiled.lines[m.header as usize].contains(row))).expect("row");
    app.cur = crate::app::Cursor { row: i, ..Default::default() };
    app
}

#[test]
fn the_missing_choices_are_added() {
    // before `others`, from the case and from one of its rows
    for row in ["case state_s", "when RUN"] {
        let mut app = app_on(&case("state_s", &["RUN", "others"]), row);
        let a = app.code_actions();
        let it = a.iter().find(|a| a.label == "add the 2 missing choices").unwrap_or_else(|| panic!("{a:?}"));
        assert_eq!(it.detail, "instead of leaving them to `others`: IDLE, Stop");
        typ(&mut app, " ca");
        key(&mut app, KeyCode::Enter);
        let t = &app.compiled.text;
        assert!(t.contains("when RUN =>\n        n_s <= 1;\n      when IDLE =>\n      when Stop =>\n      when others =>\n"), "{t}");
        // on into the first one
        typ(&mut app, "in_s <= 5;");
        assert!(app.compiled.text.contains("when IDLE =>\n        n_s <= 5;\n"), "{}", app.compiled.text);
    }
    // all of them, in a new `case`
    let mut app = app_on("case state_s is\nend case;\n", "case state_s");
    typ(&mut app, " ca");
    key(&mut app, KeyCode::Enter);
    assert!(app.compiled.text.contains("    case state_s is\n      when IDLE =>\n      when RUN =>\n      when Stop =>\n    end case;\n"), "{}", app.compiled.text);
    // nothing to add
    let app = app_on(&case("state_s", &["IDLE", "RUN", "Stop"]), "case state_s");
    assert!(!app.code_actions().iter().any(|a| a.label.contains("missing") || a.label.contains("`when")), "{:?}", app.code_actions());
}

fn offered(app: &App) -> Vec<String> {
    app.popup.as_ref().map(|p| p.items.iter().map(|(l, _)| l.clone()).collect()).unwrap_or_default()
}

#[test]
fn literals_are_offered() {
    // the value of a signal of that type
    let mut app = app_on("n_s <= 1;\n", "n_s <= 1");
    typ(&mut app, "ostate_s <= ");
    assert_eq!(offered(&app), ["IDLE", "RUN", "Stop"]);
    typ(&mut app, "s");
    assert_eq!(offered(&app)[0], "Stop");
    key(&mut app, KeyCode::Tab);
    typ(&mut app, ";");
    assert!(app.compiled.text.contains("state_s <= Stop;\n"), "{}", app.compiled.text);
    // what one is compared with
    typ(&mut app, "if n_s = 1 and recs_s(2).mode /= ");
    assert_eq!(offered(&app), ["IDLE", "RUN", "Stop"]);
    typ(&mut app, "r");
    assert_eq!(offered(&app)[0], "RUN");
    // (not after `<=`)
    let mut app = app_on("n_s <= 1;\n", "n_s <= 1");
    typ(&mut app, "oif n_s <= ");
    assert_eq!(offered(&app), Vec::<String>::new());
    // a choice: nothing before a letter is typed, so Enter still leaves the
    // case; then those without a `when` first
    let mut app = app_on(&case("state_s", &["Stop"]), "case state_s");
    typ(&mut app, "o");
    assert_eq!(app.field_def(app.cur.row, app.cur.field).map(|f| f.name), Some("choice"), "{}", app.compiled.text);
    assert_eq!(offered(&app), Vec::<String>::new());
    typ(&mut app, "s");
    let p = app.popup.as_ref().map(|p| p.items.clone()).unwrap_or_default();
    assert_eq!(p, [("Stop".to_string(), "has a `when`".to_string())]);
    key(&mut app, KeyCode::Backspace);
    typ(&mut app, "id");
    assert_eq!(offered(&app), ["IDLE"]);
}
