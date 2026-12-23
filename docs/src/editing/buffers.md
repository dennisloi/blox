# Buffers, windows, explorer, mouse

As in neovim with LazyVim:

* **Buffers**: every `:e file.vhd` opens a buffer, shown in the bufferline
  at the top. `H` / `L` (or `[b` / `]b`) go to the previous / next one, a
  click on a tab goes to that one.
  `␣,` / `:ls` list them, `␣bb` goes to the other buffer, `␣bd` / `:bd`
  closes one, `␣bo` closes the others. Each buffer has its own cursor and
  undo history. All open buffers are files of one vhdl_lang project, so an
  `entity work.x` instance resolves against another open file.
* **Windows**: `␣|` / `:vs` splits right, `␣-` / `:sp` splits below.
  `Ctrl-h/j/k/l` and `Ctrl-w h/j/k/l/w` move between them, `Ctrl-w q`,
  `␣wd` or `:q` close one, `␣wo` / `:only` keeps one. Each window has its own
  cursor and scroll. The compiled-output pane shows the focused window's
  buffer. `:q` closes the view on top if one is open, else the window; on
  the last window it quits. `:wa` / `:qa` act on everything, `:wq` (`:x`)
  and `:wqa` write first. `!` drops unsaved changes (`:q!`, `:qa!`, `:bd!`).
* **Explorer**: `␣e` opens / focuses / closes a file tree on the left. `z`
  closes every folder but those holding an open file. Its keys are listed
  at its bottom, on two lines when it is narrow. While
  it is shown it follows the buffer: the file of the buffer you go to is
  selected, its folders opened. `j`
  `k` move, `l` / Enter expand a folder or open a file, `h` collapses, `q`
  closes it, `Ctrl-l` goes back to the editor. VHDL files are coloured, and
  open buffers are marked `●`. The mouse works there too.
  File operations use neo-tree's keys. `a` adds a file; end the name with
  `/` for a folder, and `rtl/sub/x.vhd` creates the folders on the way. `A`
  adds a folder, `r` renames, `m` moves (to a path relative to the root; a
  folder as the target moves it inside), `c` copies, `d` deletes after a
  `y`. Open buffers follow a rename or move. The buffer of a deleted file
  stays open, marked modified, so `:w` writes the file again.

## Files changed on disk

An open file that another program changes is loaded again by itself when its
buffer has no changes of its own. When it has, blox says so and writes
nothing over it, neither by itself nor with `:w`, `:wa` or before a build:

| command | does |
|---|---|
| `:w!` | writes yours over the disk's |
| `:e!` | loads the disk's, yours is dropped (`u` does not bring it back) |

A file deleted on disk keeps its buffer, and only `:w` writes it again.
`:w name` makes `name` the buffer's file from then on; a file that is there
already is only written over with `:w! name`. A build and the
tests do not start while an open file could not be saved.

## Unsaved work after a crash

What is on the screen but in no file (a buffer without a name, a file that
also changed on disk, one that is not autosaved, the line being typed) is
kept every two seconds in `~/.local/state/blox/recover/` (or
`$BLOX_RECOVER`), readable by you only. It goes away when the buffer is
saved or closed and when blox quits.

When blox ended without being asked to (a crash, a closed terminal, a power
cut), the next one lists what was left. Enter opens one in a buffer, over the
version its file has now: nothing is written until `:w!`, `u` shows the
file's version and `:e!` goes back to it. Esc leaves the list for later:
`:recover` opens it again, `:recover drop` throws all of it away.

## Mouse

Click a field to put the cursor on it. Click a line of the compiled output
to jump to the row that produced it. The wheel scrolls the text first,
keeping the cursor on its row (unless it would leave the screen); only
once the text is at its top or bottom does the wheel move the cursor.
