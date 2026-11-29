//! Custom fields on staff/student profiles (PLAN.md §6):
//! an organisation defines extra fields (a `text`, `number`, `date` or
//! `select` from a fixed list) it wants to track per person, since there's
//! no way to anticipate every school's own record-keeping needs otherwise.
//! Definitions are org-wide data (`org.settings.manage`, the same "how
//! this organisation is configured" trust every other org-level setting
//! already uses); a value belongs to one subject and is gated exactly the
//! way viewing/editing that subject already is (`staff.rs`'s own
//! `member_resource`/`USER_VIEW`/`USER_MANAGE`, `students.rs`'s own
//! `student_resource`/`can_view`/`STUDENT_ADMIT`).

use axum::Json;
use axum::extract::{Path, Query};
use mlms_core::new_id;
use mlms_http_common::{ApiError, ProblemDetails};
use mlms_rbac::{Resource, keys};
use serde::{Deserialize, Serialize};
use sqlx::PgConnection;
use utoipa::{IntoParams, ToSchema};
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;
use uuid::Uuid;

use crate::AppState;
use crate::authz::Access;
use crate::staff::{fetch_member, member_resource};
use crate::students::{can_view, fetch_student, student_resource};

pub fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(list_definitions, create_definition))
        .routes(routes!(update_definition, delete_definition))
        .routes(routes!(staff_values, put_staff_values))
        .routes(routes!(student_values, put_student_values))
}

fn forbidden() -> ApiError {
    ApiError::Forbidden("You don't have permission to do this".into())
}

fn require_manage(access: &Access) -> Result<(), ApiError> {
    access.require(keys::ORG_SETTINGS_MANAGE, &Resource::ORGANIZATION)
}

fn normalise_label(value: &str) -> Result<String, ApiError> {
    let value = value.trim();
    if value.is_empty() || value.chars().count() > 100 {
        return Err(ApiError::Unprocessable(
            "Labels must be 1–100 characters".into(),
        ));
    }
    Ok(value.to_owned())
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct CustomFieldDefinition {
    pub id: Uuid,
    /// `staff` or `student`.
    pub applies_to: String,
    pub label: String,
    /// `text`, `number`, `date` or `select`.
    pub field_type: String,
    /// Only for `select`; `null` otherwise.
    pub options: Option<Vec<String>>,
    pub position: i32,
}

/// `SELECT` for [`CustomFieldDefinition`] followed by the given clause.
macro_rules! definition_select {
    ($rest:literal) => {
        concat!(
            "SELECT id, applies_to, label, field_type, options, position \
             FROM custom_field_definitions ",
            $rest
        )
    };
}

async fn fetch_definition(
    conn: &mut PgConnection,
    id: Uuid,
) -> Result<CustomFieldDefinition, ApiError> {
    sqlx::query_as(definition_select!("WHERE id = $1"))
        .bind(id)
        .fetch_optional(&mut *conn)
        .await?
        .ok_or_else(|| ApiError::NotFound("No such custom field".into()))
}

#[derive(Debug, Deserialize, IntoParams)]
pub struct DefinitionQuery {
    /// `staff` or `student`.
    pub applies_to: String,
}

/// A custom field's own labels/types are org configuration, not personal
/// data about anyone -- visible to any signed-in user, the same reach a
/// section's own timetable or content already has for its participants,
/// just organisation-wide instead. Only creating, editing or deleting one
/// needs `org.settings.manage`.
#[utoipa::path(
    get,
    path = "/v1/custom-fields",
    tag = "custom_fields",
    security(("bearer" = [])),
    params(DefinitionQuery),
    responses((status = 200, description = "Definitions, in display order", body = [CustomFieldDefinition]))
)]
async fn list_definitions(
    access: Access,
    Query(query): Query<DefinitionQuery>,
) -> Result<Json<Vec<CustomFieldDefinition>>, ApiError> {
    Ok(Json(
        sqlx::query_as(definition_select!(
            "WHERE applies_to = $1 ORDER BY position, created_at"
        ))
        .bind(&query.applies_to)
        .fetch_all(access.db())
        .await?,
    ))
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct DefinitionBody {
    /// `staff` or `student`.
    pub applies_to: String,
    pub label: String,
    /// `text`, `number`, `date` or `select`.
    pub field_type: String,
    /// Required (2 or more entries) for `select`; ignored otherwise.
    pub options: Option<Vec<String>>,
    pub position: Option<i32>,
}

fn validate_definition(body: &DefinitionBody) -> Result<(String, Option<Vec<String>>), ApiError> {
    if body.applies_to != "staff" && body.applies_to != "student" {
        return Err(ApiError::Unprocessable(
            "applies_to must be staff or student".into(),
        ));
    }
    let label = normalise_label(&body.label)?;
    match body.field_type.as_str() {
        "text" | "number" | "date" => Ok((label, None)),
        "select" => {
            let options: Vec<String> = body
                .options
                .as_deref()
                .unwrap_or_default()
                .iter()
                .map(|o| o.trim().to_owned())
                .filter(|o| !o.is_empty())
                .collect();
            if options.len() < 2 {
                return Err(ApiError::Unprocessable(
                    "A select field needs at least two options".into(),
                ));
            }
            Ok((label, Some(options)))
        }
        other => Err(ApiError::Unprocessable(format!(
            "Unknown field_type: {other}"
        ))),
    }
}

#[utoipa::path(
    post,
    path = "/v1/custom-fields",
    tag = "custom_fields",
    security(("bearer" = [])),
    request_body = DefinitionBody,
    responses(
        (status = 201, description = "Created", body = CustomFieldDefinition),
        (status = 403, description = "Missing org.settings.manage", body = ProblemDetails),
        (status = 422, description = "Invalid applies_to, label, field_type or options", body = ProblemDetails)
    )
)]
async fn create_definition(
    access: Access,
    Json(body): Json<DefinitionBody>,
) -> Result<(axum::http::StatusCode, Json<CustomFieldDefinition>), ApiError> {
    require_manage(&access)?;
    let (label, options) = validate_definition(&body)?;
    let mut tx = access.db().begin().await?;
    let id = new_id();
    let position = match body.position {
        Some(position) => position,
        None => {
            sqlx::query_scalar::<_, i64>(
                "SELECT count(*) FROM custom_field_definitions WHERE applies_to = $1",
            )
            .bind(&body.applies_to)
            .fetch_one(&mut *tx)
            .await? as i32
        }
    };
    sqlx::query(
        "INSERT INTO custom_field_definitions \
         (id, applies_to, label, field_type, options, position) \
         VALUES ($1, $2, $3, $4, $5, $6)",
    )
    .bind(id)
    .bind(&body.applies_to)
    .bind(&label)
    .bind(&body.field_type)
    .bind(&options)
    .bind(position)
    .execute(&mut *tx)
    .await?;
    let definition = fetch_definition(&mut tx, id).await?;
    tx.commit().await?;
    Ok((axum::http::StatusCode::CREATED, Json(definition)))
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct DefinitionUpdateBody {
    pub label: String,
    pub options: Option<Vec<String>>,
    pub position: Option<i32>,
}

#[utoipa::path(
    patch,
    path = "/v1/custom-fields/{id}",
    tag = "custom_fields",
    security(("bearer" = [])),
    request_body = DefinitionUpdateBody,
    params(("id" = Uuid, Path, description = "Definition id")),
    responses(
        (status = 200, description = "Updated", body = CustomFieldDefinition),
        (status = 403, description = "Missing org.settings.manage", body = ProblemDetails),
        (status = 404, description = "No such definition", body = ProblemDetails),
        (status = 422, description = "Invalid label or options", body = ProblemDetails)
    )
)]
async fn update_definition(
    access: Access,
    Path(id): Path<Uuid>,
    Json(body): Json<DefinitionUpdateBody>,
) -> Result<Json<CustomFieldDefinition>, ApiError> {
    require_manage(&access)?;
    let label = normalise_label(&body.label)?;
    let mut tx = access.db().begin().await?;
    let existing = fetch_definition(&mut tx, id).await?;
    let options = if existing.field_type == "select" {
        let options: Vec<String> = body
            .options
            .as_deref()
            .unwrap_or_default()
            .iter()
            .map(|o| o.trim().to_owned())
            .filter(|o| !o.is_empty())
            .collect();
        if options.len() < 2 {
            return Err(ApiError::Unprocessable(
                "A select field needs at least two options".into(),
            ));
        }
        Some(options)
    } else {
        None
    };
    let position = body.position.unwrap_or(existing.position);
    sqlx::query(
        "UPDATE custom_field_definitions SET label = $2, options = $3, position = $4, \
         updated_at = now() WHERE id = $1",
    )
    .bind(id)
    .bind(&label)
    .bind(&options)
    .bind(position)
    .execute(&mut *tx)
    .await?;
    let definition = fetch_definition(&mut tx, id).await?;
    tx.commit().await?;
    Ok(Json(definition))
}

#[utoipa::path(
    delete,
    path = "/v1/custom-fields/{id}",
    tag = "custom_fields",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Definition id")),
    responses(
        (status = 204, description = "Deleted, along with every subject's value for it"),
        (status = 403, description = "Missing org.settings.manage", body = ProblemDetails),
        (status = 404, description = "No such definition", body = ProblemDetails)
    )
)]
async fn delete_definition(
    access: Access,
    Path(id): Path<Uuid>,
) -> Result<axum::http::StatusCode, ApiError> {
    require_manage(&access)?;
    let result = sqlx::query("DELETE FROM custom_field_definitions WHERE id = $1")
        .bind(id)
        .execute(access.db())
        .await?;
    if result.rows_affected() == 0 {
        return Err(ApiError::NotFound("No such custom field".into()));
    }
    Ok(axum::http::StatusCode::NO_CONTENT)
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct CustomFieldWithValue {
    pub definition_id: Uuid,
    pub label: String,
    /// `text`, `number`, `date` or `select`.
    pub field_type: String,
    pub options: Option<Vec<String>>,
    /// `null` if this subject has no value set for it yet.
    pub value: Option<String>,
}

/// `SELECT` for [`CustomFieldWithValue`], joining in `subject_user_id`'s
/// own value for each definition of the given `applies_to`.
macro_rules! value_select {
    () => {
        "SELECT d.id AS definition_id, d.label, d.field_type, d.options, v.value \
         FROM custom_field_definitions d \
         LEFT JOIN custom_field_values v \
             ON v.definition_id = d.id AND v.subject_user_id = $2 \
         WHERE d.applies_to = $1 ORDER BY d.position, d.created_at"
    };
}

fn validate_value(definition: &CustomFieldDefinition, value: &str) -> Result<String, ApiError> {
    let value = value.trim();
    if value.is_empty() || value.chars().count() > 500 {
        return Err(ApiError::Unprocessable(format!(
            "{}: value must be 1–500 characters",
            definition.label
        )));
    }
    match definition.field_type.as_str() {
        "number" => {
            if value.parse::<f64>().is_err() {
                return Err(ApiError::Unprocessable(format!(
                    "{}: must be a number",
                    definition.label
                )));
            }
        }
        "date" => {
            if !crate::students::is_calendar_date(value) {
                return Err(ApiError::Unprocessable(format!(
                    "{}: uses YYYY-MM-DD",
                    definition.label
                )));
            }
        }
        "select" => {
            let options = definition.options.as_deref().unwrap_or_default();
            if !options.iter().any(|o| o == value) {
                return Err(ApiError::Unprocessable(format!(
                    "{}: must be one of its own options",
                    definition.label
                )));
            }
        }
        _ => {}
    }
    Ok(value.to_owned())
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct ValueInput {
    pub definition_id: Uuid,
    pub value: String,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct PutValuesBody {
    /// Replaces every value for this subject: a definition left out of
    /// this list has its own value cleared, the same whole-set-replace
    /// semantics `exams.rs`'s own seating chart already established.
    pub values: Vec<ValueInput>,
}

/// Replaces `subject_user_id`'s own values against every definition of
/// `applies_to`, validating each against its own field type.
async fn replace_values(
    tx: &mut PgConnection,
    applies_to: &str,
    subject_user_id: Uuid,
    body: PutValuesBody,
) -> Result<Vec<CustomFieldWithValue>, ApiError> {
    let definitions: Vec<CustomFieldDefinition> = sqlx::query_as(definition_select!(
        "WHERE applies_to = $1 ORDER BY position, created_at"
    ))
    .bind(applies_to)
    .fetch_all(&mut *tx)
    .await?;
    let mut validated: Vec<(Uuid, String)> = Vec::with_capacity(body.values.len());
    for input in &body.values {
        let definition = definitions
            .iter()
            .find(|d| d.id == input.definition_id)
            .ok_or_else(|| ApiError::Unprocessable("No such custom field".into()))?;
        validated.push((definition.id, validate_value(definition, &input.value)?));
    }
    sqlx::query(
        "DELETE FROM custom_field_values WHERE subject_user_id = $1 AND definition_id = ANY($2)",
    )
    .bind(subject_user_id)
    .bind(definitions.iter().map(|d| d.id).collect::<Vec<_>>())
    .execute(&mut *tx)
    .await?;
    for (definition_id, value) in validated {
        sqlx::query(
            "INSERT INTO custom_field_values (definition_id, subject_user_id, value) \
             VALUES ($1, $2, $3)",
        )
        .bind(definition_id)
        .bind(subject_user_id)
        .bind(&value)
        .execute(&mut *tx)
        .await?;
    }
    Ok(sqlx::query_as(value_select!())
        .bind(applies_to)
        .bind(subject_user_id)
        .fetch_all(&mut *tx)
        .await?)
}

#[utoipa::path(
    get,
    path = "/v1/staff/{id}/custom-fields",
    tag = "custom_fields",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Staff user id")),
    responses(
        (status = 200, description = "Every staff custom field, with this member's own value", body = [CustomFieldWithValue]),
        (status = 403, description = "Missing user.view for this member", body = ProblemDetails),
        (status = 404, description = "No such staff member", body = ProblemDetails)
    )
)]
async fn staff_values(
    access: Access,
    Path(user_id): Path<Uuid>,
) -> Result<Json<Vec<CustomFieldWithValue>>, ApiError> {
    let mut conn = access.db().acquire().await?;
    let member = fetch_member(&mut conn, user_id).await?;
    access.require(keys::USER_VIEW, &member_resource(&member))?;
    Ok(Json(
        sqlx::query_as(value_select!())
            .bind("staff")
            .bind(user_id)
            .fetch_all(&mut *conn)
            .await?,
    ))
}

#[utoipa::path(
    put,
    path = "/v1/staff/{id}/custom-fields",
    tag = "custom_fields",
    security(("bearer" = [])),
    request_body = PutValuesBody,
    params(("id" = Uuid, Path, description = "Staff user id")),
    responses(
        (status = 200, description = "Replaced", body = [CustomFieldWithValue]),
        (status = 403, description = "Missing user.manage for this member", body = ProblemDetails),
        (status = 404, description = "No such staff member", body = ProblemDetails),
        (status = 422, description = "An unknown field or a value invalid for its own type", body = ProblemDetails)
    )
)]
async fn put_staff_values(
    access: Access,
    Path(user_id): Path<Uuid>,
    Json(body): Json<PutValuesBody>,
) -> Result<Json<Vec<CustomFieldWithValue>>, ApiError> {
    let mut tx = access.db().begin().await?;
    let member = fetch_member(&mut tx, user_id).await?;
    access.require(keys::USER_MANAGE, &member_resource(&member))?;
    let values = replace_values(&mut tx, "staff", user_id, body).await?;
    tx.commit().await?;
    Ok(Json(values))
}

#[utoipa::path(
    get,
    path = "/v1/students/{id}/custom-fields",
    tag = "custom_fields",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Student user id")),
    responses(
        (status = 200, description = "Every student custom field, with this student's own value", body = [CustomFieldWithValue]),
        (status = 403, description = "Not permitted to view this student", body = ProblemDetails),
        (status = 404, description = "No such student", body = ProblemDetails)
    )
)]
async fn student_values(
    access: Access,
    Path(user_id): Path<Uuid>,
) -> Result<Json<Vec<CustomFieldWithValue>>, ApiError> {
    let mut conn = access.db().acquire().await?;
    let student = fetch_student(&mut conn, user_id).await?;
    if !can_view(&access, &student_resource(&student)) {
        return Err(forbidden());
    }
    Ok(Json(
        sqlx::query_as(value_select!())
            .bind("student")
            .bind(user_id)
            .fetch_all(&mut *conn)
            .await?,
    ))
}

#[utoipa::path(
    put,
    path = "/v1/students/{id}/custom-fields",
    tag = "custom_fields",
    security(("bearer" = [])),
    request_body = PutValuesBody,
    params(("id" = Uuid, Path, description = "Student user id")),
    responses(
        (status = 200, description = "Replaced", body = [CustomFieldWithValue]),
        (status = 403, description = "Missing student.admit for this student", body = ProblemDetails),
        (status = 404, description = "No such student", body = ProblemDetails),
        (status = 422, description = "An unknown field or a value invalid for its own type", body = ProblemDetails)
    )
)]
async fn put_student_values(
    access: Access,
    Path(user_id): Path<Uuid>,
    Json(body): Json<PutValuesBody>,
) -> Result<Json<Vec<CustomFieldWithValue>>, ApiError> {
    let mut tx = access.db().begin().await?;
    let student = fetch_student(&mut tx, user_id).await?;
    access.require(keys::STUDENT_ADMIT, &student_resource(&student))?;
    let values = replace_values(&mut tx, "student", user_id, body).await?;
    tx.commit().await?;
    Ok(Json(values))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels_are_checked() {
        assert!(normalise_label("Blood group").is_ok());
        assert!(normalise_label("  ").is_err());
        assert!(normalise_label(&"x".repeat(101)).is_err());
    }

    #[test]
    fn definitions_are_validated() {
        let text = DefinitionBody {
            applies_to: "staff".into(),
            label: "Notes".into(),
            field_type: "text".into(),
            options: None,
            position: None,
        };
        assert!(validate_definition(&text).is_ok());

        let bad_applies_to = DefinitionBody {
            applies_to: "teacher".into(),
            ..text_body()
        };
        assert!(validate_definition(&bad_applies_to).is_err());

        let select_missing_options = DefinitionBody {
            field_type: "select".into(),
            ..text_body()
        };
        assert!(validate_definition(&select_missing_options).is_err());

        let select = DefinitionBody {
            field_type: "select".into(),
            options: Some(vec!["A+".into(), "O-".into()]),
            ..text_body()
        };
        let (_, options) = validate_definition(&select).expect("valid");
        assert_eq!(options, Some(vec!["A+".to_owned(), "O-".to_owned()]));

        let unknown_kind = DefinitionBody {
            field_type: "checkbox".into(),
            ..text_body()
        };
        assert!(validate_definition(&unknown_kind).is_err());
    }

    fn text_body() -> DefinitionBody {
        DefinitionBody {
            applies_to: "staff".into(),
            label: "Field".into(),
            field_type: "text".into(),
            options: None,
            position: None,
        }
    }
}
