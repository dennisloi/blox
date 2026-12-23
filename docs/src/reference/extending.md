# Addons of blox

blox knows VHDL, constraint files, git, openFPGALoader and the commands a
project names. A vendor's tools are something else: their own kind of
project, the messages they print, their debug cores, the pins of their
packages. That can be added by an **addon of blox**: Rust code in a folder of
its own that is built together with blox and gives one `blox` binary. Which
addons a blox has is up to who builds it:
[With addons](../getting-started/install.md#with-addons).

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
* settings of its own, in a table with its name in `.blox/project.toml`
  (`Project::settings`), and libraries with a vendor's primitives;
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
my-addon/
├── addon.toml      what it is called, and what it needs
├── src/mod.rs      a vendor's: every item of blox's src/addon.rs, doing something
│                   a small one: pub static ADDON: Mine = Mine; impl Addon for Mine { … }
└── docs/src/       its pages, with a SUMMARY.md (may be left out)
```

`addon.toml`:

```toml
name = "my_addon"          # small letters, digits and _: the module crate::addons::my_addon
vendor = true              # it takes the place of src/addon.rs: the module is crate::addon
needs = ["other"]          # addons it cannot do without

[dependencies]             # as in a Cargo.toml: what blox itself does not have
usb = { git = "https://…", rev = "…", optional = true }

[features]
default = ["usb"]
usb = ["dep:usb"]
```

Only the name has to be there. `cargo addons` (`xtask/`) puts the addons in
the folder `addons/` together with blox: it writes `addons/Cargo.toml`, with
blox's dependencies and theirs, and a build script that gives their folders to
`build()` in blox's `build.rs`. A crate that two of them want is there once,
with the features of both; when they want two versions of it, that is said.
Give a git dependency a `rev`: nothing else fixes it.

An addon is part of the crate, so all of blox is open to it
(`crate::app::App`, `crate::project::Project`…). There is no stable interface:
a hook that was changed is a compile error there. Its tests run with
`cargo addons test`, next to blox's.

The page of the [keys and commands](keys.md) is made inside blox, so it has
those of every addon that is in it.

## A preset

A repository can also have blox and some addons at commits that were tested
together, for `cargo install --path <folder> --locked`. In the blox that is in
it (a git submodule):

```sh
cargo addons --package <folder> <addon's folder>…
```

writes that package to `<folder>`; it is committed, `Cargo.lock` too.
