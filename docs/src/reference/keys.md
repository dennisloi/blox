# Keys and commands

<!-- written by `blox --doc-keys > docs/src/reference/keys.md`: do not edit by hand -->

Everything here is also in blox: `␣?` (`:keys`) lists it, searchable, and Enter runs what is picked; `␣h` is the help screen.

## Leader keys (`Space`)

| keys | does |
|---|---|
| `␣␣` | find a file in the project |
| `␣/` | search text in the project's files |
| `␣_` | comment at the end of the row |
| `␣e` | explorer |
| `␣L` | the log: move in it (j k n N V y, q back) |
| `␣o` | show / hide the compiled output |
| `␣!` | report a problem / a suggestion (with this screen) |
| `␣R` | reload blox (the binary just built; files saved, place kept) |
| `␣,` | switch buffer |
| `␣\|` | split right |
| `␣-` | split below |
| `␣m` | new module |
| `␣W` | write |
| `␣q` | quit |
| `␣?` | find a key or command… |
| `␣h` | help screen |
| `␣H` | the documentation (F1: the page of what is on screen) |

### `␣b` buffer

| keys | does |
|---|---|
| `␣bb` | other buffer |
| `␣bd` | delete buffer |
| `␣bo` | delete other buffers |
| `␣bn` | next buffer |
| `␣bp` | previous buffer |
| `␣bl` | list buffers |

### `␣y` yank

| keys | does |
|---|---|
| `␣ya` | yank the whole buffer to the clipboard |

### `␣w` windows

| keys | does |
|---|---|
| `␣wd` | delete window (the log, when it is selected) |
| `␣wv` | split right |
| `␣ws` | split below |
| `␣ww` | other window |
| `␣wo` | only this window |
| `␣wt` | light ↔ dark theme (light: experimental) |

### `␣p` process

| keys | does |
|---|---|
| `␣ps` | sequential (clocked) |
| `␣pc` | combinational (all) |
| `␣pp` | plain process |

### `␣a` add

| keys | does |
|---|---|
| `␣aR` | sequential (clocked, registers) process |
| `␣aC` | combinational process (all) |
| `␣aP` | plain process |
| `␣as` | signal |
| `␣aa` | alias |
| `␣ac` | constant |
| `␣at` | enum type |
| `␣aT` | record type |
| `␣aA` | array type |
| `␣af` | function (in a package: its declaration) |
| `␣aF` | procedure (in a package: its declaration) |
| `␣ak` | component declaration |
| `␣ap` | port |
| `␣ag` | generic |
| `␣ai` | entity instance |
| `␣ao` | operator on the operand here: & + - and or = … |
| `␣ar` | refresh the instance's ports from its entity (actuals stay) |
| `␣ae` | instantiate a project entity… |
| `␣aS` | section banner (takes the blocks below) |
| `␣a-` | comment |
| `␣ad` | describe the process / instance / function: a comment on top of it |

### `␣g` goto

| keys | does |
|---|---|
| `␣ge` | entity |
| `␣gg` | generics |
| `␣gp` | ports |
| `␣ga` | architecture |
| `␣gs` | the declaration of the signal here (else: the signals) |
| `␣gi` | the entity of the instance here (a map line: its port) |
| `␣gI` | the same, in a new window on the right |
| `␣gb` | statements (begin) |
| `␣gc` | clocks: what they run, and the signals between them |
| `␣gm` | state machine: its transitions and their conditions |
| `␣gM` | the state machine as a drawing (with the waveform: where it is) |
| `␣gt` | timing: what each clock reaches, and the worst paths (of the last build) |
| `␣gu` | usage: LUTs, registers and memories of each instance (of the last build) |
| `␣gh` | the builds so far: what each changed |
| `␣gn` | next process |
| `␣gS` | section… |

### `␣s` search

| keys | does |
|---|---|
| `␣st` | TODO / FIXME / NOTE… |
| `␣ss` | sections |
| `␣sd` | diagnostics |
| `␣sr` | replace in the buffer (:%s/the word here/…/g) |
| `␣sR` | replace in the project's files (:S/…/…/g, a preview first) |

### `␣c` code

| keys | does |
|---|---|
| `␣cc` | comment the row out / back in (V: the selection) |
| `␣ca` | code actions: type conversions, operands swapped, conditions negated |
| `␣cx` | extract: the statements selected (V) or here as a module of their own |
| `␣ci` | inline: the module of the instance here in its place |
| `␣ce` | edit a long list value one element per line |
| `␣cg` | group map lines, declarations or assignments under a title comment (V: the selection) |
| `␣cl` | LPF: LOCATE rows for unplaced ports |
| `␣cv` | toggle vsg lint |
| `␣cf` | toggle vsg --fix on write |
| `␣cB` | block mode ↔ plain text (vim on the lines, written as they are) |

### `␣P` project

| keys | does |
|---|---|
| `␣Pp` | project files |
| `␣Ph` | instance hierarchy |
| `␣Pd` | block diagram from the top (experimental) |
| `␣Pm` | block diagram of this module (experimental) |
| `␣Pb` | back to the diagram (after o) |
| `␣Px` | problems |
| `␣Pr` | reload project |
| `␣Pl` | vhdl_ls.toml: choose the modules… |

### `␣B` build

| keys | does |
|---|---|
| `␣Bb` | build |
| `␣BP` | build, then program if it succeeded |
| `␣Bt` | tests |
| `␣BT` | testbench of this entity: made, or opened if there is one |
| `␣BS` | simulate the entity here: its testbench is run, the waveform opened |
| `␣Bp` | program the board (SRAM) |
| `␣Bf` | program the SPI flash |
| `␣Bd` | detect the JTAG chain |
| `␣Ba` | board addon: its actions (the serial interface in use) |
| `␣Bi` | board interfaces: JTAG, serial (.blox/board.toml) |
| `␣Bc` | clean |
| `␣Bw` | the waveform closed last, or a .vcd, .ghw, .fst |
| `␣Bk` | stop the running task |
| `␣Bv` | show / hide the log |
| `␣By` | copy the log |
| `␣BB` | tasks… |

### `␣v` values (of the waveform, next to the code)

| keys | does |
|---|---|
| `␣vv` | show / hide them |
| `␣vn` | the next change of the signal here (]v; ]c: of anything here) |
| `␣vp` | the previous one ([v; [c: of anything here) |
| `␣vw` | why is it this? the assignment that gave the signal here its value, and what that comes from |
| `␣vt` | show / hide the slow paths of the last build on the rows |
| `␣vi` | which instance, which turn of a generate |
| `␣vs` | the signal here in the waveform |

### `␣G` git

| keys | does |
|---|---|
| `␣Gg` | git: status, stage, commit… |
| `␣Gc` | changes since the last commit, in blocks: a port added, a state removed… |
| `␣Gm` | git: the submodules (branch, version, update) |
| `␣Gl` | git: log |
| `␣Gb` | git: branches |
| `␣Gf` | git fetch |
| `␣Gp` | git pull (fast-forward only) |
| `␣GP` | git push |

### `␣x` problems

| keys | does |
|---|---|
| `␣xx` | project problems |
| `␣xd` | diagnostics of this file |

### `␣z` fold

| keys | does |
|---|---|
| `␣zc` | fold all blocks |
| `␣zo` | unfold all |

## Other keys

### IDE: project, build, board

| keys | does |
|---|---|
| `␣Pp ␣Ph ␣Px` | project files · instance hierarchy · problems |
| `␣Pl` | vhdl_ls.toml: which modules (what the top needs) |
| `gd gr gi gh` | declaration · references · implementation · hover (gK: the diagnostic first) |
| `* #` | next / previous of the word here |
| `␣ae` | instantiate a project entity (maps filled) |
| `␣Bb ␣Bt` | build · tests: the project's commands (.blox/project.toml) |
| `␣␣` | find a file in the project (fuzzy: utx → uart_tx) |
| `␣?` | find any key or command (searchable, Enter runs) |
| `F1  ␣H` | the docs: the page of what is on screen · the book (:doc [topic]) |
| `␣o  ^ ← → ↑ ↓` | show / hide the output · resize the panes |
| `␣Bv ␣By ␣Bk` | log pane · copy it · STOP the task (x in the log) |
| `^j  ␣L` | into the log: j k n N V y, Tab messages, q back |
| `␣BP` | build, then program if it worked |
| `␣Bp ␣Bf ␣Bd` | program SRAM · SPI flash · detect (the JTAG interface in use) |
| `␣Ba  :board` | board addon actions (the serial interface in use) |
| `␣Bi  :board setup` | JTAG and serial interfaces (.blox/board.toml) |
| `␣cB  :blocks` | test: blocks as cards by kind, the cursor skips their fixed rows |
| `␣/  :grep x` | search text in the project's files (a capital: exact case) |
| `␣ce  :expand` | a long list value, one element per line in a split (:w puts it back) |
| `␣Gg  :git` | git: status, stage (s), commit (c), log, branches |
| `␣Gm` | git submodules: branch, version, recorded commit, update |
| `␣Gf ␣Gp ␣GP` | git fetch · pull (fast-forward) · push (tasks) |
| `␣cl` | LPF: LOCATE rows for the ports without a pin |
| `␣Bw  :wave f` | a waveform (.vcd): the last one · this file |
| `:autosave` | toggle saving every change by itself (on) |

### every view, every list, every line typed

| keys | does |
|---|---|
| `?` | in a view, the explorer, the log: its keys (here: this help) |
| `j k  ^j ^k  g G` | down / up (^j ^k in the pickers too) · first / last |
| `^d ^u  ^f ^b` | half a page · a page (also PageDown PageUp) |
| `q  :q` | close the view on top (Esc: back one step first) |
| `:  ␣` | commands and leader keys work over a view too |
| `^a ^e  ^← ^→` | in a line typed (: / filters, names, messages): start / end · by word |
| `^w ^u  ^v` | in it: delete the word before / all before · paste |

### move (block layer)

| keys | does |
|---|---|
| `Enter` | into the field: vim text layer (Esc: back) |
| `␣cB  :blocks` | block mode ↔ plain text: vim on the lines, written as they are |
| `j k` | rows (counts work: 5j) |
| `h l  w b` | fields (w/b wrap to next row) |
| `0 $` | first / last field |
| `gg G  12G` | top / bottom · row 12 |
| `^d ^u  ^f ^b` | half a page · a page (also PageDown PageUp) |
| `^e ^y` | the text a line down / up (the cursor stays) |
| `]d [d` | next / previous diagnostic |

### edit

| keys | does |
|---|---|
| `── text layer` | (after Enter) |
| `h l  w b e` | move by char / word (crossing fields); Tab: next field |
| `0 ^ $  f t ; ,` | row start / end, find char |
| `i a I A` | insert before / after char, row start / end |
| `x X r ~ s` | delete char, replace, toggle case, substitute |
| `d c y + motion` | dw cw de db d$ dt) ciw da( ci" dif (whole field) |
| `) (  cio dao` | next / previous operand (a & b) · change it · delete it with its operator |
| `D C` | delete / change to end of field |
| `── block layer` |  |
| `c s  r` | change the whole field · replace a one-char field |
| `␣gi ␣gs` | the instance's entity (its port) · the signal's declaration |
| `␣cg` | a group title above map lines, declarations, assignments (V: the selection) |
| `:s/a/b/g  :%s` | replace on the row / in the buffer (␣sr: the word here) |
| `:S/a/b/g` | replace in the project's files, preview first (␣sR) |
| `v` | select chars in a field: y d c ~ U u · io: the operand, again: the operation around it |
| `␣_  gcA` | comment at the end of the row |
| `gco gcO` | comment row below / above |
| `gcc  ␣cc  V…gc` | comment a block out / back in (␣cc on the selection too) |
| `S` | change whole row |
| `o O` | new row below / above (or inside a block) |
| `dd y p P` | rows: delete / yank at once / paste (3y, 5p) · clipboard |
| `Y 2Y` | yank the block around the cursor / the one around that |
| `V` | visual line selection: y d, or I A s on the field of all rows |
| `^v` | visual block: a column over rows; I A insert there, c d |
| `mouse drag` | select rows / output lines, copied on release |
| `J K  Alt-j Alt-k` | move block down / up (V then J/K: the selected blocks) |
| `& + - =` | in a value or a condition: one more operand, with that operator (␣ao: all of them) |
| `^a ^x` | the next / previous choice (in/out/…), operator of its kind (+ -, and or…), number |
| `u ^r` | undo / redo |
| `za zM zR` | fold block / all / none |
| `K` | describe field / show diagnostic |

### insert

| keys | does |
|---|---|
| `keyword␣` | on an empty row: becomes a block (if, signal…) |
| `arch Tab` | keyword suggestions while typing; Tab/Enter accepts |
| `module` | snippet: library/use + entity + architecture rtl |
| `seq  comb` | snippet: clocked (rising_edge/rstn) / combinational process |
| `Tab S-Tab` | next / previous field |
| `Enter` | new row (inside block) · on empty last row: leave block |
| `; : ) ,` | finish a field the way you would type VHDL |
| `a <= / :=` | on a raw row: becomes an assignment |
| `end …;` | close the enclosing block |
| `-- / ---` | comment / section banner |
| `x;  --` | after ; (or at a row end): comment on the same row |
| `name Tab` | on an empty row: assignment, &lt;= or := as fits |
| `^Space ^n` | completion from vhdl_lang |
| `Bksp` | on an empty block: back to the keyword |

### buffers · windows · explorer

| keys | does |
|---|---|
| `H L  [b ]b` | previous / next buffer |
| `␣,  :ls` | buffer list · ␣bb other · ␣bd delete · ␣bo others |
| `␣\|  ␣-` | split right / below (:vs :sp) |
| `^h ^j ^k ^l` | go to the window (or explorer) in that direction |
| `^w v s q w o` | window commands · ␣wd close · :q closes a window |
| `␣e` | explorer: j k, l / Enter open, h collapse, q close |
| `explorer` | a add (dir/ for a folder) · A folder · r rename · m move · c copy · d delete · y copy its path · Y its path in the project |
| `u ^r  ^z` | undo / redo (one step per command), ^z from any mode |

### leader (space)

| keys | does |
|---|---|
| `␣m` | new module (entity + ports + architecture rtl) |
| `␣ps ␣pc ␣pp` | sequential / combinational / plain process |
| `␣as ␣ap ␣ag` | add signal / port / generic (also ␣ac ␣at ␣ai) |
| `␣gp ␣gg ␣gs` | goto ports / generics / signals |
| `␣ge ␣ga ␣gb` | goto entity / architecture / statements |
| `␣gn` | next process |
| `/ n N` | search, next / previous match (Esc clears) |
| `␣st ]t [t` | TODO list / next / previous tagged comment |
| `␣ss ]] [[` | section list / next / previous section |
| `␣aS ␣a-` | add section banner / comment |
| `␣ar` | refresh the instance's ports from its entity (actuals stay) |
| `␣ad` | describe the process / instance: a comment on top of it |
| `␣ya` | yank the whole buffer to the clipboard |
| `␣ca` | code actions: numeric_std conversions |
| `␣sd` | diagnostics list |
| `␣cv ␣cf` | vsg lint on/off · vsg --fix on :w |

### commands

| keys | does |
|---|---|
| `:w [name]` | write the file (a name: that is its file from now on) |
| `:w!` | write over a version changed on disk, or over another file (:w! name) |
| `:e file.vhd  :e!` | open a file · this one again, as it is on disk |
| `:export f` | write only the VHDL |
| `:q :wq :x` | close the view or window (the last one quits) · write first |
| `:wa :qa :wqa` | write all · quit · both |
| `:q! :qa! :bd!` | the same, unsaved changes dropped |
| `:module name` | insert a module backbone |
| `:new :demo` | empty document / demo, each in a buffer of its own |

## Commands

| command | does |
|---|---|
| `:w [name] / wa / q / qa` | write · write all · close the view or window · quit |
| `:wq / x / wqa` | write and close · write all and quit |
| `:w! [name] / q! / qa! / bd!` | over a version changed on disk or another file · without saving |
| `:e <file> / e!` | open a file (VHDL, LPF, LDC, text) · this one again, as it is on disk |
| `:project [reload\|init]` | project files · re-read · write a .blox/project.toml |
| `:sources` | vhdl_ls.toml: choose the modules |
| `:problems` | project problems, diagnostics of every file, build messages |
| `:hier` | instance hierarchy |
| `:clocks` | the clocks here, what each runs, and the signals that go from one to another |
| `:states [drawing]` | the state machine of the process here (or all of the file's): its transitions, and when · as a drawing |
| `:inst [entity]` | instantiate a project entity |
| `:build [program]` | the project's build command · then program |
| `:changes [rev]` | what changed in the design since a commit (the last one), in blocks: a port added, a state removed, a signal renamed |
| `:timing [marks]` | the last build's timing: what each clock reaches, the paths that are too long, and what nothing checks · show / hide the slow paths on the rows |
| `:usage` | the last build's area: LUTs, registers and memories of each instance |
| `:builds` | the builds so far, and what each changed; Enter: compare the last one with it |
| `:test` | the project's test command |
| `:testbench` | a testbench of the entity here, in sim/ (made, or opened if there is one) |
| `:values [on\|off\|next\|previous\|show\|instance]` | the values of the waveform next to the code · the signal's next / previous change · it in the waveform · which instance |
| `:extract [name]` | the statements selected (or here) as a module of their own, with its ports, and an instance of it |
| `:inline` | the module of the instance here in its place |
| `:why` | the assignment that gave the signal here its value at the waveform's cursor, and what that comes from |
| `:simulate [testbench] [time]` | GHDL or NVC runs the testbench of the entity here (until `10 us` at the latest), then its waveform |
| `:program [flash\|detect]` | openFPGALoader through the JTAG interface in use |
| `:board [setup\|action]` | board setup (.blox/board.toml) · the serial interface's addon |
| `:tasks / task <name>` | everything that can run · a command of the project (.blox/project.toml, [tasks]) |
| `:clean` | the project's clean command |
| `:wave [<file>\|save [path]\|freq <MHz>]` | a waveform: the last one · this file · save it · its sample clock |
| `:log [focus\|copy\|N]` | the task log |
| `:theme [light\|dark]` | the colours: dark, or light (experimental); alone: the other one, kept in ~/.config/blox/theme |
| `:stop` | stop the running task |
| `:lsp` | restart the analysis (vhdl_ls.toml, project) |
| `:reload` | ␣R: exec the binary again (after cargo build), files saved, place kept |
| `:report` | ␣!: a problem / a suggestion, saved with this screen |
| `:reports` | the reports written so far |
| `:recover [drop]` | unsaved work of a blox that ended by itself: into a buffer · away |
| `:debuglog [level\|topic=level,…\|?]` | blox's own log (debugging blox); with a level: what it writes from now on |
| `:output` | show / hide the compiled output |
| `:autosave [on\|off]` | save every change by itself; alone: the other one |
| `:locate` | LPF: LOCATE rows for unplaced ports |
| `:vsg [fix] [on\|off]` | VHDL style guide lint / fix on write |
| `:export <file>` | write the compiled VHDL elsewhere |
| `:keys` | this list |
| `:blocks [on\|off] / text` | ␣cB: block mode ↔ plain text (vim on the lines, written as they are) |
| `:doc [topic]` | the documentation: a page by its name, or the pages with the word (F1: the page of the view) |
