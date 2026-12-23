# The log

**The log** is split: the output on the left, the errors and warnings
found in it on the right (click one to go there). Drag over the output to
select lines: they are copied when you let go. `␣By` / `:log copy` copies
all of it, and the wheel scrolls. To move in it with the keyboard: `Ctrl-j`
from the editor (or `␣L`, or a click). Then `j`/`k`, `Ctrl-d`/`Ctrl-u`,
`Ctrl-f`/`Ctrl-b`, `g`/`G` move, `n`/`N` jump to the next / previous error or warning line,
`V` starts a selection and `y` copies it (or the current line), `Y` copies
everything, Enter on a message line goes there. `Tab` / `Ctrl-l` moves to
the message list (`j`/`k`, Enter goes there, `y` copies the message), and
`q` / `Esc` / `Ctrl-k` returns to the editor. `␣` (the leader), `:` and `?`
work as usual while the log has the focus. `<` / `>` (or `Ctrl-←` /
`Ctrl-→`) move the divider between the output and the message list;
`Ctrl-↑` / `Ctrl-↓` make the log taller / shorter. Progress bars (`\r`) and colour codes
are cleaned up.

Messages written as GHDL (`f.vhd:45:7: …`), ModelSim (`** Error: f.vhd(3):
…`) or yosys and nextpnr (`ERROR: …`) do, and VUnit's failures, become
problems. In open
buffers they show on the rows, mapped from the file's lines to the
regenerated text. Logs of a project that has been moved still map: the
file is matched by its path tail.

## Grouped and ignored warnings

The same warning repeated with other numbers (`Bit 60 of Register …`,
`Bit 61 of …`) is one row in the message list (`l` / Enter opens the
group, `h` closes it). A warning the project does not care about can be
ignored, by rules kept in `<project>/.blox/warnings.toml`:

```toml
[[ignore]]
code = "SYN-5013"                                # a message code
reason = "the generated FIFO's unused flags"
[[ignore]]
message = "Bit # of Register \\x/y.z is stuck"   # the text, any number for #
[[ignore]]
under = "spi_inst/config_inst/"                  # anything about that instance
```

A rule with several keys needs all of them; `reason` says why it is there.
Errors are never ignored.

| in the message list | |
|---|---|
| `i` | ignore this warning: a picker of rules (its code, its text, its instance) |
| `H` | show the ignored ones too (dimmed), or no longer |
| `I` | the rules: what each hides in the last run, its reason, remove it |

`:warnings` does the same (`:warnings ignore code|message|under … [::
reason]`, `:warnings edit` opens the file).
