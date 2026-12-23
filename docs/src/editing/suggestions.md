# Suggestions, snippets and code actions

## Suggestions while typing

* **Types**: in type fields (see below).
* **Names**: in expressions and name fields, the ports, signals, variables,
  parameters, constants, generics and functions that can be used on that
  row (a variable in its own process, a parameter in its own function), the
  constants and functions of the project's packages the file uses (`use
  work.util.all;`; of any other after `util.`), plus common numeric_std
  functions. Entity fields suggest entities.
* **Record elements**: after `packet_s.` or `chan_s(3).cfg.`, for the records
  of the file and of the project's packages.
* **The literals of an enumeration**: as the value of a signal of that type
  (`state_s <= `), after `state_s = ` and `/=`, and in the `when` of a `case`
  on one: first those without a `when` yet.
* **Arguments**: while one of a function or a procedure is typed, the end of
  the row says which one it is, `ⓘ size : natural · to_unsigned(arg, size) →
  unsigned`: for those of the file, of the project's packages and the usual
  ones of ieee.
* **`(others => '0')`**: in a value whose target is a vector (slv,
  unsigned, signed), typing `oth` or `(oth` offers `(others => '0')`,
  `'1'` and `'Z'`.

The popup stays closed when the only candidate is exactly what you've
typed, so Tab / Enter / Down keep their usual meaning. Move in the list with
`Ctrl-j` / `Ctrl-k` (or `Ctrl-n` / `Ctrl-p`, or the arrows). Pickers take
the same keys.

## Snippets

While you type the first word of a row, a popup lists the keywords and
snippets allowed at that spot. It matches on the word or on its description,
so `proc` offers `process`, `comb` and `seq`. Tab, Enter or Ctrl-y accepts
and expands at once. Esc closes it.

| snippet | where | expands to |
|---------|-------|------------|
| `module` (or `␣m`, `:module name`) | top level | `library ieee` + `use` clauses, an entity with an empty port list, `architecture rtl` |
| `seq` (or `␣ps`) | architecture body | sequential process block (see above) |
| `comb` (or `␣pc`) | architecture body | `process (all)` (VHDL-2008) |

In **type fields**, a popup suggests `std_logic`, `std_logic_vector(… downto 0)`,
`unsigned(…)`, `integer`, … and the types declared in the file and in the
project's packages it uses. Tab or
Enter accepts, and the cursor lands where `…` was, ready for the range. If
the suggestion is exactly what you already typed, Enter starts a new row as
usual.

An architecture with an empty `of` field takes the name of the entity above
it. It shows as `‹blink›`, so renaming the entity keeps the two in sync.
Untouched auto-created rows (the empty port of a new module) are left out of
the output, so the module compiles cleanly before you add any ports.

Press `?` in the editor for the full key list.

## Type conversions (`␣ca`)

When a row has a diagnostic, the message line says `␣ca: N fixes`. The
code actions use the declared types of the names involved:

| situation | fix |
|---|---|
| `value <= value + 1;` with `value : std_logic_vector` | `std_logic_vector(unsigned(value) + 1)` (or `signed`) |
| same, structurally | **keep the counter unsigned**: `signal value_u : unsigned(10 downto 0)`, every use in the architecture renamed, plus a single `value <= std_logic_vector(value_u);` |
| an slv *signal* used as a counter | change its declaration to `unsigned(…)` |
| assigning integer ↔ unsigned ↔ slv | `to_unsigned(x, t'length)`, `to_integer(…)`, `std_logic_vector(…)`… |
| `if cnt = 10` with an slv `cnt` | `unsigned(cnt) = 10` |
| `a and b or c` (no synthesis tool takes it) | `(a and b) or c` |
| a `case` on an enumeration without a `when` for each literal | **add the missing choices**, before `when others` if there is one |
| a signal a process without a clock does not always give a value (a latch) | `next_s <= IDLE;` at the start of the process |
| a process with a reset that leaves out signals it clocks (on the process, the `if` of the reset, or in the reset) | **reset a, b, c too**, or one of them: with the value each is declared with, else a plain one of its type; not for memories |
| `if (clk_i) then` (a level, so latches) | `rising_edge(clk_i)` |
| an `if` with `elsif`s that all compare the same thing (`state_s = IDLE`, `cmd_s = CMD_RD or cmd_s = CMD_WR`) | the `case` that says it, with `when others` for the `else` |
| a `case` | the same as `if` / `elsif` / `else` |
| a condition (`a = '1'`) | the other way round: `a /= '1'` |
| `if a = b then` (vsg if_002) | `if (a = b) then` |
| port map: a signal of another type into an input (`d_i => cnt_u`) | `std_logic_vector(cnt_u)`, `to_unsigned(k, 4)`… (the width from the port, with this instance's generics) |
| port map: nothing connected (`q_o => ,`) | `open` (an output) or a value (`'0'`, `(others => '0')`, an input); **connect a new signal** named after the port (`q_o` → `q_s`) with its type, declared with the signals |
| port map: an expression on an output (`v_o => a and b`) | `open`, or a new signal |

The structural fix is usually the right one. Do arithmetic on
`unsigned`/`signed` signals and convert once, at the port.
