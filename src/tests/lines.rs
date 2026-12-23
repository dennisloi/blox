//! A value or a condition on several lines: read, written, drawn and edited
//! as it is laid out.

use super::*;
use crate::doc::Node;
use crate::expr;

const FRAME: &str = "\
architecture rtl of fmt is

  constant HEAD_C : word_t := x\"AB\" &
                              x\"CD\";

begin

  q_o  <= a_i &
          x\"00\" &
          b_i(3 downto 0) & \"0000\" &
          c_i;                -- the frame
  long <= a_i
          & b_i
          & c_i;
  y_o  <= a_i or
          b_i when sel_i = '1' and
                   en_i = '1' else
          c_i;
  z_o  <= f(a_i +
            1, b_i) & (c_i and
                       d_i);

  main : process (clk_i) is
  begin

    if (a_i /= x\"00\" or
        (a_i = x\"01\" and
         b_i = c_i) or
        c_i = x\"00\") then  -- anything
      report \"got (\" &
             to_string(a_i) &
             \", \" & to_string(b_i) severity warning;
    end if;

  end process main;

end architecture rtl;
";

const TABLES: &str = "\
architecture rtl of fmt is

  type state_t is (
    IDLE,
    BUSY, DONE
  );
  type short_t is (LOW, HIGH);
  constant INIT_C : rec_t := (
    address => (others => '0'),
    ports   => (
      a => '0',
      b => '1'
    ),
    crc     => (others => '0')
  );
  constant TWOS_C : rec_t := (address => x\"00\",
                              crc     => x\"01\");
  constant TABS_C : tab_t := (
    x\"00\", x\"01\", x\"02\",
    x\"03\", x\"04\");

begin

  r_s <= func(a_i,
              -1,
              c_i) and func(
                d_i,
                e_i
              );

  u_x : entity work.x
    port map (
      a => (
        b => '1',
        c => '1'
      ),
      d => func(a,
                b)
    );

end architecture rtl;
";

fn reread(text: &str) -> String {
    crate::compile::compile(&crate::doc::Doc { root: crate::import::import(text), ..Default::default() }).text
}

fn open(text: &str) -> App {
    let mut app = fresh();
    app.doc = crate::doc::Doc { root: crate::import::import(text), ..Default::default() };
    app.force_refresh();
    typ(&mut app, "\x1b");
    app
}

fn small() -> App {
    let mut app = open("architecture rtl of fmt is\nbegin\n  q_o <= a_i &\n         b_i &\n         c_i;\n  z_o <= d_i;\nend architecture rtl;\n");
    app.cur.row = find_row(&app, &|b| b.tpl == "assign");
    app.cur.field = 1;
    app
}

/// The value of the `n`th assignment.
fn value(app: &App, n: usize) -> String {
    let mut rows = (0..app.rows.len()).filter(|&i| app.rows[i].kind == crate::doc::RowKind::Header && matches!(&app.doc.node(&app.rows[i].path).kind, crate::doc::NodeKind::Block(b) if b.tpl == "assign"));
    app.field_text(rows.nth(n).unwrap(), 1).unwrap().to_string()
}

#[test]
fn a_value_keeps_its_lines() {
    let lines = |t: &str| t.lines().map(str::trim_end).filter(|l| !l.trim().is_empty()).map(String::from).collect::<Vec<_>>();
    for text in [FRAME, TABLES] {
        let once = reread(text);
        for (got, want) in lines(&once).iter().zip(lines(text)) {
            assert_eq!(*got, want, "\n{once}");
        }
        assert_eq!(lines(&once).len(), lines(text).len());
        assert_eq!(reread(&once), once);
    }
    // an enumeration on several lines: always between its parentheses
    let text = reread("architecture r of e is\n  type t is (A,\n             B);\nbegin\nend r;\n");
    assert!(text.contains("  type t is (\n    A,\n    B\n  );\n"), "{text}");
    // what is not in a value is joined: names, types
    let text = reread("architecture r of e is\n  signal a,\n    b : std_logic_vector(7\n downto 0);\nbegin\nend r;\n");
    assert!(text.contains("  signal a : std_logic_vector(7 downto 0);\n"), "{text}");
    // a comment among the operands: as it was written
    let text = reread("architecture r of e is\nbegin\n  x <= a & -- first\n       b;\nend r;\n");
    assert!(text.contains("x <= a & -- first\n") && text.contains("b;"), "{text}");
}

#[test]
fn lines_start_under_the_value_or_in_their_parenthesis() {
    let at = |t: &str| expr::lines(t).iter().map(|l| l.indent).collect::<Vec<_>>();
    assert_eq!(at("a &\nb"), [0, 0]);
    assert_eq!(at("(a or\nb) and\nc"), [0, 1, 0]);
    assert_eq!(at("f( a +\nb)"), [0, 3]);
    assert_eq!(at("x and (y or (z and\nw) or\nv)"), [0, 13, 7]);
    assert_eq!(at("(\na or\nb\n)"), [0, 2, 2, 0]);
    // (from the statement's start, not the value's)
    assert_eq!(expr::lines("(\na,\nb\n)").iter().map(|l| l.hang).collect::<Vec<_>>(), [false, true, true, true]);
    assert_eq!(expr::listed("(a => 1, b => (2, 3))").unwrap(), "(\na => 1,\nb => (2, 3)\n)");
    assert_eq!((expr::listed("(others => '0')"), expr::listed("(a, b) & (c, d)"), expr::listed("f(a, b)")), (None, None, None));
    assert_eq!(at("\"(\" &\n'(' &\na"), [0, 0, 0]);
    assert_eq!(at("t'('0') &\nb"), [0, 0]);
    assert_eq!(expr::longest("ab &\n(c or\ndefghi)"), 8);
    assert_eq!(expr::joined("a &\n b\n"), "a & b");
    assert_eq!(expr::joined("(\n  a   => '0',\n  bcd => \"x  y\"\n)"), "(a => '0', bcd => \"x  y\")");
    assert_eq!(expr::spread("a & b & (c or d)").unwrap(), "a &\nb &\n(c or d)");
    assert_eq!(expr::spread("(a or b)").unwrap(), "(a or\nb)");
    assert_eq!(expr::spread("f(a + b)"), None);
}

/// Anything on several lines is read back as it was written.
#[test]
fn random_values_on_several_lines() {
    let mut x = 77u64;
    let mut rnd = |n: usize| {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        (x % n as u64) as usize
    };
    let names = ["a", "b_i", "x\"0F\"", "'1'", "\"(\"", "f(x, y)", "'('", "r.q(3 downto 0)", "c'length"];
    let ops = ["&", "+", "-", "and", "or", "*", "=", "sll"];
    for _ in 0..3000 {
        let mut s = String::new();
        let mut depth = 0;
        for k in 0..2 + rnd(7) {
            if k > 0 {
                let (before, after) = [(" ", " "), ("\n", " "), (" ", "\n")][rnd(3)];
                s += &format!("{before}{}{after}", ops[rnd(ops.len())]);
            }
            if rnd(4) == 0 {
                s.push('(');
                depth += 1;
            }
            s += names[rnd(names.len())];
            if depth > 0 && rnd(3) == 0 {
                s.push(')');
                depth -= 1;
            }
        }
        s += &")".repeat(depth);
        let doc = crate::doc::Doc { root: vec![Node::block("architecture", &["r", "e"], vec![vec![], vec![Node::block("assign", &["q", &s], vec![])]])], ..Default::default() };
        let c = crate::compile::compile(&doc);
        let back = crate::import::import(&c.text);
        let crate::doc::NodeKind::Block(a) = &back[0].kind else { panic!("{s:?}\n{}", c.text) };
        let got = a.bodies[1].iter().find_map(|n| match &n.kind {
            crate::doc::NodeKind::Block(b) if b.tpl == "assign" => Some(b.fields[1].clone()),
            _ => None,
        });
        assert_eq!(got.as_deref(), Some(s.as_str()), "\n{}", c.text);
        // every character is where the map says
        let id = match &doc.root[0].kind {
            crate::doc::NodeKind::Block(b) => b.bodies[1][0].id,
            _ => unreachable!(),
        };
        for (i, ch) in s.chars().enumerate().filter(|(_, ch)| !ch.is_whitespace()) {
            let (line, col) = c.map[&id].place(1, i).unwrap();
            assert_eq!(c.lines[line as usize].chars().nth(col as usize), Some(ch), "{s:?} at {i}\n{}", c.text);
            assert_eq!(c.map[&id].field_at(line, col), Some(1));
        }
    }
}

#[test]
fn drawn_on_as_many_lines() {
    let mut app = open(FRAME);
    app.blocks = false;
    let s = screen(&mut app, 110, 60);
    let col = |what: &str| s.lines().find(|l| l.contains(what)).unwrap_or_else(|| panic!("{what}\n{s}")).chars().collect::<Vec<_>>().windows(what.len()).position(|w| w.iter().collect::<String>() == what).unwrap();
    assert_eq!(col("a_i &"), col("x\"00\" &"), "{s}");
    assert_eq!(col("a_i &"), col("b_i(3 downto 0) & \"0000\" &"));
    assert_eq!(col("(a_i = x\"01\" and") + 1, col("b_i = c_i) or"));
    // the comment and the `;` after the last line
    assert!(s.lines().any(|l| l.contains("c_i ;") && l.contains("the frame")) || s.lines().any(|l| l.contains("c_i;") && l.contains("the frame")), "{s}");
    // the same in block mode
    app.blocks = true;
    let s = screen(&mut app, 110, 60);
    assert!(s.lines().any(|l| l.contains("x\"00\" &")) && s.lines().any(|l| l.contains("severity") && l.contains("to_string(b_i)")), "{s}");
    // too long for the window: its beginning, on one line
    let s = screen(&mut app, 40, 60);
    assert!(s.contains("a_i & x\"00\" …"), "{s}");
}

#[test]
fn j_and_k_go_over_the_lines() {
    let mut app = small();
    // the block layer: over the row
    typ(&mut app, "j");
    assert_eq!(app.field_text(app.cur.row, 0), Some("z_o"));
    typ(&mut app, "k");
    key(&mut app, KeyCode::Enter);
    typ(&mut app, "0wwl");
    let ch = |app: &App| app.field_text(app.cur.row, app.cur.field).unwrap()[app.cur.ch..].chars().next().unwrap();
    app.cur.ch = 1;
    app.cur.field = 1;
    assert_eq!(ch(&app), '_');
    typ(&mut app, "j");
    assert_eq!((app.cur.ch, ch(&app)), (7, '_'));
    typ(&mut app, "j");
    assert_eq!((app.cur.ch, ch(&app)), (13, '_'));
    typ(&mut app, "j");
    assert_eq!((app.field_text(app.cur.row, 0), app.cur.ch), (Some("z_o"), 1));
    // back onto its last line; a count; a longer column is kept
    typ(&mut app, "k");
    assert_eq!(app.cur.ch, 13);
    typ(&mut app, "2k");
    assert_eq!(app.cur.ch, 1);
    typ(&mut app, "4j");
    assert_eq!(app.rows[app.cur.row].kind, crate::doc::RowKind::Footer);
    let mut app = small();
    app.textmode = true;
    app.cur.ch = 4;
    typ(&mut app, "jj");
    assert_eq!(app.cur.ch, 14);
    typ(&mut app, "kk");
    assert_eq!(app.cur.ch, 4);
    // the cursor is where the character is
    typ(&mut app, "jj");
    let s = screen(&mut app, 100, 30);
    let y = s.lines().position(|l| l.contains("c_i")).unwrap();
    assert!(app.click.rows.iter().any(|(ry, ri, spots)| *ry as usize == y && *ri == app.cur.row && spots.iter().any(|s| s.field == 1 && s.ch == 12)), "{s}");
}

#[test]
fn a_click_on_a_line_of_it() {
    use ratatui::crossterm::event::{MouseButton, MouseEvent, MouseEventKind};
    let mut app = small();
    let s = screen(&mut app, 100, 30);
    let y = s.lines().position(|l| l.contains("b_i &")).unwrap();
    let x = s.lines().nth(y).unwrap().chars().collect::<Vec<_>>().windows(3).position(|w| w == ['b', '_', 'i']).unwrap();
    let at = |column: usize| MouseEvent { kind: MouseEventKind::Down(MouseButton::Left), column: column as u16, row: y as u16, modifiers: KeyModifiers::NONE };
    app.on_mouse(at(x + 2));
    assert_eq!((app.cur.field, app.cur.ch), (1, 8));
    // past its end: its last character, not the next line's
    app.on_mouse(at(x + 40));
    assert!((10..=11).contains(&app.cur.ch), "{}", app.cur.ch);
}

#[test]
fn enter_after_an_operator_goes_on() {
    let mut app = small();
    typ(&mut app, "jA & \ne_i");
    key(&mut app, KeyCode::Esc);
    assert_eq!(value(&app, 1), "d_i &\ne_i");
    assert!(app.compiled.text.contains("  z_o <= d_i &\n         e_i;\n"), "{}", app.compiled.text);
    // back onto the line before
    app.cur.ch = 6;
    typ(&mut app, "i");
    app.cur.ch = 6;
    key(&mut app, KeyCode::Backspace);
    key(&mut app, KeyCode::Esc);
    assert_eq!(value(&app, 1), "d_i & e_i");
    // Enter after an operand: a new row, as always
    let n = app.rows.len();
    typ(&mut app, "A\n");
    assert_eq!(app.rows.len(), n + 1);
    key(&mut app, KeyCode::Esc);
    // nothing is left of a line that was not filled
    let mut app = small();
    typ(&mut app, "jA &\n");
    key(&mut app, KeyCode::Esc);
    assert_eq!(value(&app, 1), "d_i &");
}

#[test]
fn operands_with_their_lines() {
    let mut app = small();
    app.textmode = true;
    app.cur.ch = 7;
    // one more: on a line of its own too
    typ(&mut app, "&x_i\x1b");
    assert_eq!(value(&app, 0), "a_i &\nb_i &\nx_i &\nc_i");
    typ(&mut app, "dao");
    assert_eq!(value(&app, 0), "a_i &\nb_i &\nc_i");
    app.cur.ch = 0;
    typ(&mut app, "dao");
    assert_eq!(value(&app, 0), "b_i &\nc_i");
    typ(&mut app, "uu");
    // ␣ca: on one line, and back
    typ(&mut app, " ca");
    assert!(render(&mut app).contains("on one line"));
    typ(&mut app, "on one line\n");
    assert_eq!(value(&app, 0), "a_i & b_i & x_i & c_i");
    typ(&mut app, " caper line\n");
    assert_eq!(value(&app, 0), "a_i &\nb_i &\nx_i &\nc_i");
    // an operator in front of its operand stays there
    assert_eq!(expr::operate("a\n& b", Some(4), "&"), Some(("a\n& b\n& ".into(), 8)));
    assert_eq!(expr::operate("a &\nb", None, "&"), Some(("a &\nb &\n".into(), 8)));
    assert_eq!(expr::operate("a &\nb", Some(4), "*"), Some(("a &\nb * ".into(), 8)));
}

#[test]
fn a_row_taller_than_the_window_follows_the_cursor() {
    let many: Vec<String> = (0..40).map(|i| format!("sig_{i:02}")).collect();
    let mut app = open(&format!("architecture r of e is\nbegin\n  a <= b;\n  q <= {};\n  c <= d;\nend r;\n", many.join(" &\n")));
    app.cur.row = find_row(&app, &|b| b.fields[0] == "q");
    app.cur.field = 1;
    app.textmode = true;
    for (keys, seen) in [("", "sig_00"), ("20j", "sig_20"), ("19j", "sig_39"), ("30k", "sig_09"), ("40j", "d")] {
        typ(&mut app, keys);
        let s = screen(&mut app, 80, 16);
        assert!(s.contains(seen), "{keys}: {seen}\n{s}");
    }
    // the wheel gets past it
    for _ in 0..40 {
        app.on_mouse(ratatui::crossterm::event::MouseEvent { kind: ratatui::crossterm::event::MouseEventKind::ScrollUp, column: 10, row: 5, modifiers: KeyModifiers::NONE });
        screen(&mut app, 80, 16);
    }
    let s = screen(&mut app, 80, 16);
    assert!(s.contains("architecture r of e"), "row {} scroll {}\n{s}", app.cur.row, app.scroll);
}

#[test]
fn a_message_on_a_later_line_is_the_values() {
    let text = "library ieee;\nuse ieee.std_logic_1164.all;\nentity e is\nend entity e;\narchitecture r of e is\n  signal a : std_logic_vector(3 downto 0);\n  signal q : std_logic_vector(7 downto 0);\nbegin\n  q <= a &\n       a &\n       a;\nend architecture r;\n";
    let doc = crate::doc::Doc { root: crate::import::import(text), ..Default::default() };
    let c = crate::compile::compile(&doc);
    let mut ws = crate::workspace::Workspace::default();
    ws.set_live(Path::new("/e.vhd"), text);
    let d = crate::widths::check(&doc, &c, ws.index());
    assert_eq!(d.len(), 1);
    assert!((d[0].line, d[0].end_line - d[0].line) == (d[0].line, 2), "{}..{}", d[0].line, d[0].end_line);
    // one that starts on its second line belongs to the field too
    let on = (d[0].line + 1, 7);
    assert_eq!(c.map.values().find_map(|m| m.field_at(on.0, on.1)), Some(1));
}

#[test]
fn tables_and_records_on_their_lines() {
    let mut app = open(TABLES);
    for blocks in [false, true] {
        app.blocks = blocks;
        let s = screen(&mut app, 100, 70);
        // under each other as in the file: `)` under the row's start
        let col = |what: &str| s.lines().find(|l| l.contains(what)).unwrap_or_else(|| panic!("{what}\n{s}")).split(what).next().unwrap().chars().count();
        assert_eq!(col("IDLE,"), col("BUSY, DONE"), "{s}");
        let at = |what: &str, k: usize| s.lines().skip_while(|l| !l.contains(what)).nth(k).unwrap().trim_end_matches(['│', ' ']).chars().count();
        assert_eq!(at("BUSY, DONE", 1), col(if blocks { "type  state_t" } else { "type state_t" }) + if blocks { 1 } else { 2 }, "{s}");
        assert_eq!(col("ports "), col("address => ("));
        assert_eq!(col("a => '0'"), col("address => (") + 2);
    }
    // Enter in a list
    let mut app = small();
    typ(&mut app, "jc(");
    key(&mut app, KeyCode::Enter);
    typ(&mut app, "a => '1',");
    key(&mut app, KeyCode::Enter);
    typ(&mut app, "b => '0'");
    // (its parenthesis is still open: not the next row)
    key(&mut app, KeyCode::Enter);
    typ(&mut app, ")");
    key(&mut app, KeyCode::Esc);
    assert!(app.compiled.text.contains("  z_o <= (\n    a => '1',\n    b => '0'\n  );\n"), "{}", app.compiled.text);
    typ(&mut app, " ca");
    typ(&mut app, "on one line\n");
    assert!(app.compiled.text.contains("  z_o <= ( a => '1', b => '0' );\n") || app.compiled.text.contains("  z_o <= (a => '1', b => '0');\n"), "{}", app.compiled.text);
    typ(&mut app, " ca");
    typ(&mut app, "one element per line\n");
    assert!(app.compiled.text.contains("  z_o <= (\n    a => '1',\n    b => '0'\n  );\n"), "{}", app.compiled.text);
}

/// A table longer than what is shown of it: a grid under the row, `␣ce`
/// edits it, and it keeps its lines.
#[test]
fn a_long_table_keeps_its_lines() {
    let line = |k: usize| (0..4).map(|i| format!("x\"{:02X}\"", 4 * k + i)).collect::<Vec<_>>().join(", ");
    let table = (0..32).map(|k| format!("    {}", line(k))).collect::<Vec<_>>().join(",\n");
    let text = format!("architecture r of e is\n  constant ROM : rom_t := (\n{table}\n  );\nbegin\nend architecture r;\n");
    let mut app = open(&text);
    assert!(app.compiled.text.contains(&table), "{}", app.compiled.text);
    app.cur.row = find_row(&app, &|b| b.tpl == "constant");
    let s = screen(&mut app, 100, 60);
    assert!(s.contains("( 128 elements ↓ )") && s.contains("┆ x\"00\""), "{s}");
    app.cur.field = 2;
    typ(&mut app, " ce");
    let i = (0..app.rows.len()).find(|&i| app.field_text(i, 0).is_some_and(|t| t.contains("x\"05\""))).unwrap();
    app.cur.row = i;
    typ(&mut app, "dd");
    cmd(&mut app, "wq");
    assert!(app.compiled.text.contains("  constant ROM : rom_t := (\n    x\"00\", x\"01\", x\"02\", x\"03\",\n    x\"04\", x\"06\", x\"07\", x\"08\",\n"), "{}", app.compiled.text);
    assert!(app.compiled.text.contains("x\"7D\", x\"7E\", x\"7F\"\n  );\n"), "{}", app.compiled.text);
}

#[test]
fn a_target_stays_on_one_line() {
    let offered = |field: usize| {
        let mut app = open("architecture r of e is\nbegin\n  (a, b, c) <= (x, y, z);\nend r;\n");
        let row = app.rows.iter().position(|r| app.doc.node(&r.path).tpl().is_some_and(|t| t.id == "assign")).unwrap();
        app.cur = crate::app::Cursor { row, field, ch: 0 };
        typ(&mut app, " ca");
        app.picker.as_ref().is_some_and(|p| p.items.iter().any(|i| i.label == "one element per line"))
    };
    assert!(!offered(0));
    assert!(offered(1));
}

#[test]
fn a_line_break_after_all() {
    let s = "architecture r of e is\nbegin\n  p : process is\n  begin\n    text_v := name_v.all &\n              value_v.all;\n    wait;\n  end process p;\nend architecture r;\n";
    let doc = crate::doc::Doc { root: crate::import::import(s), ..Default::default() };
    assert!(crate::compile::compile(&doc).text.contains("name_v.all &\n"), "{}", crate::compile::compile(&doc).text);
}
