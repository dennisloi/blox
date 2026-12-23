# Addons of blox

blox knows VHDL, constraint files, git, openFPGALoader and the commands a
project names. A vendor's tools are something else: their own kind of
project, the messages they print, their debug cores, the pins of their
packages. That can be added by an **addon of blox**, a Rust package that is
built together with blox and gives one `blox` binary.

(A [board addon](../board/addons.md) is a program that drives one board. It
needs no build of blox.)

There are two kinds of them:

* **a vendor's addon** takes the place of `src/addon.rs`. There is one, or
  none: it has its own kind of project, its views and its reports.
* **small addons** go next to it (or to blox alone), as many as you like.
  Each is a type that implements the trait `Addon` of `src/addons.rs`, with
  only the methods it needs.

## What a vendor's addon can add

`src/addon.rs` is the built-in one, which adds nothing: each item in it is a
hook, with a comment that says what it is for. An addon can

* recognise its own kind of project, and fill in the sources, the top, the
  constraint files, the bitstream and the tasks;
* give the pins of a package and the libraries of the vendor's primitives;
* do the build itself, read messages and summaries out of the logs, and add
  to them when a task has ended;
* add leader keys, `:` commands and help, or take the place of blox's;
* add full screen views, marks on the rows and a text in the status line;
* add rows and fields to the board setup, and programmers of its own;
* say what a card runs before and after it is programmed;
* show samples it captured in the waveform, with a panel of its own;
* add pages to this book, or replace some.

## What a small addon can add

* leader keys, `:` commands, help, tasks, marks on the rows, pages;
* to the project that was read, and the build in the place of the one there
  is;
* what to check on a project's board before its JTAG chain is scanned;
* the way to **boards on other machines**: blox keeps the machines and which
  one an interface is on (`remotes`, `host` in `.blox/board.toml`) and has
  the rows for them, but connects to none by itself. An interface on a
  machine that no addon reaches is never taken for one that is plugged in
  here;
* something for another addon, by a name (`offers`).

What it wants to keep in `.blox/board.toml` can go there under any key: blox
keeps those it does not know.

## How it is put together

```text
my-blox/
├── Cargo.toml      [[bin]] name = "blox", path = "blox/src/main.rs"
├── build.rs        calls build() of blox/build.rs
├── blox/           the blox sources (a git submodule)
├── vendor/         the vendor's addon:
│   ├── src/mod.rs      every item of blox/src/addon.rs, doing something
│   └── docs/src/       its pages, with a SUMMARY.md
└── small/          one more:
    ├── src/mod.rs      pub static ADDON: Small = Small; impl Addon for Small { … }
    └── docs/src/
```

The dependencies of its `Cargo.toml` are blox's and those of the addons.
`build.rs` is:

```rust
use std::path::Path;

#[allow(dead_code)]
#[path = "blox/build.rs"]
mod blox;

fn main() {
    let here = std::env::var("CARGO_MANIFEST_DIR").unwrap();
    let here = Path::new(&here);
    blox::build(&here.join("blox"), here, Some(&here.join("vendor")), &[("small", &here.join("small"))]);
}
```

(`None` and `&[]` are a blox without them. An addon and the package can be
the same folder.)

`cargo build` in `my-blox` then builds blox with `vendor/src/mod.rs` in place
of `src/addon.rs`, and the small ones as `crate::addons::small`. They are
part of the crate, so all of blox is open to them (`crate::app::App`,
`crate::project::Project`…). There is no stable interface: a hook that was
changed is a compile error there.

The list of keys and commands of this book is of one build: with addons that
add some, `cargo run -- --doc-keys > docs/src/reference/keys.md` in one of
their folders.
