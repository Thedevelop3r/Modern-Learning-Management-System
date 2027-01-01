//! A headless WebRTC participant built on str0m. It speaks the real signalling
//! protocol and media path, so it is used for load tests (`sfu-bot`) and
//! integration tests.
//!
//! A publisher sends synthetic Opus (50 frames/s) and VP8 (30 frames/s) at a
//! chosen bitrate; the payload bytes are not decodable, but packetisation,
//! keyframe flags and sizes are realistic for forwarding.

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::net::{IpAddr, SocketAddr};
use std::time::{Duration, Instant};

use anyhow::{Context, bail};
use futures_util::{SinkExt, StreamExt};
use mlms_live::{ClientMessage, ErrorCode, LiveRole, ParticipantId, ServerMessage, TrackKind};
use str0m::change::{SdpAnswer, SdpOffer, SdpPendingOffer};
use str0m::format::Codec;
use str0m::media::{Direction, MediaKind, MediaTime, Mid};
use str0m::net::{DatagramRecv, Protocol, Receive};
use str0m::{Candidate, Event, IceConnectionState, Input, Output, Rtc};
use tokio::net::UdpSocket;
use tokio_tungstenite::tungstenite::Message;

const AUDIO_INTERVAL: Duration = Duration::from_millis(20);
const VIDEO_INTERVAL: Duration = Duration::from_micros(33_333);
const OPUS_FRAME_BYTES: usize = 60;
/// A keyframe every 2 seconds, four times the size of a delta frame.
const KEYFRAME_EVERY: u64 = 60;

#[derive(Debug, Clone, Copy)]
pub enum BotMode {
    Publisher {
        video_kbps: u32,
    },
    Subscriber,
    /// Joins as a viewer and starts publishing once the host promotes it.
    PublishWhenPromoted {
        video_kbps: u32,
    },
}

/// A command a bot sends some time after joining.
#[derive(Debug, Clone)]
pub struct BotAction {
    pub after: Duration,
    pub command: BotCommand,
}

/// Participants are addressed by display name and resolved from the room roster.
#[derive(Debug, Clone)]
pub enum BotCommand {
    RaiseHand(bool),
    SetRole {
        name: String,
        role: LiveRole,
    },
    Mute {
        name: String,
        kind: TrackKind,
        muted: bool,
    },
    Remove {
        name: String,
    },
    /// Publisher only: renegotiates to add a second video track flagged as
    /// a screen share (`publish_offer`'s `screen_mid`), same as a real
    /// client adding one mid-session.
    ShareScreen,
}

#[derive(Debug, Clone)]
pub struct BotOptions {
    pub signalling_url: String,
    pub token: String,
    pub mode: BotMode,
    pub duration: Duration,
    /// Local address for media; must be reachable by the SFU.
    pub bind_ip: IpAddr,
    /// Publishers: audio level (dBov, 0 is loudest) sent with every audio frame.
    pub audio_level: Option<i8>,
    /// Commands to send after joining, in order.
    pub actions: Vec<BotAction>,
}

#[derive(Debug, Clone, Default)]
pub struct BotReport {
    pub participant_id: Option<ParticipantId>,
    pub connected_after: Option<Duration>,
    pub first_media_after: Option<Duration>,
    pub audio_frames: u64,
    pub video_frames: u64,
    pub video_keyframes: u64,
    pub media_bytes: u64,
    /// Keyframe requests received from the SFU (publishers).
    pub keyframe_requests: u64,
    /// Subscribers: frames received per track id.
    pub audio_frames_by_track: BTreeMap<String, u64>,
    pub video_frames_by_track: BTreeMap<String, u64>,
    /// Video tracks the SFU currently reports as paused.
    pub paused_tracks: Vec<String>,
    /// Last active-speaker list received.
    pub active_speakers: Vec<ParticipantId>,
    /// This bot's current role.
    pub role: Option<LiveRole>,
    /// Participants with a raised hand.
    pub hands_raised: Vec<ParticipantId>,
    pub role_changes: Vec<(ParticipantId, LiveRole)>,
    pub mutes: Vec<(ParticipantId, TrackKind, bool)>,
    /// The host removed this bot.
    pub removed: bool,
    pub error: Option<(ErrorCode, String)>,
}

struct Synthetic {
    audio: Mid,
    video: Mid,
    video_frame_bytes: usize,
    started: Option<Instant>,
    next_audio: Instant,
    next_video: Instant,
    video_frames: u64,
    force_keyframe: bool,
    audio_level: Option<i8>,
    /// Set once a `ShareScreen` action renegotiates a second video track.
    screen: Option<Mid>,
    next_screen: Instant,
}

impl Synthetic {
    fn write_due(&mut self, rtc: &mut Rtc, now: Instant) -> anyhow::Result<()> {
        let started = *self.started.get_or_insert_with(|| {
            self.next_audio = now;
            self.next_video = now;
            now
        });

        while self.next_audio <= now {
            let time = media_time(self.next_audio - started);
            write_frame(
                rtc,
                self.audio,
                Codec::Opus,
                self.next_audio,
                time,
                vec![0xfc; OPUS_FRAME_BYTES],
                self.audio_level,
            )?;
            self.next_audio += AUDIO_INTERVAL;
        }
        while self.next_video <= now {
            let keyframe = self.force_keyframe || self.video_frames.is_multiple_of(KEYFRAME_EVERY);
            self.force_keyframe = false;
            let size = if keyframe {
                self.video_frame_bytes * 4
            } else {
                self.video_frame_bytes
            };
            let time = media_time(self.next_video - started);
            write_frame(
                rtc,
                self.video,
                Codec::Vp8,
                self.next_video,
                time,
                vp8_frame(size, keyframe),
                None,
            )?;
            self.video_frames += 1;
            self.next_video += VIDEO_INTERVAL;
        }
        if let Some(screen) = self.screen {
            while self.next_screen <= now {
                let time = media_time(self.next_screen - started);
                write_frame(
                    rtc,
                    screen,
                    Codec::Vp8,
                    self.next_screen,
                    time,
                    vp8_frame(self.video_frame_bytes, true),
                    None,
                )?;
                self.next_screen += VIDEO_INTERVAL;
            }
        }
        Ok(())
    }
}

fn media_time(elapsed: Duration) -> MediaTime {
    MediaTime::from_micros(u64::try_from(elapsed.as_micros()).unwrap_or(u64::MAX))
}

fn write_frame(
    rtc: &mut Rtc,
    mid: Mid,
    codec: Codec,
    wallclock: Instant,
    time: MediaTime,
    data: Vec<u8>,
    audio_level: Option<i8>,
) -> anyhow::Result<()> {
    let Some(writer) = rtc.writer(mid) else {
        return Ok(());
    };
    let Some(pt) = writer
        .payload_params()
        .find(|params| params.spec().codec == codec)
        .map(|params| params.pt())
    else {
        bail!("{codec:?} was not negotiated");
    };
    let writer = match audio_level {
        Some(level) => writer.audio_level(level, level >= -50),
        None => writer,
    };
    writer.write(pt, wallclock, time, data)?;
    Ok(())
}

/// A VP8 payload with a valid frame tag (RFC 6386 §9.1): bit 0 of the first
/// byte is the inverse key-frame flag, and key frames carry the start code.
fn vp8_frame(len: usize, keyframe: bool) -> Vec<u8> {
    let mut frame = vec![0_u8; len.max(10)];
    frame[0] = if keyframe { 0x10 } else { 0x11 };
    if keyframe {
        frame[3..6].copy_from_slice(&[0x9d, 0x01, 0x2a]);
        frame[6..8].copy_from_slice(&640_u16.to_le_bytes());
        frame[8..10].copy_from_slice(&360_u16.to_le_bytes());
    }
    frame
}

/// A publisher transport with audio and video, its offer and synthetic media.
fn start_publishing(
    local: SocketAddr,
    video_kbps: u32,
    audio_level: Option<i8>,
) -> anyhow::Result<(Rtc, String, SdpPendingOffer, Synthetic)> {
    let mut publisher = new_rtc(local)?;
    let mut change = publisher.sdp_api();
    let audio = change.add_media(MediaKind::Audio, Direction::SendOnly, None, None, None);
    let video = change.add_media(MediaKind::Video, Direction::SendOnly, None, None, None);
    let Some((offer, pending)) = change.apply() else {
        bail!("no publisher offer produced");
    };
    let synthetic = Synthetic {
        audio,
        video,
        video_frame_bytes: usize::try_from(video_kbps).unwrap_or(1_000) * 1_000 / 8 / 30,
        started: None,
        next_audio: Instant::now(),
        next_video: Instant::now(),
        video_frames: 0,
        force_keyframe: true,
        audio_level,
        screen: None,
        next_screen: Instant::now(),
    };
    Ok((publisher, offer.to_sdp_string(), pending, synthetic))
}

fn new_rtc(local: SocketAddr) -> anyhow::Result<Rtc> {
    let mut rtc = Rtc::new(Instant::now());
    rtc.add_local_candidate(Candidate::host(local, "udp").context("host candidate")?);
    Ok(rtc)
}

/// Runs one participant until `duration` elapses, the SFU reports an error or
/// signalling closes.
pub async fn run(options: BotOptions) -> anyhow::Result<BotReport> {
    crate::engine::install_crypto();
    let started = Instant::now();
    let mut report = BotReport::default();

    let (mut ws, _) = tokio_tungstenite::connect_async(options.signalling_url.as_str())
        .await
        .context("connecting to signalling")?;
    send(
        &mut ws,
        &ClientMessage::Join {
            token: options.token.clone(),
        },
    )
    .await?;

    let socket = crate::net::bind_udp(
        SocketAddr::new(options.bind_ip, 0),
        crate::net::DEFAULT_UDP_BUFFER_BYTES,
    )
    .context("binding bot UDP socket")?;
    let local = socket.local_addr()?;

    let mut rtc: Option<Rtc> = None;
    let mut pending: Option<SdpPendingOffer> = None;
    let mut synthetic: Option<Synthetic> = None;
    let mut connected = false;
    let mut track_of_mid: HashMap<String, String> = HashMap::new();
    let mut names: HashMap<String, ParticipantId> = HashMap::new();
    let mut actions: VecDeque<BotAction> = options.actions.clone().into();
    let mut joined_at: Option<tokio::time::Instant> = None;
    let mut buf = vec![0_u8; 2_000];
    let end = tokio::time::Instant::now() + options.duration;
    let mut ticker = tokio::time::interval(Duration::from_millis(5));
    ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

    loop {
        let deadline = match rtc.as_mut() {
            Some(rtc) => drain(
                rtc,
                &socket,
                &mut report,
                &mut synthetic,
                &mut connected,
                started,
                &track_of_mid,
            ),
            None => Instant::now() + Duration::from_millis(100),
        };

        let next_action = joined_at
            .zip(actions.front())
            .map(|(joined, action)| joined + action.after);

        tokio::select! {
            () = tokio::time::sleep_until(end) => break,
            () = tokio::time::sleep_until(next_action.unwrap_or(end)), if next_action.is_some() => {
                if let Some(action) = actions.pop_front() {
                    if matches!(action.command, BotCommand::ShareScreen) {
                        if let (Some(rtc), Some(synthetic)) = (rtc.as_mut(), synthetic.as_mut()) {
                            let mut change = rtc.sdp_api();
                            let screen = change.add_media(MediaKind::Video, Direction::SendOnly, None, None, None);
                            if let Some((offer, offer_pending)) = change.apply() {
                                pending = Some(offer_pending);
                                synthetic.screen = Some(screen);
                                synthetic.next_screen = Instant::now();
                                send(&mut ws, &ClientMessage::PublishOffer {
                                    sdp: offer.to_sdp_string(),
                                    screen_mid: Some(screen.to_string()),
                                }).await?;
                            }
                        } else {
                            tracing::warn!("ShareScreen needs an active publisher transport");
                        }
                    } else {
                        let target = |name: &str| names.get(name).copied();
                        let message = match action.command {
                            BotCommand::RaiseHand(raised) => Some(ClientMessage::RaiseHand { raised }),
                            BotCommand::SetRole { name, role } => target(&name)
                                .map(|participant_id| ClientMessage::SetRole { participant_id, role }),
                            BotCommand::Mute { name, kind, muted } => target(&name)
                                .map(|participant_id| ClientMessage::MuteParticipant { participant_id, kind, muted }),
                            BotCommand::Remove { name } => target(&name)
                                .map(|participant_id| ClientMessage::RemoveParticipant { participant_id }),
                            BotCommand::ShareScreen => unreachable!("handled above"),
                        };
                        match message {
                            Some(message) => send(&mut ws, &message).await?,
                            None => tracing::warn!("bot action target not in the room"),
                        }
                    }
                }
            },
            message = ws.next() => match message {
                Some(Ok(Message::Text(text))) => {
                    let message: ServerMessage = serde_json::from_str(text.as_str())
                        .context("parsing server message")?;
                    match message {
                        ServerMessage::Joined { participant_id, role, participants, .. } => {
                            report.participant_id = Some(participant_id);
                            report.role = Some(role);
                            joined_at = Some(tokio::time::Instant::now());
                            for participant in participants {
                                names.insert(participant.display_name, participant.participant_id);
                            }
                            if let BotMode::Publisher { video_kbps } = options.mode {
                                let (publisher, sdp, offer_pending, media) =
                                    start_publishing(local, video_kbps, options.audio_level)?;
                                send(&mut ws, &ClientMessage::PublishOffer { sdp, screen_mid: None }).await?;
                                pending = Some(offer_pending);
                                synthetic = Some(media);
                                rtc = Some(publisher);
                            }
                        }
                        ServerMessage::ParticipantJoined { participant } => {
                            names.insert(participant.display_name, participant.participant_id);
                        }
                        ServerMessage::RoleChanged { participant_id, role } => {
                            report.role_changes.push((participant_id, role));
                            if report.participant_id == Some(participant_id) {
                                report.role = Some(role);
                                if let BotMode::PublishWhenPromoted { video_kbps } = options.mode
                                    && role.can_publish()
                                    && rtc.is_none()
                                {
                                    let (publisher, sdp, offer_pending, media) =
                                        start_publishing(local, video_kbps, options.audio_level)?;
                                    send(&mut ws, &ClientMessage::PublishOffer { sdp, screen_mid: None }).await?;
                                    pending = Some(offer_pending);
                                    synthetic = Some(media);
                                    rtc = Some(publisher);
                                }
                            }
                        }
                        ServerMessage::HandRaised { participant_id, raised } => {
                            report.hands_raised.retain(|hand| *hand != participant_id);
                            if raised {
                                report.hands_raised.push(participant_id);
                            }
                        }
                        ServerMessage::MutedByHost { participant_id, kind, muted } => {
                            report.mutes.push((participant_id, kind, muted));
                        }
                        ServerMessage::RemovedByHost => report.removed = true,
                        ServerMessage::PublishAnswer { sdp } => {
                            if let (Some(rtc), Some(offer_pending)) = (rtc.as_mut(), pending.take()) {
                                let answer = SdpAnswer::from_sdp_string(&sdp).context("parsing publish answer")?;
                                rtc.sdp_api().accept_answer(offer_pending, answer)?;
                            }
                        }
                        ServerMessage::SubscribeOffer { sdp, mids } => {
                            for mapping in mids {
                                track_of_mid.insert(mapping.mid, mapping.track_id);
                            }
                            if matches!(options.mode, BotMode::Subscriber) {
                                if rtc.is_none() {
                                    rtc = Some(new_rtc(local)?);
                                }
                                if let Some(rtc) = rtc.as_mut() {
                                    let offer = SdpOffer::from_sdp_string(&sdp).context("parsing subscribe offer")?;
                                    let answer = rtc.sdp_api().accept_offer(offer)?;
                                    send(&mut ws, &ClientMessage::SubscribeAnswer { sdp: answer.to_sdp_string() }).await?;
                                }
                            }
                        }
                        ServerMessage::ActiveSpeakers { participant_ids } => {
                            report.active_speakers = participant_ids;
                        }
                        ServerMessage::VideoPaused { track_id } => {
                            if !report.paused_tracks.contains(&track_id) {
                                report.paused_tracks.push(track_id);
                            }
                        }
                        ServerMessage::VideoResumed { track_id } => {
                            report.paused_tracks.retain(|paused| *paused != track_id);
                        }
                        ServerMessage::Ping => {
                            send(&mut ws, &ClientMessage::Pong).await?;
                        }
                        ServerMessage::Error { code, message } => {
                            report.error = Some((code, message));
                            break;
                        }
                        _ => {}
                    }
                }
                Some(Ok(Message::Close(_))) | None => break,
                Some(Err(err)) => {
                    if report.removed {
                        break;
                    }
                    return Err(err).context("signalling failed");
                }
                Some(Ok(_)) => {}
            },
            received = socket.recv_from(&mut buf), if rtc.is_some() => {
                if let (Ok((len, source)), Some(rtc)) = (received, rtc.as_mut())
                    && let Ok(contents) = DatagramRecv::try_from(&buf[..len])
                {
                    let input = Input::Receive(Instant::now(), Receive {
                        proto: Protocol::Udp,
                        source,
                        destination: local,
                        contents,
                    });
                    rtc.handle_input(input)?;
                }
            },
            () = tokio::time::sleep_until(deadline.into()) => {
                if let Some(rtc) = rtc.as_mut() {
                    rtc.handle_input(Input::Timeout(Instant::now()))?;
                }
            },
            _ = ticker.tick(), if connected && synthetic.is_some() => {
                if let (Some(rtc), Some(synthetic)) = (rtc.as_mut(), synthetic.as_mut()) {
                    synthetic.write_due(rtc, Instant::now())?;
                }
            },
        }
    }

    let _ = send(&mut ws, &ClientMessage::Leave).await;
    let _ = ws.close(None).await;
    Ok(report)
}

/// Polls str0m until it only has a timeout left; returns that deadline.
fn drain(
    rtc: &mut Rtc,
    socket: &UdpSocket,
    report: &mut BotReport,
    synthetic: &mut Option<Synthetic>,
    connected: &mut bool,
    started: Instant,
    tracks: &HashMap<String, String>,
) -> Instant {
    loop {
        match rtc.poll_output() {
            Ok(Output::Timeout(at)) => return at,
            Ok(Output::Transmit(transmit)) => {
                let _ = socket.try_send_to(&transmit.contents, transmit.destination);
            }
            Ok(Output::Event(event)) => match event {
                Event::IceConnectionStateChange(IceConnectionState::Connected)
                | Event::Connected => {
                    if !*connected {
                        *connected = true;
                        report.connected_after = Some(started.elapsed());
                    }
                }
                Event::MediaData(data) => {
                    report
                        .first_media_after
                        .get_or_insert_with(|| started.elapsed());
                    report.media_bytes += data.data.len() as u64;
                    let track = tracks
                        .get(&*data.mid)
                        .cloned()
                        .unwrap_or_else(|| data.mid.to_string());
                    match rtc.media(data.mid).map(|media| media.kind()) {
                        Some(MediaKind::Audio) => {
                            report.audio_frames += 1;
                            *report.audio_frames_by_track.entry(track).or_default() += 1;
                        }
                        Some(MediaKind::Video) => {
                            report.video_frames += 1;
                            *report.video_frames_by_track.entry(track).or_default() += 1;
                            if data.is_keyframe() {
                                report.video_keyframes += 1;
                            }
                        }
                        None => {}
                    }
                }
                Event::KeyframeRequest(_) => {
                    report.keyframe_requests += 1;
                    if let Some(synthetic) = synthetic.as_mut() {
                        synthetic.force_keyframe = true;
                    }
                }
                _ => {}
            },
            Err(err) => {
                tracing::debug!(error = %err, "bot transport failed");
                return Instant::now() + Duration::from_millis(100);
            }
        }
    }
}

async fn send<S>(ws: &mut S, message: &ClientMessage) -> anyhow::Result<()>
where
    S: futures_util::Sink<Message> + Unpin,
    S::Error: std::error::Error + Send + Sync + 'static,
{
    let json = serde_json::to_string(message)?;
    ws.send(Message::text(json)).await?;
    Ok(())
}
