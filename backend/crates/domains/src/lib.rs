//! Custom domain ownership checks (PLAN.md §5, ADR 0007).
//!
//! An organisation proves it controls a hostname by publishing a TXT record
//! at `_modernlms-verify.{hostname}` holding the token we issued. The check
//! runs when an admin asks for it and again periodically while the domain is
//! served.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use hickory_resolver::TokioResolver;
use hickory_resolver::proto::rr::RData;

/// Label under which the ownership record is published.
pub const VERIFY_LABEL: &str = "_modernlms-verify";
const LOOKUP_TIMEOUT: Duration = Duration::from_secs(10);

/// Where the ownership record for `hostname` lives.
pub fn record_name(hostname: &str) -> String {
    format!("{VERIFY_LABEL}.{hostname}")
}

/// A new verification token: 192 random bits.
pub fn new_token() -> String {
    let bytes: [u8; 24] = rand::random();
    format!("mlms-{}", URL_SAFE_NO_PAD.encode(bytes))
}

/// Why a check failed. The messages are shown to the organisation's admins.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CheckError {
    #[error("No TXT record was found at {0}. DNS changes can take up to an hour to appear.")]
    RecordMissing(String),
    #[error("The TXT record at {0} does not contain this domain's verification token.")]
    TokenMismatch(String),
    #[error("The DNS lookup for {0} failed: {1}")]
    Lookup(String, String),
}

#[derive(Debug, thiserror::Error)]
#[error("DNS resolver: {0}")]
pub struct ResolverError(String);

/// Looks up ownership records: in DNS, or in a fixed table for tests.
#[derive(Clone)]
pub struct Verifier(Source);

#[derive(Clone)]
enum Source {
    Dns(Arc<TokioResolver>),
    Fixed(FixedRecords),
}

/// TXT records served by [`Verifier::fixed`], by record name.
#[derive(Clone, Default)]
pub struct FixedRecords(Arc<Mutex<HashMap<String, Vec<String>>>>);

impl FixedRecords {
    /// Publishes `values` at `name`, replacing what was there.
    pub fn set(&self, name: &str, values: &[&str]) {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(
                name.to_ascii_lowercase(),
                values.iter().map(|v| (*v).to_owned()).collect(),
            );
    }

    pub fn remove(&self, name: &str) {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(&name.to_ascii_lowercase());
    }

    fn get(&self, name: &str) -> Option<Vec<String>> {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&name.to_ascii_lowercase())
            .cloned()
    }
}

impl Verifier {
    /// Uses the system's DNS configuration (`/etc/resolv.conf`).
    pub fn system() -> Result<Self, ResolverError> {
        let resolver = TokioResolver::builder_tokio()
            .map_err(|err| ResolverError(err.to_string()))?
            .build()
            .map_err(|err| ResolverError(err.to_string()))?;
        Ok(Self(Source::Dns(Arc::new(resolver))))
    }

    /// Serves records from memory.
    pub fn fixed() -> (Self, FixedRecords) {
        let records = FixedRecords::default();
        (Self(Source::Fixed(records.clone())), records)
    }

    /// Checks that `hostname` publishes `token`.
    pub async fn check(&self, hostname: &str, token: &str) -> Result<(), CheckError> {
        let name = record_name(hostname);
        let values = self.txt_records(&name).await?;
        if values.is_empty() {
            Err(CheckError::RecordMissing(name))
        } else if values.iter().any(|value| value.trim() == token) {
            Ok(())
        } else {
            Err(CheckError::TokenMismatch(name))
        }
    }

    /// TXT values published at `name` (an absolute or relative record name,
    /// not necessarily under [`VERIFY_LABEL`]): in DNS, or in a fixed table
    /// for tests. Empty when there are none. Reused by `mail_domains.rs`
    /// (lms-api) for DKIM/SPF/DMARC checks, which look up different record
    /// names than the domain-ownership check above.
    pub async fn txt_records(&self, name: &str) -> Result<Vec<String>, CheckError> {
        match &self.0 {
            Source::Fixed(records) => Ok(records.get(name).unwrap_or_default()),
            Source::Dns(resolver) => lookup_txt(resolver, name).await,
        }
    }
}

/// TXT values at `name`, each record's strings joined; empty when there are none.
async fn lookup_txt(resolver: &TokioResolver, name: &str) -> Result<Vec<String>, CheckError> {
    // A trailing dot makes the name absolute, skipping search domains.
    let query = format!("{name}.");
    let lookup = match tokio::time::timeout(LOOKUP_TIMEOUT, resolver.txt_lookup(query)).await {
        Err(_) => {
            return Err(CheckError::Lookup(name.to_owned(), "timed out".to_owned()));
        }
        Ok(Err(err)) if err.is_no_records_found() || err.is_nx_domain() => return Ok(Vec::new()),
        Ok(Err(err)) => return Err(CheckError::Lookup(name.to_owned(), err.to_string())),
        Ok(Ok(lookup)) => lookup,
    };
    Ok(lookup
        .answers()
        .iter()
        .filter_map(|record| match &record.data {
            RData::TXT(txt) => Some(
                txt.txt_data
                    .iter()
                    .map(|part| String::from_utf8_lossy(part))
                    .collect::<String>(),
            ),
            _ => None,
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn records_live_under_the_verify_label() {
        assert_eq!(
            record_name("lms.hps.edu.pk"),
            "_modernlms-verify.lms.hps.edu.pk"
        );
    }

    #[test]
    fn tokens_are_random_and_txt_safe() {
        let (a, b) = (new_token(), new_token());
        assert_ne!(a, b);
        assert_eq!(a.len(), "mlms-".len() + 32);
        assert!(
            a.bytes()
                .all(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_')
        );
    }

    #[tokio::test]
    async fn checks_fixed_records() {
        let (verifier, records) = Verifier::fixed();
        let name = record_name("lms.hps.edu.pk");
        assert_eq!(
            verifier.check("lms.hps.edu.pk", "mlms-t").await,
            Err(CheckError::RecordMissing(name.clone()))
        );

        records.set(&name, &["google-site-verification=x"]);
        assert_eq!(
            verifier.check("lms.hps.edu.pk", "mlms-t").await,
            Err(CheckError::TokenMismatch(name.clone()))
        );

        records.set(&name.to_ascii_uppercase(), &["other", " mlms-t "]);
        assert_eq!(verifier.check("lms.hps.edu.pk", "mlms-t").await, Ok(()));

        records.remove(&name);
        assert!(verifier.check("lms.hps.edu.pk", "mlms-t").await.is_err());
    }

    #[test]
    fn messages_name_the_record() {
        let message = CheckError::RecordMissing("_modernlms-verify.a.com".into()).to_string();
        assert!(message.contains("_modernlms-verify.a.com"), "{message}");
    }
}
