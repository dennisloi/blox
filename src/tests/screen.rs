//! What is drawn: cards, key hints, the light theme.

use super::*;

#[test]
fn screens_render() {
    let root = fixture("screens");
    let f = root.join("constraints/top.lpf");
    let mut app = App::new(Some(f.display().to_string()));
    let s = screen(&mut app, 150, 40);
    assert!(!s.contains("LPF · as saved"), "the output is off by default");
    cmd(&mut app, "output");
    let s = screen(&mut app, 150, 40);
    assert!(s.contains("LPF · as saved"), "{s}");
    assert!(s.contains("LOCATE"), "{s}");
    // explorer with the project, log pane with a task
    cmd(&mut app, "Ex");
    app.start_task(crate::tasks::Spec { name: "echo".into(), kind: crate::tasks::Kind::Other, cmd: "echo hello from the task".into(), cwd: root.clone(), env: vec![], before: None, then: None });
    let t0 = std::time::Instant::now();
    while app.tasks.running().is_some() && t0.elapsed().as_secs() < 10 {
        app.poll_background();
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    app.poll_background();
    let s = screen(&mut app, 150, 40);
    assert!(s.contains("hello from the task"), "{s}");
    assert!(s.contains("▶ echo"), "{s}");
    assert!(s.contains("top"), "{s}");
    // pickers
    cmd(&mut app, "problems");
    let s = screen(&mut app, 150, 40);
    assert!(s.contains("problems"), "{s}");
    key(&mut app, KeyCode::Esc);
    cmd(&mut app, "hier");
    let s = screen(&mut app, 150, 40);
    assert!(s.contains("u_blink") && s.contains("gen_ch[0..1].u_cnt"), "{s}");
    key(&mut app, KeyCode::Esc);
    // a waveform
    let mut w = crate::wave::WaveData { signals: vec![("cnt".into(), 8), ("pulse".into(), 1)], ..Default::default() };
    for t in 0..300u64 {
        w.samples.push(crate::wave::Sample { t, seg: 0, trig: t == 100, v: vec![(t / 7) as u128 & 0xff, (t % 5 == 0) as u128] });
    }
    let w2 = w.clone();
    app.open_wave(w);
    let s = screen(&mut app, 150, 40);
    assert!(s.contains("▼") && s.contains("pulse") && s.contains("┌"), "{s}");
    for k in ['-', '-', '-', 'L', 'n', 'r', '+', '+', 'j', 't'] {
        key(&mut app, KeyCode::Char(k));
        screen(&mut app, 150, 40);
    }
    assert_eq!(app.wave.as_ref().map(|w| (w.cursor, w.sel)), Some((100, 1)));
    key(&mut app, KeyCode::Char('q'));
    assert!(app.wave.is_none());
    // back to the code and again: :wave opens it as it was closed
    key(&mut app, KeyCode::Char('j'));
    let zoom = app.wave_kept.as_ref().map(|w| (w.zoom, w.radixes.clone()));
    cmd(&mut app, "wave");
    assert_eq!(app.wave.as_ref().map(|w| (w.cursor, w.sel)), Some((100, 1)));
    assert_eq!(app.wave.as_ref().map(|w| (w.zoom, w.radixes.clone())), zoom);
    assert!(app.wave_kept.is_none());
    key(&mut app, KeyCode::Char('q'));
    // no samples yet: the signals, and nothing to move over
    app.open_wave(crate::wave::WaveData { signals: w2.signals.clone(), ..Default::default() });
    let s = screen(&mut app, 150, 40);
    assert!(app.msg.as_ref().is_some_and(|m| m.0.contains("no samples")) || s.contains("no samples"), "{s}");
    for k in ['h', 'l', '$', 'n', '+', 'j', 'q'] {
        key(&mut app, KeyCode::Char(k));
        screen(&mut app, 150, 40);
    }
    // tiny terminal: nothing panics
    screen(&mut app, 20, 8);
}

#[test]
fn star_and_same_word() {
    let root = fixture("star");
    let mut app = App::new(Some(root.join("modules/blinky/hdl/blinky.vhd").display().to_string()));
    let r = find_row(&app, &|b| b.tpl == "signal");
    app.cur.row = r;
    app.cur.field = 0;
    assert_eq!(app.word_under_cursor().as_deref(), Some("cnt"));
    key(&mut app, KeyCode::Char('*'));
    assert!(app.cur.row > r);
    assert!(app.field_text(app.cur.row, app.cur.field).unwrap().contains("cnt"));
    let s = screen(&mut app, 150, 40);
    assert!(s.contains("cnt"));
    // keywords are not words to search
    let r = find_row(&app, &|b| b.tpl == "library");
    app.cur.row = r;
    app.cur.field = 0;
    assert_eq!(app.word_under_cursor().as_deref(), Some("ieee"));
}

#[test]
fn block_mode_fills_blocks_and_skips_fixed_rows() {
    let mut app = App::new(Some(units_file("blocks").display().to_string()));
    let kinds = |app: &App| app.rows.iter().map(|r| r.kind).collect::<Vec<_>>();
    let ent = app.rows.iter().position(|r| r.kind == crate::doc::RowKind::Header && matches!(&app.doc.node(&r.path).kind, crate::doc::NodeKind::Block(b) if b.tpl == "entity" && b.fields[0] == "foo")).unwrap();
    // off: j stops on `port (` (after the empty generics row)
    let reaches_open = |app: &mut App| {
        app.cur.row = ent;
        (0..4).any(|_| {
            key(app, KeyCode::Char('j'));
            app.rows[app.cur.row].kind == crate::doc::RowKind::Open(1)
        })
    };
    assert!(reaches_open(&mut app), "{:?}", kinds(&app));
    cmd(&mut app, "blocks on");
    assert!(app.blocks);
    // on: never on a fixed row, whatever moves the cursor
    assert!(app.row_stops(app.cur.row), "snapped off `port (`");
    app.cur.row = ent;
    let mut seen = Vec::new();
    for _ in 0..12 {
        key(&mut app, KeyCode::Char('j'));
        seen.push(app.cur.row);
    }
    assert!(seen.iter().all(|&r| app.row_stops(r)), "{:?}", seen.iter().map(|&r| app.rows[r].kind).collect::<Vec<_>>());
    // the ports and the statement are still reached
    let tpl_at = |app: &App, r: usize| app.doc.node(&app.rows[r].path).tpl().map(|t| t.id).unwrap_or("raw");
    assert!(seen.iter().any(|&r| tpl_at(&app, r) == "port"), "a port row");
    assert!(seen.iter().any(|&r| app.rows[r].kind == crate::doc::RowKind::Header && tpl_at(&app, r) == "architecture"), "the architecture");
    // and back up
    for _ in 0..12 {
        key(&mut app, KeyCode::Char('k'));
        assert!(app.row_stops(app.cur.row));
    }
    // G / a search land on an editable row too
    key(&mut app, KeyCode::Char('G'));
    assert!(app.row_stops(app.cur.row), "{:?}", app.rows[app.cur.row].kind);
    // the look: `port (` is a `ports` label in the entity's colour, the gutter not;
    // no `);`, no `end entity …;`
    let mut term = ratatui::Terminal::new(ratatui::backend::TestBackend::new(120, 40)).unwrap();
    app.cur.row = ent;
    term.draw(|f| crate::ui::draw(f, &mut app)).unwrap();
    let buf = term.backend().buffer().clone();
    let text = |y: u16| (0..120u16).map(|x| buf[(x, y)].symbol().to_string()).collect::<String>();
    let y = (0..40u16).find(|&y| text(y).contains("ports")).expect("the ports label");
    let x = text(y).find("ports").map(|b| text(y)[..b].chars().count() as u16).unwrap();
    let ratatui::style::Color::Rgb(r, g, b) = buf[(x, y)].bg else { panic!("rgb") };
    assert!(r > g && b > g, "the entity's magenta, dark: {:?}", buf[(x, y)].bg);
    assert_ne!(buf[(1, y)].bg, buf[(x, y)].bg, "the gutter keeps the background");
    assert!(!(0..40u16).any(|y| text(y).contains("end entity foo") || text(y).trim_matches(|c: char| c == '│' || c == ' ' || c.is_ascii_digit() || c == '▌').starts_with(");")), "no closing rows");
    // without the cards (no command turns them off now: `:blocks off` is plain
    // text), j stops on `port (` again
    app.blocks = false;
    assert!(reaches_open(&mut app));
}

#[test]
fn long_field_values_are_cut_on_screen() {
    let rom: Vec<String> = (0..128).rev().map(|k| format!("{k} => x\"{:02X}\"", (k * 37) % 256)).collect();
    let rom = rom.join(", ");
    // a parsed instance (a field), and one blox keeps as raw text (no port map)
    for (name, ports) in [("field", "\n    port map (clk => clk)"), ("raw", "")] {
        let dir = temp().join(format!("blox-long-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let src = format!("library ieee;\nuse ieee.std_logic_1164.all;\n\nentity t is\n  port (clk : in std_logic);\nend entity t;\n\narchitecture rtl of t is\nbegin\n  u_rom : entity work.rom\n    generic map (\n      rom_content => ( {rom} )\n    ){ports};\nend architecture rtl;\n");
        let f = dir.join("t.vhd");
        std::fs::write(&f, &src).unwrap();
        let mut app = App::new(Some(f.display().to_string()));
        let has = |app: &App, r: &crate::doc::Row| match &app.doc.node(&r.path).kind {
            crate::doc::NodeKind::Block(b) => b.fields.iter().any(|x| x.contains("127 => x")),
            crate::doc::NodeKind::Raw(t) => t.contains("127 => x"),
        };
        let row = app.rows.iter().position(|r| r.kind == crate::doc::RowKind::Header && has(&app, r)).expect("the rom row");
        assert_eq!(matches!(app.doc.node(&app.rows[row].path).kind, crate::doc::NodeKind::Raw(_)), name == "raw");
        // off the cursor: a summary on the row, the elements in a grid under it
        let s = screen(&mut app, 120, 30);
        let line = s.lines().find(|l| l.contains("rom_content")).unwrap();
        assert!(line.contains("( 128 elements ↓ )") && line.contains("␣ce edits"), "{name}: {line}");
        // on it: the part around the cursor
        app.cur.row = row;
        let fi = (0..app.nfields(row).max(1)).find(|&i| app.field_text(row, i).map(|t| t.len() > 500).unwrap_or(false)).unwrap();
        app.cur.field = fi;
        app.cur.ch = 700;
        let text = app.field_text(row, fi).unwrap().to_string();
        let around: String = text.chars().skip(700).take(6).collect();
        let s = screen(&mut app, 120, 30);
        let line = s.lines().find(|l| l.contains(&around)).unwrap_or_else(|| panic!("{name}: {around:?} on screen:\n{s}"));
        assert!(line.contains('…'), "{name}: {line}");
        // the VHDL keeps it whole
        assert!(app.compiled.text.contains(&rom), "{name}");
    }
}

#[test]
fn block_cards_badges_and_gaps() {
    let dir = temp().join(format!("blox-cards-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    // two processes with nothing between them
    let src = "library ieee;\nuse ieee.std_logic_1164.all;\n\nentity c is\n  port (clk : in std_logic; a, b : out std_logic);\nend entity c;\n\narchitecture rtl of c is\nbegin\n  p_a: process (clk) is\n  begin\n    a <= clk;\n  end process p_a;\n  p_b: process (clk) is\n  begin\n    b <= clk;\n  end process p_b;\nend architecture rtl;\n";
    let f = dir.join("c.vhd");
    std::fs::write(&f, src).unwrap();
    let mut app = App::new(Some(f.display().to_string()));
    let plain = screen(&mut app, 120, 40);
    cmd(&mut app, "blocks on");
    let s = screen(&mut app, 120, 40);
    // the kind as a badge instead of the keyword; a label keeps no `: `
    assert!(s.contains(" ENTITY   c") && s.contains(" ARCHITECTURE   rtl") && s.contains(" p_a  process  ( clk )"), "{s}");
    // syntax words gone from the bars: `is`, `then`
    assert!(!s.contains("rtl of c is") && !s.contains("p_a (clk) is"), "{s}");
    assert!(!s.contains("p_a : process"), "{s}");
    // a blank line between the two processes (none in the file), without a number
    let rows: Vec<&str> = s.lines().collect();
    assert!(!s.contains("end process"), "no end lines: {s}");
    let last_a = rows.iter().position(|l| l.contains("a  <=  clk")).unwrap();
    // (which holds p_a's closing line)
    assert!(rows[last_a + 1].trim_matches(|c: char| c == '│' || c == '▌' || c == ' ' || c == '\u{1FB82}').is_empty(), "a gap: {:?}", &rows[last_a..last_a + 3]);
    assert!(rows[last_a + 2].contains(" p_b  process  ( clk )"), "{:?}", &rows[last_a..last_a + 3]);
    assert!(plain.lines().position(|l| l.contains("end process p_a")).map(|i| plain.lines().nth(i + 1).unwrap_or("").contains("p_b")).unwrap_or(false), "no gap without block mode: {plain}");
    // the VHDL is untouched by the look
    let out: Vec<&str> = app.compiled.text.lines().collect();
    let k = out.iter().position(|l| l.contains("end process p_a")).unwrap();
    assert!(out[k + 1].contains("p_b"), "no blank line added to the file: {:?}", &out[k..k + 2]);
    // the cursor still never stops on a fixed row, down the whole file
    app.cur.row = 0;
    for _ in 0..40 {
        key(&mut app, KeyCode::Char('j'));
        assert!(app.row_stops(app.cur.row), "{:?}", app.rows[app.cur.row].kind);
    }
}

#[test]
fn block_bars_run_through_elsif() {
    let dir = temp().join(format!("blox-elsif-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let src = "library ieee;\nuse ieee.std_logic_1164.all;\n\nentity e is\n  port (clk, c : in std_logic; q : out std_logic);\nend entity e;\n\narchitecture rtl of e is\nbegin\n  p: process (clk) is\n  begin\n    if rising_edge(clk) then\n      if c = '1' then\n        q <= '0';\n      elsif c = '0' then\n        q <= '1';\n      end if;\n    end if;\n  end process p;\nend architecture rtl;\n";
    let f = dir.join("e.vhd");
    std::fs::write(&f, src).unwrap();
    let mut app = App::new(Some(f.display().to_string()));
    cmd(&mut app, "blocks on");
    let s = screen(&mut app, 120, 40);
    let rows: Vec<&str> = s.lines().collect();
    let a = rows.iter().position(|l| l.contains("q  <=  '0'")).unwrap();
    // straight from the if's body to its elsif: no blank line between
    assert!(rows[a + 1].contains("ELSIF"), "{:?}", &rows[a..a + 3]);
    // conditions without their parentheses on screen (they stay in the file)
    assert!(rows.iter().filter(|l| l.contains(" IF ") || l.contains("ELSIF")).all(|l| !l.contains("( ") && !l.contains(" )")), "{rows:?}");
    // the if's bar column has a mark on every line from the IF to the ELSIF's body
    // the badge is ` IF `: the bar is on its first cell
    let col = rows[a - 1].chars().position(|c| c == 'I').unwrap() - 1;
    for l in &rows[a..=a + 2] {
        let ch = l.chars().nth(col).unwrap_or(' ');
        assert!(ch == '▌' || ch == ' ' && l.contains("ELSIF"), "bar or badge at {col}: {l:?}");
    }
}

#[test]
fn block_cards_keep_their_size_while_scrolling() {
    let dir = temp().join(format!("blox-cardw-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut body = String::new();
    for i in 0..60 {
        body.push_str(&format!("    q{i} <= a;\n"));
    }
    body.push_str("    q_long_name_far_down_in_the_process <= a and a and a and a and a and a and a and a and a;\n");
    let decl: String = (0..60).map(|i| format!("  signal q{i} : std_logic;\n")).collect();
    let src = format!("library ieee;\nuse ieee.std_logic_1164.all;\n\nentity w is\n  port (a : in std_logic);\nend entity w;\n\narchitecture rtl of w is\n{decl}  signal q_long_name_far_down_in_the_process : std_logic;\nbegin\n  p : process (a) is\n  begin\n{body}  end process p;\nend architecture rtl;\n");
    let f = dir.join("w.vhd");
    std::fs::write(&f, src).unwrap();
    let mut app = App::new(Some(f.display().to_string()));
    cmd(&mut app, "blocks on");
    // the right edge of the PROCESS bar (its header tint), as drawn
    let edge = |app: &mut App| -> Option<u16> {
        let mut term = ratatui::Terminal::new(ratatui::backend::TestBackend::new(140, 40)).unwrap();
        term.draw(|f| crate::ui::draw(f, app)).unwrap();
        let buf = term.backend().buffer().clone();
        let y = (0..40u16).find(|&y| (0..140u16).map(|x| buf[(x, y)].symbol().to_string()).collect::<String>().contains(" process "))?;
        let bg = buf[(60, y)].bg;
        (0..140u16).rev().find(|&x| buf[(x, y)].bg == bg)
    };
    let p = app.rows.iter().position(|r| matches!(&app.doc.node(&r.path).kind, crate::doc::NodeKind::Block(b) if b.tpl == "process")).unwrap();
    // the header in view, the long line far below
    app.cur.row = p;
    key(&mut app, KeyCode::Char('j'));
    key(&mut app, KeyCode::Char('k'));
    let top = edge(&mut app).expect("the process bar");
    // a few rows down: the header still in view, the long line too now
    for _ in 0..20 {
        key(&mut app, KeyCode::Char('j'));
    }
    let lower = edge(&mut app);
    if let Some(lower) = lower {
        assert_eq!(top, lower, "the same width while scrolling");
    }
    // as wide as the long line far below needs
    let need = "q_long_name_far_down_in_the_process <= a and a and a and a and a and a and a and a and a;".chars().count() as u16;
    assert!(top > need, "{top} vs {need}");
}

#[test]
fn map_lines_show_the_port_comment() {
    use crate::app::portdoc::decl_doc;
    let root = fixture("portdoc");
    std::fs::write(root.join("src/sub.vhd"), "library ieee;\nuse ieee.std_logic_1164.all;\n\nentity sub is\n  generic (\n    DEPTH : natural := 16  -- words in the FIFO\n  );\n  port (\n    clk_i : in std_logic;  -- 125 MHz system clock\n    ----------------------\n    -- data in, one byte\n    -- per clock\n    d_i   : in std_logic_vector(7 downto 0);\n    en_i  : in std_logic := '1';\n    q_o   : out std_logic\n  );\nend entity sub;\n\narchitecture rtl of sub is\nbegin\n  q_o <= clk_i;\nend architecture rtl;\n").unwrap();
    let top = std::fs::read_to_string(root.join("src/top.vhd")).unwrap();
    let top = top.replace("  lvds_o <= tick;", "  u_sub : entity work.sub\n    generic map (DEPTH => 32)\n    port map (clk_i => clk_i, d_i => x\"00\");\n  lvds_o <= tick;");
    std::fs::write(root.join("src/top.vhd"), &top).unwrap();
    // the comment rules
    let text = std::fs::read_to_string(root.join("src/sub.vhd")).unwrap();
    assert_eq!(decl_doc(&text, 0, "clk_i").as_deref(), Some("125 MHz system clock"));
    assert_eq!(decl_doc(&text, 0, "d_i").as_deref(), Some("data in, one byte per clock"));
    assert_eq!(decl_doc(&text, 0, "q_o"), None);
    assert_eq!(decl_doc(&text, 0, "DEPTH").as_deref(), Some("words in the FIFO"));
    assert_eq!(decl_doc("port (a, b : in std_logic; -- two bits\n", 0, "b").as_deref(), Some("two bits"));
    use crate::app::portdoc::decl_default;
    assert_eq!(decl_default(&text, 0, "en_i").as_deref(), Some("'1'"));
    assert_eq!(decl_default(&text, 0, "d_i"), None);
    assert_eq!(decl_default("  v_i : in std_logic_vector(3 downto 0) := (others => '0'));  -- x\n", 0, "v_i").as_deref(), Some("(others => '0')"));
    let mut app = App::new(Some(root.join("src/top.vhd").display().to_string()));
    let row_of = |app: &App, formal: &str| app.rows.iter().position(|r| matches!(&app.doc.node(&r.path).kind, crate::doc::NodeKind::Block(b) if b.tpl == "assoc" && b.fields[0] == formal)).unwrap();
    // on the map line: the comment and the type, on that line only
    let want = row_of(&app, "d_i");
    app.cur.row = want - 1;
    key(&mut app, KeyCode::Char('j'));
    let s = screen(&mut app, 160, 40);
    let line = s.lines().find(|l| l.contains("d_i") && l.contains("=>")).unwrap();
    assert!(line.contains("ⓘ data in, one byte per clock · in std_logic_vector(7 downto 0)"), "{line}");
    assert!(!s.contains("125 MHz system clock"), "not on the other lines: {s}");
    key(&mut app, KeyCode::Char('k'));
    let s = screen(&mut app, 160, 40);
    assert!(s.contains("ⓘ 125 MHz system clock · in std_logic"), "{s}");
    // a generic map line
    app.cur.row = row_of(&app, "DEPTH") + 1;
    key(&mut app, KeyCode::Char('k'));
    assert_eq!(app.port_hint.as_ref().map(|h| h.1.as_str()), Some("ⓘ words in the FIFO · generic := 16"));
    // elsewhere: nothing
    app.cur.row = 0;
    key(&mut app, KeyCode::Char('j'));
    assert!(app.port_hint.is_none());
    // the suggestions say it too
    app.cur.row = row_of(&app, "d_i");
    key(&mut app, KeyCode::Char('o'));
    let items = app.popup.as_ref().expect("q_o is free").items.clone();
    assert_eq!(items, vec![("en_i".to_string(), "in std_logic := '1'".to_string()), ("q_o".to_string(), "out std_logic".to_string())], "no comment: the type, and the default");
    key(&mut app, KeyCode::Esc);
}

#[test]
fn map_groups_align_on_their_own() {
    let root = fixture("mapgroups");
    let mut app = App::new(Some(root.join("src/top.vhd").display().to_string()));
    let in_blink = |app: &App, r: &crate::doc::Row| r.path.len() >= 2 && matches!(&app.doc.node(&r.path[..r.path.len() - 1]).kind, crate::doc::NodeKind::Block(b) if b.tpl == "instance" && b.fields[0] == "u_blink");
    let assoc = |app: &App, formal: &str| app.rows.iter().position(|r| in_blink(app, r) && matches!(&app.doc.node(&r.path).kind, crate::doc::NodeKind::Block(b) if b.tpl == "assoc" && b.fields[0] == formal)).unwrap();
    let map_lines = |app: &App| app.compiled.text.lines().skip_while(|l| !l.contains("u_blink")).skip(1).take_while(|l| !l.trim_start().starts_with(");")).filter(|l| l.contains("=>") || l.contains("--") || l.trim().is_empty()).map(String::from).collect::<Vec<_>>();
    // one run: all three line up on the longest
    let lines = map_lines(&app);
    assert!(lines.iter().any(|l| l.ends_with("clk_i  => clk_i,")), "{lines:?}");
    // V on led_o and tick_o, ␣cg: a group above them
    app.cur.row = assoc(&app, "led_o");
    key(&mut app, KeyCode::Char('V'));
    key(&mut app, KeyCode::Char('j'));
    typ(&mut app, " cg");
    assert_eq!(app.mode, crate::app::Mode::Insert, "{:?}", app.msg);
    typ(&mut app, "spi interface");
    key(&mut app, KeyCode::Esc);
    let lines = map_lines(&app);
    // a blank, the title, the group; the first line is a run of its own now
    let t: Vec<&str> = lines.iter().map(|l| l.trim()).collect();
    assert_eq!(t, vec!["WIDTH => 8", "clk_i => clk_i,", "", "-- spi interface", "led_o  => led_o,", "tick_o => tick"], "{lines:?}");
    // on screen: the title and the size of its group, each run aligned
    let s = screen(&mut app, 160, 40);
    assert!(s.contains("▾ spi interface") && !s.contains("2 lines"), "{s}");
    let at = |s: &str, w: &str| s.lines().find(|l| l.contains(w) && l.contains("=>")).map(|l| l.find("=>").unwrap()).unwrap();
    assert_eq!(at(&s, "led_o"), at(&s, "tick_o"));
    assert!(at(&s, "clk_i") < at(&s, "tick_o"), "its own run: {s}");
    // the file keeps it, and reads back the same
    cmd(&mut app, "w");
    let mut again = App::new(Some(root.join("src/top.vhd").display().to_string()));
    assert_eq!(map_lines(&again), lines);
    // not a map line: an error, nothing added
    again.cur.row = 0;
    typ(&mut again, " cg");
    assert_eq!(again.mode, crate::app::Mode::Normal);
    assert_eq!(map_lines(&again), lines);
}

#[test]
fn doxygen_headers_are_cards_in_block_mode() {
    let dir = temp().join(format!("blox-doxy-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let f = dir.join("d.vhd");
    std::fs::write(&f, "-- ----------------------------------------------------------\n-- @file   spi_interface.vhd\n-- @brief  Interface to the controller carrier\n-- @author Somebody\n-- \n-- @warning No warranties of any kind,\n-- express or implied.\n-- \n-- @details The `spi_interface` module:\n-- - **Normal Mode**: data.\n-- -----------------------------------------------------------\n\n-- a plain comment, @see nothing\nlibrary ieee;\nuse ieee.std_logic_1164.all;\n\nentity d is\n  port (clk_i : in std_logic);\nend entity d;\n").unwrap();
    let mut app = App::new(Some(f.display().to_string()));
    let before = screen(&mut app, 110, 30);
    assert!(!before.contains(" DOC "), "only in block mode");
    cmd(&mut app, "blocks on");
    let last = app.rows.len() - 1;
    app.cur.row = last;
    let s = screen(&mut app, 110, 30);
    assert!(s.contains(" DOC  spi_interface.vhd"), "{s}");
    assert!(s.contains("┃ brief   Interface to the controller carrier"), "{s}");
    assert!(s.contains("┃ warning No warranties of any kind,"), "{s}");
    assert!(s.contains("┃         express or implied."), "under the value: {s}");
    assert!(s.contains("┃ details The spi_interface module:"), "code without backticks: {s}");
    assert!(s.contains("┃         • Normal Mode: data."), "bullet, bold without stars: {s}");
    assert!(s.contains("╰────"), "{s}");
    assert!(s.contains("a plain comment, @see nothing"), "a lone tag is not a header: {s}");
    // the row being edited: as it is written
    app.cur.row = 2;
    let s = screen(&mut app, 110, 30);
    assert!(s.contains("@brief  Interface to the controller carrier"), "{s}");
    // the file is untouched
    cmd(&mut app, "w");
    assert!(std::fs::read_to_string(&f).unwrap().contains("-- @details The `spi_interface` module:"));
}

#[test]
fn clocked_process_is_two_branches_in_block_mode() {
    let dir = temp().join(format!("blox-seqif-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let f = dir.join("p.vhd");
    let src = "library ieee;\nuse ieee.std_logic_1164.all;\n\nentity p is\n  port (clk_i : in std_logic; rstn_i : in std_logic; a_i : in std_logic; q_o : out std_logic);\nend entity p;\n\narchitecture rtl of p is\n  signal q_s : std_logic;\nbegin\n  main : process (clk_i) is\n  begin\n    if rising_edge(clk_i) then\n      if (rstn_i = '0') then\n        q_s <= '0';\n      else\n        q_s <= a_i;\n      end if;\n    end if;\n  end process main;\n  hi : process (all) is\n  begin\n    if rising_edge(clk_i) then\n      if (rstn_i = '1') then\n        q_o <= '0';\n      else\n        q_o <= q_s;\n      end if;\n    end if;\n  end process hi;\nend architecture rtl;\n";
    std::fs::write(&f, src).unwrap();
    let mut app = App::new(Some(f.display().to_string()));
    let body = &src[src.find("  main :").unwrap()..];
    assert!(app.compiled.text.ends_with(body), "read as clocked processes, written back the same:\n{}", app.compiled.text);
    let tpls: Vec<&str> = app.rows.iter().filter_map(|r| app.doc.node(&r.path).tpl().map(|t| t.id)).filter(|t| t.starts_with("seqproc")).collect();
    assert!(tpls.contains(&"seqproc") && tpls.contains(&"seqproc_all"), "{tpls:?}");
    cmd(&mut app, "blocks on");
    let s = screen(&mut app, 110, 40);
    std::fs::remove_dir_all(&dir).ok();
    // the process holds the ifs: no IF / ELSE rows, the two branches by name
    assert!(!s.contains(" IF ") && !s.contains(" ELSE") && !s.contains("rising_edge"), "{s}");
    assert_eq!(s.lines().filter(|l| l.contains("reset") && !l.contains("process")).count(), 2, "{s}");
    assert_eq!(s.lines().filter(|l| l.contains("clocked")).count(), 2, "{s}");
    // the reset level is a field of the process
    assert!(s.contains("rstn_i") && s.contains("'1'"), "{s}");
    // the header names the clock, without `process (..)`
    let heads: Vec<&str> = s.lines().filter(|l| l.contains("sequential process")).collect();
    assert_eq!(heads.len(), 2, "{s}");
    assert!(heads.iter().all(|l| l.contains("clock") && l.contains("clk_i") && !l.contains("process (") && !l.contains('(')), "{heads:?}");
    // one bar for the process, not one per if: the statement sits two columns in
    let q = s.lines().find(|l| l.contains("q_s") && l.contains("a_i")).expect(&s);
    let r = s.lines().find(|l| l.contains("clocked")).unwrap();
    assert_eq!(q.matches('▌').count(), r.matches('▌').count(), "{s}");
}

#[test]
fn section_bar_stops_at_its_last_block() {
    let dir = temp().join(format!("blox_section_tail_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let f = dir.join("s.vhd");
    std::fs::write(
        &f,
        "entity s is\nend entity s;\n\narchitecture rtl of s is\n  signal a, b : bit;\nbegin\n\n  ----------\n  -- ONE --\n  ----------\n  a <= b;\n\n  ----------\n  -- TWO --\n  ----------\n  b <= a;\nend architecture rtl;\n",
    )
    .unwrap();
    let mut app = App::new(Some(f.display().to_string()));
    if !app.blocks {
        cmd(&mut app, "blocks on");
    }
    let s = screen(&mut app, 100, 30);
    let lines: Vec<&str> = s.lines().collect();
    let bars = |l: &str| l.matches('▌').count();
    // the blank row after `a <= b` has no section bar: one bar fewer
    let li = lines.iter().position(|l| l.contains("a ") && l.contains("<=")).expect(&s);
    assert_eq!(bars(lines[li + 1]) + 1, bars(lines[li]), "{s}");
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn entities_processes_and_instances_close_with_a_line() {
    let dir = temp().join(format!("blox_card_end_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let f = dir.join("c.vhd");
    std::fs::write(
        &f,
        "library ieee;\nuse ieee.std_logic_1164.all;\n\nentity c is\n  port (\n    clk : in std_logic;\n    q   : out std_logic\n  );\nend entity c;\n\narchitecture rtl of c is\n  signal a : std_logic;\nbegin\n  p : process (clk)\n  begin\n    if rising_edge(clk) then\n      a <= not a;\n    end if;\n  end process p;\n  q <= a;\n  u_x : entity work.x\n    port map (\n      a => a\n    );\nend architecture rtl;\n",
    )
    .unwrap();
    let mut app = App::new(Some(f.display().to_string()));
    cmd(&mut app, "blocks on");
    let s = screen(&mut app, 100, 30);
    std::fs::remove_dir_all(&dir).ok();
    let lines: Vec<&str> = s.lines().collect();
    let end = "\u{1FB82}";
    // one under the entity's last port, one under the process
    let q = lines.iter().position(|l| l.contains(" q ") && l.contains("out")).expect(&s);
    assert!(lines[q + 1].contains(end), "{s}");
    let a = lines.iter().position(|l| l.contains("not a")).expect(&s);
    assert!(lines[a + 1].contains(end), "{s}");
    // and one under the instance, the last block of the file
    let x = lines.iter().position(|l| l.contains("a  =>  a")).expect(&s);
    assert!(lines[x + 1].contains(end), "{s}");
    // the architecture's bar goes down to the instance's closing line
    assert!(lines[x + 1].contains("\u{1FB00}"), "{s}");
    assert_eq!(lines.iter().filter(|l| l.contains(end)).count(), 3, "{s}");
}

#[test]
fn map_groups_apart_on_screen() {
    let root = fixture("mapgroups");
    let f = root.join("src/g.vhd");
    std::fs::write(&f, "entity g is\nend entity g;\n\narchitecture rtl of g is\n  signal a, b, c, d : bit;\nbegin\n  u_x : entity work.x\n    port map (\n      -- First group\n      p => a,\n      q => b,\n      -- Second group\n      r => c,\n      s => d\n    );\nend architecture rtl;\n").unwrap();
    let mut app = App::new(Some(f.display().to_string()));
    cmd(&mut app, "blocks on");
    let s = screen(&mut app, 120, 40);
    let lines: Vec<&str> = s.lines().collect();
    let k = lines.iter().position(|l| l.contains("Second group")).expect(&s);
    // a blank line (bars only) before the second group, none in the file
    assert!(lines[k - 1].trim_matches(|c: char| c == '│' || c == '▌' || c == ' ').is_empty(), "{s}");
    assert!(app.compiled.text.contains("b,\n      -- Second group"), "{}", app.compiled.text);
}

#[test]
fn key_hints_pack_into_their_lines() {
    let text = "a one · b two · c three · d four · e five";
    // all fit: as written
    assert_eq!(crate::ui::pack_hints(text, 200, 1), vec![text.to_string()]);
    // two lines
    let two = crate::ui::pack_hints(text, 20, 2);
    assert!(two.len() <= 2 && two.iter().all(|l| l.chars().count() <= 20), "{two:?}");
    // not enough room: whole items, then the way to see the rest
    let one = crate::ui::pack_hints(text, 26, 1);
    assert_eq!(one.len(), 1);
    assert!(one[0].ends_with("? all keys") && one[0].chars().count() <= 26 && one[0].starts_with("a one"), "{one:?}");
}

/// The views at the window sizes people use: every hint line drawn whole
/// (the packed lines are on screen as they are), never cut at an edge.
#[test]
fn key_hints_never_overflow_at_any_window_size() {
    let root = fixture("hintsizes");
    let mut app = App::new(Some(root.join("src/top.vhd").display().to_string()));
    let mut w = crate::wave::WaveData { signals: vec![("cnt".into(), 8), ("pulse".into(), 1)], ..Default::default() };
    for t in 0..300u64 {
        w.samples.push(crate::wave::Sample { t, seg: 0, trig: t == 100, v: vec![(t / 7) as u128 & 0xff, (t % 5 == 0) as u128] });
    }
    for (cols, rows) in [(214u16, 56u16), (180, 50), (160, 40), (120, 30), (90, 30)] {
        // the waveform's own line, in its bottom border
        app.open_wave(w.clone());
        let s = screen(&mut app, cols, rows);
        let full = app.hints.get("waveform").cloned().expect("drawn");
        let line = crate::ui::pack_hints(&full, cols as usize - 4, 1).remove(0);
        assert!(s.contains(&line), "{cols}x{rows}: {line}\n{s}");
        // ? lists them all
        key(&mut app, KeyCode::Char('?'));
        let s = screen(&mut app, cols, rows);
        assert!(s.contains("waveform: keys") && s.contains("save .vcd"), "{cols}x{rows}\n{s}");
        key(&mut app, KeyCode::Char('x'));
        assert!(app.keys_popup.is_none());
        key(&mut app, KeyCode::Char('q'));
    }
}

#[test]
fn light_theme_turns_the_palette_over() {
    let root = fixture("light");
    let f = root.join("src/top.vhd");
    let mut app = App::new(Some(f.display().to_string()));
    cmd(&mut app, "theme light");
    assert!(app.light);
    let mut term = ratatui::Terminal::new(ratatui::backend::TestBackend::new(140, 40)).unwrap();
    term.draw(|f| crate::ui::draw(f, &mut app)).unwrap();
    let buf = term.backend().buffer().clone();
    let lum = |c: ratatui::style::Color| match c {
        ratatui::style::Color::Rgb(r, g, b) => (r as u32 * 299 + g as u32 * 587 + b as u32 * 114) / 1000,
        _ => 128,
    };
    // the editor's background is pale, its text dark
    let cell = &buf[(70, 20)];
    assert!(lum(cell.bg) > 200, "{:?}", cell.bg);
    let text = crate::ui::light_color(ratatui::style::Color::Rgb(0xc0, 0xca, 0xf5), true);
    assert!(lum(text) < 80, "the text is dark: {text:?}");
    let teal = crate::ui::light_color(ratatui::style::Color::Rgb(0x1a, 0xbc, 0x9c), true);
    assert!(lum(teal) < 110, "an accent stays readable: {teal:?}");
    cmd(&mut app, "theme");
    assert!(!app.light);
    let _ = std::fs::remove_dir_all(&root);
}
