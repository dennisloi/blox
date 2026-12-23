# The basics

**Autosave** is on: a modified buffer is written about a second after the
last change (never while typing in insert mode), and when you switch to
another buffer. Files whose import check said that saving would change
more than formatting are never written behind your back (`:w` writes them).
`:autosave` toggles it.

**Finding files.** `␣␣` (`:find`) lists every file of the project, libraries
included (not `Build/`, `.git`, `vunit_out`), sources first. Type letters in
order (`utx` finds `uart_tx.vhd`); a second word filters on the
path (`tx sim`). Name matches rank first; Enter opens.

**Finding keys.** `␣?` (`:keys`) lists every key and command, searchable;
Enter runs the one picked. `␣h` is the help screen.

**Layout.** `Ctrl` + arrows move dividers: in a split (`␣|` / `␣-`) the one
next to the focused window; otherwise `←` / `→` move the one between the
editor and the compiled output (or resize the explorer when it has the
focus, for deep paths; in the log, the one between its output and its
message list), and `↑` / `↓` the log's height. The compiled output starts hidden: `␣o` (`:output`)
shows / hides it. End-of-row comments are shown without their `--`.

**Light theme** (experimental). `␣wt` (`:theme light` / `:theme dark`)
switches to light colours: the dark palette with its lightness turned over
(pale backgrounds, dark text, deeper accents). The choice is kept in
`~/.config/blox/theme`; `BLOX_THEME=light` sets it for one start. The
terminal's own cursor and borders around blox are not changed.

**Editing helpers.** The identifier under the cursor is lightly highlighted
wherever it appears, in the editor and in the output. `*` / `#` jump to its
next / previous occurrence (whole words; `n` / `N` repeat).
Labelled `for` and `while` loops are blocks
(`loop_sample_buffer : for i in 0 to n-1 loop` … `end loop loop_sample_buffer;`).
**`␣ae`** (`:inst [entity]`) instantiates any entity of the project (from
a list, or by name) at the end of the current architecture, with its
generic map (defaults filled in) and port map. The entity field of an
instance block suggests every project entity too.

## The same everywhere

The full screen views (git, the board, the waveform, the docs…) open over
the editor, the last one opened on top. In all of them:

| key | does |
|---|---|
| `?` | the keys of this view (also in the explorer and the log) |
| `F1` | its page in this book |
| `q`, `:q` | closes the view on top; what is under it is as it was |
| `j` `k`, `^j` `^k`, `g` `G` | down / up, first / last, in any list (in a picker `^j` `^k`: the letters are its filter's) |
| `^d` `^u`, `^f` `^b` (`PageDown` `PageUp`) | half a page, a page |
| `:` and `␣` | commands and leader keys, as in the editor (in a list with checkboxes `␣` checks) |

`Esc` goes one step back (a selection, a filter, a pane) before it closes
anything.

## The command line

`:` opens it. `←` `→` move in it (`Ctrl` with them: by word; `Home` / `End`,
`Ctrl-A` / `Ctrl-E`), Backspace and Delete remove at the cursor, `Ctrl-W` the
word before it, `Ctrl-U` everything before it; `↑` / `↓` go through the
commands run before. A paste (the terminal's, or `Ctrl-V`) goes in at the
cursor. Every other line that is typed works the same way: `/`, the filter
of a list, a commit message, a file's new name.

`Ctrl-E` / `Ctrl-Y` in the editor move the text a line down / up, the
cursor staying where it is (as the wheel does).
