use std::sync::Arc;

use axum::{
    extract::FromRequestParts,
    http::{header::AUTHORIZATION, request::Parts},
};
use ledger_core::Actor;
use ledger_store::{Store, StoreError, TokenHash};
use sha2::{Digest, Sha256};

use crate::{error::ApiError, extract::blocking};

/// Creates a token that lets its holder act as `actor`.
///
/// This is the only time the token is visible: the store keeps its hash.
pub fn create_token(store: &Store, actor: Actor) -> Result<String, StoreError> {
    let mut secret = [0; 32];
    getrandom::fill(&mut secret).expect("the operating system provides randomness");
    let token: String = secret.iter().map(|byte| format!("{byte:02x}")).collect();
    store.add_token(&hash(&token), actor)?;
    Ok(token)
}

// A fast hash is enough, because tokens are random and too long to guess.
fn hash(token: &str) -> TokenHash {
    Sha256::digest(token).into()
}

/// Whoever the request's bearer token belongs to.
pub struct Caller(pub Actor);

impl FromRequestParts<Arc<Store>> for Caller {
    type Rejection = ApiError;

    async fn from_request_parts(
        parts: &mut Parts,
        store: &Arc<Store>,
    ) -> Result<Self, Self::Rejection> {
        let token = parts
            .headers
            .get(AUTHORIZATION)
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.split_once(' '))
            .filter(|(scheme, _)| scheme.eq_ignore_ascii_case("bearer"))
            .map(|(_, token)| hash(token.trim()))
            .ok_or(ApiError::Unauthorized)?;
        let actor = blocking(store, move |store| store.actor_for_token(&token)).await?;
        actor.map(Self).ok_or(ApiError::Unauthorized)
    }
}
