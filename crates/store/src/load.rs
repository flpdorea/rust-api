//! Reads from the ledger file.

use ledger_core::{
    Account, AccountId, AccountKind, Actor, Command, Currency, Event, OperatorId, Record, Request,
    RequestedKind, State, Transfer, TransferId, UserId,
};
use rusqlite::{Connection, OptionalExtension, Row, params};

use crate::{Entry, TokenHash, error::StoreError};

/// The kind and number that identify a caller in the `requests` table.
pub fn actor_columns(actor: Actor) -> (&'static str, u32) {
    match actor {
        Actor::User(id) => ("user", id.0),
        Actor::Operator(id) => ("operator", id.0),
    }
}

/// Loads the part of the ledger that deciding this request needs.
pub fn state_for(connection: &Connection, request: &Request) -> Result<State, StoreError> {
    let mut state = State {
        account_count: next_id(connection, "SELECT max(id) FROM accounts")?,
        transfer_count: next_id(connection, "SELECT max(id) FROM transfers")?,
        ..State::default()
    };
    if let Some(record) = record(connection, request)? {
        state
            .records
            .insert((request.actor, request.key.clone()), record);
        return Ok(state);
    }
    match request.command {
        Command::OpenAccount { .. } => {}
        Command::PostTransfer {
            source,
            destination,
            ..
        } => load_accounts(connection, &mut state, [source, destination])?,
        Command::ReverseTransfer { transfer: id } => {
            if let Some(original) = transfer(connection, id)? {
                load_accounts(
                    connection,
                    &mut state,
                    [original.source, original.destination],
                )?;
                state.transfers.insert(id, original);
            }
            if let Some(undo) = reversal_of(connection, id)? {
                let reversal = transfer(connection, undo)?
                    .ok_or(StoreError::Inconsistent("a reversal has no entries"))?;
                state.transfers.insert(undo, reversal);
            }
        }
    }
    Ok(state)
}

fn next_id(connection: &Connection, max_id: &str) -> Result<u32, StoreError> {
    let last: Option<u32> = connection.query_row(max_id, [], |row| row.get(0))?;
    match last {
        None => Ok(0),
        Some(id) => id
            .checked_add(1)
            .ok_or(StoreError::Inconsistent("no identifiers are left")),
    }
}

fn load_accounts(
    connection: &Connection,
    state: &mut State,
    ids: [AccountId; 2],
) -> Result<(), StoreError> {
    for id in ids {
        if let Some(account) = account(connection, id)? {
            state.accounts.insert(id, account);
        }
    }
    Ok(())
}

pub fn account(connection: &Connection, id: AccountId) -> Result<Option<Account>, StoreError> {
    let row = connection
        .prepare_cached("SELECT owner, currency, balance FROM accounts WHERE id = ?")?
        .query_row([id.0], |row| {
            Ok((
                row.get::<_, Option<u32>>(0)?,
                row.get::<_, String>(1)?,
                row.get(2)?,
            ))
        })
        .optional()?;
    let Some((owner, currency, balance)) = row else {
        return Ok(None);
    };
    Ok(Some(Account {
        kind: owner.map_or(AccountKind::System, |id| AccountKind::Customer(UserId(id))),
        currency: Currency::parse(&currency)
            .map_err(|_| StoreError::Inconsistent("an account has an invalid currency"))?,
        balance,
    }))
}

pub fn entries(
    connection: &Connection,
    account: AccountId,
    after: Option<TransferId>,
    limit: u32,
) -> Result<Vec<Entry>, StoreError> {
    let after = after.map_or(-1, |id| i64::from(id.0));
    let mut statement = connection.prepare_cached(
        "SELECT transfer_id, amount, reverses
         FROM entries JOIN transfers ON transfers.id = transfer_id
         WHERE account_id = ? AND transfer_id > ?
         ORDER BY transfer_id
         LIMIT ?",
    )?;
    let rows = statement.query_map(params![account.0, after, limit], |row| {
        Ok(Entry {
            transfer: TransferId(row.get(0)?),
            amount: row.get(1)?,
            reverses: transfer_id(row, 2)?,
        })
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

fn transfer(connection: &Connection, id: TransferId) -> Result<Option<Transfer>, StoreError> {
    let row = connection
        .prepare_cached(
            "SELECT source.account_id, destination.account_id, destination.amount, reverses
             FROM transfers
             JOIN entries AS source ON source.transfer_id = id AND source.amount < 0
             JOIN entries AS destination
               ON destination.transfer_id = id AND destination.amount > 0
             WHERE id = ?",
        )?
        .query_row([id.0], |row| {
            Ok(Transfer {
                source: AccountId(row.get(0)?),
                destination: AccountId(row.get(1)?),
                amount: row.get(2)?,
                reverses: transfer_id(row, 3)?,
            })
        })
        .optional()?;
    Ok(row)
}

fn reversal_of(connection: &Connection, id: TransferId) -> Result<Option<TransferId>, StoreError> {
    let row = connection
        .prepare_cached("SELECT id FROM transfers WHERE reverses = ?")?
        .query_row([id.0], |row| row.get(0).map(TransferId))
        .optional()?;
    Ok(row)
}

/// The accepted request with the same caller and key, if any.
fn record(connection: &Connection, request: &Request) -> Result<Option<Record>, StoreError> {
    let (actor_kind, actor_id) = actor_columns(request.actor);
    let created = connection
        .prepare_cached(
            "SELECT account_id, transfer_id FROM requests
             WHERE actor_kind = ? AND actor_id = ? AND key = ?",
        )?
        .query_row(params![actor_kind, actor_id, request.key.as_str()], |row| {
            Ok((
                row.get::<_, Option<u32>>(0)?.map(AccountId),
                transfer_id(row, 1)?,
            ))
        })
        .optional()?;
    let missing = StoreError::Inconsistent("a request created something that does not exist");
    let event = match created {
        None => return Ok(None),
        Some((Some(id), _)) => {
            let Account { kind, currency, .. } = account(connection, id)?.ok_or(missing)?;
            Event::AccountOpened { id, kind, currency }
        }
        Some((None, Some(id))) => Event::TransferPosted {
            id,
            transfer: transfer(connection, id)?.ok_or(missing)?,
        },
        Some((None, None)) => return Err(missing),
    };
    Ok(Some(Record {
        command: command_of(&event),
        event,
    }))
}

/// The only command that can have caused an event.
fn command_of(event: &Event) -> Command {
    match event {
        Event::AccountOpened { kind, currency, .. } => Command::OpenAccount {
            kind: match kind {
                AccountKind::Customer(_) => RequestedKind::Customer,
                AccountKind::System => RequestedKind::System,
            },
            currency: currency.clone(),
        },
        Event::TransferPosted { transfer, .. } => match transfer.reverses {
            Some(transfer) => Command::ReverseTransfer { transfer },
            None => Command::PostTransfer {
                source: transfer.source,
                destination: transfer.destination,
                amount: transfer.amount,
            },
        },
    }
}

fn transfer_id(row: &Row<'_>, column: usize) -> rusqlite::Result<Option<TransferId>> {
    Ok(row.get::<_, Option<u32>>(column)?.map(TransferId))
}

pub fn actor_for_token(
    connection: &Connection,
    hash: &TokenHash,
) -> Result<Option<Actor>, StoreError> {
    let row = connection
        .prepare_cached("SELECT actor_kind, actor_id FROM tokens WHERE hash = ?")?
        .query_row([hash], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, u32>(1)?))
        })
        .optional()?;
    match row {
        None => Ok(None),
        Some((kind, id)) => match kind.as_str() {
            "user" => Ok(Some(Actor::User(UserId(id)))),
            "operator" => Ok(Some(Actor::Operator(OperatorId(id)))),
            _ => Err(StoreError::Inconsistent(
                "a token has an unknown kind of actor",
            )),
        },
    }
}
