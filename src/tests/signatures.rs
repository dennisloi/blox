//! The argument of a function or a procedure being typed.

use super::*;
use crate::signature::{calls, describe, read, standard, Call};

fn call(name: &str, at: usize, named: Option<&str>) -> Call {
    Call { name: name.into(), at, named: named.map(str::to_string) }
}

#[test]
fn which_argument() {
    assert_eq!(calls("a and b"), []);
    assert_eq!(calls("f("), [call("f", 0, None)]);
    assert_eq!(calls("f(a, g(1), "), [call("f", 2, None)]);
    assert_eq!(calls("f(a, g(1, "), [call("g", 1, None), call("f", 1, None)]);
    assert_eq!(calls("work.pkg.f(a, (b + "), [call("f", 1, None)]);
    assert_eq!(calls("f(\"(,\", ',', x => a, size => "), [call("f", 3, Some("size"))]);
    assert_eq!(calls("f(a) + b, "), []);
    assert_eq!(calls("f(\"ab"), []);
    assert_eq!(calls("f (a)(3, "), [], "{:?}", calls("f (a)(3, "));
}

const PKG: &str = "library ieee;
use ieee.std_logic_1164.all;

package util is
  -- function not_me (x : bit) return bit;
  function parity (data : std_logic_vector; signal odd, inv : in boolean := false) return std_logic;
  function parity (n : natural) return std_logic;
  impure function answer return natural;
  procedure send (
    signal clk : in std_logic; -- the clock; it runs
    signal q : out std_logic_vector(7 downto 0);
    constant value : in natural
  );
  type t is protected
    procedure add (n : natural);
  end protected t;
end package util;

package body util is
  function parity (n : natural) return std_logic is
  begin
    return '0';
  end function parity;
end package body util;
";

#[test]
fn the_declarations_of_a_package() {
    let l = read(PKG);
    let all: Vec<String> = l.iter().map(|s| format!("{}({}){}", s.name, s.params.iter().map(|(n, w)| format!("{n}: {w}")).collect::<Vec<_>>().join("; "), s.result)).collect();
    assert_eq!(
        all,
        [
            "parity(data: std_logic_vector; odd: boolean := false; inv: boolean := false)std_logic",
            "parity(n: natural)std_logic",
            "answer()natural",
            "send(clk: std_logic; q: out std_logic_vector(7 downto 0); value: natural)",
            "add(n: natural)",
        ]
    );
    // the one with that many
    assert_eq!(describe(&call("parity", 0, None), &l[..2]).unwrap(), "data : std_logic_vector · parity(data, odd, inv) → std_logic");
    assert_eq!(describe(&call("parity", 0, Some("n")), &l[..2]).unwrap(), "n : natural · parity(n) → std_logic");
    assert_eq!(describe(&call("parity", 7, None), &l[..2]), None);
    assert_eq!(describe(&call("to_unsigned", 1, None), &[standard("TO_UNSIGNED").unwrap()]).unwrap(), "size : natural · to_unsigned(arg, size) → unsigned");
}

#[test]
fn while_typing() {
    let mut app = fresh();
    app.ws.set_live(Path::new("/x/util.vhd"), PKG);
    let _ = app.ws.index();
    let hint = |app: &App| app.port_hint.clone().map(|h| h.1).unwrap_or_default();
    typ(&mut app, "entity e is\nend entity;\narchitecture a of e is\nfunction twice (n : natural; m : natural := 2) return natural is\nbegin\nreturn n * m;\nend function;\nsignal s : unsigned(3 downto 0);\nsignal p, clk : std_logic;\nbegin\n");
    typ(&mut app, "s <= to_unsigned(twice(");
    assert_eq!(hint(&app), "ⓘ n : natural · twice(n, m) → natural");
    typ(&mut app, "1, ");
    assert_eq!(hint(&app), "ⓘ m : natural := 2 · twice(n, m) → natural");
    typ(&mut app, "3), ");
    assert_eq!(hint(&app), "ⓘ size : natural · to_unsigned(arg, size) → unsigned");
    assert!(screen(&mut app, 140, 40).contains("ⓘ size : natural"));
    typ(&mut app, "4);\np <= parity(s, ");
    assert_eq!(hint(&app), "ⓘ odd : boolean := false · parity(data, odd, inv) → std_logic");
    typ(&mut app, "true, false);\nprocess is\nbegin\nsend(clk, ");
    assert_eq!(hint(&app), "ⓘ q : out std_logic_vector(7 downto 0) · send(clk, q, value)");
    key(&mut app, KeyCode::Esc);
    assert!(!hint(&app).contains("send"), "{}", hint(&app));
}

/// What the packages the file uses declare is offered like its own names.
#[test]
fn names_of_the_packages_used() {
    const DEFS: &str = "package Defs is
  constant DATA_W : natural := 8;
  type data_t is array (natural range <>) of bit;
  type data_rec_t is record
    a : bit;
  end record data_rec_t;
  function data_of (n : natural) return bit;
end package Defs;

package body defs is
  constant DATA_HIDDEN : natural := 1;
  function data_hidden_f (n : natural) return bit is
  begin
    return '0';
  end function;
  function data_of (n : natural) return bit is
  begin
    return data_hidden_f(n);
  end function data_of;
end package body defs;
";
    let start = |used: &str| {
        let mut app = fresh();
        app.ws.set_live(Path::new("/x/defs.vhd"), DEFS);
        let _ = app.ws.index();
        typ(&mut app, &format!("{used}entity e is\nend entity;\narchitecture a of e is\n"));
        app
    };
    let items = |app: &App| app.popup.as_ref().map(|p| p.items.iter().map(|(l, d)| format!("{l} | {d}")).collect::<Vec<_>>()).unwrap_or_default();
    let mut app = start("use work.defs.all;\n");
    typ(&mut app, "signal s : dat");
    assert_eq!(items(&app), ["data_rec_t | record · defs", "data_t(… downto 0) | array · defs"]);
    key(&mut app, KeyCode::Down);
    key(&mut app, KeyCode::Tab);
    typ(&mut app, "3;");
    assert!(app.compiled.text.contains("signal s : data_t(3 downto 0);"), "{}", app.compiled.text);
    typ(&mut app, "begin\nq <= data");
    assert_eq!(items(&app), ["DATA_W | constant : natural := 8 · defs", "data_of(…) | function → bit · defs"]);
    key(&mut app, KeyCode::Down);
    key(&mut app, KeyCode::Tab);
    assert_eq!(app.port_hint.clone().unwrap().1, "ⓘ n : natural · data_of(n) → bit");
    // not used: only with its name
    let mut app = start("");
    typ(&mut app, "signal s : dat");
    assert_eq!(items(&app), Vec::<String>::new());
    key(&mut app, KeyCode::Esc);
    let mut app = start("");
    typ(&mut app, "signal s : work.defs.");
    assert_eq!(items(&app), ["data_rec_t | record · defs", "data_t(… downto 0) | array · defs"]);
    typ(&mut app, "data_r");
    key(&mut app, KeyCode::Tab);
    typ(&mut app, ";\nbegin\nq <= defs.");
    assert!(app.compiled.text.contains("signal s : work.defs.data_rec_t;"), "{}", app.compiled.text);
    assert_eq!(items(&app), ["DATA_W | constant : natural := 8 · defs", "data_of(…) | function → bit · defs"]);
}
