# blox

A terminal editor where each line starts out as a text field, and typing a
keyword turns it into a **block** with its own fields, like Scratch. The
keymap is vim-like. The left pane is the block editor. The right pane is the
VHDL compiled from it, checked live by rust_hdl's `vhdl_lang`.

```
╭ ◆ blocks ───────────────────────────────╮╭ ◇ VHDL · compiled ───────────╮
│    ╭ entity [counter] is                ││ entity counter is            │
│    ├ generic (                          ││   generic (                  │
│    │ ▪ [WIDTH] : [natural] := [8]       ││     WIDTH : natural := 8     │
│    ├ );                                 ││   );                         │
│    ├ port (                             ││   port (                     │
│    │ ▪ [clk] : [in] [std_logic]         ││     clk : in std_logic;      │
│ ...                                     ││ ...                          │
```

blox is an editor first, and an IDE around it: the project's files and
instance tree, checks over the whole design, a block diagram, git, the
project's own build and test commands with their messages linked to the
source, a waveform viewer, and the board (programming through openFPGALoader,
a board's own tool). It is not tied to a vendor. Constraint files are
Lattice's LPF and LDC, the ones the open ECP5 tools read too.

How to read this book:

- **Getting started**: install it, the screen, the leader key.
- **Editing**: how typing becomes blocks, the vim keys, the helpers.
- **Projects**: what blox reads from a project, building, the log, waveforms, git.
- **The board**: reaching the board, programming it, its own tool.
- **Reference**: every key and command, the files blox writes, the environment, the internals.

## This book inside blox

The book is compiled into blox, so it is the one of the blox you run, also
over ssh:

| key | |
|---|---|
| `F1` | the page of what is on screen (the board setup, the waveform, git, the diagram, the log…; else this book's editing pages) |
| `␣H`, `:doc` | this page |
| `:doc <topic>` | a page by a word of its name (`:doc setup`, `:doc waveform`, `:doc opening vhdl`), else the pages that have the word |
| `?` then `d` | in a view: its keys, then its page |

In the viewer: `j` `k` `^d` `^u` `g` `G` scroll, `/` searches the page
(`n` `N`), `Tab` / `Shift-Tab` select a link and Enter follows it (`b`
goes back), `[` `]` the previous / next page, `t` every page, `q` closes.

In a browser: `mdbook serve docs --open` in the blox sources (see
[This book](reference/scripts.md)).

Inside blox, `␣?` lists every key and command (searchable) and `␣h` is the
help screen.
