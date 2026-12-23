//! Normal mode, visual modes, undo, search and replace, renames, plain text.

use super::*;

#[test]
fn undo_restores() {
    let mut app = fresh();
    typ(&mut app, "signal");
    typ(&mut app, "\x1b");
    let before = app.compiled.text.clone();
    typ(&mut app, "dd");
    assert_ne!(before, app.compiled.text);
    typ(&mut app, "u");
    assert_eq!(before, app.compiled.text);
}

#[test]
fn gotos_and_search() {
    let mut app = App::new(None); // demo document
    typ(&mut app, " gp");
    let r = app.row().unwrap().clone();
    assert_eq!(app.field_text(app.cur.row, 0), Some("clk"), "{:?}", r);
    typ(&mut app, " gs");
    assert_eq!(app.field_text(app.cur.row, 0), Some("cnt"));
    typ(&mut app, " gg");
    assert_eq!(app.field_text(app.cur.row, 0), Some("WIDTH"));
    typ(&mut app, "gg/rst\n");
    assert_eq!(app.field_text(app.cur.row, 0), Some("rst"));
    typ(&mut app, "n");
    assert!(app.field_text(app.cur.row, 0).unwrap().contains("rst"), "second match is the if condition");
    assert!(app.highlight_pattern().is_some());
    typ(&mut app, "\x1b");
    assert!(app.highlight_pattern().is_none());
}

#[test]
fn visual_yank_delete_paste_lines() {
    let mut app = App::new(None);
    // select the 4 port rows, yank, paste after the last one
    typ(&mut app, " gp");
    let start = app.cur.row;
    typ(&mut app, "Vjjjy");
    assert_eq!(app.register_len(), 4);
    assert_eq!(app.cur.row, start);
    typ(&mut app, "3jp");
    let ports = app.compiled.text.matches(": in    std_logic").count();
    assert_eq!(ports, 6, "{}", app.compiled.text);
    // 2dd removes two rows
    typ(&mut app, "2dd");
    assert_eq!(app.compiled.text.matches(": in    std_logic").count(), 4);
    typ(&mut app, "uu");
    assert_eq!(app.compiled.text.matches(": in    std_logic").count(), 3);
}

#[test]
fn multi_row_edit() {
    let mut app = fresh();
    typ(&mut app, "\x1b:module m\n");
    typ(&mut app, "a : out std_logic;\nb : out std_logic;\nc : out std_logic);\x1b");
    let ghost = app.rows.iter().position(|r| r.kind == crate::doc::RowKind::Ghost(1)).unwrap();
    app.cur.row = ghost;
    typ(&mut app, "ia <= x;\nb <= x;\nc <= x;\x1b");
    let first = app.rows.iter().position(|r| app.field_text_at(r, 0) == Some("a") && app.doc.node(&r.path).tpl().map(|t| t.id == "assign").unwrap_or(false)).unwrap();
    app.cur.row = first;
    app.cur.field = 1;
    // V jj s: change the value of all three
    typ(&mut app, "Vjjs'0'\x1b");
    assert!(app.compiled.text.contains("  a <= '0';\n  b <= '0';\n  c <= '0';"), "{}", app.compiled.text);
    // V jj A: append to all three
    app.cur.row = first;
    app.cur.field = 1;
    typ(&mut app, "VjjA and en\x1b");
    assert!(app.compiled.text.contains("  a <= '0' and en;\n  b <= '0' and en;\n  c <= '0' and en;"), "{}", app.compiled.text);
    // one undo restores all rows
    typ(&mut app, "u");
    assert!(app.compiled.text.contains("  a <= '0';\n  b <= '0';\n  c <= '0';"), "{}", app.compiled.text);
}

/// The demo, cursor on the `count <= std_logic_vector(cnt)` value field.
fn on_count_value() -> App {
    let mut app = App::new(None);
    let r = app.rows.iter().position(|r| app.field_text_at(r, 1) == Some("std_logic_vector(cnt)")).unwrap();
    app.cur.row = r;
    app.cur.field = 0;
    app.cur.ch = 0;
    // the text layer (Enter from the block layer)
    typ(&mut app, "\n");
    assert!(app.textmode);
    app
}

#[test]
fn vim_motions_inside_fields() {
    let mut app = on_count_value();
    // l crosses into the next field; w moves by words
    typ(&mut app, "lllll");
    assert_eq!((app.cur.field, app.cur.ch), (1, 0), "after `count` the value field starts");
    typ(&mut app, "w");
    assert_eq!(app.cur.ch, 16, "`(`");
    typ(&mut app, "w");
    assert_eq!(app.cur.ch, 17, "`cnt`");
    typ(&mut app, "e");
    assert_eq!(app.cur.ch, 19);
    typ(&mut app, "b");
    assert_eq!(app.cur.ch, 17);
    typ(&mut app, "0");
    assert_eq!((app.cur.field, app.cur.ch), (0, 0));
    typ(&mut app, "$");
    assert_eq!((app.cur.field, app.cur.ch), (1, 20));
    typ(&mut app, "F(");
    assert_eq!(app.cur.ch, 16);
}

#[test]
fn vim_operators_inside_fields() {
    let mut app = on_count_value();
    app.cur.field = 1;
    // ci( : change inside the parentheses, in the middle of the field
    typ(&mut app, "f(lci(unsigned(cnt) + 1\x1b");
    assert_eq!(app.field_text(app.cur.row, 1), Some("std_logic_vector(unsigned(cnt) + 1)"));
    // i in the middle: insert before the cursor char
    typ(&mut app, "F+i- 1 \x1b");
    assert_eq!(app.field_text(app.cur.row, 1), Some("std_logic_vector(unsigned(cnt) - 1 + 1)"));
    // dw / x / r / ~ / u
    typ(&mut app, "u");
    assert_eq!(app.field_text(app.cur.row, 1), Some("std_logic_vector(unsigned(cnt) + 1)"));
    app.cur.field = 1;
    app.cur.ch = 0;
    typ(&mut app, "fudw");
    assert_eq!(app.field_text(app.cur.row, 1), Some("std_logic_vector((cnt) + 1)"));
    typ(&mut app, "x");
    assert_eq!(app.field_text(app.cur.row, 1), Some("std_logic_vector(cnt) + 1)"));
    typ(&mut app, "f1r2");
    assert_eq!(app.field_text(app.cur.row, 1), Some("std_logic_vector(cnt) + 2)"));
    app.cur.ch = 0;
    typ(&mut app, "~");
    assert_eq!(app.field_text(app.cur.row, 1), Some("Std_logic_vector(cnt) + 2)"));
    // D, then yank a word and paste it 3 times
    typ(&mut app, "uuuu");
    assert_eq!(app.field_text(app.cur.row, 1), Some("std_logic_vector(unsigned(cnt) + 1)"));
    app.cur.ch = 0;
    typ(&mut app, "f+D");
    assert_eq!(app.field_text(app.cur.row, 1), Some("std_logic_vector(unsigned(cnt) "));
    app.cur.ch = 0;
    typ(&mut app, "f(f(lyiw$3p");
    assert_eq!(app.field_text(app.cur.row, 1), Some("std_logic_vector(unsigned(cnt) cntcntcnt"));
}

#[test]
fn charwise_visual() {
    let mut app = on_count_value();
    app.cur.field = 1;
    typ(&mut app, "f(lvll");
    assert_eq!(app.mode, Mode::VisualChar);
    assert_eq!(app.vchar_range().map(|(_, _, a, b)| (a, b)), Some((17, 20)));
    typ(&mut app, "U");
    assert_eq!(app.field_text(app.cur.row, 1), Some("std_logic_vector(CNT)"));
    typ(&mut app, "vllyF(P");
    assert_eq!(app.field_text(app.cur.row, 1), Some("std_logic_vectorCNT(CNT)"));
}

#[test]
fn counted_paste_of_rows() {
    let mut app = on_count_value();
    typ(&mut app, "yy5p");
    assert_eq!(app.compiled.text.matches("count <= std_logic_vector(cnt);").count(), 6, "{}", app.compiled.text);
}

#[test]
fn comment_shortcuts() {
    let mut app = on_count_value();
    // gcA: comment at the end of the row
    typ(&mut app, "gcAdrive the output\x1b");
    assert!(app.compiled.text.contains("  count <= std_logic_vector(cnt);  -- drive the output"), "{}", app.compiled.text);
    // gcO: a comment row above
    typ(&mut app, "gcONOTE: registered\x1b");
    assert!(app.compiled.text.contains("  -- NOTE: registered\n  count <= std_logic_vector(cnt);  -- drive the output"), "{}", app.compiled.text);
    // gcc on the process: commented out, gcc again: back
    let before = app.compiled.text.clone();
    let p = app.rows.iter().position(|r| app.doc.node(&r.path).tpl().map(|t| t.id == "process").unwrap_or(false)).unwrap();
    app.cur.row = p;
    typ(&mut app, "gcc");
    assert!(app.compiled.text.contains("  -- p_count : process (clk) is\n  -- begin\n  --   if (rising_edge(clk)) then") || app.compiled.text.contains("  -- p_count : process (clk) is\n  -- begin\n  -- if (rising_edge(clk)) then"), "{}", app.compiled.text);
    let n = app.compiled.text.lines().filter(|l| l.trim_start().starts_with("-- ")).count();
    assert!(n >= 10);
    // select the comment rows and gc them back in
    let first = app.cur.row;
    let last = app.rows.iter().rposition(|r| app.field_text_at(r, 0).map(|t| t.starts_with("end process")).unwrap_or(false)).unwrap();
    app.cur.row = first;
    typ(&mut app, "V");
    app.cur.row = last;
    typ(&mut app, "gc");
    assert_eq!(app.compiled.text, before);
}

#[test]
fn two_layer_normal_mode() {
    let mut app = App::new(None);
    typ(&mut app, " gp");
    let r = app.cur.row;
    // block layer: l moves by field, x clears a field
    typ(&mut app, "ll");
    assert_eq!(app.cur.field, 2);
    // Enter: into the field, vim motions; Esc: back to the block layer
    typ(&mut app, "\n");
    assert!(app.textmode);
    typ(&mut app, "lll");
    assert_eq!((app.cur.field, app.cur.ch), (2, 3));
    typ(&mut app, "x");
    assert_eq!(app.field_text(r, 2), Some("stdlogic"));
    // insert from the text layer comes back to it
    typ(&mut app, "i_\x1b");
    assert!(app.textmode);
    assert_eq!(app.field_text(r, 2), Some("std_logic"));
    typ(&mut app, "\x1b");
    assert!(!app.textmode);
    typ(&mut app, "h");
    assert_eq!(app.cur.field, 1, "block layer again: h moves by field");
}

#[test]
fn undo_everything() {
    let mut app = App::new(None);
    let mut history = vec![app.compiled.text.clone()];
    let mut names = vec!["start"];
    let steps: &[(&str, &str)] = &[
        ("o in decls", " gsosignal tmp : std_logic\x1b"),
        ("x clear field", " gp\x1bllx"),
        ("s change field", "sstd_ulogic\x1b"),
        ("cc change row", "ccq\x1b"),
        ("dd", "dd"),
        ("p", "p"),
        ("3p", "3p"),
        ("Alt-j", "\x1bj"),
        ("text x", "\nx\x1b"),
        ("text dw", "\ndw\x1b"),
        ("text ci(", " gb\n$F(lci(a\x1b\x1b"),
        ("leader port", " apz : out bit\x1b"),
        ("leader section", " gb aSSEC\x1b"),
        ("gcA", " gbgcAhello\x1b"),
        ("gcc", "gcc"),
        ("^a cycle", " gp\x1bll\x01"),
        ("module", ":module m2\n\x1b"),
        ("V multi", " gpVjs\x1b"),
        ("paste text", " gp\nyiw$p\x1b"),
    ];
    for (name, keys) in steps {
        for c in keys.chars() {
            match c {
                '\x01' => app.on_key(KeyEvent::new(KeyCode::Char('a'), KeyModifiers::CONTROL)),
                c => typ(&mut app, &c.to_string()),
            }
        }
        // Alt-j is typed as Esc j above; do the real one
        if *name == "Alt-j" {
            app.on_key(KeyEvent::new(KeyCode::Char('j'), KeyModifiers::ALT));
        }
        typ(&mut app, "\x1b\x1b");
        let now = app.compiled.text.clone();
        if now != *history.last().unwrap() {
            history.push(now);
            names.push(name);
        } else {
            eprintln!("step {name:?} changed nothing");
        }
    }
    // undo walks back through every state
    for (k, want) in history.iter().rev().skip(1).enumerate() {
        typ(&mut app, "u");
        let undone = names[names.len() - 1 - k];
        if &app.compiled.text != want {
            let diff: Vec<_> = want.lines().zip(app.compiled.text.lines()).filter(|(a, b)| a != b).take(3).collect();
            panic!("undo #{} (of {undone:?}) did not restore the state: {diff:?}", k + 1);
        }
    }
}

#[test]
fn visual_block_inserts_in_the_middle() {
    let mut app = fresh();
    typ(&mut app, "\x1b:module m\n");
    typ(&mut app, "a : out std_logic;\nb : out std_logic;\nc : out std_logic);\x1b");
    let ghost = app.rows.iter().position(|r| r.kind == crate::doc::RowKind::Ghost(1)).unwrap();
    app.cur.row = ghost;
    typ(&mut app, "ia <= x_reg;\nb <= y_reg;\nc <= z_reg;\x1b");
    let first = app.rows.iter().position(|r| app.field_text_at(r, 0) == Some("a") && app.doc.node(&r.path).tpl().map(|t| t.id == "assign").unwrap_or(false)).unwrap();
    app.cur.row = first;
    app.cur.field = 1;
    // into the text, on the `_` of `x_reg`; Ctrl-v jj I: insert before that column on all rows
    typ(&mut app, "\nf_");
    app.on_key(KeyEvent::new(KeyCode::Char('v'), KeyModifiers::CONTROL));
    assert!(app.block.is_some());
    typ(&mut app, "jjI_q\x1b");
    assert!(app.compiled.text.contains("  a <= x_q_reg;\n  b <= y_q_reg;\n  c <= z_q_reg;"), "{}", app.compiled.text);
    // A after the column, c replaces it, d deletes it
    app.cur.row = first;
    typ(&mut app, "0f_");
    app.on_key(KeyEvent::new(KeyCode::Char('v'), KeyModifiers::CONTROL));
    typ(&mut app, "ljjd");
    assert!(app.compiled.text.contains("  a <= x_reg;\n  b <= y_reg;\n  c <= z_reg;"), "{}", app.compiled.text);
    app.cur.row = first;
    app.cur.field = 1;
    app.cur.ch = 0;
    app.on_key(KeyEvent::new(KeyCode::Char('v'), KeyModifiers::CONTROL));
    typ(&mut app, "jjcs\x1b");
    assert!(app.compiled.text.contains("  a <= s_reg;\n  b <= s_reg;\n  c <= s_reg;"), "{}", app.compiled.text);
    // one undo per command
    typ(&mut app, "u");
    assert!(app.compiled.text.contains("  a <= x_reg;\n  b <= y_reg;"), "{}", app.compiled.text);
    // r<char>: the column becomes that character on every row (one undo)
    app.cur.row = first;
    app.cur.field = 1;
    app.cur.ch = 0;
    app.on_key(KeyEvent::new(KeyCode::Char('v'), KeyModifiers::CONTROL));
    typ(&mut app, "ljjrw");
    assert!(app.block.is_none());
    assert!(app.compiled.text.contains("  a <= wwreg;\n  b <= wwreg;\n  c <= wwreg;"), "{}", app.compiled.text);
    typ(&mut app, "u");
    assert!(app.compiled.text.contains("  a <= x_reg;\n  b <= y_reg;"), "{}", app.compiled.text);
}

#[test]
fn leader_cc_toggles_comments() {
    let mut app = App::new(None);
    app.blocks = true;
    app.force_refresh();
    let r = app.rows.iter().position(|r| app.field_text_at(r, 1) == Some("std_logic_vector(cnt)")).unwrap();
    app.cur.row = r;
    let before = app.compiled.text.clone();
    typ(&mut app, " cc");
    assert!(app.compiled.text.contains("  -- count <= std_logic_vector(cnt);"), "{}", app.compiled.text);
    typ(&mut app, " cc");
    assert_eq!(app.compiled.text, before);
    // on a line selection: every row
    let comments = |app: &App| app.compiled.text.lines().filter(|l| l.trim_start().starts_with("--")).count();
    let n = comments(&app);
    // up over a blank line and the process (the row below is the architecture's end)
    typ(&mut app, "Vkk cc");
    assert!(app.compiled.text.contains("  -- count <= std_logic_vector(cnt);"), "{}", app.compiled.text);
    assert!(app.compiled.text.contains("  -- end process p_count;"), "{}", app.compiled.text);
    assert!(comments(&app) >= n + 2, "both rows: {}", app.compiled.text);
    assert_eq!(app.mode, crate::app::Mode::Normal);
    // and back in: the cursor is on the first comment row
    let last = app.rows.iter().rposition(|r| app.field_text_at(r, 0).map(|t| t.contains("count <=")).unwrap_or(false)).unwrap();
    typ(&mut app, "V");
    app.cur.row = last;
    typ(&mut app, " cc");
    assert_eq!(app.compiled.text, before);
}

#[test]
fn the_command_line_has_a_cursor_and_a_history() {
    let mut app = fresh();
    typ(&mut app, "\x1b:echo one tw");
    key(&mut app, KeyCode::Left);
    key(&mut app, KeyCode::Left);
    typ(&mut app, "X");
    assert_eq!(app.cmdline, "echo one Xtw");
    assert_eq!(app.cmdline.before(), "echo one X");
    app.on_key(KeyEvent::new(KeyCode::Char('w'), KeyModifiers::CONTROL));
    assert_eq!(app.cmdline, "echo one tw", "Ctrl-W: the word before the cursor");
    key(&mut app, KeyCode::Home);
    key(&mut app, KeyCode::Delete);
    assert_eq!(app.cmdline, "cho one tw");
    app.on_paste("e");
    assert_eq!(app.cmdline, "echo one tw", "pasted at the cursor");
    key(&mut app, KeyCode::End);
    key(&mut app, KeyCode::Backspace);
    assert_eq!(app.cmdline, "echo one t");
    key(&mut app, KeyCode::Esc);
    // ↑: the commands run before
    typ(&mut app, ":version\n");
    typ(&mut app, ":");
    key(&mut app, KeyCode::Up);
    assert_eq!(app.cmdline, "version");
    key(&mut app, KeyCode::Down);
    assert_eq!(app.cmdline, "");
    key(&mut app, KeyCode::Esc);
}

#[test]
fn labelled_loops() {
    let src = "architecture a of e is\nbegin\n  process (clk) is\n  begin\n    loop_sample_buffer: for i in 0 to packet_length-1 loop\n      data_samples_v(i)(sample_cnt_v) := data_i(i);\n    end loop;\n    w: while x < 3 loop\n      x := x + 1;\n    end loop w;\n  end process;\nend architecture a;\n";
    let nodes = crate::import::import(src);
    let (_, raws) = crate::import::stats(&nodes);
    assert_eq!(raws, 0);
    let out = crate::compile::compile(&crate::doc::Doc { root: nodes, ..Default::default() }).text;
    assert!(out.contains("loop_sample_buffer : for i in 0 to packet_length-1 loop\n      data_samples_v(i)(sample_cnt_v) := data_i(i);\n    end loop loop_sample_buffer;"), "{out}");
    assert!(out.contains("w : while x < 3 loop"), "{out}");
    // typed
    let mut app = App::new(Some("/nonexistent/blox_loop".into()));
    app.file = None;
    typ(&mut app, "iarchitecture a of e is\nbegin\nprocess (clk)\nbegin\nlsb: for i in 0 to n-1 loop\nv(i) := d(i);\n\x1b");
    assert!(app.compiled.text.contains("lsb : for i in 0 to n-1 loop\n      v(i) := d(i);\n    end loop lsb;"), "{}", app.compiled.text);
}

#[test]
fn blank_before_a_banner_stays_where_it_was() {
    let src = "architecture a of e is\nbegin\n  x <= y;\n\n  -----------\n  -- T --\n  -----------\n  z <= w;\nend architecture a;\n";
    let nodes = crate::import::import(src);
    let doc = crate::doc::Doc { root: nodes, ..Default::default() };
    let rows = crate::doc::flatten(&doc);
    // x <= y, the blank row, the banner
    let kinds: Vec<String> = rows.iter().map(|r| match &doc.node(&r.path).kind {
        crate::doc::NodeKind::Raw(s) => format!("raw:{s}"),
        crate::doc::NodeKind::Block(b) => b.tpl.clone(),
    }).collect();
    let i = kinds.iter().position(|k| k == "section").unwrap();
    assert_eq!(kinds[i - 1], "raw:", "{kinds:?}");
    assert_eq!(crate::compile::compile(&doc).text.matches("\n\n").count(), 1);
}

#[test]
fn renaming_an_entity_renames_its_architecture() {
    let mut app = App::new(Some(units_file("rename").display().to_string()));
    let row = app.rows.iter().position(|r| r.kind == crate::doc::RowKind::Header && matches!(&app.doc.node(&r.path).kind, crate::doc::NodeKind::Block(b) if b.tpl == "entity" && b.fields[0] == "foo")).unwrap();
    app.cur.row = row;
    app.cur.field = 0;
    // the name typed again from nothing: empty for a moment
    key(&mut app, KeyCode::Char('s'));
    typ(&mut app, "bar_top");
    key(&mut app, KeyCode::Esc);
    let t = &app.compiled.text;
    assert!(t.contains("entity bar_top is") && t.contains("end entity bar_top;") && t.contains("architecture rtl of bar_top is"), "{t}");
    // the other entity's architecture stays
    assert!(t.contains("architecture sim of other is"), "{t}");
    // a second rename, letter by letter at the end
    app.cur.row = row;
    app.cur.field = 0;
    key(&mut app, KeyCode::Char('A'));
    typ(&mut app, "_2");
    key(&mut app, KeyCode::Esc);
    assert!(app.compiled.text.contains("architecture rtl of bar_top_2 is"), "{}", app.compiled.text);
}

#[test]
fn shift_jk_moves_rows_and_selections() {
    let mut app = App::new(Some(units_file("jk").display().to_string()));
    let order = |app: &App| app.doc.root.iter().filter_map(|n| match &n.kind { crate::doc::NodeKind::Block(b) if b.tpl == "entity" || b.tpl == "architecture" => Some(format!("{}:{}", b.tpl, b.fields[0])), _ => None }).collect::<Vec<_>>();
    assert_eq!(order(&app), vec!["entity:foo", "architecture:rtl", "entity:other", "architecture:sim"]);
    // K on `architecture rtl`: one place up (over the blank row), K again: before the entity
    let row_of = |app: &App, tpl: &str, name: &str| app.rows.iter().position(|r| r.kind == crate::doc::RowKind::Header && matches!(&app.doc.node(&r.path).kind, crate::doc::NodeKind::Block(b) if b.tpl == tpl && b.fields[0] == name)).unwrap();
    app.cur.row = row_of(&app, "architecture", "rtl");
    key(&mut app, KeyCode::Char('K'));
    key(&mut app, KeyCode::Char('K'));
    assert_eq!(order(&app), vec!["architecture:rtl", "entity:foo", "entity:other", "architecture:sim"]);
    assert_eq!(app.cur.row, row_of(&app, "architecture", "rtl"), "the cursor goes with it");
    // u: the last move undone (back over the entity)
    key(&mut app, KeyCode::Char('u'));
    assert_eq!(order(&app), vec!["entity:foo", "architecture:rtl", "entity:other", "architecture:sim"]);
    // a line selection over entity foo .. its architecture: J moves both down
    let mut app = App::new(Some(units_file("jk2").display().to_string()));
    app.cur.row = row_of(&app, "entity", "foo");
    key(&mut app, KeyCode::Char('V'));
    let end = row_of(&app, "architecture", "rtl");
    while app.cur.row < end + 3 {
        key(&mut app, KeyCode::Char('j'));
    }
    for _ in 0..8 {
        key(&mut app, KeyCode::Char('J'));
    }
    assert_eq!(order(&app), vec!["entity:other", "architecture:sim", "entity:foo", "architecture:rtl"]);
    // still selected: K brings them back up together
    assert!(app.visual_range().is_some());
    for _ in 0..8 {
        key(&mut app, KeyCode::Char('K'));
    }
    assert_eq!(order(&app), vec!["entity:foo", "architecture:rtl", "entity:other", "architecture:sim"]);
}

#[test]
fn list_values_split_and_edit_one_per_line() {
    use crate::app::listedit::split_list;
    // nested parentheses, strings, characters, an attribute tick stay whole
    let (pre, e, post) = split_list("rom => ( 0 => f(a, b), 1 => \"x,y\", 2 => ',', 3 => s'length, 4 => '1' ),").unwrap();
    assert_eq!((pre.as_str(), post.as_str()), ("rom => ", ","));
    assert_eq!(e, vec!["0 => f(a, b)", "1 => \"x,y\"", "2 => ','", "3 => s'length", "4 => '1'"]);
    assert!(split_list("(a, b, c)").is_none(), "short lists are not lists here");
    assert!(split_list("f(a, b, c, d) + some long text after the call that is most of it").is_none());
    // a ROM in a generic map, edited one element per line
    let dir = temp().join(format!("blox-listedit-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let rom: Vec<String> = (0..128).rev().map(|k| format!("{k} => x\"{:02X}\"", (k * 37) % 256)).collect();
    let src = format!("library ieee;\nuse ieee.std_logic_1164.all;\n\nentity t is\n  port (clk : in std_logic);\nend entity t;\n\narchitecture rtl of t is\nbegin\n  u_rom : entity work.rom\n    generic map (\n      rom_content => ( {} )\n    )\n    port map (clk => clk);\nend architecture rtl;\n", rom.join(", "));
    let f = dir.join("t.vhd");
    std::fs::write(&f, &src).unwrap();
    let mut app = App::new(Some(f.display().to_string()));
    // on screen: a summary on the row and the grid under it
    let s = screen(&mut app, 140, 60);
    assert!(s.contains("( 128 elements ↓ )") && s.contains("127 => x\"5B\"") && s.contains("0 => x\"00\""), "{s}");
    let row = app.rows.iter().position(|r| matches!(&app.doc.node(&r.path).kind, crate::doc::NodeKind::Block(b) if b.fields.iter().any(|x| x.contains("127 => x")))).unwrap();
    app.cur.row = row;
    app.cur.field = (0..app.nfields(row)).find(|&i| app.field_text(row, i).map(|t| t.len() > 500).unwrap_or(false)).unwrap();
    typ(&mut app, " ce");
    assert!(app.file.as_ref().unwrap().ends_with("rom_content.txt"), "{:?}", app.file);
    let lines: Vec<&str> = app.compiled.text.lines().collect();
    assert_eq!(lines.len(), 129, "a comment and one line per element");
    assert_eq!(lines[1], "127 => x\"5B\"");
    // change 126, delete 125, add one at the end
    let mut text: Vec<String> = app.compiled.text.lines().map(String::from).collect();
    text[2] = "126 => x\"00\"".into();
    text.remove(3);
    text.push("999 => x\"FF\"".into());
    std::fs::write(app.file.clone().unwrap(), text.join("\n") + "\n").unwrap();
    let lf = app.file.clone().unwrap();
    app.reload_open_file(&lf);
    cmd(&mut app, "wq");
    assert!(app.file.as_ref().unwrap().ends_with("t.vhd"), "back to the code: {:?}", app.file);
    let out = app.compiled.text.clone();
    assert!(out.contains("rom_content => ( 127 => x\"5B\", 126 => x\"00\", 124 => x\""), "{}", out.lines().find(|l| l.contains("rom_content")).unwrap_or(""));
    assert!(out.contains("0 => x\"00\", 999 => x\"FF\" )") && !out.contains("125 => x"), "{}", out.lines().find(|l| l.contains("rom_content")).unwrap_or(""));
    // one u undoes it
    key(&mut app, KeyCode::Char('u'));
    assert!(app.compiled.text.contains(&rom.join(", ")));
}

#[test]
fn esc_saves_and_closes_the_list_editor() {
    let dir = temp().join(format!("blox-listesc-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let rom: Vec<String> = (0..64).rev().map(|k| format!("{k} => x\"{:02X}\"", k)).collect();
    let src = format!("library ieee;\nuse ieee.std_logic_1164.all;\n\nentity t is\n  port (clk : in std_logic);\nend entity t;\n\narchitecture rtl of t is\nbegin\n  u_rom : entity work.rom\n    generic map (\n      rom_content => ( {} )\n    )\n    port map (clk => clk);\nend architecture rtl;\n", rom.join(", "));
    let f = dir.join("t.vhd");
    std::fs::write(&f, &src).unwrap();
    let mut app = App::new(Some(f.display().to_string()));
    let row = app.rows.iter().position(|r| matches!(&app.doc.node(&r.path).kind, crate::doc::NodeKind::Block(b) if b.fields.iter().any(|x| x.contains("63 => x")))).unwrap();
    app.cur.row = row;
    app.cur.field = 1;
    typ(&mut app, " ce");
    assert!(app.file.as_ref().unwrap().ends_with("rom_content.txt"));
    // delete the first element (line 2), then Esc: back to the code, put back
    app.cur.row = 1;
    typ(&mut app, "dd");
    key(&mut app, KeyCode::Esc);
    assert!(app.file.as_ref().unwrap().ends_with("t.vhd"), "{:?}", app.file);
    assert!(app.compiled.text.contains("rom_content => ( 62 => x\"3E\""), "{}", app.compiled.text.lines().find(|l| l.contains("rom_content")).unwrap_or(""));
}

#[test]
fn c_changes_the_field_r_a_one_character_one() {
    let root = fixture("cr");
    let mut app = App::new(Some(root.join("src/top.vhd").display().to_string()));
    let row_of = |app: &App, formal: &str| app.rows.iter().position(|r| matches!(&app.doc.node(&r.path).kind, crate::doc::NodeKind::Block(b) if b.tpl == "assoc" && b.fields[0] == formal)).unwrap();
    // c: the whole field, whatever the cursor's place in it
    let r = row_of(&app, "tick_o");
    app.cur.row = r;
    app.cur.field = 1;
    app.cur.ch = 2;
    typ(&mut app, "cbusy\x1b");
    assert_eq!(app.field_text(r, 1), Some("busy"));
    // r: a one-character field takes the next key; a longer one is left alone
    app.cur.field = 1;
    typ(&mut app, "r");
    assert!(app.pending.is_empty(), "the next key is a key again");
    assert_eq!(app.field_text(r, 1), Some("busy"));
    assert!(app.msg.as_ref().unwrap().0.contains("one-character"), "{:?}", app.msg);
    typ(&mut app, "c0\x1b");
    app.cur.field = 1;
    typ(&mut app, "r1");
    assert_eq!(app.field_text(r, 1), Some("1"));
    assert_eq!(app.mode, crate::app::Mode::Normal);
    // u: back
    typ(&mut app, "u");
    assert_eq!(app.field_text(r, 1), Some("0"));
}

#[test]
fn pasting_lines_makes_rows() {
    let dir = temp().join(format!("blox-paste-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let f = dir.join("packet_gen.vhd");
    let mut app = App::new(Some(f.display().to_string()));
    let src = "------------------------------------------------------------\n-- @file   packet_gen.vhd\n-- @brief  packet generation\n------------------------------------------------------------\n\nlibrary ieee;\n  use ieee.std_logic_1164.all;\n\nentity packet_gen is\n  port (\n    clk_i  : in std_logic;\n    data_i : in std_logic_vector(48 downto 0); \n    q_o    : out std_logic                -- out\n  );\nend packet_gen;\n\narchitecture rtl of packet_gen is\n  signal crc_s : std_logic_vector(15 downto 0);\nbegin\n  main: process (clk_i)\n  begin\n    if rising_edge(clk_i) then\n      q_o <= '1';\n    end if;\n  end process;\n  crc16_inst : entity work.crc16\n    port map (\n      crcIn  => (others => '0'),\n      crcOut => crc_s\n    );\nend architecture;\n";
    // in insert mode on the empty first row, as a terminal pastes
    typ(&mut app, "i");
    app.on_paste(src);
    assert_eq!(app.mode, crate::app::Mode::Normal);
    let text = app.compiled.text.clone();
    for want in ["-- @brief  packet generation", "entity packet_gen is", "    clk_i  : in    std_logic;", "  main : process (clk_i)", "      crcOut => crc_s", "end architecture"] {
        assert!(text.contains(want), "{want:?} in\n{text}");
    }
    assert!(text.lines().count() > 25, "{text}");
    // one line still goes into the field
    let n = app.rows.len();
    app.cur.row = app.rows.iter().position(|r| matches!(&app.doc.node(&r.path).kind, crate::doc::NodeKind::Block(b) if b.tpl == "signal")).unwrap();
    app.cur.field = 0;
    app.cur.ch = 5;
    typ(&mut app, "a");
    app.on_paste("_x\n");
    assert_eq!(app.field_text(app.cur.row, 0), Some("crc_s_x"));
    assert_eq!(app.rows.len(), n);
    // (crc_s -> crc_s_x renamed its use too)
    typ(&mut app, "\x1b");
    assert!(app.compiled.text.contains("crcOut => crc_s_x"), "{}", app.compiled.text);
    // u: the renaming, the one-line paste, then the whole paste at once
    typ(&mut app, "uuu");
    assert!(app.compiled.text.trim().is_empty() || !app.compiled.text.contains("entity packet_gen"), "{}", app.compiled.text);
}

#[test]
fn renaming_a_signal_renames_its_uses() {
    use crate::app::rename::replace_ident;
    assert_eq!(replace_ident("cnt(3) and r.cnt and cnt'high and \"cnt\" and 'c' -- cnt", "cnt", "count"), ("count(3) and r.cnt and count'high and \"cnt\" and 'c' -- cnt".to_string(), 2));
    assert_eq!(replace_ident("CNT + cnt_max + 16#cnt#", "cnt", "n"), ("n + cnt_max + 16#cnt#".to_string(), 1));
    let dir = temp().join(format!("blox-rename-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let f = dir.join("r.vhd");
    std::fs::write(&f, "library ieee;\nuse ieee.std_logic_1164.all;\n\nentity r is\n  port (clk_i : in std_logic; q_o : out std_logic_vector(3 downto 0));\nend entity r;\n\narchitecture rtl of r is\n  signal cnt : std_logic_vector(3 downto 0);  -- the cnt\n  signal other : std_logic;\nbegin\n  p_main: process (clk_i) is\n  begin\n    if rising_edge(clk_i) then\n      cnt <= cnt(2 downto 0) & cnt(3);\n    end if;\n  end process p_main;\n  q_o <= cnt;\n  u_x : entity work.x port map (cnt => cnt);\nend architecture rtl;\n").unwrap();
    let mut app = App::new(Some(f.display().to_string()));
    let decl = app.rows.iter().position(|r| matches!(&app.doc.node(&r.path).kind, crate::doc::NodeKind::Block(b) if b.tpl == "signal" && b.fields[0] == "cnt")).unwrap();
    app.cur.row = decl;
    app.cur.field = 0;
    typ(&mut app, "ccount");
    // while typing: nothing else changes
    assert!(app.compiled.text.contains("q_o <= cnt;"));
    key(&mut app, KeyCode::Esc);
    let t = app.compiled.text.clone();
    assert!(t.contains("signal count : std_logic_vector(3 downto 0);"), "{t}");
    assert!(t.contains("count <= count(2 downto 0) & count(3);"), "{t}");
    assert!(t.contains("q_o <= count;"), "{t}");
    assert!(t.contains("cnt => count"), "the formal is the other entity's: {t}");
    assert!(t.contains("-- the cnt"), "comments stay: {t}");
    assert!(app.msg.as_ref().unwrap().0.contains("5 uses renamed"), "{:?}", app.msg);
    // u: the uses back (one step), then the name
    typ(&mut app, "u");
    assert!(app.compiled.text.contains("q_o <= cnt;"), "{}", app.compiled.text);
    // a name already declared: refused
    let mut app = App::new(Some(f.display().to_string()));
    app.cur.row = decl;
    app.cur.field = 0;
    typ(&mut app, "cother\x1b");
    assert!(app.msg.as_ref().unwrap().1, "{:?}", app.msg);
    assert!(app.compiled.text.contains("q_o <= cnt;"));
    // out of insert mode too: r on a character of the name (the text layer)
    let mut app = App::new(Some(f.display().to_string()));
    app.cur.row = decl;
    app.cur.field = 0;
    key(&mut app, KeyCode::Enter);
    typ(&mut app, "lrx");
    let t = app.compiled.text.clone();
    assert!(t.contains("signal cxt ") && t.contains("q_o <= cxt;") && t.contains("cxt <= cxt(2 downto 0)"), "{t}");
    // one key, one undo step: u puts the name and its uses back, and is not a rename of its own
    typ(&mut app, "u");
    let t = app.compiled.text.clone();
    assert!(t.contains("signal cnt ") && t.contains("q_o <= cnt;") && t.contains("cnt <= cnt(2 downto 0)"), "{t}");
    assert!(!app.msg.as_ref().is_some_and(|m| m.0.contains("renamed")), "{:?}", app.msg);
}

#[test]
fn search_and_replace() {
    use crate::app::replace::parse;
    // the pieces: delimiters, flags, vim's & and \1, word edges
    let s = parse("/cnt/count/g").unwrap();
    assert_eq!(s.line("cnt <= cnt + 1; -- cnt").0, "count <= count + 1; -- count");
    assert_eq!(parse("/cnt/count/").unwrap().line("cnt <= cnt").0, "count <= cnt", "first only without g");
    assert_eq!(parse(r"/\<cnt\>/n/g").unwrap().line("cnt <= cnt_max").0, "n <= cnt_max");
    assert_eq!(parse(r"#(\w+)_s#\1_r#g").unwrap().line("a_s <= b_s").0, "a_r <= b_r");
    assert_eq!(parse("/x/[&]/g").unwrap().line("x1").0, "[x]1");
    assert_eq!(parse("/CNT/n/gi").unwrap().line("cnt Cnt").0, "n n");
    assert!(parse("/a/b/q").is_err());
    assert!(parse("/(/b/").is_err());
    // the buffer
    let root = fixture("subst");
    let mut app = App::new(Some(root.join("src/top.vhd").display().to_string()));
    cmd(&mut app, r"%s/\<tick\>/pulse/g");
    let t = app.compiled.text.clone();
    assert!(t.contains("signal pulse : std_logic;") && t.contains("tick_o => pulse") && t.contains("lvds_o <= pulse;"), "{t}");
    assert!(app.msg.as_ref().unwrap().0.contains("replaced on"), "{:?}", app.msg);
    typ(&mut app, "u");
    assert!(app.compiled.text.contains("lvds_o <= tick;"));
    // the row only
    let r = app.rows.iter().position(|r| matches!(&app.doc.node(&r.path).kind, crate::doc::NodeKind::Block(b) if b.tpl == "assoc" && b.fields[0] == "tick_o")).unwrap();
    app.cur.row = r;
    cmd(&mut app, "s/tick/beat/g");
    let t = app.compiled.text.clone();
    assert!(t.contains("beat_o => beat") && t.contains("lvds_o <= tick;"), "{t}");
    // not found: an error, nothing changed
    cmd(&mut app, "%s/nothing_like_this/x/");
    assert!(app.msg.as_ref().unwrap().1);
    // ␣sr: the command line, with the word under the cursor
    app.cur.field = 1;
    app.cur.ch = 0;
    typ(&mut app, " sr");
    assert_eq!(app.cmdline, r"%s/\<beat\>/");
    key(&mut app, KeyCode::Esc);
    // the project: a preview, then all of it; an open buffer is changed, not written
    let blinky = root.join("modules/blinky/hdl/blinky.vhd");
    cmd(&mut app, "S/clk_i/clock_i/g");
    let p = app.picker.as_ref().expect("a preview");
    assert!(p.items[0].label.starts_with("⏎ replace all"), "{:?}", p.items[0]);
    assert!(p.items.iter().any(|i| i.label.contains("clk_i  : in  std_logic;  →  clock_i  : in  std_logic;") || i.label.contains("→")));
    assert!(std::fs::read_to_string(&blinky).unwrap().contains("clk_i"), "nothing written yet");
    key(&mut app, KeyCode::Enter);
    assert!(app.picker.is_none());
    let b = std::fs::read_to_string(&blinky).unwrap();
    assert!(b.contains("clock_i") && !b.contains("clk_i"), "{b}");
    assert!(app.file.as_ref().unwrap().ends_with("top.vhd"), "back on the buffer it started from");
    assert!(app.compiled.text.contains("clock_i") && app.dirty, "{}", app.compiled.text);
    assert!(std::fs::read_to_string(root.join("src/top.vhd")).unwrap().contains("clk_i"), "the open buffer is not written");
}

#[test]
fn round_of_editing_changes() {
    use crate::import::unparen;
    assert_eq!(unparen("(a = b)"), "a = b");
    assert_eq!(unparen("(a) and (b)"), "(a) and (b)");
    assert_eq!(unparen("(c = ')')"), "c = ')'");
    assert_eq!(unparen("rising_edge(clk)"), "rising_edge(clk)");
    let root = fixture("round");
    let f = root.join("src/top.vhd");
    let top = std::fs::read_to_string(&f).unwrap();
    let top = top.replace("  signal tick : std_logic;", "  signal tick : std_logic;\n  signal s_a : std_logic;\n  signal s_b : std_logic;").replace("  lvds_o <= tick;", "  p_c: process (all) is\n  begin\n    if tick = '1' then\n      s_a <= '1';\n    elsif (s_b) then\n      s_a <= '0';\n    end if;\n  end process p_c;\n  lvds_o <= tick;");
    std::fs::write(&f, &top).unwrap();
    let mut app = App::new(Some(f.display().to_string()));
    // if / elsif write their (); the file reads back the same
    let t = app.compiled.text.clone();
    assert!(t.contains("    if (tick = '1') then") && t.contains("    elsif (s_b) then"), "{t}");
    let parser = vhdl_lang::VHDLParser::new(vhdl_lang::VHDLStandard::VHDL2008);
    assert!(crate::check::check_text(&parser, &top).ok, "not lossy");
    // on screen: a blank inside the ()
    let s = screen(&mut app, 140, 50);
    assert!(s.contains("if ( tick = '1' ) then"), "{s}");
    // Enter on a port map line: out of insert mode, no new line
    let r = app.rows.iter().position(|r| matches!(&app.doc.node(&r.path).kind, crate::doc::NodeKind::Block(b) if b.tpl == "assoc" && b.fields[0] == "tick_o")).unwrap();
    app.cur.row = r;
    app.cur.field = 1;
    let n = app.rows.len();
    typ(&mut app, "A\n");
    assert_eq!(app.mode, crate::app::Mode::Normal);
    assert_eq!(app.rows.len(), n);
    assert_eq!(app.field_text(r, 1), Some("tick"));
    // Tab / Shift-Tab: processes and instances
    app.cur.row = 0;
    key(&mut app, KeyCode::Tab);
    let at = |app: &App| app.doc.node(&app.rows[app.cur.row].path).tpl().map(|t| t.id).unwrap_or("");
    assert_eq!(at(&app), "instance");
    for _ in 0..6 {
        if at(&app) == "process" {
            break;
        }
        key(&mut app, KeyCode::Tab);
    }
    assert_eq!(at(&app), "process", "the instances, then p_c");
    key(&mut app, KeyCode::BackTab);
    assert_eq!(at(&app), "instance");
    // Y: the block around the cursor, 2Y: the one around that
    key(&mut app, KeyCode::Tab);
    let r = app.cur.row + 3;
    app.cur.row = r;
    typ(&mut app, "Y");
    assert!(app.msg.as_ref().unwrap().0.contains("if yanked (5 rows)"), "the innermost: {:?}", app.msg);
    typ(&mut app, "2Y");
    assert!(app.msg.as_ref().unwrap().0.contains("process yanked"), "one out: {:?}", app.msg);
    // ␣cg on signals: a group title over two of them
    let r = app.rows.iter().position(|r| matches!(&app.doc.node(&r.path).kind, crate::doc::NodeKind::Block(b) if b.tpl == "signal" && b.fields[0] == "s_a")).unwrap();
    app.cur.row = r;
    typ(&mut app, "Vj cg");
    typ(&mut app, "pair\x1b");
    let s = screen(&mut app, 140, 50);
    assert!(s.contains("▾ pair"), "{s}");
    assert!(app.compiled.text.contains("\n  -- pair\n  signal s_a"), "{}", app.compiled.text);
    // a comment over one declaration stays a comment
    assert!(!s.contains("▾ ") || s.matches("▾ ").count() == 1, "{s}");
}

#[test]
fn every_add_goes_where_the_cursor_is() {
    let root = fixture("addnear");
    let f = root.join("src/top.vhd");
    let top = std::fs::read_to_string(&f).unwrap();
    std::fs::write(&f, top.replace("  signal tick : std_logic;", "  signal tick : std_logic;\n  signal last_s : std_logic;")).unwrap();
    let mut app = App::new(Some(f.display().to_string()));
    let find = |app: &App, tpl: &str, name: &str| app.rows.iter().position(|r| r.kind == crate::doc::RowKind::Header && matches!(&app.doc.node(&r.path).kind, crate::doc::NodeKind::Block(b) if b.tpl == tpl && b.fields[0] == name)).unwrap();
    // ␣as on the first signal: the new one right after it, not after last_s
    app.cur.row = find(&app, "signal", "tick");
    typ(&mut app, " asnew_s\x1b");
    let t = app.compiled.text.clone();
    assert!(t.find("signal new_s").unwrap() < t.find("signal last_s").unwrap(), "{t}");
    // ␣aC inside the first instance: a process right after it
    let r = app.rows.iter().position(|r| matches!(&app.doc.node(&r.path).kind, crate::doc::NodeKind::Block(b) if b.tpl == "assoc" && b.fields[0] == "clk_i")).unwrap();
    app.cur.row = r;
    typ(&mut app, " aCp_new\x1b");
    let t = app.compiled.text.clone();
    let (blink, newp, cnt) = (t.find("u_blink").unwrap(), t.find("p_new").expect(&t), t.find("u_cnt").unwrap());
    assert!(blink < newp && newp < cnt, "{t}");
    // ␣ap on the first port: after it
    app.cur.row = find(&app, "port", "clk_i");
    typ(&mut app, " apen_i\x1b");
    let t = app.compiled.text.clone();
    assert!(t.find("en_i").unwrap() < t.find("led_o").unwrap(), "{t}");
    // elsewhere (the cursor in the ports, adding a signal): at the end of the signals
    typ(&mut app, " asend_s\x1b");
    let t = app.compiled.text.clone();
    assert!(t.find("signal end_s").unwrap() > t.find("signal last_s").unwrap(), "{t}");
}

#[test]
fn assignments_under_a_comment_make_a_group() {
    let root = fixture("assigngroup");
    let top = TOP.replace("  lvds_o <= tick;", "  -- outputs\n  lvds_o <= tick;\n  led_o <= (others => '0');\n  -- one comment, one line\n  lvds_o <= tick;");
    std::fs::write(root.join("src/top.vhd"), &top).unwrap();
    let mut app = App::new(Some(root.join("src/top.vhd").display().to_string()));
    // the group's `<=` line up; the line after the next comment on its own
    assert!(app.compiled.text.contains("  -- outputs\n  lvds_o <= tick;\n  led_o  <= (others => '0');\n  -- one comment, one line\n  lvds_o <= tick;"), "{}", app.compiled.text);
    let row_of = |app: &App, c: &str| app.rows.iter().position(|r| matches!(&app.doc.node(&r.path).kind, crate::doc::NodeKind::Block(b) if b.tpl == "comment" && b.fields[0].trim() == c)).unwrap();
    let path = |app: &App, c: &str| app.rows[row_of(app, c)].path.clone();
    assert_eq!(crate::app::portgroup::group_size(&app.doc, &path(&app, "outputs")), Some(2));
    // a comment over a single assignment stays a comment
    assert_eq!(crate::app::portgroup::group_size(&app.doc, &path(&app, "one comment, one line")), None);
    let s = screen(&mut app, 120, 40);
    assert!(s.contains("▾ outputs ─"), "{s}");
}

#[test]
fn half_pages_stop_at_the_ends_of_the_file() {
    let dir = temp().join(format!("blox_halfpage_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let f = dir.join("h.vhd");
    std::fs::write(&f, "entity h is\nend entity h;\n\narchitecture rtl of h is\n  signal a, b : bit;\nbegin\n  a <= b;\n  b <= a;\nend architecture rtl;\n").unwrap();
    let mut app = App::new(Some(f.display().to_string()));
    std::fs::remove_dir_all(&dir).ok();
    cmd(&mut app, "blocks on");
    // the last rows are fixed ones (`end architecture`): ^d goes to the last row it can stop on
    let last = (0..app.rows.len()).rev().find(|&r| app.row_stops(r)).unwrap();
    assert!(last + 1 < app.rows.len(), "the file ends on fixed rows");
    app.cur.row = 0;
    app.on_key(KeyEvent::new(KeyCode::Char('d'), KeyModifiers::CONTROL));
    assert_eq!(app.cur.row, last);
    // and ^u to the first
    let first = (0..app.rows.len()).find(|&r| app.row_stops(r)).unwrap();
    app.on_key(KeyEvent::new(KeyCode::Char('u'), KeyModifiers::CONTROL));
    assert_eq!(app.cur.row, first);
}

#[test]
fn plain_text_mode_edits_the_lines_as_they_are() {
    let dir = temp().join(format!("blox-plain-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let f = dir.join("p.vhd");
    // what blocks would rewrite: alignment, a trailing space, odd indentation
    let src = "library ieee;\nuse ieee.std_logic_1164.all;\n\nentity p is\n  port (a: in std_logic;   b : out std_logic);  \nend p;\n\narchitecture rtl of p is\nbegin\n     b <= a;\nend rtl;\n";
    std::fs::write(&f, src).unwrap();
    let mut app = App::new(Some(f.display().to_string()));
    // on the assignment's row
    app.cur.row = app.rows.iter().position(|r| app.field_text_at(r, 0) == Some("b") && app.doc.node(&r.path).tpl().is_some_and(|t| t.id == "assign")).unwrap();
    cmd(&mut app, "text");
    assert!(app.doc.plain && app.textmode);
    assert_eq!(app.compiled.text, src, "the file as it is");
    assert_eq!(app.rows.len(), 11);
    assert_eq!(app.cur.row, 9, "the same line");
    // one normal mode: Esc stays in it, the character cursor on
    key(&mut app, KeyCode::Esc);
    assert!(app.textmode);
    // vim on the lines: o opens a line, typed text stays text (no blocks)
    typ(&mut app, "osignal x : bit;\x1b");
    assert_eq!(app.compiled.lines[10], "     signal x : bit;", "o: the indent of the line above");
    assert!(app.doc.root.iter().all(|n| matches!(n.kind, crate::doc::NodeKind::Raw(_))));
    // dd, then p puts it back below the next line
    typ(&mut app, "ddp");
    assert_eq!(app.compiled.lines[10], "end rtl;");
    assert_eq!(app.compiled.lines[11], "     signal x : bit;");
    typ(&mut app, "dd");
    // a word changed in the middle of a line
    app.cur.row = 4;
    typ(&mut app, "0fadwiclk_i\x1b");
    assert_eq!(app.compiled.lines[4], "  port (clk_i: in std_logic;   b : out std_logic);  ");
    // written as it is (the trailing spaces too)
    cmd(&mut app, "w");
    let back = std::fs::read_to_string(&f).unwrap();
    assert_eq!(back, src.replace("(a:", "(clk_i:"));
    // :text again: the blocks, from the text
    cmd(&mut app, "text");
    assert!(!app.doc.plain && !app.textmode);
    assert!(app.compiled.text.contains("clk_i : in    std_logic;"), "{}", app.compiled.text);
    // u: the plain text back
    typ(&mut app, "u");
    assert!(app.doc.plain);
}

#[test]
fn plain_text_mode_line_keys() {
    let dir = temp().join(format!("blox-plain-keys-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let f = dir.join("q.vhd");
    std::fs::write(&f, "  aaa bbb\nccc\nddd\neee\nfff\n").unwrap();
    let mut app = App::new(Some(f.display().to_string()));
    cmd(&mut app, "text");
    let lines = |app: &App| app.compiled.lines.clone();
    // Enter splits the line, the indent kept
    app.cur.row = 0;
    app.cur.ch = 6;
    typ(&mut app, "i\n\x1b");
    assert_eq!(lines(&app)[..2], ["  aaa ".to_string(), "  bbb".to_string()]);
    // Backspace at the start joins it back
    app.cur.row = 1;
    app.cur.ch = 0;
    typ(&mut app, "i");
    key(&mut app, KeyCode::Backspace);
    key(&mut app, KeyCode::Esc);
    assert_eq!(lines(&app)[0], "  aaa   bbb");
    // J joins the next line with one space
    app.cur.row = 1;
    app.cur.ch = 0;
    typ(&mut app, "J");
    assert_eq!(lines(&app)[1], "ccc ddd");
    // dj: two lines, p puts them back below
    app.cur.row = 1;
    typ(&mut app, "dj");
    assert_eq!(lines(&app), ["  aaa   bbb", "fff"]);
    typ(&mut app, "p");
    assert_eq!(lines(&app), ["  aaa   bbb", "fff", "ccc ddd", "eee"]);
    // >> and << by two spaces, o with the same indent
    app.cur.row = 2;
    typ(&mut app, ">>");
    assert_eq!(lines(&app)[2], "  ccc ddd");
    typ(&mut app, "oxyz\x1b");
    assert_eq!(lines(&app)[3], "  xyz");
    typ(&mut app, "<<");
    assert_eq!(lines(&app)[3], "xyz");
    // dG from the top line: one empty line left; u brings them back
    app.cur.row = 0;
    typ(&mut app, "dG");
    assert_eq!(lines(&app), [""]);
    typ(&mut app, "u");
    assert_eq!(lines(&app).len(), 5);
    // ygg / dgg
    app.cur.row = 1;
    typ(&mut app, "dgg");
    assert_eq!(lines(&app)[0], "  ccc ddd");
    // Delete at the end joins the next line
    app.cur.row = 0;
    typ(&mut app, "A");
    key(&mut app, KeyCode::Delete);
    key(&mut app, KeyCode::Esc);
    assert_eq!(lines(&app)[0], "  ccc dddxyz");
}

#[test]
fn y_with_a_count_keeps_all_rows_and_tab_stops_at_the_last_block() {
    let mut app = App::new(Some("/nonexistent/blox_y".into()));
    app.file = None;
    let src = "architecture rtl of x is\nbegin\n  a_p : process is\n  begin\n    null;\n  end process a_p;\n  b_p : process is\n  begin\n    null;\n  end process b_p;\nend architecture rtl;\n";
    app.doc = crate::doc::Doc { root: crate::import::import(src), lang: crate::lang::Lang::Vhdl, plain: false };
    app.force_refresh();
    // Tab goes on to the next block and stays at the last one
    app.cur.row = 0;
    key(&mut app, KeyCode::Tab);
    let first = app.cur.row;
    key(&mut app, KeyCode::Tab);
    let second = app.cur.row;
    assert!(second > first);
    key(&mut app, KeyCode::Tab);
    assert_eq!(app.cur.row, second, "no wrapping back to the first");
    // 3yy: the three rows stay in the register
    app.cur.row = first;
    key(&mut app, KeyCode::Char('3'));
    key(&mut app, KeyCode::Char('y'));
    let n = app.register_len();
    key(&mut app, KeyCode::Char('y'));
    assert_eq!(app.register_len(), n, "the second y keeps the count");
}

#[test]
fn up_and_down_keep_the_column_like_vim() {
    let dir = temp().join(format!("blox-want-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let f = dir.join("w.vhd");
    std::fs::write(&f, "aaaaaaaaaa\nbb\ncccccccccc\n\ndddddddddd\n").unwrap();
    let mut app = App::new(Some(f.display().to_string()));
    cmd(&mut app, "text");
    app.cur.row = 0;
    app.cur.ch = 7;
    // through a short line and back: the column comes back
    typ(&mut app, "j");
    assert_eq!((app.cur.row, app.cur.ch), (1, 1));
    typ(&mut app, "j");
    assert_eq!((app.cur.row, app.cur.ch), (2, 7));
    typ(&mut app, "jj");
    assert_eq!((app.cur.row, app.cur.ch), (4, 7), "over an empty line too");
    typ(&mut app, "kkkk");
    assert_eq!((app.cur.row, app.cur.ch), (0, 7));
    // a move along the line sets a new column
    typ(&mut app, "jhj");
    assert_eq!((app.cur.row, app.cur.ch), (2, 0));
    // $: the end of every line
    typ(&mut app, "k$jj");
    assert_eq!((app.cur.row, app.cur.ch), (3, 0));
    typ(&mut app, "j");
    assert_eq!(app.cur.ch, 9);
    let _ = std::fs::remove_dir_all(&dir);

    // the block layer: the field index, through rows with fewer fields
    let mut app = App::new(None);
    let nf: Vec<usize> = (0..app.rows.len()).map(|r| app.nfields(r)).collect();
    let r = (0..nf.len().saturating_sub(2))
        .find(|&r| nf[r] >= 2 && nf[r + 1] > 0 && nf[r + 1] < nf[r].min(nf[r + 2]) && app.row_stops(r + 1) && app.row_stops(r + 2))
        .expect("a short row between two long ones");
    let f = nf[r].min(nf[r + 2]) - 1;
    app.cur.row = r;
    app.cur.field = f;
    typ(&mut app, "j");
    assert!(app.cur.field < f);
    typ(&mut app, "j");
    assert_eq!((app.cur.row, app.cur.field), (r + 2, f));
    typ(&mut app, "\njk");
    assert!(app.textmode);
    assert_eq!((app.cur.row, app.cur.field), (r + 2, f), "in the text layer as well");
}
