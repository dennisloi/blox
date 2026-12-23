# Problems, analysis and go to

* **Problems** (`␣Px`, `␣xx`, `:problems`): what is wrong with the project
  itself (a file `.blox/project.toml` names that is not there, a pattern of
  `vhdl_ls.toml` that matches nothing). After that come the vhdl_lang
  diagnostics of **every** project file, open or not, then the messages of
  the last build. Enter jumps there. The explorer counts the errors per file.
* **Analysis**: vhdl_lang gets every project file from disk. An open buffer
  replaces its file, so `entity work.x` resolves across the whole design.
  Testbenches need their framework's libraries: they are analysed when
  opened.
* **Widths**: vhdl_lang does not count bits, the synthesis does so only when it
  runs. blox works out how wide each expression is, with the constants,
  generics, subtypes and records of the project, and marks what does not
  fit: `q_o <= a & b` with too many bits or too few, an instance's port
  given a vector of another length (with that instance's generics), `and`
  of two lengths, `=` of two `std_logic_vector`s of different lengths
  (never equal), a `when "01"` in a `case` on three bits. Generics have
  their defaults, except those of an instance; branches that a constant
  switches off are left out. What cannot be worked out (a function of your
  own, a range with a signal in it) is not mentioned. The end of the row
  under the cursor says how wide it is: `4 + 4 + 8 = 16 bits`, `4 of 16
  bits` with the cursor on an operand, `10 bits` on
  `std_logic_vector(W + 1 downto 0)`; while typing it also says what the
  target has.
* **Choices**: a `case` on an enumeration that has no `when others` and
  misses a literal (*no `when` for RUN, STOP*), or has one twice. `␣ca` adds
  the missing ones.
* **Drivers**: a signal, or a part of it, driven by two things (*s is
  driven by process p_main too*); one that is read and that nothing drives;
  an output nothing drives. Generates of which only one can be there, nets
  made for several drivers (`'Z'`, an `inout`) and what a procedure or an
  unknown entity might drive are left out.
* **Latches**: a process without a clock that leaves a signal as it was in
  one of its branches (*a latch: next_s keeps its value in `when IDLE`*,
  *where the `if` has no `else`*). `␣ca` on the row gives the signal a value
  at the start of the process. A clock as a condition, `if (clk_i) then`, is
  a latch too: `␣ca` makes `rising_edge(clk_i)` of it. Files without ports
  (testbenches) are left out.
* **State machines** ([drawn](states.md) with `␣gM`): `␣gm` (`:states`) lists what leads from which state
  to which, and under which conditions: `IDLE → RUN   go_i = '1' and n_i >
  3`; the machine of the process the cursor is in, else all of the file's.
  Typing narrows (`idle go`), Enter goes to the assignment. One with a next-state signal in a process of its own is one
  machine. A state nothing leads to is said on the declaration too
  (*nothing leads state_s to LOST*), as long as everything that sets the
  state is known.
* **Clocks**: `␣gc` (`:clocks`) lists the clocks of the architecture, what
  each of them runs, and the signals that go from what one clocks to what
  another one does ([below](#from-one-clock-to-another)).
* **Go to** (vhdl_lang, across the whole project; files open as needed):
  **`gd`** the declaration of the name under the cursor (a signal, a port, a
  type, the entity of an instance, a formal in a port map…); **`gr`** every
  reference to it, in a list; **`gi`** the implementation (an entity → its
  architecture); **`gh`** its declaration as text (`gK`: the row's
  diagnostic first when there is one). In a constraint file, `gd`
  goes to the declaration of the port or net.
* **`␣Ph`** (`:hier`): the instance tree from the top. Enter opens an entity.
  Vendor primitives are labelled as such.

* **`:lsp`** restarts the analysis: the project and `vhdl_ls.toml`
  re-read, a fresh vhdl_lang project, every open buffer sent again. It also
  happens by itself when you leave a buffer holding `vhdl_ls.toml` or
  `.blox/project.toml`, and when vhdl_lang crashes on some
  text (once: when it crashes again within a minute it stays off until
  `:lsp`; the editor goes on without it).

## From one clock to another

`␣gc` lists the signals that are read by another clock than their own, and
how:

| | |
|---|---|
| `DIRECT` | used as it is, or in more than one place |
| `BUS` | several bits into registers of their own: they may arrive apart |
| `ONCE` | into one register, and logic uses that: a second lets it settle |
| (none) | into a register first, there or in the entity of an instance; a gray code; or read only when a flag that crossed before it says so |

An instance with one clock connected counts as run by it, one with several is
left out (a FIFO, a module made for it). It is a list to go through, not an
error: blox does not know which clocks belong together, or which signals
hardly ever change. Only a `BUS` is a warning in the code too, unless what
it is taken with is of no known clock.

`␣ca` where such a signal is read, or on its declaration, puts a safe way in:
the signals, the processes, and every read of it by that clock changed to
what comes out. `u` undoes it in one step.

| | for | |
|---|---|---|
| **two registers** | one bit | a level; a change shorter than a period of the other clock may be missed |
| **as pulses** | one bit | each clock it is on is one there, also into a slower clock, as long as they are two of its periods apart |
| **a handshake** | anything else: buses, records, numbers | whole values, always the latest one; those in between are skipped |
| **gray code** | an `unsigned` that only counts by one | one bit changes for each step |

A signal that is logic (`comb_s <= a_s and b_s`) gets a register of its own
clock before it leaves; one whose logic is of both clocks has no safe way:
its inputs have to cross. The registers start from their initial values,
there is no reset; the edges are those the processes there use. A constraint
for the paths in between (a false path, a maximum delay) is left to you.
