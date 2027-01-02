//! End-to-end live-class RTP recording pipeline.
//!
//! Connects to `media-sfu` as a hidden `LiveRole::Recorder` WebRTC subscriber,
//! forwards received video and audio media frames over loopback RTP to an
//! `ffmpeg` process that produces VOD HLS output (`index.m3u8` + `.ts`
//! segments), and uploads the resulting artifacts to the tenant's object
//! storage bucket under `recordings/{session_id}/`.

use std::collections::HashSet;
use std::io::Write as _;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use anyhow::{Context, bail};
use futures_util::{SinkExt, StreamExt};
use mlms_core::TenantId;
use mlms_live::{ClientMessage, LiveRole, ParticipantId, RoomGrant, RoomTokenKeys, ServerMessage};
use str0m::change::SdpOffer;
use str0m::media::MediaKind;
use str0m::net::{DatagramRecv, Protocol, Receive};
use str0m::{Candidate, Event, Input, Output, Rtc};
use tokio::net::UdpSocket;
use tokio_tungstenite::tungstenite::Message;
use uuid::Uuid;

const VIDEO_PAYLOAD_TYPE: u8 = 96;
const AUDIO_PAYLOAD_TYPE: u8 = 111;
const VIDEO_SSRC: u32 = 0x5245_4301;
const AUDIO_SSRC: u32 = 0x5245_4302;
const MAX_RECORDING_DURATION: Duration = Duration::from_secs(6 * 60 * 60);
const EMPTY_ROOM_GRACE: Duration = Duration::from_secs(30);

pub struct RecorderParams<'a> {
    pub tenant_id: Uuid,
    pub session_id: Uuid,
    pub signalling_url: &'a str,
    pub room_tokens: &'a RoomTokenKeys,
    pub ffmpeg_path: &'a str,
    pub storage: &'a mlms_storage::S3Client,
    pub bucket: &'a str,
}

pub struct RecordingOutcome {
    pub manifest_key: String,
    pub duration_secs: i32,
}

/// Builds a loopback SDP description consumed by `ffmpeg` to ingest the
/// forwarded VP8 video and Opus audio RTP streams.
pub fn build_rtp_sdp(video_port: u16, audio_port: u16) -> String {
    format!(
        "v=0\r\n\
         o=- 0 0 IN IP4 127.0.0.1\r\n\
         s=MLMS Live Recording\r\n\
         c=IN IP4 127.0.0.1\r\n\
         t=0 0\r\n\
         m=video {video_port} RTP/AVP {VIDEO_PAYLOAD_TYPE}\r\n\
         a=rtpmap:{VIDEO_PAYLOAD_TYPE} VP8/90000\r\n\
         m=audio {audio_port} RTP/AVP {AUDIO_PAYLOAD_TYPE}\r\n\
         a=rtpmap:{AUDIO_PAYLOAD_TYPE} opus/48000/2\r\n"
    )
}

/// Wraps a media payload into a minimal RFC 3550 12-byte RTP packet.
pub fn build_rtp_packet(
    payload_type: u8,
    sequence_number: u16,
    timestamp: u32,
    ssrc: u32,
    marker: bool,
    payload: &[u8],
) -> Vec<u8> {
    let mut pkt = Vec::with_capacity(12 + payload.len());
    pkt.push(0x80); // V=2, P=0, X=0, CC=0
    pkt.push((if marker { 0x80 } else { 0x00 }) | (payload_type & 0x7f));
    pkt.extend_from_slice(&sequence_number.to_be_bytes());
    pkt.extend_from_slice(&timestamp.to_be_bytes());
    pkt.extend_from_slice(&ssrc.to_be_bytes());
    pkt.extend_from_slice(payload);
    pkt
}

/// Connects to `media-sfu` as a hidden `LiveRole::Recorder`, pipes media into
/// `ffmpeg` to produce HLS, and uploads the manifest and segments to S3.
pub async fn record_session(params: RecorderParams<'_>) -> anyhow::Result<RecordingOutcome> {
    if Command::new(params.ffmpeg_path)
        .arg("-version")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_err()
    {
        bail!("the configured ffmpeg binary could not be run");
    }

    let (token, _) = params
        .room_tokens
        .issue(RoomGrant {
            user_id: Uuid::nil(),
            tenant_id: TenantId::from_uuid(params.tenant_id),
            room: params.session_id.to_string(),
            display_name: "Recorder".to_owned(),
            role: LiveRole::Recorder,
        })
        .context("issuing recorder room token")?;

    let (mut ws, _) = tokio_tungstenite::connect_async(params.signalling_url)
        .await
        .context("connecting recorder to media-sfu signalling")?;
    send_ws(&mut ws, &ClientMessage::Join { token }).await?;

    let webrtc_socket = UdpSocket::bind(SocketAddr::new(IpAddr::V4(Ipv4Addr::UNSPECIFIED), 0))
        .await
        .context("binding recorder WebRTC UDP socket")?;
    let local_addr = webrtc_socket.local_addr()?;

    // Reserve two loopback UDP ports for ffmpeg RTP ingestion.
    let video_probe = std::net::UdpSocket::bind("127.0.0.1:0")?;
    let audio_probe = std::net::UdpSocket::bind("127.0.0.1:0")?;
    let video_port = video_probe.local_addr()?.port();
    let audio_port = audio_probe.local_addr()?.port();
    drop(video_probe);
    drop(audio_probe);

    let rtp_sender = UdpSocket::bind("127.0.0.1:0").await?;
    let video_target = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), video_port);
    let audio_target = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), audio_port);

    let workdir = std::env::temp_dir().join(format!("mlms-rec-{}", params.session_id));
    std::fs::create_dir_all(&workdir)?;
    let sdp_path = workdir.join("input.sdp");
    let manifest_path = workdir.join("index.m3u8");
    std::fs::write(&sdp_path, build_rtp_sdp(video_port, audio_port))?;

    let mut ffmpeg = spawn_ffmpeg(params.ffmpeg_path, &sdp_path, &manifest_path)?;

    let started = Instant::now();
    let deadline_max = tokio::time::Instant::now() + MAX_RECORDING_DURATION;
    let mut rtc: Option<Rtc> = None;
    let mut participants: HashSet<ParticipantId> = HashSet::new();
    let mut saw_participant = false;
    let mut empty_since: Option<Instant> = None;
    let mut video_seq: u16 = 0;
    let mut audio_seq: u16 = 0;
    let mut buf = vec![0_u8; 2_000];

    loop {
        if let Some(since) = empty_since
            && since.elapsed() >= EMPTY_ROOM_GRACE
        {
            break;
        }

        let rtc_deadline = match rtc.as_mut() {
            Some(rtc) => drain_rtc(
                rtc,
                &webrtc_socket,
                &rtp_sender,
                video_target,
                audio_target,
                &mut video_seq,
                &mut audio_seq,
            ),
            None => Instant::now() + Duration::from_secs(1),
        };

        tokio::select! {
            () = tokio::time::sleep_until(deadline_max) => break,
            msg = ws.next() => match msg {
                Some(Ok(Message::Text(text))) => {
                    let server_msg: ServerMessage = serde_json::from_str(&text)
                        .context("decoding signalling message")?;
                    match server_msg {
                        ServerMessage::Joined { participants: initial, .. } => {
                            for p in initial {
                                if !p.role.is_hidden() {
                                    participants.insert(p.participant_id);
                                    saw_participant = true;
                                }
                            }
                            if participants.is_empty() {
                                empty_since = Some(Instant::now());
                            }
                        }
                        ServerMessage::ParticipantJoined { participant } => {
                            if !participant.role.is_hidden() {
                                participants.insert(participant.participant_id);
                                saw_participant = true;
                                empty_since = None;
                            }
                        }
                        ServerMessage::ParticipantLeft { participant_id } => {
                            participants.remove(&participant_id);
                            if saw_participant && participants.is_empty() {
                                empty_since = Some(Instant::now());
                            }
                        }
                        ServerMessage::SubscribeOffer { sdp, .. } => {
                            if rtc.is_none() {
                                let mut created = Rtc::new(Instant::now());
                                created.add_local_candidate(
                                    Candidate::host(local_addr, "udp")
                                        .context("adding recorder host candidate")?,
                                );
                                rtc = Some(created);
                            }
                            if let Some(rtc) = rtc.as_mut() {
                                let offer = SdpOffer::from_sdp_string(&sdp)
                                    .context("parsing subscribe offer")?;
                                let answer = rtc.sdp_api().accept_offer(offer)?;
                                send_ws(
                                    &mut ws,
                                    &ClientMessage::SubscribeAnswer {
                                        sdp: answer.to_sdp_string(),
                                    },
                                )
                                .await?;
                            }
                        }
                        ServerMessage::Ping => {
                            send_ws(&mut ws, &ClientMessage::Pong).await?;
                        }
                        ServerMessage::Error { message, .. } => {
                            tracing::warn!(session_id = %params.session_id, "recorder signalling error: {message}");
                            break;
                        }
                        _ => {}
                    }
                }
                Some(Ok(Message::Close(_))) | None => break,
                Some(Err(err)) => {
                    tracing::warn!(session_id = %params.session_id, "recorder websocket closed with error: {err}");
                    break;
                }
                Some(Ok(_)) => {}
            },
            received = webrtc_socket.recv_from(&mut buf), if rtc.is_some() => {
                if let (Ok((len, source)), Some(rtc)) = (received, rtc.as_mut())
                    && let Ok(contents) = DatagramRecv::try_from(&buf[..len])
                {
                    let input = Input::Receive(
                        Instant::now(),
                        Receive {
                            proto: Protocol::Udp,
                            source,
                            destination: local_addr,
                            contents,
                        },
                    );
                    let _ = rtc.handle_input(input);
                }
            },
            () = tokio::time::sleep_until(rtc_deadline.into()) => {
                if let Some(rtc) = rtc.as_mut() {
                    let _ = rtc.handle_input(Input::Timeout(Instant::now()));
                }
            },
        }
    }

    let _ = send_ws(&mut ws, &ClientMessage::Leave).await;
    let _ = ws.close(None).await;

    stop_ffmpeg(&mut ffmpeg);

    let duration_secs = started.elapsed().as_secs().min(i32::MAX as u64) as i32;
    let upload_result = upload_hls_output(params.storage, params.bucket, params.session_id, &workdir).await;
    let _ = std::fs::remove_dir_all(&workdir);
    let manifest_key = upload_result?;

    Ok(RecordingOutcome {
        manifest_key,
        duration_secs,
    })
}

fn spawn_ffmpeg(ffmpeg_path: &str, sdp_path: &Path, manifest_path: &Path) -> anyhow::Result<Child> {
    Command::new(ffmpeg_path)
        .args([
            "-y",
            "-protocol_whitelist",
            "file,udp,rtp",
            "-i",
        ])
        .arg(sdp_path)
        .args([
            "-c:v",
            "libx264",
            "-preset",
            "veryfast",
            "-c:a",
            "aac",
            "-hls_time",
            "6",
            "-hls_playlist_type",
            "vod",
            "-f",
            "hls",
        ])
        .arg(manifest_path)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .context("spawning ffmpeg for live recording")
}

fn stop_ffmpeg(child: &mut Child) {
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(b"q\n");
        let _ = stdin.flush();
    }
    let deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < deadline {
        if let Ok(Some(_)) = child.try_wait() {
            return;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    let _ = child.kill();
    let _ = child.wait();
}

fn drain_rtc(
    rtc: &mut Rtc,
    webrtc_socket: &UdpSocket,
    rtp_sender: &UdpSocket,
    video_target: SocketAddr,
    audio_target: SocketAddr,
    video_seq: &mut u16,
    audio_seq: &mut u16,
) -> Instant {
    loop {
        match rtc.poll_output() {
            Ok(Output::Timeout(at)) => return at,
            Ok(Output::Transmit(transmit)) => {
                let _ = webrtc_socket.try_send_to(&transmit.contents, transmit.destination);
            }
            Ok(Output::Event(Event::MediaData(data))) => {
                let ts = data.time.numer() as u32;
                match rtc.media(data.mid).map(|m| m.kind()) {
                    Some(MediaKind::Video) => {
                        *video_seq = video_seq.wrapping_add(1);
                        let pkt = build_rtp_packet(
                            VIDEO_PAYLOAD_TYPE,
                            *video_seq,
                            ts,
                            VIDEO_SSRC,
                            true,
                            &data.data,
                        );
                        let _ = rtp_sender.try_send_to(&pkt, video_target);
                    }
                    Some(MediaKind::Audio) => {
                        *audio_seq = audio_seq.wrapping_add(1);
                        let pkt = build_rtp_packet(
                            AUDIO_PAYLOAD_TYPE,
                            *audio_seq,
                            ts,
                            AUDIO_SSRC,
                            false,
                            &data.data,
                        );
                        let _ = rtp_sender.try_send_to(&pkt, audio_target);
                    }
                    None => {}
                }
            }
            Ok(Output::Event(_)) => {}
            Err(_) => return Instant::now() + Duration::from_secs(1),
        }
    }
}

async fn upload_hls_output(
    storage: &mlms_storage::S3Client,
    bucket: &str,
    session_id: Uuid,
    workdir: &Path,
) -> anyhow::Result<String> {
    let prefix = format!("recordings/{session_id}/");
    let mut manifest_key = None;
    for entry in std::fs::read_dir(workdir)? {
        let path = entry?.path();
        let Some(file_name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if !(file_name.ends_with(".m3u8") || file_name.ends_with(".ts")) {
            continue;
        }
        let content_type = if file_name.ends_with(".m3u8") {
            "application/vnd.apple.mpegurl"
        } else {
            "video/mp2t"
        };
        let dest_key = format!("{prefix}{file_name}");
        mlms_storage::upload_file(storage, bucket, &dest_key, &path, content_type).await?;
        if file_name.ends_with(".m3u8") {
            manifest_key = Some(dest_key);
        }
    }
    manifest_key.ok_or_else(|| anyhow::anyhow!("ffmpeg produced no .m3u8 manifest for live recording"))
}

async fn send_ws<S>(ws: &mut S, msg: &ClientMessage) -> anyhow::Result<()>
where
    S: SinkExt<Message> + Unpin,
    S::Error: std::error::Error + Send + Sync + 'static,
{
    let payload = serde_json::to_string(msg)?;
    ws.send(Message::Text(payload.into()))
        .await
        .context("sending recorder signalling message")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rtp_sdp_contains_video_and_audio_ports() {
        let sdp = build_rtp_sdp(5004, 5006);
        assert!(sdp.contains("m=video 5004 RTP/AVP 96"));
        assert!(sdp.contains("m=audio 5006 RTP/AVP 111"));
        assert!(sdp.contains("VP8/90000"));
        assert!(sdp.contains("opus/48000/2"));
    }

    #[test]
    fn rtp_packet_header_encodes_fields() {
        let pkt = build_rtp_packet(96, 42, 90000, 0x1122_3344, true, &[1, 2, 3]);
        assert_eq!(pkt.len(), 15);
        assert_eq!(pkt[0], 0x80);
        assert_eq!(pkt[1], 0x80 | 96);
        assert_eq!(u16::from_be_bytes([pkt[2], pkt[3]]), 42);
        assert_eq!(u32::from_be_bytes([pkt[4], pkt[5], pkt[6], pkt[7]]), 90000);
        assert_eq!(u32::from_be_bytes([pkt[8], pkt[9], pkt[10], pkt[11]]), 0x1122_3344);
        assert_eq!(&pkt[12..], &[1, 2, 3]);
    }
}
