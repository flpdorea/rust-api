# HTTP API

Every request except `GET /health` needs `Authorization: Bearer <token>`. A token
belongs to one user or one operator.

Every `POST` needs an `Idempotency-Key` header with 1 to 255 visible ASCII
characters. Sending the same command with the same key again returns the first
answer, with the header `Idempotency-Replayed: true`, and changes nothing. Keys of
different callers never meet. A rejected command does not use up its key.

Amounts are whole numbers in minor units, such as cents, that fit a signed 64-bit
integer.

| Request | Body | Who |
|---|---|---|
| `POST /accounts` | `{"kind": "customer", "currency": "EUR"}` | Users, for themselves |
| `POST /accounts` | `{"kind": "system", "currency": "EUR"}` | Operators |
| `POST /transfers` | `{"source": 1, "destination": 2, "amount": 500}` | Users from their own accounts, operators from system accounts. The destination is a customer account. |
| `POST /transfers/{id}/reversal` | none | Operators |
| `GET /accounts/{id}` | | The owner, and operators |
| `GET /accounts/{id}/entries?after=7&limit=50` | | The owner, and operators |

A successful `POST` answers `201` with what it created:

```json
{"id": 1, "kind": "customer", "owner": 1, "currency": "EUR"}
{"id": 4, "source": 1, "destination": 2, "amount": 500, "reverses": null}
```

Entries come in order, up to 200 per page. When there are more, `next` holds the
`after` of the next page:

```json
{"entries": [{"transfer": 4, "amount": -500, "reverses": null}], "next": 4}
```

The server listens on localhost only. It has no TLS, no limit on connections and
no timeout for slow clients, so put a proxy in front of it before exposing it.

Account and transfer numbers have no gaps. The number of a new account or transfer
therefore tells its creator how many came before it, but not whose they are.

## Errors

Errors look like `{"error": "insufficientFunds"}`. `invalidRequest` also has a
`detail` in plain English.

| Status | Error | Meaning |
|---|---|---|
| 400 | `invalidRequest` | The body, a header or a query parameter is not well formed, or the body is over 2 MB |
| 401 | `unauthorized` | The token is missing or not valid |
| 403 | `forbidden` | The caller may not run this kind of command |
| 404 | `accountNotFound` | There is no such account, or the caller may not use it |
| 404 | `transferNotFound` | There is no such transfer |
| 404 | `notFound` | There is no such path |
| 405 | `methodNotAllowed` | The path does not take this method |
| 409 | `keyConflict` | The key was already used for another command |
| 409 | `alreadyReversed` | The transfer was already reversed |
| 409 | `isReversal` | A reversal cannot be reversed |
| 422 | `amountNotPositive` | The amount is zero or negative |
| 422 | `sameAccount` | The source and the destination are the same |
| 422 | `currencyMismatch` | The accounts have different currencies |
| 422 | `insufficientFunds` | A customer account would go below zero |
| 422 | `overflow` | A balance would not fit 64 bits |
| 500 | `internal` | The server failed. It is safe to retry with the same key |
