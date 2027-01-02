//! Promotion/progression rules (PLAN.md §6's own bullet, separate from
//! calculation formulas): a program's students move through an ordered
//! sequence of levels ("Year 1" → "Year 2", or "Grade 9" → "Grade 10"),
//! each with its own configurable pass / probation / distinction
//! thresholds.
//!
//! Deliberately cumulative-GPA-based rather than a per-term GPA: the
//! promotion decisions institutions actually make are almost always "is
//! this student's standing to date good enough to advance", so this reuses
//! `calculation::compute_gpa`'s existing cumulative figure rather than
//! inventing a second GPA computation. A student with no published results
//! yet (`cgpa` is `None`) has nothing to evaluate and is skipped by a
//! promotion run, not retained or failed outright.
//!
//! Promoting past a program's last level marks the student `graduated` —
//! an existing `students.status` value — rather than needing a new
//! terminal level or status.

use axum::Json;
use axum::extract::{Path, Query};
use axum::http::StatusCode;
use mlms_core::new_id;
use mlms_http_common::{ApiError, ProblemDetails};
use mlms_rbac::keys;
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
use crate::calculation::compute_gpa;
use crate::programs::{current_department, program_resource};
use crate::students::{can_view as student_can_view, fetch_student, student_resource};

pub fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(list_levels, create_level))
        .routes(routes!(update_level, delete_level))
        .routes(routes!(get_promotion_rule, set_promotion_rule))
        .routes(routes!(set_student_level))
        .routes(routes!(promote_level))
        .routes(routes!(my_promotion_history))
        .routes(routes!(student_promotion_history))
        .routes(routes!(rollover_academic_year))
}

fn forbidden() -> ApiError {
    ApiError::Forbidden("You don't have permission to do this".into())
}

fn normalise_name(name: &str) -> Result<String, ApiError> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 100 {
        return Err(ApiError::Unprocessable(
            "Names must be 1–100 characters".into(),
        ));
    }
    Ok(name.to_owned())
}

fn name_conflict(err: sqlx::Error) -> ApiError {
    match &err {
        sqlx::Error::Database(db) if db.is_unique_violation() => {
            ApiError::Conflict("A level with this sequence already exists".into())
        }
        _ => err.into(),
    }
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct ProgramLevel {
    pub id: Uuid,
    pub program_id: Uuid,
    #[schema(example = "Year 1")]
    pub name: String,
    /// Order within the program; 1 is the first level a student is admitted at.
    pub sequence: i16,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct ProgramLevelBody {
    #[schema(example = "Year 1")]
    pub name: String,
    pub sequence: i16,
}

#[derive(sqlx::FromRow)]
struct LevelRow {
    id: Uuid,
    program_id: Uuid,
    name: String,
    sequence: i16,
}

async fn fetch_level(conn: &mut PgConnection, id: Uuid) -> Result<LevelRow, ApiError> {
    sqlx::query_as("SELECT id, program_id, name, sequence FROM program_levels WHERE id = $1")
        .bind(id)
        .fetch_optional(&mut *conn)
        .await?
        .ok_or_else(|| ApiError::NotFound("No such program level".into()))
}

/// The resource a program's levels are managed under: its own department.
async fn program_level_resource(
    conn: &mut PgConnection,
    program_id: Uuid,
) -> Result<mlms_rbac::Resource, ApiError> {
    let department_id = current_department(conn, program_id).await?;
    program_resource(conn, department_id).await
}

#[utoipa::path(
    get,
    path = "/v1/programs/{id}/levels",
    tag = "academics",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Program id")),
    responses(
        (status = 200, description = "Levels, ordered by sequence", body = [ProgramLevel]),
        (status = 403, description = "Missing org.structure.view", body = ProblemDetails),
        (status = 404, description = "No such program", body = ProblemDetails)
    )
)]
async fn list_levels(
    access: Access,
    Path(program_id): Path<Uuid>,
) -> Result<Json<Vec<ProgramLevel>>, ApiError> {
    let mut conn = access.db().acquire().await?;
    let resource = program_level_resource(&mut conn, program_id).await?;
    access.require(keys::ORG_STRUCTURE_VIEW, &resource)?;
    let levels = sqlx::query_as(
        "SELECT id, program_id, name, sequence FROM program_levels \
         WHERE program_id = $1 ORDER BY sequence",
    )
    .bind(program_id)
    .fetch_all(&mut *conn)
    .await?;
    Ok(Json(levels))
}

#[utoipa::path(
    post,
    path = "/v1/programs/{id}/levels",
    tag = "academics",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Program id")),
    request_body = ProgramLevelBody,
    responses(
        (status = 201, description = "Created", body = ProgramLevel),
        (status = 403, description = "Missing academics.manage", body = ProblemDetails),
        (status = 404, description = "No such program", body = ProblemDetails),
        (status = 409, description = "Sequence already used in this program", body = ProblemDetails),
        (status = 422, description = "Invalid name or sequence", body = ProblemDetails)
    )
)]
async fn create_level(
    access: Access,
    Path(program_id): Path<Uuid>,
    Json(body): Json<ProgramLevelBody>,
) -> Result<(StatusCode, Json<ProgramLevel>), ApiError> {
    let mut tx = access.db().begin().await?;
    let resource = program_level_resource(&mut tx, program_id).await?;
    access.require(keys::ACADEMICS_MANAGE, &resource)?;
    let level = ProgramLevel {
        id: new_id(),
        program_id,
        name: normalise_name(&body.name)?,
        sequence: body.sequence,
    };
    if level.sequence <= 0 {
        return Err(ApiError::Unprocessable("sequence must be positive".into()));
    }

    sqlx::query(
        "INSERT INTO program_levels (id, program_id, name, sequence) VALUES ($1, $2, $3, $4)",
    )
    .bind(level.id)
    .bind(level.program_id)
    .bind(&level.name)
    .bind(level.sequence)
    .execute(&mut *tx)
    .await
    .map_err(name_conflict)?;
    audit::record(
        &mut tx,
        access.user_id(),
        "program_level.created",
        "program_level",
        &level.id.to_string(),
        json!({ "program_id": program_id, "name": level.name, "sequence": level.sequence }),
    )
    .await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(level)))
}

#[utoipa::path(
    patch,
    path = "/v1/programs/{id}/levels/{level_id}",
    tag = "academics",
    security(("bearer" = [])),
    params(
        ("id" = Uuid, Path, description = "Program id"),
        ("level_id" = Uuid, Path, description = "Level id")
    ),
    request_body = ProgramLevelBody,
    responses(
        (status = 200, description = "Updated", body = ProgramLevel),
        (status = 403, description = "Missing academics.manage", body = ProblemDetails),
        (status = 404, description = "No such program or level", body = ProblemDetails),
        (status = 409, description = "Sequence already used in this program", body = ProblemDetails),
        (status = 422, description = "Invalid name or sequence", body = ProblemDetails)
    )
)]
async fn update_level(
    access: Access,
    Path((program_id, level_id)): Path<(Uuid, Uuid)>,
    Json(body): Json<ProgramLevelBody>,
) -> Result<Json<ProgramLevel>, ApiError> {
    let mut tx = access.db().begin().await?;
    let existing = fetch_level(&mut tx, level_id).await?;
    if existing.program_id != program_id {
        return Err(ApiError::NotFound("No such program level".into()));
    }
    let resource = program_level_resource(&mut tx, program_id).await?;
    access.require(keys::ACADEMICS_MANAGE, &resource)?;
    let level = ProgramLevel {
        id: level_id,
        program_id,
        name: normalise_name(&body.name)?,
        sequence: body.sequence,
    };
    if level.sequence <= 0 {
        return Err(ApiError::Unprocessable("sequence must be positive".into()));
    }

    sqlx::query(
        "UPDATE program_levels SET name = $2, sequence = $3, updated_at = now() WHERE id = $1",
    )
    .bind(level_id)
    .bind(&level.name)
    .bind(level.sequence)
    .execute(&mut *tx)
    .await
    .map_err(name_conflict)?;
    audit::record(
        &mut tx,
        access.user_id(),
        "program_level.updated",
        "program_level",
        &level_id.to_string(),
        json!({ "name": level.name, "sequence": level.sequence }),
    )
    .await?;
    tx.commit().await?;
    Ok(Json(level))
}

#[utoipa::path(
    delete,
    path = "/v1/programs/{id}/levels/{level_id}",
    tag = "academics",
    security(("bearer" = [])),
    params(
        ("id" = Uuid, Path, description = "Program id"),
        ("level_id" = Uuid, Path, description = "Level id")
    ),
    responses(
        (status = 204, description = "Deleted"),
        (status = 403, description = "Missing academics.manage", body = ProblemDetails),
        (status = 404, description = "No such program or level", body = ProblemDetails),
        (status = 409, description = "Students are placed at this level, or it has promotion history", body = ProblemDetails)
    )
)]
async fn delete_level(
    access: Access,
    Path((program_id, level_id)): Path<(Uuid, Uuid)>,
) -> Result<StatusCode, ApiError> {
    let mut tx = access.db().begin().await?;
    let existing = fetch_level(&mut tx, level_id).await?;
    if existing.program_id != program_id {
        return Err(ApiError::NotFound("No such program level".into()));
    }
    let resource = program_level_resource(&mut tx, program_id).await?;
    access.require(keys::ACADEMICS_MANAGE, &resource)?;

    sqlx::query("DELETE FROM program_levels WHERE id = $1")
        .bind(level_id)
        .execute(&mut *tx)
        .await
        .map_err(|err| match &err {
            sqlx::Error::Database(db) if db.is_foreign_key_violation() => ApiError::Conflict(
                "Students are placed at this level, or it has promotion history".into(),
            ),
            _ => err.into(),
        })?;
    audit::record(
        &mut tx,
        access.user_id(),
        "program_level.deleted",
        "program_level",
        &level_id.to_string(),
        json!({}),
    )
    .await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct PromotionRule {
    pub program_level_id: Uuid,
    /// The minimum cumulative GPA needed to advance to the next level.
    pub min_gpa_to_promote: f64,
    /// At or above this CGPA, promotion is "with distinction". Omit for none.
    pub min_gpa_for_distinction: Option<f64>,
    /// Below `min_gpa_to_promote` but at or above this: probation, not an
    /// outright retake. Omit for none (anything short of the pass mark retains).
    pub min_gpa_for_probation: Option<f64>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct PromotionRuleBody {
    pub min_gpa_to_promote: f64,
    pub min_gpa_for_distinction: Option<f64>,
    pub min_gpa_for_probation: Option<f64>,
}

fn validate_rule(body: &PromotionRuleBody) -> Result<(), ApiError> {
    let in_range = |value: f64| (0.0..=4.0).contains(&value);
    if !in_range(body.min_gpa_to_promote) {
        return Err(ApiError::Unprocessable(
            "min_gpa_to_promote must be 0–4".into(),
        ));
    }
    if let Some(distinction) = body.min_gpa_for_distinction
        && (!in_range(distinction) || distinction < body.min_gpa_to_promote)
    {
        return Err(ApiError::Unprocessable(
            "min_gpa_for_distinction must be 0–4 and at least min_gpa_to_promote".into(),
        ));
    }
    if let Some(probation) = body.min_gpa_for_probation
        && (!in_range(probation) || probation > body.min_gpa_to_promote)
    {
        return Err(ApiError::Unprocessable(
            "min_gpa_for_probation must be 0–4 and at most min_gpa_to_promote".into(),
        ));
    }
    Ok(())
}

#[utoipa::path(
    get,
    path = "/v1/program-levels/{id}/promotion-rule",
    tag = "academics",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Level id")),
    responses(
        (status = 200, description = "The level's promotion rule", body = PromotionRule),
        (status = 403, description = "Missing org.structure.view", body = ProblemDetails),
        (status = 404, description = "No such level, or no rule configured for it", body = ProblemDetails)
    )
)]
async fn get_promotion_rule(
    access: Access,
    Path(level_id): Path<Uuid>,
) -> Result<Json<PromotionRule>, ApiError> {
    let mut conn = access.db().acquire().await?;
    let level = fetch_level(&mut conn, level_id).await?;
    let resource = program_level_resource(&mut conn, level.program_id).await?;
    access.require(keys::ORG_STRUCTURE_VIEW, &resource)?;
    let rule = sqlx::query_as(
        "SELECT program_level_id, min_gpa_to_promote, min_gpa_for_distinction, min_gpa_for_probation \
         FROM promotion_rules WHERE program_level_id = $1",
    )
    .bind(level_id)
    .fetch_optional(&mut *conn)
    .await?
    .ok_or_else(|| ApiError::NotFound("No promotion rule configured for this level".into()))?;
    Ok(Json(rule))
}

#[utoipa::path(
    put,
    path = "/v1/program-levels/{id}/promotion-rule",
    tag = "academics",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Level id")),
    request_body = PromotionRuleBody,
    responses(
        (status = 200, description = "Saved", body = PromotionRule),
        (status = 403, description = "Missing academics.manage", body = ProblemDetails),
        (status = 404, description = "No such level", body = ProblemDetails),
        (status = 422, description = "Invalid thresholds", body = ProblemDetails)
    )
)]
async fn set_promotion_rule(
    access: Access,
    Path(level_id): Path<Uuid>,
    Json(body): Json<PromotionRuleBody>,
) -> Result<Json<PromotionRule>, ApiError> {
    validate_rule(&body)?;
    let mut tx = access.db().begin().await?;
    let level = fetch_level(&mut tx, level_id).await?;
    let resource = program_level_resource(&mut tx, level.program_id).await?;
    access.require(keys::ACADEMICS_MANAGE, &resource)?;

    sqlx::query(
        "INSERT INTO promotion_rules (program_level_id, min_gpa_to_promote, min_gpa_for_distinction, min_gpa_for_probation) \
         VALUES ($1, $2, $3, $4) \
         ON CONFLICT (program_level_id) DO UPDATE SET \
             min_gpa_to_promote = EXCLUDED.min_gpa_to_promote, \
             min_gpa_for_distinction = EXCLUDED.min_gpa_for_distinction, \
             min_gpa_for_probation = EXCLUDED.min_gpa_for_probation, \
             updated_at = now()",
    )
    .bind(level_id)
    .bind(body.min_gpa_to_promote)
    .bind(body.min_gpa_for_distinction)
    .bind(body.min_gpa_for_probation)
    .execute(&mut *tx)
    .await?;
    audit::record(
        &mut tx,
        access.user_id(),
        "promotion_rule.set",
        "program_level",
        &level_id.to_string(),
        json!({
            "min_gpa_to_promote": body.min_gpa_to_promote,
            "min_gpa_for_distinction": body.min_gpa_for_distinction,
            "min_gpa_for_probation": body.min_gpa_for_probation,
        }),
    )
    .await?;
    let saved = PromotionRule {
        program_level_id: level_id,
        min_gpa_to_promote: body.min_gpa_to_promote,
        min_gpa_for_distinction: body.min_gpa_for_distinction,
        min_gpa_for_probation: body.min_gpa_for_probation,
    };
    tx.commit().await?;
    Ok(Json(saved))
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct SetStudentLevelBody {
    pub level_id: Uuid,
}

#[utoipa::path(
    put,
    path = "/v1/students/{id}/level",
    tag = "admissions",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Student user id")),
    request_body = SetStudentLevelBody,
    responses(
        (status = 204, description = "Placed"),
        (status = 403, description = "Missing student.admit there", body = ProblemDetails),
        (status = 404, description = "No such student or level", body = ProblemDetails),
        (status = 422, description = "The level belongs to a different program", body = ProblemDetails)
    )
)]
async fn set_student_level(
    access: Access,
    Path(student_id): Path<Uuid>,
    Json(body): Json<SetStudentLevelBody>,
) -> Result<StatusCode, ApiError> {
    let mut tx = access.db().begin().await?;
    let student = fetch_student(&mut tx, student_id).await?;
    access.require(keys::STUDENT_ADMIT, &student_resource(&student))?;
    let level = fetch_level(&mut tx, body.level_id).await?;
    if student.program_id != Some(level.program_id) {
        return Err(ApiError::Unprocessable(
            "That level belongs to a different program than the student's own".into(),
        ));
    }

    sqlx::query("UPDATE students SET current_level_id = $2, updated_at = now() WHERE user_id = $1")
        .bind(student_id)
        .bind(level.id)
        .execute(&mut *tx)
        .await?;
    audit::record(
        &mut tx,
        access.user_id(),
        "student.level_set",
        "student",
        &student_id.to_string(),
        json!({ "level_id": level.id, "level_name": level.name }),
    )
    .await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Debug, Deserialize, IntoParams)]
pub struct PromoteQuery {
    /// The term this promotion decision is recorded against.
    pub term_id: Uuid,
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct PromotionRecord {
    pub id: Uuid,
    pub student_user_id: Uuid,
    pub student_name: String,
    pub term_id: Uuid,
    pub term_name: String,
    pub from_level_id: Uuid,
    pub from_level_name: String,
    pub to_level_id: Option<Uuid>,
    pub to_level_name: Option<String>,
    /// `promoted`, `promoted_with_distinction`, `probation` or `retained`.
    pub outcome: String,
    pub cgpa_at_evaluation: f64,
    pub decided_at: String,
}

#[derive(sqlx::FromRow)]
struct EvaluableStudent {
    user_id: Uuid,
}

#[utoipa::path(
    post,
    path = "/v1/program-levels/{id}/promote",
    tag = "academics",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Level id"), PromoteQuery),
    responses(
        (status = 201, description = "Every student evaluated and newly decided this run (already-decided students for the same term are skipped)", body = [PromotionRecord]),
        (status = 403, description = "Missing results.publish", body = ProblemDetails),
        (status = 404, description = "No such level or term", body = ProblemDetails),
        (status = 409, description = "No promotion rule configured for this level", body = ProblemDetails)
    )
)]
async fn promote_level(
    access: Access,
    Path(level_id): Path<Uuid>,
    Query(query): Query<PromoteQuery>,
) -> Result<(StatusCode, Json<Vec<PromotionRecord>>), ApiError> {
    let mut tx = access.db().begin().await?;
    let level = fetch_level(&mut tx, level_id).await?;
    let resource = program_level_resource(&mut tx, level.program_id).await?;
    access.require(keys::RESULTS_PUBLISH, &resource)?;

    let term_name: Option<String> = sqlx::query_scalar("SELECT name FROM terms WHERE id = $1")
        .bind(query.term_id)
        .fetch_optional(&mut *tx)
        .await?;
    let Some(term_name) = term_name else {
        return Err(ApiError::NotFound("No such term".into()));
    };

    let rule: Option<(f64, Option<f64>, Option<f64>)> = sqlx::query_as(
        "SELECT min_gpa_to_promote, min_gpa_for_distinction, min_gpa_for_probation \
         FROM promotion_rules WHERE program_level_id = $1",
    )
    .bind(level_id)
    .fetch_optional(&mut *tx)
    .await?;
    let Some((min_to_promote, min_distinction, min_probation)) = rule else {
        return Err(ApiError::Conflict(
            "No promotion rule configured for this level".into(),
        ));
    };

    let next_level: Option<(Uuid, String)> = sqlx::query_as(
        "SELECT id, name FROM program_levels WHERE program_id = $1 AND sequence = $2",
    )
    .bind(level.program_id)
    .bind(level.sequence + 1)
    .fetch_optional(&mut *tx)
    .await?;

    let candidates: Vec<EvaluableStudent> = sqlx::query_as(
        "SELECT user_id FROM students WHERE current_level_id = $1 AND status = 'active'",
    )
    .bind(level_id)
    .fetch_all(&mut *tx)
    .await?;

    let mut records = Vec::new();
    for candidate in candidates {
        let student = fetch_student(&mut tx, candidate.user_id).await?;
        let gpa_summary = compute_gpa(&mut tx, &student).await?;
        let Some(cgpa) = gpa_summary.cgpa else {
            continue;
        };

        let (outcome, to_level): (&str, Option<(Uuid, String)>) = match min_distinction {
            Some(distinction) if cgpa >= distinction => {
                ("promoted_with_distinction", next_level.clone())
            }
            _ if cgpa >= min_to_promote => ("promoted", next_level.clone()),
            _ => match min_probation {
                Some(probation) if cgpa >= probation => ("probation", None),
                _ => ("retained", None),
            },
        };

        let record_id = new_id();
        let inserted: Option<(Uuid, String)> = sqlx::query_as(
            "INSERT INTO promotion_records \
                 (id, student_user_id, term_id, from_level_id, to_level_id, outcome, cgpa_at_evaluation, decided_by) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8) \
             ON CONFLICT (student_user_id, term_id) DO NOTHING \
             RETURNING id, to_json(decided_at) #>> '{}'",
        )
        .bind(record_id)
        .bind(student.user_id)
        .bind(query.term_id)
        .bind(level_id)
        .bind(to_level.as_ref().map(|(id, _)| *id))
        .bind(outcome)
        .bind(cgpa)
        .bind(access.user_id())
        .fetch_optional(&mut *tx)
        .await?;
        let Some((id, decided_at)) = inserted else {
            continue;
        };

        if matches!(outcome, "promoted" | "promoted_with_distinction") {
            match &to_level {
                Some((next_id, _)) => {
                    sqlx::query(
                        "UPDATE students SET current_level_id = $2, updated_at = now() WHERE user_id = $1",
                    )
                    .bind(student.user_id)
                    .bind(next_id)
                    .execute(&mut *tx)
                    .await?;
                }
                None => {
                    sqlx::query(
                        "UPDATE students SET status = 'graduated', updated_at = now() WHERE user_id = $1",
                    )
                    .bind(student.user_id)
                    .execute(&mut *tx)
                    .await?;
                }
            }
        }

        records.push(PromotionRecord {
            id,
            student_user_id: student.user_id,
            student_name: student.display_name.clone(),
            term_id: query.term_id,
            term_name: term_name.clone(),
            from_level_id: level.id,
            from_level_name: level.name.clone(),
            to_level_id: to_level.as_ref().map(|(id, _)| *id),
            to_level_name: to_level.map(|(_, name)| name),
            outcome: outcome.to_owned(),
            cgpa_at_evaluation: cgpa,
            decided_at,
        });
    }

    audit::record(
        &mut tx,
        access.user_id(),
        "program_level.promoted",
        "program_level",
        &level_id.to_string(),
        json!({ "term_id": query.term_id, "decided": records.len() }),
    )
    .await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(records)))
}

macro_rules! promotion_record_select {
    ($rest:literal) => {
        concat!(
            "SELECT pr.id, pr.student_user_id, u.display_name AS student_name, \
             pr.term_id, t.name AS term_name, \
             pr.from_level_id, fl.name AS from_level_name, \
             pr.to_level_id, tl.name AS to_level_name, \
             pr.outcome, pr.cgpa_at_evaluation, to_json(pr.decided_at) #>> '{}' AS decided_at \
             FROM promotion_records pr \
             JOIN users u ON u.id = pr.student_user_id \
             JOIN terms t ON t.id = pr.term_id \
             JOIN program_levels fl ON fl.id = pr.from_level_id \
             LEFT JOIN program_levels tl ON tl.id = pr.to_level_id ",
            $rest
        )
    };
}

async fn fetch_promotion_history(
    conn: &mut PgConnection,
    student_id: Uuid,
) -> Result<Vec<PromotionRecord>, ApiError> {
    Ok(sqlx::query_as(promotion_record_select!(
        "WHERE pr.student_user_id = $1 ORDER BY pr.decided_at DESC"
    ))
    .bind(student_id)
    .fetch_all(&mut *conn)
    .await?)
}

#[utoipa::path(
    get,
    path = "/v1/me/promotion-history",
    tag = "academics",
    security(("bearer" = [])),
    responses(
        (status = 200, description = "The signed-in student's own promotion decisions, newest first", body = [PromotionRecord]),
        (status = 404, description = "The signed-in user isn't a student", body = ProblemDetails)
    )
)]
async fn my_promotion_history(access: Access) -> Result<Json<Vec<PromotionRecord>>, ApiError> {
    let mut conn = access.db().acquire().await?;
    fetch_student(&mut conn, access.user_id()).await?;
    Ok(Json(
        fetch_promotion_history(&mut conn, access.user_id()).await?,
    ))
}

#[utoipa::path(
    get,
    path = "/v1/students/{id}/promotion-history",
    tag = "academics",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Student user id")),
    responses(
        (status = 200, description = "A student's promotion decisions, newest first", body = [PromotionRecord]),
        (status = 403, description = "Missing user.view or student.admit there", body = ProblemDetails),
        (status = 404, description = "No such student", body = ProblemDetails)
    )
)]
async fn student_promotion_history(
    access: Access,
    Path(student_id): Path<Uuid>,
) -> Result<Json<Vec<PromotionRecord>>, ApiError> {
    let mut conn = access.db().acquire().await?;
    let student = fetch_student(&mut conn, student_id).await?;
    if !student_can_view(&access, &student_resource(&student)) {
        return Err(forbidden());
    }
    Ok(Json(fetch_promotion_history(&mut conn, student_id).await?))
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct AcademicYearRolloverBody {
    pub source_year_id: Uuid,
    pub target_year_id: Uuid,
    #[serde(default = "default_true")]
    pub clone_offerings_and_sections: bool,
    #[serde(default = "default_true")]
    pub clone_timetables: bool,
    #[serde(default = "default_true")]
    pub set_target_as_current: bool,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Serialize, ToSchema)]
pub struct AcademicYearRolloverResult {
    pub cloned_offerings: i64,
    pub cloned_sections: i64,
    pub cloned_timetable_periods: i64,
    pub target_marked_current: bool,
}

#[utoipa::path(
    post,
    path = "/v1/academic-years/rollover",
    tag = "promotion",
    security(("bearer" = [])),
    request_body = AcademicYearRolloverBody,
    responses(
        (status = 200, description = "Academic year rolled over", body = AcademicYearRolloverResult),
        (status = 403, description = "Missing org.structure.manage", body = ProblemDetails),
        (status = 404, description = "Source or target academic year not found", body = ProblemDetails),
        (status = 422, description = "Invalid rollover parameters", body = ProblemDetails)
    )
)]
async fn rollover_academic_year(
    access: Access,
    Json(body): Json<AcademicYearRolloverBody>,
) -> Result<Json<AcademicYearRolloverResult>, ApiError> {
    access.require(keys::ORG_STRUCTURE_MANAGE, &mlms_rbac::Resource::ORGANIZATION)?;
    if body.source_year_id == body.target_year_id {
        return Err(ApiError::Unprocessable(
            "source_year_id and target_year_id must be different".into(),
        ));
    }

    let mut tx = access.db().begin().await?;
    let source_exists: bool =
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM academic_years WHERE id = $1)")
            .bind(body.source_year_id)
            .fetch_one(&mut *tx)
            .await?;
    let target_exists: bool =
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM academic_years WHERE id = $1)")
            .bind(body.target_year_id)
            .fetch_one(&mut *tx)
            .await?;
    if !source_exists || !target_exists {
        return Err(ApiError::NotFound(
            "Source or target academic year not found".into(),
        ));
    }

    let mut cloned_offerings: i64 = 0;
    let mut cloned_sections: i64 = 0;
    let mut cloned_timetable_periods: i64 = 0;

    if body.clone_offerings_and_sections {
        let source_terms: Vec<(Uuid, String)> = sqlx::query_as(
            "SELECT id, name FROM terms WHERE academic_year_id = $1 ORDER BY starts_on",
        )
        .bind(body.source_year_id)
        .fetch_all(&mut *tx)
        .await?;
        let target_terms: Vec<(Uuid, String)> = sqlx::query_as(
            "SELECT id, name FROM terms WHERE academic_year_id = $1 ORDER BY starts_on",
        )
        .bind(body.target_year_id)
        .fetch_all(&mut *tx)
        .await?;

        if !source_terms.is_empty() && target_terms.is_empty() {
            return Err(ApiError::Unprocessable(
                "Target academic year must have at least one term before cloning offerings".into(),
            ));
        }

        for (idx, (src_term_id, src_term_name)) in source_terms.iter().enumerate() {
            let target_term_id = target_terms
                .iter()
                .find(|(_, name)| name.eq_ignore_ascii_case(src_term_name))
                .or_else(|| target_terms.get(idx))
                .or_else(|| target_terms.last())
                .map(|(id, _)| *id);
            let Some(target_term_id) = target_term_id else {
                continue;
            };

            let src_offerings: Vec<(Uuid, Uuid)> = sqlx::query_as(
                "SELECT id, course_id FROM course_offerings WHERE term_id = $1",
            )
            .bind(src_term_id)
            .fetch_all(&mut *tx)
            .await?;

            for (src_offering_id, course_id) in src_offerings {
                let candidate_offering_id = new_id();
                let inserted = sqlx::query(
                    "INSERT INTO course_offerings (id, course_id, term_id) \
                     VALUES ($1, $2, $3) ON CONFLICT (course_id, term_id) DO NOTHING",
                )
                .bind(candidate_offering_id)
                .bind(course_id)
                .bind(target_term_id)
                .execute(&mut *tx)
                .await?;
                cloned_offerings += inserted.rows_affected() as i64;

                let target_offering_id: Uuid = sqlx::query_scalar(
                    "SELECT id FROM course_offerings WHERE course_id = $1 AND term_id = $2",
                )
                .bind(course_id)
                .bind(target_term_id)
                .fetch_one(&mut *tx)
                .await?;

                let src_sections: Vec<(Uuid, String, Option<Uuid>, Option<i32>)> = sqlx::query_as(
                    "SELECT id, code, campus_id, capacity FROM sections WHERE offering_id = $1",
                )
                .bind(src_offering_id)
                .fetch_all(&mut *tx)
                .await?;

                for (src_section_id, code, campus_id, capacity) in src_sections {
                    let new_section_id = new_id();
                    let sec_res = sqlx::query(
                        "INSERT INTO sections (id, offering_id, code, campus_id, capacity) \
                         VALUES ($1, $2, $3, $4, $5) ON CONFLICT (offering_id, code) DO NOTHING",
                    )
                    .bind(new_section_id)
                    .bind(target_offering_id)
                    .bind(&code)
                    .bind(campus_id)
                    .bind(capacity)
                    .execute(&mut *tx)
                    .await?;

                    if sec_res.rows_affected() > 0 {
                        cloned_sections += 1;
                        if body.clone_timetables {
                            let periods: Vec<(i16, String, String, Option<String>)> =
                                sqlx::query_as(
                                    "SELECT day_of_week, starts_at::text, ends_at::text, location \
                                     FROM timetable_periods WHERE section_id = $1",
                                )
                                .bind(src_section_id)
                                .fetch_all(&mut *tx)
                                .await?;
                            for (dow, starts_at, ends_at, location) in periods {
                                sqlx::query(
                                    "INSERT INTO timetable_periods \
                                        (id, section_id, day_of_week, starts_at, ends_at, location) \
                                     VALUES ($1, $2, $3, $4::time, $5::time, $6)",
                                )
                                .bind(new_id())
                                .bind(new_section_id)
                                .bind(dow)
                                .bind(&starts_at)
                                .bind(&ends_at)
                                .bind(&location)
                                .execute(&mut *tx)
                                .await?;
                                cloned_timetable_periods += 1;
                            }
                        }
                    }
                }
            }
        }
    }

    if body.set_target_as_current {
        sqlx::query("UPDATE academic_years SET is_current = false WHERE is_current = true")
            .execute(&mut *tx)
            .await?;
        sqlx::query("UPDATE academic_years SET is_current = true, updated_at = now() WHERE id = $1")
            .bind(body.target_year_id)
            .execute(&mut *tx)
            .await?;
    }

    audit::record(
        &mut tx,
        access.user_id(),
        "academic_year.rollover",
        "academic_year",
        &body.target_year_id.to_string(),
        json!({
            "source_year_id": body.source_year_id,
            "cloned_offerings": cloned_offerings,
            "cloned_sections": cloned_sections,
            "cloned_timetable_periods": cloned_timetable_periods,
            "target_marked_current": body.set_target_as_current
        }),
    )
    .await?;
    tx.commit().await?;

    Ok(Json(AcademicYearRolloverResult {
        cloned_offerings,
        cloned_sections,
        cloned_timetable_periods,
        target_marked_current: body.set_target_as_current,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rule(promote: f64, distinction: Option<f64>, probation: Option<f64>) -> PromotionRuleBody {
        PromotionRuleBody {
            min_gpa_to_promote: promote,
            min_gpa_for_distinction: distinction,
            min_gpa_for_probation: probation,
        }
    }

    #[test]
    fn thresholds_are_validated() {
        assert!(validate_rule(&rule(2.0, None, None)).is_ok());
        assert!(validate_rule(&rule(2.0, Some(3.5), Some(1.0))).is_ok());
        assert!(validate_rule(&rule(-0.1, None, None)).is_err());
        assert!(validate_rule(&rule(4.1, None, None)).is_err());
        // A distinction bar below the pass mark makes no sense.
        assert!(validate_rule(&rule(3.0, Some(2.0), None)).is_err());
        // A probation floor above the pass mark makes no sense.
        assert!(validate_rule(&rule(2.0, None, Some(2.5))).is_err());
    }

    #[test]
    fn names_are_checked() {
        assert!(normalise_name("Year 1").is_ok());
        assert!(normalise_name("  ").is_err());
        assert!(normalise_name(&"x".repeat(101)).is_err());
    }
}
