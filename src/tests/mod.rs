//! Headless tests: the editor is driven with key events, then the compiled
//! VHDL, the diagnostics, the files or the drawn screen are checked. One
//! file per topic; this one has the fixtures and the helpers they share.

use crate::analysis::Resp;
use crate::app::{App, Mode};
use crate::lang::Lang;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use std::path::{Path, PathBuf};
use std::time::Duration;

mod board;
mod chains;
mod changes;
mod clocks;
mod consistency;
mod constraints;
mod design;
mod diagram;
mod drivers;
mod docs;
mod editing;
mod files;
mod fsm;
mod git;
mod lines;
mod live;
mod mouse;
mod operators;
mod project;
mod refactor;
mod results;
mod resets;
mod drawing;
mod safety;
mod screen;
mod signatures;
mod simulate;
mod statements;
mod states;
mod subprograms;
mod suggestions;
mod tasks;
mod testbench;
mod typing;
mod wave;
mod widths;

pub(crate) const TYPED: &str = "library ieee;
use ieee.std_logic_1164.all;
use ieee.numeric_std.all;
entity counter is
clk : in std_logic;
rst : in std_logic;
q : out std_logic_vector(7 downto 0));
end entity;
architecture rtl of counter is
signal cnt : unsigned(7 downto 0) := (others => '0');
begin
p_count: process (clk)
begin
if rising_edge(clk) then
if rst = '1' then
cnt <= (others => '0');
elsif cnt = 10 then
cnt <= cnt;
else
cnt <= cnt + 1;
end if;
end if;
end process;
q <= std_logic_vector(cnt);
end architecture;
";

pub(crate) const EXPECTED: &str = "library ieee;
use ieee.std_logic_1164.all;
use ieee.numeric_std.all;
entity counter is
  port (
    clk : in    std_logic;
    rst : in    std_logic;
    q   : out   std_logic_vector(7 downto 0)
  );
end entity counter;
architecture rtl of counter is
  signal cnt : unsigned(7 downto 0) := (others => '0');
begin
  p_count : process (clk) is
  begin
    if (rising_edge(clk)) then
      if (rst = '1') then
        cnt <= (others => '0');
      elsif (cnt = 10) then
        cnt <= cnt;
      else
        cnt <= cnt + 1;
      end if;
    end if;
  end process p_count;
  q <= std_logic_vector(cnt);
end architecture rtl;
";

pub(crate) fn key(app: &mut App, code: KeyCode) {
    app.on_key(KeyEvent::new(code, KeyModifiers::NONE));
}

/// Type text; `\n` = Enter, `\t` = Tab, `\x1b` = Esc.
pub(crate) fn typ(app: &mut App, s: &str) {
    for c in s.chars() {
        match c {
            '\n' => key(app, KeyCode::Enter),
            '\t' => key(app, KeyCode::Tab),
            '\x1b' => key(app, KeyCode::Esc),
            c => key(app, KeyCode::Char(c)),
        }
    }
}

pub(crate) fn fresh() -> App {
    let mut app = App::new(Some("/nonexistent/blox_test_doc".into()));
    app.file = None;
    typ(&mut app, "i");
    assert_eq!(app.mode, Mode::Insert);
    app
}

/// Wait for the diagnostics of the latest edit.
pub(crate) fn diags(app: &mut App) -> Vec<String> {
    // generous: in a full parallel run every test's App parses std/ieee in
    // its own vhdl_lang thread, and those starve each other for minutes
    let deadline = std::time::Instant::now() + Duration::from_secs(300);
    loop {
        let r = app.analyzer_rx().recv_timeout(Duration::from_secs(300)).expect("analyzer");
        let done = matches!(r, Resp::Diags { gen, .. } if gen == app.gen());
        app.on_analysis(r);
        if done {
            return app.diags.iter().map(|d| format!("{}:{} {}", d.line + 1, d.col + 1, d.msg)).collect();
        }
        assert!(std::time::Instant::now() < deadline);
    }
}

pub(crate) fn render(app: &mut App) -> String {
    let backend = ratatui::backend::TestBackend::new(150, 40);
    let mut term = ratatui::Terminal::new(backend).unwrap();
    term.draw(|f| crate::ui::draw(f, app)).unwrap();
    let buf = term.backend().buffer().clone();
    let mut s = String::new();
    for y in 0..buf.area.height {
        for x in 0..buf.area.width {
            s.push_str(buf[(x, y)].symbol());
        }
        s.push('\n');
    }
    s
}

/// A std_logic_vector port used as a counter.
pub(crate) fn counter_app() -> App {
    let mut app = fresh();
    typ(&mut app, "\x1b:module test_module\n");
    typ(&mut app, "clk_i : in std_logic;\nrst_n : in std_logic;\nvalue : out std_logic_vector(10 downto 0));\x1b");
    typ(&mut app, " ps");
    typ(&mut app, "\tclk_i\trst_n\nvalue <= (others => '0');\nelse\nvalue <= value + 1;\x1b");
    app
}

/// Where the tests write: a folder per run. Those of runs that have ended are
/// removed (a thousand of them filled `/tmp`).
pub(crate) fn temp() -> PathBuf {
    static DIR: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    let dir = DIR.get_or_init(|| {
        let all = std::env::temp_dir().join("blox-tests");
        for old in std::fs::read_dir(&all).into_iter().flatten().flatten() {
            let day = std::time::Duration::from_secs(86_400);
            let running = match Path::new("/proc/self").exists() {
                true => Path::new("/proc").join(old.file_name()).exists(),
                false => old.metadata().and_then(|m| m.modified()).is_ok_and(|t| t.elapsed().is_ok_and(|e| e < day)),
            };
            if !running {
                let _ = std::fs::remove_dir_all(old.path());
            }
        }
        all.join(std::process::id().to_string())
    });
    std::fs::create_dir_all(dir).unwrap();
    dir.clone()
}

/// For a folder that no other has: tests run at the same time, and two may
/// give theirs the same name.
pub(crate) fn own() -> String {
    static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    format!("{}-{}", std::process::id(), NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed))
}

pub(crate) fn tmpdir(tag: &str) -> std::path::PathBuf {
    let d = temp().join(format!("blox-{tag}-{}", own()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// The made-up designs and waveforms of tests/data/, in a folder of their
/// own (built in: blox with addons is another package, elsewhere).
pub(crate) fn data(tag: &str) -> std::path::PathBuf {
    let d = tmpdir(&format!("data-{tag}"));
    let files: [(&str, &[u8]); 4] = [
        ("blinky.vhd", include_bytes!("data/blinky.vhd")),
        ("blinky_tb.vhd", include_bytes!("data/blinky_tb.vhd")),
        ("blinky.ghw", include_bytes!("data/blinky.ghw")),
        ("blinky.vcd", include_bytes!("data/blinky.vcd")),
    ];
    for (name, bytes) in files {
        std::fs::write(d.join(name), bytes).unwrap();
    }
    d
}

pub(crate) const TOP: &str = "library ieee;
use ieee.std_logic_1164.all;

entity top is
  port (
    clk_i  : in  std_logic;
    led_o  : out std_logic_vector(3 downto 0);
    lvds_o : out std_logic
  );
end entity top;

architecture rtl of top is
  signal tick : std_logic;
begin
  u_blink : entity work.blinky
    generic map (WIDTH => 8)
    port map (clk_i => clk_i, led_o => led_o, tick_o => tick);
  gen_ch : for i in 0 to 1 generate
    u_cnt : entity work.blinky port map (clk_i => clk_i, led_o => open, tick_o => open);
  end generate;
  lvds_o <= tick;
end architecture rtl;
";

pub(crate) const BLINKY: &str = "library ieee;
use ieee.std_logic_1164.all;
use ieee.numeric_std.all;

entity blinky is
  generic (WIDTH : natural := 24);
  port (
    clk_i  : in  std_logic;
    led_o  : out std_logic_vector(3 downto 0);
    tick_o : out std_logic
  );
end entity blinky;

architecture rtl of blinky is
  signal cnt : unsigned(WIDTH - 1 downto 0) := (others => '0');
begin
  process (clk_i)
  begin
    if rising_edge(clk_i) then
      cnt <= cnt + 1;
    end if;
  end process;
  led_o  <= std_logic_vector(cnt(WIDTH - 1 downto WIDTH - 4));
  tick_o <= cnt(WIDTH - 1);
end architecture rtl;
";

pub(crate) const LPF: &str = "#####################
## PIN ASSIGNMENTS ##
#####################
LOCATE COMP \"clk_i\" SITE \"B12\" ;
LOCATE COMP \"led_o[0]\" SITE \"B12\" ;
LOCATE COMP \"led_o\" SITE \"C13\" ;
LOCATE COMP \"nope_i\" SITE \"ZZ99\" ;
IOBUF PORT \"clk_i\" IO_TYPE=LVCMOS33 ;
FREQUENCY PORT \"clk_i\" 50.000000 MHz ;
FREQUENCY NET \"u_blink/cnt[3]\" 50.000000 MHz ;
FREQUENCY NET \"u_blink/cnt[99]\" 50.000000 MHz ;
FREQUENCY NET \"u_blink/missing\" 50.000000 MHz ;
FREQUENCY NET \"gen_ch[1].u_cnt/cnt[0]\" 50.000000 MHz ;
BLOCK RESETPATHS ;
BLOCK RESETPATHS ;
";

pub(crate) const LDC: &str = "# clocks
create_clock -period 10.000000 -name clk [ get_ports { clk_i } ]
create_clock -period 8.000000 -name clk [ get_nets { tick } ]
set_false_path -from [get_clocks {clk}] -to [get_clocks {nothere}]
set_input_delay 2 -clock [get_clocks {clk}] [get_ports {wrong_i}]
";

pub(crate) const TWO_UNITS: &str = "library ieee;\nuse ieee.std_logic_1164.all;\n\nentity foo is\n  port (clk : in std_logic; q : out std_logic);\nend entity foo;\n\narchitecture rtl of foo is\nbegin\n  q <= clk;\nend architecture rtl;\n\nentity other is\nend entity other;\n\narchitecture sim of other is\nbegin\nend architecture sim;\n";

/// A project folder in the temp dir.
pub(crate) fn fixture(name: &str) -> PathBuf {
    let root = temp().join(format!("blox-ide-{}-{name}", own()));
    let _ = std::fs::remove_dir_all(&root);
    let w = |rel: &str, text: &str| {
        let p = root.join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, text).unwrap();
    };
    w(
        ".blox/project.toml",
        "name = \"demo\"\ntop = \"top\"\nlpf = \"constraints/top.lpf\"\nldc = \"constraints/top.ldc\"\ndevice = \"LFE5UM5G-85F\"\npackage = \"CABGA381\"\nbitstream = \"build/top.bit\"\n\n[tasks]\nbuild = \"echo built\"\ntest = \"echo tested\"\n",
    );
    w("src/top.vhd", TOP);
    w("constraints/top.lpf", LPF);
    w("constraints/top.ldc", LDC);
    w("modules/blinky/hdl/blinky.vhd", BLINKY);
    w("vhdl_ls.toml", "[libraries.src]\nfiles = [\n  \"src/*.vhd\",\n  \"modules/blinky/hdl/*.vhd\",\n]\n");
    root
}

pub(crate) fn screen(app: &mut App, w: u16, h: u16) -> String {
    let mut term = ratatui::Terminal::new(ratatui::backend::TestBackend::new(w, h)).unwrap();
    term.draw(|f| crate::ui::draw(f, app)).unwrap();
    let buf = term.backend().buffer().clone();
    let mut out = String::new();
    for y in 0..h {
        for x in 0..w {
            out.push_str(buf[(x, y)].symbol());
        }
        out.push('\n');
    }
    out
}

pub(crate) fn cmd(app: &mut App, c: &str) {
    typ(app, &format!(":{c}\n"));
}

pub(crate) fn find_row(app: &App, pred: &dyn Fn(&crate::doc::Block) -> bool) -> usize {
    app.rows
        .iter()
        .position(|r| r.kind == crate::doc::RowKind::Header && matches!(&app.doc.node(&r.path).kind, crate::doc::NodeKind::Block(b) if pred(b)))
        .expect("row")
}

/// `.blox/board.toml` of a fixture.
pub(crate) fn set_board(root: &std::path::Path, toml: &str) {
    let f = root.join(".blox/board.toml");
    std::fs::create_dir_all(f.parent().unwrap()).unwrap();
    std::fs::write(f, toml).unwrap();
}

/// Wait for the analyzer's answer to gd / gr / gi / K.
pub(crate) fn lsp_wait(app: &mut App) {
    let t0 = std::time::Instant::now();
    // (a build machine with all the tests at once is slow)
    while app.lsp_pending() && t0.elapsed().as_secs() < 180 {
        app.poll_background();
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}

pub(crate) fn units_file(name: &str) -> PathBuf {
    let dir = temp().join(format!("blox-units-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let f = dir.join("m.vhd");
    std::fs::write(&f, TWO_UNITS).unwrap();
    f
}

pub(crate) fn index_of(root: &Path) -> crate::design::Index {
    let mut ws = crate::workspace::Workspace::open(root);
    ws.index().clone()
}
