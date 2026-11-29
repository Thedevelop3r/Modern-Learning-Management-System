//! A live class's shared whiteboard (PLAN.md §6), scoped
//! to one `live_sessions` row. Anyone who can view the section may draw;
//! only a host or co-host clears it for everyone. The server never
//! interprets a stroke's own `data` -- it's whatever shape the client's
//! drawing tool produces (points, colour, width, ...), stored and replayed
//! back in the order it arrived. Like `live_polls.rs`, this is a plain
//! REST resource, refreshed rather than pushed live over a signalling
//! channel -- see that module's own doc comment for why.

use axum::Json;
use axum::extract::Path;
use axum::http::StatusCode;
use mlms_core::new_id;
use mlms_http_common::{ApiError, ProblemDetails};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;
use uuid::Uuid;

use crate::AppState;
use crate::authz::Access;
use crate::content::can_view;
use crate::courses::section_resource;
use crate::live_sessions::{fetch_session, is_privileged};

pub fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new().routes(routes!(list_strokes, add_stroke, clear_whiteboard))
}

/// Larger than any reasonable single stroke; guards against a pathological
/// client rather than a real drawing.
const MAX_STROKE_BYTES: usize = 64 * 1024;

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct Stroke {
    pub id: Uuid,
    pub author_user_id: Uuid,
    /// Whatever shape the client's drawing tool produced.
    pub data: serde_json::Value,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct StrokeBody {
    pub data: serde_json::Value,
}

#[utoipa::path(
    get,
    path = "/v1/live-sessions/{id}/whiteboard",
    tag = "live",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Live session id")),
    responses(
        (status = 200, description = "In drawing order", body = [Stroke]),
        (status = 403, description = "Not enrolled and missing live_session.host or org.structure.view", body = ProblemDetails),
        (status = 404, description = "No such live session", body = ProblemDetails)
    )
)]
async fn list_strokes(access: Access, Path(id): Path<Uuid>) -> Result<Json<Vec<Stroke>>, ApiError> {
    let mut conn = access.db().acquire().await?;
    let session = fetch_session(&mut conn, id).await?;
    if !can_view(&access, &mut conn, session.section_id).await? {
        return Err(ApiError::Forbidden(
            "You don't have permission to do this".into(),
        ));
    }
    let strokes = sqlx::query_as(
        "SELECT id, author_user_id, data FROM live_session_whiteboard_strokes \
         WHERE session_id = $1 ORDER BY created_at",
    )
    .bind(id)
    .fetch_all(&mut *conn)
    .await?;
    Ok(Json(strokes))
}

#[utoipa::path(
    post,
    path = "/v1/live-sessions/{id}/whiteboard",
    tag = "live",
    security(("bearer" = [])),
    request_body = StrokeBody,
    params(("id" = Uuid, Path, description = "Live session id")),
    responses(
        (status = 201, description = "Added", body = Stroke),
        (status = 403, description = "Not enrolled and missing live_session.host or org.structure.view", body = ProblemDetails),
        (status = 404, description = "No such live session", body = ProblemDetails),
        (status = 422, description = "The stroke is too large", body = ProblemDetails)
    )
)]
async fn add_stroke(
    access: Access,
    Path(id): Path<Uuid>,
    Json(body): Json<StrokeBody>,
) -> Result<(StatusCode, Json<Stroke>), ApiError> {
    if body.data.to_string().len() > MAX_STROKE_BYTES {
        return Err(ApiError::Unprocessable("Stroke data is too large".into()));
    }
    let mut conn = access.db().acquire().await?;
    let session = fetch_session(&mut conn, id).await?;
    if !can_view(&access, &mut conn, session.section_id).await? {
        return Err(ApiError::Forbidden(
            "You don't have permission to do this".into(),
        ));
    }
    let stroke_id = new_id();
    sqlx::query(
        "INSERT INTO live_session_whiteboard_strokes (id, session_id, author_user_id, data) \
         VALUES ($1, $2, $3, $4)",
    )
    .bind(stroke_id)
    .bind(id)
    .bind(access.user_id())
    .bind(&body.data)
    .execute(&mut *conn)
    .await?;
    Ok((
        StatusCode::CREATED,
        Json(Stroke {
            id: stroke_id,
            author_user_id: access.user_id(),
            data: body.data,
        }),
    ))
}

#[utoipa::path(
    delete,
    path = "/v1/live-sessions/{id}/whiteboard",
    tag = "live",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Live session id")),
    responses(
        (status = 204, description = "Cleared"),
        (status = 403, description = "Missing live_session.host and not a co-host", body = ProblemDetails),
        (status = 404, description = "No such live session", body = ProblemDetails)
    )
)]
async fn clear_whiteboard(access: Access, Path(id): Path<Uuid>) -> Result<StatusCode, ApiError> {
    let mut tx = access.db().begin().await?;
    let session = fetch_session(&mut tx, id).await?;
    let resource = section_resource(&mut tx, session.section_id).await?;
    if !is_privileged(&access, &mut tx, &resource, id).await? {
        return Err(ApiError::Forbidden(
            "You don't have permission to do this".into(),
        ));
    }
    sqlx::query("DELETE FROM live_session_whiteboard_strokes WHERE session_id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}
