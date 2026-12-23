# Projects

blox looks for the project at or above the folder it starts in, or above
the file it opens: the nearest folder with a `.blox/project.toml` or a
`vhdl_ls.toml`. Neither is needed to edit a file.

| file | what blox takes from it |
|------|-------------------------|
| `vhdl_ls.toml` | the sources, as vhdl_ls reads them, and the name of their library |
| `.blox/project.toml` | the top, the constraint files, the bitstream, the commands that build and test |

Without a list of files in `vhdl_ls.toml` the sources are every `.vhd` and
`.vhdl` under the folder (not in `build/`, `target/`, `vunit_out/` or a
hidden folder).

## `.blox/project.toml`

`:project init` writes one with what blox can tell by itself, to fill in.
Every key can be left out:

```toml
name = "crossing"
top = "top"                          # else the entity nothing instantiates
lpf = "constraints/top.lpf"
ldc = "constraints/top.ldc"
device = "LFE5U-25F"
package = "CABGA256"
speed = "6"                          # its speed grade
idcode = "0x41111043"                # the JTAG chain must have it before a load
bitstream = "build/top.bit"          # what :program loads
reports = ["build/report.json"]      # nextpnr's: for :timing and :usage
vunit = true                         # new testbenches are VUnit's

[tasks]                              # shell commands, run in this folder
build = "make"
test = "python3 run.py"
clean = "make clean"
lint = "ghdl -s src/*.vhd"           # any other name: :task lint

[simulation]                         # for :simulate, all optional
simulator = "ghdl"                   # or "nvc", or a path
stop = "100 us"                      # the latest time a simulation runs to
```

Paths are relative to the project's folder. A file that is not there, a key
that is not one of these and a pattern of `vhdl_ls.toml` that matches
nothing are listed in the problems (`␣Px`). A table with the name of an
[addon](../reference/extending.md) this blox was built with (`[ecp5]`) is
for that addon.

A file is a testbench when it is in a folder `sim`, `tb`, `testbench` or
`testbenches`, or is called `x_tb.vhd` or `tb_x.vhd`.

## Looking at it

* **`␣Pp`** (`:project`): the project's files (top, constraints, settings,
  sources, testbenches) and commands. `:project reload` re-reads it; saving
  `project.toml` or `vhdl_ls.toml` from blox reloads it too.
* `blox --project [dir]` prints the same from the shell.
* **`␣Pl`** (`:sources`): which modules `vhdl_ls.toml` lists. Every module
  of the project and its libraries (a folder with `hdl/`, or a folder of
  `.vhd`) is a row with a checkbox, marked when the top needs it (instances
  and `use`d packages, followed through the design). `a` checks what the top
  needs, `t` the testbenches, `space` one module, `/` filters, `w` writes
  `vhdl_ls.toml` (the rest of the file is kept), `o` shows the module in the
  explorer.
* In text files (`project.toml`, `vhdl_ls.toml` …) paths complete from the
  project's folder; modules (folders with `hdl/`) come first.
