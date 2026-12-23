# Conditions, autosave and block mode

**Conditions** are written in parentheses, `if (a = b) then` (vsg
if_002): the `if` / `elsif` row holds the condition, blox writes the `()`
(a file without them gets them at the next save; typed ones are not
doubled). On screen a blank separates the fixed parts from the editable
ones where they would touch, `if ( a = b ) then`, `process ( clk )`;
in block mode each field is a pill instead, its highlight a space wider
on each side; the file does not have either. Processes that are not clocked (`process (all)`,
or no clock edge in them) are green, clocked ones yellow.

**Autosave** writes a modified buffer 0.9 s after the last change, out of
insert mode (an undo counts as a change). A buffer it does not write says
why in its window's title: `autosave off` (`:autosave`), or `not
autosaved` for a file saving would change (`:w` after checking).

**Block mode** (the default; `␣cB` or `:blocks` switches to
[plain text](plain-text.md) and back):
every block with a body is a card in the colour of its kind (entity
magenta, architecture blue, process yellow, instance purple, if / case /
loop orange, if / else a quieter orange; ports cyan, signals and constants teal, assignments green):
a badge with its kind (`ENTITY`, `PROCESS`, `IF`, `ELSE`…) in place of the
keyword, its header and body on a light shade of the same colour (only
the badge and the fields stand out on the header), with a bar on the left for every card around it, unbroken
from the header to its last row. In a value or a condition the operators are blocks of their own between
their operands, in the colour of what they do: `&` teal, `+ - * /` orange,
`= /= <` blue, `and or not` magenta; what is in parentheses is a shade
lighter ([the keys for them](normal-mode.md#operators-and-operands)). In the
text layer the operand under the cursor is underlined. The architecture is not a box around
everything: it keeps its badge and its bar on the left, and its
declarations and statements are the cards. A card is as wide as its widest row,
all of them, on screen or not, so it keeps its size while scrolling (and
a little wider than the cards inside it). The syntax that only frames the
code is left out: `then`, `is`, `loop` on the headers, the `;` at the
end of a row, `: entity work.` of
an instance, the closing `);` and the `end …;` lines; `port (`,
`generic map (` are section labels (`ports`, `generic map`). A blank line
keeps two neighbouring blocks apart. All of this is on screen only: the
file and the VHDL keep every word. Comments are lighter. The fixed rows
are not editable, and the cursor never stops on them: `j`/`k` go over them, and `G`, a
search, a click or `^d` that lands on one goes on to the next row that
can be edited. The `+ ports`-style rows of an empty body still take the
cursor (that is where `i` adds). A doxygen header (comment rows with
`@file`, `@brief`, `@author`, `@details`…) is a `DOC` card: the file
name as its title, the tags as labels in a column (warnings in red), the
lines that go on under the value, `**bold**`, `` `code` `` and `- `
bullets shown as such; the row the cursor is on shows as it is written.
