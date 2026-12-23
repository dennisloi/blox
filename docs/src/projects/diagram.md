# Block diagram

* **`␣Pd`** / **`␣Pm`** (`:diagram`, `:diagram here`, `:diagram <entity>`),
  *experimental*: the block diagram of the top or of the module under the
  cursor, one level at a time. The module's inputs are on the left and its
  outputs on the right. Its instances are boxes in between, placed in
  columns by data flow. In a loop, the way back is the connection that
  does not go farther from the inputs, so parallel paths (two packet
  generators fed by the same box) share their columns and the box closing
  the loops goes after them. Down a column each box is
  level with what drives it; a box with no wires (only clocks and resets,
  `clk_rst`) goes to the bottom of a column already as wide as it is.
  Every connection is a wire: between neighbouring columns through the
  channel between them; one that skips columns, or goes back (a loop),
  rises to a lane of its own above the boxes and comes down before the box
  it reaches (past 40 of those, the rest are tags, `◂net`).
  Each process is a box too (`p_name : process`, or `process@<line>`),
  with a dashed frame and its kind in colour (*clocked process* in yellow,
  *combinational process* in green): its
  inputs are the signals its body reads, its outputs the signals it
  assigns that something else reads (a register only the process itself
  uses stays inside). Clocks (`clk…`, and what a process takes
  `rising_edge` of) and resets (`rst…`, `…reset…`) are not wired: each box names them in its header (`⏱clk_sys ⟲rst_n`),
  and the boxes of one clock domain share a colour (the legend is on
  top). Nets between neighbouring columns are drawn as wires. Longer ones
  get a tag at both ends (`◂net` on an input, `net▸` on an output).
  Connections are followed through assignments (`a <= b;`, conditional and
  selected assignments, aggregates, process assignments), so two instances
  joined by a signal assignment are connected; a whole vector and its
  elements are the same wire. Constants, generics and literals (`x"a0"`,
  `'1'`, `(others => '0')`) are not wires. A clock or reset input that an
  instance takes as data (`input_i => rst_ext_i`) is drawn as a port. For
  a unit without sources in the project (a library that is not checked out,
  a vendor primitive), the direction of a port comes from its name
  (`…_o`, `…_out`, `Z`, `Q`, `LOCK`…). Each wire has its own colour, and
  the wires side by side in a channel always differ. With a box selected
  (`Tab`), only its wires keep their colour and the others dim; with a net
  selected (`n`), that net is yellow and the others dim. For-generates with constant bounds become one
  box per index (`ch_gen[0].u_ch`, `ch_gen[1].u_ch`), the loop
  variable substituted in the port maps and assignments, so
  `x((i + 1) mod 2)` lands on the right element; if-generates are shown
  once.
  `Tab` selects a box (`Ctrl-h`/`j`/`k`/`l`: the nearest box in that
  direction), `n`/`N` highlight its nets (or all nets, wires and
  tags), `Enter` goes into the box (on a process: its source), `u` goes back up, `t` goes to the top,
  `o` opens the source and **`Ctrl-o`** (or `␣Pb`, `:diagram back`)
  returns to the diagram as you left it (same level, box, position);
  `hjkl`/`HJKL` pan, `q` closes.
