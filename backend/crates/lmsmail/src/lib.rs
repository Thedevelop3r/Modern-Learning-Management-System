//! Organisations' LMS mailboxes (docs/plans/0001-signup-admissions-mail.md §3.3).
//!
//! Every member of an organisation can have a real mailbox at
//! `{local}@{slug}.mail.{platform_domain}` (e.g. `ali.raza@lgs.mail.modernlms.app`),
//! plus shared ones such as `admissions@`. Mail between them, from fake
//! inboxes, and from the platform's own automatic emails is stored in the
//! organisation's own database: [`LmsMail`] is a [`mlms_mail::LocalDelivery`]
//! for that domain, so any service's [`mlms_mail::Mailer`] delivers there
//! instead of over SMTP. [`store`] is the mailbox and message store the
//! `lms-api` mail endpoints use.

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use mlms_mail::{LocalDelivery, LocalMessage, MailError, address_domain};
use mlms_tenancy::{TenantRegistry, TenantStatus};

pub mod store;

/// The mail domain of organisation `slug`: `{slug}.mail.{platform_domain}`.
pub fn mail_domain(slug: &str, platform_domain: &str) -> String {
    format!(
        "{slug}.mail.{}",
        platform_domain.trim().to_ascii_lowercase()
    )
}

/// The organisation slug an address belongs to, when it's an LMS address
/// under `platform_domain`.
pub fn slug_of(address: &str, platform_domain: &str) -> Option<String> {
    let domain = address_domain(address)?;
    let suffix = format!(".mail.{}", platform_domain.trim().to_ascii_lowercase());
    let slug = domain.strip_suffix(&suffix)?;
    mlms_tenancy::is_valid_slug(slug).then(|| slug.to_owned())
}

/// Delivers mail addressed to any organisation's LMS mail domain into that
/// organisation's mailboxes. Cheap to clone.
#[derive(Clone)]
pub struct LmsMail {
    registry: Arc<TenantRegistry>,
    platform_domain: Arc<str>,
}

impl LmsMail {
    pub fn new(registry: Arc<TenantRegistry>, platform_domain: &str) -> Self {
        Self {
            registry,
            platform_domain: platform_domain.trim().to_ascii_lowercase().into(),
        }
    }

    /// The organisation slug an address belongs to, when it's an LMS address.
    pub fn slug_of(&self, address: &str) -> Option<String> {
        slug_of(address, &self.platform_domain)
    }

    /// `mailer`, delivering mail for LMS addresses into their mailboxes.
    #[must_use]
    pub fn route_through(&self, mailer: mlms_mail::Mailer) -> mlms_mail::Mailer {
        mailer.with_local_delivery(Arc::new(self.clone()))
    }

    async fn deliver_to_tenant(&self, message: LocalMessage) -> Result<(), MailError> {
        let slug = self
            .slug_of(&message.to)
            .ok_or_else(|| MailError::delivery("not an LMS address"))?;
        let record = self
            .registry
            .resolve_host(&format!("{slug}.{}", self.platform_domain))
            .await
            .map_err(MailError::delivery)?
            .filter(|record| record.status == TenantStatus::Active)
            .ok_or_else(|| {
                MailError::delivery(format!("no organisation receives mail at {}", message.to))
            })?;
        let pool = self
            .registry
            .pool(record.context.tenant_id)
            .await
            .map_err(MailError::delivery)?;
        let mut conn = pool.acquire().await.map_err(MailError::delivery)?;
        let domain = mail_domain(&slug, &self.platform_domain);
        store::deliver(&mut conn, &domain, &message).await
    }
}

impl LocalDelivery for LmsMail {
    fn claims(&self, address: &str) -> bool {
        self.slug_of(address).is_some()
    }

    fn deliver<'a>(
        &'a self,
        message: LocalMessage,
    ) -> Pin<Box<dyn Future<Output = Result<(), MailError>> + Send + 'a>> {
        Box::pin(self.deliver_to_tenant(message))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mail_domains_hang_off_the_platform_domain() {
        assert_eq!(
            mail_domain("lgs", "ModernLMS.localhost"),
            "lgs.mail.modernlms.localhost"
        );
    }

    #[test]
    fn only_organisation_mail_domains_are_lms_addresses() {
        let pd = "modernlms.localhost";
        assert_eq!(
            slug_of("ali.raza@lgs.mail.modernlms.localhost", pd).as_deref(),
            Some("lgs")
        );
        assert_eq!(
            slug_of("Ali@LGS.Mail.ModernLMS.localhost", pd).as_deref(),
            Some("lgs")
        );
        for not in [
            "ali@lgs.modernlms.localhost",
            "ali@mail.modernlms.localhost",
            "ali@a.b.mail.modernlms.localhost",
            "ali@www.mail.modernlms.localhost",
            "ali@lgs.mail.modernlms.localhost.evil.test",
            "ali.k7f2@fakemail.localhost",
            "nothing",
        ] {
            assert_eq!(slug_of(not, pd), None, "{not}");
        }
    }
}
