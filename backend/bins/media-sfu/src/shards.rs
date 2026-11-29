//! Engine shards: one OS thread, Tokio current-thread runtime and UDP socket
//! per shard, so rooms use all cores (PLAN.md §7).
//!
//! A room has a home shard chosen by hashing its key. Hosts and speakers
//! always join there; viewers too, until the home shard holds
//! `room_spill_after` members of the room. After that, viewers go to the shard
//! with the fewest members of that room, and the publisher's shard relays
//! media to them (see `cluster`). One large room can therefore use several
//! cores, while small rooms stay on one thread with no relaying.

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::sync::Arc;
use std::thread;

use anyhow::{Context, bail};
use mlms_live::LiveRole;
use tokio::sync::oneshot;

use crate::cluster::{RoomDirectory, ShardLinks};
use crate::engine::{self, EngineConfig, EngineHandle, StatsSnapshot};

#[derive(Clone)]
pub struct Shards {
    shards: Arc<[EngineHandle]>,
    directory: Arc<RoomDirectory>,
    room_spill_after: usize,
}

impl Shards {
    /// Starts `count` shards (at least one). Shard `i` binds the configured
    /// UDP port plus `i`, or an ephemeral port when the configured port is 0.
    pub async fn spawn(config: EngineConfig, count: usize) -> anyhow::Result<Self> {
        let links = ShardLinks::cluster(count);
        let count = links.len();
        let directory = links
            .first()
            .map(|link| link.directory.clone())
            .context("no shard links")?;

        let mut handles = Vec::with_capacity(count);
        for link in links {
            let index = link.index;
            let mut shard = config.clone();
            if config.udp_bind.port() != 0 {
                let Some(port) = u16::try_from(index)
                    .ok()
                    .and_then(|offset| config.udp_bind.port().checked_add(offset))
                else {
                    bail!("UDP port range for {count} shards overflows");
                };
                shard.udp_bind.set_port(port);
            }

            let (ready, started) = oneshot::channel();
            thread::Builder::new()
                .name(format!("sfu-engine-{index}"))
                .spawn(move || run_shard(shard, link, ready))
                .context("starting engine thread")?;
            handles.push(
                started
                    .await
                    .context("engine thread exited during startup")??,
            );
        }
        Ok(Self {
            shards: handles.into(),
            directory,
            room_spill_after: config.room_spill_after.max(1),
        })
    }

    /// The shard a new participant of `room_key` should join.
    pub fn place(&self, room_key: &str, role: LiveRole) -> &EngineHandle {
        let count = self.shards.len();
        let home = shard_index(room_key, count);
        let target = if count == 1 || role.can_publish() {
            home
        } else {
            let members = self.directory.members_per_shard(room_key, count);
            spill_target(&members, home, self.room_spill_after)
        };
        &self.shards[target]
    }

    pub fn len(&self) -> usize {
        self.shards.len()
    }

    pub fn is_empty(&self) -> bool {
        self.shards.is_empty()
    }

    pub fn is_running(&self) -> bool {
        self.shards.iter().all(EngineHandle::is_running)
    }

    /// Totals across shards.
    pub fn stats(&self) -> StatsSnapshot {
        let mut total = StatsSnapshot::default();
        for shard in self.shards.iter() {
            let stats = shard.stats();
            total.shard_rooms.push(stats.rooms);
            total.add(&stats);
        }
        total
    }
}

/// Home until it holds `spill_after` members of the room, then the shard with
/// the fewest members (ties go to home, then the lowest index).
fn spill_target(members: &[usize], home: usize, spill_after: usize) -> usize {
    if members.get(home).copied().unwrap_or(0) < spill_after {
        return home;
    }
    (0..members.len())
        .min_by_key(|&shard| (members[shard], shard != home, shard))
        .unwrap_or(home)
}

fn run_shard(
    config: EngineConfig,
    links: ShardLinks,
    ready: oneshot::Sender<anyhow::Result<EngineHandle>>,
) {
    let runtime = match tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime,
        Err(err) => {
            let _ = ready.send(Err(err.into()));
            return;
        }
    };
    runtime.block_on(async move {
        match engine::bind(config, links).await {
            Ok((handle, task)) => {
                let _ = ready.send(Ok(handle));
                task.await;
            }
            Err(err) => {
                let _ = ready.send(Err(err));
            }
        }
    });
}

/// Stable within a process: `DefaultHasher::new` uses fixed keys.
pub fn shard_index(room_key: &str, shards: usize) -> usize {
    let mut hasher = DefaultHasher::new();
    room_key.hash(&mut hasher);
    let shards = u64::try_from(shards.max(1)).unwrap_or(u64::MAX);
    usize::try_from(hasher.finish() % shards).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rooms_map_to_a_stable_shard_and_spread_out() {
        let first = shard_index("tenant/physics-9a", 8);
        assert_eq!(first, shard_index("tenant/physics-9a", 8));
        assert_eq!(shard_index("anything", 1), 0);

        let mut used = [0_usize; 4];
        for room in 0..400 {
            used[shard_index(&format!("tenant/room-{room}"), 4)] += 1;
        }
        assert!(used.iter().all(|&rooms| rooms > 60), "{used:?}");
    }

    #[test]
    fn viewers_stay_home_until_the_threshold_then_fill_the_emptiest_shard() {
        assert_eq!(spill_target(&[0, 0, 0], 1, 3), 1);
        assert_eq!(spill_target(&[0, 2, 0], 1, 3), 1);
        assert_eq!(spill_target(&[0, 3, 0], 1, 3), 0);
        assert_eq!(spill_target(&[2, 3, 1], 1, 3), 2);
        // Balanced again: prefer home.
        assert_eq!(spill_target(&[3, 3, 3], 1, 3), 1);
    }
}
