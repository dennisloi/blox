# The board setup

`␣Bi` (`:board setup`) opens the list of the project's interfaces. It is
kept in `<project>/.blox/board.toml`, saved at every change.

```text
╭ ⚡ board interfaces ────────────────────────────────────── .blox/board.toml ╮
│ JTAG  programming (openFPGALoader)                                          │
│  ● USB cable on this machine      -c ft2232 · sram            ● plugged in  │
│  ○ ecp5_evn on this machine       -b ecp5_evn · sram                        │
│  + add: look for cables                                                     │
│                                                                             │
│ Serial  the port the board addon talks through (␣Ba)                        │
│  ● Demo board on this machine     usb:1209:0001 · 115200 baud · addon demo  │
│  + add: look for serial ports                                               │
╰─ Enter use · a add · e edit · t test · r look again · d delete · x none … ──╯
```

| section | what it holds |
|---|---|
| JTAG | cables for programming: openFPGALoader `-b <board>` or `-c <cable>`, frequency, sram / flash |
| Serial | ports driven by a board addon: a `/dev` path or `usb:VID:PID[:SERIAL]`, the baud rate, the addon and its settings |

## Keys

| key | does |
|---|---|
| `j` `k`, `Tab` | move, next section |
| Enter | use this interface (●) |
| `x` | no interface of this kind in use |
| `a`, Enter on `+ add` | add: a scan for cables / ports |
| `e` | the interface's fields |
| `r` | look again at what is plugged in (also done after every test and scan) |
| `t` | test it: `openFPGALoader --detect`, the addon's `detect` (or `status`) |
| `d` | delete |
| `q` | close |

The scan (`+ add`) lists what it found, with its access (`NO ACCESS (udev
rule / group)` when your user cannot open it), next to the kinds set by hand
(a board openFPGALoader knows, a port by hand). A cable gets its
openFPGALoader name from its product id (`0403:6010` → `-c ft2232`, `6014` →
`ft232`, `6011` → `ft4232`). A port gets `usb:VID:PID:SERIAL` when the card
has a USB serial number, else `usb:VID:PID`; it is followed when the card
comes back as another tty. With several cards of the same kind, the serial
number picks one (a port is set up once: adding it again selects the
interface that has it): a bare `usb:VID:PID` takes the first it finds. `blox`
scans the serial numbers; `lsusb -v` shows them.

## Editing an interface (`e`)

`j` `k` choose a field, Enter changes it: typed, or the next value of the
memory (sram, flash) and of the addon (the ones installed). `t` tests it.

| JTAG field | | Serial field | |
|---|---|---|---|
| name | | name | |
| board | `-b` (`openFPGALoader --list-boards`) | port | `/dev/ttyACM0`, `usb:1209:0001` |
| cable | `-c`, when no board | baud | empty: 115200 |
| frequency | Hz, empty: 6 MHz | addon | `blox-board-<addon>` |
| memory | sram / flash | path | the addon's executable, when not found by name |
| note | what to check about the plug: [asked before a scan](programming.md#the-wrong-connector) | settings | `key=value, …` → `BLOX_ADDON_<KEY>` |

## The file

```toml
# blox: how this project reaches its board (:board setup)

jtag_in_use = "USB cable on this machine"
serial_in_use = "Demo board on this machine"

[[jtag]]
name = "USB cable on this machine"
cable = "ft2232"

[[serial]]
name = "Demo board on this machine"
port = "usb:1209:0001"
addon = "demo"
```

It is about your desk: for a project shared through git, it can go in its
`.gitignore`. Keys blox does not know are kept as they are.
