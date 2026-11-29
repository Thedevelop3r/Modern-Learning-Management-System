//! Academic calendar: years and their terms (PLAN.md §6). Terms stay inside
//! their year and don't overlap each other; course offerings attach to terms.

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
use crate::students::is_calendar_date;

pub fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(list_years, create_year))
        .routes(routes!(update_year, delete_year))
        .routes(routes!(create_term))
        .routes(routes!(update_term, delete_term))
        .routes(routes!(list_holidays, create_holiday))
        .routes(routes!(update_holiday, delete_holiday))
}

#[derive(Debug, Serialize, ToSchema)]
pub struct AcademicYear {
    pub id: Uuid,
    #[schema(example = "2026–27")]
    pub name: String,
    #[schema(example = "2026-08-01")]
    pub starts_on: String,
    #[schema(example = "2027-06-30")]
    pub ends_on: String,
    pub is_current: bool,
    /// Ordered by start date.
    pub terms: Vec<Term>,
}

#[derive(Debug, Clone, Serialize, ToSchema, sqlx::FromRow)]
pub struct Term {
    pub id: Uuid,
    pub academic_year_id: Uuid,
    #[schema(example = "Fall")]
    pub name: String,
    pub starts_on: String,
    pub ends_on: String,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct YearBody {
    #[schema(example = "2026–27")]
    pub name: String,
    /// `YYYY-MM-DD`.
    pub starts_on: String,
    /// `YYYY-MM-DD`, after `starts_on`.
    pub ends_on: String,
    /// Makes this the current year (any other stops being current). Omit to
    /// leave unchanged; new years are not current by default.
    pub is_current: Option<bool>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct TermBody {
    #[schema(example = "Fall")]
    pub name: String,
    /// `YYYY-MM-DD`, inside the year.
    pub starts_on: String,
    /// `YYYY-MM-DD`, after `starts_on` and inside the year.
    pub ends_on: String,
}

#[derive(Debug, Clone, Serialize, ToSchema, sqlx::FromRow)]
pub struct Holiday {
    pub id: Uuid,
    #[schema(example = "Independence Day")]
    pub name: String,
    pub starts_on: String,
    pub ends_on: String,
    /// Repeats on the same month/day every year (e.g. a national day)
    /// rather than being tied to this one occurrence.
    pub recurring_yearly: bool,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct HolidayBody {
    #[schema(example = "Independence Day")]
    pub name: String,
    /// `YYYY-MM-DD`.
    pub starts_on: String,
    /// `YYYY-MM-DD`, on or after `starts_on` (a single-day holiday repeats it).
    pub ends_on: String,
    /// Omit for `false`.
    pub recurring_yearly: Option<bool>,
}

#[derive(sqlx::FromRow)]
struct YearRow {
    id: Uuid,
    name: String,
    starts_on: String,
    ends_on: String,
    is_current: bool,
}

/// `SELECT` for [`YearRow`] followed by the given clause.
macro_rules! year_select {
    ($rest:literal) => {
        concat!(
            "SELECT id, name, to_char(starts_on, 'YYYY-MM-DD') AS starts_on, \
             to_char(ends_on, 'YYYY-MM-DD') AS ends_on, is_current FROM academic_years ",
            $rest
        )
    };
}

/// `SELECT` for [`Term`] followed by the given clause.
macro_rules! term_select {
    ($rest:literal) => {
        concat!(
            "SELECT id, academic_year_id, name, to_char(starts_on, 'YYYY-MM-DD') AS starts_on, \
             to_char(ends_on, 'YYYY-MM-DD') AS ends_on FROM terms ",
            $rest
        )
    };
}

/// `SELECT` for [`Holiday`] followed by the given clause.
macro_rules! holiday_select {
    ($rest:literal) => {
        concat!(
            "SELECT id, name, to_char(starts_on, 'YYYY-MM-DD') AS starts_on, \
             to_char(ends_on, 'YYYY-MM-DD') AS ends_on, recurring_yearly FROM holidays ",
            $rest
        )
    };
}

fn normalise_name(name: &str) -> Result<String, ApiError> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 50 {
        return Err(ApiError::Unprocessable(
            "Names must be 1–50 characters".into(),
        ));
    }
    Ok(name.to_owned())
}

/// Checks both dates and their order; `YYYY-MM-DD` strings compare as dates.
fn date_range(starts_on: &str, ends_on: &str) -> Result<(String, String), ApiError> {
    let (starts_on, ends_on) = (starts_on.trim(), ends_on.trim());
    if !is_calendar_date(starts_on) || !is_calendar_date(ends_on) {
        return Err(ApiError::Unprocessable("Dates use YYYY-MM-DD".into()));
    }
    if ends_on <= starts_on {
        return Err(ApiError::Unprocessable(
            "The end date must be after the start date".into(),
        ));
    }
    Ok((starts_on.to_owned(), ends_on.to_owned()))
}

/// Like [`date_range`], but a holiday may be a single day: `ends_on` may
/// equal `starts_on`.
fn holiday_date_range(starts_on: &str, ends_on: &str) -> Result<(String, String), ApiError> {
    let (starts_on, ends_on) = (starts_on.trim(), ends_on.trim());
    if !is_calendar_date(starts_on) || !is_calendar_date(ends_on) {
        return Err(ApiError::Unprocessable("Dates use YYYY-MM-DD".into()));
    }
    if ends_on < starts_on {
        return Err(ApiError::Unprocessable(
            "The end date must be on or after the start date".into(),
        ));
    }
    Ok((starts_on.to_owned(), ends_on.to_owned()))
}

async fn fetch_year(conn: &mut PgConnection, id: Uuid, lock: bool) -> Result<YearRow, ApiError> {
    let sql = if lock {
        year_select!("WHERE id = $1 FOR UPDATE")
    } else {
        year_select!("WHERE id = $1")
    };
    sqlx::query_as(sql)
        .bind(id)
        .fetch_optional(&mut *conn)
        .await?
        .ok_or_else(|| ApiError::NotFound("No such academic year".into()))
}

async fn with_terms(
    conn: &mut PgConnection,
    years: Vec<YearRow>,
) -> Result<Vec<AcademicYear>, ApiError> {
    let ids: Vec<Uuid> = years.iter().map(|year| year.id).collect();
    let terms: Vec<Term> = sqlx::query_as(term_select!(
        "WHERE academic_year_id = ANY($1) ORDER BY starts_on, name"
    ))
    .bind(&ids)
    .fetch_all(&mut *conn)
    .await?;
    Ok(years
        .into_iter()
        .map(|year| AcademicYear {
            terms: terms
                .iter()
                .filter(|term| term.academic_year_id == year.id)
                .cloned()
                .collect(),
            id: year.id,
            name: year.name,
            starts_on: year.starts_on,
            ends_on: year.ends_on,
            is_current: year.is_current,
        })
        .collect())
}

async fn year_with_terms(conn: &mut PgConnection, id: Uuid) -> Result<AcademicYear, ApiError> {
    let year = fetch_year(conn, id, false).await?;
    let mut years = with_terms(conn, vec![year]).await?;
    Ok(years.remove(0))
}

fn name_conflict(err: sqlx::Error, message: &str) -> ApiError {
    match &err {
        sqlx::Error::Database(db) if db.is_unique_violation() => {
            ApiError::Conflict(message.to_owned())
        }
        _ => err.into(),
    }
}

/// Academic years, newest first, with their terms.
#[utoipa::path(
    get,
    path = "/v1/academic-years",
    tag = "academics",
    security(("bearer" = [])),
    responses(
        (status = 200, description = "Academic years", body = [AcademicYear]),
        (status = 403, description = "Missing org.structure.view", body = ProblemDetails)
    )
)]
async fn list_years(access: Access) -> Result<Json<Vec<AcademicYear>>, ApiError> {
    access.require_anywhere(keys::ORG_STRUCTURE_VIEW)?;
    let mut conn = access.db().acquire().await?;
    let years: Vec<YearRow> = sqlx::query_as(year_select!("ORDER BY starts_on DESC"))
        .fetch_all(&mut *conn)
        .await?;
    Ok(Json(with_terms(&mut conn, years).await?))
}

#[utoipa::path(
    post,
    path = "/v1/academic-years",
    tag = "academics",
    security(("bearer" = [])),
    request_body = YearBody,
    responses(
        (status = 201, description = "Created", body = AcademicYear),
        (status = 403, description = "Missing academics.manage for the organisation", body = ProblemDetails),
        (status = 409, description = "Name already used", body = ProblemDetails),
        (status = 422, description = "Invalid name or dates", body = ProblemDetails)
    )
)]
async fn create_year(
    access: Access,
    Json(body): Json<YearBody>,
) -> Result<(StatusCode, Json<AcademicYear>), ApiError> {
    access.require(keys::ACADEMICS_MANAGE, &Resource::ORGANIZATION)?;
    let name = normalise_name(&body.name)?;
    let (starts_on, ends_on) = date_range(&body.starts_on, &body.ends_on)?;
    let is_current = body.is_current.unwrap_or(false);
    let id = new_id();

    let mut tx = access.db().begin().await?;
    if is_current {
        sqlx::query(
            "UPDATE academic_years SET is_current = false, updated_at = now() WHERE is_current",
        )
        .execute(&mut *tx)
        .await?;
    }
    sqlx::query(
        "INSERT INTO academic_years (id, name, starts_on, ends_on, is_current) \
         VALUES ($1, $2, $3::date, $4::date, $5)",
    )
    .bind(id)
    .bind(&name)
    .bind(&starts_on)
    .bind(&ends_on)
    .bind(is_current)
    .execute(&mut *tx)
    .await
    .map_err(|err| name_conflict(err, "An academic year with this name already exists"))?;
    audit::record(
        &mut tx,
        access.user_id(),
        "academic_year.created",
        "academic_year",
        &id.to_string(),
        json!({ "name": name, "starts_on": starts_on, "ends_on": ends_on, "is_current": is_current }),
    )
    .await?;
    let year = year_with_terms(&mut tx, id).await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(year)))
}

#[utoipa::path(
    patch,
    path = "/v1/academic-years/{id}",
    tag = "academics",
    security(("bearer" = [])),
    request_body = YearBody,
    params(("id" = Uuid, Path, description = "Academic year id")),
    responses(
        (status = 200, description = "Updated", body = AcademicYear),
        (status = 403, description = "Missing academics.manage for the organisation", body = ProblemDetails),
        (status = 404, description = "No such academic year", body = ProblemDetails),
        (status = 409, description = "Name already used", body = ProblemDetails),
        (status = 422, description = "Invalid name or dates, or a term would fall outside the year", body = ProblemDetails)
    )
)]
async fn update_year(
    access: Access,
    Path(id): Path<Uuid>,
    Json(body): Json<YearBody>,
) -> Result<Json<AcademicYear>, ApiError> {
    access.require(keys::ACADEMICS_MANAGE, &Resource::ORGANIZATION)?;
    let name = normalise_name(&body.name)?;
    let (starts_on, ends_on) = date_range(&body.starts_on, &body.ends_on)?;

    let mut tx = access.db().begin().await?;
    let current = fetch_year(&mut tx, id, true).await?;
    let outside: Option<String> = sqlx::query_scalar(
        "SELECT name FROM terms WHERE academic_year_id = $1 \
         AND (starts_on < $2::date OR ends_on > $3::date) ORDER BY starts_on LIMIT 1",
    )
    .bind(id)
    .bind(&starts_on)
    .bind(&ends_on)
    .fetch_optional(&mut *tx)
    .await?;
    if let Some(term) = outside {
        return Err(ApiError::Unprocessable(format!(
            "The term {term} would fall outside the year"
        )));
    }
    let is_current = body.is_current.unwrap_or(current.is_current);
    if is_current && !current.is_current {
        sqlx::query(
            "UPDATE academic_years SET is_current = false, updated_at = now() WHERE is_current",
        )
        .execute(&mut *tx)
        .await?;
    }
    sqlx::query(
        "UPDATE academic_years SET name = $2, starts_on = $3::date, ends_on = $4::date, \
         is_current = $5, updated_at = now() WHERE id = $1",
    )
    .bind(id)
    .bind(&name)
    .bind(&starts_on)
    .bind(&ends_on)
    .bind(is_current)
    .execute(&mut *tx)
    .await
    .map_err(|err| name_conflict(err, "An academic year with this name already exists"))?;
    audit::record(
        &mut tx,
        access.user_id(),
        "academic_year.updated",
        "academic_year",
        &id.to_string(),
        json!({ "name": name, "starts_on": starts_on, "ends_on": ends_on, "is_current": is_current }),
    )
    .await?;
    let year = year_with_terms(&mut tx, id).await?;
    tx.commit().await?;
    Ok(Json(year))
}

#[utoipa::path(
    delete,
    path = "/v1/academic-years/{id}",
    tag = "academics",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Academic year id")),
    responses(
        (status = 204, description = "Deleted with its terms"),
        (status = 403, description = "Missing academics.manage for the organisation", body = ProblemDetails),
        (status = 404, description = "No such academic year", body = ProblemDetails),
        (status = 409, description = "Courses are offered in its terms", body = ProblemDetails)
    )
)]
async fn delete_year(access: Access, Path(id): Path<Uuid>) -> Result<StatusCode, ApiError> {
    access.require(keys::ACADEMICS_MANAGE, &Resource::ORGANIZATION)?;
    let mut tx = access.db().begin().await?;
    let year = fetch_year(&mut tx, id, true).await?;
    sqlx::query("DELETE FROM academic_years WHERE id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(offered_conflict)?;
    audit::record(
        &mut tx,
        access.user_id(),
        "academic_year.deleted",
        "academic_year",
        &id.to_string(),
        json!({ "name": year.name }),
    )
    .await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

fn offered_conflict(err: sqlx::Error) -> ApiError {
    match &err {
        sqlx::Error::Database(db) if db.is_foreign_key_violation() => {
            ApiError::Conflict("Courses are offered in this term".into())
        }
        _ => err.into(),
    }
}

/// Checks a term's dates against its (locked) year and the year's other terms.
async fn check_term_dates(
    conn: &mut PgConnection,
    year: &YearRow,
    term_id: Option<Uuid>,
    starts_on: &str,
    ends_on: &str,
) -> Result<(), ApiError> {
    if starts_on < year.starts_on.as_str() || ends_on > year.ends_on.as_str() {
        return Err(ApiError::Unprocessable(format!(
            "Terms must fall inside the year ({} to {})",
            year.starts_on, year.ends_on
        )));
    }
    let overlapping: Option<String> = sqlx::query_scalar(
        "SELECT name FROM terms WHERE academic_year_id = $1 AND id IS DISTINCT FROM $2 \
         AND starts_on <= $4::date AND ends_on >= $3::date ORDER BY starts_on LIMIT 1",
    )
    .bind(year.id)
    .bind(term_id)
    .bind(starts_on)
    .bind(ends_on)
    .fetch_optional(&mut *conn)
    .await?;
    match overlapping {
        Some(term) => Err(ApiError::Unprocessable(format!(
            "The dates overlap the term {term}"
        ))),
        None => Ok(()),
    }
}

async fn fetch_term(conn: &mut PgConnection, id: Uuid) -> Result<Term, ApiError> {
    sqlx::query_as(term_select!("WHERE id = $1"))
        .bind(id)
        .fetch_optional(&mut *conn)
        .await?
        .ok_or_else(|| ApiError::NotFound("No such term".into()))
}

const TERM_CONFLICT: &str = "The year already has a term with this name";

#[utoipa::path(
    post,
    path = "/v1/academic-years/{id}/terms",
    tag = "academics",
    security(("bearer" = [])),
    request_body = TermBody,
    params(("id" = Uuid, Path, description = "Academic year id")),
    responses(
        (status = 201, description = "Created", body = Term),
        (status = 403, description = "Missing academics.manage for the organisation", body = ProblemDetails),
        (status = 404, description = "No such academic year", body = ProblemDetails),
        (status = 409, description = "Name already used in the year", body = ProblemDetails),
        (status = 422, description = "Invalid name or dates, outside the year or overlapping another term", body = ProblemDetails)
    )
)]
async fn create_term(
    access: Access,
    Path(year_id): Path<Uuid>,
    Json(body): Json<TermBody>,
) -> Result<(StatusCode, Json<Term>), ApiError> {
    access.require(keys::ACADEMICS_MANAGE, &Resource::ORGANIZATION)?;
    let name = normalise_name(&body.name)?;
    let (starts_on, ends_on) = date_range(&body.starts_on, &body.ends_on)?;

    let mut tx = access.db().begin().await?;
    // Locking the year serialises term changes, so overlap checks hold.
    let year = fetch_year(&mut tx, year_id, true).await?;
    check_term_dates(&mut tx, &year, None, &starts_on, &ends_on).await?;
    let id = new_id();
    sqlx::query(
        "INSERT INTO terms (id, academic_year_id, name, starts_on, ends_on) \
         VALUES ($1, $2, $3, $4::date, $5::date)",
    )
    .bind(id)
    .bind(year_id)
    .bind(&name)
    .bind(&starts_on)
    .bind(&ends_on)
    .execute(&mut *tx)
    .await
    .map_err(|err| name_conflict(err, TERM_CONFLICT))?;
    audit::record(
        &mut tx,
        access.user_id(),
        "term.created",
        "term",
        &id.to_string(),
        json!({ "academic_year_id": year_id, "name": name, "starts_on": starts_on, "ends_on": ends_on }),
    )
    .await?;
    let term = fetch_term(&mut tx, id).await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(term)))
}

#[utoipa::path(
    patch,
    path = "/v1/terms/{id}",
    tag = "academics",
    security(("bearer" = [])),
    request_body = TermBody,
    params(("id" = Uuid, Path, description = "Term id")),
    responses(
        (status = 200, description = "Updated", body = Term),
        (status = 403, description = "Missing academics.manage for the organisation", body = ProblemDetails),
        (status = 404, description = "No such term", body = ProblemDetails),
        (status = 409, description = "Name already used in the year", body = ProblemDetails),
        (status = 422, description = "Invalid name or dates, outside the year or overlapping another term", body = ProblemDetails)
    )
)]
async fn update_term(
    access: Access,
    Path(id): Path<Uuid>,
    Json(body): Json<TermBody>,
) -> Result<Json<Term>, ApiError> {
    access.require(keys::ACADEMICS_MANAGE, &Resource::ORGANIZATION)?;
    let name = normalise_name(&body.name)?;
    let (starts_on, ends_on) = date_range(&body.starts_on, &body.ends_on)?;

    let mut tx = access.db().begin().await?;
    let term = fetch_term(&mut tx, id).await?;
    let year = fetch_year(&mut tx, term.academic_year_id, true).await?;
    check_term_dates(&mut tx, &year, Some(id), &starts_on, &ends_on).await?;
    sqlx::query(
        "UPDATE terms SET name = $2, starts_on = $3::date, ends_on = $4::date, updated_at = now() \
         WHERE id = $1",
    )
    .bind(id)
    .bind(&name)
    .bind(&starts_on)
    .bind(&ends_on)
    .execute(&mut *tx)
    .await
    .map_err(|err| name_conflict(err, TERM_CONFLICT))?;
    audit::record(
        &mut tx,
        access.user_id(),
        "term.updated",
        "term",
        &id.to_string(),
        json!({ "name": name, "starts_on": starts_on, "ends_on": ends_on }),
    )
    .await?;
    let term = fetch_term(&mut tx, id).await?;
    tx.commit().await?;
    Ok(Json(term))
}

#[utoipa::path(
    delete,
    path = "/v1/terms/{id}",
    tag = "academics",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Term id")),
    responses(
        (status = 204, description = "Deleted"),
        (status = 403, description = "Missing academics.manage for the organisation", body = ProblemDetails),
        (status = 404, description = "No such term", body = ProblemDetails),
        (status = 409, description = "Courses are offered in the term", body = ProblemDetails)
    )
)]
async fn delete_term(access: Access, Path(id): Path<Uuid>) -> Result<StatusCode, ApiError> {
    access.require(keys::ACADEMICS_MANAGE, &Resource::ORGANIZATION)?;
    let mut tx = access.db().begin().await?;
    let term = fetch_term(&mut tx, id).await?;
    sqlx::query("DELETE FROM terms WHERE id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(offered_conflict)?;
    audit::record(
        &mut tx,
        access.user_id(),
        "term.deleted",
        "term",
        &id.to_string(),
        json!({ "academic_year_id": term.academic_year_id, "name": term.name }),
    )
    .await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn fetch_holiday(conn: &mut PgConnection, id: Uuid) -> Result<Holiday, ApiError> {
    sqlx::query_as(holiday_select!("WHERE id = $1"))
        .bind(id)
        .fetch_optional(&mut *conn)
        .await?
        .ok_or_else(|| ApiError::NotFound("No such holiday".into()))
}

/// Holidays, soonest first (PLAN.md §6's own "holidays calendar" bullet).
#[utoipa::path(
    get,
    path = "/v1/holidays",
    tag = "academics",
    security(("bearer" = [])),
    responses(
        (status = 200, description = "Holidays", body = [Holiday]),
        (status = 403, description = "Missing org.structure.view", body = ProblemDetails)
    )
)]
async fn list_holidays(access: Access) -> Result<Json<Vec<Holiday>>, ApiError> {
    access.require_anywhere(keys::ORG_STRUCTURE_VIEW)?;
    let holidays: Vec<Holiday> = sqlx::query_as(holiday_select!("ORDER BY starts_on"))
        .fetch_all(access.db())
        .await?;
    Ok(Json(holidays))
}

#[utoipa::path(
    post,
    path = "/v1/holidays",
    tag = "academics",
    security(("bearer" = [])),
    request_body = HolidayBody,
    responses(
        (status = 201, description = "Created", body = Holiday),
        (status = 403, description = "Missing academics.manage for the organisation", body = ProblemDetails),
        (status = 422, description = "Invalid name or dates", body = ProblemDetails)
    )
)]
async fn create_holiday(
    access: Access,
    Json(body): Json<HolidayBody>,
) -> Result<(StatusCode, Json<Holiday>), ApiError> {
    access.require(keys::ACADEMICS_MANAGE, &Resource::ORGANIZATION)?;
    let name = normalise_name(&body.name)?;
    let (starts_on, ends_on) = holiday_date_range(&body.starts_on, &body.ends_on)?;
    let recurring_yearly = body.recurring_yearly.unwrap_or(false);
    let id = new_id();

    let mut tx = access.db().begin().await?;
    sqlx::query(
        "INSERT INTO holidays (id, name, starts_on, ends_on, recurring_yearly) \
         VALUES ($1, $2, $3::date, $4::date, $5)",
    )
    .bind(id)
    .bind(&name)
    .bind(&starts_on)
    .bind(&ends_on)
    .bind(recurring_yearly)
    .execute(&mut *tx)
    .await?;
    audit::record(
        &mut tx,
        access.user_id(),
        "holiday.created",
        "holiday",
        &id.to_string(),
        json!({ "name": name, "starts_on": starts_on, "ends_on": ends_on, "recurring_yearly": recurring_yearly }),
    )
    .await?;
    let holiday = fetch_holiday(&mut tx, id).await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(holiday)))
}

#[utoipa::path(
    patch,
    path = "/v1/holidays/{id}",
    tag = "academics",
    security(("bearer" = [])),
    request_body = HolidayBody,
    params(("id" = Uuid, Path, description = "Holiday id")),
    responses(
        (status = 200, description = "Updated", body = Holiday),
        (status = 403, description = "Missing academics.manage for the organisation", body = ProblemDetails),
        (status = 404, description = "No such holiday", body = ProblemDetails),
        (status = 422, description = "Invalid name or dates", body = ProblemDetails)
    )
)]
async fn update_holiday(
    access: Access,
    Path(id): Path<Uuid>,
    Json(body): Json<HolidayBody>,
) -> Result<Json<Holiday>, ApiError> {
    access.require(keys::ACADEMICS_MANAGE, &Resource::ORGANIZATION)?;
    let name = normalise_name(&body.name)?;
    let (starts_on, ends_on) = holiday_date_range(&body.starts_on, &body.ends_on)?;
    let recurring_yearly = body.recurring_yearly.unwrap_or(false);

    let mut tx = access.db().begin().await?;
    fetch_holiday(&mut tx, id).await?;
    sqlx::query(
        "UPDATE holidays SET name = $2, starts_on = $3::date, ends_on = $4::date, \
         recurring_yearly = $5, updated_at = now() WHERE id = $1",
    )
    .bind(id)
    .bind(&name)
    .bind(&starts_on)
    .bind(&ends_on)
    .bind(recurring_yearly)
    .execute(&mut *tx)
    .await?;
    audit::record(
        &mut tx,
        access.user_id(),
        "holiday.updated",
        "holiday",
        &id.to_string(),
        json!({ "name": name, "starts_on": starts_on, "ends_on": ends_on, "recurring_yearly": recurring_yearly }),
    )
    .await?;
    let holiday = fetch_holiday(&mut tx, id).await?;
    tx.commit().await?;
    Ok(Json(holiday))
}

#[utoipa::path(
    delete,
    path = "/v1/holidays/{id}",
    tag = "academics",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Holiday id")),
    responses(
        (status = 204, description = "Deleted"),
        (status = 403, description = "Missing academics.manage for the organisation", body = ProblemDetails),
        (status = 404, description = "No such holiday", body = ProblemDetails)
    )
)]
async fn delete_holiday(access: Access, Path(id): Path<Uuid>) -> Result<StatusCode, ApiError> {
    access.require(keys::ACADEMICS_MANAGE, &Resource::ORGANIZATION)?;
    let mut tx = access.db().begin().await?;
    let holiday = fetch_holiday(&mut tx, id).await?;
    sqlx::query("DELETE FROM holidays WHERE id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    audit::record(
        &mut tx,
        access.user_id(),
        "holiday.deleted",
        "holiday",
        &id.to_string(),
        json!({ "name": holiday.name }),
    )
    .await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn holiday_date_ranges_allow_a_single_day() {
        assert!(holiday_date_range("2026-08-14", "2026-08-14").is_ok());
        assert!(holiday_date_range("2026-08-14", "2026-08-13").is_err());
        assert!(holiday_date_range("not-a-date", "2026-08-14").is_err());
    }

    #[test]
    fn date_ranges_need_real_ordered_dates() {
        assert_eq!(
            date_range(" 2026-08-01", "2027-06-30 ").expect("valid"),
            ("2026-08-01".to_owned(), "2027-06-30".to_owned())
        );
        assert!(date_range("2026-08-01", "2026-08-01").is_err());
        assert!(date_range("2027-01-01", "2026-12-31").is_err());
        assert!(date_range("2026-02-30", "2026-03-01").is_err());
        assert!(date_range("1/8/2026", "2027-06-30").is_err());
    }

    #[test]
    fn names_are_trimmed_and_bounded() {
        assert_eq!(normalise_name("  Fall ").expect("valid"), "Fall");
        assert!(normalise_name("   ").is_err());
        assert!(normalise_name(&"x".repeat(51)).is_err());
        assert!(normalise_name(&"é".repeat(50)).is_ok());
    }
}
