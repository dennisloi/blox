//! The waveform and VCD files.

use super::*;

#[test]
fn vcd_reader_groups_bits() {
    let dir = temp().join(format!("blox-vcd-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let f = dir.join("a.vcd");
    std::fs::write(&f, "$timescale 1 ns $end\n$scope module x $end\n$var wire 1 ! c[0] $end\n$var wire 1 \" c[1] $end\n$var wire 1 # trigger $end\n$var wire 4 $ bus [3:0] $end\n$upscope $end\n$enddefinitions $end\n#0\n0!\n1\"\n0#\nb1010 $\n#20\n1!\n1#\n#40\n0\"\nb0001 $\n").unwrap();
    let w = crate::wave::read_vcd(&f).unwrap();
    assert_eq!(w.signals, vec![("c".to_string(), 2), ("trigger".to_string(), 1), ("bus[3:0]".to_string(), 4)]);
    // 0, 20, 40 ns -> samples 0, 1, 2
    assert_eq!(w.samples.len(), 3);
    assert_eq!(w.row(0), vec![2, 0, 10]);
    assert_eq!(w.row(1), vec![3, 1, 10]);
    assert_eq!(w.row(2), vec![1, 1, 1]);
    assert_eq!(w.trigger_index(), Some(1));
}

#[test]
fn wave_save_vcd() {
    use crate::wave::{Row, WaveData};
    let root = fixture("wavesave");
    let cfg = root.join(".blox/project.toml");
    let mut app = App::new(Some(cfg.display().to_string()));
    let mut w = WaveData { signals: vec![("top/cnt".into(), 8), ("top/en".into(), 1)], note: "test".into(), ..Default::default() };
    for t in 0..6u64 {
        w.push(Row { t, seg: 0, trig: t == 3, v: vec![(t * 3) as u128, (t % 2) as u128] });
    }
    // no file behind it: written from the samples
    app.open_wave(w.clone());
    key(&mut app, KeyCode::Char('w'));
    assert!(app.cmdline.starts_with("wave save "), "{}", app.cmdline);
    app.mode = crate::app::Mode::Normal;
    cmd(&mut app, "wave save out/a");
    let f = root.join("out/a.vcd");
    let back = crate::wave::read_vcd(&f).unwrap();
    assert_eq!(back.signals[..2], w.signals[..]);
    assert_eq!(back.samples.len(), 6);
    assert_eq!((0..6).map(|k| back.row(k)[0]).collect::<Vec<_>>(), vec![0, 3, 6, 9, 12, 15]);
    assert_eq!(back.trigger_index(), Some(3));
    // exists: refused, save! replaces
    std::fs::write(&f, "old").unwrap();
    cmd(&mut app, "wave save out/a.vcd");
    assert_eq!(std::fs::read_to_string(&f).unwrap(), "old");
    cmd(&mut app, "wave save! out/a.vcd");
    assert_ne!(std::fs::read_to_string(&f).unwrap(), "old");
    // one with its file: copied as it is
    let src = root.join("captures/one.vcd");
    std::fs::create_dir_all(src.parent().unwrap()).unwrap();
    std::fs::copy(&f, &src).unwrap();
    std::fs::write(&src, std::fs::read_to_string(&src).unwrap() + "$comment original $end\n").unwrap();
    app.open_wave(crate::wave::read_vcd(&src).unwrap());
    cmd(&mut app, "wave save keep");
    assert_eq!(std::fs::read(root.join("keep.vcd")).unwrap(), std::fs::read(&src).unwrap());
}

#[test]
fn clock_frequency_from_names() {
    use crate::wave::{fmt_time, mhz_from_name as f, parse_freq};
    assert_eq!(f("clk125"), Some(125.0));
    assert_eq!(f("u_pll/clk125"), Some(125.0));
    assert_eq!(f("clk_125m"), Some(125.0));
    assert_eq!(f("clk_100mhz"), Some(100.0));
    assert_eq!(f("sys_clk_50"), Some(50.0));
    assert_eq!(f("clk_32k"), Some(0.032));
    assert_eq!(f("clk_62p5"), Some(62.5));
    assert_eq!(f("clk50_i"), Some(50.0));
    assert_eq!(f("CLK_200MHz"), Some(200.0));
    // a unit wins; multiples and dividers are not frequencies
    assert_eq!(f("clk2x_125m"), Some(125.0));
    assert_eq!(f("clk125_div2"), Some(125.0));
    assert_eq!(f("clk_x2"), None);
    assert_eq!(f("clk_i"), None);
    assert_eq!(f("clk"), None);
    assert_eq!(parse_freq("125"), Some(125.0));
    assert_eq!(parse_freq("125 MHz"), Some(125.0));
    assert_eq!(parse_freq("50k"), Some(0.05));
    assert_eq!(parse_freq("8ns"), Some(125.0));
    assert_eq!(parse_freq("1us"), Some(1.0));
    assert_eq!(parse_freq("fast"), None);
    assert_eq!(fmt_time(37.0, 125.0), "296 ns");
    assert_eq!(fmt_time(1.0, 125.0), "8 ns");
    assert_eq!(fmt_time(1000.0, 125.0), "8 µs");
    assert_eq!(fmt_time(3.0, 50.0), "60 ns");
    assert_eq!(fmt_time(-5.0, 125.0), "-40 ns");
    assert_eq!(fmt_time(1.0, 3.0), "333.3 ns");
}

#[test]
fn wave_markers_measure() {
    use crate::wave::{Row, WaveData};
    let root = fixture("markers");
    let mut app = App::new(Some(root.join(".blox/project.toml").display().to_string()));
    let mut w = WaveData { signals: vec![("top/cnt".into(), 8), ("top/en".into(), 1)], note: "m".into(), ..Default::default() };
    for t in 0..400u64 {
        w.push(Row { t, seg: 0, trig: t == 0, v: vec![(t % 256) as u128, (t % 2) as u128] });
    }
    app.open_wave(w);
    let ctrl = |c| KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL);
    // the line above the first signal: a hint until a marker is set
    let s = screen(&mut app, 100, 30);
    let rows: Vec<&str> = s.lines().collect();
    let m = rows.iter().position(|l| l.contains("measure")).expect("measure line");
    assert!(rows[m].contains("x / X: markers"), "{s}");
    assert!(rows[m + 1].contains("cnt"), "the first signal right under it: {s}");
    // no clock known: samples only
    key(&mut app, KeyCode::Char('x'));
    for _ in 0..37 {
        key(&mut app, KeyCode::Char('l'));
    }
    let v = app.wave.as_ref().unwrap();
    assert_eq!(v.marks, [Some(0), None]);
    assert_eq!(App::measure(v).unwrap(), "A→cursor +37 samples (clock unknown: f sets it)");
    key(&mut app, KeyCode::Char('X'));
    // B was placed at the cursor: its column still shows (a brighter teal)
    {
        let mut term = ratatui::Terminal::new(ratatui::backend::TestBackend::new(100, 30)).unwrap();
        term.draw(|f| crate::ui::draw(f, &mut app)).unwrap();
        let buf = term.backend().buffer().clone();
        let row = |y: u16| (0..100).map(|x| buf[(x, y)].symbol().to_string()).collect::<String>();
        let ruler_y = (0..30).find(|&y| row(y).contains("·B·") || row(y).contains("B·")).expect("ruler with B");
        let bx = row(ruler_y).chars().position(|c| c == 'B').unwrap() as u16;
        let sig_y = (0..30).find(|&y| row(y).contains("cnt")).expect("cnt row");
        assert_eq!(buf[(bx, sig_y)].bg, ratatui::style::Color::Rgb(0x26, 0x7c, 0x7c), "marker B on the cursor's column");
    }
    let s = screen(&mut app, 100, 30);
    let line = s.lines().find(|l| l.contains("measure")).unwrap();
    assert!(line.contains("A@0") && line.contains("B@37") && line.contains("A→B +37 samples"), "{s}");
    // the clock set by hand: the time too
    key(&mut app, KeyCode::Char('f'));
    assert!(app.cmdline.starts_with("wave freq"), "{}", app.cmdline);
    app.mode = crate::app::Mode::Normal;
    cmd(&mut app, "wave freq 125MHz");
    assert_eq!(App::measure(app.wave.as_ref().unwrap()).unwrap(), "A→B +37 samples = +296 ns @ 125 MHz");
    let s = screen(&mut app, 100, 30);
    assert!(s.lines().any(|l| l.contains("measure") && l.contains("= +296 ns @ 125 MHz")), "{s}");
    // the ruler shows the markers
    let ruler = s.lines().find(|l| l.contains('A') && l.contains('B') && l.contains("10")).unwrap_or("");
    assert!(!ruler.is_empty(), "{s}");
    // from the name of the clock when nothing is set
    cmd(&mut app, "wave freq auto");
    {
        let v = app.wave.as_mut().unwrap();
        v.clk_name = Some("clk50".into());
        v.clk_mhz = crate::wave::mhz_from_name("clk50");
    }
    assert!(App::measure(app.wave.as_ref().unwrap()).unwrap().ends_with("= +740 ns @ 50 MHz (from the name)"));
    // [ / ] go to the markers; ^l / ^h (or Backspace) a tenth of the screen
    key(&mut app, KeyCode::Char('['));
    assert_eq!(app.wave.as_ref().unwrap().cursor, 0);
    let step = (app.wave.as_ref().unwrap().span() / 10).max(2);
    app.wave_key(ctrl('l'));
    assert_eq!(app.wave.as_ref().unwrap().cursor, step);
    app.wave_key(ctrl('l'));
    app.wave_key(ctrl('h'));
    assert_eq!(app.wave.as_ref().unwrap().cursor, step);
    key(&mut app, KeyCode::Backspace);
    assert_eq!(app.wave.as_ref().unwrap().cursor, 0);
    key(&mut app, KeyCode::Char(']'));
    assert_eq!(app.wave.as_ref().unwrap().cursor, 37);
    // x again on A's sample removes it: B → the cursor
    key(&mut app, KeyCode::Char('['));
    key(&mut app, KeyCode::Char('x'));
    assert_eq!(app.wave.as_ref().unwrap().marks, [None, Some(37)]);
    assert!(App::measure(app.wave.as_ref().unwrap()).unwrap().starts_with("B→cursor -37 samples"));
    cmd(&mut app, "wave freq fast");
    assert!(app.msg.as_ref().unwrap().0.contains("a frequency"));
}

#[test]
fn wave_sample_clock() {
    let mut app = App::new(None);
    let mut w = crate::wave::WaveData { signals: vec![("cnt".into(), 8), ("pulse".into(), 1)], ..Default::default() };
    for t in 0..100u64 {
        w.push(crate::wave::Row { t, seg: 0, trig: t == 20, v: vec![t as u128, (t % 5 == 0) as u128] });
    }
    app.open_wave(w);
    // the drawn sample clock: one ┌┐ per sample (2 columns per sample)
    key(&mut app, KeyCode::Char('c'));
    let s = screen(&mut app, 150, 30);
    assert!(s.contains("┌┐┌┐┌┐") && s.contains("┘└┘└┘└") && s.contains("clock"), "{s}");
    let rows: Vec<&str> = s.lines().collect();
    let clk = rows.iter().position(|r| r.contains("┌┐┌┐")).unwrap();
    let ruler = rows.iter().position(|r| r.contains('▼')).unwrap();
    assert_eq!(clk, ruler + 1, "right under the ruler");
}

#[test]
fn wave_compact_cursor_and_selected_row() {
    use ratatui::style::Color;
    let mut app = App::new(None);
    let mut w = crate::wave::WaveData { signals: vec![("cnt".into(), 8), ("pulse".into(), 1), ("state".into(), 3)], ..Default::default() };
    for t in 0..300u64 {
        w.push(crate::wave::Row { t, seg: 0, trig: t == 20, v: vec![(t / 7) as u128 & 0xff, (t % 5 == 0) as u128, (t / 11 % 5) as u128] });
    }
    app.open_wave(w);
    assert_eq!(app.wave.as_ref().unwrap().gap, 0, "compact by default");
    let render = |app: &mut App| {
        let mut term = ratatui::Terminal::new(ratatui::backend::TestBackend::new(110, 16)).unwrap();
        term.draw(|f| crate::ui::draw(f, app)).unwrap();
        term.backend().buffer().clone()
    };
    let hl = Color::Rgb(0x29, 0x2e, 0x42);
    // spaced: the cursor column is highlighted on the blank rows too
    key(&mut app, KeyCode::Char('g'));
    let buf = render(&mut app);
    let rows: Vec<String> = (0..16).map(|y| (0..110).map(|x| buf[(x, y)].symbol().to_string()).collect()).collect();
    let ruler = rows.iter().position(|r| r.contains('▼')).unwrap();
    let cx = rows[ruler].chars().position(|c| c == '▼').unwrap() as u16;
    let cnt = rows.iter().position(|r| r.contains(" cnt ")).unwrap();
    let gap = cnt + 1;
    assert!(rows[gap].trim_matches(|c| c == '│' || c == ' ').is_empty(), "{}", rows[gap]);
    assert_eq!(buf[(cx, gap as u16)].bg, hl, "cursor on the blank row");
    // the selected signal (cnt): the whole row, traces included, is lighter
    let sel_bg = buf[(cx + 30, cnt as u16)].bg;
    let pulse = rows.iter().position(|r| r.contains("pulse")).unwrap();
    assert_ne!(buf[(cx + 30, pulse as u16)].bg, hl);
    key(&mut app, KeyCode::Char('j'));
    let buf = render(&mut app);
    assert_ne!(buf[(cx + 30, cnt as u16)].bg, sel_bg, "cnt no longer selected");
    assert_eq!(buf[(5, pulse as u16)].bg, buf[(cx + 31, pulse as u16)].bg, "pulse: name and trace the same row colour");
}

#[test]
fn wave_styles_and_radix() {
    let mut app = App::new(None);
    let mut w = crate::wave::WaveData { signals: vec![("cnt".into(), 8), ("pulse".into(), 1), ("state".into(), 3)], ..Default::default() };
    for t in 0..300u64 {
        w.push(crate::wave::Row { t, seg: 0, trig: t == 20, v: vec![(t / 7) as u128 & 0xff, (t % 5 == 0) as u128, (t / 11 % 5) as u128] });
    }
    app.open_wave(w);
    let a = screen(&mut app, 110, 14);
    key(&mut app, KeyCode::Char('j'));
    key(&mut app, KeyCode::Char('j'));
    key(&mut app, KeyCode::Char('r'));
    key(&mut app, KeyCode::Char('s'));
    let b = screen(&mut app, 110, 14);
    assert!(a.contains("┌") && a.contains("┘"), "{a}");
    // aligned: every rising edge's two halves in one column, the trigger
    // mark above the trigger sample, values starting where 1-bit traces do
    let rows: Vec<Vec<char>> = a.lines().map(|l| l.chars().collect()).collect();
    let mut edges = 0;
    for r in 0..rows.len() - 1 {
        for (c, ch) in rows[r].iter().enumerate() {
            if *ch == '┌' {
                assert_eq!(rows[r + 1].get(c), Some(&'┘'), "column {c}:\n{a}");
                edges += 1;
            }
        }
    }
    assert!(edges > 3, "{a}");
    let col = |pat: char| rows.iter().find_map(|r| r.iter().position(|&x| x == pat));
    // pulse is high at t = 20 (t % 5 == 0), the trigger: ▼ over its ┌
    let tri = col('▼').unwrap();
    let pulse = rows.iter().find(|r| r.iter().collect::<String>().contains("pulse")).unwrap();
    assert!(matches!(pulse.get(tri), Some('┌') | Some('─') | Some('┐')), "▼ at {tri}:\n{a}");
    assert!(b.contains("█") && !b.contains("┌") && b.contains("d"), "{b}");
}

#[test]
fn wave_open_bus_paths_and_radix_tag() {
    let mut app = App::new(None);
    let mut w = crate::wave::WaveData { signals: vec![("top/u_a/cnt".into(), 4), ("top/u_b/cnt".into(), 4), ("top/u_a/pulse".into(), 1)], ..Default::default() };
    for t in 0..64u64 {
        w.push(crate::wave::Row { t, seg: 0, trig: t == 8, v: vec![(t & 0xf) as u128, 0xe, (t % 2) as u128] });
    }
    app.open_wave(w);
    // names: the shortest end that tells them apart; p: the full paths
    let s = screen(&mut app, 120, 20);
    assert!(s.contains("u_a/cnt") && s.contains("u_b/cnt") && s.contains(" pulse ") && !s.contains("top/"), "{s}");
    key(&mut app, KeyCode::Char('p'));
    let s = screen(&mut app, 120, 20);
    assert!(s.contains("top/u_a/cnt") && s.contains("top/u_a/pulse"), "{s}");
    // r around back to hex: no radix letter left (`e`, not `eh`)
    key(&mut app, KeyCode::Char('j'));
    let tagged = |s: &str| s.lines().any(|l| l.contains("u_b/cnt") && l.contains(" eh "));
    for _ in 0..3 {
        key(&mut app, KeyCode::Char('r'));
    }
    let s = screen(&mut app, 120, 20);
    assert!(!tagged(&s) && s.lines().any(|l| l.contains("u_b/cnt") && l.contains(" e ")), "{s}");
    assert!(app.wave.as_ref().unwrap().radixes.is_empty());
    // o: the bits of the bus under it, MSB first; o on a bit closes it
    key(&mut app, KeyCode::Char('o'));
    let v = app.wave.as_ref().unwrap();
    assert_eq!(v.data.signals.len(), 7);
    assert_eq!(v.data.signals[2].0, "top/u_b/cnt[3]");
    // 0xe = 1110
    assert_eq!(v.data.row(0)[2..6], [1, 1, 1, 0]);
    let s = screen(&mut app, 120, 20);
    assert!(s.contains("▾ top/u_b/cnt") && s.contains("[0]"), "{s}");
    key(&mut app, KeyCode::Char('j'));
    key(&mut app, KeyCode::Char('j'));
    key(&mut app, KeyCode::Enter);
    let v = app.wave.as_ref().unwrap();
    assert_eq!((v.data.signals.len(), v.sel), (3, 1));
}

#[test]
fn wave_search_and_columns() {
    use crate::wave::{Row, WaveData};
    let root = fixture("wsearch");
    let mut app = App::new(Some(root.join(".blox/project.toml").display().to_string()));
    // a bus that is 0xcc on samples 100..103, 500..502 and 900; a state machine
    let mut w = WaveData { signals: vec![("rx_data".into(), 8), ("st".into(), 2)], note: "s".into(), ..Default::default() };
    for t in 0..2000u64 {
        let d = if (100..103).contains(&t) || (500..502).contains(&t) || t == 900 { 0xcc } else { (t % 7) as u128 };
        w.push(Row { t, seg: 0, trig: t == 0, v: vec![d, (t / 50 % 3) as u128] });
    }
    w.enums.insert("st".into(), vec!["IDLE".into(), "RUN".into(), "DONE".into()]);
    app.open_wave(w);
    // zoomed out: l moves a whole column, not one sample
    for _ in 0..4 {
        key(&mut app, KeyCode::Char('-'));
    }
    let per = app.wave.as_ref().unwrap().per_char();
    assert!(per >= 8.0, "{per}");
    let c0 = app.wave.as_ref().unwrap().cursor;
    key(&mut app, KeyCode::Char('l'));
    assert_eq!(app.wave.as_ref().unwrap().cursor, c0 + per as usize);
    // / on rx_data: cc (its radix, hex), then n / N
    app.wave.as_mut().unwrap().cursor = 0;
    key(&mut app, KeyCode::Char('/'));
    typ(&mut app, "cc");
    key(&mut app, KeyCode::Enter);
    assert_eq!(app.wave.as_ref().unwrap().cursor, 100);
    assert!(app.msg.as_ref().unwrap().0.starts_with("/cc: 1 of 3"), "{:?}", app.msg);
    key(&mut app, KeyCode::Char('n'));
    assert_eq!(app.wave.as_ref().unwrap().cursor, 500);
    key(&mut app, KeyCode::Char('n'));
    assert_eq!(app.wave.as_ref().unwrap().cursor, 900);
    key(&mut app, KeyCode::Char('n'));
    assert_eq!(app.wave.as_ref().unwrap().cursor, 900, "no more after");
    key(&mut app, KeyCode::Char('N'));
    assert_eq!(app.wave.as_ref().unwrap().cursor, 500);
    let s = screen(&mut app, 160, 20);
    assert!(s.contains("/rx_data = cc: 3 place(s)"), "{s}");
    // 0xcc and 204 are the same; `:` while typing is text, not the command line
    key(&mut app, KeyCode::Char('/'));
    key(&mut app, KeyCode::Backspace);
    key(&mut app, KeyCode::Backspace);
    typ(&mut app, "204");
    key(&mut app, KeyCode::Enter);
    assert!(app.msg.as_ref().unwrap().0.contains("not a value") || app.wave.as_ref().unwrap().search.as_ref().map(|s| s.value.clone()) == Some(crate::wave::Val::Bits(0x204)), "204 is hex in a hex bus: {:?}", app.msg);
    key(&mut app, KeyCode::Char('/'));
    typ(&mut app, ":x");
    assert_eq!(app.mode, crate::app::Mode::Normal);
    assert_eq!(app.wave.as_ref().unwrap().sinput.as_deref(), Some("204:x"));
    key(&mut app, KeyCode::Esc);
    // a state by its name, on the selected signal
    app.wave.as_mut().unwrap().sel = 1;
    app.wave.as_mut().unwrap().cursor = 0;
    key(&mut app, KeyCode::Char('/'));
    typ(&mut app, "done");
    key(&mut app, KeyCode::Enter);
    assert_eq!(app.wave.as_ref().unwrap().cursor, 100, "{:?}", app.msg);
    // an empty search: n / N go to the next change again
    key(&mut app, KeyCode::Char('/'));
    for _ in 0..4 {
        key(&mut app, KeyCode::Backspace);
    }
    key(&mut app, KeyCode::Enter);
    assert!(app.wave.as_ref().unwrap().search.is_none());
    key(&mut app, KeyCode::Char('n'));
    assert_eq!(app.wave.as_ref().unwrap().cursor, 150);
}

#[test]
fn y_copies_the_value_under_the_waveform_cursor() {
    let root = fixture("waveyank");
    let mut app = App::new(Some(root.join("src/top.vhd").display().to_string()));
    let mut w = crate::wave::WaveData { signals: vec![("cnt".into(), 8), ("pulse".into(), 1)], ..Default::default() };
    for t in 0..20u64 {
        w.push(crate::wave::Row { t, seg: 0, trig: false, v: vec![(t * 16) as u128, (t % 2) as u128] });
    }
    app.open_wave(w);
    app.wave.as_mut().unwrap().cursor = 3;
    key(&mut app, KeyCode::Char('y'));
    let msg = app.msg.as_ref().map(|m| m.0.clone()).unwrap_or_default();
    assert!(msg.starts_with("copied cnt = 30 (hex, sample 3)"), "{msg}");
    key(&mut app, KeyCode::Char('j'));
    key(&mut app, KeyCode::Char('y'));
    let msg = app.msg.as_ref().map(|m| m.0.clone()).unwrap_or_default();
    assert!(msg.starts_with("copied pulse = 1 (binary, sample 3)"), "{msg}");
}

/// `:wave file` opens one, names of enumerations and integers from the VHDL.
#[test]
fn wave_opens_a_file_and_reads_the_types() {
    let root = fixture("wavefile");
    let top = std::fs::read_to_string(root.join("src/top.vhd")).unwrap();
    std::fs::write(root.join("src/top.vhd"), top.replace("  signal tick : std_logic;", "  signal tick : std_logic;\n  type state_t is (IDLE, RUN, DONE);\n  subtype st_t is state_t;\n  signal st : st_t;\n  signal n : natural range 0 to 9;")).unwrap();
    let vcd = "$timescale 1 ns $end\n$scope module top $end\n$var wire 2 ! st $end\n$var wire 4 \" n $end\n$var wire 1 # tick $end\n$upscope $end\n$enddefinitions $end\n#0\nb00 !\nb0011 \"\n0#\n#1\nb01 !\n1#\n#2\nb10 !\nb1001 \"\n";
    std::fs::write(root.join("sim.vcd"), vcd).unwrap();
    let mut app = App::new(Some(root.join("src/top.vhd").display().to_string()));
    cmd(&mut app, "wave sim.vcd");
    let s = screen(&mut app, 150, 30);
    assert!(app.wave.is_some() && s.contains("IDLE"), "{:?}\n{s}", app.msg);
    assert_eq!(app.top_view(), Some(crate::app::views::ViewId::Wave));
    // closed and opened again: as it was
    key(&mut app, KeyCode::Char('j'));
    key(&mut app, KeyCode::Char('q'));
    assert!(app.wave.is_none());
    cmd(&mut app, "wave");
    assert_eq!(app.wave.as_ref().map(|w| w.sel), Some(1));
    key(&mut app, KeyCode::Char('q'));
    cmd(&mut app, "wave nothere.vcd");
    assert!(app.wave.is_none() && app.msg.as_ref().is_some_and(|m| m.1), "{:?}", app.msg);
}

/// The same run of tests/data/blinky.vhd as GHDL and NVC wrote it.
fn simulated(name: &str) -> crate::wave::WaveData {
    crate::wave::read(&data(name).join(name)).unwrap()
}

#[test]
fn a_simulation_has_its_times_states_records_and_undefined_values() {
    use crate::wave::Val;
    let text = |t: &str| Val::Text(t.into());
    for file in ["blinky.ghw", "blinky.vcd"] {
        let w = simulated(file);
        let names: Vec<&str> = w.signals.iter().map(|s| s.0.as_str()).collect();
        let dut = ["clk_i", "rst_i", "en_i", "q_o", "state_s", "cnt_s", "left_s", "pair_s.valid", "pair_s.level", "rows_s(0)", "rows_s(1)", "busy_s"];
        for n in dut {
            assert!(names.contains(&format!("blinky_tb/dut/{n}").as_str()), "{file}: {n} of {names:?}");
        }
        assert!(names.contains(&"blinky_tb/dut/echo_gen[1].bit_s"), "{file}: {names:?}");
        let of = |n: &str| names.iter().position(|x| *x == format!("blinky_tb/dut/{n}")).unwrap();
        // the moment of a time in ns
        let at = |ns: u64| w.samples.iter().rposition(|s| s.t * w.fs.unwrap() <= ns * 1_000_000).unwrap();
        let v = |n: &str, ns: u64| w.value(of(n), at(ns)).cloned().unwrap();
        assert_eq!((v("cnt_s", 0), v("q_o", 0)), (text("UUUU"), text("UUUU")), "{file}");
        assert_eq!((v("cnt_s", 5), v("rst_i", 21), v("rst_i", 22)), (Val::Bits(0), Val::Bits(1), Val::Bits(0)), "{file}");
        assert_eq!((v("cnt_s", 74), v("cnt_s", 75)), (Val::Bits(2), Val::Bits(3)), "{file}");
        assert_eq!((v("pair_s.level", 75), v("echo_gen[0].bit_s", 75)), (Val::Bits(3), Val::Bits(1)), "{file}");
        assert_eq!((v("left_s", 0), v("rows_s(0)", 0), v("rows_s(1)", 0)), (Val::Int(-3), Val::Bits(0xa5), Val::Bits(0x5a)), "{file}");
        assert_eq!((v("busy_s", 44), v("busy_s", 45)), (Val::Bits(0), Val::Bits(1)), "{file}");
        assert_eq!(w.signals[of("busy_s")].1, 1);
        assert_eq!(w.time(at(75)).unwrap(), "75 ns", "{file}");
        // the port and what it is connected to are one net
        let q = names.iter().position(|x| *x == "blinky_tb/q_s").unwrap();
        assert_eq!(w.traces[q], w.traces[of("q_o")], "{file}");
        let state = w.value(of("state_s"), at(75)).unwrap();
        assert!(w.fmt(of("state_s"), state, 16).eq_ignore_ascii_case("run"), "{file}");
    }
}

#[test]
fn a_simulation_on_screen_has_the_design_s_names_and_its_times() {
    let root = fixture("simwave");
    let data = data("simwave");
    for f in ["blinky.vhd", "blinky_tb.vhd"] {
        std::fs::copy(data.join(f), root.join(f)).unwrap();
    }
    for file in ["blinky.ghw", "blinky.vcd"] {
        let mut app = App::new(Some(root.join("blinky.vhd").display().to_string()));
        cmd(&mut app, &format!("wave {}", data.join(file).display()));
        assert!(app.wave.is_some(), "{:?}", app.msg);
        let w = app.wave.as_mut().unwrap();
        let i = w.data.signals.iter().position(|s| s.0.ends_with("state_s")).unwrap();
        assert_eq!(w.label(i), "▸ state_s");
        w.sel = i;
        key(&mut app, KeyCode::Char('/'));
        typ(&mut app, "run\n");
        let w = app.wave.as_ref().unwrap();
        assert_eq!(w.data.time(w.cursor).unwrap(), "45 ns", "{file}: {:?}", app.msg);
        key(&mut app, KeyCode::Char('y'));
        assert!(app.msg.as_ref().unwrap().0.to_ascii_uppercase().contains("STATE_S = RUN"), "{file}: {:?}", app.msg);
        // measured in time, without a clock
        typ(&mut app, "xn");
        let w = app.wave.as_ref().unwrap();
        assert_eq!(App::measure(w).unwrap(), "A→cursor +80 ns", "{file}");
        let s = screen(&mut app, 120, 50);
        assert!(s.contains("125 ns · change"), "{s}");
        let up = s.to_ascii_uppercase();
        assert!(up.contains("RUN") && up.contains("IDLE") && s.contains(" ns 0"), "{s}");
        key(&mut app, KeyCode::Char('0'));
        let s = screen(&mut app, 120, 50);
        assert!(s.lines().any(|l| l.contains("▸ cnt_s    U ")), "{s}");
    }
}

#[test]
fn a_long_simulation_keeps_only_the_changes() {
    let d = temp().join(format!("blox-long-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    let f = d.join("long.vcd");
    let mut t = String::from("$timescale 1 ns $end\n$scope module tb $end\n$var wire 1 ! clk $end\n$scope module dut $end\n");
    (0..400).for_each(|k| t += &format!("$var wire 32 s{k} r{k} [31:0] $end\n"));
    t += "$upscope $end\n$upscope $end\n$enddefinitions $end\n#0\n";
    (0..400).for_each(|k| t += &format!("b0 s{k}\n"));
    (0..100_000u32).for_each(|k| t += &format!("#{}\n{}!\n", k * 5, k % 2));
    std::fs::write(&f, t).unwrap();
    let w = crate::wave::read(&f).unwrap();
    assert_eq!((w.signals.len(), w.samples.len()), (401, 100_000));
    assert_eq!(w.signals[1], ("tb/dut/r0".to_string(), 32));
    assert_eq!(w.traces[1].iter().count(), 1);
    // written and read again: the same
    let g = d.join("again.vcd");
    crate::wave::write_vcd(&w, &g).unwrap();
    let back = crate::wave::read(&g).unwrap();
    assert_eq!(back.signals[0], w.signals[0]);
    assert_eq!(back.traces[0].iter().count(), w.traces[0].iter().count());
    let _ = std::fs::remove_dir_all(&d);
}
