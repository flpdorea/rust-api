use std::sync::Arc;

use axum::{
    Json,
    extract::{FromRequest, FromRequestParts, Path, Request, rejection::JsonRejection},
    http::{HeaderName, StatusCode, request::Parts},
    response::{IntoResponse, Response},
};
use ledger_core::{Actor, Command, Decision, Event, IdempotencyKey};
use ledger_store::Store;
use serde::{Serialize, de::DeserializeOwned};

use crate::{accounts::AccountBody, error::ApiError, transfers::TransferBody};

const REPLAYED: HeaderName = HeaderName::from_static("idempotency-replayed");

/// Runs a store call on a thread where blocking is allowed.
pub async fn blocking<T, E>(
    store: &Arc<Store>,
    call: impl FnOnce(&Store) -> Result<T, E> + Send + 'static,
) -> Result<T, ApiError>
where
    T: Send + 'static,
    E: Into<ApiError> + Send + 'static,
{
    let store = Arc::clone(store);
    match tokio::task::spawn_blocking(move || call(&store)).await {
        Ok(result) => result.map_err(Into::into),
        Err(error) => {
            tracing::error!(%error, "a store call panicked");
            Err(ApiError::Internal)
        }
    }
}

/// What a command created.
#[derive(Serialize)]
#[serde(untagged)]
enum EventBody {
    Account(AccountBody),
    Transfer(TransferBody),
}

impl From<Event> for EventBody {
    fn from(event: Event) -> Self {
        match event {
            Event::AccountOpened { id, kind, currency } => {
                Self::Account(AccountBody::new(id, kind, &currency, None))
            }
            Event::TransferPosted { id, transfer } => {
                Self::Transfer(TransferBody::new(id, &transfer))
            }
        }
    }
}

/// Runs a command and answers with what it did.
///
/// A retry gets the first answer again, marked with a header.
pub async fn run(
    store: &Arc<Store>,
    actor: Actor,
    key: IdempotencyKey,
    command: Command,
) -> Result<Response, ApiError> {
    let request = ledger_core::Request {
        actor,
        key,
        command,
    };
    let created = |event: Event| (StatusCode::CREATED, Json(EventBody::from(event)));
    Ok(
        match blocking(store, move |store| store.execute(&request)).await? {
            Decision::New(event) => created(event).into_response(),
            Decision::Replay(event) => ([(REPLAYED, "true")], created(event)).into_response(),
        },
    )
}

/// The `Idempotency-Key` header, which every command needs.
pub struct Key(pub IdempotencyKey);

impl<S: Sync> FromRequestParts<S> for Key {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, _: &S) -> Result<Self, Self::Rejection> {
        parts
            .headers
            .get("idempotency-key")
            .and_then(|value| value.to_str().ok())
            .and_then(|value| IdempotencyKey::parse(value).ok())
            .map(Self)
            .ok_or_else(|| {
                ApiError::Invalid(
                    "the Idempotency-Key header must have 1 to 255 visible ASCII characters".into(),
                )
            })
    }
}

/// A JSON body, with failures in this API's error format.
pub struct Body<T>(pub T);

impl<T: DeserializeOwned, S: Send + Sync> FromRequest<S> for Body<T> {
    type Rejection = ApiError;

    async fn from_request(request: Request, state: &S) -> Result<Self, Self::Rejection> {
        let body: Result<Json<T>, JsonRejection> = Json::from_request(request, state).await;
        match body {
            Ok(Json(body)) => Ok(Self(body)),
            Err(rejection) => Err(ApiError::Invalid(rejection.body_text())),
        }
    }
}

/// The number in the path, or `None` when it cannot be one that exists.
pub struct Id(pub Option<u32>);

impl<S: Send + Sync> FromRequestParts<S> for Id {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Self::Rejection> {
        let id: Result<Path<u32>, _> = Path::from_request_parts(parts, state).await;
        Ok(Self(id.ok().map(|Path(id)| id)))
    }
}
