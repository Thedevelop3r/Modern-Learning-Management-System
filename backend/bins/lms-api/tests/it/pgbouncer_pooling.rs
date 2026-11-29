//! Verifies sqlx's server-side prepared statements survive PgBouncer's
//! `pool_mode = transaction` — the one open question `infra/docker/
//! pgbouncer.ini`'s own comment and PROGRESS.md's N3 entry left explicitly
//! unverified ("has a well-known interaction with server-side prepared
//! statements ... that needs verifying against this exact PgBouncer version
//! before anything routes through it for real"). Uses a real local
//! (non-Docker) PgBouncer, when one is installed — see
//! [`start_local_pgbouncer`]'s own doc comment for exactly what "when
//! available" means here.
//!
//! `tenant_databases.host`/`.port` already flow straight through to each
//! tenant's own `tenant_resources` row at provisioning time
//! (`bins/provisioner`) and from there into `mlms_db::connect_tenant_lazy`
//! with no other code change needed — so "wiring PgBouncer in" turns out to
//! be exactly what this file does: pointing those two settings at a running
//! PgBouncer instead of straight at Postgres, `admin_url` (used only for
//! DDL like `CREATE DATABASE`/`CREATE ROLE`, and unsuited to transaction
//! pooling) deliberately left untouched.

use crate::common;

#[cfg(unix)]
use std::net::TcpStream;
#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
#[cfg(unix)]
use std::process::Stdio;
use std::process::{Child, Command};
#[cfg(unix)]
use std::time::Duration;

use axum::http::{Method, StatusCode};
use common::{LOCAL_POSTGRES_ADMIN_URL, TestEnv, call};
use serde_json::{Value, json};
use sqlx::postgres::PgPoolOptions;
use uuid::Uuid;

struct PgBouncer {
    /// The `sudo` wrapper's own child handle — killing it alone isn't
    /// enough: `sudo` forks a monitor process that forwards signals to the
    /// real `pgbouncer` it execs, but a `SIGKILL` to the monitor can't be
    /// forwarded (it can't be caught at all), which orphans `pgbouncer`
    /// under init instead of ending it — confirmed by watching that happen
    /// with `child.kill()` alone during this file's own development.
    child: Child,
    /// The actual `pgbouncer` process's own pid, found via `pgrep` against
    /// its unique config path — killed directly in `Drop`, since this
    /// process already runs as `root` and needs no `sudo` to do that.
    pid: u32,
    port: u16,
}

impl Drop for PgBouncer {
    fn drop(&mut self) {
        let _ = Command::new("kill")
            .args(["-9", &self.pid.to_string()])
            .status();
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Starts a real local PgBouncer (`pool_mode = transaction`) against the
/// same local Postgres cluster [`common::LOCAL_POSTGRES_ADMIN_URL`] points
/// at, mirroring `infra/docker/pgbouncer.ini`'s own config (dynamic
/// `auth_query` against `pg_shadow`, `max_prepared_statements = 100` —
/// PgBouncer 1.21+'s actual fix for this file's whole question).
///
/// `None` if there is no `pgbouncer` binary on `PATH` (`apt-get install
/// pgbouncer` adds one). Without it this test explains itself and passes
/// trivially, the same shape `TestEnv::start`'s own Docker-unavailable
/// fallback uses, rather than failing on missing infrastructure.
///
/// PgBouncer refuses to run as `root`, so when the tests run as root this
/// launches it as the `postgres` OS user (the
/// one that already owns the local Postgres cluster) via `sudo -u
/// postgres`, which needs passwordless sudo for that user.
/// `None` unconditionally on non-Unix: every step below (`sh -c`, `sudo -u
/// postgres`, Unix file-permission bits, `pgrep`) is Unix-specific, same as
/// the local Postgres cluster and PgBouncer binary this whole test harness
/// assumes -- there's no Windows equivalent to fall back to, just the same
/// "not available here" skip this function already does for a missing
/// `pgbouncer` binary on PATH.
#[cfg(not(unix))]
fn start_local_pgbouncer(_scratch: &Path) -> Option<PgBouncer> {
    None
}

#[cfg(unix)]
fn start_local_pgbouncer(scratch: &Path) -> Option<PgBouncer> {
    if !Command::new("sh")
        .args(["-c", "command -v pgbouncer"])
        .stdout(Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
    {
        eprintln!(
            "no local pgbouncer binary on PATH; skipping (see PROGRESS.md — \
             `apt-get install pgbouncer` would add one, but it isn't assumed present)"
        );
        return None;
    }

    // A free port, not a fixed one: this binary's own two tests would
    // otherwise race for the same port when `cargo test` runs them
    // concurrently (the default), same trick `start_fake_bucket_server`
    // uses in `common/mod.rs`.
    let port = std::net::TcpListener::bind("127.0.0.1:0")
        .expect("bind a free port")
        .local_addr()
        .expect("local addr")
        .port();
    let ini_path = scratch.join("pgbouncer.ini");
    let userlist_path = scratch.join("userlist.txt");
    std::fs::write(&userlist_path, "\"postgres\" \"postgres\"\n").expect("write userlist");
    std::fs::write(
        &ini_path,
        format!(
            "[databases]\n\
             * = host=127.0.0.1 port=5432 auth_user=postgres\n\
             \n\
             [pgbouncer]\n\
             listen_addr = 127.0.0.1\n\
             listen_port = {port}\n\
             auth_type = scram-sha-256\n\
             auth_file = {}\n\
             auth_user = postgres\n\
             auth_query = SELECT usename, passwd FROM pg_shadow WHERE usename=$1\n\
             pool_mode = transaction\n\
             max_client_conn = 200\n\
             default_pool_size = 20\n\
             max_prepared_statements = 100\n\
             admin_users = postgres\n\
             ignore_startup_parameters = extra_float_digits\n\
             logfile = {}\n",
            userlist_path.display(),
            scratch.join("pgbouncer.log").display(),
        ),
    )
    .expect("write pgbouncer.ini");
    // This process runs as root; pgbouncer will run as `postgres` (below),
    // so every file it needs to read or write here must be world-accessible.
    std::fs::set_permissions(scratch, std::fs::Permissions::from_mode(0o777))
        .expect("chmod scratch dir");
    for path in [&ini_path, &userlist_path] {
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o666))
            .expect("chmod config file");
    }

    let mut child = Command::new("sudo")
        .args(["-u", "postgres", "pgbouncer"])
        .arg(&ini_path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("spawn pgbouncer");

    for _ in 0..50 {
        if TcpStream::connect(("127.0.0.1", port)).is_ok() {
            let pid = find_pid_by_ini(&ini_path).expect("find the real pgbouncer pid");
            return Some(PgBouncer { child, pid, port });
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    let _ = child.kill();
    let _ = child.wait();
    None
}

/// The actual `pgbouncer` process's pid, found by `pgrep`ing for a
/// `postgres`-owned process whose command line names `ini_path` (unique per
/// test run, a fresh UUID-named scratch directory) — restricted to the
/// `postgres` user specifically to exclude `sudo`'s own root-owned monitor
/// process, which also has `ini_path` in its argv but isn't the process
/// [`PgBouncer::child`]'s own doc comment explains why killing alone isn't
/// enough.
#[cfg(unix)]
fn find_pid_by_ini(ini_path: &Path) -> Option<u32> {
    let output = Command::new("pgrep")
        .args(["-u", "postgres", "-f", &ini_path.display().to_string()])
        .output()
        .ok()?;
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .find_map(|line| line.trim().parse().ok())
}

fn text(value: &Value) -> String {
    value.as_str().expect("string").to_owned()
}

#[tokio::test]
async fn prepared_statements_survive_transaction_pooling_under_raw_concurrent_load() {
    let scratch = tempdir();
    let Some(bouncer) = start_local_pgbouncer(scratch.path()) else {
        return;
    };

    let pool = PgPoolOptions::new()
        .max_connections(5)
        .connect(&format!(
            "postgres://postgres:postgres@127.0.0.1:{}/postgres",
            bouncer.port
        ))
        .await
        .expect("connect through pgbouncer");

    // 20 concurrent tasks, each its own autocommit query with no explicit
    // transaction — exactly the shape that would expose a stale
    // server-side-prepared-statement mismatch if PgBouncer handed a logical
    // client connection a different backend session between calls.
    let mut tasks = Vec::new();
    for i in 0..20 {
        let pool = pool.clone();
        tasks.push(tokio::spawn(async move {
            for j in 0..25i32 {
                let n = i * 1000 + j;
                let (value,): (i32,) = sqlx::query_as("SELECT $1::int")
                    .bind(n)
                    .fetch_one(&pool)
                    .await
                    .unwrap_or_else(|err| panic!("query {n} failed: {err:#}"));
                assert_eq!(value, n);
            }
        }));
    }
    for task in tasks {
        task.await.expect("task panicked");
    }
}

#[tokio::test]
async fn real_tenant_traffic_works_through_pgbouncer() {
    let scratch = tempdir();
    let Some(bouncer) = start_local_pgbouncer(scratch.path()) else {
        return;
    };
    let port = bouncer.port;

    // `admin_url` stays pointed straight at Postgres (DDL like `CREATE
    // DATABASE`/`CREATE ROLE` doesn't belong behind a transaction-pooled
    // proxy) — only `tenant_databases.host`/`.port`, the two settings that
    // flow into every tenant's own `tenant_resources` row and from there
    // into every ordinary request's connection pool.
    let env = TestEnv::start_local_with(|settings| {
        settings.tenant_databases.host = "127.0.0.1".into();
        settings.tenant_databases.port = port;
    })
    .await;
    assert_eq!(
        env.settings.tenant_databases.admin_url, LOCAL_POSTGRES_ADMIN_URL,
        "admin DDL must stay off the pooler"
    );

    let (host, owner) = env.organization("pgb1", "owner@pgb1.edu.pk").await;

    // A representative slice of ordinary, unwrapped-transaction request
    // traffic — the shape `lms-api`'s handlers actually issue (a bare
    // `sqlx::query(...).fetch_one(access.db())`, no explicit `BEGIN`) —
    // through PgBouncer, proving genuine production code paths survive
    // pooling, not just a synthetic query in isolation.
    let lms = &env.lms;
    let send = |method: Method, uri: &str, body: Option<Value>| {
        let (host, uri, owner) = (host.clone(), uri.to_owned(), owner.clone());
        async move { call(lms, method, &host, &uri, Some(&owner), body).await }
    };

    let (status, campus) = send(
        Method::POST,
        "/v1/campuses",
        Some(json!({"code": "LHR", "name": "Lahore"})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{campus}");
    let campus_id = text(&campus["id"]);

    let (status, dept) = send(
        Method::POST,
        "/v1/departments",
        Some(json!({"code": "CS", "name": "Computer Science", "campus_id": campus_id})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{dept}");

    let (status, ann) = send(
        Method::POST,
        "/v1/announcements",
        Some(json!({"scope_type": "organization", "title": "Hello", "body": "Через PgBouncer"})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{ann}");

    // Enough repeated reads (each its own fresh autocommit round trip, so
    // each one is a fresh chance for PgBouncer to hand out a different
    // backend session) to make a fluke pass implausible.
    for _ in 0..15 {
        let (status, list) = send(Method::GET, "/v1/announcements", None).await;
        assert_eq!(status, StatusCode::OK, "{list}");
        assert_eq!(list.as_array().map(Vec::len), Some(1));
    }
}

/// A fresh scratch directory for one test's PgBouncer config, cleaned up
/// when it's dropped.
struct ScratchDir(std::path::PathBuf);

impl ScratchDir {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!("pgbouncer-test-{}", Uuid::now_v7()));
        std::fs::create_dir_all(&path).expect("create scratch dir");
        Self(path)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for ScratchDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn tempdir() -> ScratchDir {
    ScratchDir::new()
}
