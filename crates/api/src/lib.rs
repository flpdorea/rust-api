//! The HTTP shell around the ledger. `docs/api.md` describes it for callers.

mod accounts;
mod auth;
mod error;
mod extract;
mod transfers;

use std::sync::Arc;

use axum::{
    Router,
    routing::{get, post},
};
use ledger_store::Store;

pub use auth::create_token;
use error::ApiError;

/// Builds the router. The server and the tests both use it.
pub fn build_app(store: Arc<Store>) -> Router {
    Router::new()
        .route("/health", get(|| async { "ok" }))
        .route("/accounts", post(accounts::open))
        .route("/accounts/{id}", get(accounts::show))
        .route("/accounts/{id}/entries", get(accounts::entries))
        .route("/transfers", post(transfers::post))
        .route("/transfers/{id}/reversal", post(transfers::reverse))
        .fallback(|| async { ApiError::NotFound })
        .method_not_allowed_fallback(|| async { ApiError::MethodNotAllowed })
        .with_state(store)
}
