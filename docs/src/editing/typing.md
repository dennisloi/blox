# Blocks and the typing engine

The goal is that typing VHDL as you normally would produces blocks:

* `signal⎵` on an empty row turns into `signal ‹name› : ‹type› ‹init?›;`
* Inside fields, structure characters move you along. In a port row,
  `clk : in std_logic;` gives you name, then `:`, then mode, then type, and
  `;` starts the next port. Literal text the block already shows, such as
  `:`, `is` or `of`, is swallowed when you type it anyway.
* `x <=` on a raw row turns into an assignment block. `:=` does the same for
  variables.
* `if a = b then` strips the `then`. Enter goes into the then-body.
* `elsif` / `else` / `begin` / `when` typed in a body hop to the right
  section of the enclosing block.
* `end if;` (or any `end …;`) closes the enclosing block. Footers are
  generated, so you never have to type them.
* Enter on an empty last row leaves the block, Scratch style. If the block
  has another empty section, Enter goes there first.
* Backspace on an empty block turns it back into its keyword.
* `function f (` opens its parameters, `)` goes on to the return type. A `;`
  after the head instead of `is` makes it a declaration without a body (in a
  package it always is one). `signal x` typed as a parameter sets its class;
  class and mode stay unwritten when you leave them out.
* `type t is record` becomes a record, `type t is array` an array type,
  `package body` a package body, `attribute a :` the declaration of the
  attribute and `attribute a of` its value for something.
* `clk <= not clk after` becomes a delayed assignment.
* `with s select` is a selected assignment; a `,` after a choice starts the
  next one.
* `u : entity test_lib.` names an entity of another library. `work.` is there
  already, typed anyway it is swallowed.
* A procedure call is typed as it is written: `init(clk, rst);` becomes a
  block at its `;`, as does any other complete statement that has one.
* `y <= a when c else b` becomes a conditional assignment at its `when` (`:=`
  for a variable too, on one row); a
  second `when` puts each branch on its own row. Backspace on the empty
  condition takes the `when` back.
* If something isn't a known block, it stays a **raw row** and is emitted
  verbatim. This is the escape hatch: nothing is ever impossible to write.

## Assignments from an empty row

On an empty statement row, typing the start of a name suggests the
signals, output ports and (in processes) variables. Tab / Enter gives
`name <= ` or `name := ` depending on what the name is. Inputs aren't
offered. A typed `<=` on a variable is corrected to `:=`, and the operator
also follows when you change the target of an existing assignment.

Sections never nest. A section started inside another one is placed after
it, taking the rest of that section's contents with it.

## Optional fields

This prototype handles optional parts in two ways:

1. **Optional fields** (`:= init`, a process label or sensitivity list,
   `severity`) are shown as dim `‹init?›` ghosts. Tab still visits them. If
   left empty, they disappear from the output together with their
   punctuation. Typing the leading punctuation (`:` after a signal type)
   jumps into them.
2. **Optional bodies** (generics, declarations, generic map) show as a
   `+ generics` ghost row. Pressing `i` or `o` on the ghost creates it.
   Bodies you reach by typing a keyword (`else`, `elsif`) are not shown at
   all, so an `if` isn't cluttered with ghost rows.

Repeated clauses (`elsif`) are a body that holds a list of `elsif` blocks
and is emitted at the parent's indentation.
