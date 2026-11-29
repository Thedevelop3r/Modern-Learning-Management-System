//! Automatic admission emails (docs/plans/0001-signup-admissions-mail.md §5):
//! what an applicant hears as their application moves along, in the
//! organisation's own words when it has written them (`mail_templates`), in
//! these built-in ones otherwise. `{{placeholders}}` are filled in when sent.
//!
//! Sending is best-effort: a failed email is logged, never fails the change
//! that caused it (the applicant still sees every step on their dashboard).

use axum::Json;
use axum::extract::Path;
use axum::http::StatusCode;
use mlms_http_common::{ApiError, ProblemDetails};
use mlms_mail::Email;
use mlms_rbac::{Resource, keys};
use serde::{Deserialize, Serialize};
use sqlx::PgConnection;
use utoipa::ToSchema;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;
use uuid::Uuid;

use crate::AppState;
use crate::authz::Access;
use crate::tenant::Tenant;

pub fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(list_templates))
        .routes(routes!(put_template, reset_template))
}

/// Every kind of automatic email, in the order an applicant meets them.
pub const KINDS: &[&str] = &[
    "application_received",
    "application_under_review",
    "entrance_test_scheduled",
    "application_rejected",
    "application_accepted",
    "lms_welcome",
];

/// Placeholders any template may use; unknown ones are left as typed.
pub const PLACEHOLDERS: &[&str] = &[
    "applicant_name",
    "organization",
    "program",
    "portal_url",
    "notes",
    "test_date",
    "test_time",
    "test_room",
    "lms_email",
    "temporary_password",
    "sign_in_url",
];

fn default_template(kind: &str) -> Option<(&'static str, &'static str)> {
    Some(match kind {
        "application_received" => (
            "We received your application to {{organization}}",
            "Dear {{applicant_name}},\n\n\
             Thank you for applying to {{program}} at {{organization}}. Your application has been \
             received and will be reviewed soon.\n\n\
             You can follow its progress at any time on the admission portal:\n{{portal_url}}\n\n\
             {{organization}} Admissions",
        ),
        "application_under_review" => (
            "Your application to {{organization}} is under review",
            "Dear {{applicant_name}},\n\n\
             Your application for {{program}} is now being reviewed by our admissions team.\n\n\
             {{notes}}\n\n\
             Follow its progress on the admission portal:\n{{portal_url}}\n\n\
             {{organization}} Admissions",
        ),
        "entrance_test_scheduled" => (
            "Your entrance test for {{program}}",
            "Dear {{applicant_name}},\n\n\
             Your entrance test for {{program}} at {{organization}} is scheduled:\n\n\
             Date: {{test_date}}\nTime: {{test_time}}\nRoom: {{test_room}}\n\n\
             Please arrive 15 minutes early. Details are also on the admission portal:\n\
             {{portal_url}}\n\n\
             {{organization}} Admissions",
        ),
        "application_rejected" => (
            "About your application to {{organization}}",
            "Dear {{applicant_name}},\n\n\
             Thank you for your interest in {{program}} at {{organization}}. After careful \
             review, we are unable to offer you a place this time.\n\n\
             {{notes}}\n\n\
             We wish you every success.\n\n\
             {{organization}} Admissions",
        ),
        "application_accepted" => (
            "Welcome to {{organization}}: your sign-in details",
            "Dear {{applicant_name}},\n\n\
             Congratulations! You have been admitted to {{program}} at {{organization}}.\n\n\
             Your student account is ready. Sign in with:\n\n\
             Email: {{lms_email}}\nTemporary password: {{temporary_password}}\n\n\
             Sign in here, and choose your own password when asked:\n{{sign_in_url}}\n\n\
             {{lms_email}} is also your new school email address; your inbox is in the \
             dashboard under Mail.\n\n\
             {{organization}} Admissions",
        ),
        "lms_welcome" => (
            "Welcome to {{organization}}",
            "Dear {{applicant_name}},\n\n\
             Welcome to {{organization}}! This is your school mailbox. Teachers, staff and \
             classmates can reach you here, and you can write to them too.\n\n\
             If you have any questions about your admission, just reply to this message.\n\n\
             {{organization}} Admissions",
        ),
        _ => return None,
    })
}

/// Fills `{{name}}` placeholders from `vars`. Unknown placeholders stay as
/// typed, so a typo shows up in a preview rather than vanishing.
pub fn render(text: &str, vars: &[(&str, &str)]) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find("{{") {
        out.push_str(&rest[..start]);
        let after = &rest[start + 2..];
        match after.find("}}") {
            Some(end) => {
                let name = after[..end].trim();
                match vars.iter().find(|(key, _)| *key == name) {
                    Some((_, value)) => out.push_str(value),
                    None => out.push_str(&rest[start..start + 2 + end + 2]),
                }
                rest = &after[end + 2..];
            }
            None => {
                out.push_str(&rest[start..]);
                rest = "";
            }
        }
    }
    out.push_str(rest);
    // An empty `{{notes}}` shouldn't leave a gap of blank lines behind.
    collapse_blank_lines(&out)
}

fn collapse_blank_lines(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut blank_run = 0;
    for line in text.split('\n') {
        if line.trim().is_empty() {
            blank_run += 1;
            if blank_run > 1 {
                continue;
            }
        } else {
            blank_run = 0;
        }
        if !out.is_empty() {
            out.push('\n');
        }
        out.push_str(line);
    }
    out
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct MailTemplate {
    #[schema(example = "application_received")]
    pub kind: String,
    pub subject: String,
    pub body: String,
    /// The organisation has its own wording; `false` means the built-in one.
    pub customised: bool,
    pub default_subject: String,
    pub default_body: String,
}

/// The template in effect for `kind`.
pub async fn template(conn: &mut PgConnection, kind: &str) -> Result<MailTemplate, ApiError> {
    let (default_subject, default_body) =
        default_template(kind).ok_or_else(|| ApiError::NotFound("No such email".into()))?;
    let custom: Option<(String, String)> =
        sqlx::query_as("SELECT subject, body FROM mail_templates WHERE kind = $1")
            .bind(kind)
            .fetch_optional(&mut *conn)
            .await?;
    let customised = custom.is_some();
    let (subject, body) =
        custom.unwrap_or_else(|| (default_subject.to_owned(), default_body.to_owned()));
    Ok(MailTemplate {
        kind: kind.to_owned(),
        subject,
        body,
        customised,
        default_subject: default_subject.to_owned(),
        default_body: default_body.to_owned(),
    })
}

/// What an application's emails are about, for placeholders.
#[derive(sqlx::FromRow)]
struct ApplicationFacts {
    first_name: String,
    last_name: String,
    email: String,
    program: String,
    test_date: Option<String>,
    test_starts: Option<String>,
    test_ends: Option<String>,
    test_room: Option<String>,
}

/// Emails the applicant behind `application_id` the `kind` template.
/// `extra` adds or overrides placeholders (`notes`, `lms_email`, …). `to`
/// overrides the recipient (the application's own email otherwise).
/// Best-effort: failures are logged.
/// Whether it was sent.
pub async fn send_for_application(
    state: &AppState,
    tenant: &Tenant,
    application_id: Uuid,
    kind: &str,
    extra: &[(&str, &str)],
) -> bool {
    match try_send(state, tenant, application_id, kind, extra, None).await {
        Ok(()) => true,
        Err(err) => {
            tracing::warn!(error = %err, kind, %application_id, "sending an admission email failed");
            false
        }
    }
}

/// Like [`send_for_application`], to `to` instead of the application's own address.
pub async fn send_for_application_to(
    state: &AppState,
    tenant: &Tenant,
    application_id: Uuid,
    kind: &str,
    extra: &[(&str, &str)],
    to: &str,
    from: Option<&str>,
) {
    if let Err(err) = try_send(state, tenant, application_id, kind, extra, Some((to, from))).await {
        tracing::warn!(error = %err, kind, %application_id, "sending an admission email failed");
    }
}

async fn try_send(
    state: &AppState,
    tenant: &Tenant,
    application_id: Uuid,
    kind: &str,
    extra: &[(&str, &str)],
    recipient: Option<(&str, Option<&str>)>,
) -> anyhow::Result<()> {
    let mut conn = tenant.db.acquire().await?;
    let facts: Option<ApplicationFacts> = sqlx::query_as(
        "SELECT a.first_name, a.last_name, a.email, p.name AS program, \
             to_char(a.entrance_test_date, 'FMDay, DD FMMonth YYYY') AS test_date, \
             to_char(a.entrance_test_starts_at, 'HH24:MI') AS test_starts, \
             to_char(a.entrance_test_ends_at, 'HH24:MI') AS test_ends, \
             a.entrance_test_room AS test_room \
             FROM applications a JOIN programs p ON p.id = a.program_id WHERE a.id = $1",
    )
    .bind(application_id)
    .fetch_optional(&mut *conn)
    .await?;
    let Some(facts) = facts else {
        anyhow::bail!("no such application");
    };
    let template = template(&mut conn, kind)
        .await
        .map_err(|err| anyhow::anyhow!("{err}"))?;
    drop(conn);

    let applicant_name = format!("{} {}", facts.first_name, facts.last_name);
    let portal_url = portal_url(state, tenant).await;
    let test_time = match (&facts.test_starts, &facts.test_ends) {
        (Some(starts), Some(ends)) => format!("{starts} – {ends}"),
        (Some(starts), None) => starts.clone(),
        _ => "to be confirmed".to_owned(),
    };
    let mut vars: Vec<(&str, &str)> = vec![
        ("applicant_name", &applicant_name),
        ("organization", &tenant.record.name),
        ("program", &facts.program),
        ("portal_url", &portal_url),
        ("notes", ""),
        (
            "test_date",
            facts.test_date.as_deref().unwrap_or("to be confirmed"),
        ),
        ("test_time", &test_time),
        (
            "test_room",
            facts.test_room.as_deref().unwrap_or("to be confirmed"),
        ),
    ];
    for (key, value) in extra {
        vars.retain(|(existing, _)| existing != key);
        vars.push((key, value));
    }

    let (to, from) = recipient.unwrap_or((&facts.email, None));
    let email = Email {
        to: to.to_owned(),
        subject: render(&template.subject, &vars)
            .lines()
            .next()
            .unwrap_or_default()
            .chars()
            .take(200)
            .collect(),
        text: render(&template.body, &vars),
    };
    state.mailer.send_as(email, from).await?;
    Ok(())
}

/// The organisation's admission portal in the web app.
pub async fn portal_url(state: &AppState, tenant: &Tenant) -> String {
    let origin = crate::credentials::sign_in_url(state, tenant).await;
    state
        .web
        .tenant_link(&tenant.record.context.slug, &origin, "/apply")
}

/// Where the organisation's people sign in, in the web app.
pub async fn web_sign_in_url(state: &AppState, tenant: &Tenant) -> String {
    let origin = crate::credentials::sign_in_url(state, tenant).await;
    state
        .web
        .tenant_link(&tenant.record.context.slug, &origin, "/")
}

#[derive(Debug, Serialize, ToSchema)]
pub struct MailTemplates {
    pub templates: Vec<MailTemplate>,
    /// Placeholders any template may use, written `{{name}}`.
    pub placeholders: Vec<String>,
}

/// Every automatic admission email, as currently worded.
#[utoipa::path(
    get,
    path = "/v1/mail-templates",
    tag = "admissions",
    security(("bearer" = [])),
    responses(
        (status = 200, description = "Templates", body = MailTemplates),
        (status = 403, description = "Missing admissions.review", body = ProblemDetails)
    )
)]
async fn list_templates(access: Access) -> Result<Json<MailTemplates>, ApiError> {
    access.require(keys::ADMISSIONS_REVIEW, &Resource::ORGANIZATION)?;
    let mut conn = access.db().acquire().await?;
    let mut templates = Vec::with_capacity(KINDS.len());
    for kind in KINDS {
        templates.push(template(&mut conn, kind).await?);
    }
    Ok(Json(MailTemplates {
        templates,
        placeholders: PLACEHOLDERS.iter().map(|p| (*p).to_owned()).collect(),
    }))
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct TemplateBody {
    pub subject: String,
    pub body: String,
}

/// Rewords one automatic email.
#[utoipa::path(
    put,
    path = "/v1/mail-templates/{kind}",
    tag = "admissions",
    security(("bearer" = [])),
    params(("kind" = String, Path, description = "Which email")),
    request_body = TemplateBody,
    responses(
        (status = 200, description = "Saved", body = MailTemplate),
        (status = 403, description = "Missing admissions.review", body = ProblemDetails),
        (status = 404, description = "No such email", body = ProblemDetails),
        (status = 422, description = "Subject 1–200 or body 1–10,000 characters", body = ProblemDetails)
    )
)]
async fn put_template(
    access: Access,
    Path(kind): Path<String>,
    Json(body): Json<TemplateBody>,
) -> Result<Json<MailTemplate>, ApiError> {
    access.require(keys::ADMISSIONS_REVIEW, &Resource::ORGANIZATION)?;
    if default_template(&kind).is_none() {
        return Err(ApiError::NotFound("No such email".into()));
    }
    let subject = body.subject.trim();
    if subject.is_empty() || subject.chars().count() > 200 || subject.contains('\n') {
        return Err(ApiError::Unprocessable(
            "The subject must be one line of 1–200 characters".into(),
        ));
    }
    let text = body.body.trim();
    if text.is_empty() || text.chars().count() > 10_000 {
        return Err(ApiError::Unprocessable(
            "The body must be 1–10,000 characters".into(),
        ));
    }
    let mut tx = access.db().begin().await?;
    sqlx::query(
        "INSERT INTO mail_templates (kind, subject, body, updated_by) VALUES ($1, $2, $3, $4) \
         ON CONFLICT (kind) DO UPDATE SET subject = $2, body = $3, updated_by = $4, \
         updated_at = now()",
    )
    .bind(&kind)
    .bind(subject)
    .bind(text)
    .bind(access.user_id())
    .execute(&mut *tx)
    .await?;
    crate::audit::record(
        &mut tx,
        access.user_id(),
        "mail_template.updated",
        "mail_template",
        &kind,
        serde_json::json!({}),
    )
    .await?;
    let saved = template(&mut tx, &kind).await?;
    tx.commit().await?;
    Ok(Json(saved))
}

/// Goes back to the built-in wording for one automatic email.
#[utoipa::path(
    delete,
    path = "/v1/mail-templates/{kind}",
    tag = "admissions",
    security(("bearer" = [])),
    params(("kind" = String, Path, description = "Which email")),
    responses(
        (status = 200, description = "Reset", body = MailTemplate),
        (status = 403, description = "Missing admissions.review", body = ProblemDetails),
        (status = 404, description = "No such email", body = ProblemDetails)
    )
)]
async fn reset_template(
    access: Access,
    Path(kind): Path<String>,
) -> Result<(StatusCode, Json<MailTemplate>), ApiError> {
    access.require(keys::ADMISSIONS_REVIEW, &Resource::ORGANIZATION)?;
    let mut conn = access.db().acquire().await?;
    let reset = template(&mut conn, &kind).await?;
    sqlx::query("DELETE FROM mail_templates WHERE kind = $1")
        .bind(&kind)
        .execute(&mut *conn)
        .await?;
    Ok((
        StatusCode::OK,
        Json(MailTemplate {
            subject: reset.default_subject.clone(),
            body: reset.default_body.clone(),
            customised: false,
            ..reset
        }),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn placeholders_are_filled_and_unknown_ones_kept() {
        let out = render(
            "Hi {{ applicant_name }}, {{program}} at {{organization}} {{nope}} {{broken",
            &[
                ("applicant_name", "Ayesha"),
                ("program", "BSCS"),
                ("organization", "LGS"),
            ],
        );
        assert_eq!(out, "Hi Ayesha, BSCS at LGS {{nope}} {{broken");
    }

    #[test]
    fn empty_placeholders_leave_no_gap() {
        let out = render("Hello,\n\n{{notes}}\n\nBye", &[("notes", "")]);
        assert_eq!(out, "Hello,\n\nBye");
    }

    #[test]
    fn every_kind_has_a_default_using_only_known_placeholders() {
        for kind in KINDS {
            let (subject, body) = default_template(kind).expect("default");
            for text in [subject, body] {
                let vars: Vec<(&str, &str)> = PLACEHOLDERS.iter().map(|p| (*p, "x")).collect();
                let out = render(text, &vars);
                assert!(!out.contains("{{"), "{kind}: {out}");
            }
        }
        assert!(default_template("nope").is_none());
    }
}
