use std::collections::{BTreeMap, HashMap};

use crate::types::{
    Account, AccountId, AccountKind, Actor, Command, Error, Event, IdempotencyKey, Record, Request,
    RequestedKind, Transfer, TransferId,
};

/// The ledger, or the part of it that one request needs.
///
/// A caller that loads only a part must include the record for the request's
/// key, the accounts and the transfer that the command names, the accounts of
/// that transfer, and any reversal of it. It must always set both counts for the
/// whole ledger, because new accounts and transfers get their numbers from them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct State {
    pub accounts: BTreeMap<AccountId, Account>,
    pub transfers: BTreeMap<TransferId, Transfer>,
    pub records: HashMap<(Actor, IdempotencyKey), Record>,
    /// How many accounts exist, which is also the next account's number.
    pub account_count: u32,
    /// How many transfers exist, which is also the next transfer's number.
    pub transfer_count: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Decision {
    /// A new command was accepted. The event still has to be applied.
    New(Event),
    /// A retry of an accepted command. Nothing changes.
    Replay(Event),
}

/// Runs one request against the state and returns what it did.
pub fn execute(state: &mut State, request: &Request) -> Result<Event, Error> {
    match decide(state, request)? {
        Decision::Replay(event) => Ok(event),
        Decision::New(event) => {
            state.apply(request, &event);
            Ok(event)
        }
    }
}

/// Decides what a request does, without changing anything.
pub fn decide(state: &State, request: &Request) -> Result<Decision, Error> {
    if let Some(record) = state.records.get(&(request.actor, request.key.clone())) {
        return if record.command == request.command {
            Ok(Decision::Replay(record.event.clone()))
        } else {
            Err(Error::KeyConflict)
        };
    }
    let event = match &request.command {
        Command::OpenAccount { kind, currency } => Event::AccountOpened {
            id: AccountId(state.account_count),
            kind: match (request.actor, kind) {
                (Actor::User(id), RequestedKind::Customer) => AccountKind::Customer(id),
                (Actor::Operator(_), RequestedKind::System) => AccountKind::System,
                _ => return Err(Error::Forbidden),
            },
            currency: currency.clone(),
        },
        Command::PostTransfer {
            source,
            destination,
            amount,
        } => state.transfer_event(decide_transfer(
            state,
            request.actor,
            *source,
            *destination,
            *amount,
        )?),
        Command::ReverseTransfer { transfer } => {
            state.transfer_event(decide_reversal(state, request.actor, *transfer)?)
        }
    };
    Ok(Decision::New(event))
}

fn decide_transfer(
    state: &State,
    actor: Actor,
    source: AccountId,
    destination: AccountId,
    amount: i64,
) -> Result<Transfer, Error> {
    if amount <= 0 {
        return Err(Error::AmountNotPositive);
    }
    if source == destination {
        return Err(Error::SameAccount);
    }
    let from = state.account(source)?;
    let to = state.account(destination)?;
    check_may_send(actor, from.kind, to.kind)?;
    if from.currency != to.currency {
        return Err(Error::CurrencyMismatch);
    }
    check_funds(from, to, amount)?;
    Ok(Transfer {
        source,
        destination,
        amount,
        reverses: None,
    })
}

fn decide_reversal(state: &State, actor: Actor, id: TransferId) -> Result<Transfer, Error> {
    if !matches!(actor, Actor::Operator(_)) {
        return Err(Error::Forbidden);
    }
    let original = state.transfers.get(&id).ok_or(Error::TransferNotFound)?;
    if original.reverses.is_some() {
        return Err(Error::IsReversal);
    }
    if state.transfers.values().any(|t| t.reverses == Some(id)) {
        return Err(Error::AlreadyReversed);
    }
    let from = state.account(original.destination)?;
    let to = state.account(original.source)?;
    check_funds(from, to, original.amount)?;
    Ok(Transfer {
        source: original.destination,
        destination: original.source,
        amount: original.amount,
        reverses: Some(id),
    })
}

/// Checks whether the actor may send from one kind of account to the other.
///
/// A user learns nothing about accounts they could not use: both a source that
/// belongs to someone else and a system destination look like missing accounts.
fn check_may_send(actor: Actor, from: AccountKind, to: AccountKind) -> Result<(), Error> {
    match (actor, from, to) {
        (Actor::User(id), AccountKind::Customer(owner), AccountKind::Customer(_))
            if id == owner =>
        {
            Ok(())
        }
        (Actor::User(_), _, _) => Err(Error::AccountNotFound),
        (Actor::Operator(_), AccountKind::System, AccountKind::Customer(_)) => Ok(()),
        (Actor::Operator(_), _, _) => Err(Error::Forbidden),
    }
}

/// Checks that both balances stay within their limits.
fn check_funds(from: &Account, to: &Account, amount: i64) -> Result<(), Error> {
    if from.kind != AccountKind::System && from.balance < amount {
        return Err(Error::InsufficientFunds);
    }
    from.balance.checked_sub(amount).ok_or(Error::Overflow)?;
    to.balance.checked_add(amount).ok_or(Error::Overflow)?;
    Ok(())
}

impl State {
    fn account(&self, id: AccountId) -> Result<&Account, Error> {
        self.accounts.get(&id).ok_or(Error::AccountNotFound)
    }

    fn transfer_event(&self, transfer: Transfer) -> Event {
        Event::TransferPosted {
            id: TransferId(self.transfer_count),
            transfer,
        }
    }

    /// Applies the event of a [`Decision::New`] and remembers its request.
    ///
    /// # Panics
    ///
    /// If the event was not decided from this state or was already applied, or
    /// if no numbers are left.
    pub fn apply(&mut self, request: &Request, event: &Event) {
        match event {
            Event::AccountOpened { id, kind, currency } => {
                assert_eq!(id.0, self.account_count, "the event was already applied");
                let account = Account {
                    kind: *kind,
                    currency: currency.clone(),
                    balance: 0,
                };
                self.accounts.insert(*id, account);
                self.account_count = next(self.account_count);
            }
            Event::TransferPosted { id, transfer } => {
                assert_eq!(id.0, self.transfer_count, "the event was already applied");
                self.add_to_balance(transfer.source, -transfer.amount);
                self.add_to_balance(transfer.destination, transfer.amount);
                self.transfers.insert(*id, transfer.clone());
                self.transfer_count = next(self.transfer_count);
            }
        }
        let record = Record {
            command: request.command.clone(),
            event: event.clone(),
        };
        self.records
            .insert((request.actor, request.key.clone()), record);
    }

    fn add_to_balance(&mut self, id: AccountId, amount: i64) {
        let account = self
            .accounts
            .get_mut(&id)
            .expect("the event was decided from this state");
        account.balance = account
            .balance
            .checked_add(amount)
            .expect("the event was decided from this state");
    }
}

fn next(count: u32) -> u32 {
    // Going back to 0 would replace the first account or transfer.
    count.checked_add(1).expect("there are numbers left")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::{Currency, OperatorId};

    #[test]
    #[should_panic(expected = "the event was already applied")]
    fn an_event_is_applied_only_once() {
        let request = Request {
            actor: Actor::Operator(OperatorId(0)),
            key: IdempotencyKey::parse("key").unwrap(),
            command: Command::OpenAccount {
                kind: RequestedKind::System,
                currency: Currency::parse("EUR").unwrap(),
            },
        };
        let mut state = State::default();
        let event = execute(&mut state, &request).unwrap();
        state.apply(&request, &event);
    }
}
