# How blox reaches the board

What touches the board goes through **interfaces**, set up once per project
in the board setup (`␣Bi`) and kept in `<project>/.blox/board.toml`:

| interface | used for | through |
|---|---|---|
| **JTAG** | programming (`␣Bp`) | openFPGALoader |
| **Serial** | the board's own tool: a **board addon** (`␣Ba`) | a port (`/dev/ttyACM0`, or `usb:VID:PID[:SERIAL]`) and an executable `blox-board-<name>` |

```text
 blox ── sources, build
   │
   ├─ JTAG ──── openFPGALoader ─► cable ─► FPGA
   │
   └─ Serial ── board addon ────► /dev/ttyACM0 ─► the board's microcontroller
```

A new project has no interface set: `␣Bp` and `␣Ba` say so and point to the
board setup.

## The usual way

1. `␣Bi`: the board setup.
2. **+ add** under JTAG: blox looks for FTDI cables; pick yours. The first
   one added is the one in use (●).
3. **+ add** under Serial, if the board has its own tool: pick its port; the
   addon is guessed from the product name.
4. `t` on each interface tests it (`openFPGALoader --detect`, the addon's
   `detect`).
5. `␣Bb` build, `␣Bp` program (or `␣BP` both), `␣Ba` the addon's actions.
