//! Platform staff console against real Postgres and MinIO (PLAN.md §6):
//! staff sign-in, sessions and password changes; inviting and suspending a
//! colleague; the tenant list, detail, suspend and reactivate; and the
//! platform audit log. Requires Docker.

use crate::common;

use axum::Router;
use axum::body::{Body, to_bytes};
use axum::http::{Method, Request, StatusCode, header};
use common::{TestEnv, call};
use serde_json::{Value, json};
use tower::ServiceExt;
use uuid::Uuid;

const STAFF_PASSWORD: &str = "a very good staff password";

async fn insert_staff(env: &TestEnv, email: &str, display_name: &str) -> Uuid {
    let id = Uuid::now_v7();
    let password_hash = mlms_auth::hash_password(STAFF_PASSWORD).expect("hash");
    sqlx::query(
        "INSERT INTO platform_staff (id, email, display_name, password_hash) \
         VALUES ($1, $2, $3, $4)",
    )
    .bind(id)
    .bind(email)
    .bind(display_name)
    .bind(password_hash)
    .execute(&env.control)
    .await
    .expect("insert platform staff");
    id
}

async fn send(app: &Router, request: Request<Body>) -> (StatusCode, Value) {
    let response = app.clone().oneshot(request).await.expect("response");
    let status = response.status();
    let bytes = to_bytes(response.into_body(), usize::MAX)
        .await
        .expect("body");
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

async fn platform_login(env: &TestEnv, email: &str, password: &str) -> (StatusCode, Value) {
    send(
        &env.platform,
        Request::post("/v1/platform/auth/login")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(
                json!({ "email": email, "password": password }).to_string(),
            ))
            .expect("request"),
    )
    .await
}

async fn platform_call(
    env: &TestEnv,
    method: Method,
    uri: &str,
    token: Option<&str>,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let mut builder = Request::builder().method(method).uri(uri);
    if let Some(token) = token {
        builder = builder.header(header::AUTHORIZATION, format!("Bearer {token}"));
    }
    let request = match body {
        Some(body) => builder
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(body.to_string())),
        None => builder.body(Body::empty()),
    }
    .expect("request");
    send(&env.platform, request).await
}

#[tokio::test]
async fn platform_staff_console() {
    let env = TestEnv::start().await;
    insert_staff(&env, "owner@modernlms.internal", "Owner").await;

    // Wrong password fails; right password signs in.
    let (status, _) = platform_login(&env, "owner@modernlms.internal", "not it").await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let (status, tokens) = platform_login(&env, "OWNER@modernlms.internal", STAFF_PASSWORD).await;
    assert_eq!(status, StatusCode::OK, "{tokens}");
    let access = tokens["access_token"]
        .as_str()
        .expect("access token")
        .to_owned();
    let refresh = tokens["refresh_token"]
        .as_str()
        .expect("refresh token")
        .to_owned();
    assert_eq!(tokens["must_change_password"], false);

    // /v1/platform/me reflects the signed-in staff member.
    let (status, me) =
        platform_call(&env, Method::GET, "/v1/platform/me", Some(&access), None).await;
    assert_eq!(status, StatusCode::OK, "{me}");
    assert_eq!(me["email"], "owner@modernlms.internal");
    let owner_id = me["id"].as_str().expect("id").to_owned();

    // A tenant access token is never valid here, and vice versa.
    let (acme_host, tenant_token) = env.organization("acme", "owner@acme.example").await;
    let (status, _) = platform_call(
        &env,
        Method::GET,
        "/v1/platform/me",
        Some(&tenant_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);

    // Refresh rotates the token; presenting the old one again is reuse and
    // revokes the session, refusing even a once-valid new token.
    let (status, refreshed) = platform_call(
        &env,
        Method::POST,
        "/v1/platform/auth/refresh",
        None,
        Some(json!({ "refresh_token": refresh })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{refreshed}");
    let rotated_access = refreshed["access_token"]
        .as_str()
        .expect("access")
        .to_owned();
    let (status, _) = platform_call(
        &env,
        Method::POST,
        "/v1/platform/auth/refresh",
        None,
        Some(json!({ "refresh_token": refresh })),
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "reused refresh token");
    let (status, _) = platform_call(
        &env,
        Method::GET,
        "/v1/platform/me",
        Some(&rotated_access),
        None,
    )
    .await;
    assert_eq!(
        status,
        StatusCode::UNAUTHORIZED,
        "reuse revoked the whole session"
    );

    // Sign back in for the rest of the test.
    let (_, tokens) = platform_login(&env, "owner@modernlms.internal", STAFF_PASSWORD).await;
    let owner_token = tokens["access_token"].as_str().expect("access").to_owned();

    // Repeated wrong passwords lock the login name, independent of tenant lockouts.
    for _ in 0..5 {
        platform_login(&env, "owner@modernlms.internal", "nope").await;
    }
    let (status, body) = platform_login(&env, "owner@modernlms.internal", STAFF_PASSWORD).await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS, "{body}");

    // Inviting a colleague returns a temporary password that forces a change.
    let (status, created) = platform_call(
        &env,
        Method::POST,
        "/v1/platform/staff",
        Some(&owner_token),
        Some(
            json!({ "email": "reviewer@modernlms.internal", "display_name": "Reviewer", "role": "admin" }),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    let colleague_id = created["id"].as_str().expect("id").to_owned();
    let temp_password = created["temporary_password"]
        .as_str()
        .expect("temp password")
        .to_owned();

    let (status, dup) = platform_call(
        &env,
        Method::POST,
        "/v1/platform/staff",
        Some(&owner_token),
        Some(
            json!({ "email": "reviewer@modernlms.internal", "display_name": "Reviewer 2", "role": "admin" }),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{dup}");

    let (status, login) = platform_login(&env, "reviewer@modernlms.internal", &temp_password).await;
    assert_eq!(status, StatusCode::OK, "{login}");
    assert_eq!(login["must_change_password"], true);
    let colleague_token = login["access_token"].as_str().expect("access").to_owned();

    // A temporary password blocks everything except /me, change-password and
    // logout; changing it lifts the gate.
    let (status, refused) = platform_call(
        &env,
        Method::GET,
        "/v1/platform/staff",
        Some(&colleague_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{refused}");

    let (status, _) = platform_call(
        &env,
        Method::POST,
        "/v1/platform/auth/change-password",
        Some(&colleague_token),
        Some(json!({ "current_password": temp_password, "new_password": "a new long enough password" })),
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, me) = platform_call(
        &env,
        Method::GET,
        "/v1/platform/me",
        Some(&colleague_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{me}");
    assert_eq!(me["must_change_password"], false);
    let (status, _) = platform_call(
        &env,
        Method::GET,
        "/v1/platform/staff",
        Some(&colleague_token),
        None,
    )
    .await;
    assert_eq!(
        status,
        StatusCode::OK,
        "gate lifted after the password change"
    );

    // The list shows both accounts.
    let (status, list) = platform_call(
        &env,
        Method::GET,
        "/v1/platform/staff",
        Some(&owner_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{list}");
    assert_eq!(list.as_array().expect("array").len(), 2);

    // An account can't suspend itself.
    let (status, refused) = platform_call(
        &env,
        Method::PATCH,
        &format!("/v1/platform/staff/{owner_id}"),
        Some(&owner_token),
        Some(json!({ "status": "suspended" })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{refused}");

    // Suspending a colleague ends their live sessions immediately.
    let (status, _) = platform_call(
        &env,
        Method::PATCH,
        &format!("/v1/platform/staff/{colleague_id}"),
        Some(&owner_token),
        Some(json!({ "status": "suspended" })),
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, _) = platform_call(
        &env,
        Method::GET,
        "/v1/platform/me",
        Some(&colleague_token),
        None,
    )
    .await;
    assert_eq!(
        status,
        StatusCode::UNAUTHORIZED,
        "suspension revoked the session"
    );
    let (status, refused) = platform_login(
        &env,
        "reviewer@modernlms.internal",
        "a new long enough password",
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{refused}");

    // Reactivating restores sign-in.
    let (status, _) = platform_call(
        &env,
        Method::PATCH,
        &format!("/v1/platform/staff/{colleague_id}"),
        Some(&owner_token),
        Some(json!({ "status": "active" })),
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, _) = platform_login(
        &env,
        "reviewer@modernlms.internal",
        "a new long enough password",
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    // The organisation created above shows up with its resources and a
    // provisioning attempt; suspending it blocks tenant sign-in and serving.
    let (status, orgs) = platform_call(
        &env,
        Method::GET,
        "/v1/platform/organizations",
        Some(&owner_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{orgs}");
    let orgs = orgs.as_array().expect("array");
    let acme = orgs
        .iter()
        .find(|o| o["slug"] == "acme")
        .expect("acme organisation");
    assert_eq!(acme["status"], "active");
    let org_id = acme["id"].as_str().expect("id").to_owned();

    let (status, detail) = platform_call(
        &env,
        Method::GET,
        &format!("/v1/platform/organizations/{org_id}"),
        Some(&owner_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{detail}");
    assert!(detail["database_name"].as_str().is_some(), "{detail}");
    assert!(detail["bucket"].as_str().is_some(), "{detail}");
    assert_eq!(
        detail["recent_provisioning_jobs"]
            .as_array()
            .expect("jobs")
            .first()
            .expect("a job")["status"],
        "succeeded"
    );

    // Usage metering (PLAN.md §5's own "Admins see usage"): the owner
    // created during signup already counts as staff; admitting a student
    // is reflected too. Nothing has scheduled a live session or stored a
    // file, so those stay zero.
    let (status, admitted) = call(
        &env.lms,
        Method::POST,
        &acme_host,
        "/v1/students",
        Some(&tenant_token),
        Some(json!({
            "first_name": "Sana", "last_name": "Khan", "date_of_birth": "2000-01-01"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{admitted}");

    let (status, usage) = platform_call(
        &env,
        Method::GET,
        &format!("/v1/platform/organizations/{org_id}/usage"),
        Some(&owner_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{usage}");
    assert_eq!(usage["student_count"], 1, "{usage}");
    assert!(usage["staff_count"].as_i64().unwrap_or(0) >= 1, "{usage}");
    assert_eq!(usage["storage_bytes"], 0, "{usage}");
    assert_eq!(usage["live_sessions_this_month"], 0, "{usage}");

    // An unknown organisation 404s rather than failing on the tenant lookup.
    let (status, missing) = platform_call(
        &env,
        Method::GET,
        &format!("/v1/platform/organizations/{}/usage", Uuid::now_v7()),
        Some(&owner_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{missing}");

    let (status, _) = platform_call(
        &env,
        Method::POST,
        &format!("/v1/platform/organizations/{org_id}/suspend"),
        Some(&owner_token),
        Some(json!({ "reason": "non-payment" })),
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);

    // Suspending twice is refused.
    let (status, conflict) = platform_call(
        &env,
        Method::POST,
        &format!("/v1/platform/organizations/{org_id}/suspend"),
        Some(&owner_token),
        Some(json!({ "reason": "again" })),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{conflict}");

    // `resolve_host` only caches active tenants and for up to 60s (a known
    // gap in PROGRESS.md), so drive lms-api's own login endpoint would be
    // flaky here; check the control database directly instead.
    let db_status: String = sqlx::query_scalar("SELECT status FROM organizations WHERE id = $1")
        .bind(Uuid::parse_str(&org_id).expect("uuid"))
        .fetch_one(&env.control)
        .await
        .expect("status");
    assert_eq!(db_status, "suspended");

    let (status, _) = platform_call(
        &env,
        Method::POST,
        &format!("/v1/platform/organizations/{org_id}/reactivate"),
        Some(&owner_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let db_status: String = sqlx::query_scalar("SELECT status FROM organizations WHERE id = $1")
        .bind(Uuid::parse_str(&org_id).expect("uuid"))
        .fetch_one(&env.control)
        .await
        .expect("status");
    assert_eq!(db_status, "active");

    // The console's actions are all in the audit log, newest first.
    let (status, audit) = platform_call(
        &env,
        Method::GET,
        "/v1/platform/audit-log",
        Some(&owner_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{audit}");
    let actions: Vec<&str> = audit
        .as_array()
        .expect("array")
        .iter()
        .map(|entry| entry["action"].as_str().expect("action"))
        .collect();
    assert_eq!(
        actions[..4],
        [
            "organization.reactivated",
            "organization.suspended",
            "platform_staff.reactivated",
            "platform_staff.suspended",
        ]
    );
    assert!(actions.contains(&"platform_staff.created"));
    assert!(actions.contains(&"platform_staff.password_changed"));

    let (status, page) = platform_call(
        &env,
        Method::GET,
        "/v1/platform/audit-log?limit=1",
        Some(&owner_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{page}");
    assert_eq!(page.as_array().expect("array").len(), 1);

    // An unrecognised role is refused.
    let (status, bad_role) = platform_call(
        &env,
        Method::POST,
        "/v1/platform/staff",
        Some(&owner_token),
        Some(json!({ "email": "bad@modernlms.internal", "display_name": "Bad", "role": "superadmin" })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{bad_role}");

    // A `support` account can read the console but not change anything.
    let (status, support_created) = platform_call(
        &env,
        Method::POST,
        "/v1/platform/staff",
        Some(&owner_token),
        Some(
            json!({ "email": "auditor@modernlms.internal", "display_name": "Auditor", "role": "support" }),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{support_created}");
    let support_password = support_created["temporary_password"]
        .as_str()
        .expect("temp password")
        .to_owned();
    let (status, login) =
        platform_login(&env, "auditor@modernlms.internal", &support_password).await;
    assert_eq!(status, StatusCode::OK, "{login}");
    let support_token = login["access_token"].as_str().expect("access").to_owned();

    // The temporary-password gate applies to support accounts too.
    let (status, refused) = platform_call(
        &env,
        Method::GET,
        "/v1/platform/organizations",
        Some(&support_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{refused}");
    let (status, _) = platform_call(
        &env,
        Method::POST,
        "/v1/platform/auth/change-password",
        Some(&support_token),
        Some(
            json!({ "current_password": support_password, "new_password": "a support password that's long enough" }),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);

    for uri in [
        "/v1/platform/staff",
        "/v1/platform/organizations",
        "/v1/platform/audit-log",
    ] {
        let (status, body) =
            platform_call(&env, Method::GET, uri, Some(&support_token), None).await;
        assert_eq!(status, StatusCode::OK, "{uri}: {body}");
    }

    let (status, refused) = platform_call(
        &env,
        Method::POST,
        "/v1/platform/staff",
        Some(&support_token),
        Some(
            json!({ "email": "nope@modernlms.internal", "display_name": "Nope", "role": "admin" }),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{refused}");

    let (status, refused) = platform_call(
        &env,
        Method::PATCH,
        &format!("/v1/platform/staff/{owner_id}"),
        Some(&support_token),
        Some(json!({ "status": "suspended" })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{refused}");

    let (status, refused) = platform_call(
        &env,
        Method::POST,
        &format!("/v1/platform/organizations/{org_id}/suspend"),
        Some(&support_token),
        Some(json!({ "reason": "nope" })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{refused}");

    // Impersonation issues a short-lived tenant access token (no refresh
    // token), recorded in both the platform and the organisation's own audit log.
    let acme_owner_id: Uuid = sqlx::query_scalar("SELECT id FROM users WHERE email = $1")
        .bind("owner@acme.example")
        .fetch_one(&env.tenant_db(&acme_host).await)
        .await
        .expect("owner id");

    let (status, refused) = platform_call(
        &env,
        Method::POST,
        &format!("/v1/platform/organizations/{org_id}/impersonate"),
        Some(&owner_token),
        Some(json!({ "user": acme_owner_id, "reason": "" })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{refused}");

    let (status, refused) = platform_call(
        &env,
        Method::POST,
        &format!("/v1/platform/organizations/{org_id}/impersonate"),
        Some(&support_token),
        Some(json!({ "user": acme_owner_id, "reason": "checking access" })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{refused}");

    let (status, unknown_user) = platform_call(
        &env,
        Method::POST,
        &format!("/v1/platform/organizations/{org_id}/impersonate"),
        Some(&owner_token),
        Some(json!({ "user": "nobody@acme.example", "reason": "checking access" })),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{unknown_user}");

    // By id...
    let (status, impersonation) = platform_call(
        &env,
        Method::POST,
        &format!("/v1/platform/organizations/{org_id}/impersonate"),
        Some(&owner_token),
        Some(json!({ "user": acme_owner_id, "reason": "debugging a support ticket" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{impersonation}");

    // ...or by email, case-insensitively.
    let (status, impersonation) = platform_call(
        &env,
        Method::POST,
        &format!("/v1/platform/organizations/{org_id}/impersonate"),
        Some(&owner_token),
        Some(json!({ "user": "OWNER@acme.example", "reason": "debugging a support ticket" })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{impersonation}");
    assert!(
        impersonation.get("refresh_token").is_none(),
        "{impersonation}"
    );
    assert_eq!(impersonation["user"]["email"], "owner@acme.example");
    let impersonation_token = impersonation["access_token"]
        .as_str()
        .expect("access")
        .to_owned();

    let (status, me) = call(
        &env.lms,
        Method::GET,
        &acme_host,
        "/v1/me",
        Some(&impersonation_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{me}");
    assert_eq!(me["email"], "owner@acme.example");

    // Visible in the organisation's own audit log...
    let (status, tenant_audit) = call(
        &env.lms,
        Method::GET,
        &acme_host,
        "/v1/audit-log",
        Some(&tenant_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{tenant_audit}");
    let tenant_entry = tenant_audit
        .as_array()
        .expect("array")
        .iter()
        .find(|entry| entry["action"] == "user.impersonated")
        .expect("impersonation recorded in the tenant's own audit log");
    assert!(tenant_entry["actor_user_id"].is_null());
    assert_eq!(
        tenant_entry["details"]["reason"],
        "debugging a support ticket"
    );

    // ...and in the platform's own.
    let (status, platform_audit) = platform_call(
        &env,
        Method::GET,
        "/v1/platform/audit-log",
        Some(&owner_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{platform_audit}");
    assert_eq!(
        platform_audit.as_array().expect("array")[0]["action"],
        "organization.impersonated"
    );
}

#[tokio::test]
async fn migrations_dashboard_reports_tenants() {
    let env = TestEnv::start().await;
    insert_staff(&env, "owner@modernlms.internal", "Owner").await;
    let (_, tokens) = platform_login(&env, "owner@modernlms.internal", STAFF_PASSWORD).await;
    let token = tokens["access_token"].as_str().expect("token").to_owned();
    let (_host, _tenant_token) = env
        .organization("versionco", "owner@versionco.example")
        .await;
    let (_, orgs) = platform_call(
        &env,
        Method::GET,
        "/v1/platform/organizations",
        Some(&token),
        None,
    )
    .await;
    let org_id = orgs
        .as_array()
        .expect("array")
        .iter()
        .find(|o| o["slug"] == "versionco")
        .expect("versionco organisation")["id"]
        .as_str()
        .expect("id")
        .to_owned();

    // The migrations dashboard reads a cached per-tenant check that
    // `bins/workers` writes on its own schedule, not a live connection per
    // request -- so nothing shows up until a worker tick has actually run.
    let worker = workers::Worker::from_settings(&env.settings).expect("worker");
    worker.run_once().await.expect("run_once");

    // It then reports the freshly-provisioned tenant as fully migrated, and
    // the control database as fully migrated too (`TestEnv` ran every
    // migration to set itself up).
    let (status, dashboard) = platform_call(
        &env,
        Method::GET,
        "/v1/platform/migrations",
        Some(&token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{dashboard}");
    assert_eq!(
        dashboard["control"]["applied_count"],
        dashboard["control"]["known_count"]
    );
    assert!(
        dashboard["tenants_checked"].as_u64().expect("number") >= 1,
        "{dashboard}"
    );
    assert_eq!(dashboard["tenants_unreachable"], 0, "{dashboard}");
    assert!(
        !dashboard["tenants_behind"]
            .as_array()
            .expect("array")
            .iter()
            .any(|t| t["organization_id"] == org_id),
        "{dashboard}"
    );
}

#[tokio::test]
async fn support_notes_are_added_and_listed() {
    let env = TestEnv::start().await;
    insert_staff(&env, "owner@modernlms.internal", "Owner").await;
    let (_, tokens) = platform_login(&env, "owner@modernlms.internal", STAFF_PASSWORD).await;
    let token = tokens["access_token"].as_str().expect("token").to_owned();
    let (_host, _tenant_token) = env.organization("noteco", "owner@noteco.example").await;
    let (_, orgs) = platform_call(
        &env,
        Method::GET,
        "/v1/platform/organizations",
        Some(&token),
        None,
    )
    .await;
    let org_id = orgs
        .as_array()
        .expect("array")
        .iter()
        .find(|o| o["slug"] == "noteco")
        .expect("noteco organisation")["id"]
        .as_str()
        .expect("id")
        .to_owned();

    let (status, empty) = platform_call(
        &env,
        Method::GET,
        &format!("/v1/platform/organizations/{org_id}/support-notes"),
        Some(&token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{empty}");
    assert!(empty.as_array().expect("array").is_empty());

    let (status, blank) = platform_call(
        &env,
        Method::POST,
        &format!("/v1/platform/organizations/{org_id}/support-notes"),
        Some(&token),
        Some(json!({ "note": "   " })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{blank}");

    let (status, added) = platform_call(
        &env,
        Method::POST,
        &format!("/v1/platform/organizations/{org_id}/support-notes"),
        Some(&token),
        Some(json!({ "note": "Called about a billing question." })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{added}");
    assert_eq!(added["note"], "Called about a billing question.");
    assert_eq!(added["staff_name"], "Owner");

    let (status, notes) = platform_call(
        &env,
        Method::GET,
        &format!("/v1/platform/organizations/{org_id}/support-notes"),
        Some(&token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{notes}");
    assert_eq!(notes.as_array().expect("array").len(), 1);

    let (status, _) = platform_call(
        &env,
        Method::POST,
        &format!(
            "/v1/platform/organizations/{}/support-notes",
            Uuid::now_v7()
        ),
        Some(&token),
        Some(json!({ "note": "orphan" })),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}
