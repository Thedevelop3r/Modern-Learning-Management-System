//! Custom fields on staff/student profiles (PLAN.md §6)
//! -- against a real database, see `common::TestEnv`.

use crate::common;

use axum::http::{Method, StatusCode};
use common::{PASSWORD, TestEnv, call};
use serde_json::{Value, json};

fn text(value: &Value) -> String {
    value.as_str().expect("string").to_owned()
}

#[tokio::test]
async fn fields_are_defined_and_values_are_validated_and_replaced() {
    let env = TestEnv::start().await;
    let (host, owner) = env.organization("cfs", "owner@cfs.edu.pk").await;
    let lms = &env.lms;
    let send = |method: Method, uri: &str, token: &str, body: Option<Value>| {
        let (host, uri, token) = (host.clone(), uri.to_owned(), token.to_owned());
        async move { call(lms, method, &host, &uri, Some(&token), body).await }
    };

    // A department-scoped teacher, with no org.settings.manage and (for a
    // staff member outside their own department) no user.manage either.
    let (_, math) = send(
        Method::POST,
        "/v1/departments",
        &owner,
        Some(json!({"code": "MATH", "name": "Mathematics"})),
    )
    .await;
    let math_id = text(&math["id"]);
    let (status, outsider) = send(
        Method::POST,
        "/v1/staff",
        &owner,
        Some(json!({
            "first_name": "Outside", "last_name": "Teacher",
            "email": "outsider@cfs.edu.pk", "department_id": math_id,
            "roles": [{"role": "teacher", "scope_type": "department", "scope_id": math_id}]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{outsider}");
    let outsider_temp = text(&outsider["temporary_password"]);
    let (status, session) = call(
        lms,
        Method::POST,
        &host,
        "/v1/auth/login",
        None,
        Some(json!({"login": "outsider@cfs.edu.pk", "password": outsider_temp})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{session}");
    let outsider_temp_token = text(&session["access_token"]);
    let (status, _) = call(
        lms,
        Method::POST,
        &host,
        "/v1/auth/change-password",
        Some(&outsider_temp_token),
        Some(json!({"current_password": outsider_temp, "new_password": PASSWORD})),
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let outsider_token = env.login(&host, "outsider@cfs.edu.pk").await;

    // Validation before anything real is created.
    let (status, bad_applies_to) = send(
        Method::POST,
        "/v1/custom-fields",
        &owner,
        Some(json!({"applies_to": "teacher", "label": "X", "field_type": "text"})),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{bad_applies_to}");
    let (status, select_no_options) = send(
        Method::POST,
        "/v1/custom-fields",
        &owner,
        Some(json!({"applies_to": "student", "label": "Blood group", "field_type": "select"})),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::UNPROCESSABLE_ENTITY,
        "{select_no_options}"
    );

    // Only org.settings.manage can define fields.
    let (status, refused) = send(
        Method::POST,
        "/v1/custom-fields",
        &outsider_token,
        Some(json!({"applies_to": "staff", "label": "Notes", "field_type": "text"})),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{refused}");

    // Two staff fields, two student fields.
    let (status, employee_id) = send(
        Method::POST,
        "/v1/custom-fields",
        &owner,
        Some(json!({"applies_to": "staff", "label": "Employee ID", "field_type": "text"})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{employee_id}");
    let employee_id_field = text(&employee_id["id"]);

    let (status, years) = send(
        Method::POST,
        "/v1/custom-fields",
        &owner,
        Some(
            json!({"applies_to": "staff", "label": "Years of experience", "field_type": "number"}),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{years}");
    let years_field = text(&years["id"]);

    let (status, blood_group) = send(
        Method::POST,
        "/v1/custom-fields",
        &owner,
        Some(json!({
            "applies_to": "student", "label": "Blood group", "field_type": "select",
            "options": ["A+", "O-"]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{blood_group}");
    let blood_group_field = text(&blood_group["id"]);

    let (status, joined) = send(
        Method::POST,
        "/v1/custom-fields",
        &owner,
        Some(json!({"applies_to": "student", "label": "Joined club on", "field_type": "date"})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{joined}");
    let joined_field = text(&joined["id"]);

    // Listing is scoped by applies_to, ordered, and open to any signed-in
    // user (no org.settings.manage needed just to see the schema).
    let (status, staff_defs) = send(
        Method::GET,
        "/v1/custom-fields?applies_to=staff",
        &outsider_token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let staff_defs = staff_defs.as_array().expect("array");
    assert_eq!(staff_defs.len(), 2, "{staff_defs:?}");
    assert_eq!(staff_defs[0]["label"], "Employee ID");
    let (status, student_defs) = send(
        Method::GET,
        "/v1/custom-fields?applies_to=student",
        &outsider_token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(student_defs.as_array().expect("array").len(), 2);

    // A CS-department staff member, values initially all null.
    let (_, cs) = send(
        Method::POST,
        "/v1/departments",
        &owner,
        Some(json!({"code": "CS", "name": "Computer Science"})),
    )
    .await;
    let cs_id = text(&cs["id"]);
    let (status, sara) = send(
        Method::POST,
        "/v1/staff",
        &owner,
        Some(json!({
            "first_name": "Sara", "last_name": "Iqbal",
            "email": "sara@cfs.edu.pk", "department_id": cs_id,
            "roles": [{"role": "teacher", "scope_type": "department", "scope_id": cs_id}]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{sara}");
    let sara_id = text(&sara["staff"]["user_id"]);

    let (status, values) = send(
        Method::GET,
        &format!("/v1/staff/{sara_id}/custom-fields"),
        &owner,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{values}");
    let values = values.as_array().expect("array");
    assert_eq!(values.len(), 2);
    assert!(values.iter().all(|v| v["value"].is_null()));

    // A teacher in a different department can't set them.
    let (status, refused) = send(
        Method::PUT,
        &format!("/v1/staff/{sara_id}/custom-fields"),
        &outsider_token,
        Some(json!({"values": [{"definition_id": employee_id_field, "value": "EMP-001"}]})),
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{refused}");

    // A non-numeric value for the number field is rejected.
    let (status, bad_number) = send(
        Method::PUT,
        &format!("/v1/staff/{sara_id}/custom-fields"),
        &owner,
        Some(json!({"values": [{"definition_id": years_field, "value": "five"}]})),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{bad_number}");

    // Set both fields for real.
    let (status, set) = send(
        Method::PUT,
        &format!("/v1/staff/{sara_id}/custom-fields"),
        &owner,
        Some(json!({
            "values": [
                {"definition_id": employee_id_field, "value": "EMP-001"},
                {"definition_id": years_field, "value": "5"}
            ]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{set}");
    let set = set.as_array().expect("array");
    let by_id = |id: &str| {
        set.iter()
            .find(|v| v["definition_id"] == id)
            .expect("field")
    };
    assert_eq!(by_id(&employee_id_field)["value"], "EMP-001");
    assert_eq!(by_id(&years_field)["value"], "5");

    // Replacing with only one field clears the other (whole-set replace).
    let (status, replaced) = send(
        Method::PUT,
        &format!("/v1/staff/{sara_id}/custom-fields"),
        &owner,
        Some(json!({"values": [{"definition_id": employee_id_field, "value": "EMP-002"}]})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{replaced}");
    let replaced = replaced.as_array().expect("array");
    let by_id = |id: &str| {
        replaced
            .iter()
            .find(|v| v["definition_id"] == id)
            .expect("field")
    };
    assert_eq!(by_id(&employee_id_field)["value"], "EMP-002");
    assert!(by_id(&years_field)["value"].is_null());

    // A student, with a select and a date field.
    let (status, zara) = send(
        Method::POST,
        "/v1/students",
        &owner,
        Some(json!({"first_name": "Zara", "last_name": "Khan"})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{zara}");
    let zara_id = text(&zara["student"]["user_id"]);

    let (status, bad_option) = send(
        Method::PUT,
        &format!("/v1/students/{zara_id}/custom-fields"),
        &owner,
        Some(json!({"values": [{"definition_id": blood_group_field, "value": "B+"}]})),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{bad_option}");
    let (status, bad_date) = send(
        Method::PUT,
        &format!("/v1/students/{zara_id}/custom-fields"),
        &owner,
        Some(json!({"values": [{"definition_id": joined_field, "value": "not-a-date"}]})),
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{bad_date}");

    let (status, set) = send(
        Method::PUT,
        &format!("/v1/students/{zara_id}/custom-fields"),
        &owner,
        Some(json!({
            "values": [
                {"definition_id": blood_group_field, "value": "O-"},
                {"definition_id": joined_field, "value": "2026-09-01"}
            ]
        })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{set}");
    let set = set.as_array().expect("array");
    let by_id = |id: &str| {
        set.iter()
            .find(|v| v["definition_id"] == id)
            .expect("field")
    };
    assert_eq!(by_id(&blood_group_field)["value"], "O-");
    assert_eq!(by_id(&joined_field)["value"], "2026-09-01");

    // Deleting a definition cascades away its own values everywhere.
    let (status, _) = send(
        Method::DELETE,
        &format!("/v1/custom-fields/{blood_group_field}"),
        &owner,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, student_defs) = send(
        Method::GET,
        "/v1/custom-fields?applies_to=student",
        &owner,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(student_defs.as_array().expect("array").len(), 1);
    let (status, values) = send(
        Method::GET,
        &format!("/v1/students/{zara_id}/custom-fields"),
        &owner,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(values.as_array().expect("array").len(), 1);
}
