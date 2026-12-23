//! The block diagram.

use super::*;

#[test]
fn block_diagram() {
    let root = fixture("diagram");
    let mut ws = crate::workspace::Workspace::open(&root);
    let idx = ws.index().clone();
    // port maps are in the index
    let a = idx.archs.get("top").unwrap();
    let u = a.insts.iter().find(|i| i.label == "u_blink").unwrap();
    assert!(u.ports.iter().any(|(f, a)| f.as_deref() == Some("tick_o") && a == "tick"), "{:?}", u.ports);
    let d = crate::diagram::build(&idx, "top", None, None).unwrap();
    let blink = d.nodes.iter().find(|n| n.label == "u_blink").unwrap();
    // the clock is a badge, not a port
    assert_eq!(blink.clocks, vec!["clk_i".to_string()]);
    assert!(blink.inputs.is_empty());
    assert!(blink.outputs.iter().any(|p| p.name == "tick_o"));
    let text: String = d.canvas.iter().map(|r| r.iter().map(|c| c.ch).collect::<String>() + "\n").collect();
    assert!(text.contains("u_blink") && text.contains("⏱clk_i") && text.contains("gen_ch[0].u_cnt") && text.contains("gen_ch[1].u_cnt"), "{text}");
    // in the app: open, Tab, Enter goes into the module, u comes back
    let mut app = App::new(Some(root.join("src/top.vhd").display().to_string()));
    cmd(&mut app, "diagram");
    assert!(app.diagram.is_some());
    screen(&mut app, 150, 40);
    key(&mut app, KeyCode::Tab);
    key(&mut app, KeyCode::Enter);
    assert_eq!(app.diagram.as_ref().unwrap().d.unit, "blinky");
    let s = screen(&mut app, 150, 40);
    assert!(s.contains("leaf module"), "{s}");
    key(&mut app, KeyCode::Char('u'));
    assert_eq!(app.diagram.as_ref().unwrap().d.unit, "top");
    key(&mut app, KeyCode::Char('q'));
    assert!(app.diagram.is_none());
}

#[test]
fn diagram_generates_and_assignments() {
    let root = fixture("diagen");
    // a for-generate and an assignment between instances
    std::fs::write(
        root.join("src/top.vhd"),
        "library ieee;\nuse ieee.std_logic_1164.all;\nentity top is\n  port (clk_i : in std_logic; led_o : out std_logic_vector(3 downto 0); lvds_o : out std_logic);\nend entity top;\narchitecture rtl of top is\n  signal ticks : std_logic_vector(1 downto 0);\n  signal mid : std_logic;\nbegin\n  gen_ch: for i in 0 to 1 generate\n    u_cnt : entity work.blinky port map (clk_i => clk_i, led_o => open, tick_o => ticks(i));\n  end generate;\n  mid <= ticks((0 + 1) mod 2);\n  u_last : entity work.sink port map (clk_i => clk_i, d_i => mid);\n  lvds_o <= ticks(0);\nend architecture rtl;\n",
    )
    .unwrap();
    std::fs::write(root.join("src/sink.vhd"), "library ieee;\nuse ieee.std_logic_1164.all;\nentity sink is\n  port (clk_i : in std_logic; d_i : in std_logic);\nend entity sink;\narchitecture rtl of sink is\nbegin\nend architecture rtl;\n").unwrap();
    let mut ws = crate::workspace::Workspace::open(&root);
    let idx = ws.index().clone();
    let a = idx.archs.get("top").unwrap();
    let turns = a.turns(&a.insts[0].scope, &a.env, &|_| vec![]);
    assert_eq!(turns.iter().map(|t| (t.prefix.as_str(), t.vars[0].1)).collect::<Vec<_>>(), vec![("gen_ch[0].", 0), ("gen_ch[1].", 1)]);
    assert_eq!(a.assigns.len(), 2, "{:?}", a.assigns);
    let d = crate::diagram::build(&idx, "top", None, None).unwrap();
    let labels: Vec<&str> = d.nodes.iter().map(|n| n.label.as_str()).collect();
    assert!(labels.contains(&"gen_ch[0].u_cnt") && labels.contains(&"gen_ch[1].u_cnt"), "{labels:?}");
    let k = |l: &str| d.nodes.iter().position(|n| n.label == l).unwrap();
    // gen_ch[1].u_cnt drives u_last through `mid <= ticks(1)`; gen_ch[0] doesn't
    assert!(d.edges.iter().any(|e| e.d == k("gen_ch[1].u_cnt") && e.s == k("u_last")), "{:?}", d.edges);
    assert!(!d.edges.iter().any(|e| e.d == k("gen_ch[0].u_cnt") && e.s == k("u_last")));
    // and gen_ch[0] reaches the output lvds_o
    assert!(d.edges.iter().any(|e| e.d == k("gen_ch[0].u_cnt") && e.s == k("outputs")));
}

#[test]
fn diagram_back_after_source() {
    let root = fixture("diaback");
    let mut app = App::new(Some(root.join("src/top.vhd").display().to_string()));
    cmd(&mut app, "diagram");
    screen(&mut app, 150, 40);
    key(&mut app, KeyCode::Tab);
    key(&mut app, KeyCode::Tab);
    key(&mut app, KeyCode::Char('l'));
    let (sel, ox) = { let v = app.diagram.as_ref().unwrap(); (v.sel_box, v.ox) };
    key(&mut app, KeyCode::Char('o'));
    assert!(app.diagram.is_none());
    assert_eq!(app.file.as_ref().map(|f| f.ends_with("blinky.vhd")), Some(true));
    app.on_key(KeyEvent::new(KeyCode::Char('o'), KeyModifiers::CONTROL));
    let v = app.diagram.as_ref().expect("back in the diagram");
    assert_eq!((v.sel_box, v.ox), (sel, ox));
}

#[test]
fn diagram_processes_and_wire_colors() {
    let root = fixture("diaproc");
    // a process between two instances, a literal, a constant and a register of its own
    std::fs::write(
        root.join("src/top.vhd"),
        "library ieee;\nuse ieee.std_logic_1164.all;\nentity top is\n  port (clk_i : in std_logic; rst_i : in std_logic; led_o : out std_logic_vector(3 downto 0));\nend entity top;\narchitecture rtl of top is\n  constant ON_C : std_logic := '1';\n  signal tick, mid, own : std_logic;\nbegin\n  u_blink : entity work.blinky port map (clk_i => clk_i, led_o => open, tick_o => tick);\n  p_mid: process (clk_i)\n  begin\n    if rising_edge(clk_i) then\n      if rst_i = '1' then\n        mid <= '0';\n      else\n        own <= not own;\n        mid <= tick and own;\n      end if;\n    end if;\n  end process;\n  u_last : entity work.sink port map (clk_i => clk_i, d_i => mid, e_i => ON_C, f_i => x\"1\");\nend architecture rtl;\n",
    )
    .unwrap();
    std::fs::write(root.join("src/sink.vhd"), "library ieee;\nuse ieee.std_logic_1164.all;\nentity sink is\n  port (clk_i : in std_logic; d_i : in std_logic; e_i : in std_logic; f_i : in std_logic_vector(3 downto 0));\nend entity sink;\narchitecture rtl of sink is\nbegin\nend architecture rtl;\n").unwrap();
    let mut ws = crate::workspace::Workspace::open(&root);
    let idx = ws.index().clone();
    let a = idx.archs.get("top").unwrap();
    assert_eq!(a.procs.len(), 1);
    assert!(a.assigns.iter().filter(|x| x.process == Some(0)).count() == 3, "{:?}", a.assigns);
    let d = crate::diagram::build(&idx, "top", None, None).unwrap();
    let k = |l: &str| d.nodes.iter().position(|n| n.label == l).unwrap_or_else(|| panic!("{l}: {:?}", d.nodes.iter().map(|n| &n.label).collect::<Vec<_>>()));
    let p = &d.nodes[k("p_mid")];
    // reads tick, drives mid; clk is its clock, rst its reset, `own` stays inside
    assert_eq!(p.inputs.iter().map(|x| x.name.as_str()).collect::<Vec<_>>(), vec!["tick"]);
    assert_eq!(p.outputs.iter().map(|x| x.name.as_str()).collect::<Vec<_>>(), vec!["mid"]);
    assert_eq!(p.clocks, vec!["clk_i".to_string()]);
    assert_eq!(p.resets, vec!["rst_i".to_string()]);
    assert!(d.edges.iter().any(|e| e.d == k("u_blink") && e.s == k("p_mid")));
    assert!(d.edges.iter().any(|e| e.d == k("p_mid") && e.s == k("u_last")));
    // a constant and a literal are not nets
    let last = &d.nodes[k("u_last")];
    assert!(last.inputs.iter().filter(|x| x.name != "d_i").all(|x| x.net.is_none()), "{:?}", last.inputs);
    // colours: all wires coloured; with a box selected, the others dim
    let inks = |d: &crate::diagram::Diagram| d.canvas.iter().flatten().map(|c| c.ink).collect::<Vec<_>>();
    assert!(inks(&d).iter().any(|i| matches!(i, crate::diagram::Ink::Net(_))));
    assert!(!inks(&d).iter().any(|i| matches!(i, crate::diagram::Ink::NetDim)));
    let mut d2 = crate::diagram::build(&idx, "top", None, Some(k("u_last"))).unwrap();
    let i2 = inks(&d2);
    assert!(i2.iter().any(|i| matches!(i, crate::diagram::Ink::Net(_))) && i2.iter().any(|i| matches!(i, crate::diagram::Ink::NetDim)));
    d2.redraw(&idx, Some(&d2.nets[0].clone()), None);
    assert!(inks(&d2).iter().any(|i| matches!(i, crate::diagram::Ink::WireSel)));
    // Enter on the process: its source
    let mut app = App::new(Some(root.join("src/top.vhd").display().to_string()));
    cmd(&mut app, "diagram");
    screen(&mut app, 150, 40);
    let boxes: Vec<usize> = (0..app.diagram.as_ref().unwrap().d.nodes.len()).filter(|&i| !app.diagram.as_ref().unwrap().d.nodes[i].pseudo).collect();
    let pos = boxes.iter().position(|&i| app.diagram.as_ref().unwrap().d.nodes[i].label == "p_mid").unwrap();
    for _ in 0..=pos {
        key(&mut app, KeyCode::Tab);
    }
    key(&mut app, KeyCode::Enter);
    assert!(app.diagram.is_none());
    assert!(app.msg.as_ref().map(|m| m.0.contains("p_mid")).unwrap_or(false), "{:?}", app.msg);
}

#[test]
fn diagram_ctrl_hjkl_moves_between_boxes() {
    let root = fixture("diactrl");
    let mut app = App::new(Some(root.join("src/top.vhd").display().to_string()));
    cmd(&mut app, "diagram");
    screen(&mut app, 150, 40);
    let ctrl = |app: &mut App, c: char| app.on_key(KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL));
    ctrl(&mut app, 'j');
    let first = app.diagram.as_ref().unwrap().sel_box.expect("a box");
    // every box can be reached, and moving there and back returns
    let d = &app.diagram.as_ref().unwrap().d;
    let below = d.nodes.iter().enumerate().any(|(k, n)| !n.pseudo && k != first && n.y > d.nodes[first].y + d.nodes[first].h);
    ctrl(&mut app, 'j');
    let second = app.diagram.as_ref().unwrap().sel_box.unwrap();
    assert_eq!(second != first, below);
    if below {
        ctrl(&mut app, 'k');
        assert_eq!(app.diagram.as_ref().unwrap().sel_box, Some(first));
    }
}

#[test]
fn processes_in_the_diagram() {
    let root = fixture("diagproc");
    let f = root.join("src/top.vhd");
    let top = std::fs::read_to_string(&f).unwrap();
    let top = top.replace("  signal tick : std_logic;", "  signal tick : std_logic;\n  signal q_s : std_logic;\n  signal c_s : std_logic;").replace("  lvds_o <= tick;", "  p_reg: process (clk_i) is\n  begin\n    if rising_edge(clk_i) then\n      q_s <= tick;\n    end if;\n  end process p_reg;\n  p_mix: process (all) is\n  begin\n    c_s <= q_s and tick;\n  end process p_mix;\n  lvds_o <= c_s;");
    std::fs::write(&f, &top).unwrap();
    let mut app = App::new(Some(f.display().to_string()));
    cmd(&mut app, "diagram");
    let s = screen(&mut app, 200, 60);
    assert!(s.contains("p_reg") && s.contains("clocked process"), "{s}");
    assert!(s.contains("p_mix") && s.contains("combinational process"), "{s}");
    assert!(s.contains("┄"), "a dashed frame: {s}");
    // tick: u_blink -> p_mix skips p_reg's column: wired over a lane, not a tag
    let idx = app.ws.index().clone();
    let d = crate::diagram::build(&idx, "top", None, None).unwrap();
    let col = |l: &str| d.nodes.iter().find(|n| n.label == l).map(|n| n.col).unwrap();
    assert!(col("p_mix") > col("u_blink") + 1, "a net that skips a column");
    assert!(d.nodes.iter().all(|n| n.inputs.iter().chain(n.outputs.iter()).all(|p| !p.tag)), "every net wired");
    let blink = d.nodes.iter().position(|n| n.label == "u_blink").unwrap();
    let po = d.nodes[blink].outputs.iter().position(|p| p.name == "tick_o").unwrap();
    let cells = &d.net_cells[&format!("{blink}:{po}")];
    let top_box = d.nodes.iter().filter(|n| !n.pseudo).map(|n| n.y).min().unwrap();
    assert!(cells.iter().any(|&(_, y)| y < top_box), "over a lane above the boxes");
}

#[test]
fn diagram_places_parallel_paths_side_by_side() {
    // in -> a -> b0, b1 (both fed by a) -> m0, m1 -> hub, and the hub loops
    // back to b0 / b1 (as a ring wrapper does); u_clk has no wires
    let root = fixture("diagplace");
    let f = root.join("src/top.vhd");
    let src = "library ieee;\nuse ieee.std_logic_1164.all;\n\nentity top is\n  port (clk_i : in std_logic; d_i : in std_logic; q_o : out std_logic);\nend entity top;\n\narchitecture rtl of top is\n  signal a_s, b0_s, b1_s, m0_s, m1_s, r0_s, r1_s : std_logic;\nbegin\n  u_clk : entity work.clkgen port map (clk_i => clk_i);\n  u_a : entity work.stage port map (x_i => d_i, y_o => a_s);\n  u_b0 : entity work.gen2 port map (x_i => a_s, p_i => r0_s, y_o => b0_s);\n  u_b1 : entity work.gen2 port map (x_i => a_s, p_i => r1_s, y_o => b1_s);\n  u_m0 : entity work.stage port map (x_i => b0_s, y_o => m0_s);\n  u_m1 : entity work.stage port map (x_i => b1_s, y_o => m1_s);\n  u_hub : entity work.hub port map (a_i => m0_s, b_i => m1_s, r0_o => r0_s, r1_o => r1_s, q_o => q_o);\nend architecture rtl;\n";
    std::fs::write(&f, src).unwrap();
    std::fs::write(root.join("src/cells.vhd"), "library ieee;\nuse ieee.std_logic_1164.all;\nentity stage is port (x_i : in std_logic; y_o : out std_logic); end entity;\narchitecture rtl of stage is begin y_o <= x_i; end architecture;\nlibrary ieee;\nuse ieee.std_logic_1164.all;\nentity gen2 is port (x_i : in std_logic; p_i : in std_logic; y_o : out std_logic); end entity;\narchitecture rtl of gen2 is begin y_o <= x_i and p_i; end architecture;\nlibrary ieee;\nuse ieee.std_logic_1164.all;\nentity hub is port (a_i, b_i : in std_logic; r0_o, r1_o, q_o : out std_logic); end entity;\narchitecture rtl of hub is begin r0_o <= a_i; r1_o <= b_i; q_o <= a_i; end architecture;\nlibrary ieee;\nuse ieee.std_logic_1164.all;\nentity clkgen is port (clk_i : in std_logic); end entity;\narchitecture rtl of clkgen is begin end architecture;\n").unwrap();
    let mut app = App::new(Some(f.display().to_string()));
    let idx = app.ws.index().clone();
    let d = crate::diagram::build(&idx, "top", None, None).unwrap();
    let col = |l: &str| d.nodes.iter().find(|n| n.label == l).map(|n| n.col).expect(l);
    assert_eq!(col("u_b0"), col("u_b1"), "parallel paths share a column");
    assert_eq!(col("u_m0"), col("u_m1"));
    assert!(col("u_hub") > col("u_m0"), "the box closing the loops goes last");
    // the wireless box does not open a column of its own before the data
    assert!(col("u_clk") >= col("u_a"));
    // each box level with (or below) what drives it
    let y = |l: &str| d.nodes.iter().find(|n| n.label == l).map(|n| n.y).unwrap();
    assert!(y("u_m0") >= y("u_b0") && y("u_m1") >= y("u_b1") && y("u_m0") < y("u_m1"));
}
