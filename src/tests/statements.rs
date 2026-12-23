//! Statements that used to stay text: calls, asserts, delays, instances of
//! other libraries, arrays, attributes, selected assignments, …

use super::*;
use crate::doc::{Doc, Node, NodeKind};
use crate::import::{import, stats};

/// `src` as blox writes it, and how many of its rows stayed text.
fn saved(src: &str) -> (String, usize) {
    let doc = Doc { root: import(src), ..Default::default() };
    let raws = stats(&doc.root).1;
    (crate::compile::compile(&doc).text, raws)
}

/// Written as blox writes it, all in blocks.
#[track_caller]
fn same(src: &str) {
    let (text, raws) = saved(src);
    assert_eq!(text, src);
    assert_eq!(raws, 0, "{src}");
}

fn arch(decls: &str, stmts: &str) -> String {
    format!("architecture rtl of e is\n{decls}begin\n{stmts}end architecture rtl;\n")
}

fn proc(stmts: &str) -> String {
    arch("", &format!("  p : process is\n  begin\n{stmts}  end process p;\n"))
}

#[test]
fn declarations() {
    same(&arch(
        "  attribute keep : string;\n  attribute keep of clk : signal is \"true\";\n  attribute loc of a, b : signal is \"A1\" & s;\n  type mem_t is array (0 to 15) of std_logic_vector(7 downto 0);\n  type open_t is array (natural range <>, state_t) of byte_t;\n  subtype byte_t is std_logic_vector(7 downto 0);\n",
        "",
    ));
}

#[test]
fn instances() {
    let maps = "\n    port map (\n      a => b\n    );\n";
    same(&arch("", &format!("  u : entity test_lib.x{maps}")));
    same(&arch("", &format!("  u : entity work.x(rtl){maps}")));
    same(&arch("", &format!("  u : entity test_lib.x(rtl){maps}")));
    same(&arch("", &format!("  u : component x{maps}")));
    same(&arch("", &format!("  u : x{maps}")));
    same(&arch("", &format!("  u : ecp5um.EHXPLLL{maps}")));
    // `work.` stands before the entity unless its field names a library
    let nodes = import(&arch("", &format!("  u : entity WORK.x{maps}")));
    let NodeKind::Block(a) = &nodes[0].kind else { panic!() };
    let NodeKind::Block(u) = &a.bodies[1][0].kind else { panic!() };
    assert_eq!((u.tpl.as_str(), u.fields[1].as_str(), u.unit().as_str()), ("instance", "x", "x"));
}

#[test]
fn the_entity_of_an_instance() {
    let unit = |s: &str| {
        let n = Node::block("instance", &["u", s], vec![vec![], vec![]]);
        let NodeKind::Block(b) = n.kind else { panic!() };
        (b.unit(), b.own_library(1))
    };
    assert_eq!(unit("Adc"), ("adc".into(), false));
    assert_eq!(unit("adc(rtl)"), ("adc".into(), false));
    assert_eq!(unit("test_lib.Adc (rtl)"), ("adc".into(), true));
    assert_eq!(unit(""), (String::new(), false));
}

#[test]
fn concurrent_statements() {
    same(&arch("", "  clk <= not clk after 10 ns;\n  watchdog(runner, 2 us);\n  lib.pkg.check(a, b => c);\n  assert n > 0\n    report \"n\"\n    severity failure;\n  assert ok;\n"));
    // several waveform elements, `transport`: text
    for s in ["  a <= '0' after 1 ns, '1' after 2 ns;\n", "  a <= transport b after 1 ns;\n"] {
        let (text, raws) = saved(&arch("", s));
        assert!(text.contains(s) && raws == 1, "{text}");
    }
}

#[test]
fn selected_assignments() {
    same(&arch("", "  with s select\n    y <= a when \"00\",\n         b when \"01\" | \"10\",\n         c when others;\n  z <= a;\n"));
    same(&arch("", "  with s select\n    y <= a when others;\n"));
    // comments at the ends of its lines
    let src = arch("", "  with s select\n    y <= a when '0', -- no\n         b when others; -- yes\n");
    let (text, raws) = saved(&src);
    assert_eq!(raws, 0, "{text}");
    let words = |s: &str| s.split_whitespace().map(String::from).collect::<Vec<_>>();
    assert_eq!(words(&text), words(&src));
    // a matching one, one with a delay: text
    for s in ["with s select? y <= a when '0', b when others;", "with s select y <= a after 1 ns when '0', b when others;"] {
        let (text, raws) = saved(&arch("", s));
        assert!(raws > 0 && text.contains("select"), "{text}");
    }
}

#[test]
fn sequential_statements() {
    same(&proc("    x := a when c else b;\n    x := a when c;\n    init;\n    send(clk, x\"00\", done => d);\n    loop\n      exit;\n      exit when a = b;\n      next outer when c;\n    end loop;\n    outer : loop\n      wait;\n    end loop outer;\n"));
}

#[test]
fn arguments_on_lines() {
    same(&proc("    send(\n      clk,\n      x\"00\",\n      done => d\n    );\n"));
    same(&proc("    assert a = b and\n           c = d\n      report \"x\" &\n             \"y\"\n      severity note;\n"));
}

#[test]
fn elsif_generate() {
    // branches with declarations of their own
    same(&arch("", "  g : if n = 0 generate\n    a <= b;\n  elsif n = 1 generate\n    signal x : bit;\n  begin\n    a <= x;\n    x <= b;\n  else generate\n    signal y : bit;\n  begin\n    a <= y;\n    y <= c;\n  end generate g;\n"));
    same(&arch("", "  g : if n = 0 generate\n    a <= b;\n  else generate  -- the other way\n    a <= c;\n  end generate g;\n"));
    same(&arch("", "  g : if n = 0 generate\n    a <= b;\n  elsif n = 1 generate\n    a <= c;\n  elsif n = 2 generate\n    a <= e;\n  else generate\n    a <= d;\n  end generate g;\n"));
}

#[test]
fn not_calls() {
    // names alone, a missing `;`, a keyword: nothing made up
    for s in ["  foo\n", "  f() ;\n", "  end if;\n", "  a(1).b;\n"] {
        let (_, raws) = saved(&arch("", s));
        assert!(raws > 0, "{s}");
    }
}

fn typed(decls: &str, stmts: &str) -> String {
    let mut app = fresh();
    typ(&mut app, &format!("architecture rtl of e is\n{decls}begin\n{stmts}"));
    app.compiled.text.clone()
}

#[track_caller]
fn has(text: &str, part: &str) {
    assert!(text.contains(part), "\n--- wanted ---\n{part}\n--- got ---\n{text}");
}

#[test]
fn typed_declarations() {
    let t = typed("type mem_t is array (0 to 3) of bit;\ntype b_t is array(natural range <>) of mem_t;\nsubtype n_t is natural range 0 to 3;\nattribute keep : string;\nattribute keep of clk : signal is \"true\";\nsignal s : bit;\n", "");
    has(&t, "  type mem_t is array (0 to 3) of bit;\n  type b_t is array (natural range <>) of mem_t;\n  subtype n_t is natural range 0 to 3;\n  attribute keep : string;\n  attribute keep of clk : signal is \"true\";\n  signal s : bit;\n");
}

#[test]
fn typed_concurrent() {
    let t = typed("signal clk : bit;\n", "clk <= not clk after 5 ns;\nwatchdog(runner, 2 us);\nassert n > 0 report \"n\" severity failure;\nz <= a;\n");
    has(&t, "  clk <= not clk after 5 ns;\n  watchdog(runner, 2 us);\n  assert n > 0\n    report \"n\"\n    severity failure;\n  z <= a;\n");
}

#[test]
fn typed_select() {
    let t = typed("", "with s select y <= a when \"00\", f(b, c) when \"01\", d when others;\nz <= a;\n");
    has(&t, "  with s select\n    y <= a when \"00\",\n         f(b, c) when \"01\",\n         d when others;\n  z <= a;\n");
}

#[test]
fn typed_instance_with_a_library() {
    let t = typed("", "u : entity work.x");
    has(&t, "u : entity work.x\n");
    let t = typed("", "u : entity test_lib.x");
    has(&t, "u : entity test_lib.x\n");
}

#[test]
fn typed_sequential() {
    let t = typed("", "p : process is\nbegin\ninit(clk, rst);\nx := a when c else b;\nloop\nexit when a = b;\nend loop;\ndone;\nend process;\n");
    has(&t, "    init(clk, rst);\n    x := a when c else b;\n    loop\n      exit when a = b;\n    end loop;\n    done;\n  end process p;\n");
}

#[test]
fn typed_generate_branches() {
    let t = typed("", "g : if n = 0 generate\na <= b;\nelsif n = 1 generate\na <= c;\nelse generate\na <= d;\nend generate;\nz <= a;\n");
    has(&t, "  g : if n = 0 generate\n    a <= b;\n  elsif n = 1 generate\n    a <= c;\n  else generate\n    a <= d;\n  end generate g;\n  z <= a;\n");
}

/// A statement is only taken as a block when none of its words is lost or
/// moved, also one that is there twice.
#[test]
fn nothing_is_lost_in_a_statement() {
    use crate::import::in_order;
    assert!(in_order("a <= B or b;", "a <= B or b;"));
    assert!(in_order("a <= b;", "a <= b"));
    assert!(in_order("u : x port map (a)", "u : component x port map (a);"));
    assert!(!in_order("a <= b or b;", "a <= b or;"));
    assert!(!in_order("a <= b - c;", "a <= c - b;"));
}

/// Comments above a branch are its own, in its column; no line is added.
#[test]
fn comments_above_a_branch() {
    same(&proc("    case s is\n      -- first\n      when A =>\n        x := a;\n      -- then\n      when B =>\n        x := b;\n        -- still b\n      when C =>\n        x := c;\n\n      -- the rest\n      -- of it\n      when others =>\n        x := d;\n    end case;\n"));
    same(&proc("    if (a = '1') then\n      x := a;\n    -- the other way\n    elsif (b = '1') then\n      x := b;\n      -- still b\n    -- nothing\n    else\n      x := c;\n      -- the end\n    end if;\n"));
    same(&arch("", "  g : if n = 0 generate\n    a <= b;\n  -- one\n  elsif n = 1 generate\n    a <= c;\n  -- more\n  else generate\n    a <= d;\n  end generate g;\n"));
    // after an `end`: a row of its own, as it does not say what starts there
    let doc = crate::doc::Doc { root: crate::import::import(&proc("    for i in 0 to 3 loop  -- each\n      init;\n    end loop;  -- i\n    init;  -- again\n")), ..Default::default() };
    let out = crate::compile::compile(&doc).text;
    assert!(out.contains("    for i in 0 to 3 loop  -- each\n      init;\n    end loop;\n    -- i\n    init;  -- again\n"), "{out}");
    // a clocked process has no place for it: with the reset
    let t = proc("    if rising_edge(clk) then\n      if (rst = '1') then\n        x <= a;\n      -- running\n      else\n        x <= b;\n      end if;\n    end if;\n").replace("process is", "process (clk) is");
    let doc = crate::doc::Doc { root: crate::import::import(&t), ..Default::default() };
    let out = crate::compile::compile(&doc).text;
    assert!(out.contains("      if (rst = '1') then\n        x <= a;\n        -- running\n      else\n"), "{out}");
}
