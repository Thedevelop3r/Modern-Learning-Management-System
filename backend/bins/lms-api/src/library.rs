//! Library (PLAN.md §6): a catalogue of physical books
//! and digital resources. A book's copies are issued to and returned by
//! students; a digital resource is just a link, always "available". The
//! `librarian` system role and `library.manage` permission have existed
//! since the original RBAC migration with nothing behind them yet -- this
//! is that module, gated organisation-wide like `chat.moderate` rather
//! than department-scoped, since a school library isn't usually split by
//! department.

use axum::Json;
use axum::extract::{Path, Query};
use axum::http::StatusCode;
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
use crate::students::fetch_student;

pub fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(list_items, create_item))
        .routes(routes!(update_item, delete_item))
        .routes(routes!(issue_item))
        .routes(routes!(return_loan))
        .routes(routes!(list_loans))
        .routes(routes!(my_loans))
}

fn require_manage(access: &Access) -> Result<(), ApiError> {
    access.require(keys::LIBRARY_MANAGE, &Resource::ORGANIZATION)
}

fn normalise_title(value: &str) -> Result<String, ApiError> {
    let value = value.trim();
    if value.is_empty() || value.chars().count() > 200 {
        return Err(ApiError::Unprocessable(
            "Titles must be 1–200 characters".into(),
        ));
    }
    Ok(value.to_owned())
}

fn normalise_optional(value: Option<&str>, max_len: usize) -> Result<Option<String>, ApiError> {
    let Some(value) = value.map(str::trim).filter(|v| !v.is_empty()) else {
        return Ok(None);
    };
    if value.chars().count() > max_len {
        return Err(ApiError::Unprocessable(format!(
            "Must be at most {max_len} characters"
        )));
    }
    Ok(Some(value.to_owned()))
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct LibraryItem {
    pub id: Uuid,
    pub title: String,
    pub author: Option<String>,
    pub isbn: Option<String>,
    /// `book` or `digital`.
    pub kind: String,
    pub total_copies: i32,
    pub available_copies: i32,
    pub digital_url: Option<String>,
}

/// `SELECT` for [`LibraryItem`] followed by the given clause.
macro_rules! item_select {
    ($rest:literal) => {
        concat!(
            "SELECT id, title, author, isbn, kind, total_copies, \
             available_copies, digital_url FROM library_items ",
            $rest
        )
    };
}

async fn fetch_item(conn: &mut PgConnection, id: Uuid) -> Result<LibraryItem, ApiError> {
    sqlx::query_as(item_select!("WHERE id = $1"))
        .bind(id)
        .fetch_optional(&mut *conn)
        .await?
        .ok_or_else(|| ApiError::NotFound("No such library item".into()))
}

#[derive(Debug, Deserialize, IntoParams)]
pub struct ItemQuery {
    /// Case-insensitive substring match against title or author.
    pub q: Option<String>,
    /// Maximum rows to return (default 50, max 200).
    pub limit: Option<i64>,
    /// Row offset for pagination (default 0).
    pub offset: Option<i64>,
}

/// The catalogue. Open to any signed-in user -- browsing the library
/// doesn't need `library.manage`, only issuing and returning does.
#[utoipa::path(
    get,
    path = "/v1/library/items",
    tag = "library",
    security(("bearer" = [])),
    params(ItemQuery),
    responses((status = 200, description = "Catalogue, by title (total matching count in X-Total-Count header)", body = [LibraryItem]))
)]
async fn list_items(
    access: Access,
    Query(query): Query<ItemQuery>,
) -> Result<(axum::http::HeaderMap, Json<Vec<LibraryItem>>), ApiError> {
    let pattern = query
        .q
        .as_deref()
        .map(str::trim)
        .filter(|q| !q.is_empty())
        .map(|q| format!("%{q}%"));
    let limit = query.limit.unwrap_or(50).clamp(1, 200);
    let offset = query.offset.unwrap_or(0).max(0);

    let total: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM library_items \
         WHERE $1::text IS NULL OR title ILIKE $1 OR author ILIKE $1",
    )
    .bind(&pattern)
    .fetch_one(access.db())
    .await?;

    let items: Vec<LibraryItem> = sqlx::query_as(item_select!(
        "WHERE $1::text IS NULL OR title ILIKE $1 OR author ILIKE $1 \
         ORDER BY title LIMIT $2 OFFSET $3"
    ))
    .bind(&pattern)
    .bind(limit)
    .bind(offset)
    .fetch_all(access.db())
    .await?;

    let mut headers = axum::http::HeaderMap::new();
    if let Ok(val) = axum::http::HeaderValue::from_str(&total.to_string()) {
        headers.insert(axum::http::HeaderName::from_static("x-total-count"), val);
    }
    headers.insert(
        axum::http::header::ACCESS_CONTROL_EXPOSE_HEADERS,
        axum::http::HeaderValue::from_static("X-Total-Count"),
    );

    Ok((headers, Json(items)))
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct ItemBody {
    pub title: String,
    pub author: Option<String>,
    pub isbn: Option<String>,
    /// `book` or `digital`.
    pub kind: String,
    /// `book` only; ignored for `digital`.
    pub total_copies: Option<i32>,
    /// `digital` only; ignored for `book`.
    pub digital_url: Option<String>,
}

struct ValidItem {
    title: String,
    author: Option<String>,
    isbn: Option<String>,
    total_copies: i32,
    digital_url: Option<String>,
}

fn validate_item(body: &ItemBody) -> Result<ValidItem, ApiError> {
    let title = normalise_title(&body.title)?;
    let author = normalise_optional(body.author.as_deref(), 200)?;
    let isbn = normalise_optional(body.isbn.as_deref(), 32)?;
    match body.kind.as_str() {
        "book" => {
            let total_copies = body.total_copies.unwrap_or(1);
            if !(0..=10_000).contains(&total_copies) {
                return Err(ApiError::Unprocessable(
                    "total_copies must be 0–10,000".into(),
                ));
            }
            Ok(ValidItem {
                title,
                author,
                isbn,
                total_copies,
                digital_url: None,
            })
        }
        "digital" => {
            let url = normalise_optional(body.digital_url.as_deref(), 2000)?
                .filter(|u| u.starts_with("http://") || u.starts_with("https://"))
                .ok_or_else(|| {
                    ApiError::Unprocessable("Digital resources need an http(s) URL".into())
                })?;
            Ok(ValidItem {
                title,
                author,
                isbn,
                total_copies: 0,
                digital_url: Some(url),
            })
        }
        other => Err(ApiError::Unprocessable(format!("Unknown kind: {other}"))),
    }
}

#[utoipa::path(
    post,
    path = "/v1/library/items",
    tag = "library",
    security(("bearer" = [])),
    request_body = ItemBody,
    responses(
        (status = 201, description = "Created", body = LibraryItem),
        (status = 403, description = "Missing library.manage", body = ProblemDetails),
        (status = 422, description = "Invalid title, kind or content", body = ProblemDetails)
    )
)]
async fn create_item(
    access: Access,
    Json(body): Json<ItemBody>,
) -> Result<(StatusCode, Json<LibraryItem>), ApiError> {
    require_manage(&access)?;
    let valid = validate_item(&body)?;
    let mut tx = access.db().begin().await?;
    let id = new_id();
    sqlx::query(
        "INSERT INTO library_items \
         (id, title, author, isbn, kind, total_copies, available_copies, digital_url) \
         VALUES ($1, $2, $3, $4, $5, $6, $6, $7)",
    )
    .bind(id)
    .bind(&valid.title)
    .bind(&valid.author)
    .bind(&valid.isbn)
    .bind(&body.kind)
    .bind(valid.total_copies)
    .bind(&valid.digital_url)
    .execute(&mut *tx)
    .await?;
    let item = fetch_item(&mut tx, id).await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(item)))
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct ItemUpdateBody {
    pub title: String,
    pub author: Option<String>,
    pub isbn: Option<String>,
    /// `book` only; raising it adds to `available_copies` too, lowering it
    /// only ever lowers the total (never below however many are currently
    /// out on loan).
    pub total_copies: Option<i32>,
    pub digital_url: Option<String>,
}

#[utoipa::path(
    patch,
    path = "/v1/library/items/{id}",
    tag = "library",
    security(("bearer" = [])),
    request_body = ItemUpdateBody,
    params(("id" = Uuid, Path, description = "Item id")),
    responses(
        (status = 200, description = "Updated", body = LibraryItem),
        (status = 403, description = "Missing library.manage", body = ProblemDetails),
        (status = 404, description = "No such item", body = ProblemDetails),
        (status = 422, description = "Invalid title or total_copies", body = ProblemDetails)
    )
)]
async fn update_item(
    access: Access,
    Path(id): Path<Uuid>,
    Json(body): Json<ItemUpdateBody>,
) -> Result<Json<LibraryItem>, ApiError> {
    require_manage(&access)?;
    let title = normalise_title(&body.title)?;
    let author = normalise_optional(body.author.as_deref(), 200)?;
    let isbn = normalise_optional(body.isbn.as_deref(), 32)?;
    let mut tx = access.db().begin().await?;
    let existing = fetch_item(&mut tx, id).await?;
    let (total_copies, available_copies, digital_url) = if existing.kind == "book" {
        let total = body.total_copies.unwrap_or(existing.total_copies);
        let on_loan = existing.total_copies - existing.available_copies;
        if !(on_loan..=10_000).contains(&total) {
            return Err(ApiError::Unprocessable(format!(
                "total_copies can't go below the {on_loan} currently on loan"
            )));
        }
        (total, total - on_loan, None)
    } else {
        let url = normalise_optional(body.digital_url.as_deref(), 2000)?
            .filter(|u| u.starts_with("http://") || u.starts_with("https://"))
            .ok_or_else(|| {
                ApiError::Unprocessable("Digital resources need an http(s) URL".into())
            })?;
        (0, 0, Some(url))
    };
    sqlx::query(
        "UPDATE library_items SET title = $2, author = $3, isbn = $4, \
         total_copies = $5, available_copies = $6, digital_url = $7, updated_at = now() \
         WHERE id = $1",
    )
    .bind(id)
    .bind(&title)
    .bind(&author)
    .bind(&isbn)
    .bind(total_copies)
    .bind(available_copies)
    .bind(&digital_url)
    .execute(&mut *tx)
    .await?;
    let item = fetch_item(&mut tx, id).await?;
    tx.commit().await?;
    Ok(Json(item))
}

#[utoipa::path(
    delete,
    path = "/v1/library/items/{id}",
    tag = "library",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Item id")),
    responses(
        (status = 204, description = "Deleted, along with its loan history"),
        (status = 403, description = "Missing library.manage", body = ProblemDetails),
        (status = 404, description = "No such item", body = ProblemDetails)
    )
)]
async fn delete_item(access: Access, Path(id): Path<Uuid>) -> Result<StatusCode, ApiError> {
    require_manage(&access)?;
    let result = sqlx::query("DELETE FROM library_items WHERE id = $1")
        .bind(id)
        .execute(access.db())
        .await?;
    if result.rows_affected() == 0 {
        return Err(ApiError::NotFound("No such library item".into()));
    }
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct Loan {
    pub id: Uuid,
    pub item_id: Uuid,
    pub item_title: String,
    pub student_user_id: Uuid,
    pub student_display_name: String,
    pub issued_at: String,
    pub due_at: String,
    /// `null` while the copy is still out.
    pub returned_at: Option<String>,
    pub overdue: bool,
}

/// `SELECT` for [`Loan`] followed by the given clause.
macro_rules! loan_select {
    ($rest:literal) => {
        concat!(
            "SELECT l.id, l.item_id, i.title AS item_title, l.student_user_id, \
             u.display_name AS student_display_name, \
             to_json(l.issued_at) #>> '{}' AS issued_at, \
             to_char(l.due_at, 'YYYY-MM-DD') AS due_at, \
             to_json(l.returned_at) #>> '{}' AS returned_at, \
             (l.returned_at IS NULL AND l.due_at < current_date) AS overdue \
             FROM library_loans l \
             JOIN library_items i ON i.id = l.item_id \
             JOIN users u ON u.id = l.student_user_id ",
            $rest
        )
    };
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct IssueBody {
    pub student_user_id: Uuid,
    /// `YYYY-MM-DD`. Defaults to 14 days from now.
    pub due_at: Option<String>,
}

/// Issues one copy of a `book` item to a student, decrementing its
/// available count.
#[utoipa::path(
    post,
    path = "/v1/library/items/{id}/issue",
    tag = "library",
    security(("bearer" = [])),
    request_body = IssueBody,
    params(("id" = Uuid, Path, description = "Item id")),
    responses(
        (status = 201, description = "Issued", body = Loan),
        (status = 403, description = "Missing library.manage", body = ProblemDetails),
        (status = 404, description = "No such item or student", body = ProblemDetails),
        (status = 409, description = "No copies available", body = ProblemDetails),
        (status = 422, description = "Not a book, or an invalid due date", body = ProblemDetails)
    )
)]
async fn issue_item(
    access: Access,
    Path(item_id): Path<Uuid>,
    Json(body): Json<IssueBody>,
) -> Result<(StatusCode, Json<Loan>), ApiError> {
    require_manage(&access)?;
    let due_at = match body
        .due_at
        .as_deref()
        .map(str::trim)
        .filter(|d| !d.is_empty())
    {
        Some(date) if crate::students::is_calendar_date(date) => date.to_owned(),
        Some(_) => return Err(ApiError::Unprocessable("due_at uses YYYY-MM-DD".into())),
        None => String::new(),
    };
    let mut tx = access.db().begin().await?;
    let item = fetch_item(&mut tx, item_id).await?;
    if item.kind != "book" {
        return Err(ApiError::Unprocessable(
            "Only a book has copies to issue".into(),
        ));
    }
    fetch_student(&mut tx, body.student_user_id).await?;
    let claimed: Option<(i32,)> = sqlx::query_as(
        "UPDATE library_items SET available_copies = available_copies - 1, updated_at = now() \
         WHERE id = $1 AND available_copies > 0 RETURNING available_copies",
    )
    .bind(item_id)
    .fetch_optional(&mut *tx)
    .await?;
    if claimed.is_none() {
        return Err(ApiError::Conflict("No copies available".into()));
    }
    let loan_id = new_id();
    sqlx::query(
        "INSERT INTO library_loans (id, item_id, student_user_id, due_at, issued_by) \
         VALUES ($1, $2, $3, COALESCE(NULLIF($4, '')::date, current_date + 14), $5)",
    )
    .bind(loan_id)
    .bind(item_id)
    .bind(body.student_user_id)
    .bind(&due_at)
    .bind(access.user_id())
    .execute(&mut *tx)
    .await?;
    let loan: Loan = sqlx::query_as(loan_select!("WHERE l.id = $1"))
        .bind(loan_id)
        .fetch_one(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(loan)))
}

/// Returns a loaned copy, incrementing its item's available count.
/// Atomic (`WHERE returned_at IS NULL`), the same idempotency-safety shape
/// `leave_requests.rs`'s own approve/reject established.
#[utoipa::path(
    post,
    path = "/v1/library/loans/{id}/return",
    tag = "library",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Loan id")),
    responses(
        (status = 200, description = "Returned", body = Loan),
        (status = 403, description = "Missing library.manage", body = ProblemDetails),
        (status = 404, description = "No such loan", body = ProblemDetails),
        (status = 409, description = "Already returned", body = ProblemDetails)
    )
)]
async fn return_loan(access: Access, Path(id): Path<Uuid>) -> Result<Json<Loan>, ApiError> {
    require_manage(&access)?;
    let mut tx = access.db().begin().await?;
    let item_id: Option<Uuid> =
        sqlx::query_scalar("SELECT item_id FROM library_loans WHERE id = $1")
            .bind(id)
            .fetch_optional(&mut *tx)
            .await?;
    let Some(item_id) = item_id else {
        return Err(ApiError::NotFound("No such loan".into()));
    };
    let claimed: Option<(Uuid,)> = sqlx::query_as(
        "UPDATE library_loans SET returned_at = now() \
         WHERE id = $1 AND returned_at IS NULL RETURNING id",
    )
    .bind(id)
    .fetch_optional(&mut *tx)
    .await?;
    if claimed.is_none() {
        return Err(ApiError::Conflict(
            "This loan has already been returned".into(),
        ));
    }
    sqlx::query(
        "UPDATE library_items SET available_copies = available_copies + 1, updated_at = now() \
         WHERE id = $1",
    )
    .bind(item_id)
    .execute(&mut *tx)
    .await?;
    let loan: Loan = sqlx::query_as(loan_select!("WHERE l.id = $1"))
        .bind(id)
        .fetch_one(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(Json(loan))
}

#[derive(Debug, Deserialize, IntoParams)]
pub struct LoanQuery {
    /// `open` or `returned`; omit for both.
    pub status: Option<String>,
    /// Maximum rows to return (default 50, max 200).
    pub limit: Option<i64>,
    /// Row offset for pagination (default 0).
    pub offset: Option<i64>,
}

#[utoipa::path(
    get,
    path = "/v1/library/loans",
    tag = "library",
    security(("bearer" = [])),
    params(LoanQuery),
    responses(
        (status = 200, description = "Loans, most recently issued first (total matching count in X-Total-Count header)", body = [Loan]),
        (status = 403, description = "Missing library.manage", body = ProblemDetails)
    )
)]
async fn list_loans(
    access: Access,
    Query(query): Query<LoanQuery>,
) -> Result<(axum::http::HeaderMap, Json<Vec<Loan>>), ApiError> {
    require_manage(&access)?;
    let open = match query.status.as_deref() {
        Some("open") => Some(true),
        Some("returned") => Some(false),
        _ => None,
    };
    let limit = query.limit.unwrap_or(50).clamp(1, 200);
    let offset = query.offset.unwrap_or(0).max(0);

    let total: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM library_loans l \
         WHERE $1::boolean IS NULL OR (l.returned_at IS NULL) = $1",
    )
    .bind(open)
    .fetch_one(access.db())
    .await?;

    let loans: Vec<Loan> = sqlx::query_as(loan_select!(
        "WHERE $1::boolean IS NULL OR (l.returned_at IS NULL) = $1 \
         ORDER BY l.issued_at DESC LIMIT $2 OFFSET $3"
    ))
    .bind(open)
    .bind(limit)
    .bind(offset)
    .fetch_all(access.db())
    .await?;

    let mut headers = axum::http::HeaderMap::new();
    if let Ok(val) = axum::http::HeaderValue::from_str(&total.to_string()) {
        headers.insert(axum::http::HeaderName::from_static("x-total-count"), val);
    }
    headers.insert(
        axum::http::header::ACCESS_CONTROL_EXPOSE_HEADERS,
        axum::http::HeaderValue::from_static("X-Total-Count"),
    );

    Ok((headers, Json(loans)))
}

/// The signed-in student's own loans, most recently issued first.
#[utoipa::path(
    get,
    path = "/v1/me/library/loans",
    tag = "library",
    security(("bearer" = [])),
    responses(
        (status = 200, description = "The caller's own loans", body = [Loan]),
        (status = 404, description = "The caller isn't a student", body = ProblemDetails)
    )
)]
async fn my_loans(access: Access) -> Result<Json<Vec<Loan>>, ApiError> {
    let mut conn = access.db().acquire().await?;
    fetch_student(&mut conn, access.user_id()).await?;
    Ok(Json(
        sqlx::query_as(loan_select!(
            "WHERE l.student_user_id = $1 ORDER BY l.issued_at DESC"
        ))
        .bind(access.user_id())
        .fetch_all(&mut *conn)
        .await?,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn titles_are_checked() {
        assert!(normalise_title("Book").is_ok());
        assert!(normalise_title("  ").is_err());
        assert!(normalise_title(&"x".repeat(201)).is_err());
    }

    #[test]
    fn items_are_validated() {
        let book = ItemBody {
            title: "1984".into(),
            author: Some("George Orwell".into()),
            isbn: None,
            kind: "book".into(),
            total_copies: Some(3),
            digital_url: None,
        };
        let valid = validate_item(&book).expect("valid");
        assert_eq!(valid.total_copies, 3);
        assert_eq!(valid.digital_url, None);

        let bad_url = ItemBody {
            title: "A journal".into(),
            author: None,
            isbn: None,
            kind: "digital".into(),
            total_copies: None,
            digital_url: Some("not-a-url".into()),
        };
        assert!(validate_item(&bad_url).is_err());

        let digital = ItemBody {
            title: "A journal".into(),
            author: None,
            isbn: None,
            kind: "digital".into(),
            total_copies: None,
            digital_url: Some("https://example.com/journal".into()),
        };
        let valid = validate_item(&digital).expect("valid");
        assert_eq!(valid.total_copies, 0);
        assert_eq!(
            valid.digital_url.as_deref(),
            Some("https://example.com/journal")
        );

        let unknown = ItemBody {
            title: "X".into(),
            author: None,
            isbn: None,
            kind: "magazine".into(),
            total_copies: None,
            digital_url: None,
        };
        assert!(validate_item(&unknown).is_err());
    }
}
