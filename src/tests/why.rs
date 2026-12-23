//! `:why`: from a value to the assignment that gave it.

use super::live::{notes, on, seen, time};
use super::*;

/// The title and the choices of the picker, as they are read.
fn said(app: &App) -> (String, Vec<String>) {
    let p = app.picker.as_ref().unwrap_or_else(|| panic!("{:?}", app.msg));
    (p.title.clone(), p.items.iter().map(|i| [i.tag.unwrap_or(""), &i.label, &i.detail].iter().filter(|t| !t.is_empty()).copied().collect::<Vec<_>>().join(" ")).collect())
}

fn to(app: &mut App, at: &str) {
    for _ in 0..200 {
        if time(app) == at {
            return;
        }
        app.step_values(true, 1, true);
    }
    panic!("never at {at}");
}

fn row(app: &App) -> String {
    (0..app.nfields(app.cur.row)).filter_map(|f| app.field_text(app.cur.row, f)).collect::<Vec<_>>().join(" | ")
}

#[test]
fn from_a_value_to_what_gave_it_and_on() {
    for wave in ["blinky.ghw", "blinky.vcd"] {
        let mut app = seen("why", "blinky_tb.vhd", wave);
        let _ = screen(&mut app, 100, 40);
        to(&mut app, "105 ns");
        on(&mut app, "q_s", 0);
        // through the output of the instance, into the other file
        cmd(&mut app, "why");
        assert_eq!(said(&app), ("q_o 5 → 6 at 105 ns".into(), vec!["VALUE cnt_s = 6 since 105 ns".into()]), "{wave}");
        assert!(app.file.as_ref().unwrap().ends_with("blinky.vhd"));
        assert_eq!(row(&app), "q_o | std_logic_vector(cnt_s)");
        // the register: with what was there before the edge
        key(&mut app, KeyCode::Enter);
        let (title, items) = said(&app);
        assert_eq!(title, "cnt_s 5 → 6 at 105 ns · as it was before the edge");
        assert_eq!(items, ["IF state_s = RUN since 45 ns · state_s is RUN", "IF rst_i = 0 since 22 ns · not (rst_i = '1')", "VALUE cnt_s = 5 since 95 ns", "back to q_s"], "{wave}");
        assert_eq!((row(&app).as_str(), time(&app).as_str()), ("cnt_s | cnt_s + 1", "100 ns"));
        // the state, then the enable, which the testbench gives
        key(&mut app, KeyCode::Enter);
        let (title, items) = said(&app);
        assert_eq!((title.as_str(), items[0].as_str(), row(&app).as_str()), ("state_s IDLE → RUN at 45 ns · as it was before the edge", "IF en_i = 1 since 42 ns · if en_i = '1'", "state_s | RUN"), "{wave}: {items:?}");
        key(&mut app, KeyCode::Enter);
        assert!(app.file.as_ref().unwrap().ends_with("blinky_tb.vhd"), "{:?}", app.msg);
        assert_eq!(row(&app), "en_s | '1'", "{wave}");
        // and back
        cmd(&mut app, "why back");
        assert_eq!((row(&app).as_str(), said(&app).0.as_str()), ("state_s | RUN", "state_s IDLE → RUN at 45 ns · as it was before the edge"));
    }
}

#[test]
fn a_signal_nothing_has_given_a_value_yet() {
    let mut app = seen("whyu", "blinky.vhd", "blinky.ghw");
    let _ = screen(&mut app, 100, 40);
    assert_eq!(notes(&mut app, "signal cnt_s   : unsigned(3 downto 0) ‹init?›;"), ["= U"]);
    // an undefined value goes to what was undefined before it
    on(&mut app, "std_logic_vector(cnt_s)", 0);
    cmd(&mut app, "why");
    assert_eq!(said(&app), ("q_o U from the start".into(), vec!["VALUE cnt_s = U from the start".into()]));
    key(&mut app, KeyCode::Enter);
    let (title, items) = said(&app);
    assert_eq!(title, "cnt_s U from the start · nothing has given it a value yet");
    assert_eq!(items, ["LATER cnt_s <= (others => '0') at the next edge", "LATER cnt_s <= cnt_s + 1 not (rst_i = '1')", "back to q_o"]);
    assert_eq!(app.doc.node(&app.row().unwrap().path).tpl().unwrap().id, "signal");
    // a choice goes to its row
    key(&mut app, KeyCode::Enter);
    assert_eq!(row(&app), "cnt_s | (others => '0')");
}

#[test]
fn from_the_waveform_and_in_a_generate() {
    let mut app = seen("whywave", "blinky_tb.vhd", "blinky.vcd");
    cmd(&mut app, "wave");
    let w = app.wave.as_mut().unwrap();
    w.sel = w.data.signals.iter().position(|s| s.0.ends_with("echo_gen[1].bit_s")).unwrap();
    w.cursor = w.data.samples.len() - 1;
    typ(&mut app, "W");
    let (title, items) = said(&app);
    assert!(app.wave.is_none() && title.starts_with("echo_gen[1].bit_s 1 → 0 at"), "{title}");
    assert!(items[0].starts_with("VALUE cnt_s(i) = 0 since"), "{items:?}");
    // the code is that turn's
    assert_eq!(notes(&mut app, "for i in 0 to 1 generate"), ["i = 1"]);
    // an input of the top
    key(&mut app, KeyCode::Esc);
    on(&mut app, "clk_i", 0);
    cmd(&mut app, "why");
    assert_eq!(row(&app), "clk_s | not clk_s | 5 ns", "{:?}", app.msg);
}

#[test]
fn a_capture_without_all_the_signals() {
    let root = data("whycap");
    std::fs::create_dir_all(root.join(".blox")).unwrap();
    std::fs::write(root.join(".blox/project.toml"), "top = \"blinky\"\n").unwrap();
    let mut app = App::new(Some(root.join("blinky.vhd").display().to_string()));
    let mut w = crate::wave::WaveData { signals: vec![("state_s".into(), 2), ("cnt_s".into(), 4), ("clk_i".into(), 1)], ..Default::default() };
    for (t, s, c) in [(0, 0, 0), (1, 1, 0), (2, 1, 1), (3, 2, 1), (4, 0, 1)] {
        w.push(crate::wave::Row { t, v: vec![s, c, 1], ..Default::default() });
    }
    app.open_wave(w);
    typ(&mut app, "$q");
    let _ = screen(&mut app, 100, 40);
    // the reset is not in it: two assignments may be the one
    on(&mut app, "/= IDLE", 1);
    cmd(&mut app, "why");
    let (title, items) = said(&app);
    assert_eq!(title, "state_s DONE → IDLE at sample 4 · perhaps here · as it was before the edge");
    assert_eq!(items, ["PERHAPS state_s <= IDLE if rst_i = '1'", "IF state_s = DONE since sample 3 · state_s is DONE"], "{title}");
}
