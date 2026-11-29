---
sidebar_position: 7
title: Adding an endpoint
---

# Adding an endpoint, end to end

This recipe is grounded in the actual conventions used across `lms-api`'s ~50 route modules and `platform-api`'s route modules. Pick an existing module close to what you're building (e.g. `library.rs` for a straightforward CRUD resource, `mail_domains.rs` for something with an external verification step) and follow its shape.

## 1. Pick or create the route module

Each domain area is one file under `backend/bins/lms-api/src/` (or `backend/bins/platform-api/src/` for control-plane endpoints) — `courses.rs`, `library.rs`, `mail_domains.rs`, and so on. A new, unrelated capability gets its own file; an extension of an existing one (e.g. a new lesson-related endpoint) goes in the matching existing file (`content.rs`).

## 2. Write the migration first

If the endpoint needs new tables/columns, write the migration before the handler — see [Migrations](./migrations). Decide control vs. tenant database based on whether the data is platform-wide or belongs to one organisation.

## 3. Define the handler

Every handler is documented with a `#[utoipa::path(...)]` macro, which is also what generates the OpenAPI spec served at `/openapi.json` and the interactive docs at `/docs`:

```rust
/// One-line summary that shows up in the API reference.
#[utoipa::path(
    post,
    path = "/v1/library/items",
    tag = "library",
    request_body = CreateLibraryItemRequest,
    responses(
        (status = 201, description = "Created", body = LibraryItem),
        (status = 403, description = "Missing library.manage", body = ProblemDetails),
        (status = 422, description = "Validation error", body = ProblemDetails),
    )
)]
async fn create_library_item(
    State(state): State<AppState>,
    access: Access,
    Json(body): Json<CreateLibraryItemRequest>,
) -> Result<(StatusCode, Json<LibraryItem>), ApiError> {
    access.require(keys::LIBRARY_MANAGE, &Resource::ORGANIZATION)?;
    // validate body, run the query, return the result
    Ok((StatusCode::CREATED, Json(created)))
}
```

Conventions to match:

- **Permission check first, before touching the database** — `access.require(...)` or `access.require_anywhere(...)` (see [Auth & RBAC](./auth-and-rbac)).
- **Validate input** with small, named helper functions (e.g. `normalise_title`, `normalise_code`) that return `Result<T, ApiError>` — don't inline ad-hoc validation in the handler body.
- **Return `ApiError`**, not a raw error type — `ApiError::NotFound`, `ApiError::Unprocessable`, `ApiError::Conflict`, `ApiError::Forbidden` map to the right HTTP status and an RFC 7807 `ProblemDetails` body automatically.
- Use `sqlx::query`/`query_as`/`query_scalar` with bound parameters (`$1`, `$2`, …) — never string-interpolated SQL.
- For a multi-step write, open a transaction (`state.control.begin()` or the tenant pool's equivalent) and commit only once every step has succeeded.

## 4. Register the route

Each module exposes a `routes()` function returning an `OpenApiRouter`, assembled into the service's router in `lib.rs`:

```rust
pub fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(get_mail_domain, add_mail_domain, delete_mail_domain))
        .routes(routes!(verify_mail_domain))
}
```

Group related handlers in one `routes!(...)` call where it reads naturally; it has no effect on routing, only on how the module reads.

## 5. Write the end-to-end test

Every route module has a matching `backend/bins/lms-api/tests/it/<module>.rs`, declared as a `mod` in `tests/it/main.rs` (all integration tests build as one binary). Each test spins up its own environment (`TestEnv::start()`: a fresh control database on the shared Postgres, RustFS and NATS containers, plus the full app) and drives it through HTTP calls, asserting on status codes and JSON bodies. Run one module with `cargo test -p lms-api --test it library`:

```rust
#[tokio::test]
async fn librarians_can_issue_and_return_items() {
    let env = TestEnv::start().await;
    let (host, owner) = env.organization("hps", "owner@hps.edu.pk").await;

    let (status, item) = send(Method::POST, "/v1/library/items", &owner, Some(json!({
        "title": "Introduction to Algorithms", "isbn": "9780262046305", "copies": 2,
    }))).await;
    assert_eq!(status, StatusCode::CREATED, "{item}");

    // ... issue, return, assert the loan history ...
}
```

Cover: the happy path, a 403 for a caller missing the permission, and a 404/409/422 for the obvious bad-input and conflict cases.

## 6. Document it for the API reference

The `#[utoipa::path]` macro from step 3 is itself the API reference source — it's picked up automatically into `/openapi.json`. Make sure the `responses(...)` block lists every status code the handler can actually return, with a description written for someone calling the API, not for someone reading the Rust source.

## 7. Checklist

- [ ] Migration written (control or tenant, as appropriate) and named with a fresh timestamp
- [ ] Handler checks permissions before doing anything else
- [ ] Input validated via named helpers returning `ApiError`
- [ ] SQL uses bound parameters; multi-step writes are transactional
- [ ] `#[utoipa::path]` documents every response status the handler returns
- [ ] Route registered via `routes!(...)` in the module's `routes()`
- [ ] End-to-end test covers the happy path, a permission failure, and the obvious bad-input/conflict cases
