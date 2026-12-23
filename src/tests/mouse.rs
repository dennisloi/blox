//! Clicks, drags and the wheel.

use super::*;

#[test]
fn mouse_click_moves_cursor() {
    use ratatui::crossterm::event::{MouseButton, MouseEvent, MouseEventKind};
    let mut app = App::new(None);
    render(&mut app);
    // click on the "rst" port name
    let (y, ri, fields) = app.click.rows.iter().find(|(_, ri, _)| app.field_text(*ri, 0) == Some("rst")).cloned().unwrap();
    let (x0, f) = fields.iter().find(|s| s.field == 2).map(|s| (s.from as u16, s.field)).unwrap();
    app.on_mouse(MouseEvent { kind: MouseEventKind::Down(MouseButton::Left), column: x0 + 1, row: y, modifiers: KeyModifiers::NONE });
    assert_eq!((app.cur.row, app.cur.field), (ri, f));
    // click in the output pane on `end architecture rtl;`
    render(&mut app);
    let line = app.compiled.lines.iter().position(|l| l == "end architecture rtl;").unwrap();
    let o = app.click.output;
    let y = o.y + (line - app.click.out_scroll) as u16;
    if y < o.y + o.height {
        app.on_mouse(MouseEvent { kind: MouseEventKind::Down(MouseButton::Left), column: o.x + 8, row: y, modifiers: KeyModifiers::NONE });
        assert_eq!(app.rows[app.cur.row].kind, crate::doc::RowKind::Footer);
    }
}

#[test]
fn mouse_drag_selects_rows_and_output() {
    use ratatui::crossterm::event::{MouseButton, MouseEvent, MouseEventKind};
    let mut app = App::new(None);
    app.show_output = true;
    render(&mut app);
    let ev = |kind, column, row| MouseEvent { kind, column, row, modifiers: KeyModifiers::NONE };
    let r = app.click.rows.clone();
    let (y0, r0, _) = r.iter().find(|(_, ri, _)| app.field_text(*ri, 0) == Some("clk")).cloned().unwrap();
    app.on_mouse(ev(MouseEventKind::Down(MouseButton::Left), 20, y0));
    app.on_mouse(ev(MouseEventKind::Drag(MouseButton::Left), 20, y0 + 2));
    app.on_mouse(ev(MouseEventKind::Up(MouseButton::Left), 20, y0 + 2));
    assert_eq!(app.mode, Mode::Visual);
    assert_eq!(app.visual_range(), Some((r0, r0 + 2)));
    // output pane
    render(&mut app);
    let o = app.click.output;
    app.on_mouse(ev(MouseEventKind::Down(MouseButton::Left), o.x + 5, o.y + 1));
    app.on_mouse(ev(MouseEventKind::Drag(MouseButton::Left), o.x + 5, o.y + 3));
    app.on_mouse(ev(MouseEventKind::Up(MouseButton::Left), o.x + 5, o.y + 3));
    let s = app.out_sel.unwrap();
    assert_eq!(s.1 - s.0, 2);
}

#[test]
fn wheel_scrolls_the_text_before_the_cursor() {
    use ratatui::crossterm::event::{MouseEvent, MouseEventKind};
    let root = fixture("wheel");
    let mut text = String::from("library ieee;\nuse ieee.std_logic_1164.all;\nentity top is\n  port (clk_i : in std_logic);\nend entity top;\narchitecture rtl of top is\n");
    for i in 0..80 {
        text.push_str(&format!("  signal s{i} : std_logic;\n"));
    }
    text.push_str("begin\nend architecture rtl;\n");
    std::fs::write(root.join("src/top.vhd"), text).unwrap();
    let mut app = App::new(Some(root.join("src/top.vhd").display().to_string()));
    screen(&mut app, 100, 30);
    let wheel = |app: &mut App, down: bool| app.on_mouse(MouseEvent { kind: if down { MouseEventKind::ScrollDown } else { MouseEventKind::ScrollUp }, column: 40, row: 10, modifiers: KeyModifiers::NONE });
    app.cur.row = 10;
    let s0 = app.scroll;
    wheel(&mut app, true);
    screen(&mut app, 100, 30);
    // the text moved, the cursor stayed on its row
    assert_eq!((app.scroll, app.cur.row), (s0 + 3, 10));
    // to the end: then the cursor goes on down
    for _ in 0..60 {
        wheel(&mut app, true);
        screen(&mut app, 100, 30);
    }
    let n = app.rows.len();
    assert_eq!(app.cur.row, n - 1);
    let end = app.scroll;
    // and up: the text first
    wheel(&mut app, false);
    screen(&mut app, 100, 30);
    assert_eq!(app.scroll, end - 3);
    // Ctrl-E / Ctrl-Y: the same, a line at a time
    app.cur.row = 20;
    app.scroll = 10;
    screen(&mut app, 100, 30);
    let s1 = app.scroll;
    app.on_key(KeyEvent::new(KeyCode::Char('e'), KeyModifiers::CONTROL));
    screen(&mut app, 100, 30);
    assert_eq!((app.scroll, app.cur.row), (s1 + 1, 20));
    app.on_key(KeyEvent::new(KeyCode::Char('y'), KeyModifiers::CONTROL));
    app.on_key(KeyEvent::new(KeyCode::Char('y'), KeyModifiers::CONTROL));
    screen(&mut app, 100, 30);
    assert_eq!((app.scroll, app.cur.row), (s1 - 1, 20));
}

#[test]
fn explorer_follows_the_buffer_and_tabs_take_clicks() {
    use ratatui::crossterm::event::{KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
    let root = fixture("follow");
    let top = root.join("src/top.vhd");
    let blinky = root.join("modules/blinky/hdl/blinky.vhd");
    let mut app = App::new(Some(top.display().to_string()));
    app.explorer.root = root.clone();
    typ(&mut app, " e");
    assert!(app.explorer.visible);
    let selected = |app: &App| app.explorer.entries.get(app.explorer.sel).map(|e| e.path.clone());
    assert_eq!(selected(&app).map(|p| std::fs::canonicalize(p).unwrap()), Some(std::fs::canonicalize(&top).unwrap()));
    // back in the editor, another file opened: its folders open, it selected
    key(&mut app, KeyCode::Esc);
    cmd(&mut app, &format!("e {}", blinky.display()));
    assert_eq!(selected(&app).map(|p| std::fs::canonicalize(p).unwrap()), Some(std::fs::canonicalize(&blinky).unwrap()), "{:?}", app.msg);
    // the buffer line: a click on the first tab goes back to top.vhd
    let _ = screen(&mut app, 120, 30);
    let x = (0..120u16).find(|&x| app.buffer_tab_at(x).map(|id| app.buffer_file(id).map(|f| f.ends_with("top.vhd")).unwrap_or(false)).unwrap_or(false)).expect("a tab for top.vhd");
    let s = screen(&mut app, 120, 30);
    let first = s.lines().next().unwrap();
    assert!(first.chars().skip(x as usize).take(12).collect::<String>().contains("top"), "x {x} in {first}");
    app.on_mouse(MouseEvent { kind: MouseEventKind::Down(MouseButton::Left), column: x, row: 0, modifiers: KeyModifiers::NONE });
    assert!(app.file.as_ref().unwrap().ends_with("top.vhd"));
    assert_eq!(selected(&app).map(|p| std::fs::canonicalize(p).unwrap()), Some(std::fs::canonicalize(&top).unwrap()));
}

#[test]
fn the_wheel_goes_past_tall_rows() {
    use ratatui::crossterm::event::{KeyModifiers, MouseEvent, MouseEventKind};
    let dir = temp().join(format!("blox-wheel-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let sigs: String = (0..60).map(|k| format!("  signal s{k} : std_logic;\n")).collect();
    let rom: Vec<String> = (0..400).map(|k| format!("{k} => x\"{:02X}\"", k % 256)).collect();
    let src = format!("library ieee;\nuse ieee.std_logic_1164.all;\n\nentity t is\n  port (clk : in std_logic);\nend entity t;\n\narchitecture rtl of t is\n{sigs}begin\n  u_rom : entity work.rom\n    generic map (\n      rom_content => ( {} )\n    )\n    port map (clk => clk);\n{}end architecture rtl;\n", rom.join(", "), (0..60).map(|k| format!("  s{k} <= clk;\n")).collect::<String>());
    let f = dir.join("t.vhd");
    std::fs::write(&f, src).unwrap();
    for blocks in [false, true] {
        let mut app = App::new(Some(f.display().to_string()));
        if blocks {
            cmd(&mut app, "blocks on");
        }
        let _ = screen(&mut app, 120, 40);
        let wheel = |app: &mut App, down: bool| {
            app.on_mouse(MouseEvent { kind: if down { MouseEventKind::ScrollDown } else { MouseEventKind::ScrollUp }, column: 40, row: 10, modifiers: KeyModifiers::NONE });
            let _ = screen(app, 120, 40);
        };
        for _ in 0..80 {
            wheel(&mut app, true);
        }
        assert!(app.scroll > 100, "down to the end: {}", app.scroll);
        // up: the offset keeps going down, through the tall row, to the top
        let mut last = app.scroll;
        for _ in 0..80 {
            wheel(&mut app, false);
            assert!(app.scroll <= last, "the wheel went back down ({} -> {}), blocks {blocks}", last, app.scroll);
            last = app.scroll;
        }
        assert_eq!(app.scroll, 0, "blocks {blocks}");
        // a key: the cursor is on screen again, as always
        key(&mut app, KeyCode::Char('j'));
        assert!(!app.wheel_lock);
    }
}

#[test]
fn the_wheel_scrolls_the_explorer() {
    let root = fixture("wheelexp");
    for k in 0..60 {
        std::fs::write(root.join(format!("note_{k:02}.txt")), "x").unwrap();
    }
    let mut app = App::new(Some(root.join("src/top.vhd").display().to_string()));
    cmd(&mut app, "Ex");
    let _ = screen(&mut app, 150, 30);
    let r = app.click.explorer;
    assert!(app.explorer.visible && r.height > 0);
    let n = app.explorer.entries.len();
    assert!(n > 40, "{n}");
    let wheel = |app: &mut App, down: bool| app.on_mouse(ratatui::crossterm::event::MouseEvent { kind: if down { ratatui::crossterm::event::MouseEventKind::ScrollDown } else { ratatui::crossterm::event::MouseEventKind::ScrollUp }, column: r.x + 2, row: r.y + 2, modifiers: KeyModifiers::NONE });
    let first_row = app.click.rows.first().map(|r| r.1);
    for _ in 0..5 {
        wheel(&mut app, true);
    }
    let s = screen(&mut app, 150, 30);
    assert!(app.explorer.scroll >= 10, "{}", app.explorer.scroll);
    assert!(app.explorer.sel >= app.explorer.scroll, "the selection came along");
    // the editor did not move
    assert_eq!(app.click.rows.first().map(|r| r.1), first_row, "{s}");
    for _ in 0..10 {
        wheel(&mut app, false);
    }
    let _ = screen(&mut app, 150, 30);
    assert_eq!(app.explorer.scroll, 0);
}
