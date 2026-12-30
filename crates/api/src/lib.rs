//! The HTTP shell around the ledger core.

use axum::{Router, routing::get};

/// Builds the router. The server and the tests both use it.
pub fn build_app() -> Router {
    Router::new().route("/health", get(|| async { "ok" }))
}

#[cfg(test)]
mod tests {
    use axum::{
        body::{Body, to_bytes},
        http::{Request, StatusCode},
    };
    use tower::ServiceExt;

    use super::build_app;

    #[tokio::test]
    async fn health_returns_ok() {
        let request = Request::get("/health").body(Body::empty()).unwrap();
        let response = build_app().oneshot(request).await.unwrap();
        assert_eq!(response.status(), StatusCode::OK);

        let body = to_bytes(response.into_body(), 1024).await.unwrap();
        assert_eq!(&body[..], b"ok");
    }
}
