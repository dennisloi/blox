# Instances, port maps and long values

* **Of an entity or of a component:** `u : entity work.uart`,
  `u : component PLL` and `u : PLL` (Enter; when `PLL` is a component) all
  get their maps filled in and the help below. A component's ports are those
  of its declaration in the file, else of the entity with that name.
* **Long lists** (a ROM's contents in a generic map, a big aggregate): a
  value `( a, b, c, … )` longer than the window shows on its row as
  `( 128 elements ↓ )`, with the elements under it in a grid (aligned
  columns, as many as fit; at most 24 lines). So does one written on more
  than 24 lines. **`␣ce`** (`:expand`) on the
  row opens them in a split, one element per line, to edit with every key
  (change, delete, add, reorder, search); `:w` puts them back into the
  field as one value, `Esc` (or `:wq`) too and goes back to the code (`u`
  there undoes it). The VHDL keeps the value on one line, or as many
  elements on a line as there were. While the cursor is in
  the field itself, the part around the cursor shows.
* **Port comments:** on an instance's port / generic map line, the
  selected one shows at its end what the entity says about that port: the
  `--` comment of its declaration (or the comment lines just above it) and
  its type, `ⓘ 125 MHz system clock · in std_logic`. The suggestions
  below show it too.
* **Enter on a map line** is done with it: out of insert mode, no new line
  (`o` adds one).
* **Port maps:** a new line in an instance's port map (or generic map)
  offers at once the ports (generics) of the instantiated entity that the
  map does not use yet, with their direction and type; typing narrows,
  Enter takes one. In the value of an **input**, values for when it
  doesn't matter, sized to the port (its range with this instance's
  generics): `(others => '0')`, `(others => '1')`, zeros as a literal
  (`x"000"`, or `"00000"` when the width is not a multiple of 4) and two
  patterns (`x"AAA"` / `x"555"`, `"10101"` / `"01010"`); `'0'` / `'1'`
  for a `std_logic`, `0` for an integer, `false` / `true` for a boolean.
  When the width is a multiple of 4, hex words that stand out in a
  waveform and fill it exactly (repeated if shorter): `x"DEADBEEF"`,
  `x"CAFEBABE"`, `x"8BADF00D"`, `x"C0FFEE"`, `x"BEEF"`, `x"ACE"`…
  The suggested ports show their default value (`in std_logic := '1'`).
  The signal of an output (or inout) suggests `open`.
* **New signals from a port map:** typing a name nothing declares as the
  signal of a map line offers `＋ new signal : <type>`: the port's type,
  with the instance's generics put in and constant bounds worked out
  (`std_logic_vector(WIDTH - 1 downto 0)` with `WIDTH => 12` gives
  `std_logic_vector(11 downto 0)`). Enter declares it after the
  architecture's last signal, and you are back on the map line in normal
  mode. In a generic map the same offers `＋ new constant : <type> :=
  <the generic's default>`, declared after the last constant (before the
  signals). On an input, a name in capitals (`IDLE_WORD`) is a constant
  too, with a starting value of its type (`(others => '0')`, `'0'`, `0`).
* **Groups:** a comment line in a port / generic map is the title of the
  lines under it, up to the next comment or blank line:
  `▾ spi interface ────`. The same for ports, generics, signals,
  constants and signal / variable assignments, when two of them or more
  follow the comment (a comment about one line stays a comment). `␣cg` makes one above the row under
  the cursor (or the rows selected with `V`) and puts the cursor on the
  name. The `=>` of a map, the `<=` / `:=` of assignments (and the `:` of
  port / signal declarations) line up per group: lines split by a comment or a blank line are aligned on
  their own, in the file and on screen.

* **Constant values:** with the cursor on the name of a constant (or a
  generic) of the file, the row shows `ⓘ NAME : type := value` and its
  comment.

## A module out of statements, and back

`␣cx` (`:extract <name>`) makes a module of the selected statements of an
architecture (`V`), or of the one the cursor is in: processes, assignments,
instances, generates.

* What they read becomes an input, what they drive and something else reads
  an output, with `_i` and `_o` where the entity here has its ports so. A
  constant that is used here too becomes a generic, as does the index of the
  generate they are in.
* What only they use goes along: signals, constants, types, functions, their
  attributes. A type or function that is used here too is there twice.
* The instance is put in their place, all of it connected; the new file,
  `<name>.vhd`, is next to this one with the same `library` and `use` lines,
  in a buffer of its own (`gi` on the instance goes there).

It says so, and does nothing, when it cannot be done: a signal driven on
both sides, or a port that would be of a type declared in the architecture
(select what uses it too, or put the type in a package).

`␣ci` (`:inline`) is the other way: the declarations and statements of the
module in the place of the instance the cursor is in.

* A port becomes what it is connected to. Part of a signal, `bus_s(7 downto
  4)`, gets another name (an `alias`: it goes both ways, and takes no time),
  an expression a signal of its own. A generic becomes a constant.
* A name that is in use here already gets that of the instance in front:
  `cnt_s` of `u_lane` is `lane_cnt_s`.
* The module's file stays as it is; the message says how many instances of
  it are left.

`u` undoes either in one step (the new file of `:extract` stays).
