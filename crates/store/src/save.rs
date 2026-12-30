//! Writes accepted requests to the ledger file.

use ledger_core::{AccountId, AccountKind, Actor, Event, Request, State};
use rusqlite::{Connection, Transaction, params};

use crate::{TokenHash, error::StoreError, load::actor_columns};

/// Saves an event. `state` is the state after it was applied.
pub fn event(
    transaction: &Transaction<'_>,
    state: &State,
    request: &Request,
    event: &Event,
) -> Result<(), StoreError> {
    let (account_id, transfer_id) = match event {
        Event::AccountOpened { id, kind, currency } => {
            let owner = match kind {
                AccountKind::Customer(owner) => Some(owner.0),
                AccountKind::System => None,
            };
            transaction
                .prepare_cached(
                    "INSERT INTO accounts (id, owner, currency, balance) VALUES (?, ?, ?, 0)",
                )?
                .execute(params![id.0, owner, currency.as_str()])?;
            (Some(id.0), None)
        }
        Event::TransferPosted { id, transfer } => {
            transaction
                .prepare_cached("INSERT INTO transfers (id, reverses) VALUES (?, ?)")?
                .execute(params![id.0, transfer.reverses.map(|id| id.0)])?;
            for (account, amount) in [
                (transfer.source, -transfer.amount),
                (transfer.destination, transfer.amount),
            ] {
                transaction
                    .prepare_cached(
                        "INSERT INTO entries (transfer_id, account_id, amount) VALUES (?, ?, ?)",
                    )?
                    .execute(params![id.0, account.0, amount])?;
                save_balance(transaction, state, account)?;
            }
            (None, Some(id.0))
        }
    };
    let (actor_kind, actor_id) = actor_columns(request.actor);
    transaction
        .prepare_cached(
            "INSERT INTO requests (actor_kind, actor_id, key, account_id, transfer_id)
             VALUES (?, ?, ?, ?, ?)",
        )?
        .execute(params![
            actor_kind,
            actor_id,
            request.key.as_str(),
            account_id,
            transfer_id
        ])?;
    Ok(())
}

fn save_balance(
    transaction: &Transaction<'_>,
    state: &State,
    id: AccountId,
) -> Result<(), StoreError> {
    let missing = StoreError::Inconsistent("a transfer uses an account that does not exist");
    let account = state.accounts.get(&id).ok_or(missing)?;
    transaction
        .prepare_cached("UPDATE accounts SET balance = ? WHERE id = ?")?
        .execute(params![account.balance, id.0])?;
    Ok(())
}

pub fn token(connection: &Connection, hash: &TokenHash, actor: Actor) -> Result<(), StoreError> {
    let (actor_kind, actor_id) = actor_columns(actor);
    connection.execute(
        "INSERT INTO tokens (hash, actor_kind, actor_id) VALUES (?, ?, ?)",
        params![hash, actor_kind, actor_id],
    )?;
    Ok(())
}
