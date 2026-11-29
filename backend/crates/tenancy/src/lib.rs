//! Tenant resolution primitives (PLAN.md §5).
//!
//! A request's `Host` header identifies the organisation: either a platform
//! subdomain (`hps.modernlms.app`) or a verified custom domain
//! (`lms.hps.edu.pk`). This crate classifies hosts, validates slugs and, via
//! [`TenantRegistry`], resolves hosts against the control database and hands
//! out per-tenant database pools.

mod cache;
pub mod events;
pub mod registry;

pub use events::TenantEvents;
pub use registry::{TenantRecord, TenantRegistry, TenantStatus};

use mlms_core::TenantId;

/// Subdomains of the platform domain that can never be tenant slugs.
const RESERVED_SLUGS: &[&str] = &[
    "admin", "api", "app", "assets", "auth", "billing", "cdn", "custom", "docs", "help", "mail",
    "media", "platform", "sfu", "static", "status", "support", "turn", "ws", "www",
];

/// What a request host refers to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TenantHost {
    /// `{slug}.{platform_domain}`
    Platform { slug: String },
    /// Any other hostname; must be looked up in the verified `domains` table.
    Custom { hostname: String },
}

/// The tenant a request has been resolved to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TenantContext {
    pub tenant_id: TenantId,
    pub slug: String,
}

/// Classifies a `Host` header value.
///
/// Returns `None` for the platform's own apex/`www`/reserved hosts and for
/// syntactically invalid hostnames.
pub fn classify_host(host: &str, platform_domain: &str) -> Option<TenantHost> {
    let hostname = normalise_host(host)?;
    let platform_domain = platform_domain.trim_end_matches('.').to_ascii_lowercase();

    if hostname == platform_domain {
        return None;
    }

    if let Some(prefix) = hostname.strip_suffix(&format!(".{platform_domain}")) {
        return is_valid_slug(prefix).then(|| TenantHost::Platform {
            slug: prefix.to_owned(),
        });
    }

    Some(TenantHost::Custom { hostname })
}

/// A slug is a single DNS label of 3–63 characters (`a-z`, `0-9`, `-`), not
/// starting or ending with a hyphen, and not reserved.
pub fn is_valid_slug(slug: &str) -> bool {
    (3..=63).contains(&slug.len()) && is_valid_label(slug) && !RESERVED_SLUGS.contains(&slug)
}

fn normalise_host(host: &str) -> Option<String> {
    let host = host.trim();
    // Strip a port, but leave bracketed IPv6 literals to be rejected below.
    let without_port = match host.rsplit_once(':') {
        Some((name, port)) if !name.contains(':') && port.chars().all(|c| c.is_ascii_digit()) => {
            name
        }
        _ => host,
    };
    let hostname = without_port.trim_end_matches('.').to_ascii_lowercase();

    let labels: Vec<&str> = hostname.split('.').collect();
    let valid = hostname.len() <= 253
        && labels.len() >= 2
        && labels.iter().all(|label| is_valid_label(label))
        // Bare IP addresses are never tenant hosts.
        && !labels.iter().all(|label| label.chars().all(|c| c.is_ascii_digit()));

    valid.then_some(hostname)
}

fn is_valid_label(label: &str) -> bool {
    (1..=63).contains(&label.len())
        && label
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
        && !label.starts_with('-')
        && !label.ends_with('-')
}

#[cfg(test)]
mod tests {
    use super::*;

    const PLATFORM: &str = "modernlms.app";

    fn platform(slug: &str) -> Option<TenantHost> {
        Some(TenantHost::Platform {
            slug: slug.to_owned(),
        })
    }

    fn custom(hostname: &str) -> Option<TenantHost> {
        Some(TenantHost::Custom {
            hostname: hostname.to_owned(),
        })
    }

    #[test]
    fn resolves_platform_subdomains() {
        assert_eq!(
            classify_host("hps.modernlms.app", PLATFORM),
            platform("hps")
        );
        assert_eq!(
            classify_host("HPS.ModernLMS.app:443", PLATFORM),
            platform("hps")
        );
        assert_eq!(
            classify_host("hps.modernlms.app.", PLATFORM),
            platform("hps")
        );
    }

    #[test]
    fn resolves_custom_domains() {
        assert_eq!(
            classify_host("lms.hps.edu.pk", PLATFORM),
            custom("lms.hps.edu.pk")
        );
        assert_eq!(classify_host("hps.com:8443", PLATFORM), custom("hps.com"));
    }

    #[test]
    fn rejects_platform_and_reserved_hosts() {
        assert_eq!(classify_host("modernlms.app", PLATFORM), None);
        assert_eq!(classify_host("www.modernlms.app", PLATFORM), None);
        assert_eq!(classify_host("api.modernlms.app", PLATFORM), None);
        // Nested subdomains of the platform domain are not tenants.
        assert_eq!(classify_host("a.hps.modernlms.app", PLATFORM), None);
    }

    #[test]
    fn rejects_invalid_hosts() {
        assert_eq!(classify_host("", PLATFORM), None);
        assert_eq!(classify_host("localhost", PLATFORM), None);
        assert_eq!(classify_host("127.0.0.1:8080", PLATFORM), None);
        assert_eq!(classify_host("[::1]:8080", PLATFORM), None);
        assert_eq!(classify_host("bad_host.com", PLATFORM), None);
        assert_eq!(classify_host("-bad.com", PLATFORM), None);
    }

    #[test]
    fn validates_slugs() {
        assert!(is_valid_slug("hps"));
        assert!(is_valid_slug("city-college-2"));
        assert!(!is_valid_slug("ab"));
        assert!(!is_valid_slug("www"));
        assert!(!is_valid_slug("-hps"));
        assert!(!is_valid_slug("hps-"));
        assert!(!is_valid_slug("High_Physics"));
        assert!(!is_valid_slug(&"a".repeat(64)));
    }
}
