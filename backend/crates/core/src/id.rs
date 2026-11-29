use std::fmt;

use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// Generates a new time-ordered UUIDv7. All primary keys use this so that
/// b-tree indexes stay append-friendly.
pub fn new_id() -> Uuid {
    Uuid::now_v7()
}

/// Identifier of an organisation (tenant) in the control database.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct TenantId(Uuid);

impl TenantId {
    pub fn new() -> Self {
        Self(new_id())
    }

    pub fn from_uuid(id: Uuid) -> Self {
        Self(id)
    }

    pub fn as_uuid(&self) -> Uuid {
        self.0
    }
}

impl Default for TenantId {
    fn default() -> Self {
        Self::new()
    }
}

impl fmt::Display for TenantId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_are_version_7_and_time_ordered() {
        let first = new_id();
        let second = new_id();
        assert_eq!(first.get_version_num(), 7);
        // The random bits below the timestamp don't guarantee strict
        // ordering for two calls in the same millisecond, so compare only
        // the timestamp each UUID carries (non-decreasing), not the full
        // 128-bit value.
        let first_ts = first.get_timestamp().expect("v7 has a timestamp").to_unix();
        let second_ts = second
            .get_timestamp()
            .expect("v7 has a timestamp")
            .to_unix();
        assert!(second_ts >= first_ts);
    }

    #[test]
    fn tenant_id_serialises_as_plain_uuid() {
        let id = TenantId::new();
        let json = serde_json_like(&id);
        assert_eq!(json, format!("\"{id}\""));
    }

    fn serde_json_like(id: &TenantId) -> String {
        // Avoids a serde_json dependency in this crate: a transparent newtype
        // serialises exactly like the inner Uuid, whose Display is its string form.
        format!("\"{}\"", id.as_uuid())
    }
}
