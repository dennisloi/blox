# Normal mode and vim keys

## Two layers of normal mode

* **Block layer** (the default, `NORMAL`): move between rows and fields:
  `j` `k` rows, `h` `l` `w` `b` fields, `i` `a` insert at a field's start /
  end, `c` (or `s`) change the whole field, `x` clear it, `r` replace a
  one-character field (`'0'` → `r1`; a longer field: `c`), `dd` `p` on
  rows, `y` copies the row's block with its body at once (`3y` three
  rows), `Y` the whole block the cursor is in (`2Y` the one around it),
  `␣cc` comments the row out / back in (as `gcc`, also on a `V`
  selection), Tab / Shift-Tab the next / previous process or instance.
* **Enter** goes down into the field under the cursor: the **text layer**
  (`TEXT`), classic vim with a character cursor (below). **Esc** goes back
  up. Insert mode returns to the layer it was entered from.

In both layers `gg` / `G` go to the first / last row and `12G` (or `12gg`)
to row 12; `^d` `^u` move half a page, `^f` `^b` (`PageDown` / `PageUp`) a
page. A count works with the moves, the operators and the pastes (`5j`,
`3dd`, `d2w`, `2d3w` is six words, `5p`).

## Vim editing inside fields

In the text layer there's a real cursor on a character. A row's fields form
the "line":

* `h` / `l` move by character and cross into the neighbouring field. `w` `b`
  `e` move by word and continue to the next / previous row. `0` / `^` / `$`
  go to the row's start / end. `f` `t` `F` `T` `;` `,` find a character
  anywhere in the row. In insert mode Tab / Shift-Tab jump field by field.
* `i` / `a` insert before / after the character, `I` / `A` at the start /
  end of the row. `x` `X` `r` `~` `s` `D` `C` behave as in vim.
* Operators `d` `c` `y` take motions (`dw` `cw` `de` `db` `d$` `d0` `dt)`
  `cf,`) and text objects (`iw` `aw` `i(` `a(` `i"` `i'`, plus `if` / `af`
  for the whole field). In the block layer `c` alone changes the field,
  `S` the whole row.
* `v` selects characters within a field (`y` `d` `c` `~` `U` `u`). `V`
  selects rows.
* **Operations** (`a & (b + c)`) are taken apart by their operators, see
  below.
* There are two registers, as in vim: a charwise one (`x`, `dw`, `yiw`, `v…y`)
  and a rowwise one (`dd`, `yy`, `V…y`). `p` / `P` paste whichever was used
  last, with a count (`5p`). Both go to the system clipboard.
* Pasting from the terminal (`Ctrl-Shift-v`): one line goes into the field
  at the cursor; several lines are read as code where the cursor is and
  become rows (in place of an empty row, else after the current one), one
  `u` takes them back.

## Operators and operands

In a value or a condition blox knows the operators and what they work on,
with VHDL's precedence, also while half of it is typed:

| keys | does |
|---|---|
| `)` `(` | the next / previous operand, on over fields and rows (from the block layer too) |
| `cio` `dio` `yio` | change / delete / yank the operand under the cursor; `c2io` the operation around it |
| `dao` | delete it with its operator: `a & b & c` on `b` → `a & c` |
| `vio` | select it; `io` again: the operation around it |
| `&` `+` `-` `=` | one more operand after this one, with that operator, and type it; from the block layer after the whole field |
| `␣ao` | the same with any operator, from a list that says what each does |
| `^a` `^x` | on an operator: the next / previous of its kind (`+ -`, `and or xor…`, `= /= < <=…`); on a number: one more / less, `x"0F"` → `x"10"`, `'0'` → `'1'` |

Parentheses are added where the operator around asks for them: `+` on the
`b` of `a * b` gives `a * (b + …)`, `or` on `a and b` gives
`(a and b) or …`. A blank next to an operand counts as the operand. `^a`
from the block layer changes the field's operator when it has just one.

**On several lines.** Enter right after an operator (or before one), a `,`
or a `(` goes on on the next line; at the end of a value with a `(` still
open too. Backspace at the start of such a line joins it to the one before.
`j` `k` go over these lines first (from the block layer over the whole row),
and `&` on one of several operands below each other puts the new one on its
own line. `␣ca` has *one operand per line*, *one element per line* and *on
one line*.

`␣ca` offers an expression written another way: the two operands swapped
(`a < b` → `b > a`), a condition the other way round (`a = '1'` →
`a /= '1'`), and the parentheses VHDL wants in `a and b or c`.
