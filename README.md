# rust-api

A double-entry ledger API in Rust, with its rules modeled and proven in Lean 4.
The [milestone 1 spec](https://github.com/flpdorea/rust-api/issues/1) describes the goal and the laws.

- `crates/core`: the ledger rules, without HTTP or storage.
- `crates/store`: keeps the ledger in SQLite, and asks the core to decide each request.
- `crates/api`: the HTTP server.
- `crates/testkit`: random requests and the Lean model as a process, for tests only.
- `model`: the Lean model and its proofs. Start with the laws in `model/Ledger/Laws.lean`.

## Development

[mise](https://mise.jdx.dev) installs the pinned Rust and Lean toolchains:

```bash
mise install
mise run check               # every check that CI runs
cargo run -p ledger-api      # http://127.0.0.1:4600/health, or set PORT
```

`mise run check:lean` also fails when a proof in `model/Ledger/` uses `sorry` or an
axiom other than `propext`, `Classical.choice` and `Quot.sound`, or when Lean's kernel
rejects it on a second check. It also rejects `@[implemented_by]` and `@[extern]`, which
would make the running model differ from the proven one. Lean files outside `model/Ledger/` are not checked.

The Rust tests send random requests to both the Rust core and the Lean model, and fail
when any result or state differs. The failure prints the shortest sequence it could find. Run them with
`mise run rust:test`: `cargo test` alone does not rebuild the model after a change.
