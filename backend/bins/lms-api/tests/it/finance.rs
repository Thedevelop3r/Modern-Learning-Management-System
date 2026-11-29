//! Finance: fee structures, invoices, mark-paid/waive, defaulter lists and
//! self-service fee status, against real Postgres, MinIO and NATS.
//! Requires Docker.

use crate::common;

use axum::http::{Method, StatusCode};
use common::{TestEnv, call};
use serde_json::{Value, json};
use uuid::Uuid;

fn text(value: &Value) -> String {
    value.as_str().expect("string").to_owned()
}

/// A well-shaped UUID nothing in the test will ever create, for 404 checks.
const MISSING: &str = "00000000-0000-7000-8000-000000000000";

#[tokio::test]
async fn fee_structures_invoices_and_defaulters() {
    let env = TestEnv::start().await;
    let (host, owner) = env.organization("fin1", "owner@fin1.edu.pk").await;
    let db = env.tenant_db(&host).await;
    let lms = &env.lms;
    let send = |method: Method, uri: &str, token: &str, body: Option<Value>| {
        let (host, uri, token) = (host.clone(), uri.to_owned(), token.to_owned());
        async move { call(lms, method, &host, &uri, Some(&token), body).await }
    };
    let user_id = |email: &'static str| {
        let db = db.clone();
        async move {
            sqlx::query_scalar::<_, Uuid>("SELECT id FROM users WHERE email = $1")
                .bind(email)
                .fetch_one(&db)
                .await
                .expect("user id")
        }
    };

    // Two departments, so resource scoping actually has something to bite on.
    let (_, sci) = send(
        Method::POST,
        "/v1/departments",
        &owner,
        Some(json!({"code": "SCI", "name": "Sciences"})),
    )
    .await;
    let sci_id = text(&sci["id"]);
    let (_, arts) = send(
        Method::POST,
        "/v1/departments",
        &owner,
        Some(json!({"code": "ART", "name": "Arts"})),
    )
    .await;
    let arts_id = text(&arts["id"]);

    let (_, program) = send(
        Method::POST,
        "/v1/programs",
        &owner,
        Some(json!({"code": "BSCS", "name": "BS CS", "department_id": sci_id})),
    )
    .await;
    let program_id = text(&program["id"]);
    let (_, arts_program) = send(
        Method::POST,
        "/v1/programs",
        &owner,
        Some(json!({"code": "BAENG", "name": "BA English", "department_id": arts_id})),
    )
    .await;
    let arts_program_id = text(&arts_program["id"]);

    let (_, year) = send(
        Method::POST,
        "/v1/academic-years",
        &owner,
        Some(json!({
            "name": "2026-27", "starts_on": "2026-08-01", "ends_on": "2027-06-30", "is_current": true
        })),
    )
    .await;
    let year_id = text(&year["id"]);
    let (_, term) = send(
        Method::POST,
        &format!("/v1/academic-years/{year_id}/terms"),
        &owner,
        Some(json!({"name": "Fall", "starts_on": "2026-08-01", "ends_on": "2026-12-15"})),
    )
    .await;
    let term_id = text(&term["id"]);

    // A no-permission user can't manage finance at all.
    let nobody = env
        .user_with_role(&host, "librarian@fin1.edu.pk", "Librarian", "librarian")
        .await;
    let (status, _) = send(
        Method::POST,
        "/v1/fee-structures",
        &nobody,
        Some(json!({
            "program_id": program_id, "term_id": term_id, "category": "Tuition",
            "amount": 50000.0, "due_on": "2026-09-01"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = send(Method::GET, "/v1/fee-structures", &nobody, None).await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    // Validation: blank category, non-positive amount, over-precise amount, malformed date.
    for (field, body) in [
        (
            "category",
            json!({"program_id": program_id, "term_id": term_id, "category": "  ", "amount": 50000.0, "due_on": "2026-09-01"}),
        ),
        (
            "amount",
            json!({"program_id": program_id, "term_id": term_id, "category": "Tuition", "amount": -1.0, "due_on": "2026-09-01"}),
        ),
        (
            "amount precision",
            json!({"program_id": program_id, "term_id": term_id, "category": "Tuition", "amount": 50000.005, "due_on": "2026-09-01"}),
        ),
        (
            "due_on",
            json!({"program_id": program_id, "term_id": term_id, "category": "Tuition", "amount": 50000.0, "due_on": "01-09-2026"}),
        ),
    ] {
        let (status, body_out) = send(Method::POST, "/v1/fee-structures", &owner, Some(body)).await;
        assert_eq!(
            status,
            StatusCode::UNPROCESSABLE_ENTITY,
            "{field}: {body_out}"
        );
    }

    // No such program or term.
    let (status, _) = send(
        Method::POST,
        "/v1/fee-structures",
        &owner,
        Some(json!({
            "program_id": MISSING, "term_id": term_id, "category": "Tuition",
            "amount": 50000.0, "due_on": "2026-09-01"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = send(
        Method::POST,
        "/v1/fee-structures",
        &owner,
        Some(json!({
            "program_id": program_id, "term_id": MISSING, "category": "Tuition",
            "amount": 50000.0, "due_on": "2026-09-01"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // Finance officers scoped to one department each.
    let sci_officer = env
        .user_with_role(&host, "sci-fin@fin1.edu.pk", "Sci Finance", "librarian")
        .await;
    let sci_officer_id = user_id("sci-fin@fin1.edu.pk").await;
    let (status, _) = send(
        Method::POST,
        &format!("/v1/users/{sci_officer_id}/roles"),
        &owner,
        Some(json!({"role": "finance_officer", "scope_type": "department", "scope_id": sci_id})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let arts_officer = env
        .user_with_role(&host, "arts-fin@fin1.edu.pk", "Arts Finance", "librarian")
        .await;
    let arts_officer_id = user_id("arts-fin@fin1.edu.pk").await;
    let (status, _) = send(
        Method::POST,
        &format!("/v1/users/{arts_officer_id}/roles"),
        &owner,
        Some(json!({"role": "finance_officer", "scope_type": "department", "scope_id": arts_id})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);

    // Arts' finance officer can't touch a Sciences-program structure.
    let (status, _) = send(
        Method::POST,
        "/v1/fee-structures",
        &arts_officer,
        Some(json!({
            "program_id": program_id, "term_id": term_id, "category": "Tuition",
            "amount": 50000.0, "due_on": "2026-09-01"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    // Nor can they create an organisation-wide one -- that needs the
    // permission at the organisation, not just at their one department.
    let (status, _) = send(
        Method::POST,
        "/v1/fee-structures",
        &arts_officer,
        Some(json!({"term_id": term_id, "category": "Library Fee", "amount": 500.0, "due_on": "2026-09-15"})),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    // Sciences' finance officer creates the Sciences program's Tuition structure.
    let (status, structure) = send(
        Method::POST,
        "/v1/fee-structures",
        &sci_officer,
        Some(json!({
            "program_id": program_id, "term_id": term_id, "category": "Tuition",
            "amount": 50000.0, "due_on": "2026-09-01"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{structure}");
    let structure_id = text(&structure["id"]);
    assert_eq!(structure["amount"], 50000.0);
    assert_eq!(structure["program_id"], program_id);

    // The owner creates an organisation-wide structure.
    let (status, org_structure) = send(
        Method::POST,
        "/v1/fee-structures",
        &owner,
        Some(json!({"term_id": term_id, "category": "Library Fee", "amount": 500.0, "due_on": "2026-09-15"})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{org_structure}");
    let org_structure_id = text(&org_structure["id"]);
    assert!(org_structure["program_id"].is_null());

    // Listing (unfiltered) needs finance.manage anywhere -- both officers
    // qualify (each holds it somewhere), even though the report itself
    // isn't filtered down to their one department.
    let (status, all) = send(Method::GET, "/v1/fee-structures", &owner, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(all.as_array().expect("array").len(), 2);
    let (status, filtered) = send(
        Method::GET,
        &format!("/v1/fee-structures?program_id={program_id}"),
        &sci_officer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let filtered = filtered.as_array().expect("array");
    assert_eq!(filtered.len(), 1);
    assert_eq!(filtered[0]["id"], structure_id);

    // Sciences' officer updates their own structure.
    let (status, updated) = send(
        Method::PATCH,
        &format!("/v1/fee-structures/{structure_id}"),
        &sci_officer,
        Some(json!({
            "program_id": program_id, "term_id": term_id, "category": "Tuition",
            "amount": 55000.0, "due_on": "2026-09-01"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{updated}");
    assert_eq!(updated["amount"], 55000.0);

    // But they can't move it out to organisation-wide -- that needs the
    // permission at the *new* resource too, not just the old one. The
    // structure itself is untouched by the rejected attempt.
    let (status, _) = send(
        Method::PATCH,
        &format!("/v1/fee-structures/{structure_id}"),
        &sci_officer,
        Some(json!({"term_id": term_id, "category": "Tuition", "amount": 60000.0, "due_on": "2026-09-01"})),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, unchanged) = send(
        Method::GET,
        &format!("/v1/fee-structures?term_id={term_id}"),
        &owner,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let unchanged = unchanged
        .as_array()
        .expect("array")
        .iter()
        .find(|s| s["id"] == structure_id)
        .expect("structure still there");
    assert_eq!(unchanged["amount"], 55000.0);

    // Arts' officer can't delete a Sciences structure; the owner can delete
    // the organisation-wide one they no longer need.
    let (status, _) = send(
        Method::DELETE,
        &format!("/v1/fee-structures/{structure_id}"),
        &arts_officer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = send(
        Method::DELETE,
        &format!("/v1/fee-structures/{org_structure_id}"),
        &owner,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);

    // Admit students: two in BSCS (Sciences), one in BAENG (Arts).
    let admit = |email: &'static str, first: &'static str, program_id: String| {
        let owner = owner.clone();
        async move {
            let (status, admitted) = send(
                Method::POST,
                "/v1/students",
                &owner,
                Some(json!({
                    "first_name": first, "last_name": "Student", "date_of_birth": "2005-01-01",
                    "program_id": program_id, "email": email
                })),
            )
            .await;
            assert_eq!(status, StatusCode::CREATED, "{admitted}");
            (
                text(&admitted["student"]["user_id"]),
                text(&admitted["temporary_password"]),
            )
        }
    };
    let (student1_id, student1_temp) =
        admit("student1@fin1.edu.pk", "One", program_id.clone()).await;
    let (student2_id, _student2_temp) =
        admit("student2@fin1.edu.pk", "Two", program_id.clone()).await;
    let (student3_id, _student3_temp) =
        admit("student3@fin1.edu.pk", "Three", arts_program_id.clone()).await;

    let (status, login) = call(
        lms,
        Method::POST,
        &host,
        "/v1/auth/login",
        None,
        Some(json!({"login": "student1@fin1.edu.pk", "password": student1_temp})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{login}");
    let student1_temp_token = text(&login["access_token"]);
    let (status, _) = call(
        lms,
        Method::POST,
        &host,
        "/v1/auth/change-password",
        Some(&student1_temp_token),
        Some(json!({"current_password": student1_temp, "new_password": "correct horse battery staple"})),
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let student1_token = env.login(&host, "student1@fin1.edu.pk").await;

    // Bulk-generate invoices from the Sciences Tuition structure: only the
    // two BSCS students are billed, not the BAENG one.
    let (status, generated) = send(
        Method::POST,
        &format!("/v1/fee-structures/{structure_id}/generate-invoices"),
        &sci_officer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{generated}");
    let created = generated["created"].as_array().expect("array");
    assert_eq!(created.len(), 2);
    let student1_invoice_id = text(
        &created
            .iter()
            .find(|i| i["student_user_id"] == student1_id)
            .expect("student1 invoice")["id"],
    );
    let student2_invoice_id = text(
        &created
            .iter()
            .find(|i| i["student_user_id"] == student2_id)
            .expect("student2 invoice")["id"],
    );
    for invoice in created {
        assert_eq!(invoice["amount"], 55000.0);
        assert_eq!(invoice["due_on"], "2026-09-01");
        assert_eq!(invoice["status"], "pending");
        // "Today" in this test run is well after 2026-09-01.
        assert_eq!(invoice["overdue"], true, "{invoice}");
    }

    // Re-running the same structure is a no-op: both students already billed.
    let (status, generated_again) = send(
        Method::POST,
        &format!("/v1/fee-structures/{structure_id}/generate-invoices"),
        &sci_officer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    assert_eq!(
        generated_again["created"].as_array().expect("array").len(),
        0
    );

    // Ad-hoc invoices: Arts' officer can bill their own BAENG student, not
    // a Sciences one.
    let (status, _) = send(
        Method::POST,
        "/v1/invoices",
        &arts_officer,
        Some(json!({
            "student_user_id": student1_id, "term_id": term_id,
            "description": "Late fee", "amount": 250.0, "due_on": "2026-10-01"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, adhoc) = send(
        Method::POST,
        "/v1/invoices",
        &arts_officer,
        Some(json!({
            "student_user_id": student3_id, "term_id": term_id,
            "description": "Uniform", "amount": 1200.0, "due_on": "2026-09-10"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{adhoc}");
    let student3_invoice_id = text(&adhoc["id"]);
    assert!(adhoc["fee_structure_id"].is_null());
    assert_eq!(adhoc["overdue"], true);

    // Invoice validation and 404s mirror fee structures.
    let (status, _) = send(
        Method::POST,
        "/v1/invoices",
        &owner,
        Some(json!({
            "student_user_id": MISSING, "term_id": term_id,
            "description": "Uniform", "amount": 1200.0, "due_on": "2026-09-10"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = send(
        Method::POST,
        "/v1/invoices",
        &owner,
        Some(json!({
            "student_user_id": student3_id, "term_id": term_id,
            "description": "", "amount": 1200.0, "due_on": "2026-09-10"
        })),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);

    // Listing one student's invoices needs finance.manage over their
    // department; Arts' officer can see the BAENG student's, not a BSCS one.
    let (status, _) = send(
        Method::GET,
        &format!("/v1/invoices?student_id={student1_id}"),
        &arts_officer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, s3_invoices) = send(
        Method::GET,
        &format!("/v1/invoices?student_id={student3_id}"),
        &arts_officer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(s3_invoices.as_array().expect("array").len(), 1);
    // Unscoped listing needs finance.manage anywhere; the librarian has none.
    let (status, _) = send(Method::GET, "/v1/invoices", &nobody, None).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, all_invoices) = send(Method::GET, "/v1/invoices", &owner, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(all_invoices.as_array().expect("array").len(), 3);
    let (status, pending_only) =
        send(Method::GET, "/v1/invoices?status=pending", &owner, None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(pending_only.as_array().expect("array").len(), 3);

    // Defaulters: everyone's overdue right now.
    let (status, defaulters) = send(Method::GET, "/v1/finance/defaulters", &owner, None).await;
    assert_eq!(status, StatusCode::OK, "{defaulters}");
    let defaulters = defaulters.as_array().expect("array");
    assert_eq!(defaulters.len(), 3);
    let student1_row = defaulters
        .iter()
        .find(|d| d["student_user_id"] == student1_id)
        .expect("student1 row");
    assert_eq!(student1_row["overdue_count"], 1);
    assert_eq!(student1_row["overdue_total"], 55000.0);
    // A no-permission user can't see the defaulter list at all.
    let (status, _) = send(Method::GET, "/v1/finance/defaulters", &nobody, None).await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    // Mark student1's invoice paid: it drops off the defaulter list, and a
    // second attempt to mark it paid again is a conflict, not a silent no-op.
    let (status, paid) = send(
        Method::POST,
        &format!("/v1/invoices/{student1_invoice_id}/mark-paid"),
        &sci_officer,
        Some(json!({"paid_on": "2026-09-20", "note": "Paid in cash at the front office"})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{paid}");
    assert_eq!(paid["status"], "paid");
    assert_eq!(paid["paid_on"], "2026-09-20");
    assert_eq!(paid["paid_note"], "Paid in cash at the front office");
    let (status, _) = send(
        Method::POST,
        &format!("/v1/invoices/{student1_invoice_id}/mark-paid"),
        &sci_officer,
        Some(json!({})),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);

    // Waive student2's invoice: same drop-off, same conflict-on-repeat.
    let (status, waived) = send(
        Method::POST,
        &format!("/v1/invoices/{student2_invoice_id}/waive"),
        &sci_officer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{waived}");
    assert_eq!(waived["status"], "waived");
    let (status, _) = send(
        Method::POST,
        &format!("/v1/invoices/{student2_invoice_id}/waive"),
        &sci_officer,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT);

    // Only student3's ad-hoc invoice remains overdue.
    let (status, defaulters) = send(Method::GET, "/v1/finance/defaulters", &owner, None).await;
    assert_eq!(status, StatusCode::OK);
    let defaulters = defaulters.as_array().expect("array");
    assert_eq!(defaulters.len(), 1);
    assert_eq!(defaulters[0]["student_user_id"], student3_id);
    assert_eq!(defaulters[0]["overdue_total"], 1200.0);

    // A no-permission user can't mark paid or waive either.
    let (status, _) = send(
        Method::POST,
        &format!("/v1/invoices/{student3_invoice_id}/mark-paid"),
        &nobody,
        Some(json!({})),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, _) = send(
        Method::POST,
        &format!("/v1/invoices/{student3_invoice_id}/waive"),
        &nobody,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN);

    // Self-service: the student sees their own invoices (paid and pending
    // alike), and nobody else's.
    let (status, my_invoices) = call(
        lms,
        Method::GET,
        &host,
        "/v1/me/invoices",
        Some(&student1_token),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let my_invoices = my_invoices.as_array().expect("array");
    assert_eq!(my_invoices.len(), 1);
    assert_eq!(my_invoices[0]["id"], student1_invoice_id);
    assert_eq!(my_invoices[0]["status"], "paid");

    // A signed-in staff member (not a student) has no invoices of their own.
    let (status, _) = call(
        lms,
        Method::GET,
        &host,
        "/v1/me/invoices",
        Some(&owner),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}
