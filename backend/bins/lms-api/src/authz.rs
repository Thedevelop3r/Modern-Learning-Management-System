//! Access checks for authenticated requests (PLAN.md §8).
//!
//! Grants are loaded from the tenant database on each request; caching with
//! a role version in the token comes later.

use axum::extract::FromRequestParts;
use axum::http::request::Parts;
use mlms_http_common::ApiError;
use mlms_rbac::{Grant, Resource, ScopeType};
use sqlx::{PgExecutor, PgPool};
use uuid::Uuid;

use crate::AppState;
use crate::auth::AuthUser;

/// An authenticated, active user who has replaced any temporary password and
/// turned on any two-factor authentication their permissions require, with
/// the permissions their role assignments grant.
pub struct Access {
    pub user: AuthUser,
    pub grants: Vec<Grant>,
    /// The control database, for anything control-side (e.g. custom
    /// domains) a request needs alongside its tenant-side work.
    pub control: PgPool,
}

impl FromRequestParts<AppState> for Access {
    type Rejection = ApiError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        // Checks the session is live and the account active.
        let user = AuthUser::from_request_parts(parts, state).await?;
        if user.must_change_password {
            return Err(ApiError::Forbidden(
                "Change your temporary password to continue".into(),
            ));
        }
        let grants = load_grants(&user.tenant.db, user.user_id).await?;
        if crate::two_factor::required(state, &user.tenant.db, user.user_id, &grants).await? {
            return Err(ApiError::Forbidden(
                "Turn on two-factor authentication to continue".into(),
            ));
        }
        Ok(Self {
            user,
            grants,
            control: state.control.clone(),
        })
    }
}

impl Access {
    pub fn user_id(&self) -> Uuid {
        self.user.user_id
    }

    pub fn db(&self) -> &PgPool {
        &self.user.tenant.db
    }

    pub fn allows(&self, permission: &str, resource: &Resource) -> bool {
        mlms_rbac::allows(&self.grants, permission, resource)
    }

    /// Fails with 403 unless a grant gives `permission` over `resource`.
    pub fn require(&self, permission: &str, resource: &Resource) -> Result<(), ApiError> {
        if self.allows(permission, resource) {
            Ok(())
        } else {
            Err(forbidden())
        }
    }

    /// Fails with 403 unless `permission` is granted at some scope; for
    /// listings that are then filtered per item.
    pub fn require_anywhere(&self, permission: &str) -> Result<(), ApiError> {
        if mlms_rbac::holds_anywhere(&self.grants, permission) {
            Ok(())
        } else {
            Err(forbidden())
        }
    }
}

fn forbidden() -> ApiError {
    ApiError::Forbidden("You don't have permission to do this".into())
}

/// Role assignments of an active user, with their roles' permissions.
pub async fn load_grants<'e>(
    db: impl PgExecutor<'e>,
    user_id: Uuid,
) -> Result<Vec<Grant>, ApiError> {
    grants(db, user_id, true).await
}

/// Role assignments whatever the account's status, for comparing what an
/// account could do once reactivated.
pub async fn load_assigned_grants<'e>(
    db: impl PgExecutor<'e>,
    user_id: Uuid,
) -> Result<Vec<Grant>, ApiError> {
    grants(db, user_id, false).await
}

async fn grants<'e>(
    db: impl PgExecutor<'e>,
    user_id: Uuid,
    active_only: bool,
) -> Result<Vec<Grant>, ApiError> {
    let rows: Vec<(String, Option<Uuid>, Vec<String>)> = sqlx::query_as(
        "SELECT ra.scope_type, ra.scope_id, r.permissions \
         FROM role_assignments ra \
         JOIN roles r ON r.key = ra.role \
         JOIN users u ON u.id = ra.user_id \
         WHERE ra.user_id = $1 AND (u.status = 'active' OR NOT $2)",
    )
    .bind(user_id)
    .bind(active_only)
    .fetch_all(db)
    .await?;

    Ok(rows
        .into_iter()
        .filter_map(|(scope_type, scope_id, permissions)| {
            ScopeType::parse(&scope_type).map(|scope_type| Grant {
                scope_type,
                scope_id,
                permissions,
            })
        })
        .collect())
}
