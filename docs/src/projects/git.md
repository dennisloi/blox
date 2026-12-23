# Git

`␣Gg` opens the project's repository full screen (the one it is in, so a
project inside a bigger repository shows that one). Four tabs (`Tab`,
`1`-`4`), the list on the left and what is selected on the right (the
diff, the commit, the submodule), `J`/`K` scroll the right:

| tab | keys |
|---|---|
| 1 status | staged, changes, untracked, conflicts; `s` stage / unstage, `a` stage all, `u` unstage all, `d` discard (asks; an untracked file is deleted), `c` commit (type the message), `C` amend, `Enter` opens the file |
| 2 submodules | see below |
| 3 log | the last 300 commits with their branches and tags; `y` copies the hash |
| 4 branches | local and remote, with their upstream and ahead / behind; `Enter` checks out (a remote one gets a local branch tracking it), `n` new branch, `D` delete (asks) |

In every tab: `f` fetch (all remotes, tags), `p` pull (fast-forward only),
`P` push (sets the upstream the first time), `z` / `Z` stash / pop, `r`
reload, `:` and `␣` as everywhere, `q` back or close. Fetch, pull, push and
submodule updates are tasks: their output goes to the log, a password is
never waited for (`GIT_TERMINAL_PROMPT=0`, ssh in batch mode), and the view
reloads when they end. `␣Gf` `␣Gp` `␣GP` do the same without the view.

## What changed, in blocks

`␣Gc` (`:changes`) lists what is different from the last commit as the
design sees it, in every VHDL and constraints file of the project's
repository, with what is not saved yet. `Enter` goes there. `:changes
main~3` compares with another commit, a branch or a tag.

```
~ port en_i: type std_logic → std_logic_vector(1 downto 0)    counter · counter.vhd
+ port ready_o : out std_logic                                counter · counter.vhd
+ state STOP: in state_t                                      counter(rtl) · counter.vhd
= signal count_s: it was cnt_s                                counter(rtl) · counter.vhd
~ if: en_i = '1' → en_i = '1' and ready_s = '1'               counter(rtl) › main › when IDLE · counter.vhd
^ u_sync : entity work.sync: moved into g_cdc : if CDC generate
```

`+` came, `-` went (`Enter` goes to the block it was in), `~` is different,
`=` has another name, `^` is in another place.

* Spacing, capitals and the order of declarations and of concurrent
  statements are no change. Comments are counted, not listed.
* A signal, port or constant with another name is one change, not one in
  each row that has it: when the old name is nowhere any more and most of
  its rows are the same but for the name.
* Of a long expression, only the part that differs is shown.
* What went from one place and came in another is one line, also into a new
  `generate` or out of one that is gone.

The git view has the same in front of the diff: of a changed file in the
status tab, and of each commit in the log. A submodule has its own (`␣Gm`,
`Enter`). From the shell, `blox --changes`,
`blox --changes v1.0..main`.

## Submodules

**Submodules** (`␣Gm`). The project's own first (paths from the project),
then the rest of the repository. For each: the branch it is on or
`detached`, its version (the tag on its commit, else `git describe`), and
what needs a look:

- `≠ recorded`: the commit checked out is not the one the parent records
- `not initialised`, `conflict`
- `~3 changed`: files changed inside it
- `↑1 ↓2`: against its branch's upstream

The right side has the details: URL, the branch `.gitmodules` sets, the
commit checked out and the one recorded, the branches holding a detached
commit, the last commits. Keys: `Enter` opens it as a git view of its own
(every tab, nested as deep as needed; `q` back), `u` back to the recorded
commit (`git submodule update --init`), `U` all of them (recursive), `c`
checks out a branch or a tag (a picker), `l` pulls its branch (detached:
the branch `.gitmodules` sets first), `f` fetches it, `a` records its
commit in the parent (staged; then `c` in the status tab).
