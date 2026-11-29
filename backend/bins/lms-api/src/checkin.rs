//! QR-code check-in (PLAN.md §6, alongside the
//! already-shipped leave requests): a teacher opens a 10-minute check-in
//! window for one section's session and displays its QR code; any
//! actively-enrolled student scans (or types) the same code to mark
//! themselves present, no `attendance.mark` needed for that one write --
//! the valid, unexpired, correct-section code is itself the
//! authorization, the same "this is your own row" reasoning self-service
//! leave requests and notification preferences already use.

use axum::Json;
use axum::extract::Path;
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use mlms_core::new_id;
use mlms_http_common::{ApiError, ProblemDetails};
use mlms_rbac::keys;
use serde::{Deserialize, Serialize};
use serde_json::json;
use sha2::{Digest, Sha256};
use utoipa::ToSchema;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;
use uuid::Uuid;

use crate::AppState;
use crate::audit;
use crate::authz::Access;
use crate::courses::section_resource;
use crate::report_cards::qr_code_png;
use crate::students::is_calendar_date;

pub fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(create_checkin_session))
        .routes(routes!(check_in))
}

fn forbidden() -> ApiError {
    ApiError::Forbidden("You don't have permission to do this".into())
}

const CHECKIN_TTL_SECS: f64 = 600.0; // 10 minutes
const CHECKIN_CODE_HEADER: &str = "x-checkin-code";
const CHECKIN_EXPIRES_HEADER: &str = "x-checkin-expires-at";

#[derive(Debug, Deserialize, ToSchema)]
pub struct CreateCheckinSessionBody {
    #[schema(example = "2026-10-05")]
    pub session_date: String,
}

/// Opens a 10-minute check-in window for one section's session and
/// returns its QR code as a PNG. The plaintext code is never stored (only
/// its hash), so this is the one and only time it's shown; response
/// headers carry the raw code and expiry alongside the image, the same
/// shape `report_cards.rs`'s own `pdf_response` uses for its own
/// verification code header.
#[utoipa::path(
    post,
    path = "/v1/sections/{id}/checkin-sessions",
    tag = "attendance",
    security(("bearer" = [])),
    request_body = CreateCheckinSessionBody,
    params(("id" = Uuid, Path, description = "Section id")),
    responses(
        (status = 200, description = "A QR code (PNG) students can check in with", body = Vec<u8>, content_type = "image/png"),
        (status = 403, description = "Missing attendance.mark for the section", body = ProblemDetails),
        (status = 404, description = "No such section", body = ProblemDetails),
        (status = 422, description = "Invalid date", body = ProblemDetails)
    )
)]
async fn create_checkin_session(
    access: Access,
    Path(section_id): Path<Uuid>,
    Json(body): Json<CreateCheckinSessionBody>,
) -> Result<Response, ApiError> {
    if !is_calendar_date(&body.session_date) {
        return Err(ApiError::Unprocessable(
            "session_date uses YYYY-MM-DD".into(),
        ));
    }
    let mut conn = access.db().acquire().await?;
    let resource = section_resource(&mut conn, section_id).await?;
    access.require(keys::ATTENDANCE_MARK, &resource)?;

    let bytes: [u8; 32] = rand::random();
    let code = URL_SAFE_NO_PAD.encode(bytes);
    let hash = Sha256::digest(code.as_bytes()).to_vec();
    let expires_at: String = sqlx::query_scalar(
        "INSERT INTO checkin_sessions \
         (id, section_id, session_date, token_hash, created_by, expires_at) \
         VALUES ($1, $2, $3::date, $4, $5, now() + make_interval(secs => $6)) \
         RETURNING to_json(expires_at) #>> '{}'",
    )
    .bind(new_id())
    .bind(section_id)
    .bind(&body.session_date)
    .bind(&hash)
    .bind(access.user_id())
    .bind(CHECKIN_TTL_SECS)
    .fetch_one(&mut *conn)
    .await?;

    let png = qr_code_png(&code)?;
    Ok((
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, "image/png".to_owned()),
            (header::HeaderName::from_static(CHECKIN_CODE_HEADER), code),
            (
                header::HeaderName::from_static(CHECKIN_EXPIRES_HEADER),
                expires_at,
            ),
        ],
        png,
    )
        .into_response())
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct CheckInBody {
    pub code: String,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct CheckInResult {
    pub section_id: Uuid,
    /// `YYYY-MM-DD`.
    pub session_date: String,
}

/// Marks the signed-in user present for whichever section/date a still-
/// valid check-in code names -- refused outright if they're not actively
/// enrolled there, same as every other student-facing endpoint.
#[utoipa::path(
    post,
    path = "/v1/checkin",
    tag = "attendance",
    security(("bearer" = [])),
    request_body = CheckInBody,
    responses(
        (status = 200, description = "Marked present", body = CheckInResult),
        (status = 403, description = "Not actively enrolled in that section", body = ProblemDetails),
        (status = 404, description = "No such check-in code, or it has expired", body = ProblemDetails)
    )
)]
async fn check_in(
    access: Access,
    Json(body): Json<CheckInBody>,
) -> Result<Json<CheckInResult>, ApiError> {
    let hash = Sha256::digest(body.code.as_bytes()).to_vec();
    let mut tx = access.db().begin().await?;
    let row: Option<(Uuid, String)> = sqlx::query_as(
        "SELECT section_id, to_char(session_date, 'YYYY-MM-DD') FROM checkin_sessions \
         WHERE token_hash = $1 AND expires_at > now()",
    )
    .bind(&hash)
    .fetch_optional(&mut *tx)
    .await?;
    let (section_id, session_date) =
        row.ok_or_else(|| ApiError::NotFound("No such check-in code, or it has expired".into()))?;

    let enrolled: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM enrollments \
         WHERE section_id = $1 AND student_user_id = $2 AND status = 'active')",
    )
    .bind(section_id)
    .bind(access.user_id())
    .fetch_one(&mut *tx)
    .await?;
    if !enrolled {
        return Err(forbidden());
    }

    sqlx::query(
        "INSERT INTO attendance_records \
         (id, section_id, session_date, student_user_id, status, marked_by) \
         VALUES ($1, $2, $3::date, $4, 'present', $4) \
         ON CONFLICT (section_id, session_date, student_user_id) \
         DO UPDATE SET status = 'present', marked_by = $4, marked_at = now()",
    )
    .bind(new_id())
    .bind(section_id)
    .bind(&session_date)
    .bind(access.user_id())
    .execute(&mut *tx)
    .await?;

    audit::record(
        &mut tx,
        access.user_id(),
        "attendance.checked_in",
        "attendance_record",
        &format!("{section_id}:{session_date}"),
        json!({}),
    )
    .await?;
    tx.commit().await?;

    Ok(Json(CheckInResult {
        section_id,
        session_date,
    }))
}
