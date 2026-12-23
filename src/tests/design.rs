//! The design index: both readers, the evaluator, names per instance.

use super::*;
use crate::design::{eval, parse, range_of, scan_only, shape_of, truth, Env, FileIndex, GenKind, Index, Names, Shape};

const LIB: &str = "
library ieee;
use ieee.std_logic_1164.all;
package defs is
  constant WIDTH : positive := 8;
  constant DEPTH_C : natural := 100;
  constant LATER : integer;
  subtype word is std_logic_vector(WIDTH * 2 - 1 downto 0);
  type flags is array (natural range <>) of boolean;
  type mode_t is (OFF, SLOW, FAST);
  attribute keep : boolean;
  attribute keep of word : subtype is true;
  function clog2 (value : positive) return positive;
  component black_box is
    port (z : out std_logic);
  end component black_box;
end package;
package body defs is
  constant LATER : integer := 5;
  function clog2 (value : positive) return positive is
    variable r : natural := 0;
  begin
    for i in 0 to 31 loop
      if value > 2 ** i then
        r := i + 1;
      end if;
    end loop;
    return r;
  end function clog2;
end package body;
";

const LEAF: &str = "
library ieee;
use ieee.std_logic_1164.all;
use work.defs.all;
entity leaf is
  generic (
    n_g    : natural := 4;
    fast_g : boolean := false;
    mode_g : string  := \"SLAVE\"
  );
  port (
    clk_i  : in  std_logic;
    d_i    : in  std_logic_vector;
    q_o    : out std_logic_vector(n_g - 1 downto 0);
    done_o : out std_logic
  );
end entity;
architecture rtl of leaf is
  constant WIDTH : natural := n_g + 1; /* its own,
    not the package's */
  signal cnt : unsigned(clog2(n_g) - 1 downto 0);
  signal copy, other : std_logic_vector(d_i'range);
  signal two : std_logic_vector(d_i'length * 2 - 1 downto 0);
  signal wide : std_logic_vector(WIDTH - 1 downto 0);
  signal w : word;
  attribute keep of cnt : signal is true;
begin
  fast_gen : if fast_g generate
    signal inside : std_logic;
  begin
    u : entity work.fast_core port map (clk_i, inside);
  else generate
    u : entity work.slow_core port map (clk_i, done_o);
  end generate fast_gen;
  mode_gen : case mode_g generate
    when \"MASTER\" | \"BOTH\" =>
      m : component black_box port map (z => open);
    when others =>
      s : entity work.slow_core port map (clk_i => clk_i, q_o => open);
  end generate;
  p_cnt : process (clk_i) is
    procedure bump is
    begin
      cnt <= cnt + 1;
    end procedure;
  begin
    if rising_edge(clk_i) then
      if d_i(0) = '(' and cnt <= 3 then
        bump;
      end if;
    end if;
  end process;
  with cnt select done_o <= '1' when \"00\", '0' when others;
end architecture;
";

const TOP: &str = "
library ieee;
use ieee.std_logic_1164.all;
use work.defs.all;
entity top is
  port (clk_i : in std_logic; q_o : out std_logic_vector(3 downto 0));
end entity;
architecture rtl of top is
  constant ON_C : flags(3 downto 0) := (0 => true, 3 => true, others => false);
  signal a : std_logic_vector(11 downto 0);
  signal ticks : std_logic_vector(3 downto 0);
begin
  u_a : entity work.leaf
    generic map (n_g => 17, mode_g => \"MASTER\")
    port map (clk_i => clk_i, d_i => a, q_o => open, done_o => ticks(1 + 1));
  u_b : leaf generic map (5, true) port map (clk_i, a(6 downto 2), open, open);
  ch_gen : for i in ON_C'low to ON_C'high generate
    signal t : std_logic;
  begin
    on_gen : if ON_C(i) generate
      u_c : entity work.leaf(rtl) generic map (n_g => i + 2) port map (clk_i => clk_i, d_i => a(i downto 0), done_o => t);
    end generate;
  end generate;
  none_gen : for i in 0 to DEPTH_C - 101 generate
    u_n : entity work.leaf port map (clk_i => clk_i, d_i => a);
  end generate;
  blk : block
    signal b : word;
  begin
    u_d : entity work.leaf(sim) port map (clk_i => clk_i, d_i => b);
  end block blk;
end architecture;
architecture sim of leaf is
  signal only_sim : std_logic;
begin
end architecture;
";

const CORES: &str = "
library ieee;
use ieee.std_logic_1164.all;
entity fast_core is port (clk_i : in std_logic; q_o : out std_logic); end entity;
architecture a of fast_core is begin end architecture;
library ieee;
use ieee.std_logic_1164.all;
use work.defs.all;
entity slow_core is port (clk_i : in std_logic; q_o : out std_logic); end entity;
architecture a of slow_core is begin end architecture;
";

fn files() -> Vec<FileIndex> {
    // (leaf's `rtl` after `sim`: an instance that names none gets it)
    [("defs.vhd", LIB), ("top.vhd", TOP), ("leaf.vhd", LEAF), ("cores.vhd", CORES)].iter().map(|(n, t)| parse(t, Path::new(n))).collect()
}

fn index() -> Index {
    Index::build(files().iter())
}

/// Everything of an index as lines, to compare.
fn dump(f: &FileIndex) -> Vec<String> {
    let names = |n: &Names| {
        let mut v: Vec<String> = n.values.iter().map(|(k, v)| format!("{k} : {} := {}", v.ty, v.text)).chain(n.types.iter().chain(&n.objects).map(|(k, v)| format!("{k} : {v}"))).collect();
        v.sort();
        v
    };
    let mut o = Vec::new();
    for e in &f.entities {
        o.push(format!("{} {} {} {:?} {:?} {:?}", e.name, e.line, e.component, e.generics, e.ports, e.uses));
        o.extend(names(&e.names));
    }
    for a in &f.archs {
        o.push(format!("{} {} {:?} {:?}", a.name, a.entity, a.begin_pos, a.uses));
        o.extend(a.signals.iter().map(|x| format!("{x:?}")));
        o.extend(a.gens.iter().map(|x| format!("{x:?}")));
        o.extend(a.insts.iter().map(|x| format!("{x:?}")));
        o.extend(a.assigns.iter().map(|x| format!("{x:?}")));
        o.extend(a.procs.iter().map(|x| format!("{x:?}")));
        o.extend(names(&a.names));
    }
    for p in &f.packages {
        o.push(format!("{} {}", p.name, p.body));
        o.extend(names(&p.names));
    }
    o.push(format!("{:?}", f.uses));
    o
}

#[test]
fn both_readers_see_the_same() {
    for t in [LIB, LEAF, TOP, CORES] {
        let (tree, scan) = (parse(t, Path::new("x.vhd")), scan_only(t, Path::new("x.vhd")));
        assert!(tree.parsed && !scan.parsed);
        for (a, b) in dump(&tree).iter().zip(&dump(&scan)) {
            assert_eq!(a, b);
        }
        assert_eq!(dump(&tree).len(), dump(&scan).len());
    }
    // and on whole files, when there are some: `BLOX_TEST_VHDL=<folder>`
    let Some(dir) = std::env::var_os("BLOX_TEST_VHDL") else { return };
    let (mut n, mut bad) = (0, Vec::new());
    let mut todo = vec![PathBuf::from(dir)];
    while let Some(d) = todo.pop() {
        for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
            let p = e.path();
            if p.is_dir() && !p.is_symlink() {
                todo.push(p);
            } else if p.extension().is_some_and(|x| x.eq_ignore_ascii_case("vhd")) {
                let Ok((text, _)) = crate::vhdfile::read(&p) else { continue };
                let (tree, scan) = (parse(&text, &p), scan_only(&text, &p));
                n += 1;
                if tree.parsed && dump(&tree) != dump(&scan) {
                    let (a, b) = (dump(&tree), dump(&scan));
                    let k = a.iter().zip(&b).position(|(x, y)| x != y).unwrap_or(a.len().min(b.len()));
                    bad.push(format!("{}\n  tree {:?}\n  scan {:?}", p.display(), a.get(k), b.get(k)));
                }
            }
        }
    }
    println!("{n} files, {} read differently\n{}", bad.len(), bad.iter().take(20).cloned().collect::<Vec<_>>().join("\n"));
}

#[test]
fn a_half_typed_file_is_still_indexed() {
    let text = LEAF.replace("  p_cnt : process", "  u_new : entity work.\n  p_cnt : process");
    let f = parse(&text, Path::new("leaf.vhd"));
    assert!(!f.parsed);
    assert_eq!(f.entities[0].ports.len(), 4);
    assert!(f.archs[0].insts.iter().filter(|i| i.unit == "slow_core").count() == 2 && f.archs[0].signals.len() == 7, "{:?}", f.archs[0]);
}

#[test]
fn constant_expressions() {
    let idx = index();
    let env = idx.env_for("top");
    for (e, want) in [
        ("2 + 3 * 4", 14),
        ("-7 mod 4", -3),
        ("(-7) mod 4", 1),
        ("(-7) rem 4", -3),
        ("2 ** 10 - 1", 1023),
        ("16#ff# + 1_000", 1255),
        ("abs (3 - 5)", 2),
        ("width", 8),
        ("work.defs.WIDTH * 2", 16),
        ("later", 5),
        ("clog2(depth_c)", 7),
        ("clog2(128)", 7),
        ("integer(ceil(log2(real(depth_c))))", 7),
        ("maximum(3, width)", 8),
        ("on_c'length", 4),
        ("a'high", 11),
        ("a(6 downto 2)'length", 5),
        ("word'left", 15),
    ] {
        assert_eq!(eval(e, &env), Some(want), "{e}");
    }
    for (e, want) in [("on_c(0) and not on_c(1)", true), ("or(on_c(2 downto 1))", false), ("or(on_c(3 downto 2) & on_c(0 downto 0))", true), ("width = 8 or later > 9", true), ("\"ab\" = \"ac\"", false), ("fast = off", false), ("'1' = '1'", true)] {
        assert_eq!(truth(e, &env), Some(want), "{e}");
    }
    // not known, not guessed: a signal, a function of its own, a division by
    // zero, a clog2 that packages disagree on, too large a number
    for e in ["a", "a(0)", "f(3)", "1 / 0", "clog2(1)", "2 ** 200", "9999999999999999999999", "", "(", "3 +", "width'foo"] {
        assert_eq!((eval(e, &env), truth(e, &env)), (None, None), "{e}");
    }
    let r = range_of("a'reverse_range", &env).unwrap();
    assert_eq!((r.text().as_str(), r.len()), ("0 to 11", 12));
    assert_eq!(range_of("mode_t", &env).unwrap().text(), "0 to 2");
    assert_eq!(shape_of("work.defs.word", &env), Shape::Vec(15, 0));
    assert_eq!(shape_of("std_logic_vector(later - 6 downto 0)", &env), Shape::Empty);
    assert_eq!(shape_of("std_logic_vector(nothing downto 0)", &env), Shape::Unknown);
    // a constant of itself ends
    let mut n = Names::default();
    n.constant("x", "integer", "x + 1");
    n.constant("y", "integer", "z");
    n.constant("z", "integer", "y");
    let env = Env::new(vec![n.into()]);
    assert_eq!((eval("x", &env), eval("y", &env)), (None, None));
}

#[test]
fn each_instance_has_its_own_widths() {
    let idx = index();
    let w = |n: &str| idx.resolve_net("top", n).map(|(_, s)| s.shape).unwrap_or_else(|e| panic!("{n}: {e}"));
    // its generics, by name and by position; what its open port is connected to
    assert_eq!((w("u_a/cnt"), w("u_b/cnt")), (Shape::Vec(4, 0), Shape::Vec(2, 0)));
    assert_eq!((w("u_a/q_o"), w("u_b/q_o")), (Shape::Vec(16, 0), Shape::Vec(4, 0)));
    assert_eq!((w("u_a/copy"), w("u_b/copy"), w("u_b/d_i")), (Shape::Vec(11, 0), Shape::Vec(6, 2), Shape::Vec(6, 2)));
    assert_eq!((w("u_a/two"), w("u_b/two")), (Shape::Vec(23, 0), Shape::Vec(9, 0)));
    // the architecture's WIDTH, not the package's; a subtype of the package with it
    assert_eq!((w("u_a/wide"), w("u_a/w")), (Shape::Vec(17, 0), Shape::Vec(15, 0)));
    // the loop variable in a generic map and in a slice
    assert_eq!((w("ch_gen[3].on_gen.u_c/q_o"), w("ch_gen[3].on_gen.u_c/copy")), (Shape::Vec(4, 0), Shape::Vec(3, 0)));
    // signals of generates and blocks
    assert_eq!((w("ch_gen[2].t"), w("blk.b"), w("blk.b[15]")), (Shape::Bit, Shape::Vec(15, 0), Shape::Vec(15, 0)));
    // the architecture an instance names
    assert_eq!(w("blk.u_d/only_sim"), Shape::Bit);
    let no = |n: &str| idx.resolve_net("top", n).unwrap_err();
    assert!(no("blk.u_d/cnt").contains("no signal or port"));
    assert!(no("u_a/cnt[5]").contains("no bit 5") && no("u_a/done_o[0]").contains("single bit"));
    // what is not built, and why
    assert!(no("ch_gen[1].on_gen.u_c/cnt").contains("not built here (on_gen: on_c(i) is false)"), "{}", no("ch_gen[1].on_gen.u_c/cnt"));
    assert!(no("ch_gen[4].on_gen.u_c/cnt").contains("no iteration 4 (0 to 3)"));
    assert!(no("u_a/mode_gen.s/clk_i").contains("not built here"));
    // the branch of an if-generate this instance has
    let unit = |n: &str| idx.resolve_net("top", n).unwrap().0;
    assert_eq!((unit("u_a/fast_gen.u/clk_i"), unit("u_b/fast_gen.u/clk_i")), ("slow_core".to_string(), "fast_core".to_string()));
    assert_eq!(unit("u_a/mode_gen.m/z"), "black_box");
}

#[test]
fn names_as_the_tools_write_them() {
    let idx = index();
    for n in ["ch_gen[3].on_gen.u_c/cnt[2]", "\\ch_gen(3)\\.on_gen.u_c/cnt[2]", "ch_gen_3..on_gen.u_c/cnt[2]", "ch_gen.3.on_gen.u_c/cnt[2]", "CH_GEN[3].On_Gen.U_C/Cnt[2]"] {
        assert!(idx.resolve_net("top", n).is_ok(), "{n}: {:?}", idx.resolve_net("top", n));
        assert_eq!(crate::design::plain_name(n), "ch_gen[3].on_gen.u_c/cnt[2]");
    }
    // an output is the net above it: a bit worked out, a signal of the generate
    assert_eq!(idx.synth_name("top", "u_a/done_o").as_deref(), Some("ticks[2]"));
    assert_eq!(idx.synth_name("top", "ch_gen[3].on_gen.u_c/done_o").as_deref(), Some("ch_gen[3].t"));
    assert_eq!(idx.synth_name("top", "u_a/fast_gen.u/clk_i").as_deref(), Some("clk_i_c"));
    let kids: Vec<String> = idx.net_children("top", "").into_iter().map(|k| k.0).collect();
    for k in ["u_a/", "ch_gen[0].on_gen.u_c/", "ch_gen[3].on_gen.u_c/", "ch_gen[1].t", "blk.b", "clk_i"] {
        assert!(kids.iter().any(|x| x == k), "{k}: {kids:?}");
    }
    assert!(!kids.iter().any(|k| k.contains("[1].on_gen") || k.contains("none_gen")), "{kids:?}");
    assert_eq!(idx.instance_paths("top", "fast_core"), vec!["u_b/fast_gen.u"]);
}

#[test]
fn the_tree_says_what_is_not_built() {
    let idx = index();
    let rows: Vec<(usize, String, String, bool)> = idx.hierarchy("top").into_iter().map(|r| (r.depth, r.label, r.unit, r.off.is_none())).collect();
    let has = |d: usize, l: &str, u: &str, on: bool| assert!(rows.iter().any(|r| *r == (d, l.into(), u.into(), on)), "{l}: {rows:?}");
    has(1, "u_a", "leaf", true);
    has(2, "fast_gen.u", "slow_core", true);
    has(2, "fast_gen.u", "fast_core", false);
    has(1, "ch_gen[0..3].on_gen.u_c", "leaf", true);
    has(1, "none_gen[].u_n", "leaf", false);
    // a unit that contains itself ends
    let f = parse("entity r is end entity;\narchitecture a of r is begin u : entity work.r; end architecture;\n", Path::new("r.vhd"));
    assert_eq!(Index::build([f].iter()).hierarchy("r").len(), 2);
}

#[test]
fn a_unit_that_is_there_twice() {
    // an entity wins over a component of its name, in any order
    let e = parse("entity black_box is port (z : out bit; y : in bit); end entity;\n", Path::new("bb.vhd"));
    for order in [[&files()[0], &e], [&e, &files()[0]]] {
        assert_eq!(Index::build(order.into_iter()).ports("black_box").unwrap().len(), 2);
    }
    let a = files();
    assert!(matches!(&a[2].archs[0].gens[1].kind, GenKind::If { before, cond: None } if before.len() == 1), "{:?}", a[2].archs[0].gens);
}
