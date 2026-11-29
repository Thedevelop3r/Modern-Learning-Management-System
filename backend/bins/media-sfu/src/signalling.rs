//! WebSocket signalling endpoint (`GET /v1/signal`), speaking
//! `mlms_live::protocol`. One task per connection; all media state lives in
//! the engine.

use std::time::Duration;

use axum::extract::State;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::response::Response;
use futures_util::{Sink, SinkExt, StreamExt};
use mlms_live::{ClientMessage, ErrorCode, ServerMessage};
use tokio::sync::mpsc;

use crate::AppState;
use crate::engine::{JoinError, JoinRequest, Moderation, PARTICIPANT_EVENT_BUFFER};

const JOIN_TIMEOUT: Duration = Duration::from_secs(10);
/// SDP for many m-lines stays well under this.
const MAX_MESSAGE_BYTES: usize = 256 * 1024;

pub async fn upgrade(ws: WebSocketUpgrade, State(state): State<AppState>) -> Response {
    ws.max_message_size(MAX_MESSAGE_BYTES)
        .on_upgrade(move |socket| session(socket, state))
}

enum FirstMessage {
    Join(String),
    Other,
    Closed,
}

async fn first_message(socket: &mut WebSocket) -> FirstMessage {
    while let Some(message) = socket.recv().await {
        match message {
            Ok(Message::Text(text)) => {
                return match serde_json::from_str::<ClientMessage>(text.as_str()) {
                    Ok(ClientMessage::Join { token }) => FirstMessage::Join(token),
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
    let token = match tokio::time::timeout(JOIN_TIMEOUT, first_message(&mut socket)).await {
        Ok(FirstMessage::Join(token)) => token,
        Ok(FirstMessage::Other) => {
            let _ = send(
                &mut socket,
                &error(ErrorCode::BadRequest, "The first message must be join"),
            )
            .await;
            return;
        }
        Ok(FirstMessage::Closed) => return,
        Err(_) => {
            let _ = send(
                &mut socket,
                &error(ErrorCode::BadRequest, "Timed out waiting for join"),
            )
            .await;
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
    let welcome = ServerMessage::Joined {
        participant_id: participant,
        role: claims.role,
        participants: joined.participants,
        tracks: joined.tracks,
    };

    let (mut sink, mut stream) = socket.split();
    if send(&mut sink, &welcome).await.is_ok() {
        loop {
            tokio::select! {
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
                            Ok(ClientMessage::Join { .. }) => {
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
