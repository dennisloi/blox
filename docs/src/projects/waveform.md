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

## Values next to the code

While there is a waveform, open or closed with `q`, the code shows what
everything is at its cursor:

```text
│ │ ├     else   ✓
│ │ │ ╭ case state_s is   = RUN
│ │ │ │ ╭ when RUN =>   ✓
│ │ │ │ │ ▪ cnt_s <= cnt_s + 1;   = 3 → 4
│ │ │ │ │ ╭ if ( cnt_s = LAST ) then   ✗ cnt_s 3
```

* A declaration, an assignment and a port map line show the value of the
  signal, in the radix it has in the waveform; a record that of its elements.
* `✓` and `✗` tell whether a condition holds, with the values it depends on;
  in a `case`, which `when` is taken. `?`: the condition needs something the
  waveform does not have (a variable, a signal that was not captured).
* In a register, `3 → 4` is the value now and the one the next edge brings.
* Rows in a branch that is not taken show nothing, but the one the cursor is
  on.

| keys | |
|---|---|
| `]v` `[v` (`␣vn` `␣vp`) | the next / previous change of the signal under the cursor; `3]v`: the third |
| `]c` `[c` | the same of anything in this file but the clocks |
| `␣vs` | the signal under the cursor, selected in the waveform |
| `␣vw` | why it has this value ([below](#why-is-it-this)) |
| `␣vi` | which instance of the entity, which turn of a `for … generate` |
| `␣vv` (`:values`) | hides them, shows them again |

The time and the instance are in the status line (`◷ 75 ns · blinky_tb/dut`).
With several instances it is the one of the signal selected in the waveform,
until `␣vi` chooses another; its generics are those it is given there.

They are the values of the waveform with the code as it is *now*: after a
change to the code, `␣BS` runs it again and stays at the same time.

## Why is it this?

`␣vw` (`:why`) on a signal, or `W` on the one selected in the waveform, goes
to the assignment that gave it the value it has at the cursor: through port
maps, in whichever file it is. The time goes along: for a register to just
before the clock edge, so that the values next to the code are those it was
decided with.

```text
╭ cnt_s 5 → 6 at 105 ns · as it was before the edge ─────╮
│  IF     state_s = RUN   since 45 ns · state_s is RUN   │
│  IF     rst_i = 0   since 22 ns · not (rst_i = '1')    │
│  VALUE  cnt_s = 5   since 95 ns                        │
```

The list has what the value comes from: what the assignment reads (`VALUE`)
and the conditions around it (`IF`), the latest to change first. `Enter` asks
the same of that one, and so on back to where it started; the last line (or
`:why back`) returns. `Esc` stays at the code.

* Of an undefined value (`U`, `X`) the undefined ones come first: `Enter` a
  few times is where it began.
* A signal nothing has given a value yet: its declaration, and what each of
  its assignments waits for (`LATER`).
* `PERHAPS`: another assignment that may be the one, when a condition needs
  something the waveform does not have. Those that would give another value
  are left out.
