# VSG (VHDL Style Guide)

If `vsg` is found (`$BLOX_VSG`, else on the `PATH`), it lints the compiled
VHDL in the background (`--stdin`, JSON report, debounced, ~0.4 s per
run). Its violations show as info diagnostics (`◆ vsg if_002: …`) on the
rows that produced the lines.

* `␣cv` / `:vsg` toggles the lint.
* `␣cf` / `:vsg fix` runs `vsg --fix` on the `.vhd` at every `:w`: on from
  the start when a configuration is found (below), so the file follows its
  rules; the editor keeps blox's own layout.
* A configuration is picked up from `$BLOX_VSG_CONFIG`, else `vsg.yaml`,
  `vsg_config.yaml`, `.vsg.yaml` or `vsg.json` in the working directory.
