# Board addons

A board with its own way of being managed (a card programmed through its
microcontroller, a vendor tool…) gets an executable that lives outside
blox, written in any language, found when it is needed. It drives the
**serial interface in use** (the board setup), next to the JTAG one
(`␣Bp`), and has its own menu (`␣Ba`, `:board`).

`␣Ba` lists its actions; `:board program`, `:board sh ls /` run one
directly. An action that takes arguments opens the command line for them.

## Where blox looks

`blox-board-<name>` in, in order:

1. the interface's `path`
2. `<project>/.blox/addons/`
3. `$BLOX_ADDONS` (`:`-separated)
4. `~/.config/blox/addons/`
5. `$PATH`

## Writing one

- `blox-board-<name> describe` prints its actions as JSON:

  ```json
  {"name": "Demo", "actions": [
    {"name": "program", "help": "…", "bitstream": true},
    {"name": "sh", "help": "…", "args": "<command…>"}
  ]}
  ```

  `bitstream`: the action writes the project's bitstream: blox refuses it
  before a build, and asks first (what goes where); `args`: the picker
  opens the command line for them.
- `blox-board-<name> <action> [args…]` does it, in the project root, as a
  task: its output goes to the log, `:stop` stops it, exit status 0 is
  success.
- The environment:

  | variable | |
  |---|---|
  | `BLOX_PROJECT`, `BLOX_NAME` | the project root and name |
  | `BLOX_BITSTREAM` | the `.bit`, once built |
  | `BLOX_DEVICE`, `BLOX_PACKAGE`, `BLOX_IDCODE` | from `.blox/project.toml` |
  | `BLOX_ADDON_PORT` | a `/dev` path (`usb:VID:PID[:SERIAL]` looked up) |
  | `BLOX_ADDON_PORT_USB` | the port as set, `usb:VID:PID[:SERIAL]` (only when it is one): who the card is. The `/dev` name is only what it is called when the action starts; after a restart a card may come back under another name, and its old name may be another card's. An addon that reopens the port finds the card again by this (by its USB serial number), never by the old name |
  | `BLOX_ADDON_BAUD`, `BLOX_ADDON_NAME` | the interface's |
  | `BLOX_ADDON_<KEY>` | every setting of the interface |

An action marked `"hidden": true` in `describe` is left out of the `␣Ba`
menu (blox runs it itself); `:board <action>` still runs it.
