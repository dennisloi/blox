# Search, replace and renaming

## Search

`/` searches incrementally through field values and keywords. `n`/`N`
repeat it, matches are highlighted, and `Esc` clears the highlight.

**Search and replace**, as in vim: `:s/old/new/` on the row under the
cursor, `:%s/old/new/` on the whole buffer; `g` replaces every match (else
the first of each row), `i` ignores case. The pattern is a regular
expression, `\<` `\>` are word edges; in the replacement `&` is the match and
`\1` a group. Any delimiter works (`:%s#a/b#c#g`). It works field by field
(a match does not span two fields), comments included. One `u` takes it
all back. `␣sr` opens `:%s/\<the word under the cursor\>/` for the rest
to be typed.

`:S/old/new/[gi]` (`␣sR`) does it over the project's text files: first a
preview, every line that changes with what it becomes; Enter on the first
item applies it all (Enter on a line goes there). Files open in a buffer
are changed there (unsaved, `u` undoes), the others are written.

**Searching the project** (`␣/`, `:grep <text>`): every line of the
project's text files with the text, in a picker (type to narrow, Enter
goes there). Lower case finds any case, a capital letter makes it exact.
`build/`, `.git`, `vunit_out` and binaries are not searched; at most 2000 matches.

## Renaming

**Renaming an entity** renames it everywhere in the file: `end entity
<name>;` shows the name, and every `architecture … of <old name>` takes
the new one (only those of that entity; retyping the name from nothing
works too).

* **Renaming:** edit the name of a signal, port, constant, variable or
  generic, and when you leave the field (Esc, or moving off it; an edit out
  of insert mode, `r` `x` `~` `D`, right away) every use
  in the file follows: in expressions, indexes (`cnt(3)`), port maps (the
  signal side; the formal is the other entity's), other declarations.
  Comments, strings, record fields (`r.cnt`) and attributes are left as
  they are. A name something else already has is refused. `u` takes the
  renaming back.
