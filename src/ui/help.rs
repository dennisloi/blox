//! The key tables of the help screen (`?`) and of the docs' key page.

/// A key and what it does.
pub(crate) type Key = (&'static str, &'static str);

/// The tables by title: blox's own, an addon's keys in them (in place of the
/// same ones) and its own tables after them.
pub(crate) fn help() -> Vec<(&'static str, Vec<Key>)> {
    let mut out: Vec<(&'static str, Vec<Key>)> = HELP.iter().map(|(t, k)| (*t, k.to_vec())).collect();
    for (title, keys) in crate::addon::HELP.iter().chain(crate::addons::all().flat_map(|a| a.help())) {
        match out.iter_mut().find(|(t, _)| t == title) {
            Some((_, all)) => {
                for k in *keys {
                    match all.iter_mut().find(|a| a.0 == k.0) {
                        Some(a) => *a = *k,
                        None => all.push(*k),
                    }
                }
            }
            None => out.push((title, keys.to_vec())),
        }
    }
    out
}

const HELP: &[(&str, &[Key])] = &[
    (
        "IDE: project, build, board",
        &[
            ("␣Pp ␣Ph ␣Px", "project files · instance hierarchy · problems"),
            ("␣Pl", "vhdl_ls.toml: which modules (what the top needs)"),
            ("gd gr gi gh", "declaration · references · implementation · hover (gK: the diagnostic first)"),
            ("* #", "next / previous of the word here"),
            ("␣ae", "instantiate a project entity (maps filled)"),
            ("␣Bb ␣Bt", "build · tests: the project's commands (.blox/project.toml)"),
            ("␣␣", "find a file in the project (fuzzy: utx → uart_tx)"),
            ("␣?", "find any key or command (searchable, Enter runs)"),
            ("F1  ␣H", "the docs: the page of what is on screen · the book (:doc [topic])"),
            ("␣o  ^ ← → ↑ ↓", "show / hide the output · resize the panes"),
            ("␣Bv ␣By ␣Bk", "log pane · copy it · STOP the task (x in the log)"),
            ("^j  ␣L", "into the log: j k n N V y, Tab messages, q back"),
            ("␣BP", "build, then program if it worked"),
            ("␣Bp ␣Bf ␣Bd", "program SRAM · SPI flash · detect (the JTAG interface in use)"),
            ("␣Ba  :board", "board addon actions (the serial interface in use)"),
            ("␣Bi  :board setup", "JTAG and serial interfaces (.blox/board.toml)"),
            ("␣cB  :blocks", "test: blocks as cards by kind, the cursor skips their fixed rows"),
            ("␣/  :grep x", "search text in the project's files (a capital: exact case)"),
            ("␣ce  :expand", "a long list value, one element per line in a split (:w puts it back)"),
            ("␣Gg  :git", "git: status, stage (s), commit (c), log, branches"),
            ("␣Gm", "git submodules: branch, version, recorded commit, update"),
            ("␣Gf ␣Gp ␣GP", "git fetch · pull (fast-forward) · push (tasks)"),
            ("␣cl", "LPF: LOCATE rows for the ports without a pin"),
            ("␣Bw  :wave f", "a waveform (.vcd): the last one · this file"),
            (":autosave", "toggle saving every change by itself (on)"),
        ],
    ),
    (
        "every view, every list, every line typed",
        &[
            ("?", "in a view, the explorer, the log: its keys (here: this help)"),
            ("j k  ^j ^k  g G", "down / up (^j ^k in the pickers too) · first / last"),
            ("^d ^u  ^f ^b", "half a page · a page (also PageDown PageUp)"),
            ("q  :q", "close the view on top (Esc: back one step first)"),
            (":  ␣", "commands and leader keys work over a view too"),
            ("^a ^e  ^← ^→", "in a line typed (: / filters, names, messages): start / end · by word"),
            ("^w ^u  ^v", "in it: delete the word before / all before · paste"),
        ],
    ),
    (
        "move (block layer)",
        &[
            ("Enter", "into the field: vim text layer (Esc: back)"),
            ("␣cB  :blocks", "block mode ↔ plain text: vim on the lines, written as they are"),
            ("j k", "rows (counts work: 5j)"),
            ("h l  w b", "fields (w/b wrap to next row)"),
            ("0 $", "first / last field"),
            ("gg G  12G", "top / bottom · row 12"),
            ("^d ^u  ^f ^b", "half a page · a page (also PageDown PageUp)"),
            ("^e ^y", "the text a line down / up (the cursor stays)"),
            ("]d [d", "next / previous diagnostic"),
        ],
    ),
    (
        "edit",
        &[
            ("── text layer", "(after Enter)"),
            ("h l  w b e", "move by char / word (crossing fields); Tab: next field"),
            ("0 ^ $  f t ; ,", "row start / end, find char"),
            ("i a I A", "insert before / after char, row start / end"),
            ("x X r ~ s", "delete char, replace, toggle case, substitute"),
            ("d c y + motion", "dw cw de db d$ dt) ciw da( ci\" dif (whole field)"),
            (") (  cio dao", "next / previous operand (a & b) · change it · delete it with its operator"),
            ("D C", "delete / change to end of field"),
            ("── block layer", ""),
            ("c s  r", "change the whole field · replace a one-char field"),
            ("␣gi ␣gs", "the instance's entity (its port) · the signal's declaration"),
            ("␣cg", "a group title above map lines, declarations, assignments (V: the selection)"),
            (":s/a/b/g  :%s", "replace on the row / in the buffer (␣sr: the word here)"),
            (":S/a/b/g", "replace in the project's files, preview first (␣sR)"),
            ("v", "select chars in a field: y d c ~ U u · io: the operand, again: the operation around it"),
            ("␣_  gcA", "comment at the end of the row"),
            ("gco gcO", "comment row below / above"),
            ("gcc  ␣cc  V…gc", "comment a block out / back in (␣cc on the selection too)"),
            ("S", "change whole row"),
            ("o O", "new row below / above (or inside a block)"),
            ("dd y p P", "rows: delete / yank at once / paste (3y, 5p) · clipboard"),
            ("Y 2Y", "yank the block around the cursor / the one around that"),
            ("V", "visual line selection: y d, or I A s on the field of all rows"),
            ("^v", "visual block: a column over rows; I A insert there, c d"),
            ("mouse drag", "select rows / output lines, copied on release"),
            ("J K  Alt-j Alt-k", "move block down / up (V then J/K: the selected blocks)"),
            ("& + - =", "in a value or a condition: one more operand, with that operator (␣ao: all of them)"),
            ("^a ^x", "the next / previous choice (in/out/…), operator of its kind (+ -, and or…), number"),
            ("u ^r", "undo / redo"),
            ("za zM zR", "fold block / all / none"),
            ("K", "describe field / show diagnostic"),
        ],
    ),
    (
        "insert",
        &[
            ("keyword␣", "on an empty row: becomes a block (if, signal…)"),
            ("arch Tab", "keyword suggestions while typing; Tab/Enter accepts"),
            ("module", "snippet: library/use + entity + architecture rtl"),
            ("seq  comb", "snippet: clocked (rising_edge/rstn) / combinational process"),
            ("Tab S-Tab", "next / previous field"),
            ("Enter", "new row (inside block) · on empty last row: leave block"),
            ("; : ) ,", "finish a field the way you would type VHDL"),
            ("a <= / :=", "on a raw row: becomes an assignment"),
            ("end …;", "close the enclosing block"),
            ("-- / ---", "comment / section banner"),
            ("x;  --", "after ; (or at a row end): comment on the same row"),
            ("name Tab", "on an empty row: assignment, <= or := as fits"),
            ("^Space ^n", "completion from vhdl_lang"),
            ("Bksp", "on an empty block: back to the keyword"),
        ],
    ),
    (
        "buffers · windows · explorer",
        &[
            ("H L  [b ]b", "previous / next buffer"),
            ("␣,  :ls", "buffer list · ␣bb other · ␣bd delete · ␣bo others"),
            ("␣|  ␣-", "split right / below (:vs :sp)"),
            ("^h ^j ^k ^l", "go to the window (or explorer) in that direction"),
            ("^w v s q w o", "window commands · ␣wd close · :q closes a window"),
            ("␣e", "explorer: j k, l / Enter open, h collapse, q close"),
            ("explorer", "a add (dir/ for a folder) · A folder · r rename · m move · c copy · d delete · y copy its path · Y its path in the project"),
            ("u ^r  ^z", "undo / redo (one step per command), ^z from any mode"),
        ],
    ),
    (
        "leader (space)",
        &[
            ("␣m", "new module (entity + ports + architecture rtl)"),
            ("␣ps ␣pc ␣pp", "sequential / combinational / plain process"),
            ("␣as ␣ap ␣ag", "add signal / port / generic (also ␣ac ␣at ␣ai)"),
            ("␣gp ␣gg ␣gs", "goto ports / generics / signals"),
            ("␣ge ␣ga ␣gb", "goto entity / architecture / statements"),
            ("␣gn", "next process"),
            ("/ n N", "search, next / previous match (Esc clears)"),
            ("␣st ]t [t", "TODO list / next / previous tagged comment"),
            ("␣ss ]] [[", "section list / next / previous section"),
            ("␣aS ␣a-", "add section banner / comment"),
            ("␣ar", "refresh the instance's ports from its entity (actuals stay)"),
            ("␣ad", "describe the process / instance: a comment on top of it"),
            ("␣ya", "yank the whole buffer to the clipboard"),
            ("␣ca", "code actions: numeric_std conversions"),
            ("␣sd", "diagnostics list"),
            ("␣cv ␣cf", "vsg lint on/off · vsg --fix on :w"),
        ],
    ),
    (
        "commands",
        &[
            (":w [name]", "write the file (a name: that is its file from now on)"),
            (":w!", "write over a version changed on disk, or over another file (:w! name)"),
            (":e file.vhd  :e!", "open a file · this one again, as it is on disk"),
            (":export f", "write only the VHDL"),
            (":q :wq :x", "close the view or window (the last one quits) · write first"),
            (":wa :qa :wqa", "write all · quit · both"),
            (":q! :qa! :bd!", "the same, unsaved changes dropped"),
            (":module name", "insert a module backbone"),
            (":new :demo", "empty document / demo, each in a buffer of its own"),
        ],
    ),
];
