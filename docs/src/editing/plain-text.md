# Plain text (`:text`)

For a quick edit the blocks do not cover: `:text` (`␣cB`, `:blocks`)
turns the buffer into the file's lines, edited as in any vim, and written
exactly as they are. The same again brings the blocks back, imported from
the text (`:blocks on` / `:blocks off` choose one); `u` undoes the switch
too.

- **The text**: the file as it is on disk when the buffer has no unsaved
  change, else what the blocks write. The cursor stays on its line.
- **One normal mode**: the character cursor is always on (no block layer
  to go back up to); `Esc` stays in normal mode, Enter goes to the next
  line's first non-blank.
- **Typing makes no blocks**: `signal x : bit;` stays a line.
- **Saved as it is**: indentation, alignment and trailing spaces are kept,
  and `vsg --fix` is not run on it.
- **Still VHDL**: vhdl_lang analyses it (diagnostics on the lines),
  colours, go to (`gd` `gr`), search and replace, the build messages.

## Keys

Inside a line, the vim keys of the text layer (see
[Normal mode and vim keys](normal-mode.md)): `h` `l` `w` `b` `e` `0` `^`
`$` `f` `t`, `x` `r` `~` `s` `D` `C`, `i` `a` `I` `A`, `d` `c` `y` with
motions and text objects, `v`, `p` / `P`. Across lines:

| key | does |
|---|---|
| `j` `k`, `gg` `G` (`12G`), `^d` `^u`, `^f` `^b`, `^e` `^y` | move |
| `dd` `yy` `p` `P`, `V` … `d` / `y` | lines |
| `dj` `dk` `dG` `dgg` (and `y`, `c`) | whole lines, with counts (`d3j`) |
| `J` | join the next line (one space) |
| `>>` `<<` | indent / unindent by two spaces (`3>>`) |
| `o` `O` | a new line below / above, with the same indent |
| insert: Enter | split the line, the indent kept |
| insert: Tab, Shift-Tab | spaces up to the next even column, the line two columns back |
| insert: Backspace at the start, Delete at the end | join with the line before / after |

## When going back to blocks

The text is imported as when a file is opened: what does not map to a
block stays a raw row. When saving the blocks would change more than
formatting, the message says so and the buffer is not autosaved: check
before `:w`, or stay in plain text for that file.
