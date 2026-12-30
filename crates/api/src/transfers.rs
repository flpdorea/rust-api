use std::sync::Arc;

use axum::{extract::State, response::Response};
use ledger_core::{AccountId, Actor, Command, Error, Transfer, TransferId};
use ledger_store::Store;
use serde::{Deserialize, Serialize};

use crate::{
    auth::Caller,
    error::ApiError,
    extract::{Body, Id, Key, run},
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PostTransfer {
    source: u32,
    destination: u32,
    amount: i64,
}

#[derive(Serialize)]
pub struct TransferBody {
    id: u32,
    source: u32,
    destination: u32,
    amount: i64,
    reverses: Option<u32>,
}

impl TransferBody {
    pub fn new(id: TransferId, transfer: &Transfer) -> Self {
        Self {
            id: id.0,
            source: transfer.source.0,
            destination: transfer.destination.0,
            amount: transfer.amount,
            reverses: transfer.reverses.map(|id| id.0),
        }
    }
}

pub async fn post(
    State(store): State<Arc<Store>>,
    Caller(actor): Caller,
    Key(key): Key,
    Body(body): Body<PostTransfer>,
) -> Result<Response, ApiError> {
    let command = Command::PostTransfer {
        source: AccountId(body.source),
        destination: AccountId(body.destination),
        amount: body.amount,
    };
    run(&store, actor, key, command).await
}

pub async fn reverse(
    State(store): State<Arc<Store>>,
    Caller(actor): Caller,
    Key(key): Key,
    Id(id): Id,
) -> Result<Response, ApiError> {
    let transfer = match (id, actor) {
        (Some(id), _) => TransferId(id),
        // The same answers as for a number that does not exist.
        (None, Actor::Operator(_)) => return Err(ApiError::Rejected(Error::TransferNotFound)),
        (None, Actor::User(_)) => return Err(ApiError::Rejected(Error::Forbidden)),
    };
    run(&store, actor, key, Command::ReverseTransfer { transfer }).await
}
