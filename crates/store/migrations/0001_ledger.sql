CREATE TABLE accounts (
    id       INTEGER PRIMARY KEY CHECK (id >= 0),
    -- NULL for a system account.
    owner    INTEGER CHECK (owner >= 0),
    currency TEXT    NOT NULL CHECK (length(currency) = 3),
    -- In minor units. Always the sum of the account's entries.
    balance  INTEGER NOT NULL,
    CHECK (owner IS NULL OR balance >= 0)
) STRICT;

CREATE TABLE transfers (
    id       INTEGER PRIMARY KEY CHECK (id >= 0),
    -- UNIQUE: a transfer is reversed at most once.
    reverses INTEGER UNIQUE REFERENCES transfers (id)
) STRICT;

-- Each transfer has two entries: a negative one for the source and the
-- opposite one for the destination.
CREATE TABLE entries (
    transfer_id INTEGER NOT NULL REFERENCES transfers (id),
    account_id  INTEGER NOT NULL REFERENCES accounts (id),
    amount      INTEGER NOT NULL CHECK (amount <> 0),
    PRIMARY KEY (transfer_id, account_id)
) STRICT, WITHOUT ROWID;

CREATE INDEX entries_by_account ON entries (account_id, transfer_id);

-- Accepted requests, to answer retries. What a request created also tells
-- which command it was, so the command is not stored again.
CREATE TABLE requests (
    actor_kind  TEXT    NOT NULL CHECK (actor_kind IN ('user', 'operator')),
    actor_id    INTEGER NOT NULL CHECK (actor_id >= 0),
    key         TEXT    NOT NULL,
    account_id  INTEGER UNIQUE REFERENCES accounts (id),
    transfer_id INTEGER UNIQUE REFERENCES transfers (id),
    PRIMARY KEY (actor_kind, actor_id, key),
    CHECK ((account_id IS NULL) <> (transfer_id IS NULL))
) STRICT, WITHOUT ROWID;

-- History only grows.
CREATE TRIGGER transfers_no_update BEFORE UPDATE ON transfers
BEGIN SELECT RAISE(ABORT, 'transfers never change'); END;
CREATE TRIGGER transfers_no_delete BEFORE DELETE ON transfers
BEGIN SELECT RAISE(ABORT, 'transfers are never deleted'); END;
CREATE TRIGGER entries_no_update BEFORE UPDATE ON entries
BEGIN SELECT RAISE(ABORT, 'entries never change'); END;
CREATE TRIGGER entries_no_delete BEFORE DELETE ON entries
BEGIN SELECT RAISE(ABORT, 'entries are never deleted'); END;
