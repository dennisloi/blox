# How it works

`src/` has the parts that know nothing of the screen or the keys, one file
each; `src/app/` what the keys and commands do; `src/ui/` how it is drawn;
`src/tests/` the headless tests, by the same subjects.

**The document**

| file | role |
|---|---|
| `template.rs` | The block definitions. One table entry per VHDL construct: header segments (literal text and fields), bodies (C-shaped slots for child rows), footer. |
| `doc.rs` | Document tree (raw rows and blocks), paths, flattening into visible rows. |
| `compile.rs` | Tree to VHDL text, plus a **source map**: every output line and every field's column span is tied back to its editor row. |
| `import.rs`, `constraints.rs`, `lang.rs` | Text to tree: VHDL, LPF / LDC, and which language a buffer holds. |
| `vhdfile.rs` | Files as they are: encoding, byte order mark and line ends kept. Files blox did not make are read and written through it. |
| `expr.rs` | An expression as a tree of operators and operands, by position in the text; it also reads one that is half typed. |
| `highlight.rs`, `snippets.rs`, `doxy.rs` | Colours, snippets, comment headers. |

**The project**

| file | role |
|---|---|
| `analysis.rs` | Background thread with an in-memory `vhdl_lang::Project`. It analyses the compiled text and answers completion requests. Requests are coalesced, so the UI never waits. |
| `project.rs`, `workspace.rs` | The project model (`.blox/project.toml`, `vhdl_ls.toml`) and what the IDE knows beyond the buffers. |
| `design/` | The design index: entities, ports, signals, instances, generates. `tree.rs` reads a file from `vhdl_lang`'s syntax tree, `scan.rs` one with a syntax error from its tokens; `eval.rs` works out constant expressions, `width.rs` how many bits an expression has; `index.rs` puts the files together and follows a path (`u_a/gen[1].u_b/cnt`) with each instance's generics. |
| `diagram/` | The block diagram, from the index; `states.rs` in it draws a state machine. |
| `widths.rs` | The widths that do not fit in the open file and the choices a `case` misses, as diagnostics, and the width shown at the end of the row. |
| `drivers.rs` | Signals with two drivers or none, latches, as diagnostics. |
| `clocks.rs`, `cross.rs` | The clocks of an architecture and the signals between them; the safe ways to put in. |
| `signature.rs` | The parameters of functions and procedures, for the argument being typed. |
| `fsm.rs` | State machines: their states and transitions. |
| `lint.rs`, `check.rs` | `blox --lint` and `blox --check`. |
| `testbench.rs` | A testbench written from an entity. |
| `device.rs`, `cstcheck.rs` | Package pins, sysIO standards; the LPF / LDC checks. |
| `tasks.rs`, `warnings.rs`, `git.rs`, `vsg.rs` | Background tasks (the build, the tests…) and their messages, ignored warnings, git, the style guide. |
| `board.rs`, `boardcfg.rs`, `scan.rs` | Board addons, `.blox/board.toml`, what is plugged in. |
| `wave.rs`, `wave/` | Waveforms: for each signal only its changes; the readers of VCD and GHW. |
| `values.rs` | What the values of a signal stand for, by its declaration. |
| `live.rs`, `live/` | The code at a moment of a waveform: an evaluator of expressions with its values, and what each row says then. |
| `changes.rs` | Two versions of a file compared as blocks. |
| `extract.rs`, `inline.rs` | Statements as a module of their own, and an instance's module in its place. |
| `why.rs` | The assignment that gave a signal its value, and what that read. |
| `order.rs`, `sim.rs` | The files a unit needs in their order, and the commands that simulate it. |
| `results.rs`, `nextpnr.rs` | What a build reached (clocks, paths, area), registers of the netlist in the source, the builds kept; nextpnr's report. |
| `addon.rs`, `addons.rs` | The hooks of a vendor's [addon of blox](extending.md); those of the small ones next to it. |
| `xtask/` | `cargo addons`: the package of blox and the addons in `addons/`. |

**The editor** (`app.rs` holds the state, `app/` what is done with it)

| file in `app/` | role |
|---|---|
| `keys.rs` | Where a key or a paste goes: the popups, the views, the panes, then the mode. |
| `views.rs` | The full screen views: which are open, which is on top, and what works the same in all of them (`?` `q` `:` `F1`, pastes). |
| `line.rs` | A line being typed. The command line, `/`, filters, prompts and values are all one of these. |
| `nav.rs` | Moving in a list: the same keys in every list. |
| `command.rs`, `leader.rs`, `picker.rs` | `:commands`, the `␣` keys, the searchable lists. |
| `typing.rs`, `suggest.rs`, `instance.rs` | The typing engine ([Blocks and the typing engine](../editing/typing.md)), the suggestions, instances filled from their entity. |
| `moves.rs`, `edits.rs`, `vimtext.rs`, `visual.rs`, `plaintext.rs` | Normal mode: rows and fields, characters inside a field, selections, plain text. |
| `operate.rs` | Normal mode on operators and operands. |
| `files.rs`, `disk.rs`, `bufwin.rs`, `explorer.rs` | Reading and writing, files changed on disk, buffers and windows, the file tree. |
| `diags.rs`, `ide.rs`, `run.rs` | Answers of the analysis, project actions, tasks and the log. |
| `convert.rs`, `chains.rs`, `states.rs`, `crossing.rs` | What `␣ca` offers: other forms of a statement, `if` ↔ `case`, resets; and the state machines and clocks shown. |
| `live.rs`, `why.rs` | The values next to the code, and moving through them; from a value to where it came from. |
| `testbench.rs`, `simulate.rs` | A testbench of an entity; running it and opening its waveform. |
| `changes.rs` | `:changes` and `blox --changes`; the blocks in the git view. |
| `results.rs` | `:timing`, `:usage`, `:builds`, and the slow paths on the rows. |
| `program.rs` | Programming a card, and the question before it. |
| `recover.rs` | Copies of unsaved work, and the offer after a crash. |
| `gitview.rs`, `boardview.rs`, `waveview.rs`, `diagramview.rs`, `statesview.rs`, `docview.rs`, `sources.rs` | One view each; `ui/` has a file for its drawing. |

A new view is a variant of `ViewId` in `views.rs` and an arm in each of its
matches; its lists use `list_key`, its typed lines a `LineEdit`, and its
drawing puts its key list in `hints` for `?`.

## Tests

`cargo test` needs no project and no board, and programs nothing. With
`BLOX_TEST_VHDL=<folder>` it also checks that both readers of the design
index agree on every `.vhd` under that folder (`cargo test both_readers --
--nocapture` lists the differences).

Many of the tests start an analysis with the whole IEEE library. With 16 at
a time that is several GB: `cargo test -- --test-threads=2` keeps it low.

The tests are run locally for now. `.github/workflows/tests.yml` runs them
and clippy on GitHub, but only when it is started by hand.

## Where a message goes

Diagnostics from vhdl_lang carry positions in the compiled text. The source
map turns those into *(row, field)*, so a type error lands on the field chip
that caused it: it is underlined in the editor, and the message is shown as
virtual text.

## Can rust_hdl define the blocks?

Partly. What it does here:

* **Validation, diagnostics and completion.** The compiled text goes
  through `vhdl_lang::Project`, the same engine as vhdl_ls. The library is
  linked in directly rather than talked to over LSP, so there's no JSON-RPC
  and no process boundary. Analysis runs on a background thread after every
  edit, and the statusline shows how long each run takes.
* **Ctrl-Space completion** in a field calls `list_completion_options` at
  the field's position in the compiled text, mapped through the source map.

What it doesn't do: rust_hdl's AST (`vhdl_lang::ast`) mirrors the LRM
grammar, which is much finer-grained than what you want as blocks. One
`signal` declaration is about 10 AST nodes. Generating blocks from it would
give you a parse-tree editor, not a Scratch editor. Hand-written templates
for the common constructs, with raw rows for everything else, work better.

Importing existing files uses a small parser of its own rather than the
rust_hdl AST (see *Opening VHDL files*). It needs source-level detail the
AST drops: comments, where a comment sits on its line, and banners.
