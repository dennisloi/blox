# Environment variables

| variable | what |
|---|---|
| `VHDL_LIBRARIES` | the std / ieee library set (else `./vhdl_libraries`, next to the binary, `/usr/lib/rust_hdl/vhdl_libraries`) |
| `VHDL_LS_CONFIG` | another vhdl_ls config to load (as vhdl_ls does; `~/.vhdl_ls.toml` too) |
| `BLOX_VSG` | the `vsg` to run (else the one on the `PATH`) |
| `BLOX_VSG_CONFIG` | VSG's configuration (else `vsg.yaml`, `vsg_config.yaml`, `.vsg.yaml`, `vsg.json`) |
| `BLOX_SIMULATOR` | `ghdl`, `nvc` or a path: the simulator of `:simulate`, whatever the project says |
| `BLOX_THEME` | `light` or `dark` at start, whatever `:theme` kept |
| `BLOX_REPORTS` | where `␣!` reports go |
| `BLOX_ADDONS` | more folders of board addons (`:`-separated) |
| `BLOX_CHECK_VERBOSE` | `blox --check` prints every file |
| `XDG_RUNTIME_DIR`, `XDG_CONFIG_HOME`, `XDG_DATA_HOME`, `XDG_CACHE_HOME` | as usual |
| `WAYLAND_DISPLAY`, `DISPLAY` | the clipboard tool (wl-copy / wl-paste, xclip, xsel; OSC 52 always) |

Set by blox for a board addon: see [Board addons](../board/addons.md).
