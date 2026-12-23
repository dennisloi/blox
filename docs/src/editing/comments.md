# Comments and sections

## Comments, TODOs and sections

* `--` on an empty row (or `␣a-`) makes a **comment row**. It's shown
  without the dashes, in italics behind a thin bar. TODO / FIXME / BUG /
  HACK / WARN / NOTE / PERF are shown as coloured badges, in the editor and
  in the compiled output.
* `]t` / `[t` jump to the next / previous tagged comment. `␣st` lists them
  all (type to filter, Enter jumps).
* `---` (a third dash), or `␣aS` on a statement, makes a **section**. It
  compiles to the banner
  ```
  ----------------------------------------
  -- FRAME COUNTER AND MARKER GENERATOR --
  ----------------------------------------
  ```
  A section *contains* the blocks below it, up to the next section, which
  is what a banner comment means. So `za` folds a whole section, `Alt-j/k`
  moves it, and `]]` / `[[` / `␣ss` / `␣gS` jump between sections.
  `dd` on its banner removes the banner and keeps its blocks (`u` puts it
  back); `V` over the whole section, then `d`, deletes it with them.

## End-of-row comments

```
rstn_i   : in    std_logic;                     -- Active low synchronous reset
```

Press **`␣_`** (or `gcA`, as in Comment.nvim) to add, or jump to, the
comment at the end of the row. You can also type `--` straight after the
`;` that ends a row, or at the end of any field. `gco` / `gcO` add a comment
row below / above. `gcc` comments a whole block out, as commented VHDL
lines. `V` + `gc` on comment rows parses them back into blocks. The comment stays on that row, both in
the editor and in the output. In port, generic, signal and port-map lists,
names, modes and comments are aligned in columns.
