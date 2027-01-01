//! A small in-memory map whose entries expire, for the tenant registry.
//!
//! Each entry carries a deadline. With `refresh_on_read` a hit pushes the
//! deadline out again (expire after idle time); without it the deadline is
//! fixed at insertion (expire after a time to live). Expired entries are
//! dropped when read, and swept when the map is full; if it is still full
//! after the sweep, the entry closest to expiry makes room.

use std::collections::HashMap;
use std::hash::Hash;
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

type Entries<K, V> = HashMap<K, (V, Instant)>;

pub(crate) struct ExpiringCache<K, V> {
    entries: Mutex<Entries<K, V>>,
    lifetime: Duration,
    refresh_on_read: bool,
    capacity: usize,
}

impl<K: Eq + Hash + Clone, V: Clone> ExpiringCache<K, V> {
    /// Entries live for `ttl` from insertion.
    pub(crate) fn time_to_live(ttl: Duration, capacity: usize) -> Self {
        Self::new(ttl, false, capacity)
    }

    /// Entries live until unread for `idle`.
    pub(crate) fn time_to_idle(idle: Duration, capacity: usize) -> Self {
        Self::new(idle, true, capacity)
    }

    fn new(lifetime: Duration, refresh_on_read: bool, capacity: usize) -> Self {
        Self {
            entries: Mutex::new(HashMap::new()),
            lifetime,
            refresh_on_read,
            capacity: capacity.max(1),
        }
    }

    fn lock(&self) -> MutexGuard<'_, Entries<K, V>> {
        self.entries
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    pub(crate) fn get(&self, key: &K) -> Option<V> {
        self.get_at(key, Instant::now())
    }

    fn get_at(&self, key: &K, now: Instant) -> Option<V> {
        let mut entries = self.lock();
        let (value, deadline) = entries.get_mut(key)?;
        if *deadline <= now {
            entries.remove(key);
            return None;
        }
        if self.refresh_on_read {
            *deadline = now + self.lifetime;
        }
        Some(value.clone())
    }

    pub(crate) fn insert(&self, key: K, value: V) {
        self.insert_at(key, value, Instant::now());
    }

    fn insert_at(&self, key: K, value: V, now: Instant) {
        let mut entries = self.lock();
        if entries.len() >= self.capacity && !entries.contains_key(&key) {
            entries.retain(|_, (_, deadline)| *deadline > now);
            if entries.len() >= self.capacity
                && let Some(soonest) = entries
                    .iter()
                    .min_by_key(|(_, (_, deadline))| *deadline)
                    .map(|(k, _)| k.clone())
            {
                entries.remove(&soonest);
            }
        }
        entries.insert(key, (value, now + self.lifetime));
    }

    pub(crate) fn invalidate(&self, key: &K) {
        self.lock().remove(key);
    }

    pub(crate) fn clear(&self) {
        self.lock().clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SEC: Duration = Duration::from_secs(1);

    #[test]
    fn time_to_live_expires_from_insertion() {
        let cache = ExpiringCache::time_to_live(10 * SEC, 10);
        let start = Instant::now();
        cache.insert_at("a", 1, start);
        assert_eq!(cache.get_at(&"a", start + 9 * SEC), Some(1));
        assert_eq!(cache.get_at(&"a", start + 10 * SEC), None);
    }

    #[test]
    fn time_to_idle_is_extended_by_reads() {
        let cache = ExpiringCache::time_to_idle(10 * SEC, 10);
        let start = Instant::now();
        cache.insert_at("a", 1, start);
        assert_eq!(cache.get_at(&"a", start + 8 * SEC), Some(1));
        assert_eq!(cache.get_at(&"a", start + 16 * SEC), Some(1));
        assert_eq!(cache.get_at(&"a", start + 27 * SEC), None);
    }

    #[test]
    fn full_cache_evicts_expired_then_soonest() {
        let cache = ExpiringCache::time_to_live(10 * SEC, 2);
        let start = Instant::now();
        cache.insert_at("old", 1, start);
        cache.insert_at("mid", 2, start + 5 * SEC);
        // "old" has expired by now, so it makes room.
        cache.insert_at("new", 3, start + 11 * SEC);
        assert_eq!(cache.get_at(&"mid", start + 11 * SEC), Some(2));
        assert_eq!(cache.get_at(&"new", start + 11 * SEC), Some(3));
        // Nothing expired: the entry closest to expiry ("mid") goes.
        cache.insert_at("newest", 4, start + 12 * SEC);
        assert_eq!(cache.get_at(&"mid", start + 12 * SEC), None);
        assert_eq!(cache.get_at(&"new", start + 12 * SEC), Some(3));
        assert_eq!(cache.get_at(&"newest", start + 12 * SEC), Some(4));
    }

    #[test]
    fn invalidate_removes() {
        let cache = ExpiringCache::time_to_live(10 * SEC, 2);
        cache.insert("a", 1);
        cache.invalidate(&"a");
        assert_eq!(cache.get(&"a"), None);
    }
}
