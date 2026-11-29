//! Generated account identifiers and credentials (PLAN.md §8), shared by
//! staff, student and guardian accounts.
//!
//! IDs draw from `id_counters` rows incremented inside the caller's
//! transaction, so an account that fails to save leaves no gap. Usernames and
//! email addresses get a numeric suffix when the plain value is taken.

use mlms_http_common::ApiError;
use mlms_idtemplate::{Context, Inputs, Kind, Template, TemplateError};
use mlms_rbac::Resource;
use sqlx::PgConnection;
use uuid::Uuid;

pub const TEMPORARY_PASSWORD_LEN: usize = 16;
pub const MIN_PASSWORD_CHARS: usize = 12;
pub const MAX_PASSWORD_CHARS: usize = 128;
/// Largest suffix tried for a taken username or email address.
const MAX_SUFFIX: u32 = 999;
/// Attempts when a generated ID is already used (e.g. after a template change).
const MAX_ID_ATTEMPTS: usize = 20;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Subject {
    Staff,
    Student,
    Guardian,
}

impl Subject {
    pub fn parse(value: &str) -> Result<Self, ApiError> {
        match value {
            "staff" => Ok(Subject::Staff),
            "student" => Ok(Subject::Student),
            "guardian" => Ok(Subject::Guardian),
            _ => Err(ApiError::NotFound("No such account template".into())),
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Subject::Staff => "staff",
            Subject::Student => "student",
            Subject::Guardian => "guardian",
        }
    }
}

/// Stored or submitted template patterns.
#[derive(Debug, Clone)]
pub struct Patterns {
    pub id: String,
    pub username: String,
    pub email: Option<String>,
}

pub struct Templates {
    id: Template,
    username: Template,
    email: Option<Template>,
}

impl Patterns {
    pub fn parse(&self) -> Result<Templates, ApiError> {
        let parse = |kind, pattern: &str, field: &str| {
            Template::parse(kind, pattern)
                .map_err(|err| ApiError::Unprocessable(format!("{field}: {err}")))
        };
        Ok(Templates {
            id: parse(Kind::Id, &self.id, "id_pattern")?,
            username: parse(Kind::Username, &self.username, "username_pattern")?,
            email: self
                .email
                .as_deref()
                .map(|pattern| parse(Kind::Email, pattern, "email_pattern"))
                .transpose()?,
        })
    }
}

pub async fn load_patterns(
    conn: &mut PgConnection,
    subject: Subject,
) -> Result<Patterns, ApiError> {
    let (id, username, email): (String, String, Option<String>) = sqlx::query_as(
        "SELECT id_pattern, username_pattern, email_pattern FROM account_templates \
         WHERE subject = $1",
    )
    .bind(subject.as_str())
    .fetch_one(&mut *conn)
    .await?;
    Ok(Patterns {
        id,
        username,
        email,
    })
}

fn template_error(err: TemplateError) -> ApiError {
    let text = err.to_string();
    let mut chars = text.chars();
    let sentence = match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    };
    ApiError::Unprocessable(sentence)
}

/// Checks a campus and department exist and belong together. A department's
/// campus is used when no campus is given.
pub async fn resolve_units(
    conn: &mut PgConnection,
    campus_id: Option<Uuid>,
    department_id: Option<Uuid>,
) -> Result<Resource, ApiError> {
    if let Some(campus) = campus_id {
        let exists: bool =
            sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM campuses WHERE id = $1)")
                .bind(campus)
                .fetch_one(&mut *conn)
                .await?;
        if !exists {
            return Err(ApiError::Unprocessable("No such campus".into()));
        }
    }
    let Some(department) = department_id else {
        return Ok(Resource::unit(campus_id, None));
    };
    let department_campus: Option<Option<Uuid>> =
        sqlx::query_scalar("SELECT campus_id FROM departments WHERE id = $1")
            .bind(department)
            .fetch_optional(&mut *conn)
            .await?;
    let Some(department_campus) = department_campus else {
        return Err(ApiError::Unprocessable("No such department".into()));
    };
    if let (Some(campus), Some(other)) = (campus_id, department_campus)
        && campus != other
    {
        return Err(ApiError::Unprocessable(
            "The department belongs to another campus".into(),
        ));
    }
    Ok(Resource::unit(
        campus_id.or(department_campus),
        Some(department),
    ))
}

/// Where an account sits, for permission checks: its staff or student
/// placement, or the organisation for accounts without one.
pub async fn account_resource(
    conn: &mut PgConnection,
    user_id: Uuid,
) -> Result<Resource, ApiError> {
    let row: Option<(Option<Uuid>, Option<Uuid>)> = sqlx::query_as(
        "SELECT COALESCE(s.campus_id, st.campus_id), COALESCE(s.department_id, st.department_id) \
         FROM users u \
         LEFT JOIN staff s ON s.user_id = u.id \
         LEFT JOIN students st ON st.user_id = u.id \
         WHERE u.id = $1",
    )
    .bind(user_id)
    .fetch_optional(&mut *conn)
    .await?;
    let (campus, department) = row.ok_or_else(|| ApiError::NotFound("No such account".into()))?;
    Ok(Resource::unit(campus, department))
}

pub struct Person<'a> {
    pub first_name: &'a str,
    pub last_name: &'a str,
    pub campus_id: Option<Uuid>,
    pub department_id: Option<Uuid>,
    pub program_id: Option<Uuid>,
}

/// Values entered by an admin instead of generated ones.
#[derive(Debug, Default)]
pub struct Overrides<'a> {
    pub username: Option<&'a str>,
    pub email: Option<&'a str>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// Show the next values without using a sequence number.
    Preview,
    /// Take the next sequence number (inside the caller's transaction).
    Allocate,
}

#[derive(Debug)]
pub struct Generated {
    pub id: String,
    pub username: String,
    /// `None` when the template has no email pattern and none was entered.
    pub email: Option<String>,
}

pub async fn generate(
    conn: &mut PgConnection,
    subject: Subject,
    templates: &Templates,
    person: &Person<'_>,
    overrides: &Overrides<'_>,
    mode: Mode,
) -> Result<Generated, ApiError> {
    type Codes = (
        Option<String>,
        Option<String>,
        Option<String>,
        Option<String>,
        i32,
    );
    let (org, campus, department, program, year): Codes = sqlx::query_as(
        "SELECT (SELECT code FROM organization_profile), \
                (SELECT code FROM campuses WHERE id = $1), \
                (SELECT code FROM departments WHERE id = $2), \
                (SELECT code FROM programs WHERE id = $3), \
                extract(year FROM now())::int",
    )
    .bind(person.campus_id)
    .bind(person.department_id)
    .bind(person.program_id)
    .fetch_one(&mut *conn)
    .await?;
    let mut context = Context {
        org: org.as_deref(),
        campus: campus.as_deref(),
        department: department.as_deref(),
        program: program.as_deref(),
        year,
        first_name: person.first_name,
        last_name: person.last_name,
        id: None,
        username: None,
    };

    let id = generate_id(&mut *conn, subject, &templates.id, &context, mode).await?;
    context.id = Some(&id);
    let username = match overrides.username {
        Some(username) => normalise_username(username)?,
        None => generate_username(&mut *conn, &templates.username, &context).await?,
    };
    context.username = Some(&username);
    let email = match (overrides.email, &templates.email) {
        (Some(email), _) => Some(normalise_email(email)?),
        (None, Some(template)) => Some(generate_email(&mut *conn, template, &context).await?),
        (None, None) => None,
    };
    Ok(Generated {
        id,
        username,
        email,
    })
}

async fn generate_id(
    conn: &mut PgConnection,
    subject: Subject,
    template: &Template,
    context: &Context<'_>,
    mode: Mode,
) -> Result<String, ApiError> {
    let key = template
        .sequence_key(context)
        .map_err(template_error)?
        .map(|key| format!("{}:{key}", subject.as_str()));
    for _ in 0..MAX_ID_ATTEMPTS {
        let sequence = match (&key, mode) {
            (None, _) => None,
            (Some(key), Mode::Preview) => Some(peek_counter(&mut *conn, key).await?),
            (Some(key), Mode::Allocate) => Some(next_counter(&mut *conn, key).await?),
        };
        let inputs = Inputs {
            sequence,
            suffix: None,
            random: mlms_secrets::generate_password(template.random_len()),
        };
        let id = template.render(context, &inputs).map_err(template_error)?;
        if mode == Mode::Preview || !id_taken(&mut *conn, subject, &id).await? {
            return Ok(id);
        }
    }
    Err(ApiError::Conflict(
        "Couldn't generate an unused ID; check the ID template".into(),
    ))
}

/// Increments the counter; the row stays locked until the transaction ends.
async fn next_counter(conn: &mut PgConnection, key: &str) -> Result<u64, ApiError> {
    let value: i64 = sqlx::query_scalar(
        "INSERT INTO id_counters (key, value) VALUES ($1, 1) \
         ON CONFLICT (key) DO UPDATE SET value = id_counters.value + 1, updated_at = now() \
         RETURNING value",
    )
    .bind(key)
    .fetch_one(&mut *conn)
    .await?;
    u64::try_from(value).map_err(|err| ApiError::Internal(err.into()))
}

async fn peek_counter(conn: &mut PgConnection, key: &str) -> Result<u64, ApiError> {
    let value: Option<i64> = sqlx::query_scalar("SELECT value FROM id_counters WHERE key = $1")
        .bind(key)
        .fetch_optional(&mut *conn)
        .await?;
    Ok(value.map_or(1, |value| u64::try_from(value).unwrap_or(0) + 1))
}

async fn id_taken(conn: &mut PgConnection, subject: Subject, id: &str) -> Result<bool, ApiError> {
    Ok(match subject {
        Subject::Staff => {
            sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM staff WHERE staff_id = $1)")
                .bind(id)
                .fetch_one(&mut *conn)
                .await?
        }
        Subject::Student => {
            sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM students WHERE student_id = $1)")
                .bind(id)
                .fetch_one(&mut *conn)
                .await?
        }
        Subject::Guardian => {
            sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM guardians WHERE guardian_id = $1)")
                .bind(id)
                .fetch_one(&mut *conn)
                .await?
        }
    })
}

async fn generate_username(
    conn: &mut PgConnection,
    template: &Template,
    context: &Context<'_>,
) -> Result<String, ApiError> {
    let random = mlms_secrets::generate_password(template.random_len());
    let mut suffix = None;
    loop {
        let inputs = Inputs {
            sequence: None,
            suffix,
            random: random.clone(),
        };
        let username = template.render(context, &inputs).map_err(template_error)?;
        let taken: bool =
            sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM users WHERE username = $1)")
                .bind(&username)
                .fetch_one(&mut *conn)
                .await?;
        if !taken {
            return Ok(username);
        }
        suffix = Some(next_suffix(suffix)?);
    }
}

async fn generate_email(
    conn: &mut PgConnection,
    template: &Template,
    context: &Context<'_>,
) -> Result<String, ApiError> {
    let random = mlms_secrets::generate_password(template.random_len());
    let mut suffix = None;
    loop {
        let inputs = Inputs {
            sequence: None,
            suffix,
            random: random.clone(),
        };
        let email = template.render(context, &inputs).map_err(template_error)?;
        let taken: bool =
            sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM users WHERE lower(email) = $1)")
                .bind(&email)
                .fetch_one(&mut *conn)
                .await?;
        if !taken {
            return Ok(email);
        }
        suffix = Some(next_suffix(suffix)?);
    }
}

fn next_suffix(current: Option<u32>) -> Result<u32, ApiError> {
    let next = current.map_or(2, |n| n + 1);
    if next > MAX_SUFFIX {
        return Err(ApiError::Conflict(
            "Too many accounts share this name; enter a username".into(),
        ));
    }
    Ok(next)
}

pub fn normalise_names(first: &str, last: &str) -> Result<(String, String), ApiError> {
    let (first, last) = (first.trim(), last.trim());
    if first.is_empty() || first.chars().count() > 100 || last.chars().count() > 100 {
        return Err(ApiError::Unprocessable(
            "First names must be 1–100 characters and last names at most 100".into(),
        ));
    }
    Ok((first.to_owned(), last.to_owned()))
}

pub fn normalise_username(value: &str) -> Result<String, ApiError> {
    let username = value.trim().to_ascii_lowercase();
    let valid = (3..=64).contains(&username.len())
        && username.starts_with(|c: char| c.is_ascii_alphanumeric())
        && username.bytes().all(|b| {
            b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'.' | b'-' | b'_')
        });
    if valid {
        Ok(username)
    } else {
        Err(ApiError::Unprocessable(
            "Usernames use 3–64 letters, digits, dots, hyphens and underscores, starting with a letter or digit".into(),
        ))
    }
}

/// Syntax check only, as at signup.
pub fn normalise_email(value: &str) -> Result<String, ApiError> {
    let email = value.trim().to_ascii_lowercase();
    let plausible = email.split_once('@').is_some_and(|(local, domain)| {
        email.len() <= 254
            && !local.is_empty()
            && !domain.contains('@')
            && domain.contains('.')
            && !domain.starts_with('.')
            && !domain.ends_with('.')
            && !email.chars().any(char::is_whitespace)
    });
    if plausible {
        Ok(email)
    } else {
        Err(ApiError::Unprocessable(
            "Enter a valid email address".into(),
        ))
    }
}

/// Maps unique violations on account columns to a 409 with a useful message.
pub fn account_conflict(err: sqlx::Error) -> ApiError {
    match &err {
        sqlx::Error::Database(db) if db.is_unique_violation() => ApiError::Conflict(
            match db.constraint() {
                Some("users_email_key") => "An account with this email address already exists",
                Some("users_username_key") => "This username is taken",
                Some("staff_staff_id_key") => "This staff ID is already used",
                Some("students_student_id_key") => "This student ID is already used",
                Some("guardians_guardian_id_key") => "This guardian ID is already used",
                _ => "This account conflicts with an existing one",
            }
            .into(),
        ),
        _ => err.into(),
    }
}

pub fn check_new_password(password: &str) -> Result<(), ApiError> {
    if (MIN_PASSWORD_CHARS..=MAX_PASSWORD_CHARS).contains(&password.chars().count()) {
        Ok(())
    } else {
        Err(ApiError::Unprocessable(
            "Passwords must be 12–128 characters".into(),
        ))
    }
}

pub fn temporary_password() -> String {
    mlms_secrets::generate_password(TEMPORARY_PASSWORD_LEN)
}

/// Argon2 is deliberately expensive; keep it off the async executor.
pub async fn hash_password(password: String) -> Result<String, ApiError> {
    tokio::task::spawn_blocking(move || mlms_auth::hash_password(&password))
        .await
        .map_err(anyhow::Error::from)?
        .map_err(|err| ApiError::Internal(anyhow::anyhow!("hashing a password: {err:?}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn usernames_and_emails_are_normalised() {
        assert_eq!(normalise_username(" Ali.R ").expect("valid"), "ali.r");
        for invalid in ["ab", ".ali", "ali raza", "ali@ghs", "علی"] {
            assert!(normalise_username(invalid).is_err(), "{invalid}");
        }
        assert_eq!(
            normalise_email(" Sara@GHS.edu.pk").expect("valid"),
            "sara@ghs.edu.pk"
        );
        assert!(normalise_email("sara@localhost").is_err());
        assert!(normalise_names(" ", "Khan").is_err());
        assert_eq!(
            normalise_names(" Muhammad ", "").expect("valid"),
            ("Muhammad".to_owned(), String::new())
        );
    }
}
