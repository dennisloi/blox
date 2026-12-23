//! The suggestions while typing, code actions, maps filled from an entity.

use super::*;

#[test]
fn completion_then_close() {
    let mut app = fresh();
    typ(&mut app, "library ieee;\nuse ieee.std_logic_1164.all;\nentity blink is\nled : out std_l");
    app.on_key(KeyEvent::new(KeyCode::Char(' '), KeyModifiers::CONTROL));
    loop {
        let r = app.analyzer_rx().recv_timeout(Duration::from_secs(300)).expect("resp: vhdl_lang answers (slow when every test loads std/ieee at once)");
        let done = matches!(r, Resp::Completions { .. });
        app.on_analysis(r);
        if done {
            break;
        }
    }
    assert!(app.popup.is_some());
    typ(&mut app, "\n");
    typ(&mut app, ");");
    typ(&mut app, "\nend entity;\n");
    assert!(!app.compiled.text.contains("end entity\n"), "{}", app.compiled.text);
}

#[test]
fn keyword_suggestion_tab() {
    let mut app = fresh();
    typ(&mut app, "arch");
    let p = app.popup.as_ref().expect("suggestions");
    assert!(p.kind == crate::app::PopupKind::Keyword && p.items[0].0 == "architecture", "{:?}", p.items);
    typ(&mut app, "\trtl");
    assert!(app.compiled.text.starts_with("architecture rtl of"), "{}", app.compiled.text);
}

#[test]
fn type_suggestions() {
    let mut app = fresh();
    typ(&mut app, "\x1b:module t\n");
    typ(&mut app, "a : in std_logic_v");
    let p = app.popup.as_ref().expect("type popup");
    assert_eq!(p.kind, crate::app::PopupKind::Types);
    assert_eq!(p.items[0].0, "std_logic_vector(… downto 0)");
    // Tab accepts; the cursor lands where the range goes
    typ(&mut app, "\t7");
    assert!(app.compiled.text.contains("a : in    std_logic_vector(7 downto 0)"), "{}", app.compiled.text);
    // Enter on an exact match keeps its meaning (new row)
    typ(&mut app, "\x1bo");
    typ(&mut app, "b : in integer\n");
    assert!(app.compiled.text.contains("b : in    integer"), "{}", app.compiled.text);
    assert_eq!(app.cur.field, 0, "cursor moved to the new port row");
}

#[test]
fn name_and_others_suggestions() {
    let mut app = counter_app();
    let row = app.rows.iter().position(|r| app.field_text_at(r, 1) == Some("value + 1")).expect("assign row");
    app.cur.row = row;
    app.cur.field = 1;
    typ(&mut app, "sva");
    let p = app.popup.as_ref().expect("names popup");
    assert_eq!(p.kind, crate::app::PopupKind::Names);
    assert!(p.items.iter().any(|(l, _)| l == "value"), "{:?}", p.items);
    typ(&mut app, "\x1b");
    typ(&mut app, "s(oth");
    let p = app.popup.as_ref().expect("others popup");
    assert_eq!(p.items[0].0, "(others => '0')");
    typ(&mut app, "\t");
    assert_eq!(app.field_text(app.cur.row, 1), Some("(others => '0')"));
}

#[test]
fn conversion_actions_on_slv_counter() {
    let mut app = counter_app();
    let d = diags(&mut app);
    assert!(d.iter().any(|m| m.contains("operator \"+\"")), "{d:?}");
    let row = app.rows.iter().position(|r| app.field_text_at(r, 1) == Some("value + 1")).unwrap();
    app.cur.row = row;
    let actions = app.code_actions();
    let labels: Vec<_> = actions.iter().map(|a| a.label.clone()).collect();
    assert!(labels.contains(&"std_logic_vector(unsigned(value) + 1)".to_string()), "{labels:?}");
    assert!(labels.iter().any(|l| l.contains("value_u")), "{labels:?}");
    // the simple fix
    typ(&mut app, " ca");
    assert!(app.picker.is_some());
    typ(&mut app, "\n");
    assert!(app.compiled.text.contains("value <= std_logic_vector(unsigned(value) + 1);"), "{}", app.compiled.text);
    assert!(diags(&mut app).is_empty(), "{}", app.compiled.text);
    // undo, then the structural fix
    typ(&mut app, "u");
    let row = app.rows.iter().position(|r| app.field_text_at(r, 1) == Some("value + 1")).unwrap();
    app.cur.row = row;
    let i = app.code_actions().iter().position(|a| a.label.contains("value_u")).unwrap();
    typ(&mut app, " ca");
    for _ in 0..i {
        key(&mut app, KeyCode::Down);
    }
    typ(&mut app, "\n");
    let out = app.compiled.text.clone();
    assert!(out.contains("signal value_u : unsigned(10 downto 0);"), "{out}");
    assert!(out.contains("value_u <= value_u + 1;"), "{out}");
    assert!(out.contains("value_u <= (others => '0');"), "{out}");
    assert!(out.contains("  value <= std_logic_vector(value_u);\nend architecture rtl;"), "{out}");
    assert!(diags(&mut app).is_empty(), "{out}");
}

#[test]
fn ctrl_j_k_in_suggestions() {
    let mut app = fresh();
    typ(&mut app, "\x1b:module m\n");
    typ(&mut app, "a : in std_");
    let first = app.popup.as_ref().expect("popup").sel;
    app.on_key(KeyEvent::new(KeyCode::Char('j'), KeyModifiers::CONTROL));
    assert_eq!(app.popup.as_ref().unwrap().sel, first + 1);
    app.on_key(KeyEvent::new(KeyCode::Char('k'), KeyModifiers::CONTROL));
    assert_eq!(app.popup.as_ref().unwrap().sel, first);
}

#[test]
fn port_map_lines_suggest_the_unused_ports() {
    let root = fixture("formals");
    let mut app = App::new(Some(root.join("src/top.vhd").display().to_string()));
    let assoc_row = |app: &App, formal: &str| {
        app.rows.iter().position(|r| {
            r.kind == crate::doc::RowKind::Header
                && r.path.len() >= 2
                && matches!(&app.doc.node(&r.path[..r.path.len() - 1]).kind, crate::doc::NodeKind::Block(b) if b.tpl == "instance" && b.fields[0] == "u_blink")
                && matches!(&app.doc.node(&r.path).kind, crate::doc::NodeKind::Block(b) if b.tpl == "assoc" && b.fields[0] == formal)
        })
    };
    // two ports left unmapped
    for p in ["led_o", "tick_o"] {
        app.cur.row = assoc_row(&app, p).unwrap();
        typ(&mut app, "dd");
    }
    assert!(assoc_row(&app, "led_o").is_none() && assoc_row(&app, "tick_o").is_none());
    // a new line in the port map: its free ports at once, with their types
    app.cur.row = assoc_row(&app, "clk_i").unwrap();
    key(&mut app, KeyCode::Char('o'));
    assert_eq!(app.mode, crate::app::Mode::Insert);
    let items: Vec<(String, String)> = app.popup.as_ref().expect("the free ports").items.clone();
    assert_eq!(items, vec![("led_o".to_string(), "out std_logic_vector(3 downto 0)".to_string()), ("tick_o".to_string(), "out std_logic".to_string())]);
    // typing narrows it; Enter takes it
    typ(&mut app, "t");
    assert_eq!(app.popup.as_ref().unwrap().items.iter().map(|i| i.0.as_str()).collect::<Vec<_>>(), vec!["tick_o"]);
    key(&mut app, KeyCode::Enter);
    key(&mut app, KeyCode::Esc);
    assert!(assoc_row(&app, "tick_o").is_some(), "{:?}", app.compiled.text.lines().filter(|l| l.contains("=>")).collect::<Vec<_>>());
    // another line: only led_o is left
    app.cur.row = assoc_row(&app, "tick_o").unwrap();
    key(&mut app, KeyCode::Char('o'));
    assert_eq!(app.popup.as_ref().map(|p| p.items.iter().map(|i| i.0.clone()).collect::<Vec<_>>()), Some(vec!["led_o".to_string()]));
    key(&mut app, KeyCode::Esc);
    // the generic map: WIDTH is used, nothing to offer
    let g = app.rows.iter().position(|r| matches!(&app.doc.node(&r.path).kind, crate::doc::NodeKind::Block(b) if b.tpl == "assoc" && b.fields[0] == "WIDTH")).unwrap();
    app.cur.row = g;
    key(&mut app, KeyCode::Char('o'));
    assert!(app.popup.is_none());
}

#[test]
fn input_ports_suggest_dont_care_values() {
    let root = fixture("dontcare");
    std::fs::write(root.join("src/sub.vhd"), "library ieee;\nuse ieee.std_logic_1164.all;\n\nentity sub is\n  generic (WIDTH : natural := 8);\n  port (\n    d_i   : in  std_logic_vector(WIDTH - 1 downto 0);\n    f_i   : in  std_logic_vector(4 downto 0);\n    en_i  : in  std_logic;\n    n_i   : in  natural;\n    q_o   : out std_logic\n  );\nend entity sub;\n\narchitecture rtl of sub is\nbegin\n  q_o <= en_i;\nend architecture rtl;\n").unwrap();
    let top = std::fs::read_to_string(root.join("src/top.vhd")).unwrap();
    let top = top.replace("  lvds_o <= tick;", "  u_sub : entity work.sub\n    generic map (WIDTH => 12)\n    port map (d_i => x\"000\", f_i => \"00000\", en_i => '0', n_i => 0, q_o => open);\n  lvds_o <= tick;");
    std::fs::write(root.join("src/top.vhd"), &top).unwrap();
    let mut app = App::new(Some(root.join("src/top.vhd").display().to_string()));
    let row_of = |app: &App, formal: &str| app.rows.iter().position(|r| matches!(&app.doc.node(&r.path).kind, crate::doc::NodeKind::Block(b) if b.tpl == "assoc" && b.fields[0] == formal)).unwrap();
    // empty the value, from its start: the suggestions come at once
    let open = |app: &mut App, formal: &str| -> Vec<String> {
        app.cur.row = row_of(app, formal);
        app.cur.field = 1;
        key(app, KeyCode::Char('s'));
        let v = app.popup.as_ref().filter(|p| p.kind == crate::app::PopupKind::Values).map(|p| p.items.iter().filter(|i| !i.1.starts_with("＋ new")).map(|i| i.0.clone()).collect()).unwrap_or_default();
        v
    };
    // 12 bits (the instance's WIDTH, not the default 8): hex
    let v = open(&mut app, "d_i");
    assert_eq!(v, vec!["(others => '0')", "(others => '1')", "x\"000\"", "x\"AAA\"", "x\"555\"", "x\"ACE\"", "x\"BAD\""]);
    // typing narrows; the value replaces the field
    typ(&mut app, "x\"5");
    assert_eq!(app.popup.as_ref().unwrap().items.iter().map(|i| i.0.as_str()).collect::<Vec<_>>(), vec!["x\"555\""]);
    key(&mut app, KeyCode::Enter);
    key(&mut app, KeyCode::Esc);
    assert!(app.compiled.text.contains("d_i  => x\"555\"") || app.compiled.text.contains("d_i => x\"555\""), "{}", app.compiled.text.lines().filter(|l| l.contains("d_i")).collect::<Vec<_>>().join("|"));
    // 32 bits: the long ones; 5 bits: none (not hex)
    {
        std::fs::write(root.join("src/top.vhd"), top.replace("WIDTH => 12", "WIDTH => 32")).unwrap();
        let mut wide = App::new(Some(root.join("src/top.vhd").display().to_string()));
        let v = open(&mut wide, "d_i");
        assert_eq!(v[5..], ["x\"DEADBEEF\"".to_string(), "x\"CAFEBABE\"".into(), "x\"FEEDFACE\"".into(), "x\"8BADF00D\"".into()], "{v:?}");
        key(&mut wide, KeyCode::Esc);
    }
    // 5 bits: bit strings
    assert_eq!(open(&mut app, "f_i")[2..], ["\"00000\"".to_string(), "\"10101\"".into(), "\"01010\"".into()]);
    key(&mut app, KeyCode::Esc);
    // the std_logic signals here first, then the values
    let v = open(&mut app, "en_i");
    assert!(v.ends_with(&["'0'".to_string(), "'1'".into()]) && v.contains(&"tick".to_string()), "{v:?}");
    key(&mut app, KeyCode::Esc);
    assert_eq!(open(&mut app, "n_i"), vec!["0"]);
    key(&mut app, KeyCode::Esc);
    // an output: open
    let v = open(&mut app, "q_o");
    assert!(v.last().map(|s| s.as_str()) == Some("open") && v.contains(&"tick".to_string()), "{v:?}");
    typ(&mut app, "o");
    key(&mut app, KeyCode::Enter);
    assert_eq!(app.field_text(app.cur.row, 1), Some("open"));
    key(&mut app, KeyCode::Esc);
}

#[test]
fn goto_instance_and_signal_declarations() {
    let root = fixture("gotodecl");
    let top = std::fs::read_to_string(root.join("src/top.vhd")).unwrap();
    let top = top.replace("  signal tick : std_logic;", "  constant LIMIT_C : natural := 42;  -- top count\n  signal tick : std_logic;\n  signal cnt2 : natural := LIMIT_C;");
    std::fs::write(root.join("src/top.vhd"), &top).unwrap();
    let mut app = App::new(Some(root.join("src/top.vhd").display().to_string()));
    let in_blink = |app: &App, r: &crate::doc::Row| r.path.len() >= 2 && matches!(&app.doc.node(&r.path[..r.path.len() - 1]).kind, crate::doc::NodeKind::Block(b) if b.tpl == "instance" && b.fields[0] == "u_blink");
    let assoc = |app: &App, formal: &str| app.rows.iter().position(|r| in_blink(app, r) && matches!(&app.doc.node(&r.path).kind, crate::doc::NodeKind::Block(b) if b.tpl == "assoc" && b.fields[0] == formal)).unwrap();
    let cur_block = |app: &App| match &app.doc.node(&app.rows[app.cur.row].path).kind {
        crate::doc::NodeKind::Block(b) => format!("{}:{}", b.tpl, b.fields[0]),
        crate::doc::NodeKind::Raw(t) => format!("raw:{t}"),
    };
    let back = |app: &mut App| app.open_file(&root.join("src/top.vhd").display().to_string());
    // ␣gi on a port map line: that port in blinky
    app.cur.row = assoc(&app, "tick_o");
    typ(&mut app, " gi");
    assert!(app.file.as_ref().unwrap().ends_with("blinky.vhd"), "{:?} {:?}", app.file, app.msg);
    assert_eq!(cur_block(&app), "port:tick_o");
    // on a generic map line: the generic
    back(&mut app);
    app.cur.row = assoc(&app, "WIDTH");
    typ(&mut app, " gi");
    assert_eq!(cur_block(&app), "generic:WIDTH", "{:?}", app.msg);
    // on the instance itself, or its `port map (` row: the entity
    back(&mut app);
    let inst = app.rows.iter().position(|r| r.kind == crate::doc::RowKind::Header && matches!(&app.doc.node(&r.path).kind, crate::doc::NodeKind::Block(b) if b.tpl == "instance" && b.fields[0] == "u_blink")).unwrap();
    app.cur.row = inst;
    typ(&mut app, " gi");
    assert_eq!(cur_block(&app), "entity:blinky");
    back(&mut app);
    let open_row = app.rows.iter().position(|r| r.kind == crate::doc::RowKind::Open(1) && r.path == app.rows[inst].path).unwrap();
    app.cur.row = open_row;
    typ(&mut app, " gi");
    assert_eq!(cur_block(&app), "entity:blinky");
    // ␣gI: the same in a new window on the right; the code stays on the left
    back(&mut app);
    app.cur.row = assoc(&app, "tick_o");
    typ(&mut app, " gI");
    assert_eq!(app.window_ids().len(), 2);
    assert!(app.file.as_ref().unwrap().ends_with("blinky.vhd"));
    assert_eq!(cur_block(&app), "port:tick_o");
    let s = screen(&mut app, 160, 40);
    let line = s.lines().find(|l| l.contains("top.vhd") && l.contains("blinky.vhd")).expect(&s);
    assert!(line.find("top.vhd").unwrap() < line.find("blinky.vhd").unwrap(), "top on the left: {line}");
    cmd(&mut app, "q");
    assert_eq!(app.window_ids().len(), 1);
    // ␣gs on a port map line: the signal connected to it, here
    back(&mut app);
    app.cur.row = assoc(&app, "tick_o");
    typ(&mut app, " gs");
    assert_eq!(cur_block(&app), "signal:tick", "{:?}", app.msg);
    // nothing named under the cursor: the signals section, as before
    app.cur.row = 0;
    app.cur.ch = 0;
    typ(&mut app, " gs");
    assert!(app.msg.is_some());
    // a constant's name under the cursor: its value, and its comment
    let r = app.rows.iter().position(|r| matches!(&app.doc.node(&r.path).kind, crate::doc::NodeKind::Block(b) if b.tpl == "signal" && b.fields[0] == "cnt2")).unwrap();
    app.cur.row = r;
    app.cur.field = 2;
    app.cur.ch = 2;
    // (what every key does after moving)
    app.update_port_hint();
    assert_eq!(app.port_hint.as_ref().map(|h| h.1.as_str()), Some("ⓘ LIMIT_C : natural := 42 · top count"), "{:?}", app.field_text(r, 2));
    let s = screen(&mut app, 160, 40);
    assert!(s.contains("ⓘ LIMIT_C : natural := 42 · top count"), "{s}");
    // not on its own row
    let d = app.rows.iter().position(|r| matches!(&app.doc.node(&r.path).kind, crate::doc::NodeKind::Block(b) if b.tpl == "constant")).unwrap();
    app.cur.row = d;
    app.cur.field = 0;
    key(&mut app, KeyCode::Char('l'));
    assert!(app.port_hint.is_none());
}

#[test]
fn unknown_actuals_can_be_declared() {
    use crate::app::newsig::substitute;
    let env: std::collections::HashMap<String, String> = [("width".to_string(), "12".to_string()), ("n".to_string(), "W + 1".to_string())].into();
    assert_eq!(substitute("std_logic_vector(WIDTH - 1 downto 0)", &env), "std_logic_vector(12 - 1 downto 0)");
    assert_eq!(substitute("unsigned(N downto 0)", &env), "unsigned((W + 1) downto 0)");
    use crate::app::newsig::tidy_range;
    assert_eq!(tidy_range("std_logic_vector(12-1 downto 0)"), "std_logic_vector(11 downto 0)");
    assert_eq!(tidy_range("unsigned((W + 1) downto 0)"), "unsigned((W + 1) downto 0)");
    assert_eq!(tidy_range("std_logic_vector(0 to 2*4-1)"), "std_logic_vector(0 to 7)");
    assert_eq!(tidy_range("std_logic"), "std_logic");
    let root = fixture("newsig");
    std::fs::write(root.join("src/sub.vhd"), "library ieee;\nuse ieee.std_logic_1164.all;\n\nentity sub is\n  generic (WIDTH : natural := 8; DEPTH : natural := 4);\n  port (\n    d_i : in  std_logic_vector(WIDTH - 1 downto 0);\n    q_o : out std_logic_vector(DEPTH downto 0)\n  );\nend entity sub;\n\narchitecture rtl of sub is\nbegin\nend architecture rtl;\n").unwrap();
    let top = std::fs::read_to_string(root.join("src/top.vhd")).unwrap();
    let top = top.replace("  lvds_o <= tick;", "  u_sub : entity work.sub\n    generic map (WIDTH => 12)\n    port map (d_i => x\"000\", q_o => open);\n  lvds_o <= tick;");
    std::fs::write(root.join("src/top.vhd"), &top).unwrap();
    let mut app = App::new(Some(root.join("src/top.vhd").display().to_string()));
    let row_of = |app: &App, formal: &str| app.rows.iter().position(|r| matches!(&app.doc.node(&r.path).kind, crate::doc::NodeKind::Block(b) if b.tpl == "assoc" && b.fields[0] == formal)).unwrap();
    let items = |app: &App| app.popup.as_ref().map(|p| p.items.clone()).unwrap_or_default();
    // an output: the type with this instance's WIDTH; DEPTH from its default
    app.cur.row = row_of(&app, "q_o");
    app.cur.field = 1;
    key(&mut app, KeyCode::Char('s'));
    typ(&mut app, "fifo_level");
    assert_eq!(items(&app).last().cloned(), Some(("fifo_level".to_string(), "＋ new signal : std_logic_vector(4 downto 0)".to_string())), "{:?}", items(&app));
    // taken: declared after the last signal, the map line keeps the name
    let sel = items(&app).len() - 1;
    app.popup.as_mut().unwrap().sel = sel;
    key(&mut app, KeyCode::Enter);
    // normal mode, still on the map line (one row lower now)
    assert_eq!(app.mode, crate::app::Mode::Normal);
    assert_eq!(app.cur.row, row_of(&app, "q_o"));
    assert_eq!(app.cur.field, 1);
    let text = app.compiled.text.clone();
    let decl = text.lines().position(|l| l.trim() == "signal fifo_level : std_logic_vector(4 downto 0);").expect(&text);
    let tick = text.lines().position(|l| l.trim().starts_with("signal tick")).unwrap();
    assert!(decl > tick && decl < text.lines().position(|l| l.trim() == "begin").unwrap(), "{text}");
    assert!(text.contains("q_o => fifo_level"), "{text}");
    // a name declared already: nothing offered; an input: with the generic put in
    app.cur.row = row_of(&app, "d_i");
    app.cur.field = 1;
    key(&mut app, KeyCode::Char('s'));
    typ(&mut app, "tick");
    assert!(!items(&app).iter().any(|(_, d)| d.starts_with("＋")), "{:?}", items(&app));
    typ(&mut app, "er");
    assert_eq!(items(&app).last().map(|i| i.1.clone()).as_deref(), Some("＋ new signal : std_logic_vector(11 downto 0)"));
    key(&mut app, KeyCode::Esc);
    // a generic: a constant of the generic's type, with its default
    app.cur.row = row_of(&app, "WIDTH");
    app.cur.field = 1;
    key(&mut app, KeyCode::Char('c'));
    typ(&mut app, "BUS_W");
    assert_eq!(items(&app).last().cloned(), Some(("BUS_W".to_string(), "＋ new constant : natural := 24".to_string())), "{:?}", items(&app));
    let sel = items(&app).len() - 1;
    app.popup.as_mut().unwrap().sel = sel;
    key(&mut app, KeyCode::Enter);
    assert_eq!(app.mode, crate::app::Mode::Normal);
    assert_eq!(app.cur.row, row_of(&app, "WIDTH"));
    let text = app.compiled.text.clone();
    let squash = |l: &str| l.split_whitespace().collect::<Vec<_>>().join(" ");
    let c = text.lines().position(|l| squash(l) == "constant BUS_W : natural := 24;").expect(&text);
    let first_sig = text.lines().position(|l| l.trim().starts_with("signal ")).unwrap();
    assert!(c < first_sig, "constants before the signals: {text}");
    assert!(text.contains("WIDTH => BUS_W"), "{text}");
    // an all-capitals name on a port: a constant, with a value of its type
    app.cur.row = row_of(&app, "d_i");
    app.cur.field = 1;
    key(&mut app, KeyCode::Char('c'));
    typ(&mut app, "IDLE_WORD");
    assert_eq!(items(&app).last().map(|i| i.1.clone()).as_deref(), Some("＋ new constant : std_logic_vector(11 downto 0) := (others => '0')"), "{:?}", items(&app));
    let sel = items(&app).len() - 1;
    app.popup.as_mut().unwrap().sel = sel;
    key(&mut app, KeyCode::Enter);
    assert_eq!(app.mode, crate::app::Mode::Normal);
    assert!(app.compiled.text.lines().any(|l| squash(l) == "constant IDLE_WORD : std_logic_vector(11 downto 0) := (others => '0');"), "{}", app.compiled.text);
    // capitals on an output: still a signal (a constant can't be written)
    app.cur.row = row_of(&app, "q_o");
    app.cur.field = 1;
    key(&mut app, KeyCode::Char('c'));
    typ(&mut app, "LEVEL");
    assert!(items(&app).last().map(|i| i.1.starts_with("＋ new signal")).unwrap_or(false), "{:?}", items(&app));
    key(&mut app, KeyCode::Esc);
}

#[test]
fn new_instances_go_where_the_cursor_is() {
    let root = fixture("instat");
    let mut app = App::new(Some(root.join("src/top.vhd").display().to_string()));
    // the cursor on a port map line of u_blink: the new instance right after u_blink
    let r = app.rows.iter().position(|r| matches!(&app.doc.node(&r.path).kind, crate::doc::NodeKind::Block(b) if b.tpl == "assoc" && b.fields[0] == "led_o")).unwrap();
    app.cur.row = r;
    typ(&mut app, " ai");
    assert_eq!(app.mode, crate::app::Mode::Insert);
    typ(&mut app, "u_new\x1b");
    let t = app.compiled.text.clone();
    let blink = t.find("u_blink").unwrap();
    let new = t.find("u_new").expect(&t);
    let cnt = t.find("u_cnt").unwrap();
    assert!(blink < new && new < cnt, "after u_blink, before the rest: {t}");
    let before = &t[..new];
    assert!(before.trim_end_matches(' ').ends_with(");\n\n"), "a blank line after u_blink: {t}");
}

#[test]
fn code_actions_on_port_map_lines() {
    let root = fixture("mapactions");
    std::fs::write(root.join("src/sub.vhd"), "library ieee;\nuse ieee.std_logic_1164.all;\nuse ieee.numeric_std.all;\n\nentity sub is\n  generic (WIDTH : natural := 8);\n  port (\n    d_i   : in  std_logic_vector(WIDTH - 1 downto 0);\n    n_i   : in  unsigned(3 downto 0);\n    en_i  : in  std_logic;\n    q_o   : out std_logic_vector(WIDTH - 1 downto 0);\n    v_o   : out std_logic\n  );\nend entity sub;\n\narchitecture rtl of sub is\nbegin\nend architecture rtl;\n").unwrap();
    let top = std::fs::read_to_string(root.join("src/top.vhd")).unwrap();
    let top = top.replace("  signal tick : std_logic;", "  signal tick : std_logic;\n  signal cnt_u : unsigned(11 downto 0);\n  signal k : integer;");
    let top = top.replace("  lvds_o <= tick;", "  u_sub : entity work.sub\n    generic map (WIDTH => 12)\n    port map (d_i => cnt_u, n_i => k, en_i => , q_o => , v_o => tick and tick);\n  lvds_o <= tick;");
    std::fs::write(root.join("src/top.vhd"), &top).unwrap();
    let mut app = App::new(Some(root.join("src/top.vhd").display().to_string()));
    let row_of = |app: &App, formal: &str| app.rows.iter().position(|r| matches!(&app.doc.node(&r.path).kind, crate::doc::NodeKind::Block(b) if b.tpl == "assoc" && b.fields[0] == formal)).unwrap();
    let actions = |app: &mut App, formal: &str| -> Vec<String> {
        app.cur.row = row_of(app, formal);
        app.cur.field = 1;
        typ(app, " ca");
        let v = app.picker.as_ref().map(|p| p.items.iter().map(|i| i.label.clone()).collect()).unwrap_or_default();
        key(app, KeyCode::Esc);
        v
    };
    // a signal of another type into an input: converted (width from this instance)
    assert_eq!(actions(&mut app, "d_i"), vec!["std_logic_vector(cnt_u)"]);
    assert_eq!(actions(&mut app, "n_i"), vec!["to_unsigned(k, 4)"]);
    // nothing connected: a value / open, or a new signal named after the port
    assert_eq!(actions(&mut app, "en_i"), vec!["'0'", "connect a new signal en_s"]);
    assert_eq!(actions(&mut app, "q_o"), vec!["open", "connect a new signal q_s"]);
    // an expression on an output
    assert_eq!(actions(&mut app, "v_o"), vec!["open", "connect a new signal v_s"]);
    // the right type already: nothing
    let r = app.rows.iter().position(|r| matches!(&app.doc.node(&r.path).kind, crate::doc::NodeKind::Block(b) if b.tpl == "assoc" && b.fields[0] == "tick_o")).unwrap();
    app.cur.row = r;
    typ(&mut app, " ca");
    assert!(app.picker.is_none() && app.msg.as_ref().unwrap().0.contains("no code actions"));
    // ␣ca, take "connect a new signal q_s": connected and declared with the port's type
    app.cur.row = row_of(&app, "q_o");
    app.cur.field = 1;
    typ(&mut app, " ca");
    let k = app.picker.as_ref().unwrap().items.iter().position(|i| i.label.starts_with("connect")).unwrap();
    for _ in 0..k {
        key(&mut app, KeyCode::Down);
    }
    key(&mut app, KeyCode::Enter);
    let t = app.compiled.text.clone();
    assert!(t.contains("q_o  => q_s") || t.contains("q_o => q_s"), "{t}");
    assert!(t.lines().any(|l| l.split_whitespace().collect::<Vec<_>>().join(" ") == "signal q_s : std_logic_vector(11 downto 0);"), "{t}");
    assert_eq!(app.mode, crate::app::Mode::Normal);
    assert_eq!(app.cur.row, row_of(&app, "q_o"));
}

#[test]
fn map_line_arithmetic_on_a_vector() {
    let root = fixture("maparith");
    std::fs::write(root.join("src/sub.vhd"), "library ieee;\nuse ieee.std_logic_1164.all;\n\nentity sub is\n  port (\n    a_i : in std_logic_vector(7 downto 0);\n    q_o : out std_logic\n  );\nend entity sub;\n\narchitecture rtl of sub is\nbegin\n  q_o <= a_i(0);\nend architecture rtl;\n").unwrap();
    let top = TOP
        .replace("  signal tick : std_logic;", "  signal tick : std_logic;\n  constant START_ADDRESS : std_logic_vector(7 downto 0) := x\"00\";")
        .replace("  lvds_o <= tick;", "  u_sub : entity work.sub\n    port map (a_i => START_ADDRESS + 1, q_o => open);\n  lvds_o <= tick;");
    std::fs::write(root.join("src/top.vhd"), &top).unwrap();
    let mut app = App::new(Some(root.join("src/top.vhd").display().to_string()));
    let _ = app.ws.index();
    app.cur.row = app.rows.iter().position(|r| matches!(&app.doc.node(&r.path).kind, crate::doc::NodeKind::Block(b) if b.tpl == "assoc" && b.fields[0] == "a_i")).unwrap();
    app.cur.field = 1;
    let labels: Vec<String> = app.code_actions().into_iter().map(|a| a.label).collect();
    assert_eq!(labels, vec!["std_logic_vector(unsigned(START_ADDRESS) + 1)", "std_logic_vector(signed(START_ADDRESS) + 1)"]);
}

#[test]
fn instance_ports_come_grouped_and_refresh_keeps_actuals() {
    let dir = temp().join(format!("blox_grp_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let src = "library ieee;\nuse ieee.std_logic_1164.all;\n\nentity sub is\n  port (\n    -- clocks\n    clk_i : in std_logic;\n\n    -- data\n    d_i : in std_logic;\n    q_o : out std_logic\n  );\nend entity sub;\n\narchitecture rtl of sub is\nbegin\nend architecture rtl;\n\nentity top is\nend entity top;\n\narchitecture rtl of top is\n  signal s : std_logic;\nbegin\n  u : entity work.sub\n    port map (\n      clk_i => s\n    );\nend architecture rtl;\n";
    let f = dir.join("g.vhd");
    std::fs::write(&f, src).unwrap();
    let mut app = App::new(Some(f.display().to_string()));
    let inst = |app: &App| app.rows.iter().find(|r| r.kind == crate::doc::RowKind::Header && app.doc.node(&r.path).tpl().map(|t| t.id) == Some("instance")).map(|r| r.path.clone()).unwrap();
    // refresh: the actual stays, the other ports come, in their groups
    let p = inst(&app);
    assert!(app.refresh_instance(&p));
    let t = app.compiled.text.clone();
    assert!(t.contains("clk_i => s") || t.contains("clk_i  => s"), "{t}");
    assert!(t.contains("      -- clocks") && t.contains("      -- data"), "{t}");
    assert!(t.contains("q_o") && t.contains("d_i"), "{t}");
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn an_empty_actual_offers_the_signals_that_fit() {
    let root = fixture("actuals");
    let top = std::fs::read_to_string(root.join("src/top.vhd")).unwrap();
    let top = top.replace("  signal tick : std_logic;", "  signal tick : std_logic;\n  signal rst50n : std_logic;\n  signal rst100n : std_logic;\n  signal clk100 : std_logic;\n  signal wide_s : std_logic_vector(3 downto 0);");
    std::fs::write(root.join("src/top.vhd"), &top).unwrap();
    let mut app = App::new(Some(root.join("src/top.vhd").display().to_string()));
    let row = app.rows.iter().rposition(|r| matches!(&app.doc.node(&r.path).kind, crate::doc::NodeKind::Block(b) if b.tpl == "assoc" && b.fields[0] == "clk_i")).unwrap();
    app.cur.row = row;
    app.cur.field = 1;
    key(&mut app, KeyCode::Char('s'));
    let items = |app: &App| app.popup.as_ref().map(|p| p.items.iter().map(|i| i.0.clone()).collect::<Vec<_>>()).unwrap_or_default();
    // nothing typed: the std_logic names here, most like `clk` first; not the vector
    let it = items(&app);
    assert_eq!(&it[..2], &["clk_i".to_string(), "clk100".to_string()], "{it:?}");
    assert!(it.contains(&"rst100n".to_string()) && !it.contains(&"wide_s".to_string()), "{it:?}");
    // typed: the names that start with it, then those with it further in
    typ(&mut app, "10");
    let it = items(&app);
    assert!(it.contains(&"clk100".to_string()) && it.contains(&"rst100n".to_string()) && !it.contains(&"rst50n".to_string()), "{it:?}");
}

#[test]
fn a_new_name_on_a_statement_row_can_be_declared() {
    let dir = temp().join(format!("blox_newname_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let f = dir.join("n.vhd");
    std::fs::write(&f, "library ieee;\nuse ieee.std_logic_1164.all;\n\nentity n is\n  port (\n    clk : in std_logic\n  );\nend entity n;\n\narchitecture rtl of n is\n  signal a : std_logic;\nbegin\n  p : process (clk)\n  begin\n    a <= clk;\n  end process p;\nend architecture rtl;\n").unwrap();
    let mut app = App::new(Some(f.display().to_string()));
    let row = app.rows.iter().position(|r| matches!(&app.doc.node(&r.path).kind, crate::doc::NodeKind::Block(b) if b.tpl == "assign" && b.fields[0] == "a")).unwrap();
    app.cur.row = row;
    key(&mut app, KeyCode::Char('o'));
    typ(&mut app, "cnt_v");
    let items = app.popup.as_ref().map(|p| p.items.clone()).unwrap_or_default();
    let k = items.iter().position(|(_, d)| d.starts_with("＋ new variable")).unwrap_or_else(|| panic!("{items:?}"));
    assert!(items.iter().any(|(_, d)| d.starts_with("＋ new signal")), "{items:?}");
    app.popup.as_mut().unwrap().sel = k;
    key(&mut app, KeyCode::Enter);
    let text = app.compiled.text.clone();
    assert!(text.contains("  variable cnt_v : std_logic;\n  begin"), "{text}");
    assert!(text.contains("cnt_v :="), "{text}");
    // a signal: in the architecture
    key(&mut app, KeyCode::Esc);
    key(&mut app, KeyCode::Char('o'));
    typ(&mut app, "done_s");
    let items = app.popup.as_ref().map(|p| p.items.clone()).unwrap_or_default();
    let k = items.iter().position(|(_, d)| d.starts_with("＋ new signal")).unwrap_or_else(|| panic!("{items:?}"));
    app.popup.as_mut().unwrap().sel = k;
    key(&mut app, KeyCode::Enter);
    let text = app.compiled.text.clone();
    assert!(text.contains("signal a      : std_logic;\n  signal done_s : std_logic;") || text.contains("signal done_s : std_logic;"), "{text}");
    assert!(text.contains("done_s <="), "{text}");
    std::fs::remove_dir_all(&dir).ok();
}

/// A component's instance is helped as an entity's is: the map filled in, its
/// ports, new signals, what a port is, where it is declared.
#[test]
fn a_component_instance_has_the_same_help() {
    let src = "entity top is
end entity top;

architecture rtl of top is
  component DELAY is
    generic (
      N : natural := 4
    );
    port (
      -- what comes in
      A : in  std_logic_vector(N - 1 downto 0);
      Z : out std_logic
    );
  end component DELAY;
  signal s : std_logic;
begin
  s <= '1';
end architecture rtl;
";
    let open = || {
        let mut app = fresh();
        app.doc.root = crate::import::import(src);
        app.file = Some("/x/top.vhd".into());
        app.force_refresh();
        key(&mut app, KeyCode::Esc);
        app.ws.set_live(Path::new("/x/top.vhd"), src);
        let _ = app.ws.index();
        app.cur = crate::app::Cursor { row: app.rows.iter().rposition(|r| app.doc.node(&r.path).tpl().is_some_and(|t| t.id == "assign")).unwrap(), ..Default::default() };
        app
    };
    for typed in ["ou : DELAY", "ou : component del"] {
        let mut app = open();
        typ(&mut app, typed);
        if typed.contains("component") {
            let p = app.popup.as_ref().expect("the components");
            assert_eq!(p.items, [("DELAY".to_string(), "component · 2 ports".to_string())]);
            key(&mut app, KeyCode::Enter);
        }
        key(&mut app, KeyCode::Enter);
        let t = &app.compiled.text;
        assert!(t.contains("generic map (\n      N => 4\n    )\n    port map (\n      -- what comes in\n      A => ,\n      Z => \n"), "{t}");
        // on the port, with a new signal for it
        key(&mut app, KeyCode::Esc);
        app.cur.row = app.rows.iter().position(|r| matches!(&app.doc.node(&r.path).kind, crate::doc::NodeKind::Block(b) if b.tpl == "assoc" && b.fields[0] == "A")).unwrap();
        app.cur.field = 1;
        let (formal, doc, what) = app.map_line_doc().expect("a map line");
        assert_eq!((formal.as_str(), doc.as_deref(), what.as_str()), ("A", Some("what comes in"), "in std_logic_vector(n-1 downto 0)"), "{typed}");
        assert!(app.new_signal_items().iter().any(|(n, d)| n == "a_s" && d == "＋ new signal : std_logic_vector(3 downto 0)"), "{:?}", app.new_signal_items());
        app.goto_instance();
        assert!(app.compiled.lines[app.compiled.map[&app.rows[app.cur.row].id].header as usize].trim().starts_with("A : in"), "{:?}", app.msg);
    }
}

/// `packet_s.`: also when its record is in a package of the project.
#[test]
fn elements_of_a_record_in_a_package() {
    let mut app = fresh();
    let pkg = "library ieee;
use ieee.std_logic_1164.all;

package defs is
  type cfg_t is record
    Enable_o : std_logic;
    level : std_logic_vector(3 downto 0);
  end record cfg_t;
  type chan_t is record
    cfg : cfg_t;
    valid, last : std_logic;
  end record chan_t;
  type chans_t is array (0 to 3) of chan_t;
end package defs;
";
    app.ws.set_live(Path::new("/x/defs.vhd"), pkg);
    typ(&mut app, "use work.defs.all;\nentity e is\nend entity;\narchitecture a of e is\nsignal c : chan_t;\nsignal all_s : chans_t;\nsignal s : std_logic;\nbegin\n");
    let text = app.compiled.text.clone();
    app.ws.set_live(Path::new("/x/e.vhd"), &text);
    let _ = app.ws.index();
    let items = |app: &App| app.popup.as_ref().map(|p| p.items.iter().map(|(l, d)| format!("{l} {d}")).collect::<Vec<_>>()).unwrap_or_default();
    typ(&mut app, "s <= c.");
    assert_eq!(items(&app), ["cfg cfg_t", "valid std_logic", "last std_logic"]);
    typ(&mut app, "l");
    assert_eq!(items(&app), ["last std_logic"]);
    key(&mut app, KeyCode::Backspace);
    typ(&mut app, "cfg.");
    assert_eq!(items(&app), ["Enable_o std_logic", "level std_logic_vector(3 downto 0)"]);
    key(&mut app, KeyCode::Tab);
    typ(&mut app, " and all_s(2).va");
    assert_eq!(items(&app), ["valid std_logic"]);
    key(&mut app, KeyCode::Tab);
    typ(&mut app, ";");
    assert!(app.compiled.text.contains("s <= c.cfg.Enable_o and all_s(2).valid;"), "{}", app.compiled.text);
}
