# Undo, selecting, multi-row edits

## Undo

`u` / `Ctrl-r`, plus `Ctrl-z` / `Ctrl-Shift-z` from any mode (insert
included). One command is one undo step, however many edits it makes
(`3p`, a code action, a snippet, a multi-row edit). An insert session is one
step too, as in vim.

## Selecting, yanking, multi-row edits

* `y` (`3y`; `yy` in the text layer), `dd`, `2dd` work on rows. A block header row stands for
  the whole block. `p` / `P` paste the rows back, `5p` five times.
* `V` starts a visual line selection (`v` too, in the block layer). `y`
  yanks it, `d` deletes it; the moves work as in normal mode, counts and
  `12G` included.
* **Visual block** (`Ctrl-v`, as in vim): a column of characters over
  several rows. `j` / `k` add rows, `h` / `l` widen the column. `I` inserts
  before it on every row, `A` after it, `c` / `s` replace it, `d` / `x`
  delete it, `r` and a character replaces every selected character with
  it. Use it to add a character in the middle of similar rows, e.g.
  `x_reg` / `y_reg` / `z_reg` → `x_q_reg` / `y_q_reg` / `z_q_reg`.
* **Multi-row edit**: select several rows of the same kind (`V` + `j`), put
  the cursor on a field (`h` / `l`), then `s` replaces that field on every
  row, `A` appends to it, `I` prepends. What you type shows up on all the
  rows. Esc finishes, and one `u` undoes the whole edit.
* Everything yanked or deleted goes to the **system clipboard** as VHDL
  text: wl-copy on Wayland, xclip / xsel on X11, plus OSC 52 for terminals
  over SSH.
* **Mouse**: drag over rows to select them (copied on release, and `y` `d`
  `I` `A` `s` still work on the selection). Drag over the compiled output
  to copy those lines. With mouse capture on, most terminals still do
  their own selection with Shift + drag.
