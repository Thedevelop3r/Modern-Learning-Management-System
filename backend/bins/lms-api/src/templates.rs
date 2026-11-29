//! Account templates: how IDs, usernames and email addresses are generated
//! (PLAN.md §8).

use axum::Json;
use axum::extract::Path;
use mlms_http_common::{ApiError, ProblemDetails};
use mlms_rbac::{Resource, keys};
use serde::{Deserialize, Serialize};
use serde_json::json;
use utoipa::ToSchema;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;
use uuid::Uuid;

use crate::AppState;
use crate::accounts::{self, Mode, Overrides, Patterns, Person, Subject};
use crate::audit;
use crate::authz::Access;

pub fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(list_templates))
        .routes(routes!(update_template))
        .routes(routes!(preview_template))
}

#[derive(Debug, Serialize, ToSchema)]
pub struct AccountTemplate {
    /// `staff` or `student`.
    #[schema(example = "staff")]
    pub subject: String,
    #[schema(example = "{ORG}-{DEPT}-{YYYY}-{SEQ:4}")]
    pub id_pattern: String,
    #[schema(example = "{first}.{last}{n?}")]
    pub username_pattern: String,
    #[schema(example = "{username}@hps.edu.pk")]
    pub email_pattern: Option<String>,
}

/// Tokens: `{ORG}` `{CAMPUS}` `{DEPT}` `{PROGRAM}` `{YYYY}` `{YY}` `{SEQ:n}`
/// `{RAND:n}` in IDs; `{first}` `{last}` `{f}` `{l}` `{n?}` `{id}` in usernames
/// and emails; `{username}` in emails.
#[derive(Debug, Deserialize, ToSchema)]
pub struct TemplateBody {
    #[schema(example = "{ORG}-{DEPT}-{YYYY}-{SEQ:4}")]
    pub id_pattern: String,
    #[schema(example = "{first}.{last}{n?}")]
    pub username_pattern: String,
    /// Omit or `null` to enter an email address for each account.
    #[schema(example = "{username}@hps.edu.pk")]
    pub email_pattern: Option<String>,
}

impl TemplateBody {
    fn patterns(&self) -> Patterns {
        Patterns {
            id: self.id_pattern.trim().to_owned(),
            username: self.username_pattern.trim().to_owned(),
            email: self
                .email_pattern
                .as_deref()
                .map(str::trim)
                .filter(|pattern| !pattern.is_empty())
                .map(str::to_owned),
        }
    }
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct PreviewBody {
    /// Unsaved patterns to try; the saved template is used when omitted.
    pub template: Option<TemplateBody>,
    #[schema(example = "Sara")]
    pub first_name: String,
    #[serde(default)]
    #[schema(example = "Khan")]
    pub last_name: String,
    pub campus_id: Option<Uuid>,
    pub department_id: Option<Uuid>,
    /// For student templates using `{PROGRAM}`.
    pub program_id: Option<Uuid>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct Preview {
    #[schema(example = "GHS-SCI-2026-0042")]
    pub id: String,
    #[schema(example = "sara.khan2")]
    pub username: String,
    pub email: Option<String>,
}

#[utoipa::path(
    get,
    path = "/v1/account-templates",
    tag = "administration",
    security(("bearer" = [])),
    responses(
        (status = 200, description = "Templates per kind of account", body = [AccountTemplate]),
        (status = 403, description = "Missing user.manage", body = ProblemDetails)
    )
)]
async fn list_templates(access: Access) -> Result<Json<Vec<AccountTemplate>>, ApiError> {
    access.require_anywhere(keys::USER_MANAGE)?;
    let rows: Vec<(String, String, String, Option<String>)> = sqlx::query_as(
        "SELECT subject, id_pattern, username_pattern, email_pattern FROM account_templates \
         ORDER BY subject",
    )
    .fetch_all(access.db())
    .await?;
    Ok(Json(
        rows.into_iter()
            .map(
                |(subject, id_pattern, username_pattern, email_pattern)| AccountTemplate {
                    subject,
                    id_pattern,
                    username_pattern,
                    email_pattern,
                },
            )
            .collect(),
    ))
}

#[utoipa::path(
    put,
    path = "/v1/account-templates/{subject}",
    tag = "administration",
    security(("bearer" = [])),
    request_body = TemplateBody,
    params(("subject" = String, Path, description = "`staff` or `student`")),
    responses(
        (status = 200, description = "Saved; existing accounts keep their IDs", body = AccountTemplate),
        (status = 403, description = "Missing org.settings.manage", body = ProblemDetails),
        (status = 404, description = "No such template", body = ProblemDetails),
        (status = 422, description = "Invalid pattern", body = ProblemDetails)
    )
)]
async fn update_template(
    access: Access,
    Path(subject): Path<String>,
    Json(body): Json<TemplateBody>,
) -> Result<Json<AccountTemplate>, ApiError> {
    access.require(keys::ORG_SETTINGS_MANAGE, &Resource::ORGANIZATION)?;
    let subject = Subject::parse(&subject)?;
    let patterns = body.patterns();
    patterns.parse()?;

    let mut tx = access.db().begin().await?;
    sqlx::query(
        "UPDATE account_templates \
         SET id_pattern = $2, username_pattern = $3, email_pattern = $4, updated_at = now() \
         WHERE subject = $1",
    )
    .bind(subject.as_str())
    .bind(&patterns.id)
    .bind(&patterns.username)
    .bind(&patterns.email)
    .execute(&mut *tx)
    .await?;
    audit::record(
        &mut tx,
        access.user_id(),
        "account_templates.updated",
        "account_template",
        subject.as_str(),
        json!({
            "id_pattern": patterns.id,
            "username_pattern": patterns.username,
            "email_pattern": patterns.email,
        }),
    )
    .await?;
    tx.commit().await?;
    Ok(Json(AccountTemplate {
        subject: subject.as_str().to_owned(),
        id_pattern: patterns.id,
        username_pattern: patterns.username,
        email_pattern: patterns.email,
    }))
}

/// The values the next account would get, without using a sequence number.
#[utoipa::path(
    post,
    path = "/v1/account-templates/{subject}/preview",
    tag = "administration",
    security(("bearer" = [])),
    request_body = PreviewBody,
    params(("subject" = String, Path, description = "`staff` or `student`")),
    responses(
        (status = 200, description = "Generated values", body = Preview),
        (status = 403, description = "Missing user.manage", body = ProblemDetails),
        (status = 422, description = "Invalid pattern, or a value the template needs is missing", body = ProblemDetails)
    )
)]
async fn preview_template(
    access: Access,
    Path(subject): Path<String>,
    Json(body): Json<PreviewBody>,
) -> Result<Json<Preview>, ApiError> {
    let subject = Subject::parse(&subject)?;
    let (first_name, last_name) = accounts::normalise_names(&body.first_name, &body.last_name)?;
    let mut conn = access.db().acquire().await?;
    let placement = crate::students::resolve_placement(
        &mut conn,
        body.campus_id,
        body.department_id,
        body.program_id,
    )
    .await?;
    let permission = match subject {
        Subject::Staff => keys::USER_MANAGE,
        Subject::Student | Subject::Guardian => keys::STUDENT_ADMIT,
    };
    access.require(permission, &placement)?;

    let patterns = match &body.template {
        Some(template) => template.patterns(),
        None => accounts::load_patterns(&mut conn, subject).await?,
    };
    let generated = accounts::generate(
        &mut conn,
        subject,
        &patterns.parse()?,
        &Person {
            first_name: &first_name,
            last_name: &last_name,
            campus_id: placement.campus,
            department_id: placement.department,
            program_id: body.program_id,
        },
        &Overrides::default(),
        Mode::Preview,
    )
    .await?;
    Ok(Json(Preview {
        id: generated.id,
        username: generated.username,
        email: generated.email,
    }))
}
