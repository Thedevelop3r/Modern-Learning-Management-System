//! Tenant resolution middleware and extractor (PLAN.md §5).

use std::sync::Arc;

use axum::extract::{FromRequestParts, Request, State};
use axum::http::header;
use axum::http::request::Parts;
use axum::middleware::Next;
use axum::response::Response;
use mlms_http_common::ApiError;
use mlms_tenancy::{TenantRecord, TenantStatus};
use sqlx::PgPool;

use crate::AppState;

/// The organisation a request belongs to, with a pool for its own database.
#[derive(Clone)]
pub struct Tenant {
    pub record: Arc<TenantRecord>,
    pub db: PgPool,
}

/// Resolves the request host to an active tenant, or rejects the request.
pub async fn resolve_tenant(
    State(state): State<AppState>,
    mut request: Request,
    next: Next,
) -> Result<Response, ApiError> {
    let host = request_host(&request, state.trust_forwarded_host)
        .ok_or_else(|| ApiError::BadRequest("Missing Host header".into()))?;

    let record =
        state.registry.resolve_host(&host).await?.ok_or_else(|| {
            ApiError::NotFound("No organisation is served at this address".into())
        })?;

    match record.status {
        TenantStatus::Active => {}
        TenantStatus::Provisioning => {
            return Err(ApiError::Unavailable(
                "This organisation's workspace is still being set up".into(),
            ));
        }
        TenantStatus::Suspended => {
            return Err(ApiError::Forbidden(
                "This organisation's workspace is suspended".into(),
            ));
        }
        TenantStatus::Failed => {
            return Err(ApiError::Unavailable(
                "This organisation's workspace is unavailable".into(),
            ));
        }
    }

    let db = state.registry.pool(record.context.tenant_id).await?;
    request.extensions_mut().insert(Tenant { record, db });
    Ok(next.run(request).await)
}

/// The host a request is for: `X-Forwarded-Host` (its first value) when
/// `trust_forwarded` is set and the header is present, else `Host`, else
/// the URI's authority (HTTP/2 carries it there instead of a `Host` header).
fn request_host(request: &Request, trust_forwarded: bool) -> Option<String> {
    let forwarded = trust_forwarded
        .then(|| request.headers().get("x-forwarded-host"))
        .flatten()
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.split(',').next())
        .map(str::trim)
        .filter(|value| !value.is_empty());
    forwarded
        .or_else(|| {
            request
                .headers()
                .get(header::HOST)
                .and_then(|value| value.to_str().ok())
        })
        .or_else(|| request.uri().host())
        .map(str::to_owned)
}

impl<S: Send + Sync> FromRequestParts<S> for Tenant {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, _state: &S) -> Result<Self, Self::Rejection> {
        parts.extensions.get::<Tenant>().cloned().ok_or_else(|| {
            ApiError::Internal(anyhow::anyhow!(
                "tenant middleware is not applied to this route"
            ))
        })
    }
}

#[cfg(test)]
mod tests {
    use axum::body::Body;

    use super::*;

    fn request(headers: &[(&str, &str)]) -> Request {
        let mut builder = Request::builder().uri("/v1/me");
        for (name, value) in headers {
            builder = builder.header(*name, *value);
        }
        builder.body(Body::empty()).expect("request")
    }

    #[test]
    fn the_host_header_is_used_by_default() {
        let req = request(&[
            ("host", "lms-api:8080"),
            ("x-forwarded-host", "hps.modernlms.localhost"),
        ]);
        assert_eq!(request_host(&req, false).as_deref(), Some("lms-api:8080"));
    }

    #[test]
    fn a_trusted_forwarded_host_wins_over_host() {
        let req = request(&[
            ("host", "lms-api:8080"),
            (
                "x-forwarded-host",
                " hps.modernlms.localhost:8080 , proxy.internal",
            ),
        ]);
        assert_eq!(
            request_host(&req, true).as_deref(),
            Some("hps.modernlms.localhost:8080")
        );
    }

    #[test]
    fn a_trusted_but_absent_or_empty_forwarded_host_falls_back_to_host() {
        let req = request(&[("host", "hps.modernlms.localhost")]);
        assert_eq!(
            request_host(&req, true).as_deref(),
            Some("hps.modernlms.localhost")
        );
        let req = request(&[
            ("host", "hps.modernlms.localhost"),
            ("x-forwarded-host", ""),
        ]);
        assert_eq!(
            request_host(&req, true).as_deref(),
            Some("hps.modernlms.localhost")
        );
    }
}
