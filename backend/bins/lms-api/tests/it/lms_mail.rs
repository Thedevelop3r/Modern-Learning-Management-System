//! LMS mailboxes end to end (docs/plans/0001-signup-admissions-mail.md §3.3),
//! against a real database: personal and shared mailboxes, delivery between
//! members, from fake inboxes and across organisations, bounces, every
//! mailbox operation, drafts, and who can see what.

use crate::common;

use axum::body::Body;
use axum::http::{Method, Request, StatusCode, header};
use common::{TestEnv, call, send};
use serde_json::{Value, json};

fn text(value: &Value) -> String {
    value.as_str().expect("string").to_owned()
}

struct Member {
    token: String,
    host: String,
}

impl Member {
    async fn get(&self, env: &TestEnv, uri: &str) -> (StatusCode, Value) {
        call(
            &env.lms,
            Method::GET,
            &self.host,
            uri,
            Some(&self.token),
            None,
        )
        .await
    }

    async fn send(
        &self,
        env: &TestEnv,
        method: Method,
        uri: &str,
        body: Value,
    ) -> (StatusCode, Value) {
        call(
            &env.lms,
            method,
            &self.host,
            uri,
            Some(&self.token),
            Some(body),
        )
        .await
    }

    async fn delete(&self, env: &TestEnv, uri: &str) -> StatusCode {
        call(
            &env.lms,
            Method::DELETE,
            &self.host,
            uri,
            Some(&self.token),
            None,
        )
        .await
        .0
    }

    /// Their mailboxes, by address.
    async fn mailboxes(&self, env: &TestEnv) -> Vec<Value> {
        let (status, body) = self.get(env, "/v1/mail/mailboxes").await;
        assert_eq!(status, StatusCode::OK, "{body}");
        body.as_array().expect("mailboxes").clone()
    }

    async fn own(&self, env: &TestEnv) -> (String, String) {
        let own = self.mailboxes(env).await[0].clone();
        assert_eq!(own["kind"], "personal");
        (text(&own["id"]), text(&own["address"]))
    }

    async fn folder(&self, env: &TestEnv, mailbox: &str, query: &str) -> Vec<Value> {
        let (status, body) = self
            .get(
                env,
                &format!("/v1/mail/mailboxes/{mailbox}/messages?{query}"),
            )
            .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        body.as_array().expect("messages").clone()
    }
}

#[tokio::test]
async fn members_send_receive_and_manage_mail() {
    let env = TestEnv::start().await;
    let (host, owner_token) = env.organization("lgs", "owner@lgs.edu.pk").await;
    let owner = Member {
        token: owner_token,
        host: host.clone(),
    };
    let teacher = Member {
        token: env
            .user_with_role(&host, "tariq@lgs.edu.pk", "Tariq Aziz", "teacher")
            .await,
        host: host.clone(),
    };
    let student = Member {
        token: env
            .user_with_role(&host, "zoya@lgs.edu.pk", "Zoya Malik", "student")
            .await,
        host: host.clone(),
    };

    // The owner's own mailbox, from their sign-in email, plus admissions@.
    let boxes = owner.mailboxes(&env).await;
    assert_eq!(boxes.len(), 2, "{boxes:?}");
    assert_eq!(boxes[0]["address"], "owner@lgs.mail.modernlms.test");
    assert_eq!(boxes[1]["address"], "admissions@lgs.mail.modernlms.test");
    assert_eq!(boxes[1]["kind"], "shared");
    let (owner_box, owner_address) = owner.own(&env).await;
    let admissions_box = text(&boxes[1]["id"]);

    // Mail to members who haven't opened Mail yet still arrives; the ghost
    // bounces back as a notice; the outside address goes over SMTP.
    let (status, sent) = owner
        .send(
            &env,
            Method::POST,
            &format!("/v1/mail/mailboxes/{owner_box}/messages"),
            json!({
                "to": ["tariq@lgs.mail.modernlms.test", "ghost@lgs.mail.modernlms.test"],
                "cc": ["ZOYA@lgs.mail.modernlms.test", "parent@example.com", "tariq@lgs.mail.modernlms.test"],
                "subject": " Staff meeting ",
                "body": "Friday at 3pm."
            }),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "{sent}");
    let outcome: Vec<(String, bool)> = sent["deliveries"]
        .as_array()
        .expect("deliveries")
        .iter()
        .map(|d| (text(&d["to"]), d["delivered"] == true))
        .collect();
    assert_eq!(
        outcome,
        vec![
            ("tariq@lgs.mail.modernlms.test".to_owned(), true),
            ("ghost@lgs.mail.modernlms.test".to_owned(), false),
            ("zoya@lgs.mail.modernlms.test".to_owned(), true),
            ("parent@example.com".to_owned(), true),
        ],
        "cc drops what's already in to"
    );
    assert!(env.outbox.last_to("parent@example.com").is_some());
    assert!(
        env.outbox
            .last_to("tariq@lgs.mail.modernlms.test")
            .is_none(),
        "LMS mail never reaches SMTP"
    );
    let bounce = owner.folder(&env, &owner_box, "folder=inbox").await;
    assert_eq!(bounce.len(), 1);
    assert_eq!(bounce[0]["subject"], "Undeliverable: Staff meeting");
    assert_eq!(bounce[0]["from_name"], "Mail Delivery");
    let owner_sent = owner.folder(&env, &owner_box, "folder=sent").await;
    assert_eq!(owner_sent.len(), 1);
    assert_eq!(
        owner_sent[0]["cc_addresses"],
        json!(["zoya@lgs.mail.modernlms.test", "parent@example.com"])
    );

    // Tariq's mailbox was made by that delivery.
    let (teacher_box, teacher_address) = teacher.own(&env).await;
    assert_eq!(teacher_address, "tariq@lgs.mail.modernlms.test");
    assert_eq!(
        teacher.mailboxes(&env).await.len(),
        1,
        "no admissions.review, no admissions@"
    );
    let (_, count) = teacher.get(&env, "/v1/mail/unread-count").await;
    assert_eq!(count["unread"], 1);
    let inbox = teacher.folder(&env, &teacher_box, "folder=inbox").await;
    assert_eq!(inbox[0]["from_address"], owner_address.as_str());
    assert_eq!(
        inbox[0]["to_addresses"],
        json!([
            "tariq@lgs.mail.modernlms.test",
            "ghost@lgs.mail.modernlms.test"
        ])
    );
    let message_id = text(&inbox[0]["id"]);
    let message_uri = format!("/v1/mail/messages/{message_id}");
    let (_, opened) = teacher.get(&env, &message_uri).await;
    assert_eq!(opened["body"], "Friday at 3pm.");
    assert_eq!(opened["read"], true);
    let (_, count) = teacher.get(&env, "/v1/mail/unread-count").await;
    assert_eq!(count["unread"], 0);

    // Nobody else can open, change or delete Tariq's copy.
    for other in [&owner, &student] {
        let (status, _) = other.get(&env, &message_uri).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(
            other.delete(&env, &message_uri).await,
            StatusCode::NOT_FOUND
        );
    }
    let (status, _) = student
        .get(&env, &format!("/v1/mail/mailboxes/{teacher_box}/messages"))
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = student
        .send(
            &env,
            Method::POST,
            &format!("/v1/mail/mailboxes/{owner_box}/messages"),
            json!({ "to": ["x@y.pk"], "subject": "spoof", "body": "" }),
        )
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = student
        .get(
            &env,
            &format!("/v1/mail/mailboxes/{admissions_box}/messages"),
        )
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // Star, the starred view, mark unread, trash, restore.
    let (_, starred) = teacher
        .send(
            &env,
            Method::PATCH,
            &message_uri,
            json!({ "starred": true, "read": false }),
        )
        .await;
    assert_eq!(starred["starred"], true);
    assert_eq!(starred["read"], false);
    assert_eq!(
        teacher
            .folder(&env, &teacher_box, "folder=starred")
            .await
            .len(),
        1
    );
    assert_eq!(
        teacher
            .folder(&env, &teacher_box, "folder=inbox&unread=true")
            .await
            .len(),
        1
    );
    let (_, trashed) = teacher
        .send(
            &env,
            Method::PATCH,
            &message_uri,
            json!({ "folder": "trash" }),
        )
        .await;
    assert_eq!(trashed["folder"], "trash");
    assert!(
        teacher
            .folder(&env, &teacher_box, "folder=starred")
            .await
            .is_empty(),
        "trash isn't starred"
    );
    let (_, restored) = teacher
        .send(
            &env,
            Method::PATCH,
            &message_uri,
            json!({ "folder": "inbox" }),
        )
        .await;
    assert_eq!(restored["folder"], "inbox");
    let (status, _) = teacher
        .send(
            &env,
            Method::PATCH,
            &message_uri,
            json!({ "folder": "spam" }),
        )
        .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);

    // Drafts: save, update, then send it.
    let (status, draft) = teacher
        .send(
            &env,
            Method::POST,
            &format!("/v1/mail/mailboxes/{teacher_box}/messages"),
            json!({ "to": [owner_address], "subject": "Re: Staff meeting", "body": "I'll", "in_reply_to": message_id, "save_as_draft": true }),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "{draft}");
    assert_eq!(draft["draft"], true);
    let draft_id = text(&draft["id"]);
    let (_, updated) = teacher
        .send(
            &env,
            Method::POST,
            &format!("/v1/mail/mailboxes/{teacher_box}/messages"),
            json!({ "to": [owner_address, "zoya@lgs.mail.modernlms.test"], "subject": "Re: Staff meeting", "body": "I'll be there.", "draft_id": draft_id, "save_as_draft": true }),
        )
        .await;
    assert_eq!(updated["id"], draft_id.as_str());
    let drafts = teacher.folder(&env, &teacher_box, "folder=drafts").await;
    assert_eq!(drafts.len(), 1);
    assert_eq!(drafts[0]["snippet"], "I'll be there.");
    let (status, sent) = teacher
        .send(
            &env,
            Method::POST,
            &format!("/v1/mail/mailboxes/{teacher_box}/messages"),
            json!({ "to": [owner_address, "zoya@lgs.mail.modernlms.test"], "subject": "Re: Staff meeting", "body": "I'll be there.", "in_reply_to": message_id, "draft_id": draft_id }),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "{sent}");
    assert_eq!(
        sent["id"],
        draft_id.as_str(),
        "the draft became the sent copy"
    );
    assert!(
        teacher
            .folder(&env, &teacher_box, "folder=drafts")
            .await
            .is_empty()
    );
    let teacher_sent = teacher.folder(&env, &teacher_box, "folder=sent").await;
    assert_eq!(teacher_sent.len(), 1);
    let (_, sent_copy) = teacher
        .get(&env, &format!("/v1/mail/messages/{draft_id}"))
        .await;
    assert_eq!(sent_copy["in_reply_to"], message_id.as_str());
    assert_eq!(
        owner.folder(&env, &owner_box, "q=be%20there").await.len(),
        1
    );

    // The student writes to admissions@; the owner answers from it.
    let (student_box, student_address) = student.own(&env).await;
    assert_eq!(student_address, "zoya@lgs.mail.modernlms.test");
    assert_eq!(
        student
            .folder(&env, &student_box, "folder=inbox")
            .await
            .len(),
        2
    );
    let (status, _) = student
        .send(
            &env,
            Method::POST,
            &format!("/v1/mail/mailboxes/{student_box}/messages"),
            json!({ "to": ["admissions@lgs.mail.modernlms.test"], "subject": "Fee question", "body": "When is it due?" }),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED);
    let admissions_inbox = owner.folder(&env, &admissions_box, "folder=inbox").await;
    assert_eq!(admissions_inbox.len(), 1);
    assert_eq!(
        admissions_inbox[0]["from_address"],
        student_address.as_str()
    );
    let (status, _) = owner
        .send(
            &env,
            Method::POST,
            &format!("/v1/mail/mailboxes/{admissions_box}/messages"),
            json!({ "to": [student_address], "subject": "Re: Fee question", "body": "On the 10th." }),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED);
    let reply = student.folder(&env, &student_box, "q=10th").await;
    assert_eq!(
        reply[0]["from_address"],
        "admissions@lgs.mail.modernlms.test"
    );
    assert_eq!(reply[0]["from_name"], "lgs school Admissions");

    // no-reply@ never receives.
    let (_, sent) = student
        .send(
            &env,
            Method::POST,
            &format!("/v1/mail/mailboxes/{student_box}/messages"),
            json!({ "to": ["no-reply@lgs.mail.modernlms.test"], "subject": "Hi", "body": "?" }),
        )
        .await;
    assert_eq!(sent["deliveries"][0]["delivered"], false);

    // Delete forever and empty trash.
    assert_eq!(
        teacher.delete(&env, &message_uri).await,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        teacher.delete(&env, &message_uri).await,
        StatusCode::NOT_FOUND
    );
    let sent_id = text(&teacher_sent[0]["id"]);
    teacher
        .send(
            &env,
            Method::PATCH,
            &format!("/v1/mail/messages/{sent_id}"),
            json!({ "folder": "trash" }),
        )
        .await;
    let (_, emptied) = call(
        &env.lms,
        Method::DELETE,
        &host,
        &format!("/v1/mail/mailboxes/{teacher_box}/trash"),
        Some(&teacher.token),
        None,
    )
    .await;
    assert_eq!(emptied["deleted"], 1);

    // The address book has members who've opened Mail, and admissions@.
    let (_, found) = student.get(&env, "/v1/mail/directory?q=tariq").await;
    assert_eq!(
        found,
        json!([{ "display_name": "Tariq Aziz", "address": "tariq@lgs.mail.modernlms.test" }])
    );
    let (_, found) = student.get(&env, "/v1/mail/directory?q=no-reply").await;
    assert_eq!(found, json!([]));

    // Bad sends are refused before anything is stored.
    for body in [
        json!({ "to": [], "subject": "x", "body": "x" }),
        json!({ "to": ["not an address"], "subject": "x", "body": "x" }),
        json!({ "to": [owner_address], "subject": "two\nlines", "body": "x" }),
    ] {
        let (status, _) = student
            .send(
                &env,
                Method::POST,
                &format!("/v1/mail/mailboxes/{student_box}/messages"),
                body,
            )
            .await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    }
}

#[tokio::test]
async fn mail_crosses_organisations_and_fake_inboxes() {
    let env = TestEnv::start().await;
    let (lgs, lgs_owner) = env.organization("lgs", "owner@lgs.edu.pk").await;
    let (hps, hps_owner) = env.organization("hps", "head@hps.edu.pk").await;
    let lgs_owner = Member {
        token: lgs_owner,
        host: lgs,
    };
    let hps_owner = Member {
        token: hps_owner,
        host: hps,
    };
    let (lgs_box, lgs_address) = lgs_owner.own(&env).await;
    let (hps_box, hps_address) = hps_owner.own(&env).await;
    assert_eq!(hps_address, "head@hps.mail.modernlms.test");

    // Between organisations, it's just email.
    let (_, sent) = lgs_owner
        .send(
            &env,
            Method::POST,
            &format!("/v1/mail/mailboxes/{lgs_box}/messages"),
            json!({ "to": [hps_address, "x@nowhere.mail.modernlms.test"], "subject": "Sports day", "body": "Join us?" }),
        )
        .await;
    assert_eq!(sent["deliveries"][0]["delivered"], true);
    assert_eq!(
        sent["deliveries"][1]["delivered"], false,
        "no such organisation"
    );
    assert_eq!(
        hps_owner.folder(&env, &hps_box, "folder=inbox").await.len(),
        1
    );

    // A development fake inbox writes to an LMS address, and back.
    let (status, created) = send(
        &env.platform,
        Request::post("/v1/fake-mail/mailboxes")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(json!({ "display_name": "Parent" }).to_string()))
            .expect("request"),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    let fake_address = text(&created["address"]);
    let (_, session) = send(
        &env.platform,
        Request::post("/v1/fake-mail/auth/login")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(
                json!({ "address": fake_address, "password": created["password"] }).to_string(),
            ))
            .expect("request"),
    )
    .await;
    let fake_token = text(&session["access_token"]);
    let (status, sent) = send(
        &env.platform,
        Request::post("/v1/fake-mail/messages")
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::AUTHORIZATION, format!("Bearer {fake_token}"))
            .body(Body::from(
                json!({ "to": [lgs_address], "subject": "Hello school", "body": "From a parent" })
                    .to_string(),
            ))
            .expect("request"),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{sent}");
    assert_eq!(sent["deliveries"][0]["delivered"], true, "{sent}");
    let inbox = lgs_owner.folder(&env, &lgs_box, "q=parent").await;
    assert_eq!(inbox[0]["from_address"], fake_address.as_str());
    let (_, sent) = lgs_owner
        .send(
            &env,
            Method::POST,
            &format!("/v1/mail/mailboxes/{lgs_box}/messages"),
            json!({ "to": [fake_address], "subject": "Re: Hello school", "body": "Welcome!" }),
        )
        .await;
    assert_eq!(sent["deliveries"][0]["delivered"], true);
    let fake = env.state.fake_mail.clone().expect("fake mail");
    let mailbox = fake
        .authenticate(
            &fake_address,
            created["password"].as_str().expect("password"),
        )
        .await
        .expect("auth")
        .expect("inbox");
    assert_eq!(fake.unread_count(mailbox.id).await.expect("count"), 1);

    // Automatic emails (here, a password reset) reach LMS addresses too.
    let mut conn = env
        .tenant_db(&lgs_owner.host)
        .await
        .acquire()
        .await
        .expect("conn");
    sqlx::query("UPDATE users SET email = $1 WHERE email = 'owner@lgs.edu.pk'")
        .bind(&lgs_address)
        .execute(&mut *conn)
        .await
        .expect("move the owner onto their LMS address");
    let mailer = env.state.mailer.clone();
    mailer
        .send(mlms_mail::Email {
            to: lgs_address.clone(),
            subject: "Automatic".into(),
            text: "Hi".into(),
        })
        .await
        .expect("delivered");
    assert!(env.outbox.last_to(&lgs_address).is_none());
    assert_eq!(
        lgs_owner.folder(&env, &lgs_box, "q=automatic").await.len(),
        1
    );
}
