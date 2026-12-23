# Addons

Put the addons you want in this folder, each in one of its own, and build
blox with them:

```sh
git clone <the addon's repository> addons/<name>     # or: ln -s <its folder> addons/<name>
cargo addons install                                 # blox with all of them, on your PATH
```

| in the blox folder | does |
|---|---|
| `cargo addons` | lists the addons that are here |
| `cargo addons install` | installs blox with all of them |
| `cargo addons --with a,b install` | with these only |
| `cargo addons build --release`, `cargo addons test` … | any other command of Cargo |
| `cargo install --path . --locked` | blox without any |

`blox --version` says which ones it has. To update, `git pull` in blox and in
the addons, and install again. To remove one, delete its folder (or the link).

Everything here but this file is left out of git. `Cargo.toml`, `build.rs` and
`Cargo.lock` are written by `cargo addons`: do not edit them.

How to write one: [Addons of blox](../docs/src/reference/extending.md).
