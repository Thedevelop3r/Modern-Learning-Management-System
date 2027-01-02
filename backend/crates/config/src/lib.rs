//! Typed configuration for Modern LMS services.
//!
//! Values come from built-in defaults, overridden by environment variables
//! prefixed with `MLMS_`; nested keys are separated by a double underscore,
//! e.g. `MLMS_HTTP__PORT=9000` or `MLMS_CONTROL_DATABASE__URL=postgres://…`.
//!
//! The defaults target the local Docker Compose stack. [`Settings::validate`]
//! refuses to run outside `local` with development secrets.

use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Development-only secrets. Never valid outside `Environment::Local`.
const DEV_JWT_SECRET: &str = "mlms-local-dev-only-jwt-secret-change-me-please";
/// Hex of the ASCII string "mlms-local-dev-only-encryption-k" (32 bytes).
const DEV_ENCRYPTION_KEY: &str = "6d6c6d732d6c6f63616c2d6465762d6f6e6c792d656e6372797074696f6e2d6b";
const DEV_ROOM_TOKEN_SECRET: &str = "mlms-local-dev-only-room-token-secret-change-me";
/// Matches `TURN_SECRET` in `infra/docker/.env.example`.
const DEV_TURN_SECRET: &str = "mlms-dev-turn-secret";
const DEV_PLATFORM_JWT_SECRET: &str = "mlms-local-dev-only-platform-jwt-secret-change-me";
const DEV_INTERNAL_TOKEN: &str = "mlms-local-dev-only-internal-token-change-me";
const DEV_FAKE_MAIL_JWT_SECRET: &str = "mlms-local-dev-only-fake-mail-jwt-secret-change-me";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Environment {
    Local,
    Dev,
    Staging,
    Production,
}

impl Environment {
    /// Structured JSON logs everywhere except on a developer machine.
    pub fn json_logs(self) -> bool {
        self != Environment::Local
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Environment::Local => "local",
            Environment::Dev => "dev",
            Environment::Staging => "staging",
            Environment::Production => "production",
        }
    }
}

/// Settings contain credentials, so they are deliberately not `Debug`.
#[derive(Clone, Serialize, Deserialize)]
pub struct Settings {
    pub environment: Environment,
    /// Region identifier recorded for every tenant provisioned by this deployment.
    pub region: String,
    /// Apex domain that hosts tenant subdomains, e.g. `modernlms.app`.
    pub platform_domain: String,
    pub http: HttpSettings,
    pub control_database: DatabaseSettings,
    pub tenant_databases: TenantDatabaseSettings,
    pub object_storage: ObjectStorageSettings,
    pub secrets: SecretsSettings,
    pub auth: AuthSettings,
    pub live: LiveSettings,
    pub mail: MailSettings,
    pub push: PushSettings,
    pub jobs: JobsSettings,
    pub signup: SignupSettings,
    pub rate_limits: RateLimitSettings,
    pub domains: DomainSettings,
    pub platform_auth: PlatformAuthSettings,
    pub redis: RedisSettings,
    pub transcode: TranscodeSettings,
    pub fake_mail: FakeMailSettings,
    pub web: WebSettings,
    pub deployment: DeploymentSettings,
    pub standalone: StandaloneSettings,
}

/// How this deployment is operated: multi-tenant (managed via `platform-api`
/// and `provisioner`) or standalone (a single self-hosted organisation that
/// administers the entire instance).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DeploymentMode {
    #[default]
    MultiTenant,
    Standalone,
}

impl DeploymentMode {
    pub fn is_standalone(self) -> bool {
        matches!(self, DeploymentMode::Standalone)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeploymentSettings {
    pub mode: DeploymentMode,
}

/// Optional settings used only when `deployment.mode = "standalone"`.
/// Deliberately not `Debug` because it may hold `owner_password` and `setup_token`.
#[derive(Clone, Serialize, Deserialize)]
pub struct StandaloneSettings {
    pub org_name: Option<String>,
    pub org_slug: Option<String>,
    /// `school`, `college`, or `university`.
    pub org_kind: String,
    /// Two-letter ISO 3166-1 country code.
    pub country_code: String,
    pub timezone: String,
    pub default_locale: String,
    pub owner_email: Option<String>,
    pub owner_name: Option<String>,
    pub owner_password: Option<String>,
    /// Optional one-time token required by the browser `/setup` wizard.
    /// When unset in standalone mode and no organisation exists yet, `lms-api`
    /// generates a random token at startup and logs it once.
    pub setup_token: Option<String>,
}

/// The web app people use (`web/`), for links in emails.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WebSettings {
    /// Where the web app is served, without a trailing slash. Links name the
    /// organisation with `?tenant={slug}`, the same way `web/middleware.ts`
    /// pins one, e.g. `{base_url}/apply?tenant=hps` for its admission
    /// portal. Empty: links use the organisation's own host instead
    /// (`https://{slug}.{platform_domain}`), for a deployment that serves the
    /// web app there.
    pub base_url: String,
}

impl WebSettings {
    /// `path` (starting with `/`) in the web app, for organisation `slug`
    /// whose own host is `tenant_origin` (e.g. `https://hps.modernlms.app`).
    pub fn tenant_link(&self, slug: &str, tenant_origin: &str, path: &str) -> String {
        let base = self.base_url.trim().trim_end_matches('/');
        if base.is_empty() {
            format!("{}{path}", tenant_origin.trim_end_matches('/'))
        } else {
            let separator = if path.contains('?') { '&' } else { '?' };
            format!("{base}{path}{separator}tenant={slug}")
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HttpSettings {
    pub host: IpAddr,
    pub port: u16,
    pub request_timeout_secs: u64,
    /// Allow cross-origin requests from any origin (local frontend dev server only).
    pub permissive_cors: bool,
    /// Reverse proxies in front of the service that append to
    /// `X-Forwarded-For`. 0 uses the connection's peer address; 1 takes the
    /// last address in the header (set by the ingress), and so on.
    pub trusted_proxy_hops: usize,
    /// Resolve the organisation from `X-Forwarded-Host` instead of `Host`
    /// when the header is present. For a proxy that can't set `Host` itself,
    /// such as the web app's own server routes under Docker Compose (they
    /// reach `lms-api:8080`, a name that can't carry a tenant). It grants
    /// nothing `Host` doesn't already: either header only picks which
    /// organisation's sign-in a request is for, never who is signed in.
    pub trust_forwarded_host: bool,
}

impl HttpSettings {
    pub fn socket_addr(&self) -> SocketAddr {
        SocketAddr::new(self.host, self.port)
    }

    pub fn request_timeout(&self) -> Duration {
        Duration::from_secs(self.request_timeout_secs)
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub struct DatabaseSettings {
    pub url: String,
    pub max_connections: u32,
    pub acquire_timeout_secs: u64,
}

/// The Postgres cluster that hosts tenant databases.
#[derive(Clone, Serialize, Deserialize)]
pub struct TenantDatabaseSettings {
    /// Host and port services use to reach tenant databases.
    pub host: String,
    pub port: u16,
    /// Privileged connection (CREATEDB, CREATEROLE) used only by the provisioner.
    pub admin_url: String,
    pub max_connections_per_tenant: u32,
    /// Idle tenant pools are closed after this long.
    pub pool_idle_secs: u64,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct ObjectStorageSettings {
    /// S3-compatible endpoint (MinIO, Cloudflare R2). `None` uses AWS S3.
    pub endpoint: Option<String>,
    pub region: String,
    pub access_key_id: String,
    pub secret_access_key: String,
    /// Tenant buckets are named `{bucket_prefix}-{tenant uuid}`.
    pub bucket_prefix: String,
    /// Real per-tenant KMS encryption keys for tenant buckets.
    pub kms: KmsSettings,
}

/// Real per-tenant AWS KMS encryption keys for tenant buckets. Every field
/// optional, the same convention
/// `SesSettings`/`PushSettings` established: `None`
/// (the default everywhere this project has run) means the provisioner
/// skips the KMS step entirely and a tenant's bucket keeps whatever
/// default encryption S3/MinIO/R2 itself applies (unencrypted-at-rest on
/// MinIO, SSE-S3 with an AWS-managed key on real S3) -- the exact behaviour
/// `ensure_bucket` has on its own. Not yet tested against a live
/// `kms.<region>.amazonaws.com` round trip. Separate from
/// `ObjectStorageSettings`'s own `access_key_id`/`secret_access_key`,
/// which are this deployment's S3 credentials, not necessarily entitled
/// to call KMS at all -- a real deployment likely wants a narrower IAM
/// principal for the KMS calls this makes (`kms:CreateKey`,
/// `kms:CreateAlias`, `kms:DescribeKey`) than for S3 object access.
#[derive(Clone, Serialize, Deserialize)]
pub struct KmsSettings {
    pub access_key_id: Option<String>,
    pub secret_access_key: Option<String>,
    /// Defaults to `us-east-1` (available in every AWS partition) when
    /// unset but the other two fields are.
    pub region: Option<String>,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct SecretsSettings {
    /// 32-byte key, hex encoded, used to seal tenant credentials at rest.
    pub encryption_key: String,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct AuthSettings {
    /// HMAC secret for access tokens (at least 32 bytes).
    pub jwt_secret: String,
    pub access_token_ttl_secs: u64,
    /// How long an unused refresh token (and so a signed-in session) lasts.
    /// Each refresh starts the period again.
    pub refresh_token_ttl_secs: u64,
    /// Accounts that can change organisation settings, roles or other users
    /// must turn on two-factor authentication before doing anything else.
    /// Required outside `local`.
    pub require_admin_two_factor: bool,
}

/// Development fake inboxes (docs/plans/0001-signup-admissions-mail.md §3.2):
/// mailboxes this platform makes up on request, at addresses under
/// `domain`, so signup, verification and sign-in emails can be read without
/// a real address while the project is under development. Mail to them is
/// stored in the control database, never sent anywhere.
#[derive(Clone, Serialize, Deserialize)]
pub struct FakeMailSettings {
    /// Whether fake inboxes can be created and receive mail. Only takes
    /// effect in `local` unless `allow_outside_local` is also set; see
    /// [`Settings::fake_mail_active`].
    pub enabled: bool,
    /// Lets `enabled` take effect outside `local` (a shared dev or staging
    /// deployment). Never set it in production.
    pub allow_outside_local: bool,
    /// Domain of every fake address, e.g. `fakemail.localhost`.
    pub domain: String,
    /// HMAC secret for fake inbox sessions. Distinct from every other secret,
    /// so a fake-inbox token can never pass as any other kind.
    pub jwt_secret: String,
    /// How long a fake inbox stays signed in.
    pub session_ttl_secs: u64,
    /// Fake inboxes created per client IP per hour.
    pub create_per_hour: u32,
}

/// Platform staff sign-in (PLAN.md §6), separate from tenant accounts.
#[derive(Clone, Serialize, Deserialize)]
pub struct PlatformAuthSettings {
    /// HMAC secret for platform staff access tokens (at least 32 bytes).
    /// Must differ from `auth.jwt_secret` and `live.room_token_secret`: a
    /// tenant or SFU token must never pass as a platform one.
    pub jwt_secret: String,
    pub access_token_ttl_secs: u64,
    pub refresh_token_ttl_secs: u64,
    /// Creates the first platform staff account at startup if no account
    /// exists yet for this address. Leave unset once the platform has staff.
    pub bootstrap_email: Option<String>,
    pub bootstrap_password: Option<String>,
}

/// Outgoing email (PLAN.md §5).
#[derive(Clone, Serialize, Deserialize)]
pub struct MailSettings {
    /// `smtp://host:port` (plain, for Mailpit) or `smtps://user:password@host`;
    /// add `?tls=required` for STARTTLS.
    pub smtp_url: String,
    /// Sender, e.g. `Modern LMS <no-reply@modernlms.app>`.
    pub from: String,
    /// Amazon SES v2 API credentials, for real sending-domain identity
    /// creation (`mail_domains.rs`) -- separate from `smtp_url` above,
    /// which is SES's own *SMTP* interface, already usable for actually
    /// sending mail today by pointing it at SES's SMTP endpoint with SES
    /// SMTP credentials.
    pub ses: SesSettings,
}

/// Real Amazon SES v2 API integration for sending-domain verification
/// (PLAN.md §5): creating a domain identity turns on Easy DKIM and
/// returns three real CNAME records to publish, and checking it back
/// reports whether SES itself has verified them against those records --
/// closing the gap `mail_domains.rs` used to have, where the DKIM record
/// it issued was a made-up token nothing ever actually validated against a
/// real key pair. Every field optional, the same convention
/// `PushSettings` established: `None` (the default
/// everywhere this project has run) means `mail_domains.rs` falls back to
/// its own scaffold token instead of a real SES-issued one. Not yet tested
/// against a live `email.<region>.amazonaws.com` round trip.
#[derive(Clone, Serialize, Deserialize)]
pub struct SesSettings {
    pub access_key_id: Option<String>,
    pub secret_access_key: Option<String>,
    /// Defaults to `us-east-1` (one of the regions SES is available in) when
    /// unset but the other two fields are.
    pub region: Option<String>,
}

/// Outgoing push notifications (PLAN.md §6). FCM (Android/web) and APNs
/// (iOS) are independent and optional: a deployment can configure either,
/// both, or neither. Every field for a provider must be set for that
/// provider to be used; a partially-set provider is treated as unset and
/// its pushes are logged instead of delivered (see `mlms_push`'s own doc
/// comment). Not yet tested with real credentials for either provider.
#[derive(Clone, Serialize, Deserialize)]
pub struct PushSettings {
    /// Firebase project id (`project_id` in the service account JSON).
    pub fcm_project_id: Option<String>,
    /// Service account's `client_email`.
    pub fcm_client_email: Option<String>,
    /// Service account's `private_key` (PEM, RSA, PKCS#1 or PKCS#8).
    pub fcm_private_key: Option<String>,
    /// Apple Developer team id.
    pub apns_team_id: Option<String>,
    /// The `.p8` auth key's id.
    pub apns_key_id: Option<String>,
    /// The `.p8` auth key's contents (PEM, EC, PKCS#8).
    pub apns_private_key: Option<String>,
    /// The app's bundle id, sent as `apns-topic`.
    pub apns_topic: Option<String>,
    /// Send to the sandbox APNs endpoint instead of production.
    pub apns_sandbox: bool,
}

/// Video transcoding to HLS for uploaded lesson videos. `ffmpeg_path`
/// optional, the same convention
/// `PushSettings` established: `None` (the default
/// everywhere this project has run) means `bins/workers` marks any video
/// transcode job `failed` with a clear "ffmpeg not available" reason
/// instead of attempting one. The real transcode invocation
/// (`bins/workers::process_video_transcode`) is not covered by the
/// automated tests.
#[derive(Clone, Serialize, Deserialize)]
pub struct TranscodeSettings {
    /// Path to the `ffmpeg` binary, or just `"ffmpeg"` to resolve it from
    /// `$PATH`.
    pub ffmpeg_path: Option<String>,
}

/// Shared store for per-IP request limits (PLAN.md §8), so the whole
/// fleet enforces one allowance instead of each replica enforcing its own.
/// Never load-bearing for correctness — every limiter still works locally,
/// per process, if this is unreachable.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RedisSettings {
    pub url: String,
}

/// Request limits and sign-in lockout (PLAN.md §8). Per-IP limits share
/// one allowance across the fleet when `redis.url` is reachable
/// ([`RedisSettings`]); otherwise each process enforces its own, so with N
/// replicas a client can reach N times the limit.
#[derive(Clone, Serialize, Deserialize)]
pub struct RateLimitSettings {
    /// Sign-in and password-change attempts per client IP. Generous, because a
    /// whole school often shares one address; the lockout below stops guessing.
    pub login_per_minute: u32,
    /// Refresh token exchanges per client IP.
    pub refresh_per_minute: u32,
    /// Signups, verifications and resends per client IP.
    pub signup_per_hour: u32,
    /// Public admissions applications submitted, and documents attached to
    /// them, per client IP.
    pub applications_per_hour: u32,
    /// Failed sign-ins for one login name before it is locked.
    pub lockout_threshold: i32,
    /// First lockout; it doubles with every further failure.
    pub lockout_base_secs: u64,
    pub lockout_max_secs: u64,
    /// Failures older than this no longer count.
    pub lockout_window_secs: u64,
}

/// Custom domains (PLAN.md §5, ADR 0007).
#[derive(Clone, Serialize, Deserialize)]
pub struct DomainSettings {
    /// Hostname organisations point a `CNAME` at, e.g. `custom.modernlms.app`.
    pub cname_target: String,
    /// Custom domains an organisation can add.
    pub max_per_organization: i64,
    /// How often active domains have their ownership record re-checked.
    pub recheck_interval_secs: u64,
    /// Consecutive failed re-checks before a domain stops being served.
    pub max_failed_checks: i32,
    /// Shared secret the edge proxy's on-demand TLS "ask" must present to
    /// `GET /internal/domains/allowed` (an `X-Internal-Token` header),
    /// as defense in depth beyond the ingress not routing `/internal`
    /// from the internet.
    pub internal_token: String,
}

/// Self-serve signup (PLAN.md §5).
#[derive(Clone, Serialize, Deserialize)]
pub struct SignupSettings {
    /// The web app's page that confirms an address (`/verify-email`); the emailed link
    /// is this URL with `?token=…` appended.
    pub verify_url: String,
    /// How long a verification link stays valid. An organisation address held
    /// by an unverified signup is released once its link expires.
    pub verification_ttl_secs: u64,
    /// Shortest interval between two verification emails for one signup.
    pub resend_interval_secs: u64,
    /// Verification emails allowed per signup, including the first.
    pub max_sends: i32,
}

/// Background jobs (PLAN.md §4), run by `bins/workers`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JobsSettings {
    /// How long before an assignment's `due_at` its reminder job is
    /// scheduled (and, in practice, sent — the worker processes a job
    /// within seconds of it becoming due).
    pub assignment_reminder_lead_secs: u64,
    /// How long before a weekly timetable period's next occurrence its
    /// class reminder job is scheduled, computed in the organisation's own
    /// `timezone` (real IANA/DST-aware, via Postgres's own `AT TIME ZONE`).
    pub class_reminder_lead_secs: u64,
    /// How long before a meeting's `starts_at` its reminder job is
    /// scheduled. `starts_at` is an absolute `timestamptz` like an
    /// assignment's `due_at`, not a recurring local time like a timetable
    /// period, so this needs no timezone reasoning.
    pub meeting_reminder_lead_secs: u64,
    /// How often each active/suspended tenant's own database is rechecked
    /// against `TENANT_MIGRATOR` and the result cached in
    /// `tenant_migration_status`, instead of the dashboard opening a fresh
    /// connection to every tenant database on every request.
    pub migration_check_interval_secs: u64,
}

/// Live classes (PLAN.md §7).
#[derive(Clone, Serialize, Deserialize)]
pub struct LiveSettings {
    /// HMAC secret for room tokens (at least 32 bytes). Must differ from
    /// `auth.jwt_secret`: SFU nodes hold this key, never the API's.
    pub room_token_secret: String,
    /// Room tokens only admit a join, so they are short-lived.
    pub room_token_ttl_secs: u64,
    /// WebSocket URL clients use for signalling.
    pub signalling_url: String,
    pub stun_urls: Vec<String>,
    pub turn_urls: Vec<String>,
    /// coturn `static-auth-secret`.
    pub turn_secret: String,
    pub turn_credential_ttl_secs: u64,
    pub sfu: SfuSettings,
    /// Base URL of the sandboxed code-execution service (self-hosted
    /// Piston, or a compatible execute API) the live-class integrated
    /// IDE's run endpoint proxies to (`live_ide.rs`). Never called
    /// directly from the browser -- only this backend reaches it, with
    /// its own timeout, so nothing beyond this one container needs
    /// network access to it. Points at the local Docker Compose stack's
    /// own `piston` service (an opt-in part of the `app` profile) by
    /// default; unreachable simply means the run endpoint's own request
    /// fails rather than the backend itself failing to start.
    pub ide_executor_url: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SfuSettings {
    /// UDP socket carrying all WebRTC media for this node.
    pub udp_bind: SocketAddr,
    /// Address announced to clients as the ICE host candidate. When unset, the
    /// primary interface address is detected at startup.
    pub announce_ip: Option<IpAddr>,
    pub max_participants_per_room: usize,
    /// Kernel send/receive buffer for the media socket; capped by
    /// `net.core.rmem_max` / `wmem_max`.
    pub udp_buffer_bytes: usize,
    /// Datagrams per `sendmmsg` call; 1 disables batching.
    pub send_batch: usize,
    /// Engine shards (threads); 0 uses one per available CPU.
    pub engine_threads: usize,
    /// Viewers join a room's home shard until it holds this many members of
    /// the room; later viewers spill onto other shards.
    pub room_spill_after: usize,
    /// Forward RTP packets directly (true) or depacketise and repacketise frames.
    pub rtp_forwarding: bool,
    /// Loudest audio tracks forwarded per room (0 = all).
    pub top_n_audio: usize,
    /// Participants whose video is forwarded per room (0 = all); hosts first,
    /// then the most recent speakers.
    pub last_n_video: usize,
}

impl Settings {
    /// Defaults suitable for the local Docker Compose stack.
    pub fn defaults(default_port: u16) -> Self {
        Self {
            environment: Environment::Local,
            region: "eu-central".to_owned(),
            platform_domain: "modernlms.localhost".to_owned(),
            http: HttpSettings {
                host: IpAddr::V4(Ipv4Addr::UNSPECIFIED),
                port: default_port,
                request_timeout_secs: 30,
                permissive_cors: false,
                trusted_proxy_hops: 0,
                trust_forwarded_host: false,
            },
            control_database: DatabaseSettings {
                url: "postgres://mlms:mlms@localhost:5432/mlms_control".to_owned(),
                max_connections: 10,
                acquire_timeout_secs: 5,
            },
            tenant_databases: TenantDatabaseSettings {
                host: "localhost".to_owned(),
                port: 5432,
                admin_url: "postgres://mlms:mlms@localhost:5432/postgres".to_owned(),
                max_connections_per_tenant: 5,
                pool_idle_secs: 600,
            },
            object_storage: ObjectStorageSettings {
                endpoint: Some("http://localhost:9000".to_owned()),
                region: "us-east-1".to_owned(),
                access_key_id: "mlms".to_owned(),
                secret_access_key: "mlms-dev-secret".to_owned(),
                bucket_prefix: "mlms-local".to_owned(),
                kms: KmsSettings {
                    access_key_id: None,
                    secret_access_key: None,
                    region: None,
                },
            },
            secrets: SecretsSettings {
                encryption_key: DEV_ENCRYPTION_KEY.to_owned(),
            },
            auth: AuthSettings {
                jwt_secret: DEV_JWT_SECRET.to_owned(),
                access_token_ttl_secs: 900,
                refresh_token_ttl_secs: 30 * 24 * 3600,
                require_admin_two_factor: false,
            },
            live: LiveSettings {
                room_token_secret: DEV_ROOM_TOKEN_SECRET.to_owned(),
                room_token_ttl_secs: 60,
                signalling_url: "ws://localhost:8090/v1/signal".to_owned(),
                stun_urls: vec!["stun:localhost:3478".to_owned()],
                turn_urls: vec![
                    "turn:localhost:3478?transport=udp".to_owned(),
                    "turn:localhost:3478?transport=tcp".to_owned(),
                ],
                turn_secret: DEV_TURN_SECRET.to_owned(),
                turn_credential_ttl_secs: 4 * 3600,
                sfu: SfuSettings {
                    udp_bind: SocketAddr::new(IpAddr::V4(Ipv4Addr::UNSPECIFIED), 50000),
                    announce_ip: None,
                    max_participants_per_room: 500,
                    udp_buffer_bytes: 4 * 1024 * 1024,
                    send_batch: 64,
                    engine_threads: 0,
                    room_spill_after: 100,
                    rtp_forwarding: true,
                    top_n_audio: 3,
                    last_n_video: 9,
                },
                ide_executor_url: "http://localhost:2000".to_owned(),
            },
            mail: MailSettings {
                smtp_url: "smtp://localhost:1025".to_owned(),
                from: "Modern LMS <no-reply@modernlms.localhost>".to_owned(),
                ses: SesSettings {
                    access_key_id: None,
                    secret_access_key: None,
                    region: None,
                },
            },
            push: PushSettings {
                fcm_project_id: None,
                fcm_client_email: None,
                fcm_private_key: None,
                apns_team_id: None,
                apns_key_id: None,
                apns_private_key: None,
                apns_topic: None,
                apns_sandbox: false,
            },
            jobs: JobsSettings {
                assignment_reminder_lead_secs: 24 * 3600,
                class_reminder_lead_secs: 15 * 60,
                meeting_reminder_lead_secs: 15 * 60,
                migration_check_interval_secs: 15 * 60,
            },
            signup: SignupSettings {
                verify_url: "http://localhost:3000/verify-email".to_owned(),
                verification_ttl_secs: 24 * 3600,
                resend_interval_secs: 60,
                max_sends: 5,
            },
            domains: DomainSettings {
                cname_target: "custom.modernlms.localhost".to_owned(),
                max_per_organization: 5,
                recheck_interval_secs: 6 * 3600,
                max_failed_checks: 3,
                internal_token: DEV_INTERNAL_TOKEN.to_owned(),
            },
            rate_limits: RateLimitSettings {
                login_per_minute: 60,
                refresh_per_minute: 300,
                signup_per_hour: 30,
                applications_per_hour: 20,
                lockout_threshold: 5,
                lockout_base_secs: 60,
                lockout_max_secs: 15 * 60,
                lockout_window_secs: 15 * 60,
            },
            platform_auth: PlatformAuthSettings {
                jwt_secret: DEV_PLATFORM_JWT_SECRET.to_owned(),
                access_token_ttl_secs: 900,
                refresh_token_ttl_secs: 30 * 24 * 3600,
                bootstrap_email: None,
                bootstrap_password: None,
            },
            redis: RedisSettings {
                url: "redis://localhost:6379".to_owned(),
            },
            transcode: TranscodeSettings { ffmpeg_path: None },
            fake_mail: FakeMailSettings {
                enabled: true,
                allow_outside_local: false,
                domain: "fakemail.localhost".to_owned(),
                jwt_secret: DEV_FAKE_MAIL_JWT_SECRET.to_owned(),
                session_ttl_secs: 8 * 3600,
                create_per_hour: 60,
            },
            web: WebSettings {
                base_url: "http://localhost:3000".to_owned(),
            },
            deployment: DeploymentSettings {
                mode: DeploymentMode::MultiTenant,
            },
            standalone: StandaloneSettings {
                org_name: None,
                org_slug: None,
                org_kind: "school".to_owned(),
                country_code: "US".to_owned(),
                timezone: "UTC".to_owned(),
                default_locale: "en".to_owned(),
                owner_email: None,
                owner_name: None,
                owner_password: None,
                setup_token: None,
            },
        }
    }

    /// Loads and validates settings from `MLMS_*` environment variables layered
    /// over [`Settings::defaults`], using `__` as the nesting separator.
    pub fn load(default_port: u16) -> Result<Self, ConfigError> {
        Self::load_from_vars(default_port, std::env::vars())
    }

    /// Loads and validates settings from an arbitrary `(key, value)` sequence.
    /// Keeps environment-overlay logic pure and testable without mutating
    /// process-global environment variables.
    pub fn load_from_vars<I, K, V>(default_port: u16, vars: I) -> Result<Self, ConfigError>
    where
        I: IntoIterator<Item = (K, V)>,
        K: AsRef<str>,
        V: AsRef<str>,
    {
        let mut tree = serde_json::to_value(Self::defaults(default_port))
            .map_err(|err| ConfigError(err.to_string()))?;

        for (key, raw_val) in vars {
            let key = key.as_ref();
            let Some(stripped) = key.strip_prefix("MLMS_") else {
                continue;
            };
            let path: Vec<String> = stripped.split("__").map(|s| s.to_ascii_lowercase()).collect();
            if path.is_empty() || path.iter().any(|s| s.is_empty()) {
                continue;
            }
            apply_env_override(&mut tree, &path, key, raw_val.as_ref())?;
        }

        let settings: Settings =
            serde_json::from_value(tree).map_err(|err| ConfigError(err.to_string()))?;
        settings.validate()?;
        Ok(settings)
    }

    /// Whether development fake inboxes are in use: `fake_mail.enabled`, and
    /// either running in `local` or `fake_mail.allow_outside_local` is set.
    /// Outside `local` they stay off unless explicitly allowed, so an
    /// existing deployment never starts making up mailboxes by default.
    pub fn fake_mail_active(&self) -> bool {
        self.fake_mail.enabled
            && (self.environment == Environment::Local || self.fake_mail.allow_outside_local)
    }

    /// Rejects unsafe combinations, such as development secrets in production.
    pub fn validate(&self) -> Result<(), ConfigError> {
        if self.auth.jwt_secret.len() < 32 {
            return Err(ConfigError(
                "auth.jwt_secret must be at least 32 bytes".into(),
            ));
        }
        if self.secrets.encryption_key.len() != 64
            || !self
                .secrets
                .encryption_key
                .bytes()
                .all(|b| b.is_ascii_hexdigit())
        {
            return Err(ConfigError(
                "secrets.encryption_key must be 64 hex characters (32 bytes)".into(),
            ));
        }
        if self.live.room_token_secret.len() < 32 {
            return Err(ConfigError(
                "live.room_token_secret must be at least 32 bytes".into(),
            ));
        }
        if self.live.room_token_secret == self.auth.jwt_secret {
            return Err(ConfigError(
                "live.room_token_secret must differ from auth.jwt_secret".into(),
            ));
        }
        if self.platform_auth.jwt_secret.len() < 32 {
            return Err(ConfigError(
                "platform_auth.jwt_secret must be at least 32 bytes".into(),
            ));
        }
        if self.platform_auth.jwt_secret == self.auth.jwt_secret
            || self.platform_auth.jwt_secret == self.live.room_token_secret
        {
            return Err(ConfigError(
                "platform_auth.jwt_secret must differ from auth.jwt_secret and live.room_token_secret"
                    .into(),
            ));
        }
        if self.environment != Environment::Local {
            if self.auth.jwt_secret == DEV_JWT_SECRET {
                return Err(ConfigError(
                    "auth.jwt_secret uses the development default outside local".into(),
                ));
            }
            if self
                .secrets
                .encryption_key
                .eq_ignore_ascii_case(DEV_ENCRYPTION_KEY)
            {
                return Err(ConfigError(
                    "secrets.encryption_key uses the development default outside local".into(),
                ));
            }
            if !self.auth.require_admin_two_factor {
                return Err(ConfigError(
                    "auth.require_admin_two_factor must be true outside local".into(),
                ));
            }
            if self.http.permissive_cors {
                return Err(ConfigError(
                    "http.permissive_cors is only allowed in local".into(),
                ));
            }
            if self.live.room_token_secret == DEV_ROOM_TOKEN_SECRET {
                return Err(ConfigError(
                    "live.room_token_secret uses the development default outside local".into(),
                ));
            }
            if self.live.turn_secret == DEV_TURN_SECRET {
                return Err(ConfigError(
                    "live.turn_secret uses the development default outside local".into(),
                ));
            }
            if self.fake_mail_active() && self.fake_mail.jwt_secret == DEV_FAKE_MAIL_JWT_SECRET {
                return Err(ConfigError(
                    "fake_mail.jwt_secret uses the development default outside local".into(),
                ));
            }
            if self.environment == Environment::Production && self.fake_mail_active() {
                return Err(ConfigError(
                    "fake_mail must not be active in production".into(),
                ));
            }
            if self.platform_auth.jwt_secret == DEV_PLATFORM_JWT_SECRET {
                return Err(ConfigError(
                    "platform_auth.jwt_secret uses the development default outside local".into(),
                ));
            }
            if self.domains.internal_token == DEV_INTERNAL_TOKEN {
                return Err(ConfigError(
                    "domains.internal_token uses the development default outside local".into(),
                ));
            }
        }
        if self.domains.internal_token.len() < 16 {
            return Err(ConfigError(
                "domains.internal_token must be at least 16 bytes".into(),
            ));
        }
        Ok(())
    }
}

fn apply_env_override(
    tree: &mut Value,
    path: &[String],
    env_key: &str,
    raw_val: &str,
) -> Result<(), ConfigError> {
    let mut cursor = tree;
    for segment in &path[..path.len() - 1] {
        let Some(obj) = cursor.as_object_mut() else {
            return Ok(());
        };
        let Some(next) = obj.get_mut(segment) else {
            return Ok(());
        };
        cursor = next;
    }
    let Some(obj) = cursor.as_object_mut() else {
        return Ok(());
    };
    let leaf = &path[path.len() - 1];
    let Some(slot) = obj.get_mut(leaf) else {
        return Ok(());
    };

    *slot = match slot {
        Value::Bool(_) => match raw_val.trim().to_ascii_lowercase().as_str() {
            "true" | "1" => Value::Bool(true),
            "false" | "0" => Value::Bool(false),
            _ => {
                return Err(ConfigError(format!(
                    "{env_key}: expected boolean (true/false), got {raw_val:?}"
                )));
            }
        },
        Value::Number(existing) => {
            if existing.is_u64() {
                let parsed: u64 = raw_val.trim().parse().map_err(|_| {
                    ConfigError(format!("{env_key}: expected integer, got {raw_val:?}"))
                })?;
                Value::Number(parsed.into())
            } else if existing.is_i64() {
                let parsed: i64 = raw_val.trim().parse().map_err(|_| {
                    ConfigError(format!("{env_key}: expected integer, got {raw_val:?}"))
                })?;
                Value::Number(parsed.into())
            } else {
                let parsed: f64 = raw_val.trim().parse().map_err(|_| {
                    ConfigError(format!("{env_key}: expected number, got {raw_val:?}"))
                })?;
                let num = serde_json::Number::from_f64(parsed).ok_or_else(|| {
                    ConfigError(format!("{env_key}: non-finite number {raw_val:?}"))
                })?;
                Value::Number(num)
            }
        }
        Value::Array(_) => {
            let trimmed = raw_val.trim();
            if trimmed.starts_with('[') {
                serde_json::from_str::<Value>(trimmed).map_err(|err| {
                    ConfigError(format!("{env_key}: invalid JSON array: {err}"))
                })?
            } else if trimmed.is_empty() {
                Value::Array(Vec::new())
            } else {
                Value::Array(
                    trimmed
                        .split(',')
                        .map(|item| Value::String(item.trim().to_owned()))
                        .collect(),
                )
            }
        }
        Value::Null => {
            if raw_val.is_empty() {
                Value::Null
            } else {
                Value::String(raw_val.to_owned())
            }
        }
        Value::String(_) => Value::String(raw_val.to_owned()),
        Value::Object(_) => {
            serde_json::from_str::<Value>(raw_val)
                .map_err(|err| ConfigError(format!("{env_key}: invalid JSON object: {err}")))?
        }
    };
    Ok(())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfigError(pub String);

impl std::fmt::Display for ConfigError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "invalid configuration: {}", self.0)
    }
}

impl std::error::Error for ConfigError {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uses_defaults_without_environment() {
        let settings =
            Settings::load_from_vars(8080, std::iter::empty::<(&str, &str)>()).expect("defaults");
        assert_eq!(settings.environment, Environment::Local);
        assert_eq!(settings.http.port, 8080);
    }

    #[test]
    fn environment_variables_override_nested_keys() {
        let encryption_key = "11".repeat(32);
        let vars = [
            ("MLMS_ENVIRONMENT", "production"),
            ("MLMS_HTTP__PORT", "9000"),
            ("MLMS_CONTROL_DATABASE__MAX_CONNECTIONS", "3"),
            (
                "MLMS_AUTH__JWT_SECRET",
                "a-production-secret-that-is-long-enough",
            ),
            ("MLMS_SECRETS__ENCRYPTION_KEY", encryption_key.as_str()),
            (
                "MLMS_LIVE__ROOM_TOKEN_SECRET",
                "a-production-room-token-secret-long-enough",
            ),
            ("MLMS_LIVE__TURN_SECRET", "a-production-turn-secret"),
            ("MLMS_AUTH__REQUIRE_ADMIN_TWO_FACTOR", "true"),
            ("MLMS_LIVE__SFU__ANNOUNCE_IP", "203.0.113.7"),
            (
                "MLMS_PLATFORM_AUTH__JWT_SECRET",
                "a-production-platform-secret-that-is-long-enough",
            ),
            (
                "MLMS_DOMAINS__INTERNAL_TOKEN",
                "a-production-internal-token-long-enough",
            ),
        ];

        let settings = Settings::load_from_vars(8080, vars).expect("loads overrides");
        assert_eq!(settings.environment, Environment::Production);
        assert!(settings.environment.json_logs());
        assert_eq!(settings.http.port, 9000);
        assert_eq!(settings.control_database.max_connections, 3);
        assert_eq!(
            settings.live.sfu.announce_ip,
            Some("203.0.113.7".parse().expect("ip"))
        );
    }

    #[test]
    fn bad_env_value_names_the_offending_key() {
        let err = Settings::load_from_vars(8080, [("MLMS_HTTP__PORT", "not-a-port")])
            .err()
            .expect("must fail");
        assert!(err.0.contains("MLMS_HTTP__PORT"), "{err}");
    }

    #[test]
    fn web_links_name_the_organisation() {
        let mut web = WebSettings {
            base_url: "http://localhost:3000/".into(),
        };
        assert_eq!(
            web.tenant_link("hps", "http://hps.modernlms.localhost", "/apply"),
            "http://localhost:3000/apply?tenant=hps"
        );
        assert_eq!(
            web.tenant_link(
                "hps",
                "http://hps.modernlms.localhost",
                "/apply/verify?email=a"
            ),
            "http://localhost:3000/apply/verify?email=a&tenant=hps"
        );
        web.base_url = String::new();
        assert_eq!(
            web.tenant_link("hps", "https://hps.modernlms.app/", "/apply"),
            "https://hps.modernlms.app/apply"
        );
    }

    #[test]
    fn fake_mail_is_active_only_in_local_unless_allowed() {
        let mut settings = Settings::defaults(8081);
        assert!(settings.fake_mail_active(), "on by default in local");
        settings.fake_mail.enabled = false;
        assert!(!settings.fake_mail_active());

        settings.fake_mail.enabled = true;
        settings.environment = Environment::Staging;
        assert!(!settings.fake_mail_active(), "off outside local by default");
        settings.fake_mail.allow_outside_local = true;
        assert!(settings.fake_mail_active());
    }

    #[test]
    fn active_fake_mail_outside_local_needs_its_own_secret_and_never_runs_in_production() {
        let encryption_key = "22".repeat(32);
        let mut vars = vec![
            ("MLMS_ENVIRONMENT", "staging"),
            (
                "MLMS_AUTH__JWT_SECRET",
                "a-staging-secret-that-is-long-enough-yes",
            ),
            ("MLMS_SECRETS__ENCRYPTION_KEY", encryption_key.as_str()),
            (
                "MLMS_LIVE__ROOM_TOKEN_SECRET",
                "a-staging-room-token-secret-long-enough",
            ),
            ("MLMS_LIVE__TURN_SECRET", "a-staging-turn-secret"),
            ("MLMS_AUTH__REQUIRE_ADMIN_TWO_FACTOR", "true"),
            ("MLMS_LIVE__SFU__ANNOUNCE_IP", "203.0.113.8"),
            (
                "MLMS_PLATFORM_AUTH__JWT_SECRET",
                "a-staging-platform-secret-that-is-long-enough",
            ),
            (
                "MLMS_DOMAINS__INTERNAL_TOKEN",
                "a-staging-internal-token-long-enough",
            ),
        ];
        assert!(
            Settings::load_from_vars(8081, vars.iter().copied()).is_ok(),
            "inactive: nothing to check"
        );

        vars.push(("MLMS_FAKE_MAIL__ALLOW_OUTSIDE_LOCAL", "true"));
        let err = Settings::load_from_vars(8081, vars.iter().copied())
            .err()
            .expect("dev secret refused");
        assert!(err.to_string().contains("fake_mail.jwt_secret"), "{err}");

        vars.push((
            "MLMS_FAKE_MAIL__JWT_SECRET",
            "a-staging-fake-mail-secret-long-enough",
        ));
        assert!(Settings::load_from_vars(8081, vars.iter().copied()).is_ok());

        vars[0] = ("MLMS_ENVIRONMENT", "production");
        let err = Settings::load_from_vars(8081, vars.iter().copied())
            .err()
            .expect("refused in production");
        assert!(err.to_string().contains("production"), "{err}");
    }

    #[test]
    fn environment_variables_can_set_push_credentials_from_nothing() {
        let vars = [
            ("MLMS_PUSH__FCM_PROJECT_ID", "modernlms-prod"),
            (
                "MLMS_PUSH__FCM_CLIENT_EMAIL",
                "svc@modernlms-prod.iam.gserviceaccount.com",
            ),
            ("MLMS_PUSH__FCM_PRIVATE_KEY", "-----BEGIN PRIVATE KEY-----"),
            ("MLMS_PUSH__APNS_SANDBOX", "true"),
        ];

        let settings = Settings::load_from_vars(8080, vars).expect("push creds");
        assert_eq!(
            settings.push.fcm_project_id.as_deref(),
            Some("modernlms-prod")
        );
        assert_eq!(
            settings.push.fcm_client_email.as_deref(),
            Some("svc@modernlms-prod.iam.gserviceaccount.com")
        );
        assert!(settings.push.apns_sandbox);
        assert_eq!(settings.push.apns_team_id, None);
    }

    #[test]
    fn environment_variables_can_set_ses_credentials_from_nothing() {
        let vars = [
            ("MLMS_MAIL__SES__ACCESS_KEY_ID", "AKIAEXAMPLE"),
            ("MLMS_MAIL__SES__SECRET_ACCESS_KEY", "secret-example"),
            ("MLMS_MAIL__SES__REGION", "eu-west-1"),
        ];

        let settings = Settings::load_from_vars(8080, vars).expect("ses creds");
        assert_eq!(
            settings.mail.ses.access_key_id.as_deref(),
            Some("AKIAEXAMPLE")
        );
        assert_eq!(
            settings.mail.ses.secret_access_key.as_deref(),
            Some("secret-example")
        );
        assert_eq!(settings.mail.ses.region.as_deref(), Some("eu-west-1"));
    }

    #[test]
    fn environment_variables_can_set_kms_credentials_from_nothing() {
        let vars = [
            ("MLMS_OBJECT_STORAGE__KMS__ACCESS_KEY_ID", "AKIAEXAMPLE"),
            ("MLMS_OBJECT_STORAGE__KMS__SECRET_ACCESS_KEY", "secret-example"),
            ("MLMS_OBJECT_STORAGE__KMS__REGION", "eu-west-1"),
        ];

        let settings = Settings::load_from_vars(8080, vars).expect("kms creds");
        assert_eq!(
            settings.object_storage.kms.access_key_id.as_deref(),
            Some("AKIAEXAMPLE")
        );
        assert_eq!(
            settings.object_storage.kms.secret_access_key.as_deref(),
            Some("secret-example")
        );
        assert_eq!(
            settings.object_storage.kms.region.as_deref(),
            Some("eu-west-1")
        );
    }

    #[test]
    fn rejects_development_secrets_outside_local() {
        let err = Settings::load_from_vars(8080, [("MLMS_ENVIRONMENT", "staging")])
            .err()
            .expect("must be rejected");
        assert!(err.0.contains("jwt_secret"), "{err}");
    }

    #[test]
    fn rejects_malformed_encryption_key() {
        let mut settings = Settings::defaults(8080);
        settings.secrets.encryption_key = "not-hex".into();
        assert!(settings.validate().is_err());
    }

    #[test]
    fn room_token_secret_must_differ_from_jwt_secret() {
        let mut settings = Settings::defaults(8080);
        settings.live.room_token_secret = settings.auth.jwt_secret.clone();
        let err = settings.validate().expect_err("must be rejected");
        assert!(err.0.contains("room_token_secret"), "{err}");
    }

    #[test]
    fn platform_jwt_secret_must_differ_from_other_secrets() {
        let mut settings = Settings::defaults(8080);
        settings.platform_auth.jwt_secret = settings.auth.jwt_secret.clone();
        let err = settings.validate().expect_err("must be rejected");
        assert!(err.0.contains("platform_auth.jwt_secret"), "{err}");

        let mut settings = Settings::defaults(8080);
        settings.platform_auth.jwt_secret = settings.live.room_token_secret.clone();
        let err = settings.validate().expect_err("must be rejected");
        assert!(err.0.contains("platform_auth.jwt_secret"), "{err}");
    }

    #[test]
    fn rejects_short_platform_jwt_secret() {
        let mut settings = Settings::defaults(8080);
        settings.platform_auth.jwt_secret = "too-short".into();
        let err = settings.validate().expect_err("must be rejected");
        assert!(err.0.contains("platform_auth.jwt_secret"), "{err}");
    }

    #[test]
    fn rejects_short_internal_token() {
        let mut settings = Settings::defaults(8080);
        settings.domains.internal_token = "too-short".into();
        let err = settings.validate().expect_err("must be rejected");
        assert!(err.0.contains("internal_token"), "{err}");
    }

    #[test]
    fn rejects_development_internal_token_outside_local() {
        let mut settings = Settings::defaults(8080);
        settings.environment = Environment::Staging;
        settings.auth.jwt_secret = "a-production-secret-that-is-long-enough".into();
        settings.secrets.encryption_key = "11".repeat(32);
        settings.live.room_token_secret = "a-production-room-token-secret-long-enough".into();
        settings.live.turn_secret = "a-production-turn-secret".into();
        settings.auth.require_admin_two_factor = true;
        settings.platform_auth.jwt_secret =
            "a-production-platform-secret-that-is-long-enough".into();
        let err = settings.validate().expect_err("must be rejected");
        assert!(err.0.contains("internal_token"), "{err}");
    }
}
