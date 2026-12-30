-- Who each API token belongs to. Only hashes are kept, so a copy of this file
-- does not let anyone in.
CREATE TABLE tokens (
    hash       BLOB    PRIMARY KEY CHECK (length(hash) = 32),
    actor_kind TEXT    NOT NULL CHECK (actor_kind IN ('user', 'operator')),
    actor_id   INTEGER NOT NULL CHECK (actor_id >= 0)
) STRICT, WITHOUT ROWID;
