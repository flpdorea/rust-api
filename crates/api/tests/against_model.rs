//! Compares the whole server, from HTTP to SQLite, with the Lean model.

#![allow(clippy::unwrap_used)] // Clippy sees the helpers here as normal code.

use std::{cell::RefCell, collections::HashMap, sync::Arc};

use axum::{
    Router,
    body::{Body, to_bytes},
    http::{Request as HttpRequest, header::AUTHORIZATION},
};
use ledger_api::{build_app, create_token};
use ledger_core::{
    Account, AccountKind, Actor, Command, Error, Event, OperatorId, Request, RequestedKind,
    Transfer, UserId,
};
use ledger_store::Store;
use ledger_testkit::{Model, Outcome, config, requests};
use proptest::prelude::*;
use serde_json::{Value, json};
use tempfile::TempDir;
use tokio::runtime::Runtime;
use tower::ServiceExt;

/// The same test several times, because the test runner runs tests in parallel.
/// Each one tries other random sequences.
macro_rules! server_and_model_agree {
    ($($name:ident)*) => {
        proptest! {
            #![proptest_config(config(12))]
            $(
                #[test]
                fn $name(requests in requests()) {
                    compare(&requests)?;
                }
            )*
        }
    };
}

server_and_model_agree!(agree_1 agree_2 agree_3 agree_4);

fn compare(requests: &[Request]) -> Result<(), TestCaseError> {
    thread_local! {
        static MODEL: RefCell<Model> = RefCell::new(Model::start());
        static RUNTIME: Runtime = Runtime::new().unwrap();
    }
    let expected: Vec<Outcome> = MODEL.with_borrow_mut(|model| {
        model.reset();
        requests
            .iter()
            .map(|request| model.execute(request))
            .collect()
    });
    RUNTIME.with(|runtime| runtime.block_on(compare_server(requests, &expected)))
}

async fn compare_server(requests: &[Request], expected: &[Outcome]) -> Result<(), TestCaseError> {
    let server = Server::new();
    for (step, (request, expected)) in requests.iter().zip(expected).enumerate() {
        let answer = server.run(request).await;
        let expected = expected_answer(&expected.result);
        prop_assert_eq!(answer, expected, "server, then model, at step {}", step);
    }
    let Some(last) = expected.last() else {
        return Ok(());
    };
    for (id, account) in last.accounts.iter().enumerate() {
        let path = format!("/accounts/{id}");
        for (actor, token) in &server.tokens {
            let answer = server.get(token, &path).await;
            let expected = if can_see(*actor, account) {
                (200, expected_account(id, account))
            } else {
                (404, json!({ "error": "accountNotFound" }))
            };
            prop_assert_eq!(answer, expected);
        }
        let history = server.history(id).await;
        prop_assert_eq!(history, expected_history(id, &last.transfers));
    }
    // The model has no account after the last one, and neither may the server.
    let path = format!("/accounts/{}", last.accounts.len());
    prop_assert_eq!(server.get(server.operator(), &path).await.0, 404);
    Ok(())
}

struct Server {
    app: Router,
    tokens: HashMap<Actor, String>,
    _folder: TempDir,
}

impl Server {
    fn new() -> Self {
        let folder = TempDir::new().unwrap();
        let store = Arc::new(Store::open(&folder.path().join("ledger.db")).unwrap());
        // Every actor that `requests` uses.
        let users = (0..3).map(|id| Actor::User(UserId(id)));
        let operators = (0..2).map(|id| Actor::Operator(OperatorId(id)));
        let tokens = users
            .chain(operators)
            .map(|actor| (actor, create_token(&store, actor).unwrap()))
            .collect();
        Self {
            app: build_app(store),
            tokens,
            _folder: folder,
        }
    }

    fn operator(&self) -> &str {
        &self.tokens[&Actor::Operator(OperatorId(0))]
    }

    async fn run(&self, request: &Request) -> (u16, Value) {
        let (path, body) = match &request.command {
            Command::OpenAccount { kind, currency } => {
                let kind = match kind {
                    RequestedKind::Customer => "customer",
                    RequestedKind::System => "system",
                };
                let body = json!({ "kind": kind, "currency": currency.as_str() });
                ("/accounts".to_owned(), body)
            }
            Command::PostTransfer {
                source,
                destination,
                amount,
            } => {
                let body = json!({
                    "source": source.0, "destination": destination.0, "amount": amount,
                });
                ("/transfers".to_owned(), body)
            }
            Command::ReverseTransfer { transfer } => {
                (format!("/transfers/{transfer}/reversal"), Value::Null)
            }
        };
        let request = HttpRequest::post(path)
            .header(
                AUTHORIZATION,
                format!("Bearer {}", self.tokens[&request.actor]),
            )
            .header("idempotency-key", request.key.as_str())
            .header("content-type", "application/json")
            .body(Body::from(body.to_string()));
        self.send(request.unwrap()).await
    }

    async fn get(&self, token: &str, path: &str) -> (u16, Value) {
        let request = HttpRequest::get(path)
            .header(AUTHORIZATION, format!("Bearer {token}"))
            .body(Body::empty());
        self.send(request.unwrap()).await
    }

    async fn send(&self, request: HttpRequest<Body>) -> (u16, Value) {
        let response = self.app.clone().oneshot(request).await.unwrap();
        let status = response.status().as_u16();
        let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        (status, serde_json::from_slice(&body).unwrap())
    }

    /// All entries of an account, read in small pages.
    async fn history(&self, account: usize) -> Vec<Value> {
        let mut entries = Vec::new();
        let mut after = String::new();
        loop {
            let path = format!("/accounts/{account}/entries?limit=3{after}");
            let (status, page) = self.get(self.operator(), &path).await;
            assert_eq!(status, 200, "{page}");
            entries.extend(page["entries"].as_array().unwrap().iter().cloned());
            match page.get("next") {
                Some(next) => after = format!("&after={next}"),
                None => return entries,
            }
        }
    }
}

fn can_see(actor: Actor, account: &Account) -> bool {
    match actor {
        Actor::User(id) => account.kind == AccountKind::Customer(id),
        Actor::Operator(_) => true,
    }
}

fn expected_answer(result: &Result<Event, Error>) -> (u16, Value) {
    match result {
        Ok(Event::AccountOpened { id, kind, currency }) => {
            let account = Account {
                kind: *kind,
                currency: currency.clone(),
                balance: 0,
            };
            let mut body = expected_account(id.0 as usize, &account);
            body.as_object_mut().unwrap().remove("balance");
            (201, body)
        }
        Ok(Event::TransferPosted { id, transfer }) => {
            let body = json!({
                "id": id.0,
                "source": transfer.source.0,
                "destination": transfer.destination.0,
                "amount": transfer.amount,
                "reverses": transfer.reverses.map(|id| id.0),
            });
            (201, body)
        }
        // Written out again on purpose, to check the server's own table.
        Err(error) => {
            let (status, code) = match error {
                Error::Forbidden => (403, "forbidden"),
                Error::KeyConflict => (409, "keyConflict"),
                Error::AmountNotPositive => (422, "amountNotPositive"),
                Error::SameAccount => (422, "sameAccount"),
                Error::AccountNotFound => (404, "accountNotFound"),
                Error::CurrencyMismatch => (422, "currencyMismatch"),
                Error::TransferNotFound => (404, "transferNotFound"),
                Error::IsReversal => (409, "isReversal"),
                Error::AlreadyReversed => (409, "alreadyReversed"),
                Error::InsufficientFunds => (422, "insufficientFunds"),
                Error::Overflow => (422, "overflow"),
            };
            (status, json!({ "error": code }))
        }
    }
}

fn expected_account(id: usize, account: &Account) -> Value {
    let currency = account.currency.as_str();
    let balance = account.balance;
    match account.kind {
        AccountKind::Customer(owner) => json!({
            "id": id, "kind": "customer", "owner": owner.0,
            "currency": currency, "balance": balance,
        }),
        AccountKind::System => json!({
            "id": id, "kind": "system", "currency": currency, "balance": balance,
        }),
    }
}

fn expected_history(account: usize, transfers: &[Transfer]) -> Vec<Value> {
    let entry = |(id, transfer): (usize, &Transfer)| {
        let amount = if transfer.source.0 as usize == account {
            -transfer.amount
        } else if transfer.destination.0 as usize == account {
            transfer.amount
        } else {
            return None;
        };
        let reverses = transfer.reverses.map(|id| id.0);
        Some(json!({ "transfer": id, "amount": amount, "reverses": reverses }))
    };
    transfers.iter().enumerate().filter_map(entry).collect()
}
