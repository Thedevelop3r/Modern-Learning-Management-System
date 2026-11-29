//! State shared by engine shards so one room can span several of them.
//!
//! - [`RoomDirectory`]: who is in each room and which tracks are published,
//!   across all shards. Updated on joins, leaves and track changes only.
//! - [`ShardMessage`]: room changes, relayed media and keyframe requests sent
//!   between shards. Control messages use unbounded channels so none are
//!   lost; media uses bounded channels and is dropped under backpressure.
//!
//! Every change is written to the directory first and broadcast second, so a
//! participant joining concurrently either sees the change in the directory or
//! receives the broadcast afterwards. Receivers tolerate seeing both.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use mlms_live::{LiveRole, ParticipantId, ParticipantInfo, ServerMessage, TrackInfo, TrackKind};
use str0m::media::{KeyframeRequestKind, Mid, Rid};
use tokio::sync::mpsc;

use crate::media::MediaUnit;

/// Participant ids carry their shard in bits 40+, staying below 2^53 for
/// JavaScript clients.
pub const SHARD_ID_SHIFT: u32 = 40;
/// Relayed frames waiting for one shard; beyond this they are dropped.
const MEDIA_RELAY_BUFFER: usize = 16_384;

/// The shard a participant lives on.
pub fn shard_of(participant: ParticipantId) -> usize {
    usize::try_from(participant >> SHARD_ID_SHIFT).unwrap_or(0)
}

/// A published track, as known across shards.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrackRecord {
    pub origin: ParticipantId,
    pub mid: Mid,
    pub kind: TrackKind,
    pub track_id: String,
    pub simulcast: bool,
}

impl TrackRecord {
    pub fn info(&self) -> TrackInfo {
        TrackInfo {
            track_id: self.track_id.clone(),
            participant_id: self.origin,
            kind: self.kind,
        }
    }
}

/// Everyone already in a room and their tracks, as seen by a joiner.
#[derive(Debug, Default)]
pub struct RoomSnapshot {
    pub participants: Vec<ParticipantInfo>,
    pub tracks: Vec<TrackRecord>,
    /// Current active speakers, loudest first.
    pub speakers: Vec<ParticipantId>,
    /// Video tracks the SFU is not forwarding (outside the last-N).
    pub paused_tracks: Vec<String>,
    pub raised_hands: Vec<ParticipantId>,
    /// Tracks muted by the host, by participant and kind.
    pub muted: Vec<(ParticipantId, TrackKind)>,
}

#[derive(Default)]
struct RoomRecord {
    participants: Vec<ParticipantInfo>,
    tracks: Vec<TrackRecord>,
    speakers: Vec<ParticipantId>,
    paused_tracks: Vec<String>,
    raised_hands: Vec<ParticipantId>,
    muted: Vec<(ParticipantId, TrackKind)>,
}

#[derive(Default)]
pub struct RoomDirectory {
    rooms: Mutex<HashMap<Arc<str>, RoomRecord>>,
}

impl RoomDirectory {
    fn lock(&self) -> MutexGuard<'_, HashMap<Arc<str>, RoomRecord>> {
        // The map stays consistent even if a holder panicked mid-update.
        self.rooms.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Adds `participant` unless the room already has `capacity` members.
    /// Returns who and what was there before.
    pub fn join(
        &self,
        room: &Arc<str>,
        participant: ParticipantInfo,
        capacity: usize,
    ) -> Option<RoomSnapshot> {
        let mut rooms = self.lock();
        if rooms
            .get(room)
            .is_some_and(|record| record.participants.len() >= capacity)
        {
            return None;
        }
        let record = rooms.entry(room.clone()).or_default();
        let snapshot = RoomSnapshot {
            participants: record.participants.clone(),
            tracks: record.tracks.clone(),
            speakers: record.speakers.clone(),
            paused_tracks: record.paused_tracks.clone(),
            raised_hands: record.raised_hands.clone(),
            muted: record.muted.clone(),
        };
        record.participants.push(participant);
        Some(snapshot)
    }

    /// Removes a participant and its tracks; forgets empty rooms.
    pub fn leave(&self, room: &str, participant: ParticipantId) {
        let mut rooms = self.lock();
        let Some(record) = rooms.get_mut(room) else {
            return;
        };
        record
            .participants
            .retain(|p| p.participant_id != participant);
        record.tracks.retain(|track| track.origin != participant);
        record.speakers.retain(|speaker| *speaker != participant);
        record.raised_hands.retain(|hand| *hand != participant);
        record.muted.retain(|(muted, _)| *muted != participant);
        record
            .paused_tracks
            .retain(|id| record.tracks.iter().any(|track| &track.track_id == id));
        if record.participants.is_empty() {
            rooms.remove(room);
        }
    }

    pub fn add_track(&self, room: &str, track: TrackRecord) {
        if let Some(record) = self.lock().get_mut(room) {
            record.tracks.push(track);
        }
    }

    pub fn remove_track(&self, room: &str, origin: ParticipantId, mid: Mid) {
        if let Some(record) = self.lock().get_mut(room) {
            record
                .tracks
                .retain(|track| !(track.origin == origin && track.mid == mid));
            record
                .paused_tracks
                .retain(|id| record.tracks.iter().any(|track| &track.track_id == id));
        }
    }

    pub fn is_member(&self, room: &str, participant: ParticipantId) -> bool {
        self.lock().get(room).is_some_and(|record| {
            record
                .participants
                .iter()
                .any(|p| p.participant_id == participant)
        })
    }

    pub fn set_hand(&self, room: &str, participant: ParticipantId, raised: bool) {
        if let Some(record) = self.lock().get_mut(room) {
            record.raised_hands.retain(|hand| *hand != participant);
            if raised {
                record.raised_hands.push(participant);
            }
        }
    }

    pub fn set_role(&self, room: &str, participant: ParticipantId, role: LiveRole) {
        if let Some(record) = self.lock().get_mut(room) {
            for info in &mut record.participants {
                if info.participant_id == participant {
                    info.role = role;
                }
            }
        }
    }

    pub fn set_muted(&self, room: &str, participant: ParticipantId, kind: TrackKind, muted: bool) {
        if let Some(record) = self.lock().get_mut(room) {
            record.muted.retain(|entry| *entry != (participant, kind));
            if muted {
                record.muted.push((participant, kind));
            }
        }
    }

    pub fn is_muted(&self, room: &str, participant: ParticipantId, kind: TrackKind) -> bool {
        self.lock()
            .get(room)
            .is_some_and(|record| record.muted.contains(&(participant, kind)))
    }

    /// Records a forwarding change made by the room's publishing shard.
    pub fn update_forwarding(
        &self,
        room: &str,
        speakers: &[ParticipantId],
        paused: &[String],
        resumed: &[String],
    ) {
        if let Some(record) = self.lock().get_mut(room) {
            record.speakers = speakers.to_vec();
            for id in paused {
                if !record.paused_tracks.contains(id) {
                    record.paused_tracks.push(id.clone());
                }
            }
            record.paused_tracks.retain(|id| !resumed.contains(id));
        }
    }

    /// Members of `room` on each of `shards` shards.
    pub fn members_per_shard(&self, room: &str, shards: usize) -> Vec<usize> {
        let mut counts = vec![0; shards.max(1)];
        if let Some(record) = self.lock().get(room) {
            for participant in &record.participants {
                if let Some(count) = counts.get_mut(shard_of(participant.participant_id)) {
                    *count += 1;
                }
            }
        }
        counts
    }
}

pub enum ShardMessage {
    ParticipantJoined {
        room: Arc<str>,
        participant: ParticipantInfo,
    },
    ParticipantLeft {
        room: Arc<str>,
        participant: ParticipantId,
        tracks: Vec<TrackRecord>,
    },
    TrackAdded {
        room: Arc<str>,
        track: TrackRecord,
    },
    TrackRemoved {
        room: Arc<str>,
        track: TrackRecord,
    },
    /// A frame or packet from a publisher on the sending shard.
    Media {
        room: Arc<str>,
        origin: ParticipantId,
        data: Arc<MediaUnit>,
    },
    /// Deliver to this shard's members of the room.
    Announce {
        room: Arc<str>,
        message: ServerMessage,
    },
    /// Apply a host's moderation to a participant on the receiving shard.
    Moderate {
        room: Arc<str>,
        target: ParticipantId,
        action: TargetAction,
    },
    /// Forwarding changed in a room; tell local members.
    Forwarding {
        room: Arc<str>,
        /// New active speakers, if they changed.
        speakers: Option<Vec<ParticipantId>>,
        paused: Vec<String>,
        resumed: Vec<String>,
    },
    /// For a publisher on the receiving shard.
    KeyframeRequest {
        origin: ParticipantId,
        mid: Mid,
        rid: Option<Rid>,
        kind: KeyframeRequestKind,
    },
}

/// Moderation applied by the shard hosting the target participant.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TargetAction {
    SetRole(LiveRole),
    Mute { kind: TrackKind, muted: bool },
    Remove,
}

/// Senders to one shard.
pub struct ShardPeer {
    pub control: mpsc::UnboundedSender<ShardMessage>,
    pub media: mpsc::Sender<ShardMessage>,
}

/// Receivers of one shard.
pub struct ShardInbox {
    pub control: mpsc::UnboundedReceiver<ShardMessage>,
    pub media: mpsc::Receiver<ShardMessage>,
}

/// Everything one engine needs to cooperate with the others.
pub struct ShardLinks {
    pub index: usize,
    /// Indexed by shard, including this one (never sent to).
    pub peers: Arc<[ShardPeer]>,
    pub inbox: ShardInbox,
    pub directory: Arc<RoomDirectory>,
}

impl ShardLinks {
    /// Links for `count` shards sharing one directory, in shard order.
    pub fn cluster(count: usize) -> Vec<ShardLinks> {
        let count = count.max(1);
        let directory = Arc::new(RoomDirectory::default());
        let (peers, inboxes): (Vec<_>, Vec<_>) = (0..count)
            .map(|_| {
                let (control_tx, control_rx) = mpsc::unbounded_channel();
                let (media_tx, media_rx) = mpsc::channel(MEDIA_RELAY_BUFFER);
                (
                    ShardPeer {
                        control: control_tx,
                        media: media_tx,
                    },
                    ShardInbox {
                        control: control_rx,
                        media: media_rx,
                    },
                )
            })
            .unzip();
        let peers: Arc<[ShardPeer]> = peers.into();
        inboxes
            .into_iter()
            .enumerate()
            .map(|(index, inbox)| ShardLinks {
                index,
                peers: peers.clone(),
                inbox,
                directory: directory.clone(),
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use mlms_live::LiveRole;
    use uuid::Uuid;

    use super::*;

    fn participant(shard: u64, n: u64) -> ParticipantInfo {
        ParticipantInfo {
            participant_id: (shard << SHARD_ID_SHIFT) + n,
            user_id: Uuid::now_v7(),
            display_name: format!("p{n}"),
            role: LiveRole::Viewer,
        }
    }

    fn track(origin: ParticipantId) -> TrackRecord {
        TrackRecord {
            origin,
            mid: Mid::from("0"),
            kind: TrackKind::Video,
            track_id: format!("{origin}-0"),
            simulcast: false,
        }
    }

    #[test]
    fn participant_ids_encode_their_shard() {
        assert_eq!(shard_of(7), 0);
        assert_eq!(shard_of((3 << SHARD_ID_SHIFT) + 7), 3);
        // Ids stay JavaScript-safe for thousands of shards.
        const { assert!((1_u64 << 53) > (8191 << SHARD_ID_SHIFT)) };
    }

    #[test]
    fn joiners_see_earlier_participants_and_tracks() {
        let directory = RoomDirectory::default();
        let room: Arc<str> = "t/physics".into();
        let host = participant(0, 1);

        let first = directory.join(&room, host.clone(), 10).expect("join");
        assert!(first.participants.is_empty());
        directory.add_track(&room, track(host.participant_id));

        let second = directory.join(&room, participant(1, 1), 10).expect("join");
        assert_eq!(second.participants, vec![host.clone()]);
        assert_eq!(second.tracks, vec![track(host.participant_id)]);
        assert_eq!(directory.members_per_shard(&room, 2), vec![1, 1]);

        directory.remove_track(&room, host.participant_id, Mid::from("0"));
        let third = directory.join(&room, participant(1, 2), 10).expect("join");
        assert!(third.tracks.is_empty());
    }

    #[test]
    fn enforces_capacity_and_forgets_empty_rooms() {
        let directory = RoomDirectory::default();
        let room: Arc<str> = "t/full".into();
        let only = participant(0, 1);
        directory.join(&room, only.clone(), 1).expect("join");
        directory.add_track(&room, track(only.participant_id));
        assert!(directory.join(&room, participant(0, 2), 1).is_none());

        directory.leave(&room, only.participant_id);
        assert_eq!(directory.members_per_shard(&room, 1), vec![0]);
        let fresh = directory.join(&room, participant(0, 3), 1).expect("join");
        assert!(fresh.tracks.is_empty() && fresh.participants.is_empty());
    }
}
