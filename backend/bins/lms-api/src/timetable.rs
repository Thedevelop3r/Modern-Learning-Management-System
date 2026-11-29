//! Manual weekly timetable per section (PLAN.md §6), with clash detection
//! against a room double-booking or a shared teacher's overlapping periods.

use axum::Json;
use axum::extract::Path;
use axum::http::StatusCode;
use mlms_core::new_id;
use mlms_http_common::{ApiError, ProblemDetails};
use mlms_rbac::keys;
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
        .routes(routes!(list_periods, create_period))
        .routes(routes!(update_period, delete_period))
        .routes(routes!(my_timetable))
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct TimetablePeriod {
    pub id: Uuid,
    pub section_id: Uuid,
    /// 0 (Sunday) – 6 (Saturday).
    pub day_of_week: i16,
    #[schema(example = "08:30")]
    pub starts_at: String,
    #[schema(example = "09:15")]
    pub ends_at: String,
    pub location: Option<String>,
}

/// `SELECT` for [`TimetablePeriod`] followed by the given clause.
macro_rules! period_select {
    ($rest:literal) => {
        concat!(
            "SELECT id, section_id, day_of_week, \
             to_char(starts_at, 'HH24:MI') AS starts_at, \
             to_char(ends_at, 'HH24:MI') AS ends_at, location \
             FROM timetable_periods ",
            $rest
        )
    };
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct TimetablePeriodWithSection {
    #[serde(flatten)]
    #[sqlx(flatten)]
    pub period: TimetablePeriod,
    #[schema(example = "A")]
    pub section_code: String,
    #[schema(example = "CS101")]
    pub course_code: String,
    pub course_title: String,
}

/// `SELECT` for [`TimetablePeriodWithSection`] followed by the given clause.
macro_rules! period_with_section_select {
    ($rest:literal) => {
        concat!(
            "SELECT tp.id, tp.section_id, tp.day_of_week, \
             to_char(tp.starts_at, 'HH24:MI') AS starts_at, \
             to_char(tp.ends_at, 'HH24:MI') AS ends_at, tp.location, \
             s.code AS section_code, c.code AS course_code, c.title AS course_title \
             FROM timetable_periods tp \
             JOIN sections s ON s.id = tp.section_id \
             JOIN course_offerings o ON o.id = s.offering_id \
             JOIN courses c ON c.id = o.course_id ",
            $rest
        )
    };
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct PeriodBody {
    /// 0 (Sunday) – 6 (Saturday).
    pub day_of_week: i16,
    /// 24-hour `HH:MM`.
    #[schema(example = "08:30")]
    pub starts_at: String,
    #[schema(example = "09:15")]
    pub ends_at: String,
    /// Room or other meeting place.
    pub location: Option<String>,
}

/// `HH:MM`, hours 00–23 and minutes 00–59.
fn normalise_time(value: &str) -> Result<String, ApiError> {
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

fn normalise_location(value: Option<&str>) -> Result<Option<String>, ApiError> {
    let Some(location) = value.map(str::trim).filter(|l| !l.is_empty()) else {
        return Ok(None);
    };
    if location.chars().count() > 100 {
        return Err(ApiError::Unprocessable(
            "Locations must be at most 100 characters".into(),
        ));
    }
    Ok(Some(location.to_owned()))
}

struct ValidPeriod {
    day_of_week: i16,
    starts_at: String,
    ends_at: String,
    location: Option<String>,
}

/// A period that would clash with the one being saved: same room, or a
/// teacher shared with `section_id`, overlapping on the same day.
#[derive(sqlx::FromRow)]
struct Clash {
    course_code: String,
    section_code: String,
}

fn clash_error(clashes: &[Clash]) -> ApiError {
    let names: Vec<String> = clashes
        .iter()
        .map(|c| format!("{} {}", c.course_code, c.section_code))
        .collect();
    ApiError::Conflict(format!(
        "Clashes with {} at the same time",
        names.join(", ")
    ))
}

/// Checks a period's day/time against every other section's periods for a
/// room double-booking (same, non-null location) or a shared teacher
/// (any `role_assignments` row at `scope_type = 'section'` common to both
/// sections). `exclude_period_id` skips the row being updated.
async fn find_clashes(
    conn: &mut PgConnection,
    section_id: Uuid,
    period: &ValidPeriod,
    exclude_period_id: Option<Uuid>,
) -> Result<Vec<Clash>, ApiError> {
    let mut clashes: Vec<Clash> = sqlx::query_as(
        "SELECT c.code AS course_code, s.code AS section_code \
         FROM timetable_periods tp \
         JOIN sections s ON s.id = tp.section_id \
         JOIN course_offerings o ON o.id = s.offering_id \
         JOIN courses c ON c.id = o.course_id \
         WHERE tp.day_of_week = $1 AND tp.starts_at < $3::time AND tp.ends_at > $2::time \
           AND tp.section_id != $4 AND tp.location IS NOT NULL AND $5::text IS NOT NULL \
           AND lower(tp.location) = lower($5) AND ($6::uuid IS NULL OR tp.id != $6)",
    )
    .bind(period.day_of_week)
    .bind(&period.starts_at)
    .bind(&period.ends_at)
    .bind(section_id)
    .bind(&period.location)
    .bind(exclude_period_id)
    .fetch_all(&mut *conn)
    .await?;

    let teacher_clashes: Vec<Clash> = sqlx::query_as(
        "SELECT DISTINCT c.code AS course_code, s.code AS section_code \
         FROM timetable_periods tp \
         JOIN sections s ON s.id = tp.section_id \
         JOIN course_offerings o ON o.id = s.offering_id \
         JOIN courses c ON c.id = o.course_id \
         JOIN role_assignments ra_other ON ra_other.scope_type = 'section' AND ra_other.scope_id = tp.section_id \
         WHERE tp.day_of_week = $1 AND tp.starts_at < $3::time AND tp.ends_at > $2::time \
           AND tp.section_id != $4 AND ($5::uuid IS NULL OR tp.id != $5) \
           AND ra_other.user_id IN ( \
               SELECT user_id FROM role_assignments \
               WHERE scope_type = 'section' AND scope_id = $4 \
           )",
    )
    .bind(period.day_of_week)
    .bind(&period.starts_at)
    .bind(&period.ends_at)
    .bind(section_id)
    .bind(exclude_period_id)
    .fetch_all(&mut *conn)
    .await?;

    clashes.extend(teacher_clashes);
    Ok(clashes)
}

fn validate(body: &PeriodBody) -> Result<ValidPeriod, ApiError> {
    if !(0..=6).contains(&body.day_of_week) {
        return Err(ApiError::Unprocessable(
            "day_of_week must be 0 (Sunday) to 6 (Saturday)".into(),
        ));
    }
    let starts_at = normalise_time(&body.starts_at)?;
    let ends_at = normalise_time(&body.ends_at)?;
    if ends_at <= starts_at {
        return Err(ApiError::Unprocessable(
            "ends_at must be after starts_at".into(),
        ));
    }
    Ok(ValidPeriod {
        day_of_week: body.day_of_week,
        starts_at,
        ends_at,
        location: normalise_location(body.location.as_deref())?,
    })
}

/// A section's weekly periods, by day then start time.
#[utoipa::path(
    get,
    path = "/v1/sections/{id}/timetable",
    tag = "timetable",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Section id")),
    responses(
        (status = 200, description = "Periods", body = [TimetablePeriod]),
        (status = 403, description = "Missing org.structure.view for the section", body = ProblemDetails),
        (status = 404, description = "No such section", body = ProblemDetails)
    )
)]
async fn list_periods(
    access: Access,
    Path(section_id): Path<Uuid>,
) -> Result<Json<Vec<TimetablePeriod>>, ApiError> {
    let mut conn = access.db().acquire().await?;
    let resource = section_resource(&mut conn, section_id).await?;
    access.require(keys::ORG_STRUCTURE_VIEW, &resource)?;
    let periods = sqlx::query_as(period_select!(
        "WHERE section_id = $1 ORDER BY day_of_week, starts_at"
    ))
    .bind(section_id)
    .fetch_all(&mut *conn)
    .await?;
    Ok(Json(periods))
}

#[utoipa::path(
    post,
    path = "/v1/sections/{id}/timetable",
    tag = "timetable",
    security(("bearer" = [])),
    request_body = PeriodBody,
    params(("id" = Uuid, Path, description = "Section id")),
    responses(
        (status = 201, description = "Created", body = TimetablePeriod),
        (status = 403, description = "Missing academics.manage for the section", body = ProblemDetails),
        (status = 404, description = "No such section", body = ProblemDetails),
        (status = 409, description = "Clashes with a room or a shared teacher's existing period", body = ProblemDetails),
        (status = 422, description = "Invalid day, times or location", body = ProblemDetails)
    )
)]
async fn create_period(
    access: Access,
    Path(section_id): Path<Uuid>,
    Json(body): Json<PeriodBody>,
) -> Result<(StatusCode, Json<TimetablePeriod>), ApiError> {
    let valid = validate(&body)?;
    let mut tx = access.db().begin().await?;
    let resource = section_resource(&mut tx, section_id).await?;
    access.require(keys::ACADEMICS_MANAGE, &resource)?;
    let clashes = find_clashes(&mut tx, section_id, &valid, None).await?;
    if !clashes.is_empty() {
        return Err(clash_error(&clashes));
    }
    let id = new_id();
    sqlx::query(
        "INSERT INTO timetable_periods (id, section_id, day_of_week, starts_at, ends_at, location) \
         VALUES ($1, $2, $3, $4::time, $5::time, $6)",
    )
    .bind(id)
    .bind(section_id)
    .bind(valid.day_of_week)
    .bind(&valid.starts_at)
    .bind(&valid.ends_at)
    .bind(&valid.location)
    .execute(&mut *tx)
    .await?;
    audit::record(
        &mut tx,
        access.user_id(),
        "timetable.created",
        "timetable_period",
        &id.to_string(),
        json!({
            "section_id": section_id,
            "day_of_week": valid.day_of_week,
            "starts_at": valid.starts_at,
            "ends_at": valid.ends_at,
        }),
    )
    .await?;
    let period = sqlx::query_as(period_select!("WHERE id = $1"))
        .bind(id)
        .fetch_one(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(period)))
}

#[utoipa::path(
    patch,
    path = "/v1/timetable/{id}",
    tag = "timetable",
    security(("bearer" = [])),
    request_body = PeriodBody,
    params(("id" = Uuid, Path, description = "Period id")),
    responses(
        (status = 200, description = "Updated", body = TimetablePeriod),
        (status = 403, description = "Missing academics.manage for the section", body = ProblemDetails),
        (status = 404, description = "No such period", body = ProblemDetails),
        (status = 409, description = "Clashes with a room or a shared teacher's existing period", body = ProblemDetails),
        (status = 422, description = "Invalid day, times or location", body = ProblemDetails)
    )
)]
async fn update_period(
    access: Access,
    Path(id): Path<Uuid>,
    Json(body): Json<PeriodBody>,
) -> Result<Json<TimetablePeriod>, ApiError> {
    let valid = validate(&body)?;
    let mut tx = access.db().begin().await?;
    let section_id: Option<Uuid> =
        sqlx::query_scalar("SELECT section_id FROM timetable_periods WHERE id = $1")
            .bind(id)
            .fetch_optional(&mut *tx)
            .await?;
    let section_id = section_id.ok_or_else(|| ApiError::NotFound("No such period".into()))?;
    let resource = section_resource(&mut tx, section_id).await?;
    access.require(keys::ACADEMICS_MANAGE, &resource)?;
    let clashes = find_clashes(&mut tx, section_id, &valid, Some(id)).await?;
    if !clashes.is_empty() {
        return Err(clash_error(&clashes));
    }
    sqlx::query(
        "UPDATE timetable_periods SET day_of_week = $2, starts_at = $3::time, ends_at = $4::time, \
         location = $5, updated_at = now() WHERE id = $1",
    )
    .bind(id)
    .bind(valid.day_of_week)
    .bind(&valid.starts_at)
    .bind(&valid.ends_at)
    .bind(&valid.location)
    .execute(&mut *tx)
    .await?;
    audit::record(
        &mut tx,
        access.user_id(),
        "timetable.updated",
        "timetable_period",
        &id.to_string(),
        json!({
            "day_of_week": valid.day_of_week,
            "starts_at": valid.starts_at,
            "ends_at": valid.ends_at,
        }),
    )
    .await?;
    let period = sqlx::query_as(period_select!("WHERE id = $1"))
        .bind(id)
        .fetch_one(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(Json(period))
}

#[utoipa::path(
    delete,
    path = "/v1/timetable/{id}",
    tag = "timetable",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Period id")),
    responses(
        (status = 204, description = "Deleted"),
        (status = 403, description = "Missing academics.manage for the section", body = ProblemDetails),
        (status = 404, description = "No such period", body = ProblemDetails)
    )
)]
async fn delete_period(access: Access, Path(id): Path<Uuid>) -> Result<StatusCode, ApiError> {
    let mut tx = access.db().begin().await?;
    let section_id: Option<Uuid> =
        sqlx::query_scalar("SELECT section_id FROM timetable_periods WHERE id = $1")
            .bind(id)
            .fetch_optional(&mut *tx)
            .await?;
    let section_id = section_id.ok_or_else(|| ApiError::NotFound("No such period".into()))?;
    let resource = section_resource(&mut tx, section_id).await?;
    access.require(keys::ACADEMICS_MANAGE, &resource)?;
    sqlx::query("DELETE FROM timetable_periods WHERE id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    audit::record(
        &mut tx,
        access.user_id(),
        "timetable.deleted",
        "timetable_period",
        &id.to_string(),
        json!({}),
    )
    .await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

/// The signed-in student's own weekly timetable, from their active
/// enrolments (empty for other accounts).
#[utoipa::path(
    get,
    path = "/v1/me/timetable",
    tag = "timetable",
    security(("bearer" = [])),
    responses(
        (status = 200, description = "Periods", body = [TimetablePeriodWithSection])
    )
)]
async fn my_timetable(access: Access) -> Result<Json<Vec<TimetablePeriodWithSection>>, ApiError> {
    let periods = sqlx::query_as(period_with_section_select!(
        "JOIN enrollments e ON e.section_id = s.id \
         WHERE e.student_user_id = $1 AND e.status = 'active' \
         ORDER BY tp.day_of_week, tp.starts_at"
    ))
    .bind(access.user_id())
    .fetch_all(access.db())
    .await?;
    Ok(Json(periods))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_are_validated() {
        assert_eq!(normalise_time("08:30").expect("valid"), "08:30");
        assert_eq!(normalise_time(" 23:59 ").expect("valid"), "23:59");
        for invalid in ["24:00", "12:60", "8:30", "08-30", "abcde", ""] {
            assert!(normalise_time(invalid).is_err(), "{invalid}");
        }
    }

    #[test]
    fn periods_are_validated() {
        let ok = PeriodBody {
            day_of_week: 1,
            starts_at: "08:30".into(),
            ends_at: "09:15".into(),
            location: Some(" Room 4 ".into()),
        };
        let valid = validate(&ok).expect("valid");
        assert_eq!(valid.location, Some("Room 4".to_owned()));

        let backwards = PeriodBody {
            ends_at: "08:00".into(),
            ..ok
        };
        assert!(validate(&backwards).is_err());

        let bad_day = PeriodBody {
            day_of_week: 7,
            starts_at: "08:30".into(),
            ends_at: "09:15".into(),
            location: None,
        };
        assert!(validate(&bad_day).is_err());
    }
}
