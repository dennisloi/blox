# Programming

| keys | command | does |
|---|---|---|
| `␣Bp` | `:program` | the bitstream into the FPGA's SRAM (or the flash: the interface's memory) |
| `␣Bf` | `:program flash` | into the SPI flash, kept at power-up |
| `␣Bd` | `:program detect` | `openFPGALoader --detect`: what is on the JTAG chain |
| `␣BP` | `:build program` | build, then program if the build had no errors |

All of it goes through the **JTAG interface in use** ([the board
setup](setup.md)). The bitstream is the `bitstream` of
[`.blox/project.toml`](../projects/projects.md#bloxprojecttoml).

## The question before it

```text
╭ ⚡ program the FPGA? ────────────────────────────────────────────────────────╮
│ design    demo · top.bit · built 12m04s ago                                  │
│ into      the FPGA's SRAM: until power-off                                   │
│ through   USB cable · this machine · -c ft2232                               │
╰─────────── y yes · a yes, and don't ask again until blox is closed · n no ───╯
```

The IDCODE tells one kind of FPGA from another, not one card from another:
two equal cards take each other's design. So blox shows what goes where, and
asks. `␣BP` asks before the build, not after it; so does a board addon's
action that writes the bitstream. `a` holds for this interface until blox is
closed.

## What happens

1. **IDCODE check**: `openFPGALoader <cable> --detect` first; the chain
   must hold the FPGA of `idcode` in `project.toml` (when it is given), else
   nothing is written.
2. `openFPGALoader <cable> [-f] <bitstream>`. openFPGALoader finds the FPGA
   model itself, so only the cable is project specific.
3. Right after a build (`␣BP`), the output goes on in the build's log, the
   build's warnings still listed next to it.

## The wrong connector

A scan writes nothing, but on a connector that is not the FPGA's it moves
other pins. Some boards have the JTAG of a microcontroller on the same kind of
connector: a scan there can reset it. For such a board, say in the `note` of
the interface which connector is which. blox shows it and asks before the
first scan through the interface.

## When it fails

| message | what to do |
|---|---|
| `no programming interface yet` | `␣Bi`, + add under JTAG |
| `which file is the bitstream?` | `bitstream = "…"` in `.blox/project.toml` |
| `no FPGA found on the JTAG chain` | the lines under it say what the scan's output points to: the cable was not opened, all ones or all zeros on the chain (no power, or a connector that is not the FPGA's). Look at the plug before trying again |
| `the chain has … but …` | another FPGA than the project's (or the wrong board) |
| `Failed to claim FPGA device: incompatible file format` | the file has no `.bit` / `.bin` extension openFPGALoader knows |
| `openFPGALoader not found on this machine` | install it |
