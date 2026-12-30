use std::sync::Arc;

use axum::{
    Json,
    extract::{Query, State, rejection::QueryRejection},
    response::Response,
};
use ledger_core::{
    Account, AccountId, AccountKind, Actor, Command, Currency, Error, RequestedKind, TransferId,
};
use ledger_store::{Entry, Store};
use serde::{Deserialize, Serialize};

use crate::{
    auth::Caller,
    error::ApiError,
    extract::{Body, Id, Key, blocking, run},
};

const DEFAULT_PAGE: u32 = 50;
const LARGEST_PAGE: u32 = 200;

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
enum Kind {
    Customer,
    System,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OpenAccount {
    kind: Kind,
    currency: String,
}

#[derive(Serialize)]
pub struct AccountBody {
    id: u32,
    kind: Kind,
    #[serde(skip_serializing_if = "Option::is_none")]
    owner: Option<u32>,
    currency: String,
    /// Left out when an account is opened, so that a retry gets the same answer.
    #[serde(skip_serializing_if = "Option::is_none")]
    balance: Option<i64>,
}

impl AccountBody {
    pub fn new(
        id: AccountId,
        kind: AccountKind,
        currency: &Currency,
        balance: Option<i64>,
    ) -> Self {
        let (kind, owner) = match kind {
            AccountKind::Customer(owner) => (Kind::Customer, Some(owner.0)),
            AccountKind::System => (Kind::System, None),
        };
        Self {
            id: id.0,
            kind,
            owner,
            currency: currency.as_str().to_owned(),
            balance,
        }
    }
}

pub async fn open(
    State(store): State<Arc<Store>>,
    Caller(actor): Caller,
    Key(key): Key,
    Body(body): Body<OpenAccount>,
) -> Result<Response, ApiError> {
    let command = Command::OpenAccount {
        kind: match body.kind {
            Kind::Customer => RequestedKind::Customer,
            Kind::System => RequestedKind::System,
        },
        currency: Currency::parse(&body.currency)
            .map_err(|_| ApiError::Invalid("currency must be three uppercase letters".into()))?,
    };
    run(&store, actor, key, command).await
}

pub async fn show(
    State(store): State<Arc<Store>>,
    Caller(actor): Caller,
    Id(id): Id,
) -> Result<Json<impl Serialize>, ApiError> {
    let (id, account) = visible_account(&store, actor, id).await?;
    let balance = Some(account.balance);
    Ok(Json(AccountBody::new(
        id,
        account.kind,
        &account.currency,
        balance,
    )))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Page {
    after: Option<u32>,
    limit: Option<u32>,
}

#[derive(Serialize)]
struct EntryBody {
    transfer: u32,
    amount: i64,
    reverses: Option<u32>,
}

#[derive(Serialize)]
struct EntriesBody {
    entries: Vec<EntryBody>,
    /// The `after` of the next page. Missing on the last page.
    #[serde(skip_serializing_if = "Option::is_none")]
    next: Option<u32>,
}

pub async fn entries(
    State(store): State<Arc<Store>>,
    Caller(actor): Caller,
    Id(id): Id,
    page: Result<Query<Page>, QueryRejection>,
) -> Result<Json<impl Serialize>, ApiError> {
    let Query(page) = page.map_err(|rejection| ApiError::Invalid(rejection.body_text()))?;
    let limit = page.limit.unwrap_or(DEFAULT_PAGE);
    if !(1..=LARGEST_PAGE).contains(&limit) {
        let detail = format!("limit must be between 1 and {LARGEST_PAGE}");
        return Err(ApiError::Invalid(detail));
    }
    let (id, _) = visible_account(&store, actor, id).await?;
    let after = page.after.map(TransferId);
    // One more than asked for tells whether there is a next page.
    let mut entries = blocking(&store, move |store| store.entries(id, after, limit + 1)).await?;
    let more = entries.len() > limit as usize;
    entries.truncate(limit as usize);
    let next = entries.last().filter(|_| more).map(|last| last.transfer.0);
    let entries = entries.into_iter().map(|entry: Entry| EntryBody {
        transfer: entry.transfer.0,
        amount: entry.amount,
        reverses: entry.reverses.map(|id| id.0),
    });
    Ok(Json(EntriesBody {
        entries: entries.collect(),
        next,
    }))
}

/// Finds an account that the caller may see: their own, or any for an operator.
///
/// Other accounts look missing. Numbers have no gaps, so a caller can still
/// tell how many accounts there are, but not whose they are.
async fn visible_account(
    store: &Arc<Store>,
    actor: Actor,
    id: Option<u32>,
) -> Result<(AccountId, Account), ApiError> {
    let missing = ApiError::Rejected(Error::AccountNotFound);
    let Some(id) = id.map(AccountId) else {
        return Err(missing);
    };
    let account = blocking(store, move |store| store.account(id)).await?;
    let visible = |account: &Account| match actor {
        Actor::User(user) => account.kind == AccountKind::Customer(user),
        Actor::Operator(_) => true,
    };
    account
        .filter(visible)
        .map(|account| (id, account))
        .ok_or(missing)
}
