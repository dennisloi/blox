# This book

It is an [mdBook](https://rust-lang.github.io/mdBook/), in `docs/` of the blox sources.

```sh
cargo install mdbook --locked   # once
mdbook serve docs --open        # writing: rebuilt and reloaded at every save
mdbook build docs               # docs/book/index.html
blox --doc-keys > docs/src/reference/keys.md   # after a key or command changed
```

`cargo test` fails when `reference/keys.md` is not what `blox --doc-keys`
writes.
