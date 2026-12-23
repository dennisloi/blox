# Building and testing

blox runs the project's own commands, the `[tasks]` of
[`.blox/project.toml`](projects.md#bloxprojecttoml), as background tasks.
Their output goes to a log pane under the editor (`␣Bv` / `:log` shows /
hides it, `:log N` shows an older run), and the status line shows the
running task.

| keys / command | runs |
|----------------|------|
| `␣Bb` `:build` | the task `build`. Saves the modified buffers first |
| `␣Bt` `:test` | the task `test` |
| `␣Bc` `:clean` | the task `clean` |
| `:task <name>` | any other one |
| `␣BT` `:testbench` | a testbench of the entity here ([below](#a-testbench)) |
| `␣Bs` `:simulate` | the testbench of the entity here, and its waveform ([below](#simulating)) |
| `␣Bp` `:program` | openFPGALoader into the FPGA's SRAM, through the JTAG interface in use ([Programming](../board/programming.md)) |
| `␣Bf` `:program flash` | the same into the SPI flash (kept at power-up) |
| `␣Bd` `:program detect` | `openFPGALoader --detect`: what is on the JTAG chain |
| `␣Ba` `:board [action [args]]` | the actions of the serial interface's [board addon](../board/addons.md) |
| `␣Bi` `:board setup` | [the board setup](../board/setup.md): JTAG and serial interfaces |
| `␣Bw` `:wave [file.vcd]` | [the waveform](waveform.md) closed last, or a file |
| `␣BB` `:tasks` | everything above, and the past runs |
| `␣Bk` `:stop` (or `x` in the log) | stops the running task: SIGTERM to its whole process group, SIGKILL 3 s later if anything is left; the next steps of a chain don't run |

While a task runs, the log title and the status line show the time left,
from how long the same command took last time in that folder (the last
run without errors, kept in `~/.cache/blox/durations.json`).

**`␣BP`** (`:build program`) builds, then programs the board if the build
had no errors. Some tools exit with 0 even then, so blox looks at the
messages too.

An example with the open ECP5 tools, for a top in `src/`:

```toml
[tasks]
build = """
mkdir -p build &&
yosys -m ghdl -p 'ghdl --std=08 src/*.vhd -e top; synth_ecp5 -json build/top.json' &&
nextpnr-ecp5 --25k --package CABGA256 --lpf constraints/top.lpf --json build/top.json --textcfg build/top.config &&
ecppack build/top.config build/top.bit
"""
```

## A testbench

`␣BT` (`:testbench`, `:tb`) makes a testbench of the entity the cursor is in
and opens it: `modules/adc/hdl/adc.vhd` gets `modules/adc/sim/adc_tb.vhd`
(a file that is not in an `hdl`, `rtl` or `src` folder gets it next to it).
If there is one already, that one is opened.

It has a constant for each generic, a signal for each port, named as they
are, the instance `dut`, and:

* a generator for each clock, an input named like one (`clk_i`,
  `sys_clk`). The period comes from the name (`clk125_i`: 8 ns), else it is
  10 ns.
* the resets, on for ten periods, then off. `rstn`, `rst_n`, `resetn` are on
  at `'0'`, others at `'1'`.
* the process `main`, with the cursor on a `TODO` where the test goes.
* the header of the entity's file, if it has one (`@file`, `@author`…): the
  licence as it is, the rest made anew. The author is git's `user.name`.

It is written as the project's testbenches are: with VUnit's context, setup,
watchdog and cleanup if they use VUnit (or `project.toml` says `vunit = true`), and with
the library they call their entities from (`test_lib.adc`). Without VUnit it
ends with `std.env.finish`.

A generic without a default starts at 0, 1 or whatever its type has, with a
note next to it. A port whose type leaves its range open gets
`(7 downto 0)`, with a note too.

## Simulating

`␣Bs` (`:simulate`, `:sim`) runs the testbench of the entity the cursor is
in with GHDL or NVC, and opens [its waveform](waveform.md). Nothing has to be
set up: blox finds the testbenches that have the entity in them, works out
which files they need and in which order, and compiles only those.

* From a testbench, that one is run. From an entity, `<name>_tb` if there is
  one; with several to choose from, a list. The one that ran last is taken
  again.
* `:simulate blinky_tb` runs that one, `:simulate 20 us` until that time.
  A testbench that does not end by itself is stopped at 1 ms.
* The errors of the compiler and the checks that fail (`assert`, `report …
  severity error`) are in the log like those of a build, with their place in
  the source. The waveform opens at the first one that failed.
* When it is run again the waveform stays where it was: same signals, zoom
  and time.

The simulator is the first of GHDL and NVC that is on the `PATH` (or in an
`oss-cad-suite` folder in the usual places) and starts. A project can say
more in [`.blox/project.toml`](projects.md#bloxprojecttoml):

```toml
[simulation]
simulator = "nvc"                    # or a path; $BLOX_SIMULATOR goes before it
std = "2008"
stop = "50 us"                       # instead of 1 ms
options = "-Wno-hide"                # more options for the compiler
```

Everything is in `.blox/sim/<testbench>/` (git does not see it): the
commands are in `run.sh`, which works without blox too.

**VUnit.** A testbench with VUnit's `runner_cfg` is run by VUnit
(`pip install vunit_hdl`), each test by itself. With GHDL each test has its
waveform, and a list lets you choose, those that failed first; with NVC there
is one, of the last test.
