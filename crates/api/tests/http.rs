//! Tests the API through its router, with a real file.

#![allow(clippy::unwrap_used)] // Clippy sees the helpers here as normal code.

use std::sync::Arc;

use axum::{
    Router,
    body::{Body, to_bytes},
    http::{HeaderMap, Method, Request, header::AUTHORIZATION},
};
use ledger_api::{build_app, create_token};
use ledger_core::{Actor, OperatorId, UserId};
use ledger_store::Store;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tempfile::TempDir;
use tower::ServiceExt;

struct Api {
    app: Router,
    bank: String,
    ana: String,
    bob: String,
    _folder: TempDir,
}

impl Api {
    fn new() -> Self {
        let folder = TempDir::new().unwrap();
        let store = Arc::new(Store::open(&folder.path().join("ledger.db")).unwrap());
        let token = |actor| create_token(&store, actor).unwrap();
        Self {
            bank: token(Actor::Operator(OperatorId(1))),
            ana: token(Actor::User(UserId(1))),
            bob: token(Actor::User(UserId(2))),
            app: build_app(store),
            _folder: folder,
        }
    }

    /// Account 0 is the bank's, 1 is Ana's with 100, 2 is Bob's.
    async fn with_accounts() -> Self {
        let api = Self::new();
        let system = json!({ "kind": "system", "currency": "EUR" });
        let customer = json!({ "kind": "customer", "currency": "EUR" });
        api.post(&api.bank, "a", "/accounts", &system).await;
        api.post(&api.ana, "a", "/accounts", &customer).await;
        api.post(&api.bob, "a", "/accounts", &customer).await;
        let deposit = api
            .post(&api.bank, "b", "/transfers", &transfer(0, 1, 100))
            .await;
        assert_eq!(deposit.0, 201);
        api
    }

    async fn send(&self, request: Request<Body>) -> (u16, HeaderMap, Value) {
        let response = self.app.clone().oneshot(request).await.unwrap();
        let (status, headers) = (response.status().as_u16(), response.headers().clone());
        let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        (status, headers, serde_json::from_slice(&body).unwrap())
    }

    async fn post(&self, token: &str, key: &str, path: &str, body: &Value) -> (u16, Value) {
        let request = post(token, path)
            .header("idempotency-key", key)
            .body(Body::from(body.to_string()));
        let (status, _, body) = self.send(request.unwrap()).await;
        (status, body)
    }

    async fn get(&self, token: &str, path: &str) -> (u16, Value) {
        let request = Request::get(path).header(AUTHORIZATION, format!("Bearer {token}"));
        let (status, _, body) = self.send(request.body(Body::empty()).unwrap()).await;
        (status, body)
    }
}

fn post(token: &str, path: &str) -> axum::http::request::Builder {
    Request::post(path)
        .header(AUTHORIZATION, format!("Bearer {token}"))
        .header("content-type", "application/json")
}

fn transfer(source: u32, destination: u32, amount: i64) -> Value {
    json!({ "source": source, "destination": destination, "amount": amount })
}

fn error(code: &str) -> Value {
    json!({ "error": code })
}

#[tokio::test]
async fn money_moves_and_comes_back() {
    let api = Api::with_accounts().await;
    let paid = api
        .post(&api.ana, "pay", "/transfers", &transfer(1, 2, 30))
        .await;
    let expected =
        json!({ "id": 1, "source": 1, "destination": 2, "amount": 30, "reverses": null });
    assert_eq!(paid, (201, expected));

    let undone = api
        .post(&api.bank, "undo", "/transfers/1/reversal", &Value::Null)
        .await;
    let expected = json!({ "id": 2, "source": 2, "destination": 1, "amount": 30, "reverses": 1 });
    assert_eq!(undone, (201, expected));

    let account = json!({
        "id": 1, "kind": "customer", "owner": 1, "currency": "EUR", "balance": 100,
    });
    assert_eq!(api.get(&api.ana, "/accounts/1").await, (200, account));
    let system = json!({ "id": 0, "kind": "system", "currency": "EUR", "balance": -100 });
    assert_eq!(api.get(&api.bank, "/accounts/0").await, (200, system));
}

#[tokio::test]
async fn history_is_paged() {
    let api = Api::with_accounts().await;
    api.post(&api.ana, "pay", "/transfers", &transfer(1, 2, 30))
        .await;
    let first = json!({
        "entries": [{ "transfer": 0, "amount": 100, "reverses": null }], "next": 0,
    });
    let second = json!({ "entries": [{ "transfer": 1, "amount": -30, "reverses": null }] });
    let path = "/accounts/1/entries?limit=1";
    assert_eq!(api.get(&api.ana, path).await, (200, first));
    let path = "/accounts/1/entries?limit=1&after=0";
    assert_eq!(api.get(&api.ana, path).await, (200, second));
    for query in ["limit=0", "limit=201", "limit=x", "after=-1", "page=2"] {
        let (status, body) = api
            .get(&api.ana, &format!("/accounts/1/entries?{query}"))
            .await;
        assert_eq!(
            (status, &body["error"]),
            (400, &json!("invalidRequest")),
            "{query}"
        );
    }
}

#[tokio::test]
async fn a_retry_gets_the_first_answer() {
    let api = Api::with_accounts().await;
    let request = || {
        post(&api.ana, "/transfers")
            .header("idempotency-key", "pay")
            .body(Body::from(transfer(1, 2, 30).to_string()))
            .unwrap()
    };
    let (status, headers, first) = api.send(request()).await;
    assert_eq!(
        (status, headers.contains_key("idempotency-replayed")),
        (201, false)
    );
    let (status, headers, second) = api.send(request()).await;
    assert_eq!((status, &second), (201, &first));
    assert_eq!(headers["idempotency-replayed"], "true");
    assert_eq!(api.get(&api.ana, "/accounts/1").await.1["balance"], 70);
}

#[tokio::test]
async fn every_request_needs_a_valid_token() {
    let api = Api::with_accounts().await;
    let requests = [
        (Method::POST, "/accounts"),
        (Method::GET, "/accounts/1"),
        (Method::GET, "/accounts/1/entries"),
        (Method::POST, "/transfers"),
        (Method::POST, "/transfers/0/reversal"),
    ];
    let wrong = format!("Bearer {}", "0".repeat(64));
    let no_scheme = api.ana.clone();
    let basic = format!("Basic {}", api.ana);
    let headers = [
        None,
        Some(""),
        Some("Bearer"),
        Some("Bearer "),
        Some(&wrong),
    ];
    let headers = headers
        .into_iter()
        .chain([Some(no_scheme.as_str()), Some(&basic)]);
    for authorization in headers {
        for (method, path) in &requests {
            let mut request = Request::builder().method(method).uri(*path);
            if let Some(value) = authorization {
                request = request.header(AUTHORIZATION, value);
            }
            let (status, headers, body) = api.send(request.body(Body::empty()).unwrap()).await;
            assert_eq!((status, body), (401, error("unauthorized")), "{path}");
            assert_eq!(headers["www-authenticate"], "Bearer");
        }
    }
}

#[tokio::test]
async fn other_accounts_look_missing() {
    let api = Api::with_accounts().await;
    let missing = (404, error("accountNotFound"));
    // Someone else's, the bank's, and three that cannot exist.
    for id in ["1", "0", "9", "99999999999", "x"] {
        for path in [format!("/accounts/{id}"), format!("/accounts/{id}/entries")] {
            assert_eq!(api.get(&api.bob, &path).await, missing, "{path}");
        }
    }
    for (source, destination, amount) in [(1, 2, 5), (1, 2, 500), (2, 0, 5), (9, 2, 5)] {
        let body = transfer(source, destination, amount);
        let answer = api.post(&api.bob, "steal", "/transfers", &body).await;
        assert_eq!(answer, missing, "{body}");
    }
}

#[tokio::test]
async fn rejections_have_their_documented_status() {
    let api = Api::with_accounts().await;
    let dollars = json!({ "kind": "customer", "currency": "USD" });
    api.post(&api.ana, "c", "/accounts", &dollars).await;
    api.post(&api.bank, "d", "/transfers/0/reversal", &Value::Null)
        .await;
    api.post(&api.bank, "e", "/transfers", &transfer(0, 1, i64::MAX - 5))
        .await;

    let cases = [
        (
            &api.ana,
            "/transfers",
            transfer(1, 2, 0),
            422,
            "amountNotPositive",
        ),
        (
            &api.ana,
            "/transfers",
            transfer(1, 1, 5),
            422,
            "sameAccount",
        ),
        (
            &api.ana,
            "/transfers",
            transfer(1, 3, 5),
            422,
            "currencyMismatch",
        ),
        (
            &api.bob,
            "/transfers",
            transfer(2, 1, 5),
            422,
            "insufficientFunds",
        ),
        (&api.bank, "/transfers", transfer(0, 1, 6), 422, "overflow"),
        (&api.bank, "/transfers", transfer(1, 2, 5), 403, "forbidden"),
        (
            &api.ana,
            "/transfers/0/reversal",
            Value::Null,
            403,
            "forbidden",
        ),
        (
            &api.ana,
            "/transfers/x/reversal",
            Value::Null,
            403,
            "forbidden",
        ),
        (
            &api.bank,
            "/transfers/9/reversal",
            Value::Null,
            404,
            "transferNotFound",
        ),
        (
            &api.bank,
            "/transfers/x/reversal",
            Value::Null,
            404,
            "transferNotFound",
        ),
        (
            &api.bank,
            "/transfers/0/reversal",
            Value::Null,
            409,
            "alreadyReversed",
        ),
        (
            &api.bank,
            "/transfers/1/reversal",
            Value::Null,
            409,
            "isReversal",
        ),
    ];
    for (token, path, body, status, code) in cases {
        let answer = api.post(token, "case", path, &body).await;
        assert_eq!(answer, (status, error(code)), "{path} {body}");
    }
    // Key "a" opened Ana's account.
    let conflict = api
        .post(&api.ana, "a", "/transfers", &transfer(1, 2, 5))
        .await;
    assert_eq!(conflict, (409, error("keyConflict")));
}

#[tokio::test]
async fn malformed_requests_are_explained() {
    let api = Api::with_accounts().await;
    let bodies = [
        ("/accounts", r#"{"kind":"customer","currency":"eur"}"#),
        ("/accounts", r#"{"kind":"other","currency":"EUR"}"#),
        ("/accounts", r#"{"kind":"customer"}"#),
        (
            "/accounts",
            r#"{"kind":"customer","currency":"EUR","owner":2}"#,
        ),
        ("/transfers", r#"{"source":1,"destination":2,"amount":1.5}"#),
        ("/transfers", r#"{"source":1,"destination":2,"amount":"5"}"#),
        (
            "/transfers",
            r#"{"source":1,"destination":2,"amount":9223372036854775808}"#,
        ),
        ("/transfers", r#"{"source":-1,"destination":2,"amount":5}"#),
        ("/transfers", "{"),
        ("/transfers", ""),
    ];
    for (path, body) in bodies {
        let request = post(&api.ana, path).header("idempotency-key", "bad");
        let (status, _, answer) = api.send(request.body(Body::from(body)).unwrap()).await;
        assert_eq!(
            (status, &answer["error"]),
            (400, &json!("invalidRequest")),
            "{body}"
        );
        assert!(answer["detail"].is_string());
    }

    let no_key = post(&api.ana, "/transfers").body(Body::from(transfer(1, 2, 5).to_string()));
    let (status, _, answer) = api.send(no_key.unwrap()).await;
    assert_eq!((status, &answer["error"]), (400, &json!("invalidRequest")));
    assert_eq!(api.get(&api.ana, "/accounts/1").await.1["balance"], 100);
}

#[tokio::test]
async fn unknown_paths_and_methods_are_explained() {
    let api = Api::new();
    assert_eq!(api.get(&api.ana, "/nope").await, (404, error("notFound")));
    let request = Request::delete("/accounts/1").body(Body::empty()).unwrap();
    let (status, headers, body) = api.send(request).await;
    assert_eq!((status, body), (405, error("methodNotAllowed")));
    assert_eq!(headers["allow"], "GET,HEAD");
}

#[test]
fn only_the_hash_of_a_token_is_stored() {
    let folder = TempDir::new().unwrap();
    let store = Store::open(&folder.path().join("ledger.db")).unwrap();
    let ana = Actor::User(UserId(1));
    let token = create_token(&store, ana).unwrap();
    let hash = Sha256::digest(&token);
    assert_eq!(store.actor_for_token(&hash.into()).unwrap(), Some(ana));

    let secret: Vec<u8> = (0..token.len())
        .step_by(2)
        .map(|at| u8::from_str_radix(&token[at..at + 2], 16).unwrap())
        .collect();
    let mut stored = Vec::new();
    for file in folder.path().read_dir().unwrap() {
        stored.extend(std::fs::read(file.unwrap().path()).unwrap());
    }
    let contains = |bytes: &[u8]| stored.windows(bytes.len()).any(|part| part == bytes);
    assert!(contains(&hash));
    assert!(!contains(token.as_bytes()));
    assert!(!contains(&secret));
}
