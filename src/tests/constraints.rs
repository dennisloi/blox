//! LPF / LDC files: import, typing, checks.

use super::*;

fn check(root: &Path, lang: Lang, text: &str, other: Option<&str>) -> Vec<String> {
    let mut ws = crate::workspace::Workspace::open(root);
    let top = ws.top_or_guess();
    let pkg = ws.pkg.clone();
    let idx = ws.index();
    let env = crate::cstcheck::Env { index: idx, top: top.as_deref(), pkg: pkg.as_ref(), other };
    crate::cstcheck::check(text, lang, &env).into_iter().map(|d| format!("{}:{:?}: {}", d.line + 1, d.sev, d.msg)).collect()
}

#[test]
fn lpf_checks() {
    let root = fixture("lpf");
    let d = check(&root, Lang::Lpf, LPF, Some(LDC));
    let has = |s: &str| d.iter().any(|x| x.contains(s));
    assert!(has("site B12 is used 2 times"), "{d:#?}");
    assert!(has("led_o is a vector (3 downto 0): one preference per bit"), "{d:#?}");
    assert!(has("top has no port nope_i"), "{d:#?}");
    assert!(has("cnt(7 downto 0) has no bit 99"), "{d:#?}");
    assert!(has("blinky has no signal or port missing"), "{d:#?}");
    assert!(has("duplicate of line 14"), "{d:#?}");
    assert!(!d.iter().any(|x| x.starts_with("10:")), "u_blink/cnt[3] resolves: {d:#?}");
    assert!(!d.iter().any(|x| x.starts_with("13:")), "generate scope resolves: {d:#?}");
    // the LDC's 10 ns clock on clk_i vs 50 MHz here
    assert!(has("the LDC's create_clock says 100.000 MHz"), "{d:#?}");
    assert!(has("port bit(s) without LOCATE: led_o[1]"), "{d:#?}");
}

/// With the pins of the package known (an addon reads them).
#[test]
fn lpf_checks_against_the_package() {
    let root = fixture("lpf-pins");
    let mut ws = crate::workspace::Workspace::open(&root);
    let pin = |n: &str| (n.to_string(), crate::device::Pin { name: n.into(), site: "PL11A".into(), bank: "7".into(), ..Default::default() });
    let pkg = crate::device::Package { name: "CABGA381".into(), pins: ["B12", "C13"].map(pin).into(), file: "cabga381.csv".into() };
    let env = crate::cstcheck::Env { index: ws.index(), top: Some("top"), pkg: Some(&pkg), other: None };
    let d: Vec<String> = crate::cstcheck::check(LPF, Lang::Lpf, &env).into_iter().map(|d| d.msg).collect();
    assert!(d.iter().any(|m| m.contains("has no pin ZZ99")) && !d.iter().any(|m| m.contains("no pin B12")), "{d:#?}");
}

#[test]
fn ldc_checks() {
    let root = fixture("ldc");
    let d = check(&root, Lang::Ldc, LDC, Some(LPF));
    let has = |s: &str| d.iter().any(|x| x.contains(s));
    assert!(has("3:Error: clock clk is already created on line 2"), "{d:#?}");
    assert!(has("no clock nothere"), "{d:#?}");
    assert!(has("top has no port wrong_i"), "{d:#?}");
    assert!(has("the LPF's FREQUENCY says 50.000 MHz"), "{d:#?}");
    assert!(!d.iter().any(|x| x.contains("tick")), "tick is a signal of top: {d:#?}");
}

#[test]
fn constraint_round_trip() {
    for (text, lang) in [(LPF, Lang::Lpf), (LDC, Lang::Ldc)] {
        crate::constraints::check_text(text, lang).unwrap();
        let nodes = crate::constraints::import(text, lang);
        let (blocks, raws) = crate::constraints::stats(&nodes);
        assert!(blocks >= 5 && raws == 0, "{lang:?}: {blocks} blocks, {raws} raw");
    }
    // lines no template reproduces stay verbatim
    let odd = "LOCATE COMP \"a\" SITE \"B1\" ;BLOCK JTAGPATHS;\nINPUT_SETUP ALLPORTS 2.000000 ns CLKNET \"clk\" ;\n";
    crate::constraints::check_text(odd, Lang::Lpf).unwrap();
    let doc = crate::doc::Doc { root: crate::constraints::import(odd, Lang::Lpf), lang: Lang::Lpf, plain: false };
    assert_eq!(crate::compile::compile(&doc).text, odd);
    // a banner is a section that holds what follows
    let doc = crate::doc::Doc { root: crate::constraints::import(LPF, Lang::Lpf), lang: Lang::Lpf, plain: false };
    assert_eq!(doc.root.len(), 1);
    assert!(crate::compile::compile(&doc).text.starts_with("#####################\n## PIN ASSIGNMENTS ##\n#####################\nLOCATE COMP"));
    // case and spacing are normalised, nothing else
    let n = crate::constraints::import("rvl_alias \"a\" \"b\";\nlocate comp \"x\"   site \"A4\";", Lang::Lpf);
    let t = crate::compile::compile(&crate::doc::Doc { root: n, lang: Lang::Lpf, plain: false }).text;
    assert_eq!(t, "RVL_ALIAS \"a\" \"b\" ;\nLOCATE COMP \"x\" SITE \"A4\" ;\n");
}

fn lpf_app(root: &Path, text: &str) -> App {
    let f = root.join("constraints/top.lpf");
    std::fs::write(&f, text).unwrap();
    App::new(Some(f.display().to_string()))
}

#[test]
fn typing_lpf_preferences() {
    let root = fixture("typing");
    let mut app = lpf_app(&root, "");
    assert_eq!(app.doc.lang, Lang::Lpf);
    typ(&mut app, "i");
    assert_eq!(app.mode, Mode::Insert);
    // the full form, as the tools write it
    typ(&mut app, "LOCATE COMP \"clk_i\" SITE \"B12\" ;");
    // the short form: the name straight after the keyword
    typ(&mut app, "locate led_o[0] C13;");
    typ(&mut app, "iobuf clk_i IO_TYPE=LVCMOS33;");
    typ(&mut app, "frequency PORT clk_i 50 MHz;");
    typ(&mut app, "# a comment\n");
    typ(&mut app, "##pins\n");
    typ(&mut app, "block RESETPATHS;\x1b");
    let text = app.compiled.text.clone();
    assert_eq!(
        text,
        "LOCATE COMP \"clk_i\" SITE \"B12\" ;\nLOCATE COMP \"led_o[0]\" SITE \"C13\" ;\nIOBUF PORT \"clk_i\" IO_TYPE=LVCMOS33 ;\nFREQUENCY PORT \"clk_i\" 50 MHz ;\n# a comment\n\n##########\n## pins ##\n##########\nBLOCK RESETPATHS ;\n",
        "{text}"
    );
}

#[test]
fn lpf_buffer_diagnostics_and_locates() {
    let root = fixture("buffer");
    let mut app = lpf_app(&root, "LOCATE COMP \"clk_i\" SITE \"B12\" ;\nLOCATE COMP \"nope\" SITE \"C13\" ;\n");
    assert!(app.diags.iter().any(|d| d.line == 1 && d.msg.contains("top has no port nope")), "{:?}", app.diags.iter().map(|d| &d.msg).collect::<Vec<_>>());
    // the error sits on the port field of row 2
    let r = app.rows.iter().position(|r| app.diag_at.get(&(r.id, r.kind, r.sub)).map(|v| v.iter().any(|(_, f)| *f == Some(0))).unwrap_or(false));
    assert_eq!(r, Some(1));
    app.on_key(KeyEvent::new(KeyCode::Char(':'), KeyModifiers::NONE));
    typ(&mut app, "locate\n");
    assert!(app.compiled.text.contains("LOCATE COMP \"led_o[3]\" SITE \"\" ;"), "{}", app.compiled.text);
    assert!(app.compiled.text.contains("LOCATE COMP \"lvds_o\" SITE \"\" ;"));
}

#[test]
fn completion_of_nets_and_ports() {
    let root = fixture("complete");
    let mut app = lpf_app(&root, "");
    typ(&mut app, "ifrequency NET u_blink/c");
    let p = app.popup.as_ref().expect("popup");
    assert!(p.items.iter().any(|(l, _)| l == "u_blink/cnt"), "{:?}", p.items);
    typ(&mut app, "\x1b");
    let mut app = lpf_app(&root, "");
    typ(&mut app, "ilocate led");
    let p = app.popup.as_ref().expect("popup");
    assert_eq!(p.items.len(), 4, "{:?}", p.items);
}

#[test]
fn constrained_ports_get_the_name_synthesis_keeps() {
    let root = fixture("synthname");
    let idx = index_of(&root);
    // an output mapped to a signal above: the signal's name
    assert_eq!(idx.synth_name("top", "u_blink/tick_o").as_deref(), Some("tick"));
    // an input from a top port: that port's input buffer
    assert_eq!(idx.synth_name("top", "u_blink/clk_i").as_deref(), Some("clk_i_c"));
    // left open, a signal, a top port itself: nothing to say
    assert_eq!(idx.synth_name("top", "gen_ch[0].u_cnt/tick_o"), None);
    assert_eq!(idx.synth_name("top", "u_blink/cnt"), None);
    assert_eq!(idx.synth_name("top", "tick"), None);
    // the LPF check says so
    let msgs = check(&root, Lang::Lpf, "FREQUENCY NET \"u_blink/tick_o\" 50.000000 MHz ;\n", None);
    assert!(msgs.iter().any(|m| m.contains("u_blink/tick_o is a port") && m.contains(", tick ")), "{msgs:?}");
    let msgs = check(&root, Lang::Lpf, "FREQUENCY NET \"tick\" 50.000000 MHz ;\n", None);
    assert!(!msgs.iter().any(|m| m.contains("is a port")), "{msgs:?}");
}
