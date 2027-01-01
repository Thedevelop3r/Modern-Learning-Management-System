//! Leave requests (PLAN.md §6, alongside QR-code check-in
//! and the already-shipped guardian absence notifications): any staff
//! member or student may request a leave for themselves; whoever holds the
//! new `leave.manage` permission at their campus/department reviews it —
//! the same resource-scoped, single-review-step shape
//! `grade_change_requests.rs` already established for a different domain.
//!
//! `campus_id`/`department_id` are snapshotted from the requester's own
//! staff/student record at creation time (both tables already carry
//! them), not re-derived on every read, matching that same file's own
//! choice to snapshot a correction's before/after values onto the
//! request rather than re-joining for them later.

use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use mlms_core::new_id;
use mlms_http_common::{ApiError, ProblemDetails};
use mlms_mail::Email;
use mlms_rbac::{Resource, keys};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::PgConnection;
use utoipa::{IntoParams, ToSchema};
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;
use uuid::Uuid;

use crate::AppState;
use crate::audit;
use crate::authz::Access;
use crate::staff;
use crate::students::{self, is_calendar_date};

pub fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(my_leave_requests, create_leave_request))
        .routes(routes!(list_leave_requests))
        .routes(routes!(approve_leave_request))
        .routes(routes!(reject_leave_request))
}

fn forbidden() -> ApiError {
    ApiError::Forbidden("You don't have permission to do this".into())
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct LeaveRequest {
    pub id: Uuid,
    pub requester_user_id: Uuid,
    pub requester_name: String,
    pub campus_id: Option<Uuid>,
    pub department_id: Option<Uuid>,
    /// `YYYY-MM-DD`.
    pub starts_on: String,
    /// `YYYY-MM-DD`.
    pub ends_on: String,
    pub reason: String,
    /// `pending`, `approved` or `rejected`.
    pub state: String,
    pub reviewed_by: Option<Uuid>,
    pub reviewed_at: Option<String>,
    pub review_note: Option<String>,
    pub created_at: String,
}

/// `SELECT` for [`LeaveRequest`] followed by the given clause.
macro_rules! request_select {
    ($rest:literal) => {
        concat!(
            "SELECT lr.id, lr.requester_user_id, u.display_name AS requester_name, \
             lr.campus_id, lr.department_id, \
             to_char(lr.starts_on, 'YYYY-MM-DD') AS starts_on, \
             to_char(lr.ends_on, 'YYYY-MM-DD') AS ends_on, \
             lr.reason, lr.state, lr.reviewed_by, \
             to_json(lr.reviewed_at) #>> '{}' AS reviewed_at, \
             lr.review_note, to_json(lr.created_at) #>> '{}' AS created_at \
             FROM leave_requests lr JOIN users u ON u.id = lr.requester_user_id ",
            $rest
        )
    };
}

fn normalise_reason(reason: &str) -> Result<String, ApiError> {
    let reason = reason.trim();
    if reason.is_empty() || reason.chars().count() > 1000 {
        return Err(ApiError::Unprocessable(
            "reason must be 1-1000 characters".into(),
        ));
    }
    Ok(reason.to_owned())
}

fn normalise_note(note: &str) -> Result<String, ApiError> {
    let note = note.trim();
    if note.is_empty() || note.chars().count() > 1000 {
        return Err(ApiError::Unprocessable(
            "note must be 1-1000 characters".into(),
        ));
    }
    Ok(note.to_owned())
}

fn normalise_dates(starts_on: &str, ends_on: &str) -> Result<(), ApiError> {
    if !is_calendar_date(starts_on) || !is_calendar_date(ends_on) {
        return Err(ApiError::Unprocessable(
            "starts_on and ends_on use YYYY-MM-DD".into(),
        ));
    }
    if ends_on < starts_on {
        return Err(ApiError::Unprocessable(
            "ends_on can't be before starts_on".into(),
        ));
    }
    Ok(())
}

/// Where the requester themselves sits, from their own staff or student
/// record -- whichever exists. Neither exists for an account that's
/// neither (an owner/admin with no underlying staff row, say), which
/// can't request leave for itself.
async fn requester_scope(
    conn: &mut PgConnection,
    user_id: Uuid,
) -> Result<(Option<Uuid>, Option<Uuid>), ApiError> {
    if let Ok(student) = students::fetch_student(conn, user_id).await {
        return Ok((student.campus_id, student.department_id));
    }
    if let Ok(member) = staff::fetch_member(conn, user_id).await {
        return Ok((member.campus_id, member.department_id));
    }
    Err(ApiError::Unprocessable(
        "Only staff and students can request leave".into(),
    ))
}

#[utoipa::path(
    get,
    path = "/v1/me/leave-requests",
    tag = "attendance",
    security(("bearer" = [])),
    responses((status = 200, description = "The signed-in user's own leave requests, newest first", body = [LeaveRequest]))
)]
async fn my_leave_requests(access: Access) -> Result<Json<Vec<LeaveRequest>>, ApiError> {
    let requests = sqlx::query_as(request_select!(
        "WHERE lr.requester_user_id = $1 ORDER BY lr.created_at DESC"
    ))
    .bind(access.user_id())
    .fetch_all(access.db())
    .await?;
    Ok(Json(requests))
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct CreateLeaveRequestBody {
    #[schema(example = "2026-10-05")]
    pub starts_on: String,
    #[schema(example = "2026-10-07")]
    pub ends_on: String,
    #[schema(example = "Family emergency")]
    pub reason: String,
}

#[utoipa::path(
    post,
    path = "/v1/me/leave-requests",
    tag = "attendance",
    security(("bearer" = [])),
    request_body = CreateLeaveRequestBody,
    responses(
        (status = 201, description = "Created", body = LeaveRequest),
        (status = 422, description = "Invalid dates or reason, or the caller has no staff/student record", body = ProblemDetails)
    )
)]
async fn create_leave_request(
    access: Access,
    Json(body): Json<CreateLeaveRequestBody>,
) -> Result<(StatusCode, Json<LeaveRequest>), ApiError> {
    normalise_dates(&body.starts_on, &body.ends_on)?;
    let reason = normalise_reason(&body.reason)?;
    let mut conn = access.db().acquire().await?;
    let (campus_id, department_id) = requester_scope(&mut conn, access.user_id()).await?;
    let id = new_id();
    sqlx::query(
        "INSERT INTO leave_requests \
         (id, requester_user_id, campus_id, department_id, starts_on, ends_on, reason) \
         VALUES ($1, $2, $3, $4, $5::date, $6::date, $7)",
    )
    .bind(id)
    .bind(access.user_id())
    .bind(campus_id)
    .bind(department_id)
    .bind(&body.starts_on)
    .bind(&body.ends_on)
    .bind(&reason)
    .execute(&mut *conn)
    .await?;
    let request = sqlx::query_as(request_select!("WHERE lr.id = $1"))
        .bind(id)
        .fetch_one(&mut *conn)
        .await?;
    Ok((StatusCode::CREATED, Json(request)))
}

#[derive(Debug, Deserialize, IntoParams)]
struct LeaveRequestQuery {
    campus_id: Option<Uuid>,
    department_id: Option<Uuid>,
    /// `pending`, `approved` or `rejected`. Every state when omitted.
    state: Option<String>,
}

#[utoipa::path(
    get,
    path = "/v1/leave-requests",
    tag = "attendance",
    security(("bearer" = [])),
    params(LeaveRequestQuery),
    responses((status = 200, description = "Leave requests the caller holds leave.manage over, newest first", body = [LeaveRequest]))
)]
async fn list_leave_requests(
    access: Access,
    Query(query): Query<LeaveRequestQuery>,
) -> Result<Json<Vec<LeaveRequest>>, ApiError> {
    let rows: Vec<LeaveRequest> = sqlx::query_as(request_select!(
        "WHERE ($1::uuid IS NULL OR lr.campus_id = $1) \
           AND ($2::uuid IS NULL OR lr.department_id = $2) \
           AND ($3::text IS NULL OR lr.state = $3) \
         ORDER BY lr.created_at DESC"
    ))
    .bind(query.campus_id)
    .bind(query.department_id)
    .bind(query.state)
    .fetch_all(access.db())
    .await?;
    Ok(Json(
        rows.into_iter()
            .filter(|row| {
                access.allows(
                    keys::LEAVE_MANAGE,
                    &Resource::unit(row.campus_id, row.department_id),
                )
            })
            .collect(),
    ))
}

/// A pending request's own scope and requester, so a review can check
/// permission before touching it and notify the right person after.
async fn fetch_pending(
    conn: &mut PgConnection,
    request_id: Uuid,
) -> Result<(Resource, Uuid), ApiError> {
    let row: Option<(Option<Uuid>, Option<Uuid>, Uuid)> = sqlx::query_as(
        "SELECT campus_id, department_id, requester_user_id FROM leave_requests WHERE id = $1",
    )
    .bind(request_id)
    .fetch_optional(&mut *conn)
    .await?;
    let (campus_id, department_id, requester_user_id) =
        row.ok_or_else(|| ApiError::NotFound("No such leave request".into()))?;
    Ok((Resource::unit(campus_id, department_id), requester_user_id))
}

async fn notify_requester(
    tenant_db: &sqlx::PgPool,
    mailer: &mlms_mail::Mailer,
    from: Option<&str>,
    pusher: &mlms_push::Pusher,
    requester_user_id: Uuid,
    title: &str,
    body: &str,
) {
    let email: Option<String> = match sqlx::query_scalar("SELECT email FROM users WHERE id = $1")
        .bind(requester_user_id)
        .fetch_optional(tenant_db)
        .await
    {
        Ok(email) => email,
        Err(err) => {
            tracing::warn!(error = %err, "looking up a leave requester's email failed");
            None
        }
    };
    if let Some(email) = email
        && mlms_notify::email_enabled(
            tenant_db,
            requester_user_id,
            mlms_notify::kinds::LEAVE_DECISION,
        )
        .await
    {
        let message = Email {
            to: email.clone(),
            subject: title.to_owned(),
            text: body.to_owned(),
        };
        if let Err(err) = mailer.send_as(message, from).await {
            tracing::warn!(error = %err, email, "sending a leave decision email failed");
        }
    }
    mlms_notify::notify(
        tenant_db,
        pusher,
        mlms_notify::Notification {
            user_id: requester_user_id,
            kind: mlms_notify::kinds::LEAVE_DECISION,
            title,
            body,
        },
    )
    .await;
}

#[utoipa::path(
    post,
    path = "/v1/leave-requests/{id}/approve",
    tag = "attendance",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Leave request id")),
    responses(
        (status = 200, description = "Approved", body = LeaveRequest),
        (status = 403, description = "Missing leave.manage there", body = ProblemDetails),
        (status = 404, description = "No such leave request", body = ProblemDetails),
        (status = 409, description = "Already reviewed", body = ProblemDetails)
    )
)]
async fn approve_leave_request(
    State(state): State<AppState>,
    access: Access,
    Path(request_id): Path<Uuid>,
) -> Result<Json<LeaveRequest>, ApiError> {
    let mut tx = access.db().begin().await?;
    let (resource, requester_user_id) = fetch_pending(&mut tx, request_id).await?;
    if !access.allows(keys::LEAVE_MANAGE, &resource) {
        return Err(forbidden());
    }
    let claimed: Option<Uuid> = sqlx::query_scalar(
        "UPDATE leave_requests SET state = 'approved', reviewed_by = $2, reviewed_at = now() \
         WHERE id = $1 AND state = 'pending' RETURNING id",
    )
    .bind(request_id)
    .bind(access.user_id())
    .fetch_optional(&mut *tx)
    .await?;
    if claimed.is_none() {
        return Err(ApiError::Conflict(
            "This request has already been reviewed".into(),
        ));
    }
    audit::record(
        &mut tx,
        access.user_id(),
        "leave_request.approved",
        "leave_request",
        &request_id.to_string(),
        json!({}),
    )
    .await?;
    let request: LeaveRequest = sqlx::query_as(request_select!("WHERE lr.id = $1"))
        .bind(request_id)
        .fetch_one(&mut *tx)
        .await?;
    tx.commit().await?;

    let from = crate::mail_sender::sending_address(
        &state.control,
        access.user.tenant.record.context.tenant_id.as_uuid(),
    )
    .await;
    notify_requester(
        access.db(),
        &state.mailer,
        from.as_deref(),
        &state.pusher,
        requester_user_id,
        "Your leave request was approved",
        &format!(
            "Your leave request for {} to {} was approved.",
            request.starts_on, request.ends_on
        ),
    )
    .await;

    Ok(Json(request))
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct RejectLeaveRequestBody {
    #[schema(example = "Overlaps with the term's exam week")]
    pub note: String,
}

#[utoipa::path(
    post,
    path = "/v1/leave-requests/{id}/reject",
    tag = "attendance",
    security(("bearer" = [])),
    request_body = RejectLeaveRequestBody,
    params(("id" = Uuid, Path, description = "Leave request id")),
    responses(
        (status = 200, description = "Rejected", body = LeaveRequest),
        (status = 403, description = "Missing leave.manage there", body = ProblemDetails),
        (status = 404, description = "No such leave request", body = ProblemDetails),
        (status = 409, description = "Already reviewed", body = ProblemDetails),
        (status = 422, description = "Invalid note", body = ProblemDetails)
    )
)]
async fn reject_leave_request(
    State(state): State<AppState>,
    access: Access,
    Path(request_id): Path<Uuid>,
    Json(body): Json<RejectLeaveRequestBody>,
) -> Result<Json<LeaveRequest>, ApiError> {
    let note = normalise_note(&body.note)?;
    let mut tx = access.db().begin().await?;
    let (resource, requester_user_id) = fetch_pending(&mut tx, request_id).await?;
    if !access.allows(keys::LEAVE_MANAGE, &resource) {
        return Err(forbidden());
    }
    let claimed: Option<Uuid> = sqlx::query_scalar(
        "UPDATE leave_requests SET state = 'rejected', reviewed_by = $2, reviewed_at = now(), \
         review_note = $3 WHERE id = $1 AND state = 'pending' RETURNING id",
    )
    .bind(request_id)
    .bind(access.user_id())
    .bind(&note)
    .fetch_optional(&mut *tx)
    .await?;
    if claimed.is_none() {
        return Err(ApiError::Conflict(
            "This request has already been reviewed".into(),
        ));
    }
    audit::record(
        &mut tx,
        access.user_id(),
        "leave_request.rejected",
        "leave_request",
        &request_id.to_string(),
        json!({ "note": note }),
    )
    .await?;
    let request: LeaveRequest = sqlx::query_as(request_select!("WHERE lr.id = $1"))
        .bind(request_id)
        .fetch_one(&mut *tx)
        .await?;
    tx.commit().await?;

    let from = crate::mail_sender::sending_address(
        &state.control,
        access.user.tenant.record.context.tenant_id.as_uuid(),
    )
    .await;
    notify_requester(
        access.db(),
        &state.mailer,
        from.as_deref(),
        &state.pusher,
        requester_user_id,
        "Your leave request was rejected",
        &format!(
            "Your leave request for {} to {} was rejected: {note}",
            request.starts_on, request.ends_on
        ),
    )
    .await;

    Ok(Json(request))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reason_length_is_validated() {
        assert!(normalise_reason("").is_err());
        assert!(normalise_reason("   ").is_err());
        assert!(normalise_reason(&"x".repeat(1001)).is_err());
        assert_eq!(normalise_reason("  Sick  ").expect("valid"), "Sick");
    }

    #[test]
    fn dates_are_validated() {
        assert!(normalise_dates("not-a-date", "2026-10-07").is_err());
        assert!(normalise_dates("2026-10-07", "2026-10-05").is_err());
        assert!(normalise_dates("2026-10-05", "2026-10-05").is_ok());
        assert!(normalise_dates("2026-10-05", "2026-10-07").is_ok());
    }
}
