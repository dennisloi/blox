# Opening VHDL files

`blox file.vhd` or `:e file.vhd` imports the file into blocks.

* Mapped to blocks: library, use and context clauses, entity (generics,
  ports), architecture, package and package body, signal / constant /
  variable / alias / enum type / array type / subtype / record / attribute /
  component declarations, functions and procedures (declared or with their
  body), for and if generates (with `elsif` and `else`), processes (your
  `if rising_edge(clk) then if (rst = '0') … else … end if; end if;` pattern
  becomes a sequential process block), instances, assignments (also with
  `when … else`, `with … select` and `after`), procedure calls, if / elsif /
  else, case / when, for, while and plain loops, exit, next, wait, assert,
  report, return.
* An instance is one of an entity (`entity work.x`), of a component
  (`component x`) or as vendor files write it, `x` with nothing before it.
  `work.` is not part of the name; another library is (`test_lib.x`), and so
  is the architecture (`x(rtl)`).
* Full-line comments become comment rows. Comments on the same line become
  that row's end-of-row comment. Banners (dashes / `-- TITLE --` / dashes)
  become sections holding what follows.
* A `when … else` with one condition on one line is one row; written over
  several lines it is a row per branch, and stays that way.
* A value or a condition on several lines stays on them, and is shown on
  them: operands under each other after or before their operators, the
  elements of an aggregate or a call, the literals of an enumeration. They
  are lined up under the start of the value, or inside the parenthesis they
  are in; what follows a `(` at a line's end is a step in from the
  statement. (With comments between them the statement stays verbatim.)
* The parameters of a function or procedure are written one per line, as
  ports are.
* `report` and `severity` of an `assert` go on lines of their own below it.
* Everything else (`block` statements, case-generates, configurations,
  labelled sequential statements, delays with several values, …) is kept
  **verbatim as raw rows**, with its relative indentation. The parser follows VHDL's `end …;` nesting, so a
  whole statement stays together.

There's no project or side file: **the `.vhd` is the document**. `:w`
writes the VHDL generated from the blocks back to it. The output is
normalised (aligned declarations, `end entity name;`, `process (…) is`).
Encoding (UTF-8 / Latin-1) and line endings (LF / CRLF) are kept.

Robustness is checked, not assumed:

* Every statement the parser maps to blocks is regenerated and compared
  with its source: every identifier, literal, operator and comment has to
  be there, in a single statement in the same order and as often. Otherwise
  that statement stays verbatim (raw rows).
* On open, the whole file goes through the same check. If saving would
  change anything beyond formatting, the message line says so.
* `blox --check <files or dirs>` runs the round trip on a whole tree: (1)
  nothing lost, (2) stable, i.e. opening the saved file and saving it again
  gives the same text, (3) no new vhdl_lang syntax errors. On the 6110 VHDL
  files it was tried on (vendor libraries and examples, UVVM, OVL, GHDL's
  IEEE sources; 3.65 M lines, in 35 s) it reports 6110 ok.
  `blox --regen file.vhd` prints what saving would write.
