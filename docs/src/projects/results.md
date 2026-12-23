# Timing and area

After a build: what each clock reaches, the paths that decide it, and what
each instance takes. blox reads the reports of nextpnr; an addon can read
those of the tools it knows.

| key | command | |
|---|---|---|
| `␣gt` | `:timing` | the clocks, the paths that are too long, what nothing checks |
| `␣gu` | `:usage` | LUTs, registers and memories of each instance |
| `␣gh` | `:builds` | the builds so far, and what each changed |
| `␣vt` | `:timing marks` | show / hide the slow paths on the rows |

For nextpnr, `.blox/project.toml` says where the report is (`nextpnr-ecp5 …
--report build/report.json`):

```toml
reports = ["build/report.json"]
```

## On the rows

The registers the slowest paths start and end at say so, in red when the
path is too long:

```
 14 │ signal sum_s  : unsigned(7 downto 0);  ◷ -2.000 ns to u_lane/last_s · 6 levels
 …
 27 │ u_lane : entity work.lane  ◷ -2.000 ns
```

and in the other file:

```
 13 │ signal last_s : std_logic;  ◷ -2.000 ns from sum_s · 6 levels
 15 │ last_s <= go_i when rising_edge(clk);  ◷ -2.000 ns
```

* The path ends in what is assigned there: that expression, and what it is
  made of, is what takes too long. An instance says the worst of the paths
  through it, so the way down from the top is marked.
* **Red**: too long. **Yellow**: less than 5% of the clock's period to spare.
  **Grey**: the longest path of a clock that is met, the one that limits it;
  only where its registers are declared.
* Once the file has been changed the marks stay, dimmed: *(before the
  change)*. The next build says what became of them.
* A register the synthesis made up has no row of its own; the instance it is
  in is marked.

## The list

```
FAILS  clk125: 125 MHz, reaches 81.4 (-3.2)     setup -1.073 ns, 104 of 4096 paths · hold +0.157 ns
         -1.073 ns  data_s → u_sync/async_reg_s   clk100 → clk125 · into a synchroniser …
MET    clk50: 50 MHz, reaches 266               setup +16.240 ns · hold +0.248 ns
LOOSE  rx_clk_s → clk125                        not checked: the two clocks are unrelated
```

* `FAILS` / `MET`: a constraint, with the frequency it asks for and the one
  reached, and what there is to spare. Under it the paths that are too long,
  ten at most, or the one that decides. The bits of a vector are one line.
* **Enter** on a path goes to where the register at its end is declared: the
  names of the netlist are followed to the signal or the variable. On the
  other lines it opens the report.
* *into a synchroniser*: the path goes from one clock to another, into an
  entity whose input is only taken into a register. It need not be faster:
  a constraint can leave it out.
* `LOOSE`: what the report does not check.

## The area

```
DEVICE  3845 LUTs (5%, +120) · 3019 registers (4%) · 58 block RAMs (28%) …
  LUTs              regs             mem  instance
  3620  +120 100%   2997       100%    3  top
  1384  +120  38%   1117        37%    ·    u_link
   589        16%    450        15%    ·      u_rx
```

The numbers of an instance include everything in it, and the percentages are
of the whole design, not of the FPGA (that is the first line). `NEW` and
`GONE`: an instance only one of the two builds has. **Enter** opens the
entity. (nextpnr's report has the first line only.)

## One build, and the one before

A build that ends well says what it reached and what changed:

```
build done in 312s · 0 errors, 14 warnings · timing met · clk125 131.2 MHz (-4.1) · 3845 LUTs (+120)
```

The clock is the one with the least to spare. `:timing` and `:usage` have the
differences too, since the build before; their title says when that was, and
its commit. **`:builds`** lists the last 50, each with its commit (a `+`: with
changes on top) and what it changed; Enter on one compares with that one from
then on.

They are kept in `.blox/builds/`, which is not for the repository (it has a
`.gitignore` of its own). A build made outside blox is noted the first time
one of these lists is opened, without a commit.
