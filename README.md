# blox: a structural VHDL IDE in the terminal

A terminal editor for VHDL where what you type turns into **blocks**: type
`signal`, `if` or `clk_i : in std_logic;` as you always do, and each becomes
a block with its own fields, like Scratch. The keys are vim's. The file on
disk is plain VHDL, and rust_hdl's `vhdl_lang` checks it at every key.

![Typing a small module: the text becomes blocks, the VHDL appears next to it, a type error is marked on its field and goes away once fixed](docs/images/typing.gif)

Around the editor there is an IDE: the project, checks over the whole
design, builds, waveforms and the board, without leaving the terminal. It is
not tied to a vendor: it runs the commands your project names. Pin and clock
constraints are Lattice's LPF and LDC files, which the open ECP5 tools read
too.

> Early alpha: keep your designs in git.

## What it looks like

The design in these pictures is a made-up one, a pedestrian crossing.

### Blocks on the left, VHDL on the right

Every block has the colour of its kind, and operators are blocks of their
own between their operands. `␣o` shows the VHDL it compiles to, following
the cursor. What blox has no block for stays a row of text, written as it is.

![A state machine as nested blocks, with the VHDL compiled from it next to it](docs/images/blocks.png)

### Mistakes are found while you type

On top of the errors of `vhdl_lang`, blox checks what otherwise shows up
only in a build, or on the board: widths that do not fit, choices missing in
a `case`, latches, signals nothing drives or driven twice. `␣ca` offers a
fix where there is one, and `blox --lint` does the same checks from the
shell.

![Four mistakes marked on their rows: a signal nothing drives, 9 bits for 8, a missing case choice, a latch](docs/images/checks.png)

### The design as a diagram

`␣Pd` draws the design one level at a time, each wire followed through the
assignments between the instances. `Enter` goes into a box, `o` opens its
source. *Experimental.*

![Block diagram of four connected instances, the wires of the selected one in colour](docs/images/diagram.png)

### State machines and clocks

`␣gm` lists what leads from which state to which, and when; `Enter` jumps
there. `␣gc` does the same for the clocks and the signals that cross between
them.

![The list of transitions of a state machine with their conditions](docs/images/states.png)

## And the rest of the way to the board

| | |
|---|---|
| **Project** | files and instance tree, go to declaration and references, search and rename, git |
| **Build** | the project's own build and test commands in the background, their messages linked to the source; testbenches written for an entity |
| **Simulation** | one key finds the testbench of an entity, compiles what it needs with GHDL or NVC, runs it and opens the waveform; VUnit too |
| **Values in the code** | next to each row what it is at the waveform's cursor: which branch is taken, which state, what the next edge brings |
| **Clock crossings** | listed, and made safe with `␣ca`: two registers, pulses, a handshake, a gray code |
| **Refactoring** | statements to a module of their own with its ports and generics, an instance's module back in its place, renaming |
| **State machines** | drawn, and with a waveform: where it is, how often it was in each state, the transitions that never came |
| **Why?** | from a value to the assignment that gave it, with the conditions that held, and back step by step through the files |
| **What changed** | since a commit, in blocks: a port added, a state removed, a signal renamed; not lines, and not the spacing |
| **Timing and area** | the slow paths on the rows they start and end at, what each instance takes, each build next to the one before |
| **Waveform** | VCD, GHW and FST in the terminal: buses, records, states by name, markers that measure |
| **Board** | programming over JTAG with openFPGALoader, a board's own tool |

## Build and run

Rust 1.87 or newer:

```sh
cargo build --release
./target/release/blox              # inside a project: opens it
cargo install --path . --locked    # or: blox on your PATH
```

Details in [Install and run](docs/src/getting-started/install.md).

## Addons

blox alone knows no vendor's tools and no board. Addons add them: the ones
you want go in [`addons/`](addons/README.md), in any mix, and are built in.

```sh
git clone <the addon's repository> addons/<name>    # as many as you want
cargo addons install                                # blox with all of them
```

`cargo addons` lists what is there, `cargo addons --with a,b install` takes
only some. How to write one: [Addons of blox](docs/src/reference/extending.md).

## Documentation

The book is in [`docs/`](docs/src/SUMMARY.md) ([mdBook](https://rust-lang.github.io/mdBook/)):

```sh
cargo install mdbook --locked      # once
mdbook serve docs --open           # in the browser, rebuilt at every save
mdbook build docs                  # docs/book/index.html
```

| part | |
|---|---|
| [Getting started](docs/src/getting-started/install.md) | install, the screen, the leader key |
| [Editing](docs/src/editing/typing.md) | how typing becomes blocks, vim keys, helpers, constraint files |
| [Projects](docs/src/projects/projects.md) | what blox reads, analysis, diagram, state machines, building, the log, waveforms, git |
| [The board](docs/src/board/overview.md) | board setup, programming, board addons |
| [Reference](docs/src/reference/keys.md) | every key and command, the command line, files, environment, internals, addons of blox |

The book is compiled into blox too: `F1` opens the page of what is on
screen, `:doc [topic]` (`␣H`) any page. `␣?` lists every key and command
(searchable), `␣h` is the help screen.

## License

[MIT](LICENSE). The std and ieee sources in `vhdl_libraries/` are other
people's, with licenses of their own: [vhdl_libraries/LICENSES.md](vhdl_libraries/LICENSES.md).
