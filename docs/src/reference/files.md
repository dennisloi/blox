# Files blox reads and writes

## In the project

blox reads `vhdl_ls.toml` and the constraint files, and never changes them on
its own (`w` in `␣Pl` writes the list of files of `vhdl_ls.toml`).

Its own files are in `<project>/.blox/`:

| file | what | written by |
|---|---|---|
| `project.toml` | the top, the constraints, the bitstream, the commands | you, `:project init` starts it: [Projects](../projects/projects.md) |
| `board.toml` | the interfaces to the board | `␣Bi`: [The board setup](../board/setup.md) |
| `warnings.toml` | build warnings the project ignores | `i` in the log, `:warnings`: [The log](../projects/log.md) |
| `sim/` | the simulations: the commands, what they compiled, the waveforms. It can be deleted, and git does not see it | `:simulate`: [Simulating](../projects/building.md#simulating) |
| `builds/` | what the last builds reached, to compare the next with; git does not see it | a build, `:builds`: [Timing and area](../projects/results.md) |
| `addons/` | board addons for this project only (`blox-board-<name>`) | you: [Board addons](../board/addons.md) |

A file of these that blox cannot read (a typo in it, no permission) is said,
and never written over: put it right first.

## Elsewhere

| path | what |
|---|---|
| `~/.cache/blox/durations.json` | how long each task took (the time left shown while one runs) |
| `$BLOX_REPORTS`, else `reports/` in the blox sources, else `~/.local/share/blox/reports` | `␣!` reports (`<date>_<time>.md` and `.ans`) |
| `~/.config/blox/addons/` | board addons for every project |
| `~/.config/blox/theme` | `light` or `dark`: what `:theme` / `␣wt` chose last |
