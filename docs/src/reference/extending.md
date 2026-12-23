# Addons of blox

blox knows VHDL, constraint files, git, openFPGALoader and the commands a
project names. A vendor's tools are something else: their own kind of
project, the messages they print, their debug cores, the pins of their
packages. That can be added by an **addon of blox**, a Rust package that is
built together with blox and gives one `blox` binary.

(A [board addon](../board/addons.md) is a program that drives one board. It
needs no build of blox.)

## What it can add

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

## How it is put together

```text
my-addon/
├── Cargo.toml      [[bin]] name = "blox", path = "blox/src/main.rs"
├── build.rs        calls build() of blox/build.rs
├── blox/           the blox sources (a git submodule)
├── src/mod.rs      every item of blox/src/addon.rs, doing something
└── docs/src/       its pages, with a SUMMARY.md
```

The dependencies of its `Cargo.toml` are blox's and its own. `build.rs` is:

```rust
use std::path::Path;

#[allow(dead_code)]
#[path = "blox/build.rs"]
mod blox;

fn main() {
    let here = std::env::var("CARGO_MANIFEST_DIR").unwrap();
    let here = Path::new(&here);
    blox::build(&here.join("blox"), &[here]);
}
```

`cargo build` in `my-addon` then builds blox with `src/mod.rs` in place of
`src/addon.rs`. It is part of the crate, so all of blox is open to it
(`crate::app::App`, `crate::project::Project`…). There is no stable
interface: a hook that was added or changed is a compile error there.

An addon can be extended in the same way, by a package that has it in a
folder: `build` takes all of them (`&[addon, here]`), the first with the
code, each with its pages.
