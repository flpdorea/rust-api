//! The ledger rules, as pure functions.
//!
//! This crate must not depend on HTTP, storage or async code. It mirrors the
//! Lean model in `model/Ledger/Execute.lean`, and tests compare the two.

mod execute;
mod types;

pub use execute::{Decision, State, decide, execute};
pub use types::{
    Account, AccountId, AccountKind, Actor, Command, Currency, Error, Event, IdempotencyKey,
    InvalidCurrency, InvalidKey, OperatorId, Record, Request, RequestedKind, Transfer, TransferId,
    UserId,
};
