# Planted bugs

Each bug was planted in the Rust core on its own, in a copy of the code. The table
shows which tests noticed it. `planted-bugs/run.sh` writes this file, and fails when
no test notices a bug.

- **Core**: the core against the Lean model.
- **Store**: SQLite against the core in memory. The bug is in both, so this only
  notices bugs that also break the file or the loading of part of the ledger.
- **Server**: HTTP down to SQLite, against the Lean model.

A dash means that the tests at that level passed. Bugs in keeping records or in
handling a rejection do not reach the server, because SQLite does that work there.

| Law | Bug | Core | Store | Server |
|---|---|---|---|---|
