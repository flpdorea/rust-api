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
```

Create a token and start the server. It listens on localhost only, because it has no TLS:

```bash
cargo run -p ledger-api -- create-token operator 1
cargo run -p ledger-api -- create-token user 1
cargo run -p ledger-api -- serve     # port 4600, or set PORT
```

The ledger is kept in `ledger.db`, or in the file that `LEDGER_DATABASE` names.
[`docs/api.md`](docs/api.md) describes the requests.

## Checks

`mise run check:lean` also fails when a proof in `model/Ledger/` uses `sorry` or an
axiom other than `propext`, `Classical.choice` and `Quot.sound`, or when Lean's kernel
rejects it on a second check. It also rejects `@[implemented_by]` and `@[extern]`, which
would make the running model differ from the proven one. Lean files outside `model/Ledger/` are not checked.

The Rust tests send random requests to both the Rust core and the Lean model, and fail
when any result or state differs. The failure prints the shortest sequence it could find. Run them with
`mise run rust:test`: `cargo test` alone does not rebuild the model after a change.

[`planted-bugs/results.md`](planted-bugs/results.md) lists bugs that were put into the core on
purpose, and which tests noticed them. After changing the core or its tests, run
`mise exec -- planted-bugs/run.sh` to try them again. It takes several minutes, so CI does not run it.
