//! Calculation formulas (PLAN.md §6's "Calculation formulas" and
//! "Versioning" bullets): a small `evalexpr` expression (no I/O, no side
//! effects — inherently sandboxed) turns one course's already-resolved
//! percent and grade band (`grading.rs`'s weighted gradebook) into a
//! grade-point outcome for that course. Term GPA and CGPA are then a fixed
//! credit-hour-weighted average of those outcomes — that aggregation isn't
//! itself part of the configurable formula, since it's standard arithmetic
//! rather than something institutions vary. Repeated-course policy,
//! rounding and grace marks are configurable per formula.
//!
//! Not in this slice: the full "teacher -> HOD -> exam office -> publish"
//! result workflow, report cards, transcripts, grade change requests
//! and promotion/progression rules. This module's `publish_results` is
//! the minimal single-step "lock a section's results" action that result
//! versioning needs something to call.

use std::collections::HashMap;

use axum::Json;
use axum::extract::Path;
use axum::http::StatusCode;
use evalexpr::{
    ContextWithMutableVariables, DefaultNumericTypes, HashMapContext, Value,
    eval_number_with_context,
};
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
use crate::grading::{self, ScaleScope};
use crate::students::{
    Student, can_view as student_can_view, fetch_student, guardian_can_view, student_resource,
};

pub fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(list_formulas, create_formula))
        .routes(routes!(update_formula, delete_formula))
        .routes(routes!(list_formula_assignments, put_formula_assignment))
        .routes(routes!(delete_formula_assignment))
        .routes(routes!(preview_formula))
        .routes(routes!(publish_results))
        .routes(routes!(list_course_results))
        .routes(routes!(my_gpa))
        .routes(routes!(student_gpa))
        .routes(routes!(guardian_student_gpa))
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

// Sample values a formula is validated and previewed against before it can
// be saved (PLAN.md §6: "validated and previewed against sample data
// before activation").
const SAMPLE_PERCENT: f64 = 82.5;
const SAMPLE_BAND_GRADE_POINTS: f64 = 3.3;
const SAMPLE_CREDIT_HOURS: f64 = 3.0;

/// Evaluates a formula against `percent`/`band_grade_points`/`credit_hours`/
/// `grace_marks` — the only variables a formula may use. `evalexpr` has no
/// I/O and no way to affect anything outside the expression itself, so this
/// is safe to run on institution-authored text.
pub(crate) fn evaluate_formula(
    formula: &str,
    percent: f64,
    band_grade_points: f64,
    credit_hours: f64,
    grace_marks: f64,
) -> Result<f64, ApiError> {
    let mut context = HashMapContext::<DefaultNumericTypes>::new();
    context
        .set_value("percent".into(), Value::Float(percent))
        .expect("HashMapContext accepts any variable");
    context
        .set_value("band_grade_points".into(), Value::Float(band_grade_points))
        .expect("HashMapContext accepts any variable");
    context
        .set_value("credit_hours".into(), Value::Float(credit_hours))
        .expect("HashMapContext accepts any variable");
    context
        .set_value("grace_marks".into(), Value::Float(grace_marks))
        .expect("HashMapContext accepts any variable");
    eval_number_with_context(formula, &context)
        .map_err(|err| ApiError::Unprocessable(format!("Formula error: {err}")))
}

// ------------------------------------------------------- calculation formulas

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum RepeatedCoursePolicy {
    /// The highest-scoring attempt counts toward the CGPA.
    Best,
    /// The most recently published attempt counts.
    Latest,
    /// Every attempt's grade points are averaged.
    Average,
}

impl RepeatedCoursePolicy {
    fn as_str(self) -> &'static str {
        match self {
            RepeatedCoursePolicy::Best => "best",
            RepeatedCoursePolicy::Latest => "latest",
            RepeatedCoursePolicy::Average => "average",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum RoundingMode {
    Nearest,
    Up,
    Down,
    /// No rounding.
    None,
}

impl RoundingMode {
    fn as_str(self) -> &'static str {
        match self {
            RoundingMode::Nearest => "nearest",
            RoundingMode::Up => "up",
            RoundingMode::Down => "down",
            RoundingMode::None => "none",
        }
    }
}

fn round_value(value: f64, mode: &str, decimal_places: i32) -> f64 {
    if mode == "none" {
        return value;
    }
    let factor = 10f64.powi(decimal_places);
    let scaled = value * factor;
    let rounded = match mode {
        "up" => scaled.ceil(),
        "down" => scaled.floor(),
        _ => scaled.round(),
    };
    rounded / factor
}

#[derive(Debug, Clone, Serialize, ToSchema, sqlx::FromRow)]
pub struct CalculationFormula {
    pub id: Uuid,
    pub name: String,
    pub is_default: bool,
    #[schema(example = "min(4.0, band_grade_points + grace_marks / 25.0)")]
    pub formula: String,
    pub grace_marks: f64,
    /// `best`, `latest` or `average`.
    pub repeated_course_policy: String,
    /// `nearest`, `up`, `down` or `none`.
    pub rounding_mode: String,
    pub decimal_places: i32,
}

/// `SELECT` for [`CalculationFormula`] followed by the given clause.
macro_rules! formula_select {
    ($rest:literal) => {
        concat!(
            "SELECT id, name, is_default, formula, grace_marks::float8 AS grace_marks, \
             repeated_course_policy, rounding_mode, decimal_places FROM calculation_formulas ",
            $rest
        )
    };
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct CalculationFormulaBody {
    pub name: String,
    #[serde(default)]
    pub is_default: bool,
    pub formula: String,
    #[serde(default)]
    pub grace_marks: f64,
    pub repeated_course_policy: RepeatedCoursePolicy,
    pub rounding_mode: RoundingMode,
    #[serde(default = "default_decimal_places")]
    pub decimal_places: i32,
}

fn default_decimal_places() -> i32 {
    2
}

fn validate_formula_body(body: &CalculationFormulaBody) -> Result<String, ApiError> {
    let name = normalise_name(&body.name)?;
    if !(body.grace_marks >= 0.0 && body.grace_marks.is_finite()) {
        return Err(ApiError::Unprocessable(
            "grace_marks must not be negative".into(),
        ));
    }
    if !(0..=4).contains(&body.decimal_places) {
        return Err(ApiError::Unprocessable("decimal_places must be 0-4".into()));
    }
    let text = body.formula.trim();
    if text.is_empty() || text.chars().count() > 2000 {
        return Err(ApiError::Unprocessable(
            "formula must be 1-2000 characters".into(),
        ));
    }
    evaluate_formula(
        text,
        SAMPLE_PERCENT,
        SAMPLE_BAND_GRADE_POINTS,
        SAMPLE_CREDIT_HOURS,
        body.grace_marks,
    )?;
    Ok(name)
}

async fn fetch_formula(conn: &mut PgConnection, id: Uuid) -> Result<CalculationFormula, ApiError> {
    sqlx::query_as(formula_select!("WHERE id = $1"))
        .bind(id)
        .fetch_optional(&mut *conn)
        .await?
        .ok_or_else(|| ApiError::NotFound("No such calculation formula".into()))
}

#[utoipa::path(
    get,
    path = "/v1/calculation-formulas",
    tag = "grading",
    security(("bearer" = [])),
    responses(
        (status = 200, description = "Calculation formulas", body = [CalculationFormula]),
        (status = 403, description = "Missing org.structure.view", body = ProblemDetails)
    )
)]
async fn list_formulas(access: Access) -> Result<Json<Vec<CalculationFormula>>, ApiError> {
    access.require_anywhere(keys::ORG_STRUCTURE_VIEW)?;
    let mut conn = access.db().acquire().await?;
    let formulas = sqlx::query_as(formula_select!("ORDER BY name"))
        .fetch_all(&mut *conn)
        .await?;
    Ok(Json(formulas))
}

#[utoipa::path(
    post,
    path = "/v1/calculation-formulas",
    tag = "grading",
    security(("bearer" = [])),
    request_body = CalculationFormulaBody,
    responses(
        (status = 201, description = "Created", body = CalculationFormula),
        (status = 403, description = "Missing academics.manage for the organisation", body = ProblemDetails),
        (status = 409, description = "Name already used", body = ProblemDetails),
        (status = 422, description = "Invalid name, formula or settings", body = ProblemDetails)
    )
)]
async fn create_formula(
    access: Access,
    Json(body): Json<CalculationFormulaBody>,
) -> Result<(StatusCode, Json<CalculationFormula>), ApiError> {
    access.require(keys::ACADEMICS_MANAGE, &Resource::ORGANIZATION)?;
    let name = validate_formula_body(&body)?;
    let mut tx = access.db().begin().await?;
    let id = new_id();
    if body.is_default {
        sqlx::query(
            "UPDATE calculation_formulas SET is_default = false, updated_at = now() WHERE is_default",
        )
        .execute(&mut *tx)
        .await?;
    }
    sqlx::query(
        "INSERT INTO calculation_formulas \
         (id, name, is_default, formula, grace_marks, repeated_course_policy, rounding_mode, decimal_places) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8)",
    )
    .bind(id)
    .bind(&name)
    .bind(body.is_default)
    .bind(body.formula.trim())
    .bind(body.grace_marks)
    .bind(body.repeated_course_policy.as_str())
    .bind(body.rounding_mode.as_str())
    .bind(body.decimal_places)
    .execute(&mut *tx)
    .await
    .map_err(|err| match &err {
        sqlx::Error::Database(db) if db.is_unique_violation() => {
            ApiError::Conflict("A calculation formula with this name already exists".into())
        }
        _ => ApiError::from(err),
    })?;
    audit::record(
        &mut tx,
        access.user_id(),
        "calculation_formula.created",
        "calculation_formula",
        &id.to_string(),
        json!({ "name": name }),
    )
    .await?;
    let formula = fetch_formula(&mut tx, id).await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(formula)))
}

#[utoipa::path(
    put,
    path = "/v1/calculation-formulas/{id}",
    tag = "grading",
    security(("bearer" = [])),
    request_body = CalculationFormulaBody,
    params(("id" = Uuid, Path, description = "Calculation formula id")),
    responses(
        (status = 200, description = "Updated", body = CalculationFormula),
        (status = 403, description = "Missing academics.manage for the organisation", body = ProblemDetails),
        (status = 404, description = "No such calculation formula", body = ProblemDetails),
        (status = 409, description = "Name already used", body = ProblemDetails),
        (status = 422, description = "Invalid name, formula or settings", body = ProblemDetails)
    )
)]
async fn update_formula(
    access: Access,
    Path(id): Path<Uuid>,
    Json(body): Json<CalculationFormulaBody>,
) -> Result<Json<CalculationFormula>, ApiError> {
    access.require(keys::ACADEMICS_MANAGE, &Resource::ORGANIZATION)?;
    let name = validate_formula_body(&body)?;
    let mut tx = access.db().begin().await?;
    fetch_formula(&mut tx, id).await?;
    if body.is_default {
        sqlx::query(
            "UPDATE calculation_formulas SET is_default = false, updated_at = now() \
             WHERE is_default AND id <> $1",
        )
        .bind(id)
        .execute(&mut *tx)
        .await?;
    }
    sqlx::query(
        "UPDATE calculation_formulas SET name = $2, is_default = $3, formula = $4, \
         grace_marks = $5, repeated_course_policy = $6, rounding_mode = $7, decimal_places = $8, \
         updated_at = now() WHERE id = $1",
    )
    .bind(id)
    .bind(&name)
    .bind(body.is_default)
    .bind(body.formula.trim())
    .bind(body.grace_marks)
    .bind(body.repeated_course_policy.as_str())
    .bind(body.rounding_mode.as_str())
    .bind(body.decimal_places)
    .execute(&mut *tx)
    .await
    .map_err(|err| match &err {
        sqlx::Error::Database(db) if db.is_unique_violation() => {
            ApiError::Conflict("A calculation formula with this name already exists".into())
        }
        _ => ApiError::from(err),
    })?;
    audit::record(
        &mut tx,
        access.user_id(),
        "calculation_formula.updated",
        "calculation_formula",
        &id.to_string(),
        json!({ "name": name }),
    )
    .await?;
    let formula = fetch_formula(&mut tx, id).await?;
    tx.commit().await?;
    Ok(Json(formula))
}

#[utoipa::path(
    delete,
    path = "/v1/calculation-formulas/{id}",
    tag = "grading",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Calculation formula id")),
    responses(
        (status = 204, description = "Deleted"),
        (status = 403, description = "Missing academics.manage for the organisation", body = ProblemDetails),
        (status = 404, description = "No such calculation formula", body = ProblemDetails),
        (status = 409, description = "In use by a department or program override", body = ProblemDetails)
    )
)]
async fn delete_formula(access: Access, Path(id): Path<Uuid>) -> Result<StatusCode, ApiError> {
    access.require(keys::ACADEMICS_MANAGE, &Resource::ORGANIZATION)?;
    let mut tx = access.db().begin().await?;
    fetch_formula(&mut tx, id).await?;
    sqlx::query("DELETE FROM calculation_formulas WHERE id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(|err| match &err {
            sqlx::Error::Database(db) if db.is_foreign_key_violation() => {
                ApiError::Conflict("Unassign it from every department and program first".into())
            }
            _ => ApiError::from(err),
        })?;
    audit::record(
        &mut tx,
        access.user_id(),
        "calculation_formula.deleted",
        "calculation_formula",
        &id.to_string(),
        json!({}),
    )
    .await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

// --------------------------------------------------------- formula preview

#[derive(Debug, Deserialize, ToSchema)]
pub struct FormulaPreviewBody {
    pub formula: String,
    #[serde(default)]
    pub grace_marks: f64,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct FormulaPreviewResult {
    /// The formula's outcome against fixed sample data (percent 82.5,
    /// band_grade_points 3.3, credit_hours 3.0).
    pub result: f64,
}

#[utoipa::path(
    post,
    path = "/v1/calculation-formulas/preview",
    tag = "grading",
    security(("bearer" = [])),
    request_body = FormulaPreviewBody,
    responses(
        (status = 200, description = "The formula's result against sample data", body = FormulaPreviewResult),
        (status = 403, description = "Missing academics.manage for the organisation", body = ProblemDetails),
        (status = 422, description = "The formula failed to evaluate", body = ProblemDetails)
    )
)]
async fn preview_formula(
    access: Access,
    Json(body): Json<FormulaPreviewBody>,
) -> Result<Json<FormulaPreviewResult>, ApiError> {
    access.require(keys::ACADEMICS_MANAGE, &Resource::ORGANIZATION)?;
    let result = evaluate_formula(
        body.formula.trim(),
        SAMPLE_PERCENT,
        SAMPLE_BAND_GRADE_POINTS,
        SAMPLE_CREDIT_HOURS,
        body.grace_marks,
    )?;
    Ok(Json(FormulaPreviewResult { result }))
}

// ----------------------------------------------------- formula assignments

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct CalculationFormulaAssignment {
    pub scope_type: String,
    pub scope_id: Uuid,
    pub calculation_formula_id: Uuid,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct CalculationFormulaAssignmentBody {
    pub scope_type: ScaleScope,
    pub scope_id: Uuid,
    pub calculation_formula_id: Uuid,
}

#[utoipa::path(
    get,
    path = "/v1/calculation-formula-assignments",
    tag = "grading",
    security(("bearer" = [])),
    responses(
        (status = 200, description = "Department/program overrides", body = [CalculationFormulaAssignment]),
        (status = 403, description = "Missing org.structure.view", body = ProblemDetails)
    )
)]
async fn list_formula_assignments(
    access: Access,
) -> Result<Json<Vec<CalculationFormulaAssignment>>, ApiError> {
    access.require_anywhere(keys::ORG_STRUCTURE_VIEW)?;
    let mut conn = access.db().acquire().await?;
    let rows = sqlx::query_as(
        "SELECT scope_type, scope_id, calculation_formula_id FROM calculation_formula_assignments \
         ORDER BY scope_type, scope_id",
    )
    .fetch_all(&mut *conn)
    .await?;
    Ok(Json(rows))
}

#[utoipa::path(
    put,
    path = "/v1/calculation-formula-assignments",
    tag = "grading",
    security(("bearer" = [])),
    request_body = CalculationFormulaAssignmentBody,
    responses(
        (status = 200, description = "Set", body = CalculationFormulaAssignment),
        (status = 403, description = "Missing academics.manage for the organisation", body = ProblemDetails),
        (status = 422, description = "Unknown department, program or formula", body = ProblemDetails)
    )
)]
async fn put_formula_assignment(
    access: Access,
    Json(body): Json<CalculationFormulaAssignmentBody>,
) -> Result<Json<CalculationFormulaAssignment>, ApiError> {
    access.require(keys::ACADEMICS_MANAGE, &Resource::ORGANIZATION)?;
    // `ScaleScope` is shared with grade-scale overrides, which gained a
    // `Term` variant (PLAN.md §6) this table's own CHECK constraint was
    // deliberately not widened for -- formula overrides stay
    // department/program-only, so this is refused here rather than left to
    // fail as a raw constraint violation.
    if body.scope_type == ScaleScope::Term {
        return Err(ApiError::Unprocessable(
            "Calculation formula overrides don't support the term scope".into(),
        ));
    }
    let mut tx = access.db().begin().await?;
    if !body.scope_type.exists(&mut tx, body.scope_id).await? {
        return Err(ApiError::Unprocessable(format!(
            "No such {}",
            body.scope_type.as_str()
        )));
    }
    fetch_formula(&mut tx, body.calculation_formula_id)
        .await
        .map_err(|err| match err {
            ApiError::NotFound(message) => ApiError::Unprocessable(message),
            other => other,
        })?;
    sqlx::query(
        "INSERT INTO calculation_formula_assignments (scope_type, scope_id, calculation_formula_id) \
         VALUES ($1, $2, $3) \
         ON CONFLICT (scope_type, scope_id) DO UPDATE SET calculation_formula_id = EXCLUDED.calculation_formula_id",
    )
    .bind(body.scope_type.as_str())
    .bind(body.scope_id)
    .bind(body.calculation_formula_id)
    .execute(&mut *tx)
    .await?;
    audit::record(
        &mut tx,
        access.user_id(),
        "calculation_formula_assignment.set",
        body.scope_type.as_str(),
        &body.scope_id.to_string(),
        json!({ "calculation_formula_id": body.calculation_formula_id }),
    )
    .await?;
    tx.commit().await?;
    Ok(Json(CalculationFormulaAssignment {
        scope_type: body.scope_type.as_str().to_owned(),
        scope_id: body.scope_id,
        calculation_formula_id: body.calculation_formula_id,
    }))
}

#[utoipa::path(
    delete,
    path = "/v1/calculation-formula-assignments/{scope_type}/{scope_id}",
    tag = "grading",
    security(("bearer" = [])),
    params(
        ("scope_type" = ScaleScope, Path, description = "department or program"),
        ("scope_id" = Uuid, Path)
    ),
    responses(
        (status = 204, description = "Cleared (falls back to the default formula)"),
        (status = 403, description = "Missing academics.manage for the organisation", body = ProblemDetails)
    )
)]
async fn delete_formula_assignment(
    access: Access,
    Path((scope_type, scope_id)): Path<(ScaleScope, Uuid)>,
) -> Result<StatusCode, ApiError> {
    access.require(keys::ACADEMICS_MANAGE, &Resource::ORGANIZATION)?;
    let mut tx = access.db().begin().await?;
    sqlx::query(
        "DELETE FROM calculation_formula_assignments WHERE scope_type = $1 AND scope_id = $2",
    )
    .bind(scope_type.as_str())
    .bind(scope_id)
    .execute(&mut *tx)
    .await?;
    audit::record(
        &mut tx,
        access.user_id(),
        "calculation_formula_assignment.cleared",
        scope_type.as_str(),
        &scope_id.to_string(),
        json!({}),
    )
    .await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

/// The formula a department/program uses, falling back to the organisation
/// default — same resolution order as grade scales (`grading.rs`).
/// `None` if nothing is configured yet, in which case callers fall back to
/// using a course's band grade points directly.
pub(crate) async fn resolve_formula(
    conn: &mut PgConnection,
    department_id: Option<Uuid>,
    program_id: Option<Uuid>,
) -> Result<Option<CalculationFormula>, ApiError> {
    for (scope, id) in [
        (ScaleScope::Program, program_id),
        (ScaleScope::Department, department_id),
    ] {
        let Some(id) = id else { continue };
        let formula_id: Option<Uuid> = sqlx::query_scalar(
            "SELECT calculation_formula_id FROM calculation_formula_assignments \
             WHERE scope_type = $1 AND scope_id = $2",
        )
        .bind(scope.as_str())
        .bind(id)
        .fetch_optional(&mut *conn)
        .await?;
        if let Some(formula_id) = formula_id {
            return Ok(Some(fetch_formula(conn, formula_id).await?));
        }
    }
    let default_id: Option<Uuid> =
        sqlx::query_scalar("SELECT id FROM calculation_formulas WHERE is_default")
            .fetch_optional(&mut *conn)
            .await?;
    match default_id {
        Some(id) => Ok(Some(fetch_formula(conn, id).await?)),
        None => Ok(None),
    }
}

// -------------------------------------------------------- publishing results

#[derive(Debug, Serialize, ToSchema)]
pub struct PublishedResult {
    pub student_user_id: Uuid,
    pub credit_hours: f64,
    pub percent: f64,
    pub band_label: Option<String>,
    pub grade_points: f64,
}

/// Locks in a section's current weighted-gradebook results as this term's
/// transcript line for each actively-enrolled student with a computed
/// percent — students with nothing graded yet are skipped, not published
/// with a zero. Republishing (e.g. after fixing a grade) overwrites the
/// same row rather than duplicating it.
#[utoipa::path(
    post,
    path = "/v1/sections/{id}/publish-results",
    tag = "grading",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Section id")),
    responses(
        (status = 200, description = "Published", body = [PublishedResult]),
        (status = 403, description = "Missing grade.edit for the section", body = ProblemDetails),
        (status = 404, description = "No such section", body = ProblemDetails)
    )
)]
async fn publish_results(
    access: Access,
    Path(section_id): Path<Uuid>,
) -> Result<Json<Vec<PublishedResult>>, ApiError> {
    let mut tx = access.db().begin().await?;
    let resource = section_resource(&mut tx, section_id).await?;
    access.require(keys::GRADE_EDIT, &resource)?;
    let published = publish_section_results(&mut tx, section_id, access.user_id()).await?;
    tx.commit().await?;
    Ok(Json(published))
}

/// The actual "lock in a section's weighted-gradebook results" work, shared
/// by the direct-publish endpoint above and the `results_workflow`'s final
/// publish step: computes each actively-enrolled student's grade points and
/// upserts a `course_results` row, then records the same audit entry either
/// caller would otherwise duplicate. Callers own the transaction (begin,
/// permission check and commit are theirs) so this never commits itself.
pub(crate) async fn publish_section_results(
    tx: &mut PgConnection,
    section_id: Uuid,
    published_by: Uuid,
) -> Result<Vec<PublishedResult>, ApiError> {
    #[derive(sqlx::FromRow)]
    struct SectionCourse {
        course_id: Uuid,
        term_id: Uuid,
        credit_hours: f64,
        department_id: Option<Uuid>,
    }
    let course: SectionCourse = sqlx::query_as(
        "SELECT c.id AS course_id, o.term_id, c.credit_hours::float8 AS credit_hours, c.department_id \
         FROM sections s \
         JOIN course_offerings o ON o.id = s.offering_id \
         JOIN courses c ON c.id = o.course_id \
         WHERE s.id = $1",
    )
    .bind(section_id)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(|| ApiError::NotFound("No such section".into()))?;

    let gradebook = grading::compute_weighted_gradebook(&mut *tx, section_id).await?;

    let mut published = Vec::new();
    for row in gradebook.rows {
        let Some(percent) = row.final_percent else {
            continue;
        };
        let band_grade_points = row.band.as_ref().and_then(|band| band.grade_points);
        let band_label = row.band.as_ref().map(|band| band.label.clone());

        let student_program_id: Option<Uuid> =
            sqlx::query_scalar("SELECT program_id FROM students WHERE user_id = $1")
                .bind(row.student_user_id)
                .fetch_optional(&mut *tx)
                .await?
                .flatten();
        let formula = resolve_formula(&mut *tx, course.department_id, student_program_id).await?;
        let grade_points = match &formula {
            Some(formula) => evaluate_formula(
                &formula.formula,
                percent,
                band_grade_points.unwrap_or(0.0),
                course.credit_hours,
                formula.grace_marks,
            )?,
            None => band_grade_points.unwrap_or(0.0),
        };

        let id = new_id();
        sqlx::query(
            "INSERT INTO course_results \
             (id, student_user_id, section_id, course_id, term_id, credit_hours, percent, \
              band_label, band_grade_points, grade_points, calculation_formula_id, published_by) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12) \
             ON CONFLICT (student_user_id, section_id) DO UPDATE SET \
               credit_hours = EXCLUDED.credit_hours, percent = EXCLUDED.percent, \
               band_label = EXCLUDED.band_label, band_grade_points = EXCLUDED.band_grade_points, \
               grade_points = EXCLUDED.grade_points, \
               calculation_formula_id = EXCLUDED.calculation_formula_id, \
               published_at = now(), published_by = EXCLUDED.published_by",
        )
        .bind(id)
        .bind(row.student_user_id)
        .bind(section_id)
        .bind(course.course_id)
        .bind(course.term_id)
        .bind(course.credit_hours)
        .bind(percent)
        .bind(&band_label)
        .bind(band_grade_points)
        .bind(grade_points)
        .bind(formula.as_ref().map(|formula| formula.id))
        .bind(published_by)
        .execute(&mut *tx)
        .await?;

        published.push(PublishedResult {
            student_user_id: row.student_user_id,
            credit_hours: course.credit_hours,
            percent,
            band_label,
            grade_points,
        });
    }

    audit::record(
        tx,
        published_by,
        "section.results_published",
        "section",
        &section_id.to_string(),
        json!({ "count": published.len() }),
    )
    .await?;
    Ok(published)
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct CourseResult {
    pub id: Uuid,
    pub student_user_id: Uuid,
    pub student_name: String,
    pub credit_hours: f64,
    pub percent: f64,
    pub band_label: Option<String>,
    pub grade_points: f64,
    pub published_at: String,
}

/// A section's already-*published*, locked-in `course_results` rows (as
/// opposed to `grading.rs`'s weighted gradebook, which is the live,
/// pre-publish view) — what `grade_change_requests.rs` needs a `course_result`
/// id to act on.
#[utoipa::path(
    get,
    path = "/v1/sections/{id}/results",
    tag = "grading",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Section id")),
    responses(
        (status = 200, description = "Published results, by student name", body = [CourseResult]),
        (status = 403, description = "Missing grade.edit, results.review or results.publish for the section", body = ProblemDetails),
        (status = 404, description = "No such section", body = ProblemDetails)
    )
)]
async fn list_course_results(
    access: Access,
    Path(section_id): Path<Uuid>,
) -> Result<Json<Vec<CourseResult>>, ApiError> {
    let mut conn = access.db().acquire().await?;
    let resource = section_resource(&mut conn, section_id).await?;
    let can_view = access.allows(keys::GRADE_EDIT, &resource)
        || access.allows(keys::RESULTS_REVIEW, &resource)
        || access.allows(keys::RESULTS_PUBLISH, &resource);
    if !can_view {
        return Err(forbidden());
    }
    let results = sqlx::query_as(
        "SELECT cr.id, cr.student_user_id, u.display_name AS student_name, \
         cr.credit_hours::float8 AS credit_hours, cr.percent::float8 AS percent, \
         cr.band_label, cr.grade_points::float8 AS grade_points, \
         to_json(cr.published_at) #>> '{}' AS published_at \
         FROM course_results cr \
         JOIN users u ON u.id = cr.student_user_id \
         WHERE cr.section_id = $1 \
         ORDER BY u.display_name",
    )
    .bind(section_id)
    .fetch_all(&mut *conn)
    .await?;
    Ok(Json(results))
}

// -------------------------------------------------------------- GPA / CGPA

#[derive(Debug, Serialize, ToSchema)]
pub struct TermGpa {
    pub term_id: Uuid,
    pub term_name: String,
    pub gpa: f64,
    pub credit_hours: f64,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct GpaSummary {
    /// In the order results were published, oldest term first.
    pub terms: Vec<TermGpa>,
    /// `null` with no published results yet.
    pub cgpa: Option<f64>,
    pub total_credit_hours: f64,
}

#[derive(sqlx::FromRow)]
struct ResultRow {
    term_id: Uuid,
    term_name: String,
    course_id: Uuid,
    credit_hours: f64,
    grade_points: f64,
    /// ISO 8601 — compares lexicographically in chronological order.
    published_at: String,
}

/// Applies a formula's repeated-course policy across every attempt of each
/// course, returning one `(course_id, grade_points, credit_hours)` per
/// distinct course for the CGPA to weight.
fn apply_repeated_course_policy(rows: &[ResultRow], policy: &str) -> Vec<(Uuid, f64, f64)> {
    let mut by_course: HashMap<Uuid, Vec<&ResultRow>> = HashMap::new();
    for row in rows {
        by_course.entry(row.course_id).or_default().push(row);
    }
    by_course
        .into_iter()
        .map(|(course_id, attempts)| {
            let (grade_points, credit_hours) = match policy {
                "best" => {
                    let best = attempts
                        .iter()
                        .max_by(|a, b| a.grade_points.total_cmp(&b.grade_points))
                        .expect("at least one attempt");
                    (best.grade_points, best.credit_hours)
                }
                "latest" => {
                    let latest = attempts
                        .iter()
                        .max_by(|a, b| a.published_at.cmp(&b.published_at))
                        .expect("at least one attempt");
                    (latest.grade_points, latest.credit_hours)
                }
                _ => {
                    // "average"
                    let sum: f64 = attempts.iter().map(|a| a.grade_points).sum();
                    let latest = attempts
                        .iter()
                        .max_by(|a, b| a.published_at.cmp(&b.published_at))
                        .expect("at least one attempt");
                    (sum / attempts.len() as f64, latest.credit_hours)
                }
            };
            (course_id, grade_points, credit_hours)
        })
        .collect()
}

pub(crate) async fn compute_gpa(
    conn: &mut PgConnection,
    student: &Student,
) -> Result<GpaSummary, ApiError> {
    let formula = resolve_formula(conn, student.department_id, student.program_id).await?;
    let rounding_mode = formula
        .as_ref()
        .map(|formula| formula.rounding_mode.as_str())
        .unwrap_or("nearest")
        .to_owned();
    let decimal_places = formula
        .as_ref()
        .map(|formula| formula.decimal_places)
        .unwrap_or(2);
    let repeated_course_policy = formula
        .as_ref()
        .map(|formula| formula.repeated_course_policy.as_str())
        .unwrap_or("best")
        .to_owned();

    let rows: Vec<ResultRow> = sqlx::query_as(
        "SELECT cr.term_id, t.name AS term_name, cr.course_id, \
         cr.credit_hours::float8 AS credit_hours, cr.grade_points::float8 AS grade_points, \
         to_json(cr.published_at) #>> '{}' AS published_at \
         FROM course_results cr \
         JOIN terms t ON t.id = cr.term_id \
         WHERE cr.student_user_id = $1 \
         ORDER BY t.starts_on",
    )
    .bind(student.user_id)
    .fetch_all(&mut *conn)
    .await?;

    let mut terms: Vec<(Uuid, String, Vec<&ResultRow>)> = Vec::new();
    for row in &rows {
        match terms.iter_mut().find(|(id, _, _)| *id == row.term_id) {
            Some(entry) => entry.2.push(row),
            None => terms.push((row.term_id, row.term_name.clone(), vec![row])),
        }
    }
    let term_results: Vec<TermGpa> = terms
        .into_iter()
        .map(|(term_id, term_name, items)| {
            let total_credit: f64 = items.iter().map(|row| row.credit_hours).sum();
            let weighted: f64 = items
                .iter()
                .map(|row| row.grade_points * row.credit_hours)
                .sum();
            let gpa = if total_credit > 0.0 {
                round_value(weighted / total_credit, &rounding_mode, decimal_places)
            } else {
                0.0
            };
            TermGpa {
                term_id,
                term_name,
                gpa,
                credit_hours: total_credit,
            }
        })
        .collect();

    // The CGPA's own credit-hour total, not a sum of each term's (a repeated
    // course only counts once here, matching the repeated-course policy
    // that already picked a single representative attempt for it).
    let per_course = apply_repeated_course_policy(&rows, &repeated_course_policy);
    let total_credit_hours: f64 = per_course.iter().map(|(_, _, credit)| credit).sum();
    let cgpa = if total_credit_hours > 0.0 {
        let weighted: f64 = per_course
            .iter()
            .map(|(_, points, credit)| points * credit)
            .sum();
        Some(round_value(
            weighted / total_credit_hours,
            &rounding_mode,
            decimal_places,
        ))
    } else {
        None
    };

    Ok(GpaSummary {
        terms: term_results,
        cgpa,
        total_credit_hours,
    })
}

#[utoipa::path(
    get,
    path = "/v1/me/gpa",
    tag = "grading",
    security(("bearer" = [])),
    responses(
        (status = 200, description = "Term GPA and cumulative GPA", body = GpaSummary),
        (status = 404, description = "The signed-in user isn't a student", body = ProblemDetails)
    )
)]
async fn my_gpa(access: Access) -> Result<Json<GpaSummary>, ApiError> {
    let mut conn = access.db().acquire().await?;
    let student = fetch_student(&mut conn, access.user_id()).await?;
    Ok(Json(compute_gpa(&mut conn, &student).await?))
}

#[utoipa::path(
    get,
    path = "/v1/students/{id}/gpa",
    tag = "grading",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Student user id")),
    responses(
        (status = 200, description = "Term GPA and cumulative GPA", body = GpaSummary),
        (status = 403, description = "Missing user.view or student.admit", body = ProblemDetails),
        (status = 404, description = "No such student", body = ProblemDetails)
    )
)]
async fn student_gpa(
    access: Access,
    Path(student_id): Path<Uuid>,
) -> Result<Json<GpaSummary>, ApiError> {
    let mut conn = access.db().acquire().await?;
    let student = fetch_student(&mut conn, student_id).await?;
    if !student_can_view(&access, &student_resource(&student)) {
        return Err(forbidden());
    }
    Ok(Json(compute_gpa(&mut conn, &student).await?))
}

/// A linked student's term and cumulative GPA, for their guardian (PLAN.md
/// §6's guardian portal) — the same computation as [`student_gpa`],
/// gated by [`guardian_can_view`] instead of an `Access` permission.
#[utoipa::path(
    get,
    path = "/v1/guardian/students/{id}/gpa",
    tag = "grading",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Student user id")),
    responses(
        (status = 200, description = "Term GPA and cumulative GPA", body = GpaSummary),
        (status = 403, description = "Not a guardian of this student", body = ProblemDetails),
        (status = 404, description = "No such student", body = ProblemDetails)
    )
)]
async fn guardian_student_gpa(
    access: Access,
    Path(student_id): Path<Uuid>,
) -> Result<Json<GpaSummary>, ApiError> {
    let mut conn = access.db().acquire().await?;
    let student = fetch_student(&mut conn, student_id).await?;
    if !guardian_can_view(&mut conn, access.user_id(), student_id).await? {
        return Err(forbidden());
    }
    Ok(Json(compute_gpa(&mut conn, &student).await?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formulas_are_validated_against_sample_data() {
        assert!(evaluate_formula("band_grade_points", 82.5, 3.3, 3.0, 0.0).is_ok());
        assert!(evaluate_formula("percent / 25", 82.5, 3.3, 3.0, 0.0).is_ok());
        assert!(evaluate_formula("not a formula", 82.5, 3.3, 3.0, 0.0).is_err());
        assert!(evaluate_formula("percent > 50", 82.5, 3.3, 3.0, 0.0).is_err());
    }

    #[test]
    fn grace_marks_are_available_but_not_applied_unless_the_formula_uses_them() {
        assert_eq!(
            evaluate_formula("band_grade_points", 40.0, 1.0, 3.0, 5.0).expect("valid"),
            1.0
        );
        assert_eq!(
            evaluate_formula("band_grade_points + grace_marks", 40.0, 1.0, 3.0, 5.0)
                .expect("valid"),
            6.0
        );
    }

    #[test]
    fn rounding_modes_behave_as_named() {
        assert_eq!(round_value(3.456, "nearest", 2), 3.46);
        assert_eq!(round_value(3.454, "nearest", 2), 3.45);
        assert_eq!(round_value(3.451, "up", 2), 3.46);
        assert_eq!(round_value(3.459, "down", 2), 3.45);
        assert_eq!(round_value(3.456789, "none", 2), 3.456789);
    }

    fn row(course: Uuid, points: f64, credit: f64, published_at: &str) -> ResultRow {
        ResultRow {
            term_id: Uuid::nil(),
            term_name: String::new(),
            course_id: course,
            credit_hours: credit,
            grade_points: points,
            published_at: published_at.to_owned(),
        }
    }

    #[test]
    fn repeated_course_policies_pick_the_right_attempt() {
        let course = Uuid::now_v7();
        let attempts = vec![
            row(course, 1.0, 3.0, "2026-01-01T00:00:00Z"),
            row(course, 3.0, 3.0, "2026-06-01T00:00:00Z"),
        ];

        let best = apply_repeated_course_policy(&attempts, "best");
        assert_eq!(best, vec![(course, 3.0, 3.0)]);

        let latest = apply_repeated_course_policy(&attempts, "latest");
        assert_eq!(latest, vec![(course, 3.0, 3.0)]);

        let average = apply_repeated_course_policy(&attempts, "average");
        assert_eq!(average, vec![(course, 2.0, 3.0)]);
    }
}
