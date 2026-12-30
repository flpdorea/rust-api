//! Compares the Rust core with the Lean model on random request sequences.

use std::{cell::RefCell, collections::HashMap};

use ledger_core::{Decision, Error, Event, State, decide, execute};
use ledger_testkit::{Model, Outcome, requests};
use proptest::{prelude::*, strategy::ValueTree, test_runner::TestRunner};

#[test]
fn rust_and_lean_agree() {
    let model = RefCell::new(Model::start());
    proptest!(|(requests in requests())| {
        let mut model = model.borrow_mut();
        model.reset();
        let mut state = State::default();
        for (step, request) in requests.iter().enumerate() {
            let result = execute(&mut state, request);
            let rust = Outcome::new(result, &state);
            prop_assert_eq!(rust, model.execute(request), "Rust, then Lean, at step {}", step);
        }
    });
}

/// Without this, the comparison could pass because it never reaches a rule.
#[test]
fn random_requests_reach_every_result() {
    let mut counts: HashMap<String, usize> = HashMap::new();
    let mut runner = TestRunner::deterministic();
    for _ in 0..256 {
        let requests = requests().new_tree(&mut runner).unwrap().current();
        let mut state = State::default();
        for request in &requests {
            // Which rule answered this request.
            let name = match decide(&state, request) {
                Ok(Decision::Replay(_)) => "Replay".to_owned(),
                Ok(Decision::New(Event::AccountOpened { .. })) => "Opened".to_owned(),
                Ok(Decision::New(Event::TransferPosted { transfer, .. })) => {
                    if transfer.reverses.is_some() {
                        "Reversed"
                    } else {
                        "Sent"
                    }
                    .to_owned()
                }
                Err(error) => format!("{error:?}"),
            };
            *counts.entry(name).or_default() += 1;
            let _ = execute(&mut state, request);
        }
    }
    let errors = [
        Error::Forbidden,
        Error::KeyConflict,
        Error::AmountNotPositive,
        Error::SameAccount,
        Error::AccountNotFound,
        Error::CurrencyMismatch,
        Error::TransferNotFound,
        Error::IsReversal,
        Error::AlreadyReversed,
        Error::InsufficientFunds,
        Error::Overflow,
    ];
    let expected = ["Replay", "Opened", "Sent", "Reversed"].map(str::to_owned);
    for name in errors
        .map(|error| format!("{error:?}"))
        .iter()
        .chain(&expected)
    {
        let count = counts.get(name).copied().unwrap_or(0);
        assert!(count >= 20, "{name} was reached {count} times: {counts:?}");
    }
}
