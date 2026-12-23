# Command line

```sh
blox                      # inside a project: opens it (else a demo document)
blox design.vhd           # opens (imports) / creates a VHDL file
blox pins.lpf             # constraint files are block documents too
blox ~/fw/blinky          # a project folder
```

| option | does |
|---|---|
| `-V`, `--version` | the version, git commit and build time, and the addons it was built with |
| `-h`, `--help` | the usage |
| `--changes [rev \| rev..rev] [folder]` | what changed in the design since a commit (the last one), or between two, [in blocks](../projects/git.md#what-changed-in-blocks) |
| `--project [folder]` | what blox reads from the project, and its problems |
| `--check <files or folders>` | the import / save round trip: nothing lost, stable, no new syntax errors |
| `--regen <file.vhd>` | what saving the file would write |
| `--testbench <file.vhd>` | a testbench of each entity in the file (`:testbench` in the editor) |
| `--lint <files or project folders>` | what blox checks itself: widths that do not fit, choices a `case` misses, signals with two drivers or none, latches in VHDL files ([Analysis](../projects/analysis.md)), constraint files against the project. Of a folder: every file of its project. The exit status is 1 when there is an error among them (a width is a warning) |
| `--doc-keys` | the [key and command reference](keys.md) of this book, as Markdown |
