# Limitations

* No blocks for `block` statements, case-generates, configurations,
  protected types, access and file types, and `null`. These work as raw rows.
* Blocks can be reordered inside their list (**`J`/`K`**, or `Alt-j/k`;
  on a line selection `V`, `J`/`K` move all the selected blocks together),
  and moved across levels only with `dd` + `p`.
* The design index (constraint checks, hierarchy, diagram) is not an
  elaborator. It works out ranges and generate conditions for each instance
  from constants, generics, attributes and the usual functions (`clog2`,
  `log2`, `ceil`, `maximum`…, by name). A function of your own is not run:
  what depends on it is *not known*, and then an index is accepted and a
  generate is shown. The top's generics are taken at their defaults.
