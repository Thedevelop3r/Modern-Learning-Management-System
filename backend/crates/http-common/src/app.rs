//! Assembles a service's router with shared routes and middleware.

use axum::extract::FromRef;
use axum::http::StatusCode;
use axum::http::header::HeaderName;
use axum::response::Html;
use axum::routing::get;
use axum::{Json, Router};
use mlms_config::HttpSettings;
use sqlx::PgPool;
use tower::ServiceBuilder;
use tower_http::catch_panic::CatchPanicLayer;
use tower_http::compression::CompressionLayer;
use tower_http::cors::CorsLayer;
use tower_http::request_id::{MakeRequestUuid, PropagateRequestIdLayer, SetRequestIdLayer};
use tower_http::timeout::TimeoutLayer;
use tower_http::trace::TraceLayer;
use utoipa::openapi::OpenApi;
use utoipa_axum::router::OpenApiRouter;

use crate::{health, rate_limit};

const REQUEST_ID_HEADER: HeaderName = HeaderName::from_static("x-request-id");

/// Interactive API reference: Scalar's page shell, reading `/openapi.json`.
/// The script is pinned to one published version.
const DOCS_PAGE: &str = r#"<!doctype html>
<html>
<head>
  <title>API reference</title>
  <meta charset="utf-8">
  <meta name="viewport" content="width=device-width, initial-scale=1">
</head>
<body>
  <script id="api-reference" data-url="/openapi.json"></script>
  <script src="https://cdn.jsdelivr.net/npm/@scalar/api-reference@1.76.4"></script>
</body>
</html>
"#;

/// Builds the full application router for a service:
///
/// - the service's own `routes`, plus shared health endpoints;
/// - the OpenAPI document at `/openapi.json` and interactive docs at `/docs`;
/// - request ids, tracing, timeouts, compression and panic recovery;
/// - the client address for rate limits (see [`crate::rate_limit`]);
/// - permissive CORS when `http.permissive_cors` is set (local development only;
///   in deployed environments the app and API share an origin).
///
/// `state` is the service's app state; it must expose the control database
/// pool (via `FromRef`) for the readiness probe.
pub fn build_app<S>(
    openapi: OpenApi,
    routes: OpenApiRouter<S>,
    state: S,
    http: &HttpSettings,
) -> Router
where
    S: Clone + Send + Sync + 'static,
    PgPool: FromRef<S>,
{
    let (router, api) = OpenApiRouter::with_openapi(openapi)
        .merge(health::routes())
        .merge(routes)
        .split_for_parts();

    let spec = api;
    let trusted_proxy_hops = http.trusted_proxy_hops;
    let router = router
        .route("/openapi.json", get(move || async move { Json(spec) }))
        .route("/docs", get(|| async { Html(DOCS_PAGE) }))
        .with_state(state)
        .layer(
            ServiceBuilder::new()
                .layer(SetRequestIdLayer::new(REQUEST_ID_HEADER, MakeRequestUuid))
                .layer(TraceLayer::new_for_http())
                .layer(PropagateRequestIdLayer::new(REQUEST_ID_HEADER))
                .layer(CatchPanicLayer::new())
                .layer(TimeoutLayer::with_status_code(
                    StatusCode::REQUEST_TIMEOUT,
                    http.request_timeout(),
                ))
                .layer(CompressionLayer::new())
                .layer(axum::middleware::from_fn(move |request, next| {
                    rate_limit::record_client_ip(trusted_proxy_hops, request, next)
                })),
        );

    if http.permissive_cors {
        // Outermost, so preflight requests are answered before routing.
        router.layer(CorsLayer::permissive())
    } else {
        router
    }
}

#[cfg(test)]
mod tests {
    use axum::body::{Body, to_bytes};
    use axum::http::{Method, Request, header};
    use mlms_config::Settings;
    use tower::ServiceExt;
    use utoipa::openapi::OpenApiBuilder;

    use super::*;

    const UNREACHABLE_DB: &str = "postgres://nobody:nothing@127.0.0.1:1/none";

    fn test_app(permissive_cors: bool) -> Router {
        let settings = Settings::defaults(0);
        let mut db = settings.control_database;
        db.url = UNREACHABLE_DB.to_owned();
        db.acquire_timeout_secs = 1;
        let pool = mlms_db::connect_lazy(&db).expect("valid database url");

        let mut http = settings.http;
        http.permissive_cors = permissive_cors;
        build_app(
            OpenApiBuilder::new().build(),
            OpenApiRouter::new(),
            pool,
            &http,
        )
    }

    async fn send(app: Router, request: Request<Body>) -> (StatusCode, header::HeaderMap, Vec<u8>) {
        let response = app.oneshot(request).await.expect("response");
        let status = response.status();
        let headers = response.headers().clone();
        let body = to_bytes(response.into_body(), usize::MAX)
            .await
            .expect("body")
            .to_vec();
        (status, headers, body)
    }

    fn get(uri: &str) -> Request<Body> {
        Request::get(uri).body(Body::empty()).expect("request")
    }

    #[tokio::test]
    async fn liveness_does_not_need_the_database() {
        let (status, headers, body) = send(test_app(false), get("/health/live")).await;

        assert_eq!(status, StatusCode::OK);
        assert!(headers.contains_key("x-request-id"));
        let json: serde_json::Value = serde_json::from_slice(&body).expect("json");
        assert_eq!(json["status"], "ok");
    }

    #[tokio::test]
    async fn readiness_reports_unavailable_database_as_problem_details() {
        let (status, headers, body) = send(test_app(false), get("/health/ready")).await;

        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(headers[header::CONTENT_TYPE], "application/problem+json");
        let json: serde_json::Value = serde_json::from_slice(&body).expect("json");
        assert_eq!(json["status"], 503);
    }

    #[tokio::test]
    async fn serves_openapi_document_with_health_paths() {
        let (status, _, body) = send(test_app(false), get("/openapi.json")).await;

        assert_eq!(status, StatusCode::OK);
        let json: serde_json::Value = serde_json::from_slice(&body).expect("json");
        assert!(json["paths"]["/health/live"].is_object());
        assert!(json["paths"]["/health/ready"].is_object());
    }

    fn preflight() -> Request<Body> {
        Request::builder()
            .method(Method::OPTIONS)
            .uri("/health/live")
            .header(header::ORIGIN, "http://localhost:5000")
            .header(header::ACCESS_CONTROL_REQUEST_METHOD, "GET")
            .body(Body::empty())
            .expect("request")
    }

    #[tokio::test]
    async fn cors_is_off_by_default() {
        let (_, headers, _) = send(test_app(false), preflight()).await;
        assert!(!headers.contains_key(header::ACCESS_CONTROL_ALLOW_ORIGIN));
    }

    #[tokio::test]
    async fn permissive_cors_answers_preflight_requests() {
        let (status, headers, _) = send(test_app(true), preflight()).await;
        assert!(status.is_success());
        assert_eq!(headers[header::ACCESS_CONTROL_ALLOW_ORIGIN], "*");
    }
}
