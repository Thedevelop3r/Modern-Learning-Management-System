//! Provisioner: allocates resources for newly signed-up organisations
//! (PLAN.md §5, ADR 0003).
//!
//! Jobs are claimed from the control database's `provisioning_jobs` table
//! with `FOR UPDATE SKIP LOCKED`, so several provisioners can run safely.
//! Every step is idempotent: a crashed or retried job simply runs again.

use std::future::Future;
use std::time::Duration;

use anyhow::Context;
use mlms_config::{DomainSettings, Settings};
use mlms_core::{TenantId, new_id};
use mlms_db::{TENANT_MIGRATOR, TenantConnection};
use mlms_domains::Verifier;
use mlms_secrets::SecretBox;
use mlms_storage::{KmsClient, S3Client};
use mlms_tenancy::TenantEvents;
use serde::Deserialize;
use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
use sqlx::{AssertSqlSafe, ConnectOptions, PgPool};
use uuid::Uuid;

const POLL_INTERVAL: Duration = Duration::from_secs(1);
/// How often expired signups are purged and due custom domains re-checked.
const MAINTENANCE_INTERVAL: Duration = Duration::from_secs(600);
const MAX_ATTEMPTS: i32 = 5;
const MAX_BACKOFF_SECS: f64 = 300.0;
const TENANT_DB_PASSWORD_LEN: usize = 40;

/// Claims the oldest runnable job: pending and due, or running with an expired lock
/// (its previous provisioner crashed).
const CLAIM_JOB_SQL: &str = "\
UPDATE provisioning_jobs
SET status = 'running', attempts = attempts + 1,
    locked_until = now() + interval '5 minutes', updated_at = now()
WHERE id = (
    SELECT id FROM provisioning_jobs
    WHERE kind = 'provision'
      AND ((status = 'pending' AND run_after <= now())
           OR (status = 'running' AND locked_until < now()))
    ORDER BY created_at
    FOR UPDATE SKIP LOCKED
    LIMIT 1
)
RETURNING id, tenant_id, payload, attempts";

pub struct Provisioner {
    control: PgPool,
    /// Privileged connection to the tenant Postgres cluster (CREATEDB, CREATEROLE).
    admin: PgPool,
    s3: S3Client,
    /// `None` unless `object_storage.kms` is configured; without it a
    /// tenant's bucket keeps whatever default encryption S3/MinIO/R2 itself applies.
    kms: Option<KmsClient>,
    secrets: SecretBox,
    region: String,
    tenant_db_host: String,
    tenant_db_port: u16,
    bucket_prefix: String,
    verifier: Verifier,
    domains: DomainSettings,
    /// Publishes custom-domain status changes so `lms-api` processes' tenant
    /// caches don't have to wait out their TTL. `None` when NATS isn't
    /// reachable, or in tests that don't set one up; the status change still
    /// applies, just without that shortcut.
    events: Option<TenantEvents>,
}

/// Outcome of one custom domain re-check pass.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct DomainRecheck {
    pub checked: usize,
    /// Active domains that reached the failure limit and stopped being served.
    pub disabled: usize,
    /// Misconfigured domains whose record is back.
    pub restored: usize,
}

#[derive(sqlx::FromRow)]
struct Job {
    id: Uuid,
    tenant_id: Uuid,
    payload: sqlx::types::Json<serde_json::Value>,
    attempts: i32,
}

#[derive(Deserialize)]
struct AdminSeed {
    display_name: String,
    email: String,
    password_hash: String,
}

struct TenantNames {
    database: String,
    role: String,
    bucket: String,
    /// `alias/{kms_alias}`'s own target: the per-tenant encryption key
    /// paired with `bucket` via the shared tenant uuid even
    /// though `ensure_tenant_bucket_key` is a no-op without `object_storage.kms`.
    kms_alias: String,
}

impl TenantNames {
    fn new(tenant_id: TenantId, bucket_prefix: &str) -> Self {
        let id = tenant_id.as_uuid().simple().to_string();
        Self {
            database: format!("tenant_{id}"),
            role: format!("tenant_{id}"),
            bucket: mlms_storage::tenant_bucket_name(bucket_prefix, tenant_id),
            kms_alias: mlms_storage::tenant_kms_alias(bucket_prefix, tenant_id),
        }
    }
}

impl Provisioner {
    pub fn from_settings(settings: &Settings) -> anyhow::Result<Self> {
        let control = mlms_db::connect_lazy(&settings.control_database)
            .context("configuring control database pool")?;

        // Statements sent on this pool contain generated passwords: never log them.
        let admin_options: PgConnectOptions = settings
            .tenant_databases
            .admin_url
            .parse()
            .context("parsing tenant cluster admin URL")?;
        let admin = PgPoolOptions::new()
            .max_connections(2)
            .acquire_timeout(Duration::from_secs(10))
            .connect_lazy_with(admin_options.disable_statement_logging());

        let secrets =
            SecretBox::from_hex(&settings.secrets.encryption_key).context("loading secrets key")?;

        Ok(Self {
            control,
            admin,
            s3: mlms_storage::client(&settings.object_storage),
            kms: KmsClient::from_settings(&settings.object_storage.kms),
            secrets,
            region: settings.region.clone(),
            tenant_db_host: settings.tenant_databases.host.clone(),
            tenant_db_port: settings.tenant_databases.port,
            bucket_prefix: settings.object_storage.bucket_prefix.clone(),
            verifier: Verifier::system().context("configuring the DNS resolver")?,
            domains: settings.domains.clone(),
            events: None,
        })
    }

    /// Replaces the DNS verifier (tests use fixed records).
    pub fn with_verifier(mut self, verifier: Verifier) -> Self {
        self.verifier = verifier;
        self
    }

    /// Attaches an event publisher (tests wire this to a test NATS container).
    pub fn with_events(mut self, events: TenantEvents) -> Self {
        self.events = Some(events);
        self
    }

    /// Processes jobs until `shutdown` completes.
    pub async fn run_until(&self, shutdown: impl Future<Output = ()>) {
        tokio::pin!(shutdown);
        let mut next_maintenance = tokio::time::Instant::now();
        loop {
            if tokio::time::Instant::now() >= next_maintenance {
                next_maintenance += MAINTENANCE_INTERVAL;
                match self.purge_expired_signups().await {
                    Ok(0) => {}
                    Ok(purged) => tracing::info!(purged, "removed expired unverified signups"),
                    Err(err) => tracing::error!("purging expired signups failed: {err:#}"),
                }
                if let Err(err) = self.recheck_domains().await {
                    tracing::error!("re-checking custom domains failed: {err:#}");
                }
                if let Err(err) = self.recheck_mail_domains().await {
                    tracing::error!("re-checking sending domains failed: {err:#}");
                }
            }
            let processed = match self.run_once().await {
                Ok(processed) => processed,
                Err(err) => {
                    tracing::error!("provisioning loop error: {err:#}");
                    false
                }
            };
            let delay = if processed {
                Duration::ZERO
            } else {
                POLL_INTERVAL
            };
            tokio::select! {
                () = &mut shutdown => break,
                () = tokio::time::sleep(delay) => {}
            }
        }
        tracing::info!("provisioner stopped");
    }

    /// Deletes organisations whose signup was never verified and whose
    /// verification link has expired. Returns how many were removed.
    pub async fn purge_expired_signups(&self) -> anyhow::Result<u64> {
        let result = sqlx::query(
            "DELETE FROM organizations o USING signup_verifications v \
             WHERE v.tenant_id = o.id AND o.status = 'pending_verification' \
               AND v.expires_at <= now()",
        )
        .execute(&self.control)
        .await
        .context("purging expired signups")?;
        Ok(result.rows_affected())
    }

    /// Re-checks the ownership record of active and misconfigured custom
    /// domains that are due. After `domains.max_failed_checks` failures in a
    /// row a domain is marked `misconfigured` and no longer served (stale DNS
    /// must not keep pointing at an organisation); a passing check restores it.
    pub async fn recheck_domains(&self) -> anyhow::Result<DomainRecheck> {
        let due: Vec<(String, String, String)> = sqlx::query_as(
            "SELECT hostname, verification_token, status FROM domains \
             WHERE status IN ('active', 'misconfigured') \
               AND (last_checked_at IS NULL \
                    OR last_checked_at <= now() - make_interval(secs => $1)) \
             ORDER BY last_checked_at NULLS FIRST LIMIT 200",
        )
        .bind(self.domains.recheck_interval_secs as f64)
        .fetch_all(&self.control)
        .await
        .context("listing domains due for a check")?;

        let mut report = DomainRecheck::default();
        for (hostname, token, status) in due {
            report.checked += 1;
            match self.verifier.check(&hostname, &token).await {
                Ok(()) => {
                    sqlx::query(
                        "UPDATE domains SET status = 'active', last_checked_at = now(), \
                         check_error = NULL, failed_checks = 0 WHERE hostname = $1",
                    )
                    .bind(&hostname)
                    .execute(&self.control)
                    .await?;
                    if status == "misconfigured" {
                        report.restored += 1;
                        tracing::info!(%hostname, "custom domain verified again; serving it");
                    }
                }
                Err(err) => {
                    // SET expressions see the row as it was, so both CASEs
                    // test the same new failure count.
                    let new_status: String = sqlx::query_scalar(
                        "UPDATE domains SET last_checked_at = now(), check_error = $2, \
                             failed_checks = failed_checks + 1, \
                             status = CASE WHEN failed_checks + 1 >= $3 \
                                 THEN 'misconfigured' ELSE status END, \
                             is_primary = CASE WHEN failed_checks + 1 >= $3 \
                                 THEN false ELSE is_primary END \
                         WHERE hostname = $1 RETURNING status",
                    )
                    .bind(&hostname)
                    .bind(err.to_string())
                    .bind(self.domains.max_failed_checks)
                    .fetch_one(&self.control)
                    .await?;
                    if status == "active" && new_status == "misconfigured" {
                        report.disabled += 1;
                        tracing::warn!(%hostname, "custom domain failed its checks; no longer serving it: {err}");
                        if let Some(events) = &self.events {
                            events.publish_domain_changed(&hostname).await;
                        }
                    }
                }
            }
        }
        Ok(report)
    }

    /// Re-checks DNS records (SPF, DMARC, and DKIM TXT when not SES-managed)
    /// for verified and misconfigured sending domains that are due. Marks a
    /// domain `misconfigured` after `domains.max_failed_checks` consecutive
    /// failures so outgoing mail falls back to the platform address.
    pub async fn recheck_mail_domains(&self) -> anyhow::Result<DomainRecheck> {
        #[derive(sqlx::FromRow)]
        struct MailDomainRow {
            id: Uuid,
            domain: String,
            status: String,
            dkim_selector: String,
            dkim_token: String,
            dkim_tokens: Option<Vec<String>>,
        }
        let due: Vec<MailDomainRow> = sqlx::query_as(
            "SELECT id, domain, status, dkim_selector, dkim_token, dkim_tokens \
             FROM mail_domains \
             WHERE status IN ('verified', 'misconfigured') \
               AND (last_checked_at IS NULL \
                    OR last_checked_at <= now() - make_interval(secs => $1)) \
             ORDER BY last_checked_at NULLS FIRST LIMIT 200",
        )
        .bind(self.domains.recheck_interval_secs as f64)
        .fetch_all(&self.control)
        .await
        .context("listing mail domains due for a check")?;

        let mut report = DomainRecheck::default();
        for row in due {
            report.checked += 1;
            let spf_ok = self
                .verifier
                .txt_records(&row.domain)
                .await
                .map(|records| {
                    records
                        .iter()
                        .any(|r| r.starts_with("v=spf1") && r.contains("spf.modernlms.app"))
                })
                .unwrap_or(false);
            let dmarc_ok = self
                .verifier
                .txt_records(&format!("_dmarc.{}", row.domain))
                .await
                .map(|records| records.iter().any(|r| r.starts_with("v=DMARC1")))
                .unwrap_or(false);
            let dkim_ok = if row.dkim_tokens.is_some() {
                // SES-managed Easy DKIM CNAMEs are verified via SES; keep passing
                // here when DNS SPF/DMARC remain healthy.
                true
            } else {
                self.verifier
                    .txt_records(&format!("{}._domainkey.{}", row.dkim_selector, row.domain))
                    .await
                    .map(|records| records.iter().any(|r| r.contains(&row.dkim_token)))
                    .unwrap_or(false)
            };

            let mut missing = Vec::new();
            if !dkim_ok {
                missing.push("DKIM");
            }
            if !spf_ok {
                missing.push("SPF");
            }
            if !dmarc_ok {
                missing.push("DMARC");
            }

            if missing.is_empty() {
                sqlx::query(
                    "UPDATE mail_domains \
                     SET status = 'verified', last_checked_at = now(), \
                         check_error = NULL, failed_checks = 0, updated_at = now() \
                     WHERE id = $1",
                )
                .bind(row.id)
                .execute(&self.control)
                .await?;
                if row.status == "misconfigured" {
                    report.restored += 1;
                    tracing::info!(domain = %row.domain, "sending domain verified again");
                }
            } else {
                let err_msg = format!("Missing or invalid DNS record(s): {}", missing.join(", "));
                let new_status: String = sqlx::query_scalar(
                    "UPDATE mail_domains \
                     SET last_checked_at = now(), check_error = $2, \
                         failed_checks = failed_checks + 1, \
                         status = CASE WHEN failed_checks + 1 >= $3 \
                             THEN 'misconfigured' ELSE status END, \
                         updated_at = now() \
                     WHERE id = $1 RETURNING status",
                )
                .bind(row.id)
                .bind(&err_msg)
                .bind(self.domains.max_failed_checks)
                .fetch_one(&self.control)
                .await?;
                if row.status == "verified" && new_status == "misconfigured" {
                    report.disabled += 1;
                    tracing::warn!(
                        domain = %row.domain,
                        error = %err_msg,
                        "sending domain failed checks; falling back to platform address"
                    );
                }
            }
        }
        Ok(report)
    }

    /// Claims and processes at most one job. Returns `true` if a job was processed.
    pub async fn run_once(&self) -> anyhow::Result<bool> {
        let job: Option<Job> = sqlx::query_as(CLAIM_JOB_SQL)
            .fetch_optional(&self.control)
            .await
            .context("claiming provisioning job")?;
        let Some(job) = job else {
            return Ok(false);
        };

        let tenant_id = TenantId::from_uuid(job.tenant_id);
        tracing::info!(%tenant_id, attempt = job.attempts, "provisioning tenant");
        match self.provision(tenant_id, &job.payload.0).await {
            Ok(()) => self.complete(&job).await?,
            Err(err) => self.record_failure(&job, &err).await?,
        }
        Ok(true)
    }

    async fn provision(
        &self,
        tenant_id: TenantId,
        payload: &serde_json::Value,
    ) -> anyhow::Result<()> {
        let names = TenantNames::new(tenant_id, &self.bucket_prefix);

        let password = self
            .ensure_resource_record(tenant_id, &names)
            .await
            .context("recording tenant resources")?;
        self.ensure_role(&names.role, &password)
            .await
            .context("creating tenant database role")?;
        self.ensure_database(&names.database, &names.role)
            .await
            .context("creating tenant database")?;

        let pool = mlms_db::connect_tenant_lazy(
            &TenantConnection {
                host: &self.tenant_db_host,
                port: self.tenant_db_port,
                database: &names.database,
                role: &names.role,
                password: &password,
            },
            2,
        );
        let result: anyhow::Result<()> = async {
            TENANT_MIGRATOR
                .run(&pool)
                .await
                .context("migrating tenant database")?;
            mlms_storage::ensure_bucket(&self.s3, &names.bucket)
                .await
                .context("creating tenant bucket")?;
            let kms_key_id = mlms_storage::ensure_tenant_bucket_key(
                self.kms.as_ref(),
                &self.s3,
                &names.bucket,
                &names.kms_alias,
            )
            .await
            .context("setting up the tenant bucket's encryption key")?;
            if let Some(kms_key_id) = kms_key_id {
                self.record_bucket_kms_key_id(tenant_id, &kms_key_id)
                    .await
                    .context("recording the tenant bucket's encryption key")?;
            }
            seed_admin(&pool, payload)
                .await
                .context("creating first admin account")
        }
        .await;
        pool.close().await;
        result
    }

    /// Records the key id `ensure_tenant_bucket_key` just ensured exists.
    /// Idempotent like every other provisioning step: a retry overwrites
    /// the same value (`ensure_tenant_bucket_key` itself reuses the
    /// existing alias's key rather than minting a new one each time).
    async fn record_bucket_kms_key_id(
        &self,
        tenant_id: TenantId,
        kms_key_id: &str,
    ) -> anyhow::Result<()> {
        sqlx::query("UPDATE tenant_resources SET bucket_kms_key_id = $1 WHERE tenant_id = $2")
            .bind(kms_key_id)
            .bind(tenant_id.as_uuid())
            .execute(&self.control)
            .await?;
        Ok(())
    }

    /// Records the tenant's resource names and a sealed database password.
    /// On retries the originally stored password is reused.
    async fn ensure_resource_record(
        &self,
        tenant_id: TenantId,
        names: &TenantNames,
    ) -> anyhow::Result<String> {
        let candidate = self
            .secrets
            .seal_str(&mlms_secrets::generate_password(TENANT_DB_PASSWORD_LEN));
        sqlx::query(
            "INSERT INTO tenant_resources \
               (tenant_id, region, database_host, database_port, database_name, database_role, \
                database_password_sealed, bucket) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8) \
             ON CONFLICT (tenant_id) DO NOTHING",
        )
        .bind(tenant_id.as_uuid())
        .bind(&self.region)
        .bind(&self.tenant_db_host)
        .bind(i32::from(self.tenant_db_port))
        .bind(&names.database)
        .bind(&names.role)
        .bind(&candidate)
        .bind(&names.bucket)
        .execute(&self.control)
        .await?;

        let sealed: String = sqlx::query_scalar(
            "SELECT database_password_sealed FROM tenant_resources WHERE tenant_id = $1",
        )
        .bind(tenant_id.as_uuid())
        .fetch_one(&self.control)
        .await?;
        Ok(self.secrets.open_str(&sealed)?)
    }

    async fn ensure_role(&self, role: &str, password: &str) -> anyhow::Result<()> {
        let exists: bool =
            sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = $1)")
                .bind(role)
                .fetch_one(&self.admin)
                .await?;
        let verb = if exists { "ALTER" } else { "CREATE" };
        // DDL cannot take bind parameters. Names and passwords are generated
        // by us, and are still quoted defensively.
        let sql = format!(
            "{verb} ROLE {} WITH LOGIN PASSWORD {}",
            quote_ident(role),
            quote_literal(password)
        );
        sqlx::raw_sql(AssertSqlSafe(sql))
            .execute(&self.admin)
            .await?;
        Ok(())
    }

    async fn ensure_database(&self, database: &str, owner: &str) -> anyhow::Result<()> {
        let exists: bool =
            sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM pg_database WHERE datname = $1)")
                .bind(database)
                .fetch_one(&self.admin)
                .await?;
        if !exists {
            let sql = format!(
                "CREATE DATABASE {} OWNER {}",
                quote_ident(database),
                quote_ident(owner)
            );
            sqlx::raw_sql(AssertSqlSafe(sql))
                .execute(&self.admin)
                .await?;
        }
        let sql = format!(
            "REVOKE ALL ON DATABASE {} FROM PUBLIC",
            quote_ident(database)
        );
        sqlx::raw_sql(AssertSqlSafe(sql))
            .execute(&self.admin)
            .await?;
        Ok(())
    }

    async fn complete(&self, job: &Job) -> anyhow::Result<()> {
        let mut tx = self.control.begin().await?;
        sqlx::query(
            "UPDATE provisioning_jobs \
             SET status = 'succeeded', payload = '{}'::jsonb, last_error = NULL, \
                 locked_until = NULL, updated_at = now() \
             WHERE id = $1",
        )
        .bind(job.id)
        .execute(&mut *tx)
        .await?;
        sqlx::query(
            "UPDATE organizations SET status = 'active', updated_at = now() \
             WHERE id = $1 AND status = 'provisioning'",
        )
        .bind(job.tenant_id)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        tracing::info!(tenant_id = %job.tenant_id, "tenant provisioned");
        Ok(())
    }

    async fn record_failure(&self, job: &Job, err: &anyhow::Error) -> anyhow::Result<()> {
        let message = format!("{err:#}");

        if job.attempts >= MAX_ATTEMPTS {
            tracing::error!(
                tenant_id = %job.tenant_id,
                attempts = job.attempts,
                "provisioning failed permanently: {message}"
            );
            let mut tx = self.control.begin().await?;
            sqlx::query(
                "UPDATE provisioning_jobs \
                 SET status = 'failed', payload = '{}'::jsonb, last_error = $2, \
                     locked_until = NULL, updated_at = now() \
                 WHERE id = $1",
            )
            .bind(job.id)
            .bind(&message)
            .execute(&mut *tx)
            .await?;
            sqlx::query(
                "UPDATE organizations SET status = 'failed', updated_at = now() \
                 WHERE id = $1 AND status = 'provisioning'",
            )
            .bind(job.tenant_id)
            .execute(&mut *tx)
            .await?;
            tx.commit().await?;
            return Ok(());
        }

        let backoff = backoff_secs(job.attempts);
        tracing::warn!(
            tenant_id = %job.tenant_id,
            attempts = job.attempts,
            retry_in_secs = backoff,
            "provisioning attempt failed: {message}"
        );
        sqlx::query(
            "UPDATE provisioning_jobs \
             SET status = 'pending', last_error = $2, locked_until = NULL, \
                 run_after = now() + make_interval(secs => $3), updated_at = now() \
             WHERE id = $1",
        )
        .bind(job.id)
        .bind(&message)
        .bind(backoff)
        .execute(&self.control)
        .await?;
        Ok(())
    }
}

/// Creates the organisation owner from the signup payload. Idempotent.
async fn seed_admin(pool: &PgPool, payload: &serde_json::Value) -> anyhow::Result<()> {
    let Some(admin) = payload.get("admin") else {
        return Ok(());
    };
    let admin: AdminSeed =
        serde_json::from_value(admin.clone()).context("decoding admin payload")?;

    let mut tx = pool.begin().await?;
    let user_id: Uuid = sqlx::query_scalar(
        "INSERT INTO users (id, email, display_name, password_hash) VALUES ($1, $2, $3, $4) \
         ON CONFLICT ((lower(email))) DO UPDATE SET updated_at = users.updated_at \
         RETURNING id",
    )
    .bind(new_id())
    .bind(&admin.email)
    .bind(&admin.display_name)
    .bind(&admin.password_hash)
    .fetch_one(&mut *tx)
    .await?;
    sqlx::query(
        "INSERT INTO role_assignments (id, user_id, role, scope_type) \
         VALUES ($1, $2, 'owner', 'organization') ON CONFLICT DO NOTHING",
    )
    .bind(new_id())
    .bind(user_id)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(())
}

/// Exponential backoff: 2, 4, 8 … seconds, capped at five minutes.
fn backoff_secs(attempts: i32) -> f64 {
    let exponent = u32::try_from(attempts).unwrap_or(0).min(16);
    f64::from(2_u32.pow(exponent)).min(MAX_BACKOFF_SECS)
}

fn quote_ident(ident: &str) -> String {
    format!("\"{}\"", ident.replace('"', "\"\""))
}

fn quote_literal(value: &str) -> String {
    format!("'{}'", value.replace('\'', "''"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tenant_names_are_valid_postgres_identifiers() {
        let names = TenantNames::new(TenantId::new(), "mlms-local");
        assert!(names.database.len() <= 63);
        assert!(names.database.starts_with("tenant_"));
        assert!(
            names
                .database
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
        );
        assert_eq!(names.database, names.role);
    }

    /// The KMS alias and the bucket name are generated from the
    /// same tenant id, so they stay visibly paired, but are never
    /// literally the same string.
    #[test]
    fn tenant_names_pair_the_kms_alias_with_its_own_bucket() {
        let tenant_id = TenantId::new();
        let names = TenantNames::new(tenant_id, "mlms-local");
        assert_ne!(names.kms_alias, names.bucket);
        assert_eq!(
            names.kms_alias,
            mlms_storage::tenant_kms_alias("mlms-local", tenant_id)
        );
    }

    #[test]
    fn quotes_identifiers_and_literals() {
        assert_eq!(quote_ident("tenant_1"), "\"tenant_1\"");
        assert_eq!(quote_ident("we\"ird"), "\"we\"\"ird\"");
        assert_eq!(quote_literal("pa'ss"), "'pa''ss'");
    }

    #[test]
    fn backs_off_exponentially_with_a_cap() {
        assert_eq!(backoff_secs(1), 2.0);
        assert_eq!(backoff_secs(3), 8.0);
        assert_eq!(backoff_secs(30), MAX_BACKOFF_SECS);
        assert_eq!(backoff_secs(-1), 1.0);
    }
}
