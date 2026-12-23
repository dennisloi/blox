//! Keys for the operations in a field (`(a + b) & c`): from operand to
//! operand, an operand taken or changed with its operator, one more operator,
//! another one in its place.

use super::picker::{Edit, PickAct, PickItem};
use super::{App, Mode};
use crate::doc::{Path, RowKind};
use crate::expr;
use crate::template::{Emit, FieldKind};

/// `␣ao`: the operators, and what each is for.
const OPERATORS: &[(&str, &str)] = &[
    ("&", "one after the other: vectors, bits, strings"),
    ("+", "add"),
    ("-", "subtract"),
    ("and", "both; vectors: bit by bit"),
    ("or", "one of them"),
    ("xor", "one of them, not both"),
    ("=", "equal"),
    ("/=", "not equal"),
    ("<", "less than"),
    ("<=", "less than or equal"),
    (">", "greater than"),
    (">=", "greater than or equal"),
    ("*", "multiply"),
    ("/", "divide (integers; constants when synthesized)"),
    ("mod", "remainder, the sign of the right one"),
    ("rem", "remainder, the sign of the left one"),
    ("**", "to the power of"),
    ("sll", "bits to the left, zeros in"),
    ("srl", "bits to the right, zeros in"),
    ("nand", "not both"),
    ("nor", "none of them"),
    ("xnor", "both or none"),
];

impl App {
    /// The cursor is in a field that holds an expression.
    pub(super) fn on_expression(&self) -> bool {
        self.doc.lang == crate::lang::Lang::Vhdl && self.field_def(self.cur.row, self.cur.field).is_some_and(|f| matches!(f.kind, FieldKind::Expr))
    }

    /// An operator can be put there (not in a target).
    fn takes_operators(&self) -> bool {
        self.on_expression() && self.field_def(self.cur.row, self.cur.field).is_some_and(|f| !matches!(f.name, "target" | "lib.pkg.all"))
    }

    fn here(&self) -> &str {
        self.field_text(self.cur.row, self.cur.field).unwrap_or("")
    }

    /// The character the cursor is on; None: on the field as a whole.
    fn at(&self) -> Option<usize> {
        (self.textmode || self.mode == Mode::Insert).then_some(self.cur.ch)
    }

    /// Where `)` stops on a row: the operands of its expressions, and its
    /// other fields.
    fn operand_stops(&self, ri: usize) -> Vec<(usize, usize)> {
        if !self.row_stops(ri) {
            return vec![];
        }
        let of = |f: usize| {
            let text = self.field_text(ri, f).unwrap_or("");
            let whole = self.doc.lang != crate::lang::Lang::Vhdl || self.field_def(ri, f).is_some_and(|d| !matches!(d.kind, FieldKind::Expr));
            if whole { vec![0] } else { expr::stops(&expr::parse(text)) }
        };
        (0..self.nfields(ri)).flat_map(|f| of(f).into_iter().map(move |ch| (f, ch))).collect()
    }

    /// `)` / `(`: the next / previous operand, over fields and rows.
    pub(super) fn next_operand(&mut self, forward: bool, n: usize) {
        for _ in 0..n {
            let here = (self.cur.field, self.at().unwrap_or(0));
            let mut row = self.cur.row;
            let stops = self.operand_stops(row);
            let mut to = if forward { stops.into_iter().find(|s| *s > here) } else { stops.into_iter().rev().find(|s| *s < here) };
            while to.is_none() {
                row = match forward {
                    true if row + 1 < self.rows.len() => row + 1,
                    false if row > 0 => row - 1,
                    _ => return,
                };
                let stops = self.operand_stops(row);
                to = if forward { stops.first() } else { stops.last() }.copied();
            }
            let Some((field, ch)) = to else { return };
            self.textmode = true;
            (self.cur.row, self.cur.field, self.cur.ch) = (row, field, ch);
            self.clamp();
        }
    }

    /// `io` / `ao`: the operand under the cursor, `n - 1` operations out;
    /// `ao` with the operator that goes with it.
    pub(super) fn operand_object(&self, around: bool, n: usize) -> Option<(usize, usize)> {
        expr::operand(&expr::parse(self.here()), self.cur.ch, n.saturating_sub(1), around)
    }

    /// ^a / ^x on an expression: the operator under the cursor another of its
    /// kind; the number there, or the next one after it, more or less.
    pub(super) fn step_expression(&mut self, d: isize) {
        let (text, at) = (self.here().to_string(), self.at());
        let from = at.unwrap_or(0);
        let new = expr::cycle(&text, at, d).or_else(|| {
            // from the field as a whole: only when it is that number
            let last = if at.is_some() { text.chars().count() } else { 1 };
            (from..last).find_map(|ch| expr::step(&text, ch, d as i64).filter(|_| at.is_some() || expr::stops(&expr::parse(&text)).len() == 1))
        });
        match new {
            Some((new, ch)) => {
                if self.mode == Mode::Normal {
                    self.checkpoint();
                }
                self.set_field(new, ch);
            }
            None if at.is_none() && expr::parse(&text).has_ops() => self.info("which one? Enter, then ) to it (^a: the next operator of its kind, a number one more)"),
            None => self.info("no operator with another of its kind here, and no number"),
        }
    }

    fn set_field(&mut self, text: String, ch: usize) {
        if let Some(f) = self.field_mut() {
            *f = text;
        }
        self.changed();
        self.cur.ch = ch;
        self.clamp();
    }

    /// One more operand: `op` after the one under the cursor (after the whole
    /// field, from the field layer), then its other side is typed.
    pub(super) fn add_operator(&mut self, op: &str) {
        if !self.takes_operators() {
            self.info("operators go in a value or a condition");
            return;
        }
        match expr::operate(self.here(), self.at(), op) {
            Some((text, hole)) => {
                self.checkpoint();
                self.mode = Mode::Insert;
                self.textmode = true;
                self.fresh = false;
                self.swallow.clear();
                self.insert_changed = true;
                self.set_field(text, hole);
            }
            // nothing there yet: its first operand first
            None => self.start_insert(true),
        }
    }

    /// Enter just after or before an operator: the value goes on on the next
    /// line.
    pub(super) fn break_line(&mut self) -> bool {
        let printed = self.field_def(self.cur.row, self.cur.field).is_some_and(|f| matches!(f.emit, Emit::Header | Emit::Below));
        let new = if printed && self.takes_operators() { expr::break_at(self.here(), self.cur.ch) } else { None };
        let Some((text, ch)) = new else { return false };
        self.set_field(text, ch);
        true
    }

    /// How wide what the cursor is on is (`8 + 8 = 16 bits`), for the end of
    /// its row.
    pub(super) fn width_hint(&self) -> Option<String> {
        let r = self.row().filter(|r| r.kind == RowKind::Header && self.doc.lang == crate::lang::Lang::Vhdl)?;
        let ch = (self.textmode && self.mode != Mode::Insert).then_some(self.cur.ch);
        crate::widths::hint(&self.doc, &r.path, self.cur.field, ch, self.ws.index_now())
    }

    /// `␣ao`
    pub(super) fn pick_operator(&mut self) {
        if !self.takes_operators() {
            self.info("operators go in a value or a condition");
            return;
        }
        let items = OPERATORS.iter().map(|(op, what)| PickItem { label: op.to_string(), detail: what.to_string(), tag: None, act: PickAct::Operator(op) }).collect();
        self.open_picker("operator", items);
    }

    /// ␣ca on an expression: what can be written another way.
    pub(super) fn operation_actions(&self, path: &Path) -> Vec<PickItem> {
        let mut out = Vec::new();
        let field = self.cur.field;
        let Some(name) = self.field_def(self.cur.row, field).filter(|f| matches!(f.kind, FieldKind::Expr)).map(|f| f.name) else { return out };
        let text = self.here().trim();
        let mut add = |new: String, detail: String| out.push(PickItem { label: expr::joined(&new), detail, tag: None, act: PickAct::Apply(Edit::SetField { path: path.clone(), field, text: new }) });
        if let Some(new) = expr::clear(text) {
            add(new, "the parentheses VHDL wants".into());
        }
        let tree = expr::parse(text);
        // (which ones: with the cursor on one of them)
        if let Some((new, _)) = self.at().filter(|_| tree.has_ops()).and_then(|ch| expr::swap(text, ch)) {
            add(new, "the two operands swapped".into());
        }
        if let Some(clk) = crate::drivers::level(text).filter(|_| name == "condition" && matches!(self.doc.node(path).tpl().map(|t| t.id), Some("if" | "elsif"))) {
            add(format!("rising_edge({clk})"), "its edge: registers, no latches".into());
        }
        if name == "condition" {
            if let Some(new) = expr::negate(text) {
                add(new, "the condition the other way round".into());
            }
        }
        let mut lines = |new: Option<String>, label: &str, detail: &str| {
            if let Some(text) = new.filter(|new| new != self.here()) {
                out.push(PickItem { label: label.into(), detail: detail.into(), tag: None, act: PickAct::Apply(Edit::SetField { path: path.clone(), field, text }) });
            }
        };
        if text.contains('\n') {
            lines(Some(expr::joined(text)), "on one line", "as long as it gets");
        }
        // (what stays on one line: `(a, b) <= s`, `case a & b is`)
        if name == "target" || self.doc.node(path).tpl().is_some_and(|t| t.id == "case") {
            return out;
        }
        // (three operands or more; two: Enter at the operator)
        let spread = expr::spread(text).filter(|s| s.matches('\n').count() > 1);
        lines(spread, "one operand per line", "the operators at the ends of the lines");
        lines(expr::listed(text), "one element per line", "between ( and ) on lines of their own");
        out
    }
}
