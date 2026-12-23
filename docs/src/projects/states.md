# State machines

blox finds the state machines of a file by itself: a signal or variable of an
enumeration that a clocked process looks at and assigns, `state_s <= next_s`
in two processes included.

* `␣gm` (`:states`) lists the transitions of the one here, and when each is
  taken; `Enter` goes to the assignment ([Analysis](analysis.md)).
* `␣gM` (`:states drawing`) draws it.

```text
     any state
         │ rst_i = '1'  0×
         ▼
  ╭─────────────╮
  │   IDLE      │◀──────────────╮
  │   2× · 23 % │               │
  ╰──────┬──────╯               │
         │ en_i = '1'  2×       │
         ▼                      │
  ╭─────────────╮               │
  │   RUN       │               │
  │   2× · 73 % │               │
  ╰──────┬──────╯               │
         │ cnt_s = LAST  1×     │
         ▼                      │
  ╭─────────────╮               │
  │   DONE      ├─ always  1× ──╯
  │   1× · 4 %  │
  ╰─────────────╯
```

An arrow to the next state goes straight down, the others through a lane on
the right, one lane for each state they lead to. Lines that only cross are
`┼`; those that meet lead to the same state. The colours are those of the
state an arrow leads to; the arrows of the selected state are bright, and
the line at the bottom says what is selected in full.

| Key | |
|---|---|
| `j` `k`, `g` `G` | the states |
| `Tab` `S-Tab` | the transitions out of the state, then those into it |
| `Enter`, `o` | the code: the assignment of the transition, the `when` of the state |
| `m` | the next machine of the file |
| `H` `J` `K` `L`, `^d` `^u` | move the drawing |
| `q` | close |

## With a waveform

After a simulation or with a file open ([Waveforms](waveform.md)) that has
the machine's signal, the drawing shows the run: how often it was in each
state and for how much of the time, how often each transition was taken
(those that never were are grey), and in green the state it is in at the
cursor and the way it came there. With several instances of the module it is
the one the values next to the code are of (`␣vi`).

| Key | |
|---|---|
| `l` `h` | the next / previous change of state; the waveform's cursor goes along |
| `W` | why it went there ([Why is it this?](waveform.md#why-is-it-this)) |
