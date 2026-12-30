//! Compares the Rust core with the Lean model on random request sequences.

use std::{cell::RefCell, collections::HashMap};

use ledger_core::{AccountId, Command, Decision, Error, Event, Request, State, decide, execute};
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
fn random_requests_reach_every_case() {
    let mut counts: HashMap<String, usize> = HashMap::new();
    let mut runner = TestRunner::deterministic();
    for _ in 0..256 {
        let requests = requests().new_tree(&mut runner).unwrap().current();
        let mut state = State::default();
        for request in &requests {
            for case in cases(&state, request) {
                *counts.entry(case).or_default() += 1;
            }
            let _ = execute(&mut state, request);
        }
    }
    let expected = [
        "Forbidden",
        "KeyConflict",
        "KeyConflict, only the amount differs",
        "AmountNotPositive",
        "SameAccount",
        "AccountNotFound",
        "CurrencyMismatch",
        "TransferNotFound",
        "IsReversal",
        "AlreadyReversed",
        "InsufficientFunds",
        "Overflow of the source",
        "Overflow of the destination",
        "Overflow in a reversal",
        "Replay",
        "Opened",
        "Sent",
        "Sent, down to the smallest balance",
        "Sent, up to the largest balance",
        "Reversed",
    ];
    let rare: Vec<_> = expected
        .iter()
        .filter(|case| counts.get(**case).copied().unwrap_or(0) < 10)
        .collect();
    assert!(rare.is_empty(), "too rare: {rare:?} in {counts:#?}");
}

/// Names the cases that a request is an example of.
fn cases(state: &State, request: &Request) -> Vec<String> {
    let balance = |id: &AccountId| state.accounts[id].balance;
    let mut cases = Vec::new();
    match (decide(state, request), &request.command) {
        (Ok(Decision::Replay(_)), _) => cases.push("Replay"),
        (Ok(Decision::New(Event::AccountOpened { .. })), _) => cases.push("Opened"),
        (Ok(Decision::New(Event::TransferPosted { transfer, .. })), _) => {
            if transfer.reverses.is_some() {
                cases.push("Reversed");
            } else {
                cases.push("Sent");
                if balance(&transfer.source) - transfer.amount == i64::MIN {
                    cases.push("Sent, down to the smallest balance");
                }
                if balance(&transfer.destination) + transfer.amount == i64::MAX {
                    cases.push("Sent, up to the largest balance");
                }
            }
        }
        (Err(Error::Overflow), Command::ReverseTransfer { .. }) => {
            cases.push("Overflow in a reversal");
        }
        (Err(Error::Overflow), Command::PostTransfer { source, amount, .. }) => {
            if balance(source).checked_sub(*amount).is_none() {
                cases.push("Overflow of the source");
            } else {
                cases.push("Overflow of the destination");
            }
        }
        (Err(Error::KeyConflict), command) => {
            cases.push("KeyConflict");
            let record = &state.records[&(request.actor, request.key.clone())];
            if let (
                Command::PostTransfer {
                    source: a,
                    destination: b,
                    ..
                },
                Command::PostTransfer {
                    source: c,
                    destination: d,
                    ..
                },
            ) = (&record.command, command)
                && (a, b) == (c, d)
            {
                cases.push("KeyConflict, only the amount differs");
            }
        }
        (Err(error), _) => return vec![format!("{error:?}")],
    }
    cases.into_iter().map(str::to_owned).collect()
}
