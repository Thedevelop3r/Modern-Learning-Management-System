//! Outgoing email (PLAN.md §5, ADR 0008).
//!
//! Mail goes out over SMTP: Mailpit in the local stack, the SES SMTP
//! interface or another relay elsewhere. Tests use an in-memory outbox.
//! [`SesClient`] is a separate, optional concern: Amazon SES's own *API*
//! (not its SMTP interface), used only for creating a real domain identity
//! with Easy DKIM (`lms-api::mail_domains`) -- nothing about actually
//! sending a message goes through it.

use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex, PoisonError};

use lettre::address::Envelope;
use lettre::message::Mailbox;
use lettre::message::header::ContentType;
use lettre::{Address, AsyncSmtpTransport, AsyncTransport, Message, Tokio1Executor};
use mlms_config::MailSettings;

mod ses;
pub use ses::{DkimIdentity, SesClient, SesError};

/// A plain-text message. Not `Debug`: bodies can carry verification links.
#[derive(Clone)]
pub struct Email {
    pub to: String,
    pub subject: String,
    pub text: String,
}

#[derive(Debug, thiserror::Error)]
#[error("mail: {0}")]
pub struct MailError(String);

impl MailError {
    fn new(err: impl std::fmt::Display) -> Self {
        Self(err.to_string())
    }
}

#[derive(Clone)]
pub struct Mailer {
    from: Mailbox,
    transport: Transport,
    /// Addresses this platform keeps itself (development fake inboxes, LMS
    /// mailboxes), delivered by storing the message rather than over SMTP.
    local: Vec<Arc<dyn LocalDelivery>>,
}

/// A message on its way to a mailbox this platform keeps itself.
#[derive(Clone)]
pub struct LocalMessage {
    /// The sender's display name, when it has one ("Modern LMS").
    pub from_name: Option<String>,
    /// The sender's bare address, what a reply goes to.
    pub from_address: String,
    /// The recipient this copy is for.
    pub to: String,
    /// Everyone the message was addressed to and copied to, for display and
    /// reply-all; just `[to]` for a single-recipient send.
    pub to_addresses: Vec<String>,
    pub cc_addresses: Vec<String>,
    pub subject: String,
    pub text: String,
}

/// Delivery to addresses this platform keeps itself instead of handing them
/// to SMTP: development fake inboxes, and organisations' LMS mailboxes.
/// [`Mailer`] asks [`LocalDelivery::claims`] for every recipient first, so
/// every existing sender (signup links, sign-in details, announcements,
/// reminders) reaches those mailboxes with no change of its own.
pub trait LocalDelivery: Send + Sync {
    /// Whether `address` belongs here, by its domain alone. A claimed address
    /// that turns out not to exist fails delivery; it never falls through to
    /// SMTP.
    fn claims(&self, address: &str) -> bool;

    fn deliver<'a>(
        &'a self,
        message: LocalMessage,
    ) -> Pin<Box<dyn Future<Output = Result<(), MailError>> + Send + 'a>>;
}

impl MailError {
    /// For [`LocalDelivery`] implementations outside this crate.
    pub fn delivery(err: impl std::fmt::Display) -> Self {
        Self::new(err)
    }
}

/// The domain part of an address, lower-cased; `None` without exactly one `@`.
pub fn address_domain(address: &str) -> Option<String> {
    let (local, domain) = address.trim().rsplit_once('@')?;
    (!local.is_empty() && !local.contains('@') && !domain.is_empty())
        .then(|| domain.to_ascii_lowercase())
}

#[derive(Clone)]
enum Transport {
    Smtp(AsyncSmtpTransport<Tokio1Executor>),
    Memory(Outbox),
}

/// A message with the address it was actually sent from -- `Email` itself
/// doesn't carry one, since an override is passed to [`Mailer::send_as`]
/// alongside it rather than stored on the message.
#[derive(Clone)]
struct SentEmail {
    email: Email,
    from: String,
}

/// Messages captured by [`Mailer::memory`].
#[derive(Clone, Default)]
pub struct Outbox(Arc<Mutex<Vec<SentEmail>>>);

impl Outbox {
    fn push(&self, email: Email, from: String) {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(SentEmail { email, from });
    }

    /// Every message sent so far, oldest first.
    pub fn messages(&self) -> Vec<Email> {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .map(|sent| sent.email.clone())
            .collect()
    }

    /// The newest message to `to`.
    pub fn last_to(&self, to: &str) -> Option<Email> {
        self.messages()
            .into_iter()
            .rev()
            .find(|email| email.to.eq_ignore_ascii_case(to))
    }

    /// The address the newest message to `to` was actually sent from --
    /// this platform's own shared address unless [`Mailer::send_as`] was
    /// given an override (an organisation's own verified sending domain).
    pub fn last_from(&self, to: &str) -> Option<String> {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .rev()
            .find(|sent| sent.email.to.eq_ignore_ascii_case(to))
            .map(|sent| sent.from.clone())
    }
}

impl Mailer {
    /// SMTP transport from `smtp://host:port` or `smtps://user:pass@host`
    /// (see lettre's `from_url`; `?tls=required` forces STARTTLS).
    pub fn from_settings(settings: &MailSettings) -> Result<Self, MailError> {
        let transport = AsyncSmtpTransport::<Tokio1Executor>::from_url(&settings.smtp_url)
            .map_err(MailError::new)?
            .build();
        Ok(Self {
            from: settings.from.parse().map_err(MailError::new)?,
            transport: Transport::Smtp(transport),
            local: Vec::new(),
        })
    }

    /// A mailer that keeps messages in memory.
    pub fn memory() -> (Self, Outbox) {
        let outbox = Outbox::default();
        let mailer = Self {
            from: Mailbox::new(
                None,
                "no-reply@modernlms.test".parse().expect("valid address"),
            ),
            transport: Transport::Memory(outbox.clone()),
            local: Vec::new(),
        };
        (mailer, outbox)
    }

    /// Delivers mail for the addresses `local` claims by storing it, instead
    /// of over this mailer's own transport. Several can be added (fake
    /// inboxes, LMS mailboxes); the first to claim an address delivers it.
    /// Every clone made afterwards shares them.
    #[must_use]
    pub fn with_local_delivery(mut self, local: Arc<dyn LocalDelivery>) -> Self {
        self.local.push(local);
        self
    }

    pub async fn send(&self, email: Email) -> Result<(), MailError> {
        self.send_as(email, None).await
    }

    /// Like [`Mailer::send`], but from `from_override` instead of this
    /// mailer's own configured address, when given -- an organisation's own
    /// verified sending domain (PLAN.md §5), for example.
    pub async fn send_as(
        &self,
        email: Email,
        from_override: Option<&str>,
    ) -> Result<(), MailError> {
        let from: Mailbox = match from_override {
            Some(address) => address.parse().map_err(MailError::new)?,
            None => self.from.clone(),
        };
        if let Some(local) = self.local.iter().find(|local| local.claims(&email.to)) {
            local
                .deliver(LocalMessage {
                    from_name: from.name.clone(),
                    from_address: from.email.to_string(),
                    to: email.to.trim().to_owned(),
                    to_addresses: vec![email.to.trim().to_owned()],
                    cc_addresses: Vec::new(),
                    subject: email.subject,
                    text: email.text,
                })
                .await?;
            tracing::debug!("email delivered locally");
            return Ok(());
        }
        let message = Message::builder()
            .from(from.clone())
            .to(email.to.parse().map_err(MailError::new)?)
            .subject(&email.subject)
            .header(ContentType::TEXT_PLAIN)
            .body(email.text.clone())
            .map_err(MailError::new)?;
        match &self.transport {
            Transport::Smtp(smtp) => {
                smtp.send(message).await.map_err(MailError::new)?;
            }
            Transport::Memory(outbox) => {
                outbox.push(email, from.to_string());
            }
        }
        tracing::debug!("email sent");
        Ok(())
    }
}

/// One recipient's outcome from [`Mailer::send_to_many`].
#[derive(Debug)]
pub struct RecipientResult {
    pub address: String,
    pub result: Result<(), MailError>,
}

impl Mailer {
    /// Sends one message to several `to` and `cc` recipients, from
    /// `from` (an address, optionally `"Name" <address>`). Addresses a local
    /// deliverer claims each get their own stored copy listing every
    /// recipient; everyone else gets one SMTP message with To and Cc headers.
    /// Returns each recipient's outcome, never failing as a whole.
    pub async fn send_to_many(
        &self,
        to: &[String],
        cc: &[String],
        subject: &str,
        text: &str,
        from: &str,
    ) -> Vec<RecipientResult> {
        let from: Mailbox = match from.parse() {
            Ok(from) => from,
            Err(err) => {
                let message = err.to_string();
                return to
                    .iter()
                    .chain(cc)
                    .map(|address| RecipientResult {
                        address: address.clone(),
                        result: Err(MailError(message.clone())),
                    })
                    .collect();
            }
        };
        let mut results = Vec::new();
        let mut external_to = Vec::new();
        let mut external_cc = Vec::new();
        for (address, is_cc) in to
            .iter()
            .map(|a| (a, false))
            .chain(cc.iter().map(|a| (a, true)))
        {
            match self.local.iter().find(|local| local.claims(address)) {
                Some(local) => {
                    let result = local
                        .deliver(LocalMessage {
                            from_name: from.name.clone(),
                            from_address: from.email.to_string(),
                            to: address.clone(),
                            to_addresses: to.to_vec(),
                            cc_addresses: cc.to_vec(),
                            subject: subject.to_owned(),
                            text: text.to_owned(),
                        })
                        .await;
                    results.push(RecipientResult {
                        address: address.clone(),
                        result,
                    });
                }
                None if is_cc => external_cc.push(address.clone()),
                None => external_to.push(address.clone()),
            }
        }
        if !external_to.is_empty() || !external_cc.is_empty() {
            let outcome = self
                .send_external(
                    &from,
                    (to, cc),
                    &external_to
                        .iter()
                        .chain(&external_cc)
                        .cloned()
                        .collect::<Vec<_>>(),
                    subject,
                    text,
                )
                .await;
            for address in external_to.into_iter().chain(external_cc) {
                results.push(RecipientResult {
                    address,
                    result: outcome
                        .as_ref()
                        .map(|_| ())
                        .map_err(|err| MailError(err.0.clone())),
                });
            }
        }
        // In the order the sender listed them, to and then cc.
        let order: Vec<&String> = to.iter().chain(cc).collect();
        results.sort_by_key(|r| {
            order
                .iter()
                .position(|a| **a == r.address)
                .unwrap_or(usize::MAX)
        });
        results
    }

    /// One SMTP message whose To and Cc headers list everyone (so outside
    /// recipients can reply to all), carried only to `recipients`.
    async fn send_external(
        &self,
        from: &Mailbox,
        (to, cc): (&[String], &[String]),
        recipients: &[String],
        subject: &str,
        text: &str,
    ) -> Result<(), MailError> {
        let mut builder = Message::builder().from(from.clone()).subject(subject);
        for address in to {
            builder = builder.to(address.parse().map_err(MailError::new)?);
        }
        for address in cc {
            builder = builder.cc(address.parse().map_err(MailError::new)?);
        }
        let envelope_to: Vec<Address> = recipients
            .iter()
            .map(|a| a.parse().map_err(MailError::new))
            .collect::<Result<_, _>>()?;
        let envelope =
            Envelope::new(Some(from.email.clone()), envelope_to).map_err(MailError::new)?;
        let message = builder
            .envelope(envelope)
            .header(ContentType::TEXT_PLAIN)
            .body(text.to_owned())
            .map_err(MailError::new)?;
        match &self.transport {
            Transport::Smtp(smtp) => {
                smtp.send(message).await.map_err(MailError::new)?;
            }
            Transport::Memory(outbox) => {
                for address in recipients {
                    outbox.push(
                        Email {
                            to: address.clone(),
                            subject: subject.to_owned(),
                            text: text.to_owned(),
                        },
                        from.to_string(),
                    );
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn email(to: &str) -> Email {
        Email {
            to: to.into(),
            subject: "Hello".into(),
            text: "Body".into(),
        }
    }

    #[tokio::test]
    async fn memory_outbox_keeps_messages_in_order() {
        let (mailer, outbox) = Mailer::memory();
        mailer.send(email("a@example.com")).await.expect("send");
        mailer.send(email("B@example.com")).await.expect("send");
        assert_eq!(outbox.messages().len(), 2);
        assert!(outbox.last_to("b@example.com").is_some());
        assert!(outbox.last_to("c@example.com").is_none());
    }

    #[tokio::test]
    async fn rejects_invalid_recipients() {
        let (mailer, outbox) = Mailer::memory();
        assert!(mailer.send(email("not an address")).await.is_err());
        assert!(outbox.messages().is_empty());
    }

    #[tokio::test]
    async fn send_as_overrides_the_configured_from_address() {
        let (mailer, outbox) = Mailer::memory();
        mailer.send(email("a@example.com")).await.expect("send");
        assert_eq!(
            outbox.last_from("a@example.com").as_deref(),
            Some("no-reply@modernlms.test")
        );

        mailer
            .send_as(email("b@example.com"), Some("no-reply@hps.edu.pk"))
            .await
            .expect("send");
        assert_eq!(
            outbox.last_from("b@example.com").as_deref(),
            Some("no-reply@hps.edu.pk")
        );
    }

    #[tokio::test]
    async fn send_as_rejects_an_invalid_from_override() {
        let (mailer, outbox) = Mailer::memory();
        let result = mailer
            .send_as(email("a@example.com"), Some("not an address"))
            .await;
        assert!(result.is_err());
        assert!(outbox.messages().is_empty());
    }

    /// Keeps whatever is sent to `@fake.test`; refuses `nobody@fake.test`.
    #[derive(Default)]
    struct FakeDomain(Mutex<Vec<LocalMessage>>);

    impl LocalDelivery for FakeDomain {
        fn claims(&self, address: &str) -> bool {
            address_domain(address).as_deref() == Some("fake.test")
        }

        fn deliver<'a>(
            &'a self,
            message: LocalMessage,
        ) -> Pin<Box<dyn Future<Output = Result<(), MailError>> + Send + 'a>> {
            Box::pin(async move {
                if message.to.starts_with("nobody@") {
                    return Err(MailError::delivery("no such mailbox"));
                }
                self.0
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .push(message);
                Ok(())
            })
        }
    }

    #[tokio::test]
    async fn claimed_addresses_are_delivered_locally_and_the_rest_by_transport() {
        let local = Arc::new(FakeDomain::default());
        let (mailer, outbox) = Mailer::memory();
        let mailer = mailer.with_local_delivery(local.clone());

        mailer
            .send(email(" Ayesha@FAKE.test "))
            .await
            .expect("local");
        mailer
            .send(email("a@example.com"))
            .await
            .expect("transport");
        mailer
            .send_as(
                email("b@fake.test"),
                Some("Admissions <admissions@hps.test>"),
            )
            .await
            .expect("local, from an override");

        let delivered = local
            .0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        assert_eq!(delivered.len(), 2);
        assert_eq!(delivered[0].to, "Ayesha@FAKE.test");
        assert_eq!(delivered[0].from_address, "no-reply@modernlms.test");
        assert_eq!(delivered[0].from_name, None);
        assert_eq!(delivered[1].from_address, "admissions@hps.test");
        assert_eq!(delivered[1].from_name.as_deref(), Some("Admissions"));
        assert_eq!(delivered[1].subject, "Hello");
        assert_eq!(
            outbox.messages().len(),
            1,
            "only the unclaimed address used SMTP"
        );
    }

    #[tokio::test]
    async fn many_recipients_split_between_local_copies_and_one_smtp_message() {
        let local = Arc::new(FakeDomain::default());
        let (mailer, outbox) = Mailer::memory();
        let mailer = mailer.with_local_delivery(local.clone());
        let to = vec!["a@fake.test".to_owned(), "x@example.com".to_owned()];
        let cc = vec!["nobody@fake.test".to_owned(), "y@example.com".to_owned()];

        let results = mailer
            .send_to_many(&to, &cc, "Hello", "Body", "\"Sara Khan\" <sara@hps.test>")
            .await;

        let ok: Vec<(&str, bool)> = results
            .iter()
            .map(|r| (r.address.as_str(), r.result.is_ok()))
            .collect();
        assert_eq!(
            ok,
            vec![
                ("a@fake.test", true),
                ("x@example.com", true),
                ("nobody@fake.test", false),
                ("y@example.com", true),
            ]
        );
        let delivered = local
            .0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        assert_eq!(delivered.len(), 1);
        assert_eq!(delivered[0].to_addresses, to);
        assert_eq!(delivered[0].cc_addresses, cc);
        assert_eq!(delivered[0].from_name.as_deref(), Some("Sara Khan"));
        assert_eq!(
            outbox.messages().len(),
            2,
            "both outside recipients, one SMTP message"
        );
        assert_eq!(
            outbox.last_from("y@example.com").as_deref(),
            // lettre prints a name without the quotes it doesn't need.
            Some("Sara Khan <sara@hps.test>")
        );

        let bad = mailer
            .send_to_many(&to, &[], "x", "y", "not an address")
            .await;
        assert!(bad.iter().all(|r| r.result.is_err()));
    }

    #[tokio::test]
    async fn a_claimed_address_that_fails_never_falls_back_to_the_transport() {
        let (mailer, outbox) = Mailer::memory();
        let mailer = mailer.with_local_delivery(Arc::new(FakeDomain::default()));
        assert!(mailer.send(email("nobody@fake.test")).await.is_err());
        assert!(outbox.messages().is_empty());
    }

    #[test]
    fn address_domains() {
        assert_eq!(address_domain("a@Fake.Test").as_deref(), Some("fake.test"));
        assert_eq!(address_domain(" a@b.c ").as_deref(), Some("b.c"));
        assert_eq!(address_domain("no-at-sign"), None);
        assert_eq!(address_domain("@b.c"), None);
        assert_eq!(address_domain("a@"), None);
        assert_eq!(address_domain("a@b@c.d"), None);
    }

    // The pooled transport spawns its connection reaper, so it needs a runtime.
    #[tokio::test]
    async fn builds_smtp_transport_from_settings() {
        let settings = mlms_config::Settings::defaults(0).mail;
        assert!(Mailer::from_settings(&settings).is_ok());
        let bad = MailSettings {
            from: "not a mailbox".into(),
            ..settings
        };
        assert!(Mailer::from_settings(&bad).is_err());
    }
}
