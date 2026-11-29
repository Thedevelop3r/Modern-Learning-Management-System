//! Independent `RateLimiter`s that attach the same `RedisStore` share one
//! allowance instead of each enforcing its own (PLAN.md §8) — the gap a
//! plain in-memory limiter has across replicas. Runs against a real Docker
//! Valkey container when Docker is reachable, or a real local
//! `redis-server`/`valkey-server` binary spawned on a free port otherwise —
//! the same "no-Docker fallback" the PgBouncer and NATS tests use for
//! their own Docker-only dependencies (see
//! `bins/lms-api/tests/common::start_local_nats`), so this doesn't need
//! Docker any more than the rest of this workspace's e2e suites do.
//! Explains itself and passes trivially if neither is available.

use std::process::{Child, Command, Stdio};

use mlms_http_common::rate_limit::{ClientIp, RateLimiter, RedisStore};
use testcontainers_modules::testcontainers::ContainerAsync;
use testcontainers_modules::testcontainers::runners::AsyncRunner;
use testcontainers_modules::valkey::{VALKEY_PORT, Valkey};

/// A spawned OS process, killed on drop — `std::process::Child` alone
/// doesn't do this (dropping it just detaches). Mirrors
/// `bins/lms-api/tests/common::ChildProcess`'s own shape; this crate has no
/// access to that one, being a different crate.
struct ChildProcess(Child);

impl Drop for ChildProcess {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// Starts a real local `redis-server` (or `valkey-server`, if that's what's
/// on `PATH` instead — either speaks the same protocol this test's own
/// `RedisStore` client needs), only when one is installed. `None` when
/// it doesn't, mirroring `start_local_nats`'s own "explain and let the
/// caller skip" shape rather than asserting infrastructure this project has
/// never guaranteed.
async fn start_local_redis() -> Option<(ChildProcess, u16)> {
    let binary = ["redis-server", "valkey-server"].into_iter().find(|bin| {
        Command::new("sh")
            .args(["-c", &format!("command -v {bin}")])
            .stdout(Stdio::null())
            .status()
            .is_ok_and(|status| status.success())
    })?;

    let port = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind a free port")
        .local_addr()
        .expect("local addr")
        .port();
    let child = Command::new(binary)
        .args([
            "--port",
            &port.to_string(),
            "--bind",
            "127.0.0.1",
            "--save",
            "",
            "--daemonize",
            "no",
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap_or_else(|err| panic!("spawn {binary}: {err}"));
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

/// Keeps whichever backend is running alive for the test's lifetime —
/// dropping either variant tears down what it holds (the container's own
/// `Drop`, or [`ChildProcess`]'s). Never read otherwise, just held.
#[allow(dead_code)]
enum RedisBackend {
    Container(Box<ContainerAsync<Valkey>>),
    Local(ChildProcess),
}

/// The Redis-protocol URL to test against, plus whatever's serving it: a
/// real Docker Valkey container when Docker is reachable (checked by the
/// one signal that actually matters: whether starting it works), or a real
/// local server process otherwise. `None` when neither is available —
/// the caller explains and returns early rather than failing, the same
/// shape `TestEnv::start_with`'s own Docker-unavailable fallback uses.
async fn start_redis() -> Option<(RedisBackend, String)> {
    match Valkey::default().start().await {
        Ok(valkey) => {
            let port = valkey
                .get_host_port_ipv4(VALKEY_PORT)
                .await
                .expect("valkey port");
            Some((
                RedisBackend::Container(Box::new(valkey)),
                format!("redis://127.0.0.1:{port}"),
            ))
        }
        Err(err) => {
            eprintln!(
                "docker unavailable ({err}), falling back to a local redis-server/\
                 valkey-server binary"
            );
            let (child, port) = start_local_redis().await?;
            Some((
                RedisBackend::Local(child),
                format!("redis://127.0.0.1:{port}"),
            ))
        }
    }
}

#[tokio::test]
async fn two_limiters_sharing_a_store_enforce_one_allowance() {
    let Some((_backend, url)) = start_redis().await else {
        eprintln!(
            "no Docker and no local redis-server/valkey-server binary on PATH; \
             skipping (see PROGRESS.md)"
        );
        return;
    };

    // Two independent limiters -- standing in for two replicas -- each
    // allow 2/minute on their own, but attach the same store, so together
    // they only allow 2, not 4.
    let replica_a = RateLimiter::per_minute("shared", 2, "slow down");
    replica_a.attach_store(RedisStore::connect(&url).await.expect("connect a"));
    let replica_b = RateLimiter::per_minute("shared", 2, "slow down");
    replica_b.attach_store(RedisStore::connect(&url).await.expect("connect b"));

    let client = ClientIp(Some("203.0.113.7".parse().expect("ip")));
    assert!(replica_a.check(client).await.is_ok());
    assert!(replica_b.check(client).await.is_ok());
    // The shared allowance is already spent, on either replica.
    assert!(replica_a.check(client).await.is_err());
    assert!(replica_b.check(client).await.is_err());

    // A different client has its own, fresh allowance.
    let other = ClientIp(Some("203.0.113.8".parse().expect("ip")));
    assert!(replica_a.check(other).await.is_ok());
}

#[tokio::test]
async fn a_limiter_with_no_store_attached_still_enforces_its_own_limit() {
    // No Docker, no attach_store call: exactly how every limiter in this
    // workspace's other e2e suites runs today, and how any process runs
    // before Redis is reachable at startup.
    let limiter = RateLimiter::per_minute("unattached", 1, "slow down");
    let client = ClientIp(Some("203.0.113.9".parse().expect("ip")));
    assert!(limiter.check(client).await.is_ok());
    assert!(limiter.check(client).await.is_err());
}
