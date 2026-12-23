//! What changed, in blocks.

use super::*;
use crate::changes::{changes, listed};

const OLD: &str = "library ieee;
use ieee.std_logic_1164.all;

entity counter is
  generic (
    WIDTH : natural := 8
  );
  port (
    clk_i : in std_logic;
    en_i : in std_logic;
    old_i : in std_logic;
    cnt_o : out std_logic_vector(WIDTH - 1 downto 0)
  );
end entity counter;

architecture rtl of counter is
  type state_t is (IDLE, RUN, HOLD);
  signal state_s : state_t;
  signal cnt_s : unsigned(WIDTH - 1 downto 0); -- counts
  signal a_s : std_logic;
begin
  main : process (clk_i) is
  begin
    if rising_edge(clk_i) then
      case state_s is
        when IDLE =>
          if en_i = '1' then
            state_s <= RUN;
          end if;
        when RUN =>
          cnt_s <= cnt_s + 1;
          a_s <= '0';
        when HOLD =>
          state_s <= IDLE;
      end case;
    end if;
  end process main;
  u_sync : entity work.sync port map (clk_i => clk_i, d_i => old_i, q_o => a_s);
  cnt_o <= std_logic_vector(cnt_s);
end architecture rtl;
";

fn between(old: &str, new: &str) -> Vec<String> {
    let read = |t: &str| crate::import::import(t);
    listed(&changes(&read(old), &read(new))).lines().map(String::from).collect()
}

fn with(rs: &[(&str, &str)]) -> Vec<String> {
    let new = rs.iter().fold(OLD.to_string(), |t, (a, b)| {
        assert!(t.contains(a), "{a}");
        t.replace(a, b)
    });
    between(OLD, &new)
}

#[test]
fn the_same_design_is_no_change() {
    assert!(between(OLD, OLD).is_empty());
    // spaces, capitals, lines; the order of what is declared
    let new = OLD.replace("  signal a_s : std_logic;\n", "").replace("  signal state_s", "  SIGNAL A_S:std_logic;\n\n  signal state_s").replace("cnt_s + 1", "cnt_s+1").replace("if en_i = '1' then", "if   en_i='1'   then");
    assert_ne!(new, OLD);
    assert!(between(OLD, &new).is_empty(), "{:?}", between(OLD, &new));
    // a comment is one, but no more than that
    assert_eq!(with(&[("-- counts", "-- counts up")]), ["~ 1 comment"]);
}

#[test]
fn ports_states_and_statements() {
    assert_eq!(
        with(&[
            ("    old_i : in std_logic;\n", ""),
            ("    en_i : in std_logic;", "    en_i : in std_logic := '1';\n    ready_o : out std_logic;"),
            ("WIDTH : natural := 8", "WIDTH : natural := 16"),
            ("(IDLE, RUN, HOLD)", "(IDLE, RUN, STOP)"),
            ("d_i => old_i", "d_i => en_i"),
        ]),
        [
            "  counter",
            "~ generic WIDTH: default 8 → 16",
            "~ port en_i: default none → '1'",
            "+ port ready_o : out std_logic",
            "- port old_i : in std_logic",
            "  counter(rtl)",
            "+ state STOP: in state_t",
            "- state HOLD: in state_t",
            "  counter(rtl) › u_sync",
            "~ d_i: old_i → en_i",
        ]
    );
    // deep inside
    assert_eq!(
        with(&[("if en_i = '1' then", "if en_i = '1' and a_s = '0' then"), ("cnt_s <= cnt_s + 1;", "cnt_s <= cnt_s + 2;"), ("          state_s <= IDLE;", "          state_s <= IDLE;\n          a_s <= '1';")]),
        [
            "  counter(rtl) › main › if rising_edge(clk_i) › case state_s › when IDLE",
            "~ if: en_i = '1' → en_i = '1' and a_s = '0'",
            "  counter(rtl) › main › if rising_edge(clk_i) › case state_s › when RUN",
            "~ cnt_s: cnt_s + 1 → cnt_s + 2",
            "  counter(rtl) › main › if rising_edge(clk_i) › case state_s › when HOLD",
            "+ a_s <= '1'",
        ]
    );
}

#[test]
fn another_name_is_one_change() {
    assert_eq!(with(&[("cnt_s", "count_s")]), ["  counter(rtl)", "= signal count_s: it was cnt_s"]);
    assert_eq!(with(&[("en_i", "enable_i")]), ["  counter", "= port enable_i: it was en_i"]);
    // and something else in the same statement still shows
    assert_eq!(with(&[("cnt_s + 1", "cnt_s + 3"), ("cnt_s", "count_s")])[1..], ["= signal count_s: it was cnt_s".to_string(), "  counter(rtl) › main › if rising_edge(clk_i) › case state_s › when RUN".into(), "~ count_s: count_s + 1 → count_s + 3".into()]);
    // of a long value, where it differs
    let long = |c: &str| format!("d_i => old_i and ({} and {c} and {})", ["en_i"; 12].join(" or "), ["en_i"; 9].join(" or "));
    let l = with(&[("d_i => old_i", &long("a_s"))]);
    assert!(l[1].starts_with("~ d_i: old_i → old_i and (en_i"), "{l:?}");
    let (x, y) = (OLD.replace("d_i => old_i", &long("a_s")), OLD.replace("d_i => old_i", &long("b_s")));
    assert_eq!(between(&x, &y)[1], "~ d_i: …a_s… → …b_s…");
    // two that have nothing to do with each other
    assert_eq!(with(&[("  signal a_s : std_logic;\n", "  signal a_s : std_logic;\n  signal b_s : std_logic;\n")]), ["  counter(rtl)", "+ signal b_s : std_logic"]);
}

#[test]
fn order_counts_where_it_does() {
    let (x, y) = ("          cnt_s <= cnt_s + 1;\n", "          a_s <= '0';\n");
    let l = with(&[(&format!("{x}{y}"), &format!("{y}{x}"))]);
    assert_eq!(l.len(), 2, "{l:?}");
    assert!(l[1].starts_with("^ ") && l[1].ends_with(": in another place"), "{l:?}");
    // whole blocks
    let new = OLD.replace("  cnt_o <= std_logic_vector(cnt_s);\n", "  cnt_o <= std_logic_vector(cnt_s);\n  extra : process (clk_i) is\n  begin\n    if rising_edge(clk_i) then\n      a_s <= en_i;\n    end if;\n  end process extra;\n");
    assert_eq!(between(OLD, &new), ["  counter(rtl)", "+ extra : process (clk_i) is: 3 rows"]);
    assert_eq!(between(&new, OLD), ["  counter(rtl)", "- extra : process (clk_i) is: 3 rows"]);
    // into a block that is new, out of it, and from one to another
    let sync = "  u_sync : entity work.sync port map (clk_i => clk_i, d_i => old_i, q_o => a_s);\n";
    let inside = |l: &str| format!("  {l} : if WIDTH > 1 generate\n    cnt_o <= (others => '0');\n  {sync}  end generate {l};\n");
    let (bare, one) = (OLD.to_string(), OLD.replace(sync, &inside("g_a")));
    let l = between(&bare, &one);
    assert!(l.contains(&"^ u_sync : entity work.sync: moved into g_a : if WIDTH > 1 generate".to_string()) && l.iter().any(|x| x.starts_with("+ g_a")), "{l:?}");
    let l = between(&one, &bare);
    assert!(l.contains(&"^ u_sync : entity work.sync: moved out of g_a : if WIDTH > 1 generate".to_string()), "{l:?}");
    let two = one.replace(sync, "").replace("  cnt_o <= std_logic_vector(cnt_s);\n", &format!("  cnt_o <= std_logic_vector(cnt_s);\n  g_b : if WIDTH > 2 generate\n  {sync}  end generate g_b;\n"));
    let l = between(&one, &two);
    assert!(l.iter().any(|x| x.starts_with("^ u_sync") && x.contains("moved")) && !l.iter().any(|x| x.starts_with("- ")), "{l:?}");
    // a new unit, a file that was not there
    assert_eq!(between("", OLD).iter().filter(|l| l.contains("entity counter") || l.contains("architecture rtl")).count(), 2);
}

fn git(d: &Path, args: &[&str]) {
    let o = std::process::Command::new("git").arg("-C").arg(d).args(["-c", "user.name=t", "-c", "user.email=t@example.org", "-c", "commit.gpgsign=false"]).args(args).output().unwrap();
    assert!(o.status.success(), "{args:?}: {}", String::from_utf8_lossy(&o.stderr));
}

#[test]
fn since_the_last_commit() {
    let d = tmpdir("changes");
    git(&d, &["init", "-q", "."]);
    std::fs::write(d.join("vhdl_ls.toml"), "[libraries]\nwork.files = ['*.vhd']\n").unwrap();
    std::fs::write(d.join("counter.vhd"), OLD).unwrap();
    std::fs::write(d.join("gone.vhd"), "entity gone is\nend entity gone;\n").unwrap();
    git(&d, &["add", "-A"]);
    git(&d, &["commit", "-q", "-m", "one"]);
    let mut app = App::new(Some(d.join("counter.vhd").display().to_string()));
    app.autosave = false;
    let list = |app: &mut App, c: &str| -> Vec<String> {
        app.picker = None;
        app.msg = None;
        cmd(app, c);
        match &app.picker {
            Some(p) => p.items.iter().map(|i| format!("{}{} | {}", i.tag.map(|t| format!("{t} ")).unwrap_or_default(), i.label, i.detail)).collect(),
            None => vec![app.msg.clone().unwrap().0],
        }
    };
    assert_eq!(list(&mut app, "changes"), ["the design is as it was at HEAD"]);
    // on disk, in a file nobody opened, and in the editor without saving
    std::fs::write(d.join("new.vhd"), "entity new is\nend entity new;\n").unwrap();
    std::fs::remove_file(d.join("gone.vhd")).unwrap();
    app.cur.row = find_row(&app, &|b| b.tpl == "assign" && b.fields[0] == "a_s");
    typ(&mut app, "dd");
    assert_eq!(list(&mut app, "changes"), ["- a_s <= '0' | counter(rtl) › main › if rising_edge(clk_i) › case state_s › when RUN · counter.vhd", "GONE gone.vhd | the file", "NEW new.vhd | the file"]);
    // there: what it was in
    key(&mut app, KeyCode::Enter);
    assert!(app.picker.is_none());
    let here = app.doc.node(&app.row().unwrap().path);
    assert!(matches!(&here.kind, crate::doc::NodeKind::Block(b) if b.tpl == "when" && b.fields[0] == "RUN"));
    // from another file, to the block
    cmd(&mut app, "w");
    cmd(&mut app, &format!("e {}", d.join("new.vhd").display()));
    let l = list(&mut app, "changes");
    assert!(l[0].starts_with("NEW new.vhd") && l[1].starts_with("- a_s <= '0'"), "{l:?}");
    key(&mut app, KeyCode::Down);
    key(&mut app, KeyCode::Enter);
    assert!(app.file.as_ref().unwrap().ends_with("counter.vhd"));
    assert!(matches!(&app.doc.node(&app.row().unwrap().path).kind, crate::doc::NodeKind::Block(b) if b.tpl == "when"));
    // in the git view: in front of the diff of the file, and of a commit
    cmd(&mut app, "git");
    let v = app.git.as_mut().unwrap();
    v.sel[0] = v.rows.iter().position(|(_, i)| v.status.changes[*i].path == "counter.vhd").unwrap();
    v.update_preview();
    assert!(v.preview.starts_with("  counter(rtl) › main") && v.preview.contains("\n- a_s <= '0'\n\ndiff --git"), "{}", v.preview);
    key(&mut app, KeyCode::Char('q'));
    git(&d, &["add", "-A"]);
    git(&d, &["commit", "-q", "-m", "two"]);
    cmd(&mut app, "git log");
    let p = &app.git.as_ref().unwrap().preview;
    let at = |t: &str| p.find(t).unwrap_or_else(|| panic!("{t}\n{p}"));
    assert!(at("two") < at("counter.vhd\n  counter(rtl) › main") && at("- a_s <= '0'\n") < at("gone.vhd\n- entity gone\n") && at("new.vhd\n+ entity new\n") < at("\n---\n"), "{p}");
    key(&mut app, KeyCode::Char('q'));
    // since an older one; a commit there is not
    assert_eq!(list(&mut app, "changes"), ["the design is as it was at HEAD"]);
    assert_eq!(list(&mut app, "changes HEAD~1").len(), 3);
    assert!(list(&mut app, "changes nope")[0].contains("nope"));
}
