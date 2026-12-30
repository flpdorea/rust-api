use axum::{
    Json,
    http::{HeaderValue, StatusCode, header::WWW_AUTHENTICATE},
    response::{IntoResponse, Response},
};
use ledger_core::Error;
use ledger_store::{ExecuteError, StoreError};
use serde::Serialize;

/// Every way a request can fail, as callers see it.
#[derive(Debug)]
pub enum ApiError {
    Unauthorized,
    /// The request is not well formed. The text says what is wrong with it.
    Invalid(String),
    Rejected(Error),
    NotFound,
    MethodNotAllowed,
    Internal,
}

#[derive(Serialize)]
struct ErrorBody {
    error: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    detail: Option<String>,
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let (status, error, detail) = match self {
            Self::Unauthorized => (StatusCode::UNAUTHORIZED, "unauthorized", None),
            Self::Invalid(detail) => (StatusCode::BAD_REQUEST, "invalidRequest", Some(detail)),
            Self::Rejected(error) => {
                let (status, code) = describe(error);
                (status, code, None)
            }
            Self::NotFound => (StatusCode::NOT_FOUND, "notFound", None),
            Self::MethodNotAllowed => (StatusCode::METHOD_NOT_ALLOWED, "methodNotAllowed", None),
            Self::Internal => (StatusCode::INTERNAL_SERVER_ERROR, "internal", None),
        };
        let mut response = (status, Json(ErrorBody { error, detail })).into_response();
        if status == StatusCode::UNAUTHORIZED {
            response
                .headers_mut()
                .insert(WWW_AUTHENTICATE, HeaderValue::from_static("Bearer"));
        }
        response
    }
}

fn describe(error: Error) -> (StatusCode, &'static str) {
    match error {
        Error::Forbidden => (StatusCode::FORBIDDEN, "forbidden"),
        Error::AccountNotFound => (StatusCode::NOT_FOUND, "accountNotFound"),
        Error::TransferNotFound => (StatusCode::NOT_FOUND, "transferNotFound"),
        Error::KeyConflict => (StatusCode::CONFLICT, "keyConflict"),
        Error::AlreadyReversed => (StatusCode::CONFLICT, "alreadyReversed"),
        Error::IsReversal => (StatusCode::CONFLICT, "isReversal"),
        Error::AmountNotPositive => (StatusCode::UNPROCESSABLE_ENTITY, "amountNotPositive"),
        Error::SameAccount => (StatusCode::UNPROCESSABLE_ENTITY, "sameAccount"),
        Error::CurrencyMismatch => (StatusCode::UNPROCESSABLE_ENTITY, "currencyMismatch"),
        Error::InsufficientFunds => (StatusCode::UNPROCESSABLE_ENTITY, "insufficientFunds"),
        Error::Overflow => (StatusCode::UNPROCESSABLE_ENTITY, "overflow"),
    }
}

impl From<StoreError> for ApiError {
    fn from(error: StoreError) -> Self {
        // Callers must not see details of the storage.
        tracing::error!(%error, "the store failed");
        Self::Internal
    }
}

impl From<ExecuteError> for ApiError {
    fn from(error: ExecuteError) -> Self {
        match error {
            ExecuteError::Rejected(error) => Self::Rejected(error),
            ExecuteError::Store(error) => error.into(),
        }
    }
}
