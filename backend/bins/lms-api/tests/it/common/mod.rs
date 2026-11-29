//! Shared harness for container-backed API tests: real Postgres, RustFS and
//! NATS, the platform and LMS routers, and the provisioner.
//!
//! The containers are shared by every test in the process (see
//! [`shared_infra`]): started once, on first use, and removed by a reaper
//! container once the process exits, however it exits. Isolation comes from naming instead: each [`TestEnv`] gets
//! its own control database, cloned from a template migrated once, and
//! every tenant database, role and bucket is named after a fresh UUID.
//!
//! [`TestEnv::start`] itself falls back to [`TestEnv::start_local`] when
//! Docker isn't reachable: a real Postgres already running on this
//! machine, no containers, and a real (if minimal) object store standing in
//! for RustFS — see [`start_fake_bucket_server`]. `events` is real too when
//! a local `nats-server` binary is installed (see [`start_local_nats`]) —
//! genuinely optional, unlike Postgres: `events` simply stays `None` when
//! it's absent, so nothing here assumes it's there.

#![allow(dead_code)]

use std::collections::{HashMap, HashSet};
use std::io::{BufRead, BufReader, Write};
use std::net::TcpStream;
use std::sync::{Arc, Mutex, OnceLock, mpsc};
use std::time::Duration;

use axum::Router;
use axum::body::{Body, Bytes, to_bytes};
use axum::extract::State;
use axum::http::{Method, Request, StatusCode, Uri, header};
use axum::response::{IntoResponse, Response};
use mlms_config::Settings;
use mlms_tenancy::TenantEvents;
use serde_json::{Value, json};
use sqlx::PgPool;
use sqlx::postgres::PgPoolOptions;
use testcontainers_modules::nats::Nats;
use testcontainers_modules::postgres::Postgres;
use testcontainers_modules::testcontainers::core::wait::HttpWaitStrategy;
use testcontainers_modules::testcontainers::core::{IntoContainerPort, Mount, WaitFor};
use testcontainers_modules::testcontainers::runners::AsyncRunner;
use testcontainers_modules::testcontainers::{ContainerAsync, GenericImage, ImageExt};
use tower::ServiceExt;
use uuid::Uuid;

pub const PLATFORM_DOMAIN: &str = "modernlms.test";
pub const PASSWORD: &str = "correct horse battery staple";
/// The local (non-Docker) Postgres cluster some machines have installed,
/// `down` by default (`pg_ctlcluster 16 main start` brings it up). `pub` so
/// `pgbouncer_pooling.rs` can point a local PgBouncer at the same cluster.
pub const LOCAL_POSTGRES_ADMIN_URL: &str = "postgres://postgres:postgres@127.0.0.1:5432/postgres";

pub struct TestEnv {
    pub settings: Settings,
    pub control: PgPool,
    pub platform: Router,
    pub lms: Router,
    pub state: lms_api::AppState,
    pub provisioner: provisioner::Provisioner,
    pub outbox: mlms_mail::Outbox,
    /// TXT records seen by custom domain checks.
    pub dns: mlms_domains::FixedRecords,
    /// A real local `nats-server` process, only under [`TestEnv::start_local`]
    /// and only when the binary is installed — see [`start_local_nats`].
    _local_nats: Option<ChildProcess>,
}

impl TestEnv {
    pub async fn start() -> Self {
        Self::start_with(|_| {}).await
    }

    /// Starts with settings adjusted by `configure`, after the container
    /// addresses are filled in. Falls back to [`Self::start_local_with`]
    /// if Docker itself isn't reachable (checked by the one signal that
    /// actually matters: whether starting the first container works),
    /// rather than every one of this project's e2e test files needing
    /// its own "which environment am I in" branch.
    pub async fn start_with(configure: impl FnOnce(&mut Settings)) -> Self {
        let Some(infra) = shared_infra() else {
            return Self::start_local_with(configure).await;
        };
        let admin_url = infra.postgres_url("postgres");

        // This test's own control database: a copy of the migrated template,
        // which takes milliseconds instead of running every migration again.
        // The name is server-generated, never user input.
        let db_name = format!("mlms_test_{}", Uuid::now_v7().simple());
        let admin = PgPoolOptions::new()
            .max_connections(1)
            .connect(&admin_url)
            .await
            .expect("connect to the shared postgres");
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "CREATE DATABASE \"{db_name}\" TEMPLATE \"{CONTROL_TEMPLATE}\""
        )))
        .execute(&admin)
        .await
        .expect("create control database");
        admin.close().await;

        let mut settings = Settings::defaults(0);
        settings.platform_domain = PLATFORM_DOMAIN.into();
        settings.control_database.url = infra.postgres_url(&db_name);
        settings.tenant_databases.host = "127.0.0.1".into();
        settings.tenant_databases.port = infra.postgres_port;
        settings.tenant_databases.admin_url = admin_url;
        settings.object_storage.endpoint = Some(format!("http://127.0.0.1:{}", infra.s3_port));
        settings.object_storage.access_key_id = "minioadmin".into();
        settings.object_storage.secret_access_key = "minioadmin".into();
        settings.nats.url = format!("nats://127.0.0.1:{}", infra.nats_port);
        configure(&mut settings);

        let control = mlms_db::connect_lazy(&settings.control_database).expect("control pool");
        // Already applied through the template; this only checks that.
        mlms_db::CONTROL_MIGRATOR
            .run(&control)
            .await
            .expect("control migrations");

        let (mailer, outbox) = mlms_mail::Mailer::memory();
        let mut platform_state =
            platform_api::AppState::new(control.clone(), &settings, mailer.clone())
                .expect("platform state");
        platform_state.events = Some(
            TenantEvents::connect(&settings.nats.url)
                .await
                .expect("connect nats (platform)"),
        );
        let platform = platform_api::app(platform_state, &settings.http);
        let (verifier, dns) = mlms_domains::Verifier::fixed();
        let mut state = lms_api::AppState::from_settings(&settings).expect("lms state");
        state.verifier = verifier.clone();
        // The in-memory outbox for everything else, but still routed into
        // fake inboxes, the way the real service is.
        state.mailer = lms_api::route_local_mail(mailer, state.fake_mail.as_ref(), &state.lms_mail);
        let lms_events = TenantEvents::connect(&settings.nats.url)
            .await
            .expect("connect nats (lms-api)");
        tokio::spawn(
            lms_events
                .clone()
                .subscribe_status_changes(Arc::clone(&state.registry)),
        );
        state.events = Some(lms_events);
        let lms = lms_api::app(state.clone(), &settings.http);
        let provisioner_events = TenantEvents::connect(&settings.nats.url)
            .await
            .expect("connect nats (provisioner)");
        let provisioner = provisioner::Provisioner::from_settings(&settings)
            .expect("provisioner")
            .with_verifier(verifier)
            .with_events(provisioner_events);

        Self {
            settings,
            control,
            platform,
            lms,
            state,
            provisioner,
            outbox,
            dns,
            _local_nats: None,
        }
    }

    /// A no-Docker variant: real Postgres, but one already running on this
    /// machine, not a container — no RustFS or NATS containers
    /// either. `events` stays `None` (`AppState::from_settings`'s own
    /// default): nothing this harness runs needs it, NATS being best-effort
    /// everywhere it's used. Object storage is answered by
    /// [`start_fake_bucket_server`], a real (if minimal) S3-shaped object
    /// store in this test process, not a real object store — but real
    /// enough for genuine upload/download/delete round trips, not just
    /// provisioning's bucket-existence check. Panics with a clear message if
    /// the local Postgres isn't running (`pg_ctlcluster 16 main start`) —
    /// this is a test harness, not production code that should degrade
    /// gracefully.
    pub async fn start_local() -> Self {
        Self::start_local_with(|_| {}).await
    }

    pub async fn start_local_with(configure: impl FnOnce(&mut Settings)) -> Self {
        let admin_pool = PgPoolOptions::new()
            .max_connections(2)
            .connect(LOCAL_POSTGRES_ADMIN_URL)
            .await
            .expect(
                "connect to the local Postgres cluster — start it with \
                 `pg_ctlcluster 16 main start` (see PROGRESS.md)",
            );
        // A fresh control database per run so concurrent test binaries
        // never collide on the same one.
        // The name is server-generated (a fresh UUID's hex digits), never
        // user input; `AssertSqlSafe` just opts out of sqlx's static-only
        // default for dynamic SQL strings.
        let db_name = format!("mlms_test_{}", Uuid::now_v7().simple());
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "CREATE DATABASE \"{db_name}\""
        )))
        .execute(&admin_pool)
        .await
        .expect("create control database");

        let bucket_port = start_fake_bucket_server().await;
        let local_nats = start_local_nats().await;

        let mut settings = Settings::defaults(0);
        settings.platform_domain = PLATFORM_DOMAIN.into();
        settings.object_storage.endpoint = Some(format!("http://127.0.0.1:{bucket_port}"));
        settings.control_database.url =
            format!("postgres://postgres:postgres@127.0.0.1:5432/{db_name}");
        settings.tenant_databases.host = "127.0.0.1".into();
        settings.tenant_databases.port = 5432;
        settings.tenant_databases.admin_url = LOCAL_POSTGRES_ADMIN_URL.into();
        if let Some((_, port)) = &local_nats {
            settings.nats.url = format!("nats://127.0.0.1:{port}");
        }
        configure(&mut settings);

        let control = mlms_db::connect_lazy(&settings.control_database).expect("control pool");
        mlms_db::CONTROL_MIGRATOR
            .run(&control)
            .await
            .expect("control migrations");

        let (mailer, outbox) = mlms_mail::Mailer::memory();
        let mut platform_state =
            platform_api::AppState::new(control.clone(), &settings, mailer.clone())
                .expect("platform state");
        let (verifier, dns) = mlms_domains::Verifier::fixed();
        let mut state = lms_api::AppState::from_settings(&settings).expect("lms state");
        state.verifier = verifier.clone();
        state.mailer = lms_api::route_local_mail(mailer, state.fake_mail.as_ref(), &state.lms_mail);
        let mut provisioner = provisioner::Provisioner::from_settings(&settings)
            .expect("provisioner")
            .with_verifier(verifier);
        if local_nats.is_some() {
            platform_state.events = Some(
                TenantEvents::connect(&settings.nats.url)
                    .await
                    .expect("connect local nats (platform)"),
            );
            let lms_events = TenantEvents::connect(&settings.nats.url)
                .await
                .expect("connect local nats (lms-api)");
            tokio::spawn(
                lms_events
                    .clone()
                    .subscribe_status_changes(Arc::clone(&state.registry)),
            );
            state.events = Some(lms_events);
            let provisioner_events = TenantEvents::connect(&settings.nats.url)
                .await
                .expect("connect local nats (provisioner)");
            provisioner = provisioner.with_events(provisioner_events);
        }
        let platform = platform_api::app(platform_state, &settings.http);
        let lms = lms_api::app(state.clone(), &settings.http);

        Self {
            settings,
            control,
            platform,
            lms,
            state,
            provisioner,
            outbox,
            dns,
            _local_nats: local_nats.map(|(child, _)| child),
        }
    }

    /// Signs up and provisions an organisation; returns its host and the
    /// owner's access token.
    pub async fn organization(&self, slug: &str, owner_email: &str) -> (String, String) {
        let (status, body) = send(
            &self.platform,
            Request::post("/v1/signup")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({
                        "organization": {
                            "name": format!("{slug} school"),
                            "slug": slug,
                            "kind": "school",
                            "country_code": "PK",
                            "timezone": "Asia/Karachi",
                            "default_locale": "en",
                            "size_band": "101-500",
                            "contact_phone": "+92-42-1234567"
                        },
                        "admin": {
                            "display_name": "Owner",
                            "email": owner_email,
                            "password": PASSWORD
                        },
                        "accept_terms": true,
                        "accept_dpa": true
                    })
                    .to_string(),
                ))
                .expect("request"),
        )
        .await;
        assert_eq!(status, StatusCode::ACCEPTED, "{body}");
        let token = verification_token(&self.outbox, owner_email);
        let (status, body) = self
            .platform_post("/v1/signup/verify", json!({ "token": token }))
            .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert!(self.provisioner.run_once().await.expect("provision"));

        let host = format!("{slug}.{PLATFORM_DOMAIN}");
        let token = self.login(&host, owner_email).await;
        (host, token)
    }

    pub async fn platform_post(&self, uri: &str, body: Value) -> (StatusCode, Value) {
        send(
            &self.platform,
            Request::post(uri)
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(body.to_string()))
                .expect("request"),
        )
        .await
    }

    pub async fn login(&self, host: &str, email: &str) -> String {
        let (status, body) = call(
            &self.lms,
            Method::POST,
            host,
            "/v1/auth/login",
            None,
            Some(json!({ "email": email, "password": PASSWORD })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        body["access_token"]
            .as_str()
            .expect("access token")
            .to_owned()
    }

    pub async fn tenant_db(&self, host: &str) -> PgPool {
        let record = self
            .state
            .registry
            .resolve_host(host)
            .await
            .expect("resolve")
            .expect("tenant exists");
        self.state
            .registry
            .pool(record.context.tenant_id)
            .await
            .expect("tenant pool")
    }

    /// Creates an active user with an organisation-wide role directly in the
    /// tenant database, then logs them in.
    pub async fn user_with_role(&self, host: &str, email: &str, name: &str, role: &str) -> String {
        let db = self.tenant_db(host).await;
        let user_id = Uuid::now_v7();
        let password_hash = mlms_auth::hash_password(PASSWORD).expect("hash");
        sqlx::query(
            "INSERT INTO users (id, email, display_name, password_hash) VALUES ($1, $2, $3, $4)",
        )
        .bind(user_id)
        .bind(email)
        .bind(name)
        .bind(password_hash)
        .execute(&db)
        .await
        .expect("insert user");
        sqlx::query(
            "INSERT INTO role_assignments (id, user_id, role, scope_type) \
             VALUES ($1, $2, $3, 'organization')",
        )
        .bind(Uuid::now_v7())
        .bind(user_id)
        .bind(role)
        .execute(&db)
        .await
        .expect("assign role");
        self.login(host, email).await
    }
}

/// The control database every [`TestEnv`] clones its own from.
const CONTROL_TEMPLATE: &str = "mlms_control_template";

/// Where the shared containers listen. Plain ports, not container handles: a
/// handle belongs to the runtime that started it, and every `#[tokio::test]`
/// has its own runtime, so the handles stay on [`start_shared_infra`]'s
/// thread instead.
#[derive(Clone, Copy)]
struct SharedInfra {
    postgres_port: u16,
    s3_port: u16,
    nats_port: u16,
}

impl SharedInfra {
    fn postgres_url(&self, database: &str) -> String {
        format!(
            "postgres://postgres:postgres@127.0.0.1:{}/{database}",
            self.postgres_port
        )
    }
}

/// `None` when Docker isn't reachable, so callers fall back to
/// [`TestEnv::start_local_with`].
static SHARED_INFRA: OnceLock<Option<SharedInfra>> = OnceLock::new();

/// Label on every container this run starts, for the reaper to find.
const RUN_LABEL: &str = "modern-lms.test-run";

/// Our open connection to the reaper. Never closed on purpose: the OS closes
/// it when this process exits, and that is the reaper's cue to remove
/// everything labelled with this run's id.
static REAPER_CONNECTION: OnceLock<TcpStream> = OnceLock::new();

/// The containers shared by every test in this process, started on first
/// use. Blocks the calling test until they're ready (only the first caller
/// waits on Docker; the rest wait on that first one).
fn shared_infra() -> Option<SharedInfra> {
    *SHARED_INFRA.get_or_init(start_shared_infra)
}

/// Starts the containers on a thread of their own, with its own runtime,
/// which then parks for the rest of the process holding their handles.
fn start_shared_infra() -> Option<SharedInfra> {
    let (ready_tx, ready_rx) = mpsc::channel::<Result<Option<SharedInfra>, String>>();
    std::thread::Builder::new()
        .name("test-infra".into())
        .spawn(move || {
            let runtime = tokio::runtime::Builder::new_multi_thread()
                .worker_threads(2)
                .enable_all()
                .build()
                .expect("infra runtime");
            let containers = match runtime.block_on(start_containers()) {
                Ok(Some((infra, containers))) => {
                    let _ = ready_tx.send(Ok(Some(infra)));
                    containers
                }
                other => {
                    let _ = ready_tx.send(other.map(|_| None));
                    return;
                }
            };
            let _keep_alive = (containers, runtime);
            loop {
                std::thread::park();
            }
        })
        .expect("spawn infra thread");

    ready_rx
        .recv()
        .expect("infra thread exited early")
        .unwrap_or_else(|err| panic!("{err}"))
}

/// Handles kept alive (never dropped) so the containers keep running.
struct SharedContainers {
    _reaper: ContainerAsync<GenericImage>,
    _postgres: ContainerAsync<Postgres>,
    _rustfs: ContainerAsync<GenericImage>,
    _nats: ContainerAsync<Nats>,
}

/// Starts testcontainers' own reaper, Ryuk, and registers this run's label
/// with it. Once our connection closes it waits a few seconds, then removes
/// every container with that label, itself included.
async fn start_reaper(run_id: &str) -> Result<ContainerAsync<GenericImage>, String> {
    let reaper = GenericImage::new("testcontainers/ryuk", "0.11.0")
        .with_exposed_port(8080.tcp())
        .with_label(RUN_LABEL, run_id)
        .with_mount(Mount::bind_mount(
            "/var/run/docker.sock",
            "/var/run/docker.sock",
        ))
        .with_env_var("RYUK_RECONNECTION_TIMEOUT", "5s")
        .start()
        .await
        .map_err(|err| format!("start ryuk: {err}"))?;
    let port = reaper
        .get_host_port_ipv4(8080)
        .await
        .map_err(|err| format!("ryuk port: {err}"))?;

    let mut last_error = String::new();
    for _ in 0..50 {
        match register_with_reaper(port, run_id) {
            Ok(stream) => {
                let _ = REAPER_CONNECTION.set(stream);
                return Ok(reaper);
            }
            Err(err) => last_error = err.to_string(),
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    Err(format!("register with ryuk: {last_error}"))
}

fn register_with_reaper(port: u16, run_id: &str) -> std::io::Result<TcpStream> {
    let mut stream = TcpStream::connect(("127.0.0.1", port))?;
    stream.set_read_timeout(Some(Duration::from_secs(5)))?;
    stream.write_all(format!("label={RUN_LABEL}={run_id}\n").as_bytes())?;
    let mut ack = String::new();
    BufReader::new(&stream).read_line(&mut ack)?;
    if ack.trim() != "ACK" {
        return Err(std::io::Error::other(format!("unexpected reply {ack:?}")));
    }
    stream.set_read_timeout(None)?;
    Ok(stream)
}

/// `Ok(None)` when Docker isn't reachable. Postgres is tuned for throwaway
/// test data: nothing is flushed to disk, and enough connections for every
/// test running in parallel.
async fn start_containers() -> Result<Option<(SharedInfra, SharedContainers)>, String> {
    let run_id = Uuid::now_v7().simple().to_string();
    // Doubles as the "is Docker reachable" check.
    let reaper = match start_reaper(&run_id).await {
        Ok(reaper) => reaper,
        Err(err) => {
            eprintln!(
                "docker unavailable ({err}), falling back to the local Postgres \
                 cluster (see PROGRESS.md) — this run has no RustFS or NATS"
            );
            return Ok(None);
        }
    };
    let postgres = Postgres::default()
        .with_tag("17-alpine")
        .with_cmd([
            "postgres",
            "-c",
            "fsync=off",
            "-c",
            "synchronous_commit=off",
            "-c",
            "full_page_writes=off",
            "-c",
            "max_connections=1000",
        ])
        .with_label(RUN_LABEL, &run_id)
        .start()
        .await
        .map_err(|err| format!("start postgres: {err}"))?;
    // MinIO no longer publishes images on Docker Hub, and quay.io started
    // 401ing anonymous pulls of the pinned tag this harness used to rely
    // on -- RustFS is S3-API-compatible and still pulls cleanly from Hub.
    let rustfs = GenericImage::new("rustfs/rustfs", "latest")
        .with_exposed_port(9000.tcp())
        .with_wait_for(WaitFor::http(
            HttpWaitStrategy::new("/health/ready").with_expected_status_code(200_u16),
        ))
        .with_env_var("RUSTFS_ACCESS_KEY", "minioadmin")
        .with_env_var("RUSTFS_SECRET_KEY", "minioadmin")
        .with_env_var("RUSTFS_VOLUMES", "/data/rustfs0")
        .with_env_var("RUSTFS_ADDRESS", "0.0.0.0:9000")
        .with_label(RUN_LABEL, &run_id)
        .start()
        .await
        .map_err(|err| format!("start rustfs: {err}"))?;
    let nats = Nats::default()
        .with_label(RUN_LABEL, &run_id)
        .start()
        .await
        .map_err(|err| format!("start nats: {err}"))?;
    let infra = SharedInfra {
        postgres_port: postgres
            .get_host_port_ipv4(5432)
            .await
            .map_err(|err| format!("postgres port: {err}"))?,
        s3_port: rustfs
            .get_host_port_ipv4(9000)
            .await
            .map_err(|err| format!("rustfs port: {err}"))?,
        nats_port: nats
            .get_host_port_ipv4(4222)
            .await
            .map_err(|err| format!("nats port: {err}"))?,
    };

    let admin = PgPoolOptions::new()
        .max_connections(1)
        .connect(&infra.postgres_url("postgres"))
        .await
        .map_err(|err| format!("connect to postgres: {err}"))?;
    sqlx::query(sqlx::AssertSqlSafe(format!(
        "CREATE DATABASE \"{CONTROL_TEMPLATE}\""
    )))
    .execute(&admin)
    .await
    .map_err(|err| format!("create control template: {err}"))?;
    admin.close().await;
    // Closed afterwards: a template can't be copied while anyone is connected.
    let template = PgPoolOptions::new()
        .max_connections(1)
        .connect(&infra.postgres_url(CONTROL_TEMPLATE))
        .await
        .map_err(|err| format!("connect to control template: {err}"))?;
    mlms_db::CONTROL_MIGRATOR
        .run(&template)
        .await
        .map_err(|err| format!("migrate control template: {err}"))?;
    template.close().await;

    Ok(Some((
        infra,
        SharedContainers {
            _reaper: reaper,
            _postgres: postgres,
            _rustfs: rustfs,
            _nats: nats,
        },
    )))
}

/// In-memory state for [`start_fake_bucket_server`]: which bucket names have
/// been created, and each object's bytes keyed by `{bucket}/{key}`.
#[derive(Clone, Default)]
struct FakeS3 {
    buckets: Arc<Mutex<HashSet<String>>>,
    objects: Arc<Mutex<HashMap<String, Vec<u8>>>>,
}

/// A minimal but *real* stand-in for RustFS/S3, only for
/// [`TestEnv::start_local`]: path-style bucket/object addressing
/// (`mlms_storage::client` already sets `force_path_style(true)`, which is
/// what makes this simple single-server shape work at all), storing and
/// returning real bytes rather than the bare `200 OK` this used to answer
/// with. Enough for `ensure_bucket`'s `HeadBucket`/`CreateBucket` (via the
/// real `aws-sdk-s3` client — `HeadBucket`'s 404-means-missing check reads
/// only the raw HTTP status, not a parsed AWS XML error body, so a bare 404
/// here is sufficient) and for `HeadObject`/`DeleteObject` (same client), plus
/// genuine presigned-URL `PUT`/`GET` round trips from a plain HTTP client
/// (`ureq`, in `coursework.rs`/`enrollment_and_content.rs`) — this server
/// never checks the presigned URL's signature, only stores/serves bytes by
/// path. No AWS request/response XML is ever produced or parsed on this
/// side; every `aws-sdk-s3` operation this harness triggers has every field
/// in its output type optional, so an empty-bodied response deserializes
/// fine. Spawned and left running for the test process's lifetime: dropping
/// a `JoinHandle` doesn't abort the task, so nothing needs to hold on to it.
async fn start_fake_bucket_server() -> u16 {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind fake bucket server");
    let port = listener.local_addr().expect("local addr").port();
    let app = Router::new()
        .fallback(fake_s3_handler)
        .with_state(FakeS3::default());
    tokio::spawn(async move {
        axum::serve(listener, app)
            .await
            .expect("serve fake bucket server");
    });
    port
}

/// A spawned OS process, killed on drop — `std::process::Child` alone
/// doesn't do this (dropping it just detaches). Only ever wraps the actual
/// `nats-server` process directly, so a plain `kill()` is enough (unlike
/// `pgbouncer_pooling.rs`'s own `PgBouncer`, `nats-server` isn't spawned
/// through `sudo`, so there's no forked monitor process to worry about
/// orphaning it).
struct ChildProcess(std::process::Child);

impl Drop for ChildProcess {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// Starts a real local `nats-server`, only for [`TestEnv::start_local`] and
/// only when the binary is on `PATH` (for example after `apt-get install
/// nats-server`). Without one, `events` stays `None` rather than this
/// harness assuming infrastructure that isn't guaranteed present. No auth, no config file
/// needed (unlike `pgbouncer_pooling.rs`'s own PgBouncer, which needs both
/// to reach the local Postgres cluster) — a bare `nats-server -p <port>` is
/// already exactly what `mlms_tenancy::events::TenantEvents` needs to
/// connect to for real pub/sub.
async fn start_local_nats() -> Option<(ChildProcess, u16)> {
    if !std::process::Command::new("sh")
        .args(["-c", "command -v nats-server"])
        .stdout(std::process::Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
    {
        eprintln!(
            "no local nats-server binary on PATH; `events` stays None \
             (`apt-get install nats-server` would add one, but it isn't assumed present)"
        );
        return None;
    }

    let port = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind a free port")
        .local_addr()
        .expect("local addr")
        .port();
    let child = std::process::Command::new("nats-server")
        .args(["-a", "127.0.0.1", "-p", &port.to_string()])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .expect("spawn nats-server");
    let mut child = ChildProcess(child);

    for _ in 0..50 {
        if tokio::net::TcpStream::connect(("127.0.0.1", port))
            .await
            .is_ok()
        {
            return Some((child, port));
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    let _ = child.0.kill();
    let _ = child.0.wait();
    None
}

/// Handles every request path-style S3 addressing sends this harness:
/// `/{bucket}` (`HeadBucket`/`CreateBucket`) or `/{bucket}/{key...}`
/// (`HeadObject`/`PutObject`/`GetObject`/`DeleteObject`, the last three via
/// both the SDK and a plain presigned-URL client).
async fn fake_s3_handler(
    State(state): State<FakeS3>,
    method: Method,
    uri: Uri,
    body: Bytes,
) -> Response {
    let path = uri.path().trim_start_matches('/');
    let mut segments = path.splitn(2, '/');
    let bucket = segments.next().unwrap_or_default().to_owned();
    let key = segments.next();

    match (method, key) {
        (Method::HEAD, None) => {
            if state.buckets.lock().expect("lock").contains(&bucket) {
                StatusCode::OK.into_response()
            } else {
                StatusCode::NOT_FOUND.into_response()
            }
        }
        (Method::PUT, None) => {
            state.buckets.lock().expect("lock").insert(bucket);
            StatusCode::OK.into_response()
        }
        (Method::HEAD, Some(key)) => {
            if state
                .objects
                .lock()
                .expect("lock")
                .contains_key(&format!("{bucket}/{key}"))
            {
                StatusCode::OK.into_response()
            } else {
                StatusCode::NOT_FOUND.into_response()
            }
        }
        (Method::PUT, Some(key)) => {
            state
                .objects
                .lock()
                .expect("lock")
                .insert(format!("{bucket}/{key}"), body.to_vec());
            StatusCode::OK.into_response()
        }
        (Method::GET, Some(key)) => {
            match state
                .objects
                .lock()
                .expect("lock")
                .get(&format!("{bucket}/{key}"))
                .cloned()
            {
                Some(bytes) => bytes.into_response(),
                None => StatusCode::NOT_FOUND.into_response(),
            }
        }
        (Method::DELETE, Some(key)) => {
            state
                .objects
                .lock()
                .expect("lock")
                .remove(&format!("{bucket}/{key}"));
            StatusCode::NO_CONTENT.into_response()
        }
        _ => StatusCode::METHOD_NOT_ALLOWED.into_response(),
    }
}

/// The token in the newest verification link emailed to `to`.
pub fn verification_token(outbox: &mlms_mail::Outbox, to: &str) -> String {
    let email = outbox.last_to(to).expect("verification email");
    let start = email.text.find("token=").expect("link with token") + "token=".len();
    email.text[start..]
        .split_whitespace()
        .next()
        .expect("token")
        .to_owned()
}

pub async fn send(app: &Router, request: Request<Body>) -> (StatusCode, Value) {
    let response = app.clone().oneshot(request).await.expect("response");
    let status = response.status();
    let bytes = to_bytes(response.into_body(), usize::MAX)
        .await
        .expect("body");
    let json = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    (status, json)
}

/// A request to a tenant host, optionally authenticated and with a JSON body.
pub async fn call(
    app: &Router,
    method: Method,
    host: &str,
    uri: &str,
    token: Option<&str>,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let mut builder = Request::builder()
        .method(method)
        .uri(uri)
        .header(header::HOST, host);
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
    send(app, request).await
}
