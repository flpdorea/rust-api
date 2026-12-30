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
| 1. Balances sum to zero | The destination gets one unit too few when 50 or more move | caught | caught | caught |
| 2. Customers are never negative | A customer can go one unit below zero | caught | caught | caught |
| 3. Rejections change nothing | A rejected command uses up a transfer number | caught | caught | - |
| 4. Retries change nothing | A retry runs the command again | caught | caught | caught |
| 5. Only the owner or a reversal debits | Users can reverse transfers | caught | - | caught |
| 5. Only the owner or a reversal debits | Users can send from accounts of others | caught | - | caught |
| 6. Reversals are exact and unique | A reversal can be reversed | caught | - | caught |
| 6. Reversals are exact and unique | A transfer can be reversed twice | caught | caught | caught |
| 6. Reversals are exact and unique | A reversal moves the money in the original direction again | caught | caught | caught |
| 7. Valid commands succeed | Transfers between currencies are accepted | caught | - | caught |
| 7. Valid commands succeed | A reused key with another amount is taken for a retry | caught | - | caught |
| 7. Valid commands succeed | Balances cannot reach the largest 64-bit integer | caught | - | caught |
| 7. Valid commands succeed | A reversal does not check the 64-bit limits | caught | caught | caught |
| 7. Valid commands succeed | A transfer of one unit is rejected | caught | - | caught |
| 7. Valid commands succeed | Customers cannot send their whole balance | caught | - | caught |
| 8. Accepted commands are remembered | Reversals are not remembered | caught | caught | - |
| 8. Keys are per caller | A key used by one caller answers another | caught | caught | - |
| 9. Hidden accounts look missing | Funds are checked before permission, which leaks balances | caught | - | caught |
