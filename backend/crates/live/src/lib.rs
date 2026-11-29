//! Live-class building blocks shared by `lms-api`, `media-sfu` and load bots
//! (PLAN.md §7, ADR 0006).
//!
//! - [`protocol`]: our own signalling protocol, independent of the SFU
//!   implementation, so the LiveKit fallback stays a contained swap.
//! - [`room_token`]: short-lived tokens that admit one user to one room.
//! - [`turn`]: time-limited coturn credentials.

pub mod protocol;
pub mod room_token;
pub mod turn;

pub use protocol::{
    ClientMessage, ErrorCode, LiveRole, MidMapping, ParticipantId, ParticipantInfo, ServerMessage,
    TrackInfo, TrackKind, VideoLayer,
};
pub use room_token::{RoomClaims, RoomGrant, RoomTokenError, RoomTokenKeys, is_valid_room_name};
pub use turn::turn_credentials;
