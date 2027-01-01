//! Announcements (PLAN.md §6): posted at the organisation, a
//! department, or a section, with per-user read tracking for an in-app
//! unread badge, plus a `mlms_notify` row and push per recipient. Direct
//! and group chat, moderation and the calendar live elsewhere.
//!
//! Email notifications are sent only for section-scoped announcements: that
//! audience is bounded (a class), matching every other section-level
//! surface in this codebase. Organisation- and department-wide audiences
//! can be large; sending that volume of mail belongs in the background
//! job queue (`bins/workers`/`mlms-jobs`), and until it is moved there
//! those two audiences skip email.

use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use mlms_core::new_id;
use mlms_http_common::{ApiError, ProblemDetails};
use mlms_mail::Email;
use mlms_rbac::{Resource, keys};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::PgConnection;
use utoipa::ToSchema;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;
use uuid::Uuid;

use crate::AppState;
use crate::audit;
use crate::authz::Access;
use crate::courses::section_resource;

pub fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(list_announcements, create_announcement))
        .routes(routes!(delete_announcement))
        .routes(routes!(mark_read))
        .routes(routes!(postable_scopes))
        .routes(routes!(guardian_student_announcements))
}

/// A `SELECT` fragment resolving a human-readable name for a
/// department/section scope (`NULL` for `organization`), and the joins it
/// needs. No FK per scope type (see the migration), so this is a `CASE` over
/// `scope_type` rather than a plain join.
macro_rules! scope_label_select {
    () => {
        "CASE a.scope_type \
             WHEN 'department' THEN d.name \
             WHEN 'section' THEN sc.code || ' · ' || s.code \
         END AS scope_label \
         "
    };
}

macro_rules! scope_label_joins {
    () => {
        "LEFT JOIN departments d ON a.scope_type = 'department' AND d.id = a.scope_id \
         LEFT JOIN sections s ON a.scope_type = 'section' AND s.id = a.scope_id \
         LEFT JOIN course_offerings o ON o.id = s.offering_id \
         LEFT JOIN courses sc ON sc.id = o.course_id \
         "
    };
}

#[derive(Debug, Serialize, ToSchema)]
pub struct Announcement {
    pub id: Uuid,
    /// `organization`, `department` or `section`.
    pub scope_type: String,
    /// `null` for `organization`.
    pub scope_id: Option<Uuid>,
    /// A human-readable name for `scope_id` — the department's name, or the
    /// section's course code and section code. `null` for `organization`.
    pub scope_label: Option<String>,
    pub title: String,
    pub body: String,
    pub created_by_name: String,
    pub created_at: String,
    pub read: bool,
}

fn forbidden() -> ApiError {
    ApiError::Forbidden("You don't have permission to do this".into())
}

fn normalise(title: &str, body: &str) -> Result<(String, String), ApiError> {
    let title = title.trim();
    if title.is_empty() || title.chars().count() > 200 {
        return Err(ApiError::Unprocessable(
            "Titles must be 1–200 characters".into(),
        ));
    }
    let body = body.trim();
    if body.is_empty() || body.chars().count() > 10_000 {
        return Err(ApiError::Unprocessable(
            "The body must be 1–10,000 characters".into(),
        ));
    }
    Ok((title.to_owned(), body.to_owned()))
}

/// The resource a scope maps to, for permission checks — 404s if a
/// department/section scope names one that doesn't exist.
async fn scope_resource(
    conn: &mut PgConnection,
    scope_type: &str,
    scope_id: Option<Uuid>,
) -> Result<Resource, ApiError> {
    match (scope_type, scope_id) {
        ("organization", None) => Ok(Resource::ORGANIZATION),
        ("department", Some(id)) => {
            let campus_id: Option<Uuid> =
                sqlx::query_scalar("SELECT campus_id FROM departments WHERE id = $1")
                    .bind(id)
                    .fetch_optional(&mut *conn)
                    .await?
                    .ok_or_else(|| ApiError::NotFound("No such department".into()))?;
            Ok(Resource::unit(campus_id, Some(id)))
        }
        ("section", Some(id)) => section_resource(conn, id).await,
        _ => Err(ApiError::Unprocessable(
            "scope_id must be omitted for organization, and given otherwise".into(),
        )),
    }
}

/// Whether `subject_user_id` can see an announcement at this scope: anyone
/// who can manage it (checked against the *signed-in* `access`, never the
/// subject — a guardian managing nothing themselves just always fails that
/// half), plus (for department/section) anyone who actually belongs there —
/// matching `content.rs`'s "managers see everything, anyone else needs to
/// actually be there" rule. `subject_user_id` is the signed-in user's own id
/// for [`visible_announcements`], or a linked student's id for
/// [`visible_to_student`] (the guardian portal, PLAN.md §6) — the same
/// membership rule either way, just checked against a different person.
async fn can_view(
    access: &Access,
    conn: &mut PgConnection,
    scope_type: &str,
    scope_id: Option<Uuid>,
    subject_user_id: Uuid,
) -> Result<bool, ApiError> {
    if scope_type == "organization" {
        return Ok(true);
    }
    let resource = scope_resource(conn, scope_type, scope_id).await?;
    if access.allows(keys::ANNOUNCEMENT_MANAGE, &resource) {
        return Ok(true);
    }
    let Some(id) = scope_id else {
        return Ok(false);
    };
    match scope_type {
        "department" => Ok(sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM students WHERE user_id = $1 AND department_id = $2) \
             OR EXISTS (SELECT 1 FROM staff WHERE user_id = $1 AND department_id = $2)",
        )
        .bind(subject_user_id)
        .bind(id)
        .fetch_one(&mut *conn)
        .await?),
        "section" => Ok(sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM enrollments \
             WHERE section_id = $1 AND student_user_id = $2 AND status = 'active')",
        )
        .bind(id)
        .bind(subject_user_id)
        .fetch_one(&mut *conn)
        .await?),
        _ => Ok(false),
    }
}

#[derive(Debug, Deserialize, utoipa::IntoParams)]
pub struct AnnouncementQuery {
    /// Maximum rows to return (default 50, max 200).
    pub limit: Option<i64>,
    /// RFC3339 cursor (`created_at` of the last seen item) to fetch older announcements.
    pub before: Option<String>,
}

/// Announcements visible to the signed-in user, newest first, cursor-paginated,
/// each with whether they've already read it.
#[utoipa::path(
    get,
    path = "/v1/announcements",
    tag = "communication",
    security(("bearer" = [])),
    params(AnnouncementQuery),
    responses((status = 200, description = "Visible announcements (next cursor in X-Next-Cursor header)", body = [Announcement]))
)]
async fn list_announcements(
    access: Access,
    axum::extract::Query(query): axum::extract::Query<AnnouncementQuery>,
) -> Result<(axum::http::HeaderMap, Json<Vec<Announcement>>), ApiError> {
    let limit = query.limit.unwrap_or(50).clamp(1, 200) as usize;
    let mut rows: Vec<Announcement> = visible_announcements(&access)
        .await?
        .into_iter()
        .filter(|a| match query.before.as_deref() {
            Some(cursor) => a.created_at.as_str() < cursor,
            None => true,
        })
        .take(limit + 1)
        .collect();

    let has_more = rows.len() > limit;
    if has_more {
        rows.truncate(limit);
    }

    let mut headers = axum::http::HeaderMap::new();
    if has_more
        && let Some(last) = rows.last()
        && let Ok(val) = axum::http::HeaderValue::from_str(&last.created_at)
    {
        headers.insert(axum::http::HeaderName::from_static("x-next-cursor"), val);
    }
    headers.insert(
        axum::http::header::ACCESS_CONTROL_EXPOSE_HEADERS,
        axum::http::HeaderValue::from_static("X-Next-Cursor"),
    );

    Ok((headers, Json(rows)))
}

/// Every announcement visible to `access`'s user, newest first, each with
/// whether they've already read it — the handler's own logic, reusable by
/// the dashboard summary for an unread count.
pub(crate) async fn visible_announcements(access: &Access) -> Result<Vec<Announcement>, ApiError> {
    visible_for(access, access.user_id()).await
}

/// A linked student's visible announcements, for their guardian (PLAN.md
/// §6's guardian portal): the same membership rule as
/// [`visible_announcements`], checked against the student instead of the
/// signed-in guardian. Read-tracking still keys off the guardian's own id
/// (`visible_for`'s first `access.user_id()`), so a guardian marking one
/// read never touches the student's own unread count.
pub(crate) async fn visible_to_student(
    access: &Access,
    student: &crate::students::Student,
) -> Result<Vec<Announcement>, ApiError> {
    visible_for(access, student.user_id).await
}

async fn visible_for(
    access: &Access,
    subject_user_id: Uuid,
) -> Result<Vec<Announcement>, ApiError> {
    let mut conn = access.db().acquire().await?;
    #[derive(sqlx::FromRow)]
    struct Row {
        id: Uuid,
        scope_type: String,
        scope_id: Option<Uuid>,
        scope_label: Option<String>,
        title: String,
        body: String,
        created_by_name: String,
        created_at: String,
        read: bool,
    }
    let rows: Vec<Row> = sqlx::query_as(concat!(
        "SELECT a.id, a.scope_type, a.scope_id, ",
        scope_label_select!(),
        ", a.title, a.body, \
         u.display_name AS created_by_name, to_json(a.created_at) #>> '{}' AS created_at, \
         EXISTS (SELECT 1 FROM announcement_reads r \
                 WHERE r.announcement_id = a.id AND r.user_id = $1) AS read \
         FROM announcements a \
         JOIN users u ON u.id = a.created_by \
         ",
        scope_label_joins!(),
        "ORDER BY a.created_at DESC"
    ))
    .bind(access.user_id())
    .fetch_all(&mut *conn)
    .await?;
    let mut visible = Vec::new();
    for row in rows {
        if can_view(
            access,
            &mut conn,
            &row.scope_type,
            row.scope_id,
            subject_user_id,
        )
        .await?
        {
            visible.push(Announcement {
                id: row.id,
                scope_type: row.scope_type,
                scope_id: row.scope_id,
                scope_label: row.scope_label,
                title: row.title,
                body: row.body,
                created_by_name: row.created_by_name,
                created_at: row.created_at,
                read: row.read,
            });
        }
    }
    Ok(visible)
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct AnnouncementBody {
    /// `organization`, `department` or `section`.
    pub scope_type: String,
    /// Required for `department`/`section`; omitted for `organization`.
    pub scope_id: Option<Uuid>,
    pub title: String,
    pub body: String,
}

#[utoipa::path(
    post,
    path = "/v1/announcements",
    tag = "communication",
    security(("bearer" = [])),
    request_body = AnnouncementBody,
    responses(
        (status = 201, description = "Posted", body = Announcement),
        (status = 403, description = "Missing announcement.manage for the scope", body = ProblemDetails),
        (status = 404, description = "No such department or section", body = ProblemDetails),
        (status = 422, description = "Invalid scope, title or body", body = ProblemDetails)
    )
)]
async fn create_announcement(
    State(state): State<AppState>,
    access: Access,
    Json(body): Json<AnnouncementBody>,
) -> Result<(StatusCode, Json<Announcement>), ApiError> {
    let (title, text) = normalise(&body.title, &body.body)?;
    let mut tx = access.db().begin().await?;
    let resource = scope_resource(&mut tx, &body.scope_type, body.scope_id).await?;
    access.require(keys::ANNOUNCEMENT_MANAGE, &resource)?;

    let id = new_id();
    sqlx::query(
        "INSERT INTO announcements (id, scope_type, scope_id, title, body, created_by) \
         VALUES ($1, $2, $3, $4, $5, $6)",
    )
    .bind(id)
    .bind(&body.scope_type)
    .bind(body.scope_id)
    .bind(&title)
    .bind(&text)
    .bind(access.user_id())
    .execute(&mut *tx)
    .await?;
    // The poster has implicitly read their own announcement.
    sqlx::query("INSERT INTO announcement_reads (announcement_id, user_id) VALUES ($1, $2)")
        .bind(id)
        .bind(access.user_id())
        .execute(&mut *tx)
        .await?;
    audit::record(
        &mut tx,
        access.user_id(),
        "announcement.created",
        "announcement",
        &id.to_string(),
        json!({ "scope_type": body.scope_type, "scope_id": body.scope_id, "title": title }),
    )
    .await?;
    let (created_by_name, created_at, scope_label): (String, String, Option<String>) =
        sqlx::query_as(concat!(
            "SELECT u.display_name, to_json(a.created_at) #>> '{}', ",
            scope_label_select!(),
            "FROM announcements a \
             JOIN users u ON u.id = a.created_by \
             ",
            scope_label_joins!(),
            "WHERE a.id = $1"
        ))
        .bind(id)
        .fetch_one(&mut *tx)
        .await?;
    tx.commit().await?;

    if body.scope_type == "section" {
        let from = crate::mail_sender::sending_address(
            &state.control,
            access.user.tenant.record.context.tenant_id.as_uuid(),
        )
        .await;
        notify_section(
            access.db(),
            &state.mailer,
            from.as_deref(),
            &state.pusher,
            body.scope_id.expect("checked above"),
            &title,
            &text,
        )
        .await;
    }

    Ok((
        StatusCode::CREATED,
        Json(Announcement {
            id,
            scope_type: body.scope_type,
            scope_id: body.scope_id,
            scope_label,
            title,
            body: text,
            created_by_name,
            created_at,
            read: true,
        }),
    ))
}

/// Emails and pushes to a section's actively-enrolled students. Best-effort:
/// one bad address or device never stops the rest, and a delivery failure
/// never fails the announcement itself (it's already been posted in-app).
async fn notify_section(
    tenant_db: &sqlx::PgPool,
    mailer: &mlms_mail::Mailer,
    from: Option<&str>,
    pusher: &mlms_push::Pusher,
    section_id: Uuid,
    title: &str,
    body: &str,
) {
    let recipients: Vec<(Uuid, Option<String>)> = match sqlx::query_as(
        "SELECT u.id, u.email FROM enrollments e JOIN users u ON u.id = e.student_user_id \
         WHERE e.section_id = $1 AND e.status = 'active'",
    )
    .bind(section_id)
    .fetch_all(tenant_db)
    .await
    {
        Ok(rows) => rows,
        Err(err) => {
            tracing::warn!(error = %err, "looking up announcement recipients failed");
            return;
        }
    };
    for (user_id, email) in recipients {
        if let Some(email) = email
            && mlms_notify::email_enabled(tenant_db, user_id, mlms_notify::kinds::ANNOUNCEMENT)
                .await
        {
            let message = Email {
                to: email.clone(),
                subject: format!("Announcement: {title}"),
                text: body.to_owned(),
            };
            if let Err(err) = mailer.send_as(message, from).await {
                tracing::warn!(error = %err, email, "sending an announcement email failed");
            }
        }
        mlms_notify::notify(
            tenant_db,
            pusher,
            mlms_notify::Notification {
                user_id,
                kind: mlms_notify::kinds::ANNOUNCEMENT,
                title,
                body,
            },
        )
        .await;
    }
}

#[utoipa::path(
    delete,
    path = "/v1/announcements/{id}",
    tag = "communication",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Announcement id")),
    responses(
        (status = 204, description = "Deleted"),
        (status = 403, description = "Missing announcement.manage for the scope", body = ProblemDetails),
        (status = 404, description = "No such announcement", body = ProblemDetails)
    )
)]
async fn delete_announcement(access: Access, Path(id): Path<Uuid>) -> Result<StatusCode, ApiError> {
    let mut tx = access.db().begin().await?;
    let row: Option<(String, Option<Uuid>)> =
        sqlx::query_as("SELECT scope_type, scope_id FROM announcements WHERE id = $1")
            .bind(id)
            .fetch_optional(&mut *tx)
            .await?;
    let (scope_type, scope_id) =
        row.ok_or_else(|| ApiError::NotFound("No such announcement".into()))?;
    let resource = scope_resource(&mut tx, &scope_type, scope_id).await?;
    access.require(keys::ANNOUNCEMENT_MANAGE, &resource)?;
    sqlx::query("DELETE FROM announcements WHERE id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    audit::record(
        &mut tx,
        access.user_id(),
        "announcement.deleted",
        "announcement",
        &id.to_string(),
        json!({}),
    )
    .await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    post,
    path = "/v1/announcements/{id}/read",
    tag = "communication",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Announcement id")),
    responses(
        (status = 204, description = "Marked read"),
        (status = 403, description = "Not visible to you", body = ProblemDetails),
        (status = 404, description = "No such announcement", body = ProblemDetails)
    )
)]
async fn mark_read(access: Access, Path(id): Path<Uuid>) -> Result<StatusCode, ApiError> {
    let mut conn = access.db().acquire().await?;
    let row: Option<(String, Option<Uuid>)> =
        sqlx::query_as("SELECT scope_type, scope_id FROM announcements WHERE id = $1")
            .bind(id)
            .fetch_optional(&mut *conn)
            .await?;
    let (scope_type, scope_id) =
        row.ok_or_else(|| ApiError::NotFound("No such announcement".into()))?;
    if !can_view(&access, &mut conn, &scope_type, scope_id, access.user_id()).await? {
        return Err(forbidden());
    }
    sqlx::query(
        "INSERT INTO announcement_reads (announcement_id, user_id) VALUES ($1, $2) \
         ON CONFLICT (announcement_id, user_id) DO NOTHING",
    )
    .bind(id)
    .bind(access.user_id())
    .execute(&mut *conn)
    .await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Debug, Serialize, ToSchema)]
pub struct PostableDepartment {
    pub id: Uuid,
    pub name: String,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct PostableSection {
    pub id: Uuid,
    #[schema(example = "CS101")]
    pub course_code: String,
    pub course_title: String,
    #[schema(example = "A")]
    pub section_code: String,
    pub term_name: String,
}

/// The scopes the signed-in user has `announcement.manage` for, so the
/// compose UI only offers what would actually be accepted — the
/// organisation, individual departments, and individual sections, each
/// checked with the same scope-covering rules `create_announcement` itself
/// enforces (so an organisation-wide grant lists every department and
/// section too).
#[derive(Debug, Serialize, ToSchema)]
pub struct PostableScopes {
    pub organization: bool,
    pub departments: Vec<PostableDepartment>,
    pub sections: Vec<PostableSection>,
}

#[utoipa::path(
    get,
    path = "/v1/announcements/postable-scopes",
    tag = "communication",
    security(("bearer" = [])),
    responses((status = 200, description = "Scopes the caller can post an announcement to", body = PostableScopes))
)]
async fn postable_scopes(access: Access) -> Result<Json<PostableScopes>, ApiError> {
    let mut conn = access.db().acquire().await?;
    let organization = access.allows(keys::ANNOUNCEMENT_MANAGE, &Resource::ORGANIZATION);

    #[derive(sqlx::FromRow)]
    struct DeptRow {
        id: Uuid,
        campus_id: Option<Uuid>,
        name: String,
    }
    let dept_rows: Vec<DeptRow> =
        sqlx::query_as("SELECT id, campus_id, name FROM departments ORDER BY name")
            .fetch_all(&mut *conn)
            .await?;
    let departments = dept_rows
        .into_iter()
        .filter(|dept| {
            access.allows(
                keys::ANNOUNCEMENT_MANAGE,
                &Resource::unit(dept.campus_id, Some(dept.id)),
            )
        })
        .map(|dept| PostableDepartment {
            id: dept.id,
            name: dept.name,
        })
        .collect();

    #[derive(sqlx::FromRow)]
    struct SectionRow {
        id: Uuid,
        course_code: String,
        course_title: String,
        section_code: String,
        term_name: String,
    }
    let section_rows: Vec<SectionRow> = sqlx::query_as(
        "SELECT s.id, c.code AS course_code, c.title AS course_title, \
         s.code AS section_code, t.name AS term_name \
         FROM sections s \
         JOIN course_offerings o ON o.id = s.offering_id \
         JOIN courses c ON c.id = o.course_id \
         JOIN terms t ON t.id = o.term_id \
         ORDER BY t.starts_on DESC, c.code, s.code",
    )
    .fetch_all(&mut *conn)
    .await?;
    let mut sections = Vec::new();
    for row in section_rows {
        let resource = section_resource(&mut conn, row.id).await?;
        if access.allows(keys::ANNOUNCEMENT_MANAGE, &resource) {
            sections.push(PostableSection {
                id: row.id,
                course_code: row.course_code,
                course_title: row.course_title,
                section_code: row.section_code,
                term_name: row.term_name,
            });
        }
    }

    Ok(Json(PostableScopes {
        organization,
        departments,
        sections,
    }))
}

/// A linked student's visible announcements, for their guardian (PLAN.md
/// §6's guardian portal) — see [`visible_to_student`].
#[utoipa::path(
    get,
    path = "/v1/guardian/students/{id}/announcements",
    tag = "communication",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Student user id")),
    responses(
        (status = 200, description = "Visible announcements", body = [Announcement]),
        (status = 403, description = "Not a guardian of this student", body = ProblemDetails),
        (status = 404, description = "No such student", body = ProblemDetails)
    )
)]
async fn guardian_student_announcements(
    access: Access,
    Path(student_id): Path<Uuid>,
) -> Result<Json<Vec<Announcement>>, ApiError> {
    let mut conn = access.db().acquire().await?;
    let student = crate::students::fetch_student(&mut conn, student_id).await?;
    if !crate::students::guardian_can_view(&mut conn, access.user_id(), student_id).await? {
        return Err(forbidden());
    }
    Ok(Json(visible_to_student(&access, &student).await?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn titles_and_bodies_are_checked() {
        assert!(normalise("Reminder", "Class moved to Room 2").is_ok());
        assert!(normalise("", "x").is_err());
        assert!(normalise(&"x".repeat(201), "x").is_err());
        assert!(normalise("x", "").is_err());
        assert!(normalise("x", &"x".repeat(10_001)).is_err());
    }
}
