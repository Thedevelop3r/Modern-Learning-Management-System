//! Online admissions pipeline (PLAN.md §6 in full: online
//! application forms, document upload, application review pipeline,
//! entrance test scheduling, merit lists and offer letters). A public
//! applicant submits directly against a program with no account or
//! session of their own; staff review the queue, optionally schedule and
//! score an entrance test, and either reject the application or accept
//! it, which creates a real student account the same way
//! `students::insert_student` already does for direct admission --
//! auto-issuing an offer letter (`certificates::issue_to_student`) if the
//! org has defined a template of that kind.
//!
//! An application's own id doubles as its access token for attaching
//! documents to it -- an unguessable v4 UUID, the same trust level as a
//! share link, since there's no login for someone who doesn't have an
//! account yet.
//!
//! An entrance test sits directly on `applications` (date/time/room/score
//! columns, mirroring `exams.rs`'s own scheduling shape) since each
//! application has at most one; a merit list is a plain ranking query over
//! that score, not a stored resource of its own.
//!
//! Admission analytics (funnel,
//! conversion by program) is a live count over `applications` too --
//! the same "nothing new stored" shape `analytics.rs`'s own dashboard
//! summary already established for its own numbers.

use std::time::Duration;

use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use mlms_core::new_id;
use mlms_http_common::rate_limit::ClientIp;
use mlms_http_common::{ApiError, ProblemDetails};
use mlms_rbac::{Resource, keys};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::PgConnection;
use utoipa::{IntoParams, ToSchema};
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;
use uuid::Uuid;

use crate::AppState;
use crate::accounts::{self, normalise_email};
use crate::audit;
use crate::authz::Access;
use crate::certificates;
use crate::credentials::{self, Occasion};
use crate::programs::Program;
use crate::storage::{bucket_name, bucket_name_for_tenant, safe_file_name};
use crate::students::{
    AdmittedStudent, GuardianInput, NewStudent, guardian_passwords, insert_student,
    is_calendar_date, normalise_phone,
};
use crate::tenant::Tenant;

const UPLOAD_URL_TTL: Duration = Duration::from_secs(15 * 60);
const DOWNLOAD_URL_TTL: Duration = Duration::from_secs(5 * 60);
const MAX_FILE_BYTES: i64 = 500 * 1024 * 1024;

pub fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(public_programs))
        .routes(routes!(submit_application))
        .routes(routes!(upload_application_document))
        .routes(routes!(list_applications))
        .routes(routes!(get_application))
        .routes(routes!(download_application_document))
        .routes(routes!(update_application_status))
        .routes(routes!(accept_application))
        .routes(routes!(schedule_entrance_test))
        .routes(routes!(record_entrance_test_score))
        .routes(routes!(merit_list))
        .routes(routes!(admissions_funnel))
        .routes(routes!(admissions_funnel_by_program))
}

/// Programs a public applicant may apply to.
#[utoipa::path(
    get,
    path = "/v1/public/programs",
    tag = "admissions",
    responses((status = 200, description = "Programs", body = [Program]))
)]
async fn public_programs(tenant: Tenant) -> Result<Json<Vec<Program>>, ApiError> {
    let programs: Vec<Program> =
        sqlx::query_as("SELECT id, code, name, department_id FROM programs ORDER BY name")
            .fetch_all(&tenant.db)
            .await?;
    Ok(Json(programs))
}

pub(crate) fn normalise_applicant_name(value: &str, field: &str) -> Result<String, ApiError> {
    let value = value.trim();
    if value.is_empty() || value.chars().count() > 100 {
        return Err(ApiError::Unprocessable(format!(
            "{field} must be 1-100 characters"
        )));
    }
    Ok(value.to_owned())
}

fn normalise_test_date(value: &str) -> Result<String, ApiError> {
    let value = value.trim();
    if is_calendar_date(value) {
        Ok(value.to_owned())
    } else {
        Err(ApiError::Unprocessable("Dates use YYYY-MM-DD".into()))
    }
}

/// `HH:MM`, hours 00–23 and minutes 00–59 (`exams.rs`'s own precedent).
fn normalise_test_time(value: &str) -> Result<String, ApiError> {
    let value = value.trim();
    let bytes = value.as_bytes();
    let valid = bytes.len() == 5
        && bytes[2] == b':'
        && bytes[0..2].iter().all(u8::is_ascii_digit)
        && bytes[3..5].iter().all(u8::is_ascii_digit)
        && value[0..2].parse::<u32>().is_ok_and(|h| h < 24)
        && value[3..5].parse::<u32>().is_ok_and(|m| m < 60);
    if valid {
        Ok(value.to_owned())
    } else {
        Err(ApiError::Unprocessable("Times use 24-hour HH:MM".into()))
    }
}

fn normalise_test_room(value: Option<&str>) -> Result<Option<String>, ApiError> {
    let Some(room) = value.map(str::trim).filter(|r| !r.is_empty()) else {
        return Ok(None);
    };
    if room.chars().count() > 100 {
        return Err(ApiError::Unprocessable(
            "Room must be at most 100 characters".into(),
        ));
    }
    Ok(Some(room.to_owned()))
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct SubmitApplicationBody {
    pub program_id: Uuid,
    #[schema(example = "Ayesha")]
    pub first_name: String,
    #[schema(example = "Malik")]
    pub last_name: String,
    /// `YYYY-MM-DD`.
    #[schema(example = "2010-04-12")]
    pub date_of_birth: Option<String>,
    #[schema(example = "ayesha.applicant@example.com")]
    pub email: String,
    pub phone: Option<String>,
    /// A parent/guardian's details, needed for a minor applicant to later
    /// be accepted (the same rule direct admission already enforces).
    pub guardian_name: Option<String>,
    pub guardian_email: Option<String>,
    pub guardian_phone: Option<String>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct SubmittedApplication {
    pub id: Uuid,
}

/// Submits an application against a program. Public -- no account needed.
#[utoipa::path(
    post,
    path = "/v1/public/applications",
    tag = "admissions",
    request_body = SubmitApplicationBody,
    responses(
        (status = 201, description = "Submitted", body = SubmittedApplication),
        (status = 422, description = "Invalid input, or no such program", body = ProblemDetails),
        (status = 429, description = "Too many applications from this network", body = ProblemDetails)
    )
)]
async fn submit_application(
    State(state): State<AppState>,
    tenant: Tenant,
    client_ip: ClientIp,
    Json(body): Json<SubmitApplicationBody>,
) -> Result<(StatusCode, Json<SubmittedApplication>), ApiError> {
    state.limits.applications.check(client_ip).await?;
    {
        let mut conn = tenant.db.acquire().await?;
        if crate::portal::requires_account(&mut conn).await? {
            return Err(ApiError::Forbidden(
                "Applications are made from an applicant account on the admission portal".into(),
            ));
        }
    }
    let first_name = normalise_applicant_name(&body.first_name, "first_name")?;
    let last_name = normalise_applicant_name(&body.last_name, "last_name")?;
    let date_of_birth = match body.date_of_birth.as_deref().map(str::trim) {
        None | Some("") => None,
        Some(date) if crate::students::is_calendar_date(date) => Some(date.to_owned()),
        Some(_) => {
            return Err(ApiError::Unprocessable(
                "Dates of birth use YYYY-MM-DD".into(),
            ));
        }
    };
    let email = normalise_email(&body.email)?;
    let phone = normalise_phone(body.phone.as_deref())?;
    let guardian_name = body
        .guardian_name
        .as_deref()
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .map(|name| normalise_applicant_name(name, "guardian_name"))
        .transpose()?;
    let guardian_email = body
        .guardian_email
        .as_deref()
        .filter(|email| !email.trim().is_empty())
        .map(normalise_email)
        .transpose()?;
    let guardian_phone = normalise_phone(body.guardian_phone.as_deref())?;

    let mut conn = tenant.db.acquire().await?;
    let program_exists: bool =
        sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM programs WHERE id = $1)")
            .bind(body.program_id)
            .fetch_one(&mut *conn)
            .await?;
    if !program_exists {
        return Err(ApiError::Unprocessable("No such program".into()));
    }

    let id = new_id();
    sqlx::query(
        "INSERT INTO applications \
             (id, program_id, first_name, last_name, date_of_birth, email, phone, \
              guardian_name, guardian_email, guardian_phone) \
         VALUES ($1, $2, $3, $4, $5::date, $6, $7, $8, $9, $10)",
    )
    .bind(id)
    .bind(body.program_id)
    .bind(&first_name)
    .bind(&last_name)
    .bind(&date_of_birth)
    .bind(&email)
    .bind(&phone)
    .bind(&guardian_name)
    .bind(&guardian_email)
    .bind(&guardian_phone)
    .execute(&mut *conn)
    .await?;
    Ok((StatusCode::CREATED, Json(SubmittedApplication { id })))
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct RequestDocumentUploadBody {
    pub file_name: String,
    pub content_type: String,
    pub file_size: i64,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct DocumentUpload {
    pub document_id: Uuid,
    pub upload_url: String,
    pub expires_in: u64,
}

/// Requests a presigned URL to attach a document to an already-submitted
/// application. Public -- the application id is the only credential.
#[utoipa::path(
    post,
    path = "/v1/public/applications/{id}/documents",
    tag = "admissions",
    request_body = RequestDocumentUploadBody,
    params(("id" = Uuid, Path, description = "Application id")),
    responses(
        (status = 201, description = "Upload URL", body = DocumentUpload),
        (status = 404, description = "No such application", body = ProblemDetails),
        (status = 422, description = "Invalid file_name, content_type or file_size", body = ProblemDetails),
        (status = 429, description = "Too many requests from this network", body = ProblemDetails)
    )
)]
async fn upload_application_document(
    State(state): State<AppState>,
    tenant: Tenant,
    client_ip: ClientIp,
    Path(application_id): Path<Uuid>,
    Json(body): Json<RequestDocumentUploadBody>,
) -> Result<(StatusCode, Json<DocumentUpload>), ApiError> {
    state.limits.applications.check(client_ip).await?;
    {
        let mut conn = tenant.db.acquire().await?;
        if crate::portal::requires_account(&mut conn).await? {
            return Err(ApiError::Forbidden(
                "Documents are added from an applicant account on the admission portal".into(),
            ));
        }
    }
    let exists: bool =
        sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM applications WHERE id = $1)")
            .bind(application_id)
            .fetch_one(&tenant.db)
            .await?;
    if !exists {
        return Err(ApiError::NotFound("No such application".into()));
    }
    let upload = presign_document(&state, &tenant, application_id, &body).await?;
    Ok((StatusCode::CREATED, Json(upload)))
}

/// Records a document against `application_id` and returns a presigned
/// upload URL for it. The caller has already checked the application exists
/// and may be added to.
pub(crate) async fn presign_document(
    state: &AppState,
    tenant: &Tenant,
    application_id: Uuid,
    body: &RequestDocumentUploadBody,
) -> Result<DocumentUpload, ApiError> {
    let file_name = body.file_name.trim();
    if file_name.is_empty() || file_name.chars().count() > 255 {
        return Err(ApiError::Unprocessable("Invalid file_name".into()));
    }
    let content_type = body.content_type.trim();
    if content_type.is_empty() {
        return Err(ApiError::Unprocessable("Invalid content_type".into()));
    }
    if !(0..=MAX_FILE_BYTES).contains(&body.file_size) {
        return Err(ApiError::Unprocessable(format!(
            "file_size must be 0-{MAX_FILE_BYTES} bytes"
        )));
    }

    let mut conn = tenant.db.acquire().await?;
    let document_id = new_id();
    let key = format!(
        "applications/{application_id}/documents/{document_id}/{}",
        safe_file_name(file_name)
    );
    let bucket = bucket_name_for_tenant(state, tenant);
    let upload_url =
        mlms_storage::presign_upload(&state.storage, &bucket, &key, content_type, UPLOAD_URL_TTL)
            .await
            .map_err(ApiError::Internal)?;

    sqlx::query(
        "INSERT INTO application_documents \
             (id, application_id, storage_key, file_name, file_size, content_type) \
         VALUES ($1, $2, $3, $4, $5, $6)",
    )
    .bind(document_id)
    .bind(application_id)
    .bind(&key)
    .bind(file_name)
    .bind(body.file_size)
    .bind(content_type)
    .execute(&mut *conn)
    .await?;

    Ok(DocumentUpload {
        document_id,
        upload_url,
        expires_in: UPLOAD_URL_TTL.as_secs(),
    })
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct ApplicationSummary {
    pub id: Uuid,
    pub program_id: Uuid,
    #[schema(example = "BSCS")]
    pub program_code: String,
    pub program_name: String,
    pub first_name: String,
    pub last_name: String,
    pub email: String,
    /// `submitted`, `under_review`, `accepted`, `rejected` or `withdrawn`.
    pub status: String,
    pub submitted_at: String,
    /// The applicant account it came from; `null` for an anonymous one.
    pub applicant_id: Option<Uuid>,
    /// The applicant signed up with a development fake inbox.
    pub uses_fake_email: bool,
}

/// `SELECT` for [`ApplicationSummary`] followed by the given clause.
macro_rules! application_select {
    ($rest:literal) => {
        concat!(
            "SELECT a.id, a.program_id, p.code AS program_code, p.name AS program_name, \
             a.first_name, a.last_name, a.email, a.status, \
             to_json(a.submitted_at) #>> '{}' AS submitted_at, a.applicant_id, \
             coalesce(ap.uses_fake_email, false) AS uses_fake_email \
             FROM applications a JOIN programs p ON p.id = a.program_id \
             LEFT JOIN applicants ap ON ap.id = a.applicant_id ",
            $rest
        )
    };
}

#[derive(Debug, Deserialize, IntoParams)]
pub struct ApplicationQuery {
    pub status: Option<String>,
    pub program_id: Option<Uuid>,
}

/// The admissions queue, newest first.
#[utoipa::path(
    get,
    path = "/v1/applications",
    tag = "admissions",
    security(("bearer" = [])),
    params(ApplicationQuery),
    responses(
        (status = 200, description = "Applications", body = [ApplicationSummary]),
        (status = 403, description = "Missing admissions.review", body = ProblemDetails)
    )
)]
async fn list_applications(
    access: Access,
    Query(query): Query<ApplicationQuery>,
) -> Result<Json<Vec<ApplicationSummary>>, ApiError> {
    access.require(keys::ADMISSIONS_REVIEW, &Resource::ORGANIZATION)?;
    let applications = sqlx::query_as(application_select!(
        "WHERE ($1::text IS NULL OR a.status = $1) \
           AND ($2::uuid IS NULL OR a.program_id = $2) \
         ORDER BY a.submitted_at DESC"
    ))
    .bind(query.status)
    .bind(query.program_id)
    .fetch_all(access.db())
    .await?;
    Ok(Json(applications))
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct ApplicationDocument {
    pub id: Uuid,
    pub file_name: String,
    pub file_size: i64,
    pub content_type: String,
    pub uploaded_at: String,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ApplicationDetail {
    #[serde(flatten)]
    pub summary: ApplicationSummary,
    pub date_of_birth: Option<String>,
    pub phone: Option<String>,
    pub guardian_name: Option<String>,
    pub guardian_email: Option<String>,
    pub guardian_phone: Option<String>,
    pub review_notes: Option<String>,
    pub decided_at: Option<String>,
    pub student_user_id: Option<Uuid>,
    #[schema(example = "2026-11-02")]
    pub entrance_test_date: Option<String>,
    #[schema(example = "09:00")]
    pub entrance_test_starts_at: Option<String>,
    #[schema(example = "11:00")]
    pub entrance_test_ends_at: Option<String>,
    pub entrance_test_room: Option<String>,
    pub entrance_test_score: Option<f64>,
    pub documents: Vec<ApplicationDocument>,
    /// Answers to the portal's own questions, in the form's order.
    pub answers: Vec<crate::applicants::Answer>,
}

/// [`ApplicationDetail`] with an empty `documents` list; callers that need
/// them fetch and attach separately (mirroring `quizzes.rs`'s own
/// attempt-plus-answers shape).
async fn fetch_application(
    conn: &mut PgConnection,
    id: Uuid,
) -> Result<ApplicationDetail, ApiError> {
    #[derive(sqlx::FromRow)]
    struct Row {
        #[sqlx(flatten)]
        summary: ApplicationSummary,
        date_of_birth: Option<String>,
        phone: Option<String>,
        guardian_name: Option<String>,
        guardian_email: Option<String>,
        guardian_phone: Option<String>,
        review_notes: Option<String>,
        decided_at: Option<String>,
        student_user_id: Option<Uuid>,
        entrance_test_date: Option<String>,
        entrance_test_starts_at: Option<String>,
        entrance_test_ends_at: Option<String>,
        entrance_test_room: Option<String>,
        entrance_test_score: Option<f64>,
    }
    let row: Row = sqlx::query_as(
        "SELECT a.id, a.program_id, p.code AS program_code, p.name AS program_name, \
             a.first_name, a.last_name, a.email, a.status, \
             to_json(a.submitted_at) #>> '{}' AS submitted_at, a.applicant_id, \
             coalesce(ap.uses_fake_email, false) AS uses_fake_email, \
             to_char(a.date_of_birth, 'YYYY-MM-DD') AS date_of_birth, a.phone, \
             a.guardian_name, a.guardian_email, a.guardian_phone, a.review_notes, \
             to_json(a.decided_at) #>> '{}' AS decided_at, a.student_user_id, \
             to_char(a.entrance_test_date, 'YYYY-MM-DD') AS entrance_test_date, \
             to_char(a.entrance_test_starts_at, 'HH24:MI') AS entrance_test_starts_at, \
             to_char(a.entrance_test_ends_at, 'HH24:MI') AS entrance_test_ends_at, \
             a.entrance_test_room, a.entrance_test_score::float8 AS entrance_test_score \
         FROM applications a JOIN programs p ON p.id = a.program_id \
         LEFT JOIN applicants ap ON ap.id = a.applicant_id \
         WHERE a.id = $1",
    )
    .bind(id)
    .fetch_optional(&mut *conn)
    .await?
    .ok_or_else(|| ApiError::NotFound("No such application".into()))?;
    Ok(ApplicationDetail {
        summary: row.summary,
        date_of_birth: row.date_of_birth,
        phone: row.phone,
        guardian_name: row.guardian_name,
        guardian_email: row.guardian_email,
        guardian_phone: row.guardian_phone,
        review_notes: row.review_notes,
        decided_at: row.decided_at,
        student_user_id: row.student_user_id,
        entrance_test_date: row.entrance_test_date,
        entrance_test_starts_at: row.entrance_test_starts_at,
        entrance_test_ends_at: row.entrance_test_ends_at,
        entrance_test_room: row.entrance_test_room,
        entrance_test_score: row.entrance_test_score,
        documents: Vec::new(),
        answers: sqlx::query_as(
            "SELECT label, value FROM application_answers WHERE application_id = $1 \
             ORDER BY position",
        )
        .bind(id)
        .fetch_all(&mut *conn)
        .await?,
    })
}

/// One application's full detail, with its attached documents.
#[utoipa::path(
    get,
    path = "/v1/applications/{id}",
    tag = "admissions",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Application id")),
    responses(
        (status = 200, description = "Application", body = ApplicationDetail),
        (status = 403, description = "Missing admissions.review", body = ProblemDetails),
        (status = 404, description = "No such application", body = ProblemDetails)
    )
)]
async fn get_application(
    access: Access,
    Path(id): Path<Uuid>,
) -> Result<Json<ApplicationDetail>, ApiError> {
    access.require(keys::ADMISSIONS_REVIEW, &Resource::ORGANIZATION)?;
    let mut conn = access.db().acquire().await?;
    let mut detail = fetch_application(&mut conn, id).await?;
    detail.documents = sqlx::query_as(
        "SELECT id, file_name, file_size, content_type, \
         to_json(uploaded_at) #>> '{}' AS uploaded_at \
         FROM application_documents WHERE application_id = $1 ORDER BY uploaded_at",
    )
    .bind(id)
    .fetch_all(&mut *conn)
    .await?;
    Ok(Json(detail))
}

/// A short-lived URL to download one of an application's documents.
#[utoipa::path(
    get,
    path = "/v1/applications/{id}/documents/{document_id}/download",
    tag = "admissions",
    security(("bearer" = [])),
    params(
        ("id" = Uuid, Path, description = "Application id"),
        ("document_id" = Uuid, Path, description = "Document id")
    ),
    responses(
        (status = 200, description = "Download URL", body = crate::coursework::DownloadUrl),
        (status = 403, description = "Missing admissions.review", body = ProblemDetails),
        (status = 404, description = "No such document", body = ProblemDetails)
    )
)]
async fn download_application_document(
    State(state): State<AppState>,
    access: Access,
    Path((application_id, document_id)): Path<(Uuid, Uuid)>,
) -> Result<Json<crate::coursework::DownloadUrl>, ApiError> {
    access.require(keys::ADMISSIONS_REVIEW, &Resource::ORGANIZATION)?;
    let key: Option<String> = sqlx::query_scalar(
        "SELECT storage_key FROM application_documents WHERE id = $1 AND application_id = $2",
    )
    .bind(document_id)
    .bind(application_id)
    .fetch_optional(access.db())
    .await?;
    let key = key.ok_or_else(|| ApiError::NotFound("No such document".into()))?;
    let bucket = bucket_name(&state, &access);
    let url = mlms_storage::presign_download(&state.storage, &bucket, &key, DOWNLOAD_URL_TTL)
        .await
        .map_err(ApiError::Internal)?;
    Ok(Json(crate::coursework::DownloadUrl {
        url,
        expires_in: DOWNLOAD_URL_TTL.as_secs(),
    }))
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct UpdateStatusBody {
    /// `under_review` or `rejected`. Use `POST .../accept` to accept.
    pub status: String,
    pub notes: Option<String>,
}

fn normalise_review_notes(value: Option<&str>) -> Result<Option<String>, ApiError> {
    let Some(notes) = value.map(str::trim).filter(|n| !n.is_empty()) else {
        return Ok(None);
    };
    if notes.chars().count() > 2000 {
        return Err(ApiError::Unprocessable(
            "Notes must be at most 2000 characters".into(),
        ));
    }
    Ok(Some(notes.to_owned()))
}

/// Moves an application to `under_review` or `rejected`. Only a
/// `submitted`/`under_review` application may change; use the dedicated
/// accept endpoint to move to `accepted`.
#[utoipa::path(
    patch,
    path = "/v1/applications/{id}/status",
    tag = "admissions",
    security(("bearer" = [])),
    request_body = UpdateStatusBody,
    params(("id" = Uuid, Path, description = "Application id")),
    responses(
        (status = 200, description = "Updated", body = ApplicationDetail),
        (status = 403, description = "Missing admissions.review", body = ProblemDetails),
        (status = 404, description = "No such application", body = ProblemDetails),
        (status = 422, description = "Invalid status, or already decided", body = ProblemDetails)
    )
)]
async fn update_application_status(
    State(state): State<AppState>,
    access: Access,
    Path(id): Path<Uuid>,
    Json(body): Json<UpdateStatusBody>,
) -> Result<Json<ApplicationDetail>, ApiError> {
    access.require(keys::ADMISSIONS_REVIEW, &Resource::ORGANIZATION)?;
    if !matches!(body.status.as_str(), "under_review" | "rejected") {
        return Err(ApiError::Unprocessable(
            "status must be under_review or rejected".into(),
        ));
    }
    let notes = normalise_review_notes(body.notes.as_deref())?;

    let mut tx = access.db().begin().await?;
    let current_status: Option<String> =
        sqlx::query_scalar("SELECT status FROM applications WHERE id = $1")
            .bind(id)
            .fetch_optional(&mut *tx)
            .await?;
    let current_status =
        current_status.ok_or_else(|| ApiError::NotFound("No such application".into()))?;
    if matches!(
        current_status.as_str(),
        "accepted" | "rejected" | "withdrawn"
    ) {
        return Err(ApiError::Unprocessable(
            "This application has already been decided or withdrawn".into(),
        ));
    }
    let changed = current_status != body.status;

    let decided = body.status == "rejected";
    sqlx::query(
        "UPDATE applications SET status = $1, review_notes = $2, \
         decided_by = CASE WHEN $3 THEN $4 END, decided_at = CASE WHEN $3 THEN now() END \
         WHERE id = $5",
    )
    .bind(&body.status)
    .bind(&notes)
    .bind(decided)
    .bind(access.user_id())
    .bind(id)
    .execute(&mut *tx)
    .await?;
    audit::record(
        &mut tx,
        access.user_id(),
        "application.status_changed",
        "application",
        &id.to_string(),
        json!({ "status": body.status }),
    )
    .await?;

    let detail = fetch_application(&mut tx, id).await?;
    tx.commit().await?;

    if changed {
        let kind = if decided {
            "application_rejected"
        } else {
            "application_under_review"
        };
        crate::admission_mail::send_for_application(
            &state,
            &access.user.tenant,
            id,
            kind,
            &[("notes", notes.as_deref().unwrap_or(""))],
        )
        .await;
    }
    Ok(Json(detail))
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct EntranceTestBody {
    #[schema(example = "2026-11-02")]
    pub test_date: String,
    #[schema(example = "09:00")]
    pub starts_at: String,
    #[schema(example = "11:00")]
    pub ends_at: String,
    pub room: Option<String>,
}

/// Schedules (or reschedules) an application's entrance test. Refused once
/// the application has been decided -- there's nothing left to prepare a
/// candidate for at that point.
#[utoipa::path(
    put,
    path = "/v1/applications/{id}/entrance-test",
    tag = "admissions",
    security(("bearer" = [])),
    request_body = EntranceTestBody,
    params(("id" = Uuid, Path, description = "Application id")),
    responses(
        (status = 200, description = "Scheduled", body = ApplicationDetail),
        (status = 403, description = "Missing admissions.review", body = ProblemDetails),
        (status = 404, description = "No such application", body = ProblemDetails),
        (status = 422, description = "Invalid date, times or room, or already decided", body = ProblemDetails)
    )
)]
async fn schedule_entrance_test(
    State(state): State<AppState>,
    access: Access,
    Path(id): Path<Uuid>,
    Json(body): Json<EntranceTestBody>,
) -> Result<Json<ApplicationDetail>, ApiError> {
    access.require(keys::ADMISSIONS_REVIEW, &Resource::ORGANIZATION)?;
    let test_date = normalise_test_date(&body.test_date)?;
    let starts_at = normalise_test_time(&body.starts_at)?;
    let ends_at = normalise_test_time(&body.ends_at)?;
    if ends_at <= starts_at {
        return Err(ApiError::Unprocessable(
            "ends_at must be after starts_at".into(),
        ));
    }
    let room = normalise_test_room(body.room.as_deref())?;

    let mut tx = access.db().begin().await?;
    let status: Option<String> =
        sqlx::query_scalar("SELECT status FROM applications WHERE id = $1")
            .bind(id)
            .fetch_optional(&mut *tx)
            .await?;
    let status = status.ok_or_else(|| ApiError::NotFound("No such application".into()))?;
    if matches!(status.as_str(), "accepted" | "rejected" | "withdrawn") {
        return Err(ApiError::Unprocessable(
            "This application has already been decided or withdrawn".into(),
        ));
    }
    sqlx::query(
        "UPDATE applications SET entrance_test_date = $1::date, \
         entrance_test_starts_at = $2::time, entrance_test_ends_at = $3::time, \
         entrance_test_room = $4 WHERE id = $5",
    )
    .bind(&test_date)
    .bind(&starts_at)
    .bind(&ends_at)
    .bind(&room)
    .bind(id)
    .execute(&mut *tx)
    .await?;
    audit::record(
        &mut tx,
        access.user_id(),
        "application.entrance_test_scheduled",
        "application",
        &id.to_string(),
        json!({ "test_date": test_date, "starts_at": starts_at, "ends_at": ends_at }),
    )
    .await?;
    let detail = fetch_application(&mut tx, id).await?;
    tx.commit().await?;
    crate::admission_mail::send_for_application(
        &state,
        &access.user.tenant,
        id,
        "entrance_test_scheduled",
        &[],
    )
    .await;
    Ok(Json(detail))
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct EntranceTestScoreBody {
    pub score: f64,
}

/// Records (or corrects) an application's entrance test score.
#[utoipa::path(
    put,
    path = "/v1/applications/{id}/entrance-test/score",
    tag = "admissions",
    security(("bearer" = [])),
    request_body = EntranceTestScoreBody,
    params(("id" = Uuid, Path, description = "Application id")),
    responses(
        (status = 200, description = "Recorded", body = ApplicationDetail),
        (status = 403, description = "Missing admissions.review", body = ProblemDetails),
        (status = 404, description = "No such application", body = ProblemDetails),
        (status = 422, description = "Score must be zero or a positive number", body = ProblemDetails)
    )
)]
async fn record_entrance_test_score(
    access: Access,
    Path(id): Path<Uuid>,
    Json(body): Json<EntranceTestScoreBody>,
) -> Result<Json<ApplicationDetail>, ApiError> {
    access.require(keys::ADMISSIONS_REVIEW, &Resource::ORGANIZATION)?;
    if !body.score.is_finite() || body.score < 0.0 {
        return Err(ApiError::Unprocessable(
            "score must be zero or a positive number".into(),
        ));
    }
    let mut tx = access.db().begin().await?;
    let result = sqlx::query("UPDATE applications SET entrance_test_score = $1 WHERE id = $2")
        .bind(body.score)
        .bind(id)
        .execute(&mut *tx)
        .await?;
    if result.rows_affected() == 0 {
        return Err(ApiError::NotFound("No such application".into()));
    }
    audit::record(
        &mut tx,
        access.user_id(),
        "application.entrance_test_scored",
        "application",
        &id.to_string(),
        json!({ "score": body.score }),
    )
    .await?;
    let detail = fetch_application(&mut tx, id).await?;
    tx.commit().await?;
    Ok(Json(detail))
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct MeritListEntry {
    pub application_id: Uuid,
    pub first_name: String,
    pub last_name: String,
    pub entrance_test_score: f64,
    /// `submitted`, `under_review`, `accepted` or `rejected`.
    pub status: String,
    /// 1-based, best score first; ties share a rank (`RANK()`, not
    /// `ROW_NUMBER()` -- two candidates with the same score are equally
    /// ranked, not arbitrarily ordered ahead of one another).
    pub rank: i64,
}

#[derive(Debug, Deserialize, IntoParams)]
pub struct MeritListQuery {
    pub program_id: Uuid,
}

/// A program's applicants ranked by entrance test score, best first --
/// only those actually scored (an application still awaiting its test
/// has nothing to rank). Not itself a decision: staff still accept or
/// reject through the existing endpoints below.
#[utoipa::path(
    get,
    path = "/v1/applications/merit-list",
    tag = "admissions",
    security(("bearer" = [])),
    params(MeritListQuery),
    responses(
        (status = 200, description = "Ranked applicants", body = [MeritListEntry]),
        (status = 403, description = "Missing admissions.review", body = ProblemDetails)
    )
)]
async fn merit_list(
    access: Access,
    Query(query): Query<MeritListQuery>,
) -> Result<Json<Vec<MeritListEntry>>, ApiError> {
    access.require(keys::ADMISSIONS_REVIEW, &Resource::ORGANIZATION)?;
    let entries = sqlx::query_as(
        "SELECT id AS application_id, first_name, last_name, \
         entrance_test_score::float8 AS entrance_test_score, status, \
         RANK() OVER (ORDER BY entrance_test_score DESC) AS rank \
         FROM applications \
         WHERE program_id = $1 AND entrance_test_score IS NOT NULL \
         ORDER BY entrance_test_score DESC, submitted_at",
    )
    .bind(query.program_id)
    .fetch_all(access.db())
    .await?;
    Ok(Json(entries))
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct AdmissionsFunnel {
    pub total: i64,
    pub submitted: i64,
    pub under_review: i64,
    pub accepted: i64,
    pub rejected: i64,
    pub withdrawn: i64,
    /// `accepted / total`; `null` with no applications yet.
    pub conversion_rate: Option<f64>,
}

fn conversion_rate(accepted: i64, total: i64) -> Option<f64> {
    (total > 0).then_some(accepted as f64 / total as f64)
}

/// The organisation-wide admissions funnel: how many applications sit at
/// each stage, and what share of everything submitted was ultimately
/// accepted (PLAN.md §6 last clause). A live count
/// over `applications`, the same "nothing new stored" shape
/// `analytics.rs`'s own summary already established for its own numbers.
#[utoipa::path(
    get,
    path = "/v1/applications/funnel",
    tag = "admissions",
    security(("bearer" = [])),
    responses(
        (status = 200, description = "Admissions funnel", body = AdmissionsFunnel),
        (status = 403, description = "Missing admissions.review", body = ProblemDetails)
    )
)]
async fn admissions_funnel(access: Access) -> Result<Json<AdmissionsFunnel>, ApiError> {
    access.require(keys::ADMISSIONS_REVIEW, &Resource::ORGANIZATION)?;
    #[derive(sqlx::FromRow)]
    struct Counts {
        total: i64,
        submitted: i64,
        under_review: i64,
        accepted: i64,
        rejected: i64,
        withdrawn: i64,
    }
    let counts: Counts = sqlx::query_as(
        "SELECT count(*) AS total, \
         count(*) FILTER (WHERE status = 'submitted') AS submitted, \
         count(*) FILTER (WHERE status = 'under_review') AS under_review, \
         count(*) FILTER (WHERE status = 'accepted') AS accepted, \
         count(*) FILTER (WHERE status = 'rejected') AS rejected, \
         count(*) FILTER (WHERE status = 'withdrawn') AS withdrawn \
         FROM applications",
    )
    .fetch_one(access.db())
    .await?;
    Ok(Json(AdmissionsFunnel {
        conversion_rate: conversion_rate(counts.accepted, counts.total),
        total: counts.total,
        submitted: counts.submitted,
        under_review: counts.under_review,
        accepted: counts.accepted,
        rejected: counts.rejected,
        withdrawn: counts.withdrawn,
    }))
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ProgramFunnel {
    pub program_id: Uuid,
    #[schema(example = "BSCS")]
    pub program_code: String,
    pub program_name: String,
    pub total: i64,
    pub submitted: i64,
    pub under_review: i64,
    pub accepted: i64,
    pub rejected: i64,
    /// `accepted / total`.
    pub conversion_rate: Option<f64>,
}

/// The same funnel, broken down by program -- only programs that have
/// actually received at least one application (PLAN.md's own "conversion
/// by program" wording), ordered by total applications, most first.
#[utoipa::path(
    get,
    path = "/v1/applications/funnel/by-program",
    tag = "admissions",
    security(("bearer" = [])),
    responses(
        (status = 200, description = "Per-program admissions funnel", body = [ProgramFunnel]),
        (status = 403, description = "Missing admissions.review", body = ProblemDetails)
    )
)]
async fn admissions_funnel_by_program(
    access: Access,
) -> Result<Json<Vec<ProgramFunnel>>, ApiError> {
    access.require(keys::ADMISSIONS_REVIEW, &Resource::ORGANIZATION)?;
    #[derive(sqlx::FromRow)]
    struct Row {
        program_id: Uuid,
        program_code: String,
        program_name: String,
        total: i64,
        submitted: i64,
        under_review: i64,
        accepted: i64,
        rejected: i64,
    }
    let rows: Vec<Row> = sqlx::query_as(
        "SELECT p.id AS program_id, p.code AS program_code, p.name AS program_name, \
         count(a.id) AS total, \
         count(a.id) FILTER (WHERE a.status = 'submitted') AS submitted, \
         count(a.id) FILTER (WHERE a.status = 'under_review') AS under_review, \
         count(a.id) FILTER (WHERE a.status = 'accepted') AS accepted, \
         count(a.id) FILTER (WHERE a.status = 'rejected') AS rejected \
         FROM programs p JOIN applications a ON a.program_id = p.id \
         GROUP BY p.id, p.code, p.name \
         ORDER BY count(a.id) DESC, p.name",
    )
    .fetch_all(access.db())
    .await?;
    Ok(Json(
        rows.into_iter()
            .map(|row| ProgramFunnel {
                conversion_rate: conversion_rate(row.accepted, row.total),
                program_id: row.program_id,
                program_code: row.program_code,
                program_name: row.program_name,
                total: row.total,
                submitted: row.submitted,
                under_review: row.under_review,
                accepted: row.accepted,
                rejected: row.rejected,
            })
            .collect(),
    ))
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct AcceptApplicationBody {
    /// Overrides the application's own program's placement.
    pub campus_id: Option<Uuid>,
    pub department_id: Option<Uuid>,
    /// Overrides the generated username.
    pub username: Option<String>,
    #[serde(default)]
    pub send_credentials: bool,
}

/// Accepts an application: creates a real student account from its
/// details (and a guardian, if one was given), the same way direct
/// admission does.
#[utoipa::path(
    post,
    path = "/v1/applications/{id}/accept",
    tag = "admissions",
    security(("bearer" = [])),
    request_body = AcceptApplicationBody,
    params(("id" = Uuid, Path, description = "Application id")),
    responses(
        (status = 201, description = "Accepted", body = AdmittedStudent),
        (status = 403, description = "Missing admissions.review, or student.admit there", body = ProblemDetails),
        (status = 404, description = "No such application", body = ProblemDetails),
        (status = 409, description = "Username, email or guardian link already used, or the organisation's plan has reached its student limit", body = ProblemDetails),
        (status = 422, description = "Already decided, or a minor without guardian details", body = ProblemDetails)
    )
)]
async fn accept_application(
    State(state): State<AppState>,
    access: Access,
    Path(id): Path<Uuid>,
    Json(body): Json<AcceptApplicationBody>,
) -> Result<(StatusCode, Json<AdmittedStudent>), ApiError> {
    access.require(keys::ADMISSIONS_REVIEW, &Resource::ORGANIZATION)?;

    let temporary_password = accounts::temporary_password();
    let password_hash = accounts::hash_password(temporary_password.clone()).await?;

    let mut tx = access.db().begin().await?;
    #[derive(sqlx::FromRow)]
    struct ApplicationRow {
        status: String,
        applicant_id: Option<Uuid>,
        program_id: Uuid,
        first_name: String,
        last_name: String,
        date_of_birth: Option<String>,
        email: String,
        guardian_name: Option<String>,
        guardian_email: Option<String>,
        guardian_phone: Option<String>,
    }
    let application: Option<ApplicationRow> = sqlx::query_as(
        "SELECT status, applicant_id, program_id, first_name, last_name, \
         to_char(date_of_birth, 'YYYY-MM-DD') AS date_of_birth, email, \
         guardian_name, guardian_email, guardian_phone \
         FROM applications WHERE id = $1 FOR UPDATE",
    )
    .bind(id)
    .fetch_optional(&mut *tx)
    .await?;
    let application =
        application.ok_or_else(|| ApiError::NotFound("No such application".into()))?;
    if matches!(
        application.status.as_str(),
        "accepted" | "rejected" | "withdrawn"
    ) {
        return Err(ApiError::Unprocessable(
            "This application has already been decided or withdrawn".into(),
        ));
    }

    let guardians = match &application.guardian_name {
        Some(name) => {
            let (first, last) = name.split_once(' ').unwrap_or((name.as_str(), ""));
            vec![GuardianInput {
                guardian_user_id: None,
                first_name: Some(first.to_owned()),
                last_name: Some(last.to_owned()),
                email: application.guardian_email.clone(),
                phone: application.guardian_phone.clone(),
                username: None,
                relationship: "guardian".to_owned(),
                consent_recorded: true,
            }]
        }
        None => Vec::new(),
    };
    let guardian_password_pairs = guardian_passwords(&guardians).await?;
    let from_portal = application.applicant_id.is_some();
    let tenant = access.user.tenant.clone();
    let mail_domain = state.mail_domain(&tenant.record.context.slug);

    let templates = accounts::load_patterns(&mut tx, accounts::Subject::Student)
        .await?
        .parse()?;
    let input = NewStudent {
        first_name: &application.first_name,
        last_name: &application.last_name,
        date_of_birth: application.date_of_birth.as_deref(),
        campus_id: body.campus_id,
        department_id: body.department_id,
        program_id: Some(application.program_id),
        username: body.username.as_deref(),
        // A portal applicant's sign-in becomes their new LMS address (below);
        // their own email stays on the application, for the sign-in details.
        email: if from_portal {
            None
        } else {
            Some(&application.email)
        },
        guardians: &guardians,
    };
    let mut admission = insert_student(
        &access,
        &mut tx,
        &templates,
        &input,
        password_hash,
        guardian_password_pairs,
    )
    .await?;

    // An admission through the portal gets an LMS mailbox, and its address
    // is what the new student signs in with (docs/plans/0001 §3.3).
    let lms_address = if from_portal {
        let student = &admission.student.student;
        let base = student
            .username
            .clone()
            .unwrap_or_else(|| format!("{}.{}", student.first_name, student.last_name));
        mlms_lmsmail::store::ensure_system_mailboxes(
            &mut tx,
            &mail_domain,
            Some(&tenant.record.name),
        )
        .await?;
        let mailbox = mlms_lmsmail::store::create_personal(
            &mut tx,
            student.user_id,
            &base,
            &student.display_name,
            &mail_domain,
        )
        .await?
        .ok_or_else(|| ApiError::Internal(anyhow::anyhow!("no free LMS address for {base}")))?;
        sqlx::query("UPDATE users SET email = $2, updated_at = now() WHERE id = $1")
            .bind(student.user_id)
            .bind(&mailbox.address)
            .execute(&mut *tx)
            .await
            .map_err(accounts::account_conflict)?;
        admission.student.student.email = Some(mailbox.address.clone());
        Some(mailbox.address)
    } else {
        None
    };

    sqlx::query(
        "UPDATE applications SET status = 'accepted', decided_by = $1, decided_at = now(), \
         student_user_id = $2 WHERE id = $3",
    )
    .bind(access.user_id())
    .bind(admission.student.student.user_id)
    .bind(id)
    .execute(&mut *tx)
    .await?;
    audit::record(
        &mut tx,
        access.user_id(),
        "application.accepted",
        "application",
        &id.to_string(),
        json!({ "student_user_id": admission.student.student.user_id }),
    )
    .await?;

    // Best-effort: only issued if the org has ever defined an offer-letter
    // template. `accept_application`'s own `admissions.review` check is
    // all the authorization this needs -- `issue_certificate`'s own
    // `student.admit` check exists for a caller acting on an *existing*
    // student they didn't just create, which doesn't apply here.
    if let Some(template) = certificates::template_by_kind(&mut tx, "offer_letter").await? {
        certificates::issue_to_student(
            &mut tx,
            &template,
            admission.student.student.user_id,
            &admission.student.student.display_name,
            &access.user.tenant.record.name,
            access.user_id(),
        )
        .await?;
    }

    tx.commit().await?;

    let mut new_guardians = admission.new_guardians;
    let mut credentials_sent = false;
    if let Some(lms_address) = &lms_address {
        // The sign-in details go to the applicant's own (or fake) email,
        // since the new LMS mailbox can't be read before signing in.
        let sign_in_url = crate::admission_mail::web_sign_in_url(&state, &tenant).await;
        credentials_sent = crate::admission_mail::send_for_application(
            &state,
            &tenant,
            id,
            "application_accepted",
            &[
                ("lms_email", lms_address),
                ("temporary_password", &temporary_password),
                ("sign_in_url", &sign_in_url),
            ],
        )
        .await;
        // And a welcome waiting in the new mailbox, from admissions@.
        let admissions = format!(
            "\"{} Admissions\" <{}@{mail_domain}>",
            tenant.record.name.replace(['"', '\\', '<', '>'], ""),
            mlms_lmsmail::store::ADMISSIONS
        );
        crate::admission_mail::send_for_application_to(
            &state,
            &tenant,
            id,
            "lms_welcome",
            &[("lms_email", lms_address)],
            lms_address,
            Some(&admissions),
        )
        .await;
    } else if body.send_credentials {
        credentials_sent = credentials::send_to_user(
            &state,
            &tenant,
            admission.student.student.user_id,
            &temporary_password,
            Occasion::NewAccount,
        )
        .await?;
    }
    if body.send_credentials {
        let tenant = &access.user.tenant;
        for guardian in &mut new_guardians {
            guardian.credentials_sent = credentials::send_to_user(
                &state,
                tenant,
                guardian.user_id,
                &guardian.temporary_password,
                Occasion::NewAccount,
            )
            .await?;
        }
    }

    Ok((
        StatusCode::CREATED,
        Json(AdmittedStudent {
            student: admission.student,
            temporary_password,
            credentials_sent,
            new_guardians,
        }),
    ))
}
