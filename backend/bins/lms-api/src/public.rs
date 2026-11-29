//! Unauthenticated tenant information used by clients before login (PLAN.md §5).

use axum::Json;
use axum::extract::State;
use mlms_http_common::{ApiError, ProblemDetails};
use serde::Serialize;
use utoipa::ToSchema;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use crate::AppState;
use crate::tenant::Tenant;

pub fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new().routes(routes!(tenant_config))
}

#[derive(Debug, Serialize, ToSchema)]
pub struct TenantConfig {
    pub slug: String,
    pub name: String,
    /// `school`, `college` or `university`.
    pub kind: String,
    pub default_locale: String,
    /// The organisation's primary custom domain, if one is active; links
    /// and redirects should use it.
    #[schema(example = "lms.hps.edu.pk")]
    pub primary_domain: Option<String>,
}

/// Branding and settings for the organisation served at this address.
#[utoipa::path(
    get,
    path = "/v1/public/tenant-config",
    tag = "tenant",
    responses(
        (status = 200, description = "Organisation configuration", body = TenantConfig),
        (status = 404, description = "No organisation at this address", body = ProblemDetails),
        (status = 503, description = "The workspace is not ready", body = ProblemDetails)
    )
)]
async fn tenant_config(
    State(state): State<AppState>,
    tenant: Tenant,
) -> Result<Json<TenantConfig>, ApiError> {
    let record = &tenant.record;
    let primary_domain: Option<String> = sqlx::query_scalar(
        "SELECT hostname FROM domains WHERE tenant_id = $1 AND is_primary AND status = 'active'",
    )
    .bind(record.context.tenant_id.as_uuid())
    .fetch_optional(&state.control)
    .await?;
    Ok(Json(TenantConfig {
        slug: record.context.slug.clone(),
        name: record.name.clone(),
        kind: record.kind.clone(),
        default_locale: record.default_locale.clone(),
        primary_domain,
    }))
}
