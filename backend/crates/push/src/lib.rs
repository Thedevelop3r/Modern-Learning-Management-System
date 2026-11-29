//! Outgoing push notifications (PLAN.md §6's "in-app + email + push"
//! announcements bullet).
//!
//! [`Pusher::from_settings`] builds a real transport when FCM and/or APNs
//! credentials are configured (see [`mlms_config::PushSettings`]): Android
//! and web tokens go through FCM's HTTP v1 API, iOS tokens through APNs'
//! HTTP/2 provider API. Either, both, or neither can be configured; an
//! unconfigured platform falls back to [`Pusher::log`]'s behaviour for
//! messages of that platform.
//!
//! **Not yet tested with a real FCM/APNs
//! credential.** The token-signing in [`fcm`] and [`apns`] is unit-tested
//! against throwaway test keys (real cryptography, real JWTs, verified
//! against the matching public key) — what is *not* tested anywhere in
//! this project's history is an actual HTTP round trip to
//! `fcm.googleapis.com` or `api.push.apple.com`, since doing so needs a
//! real project/team credential this project has never had access to.

mod apns;
mod fcm;

use std::future::Future;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use mlms_config::PushSettings;

/// One notification for one registered device.
#[derive(Debug, Clone)]
pub struct PushMessage {
    /// The registered device token it would be sent to.
    pub token: String,
    pub title: String,
    pub body: String,
    pub platform: Platform,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Platform {
    Ios,
    Android,
    Web,
}

impl Platform {
    /// Parses the `platform` column/request field (`"ios"`, `"android"`,
    /// `"web"`) — the same set `lms-api`'s device-registration endpoint
    /// validates against.
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "ios" => Some(Self::Ios),
            "android" => Some(Self::Android),
            "web" => Some(Self::Web),
            _ => None,
        }
    }
}

#[derive(Debug, thiserror::Error)]
#[error("push: {0}")]
pub struct PushError(String, bool);

impl PushError {
    /// Whether the provider says this token will never work again (FCM's
    /// `UNREGISTERED`/`NOT_FOUND`, or APNs' 410 Gone / `BadDeviceToken`),
    /// rather than a transient network, credential or provider-outage
    /// failure. [`Pusher::send`] surfaces this as [`PushOutcome::InvalidToken`]
    /// so a caller (`mlms_notify::notify`) can stop sending to it.
    pub fn is_invalid_token(&self) -> bool {
        self.1
    }

    fn invalid_token(err: impl std::fmt::Display) -> Self {
        Self(err.to_string(), true)
    }

    fn new(err: impl std::fmt::Display) -> Self {
        Self(err.to_string(), false)
    }
}

#[derive(Clone)]
pub struct Pusher(Transport);

#[derive(Clone)]
enum Transport {
    /// Logged at debug level, not kept — the default until a real
    /// transport exists.
    Log,
    Memory(Outbox),
    Http {
        fcm: Option<Arc<fcm::FcmSender>>,
        apns: Option<Arc<apns::ApnsSender>>,
    },
    /// Always reports the same outcome, ignoring the message. For tests
    /// that need to force `PushOutcome::InvalidToken` (e.g.
    /// `mlms_notify::notify`'s own auto-unregister behaviour) without a
    /// real FCM/APNs credential to provoke it with.
    Fixed(PushOutcome),
}

/// Messages captured by [`Pusher::memory`].
#[derive(Clone, Default)]
pub struct Outbox(Arc<Mutex<Vec<PushMessage>>>);

impl Outbox {
    /// Every message sent so far, oldest first.
    pub fn messages(&self) -> Vec<PushMessage> {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// The newest message to `token`.
    pub fn last_to(&self, token: &str) -> Option<PushMessage> {
        self.messages().into_iter().rev().find(|m| m.token == token)
    }
}

impl Pusher {
    /// Logs every message rather than delivering it — the fallback for any
    /// platform [`Self::from_settings`] has no credential for.
    pub fn log() -> Self {
        Self(Transport::Log)
    }

    /// A pusher that keeps messages in memory, for tests.
    pub fn memory() -> (Self, Outbox) {
        let outbox = Outbox::default();
        (Self(Transport::Memory(outbox.clone())), outbox)
    }

    /// A pusher that always reports `outcome`, for tests exercising a
    /// caller's reaction to it (e.g. `mlms_notify::notify` deleting the
    /// device registration on [`PushOutcome::InvalidToken`]) without a real
    /// FCM/APNs credential to provoke that outcome with.
    pub fn fixed(outcome: PushOutcome) -> Self {
        Self(Transport::Fixed(outcome))
    }

    /// Builds a real transport from whichever of FCM/APNs has every field
    /// set in `settings`. Fails only if a configured provider's key is
    /// malformed — a straight typo is caught at startup rather than on
    /// the first notification.
    pub fn from_settings(settings: &PushSettings) -> Result<Self, PushError> {
        let client = reqwest::Client::new();
        let fcm = match (
            &settings.fcm_project_id,
            &settings.fcm_client_email,
            &settings.fcm_private_key,
        ) {
            (Some(project_id), Some(client_email), Some(private_key)) => {
                Some(Arc::new(fcm::FcmSender::new(
                    client.clone(),
                    project_id.clone(),
                    client_email.clone(),
                    private_key,
                )?))
            }
            _ => None,
        };
        let apns = match (
            &settings.apns_team_id,
            &settings.apns_key_id,
            &settings.apns_private_key,
            &settings.apns_topic,
        ) {
            (Some(team_id), Some(key_id), Some(private_key), Some(topic)) => {
                Some(Arc::new(apns::ApnsSender::new(
                    client.clone(),
                    team_id.clone(),
                    key_id.clone(),
                    private_key,
                    topic.clone(),
                    settings.apns_sandbox,
                )?))
            }
            _ => None,
        };
        Ok(Self(Transport::Http { fcm, apns }))
    }

    /// Sends `message`, returning whether the caller should stop targeting
    /// its token ([`PushOutcome::InvalidToken`]) — see `mlms_notify::notify`,
    /// the one production caller, which deletes the device registration on
    /// that outcome. [`Transport::Log`] and [`Transport::Memory`] are fake
    /// paths with nothing real to report, so both always return
    /// [`PushOutcome::Delivered`] rather than risk a real device row being
    /// deleted off a send that was never actually attempted.
    pub async fn send(&self, message: PushMessage) -> PushOutcome {
        match &self.0 {
            Transport::Log => {
                tracing::debug!(
                    token = message.token,
                    title = message.title,
                    platform = ?message.platform,
                    "push (logged only, no transport configured)"
                );
                PushOutcome::Delivered
            }
            Transport::Memory(outbox) => {
                outbox
                    .0
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .push(message);
                PushOutcome::Delivered
            }
            Transport::Fixed(outcome) => *outcome,
            Transport::Http { fcm, apns } => {
                let result = match (message.platform, fcm, apns) {
                    (Platform::Android | Platform::Web, Some(sender), _) => {
                        sender.send(&message).await
                    }
                    (Platform::Ios, _, Some(sender)) => sender.send(&message).await,
                    _ => {
                        tracing::debug!(
                            token = message.token,
                            platform = ?message.platform,
                            "push (logged only, no credential configured for this platform)"
                        );
                        return PushOutcome::Delivered;
                    }
                };
                match result {
                    Ok(()) => PushOutcome::Delivered,
                    Err(err) if err.is_invalid_token() => {
                        tracing::info!(
                            token = message.token,
                            platform = ?message.platform,
                            "push token no longer valid"
                        );
                        PushOutcome::InvalidToken
                    }
                    Err(err) => {
                        tracing::warn!(
                            error = %err,
                            token = message.token,
                            platform = ?message.platform,
                            "push delivery failed"
                        );
                        PushOutcome::Failed
                    }
                }
            }
        }
    }
}

/// What happened when [`Pusher::send`] tried to deliver a message.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PushOutcome {
    Delivered,
    /// The provider says this token will never work again; the caller
    /// should stop sending to it.
    InvalidToken,
    /// Failed for some other (transient, credential or provider-outage)
    /// reason; already logged, safe to leave the registration in place.
    Failed,
}

impl Default for Pusher {
    fn default() -> Self {
        Self::log()
    }
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs())
        .unwrap_or(0)
}

/// Caches a bearer/provider token behind an async mutex so concurrent sends
/// share one refresh instead of each signing (and, for FCM, round-tripping
/// to Google) their own. Shared by [`fcm`] and [`apns`], whose tokens both
/// need periodic refreshing but are cheap to hold across many sends.
struct TokenCache {
    state: tokio::sync::Mutex<Option<(String, Instant)>>,
}

impl TokenCache {
    fn new() -> Self {
        Self {
            state: tokio::sync::Mutex::new(None),
        }
    }

    /// Returns the cached token if it has at least `margin` left before
    /// expiry; otherwise calls `refresh` for a new `(token, ttl)` and
    /// caches it.
    async fn get<F, Fut>(&self, margin: Duration, refresh: F) -> Result<String, PushError>
    where
        F: FnOnce() -> Fut,
        Fut: Future<Output = Result<(String, Duration), PushError>>,
    {
        let mut guard = self.state.lock().await;
        if let Some((token, expires_at)) = guard.as_ref()
            && *expires_at > Instant::now() + margin
        {
            return Ok(token.clone());
        }
        let (token, ttl) = refresh().await?;
        *guard = Some((token.clone(), Instant::now() + ttl));
        Ok(token)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn message(token: &str) -> PushMessage {
        PushMessage {
            token: token.into(),
            title: "Hello".into(),
            body: "Body".into(),
            platform: Platform::Android,
        }
    }

    #[tokio::test]
    async fn memory_outbox_keeps_messages_in_order() {
        let (pusher, outbox) = Pusher::memory();
        pusher.send(message("device-a")).await;
        pusher.send(message("device-b")).await;
        assert_eq!(outbox.messages().len(), 2);
        assert!(outbox.last_to("device-b").is_some());
        assert!(outbox.last_to("device-c").is_none());
    }

    #[tokio::test]
    async fn log_transport_never_panics_with_no_outbox() {
        Pusher::log().send(message("device-a")).await;
    }

    #[tokio::test]
    async fn fixed_transport_reports_whatever_outcome_it_was_built_with() {
        assert_eq!(
            Pusher::fixed(PushOutcome::InvalidToken)
                .send(message("device-a"))
                .await,
            PushOutcome::InvalidToken
        );
        assert_eq!(
            Pusher::fixed(PushOutcome::Delivered)
                .send(message("device-a"))
                .await,
            PushOutcome::Delivered
        );
    }

    #[test]
    fn push_error_reports_whether_it_is_an_invalid_token() {
        assert!(PushError::invalid_token("gone").is_invalid_token());
        assert!(!PushError::new("network blip").is_invalid_token());
    }

    #[test]
    fn platform_parses_the_three_registered_values_only() {
        assert_eq!(Platform::parse("ios"), Some(Platform::Ios));
        assert_eq!(Platform::parse("android"), Some(Platform::Android));
        assert_eq!(Platform::parse("web"), Some(Platform::Web));
        assert_eq!(Platform::parse("desktop"), None);
    }

    fn unconfigured() -> PushSettings {
        PushSettings {
            fcm_project_id: None,
            fcm_client_email: None,
            fcm_private_key: None,
            apns_team_id: None,
            apns_key_id: None,
            apns_private_key: None,
            apns_topic: None,
            apns_sandbox: false,
        }
    }

    #[test]
    fn from_settings_with_nothing_configured_builds_an_all_log_http_transport() {
        // The default configuration. Still exercises the real code path (not `Pusher::log`)
        // so a missing/malformed field on a partially-configured provider
        // is caught here rather than only in production.
        let pusher = Pusher::from_settings(&unconfigured()).expect("no key to fail parsing");
        assert!(matches!(
            pusher.0,
            Transport::Http {
                fcm: None,
                apns: None
            }
        ));
    }

    #[tokio::test]
    async fn http_transport_falls_back_to_logging_an_unconfigured_platform() {
        let pusher = Pusher::from_settings(&unconfigured()).expect("no key to fail parsing");
        // No FCM/APNs credential is configured for either platform, so
        // this must log rather than panic or hang trying to reach a real
        // transport that was never built.
        pusher.send(message("device-a")).await;
        let mut ios = message("device-b");
        ios.platform = Platform::Ios;
        pusher.send(ios).await;
    }

    #[test]
    fn from_settings_rejects_a_malformed_configured_key() {
        let settings = PushSettings {
            fcm_project_id: Some("p".into()),
            fcm_client_email: Some("e@p.iam.gserviceaccount.com".into()),
            fcm_private_key: Some("not a pem key".into()),
            ..unconfigured()
        };
        assert!(Pusher::from_settings(&settings).is_err());
    }
}
