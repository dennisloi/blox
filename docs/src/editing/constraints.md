# Constraint files (LPF, LDC)

They open as block documents like VHDL. Each preference / command is a
block with fields, `#` lines are comment rows, and `## TITLE ##` banners
are sections that hold the rows below them. Anything else stays a raw row,
verbatim. Import is checked the same way as for VHDL: a line becomes a
block only if the template gives back the same tokens. `blox --check`
covers `.lpf` / `.ldc` too.

| LPF | LDC (SDC for LSE) |
|-----|-------------------|
| `LOCATE COMP "‹port›" SITE "‹site›" ;` | `create_clock -period ‹p› -name ‹n› [ ‹get_ports› { ‹target› } ]` |
| `IOBUF PORT "‹port›" ‹attributes› ;` | `set_false_path ‹-from›? ‹-through›? ‹-to›?` |
| `FREQUENCY ‹NET\|PORT› "‹name›" ‹f› ‹MHz› ;` (`PERIOD`, `MAXDELAY`) | `set_max_delay`, `set_multicycle_path`, `set_clock_groups` |
| `USE PRIMARY NET`, `BLOCK ‹paths› ;`, `BANK ‹n› VCCIO ‹v› V ;` | `set_input_delay`, `set_output_delay` |
| `SYSCONFIG …`, `RVL_ALIAS "‹a›" "‹net›" ;` | `ldc_set_location`, `ldc_set_port` |

Typing works as in VHDL. `locate clk_i B12;` and the
`LOCATE COMP "clk_i" SITE "B12" ;` give the same block: literal text the
block already shows is swallowed, and `"` / space move to the next field.
`;` ends the row, `#` starts a comment row (or the row's end comment), and
`##` makes a banner.

**Suggestions** come from the design and the device:

* port fields: the top entity's ports, bit by bit for vectors
  (`led_o[3]`). In an LPF, the ports without a pin come first.
* site fields: the package's pins, when an [addon of blox](../reference/extending.md)
  knows them, with bank, PIO site, LVDS pair, PLL input and
  "used by" when they are taken.
* net fields: the instance hierarchy, one level at a time (`u_core/` →
  its instances, signals and ports), generate scopes as the tools write
  them (`gen[0].inner/…`).
* IOBUF attributes: `IO_TYPE=…` with the VCCIO it needs, `PULLMODE=`,
  `DRIVE=`, `SLEWRATE=`…

**Checks** (on every change, on raw rows too; they land on the field):

* a port that isn't on the top entity (with a guess at the right name), a
  vector port without a bit index, an index out of range;
* a site that the package doesn't have, a site used twice, a port located
  twice, a duplicate preference, a preference without `;`;
* LVDS outputs on pins without a true LVDS driver, or on the negative pin
  of a pair; one bank with outputs that need different VCCIOs; an IO
  standard that disagrees with a `BANK … VCCIO`;
* nets that don't resolve through the hierarchy, or bits a signal doesn't
  have;
* LDC: `get_ports` / `get_nets` names, `get_clocks` of a clock that isn't
  created, a clock name created twice, a missing / bad `-period`;
* across the two files: an LDC `create_clock` whose period disagrees with
  the LPF's `FREQUENCY` for the same net or port;
* an info line with the port bits that have no `LOCATE` (SERDES
  `hdin*`/`hdout*`/`refclk*` pins are placed by the DCU and left out).
  **`␣cl`** adds a `LOCATE` row for each of them, and the site popup does
  the rest.

`blox --lint file.lpf …` runs the same checks from the shell.

The top's VHDL says it too: when the project's LPF places any pin, every
top port with bits it does not place has a warning on its declaration
(`led_o[1–3] have no pin: no LOCATE in constraints/top.lpf, the tools
pick one`).
