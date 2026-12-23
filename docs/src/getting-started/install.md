# Install and run

You need a Rust toolchain, version 1.87 or newer (vhdl_lang needs 1.87).

```sh
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh   # once
cargo build --release
./target/release/blox              # inside a project: opens it (else a demo document)
./target/release/blox design.vhd   # opens (imports) / creates a VHDL file
./target/release/blox pins.lpf     # constraint files are block documents too
./target/release/blox ~/fw/blinky     # a project folder
```

`vhdl_libraries/` is the std/ieee library set that ships with rust_hdl. blox
searches for it in this order:

1. `$VHDL_LIBRARIES`
2. `./vhdl_libraries`
3. next to the binary (`target/release/../../vhdl_libraries` also works)
4. in the sources it was built from
5. `/usr/lib/rust_hdl/vhdl_libraries`

Your `~/.vhdl_ls.toml` and `$VHDL_LS_CONFIG` are also loaded, the same way
vhdl_ls loads them.

To keep the `blox` of your `PATH` up to date with the sources:

```sh
cargo install --path . --locked     # writes ~/.cargo/bin/blox
```

## With addons

A vendor's tools, boards on other machines and the like are
[addons](../reference/extending.md). They are built into blox: put the ones
you want in the folder `addons/` of the blox sources, in any mix.

```sh
git clone <the addon's repository> addons/<name>    # or a link to its folder
cargo addons                        # which there are
cargo addons install                # blox with all of them, on your PATH
cargo addons --with a,b install     # with these only
```

`cargo addons` takes any other command of Cargo too (`build --release`,
`test`), for that blox. `cargo install --path .` is always the blox without
them. An addon can need libraries of the system: its README says which.

## After an update

An open blox picks up the new binary with `␣R` (`:reload`): buffers saved,
the same file and line.

`blox --version`, `:version`, the first message after starting and the help
screen's title show the version, the git commit and the build time: this
is early alpha, so check you run the latest. The first two also list the
addons, each with its commit.
