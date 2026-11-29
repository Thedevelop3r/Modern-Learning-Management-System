//! Endpoints for the platform's own infrastructure, not for people. The
//! ingress must not route `/internal` from the internet; every endpoint here
//! also requires its own shared secret as defense in depth, in case that
//! ever fails (a misrouted or directly-reachable listener).

use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode};
use mlms_http_common::ApiError;
use mlms_tenancy::{TenantHost, classify_host};
use serde::Deserialize;
use utoipa::IntoParams;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use crate::AppState;

pub fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new().routes(routes!(domain_allowed))
}

#[derive(Deserialize, IntoParams)]
pub struct AllowedQuery {
    /// Hostname the edge proxy wants a certificate for.
    pub host: String,
}

/// `a == b` without leaking timing information about where they first differ.
fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0_u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

fn has_internal_token(headers: &HeaderMap, expected: &str) -> bool {
    headers
        .get("x-internal-token")
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| constant_time_eq(value.as_bytes(), expected.as_bytes()))
}

/// Answers an edge proxy's on-demand TLS "ask" (PLAN.md §5, option B):
/// certificates are issued only for verified custom domains of organisations
/// that still exist. Platform subdomains use the wildcard certificate.
/// Requires `X-Internal-Token: {domains.internal_token}`.
#[utoipa::path(
    get,
    path = "/internal/domains/allowed",
    tag = "internal",
    params(AllowedQuery),
    responses(
        (status = 200, description = "An active custom domain; a certificate may be issued"),
        (status = 401, description = "Missing or wrong X-Internal-Token"),
        (status = 404, description = "Not a custom domain served here")
    )
)]
async fn domain_allowed(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<AllowedQuery>,
) -> Result<StatusCode, ApiError> {
    if !has_internal_token(&headers, &state.internal_token) {
        return Ok(StatusCode::UNAUTHORIZED);
    }
    let Some(TenantHost::Custom { hostname }) = classify_host(&query.host, &state.platform_domain)
    else {
        return Ok(StatusCode::NOT_FOUND);
    };
    let allowed: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM domains d JOIN organizations o ON o.id = d.tenant_id \
         WHERE d.hostname = $1 AND d.status = 'active' AND o.status IN ('active', 'suspended'))",
    )
    .bind(&hostname)
    .fetch_one(&state.pool)
    .await?;
    Ok(if allowed {
        StatusCode::OK
    } else {
        StatusCode::NOT_FOUND
    })
}
