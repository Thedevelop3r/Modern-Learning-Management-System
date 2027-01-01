/**
 * Mirrors the backend's signalling protocol v0 exactly
 * (`backend/crates/live/src/protocol.rs`) — JSON text frames over the
 * WebSocket at `JoinRoomResponse.signalling_url`, one message per frame,
 * tagged by `type`. See that file's own doc comment for the full
 * sequence diagram; `media-sfu/static/dev.html` is the one proven
 * browser client this was modelled on.
 */

export type SfuRole = "host" | "speaker" | "viewer";
export type TrackKind = "audio" | "video" | "screen_share";
export type VideoLayer = "low" | "medium" | "high";

export type ParticipantInfo = {
  participant_id: number;
  user_id: string;
  display_name: string;
  role: SfuRole;
};

export type TrackInfo = {
  track_id: string;
  participant_id: number;
  kind: TrackKind;
};

export type MidMapping = {
  mid: string;
  track_id: string;
};

export type ClientMessage =
  | { type: "join"; token: string }
  | { type: "publish_offer"; sdp: string; screen_mid?: string }
  | { type: "subscribe_answer"; sdp: string }
  | { type: "set_video_layer"; layer: VideoLayer }
  | { type: "leave" }
  | { type: "raise_hand"; raised: boolean }
  | { type: "set_role"; participant_id: number; role: SfuRole }
  | { type: "mute_participant"; participant_id: number; kind: TrackKind; muted: boolean }
  | { type: "remove_participant"; participant_id: number }
  | { type: "rejoin"; token: string; participant_id: number }
  | { type: "pong" };

export type ErrorCode = "invalid_token" | "bad_request" | "forbidden" | "room_full" | "internal";

export type ServerMessage =
  | {
      type: "joined";
      participant_id: number;
      role: SfuRole;
      participants: ParticipantInfo[];
      tracks: TrackInfo[];
    }
  | { type: "publish_answer"; sdp: string }
  | { type: "subscribe_offer"; sdp: string; mids: MidMapping[] }
  | { type: "participant_joined"; participant: ParticipantInfo }
  | { type: "participant_left"; participant_id: number }
  | { type: "track_published"; track: TrackInfo }
  | { type: "track_unpublished"; track_id: string }
  | { type: "error"; code: ErrorCode; message: string }
  | { type: "active_speakers"; participant_ids: number[] }
  | { type: "video_paused"; track_id: string }
  | { type: "video_resumed"; track_id: string }
  | { type: "hand_raised"; participant_id: number; raised: boolean }
  | { type: "role_changed"; participant_id: number; role: SfuRole }
  | { type: "muted_by_host"; participant_id: number; kind: TrackKind; muted: boolean }
  | { type: "removed_by_host" }
  | { type: "ping" };
