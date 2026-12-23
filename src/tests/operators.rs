//! Operators and their operands in a field: the tree, what the keys do to
//! it, how it is drawn.

use super::*;
use crate::expr::{self, Expr, Kind, Paint};

/// The tree with every operation in brackets: `[a + b - c]`.
fn shape(text: &str) -> String {
    fn go(e: &Expr, c: &[char]) -> String {
        let args: Vec<String> = e.args().into_iter().map(|x| go(x, c)).collect();
        match &e.kind {
            Kind::Hole => "?".into(),
            Kind::Leaf => c[e.a..e.b].iter().collect(),
            Kind::Chain(_, ops, _) => {
                let mut s = format!("[{}", args[0]);
                for (o, x) in ops.iter().zip(&args[1..]) {
                    s.push_str(&format!(" {} {x}", o.text));
                }
                s + "]"
            }
            Kind::Unary(o, _) => format!("[{} {}]", o.text, args[0]),
            Kind::Group(_) => format!("({})", args[0]),
            Kind::List(_) => format!("{{{}}}", args.join(", ")),
        }
    }
    go(&expr::parse(text), &text.chars().collect::<Vec<_>>())
}

#[test]
fn operators_bind_as_in_vhdl() {
    for (text, want) in [
        ("a", "a"),
        ("a + b * c - d", "[a + [b * c] - d]"),
        ("(a + b) & c", "[([a + b]) & c]"),
        ("a = b and c /= d", "[[a = b] and [c /= d]]"),
        ("not a = b", "[[not a] = b]"),
        ("not (a and b)", "[not ([a and b])]"),
        ("-a * b + c", "[[- [a * b]] + c]"),
        ("a = -1", "[a = [- 1]]"),
        ("2 ** n - 1", "[[2 ** n] - 1]"),
        ("x\"0F\" & \"00\" & '1'", "[x\"0F\" & \"00\" & '1']"),
        ("resize(a, b'length) + 1", "[{a, b'length} + 1]"),
        ("mem(to_integer(addr) + 1)(3 downto 0)", "{[{addr} + 1], 3, 0}"),
        ("(others => '0')", "{others, '0'}"),
        ("rec.a(i + 1).b & c", "[{[i + 1]} & c]"),
        ("std_logic_vector'(\"00\" & a)", "{[\"00\" & a]}"),
        ("a when b = c else d", "{a, [b = c], d}"),
        ("'1' after 10 ns", "{'1', 10 ns}"),
        ("1.0e-3 * 16#F_F#", "[1.0e-3 * 16#F_F#]"),
        ("a sll 2 and \"mod\"", "[[a sll 2] and \"mod\"]"),
        ("?? a and b", "[[?? a] and b]"),
        ("and v", "[and v]"),
        // being typed
        ("a + ", "[a + ?]"),
        ("a & & b", "[a & ? & b]"),
        ("= b", "[? = b]"),
        ("f(a, ", "{a}"),
        ("(a + b", "([a + b])"),
        ("", "?"),
        ("a )", "a"),
        ("a b", "{a, b}"),
    ] {
        assert_eq!(shape(text), want, "{text}");
    }
}

/// Whatever is in a field: a tree with everything in its place, every
/// character drawn once, and no key that panics.
#[test]
fn any_text_has_a_tree() {
    let words = ["a", "b_s", "(", ")", "'", "\"", "\"01\"", "x\"F\"", "'1'", "+", "-", "&", "and", "OR", "not", "=", "<=", "**", ",", "=>", "downto", "when", " ", "  ", "12", "16#", "1.", "e-", ".", "é", "\\", "?", "/", "mod", "10 ns", "others"];
    let mut seed = 0x1234_5678_9abc_def1u64;
    let mut rnd = |n: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed % n as u64) as usize
    };
    for _ in 0..8_000 {
        let text: String = (0..rnd(9)).map(|_| format!("{}{}", words[rnd(words.len())], if rnd(3) > 0 { " " } else { "" })).collect();
        let n = text.chars().count();
        fn check(e: &Expr, text: &str) {
            let mut last = e.a;
            for x in e.args() {
                assert!(x.a >= last && x.b >= x.a && x.b <= e.b.max(x.a), "{text:?}: {e:?}");
                last = x.b;
                check(x, text);
            }
        }
        let e = expr::parse(&text);
        assert!(e.b <= n, "{text:?}: {e:?}");
        check(&e, &text);
        let mut at = 0;
        for (a, b, _) in expr::paint(&text) {
            assert!(a == at && b > a, "{text:?}");
            at = b;
        }
        assert_eq!(at, n, "{text:?}");
        assert!(expr::stops(&e).iter().all(|s| *s <= n), "{text:?}");
        let ch = rnd(n + 2);
        for with in [false, true] {
            let r = expr::operand(&e, ch, rnd(3), with);
            assert!(r.is_none_or(|(a, b)| a <= b && b <= n), "{text:?} {ch}");
        }
        for op in ["and", "+", "=", "**"] {
            if let Some((t, hole)) = expr::operate(&text, (rnd(4) > 0).then_some(ch), op) {
                assert!(hole <= t.chars().count(), "{text:?} {ch} {op}");
            }
        }
        let _ = (expr::cycle(&text, Some(ch), 1), expr::step(&text, ch, 1), expr::swap(&text, ch), expr::negate(&text), expr::unclear(&e), expr::clear(&text));
    }
}

fn cut(text: &str, at: &str, up: usize, with: bool) -> String {
    let (a, b) = expr::operand(&expr::parse(text), text.find(at).unwrap(), up, with).unwrap();
    text.chars().skip(a).take(b - a).collect()
}

#[test]
fn an_operand_with_and_without_its_operator() {
    let t = "a_s & (b_s + 1) & f(c_s, d_s)";
    assert_eq!(cut(t, "a_s", 0, false), "a_s");
    assert_eq!(cut(t, "a_s", 0, true), "a_s & ");
    assert_eq!(cut(t, "b_s", 0, false), "b_s");
    assert_eq!(cut(t, "b_s", 0, true), "b_s + ");
    assert_eq!(cut(t, "b_s", 1, false), "(b_s + 1)");
    assert_eq!(cut(t, "(b_s", 0, true), " & (b_s + 1)");
    assert_eq!(cut(t, "d_s", 0, false), "d_s");
    assert_eq!(cut(t, "f(", 0, false), "f(c_s, d_s)");
    assert_eq!(cut(t, "f(", 0, true), " & f(c_s, d_s)");
    assert_eq!(cut("not a", "a", 0, true), "not a");
    // the blanks around an operator are the operands'
    assert_eq!(cut("a & b", " &", 0, false), "a");
    assert_eq!(cut("a & (b + c)", " (", 0, false), "(b + c)");
    assert_eq!(cut("a = b", "=", 0, false), "a = b");
}

#[test]
fn an_operator_put_on_an_operand() {
    for (text, at, op, want) in [
        ("a", "a", "+", "a + |"),
        ("a & b", "b", "&", "a & b & |"),
        ("a & b", "a", "&", "a & | & b"),
        ("a + b", "b", "*", "a + b * |"),
        ("a * b", "b", "+", "a * (b + |)"),
        ("a = b", "a", "and", "(a and |) = b"),
        ("a = b", "=", "and", "a = b and |"),
        ("a and b", "and", "or", "(a and b) or |"),
        ("a and b", "and", "and", "a and b and |"),
        ("(a + b) * c", "+", "-", "(a + b - |) * c"),
        ("(a + b) * c", "(", "-", "((a + b) - |) * c"),
        ("not a", "a", "or", "not (a or |)"),
        ("f(a)", "a", "+", "f(a + |)"),
        ("a - b", "-", "=", "a - b = |"),
    ] {
        let (t, hole) = expr::operate(text, text.find(at), op).unwrap();
        assert_eq!(format!("{}|{}", &t[..hole], &t[hole..]), want, "{text} {at} {op}");
    }
}

#[test]
fn operators_and_numbers_stepped() {
    let c = |t: &str, at: &str, d: isize| expr::cycle(t, t.find(at), d).map(|r| r.0);
    assert_eq!(c("a + b", "+", 1).as_deref(), Some("a - b"));
    assert_eq!(c("a and b", "and", 1).as_deref(), Some("a or b"));
    assert_eq!(c("a AND b", "AND", -1).as_deref(), Some("a XNOR b"));
    assert_eq!(c("a <= b", "<=", 1).as_deref(), Some("a > b"));
    // `&` has no other of its kind; a name is no operator
    assert_eq!(c("a & b", "&", 1), None);
    assert_eq!(c("a + b", "a", 1), None);
    // from outside the text: the only one there is
    assert_eq!(expr::cycle("a = '1'", None, 1).map(|r| r.0).as_deref(), Some("a /= '1'"));
    assert_eq!(expr::cycle("a = '1' and b", None, 1), None);
    let s = |t: &str, at: &str, d: i64| expr::step(t, t.find(at).unwrap(), d).map(|r| r.0);
    assert_eq!(s("cnt + 9", "9", 1).as_deref(), Some("cnt + 10"));
    assert_eq!(s("0", "0", -1).as_deref(), Some("0"));
    assert_eq!(s("x\"0F\"", "F", 1).as_deref(), Some("x\"10\""));
    assert_eq!(s("x\"ff\"", "f", 1).as_deref(), Some("x\"00\""));
    assert_eq!(s("\"0011\"", "1", 5).as_deref(), Some("\"1000\""));
    assert_eq!(s("a & '0'", "'0'", 1).as_deref(), Some("a & '1'"));
    assert_eq!(s("true", "t", 1).as_deref(), Some("false"));
    assert_eq!(s("\"00-1\"", "1", 1), None);
    assert_eq!(s("16#FF#", "F", 1), None);
}

#[test]
fn operands_swapped_and_conditions_negated() {
    let s = |t: &str, at: &str| expr::swap(t, t.find(at).unwrap()).map(|r| r.0);
    assert_eq!(s("a & (b + c)", "&").as_deref(), Some("(b + c) & a"));
    assert_eq!(s("a & (b + c)", "+").as_deref(), Some("a & (c + b)"));
    assert_eq!(s("a < 3", "<").as_deref(), Some("3 > a"));
    assert_eq!(s("a - b", "-"), None, "not the same the other way round");
    assert_eq!(s("a - b + c", "+"), None);
    let n = |t: &str| expr::negate(t).unwrap();
    assert_eq!(n("a = '1'"), "a /= '1'");
    assert_eq!(n("a < b"), "a >= b");
    assert_eq!(n("ready"), "not ready");
    assert_eq!(n("not ready"), "ready");
    assert_eq!(n("a = b and c"), "not (a = b and c)");
    assert_eq!(n(&n("a = b and c")), "a = b and c");
}

#[test]
fn what_needs_parentheses_is_said() {
    let u = |t: &str| expr::unclear(&expr::parse(t)).map(|(a, b, _)| t[a..b].to_string());
    assert_eq!(u("(a and b or c) = d").as_deref(), Some("a and b or c"));
    assert_eq!(u("a nand b nand c").as_deref(), Some("a nand b nand c"));
    assert_eq!(u("a and b and (c or d)"), None);
    assert_eq!(u("a - b + c * d / e"), None);
    let c = |t: &str| expr::clear(t);
    assert_eq!(c("a and b or c and d").as_deref(), Some("(a and b) or (c and d)"));
    assert_eq!(c("a or b and c xor d").as_deref(), Some("(a or (b and c)) xor d"));
    assert_eq!(c("f(a nand b nand c)").as_deref(), Some("f((a nand b) nand c)"));
    assert_eq!(c("a and b"), None);
}

#[test]
fn operators_are_drawn_with_their_blanks() {
    use crate::expr::Does::*;
    use Paint::*;
    assert_eq!(expr::paint("a & (b + c)"), [(0, 1, Operand(0)), (1, 4, Operator(Join)), (4, 6, Operand(1)), (6, 9, Operator(Calculate)), (9, 11, Operand(1))]);
    assert_eq!(expr::paint("not a"), [(0, 4, Operator(Logic)), (4, 5, Operand(0))]);
}

const SOURCE: &str = "library ieee;
use ieee.std_logic_1164.all;

entity e is
  port (
    a_i : in  std_logic_vector(7 downto 0);
    b_i : in  std_logic_vector(7 downto 0);
    q_o : out std_logic_vector(15 downto 0)
  );
end entity e;

architecture rtl of e is
  signal ok_s : std_logic;
begin
  q_o <= a_i & (b_i xor x\"0F\");
  ok_s <= '1' when a_i = b_i else '0';
end architecture rtl;
";

/// The source open, the cursor on field `f` of the row that drives `target`.
fn opened(target: &str, f: usize) -> App {
    let dir = tmpdir("operators");
    let file = dir.join("e.vhd");
    std::fs::write(&file, SOURCE).unwrap();
    let mut app = App::new(Some(file.display().to_string()));
    app.cur.row = find_row(&app, &|b| b.tpl.ends_with("assign") && b.fields[0] == target);
    app.cur.field = f;
    app.cur.ch = 0;
    app
}

fn field(app: &App) -> String {
    app.field_text(app.cur.row, app.cur.field).unwrap().to_string()
}

/// The text from the cursor on.
fn ahead(app: &App) -> String {
    field(app).chars().skip(app.cur.ch).collect()
}

fn ctrl(app: &mut App, c: char) {
    app.on_key(KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL));
}

#[test]
fn from_operand_to_operand() {
    let mut app = opened("q_o", 0);
    let mut seen = Vec::new();
    for _ in 0..4 {
        typ(&mut app, ")");
        seen.push(ahead(&app));
    }
    assert_eq!(seen, ["a_i & (b_i xor x\"0F\")", "b_i xor x\"0F\")", "x\"0F\")", "ok_s"]);
    typ(&mut app, "(");
    assert_eq!(ahead(&app), "x\"0F\")");
    typ(&mut app, "2(");
    assert_eq!(ahead(&app), "a_i & (b_i xor x\"0F\")");
    // to the first row and the last, and no further
    typ(&mut app, "99(");
    assert_eq!(app.cur.row, 0);
    typ(&mut app, "999)");
    assert!(app.cur.row > 0);
}

#[test]
fn an_operand_changed_deleted_selected() {
    let mut app = opened("q_o", 1);
    typ(&mut app, ")cio");
    assert_eq!(app.mode, Mode::Insert);
    typ(&mut app, "c_s");
    key(&mut app, KeyCode::Esc);
    assert_eq!(field(&app), "a_i & (c_s xor x\"0F\")");
    // (Esc leaves the cursor behind the operand: on its blank, still its)
    typ(&mut app, "dao");
    assert_eq!(field(&app), "a_i & (x\"0F\")");
    typ(&mut app, "dao");
    assert_eq!(field(&app), "a_i");
    typ(&mut app, "uu");
    assert_eq!(field(&app), "a_i & (c_s xor x\"0F\")");
    // selected, and the operation around it, and around that
    app.cur.ch = 7;
    typ(&mut app, "vio");
    let sel = |app: &App| app.vchar_range().map(|(_, _, a, b)| field(app).chars().skip(a).take(b - a).collect::<String>()).unwrap();
    assert_eq!(sel(&app), "c_s");
    typ(&mut app, "io");
    assert_eq!(sel(&app), "(c_s xor x\"0F\")");
    typ(&mut app, "io");
    assert_eq!(sel(&app), "a_i & (c_s xor x\"0F\")");
    typ(&mut app, "y");
    assert_eq!(app.mode, Mode::Normal);
}

#[test]
fn an_operator_added_with_its_key() {
    // on the field as a whole
    let mut app = opened("q_o", 1);
    typ(&mut app, "&x_s");
    key(&mut app, KeyCode::Esc);
    assert_eq!(field(&app), "a_i & (b_i xor x\"0F\") & x_s");
    typ(&mut app, "u");
    assert_eq!(field(&app), "a_i & (b_i xor x\"0F\")", "one step");
    // on an operand, from the list
    let mut app = opened("q_o", 1);
    typ(&mut app, ") ao");
    assert_eq!(app.picker.as_ref().unwrap().items.len(), 22);
    typ(&mut app, "sll\n1");
    key(&mut app, KeyCode::Esc);
    assert_eq!(field(&app), "a_i & (b_i sll 1 xor x\"0F\")", "binds tighter than xor");
    // a target is an expression too, a comment's row is not
    let mut app = opened("q_o", 1);
    app.cur.row = 0;
    typ(&mut app, "&");
    assert_eq!(app.mode, Mode::Normal);
}

#[test]
fn operators_stepped_with_keys() {
    let mut app = opened("ok_s", 2);
    ctrl(&mut app, 'a');
    assert_eq!(field(&app), "a_i /= b_i", "the only operator, from outside");
    ctrl(&mut app, 'x');
    assert_eq!(field(&app), "a_i = b_i");
    app.cur.field = 1;
    ctrl(&mut app, 'a');
    assert_eq!(field(&app), "'0'");
    let mut app = opened("q_o", 1);
    ctrl(&mut app, 'a');
    assert!(app.msg.as_ref().unwrap().0.contains("which one"), "{:?}", app.msg);
    typ(&mut app, "))");
    typ(&mut app, "5");
    ctrl(&mut app, 'a');
    assert_eq!(field(&app), "a_i & (b_i xor x\"14\")");
    typ(&mut app, "u");
    assert_eq!(field(&app), "a_i & (b_i xor x\"0F\")");
}

#[test]
fn code_actions_on_operations() {
    let labels = |app: &App| app.code_actions().into_iter().map(|i| i.label).collect::<Vec<_>>();
    let mut app = opened("ok_s", 2);
    assert_eq!(labels(&app), ["a_i /= b_i"]);
    typ(&mut app, "\n");
    assert_eq!(labels(&app), ["b_i = a_i", "a_i /= b_i"]);
    typ(&mut app, "\x1b");
    typ(&mut app, "cok_s and a_i = b_i or a_i(0)");
    key(&mut app, KeyCode::Esc);
    assert_eq!(labels(&app)[0], "(ok_s and a_i = b_i) or a_i(0)");
    assert!(diags(&mut app).iter().any(|d| d.contains("`and` and `or` side by side need parentheses")));
}
