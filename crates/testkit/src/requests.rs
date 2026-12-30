use ledger_core::{
    AccountId, Actor, Command, Currency, IdempotencyKey, OperatorId, Request, RequestedKind,
    TransferId, UserId,
};
use proptest::{collection::vec, prelude::*, sample::Index};

/// Sequences of requests that reach every rule of the ledger.
///
/// Few users, accounts and keys make requests meet each other often. Some steps
/// repeat an earlier request exactly, or reuse its key for another command.
pub fn requests() -> impl Strategy<Value = Vec<Request>> {
    (proptest::bool::weighted(0.8), vec(step(), 1..50)).prop_map(|(with_accounts, steps)| {
        let mut requests = if with_accounts {
            open_accounts()
        } else {
            Vec::new()
        };
        for (number, step) in steps.into_iter().enumerate() {
            let request = match step {
                Step::New(actor, command) => Request {
                    actor,
                    key: key(&format!("key-{number}")),
                    command,
                },
                Step::Retry(index) if !requests.is_empty() => index.get(&requests).clone(),
                Step::ReuseKey(index, actor, command) if !requests.is_empty() => {
                    let earlier = index.get(&requests);
                    Request {
                        actor: actor.unwrap_or(earlier.actor),
                        key: earlier.key.clone(),
                        command,
                    }
                }
                Step::Retry(_) | Step::ReuseKey(..) => continue,
            };
            requests.push(request);
        }
        requests
    })
}

/// The accounts that most sequences start with, numbered in this order.
const ACCOUNTS: [(Actor, &str); 6] = [
    (Actor::Operator(OperatorId(0)), "EUR"),
    (Actor::Operator(OperatorId(0)), "EUR"),
    (Actor::User(UserId(0)), "EUR"),
    (Actor::User(UserId(1)), "EUR"),
    (Actor::User(UserId(2)), "EUR"),
    (Actor::User(UserId(0)), "USD"),
];

fn open_accounts() -> Vec<Request> {
    let open = |(number, (actor, currency))| Request {
        actor,
        key: key(&format!("open-{number}")),
        command: Command::OpenAccount {
            kind: match actor {
                Actor::User(_) => RequestedKind::Customer,
                Actor::Operator(_) => RequestedKind::System,
            },
            currency: Currency::parse(currency).expect("the currency is valid"),
        },
    };
    ACCOUNTS.into_iter().enumerate().map(open).collect()
}

#[derive(Clone, Debug)]
enum Step {
    New(Actor, Command),
    Retry(Index),
    /// Without an actor, the earlier request's actor reuses its own key.
    ReuseKey(Index, Option<Actor>, Command),
}

fn step() -> impl Strategy<Value = Step> {
    prop_oneof![
        12 => action().prop_map(|(actor, command)| Step::New(actor, command)),
        2 => any::<Index>().prop_map(Step::Retry),
        1 => (any::<Index>(), proptest::option::of(actor()), action())
            .prop_map(|(index, actor, (_, command))| Step::ReuseKey(index, actor, command)),
    ]
}

/// An actor and a command that fit together most of the time.
fn action() -> impl Strategy<Value = (Actor, Command)> {
    prop_oneof![
        2 => (user(), open(RequestedKind::Customer)),
        1 => (operator(), open(RequestedKind::System)),
        10 => fitting_transfer(),
        2 => (user(), transfer()),
        2 => (operator(), transfer()),
        5 => (operator(), reversal()),
        2 => (actor(), prop_oneof![
            open(RequestedKind::Customer),
            open(RequestedKind::System),
            transfer(),
            reversal(),
        ]),
    ]
}

fn user() -> impl Strategy<Value = Actor> {
    (0..3u32).prop_map(|id| Actor::User(UserId(id)))
}

fn operator() -> impl Strategy<Value = Actor> {
    (0..2u32).prop_map(|id| Actor::Operator(OperatorId(id)))
}

fn actor() -> impl Strategy<Value = Actor> {
    prop_oneof![user(), operator()]
}

fn open(kind: RequestedKind) -> impl Strategy<Value = Command> {
    let currency = prop_oneof![5 => Just("EUR"), 1 => Just("USD")];
    currency.prop_map(move |currency| Command::OpenAccount {
        kind,
        currency: Currency::parse(currency).expect("the currency is valid"),
    })
}

/// A deposit, or a transfer by the owner, between two of [`ACCOUNTS`].
fn fitting_transfer() -> impl Strategy<Value = (Actor, Command)> {
    (0..6u32, 2..6u32, amount()).prop_map(|(source, destination, amount)| {
        let (actor, _) = ACCOUNTS[source as usize];
        let command = Command::PostTransfer {
            source: AccountId(source),
            destination: AccountId(destination),
            amount,
        };
        (actor, command)
    })
}

fn transfer() -> impl Strategy<Value = Command> {
    (0..10u32, 0..10u32, amount()).prop_map(|(source, destination, amount)| Command::PostTransfer {
        source: AccountId(source),
        destination: AccountId(destination),
        amount,
    })
}

fn reversal() -> impl Strategy<Value = Command> {
    (0..8u32).prop_map(|id| Command::ReverseTransfer {
        transfer: TransferId(id),
    })
}

fn amount() -> impl Strategy<Value = i64> {
    prop_oneof![
        12 => 1..=100i64,
        1 => -2..=0i64,
        1 => i64::MAX - 2..=i64::MAX,
        1 => Just(i64::MIN),
        1 => any::<i64>(),
    ]
}

fn key(raw: &str) -> IdempotencyKey {
    IdempotencyKey::parse(raw).expect("the key is valid")
}
