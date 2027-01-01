//! WebSocket signalling endpoint (`GET /v1/signal`), speaking
//! `mlms_live::protocol`. One task per connection; all media state lives in
//! the engine.

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use axum::extract::State;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::response::Response;
use futures_util::{Sink, SinkExt, StreamExt};
use mlms_live::{ClientMessage, ErrorCode, ParticipantId, ServerMessage};
use tokio::sync::mpsc;
use uuid::Uuid;

use crate::AppState;
use crate::engine::{JoinError, JoinRequest, Moderation, PARTICIPANT_EVENT_BUFFER};

const JOIN_TIMEOUT: Duration = Duration::from_secs(10);
/// Server sends an application-level `Ping` every 10 seconds and closes the
/// session after 3 missed `Pong` replies (30 seconds of silence).
const HEARTBEAT_INTERVAL: Duration = Duration::from_secs(10);
const MAX_MISSED_PONGS: u8 = 3;
/// SDP for many m-lines stays well under this.
const MAX_MESSAGE_BYTES: usize = 256 * 1024;

#[derive(Debug, Clone, Copy)]
struct UsedToken {
    exp: u64,
    participant_id: Option<ParticipantId>,
}

/// Tracks used room-token `jti` values until they expire so a token cannot be
/// replayed for a second fresh join, while still permitting a `Rejoin` from the
/// same participant within the token's lifetime.
#[derive(Default)]
struct TokenReplayGuard {
    used: Mutex<HashMap<Uuid, UsedToken>>,
}

impl TokenReplayGuard {
    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<Uuid, UsedToken>> {
        self.used
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn claim_join(&self, jti: Uuid, exp: u64, now: u64) -> bool {
        let mut map = self.lock();
        map.retain(|_, entry| entry.exp >= now);
        if map.contains_key(&jti) {
            return false;
        }
        map.insert(
            jti,
            UsedToken {
                exp,
                participant_id: None,
            },
        );
        true
    }

    fn bind_participant(&self, jti: Uuid, participant_id: ParticipantId) {
        let mut map = self.lock();
        if let Some(entry) = map.get_mut(&jti) {
            entry.participant_id = Some(participant_id);
        }
    }

    fn allow_rejoin(&self, jti: Uuid, participant_id: ParticipantId, exp: u64, now: u64) -> bool {
        let mut map = self.lock();
        map.retain(|_, entry| entry.exp >= now);
        match map.get(&jti) {
            Some(entry) => entry.participant_id == Some(participant_id),
            None => {
                map.insert(
                    jti,
                    UsedToken {
                        exp,
                        participant_id: Some(participant_id),
                    },
                );
                true
            }
        }
    }
}

fn replay_guard() -> &'static TokenReplayGuard {
    static GUARD: OnceLock<TokenReplayGuard> = OnceLock::new();
    GUARD.get_or_init(TokenReplayGuard::default)
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub async fn upgrade(ws: WebSocketUpgrade, State(state): State<AppState>) -> Response {
    ws.max_message_size(MAX_MESSAGE_BYTES)
        .on_upgrade(move |socket| session(socket, state))
}

enum FirstMessage {
    Join(String),
    Rejoin {
        token: String,
        participant_id: ParticipantId,
    },
    Other,
    Closed,
}

async fn first_message(socket: &mut WebSocket) -> FirstMessage {
    while let Some(message) = socket.recv().await {
        match message {
            Ok(Message::Text(text)) => {
                return match serde_json::from_str::<ClientMessage>(text.as_str()) {
                    Ok(ClientMessage::Join { token }) => FirstMessage::Join(token),
                    Ok(ClientMessage::Rejoin {
                        token,
                        participant_id,
                    }) => FirstMessage::Rejoin {
                        token,
                        participant_id,
                    },
                    _ => FirstMessage::Other,
                };
            }
            Ok(Message::Close(_)) | Err(_) => return FirstMessage::Closed,
            Ok(_) => {}
        }
    }
    FirstMessage::Closed
}

async fn session(mut socket: WebSocket, state: AppState) {
    let first = match tokio::time::timeout(JOIN_TIMEOUT, first_message(&mut socket)).await {
        Ok(FirstMessage::Join(token)) => Ok((token, None)),
        Ok(FirstMessage::Rejoin {
            token,
            participant_id,
        }) => Ok((token, Some(participant_id))),
        Ok(FirstMessage::Other) => Err("The first message must be join or rejoin"),
        Ok(FirstMessage::Closed) => return,
        Err(_) => Err("Timed out waiting for join"),
    };
    let (token, rejoin_participant) = match first {
        Ok(parsed) => parsed,
        Err(msg) => {
            let _ = send(&mut socket, &error(ErrorCode::BadRequest, msg)).await;
            return;
        }
    };
    let Ok(claims) = state.tokens.verify(&token) else {
        let _ = send(
            &mut socket,
            &error(ErrorCode::InvalidToken, "Invalid or expired room token"),
        )
        .await;
        return;
    };

    let now = now_secs();
    let allowed = match rejoin_participant {
        None => replay_guard().claim_join(claims.jti, claims.exp, now),
        Some(prev_id) => replay_guard().allow_rejoin(claims.jti, prev_id, claims.exp, now),
    };
    if !allowed {
        let _ = send(
            &mut socket,
            &error(ErrorCode::InvalidToken, "Room token already used"),
        )
        .await;
        return;
    }

    let (events_tx, mut events) = mpsc::channel(PARTICIPANT_EVENT_BUFFER);
    let request = JoinRequest {
        room_key: claims.room_key(),
        user_id: claims.sub,
        display_name: claims.name.clone(),
        role: claims.role,
    };
    let engine = state.engine.place(&request.room_key, request.role).clone();
    let joined = match engine.join(request, events_tx).await {
        Ok(joined) => joined,
        Err(JoinError::RoomFull) => {
            let _ = send(
                &mut socket,
                &error(ErrorCode::RoomFull, "This room is full"),
            )
            .await;
            return;
        }
        Err(JoinError::EngineStopped) => {
            let _ = send(
                &mut socket,
                &error(ErrorCode::Internal, "Media engine unavailable"),
            )
            .await;
            return;
        }
    };
    let participant = joined.participant_id;
    replay_guard().bind_participant(claims.jti, participant);
    let welcome = ServerMessage::Joined {
        participant_id: participant,
        role: claims.role,
        participants: joined.participants,
        tracks: joined.tracks,
    };

    let (mut sink, mut stream) = socket.split();
    if send(&mut sink, &welcome).await.is_ok() {
        let mut heartbeat = tokio::time::interval(HEARTBEAT_INTERVAL);
        heartbeat.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        heartbeat.tick().await;
        let mut missed_pongs: u8 = 0;

        loop {
            tokio::select! {
                _ = heartbeat.tick() => {
                    if missed_pongs >= MAX_MISSED_PONGS {
                        tracing::info!(participant, "closing signalling session after missed heartbeats");
                        break;
                    }
                    missed_pongs += 1;
                    if send(&mut sink, &ServerMessage::Ping).await.is_err() {
                        break;
                    }
                }
                event = events.recv() => match event {
                    Some(message) => {
                        if send(&mut sink, &message).await.is_err() {
                            break;
                        }
                    }
                    // The engine removed this participant.
                    None => break,
                },
                incoming = stream.next() => match incoming {
                    Some(Ok(Message::Text(text))) => {
                        let reply = match serde_json::from_str::<ClientMessage>(text.as_str()) {
                            Ok(ClientMessage::Pong) => {
                                missed_pongs = 0;
                                None
                            }
                            Ok(ClientMessage::PublishOffer { sdp, screen_mid }) => {
                                engine.publish_offer(participant, sdp, screen_mid).await;
                                None
                            }
                            Ok(ClientMessage::SubscribeAnswer { sdp }) => {
                                engine.subscribe_answer(participant, sdp).await;
                                None
                            }
                            Ok(ClientMessage::SetVideoLayer { layer }) => {
                                engine.set_video_layer(participant, layer).await;
                                None
                            }
                            Ok(ClientMessage::RaiseHand { raised }) => {
                                engine.moderate(participant, Moderation::RaiseHand(raised)).await;
                                None
                            }
                            Ok(ClientMessage::SetRole { participant_id, role }) => {
                                engine
                                    .moderate(participant, Moderation::SetRole { target: participant_id, role })
                                    .await;
                                None
                            }
                            Ok(ClientMessage::MuteParticipant { participant_id, kind, muted }) => {
                                engine
                                    .moderate(participant, Moderation::Mute { target: participant_id, kind, muted })
                                    .await;
                                None
                            }
                            Ok(ClientMessage::RemoveParticipant { participant_id }) => {
                                engine
                                    .moderate(participant, Moderation::Remove { target: participant_id })
                                    .await;
                                None
                            }
                            Ok(ClientMessage::Leave) => break,
                            Ok(ClientMessage::Join { .. } | ClientMessage::Rejoin { .. }) => {
                                Some(error(ErrorCode::BadRequest, "Already joined"))
                            }
                            Err(err) => {
                                Some(error(ErrorCode::BadRequest, format!("Invalid message: {err}")))
                            }
                        };
                        if let Some(reply) = reply
                            && send(&mut sink, &reply).await.is_err()
                        {
                            break;
                        }
                    }
                    Some(Ok(Message::Close(_)) | Err(_)) | None => break,
                    // Pings are answered by axum; binary frames are not part of the protocol.
                    Some(Ok(_)) => {}
                },
            }
        }
    }
    // Close cleanly, e.g. after the host removed this participant.
    let _ = sink.close().await;
    engine.leave(participant).await;
}

fn error(code: ErrorCode, message: impl Into<String>) -> ServerMessage {
    ServerMessage::Error {
        code,
        message: message.into(),
    }
}

async fn send<S>(sink: &mut S, message: &ServerMessage) -> Result<(), ()>
where
    S: Sink<Message> + Unpin,
{
    let json = serde_json::to_string(message).map_err(|_| ())?;
    sink.send(Message::Text(json.into())).await.map_err(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replay_guard_blocks_duplicate_join_and_allows_matching_rejoin() {
        let guard = TokenReplayGuard::default();
        let jti = Uuid::now_v7();
        let now = 1_700_000_000;
        let exp = now + 60;

        assert!(guard.claim_join(jti, exp, now));
        guard.bind_participant(jti, 42);

        // Second fresh join with the same token is refused.
        assert!(!guard.claim_join(jti, exp, now + 5));

        // Rejoin from the same participant is allowed; from another is refused.
        assert!(guard.allow_rejoin(jti, 42, exp, now + 10));
        assert!(!guard.allow_rejoin(jti, 99, exp, now + 10));

        // Once expired, entries are pruned.
        assert!(guard.claim_join(jti, exp + 120, exp + 1));
    }
}
