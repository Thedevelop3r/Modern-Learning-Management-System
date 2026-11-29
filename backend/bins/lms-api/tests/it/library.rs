//! Library (PLAN.md §6): a catalogue of books and
//! digital resources, with a book's copies issued to and returned by
//! students -- against a real database, see `common::TestEnv`.

use crate::common;

use axum::http::{Method, StatusCode};
use common::{PASSWORD, TestEnv, call};
use serde_json::{Value, json};

fn text(value: &Value) -> String {
    value.as_str().expect("string").to_owned()
}

#[tokio::test]
async fn a_book_is_catalogued_issued_and_returned() {
    let env = TestEnv::start().await;
    let (host, owner) = env.organization("lib", "owner@lib.edu.pk").await;
    let lms = &env.lms;
    let send = |method: Method, uri: &str, token: &str, body: Option<Value>| {
        let (host, uri, token) = (host.clone(), uri.to_owned(), token.to_owned());
        async move { call(lms, method, &host, &uri, Some(&token), body).await }
    };

    // A librarian, with `library.manage`.
    let (status, librarian) = send(
        Method::POST,
        "/v1/staff",
        &owner,
        Some(json!({
            "first_name": "Layla", "last_name": "Rehman",
            "email": "layla.librarian@lib.edu.pk", "roles": [{"role": "librarian"}]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{librarian}");
    let librarian_temp = text(&librarian["temporary_password"]);
    let (status, session) = call(
        lms,
        Method::POST,
        &host,
        "/v1/auth/login",
        None,
        Some(json!({"login": "layla.librarian@lib.edu.pk", "password": librarian_temp})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{session}");
    let librarian_temp_token = text(&session["access_token"]);
    let (status, _) = call(
        lms,
        Method::POST,
        &host,
        "/v1/auth/change-password",
        Some(&librarian_temp_token),
        Some(json!({"current_password": librarian_temp, "new_password": PASSWORD})),
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let librarian_token = env.login(&host, "layla.librarian@lib.edu.pk").await;

    // A teacher, with no library permission at all.
    let (status, teacher) = send(
        Method::POST,
        "/v1/staff",
        &owner,
        Some(json!({
            "first_name": "Tariq", "last_name": "Aziz",
            "email": "tariq.teacher@lib.edu.pk", "roles": [{"role": "teacher"}]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{teacher}");
    let teacher_temp = text(&teacher["temporary_password"]);
    let (status, session) = call(
        lms,
        Method::POST,
        &host,
        "/v1/auth/login",
        None,
        Some(json!({"login": "tariq.teacher@lib.edu.pk", "password": teacher_temp})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{session}");
    let teacher_temp_token = text(&session["access_token"]);
    let (status, _) = call(
        lms,
        Method::POST,
        &host,
        "/v1/auth/change-password",
        Some(&teacher_temp_token),
        Some(json!({"current_password": teacher_temp, "new_password": PASSWORD})),
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let teacher_token = env.login(&host, "tariq.teacher@lib.edu.pk").await;

    // Validation before anything real is created.
    let (status, bad_copies) = send(
        Method::POST,
        "/v1/library/items",
        &librarian_token,
        Some(json!({"title": "Bad copies", "kind": "book", "total_copies": -1})),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{bad_copies}");
    let (status, bad_digital) = send(
        Method::POST,
        "/v1/library/items",
        &librarian_token,
        Some(json!({"title": "No URL", "kind": "digital"})),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{bad_digital}");

    // A teacher without library.manage can't add to the catalogue.
    let (status, refused) = send(
        Method::POST,
        "/v1/library/items",
        &teacher_token,
        Some(json!({"title": "The Great Gatsby", "kind": "book", "total_copies": 2})),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{refused}");

    // The librarian catalogues a book with two copies, and a digital resource.
    let (status, book) = send(
        Method::POST,
        "/v1/library/items",
        &librarian_token,
        Some(json!({
            "title": "The Great Gatsby", "author": "F. Scott Fitzgerald",
            "kind": "book", "total_copies": 2
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{book}");
    let book_id = text(&book["id"]);
    assert_eq!(book["available_copies"], 2);

    let (status, digital) = send(
        Method::POST,
        "/v1/library/items",
        &librarian_token,
        Some(json!({
            "title": "Science Weekly", "kind": "digital",
            "digital_url": "https://example.com/science-weekly"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{digital}");
    let digital_id = text(&digital["id"]);

    // Anyone signed in can browse the catalogue, no library.manage needed.
    let (status, catalogue) = send(Method::GET, "/v1/library/items", &teacher_token, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(catalogue.as_array().expect("array").len(), 2);
    let (status, filtered) = send(
        Method::GET,
        "/v1/library/items?q=gatsby",
        &teacher_token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(filtered.as_array().expect("array").len(), 1);

    // A digital resource has no copies to issue.
    let (status, refused) = send(
        Method::POST,
        &format!("/v1/library/items/{digital_id}/issue"),
        &librarian_token,
        Some(json!({"student_user_id": "00000000-0000-0000-0000-000000000000"})),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{refused}");

    // A student to issue the book to.
    let (status, zara) = send(
        Method::POST,
        "/v1/students",
        &owner,
        Some(json!({"first_name": "Zara", "last_name": "Khan"})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{zara}");
    let zara_id = text(&zara["student"]["user_id"]);
    let zara_temp = text(&zara["temporary_password"]);
    let (status, session) = call(
        lms,
        Method::POST,
        &host,
        "/v1/auth/login",
        None,
        Some(json!({"login": "zara.khan", "password": zara_temp})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{session}");
    let zara_temp_token = text(&session["access_token"]);
    let (status, _) = call(
        lms,
        Method::POST,
        &host,
        "/v1/auth/change-password",
        Some(&zara_temp_token),
        Some(json!({"current_password": zara_temp, "new_password": PASSWORD})),
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let zara_token = env.login(&host, "zara.khan").await;

    // A teacher without library.manage can't issue either.
    let (status, refused) = send(
        Method::POST,
        &format!("/v1/library/items/{book_id}/issue"),
        &teacher_token,
        Some(json!({"student_user_id": zara_id})),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{refused}");

    // First copy issued: available drops to 1.
    let (status, loan1) = send(
        Method::POST,
        &format!("/v1/library/items/{book_id}/issue"),
        &librarian_token,
        Some(json!({"student_user_id": zara_id})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{loan1}");
    let loan1_id = text(&loan1["id"]);
    assert_eq!(loan1["item_title"], "The Great Gatsby");
    assert_eq!(loan1["student_display_name"], "Zara Khan");
    assert_eq!(loan1["returned_at"], Value::Null);

    // Second copy issued: available drops to 0.
    let (status, loan2) = send(
        Method::POST,
        &format!("/v1/library/items/{book_id}/issue"),
        &librarian_token,
        Some(json!({"student_user_id": zara_id, "due_at": "2026-12-01"})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{loan2}");
    assert_eq!(loan2["due_at"], "2026-12-01");

    // A third copy: none left.
    let (status, refused) = send(
        Method::POST,
        &format!("/v1/library/items/{book_id}/issue"),
        &librarian_token,
        Some(json!({"student_user_id": zara_id})),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{refused}");

    // Zara sees both her own loans; the librarian (not a student) 404s
    // trying to read "their own" loans.
    let (status, zara_loans) = send(Method::GET, "/v1/me/library/loans", &zara_token, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(zara_loans.as_array().expect("array").len(), 2);
    let (status, refused) = send(Method::GET, "/v1/me/library/loans", &librarian_token, None).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{refused}");

    // The open-loans view shows both, and each is not overdue (issued
    // just now with a future or default due date).
    let (status, open_loans) = send(
        Method::GET,
        "/v1/library/loans?status=open",
        &librarian_token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let open_loans = open_loans.as_array().expect("array");
    assert_eq!(open_loans.len(), 2, "{open_loans:?}");
    assert!(open_loans.iter().all(|l| l["overdue"] == false));

    // Returning the first loan frees up a copy.
    let (status, returned) = send(
        Method::POST,
        &format!("/v1/library/loans/{loan1_id}/return"),
        &librarian_token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{returned}");
    assert!(returned["returned_at"].is_string());
    let (status, item) = send(Method::GET, "/v1/library/items?q=gatsby", &owner, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(item.as_array().expect("array")[0]["available_copies"], 1);

    // Returning it again 409s.
    let (status, refused) = send(
        Method::POST,
        &format!("/v1/library/loans/{loan1_id}/return"),
        &librarian_token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{refused}");

    // Now only one loan is still open.
    let (status, open_loans) = send(
        Method::GET,
        "/v1/library/loans?status=open",
        &librarian_token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(open_loans.as_array().expect("array").len(), 1);

    // The librarian edits the book's title and total copies down to what's
    // still on loan (one), which is the floor allowed.
    let (status, updated) = send(
        Method::PATCH,
        &format!("/v1/library/items/{book_id}"),
        &librarian_token,
        Some(json!({
            "title": "The Great Gatsby (Centennial Edition)",
            "total_copies": 1
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{updated}");
    assert_eq!(updated["total_copies"], 1);
    assert_eq!(updated["available_copies"], 0);
    let (status, refused) = send(
        Method::PATCH,
        &format!("/v1/library/items/{book_id}"),
        &librarian_token,
        Some(json!({"title": "The Great Gatsby", "total_copies": 0})),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{refused}");

    // Deleting the digital resource removes it from the catalogue.
    let (status, _) = send(
        Method::DELETE,
        &format!("/v1/library/items/{digital_id}"),
        &librarian_token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, catalogue) = send(Method::GET, "/v1/library/items", &owner, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(catalogue.as_array().expect("array").len(), 1);
}
