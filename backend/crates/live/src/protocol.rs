//! Signalling protocol v0: JSON text frames over a WebSocket, one message per
//! frame, tagged by `type`.
//!
//! Each participant has up to two WebRTC transports:
//!
//! - **publisher** — the client offers (`publish_offer`), the server answers.
//!   Only roles that may publish open it.
//! - **subscriber** — the server offers (`subscribe_offer`) whenever the set of
//!   forwarded tracks changes, the client answers.
//!
//! Offers only ever flow one way on each transport, so there is no glare.
//!
//! ```text
//! client                                   server
//!   join {token}                  ──▶
//!                                 ◀──  joined {participant_id, participants, tracks}
//!                                 ◀──  subscribe_offer {sdp, mids}
//!   subscribe_answer {sdp}        ──▶
//!   publish_offer {sdp}           ──▶      (host/speaker only)
//!                                 ◀──  publish_answer {sdp}
//!                                 ◀──  track_published / participant_joined / …
//! ```

use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// Unique within one SFU process.
pub type ParticipantId = u64;

/// What a participant may do in a room.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LiveRole {
    /// Runs the class: publishes and (later) moderates.
    Host,
    /// Promoted participant allowed to publish.
    Speaker,
    /// Receives media only.
    Viewer,
    /// Hidden backend subscriber that records the room; never appears in
    /// participant presence lists and cannot publish.
    Recorder,
}

impl LiveRole {
    pub fn can_publish(self) -> bool {
        matches!(self, LiveRole::Host | LiveRole::Speaker)
    }

    pub fn is_hidden(self) -> bool {
        matches!(self, LiveRole::Recorder)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TrackKind {
    Audio,
    Video,
    /// A publisher's screen-share video, alongside (not instead of) their
    /// camera. Carried as a second video track on the same publisher
    /// transport; the SFU tells them apart by which `mid` the client
    /// flagged as the screen in its `publish_offer`.
    ScreenShare,
}

/// Simulcast layer a subscriber prefers. Publishers send RIDs `l`, `m`, `h`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum VideoLayer {
    Low,
    Medium,
    #[default]
    High,
}

impl VideoLayer {
    pub fn rid(self) -> &'static str {
        match self {
            VideoLayer::Low => "l",
            VideoLayer::Medium => "m",
            VideoLayer::High => "h",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ParticipantInfo {
    pub participant_id: ParticipantId,
    pub user_id: Uuid,
    pub display_name: String,
    pub role: LiveRole,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrackInfo {
    pub track_id: String,
    pub participant_id: ParticipantId,
    pub kind: TrackKind,
}

/// Maps an m-line of the subscriber transport to the track it carries.
/// Clients use this rather than remote track ids, which browsers randomise.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MidMapping {
    pub mid: String,
    pub track_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ClientMessage {
    /// Must be the first message. The token comes from `lms-api`.
    Join {
        token: String,
    },
    PublishOffer {
        sdp: String,
        /// The `mid` of this offer's screen-share video m-line, if it's
        /// (re)publishing one — the client's own transceiver mid, read after
        /// `setLocalDescription`. Omitted/`null` for an offer with no screen
        /// share m-line (the initial camera+mic publish, or a renegotiation
        /// that doesn't touch one).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        screen_mid: Option<String>,
    },
    SubscribeAnswer {
        sdp: String,
    },
    SetVideoLayer {
        layer: VideoLayer,
    },
    Leave,
    /// Raise or lower this participant's hand.
    RaiseHand {
        raised: bool,
    },
    /// Host only: make a participant a speaker (may publish) or a viewer.
    SetRole {
        participant_id: ParticipantId,
        role: LiveRole,
    },
    /// Host only: stop or resume forwarding a participant's audio or video.
    MuteParticipant {
        participant_id: ParticipantId,
        kind: TrackKind,
        muted: bool,
    },
    /// Host only: remove a participant from the room.
    RemoveParticipant {
        participant_id: ParticipantId,
    },
    /// Reconnect within the server's grace window using the same room token.
    Rejoin {
        token: String,
        participant_id: ParticipantId,
    },
    /// Application-level heartbeat reply to [`ServerMessage::Ping`].
    Pong,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    InvalidToken,
    BadRequest,
    Forbidden,
    RoomFull,
    Internal,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ServerMessage {
    Joined {
        participant_id: ParticipantId,
        role: LiveRole,
        /// Everyone else already in the room.
        participants: Vec<ParticipantInfo>,
        /// Tracks already published in the room.
        tracks: Vec<TrackInfo>,
    },
    PublishAnswer {
        sdp: String,
    },
    SubscribeOffer {
        sdp: String,
        mids: Vec<MidMapping>,
    },
    ParticipantJoined {
        participant: ParticipantInfo,
    },
    ParticipantLeft {
        participant_id: ParticipantId,
    },
    TrackPublished {
        track: TrackInfo,
    },
    TrackUnpublished {
        track_id: String,
    },
    Error {
        code: ErrorCode,
        message: String,
    },
    /// Participants currently speaking, loudest first.
    ActiveSpeakers {
        participant_ids: Vec<ParticipantId>,
    },
    /// The SFU stopped forwarding this video track (outside the last-N);
    /// clients should show the participant without video.
    VideoPaused {
        track_id: String,
    },
    VideoResumed {
        track_id: String,
    },
    HandRaised {
        participant_id: ParticipantId,
        raised: bool,
    },
    /// A speaker may publish; a viewer's tracks are unpublished and its
    /// publisher transport closed.
    RoleChanged {
        participant_id: ParticipantId,
        role: LiveRole,
    },
    MutedByHost {
        participant_id: ParticipantId,
        kind: TrackKind,
        muted: bool,
    },
    /// Sent to a removed participant just before the session closes.
    RemovedByHost,
    /// Application-level heartbeat; clients reply with [`ClientMessage::Pong`].
    Ping,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn publish_offer_screen_mid_is_optional() {
        let plain: ClientMessage =
            serde_json::from_value(json!({"type": "publish_offer", "sdp": "v=0"})).expect("parse");
        assert_eq!(
            plain,
            ClientMessage::PublishOffer {
                sdp: "v=0".into(),
                screen_mid: None
            }
        );
        let screen: ClientMessage = serde_json::from_value(
            json!({"type": "publish_offer", "sdp": "v=0", "screen_mid": "2"}),
        )
        .expect("parse");
        assert_eq!(
            screen,
            ClientMessage::PublishOffer {
                sdp: "v=0".into(),
                screen_mid: Some("2".into())
            }
        );
        assert_eq!(
            serde_json::to_value(ClientMessage::PublishOffer {
                sdp: "v=0".into(),
                screen_mid: None
            })
            .expect("serialise"),
            json!({"type": "publish_offer", "sdp": "v=0"}),
            "screen_mid is omitted, not sent as null, when absent"
        );
    }

    #[test]
    fn client_messages_use_snake_case_type_tags() {
        let message: ClientMessage =
            serde_json::from_value(json!({"type": "set_video_layer", "layer": "medium"}))
                .expect("parse");
        assert_eq!(
            message,
            ClientMessage::SetVideoLayer {
                layer: VideoLayer::Medium
            }
        );
        let leave: ClientMessage = serde_json::from_value(json!({"type": "leave"})).expect("parse");
        assert_eq!(leave, ClientMessage::Leave);
    }

    #[test]
    fn server_messages_serialise_with_type_tags() {
        let message = ServerMessage::TrackPublished {
            track: TrackInfo {
                track_id: "7-1".into(),
                participant_id: 7,
                kind: TrackKind::Video,
            },
        };
        assert_eq!(
            serde_json::to_value(&message).expect("serialise"),
            json!({
                "type": "track_published",
                "track": {"track_id": "7-1", "participant_id": 7, "kind": "video"}
            })
        );
    }

    #[test]
    fn forwarding_updates_serialise_with_type_tags() {
        assert_eq!(
            serde_json::to_value(ServerMessage::ActiveSpeakers {
                participant_ids: vec![3, 1]
            })
            .expect("serialise"),
            json!({"type": "active_speakers", "participant_ids": [3, 1]})
        );
        assert_eq!(
            serde_json::to_value(ServerMessage::VideoPaused {
                track_id: "3-1".into()
            })
            .expect("serialise"),
            json!({"type": "video_paused", "track_id": "3-1"})
        );
    }

    #[test]
    fn moderation_messages_use_the_wire_format() {
        let promote: ClientMessage = serde_json::from_value(
            json!({"type": "set_role", "participant_id": 7, "role": "speaker"}),
        )
        .expect("parse");
        assert_eq!(
            promote,
            ClientMessage::SetRole {
                participant_id: 7,
                role: LiveRole::Speaker
            }
        );
        assert_eq!(
            serde_json::to_value(ServerMessage::MutedByHost {
                participant_id: 7,
                kind: TrackKind::Audio,
                muted: true
            })
            .expect("serialise"),
            json!({"type": "muted_by_host", "participant_id": 7, "kind": "audio", "muted": true})
        );
        assert_eq!(
            serde_json::to_value(ServerMessage::RemovedByHost).expect("serialise"),
            json!({"type": "removed_by_host"})
        );
    }

    #[test]
    fn only_hosts_and_speakers_publish() {
        assert!(LiveRole::Host.can_publish());
        assert!(LiveRole::Speaker.can_publish());
        assert!(!LiveRole::Viewer.can_publish());
        assert!(!LiveRole::Recorder.can_publish());
        assert!(!LiveRole::Host.is_hidden());
        assert!(!LiveRole::Viewer.is_hidden());
        assert!(LiveRole::Recorder.is_hidden());
    }
}
