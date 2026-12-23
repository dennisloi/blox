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
