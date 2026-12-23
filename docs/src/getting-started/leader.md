# The leader key

As in LazyVim, `Space` in normal mode opens a which-key popup (one column,
bottom right) listing the next keys.

| keys | does |
|------|------|
| `␣m` | new module: entity, empty port list, `architecture rtl`. The cursor goes to the entity name |
| `␣ps` `␣pc` `␣pp` (or `␣aR` `␣aC` `␣aP`) | sequential / combinational / plain process. The cursor goes to the process label |
| `␣as` `␣ac` `␣at` | add a signal / constant / enum type to the architecture declarations. Every `␣a…` (and `␣ae`) puts the new item right after the one the cursor is in when the cursor is in that list (a signal among the signals, a process or an instance among the statements, a port among the ports; on `begin` / `port (`: first), else at the end of the list |
| `␣ap` `␣ag` `␣ai` | add a port / generic to the entity, or an instance to the architecture |
| `␣ge` `␣gg` `␣gp` | go to the entity / generics / ports |
| `␣ga` `␣gb` | go to the architecture / statements |
| `␣gs` | the declaration of the signal (port, constant…) named under the cursor; on a map line, of the signal it is connected to; not declared in the file: vhdl_lang's definition; nothing named (or on a declaration): the signals |
| `␣gi` | the entity (or the component's declaration) of the instance the cursor is in, from its header or any row of it; on a port / generic map line: that port / generic in the entity |
| `␣gI` | the same, in a new window on the right (the instance stays on the left) |
| `␣gn` | next process |
| `␣zc` `␣zo` | fold / unfold all |
| `␣W` `␣q` | write / quit |
| `␣_` | comment at the end of the row (same as `gcA`) |
| `␣e` `␣,` `␣\|` `␣-` `␣b…` `␣w…` | explorer, buffers, windows (see below) |
| `␣P…` `␣x…` | project: files, hierarchy, problems, reload (see [Projects](../projects/projects.md)) |
| `␣B…` | build, tests, program, the board, waveform, log, tasks |
| `␣cl` | LPF: `LOCATE` rows for the ports without a pin |

"Current unit" means the entity or architecture under the cursor plus its
partner. If the cursor is on neither, the nearest pair is used.

The **sequential process** is a block of its own. Clock and reset are its
parameters: `‹label?›process (‹clock›)   reset ‹reset›`. The
`if rising_edge(…)` / `if (… = '0') then` / `else` skeleton is part of the
block's shape and repeats them, so only the reset and clocked branches take
statements. Both start empty. Type `else` + Enter in the reset branch to
jump to the clocked branch.
