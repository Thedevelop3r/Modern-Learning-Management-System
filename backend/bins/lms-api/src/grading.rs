//! Configurable grading (PLAN.md §6): grade scales with bands (label,
//! percentage range, grade points, pass/fail), optionally overridden per
//! department, program or term, and a section's assessment categories with
//! weights for a weighted gradebook on top of O2/O6's plain one.
//!
//! Resolution order (most to least specific) is term, then program, then
//! department, then the organisation's default scale -- a term override is
//! treated as the most specific since it names an exact grading period,
//! ahead of a student's own program. PLAN.md doesn't state a priority
//! between the three, so this is a documented choice, not a spec
//! requirement.
//!
//! Deliberately not in this slice: the sandboxed calculation-formula
//! language (drop-lowest/best-of/caps beyond one category, term GPA,
//! credit-hour CGPA) or per-term overrides for it (`calculation.rs`'s own
//! `calculation_formula_assignments` table has the identical department/
//! program-only shape this file did before this phase, and isn't touched
//! here), and scale versioning at result publication.

use std::collections::HashMap;

use axum::Json;
use axum::extract::Path;
use axum::http::StatusCode;
use mlms_core::new_id;
use mlms_http_common::{ApiError, ProblemDetails};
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
        .routes(routes!(list_grade_scales, create_grade_scale))
        .routes(routes!(update_grade_scale, delete_grade_scale))
        .routes(routes!(
            list_grade_scale_assignments,
            put_grade_scale_assignment
        ))
        .routes(routes!(delete_grade_scale_assignment))
        .routes(routes!(list_categories, create_category))
        .routes(routes!(update_category, delete_category))
        .routes(routes!(weighted_gradebook))
}

fn forbidden() -> ApiError {
    ApiError::Forbidden("You don't have permission to do this".into())
}

fn normalise_name(name: &str, max_len: usize) -> Result<String, ApiError> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > max_len {
        return Err(ApiError::Unprocessable(format!(
            "Names must be 1–{max_len} characters"
        )));
    }
    Ok(name.to_owned())
}

// ------------------------------------------------------------ grade scales

#[derive(Debug, Clone, Serialize, ToSchema, sqlx::FromRow)]
pub struct GradeBand {
    #[schema(example = 90.0)]
    pub min_percent: f64,
    #[schema(example = 100.0)]
    pub max_percent: f64,
    #[schema(example = "A+")]
    pub label: String,
    pub grade_points: Option<f64>,
    pub is_passing: bool,
    pub color: Option<String>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct GradeBandInput {
    pub min_percent: f64,
    pub max_percent: f64,
    pub label: String,
    pub grade_points: Option<f64>,
    #[serde(default = "default_true")]
    pub is_passing: bool,
    pub color: Option<String>,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Serialize, ToSchema)]
pub struct GradeScale {
    pub id: Uuid,
    pub name: String,
    pub is_default: bool,
    /// Sorted by `min_percent`.
    pub bands: Vec<GradeBand>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct GradeScaleBody {
    pub name: String,
    #[serde(default)]
    pub is_default: bool,
    pub bands: Vec<GradeBandInput>,
}

/// Bands must be in range, ordered and non-overlapping.
fn validate_bands(bands: &[GradeBandInput]) -> Result<(), ApiError> {
    if bands.is_empty() {
        return Err(ApiError::Unprocessable(
            "A grade scale needs at least one band".into(),
        ));
    }
    let mut sorted: Vec<&GradeBandInput> = bands.iter().collect();
    sorted.sort_by(|a, b| a.min_percent.total_cmp(&b.min_percent));
    let mut previous_max: Option<f64> = None;
    for band in &sorted {
        normalise_name(&band.label, 20)?;
        if !(0.0..=100.0).contains(&band.min_percent)
            || !(0.0..=100.0).contains(&band.max_percent)
            || band.min_percent > band.max_percent
        {
            return Err(ApiError::Unprocessable(
                "Each band needs 0–100 with min_percent <= max_percent".into(),
            ));
        }
        if let Some(previous_max) = previous_max
            && band.min_percent < previous_max
        {
            return Err(ApiError::Unprocessable("Bands must not overlap".into()));
        }
        previous_max = Some(band.max_percent);
    }
    Ok(())
}

async fn fetch_scale(conn: &mut PgConnection, id: Uuid) -> Result<GradeScale, ApiError> {
    let (name, is_default): (String, bool) =
        sqlx::query_as("SELECT name, is_default FROM grade_scales WHERE id = $1")
            .bind(id)
            .fetch_optional(&mut *conn)
            .await?
            .ok_or_else(|| ApiError::NotFound("No such grade scale".into()))?;
    let bands = sqlx::query_as(
        "SELECT min_percent::float8 AS min_percent, max_percent::float8 AS max_percent, \
         label, grade_points::float8 AS grade_points, is_passing, color \
         FROM grade_bands WHERE grade_scale_id = $1 ORDER BY min_percent",
    )
    .bind(id)
    .fetch_all(&mut *conn)
    .await?;
    Ok(GradeScale {
        id,
        name,
        is_default,
        bands,
    })
}

#[utoipa::path(
    get,
    path = "/v1/grade-scales",
    tag = "grading",
    security(("bearer" = [])),
    responses(
        (status = 200, description = "Grade scales, with their bands", body = [GradeScale]),
        (status = 403, description = "Missing org.structure.view", body = ProblemDetails)
    )
)]
async fn list_grade_scales(access: Access) -> Result<Json<Vec<GradeScale>>, ApiError> {
    access.require_anywhere(keys::ORG_STRUCTURE_VIEW)?;
    let mut conn = access.db().acquire().await?;
    let ids: Vec<Uuid> = sqlx::query_scalar("SELECT id FROM grade_scales ORDER BY name")
        .fetch_all(&mut *conn)
        .await?;
    let mut scales = Vec::with_capacity(ids.len());
    for id in ids {
        scales.push(fetch_scale(&mut conn, id).await?);
    }
    Ok(Json(scales))
}

async fn insert_bands(
    conn: &mut PgConnection,
    scale_id: Uuid,
    bands: &[GradeBandInput],
) -> Result<(), ApiError> {
    for band in bands {
        sqlx::query(
            "INSERT INTO grade_bands \
             (id, grade_scale_id, min_percent, max_percent, label, grade_points, is_passing, color) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8)",
        )
        .bind(new_id())
        .bind(scale_id)
        .bind(band.min_percent)
        .bind(band.max_percent)
        .bind(band.label.trim())
        .bind(band.grade_points)
        .bind(band.is_passing)
        .bind(band.color.as_deref())
        .execute(&mut *conn)
        .await?;
    }
    Ok(())
}

#[utoipa::path(
    post,
    path = "/v1/grade-scales",
    tag = "grading",
    security(("bearer" = [])),
    request_body = GradeScaleBody,
    responses(
        (status = 201, description = "Created", body = GradeScale),
        (status = 403, description = "Missing academics.manage for the organisation", body = ProblemDetails),
        (status = 409, description = "Name already used", body = ProblemDetails),
        (status = 422, description = "Invalid name or bands", body = ProblemDetails)
    )
)]
async fn create_grade_scale(
    access: Access,
    Json(body): Json<GradeScaleBody>,
) -> Result<(StatusCode, Json<GradeScale>), ApiError> {
    access.require(keys::ACADEMICS_MANAGE, &Resource::ORGANIZATION)?;
    let name = normalise_name(&body.name, 100)?;
    validate_bands(&body.bands)?;
    let mut tx = access.db().begin().await?;
    let id = new_id();
    if body.is_default {
        sqlx::query(
            "UPDATE grade_scales SET is_default = false, updated_at = now() WHERE is_default",
        )
        .execute(&mut *tx)
        .await?;
    }
    sqlx::query("INSERT INTO grade_scales (id, name, is_default) VALUES ($1, $2, $3)")
        .bind(id)
        .bind(&name)
        .bind(body.is_default)
        .execute(&mut *tx)
        .await
        .map_err(|err| match &err {
            sqlx::Error::Database(db) if db.is_unique_violation() => {
                ApiError::Conflict("A grade scale with this name already exists".into())
            }
            _ => ApiError::from(err),
        })?;
    insert_bands(&mut tx, id, &body.bands).await?;
    audit::record(
        &mut tx,
        access.user_id(),
        "grade_scale.created",
        "grade_scale",
        &id.to_string(),
        json!({ "name": name }),
    )
    .await?;
    let scale = fetch_scale(&mut tx, id).await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(scale)))
}

#[utoipa::path(
    put,
    path = "/v1/grade-scales/{id}",
    tag = "grading",
    security(("bearer" = [])),
    request_body = GradeScaleBody,
    params(("id" = Uuid, Path, description = "Grade scale id")),
    responses(
        (status = 200, description = "Updated (bands replaced wholesale)", body = GradeScale),
        (status = 403, description = "Missing academics.manage for the organisation", body = ProblemDetails),
        (status = 404, description = "No such grade scale", body = ProblemDetails),
        (status = 409, description = "Name already used", body = ProblemDetails),
        (status = 422, description = "Invalid name or bands", body = ProblemDetails)
    )
)]
async fn update_grade_scale(
    access: Access,
    Path(id): Path<Uuid>,
    Json(body): Json<GradeScaleBody>,
) -> Result<Json<GradeScale>, ApiError> {
    access.require(keys::ACADEMICS_MANAGE, &Resource::ORGANIZATION)?;
    let name = normalise_name(&body.name, 100)?;
    validate_bands(&body.bands)?;
    let mut tx = access.db().begin().await?;
    fetch_scale(&mut tx, id).await?;
    if body.is_default {
        sqlx::query(
            "UPDATE grade_scales SET is_default = false, updated_at = now() \
             WHERE is_default AND id <> $1",
        )
        .bind(id)
        .execute(&mut *tx)
        .await?;
    }
    sqlx::query(
        "UPDATE grade_scales SET name = $2, is_default = $3, updated_at = now() WHERE id = $1",
    )
    .bind(id)
    .bind(&name)
    .bind(body.is_default)
    .execute(&mut *tx)
    .await
    .map_err(|err| match &err {
        sqlx::Error::Database(db) if db.is_unique_violation() => {
            ApiError::Conflict("A grade scale with this name already exists".into())
        }
        _ => ApiError::from(err),
    })?;
    sqlx::query("DELETE FROM grade_bands WHERE grade_scale_id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    insert_bands(&mut tx, id, &body.bands).await?;
    audit::record(
        &mut tx,
        access.user_id(),
        "grade_scale.updated",
        "grade_scale",
        &id.to_string(),
        json!({ "name": name }),
    )
    .await?;
    let scale = fetch_scale(&mut tx, id).await?;
    tx.commit().await?;
    Ok(Json(scale))
}

#[utoipa::path(
    delete,
    path = "/v1/grade-scales/{id}",
    tag = "grading",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Grade scale id")),
    responses(
        (status = 204, description = "Deleted"),
        (status = 403, description = "Missing academics.manage for the organisation", body = ProblemDetails),
        (status = 404, description = "No such grade scale", body = ProblemDetails),
        (status = 409, description = "In use by a department, program or term override", body = ProblemDetails)
    )
)]
async fn delete_grade_scale(access: Access, Path(id): Path<Uuid>) -> Result<StatusCode, ApiError> {
    access.require(keys::ACADEMICS_MANAGE, &Resource::ORGANIZATION)?;
    let mut tx = access.db().begin().await?;
    fetch_scale(&mut tx, id).await?;
    sqlx::query("DELETE FROM grade_scales WHERE id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(|err| match &err {
            sqlx::Error::Database(db) if db.is_foreign_key_violation() => ApiError::Conflict(
                "Unassign it from every department, program and term first".into(),
            ),
            _ => ApiError::from(err),
        })?;
    audit::record(
        &mut tx,
        access.user_id(),
        "grade_scale.deleted",
        "grade_scale",
        &id.to_string(),
        json!({}),
    )
    .await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

// ----------------------------------------------------- scale assignments

/// A department, program or term, as a polymorphic scope for a grade-scale
/// override. This enum is reused as-is by `calculation.rs`'s own formula
/// overrides, which apply to the same units -- but that table's own
/// `scope_type` CHECK constraint was deliberately not widened for `Term`,
/// so `calculation.rs`'s own assignment endpoint refuses it explicitly
/// before it would otherwise fail as a raw constraint violation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum ScaleScope {
    Department,
    Program,
    Term,
}

impl ScaleScope {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            ScaleScope::Department => "department",
            ScaleScope::Program => "program",
            ScaleScope::Term => "term",
        }
    }

    pub(crate) async fn exists(self, conn: &mut PgConnection, id: Uuid) -> Result<bool, ApiError> {
        Ok(match self {
            ScaleScope::Department => {
                sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM departments WHERE id = $1)")
                    .bind(id)
                    .fetch_one(&mut *conn)
                    .await?
            }
            ScaleScope::Program => {
                sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM programs WHERE id = $1)")
                    .bind(id)
                    .fetch_one(&mut *conn)
                    .await?
            }
            ScaleScope::Term => {
                sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM terms WHERE id = $1)")
                    .bind(id)
                    .fetch_one(&mut *conn)
                    .await?
            }
        })
    }
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct GradeScaleAssignment {
    pub scope_type: String,
    pub scope_id: Uuid,
    pub grade_scale_id: Uuid,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct GradeScaleAssignmentBody {
    pub scope_type: ScaleScope,
    pub scope_id: Uuid,
    pub grade_scale_id: Uuid,
}

#[utoipa::path(
    get,
    path = "/v1/grade-scale-assignments",
    tag = "grading",
    security(("bearer" = [])),
    responses(
        (status = 200, description = "Department/program/term overrides", body = [GradeScaleAssignment]),
        (status = 403, description = "Missing org.structure.view", body = ProblemDetails)
    )
)]
async fn list_grade_scale_assignments(
    access: Access,
) -> Result<Json<Vec<GradeScaleAssignment>>, ApiError> {
    access.require_anywhere(keys::ORG_STRUCTURE_VIEW)?;
    let mut conn = access.db().acquire().await?;
    let rows = sqlx::query_as(
        "SELECT scope_type, scope_id, grade_scale_id FROM grade_scale_assignments \
         ORDER BY scope_type, scope_id",
    )
    .fetch_all(&mut *conn)
    .await?;
    Ok(Json(rows))
}

#[utoipa::path(
    put,
    path = "/v1/grade-scale-assignments",
    tag = "grading",
    security(("bearer" = [])),
    request_body = GradeScaleAssignmentBody,
    responses(
        (status = 200, description = "Set", body = GradeScaleAssignment),
        (status = 403, description = "Missing academics.manage for the organisation", body = ProblemDetails),
        (status = 422, description = "Unknown department, program or grade scale", body = ProblemDetails)
    )
)]
async fn put_grade_scale_assignment(
    access: Access,
    Json(body): Json<GradeScaleAssignmentBody>,
) -> Result<Json<GradeScaleAssignment>, ApiError> {
    access.require(keys::ACADEMICS_MANAGE, &Resource::ORGANIZATION)?;
    let mut tx = access.db().begin().await?;
    if !body.scope_type.exists(&mut tx, body.scope_id).await? {
        return Err(ApiError::Unprocessable(format!(
            "No such {}",
            body.scope_type.as_str()
        )));
    }
    fetch_scale(&mut tx, body.grade_scale_id)
        .await
        .map_err(|err| match err {
            ApiError::NotFound(message) => ApiError::Unprocessable(message),
            other => other,
        })?;
    sqlx::query(
        "INSERT INTO grade_scale_assignments (scope_type, scope_id, grade_scale_id) \
         VALUES ($1, $2, $3) \
         ON CONFLICT (scope_type, scope_id) DO UPDATE SET grade_scale_id = EXCLUDED.grade_scale_id",
    )
    .bind(body.scope_type.as_str())
    .bind(body.scope_id)
    .bind(body.grade_scale_id)
    .execute(&mut *tx)
    .await?;
    audit::record(
        &mut tx,
        access.user_id(),
        "grade_scale_assignment.set",
        body.scope_type.as_str(),
        &body.scope_id.to_string(),
        json!({ "grade_scale_id": body.grade_scale_id }),
    )
    .await?;
    tx.commit().await?;
    Ok(Json(GradeScaleAssignment {
        scope_type: body.scope_type.as_str().to_owned(),
        scope_id: body.scope_id,
        grade_scale_id: body.grade_scale_id,
    }))
}

#[utoipa::path(
    delete,
    path = "/v1/grade-scale-assignments/{scope_type}/{scope_id}",
    tag = "grading",
    security(("bearer" = [])),
    params(
        ("scope_type" = ScaleScope, Path, description = "department, program or term"),
        ("scope_id" = Uuid, Path)
    ),
    responses(
        (status = 204, description = "Cleared (falls back to the default scale)"),
        (status = 403, description = "Missing academics.manage for the organisation", body = ProblemDetails)
    )
)]
async fn delete_grade_scale_assignment(
    access: Access,
    Path((scope_type, scope_id)): Path<(ScaleScope, Uuid)>,
) -> Result<StatusCode, ApiError> {
    access.require(keys::ACADEMICS_MANAGE, &Resource::ORGANIZATION)?;
    let mut tx = access.db().begin().await?;
    sqlx::query("DELETE FROM grade_scale_assignments WHERE scope_type = $1 AND scope_id = $2")
        .bind(scope_type.as_str())
        .bind(scope_id)
        .execute(&mut *tx)
        .await?;
    audit::record(
        &mut tx,
        access.user_id(),
        "grade_scale_assignment.cleared",
        scope_type.as_str(),
        &scope_id.to_string(),
        json!({}),
    )
    .await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

// ------------------------------------------------------- assessment categories

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct AssessmentCategory {
    pub id: Uuid,
    pub section_id: Uuid,
    pub name: String,
    pub weight_percent: f64,
    pub drop_lowest: i32,
    pub sort_order: i32,
}

macro_rules! category_select {
    ($rest:literal) => {
        concat!(
            "SELECT id, section_id, name, weight_percent::float8 AS weight_percent, \
             drop_lowest, sort_order FROM assessment_categories ",
            $rest
        )
    };
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct CategoryBody {
    pub name: String,
    pub weight_percent: f64,
    #[serde(default)]
    pub drop_lowest: i32,
    #[serde(default)]
    pub sort_order: i32,
}

fn validate_category_body(body: &CategoryBody) -> Result<String, ApiError> {
    let name = normalise_name(&body.name, 100)?;
    if !(body.weight_percent > 0.0 && body.weight_percent.is_finite()) {
        return Err(ApiError::Unprocessable(
            "weight_percent must be a positive number".into(),
        ));
    }
    if body.drop_lowest < 0 {
        return Err(ApiError::Unprocessable(
            "drop_lowest must not be negative".into(),
        ));
    }
    Ok(name)
}

async fn require_manage(
    access: &Access,
    conn: &mut PgConnection,
    section_id: Uuid,
) -> Result<Resource, ApiError> {
    let resource = section_resource(conn, section_id).await?;
    access.require(keys::ASSESSMENT_MANAGE, &resource)?;
    Ok(resource)
}

#[utoipa::path(
    get,
    path = "/v1/sections/{id}/categories",
    tag = "grading",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Section id")),
    responses(
        (status = 200, description = "Assessment categories", body = [AssessmentCategory]),
        (status = 403, description = "Missing grade.edit or org.structure.view", body = ProblemDetails),
        (status = 404, description = "No such section", body = ProblemDetails)
    )
)]
async fn list_categories(
    access: Access,
    Path(section_id): Path<Uuid>,
) -> Result<Json<Vec<AssessmentCategory>>, ApiError> {
    let mut conn = access.db().acquire().await?;
    let resource = section_resource(&mut conn, section_id).await?;
    if !access.allows(keys::ASSESSMENT_MANAGE, &resource)
        && !access.allows(keys::GRADE_EDIT, &resource)
        && !access.allows(keys::ORG_STRUCTURE_VIEW, &resource)
    {
        return Err(forbidden());
    }
    let categories = sqlx::query_as(category_select!(
        "WHERE section_id = $1 ORDER BY sort_order, name"
    ))
    .bind(section_id)
    .fetch_all(&mut *conn)
    .await?;
    Ok(Json(categories))
}

#[utoipa::path(
    post,
    path = "/v1/sections/{id}/categories",
    tag = "grading",
    security(("bearer" = [])),
    request_body = CategoryBody,
    params(("id" = Uuid, Path, description = "Section id")),
    responses(
        (status = 201, description = "Created", body = AssessmentCategory),
        (status = 403, description = "Missing assessment.manage for the section", body = ProblemDetails),
        (status = 404, description = "No such section", body = ProblemDetails),
        (status = 409, description = "Name already used in this section", body = ProblemDetails),
        (status = 422, description = "Invalid name or weight", body = ProblemDetails)
    )
)]
async fn create_category(
    access: Access,
    Path(section_id): Path<Uuid>,
    Json(body): Json<CategoryBody>,
) -> Result<(StatusCode, Json<AssessmentCategory>), ApiError> {
    let name = validate_category_body(&body)?;
    let mut tx = access.db().begin().await?;
    require_manage(&access, &mut tx, section_id).await?;
    let id = new_id();
    sqlx::query(
        "INSERT INTO assessment_categories \
         (id, section_id, name, weight_percent, drop_lowest, sort_order) \
         VALUES ($1, $2, $3, $4, $5, $6)",
    )
    .bind(id)
    .bind(section_id)
    .bind(&name)
    .bind(body.weight_percent)
    .bind(body.drop_lowest)
    .bind(body.sort_order)
    .execute(&mut *tx)
    .await
    .map_err(|err| match &err {
        sqlx::Error::Database(db) if db.is_unique_violation() => {
            ApiError::Conflict("A category with this name already exists in this section".into())
        }
        _ => ApiError::from(err),
    })?;
    audit::record(
        &mut tx,
        access.user_id(),
        "assessment_category.created",
        "assessment_category",
        &id.to_string(),
        json!({ "section_id": section_id, "name": name }),
    )
    .await?;
    tx.commit().await?;
    Ok((
        StatusCode::CREATED,
        Json(AssessmentCategory {
            id,
            section_id,
            name,
            weight_percent: body.weight_percent,
            drop_lowest: body.drop_lowest,
            sort_order: body.sort_order,
        }),
    ))
}

async fn fetch_category(conn: &mut PgConnection, id: Uuid) -> Result<AssessmentCategory, ApiError> {
    sqlx::query_as(category_select!("WHERE id = $1"))
        .bind(id)
        .fetch_optional(&mut *conn)
        .await?
        .ok_or_else(|| ApiError::NotFound("No such category".into()))
}

#[utoipa::path(
    patch,
    path = "/v1/categories/{id}",
    tag = "grading",
    security(("bearer" = [])),
    request_body = CategoryBody,
    params(("id" = Uuid, Path, description = "Category id")),
    responses(
        (status = 200, description = "Updated", body = AssessmentCategory),
        (status = 403, description = "Missing assessment.manage for the section", body = ProblemDetails),
        (status = 404, description = "No such category", body = ProblemDetails),
        (status = 409, description = "Name already used in this section", body = ProblemDetails),
        (status = 422, description = "Invalid name or weight", body = ProblemDetails)
    )
)]
async fn update_category(
    access: Access,
    Path(id): Path<Uuid>,
    Json(body): Json<CategoryBody>,
) -> Result<Json<AssessmentCategory>, ApiError> {
    let name = validate_category_body(&body)?;
    let mut tx = access.db().begin().await?;
    let current = fetch_category(&mut tx, id).await?;
    require_manage(&access, &mut tx, current.section_id).await?;
    sqlx::query(
        "UPDATE assessment_categories SET name = $2, weight_percent = $3, drop_lowest = $4, \
         sort_order = $5 WHERE id = $1",
    )
    .bind(id)
    .bind(&name)
    .bind(body.weight_percent)
    .bind(body.drop_lowest)
    .bind(body.sort_order)
    .execute(&mut *tx)
    .await
    .map_err(|err| match &err {
        sqlx::Error::Database(db) if db.is_unique_violation() => {
            ApiError::Conflict("A category with this name already exists in this section".into())
        }
        _ => ApiError::from(err),
    })?;
    audit::record(
        &mut tx,
        access.user_id(),
        "assessment_category.updated",
        "assessment_category",
        &id.to_string(),
        json!({ "name": name }),
    )
    .await?;
    tx.commit().await?;
    Ok(Json(AssessmentCategory {
        id,
        section_id: current.section_id,
        name,
        weight_percent: body.weight_percent,
        drop_lowest: body.drop_lowest,
        sort_order: body.sort_order,
    }))
}

#[utoipa::path(
    delete,
    path = "/v1/categories/{id}",
    tag = "grading",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Category id")),
    responses(
        (status = 204, description = "Deleted (its assignments/quizzes become uncategorised)"),
        (status = 403, description = "Missing assessment.manage for the section", body = ProblemDetails),
        (status = 404, description = "No such category", body = ProblemDetails)
    )
)]
async fn delete_category(access: Access, Path(id): Path<Uuid>) -> Result<StatusCode, ApiError> {
    let mut tx = access.db().begin().await?;
    let current = fetch_category(&mut tx, id).await?;
    require_manage(&access, &mut tx, current.section_id).await?;
    sqlx::query("DELETE FROM assessment_categories WHERE id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    audit::record(
        &mut tx,
        access.user_id(),
        "assessment_category.deleted",
        "assessment_category",
        &id.to_string(),
        json!({}),
    )
    .await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

// -------------------------------------------------------- weighted gradebook

#[derive(Debug, Serialize, ToSchema)]
pub struct BandResult {
    pub label: String,
    pub grade_points: Option<f64>,
    pub is_passing: bool,
    pub color: Option<String>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct WeightedGradebookRow {
    pub student_user_id: Uuid,
    #[schema(example = "LHR26BSCS00017")]
    pub student_id: String,
    pub display_name: String,
    /// One entry per `categories`, in the same order; `null` when the
    /// student has no graded items in that category.
    pub category_percents: Vec<Option<f64>>,
    /// Graded items with no category, averaged on their own; excluded from
    /// `final_percent` whenever the section has any categories at all.
    pub uncategorized_percent: Option<f64>,
    /// Weighted average across categories that have a percent for this
    /// student (weights of the rest are excluded, not treated as zero); or
    /// the plain average of every item when the section has no categories.
    /// `null` with nothing graded yet.
    pub final_percent: Option<f64>,
    pub band: Option<BandResult>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct WeightedGradebook {
    pub categories: Vec<AssessmentCategory>,
    pub rows: Vec<WeightedGradebookRow>,
}

struct ScoredItem {
    category_id: Option<Uuid>,
    student_user_id: Uuid,
    /// 0.0–100.0
    percent: f64,
}

/// Drops the lowest `drop_lowest` values, then averages the rest (`None` if
/// nothing is left).
fn category_average(mut percents: Vec<f64>, drop_lowest: i32) -> Option<f64> {
    percents.sort_by(f64::total_cmp);
    let drop = (drop_lowest as usize).min(percents.len());
    let kept = &percents[drop..];
    if kept.is_empty() {
        None
    } else {
        Some(kept.iter().sum::<f64>() / kept.len() as f64)
    }
}

pub(crate) fn resolve_band(bands: &[GradeBand], percent: f64) -> Option<BandResult> {
    bands
        .iter()
        .find(|band| percent >= band.min_percent && percent <= band.max_percent)
        .map(|band| BandResult {
            label: band.label.clone(),
            grade_points: band.grade_points,
            is_passing: band.is_passing,
            color: band.color.clone(),
        })
}

/// A term/department/program's grade scale bands, falling back to the
/// organisation default -- the same resolution order
/// [`compute_weighted_gradebook`] uses in bulk, factored out here for the
/// single-student case (`grade_change_requests.rs`'s corrections).
pub(crate) async fn resolve_bands_for(
    conn: &mut PgConnection,
    department_id: Option<Uuid>,
    program_id: Option<Uuid>,
    term_id: Option<Uuid>,
) -> Result<Vec<GradeBand>, ApiError> {
    async fn bands_of(conn: &mut PgConnection, scale_id: Uuid) -> Result<Vec<GradeBand>, ApiError> {
        Ok(sqlx::query_as(
            "SELECT min_percent::float8 AS min_percent, max_percent::float8 AS max_percent, \
             label, grade_points::float8 AS grade_points, is_passing, color \
             FROM grade_bands WHERE grade_scale_id = $1 ORDER BY min_percent",
        )
        .bind(scale_id)
        .fetch_all(&mut *conn)
        .await?)
    }

    for (scope, id) in [
        ("term", term_id),
        ("program", program_id),
        ("department", department_id),
    ] {
        let Some(id) = id else { continue };
        let scale_id: Option<Uuid> = sqlx::query_scalar(
            "SELECT grade_scale_id FROM grade_scale_assignments \
             WHERE scope_type = $1 AND scope_id = $2",
        )
        .bind(scope)
        .bind(id)
        .fetch_optional(&mut *conn)
        .await?;
        if let Some(scale_id) = scale_id {
            return bands_of(conn, scale_id).await;
        }
    }
    let default_id: Option<Uuid> =
        sqlx::query_scalar("SELECT id FROM grade_scales WHERE is_default")
            .fetch_optional(&mut *conn)
            .await?;
    match default_id {
        Some(id) => bands_of(conn, id).await,
        None => Ok(Vec::new()),
    }
}

#[utoipa::path(
    get,
    path = "/v1/sections/{id}/gradebook/weighted",
    tag = "grading",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Section id")),
    responses(
        (status = 200, description = "Weighted gradebook with grade bands", body = WeightedGradebook),
        (status = 403, description = "Missing grade.edit or org.structure.view", body = ProblemDetails),
        (status = 404, description = "No such section", body = ProblemDetails)
    )
)]
async fn weighted_gradebook(
    access: Access,
    Path(section_id): Path<Uuid>,
) -> Result<Json<WeightedGradebook>, ApiError> {
    let mut conn = access.db().acquire().await?;
    let resource = section_resource(&mut conn, section_id).await?;
    if !access.allows(keys::GRADE_EDIT, &resource)
        && !access.allows(keys::ORG_STRUCTURE_VIEW, &resource)
    {
        return Err(forbidden());
    }
    Ok(Json(
        compute_weighted_gradebook(&mut conn, section_id).await?,
    ))
}

/// The weighted gradebook's actual computation, reused by
/// `calculation.rs`'s section-results publishing (which needs the same
/// per-student resolved percent and grade band, not just the HTTP shape).
pub(crate) async fn compute_weighted_gradebook(
    conn: &mut PgConnection,
    section_id: Uuid,
) -> Result<WeightedGradebook, ApiError> {
    let categories: Vec<AssessmentCategory> = sqlx::query_as(category_select!(
        "WHERE section_id = $1 ORDER BY sort_order, name"
    ))
    .bind(section_id)
    .fetch_all(&mut *conn)
    .await?;

    let students: Vec<(Uuid, String, String, Option<Uuid>)> = sqlx::query_as(
        "SELECT e.student_user_id, st.student_id, u.display_name, st.program_id \
         FROM enrollments e \
         JOIN students st ON st.user_id = e.student_user_id \
         JOIN users u ON u.id = st.user_id \
         WHERE e.section_id = $1 AND e.status = 'active' ORDER BY st.student_id",
    )
    .bind(section_id)
    .fetch_all(&mut *conn)
    .await?;

    let assignment_scores: Vec<(Option<Uuid>, Uuid, f64)> = sqlx::query_as(
        "SELECT a.category_id, s.student_user_id, \
         (s.score::float8 / a.max_points::float8) * 100 AS percent \
         FROM assignment_submissions s JOIN assignments a ON a.id = s.assignment_id \
         WHERE a.section_id = $1 AND a.published AND s.score IS NOT NULL",
    )
    .bind(section_id)
    .fetch_all(&mut *conn)
    .await?;

    let quiz_scores: Vec<(Option<Uuid>, Uuid, f64)> = sqlx::query_as(
        "SELECT q.category_id, a.student_user_id, \
         MAX(a.score::float8 / NULLIF(a.max_score::float8, 0)) * 100 AS percent \
         FROM quiz_attempts a JOIN quizzes q ON q.id = a.quiz_id \
         WHERE q.section_id = $1 AND q.published AND a.submitted_at IS NOT NULL \
         GROUP BY q.category_id, a.student_user_id, q.id \
         HAVING MAX(a.score::float8 / NULLIF(a.max_score::float8, 0)) IS NOT NULL",
    )
    .bind(section_id)
    .fetch_all(&mut *conn)
    .await?;

    let items: Vec<ScoredItem> = assignment_scores
        .into_iter()
        .chain(quiz_scores)
        .map(|(category_id, student_user_id, percent)| ScoredItem {
            category_id,
            student_user_id,
            percent,
        })
        .collect();

    // Grade scale resolution: this section's own term, else the student's
    // program, else this section's department, else the organisation's
    // default scale. A term override is the most specific -- it names an
    // exact grading period -- so it's checked ahead of a student's program.
    let (department_id, term_id): (Option<Uuid>, Uuid) = sqlx::query_as(
        "SELECT c.department_id, o.term_id FROM sections s \
         JOIN course_offerings o ON o.id = s.offering_id \
         JOIN courses c ON c.id = o.course_id WHERE s.id = $1",
    )
    .bind(section_id)
    .fetch_one(&mut *conn)
    .await?;

    let program_ids: Vec<Uuid> = students
        .iter()
        .filter_map(|(_, _, _, program_id)| *program_id)
        .collect();

    let overrides: Vec<(String, Uuid, Uuid)> = sqlx::query_as(
        "SELECT scope_type, scope_id, grade_scale_id FROM grade_scale_assignments \
         WHERE (scope_type = 'department' AND scope_id = $1) \
            OR (scope_type = 'program' AND scope_id = ANY($2)) \
            OR (scope_type = 'term' AND scope_id = $3)",
    )
    .bind(department_id)
    .bind(&program_ids)
    .bind(term_id)
    .fetch_all(&mut *conn)
    .await?;
    let department_scale = overrides
        .iter()
        .find(|(scope_type, _, _)| scope_type == "department")
        .map(|(_, _, scale_id)| *scale_id);
    let term_scale = overrides
        .iter()
        .find(|(scope_type, _, _)| scope_type == "term")
        .map(|(_, _, scale_id)| *scale_id);
    let program_scales: HashMap<Uuid, Uuid> = overrides
        .iter()
        .filter(|(scope_type, _, _)| scope_type == "program")
        .map(|(_, scope_id, scale_id)| (*scope_id, *scale_id))
        .collect();
    let default_scale_id: Option<Uuid> =
        sqlx::query_scalar("SELECT id FROM grade_scales WHERE is_default")
            .fetch_optional(&mut *conn)
            .await?;

    let mut bands_cache: HashMap<Uuid, Vec<GradeBand>> = HashMap::new();
    for scale_id in program_scales
        .values()
        .copied()
        .chain(department_scale)
        .chain(term_scale)
        .chain(default_scale_id)
        .collect::<std::collections::HashSet<_>>()
    {
        let bands = sqlx::query_as(
            "SELECT min_percent::float8 AS min_percent, max_percent::float8 AS max_percent, \
             label, grade_points::float8 AS grade_points, is_passing, color \
             FROM grade_bands WHERE grade_scale_id = $1 ORDER BY min_percent",
        )
        .bind(scale_id)
        .fetch_all(&mut *conn)
        .await?;
        bands_cache.insert(scale_id, bands);
    }

    let rows = students
        .into_iter()
        .map(|(student_user_id, student_id, display_name, program_id)| {
            let mine: Vec<&ScoredItem> = items
                .iter()
                .filter(|item| item.student_user_id == student_user_id)
                .collect();

            let category_percents: Vec<Option<f64>> = categories
                .iter()
                .map(|category| {
                    let percents: Vec<f64> = mine
                        .iter()
                        .filter(|item| item.category_id == Some(category.id))
                        .map(|item| item.percent)
                        .collect();
                    category_average(percents, category.drop_lowest)
                })
                .collect();

            let uncategorized: Vec<f64> = mine
                .iter()
                .filter(|item| item.category_id.is_none())
                .map(|item| item.percent)
                .collect();
            let uncategorized_percent = category_average(uncategorized, 0);

            let final_percent = if categories.is_empty() {
                let all: Vec<f64> = mine.iter().map(|item| item.percent).collect();
                category_average(all, 0)
            } else {
                let mut weighted_sum = 0.0;
                let mut weight_total = 0.0;
                for (category, percent) in categories.iter().zip(&category_percents) {
                    if let Some(percent) = percent {
                        weighted_sum += percent * category.weight_percent;
                        weight_total += category.weight_percent;
                    }
                }
                if weight_total > 0.0 {
                    Some(weighted_sum / weight_total)
                } else {
                    None
                }
            };

            let scale_id = term_scale
                .or_else(|| program_id.and_then(|id| program_scales.get(&id).copied()))
                .or(department_scale)
                .or(default_scale_id);
            let band = final_percent.and_then(|percent| {
                scale_id
                    .and_then(|id| bands_cache.get(&id))
                    .and_then(|bands| resolve_band(bands, percent))
            });

            WeightedGradebookRow {
                student_user_id,
                student_id,
                display_name,
                category_percents,
                uncategorized_percent,
                final_percent,
                band,
            }
        })
        .collect();

    Ok(WeightedGradebook { categories, rows })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn band(min: f64, max: f64, label: &str, passing: bool) -> GradeBand {
        GradeBand {
            min_percent: min,
            max_percent: max,
            label: label.to_owned(),
            grade_points: None,
            is_passing: passing,
            color: None,
        }
    }

    fn input(min: f64, max: f64, label: &str) -> GradeBandInput {
        GradeBandInput {
            min_percent: min,
            max_percent: max,
            label: label.to_owned(),
            grade_points: None,
            is_passing: true,
            color: None,
        }
    }

    #[test]
    fn bands_must_be_present_in_range_and_non_overlapping() {
        assert!(validate_bands(&[]).is_err());
        assert!(validate_bands(&[input(0.0, 100.0, "P")]).is_ok());
        assert!(validate_bands(&[input(-1.0, 100.0, "P")]).is_err());
        assert!(validate_bands(&[input(0.0, 101.0, "P")]).is_err());
        assert!(validate_bands(&[input(60.0, 40.0, "Backwards")]).is_err());
        assert!(validate_bands(&[input(0.0, 70.0, "F"), input(60.0, 100.0, "P")]).is_err());
        assert!(validate_bands(&[input(0.0, 59.99, "F"), input(60.0, 100.0, "P")]).is_ok());
    }

    #[test]
    fn category_average_drops_the_lowest_scores() {
        assert_eq!(category_average(vec![], 0), None);
        assert_eq!(category_average(vec![80.0], 1), None);
        assert_eq!(category_average(vec![50.0, 100.0], 1), Some(100.0));
        assert_eq!(category_average(vec![50.0, 100.0], 0), Some(75.0));
        assert_eq!(category_average(vec![90.0, 60.0, 30.0], 1), Some(75.0));
    }

    #[test]
    fn band_resolution_picks_the_matching_range() {
        let bands = vec![
            band(0.0, 59.99, "F", false),
            band(60.0, 74.99, "C", true),
            band(75.0, 100.0, "A", true),
        ];
        assert_eq!(resolve_band(&bands, 0.0).map(|b| b.label), Some("F".into()));
        assert_eq!(
            resolve_band(&bands, 59.99).map(|b| b.label),
            Some("F".into())
        );
        assert_eq!(
            resolve_band(&bands, 60.0).map(|b| b.label),
            Some("C".into())
        );
        assert_eq!(
            resolve_band(&bands, 100.0).map(|b| b.label),
            Some("A".into())
        );
        assert!(!resolve_band(&bands, 0.0).expect("band").is_passing);
        // A gap between bands leaves a student with no resolved band.
        let gappy = vec![band(0.0, 40.0, "F", false), band(50.0, 100.0, "P", true)];
        assert!(resolve_band(&gappy, 45.0).is_none());
    }
}
