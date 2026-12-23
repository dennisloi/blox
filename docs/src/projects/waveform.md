# The waveform

What a simulation did ([`:simulate`](building.md#simulating) opens it), or a
capture of a logic analyzer.

| file | |
|---|---|
| `.vcd` | of any simulator or analyzer; NVC's with its records and states |
| `.ghw` | GHDL's own: every VHDL type as it is |
| `.fst` | with GTKWave's `fst2vcd` on the `PATH` |

A simulation has the whole design in it, with the time of each change: the
ruler shows times (`125 ns`), and the title the time under the cursor and
which change it is. The steps are the moments when something changed, not a
clock. The signals of a capture are at the samples of its clock.

`U`, `X`, `Z`, `-` are shown as they are, in red or yellow: a bus with only
some of its bits undefined is written in binary.

**Waveform** (`:wave file.vcd`; `␣Bw` or `:wave` alone: the one closed last,
as it was; bits written one per variable are put back into buses): `h`/`l` move the cursor, `H`/`L` a
page, `0`/`$` the ends, `t` the trigger, `j`/`k` select a signal, `n`/`N`
the next / previous change of that signal, `+`/`-` zoom (down to many
samples per column), `r` hex / decimal / binary for the selected signal
(`R` for all of them; a signal with a radix of its own shows its letter,
`3fh`, and cycling back to the radix of all drops it), `s` 1-bit signals as two-row edges or as filled
bars, `g` a blank row between
the traces or none (compact, none, by default), `w` saves it as a `.vcd`
(below), `q` closes. The selected
signal's row is a little lighter, and the cursor column runs through every row. A bus shows each value as
a block (alternating shades, the value under the cursor highlighted);
every other bus is violet instead of blue, so a row is easy to follow.
`c` draws the sample clock under the ruler (one period per sample; zoom
in with `+` to see its edges). `o` (or `Enter`) opens the bus under the
cursor (`▸` / `▾`): one row per bit under it, MSB first, named `[3]`…;
`o` on a bit row closes its bus. The names are the shortest end of the
path that no other signal shares (`cnt`, or `u_a/cnt` and `u_b/cnt`);
`p` shows the full paths.

**Measuring.** `x` puts marker A at the cursor, `X` marker B (again at
the same sample removes it), `[` / `]` jump to them; their columns are
tinted and lettered on the ruler. The `measure` line above the first
signal shows `A→B +37 samples = +296 ns @ 125 MHz` (with only one marker,
from it to the cursor; with none, how to set them). The
sample clock's frequency comes from its name (`clk125`, `clk_125m`,
`clk_100mhz`, `sys_clk_50`, `clk_32k`, `clk_62p5`; not `clk2x`, `div2`);
when the name says nothing the measurement is in samples until `f` (or
`:wave freq 125`, `125MHz`, `8ns`) sets it; `:wave freq auto` goes back
to the name. `^h` / `^l` move the cursor a tenth of the screen at a time.

**Saving** (`w` in the waveform, `:wave save [path]`): `w` opens the command
line with a name to change into where it should go (relative to the project;
a folder keeps the name; `.vcd` is added). The file it came from is copied as
it is. An existing file is kept: `:wave save! <path>` replaces it.

A signal that is an enumeration in the VHDL shows its literals, and an
integer its value in decimal, when the names in the file are those of the
design (its top, or its testbench, first).
