//! A live session's integrated IDE (alongside the live class whiteboard/
//! polls/breakout rooms): the host/co-host edits and runs code, everyone
//! who can view the session sees the same code and the latest run's
//! output, view-only. Like `live_whiteboard.rs`/`live_polls.rs`, this is
//! a plain REST resource, polled rather than pushed live — see those
//! modules' own doc comments for why.
//!
//! Running code happens in a self-hosted sandboxed executor (Piston, or
//! a compatible execute API), reached through `state.live.ide_executor_url`
//! — this backend is the only thing that ever talks to it; a browser
//! never gets that address. The HTTP contract is Piston's own documented
//! `/api/v2/execute` API, verified against a live Piston
//! (python 3.12.0, gcc 10.2.0, java 15.0.2) under Docker Compose on
//! 2026-11-16: all four languages, stdin, compile errors and exit codes.

use std::time::Duration;

use axum::Json;
use axum::extract::{Path, State};
use mlms_http_common::{ApiError, ProblemDetails};
use serde::{Deserialize, Serialize};
use sqlx::PgConnection;
use utoipa::ToSchema;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;
use uuid::Uuid;

use crate::AppState;
use crate::authz::Access;
use crate::content::can_view;
use crate::courses::section_resource;
use crate::live_sessions::{fetch_session, is_privileged};

pub fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(get_ide_document, put_ide_document))
        .routes(routes!(run_ide))
}

const MAX_SOURCE_BYTES: usize = 65_536;
/// Keeps a slow or hung compile/run from tying up the request indefinitely;
/// Piston applies its own, shorter internal timeouts on top of this.
const EXECUTE_TIMEOUT: Duration = Duration::from_secs(20);

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct IdeDocument {
    pub session_id: Uuid,
    /// `c`, `cpp`, `python` or `java`.
    pub language: String,
    pub code: String,
    pub stdin: String,
    pub last_stdout: Option<String>,
    pub last_stderr: Option<String>,
    pub last_exit_code: Option<i32>,
    pub last_run_at: Option<String>,
}

impl IdeDocument {
    fn empty(session_id: Uuid) -> Self {
        Self {
            session_id,
            language: "python".into(),
            code: String::new(),
            stdin: String::new(),
            last_stdout: None,
            last_stderr: None,
            last_exit_code: None,
            last_run_at: None,
        }
    }
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct IdeDocumentBody {
    #[schema(example = "python")]
    pub language: String,
    pub code: String,
    #[serde(default)]
    pub stdin: String,
}

fn forbidden() -> ApiError {
    ApiError::Forbidden("You don't have permission to do this".into())
}

fn validate(body: &IdeDocumentBody) -> Result<(), ApiError> {
    if !matches!(body.language.as_str(), "c" | "cpp" | "python" | "java") {
        return Err(ApiError::Unprocessable(
            "language must be c, cpp, python or java".into(),
        ));
    }
    if body.code.len() > MAX_SOURCE_BYTES || body.stdin.len() > MAX_SOURCE_BYTES {
        return Err(ApiError::Unprocessable(
            "code and stdin must each be at most 64 KiB".into(),
        ));
    }
    Ok(())
}

async fn fetch_document(
    conn: &mut PgConnection,
    session_id: Uuid,
) -> Result<IdeDocument, ApiError> {
    let row: Option<IdeDocument> = sqlx::query_as(
        "SELECT session_id, language, code, stdin, last_stdout, last_stderr, \
         last_exit_code, to_json(last_run_at) #>> '{}' AS last_run_at \
         FROM live_session_ide_documents WHERE session_id = $1",
    )
    .bind(session_id)
    .fetch_optional(&mut *conn)
    .await?;
    Ok(row.unwrap_or_else(|| IdeDocument::empty(session_id)))
}

async fn upsert_document(
    conn: &mut PgConnection,
    session_id: Uuid,
    body: &IdeDocumentBody,
    updated_by: Uuid,
) -> Result<(), ApiError> {
    sqlx::query(
        "INSERT INTO live_session_ide_documents (session_id, language, code, stdin, updated_by) \
         VALUES ($1, $2, $3, $4, $5) \
         ON CONFLICT (session_id) DO UPDATE SET \
           language = excluded.language, code = excluded.code, stdin = excluded.stdin, \
           updated_by = excluded.updated_by, updated_at = now()",
    )
    .bind(session_id)
    .bind(&body.language)
    .bind(&body.code)
    .bind(&body.stdin)
    .bind(updated_by)
    .execute(&mut *conn)
    .await?;
    Ok(())
}

#[utoipa::path(
    get,
    path = "/v1/live-sessions/{id}/ide",
    tag = "live",
    security(("bearer" = [])),
    params(("id" = Uuid, Path, description = "Live session id")),
    responses(
        (status = 200, description = "An empty document if nothing's been written yet", body = IdeDocument),
        (status = 403, description = "Not enrolled and missing live_session.host or org.structure.view", body = ProblemDetails),
        (status = 404, description = "No such live session", body = ProblemDetails)
    )
)]
async fn get_ide_document(
    access: Access,
    Path(id): Path<Uuid>,
) -> Result<Json<IdeDocument>, ApiError> {
    let mut conn = access.db().acquire().await?;
    let session = fetch_session(&mut conn, id).await?;
    if !can_view(&access, &mut conn, session.section_id).await? {
        return Err(forbidden());
    }
    Ok(Json(fetch_document(&mut conn, id).await?))
}

#[utoipa::path(
    put,
    path = "/v1/live-sessions/{id}/ide",
    tag = "live",
    security(("bearer" = [])),
    request_body = IdeDocumentBody,
    params(("id" = Uuid, Path, description = "Live session id")),
    responses(
        (status = 200, description = "Saved", body = IdeDocument),
        (status = 403, description = "Missing live_session.host and not a co-host", body = ProblemDetails),
        (status = 404, description = "No such live session", body = ProblemDetails),
        (status = 422, description = "Invalid language, or code/stdin too large", body = ProblemDetails)
    )
)]
async fn put_ide_document(
    access: Access,
    Path(id): Path<Uuid>,
    Json(body): Json<IdeDocumentBody>,
) -> Result<Json<IdeDocument>, ApiError> {
    validate(&body)?;
    let mut tx = access.db().begin().await?;
    let session = fetch_session(&mut tx, id).await?;
    let resource = section_resource(&mut tx, session.section_id).await?;
    if !is_privileged(&access, &mut tx, &resource, id).await? {
        return Err(forbidden());
    }
    upsert_document(&mut tx, id, &body, access.user_id()).await?;
    let document = fetch_document(&mut tx, id).await?;
    tx.commit().await?;
    Ok(Json(document))
}

/// Piston's own `/api/v2/execute` request shape — only the fields this
/// proxy actually sets.
#[derive(Debug, Serialize)]
struct PistonExecuteRequest {
    language: &'static str,
    /// `"*"` asks Piston for whatever version of that language it has
    /// installed, so this proxy doesn't have to track exact version
    /// strings that drift independently of this codebase.
    version: &'static str,
    files: Vec<PistonFile>,
    stdin: String,
}

#[derive(Debug, Serialize)]
struct PistonFile {
    name: &'static str,
    content: String,
}

#[derive(Debug, Deserialize)]
struct PistonExecuteResponse {
    run: PistonRunResult,
    #[serde(default)]
    compile: Option<PistonRunResult>,
}

#[derive(Debug, Deserialize)]
struct PistonRunResult {
    stdout: String,
    stderr: String,
    code: Option<i32>,
}

/// Piston's own language name and the filename its toolchain expects --
/// notably `"c++"`, not `cpp`, and Java's file must be named after its
/// public class (`Main`) for `javac`/`java` to find it. Piston's `gcc`
/// package appends `.c`/`.cpp` to every file itself before compiling, so
/// C and C++ sources go without an extension (with one, compiler messages
/// name the file `main.cpp.cpp`).
fn piston_target(language: &str) -> (&'static str, &'static str) {
    match language {
        "c" => ("c", "main"),
        "cpp" => ("c++", "main"),
        "java" => ("java", "Main.java"),
        _ => ("python", "main.py"),
    }
}

#[utoipa::path(
    post,
    path = "/v1/live-sessions/{id}/ide/run",
    tag = "live",
    security(("bearer" = [])),
    request_body = IdeDocumentBody,
    params(("id" = Uuid, Path, description = "Live session id")),
    responses(
        (status = 200, description = "Saved and executed", body = IdeDocument),
        (status = 403, description = "Missing live_session.host and not a co-host", body = ProblemDetails),
        (status = 404, description = "No such live session", body = ProblemDetails),
        (status = 422, description = "Invalid language, or code/stdin too large", body = ProblemDetails),
        (status = 503, description = "The code-execution service is unreachable", body = ProblemDetails)
    )
)]
async fn run_ide(
    State(state): State<AppState>,
    access: Access,
    Path(id): Path<Uuid>,
    Json(body): Json<IdeDocumentBody>,
) -> Result<Json<IdeDocument>, ApiError> {
    validate(&body)?;
    let mut tx = access.db().begin().await?;
    let session = fetch_session(&mut tx, id).await?;
    let resource = section_resource(&mut tx, session.section_id).await?;
    if !is_privileged(&access, &mut tx, &resource, id).await? {
        return Err(forbidden());
    }
    upsert_document(&mut tx, id, &body, access.user_id()).await?;
    tx.commit().await?;

    let (language, filename) = piston_target(&body.language);
    let client = reqwest::Client::builder()
        .timeout(EXECUTE_TIMEOUT)
        .build()
        .map_err(|err| ApiError::Internal(err.into()))?;
    let request = PistonExecuteRequest {
        language,
        version: "*",
        files: vec![PistonFile {
            name: filename,
            content: body.code.clone(),
        }],
        stdin: body.stdin.clone(),
    };
    let response = client
        .post(format!("{}/api/v2/execute", state.live.ide_executor_url))
        .json(&request)
        .send()
        .await
        .map_err(|err| {
            ApiError::Unavailable(format!("The code-execution service is unreachable: {err}"))
        })?;
    if !response.status().is_success() {
        let detail = response.text().await.unwrap_or_default();
        return Err(ApiError::Unavailable(format!(
            "The code-execution service rejected this run: {detail}"
        )));
    }
    let result: PistonExecuteResponse = response
        .json()
        .await
        .map_err(|err| ApiError::Internal(err.into()))?;

    // A compile failure (C/C++/Java) reports in `compile`, not `run` --
    // surface it as the stderr the IDE's terminal shows either way.
    let (stdout, stderr, exit_code) = match result.compile {
        Some(compile) if compile.code != Some(0) => (String::new(), compile.stderr, compile.code),
        _ => (result.run.stdout, result.run.stderr, result.run.code),
    };

    let mut conn = access.db().acquire().await?;
    sqlx::query(
        "UPDATE live_session_ide_documents \
         SET last_stdout = $2, last_stderr = $3, last_exit_code = $4, last_run_at = now() \
         WHERE session_id = $1",
    )
    .bind(id)
    .bind(&stdout)
    .bind(&stderr)
    .bind(exit_code)
    .execute(&mut *conn)
    .await?;

    Ok(Json(fetch_document(&mut conn, id).await?))
}
