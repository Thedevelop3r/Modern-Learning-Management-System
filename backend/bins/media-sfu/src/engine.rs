//! The media engine: one Tokio task that owns a UDP socket and every WebRTC
//! transport of the participants placed on its shard.
//!
//! str0m is sans-IO, so the engine does all I/O: datagrams are routed to the
//! transport that accepts them, time is driven by each transport's deadline,
//! and events (new tracks, media, keyframe requests) become [`Action`]s that
//! are applied with access to the whole room. Signalling tasks talk to the
//! engine only through [`EngineHandle`].
//!
//! Each participant has a subscriber transport (server offers) and, when
//! publishing, a publisher transport (client offers). See `mlms_live::protocol`.
//!
//! A room may span shards (see `shards` and `cluster`): room membership and
//! tracks live in the shared directory, media from local publishers is relayed
//! to shards hosting other members, and keyframe requests travel back to the
//! publisher's shard.

use std::cell::Cell;
use std::collections::{HashMap, HashSet, VecDeque};
use std::fs;
use std::future::Future;
use std::net::{IpAddr, SocketAddr};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Once};
use std::time::{Duration, Instant};

use anyhow::Context;
use mlms_live::{
    ErrorCode, LiveRole, MidMapping, ParticipantId, ParticipantInfo, ServerMessage, TrackInfo,
    TrackKind, VideoLayer,
};
use serde::Serialize;
use str0m::change::{SdpAnswer, SdpOffer, SdpPendingOffer};
use str0m::format::Codec;
use str0m::media::{Direction, KeyframeRequestKind, MediaKind, Mid, Pt, Rid};
use str0m::net::{DatagramRecv, Protocol, Receive};
use str0m::rtp::{ExtensionValues, RtpPacket, RtpWrite};
use str0m::{Candidate, Event, IceConnectionState, Input, Output, Rtc};
use tokio::net::UdpSocket;
use tokio::sync::{mpsc, oneshot};
use uuid::Uuid;

use crate::cluster::{
    RoomDirectory, SHARD_ID_SHIFT, ShardInbox, ShardLinks, ShardMessage, ShardPeer, TargetAction,
    TrackRecord, shard_of,
};
use crate::layer::{
    LayerDecision, SIMULCAST_RIDS, TimestampRewriter, choose_layer, keyframe_layers,
};
use crate::media::{MediaUnit, PacketUnit, SequenceRewriter, Vp8Rewriter, starts_keyframe};
use crate::net::SendBatch;
use crate::selection::{Candidate as TrackCandidate, Loudness, active_speakers, select};

const MAX_DATAGRAM: usize = 2_000;
const COMMAND_BUFFER: usize = 1_024;
/// Signalling messages queued for one participant. A client that falls this
/// far behind has stopped reading and is disconnected.
pub const PARTICIPANT_EVENT_BUFFER: usize = 512;
/// Upper bound on how long the loop sleeps without a transport deadline.
const IDLE_WAKE: Duration = Duration::from_millis(100);
/// Keyframes are expensive; one request per track and layer per interval is enough.
const KEYFRAME_REQUEST_INTERVAL: Duration = Duration::from_millis(500);
/// Opened with the first subscriber offer so ICE and DTLS connect before any media exists.
const SUBSCRIBER_CHANNEL: &str = "mlms";
/// How often rooms re-evaluate which audio and video to forward.
const SELECTION_INTERVAL: Duration = Duration::from_millis(250);

#[derive(Debug, Clone)]
pub struct EngineConfig {
    pub udp_bind: SocketAddr,
    /// Announced as the ICE host candidate.
    pub announce_ip: IpAddr,
    pub max_participants_per_room: usize,
    /// Kernel send and receive buffer size for the media socket.
    pub udp_buffer_bytes: usize,
    /// Datagrams per `sendmmsg` call; 1 sends each packet on its own.
    pub send_batch: usize,
    /// Viewers join a room's home shard until it holds this many members of
    /// the room, then spill onto other shards (see `shards`).
    pub room_spill_after: usize,
    /// Forward RTP packets as they arrive instead of depacketising frames and
    /// packetising them again per subscriber.
    pub rtp_forwarding: bool,
    /// Loudest audio tracks forwarded per room (0 = all).
    pub top_n_audio: usize,
    /// Participants whose video is forwarded per room (0 = all).
    pub last_n_video: usize,
}

#[derive(Debug, Clone)]
pub struct JoinRequest {
    /// `{tenant_id}/{room}`.
    pub room_key: String,
    pub user_id: Uuid,
    pub display_name: String,
    pub role: LiveRole,
}

#[derive(Debug)]
pub struct Joined {
    pub participant_id: ParticipantId,
    pub participants: Vec<ParticipantInfo>,
    pub tracks: Vec<TrackInfo>,
}

/// A participant's moderation request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Moderation {
    RaiseHand(bool),
    SetRole {
        target: ParticipantId,
        role: LiveRole,
    },
    Mute {
        target: ParticipantId,
        kind: TrackKind,
        muted: bool,
    },
    Remove {
        target: ParticipantId,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JoinError {
    RoomFull,
    EngineStopped,
}

enum Command {
    Join {
        request: JoinRequest,
        events: mpsc::Sender<ServerMessage>,
        reply: oneshot::Sender<Result<Joined, JoinError>>,
    },
    PublishOffer {
        participant: ParticipantId,
        sdp: String,
        screen_mid: Option<String>,
    },
    SubscribeAnswer {
        participant: ParticipantId,
        sdp: String,
    },
    SetVideoLayer {
        participant: ParticipantId,
        layer: VideoLayer,
    },
    Leave {
        participant: ParticipantId,
    },
    Moderate {
        participant: ParticipantId,
        action: Moderation,
    },
}

/// Cheap to clone; every signalling session holds one.
#[derive(Clone)]
pub struct EngineHandle {
    commands: mpsc::Sender<Command>,
    counters: Arc<Counters>,
    local_candidate: SocketAddr,
}

impl EngineHandle {
    pub fn local_candidate(&self) -> SocketAddr {
        self.local_candidate
    }

    pub fn is_running(&self) -> bool {
        !self.commands.is_closed()
    }

    /// Adds a participant. Engine events for it arrive on `events`; the channel
    /// closes when the engine removes the participant.
    pub async fn join(
        &self,
        request: JoinRequest,
        events: mpsc::Sender<ServerMessage>,
    ) -> Result<Joined, JoinError> {
        let (reply, response) = oneshot::channel();
        self.commands
            .send(Command::Join {
                request,
                events,
                reply,
            })
            .await
            .map_err(|_| JoinError::EngineStopped)?;
        response.await.map_err(|_| JoinError::EngineStopped)?
    }

    pub async fn publish_offer(
        &self,
        participant: ParticipantId,
        sdp: String,
        screen_mid: Option<String>,
    ) {
        self.send(Command::PublishOffer {
            participant,
            sdp,
            screen_mid,
        })
        .await;
    }

    pub async fn subscribe_answer(&self, participant: ParticipantId, sdp: String) {
        self.send(Command::SubscribeAnswer { participant, sdp })
            .await;
    }

    pub async fn set_video_layer(&self, participant: ParticipantId, layer: VideoLayer) {
        self.send(Command::SetVideoLayer { participant, layer })
            .await;
    }

    pub async fn leave(&self, participant: ParticipantId) {
        self.send(Command::Leave { participant }).await;
    }

    pub async fn moderate(&self, participant: ParticipantId, action: Moderation) {
        self.send(Command::Moderate {
            participant,
            action,
        })
        .await;
    }

    pub fn stats(&self) -> StatsSnapshot {
        let c = &self.counters;
        StatsSnapshot {
            rooms: c.rooms.load(Ordering::Relaxed),
            participants: c.participants.load(Ordering::Relaxed),
            published_tracks: c.published_tracks.load(Ordering::Relaxed),
            media_frames_in: c.media_in.load(Ordering::Relaxed),
            media_frames_out: c.media_out.load(Ordering::Relaxed),
            media_bytes_out: c.bytes_out.load(Ordering::Relaxed),
            udp_send_errors: c.udp_send_errors.load(Ordering::Relaxed),
            relayed_frames_out: c.relayed_out.load(Ordering::Relaxed),
            relayed_frames_in: c.relayed_in.load(Ordering::Relaxed),
            relay_drops: c.relay_drops.load(Ordering::Relaxed),
            selection_drops: c.selection_drops.load(Ordering::Relaxed),
            muted_drops: c.muted_drops.load(Ordering::Relaxed),
            lagging_disconnects: c.lagging_disconnects.load(Ordering::Relaxed),
            loop_iterations: c.loop_iterations.load(Ordering::Relaxed),
            timeout_inputs: c.timeout_inputs.load(Ordering::Relaxed),
            transport_polls: c.transport_polls.load(Ordering::Relaxed),
            input_seconds: seconds(&c.nanos_input),
            timeout_seconds: seconds(&c.nanos_timeouts),
            polling_seconds: seconds(&c.nanos_polling),
            action_seconds: seconds(&c.nanos_actions),
            packets_sent: c.packets_sent.load(Ordering::Relaxed),
            send_syscalls: c.send_syscalls.load(Ordering::Relaxed),
            send_seconds: seconds(&c.nanos_send),
            process_cpu_seconds: process_cpu_seconds(),
            shard_rooms: Vec::new(),
        }
    }

    async fn send(&self, command: Command) {
        // If the engine has stopped there is nothing left to update.
        let _ = self.commands.send(command).await;
    }
}

#[derive(Default)]
struct Counters {
    rooms: AtomicUsize,
    participants: AtomicUsize,
    published_tracks: AtomicUsize,
    media_in: AtomicU64,
    media_out: AtomicU64,
    bytes_out: AtomicU64,
    udp_send_errors: AtomicU64,
    relayed_out: AtomicU64,
    relayed_in: AtomicU64,
    relay_drops: AtomicU64,
    selection_drops: AtomicU64,
    muted_drops: AtomicU64,
    lagging_disconnects: AtomicU64,
    loop_iterations: AtomicU64,
    timeout_inputs: AtomicU64,
    transport_polls: AtomicU64,
    /// Nanoseconds spent in each engine phase.
    nanos_input: AtomicU64,
    nanos_timeouts: AtomicU64,
    nanos_polling: AtomicU64,
    nanos_actions: AtomicU64,
    packets_sent: AtomicU64,
    send_syscalls: AtomicU64,
    nanos_send: AtomicU64,
}

fn add_elapsed(counter: &AtomicU64, started: Instant) {
    let nanos = u64::try_from(started.elapsed().as_nanos()).unwrap_or(u64::MAX);
    counter.fetch_add(nanos, Ordering::Relaxed);
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct StatsSnapshot {
    /// Rooms with at least one member on this shard (a spanning room counts once per shard).
    pub rooms: usize,
    pub participants: usize,
    pub published_tracks: usize,
    pub media_frames_in: u64,
    pub media_frames_out: u64,
    pub media_bytes_out: u64,
    pub udp_send_errors: u64,
    /// Frames relayed to other shards for their members of spanning rooms.
    pub relayed_frames_out: u64,
    /// Frames received from other shards and forwarded to local members.
    pub relayed_frames_in: u64,
    /// Relayed frames dropped because the receiving shard was behind.
    pub relay_drops: u64,
    /// Media not forwarded because the track is outside top-N audio / last-N video.
    pub selection_drops: u64,
    /// Media not forwarded because the host muted the track.
    pub muted_drops: u64,
    /// Participants disconnected because their signalling queue overflowed.
    pub lagging_disconnects: u64,
    /// Engine loop wakeups (commands, datagrams and timers).
    pub loop_iterations: u64,
    /// `Input::Timeout` calls into str0m transports.
    pub timeout_inputs: u64,
    /// Transports drained with `poll_output`.
    pub transport_polls: u64,
    /// Seconds spent feeding datagrams to transports.
    pub input_seconds: f64,
    /// Seconds spent feeding timeouts to transports.
    pub timeout_seconds: f64,
    /// Seconds spent draining transport output (packets, events).
    pub polling_seconds: f64,
    /// Seconds spent applying actions (mainly forwarding media).
    pub action_seconds: f64,
    /// UDP packets handed to the kernel.
    pub packets_sent: u64,
    /// `sendmmsg` calls; `packets_sent / send_syscalls` is the batching factor.
    pub send_syscalls: u64,
    /// Seconds spent in the UDP send syscall (part of `polling_seconds`).
    pub send_seconds: f64,
    /// User + system CPU time of this process (Linux only).
    pub process_cpu_seconds: Option<f64>,
    /// Rooms per engine shard (filled in for node totals).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub shard_rooms: Vec<usize>,
}

fn seconds(counter: &AtomicU64) -> f64 {
    Duration::from_nanos(counter.load(Ordering::Relaxed)).as_secs_f64()
}

impl StatsSnapshot {
    /// Adds another shard's counters; CPU time is process-wide and kept as is.
    pub fn add(&mut self, other: &StatsSnapshot) {
        self.rooms += other.rooms;
        self.participants += other.participants;
        self.published_tracks += other.published_tracks;
        self.media_frames_in += other.media_frames_in;
        self.media_frames_out += other.media_frames_out;
        self.media_bytes_out += other.media_bytes_out;
        self.udp_send_errors += other.udp_send_errors;
        self.relayed_frames_out += other.relayed_frames_out;
        self.relayed_frames_in += other.relayed_frames_in;
        self.relay_drops += other.relay_drops;
        self.selection_drops += other.selection_drops;
        self.muted_drops += other.muted_drops;
        self.lagging_disconnects += other.lagging_disconnects;
        self.loop_iterations += other.loop_iterations;
        self.timeout_inputs += other.timeout_inputs;
        self.transport_polls += other.transport_polls;
        self.input_seconds += other.input_seconds;
        self.timeout_seconds += other.timeout_seconds;
        self.polling_seconds += other.polling_seconds;
        self.action_seconds += other.action_seconds;
        self.packets_sent += other.packets_sent;
        self.send_syscalls += other.send_syscalls;
        self.send_seconds += other.send_seconds;
        self.process_cpu_seconds = other.process_cpu_seconds.or(self.process_cpu_seconds);
    }
}

/// Binds the UDP socket and starts a standalone engine (a single shard) on
/// the current runtime.
pub async fn spawn(config: EngineConfig) -> anyhow::Result<EngineHandle> {
    let links = ShardLinks::cluster(1)
        .pop()
        .context("creating shard links")?;
    let (handle, task) = bind(config, links).await?;
    tokio::spawn(task);
    Ok(handle)
}

/// Binds the UDP socket and returns the engine's handle plus the future that
/// runs it, for callers that choose the runtime (see `shards`).
pub async fn bind(
    config: EngineConfig,
    links: ShardLinks,
) -> anyhow::Result<(EngineHandle, impl Future<Output = ()> + use<>)> {
    install_crypto();
    let socket = crate::net::bind_udp(config.udp_bind, config.udp_buffer_bytes)
        .with_context(|| format!("binding UDP {}", config.udp_bind))?;
    let bound = socket.local_addr().context("reading UDP address")?;
    let local_candidate = SocketAddr::new(config.announce_ip, bound.port());

    let ShardLinks {
        index,
        peers,
        inbox,
        directory,
    } = links;
    let (commands, receiver) = mpsc::channel(COMMAND_BUFFER);
    let counters = Arc::new(Counters::default());
    let outbox = SendBatch::with_capacity(config.send_batch.max(1));
    let next_participant = u64::try_from(index).unwrap_or(0) << SHARD_ID_SHIFT;
    let engine = Engine {
        config,
        shard: index,
        peers,
        directory,
        socket,
        local_candidate,
        counters: counters.clone(),
        next_participant,
        rooms: HashMap::new(),
        participants: HashMap::new(),
        routes: HashMap::new(),
        outbox,
        next_selection: Instant::now(),
    };
    tracing::info!(shard = index, %bound, %local_candidate, "media engine started");

    Ok((
        EngineHandle {
            commands,
            counters,
            local_candidate,
        },
        engine.run(receiver, inbox),
    ))
}

pub(crate) fn install_crypto() {
    static INSTALL: Once = Once::new();
    INSTALL.call_once(|| str0m::crypto::from_feature_flags().install_process_default());
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Side {
    Publisher,
    Subscriber,
}

struct Transport {
    rtc: Rtc,
    /// When str0m next needs `Input::Timeout`.
    deadline: Instant,
    /// Needs `poll_output` after input, writes or SDP changes.
    dirty: bool,
}

impl Transport {
    fn new(local_candidate: SocketAddr, rtp_mode: bool) -> Self {
        let now = Instant::now();
        // ICE-lite: the node has a reachable address, so clients do the checks.
        // Codecs are limited to those whose keyframes the SFU can recognise.
        let mut rtc = Rtc::builder()
            .set_ice_lite(true)
            .set_rtp_mode(rtp_mode)
            .clear_codecs()
            .enable_opus(true)
            .enable_vp8(true)
            .enable_h264(true)
            .build(now);
        match Candidate::host(local_candidate, "udp") {
            Ok(candidate) => {
                rtc.add_local_candidate(candidate);
            }
            Err(err) => tracing::error!(%local_candidate, error = %err, "invalid host candidate"),
        }
        Self {
            rtc,
            deadline: now,
            dirty: true,
        }
    }
}

struct Published {
    track: TrackRecord,
    keyframe_requests: Vec<(Option<Rid>, Instant)>,
    /// Audio tracks: smoothed level from the audio-level extension.
    loudness: Loudness,
    /// Selected by top-N audio / last-N video.
    forwarded: bool,
    /// Muted by the host: never forwarded or considered for selection.
    host_muted: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SubscriptionState {
    ToOpen,
    Negotiating(Mid),
    Open(Mid),
    ToStop(Mid),
    NegotiatingStop(Mid),
}

struct Subscription {
    origin: ParticipantId,
    origin_mid: Mid,
    track_id: String,
    kind: TrackKind,
    state: SubscriptionState,
    /// The publisher left or stopped the track; the m-line is stopped at the next negotiation.
    origin_gone: bool,
    current_rid: Option<Rid>,
    timestamps: TimestampRewriter,
    /// RTP mode: continuous sequence numbers across layer switches.
    sequence: SequenceRewriter,
    /// RTP mode: publisher payload type → this subscriber's payload type.
    payload_type: Option<(Pt, Pt)>,
    /// RTP mode: continuous VP8 PictureID/TL0PICIDX across layer switches.
    vp8: Vp8Rewriter,
}

impl Subscription {
    fn new(track: &TrackRecord) -> Self {
        Self {
            origin: track.origin,
            origin_mid: track.mid,
            track_id: track.track_id.clone(),
            kind: track.kind,
            state: SubscriptionState::ToOpen,
            origin_gone: false,
            current_rid: None,
            timestamps: TimestampRewriter::default(),
            sequence: SequenceRewriter::default(),
            payload_type: None,
            vp8: Vp8Rewriter::default(),
        }
    }
}

struct Participant {
    info: ParticipantInfo,
    room_key: Arc<str>,
    events: mpsc::Sender<ServerMessage>,
    subscriber: Transport,
    publisher: Option<Transport>,
    channel_added: bool,
    pending_offer: Option<SdpPendingOffer>,
    needs_negotiation: bool,
    published: Vec<Published>,
    subscriptions: Vec<Subscription>,
    layer: VideoLayer,
    /// Publisher transport mids the client has flagged as its screen share,
    /// via `publish_offer`'s `screen_mid` — checked when that mid's track
    /// actually starts (`add_track`), so it's tagged `TrackKind::ScreenShare`
    /// instead of `TrackKind::Video`. A mid is never reused for the life of
    /// a transport, so entries are never removed.
    screen_mids: HashSet<Mid>,
    /// Its event queue overflowed; removed at the end of the engine pass.
    lagging: Cell<bool>,
}

impl Participant {
    fn send(&self, message: ServerMessage) {
        match self.events.try_send(message) {
            Ok(()) => {}
            Err(mpsc::error::TrySendError::Full(_)) => self.lagging.set(true),
            // The signalling session is ending; it will send `Leave`.
            Err(mpsc::error::TrySendError::Closed(_)) => {}
        }
    }

    fn send_error(&self, code: ErrorCode, message: impl Into<String>) {
        self.send(ServerMessage::Error {
            code,
            message: message.into(),
        });
    }

    fn transport(&self, side: Side) -> Option<&Transport> {
        match side {
            Side::Subscriber => Some(&self.subscriber),
            Side::Publisher => self.publisher.as_ref(),
        }
    }

    fn transport_mut(&mut self, side: Side) -> Option<&mut Transport> {
        match side {
            Side::Subscriber => Some(&mut self.subscriber),
            Side::Publisher => self.publisher.as_mut(),
        }
    }
}

/// This shard's view of a room.
struct Room {
    /// Members placed on this shard.
    members: Vec<ParticipantId>,
    /// Members on other shards, for relaying local publishers' media.
    remote: HashSet<ParticipantId>,
    remote_per_shard: Vec<u32>,
    /// Active speakers last announced.
    speakers: Vec<ParticipantId>,
}

impl Room {
    fn new(shards: usize) -> Self {
        Self {
            members: Vec::new(),
            remote: HashSet::new(),
            remote_per_shard: vec![0; shards],
            speakers: Vec::new(),
        }
    }

    fn add_remote(&mut self, participant: ParticipantId) {
        if self.remote.insert(participant)
            && let Some(count) = self.remote_per_shard.get_mut(shard_of(participant))
        {
            *count += 1;
        }
    }

    fn remove_remote(&mut self, participant: ParticipantId) {
        if self.remote.remove(&participant)
            && let Some(count) = self.remote_per_shard.get_mut(shard_of(participant))
        {
            *count = count.saturating_sub(1);
        }
    }
}

/// Work produced while polling one transport that affects other participants.
enum Action {
    TrackAdded {
        participant: ParticipantId,
        mid: Mid,
        kind: MediaKind,
        simulcast: bool,
    },
    TrackStopped {
        participant: ParticipantId,
        mid: Mid,
    },
    Media {
        participant: ParticipantId,
        /// Boxed: media is by far the most frequent and largest action.
        data: Box<MediaUnit>,
    },
    KeyframeRequest {
        participant: ParticipantId,
        mid: Mid,
        kind: KeyframeRequestKind,
    },
    Disconnect {
        participant: ParticipantId,
    },
}

struct Engine {
    config: EngineConfig,
    shard: usize,
    peers: Arc<[ShardPeer]>,
    directory: Arc<RoomDirectory>,
    socket: UdpSocket,
    local_candidate: SocketAddr,
    counters: Arc<Counters>,
    next_participant: ParticipantId,
    rooms: HashMap<Arc<str>, Room>,
    participants: HashMap<ParticipantId, Participant>,
    /// Remote address → transport, so most datagrams skip the linear `accepts` scan.
    routes: HashMap<SocketAddr, (ParticipantId, Side)>,
    outbox: SendBatch,
    next_selection: Instant,
}

impl Engine {
    async fn run(mut self, mut commands: mpsc::Receiver<Command>, mut inbox: ShardInbox) {
        let mut buf = vec![0_u8; MAX_DATAGRAM];
        loop {
            self.counters
                .loop_iterations
                .fetch_add(1, Ordering::Relaxed);
            let deadline = self.drive();
            tokio::select! {
                command = commands.recv() => match command {
                    Some(command) => self.handle_command(command),
                    None => break,
                },
                Some(message) = inbox.control.recv() => self.handle_shard_message(message),
                Some(message) = inbox.media.recv() => self.handle_shard_message(message),
                received = self.socket.recv_from(&mut buf) => match received {
                    Ok((len, source)) => {
                        let started = Instant::now();
                        self.handle_datagram(&buf[..len], source);
                        add_elapsed(&self.counters.nanos_input, started);
                    }
                    // e.g. ICMP port unreachable surfacing on some platforms.
                    Err(err) => tracing::debug!(error = %err, "UDP receive failed"),
                },
                () = tokio::time::sleep_until(deadline.into()) => {}
            }
            let started = Instant::now();
            self.handle_timeouts(started);
            add_elapsed(&self.counters.nanos_timeouts, started);
            if started >= self.next_selection {
                self.update_selections(started);
                self.next_selection = started + SELECTION_INTERVAL;
            }
        }
        tracing::info!(shard = self.shard, "media engine stopped");
    }

    /// Negotiates, polls and applies actions until nothing is left to do, then
    /// returns the earliest transport deadline.
    fn drive(&mut self) -> Instant {
        let mut actions = VecDeque::new();
        loop {
            self.negotiate_subscribers();
            let started = Instant::now();
            self.poll_transports(&mut actions);
            add_elapsed(&self.counters.nanos_polling, started);
            if actions.is_empty() {
                break;
            }
            let started = Instant::now();
            while let Some(action) = actions.pop_front() {
                self.apply(action);
            }
            add_elapsed(&self.counters.nanos_actions, started);
        }
        flush_outbox(&mut self.outbox, &self.socket, &self.counters);

        let lagging: Vec<ParticipantId> = self
            .participants
            .iter()
            .filter(|(_, participant)| participant.lagging.get())
            .map(|(id, _)| *id)
            .collect();
        for id in lagging {
            tracing::warn!(
                shard = self.shard,
                participant = id,
                "disconnecting a participant that stopped reading signalling"
            );
            self.counters
                .lagging_disconnects
                .fetch_add(1, Ordering::Relaxed);
            self.remove_participant(id);
        }

        let mut deadline = (Instant::now() + IDLE_WAKE).min(self.next_selection);
        for participant in self.participants.values() {
            deadline = deadline.min(participant.subscriber.deadline);
            if let Some(publisher) = &participant.publisher {
                deadline = deadline.min(publisher.deadline);
            }
        }
        deadline
    }

    fn poll_transports(&mut self, actions: &mut VecDeque<Action>) {
        for (id, participant) in &mut self.participants {
            for side in [Side::Subscriber, Side::Publisher] {
                let Some(transport) = participant.transport_mut(side) else {
                    continue;
                };
                if transport.dirty {
                    transport.dirty = false;
                    self.counters
                        .transport_polls
                        .fetch_add(1, Ordering::Relaxed);
                    poll_transport(
                        *id,
                        side,
                        transport,
                        (&mut self.outbox, &self.socket),
                        &self.counters,
                        actions,
                    );
                }
            }
        }
    }

    fn handle_datagram(&mut self, bytes: &[u8], source: SocketAddr) {
        let Ok(contents) = DatagramRecv::try_from(bytes) else {
            return;
        };
        let input = Input::Receive(
            Instant::now(),
            Receive {
                proto: Protocol::Udp,
                source,
                destination: self.local_candidate,
                contents,
            },
        );

        let cached = self.routes.get(&source).copied().filter(|(id, side)| {
            self.participants
                .get(id)
                .and_then(|participant| participant.transport(*side))
                .is_some_and(|transport| transport.rtc.accepts(&input))
        });
        let route = cached.or_else(|| {
            self.participants.iter().find_map(|(id, participant)| {
                [Side::Subscriber, Side::Publisher]
                    .into_iter()
                    .find(|side| {
                        participant
                            .transport(*side)
                            .is_some_and(|transport| transport.rtc.accepts(&input))
                    })
                    .map(|side| (*id, side))
            })
        });
        let Some((id, side)) = route else {
            tracing::trace!(%source, "no transport accepts datagram");
            return;
        };
        if cached.is_none() {
            self.routes.insert(source, (id, side));
        }

        let Some(transport) = self
            .participants
            .get_mut(&id)
            .and_then(|participant| participant.transport_mut(side))
        else {
            return;
        };
        transport.dirty = true;
        if let Err(err) = transport.rtc.handle_input(input) {
            tracing::debug!(participant = id, ?side, error = %err, "rejecting input");
            transport.rtc.disconnect();
        }
    }

    fn handle_timeouts(&mut self, now: Instant) {
        for participant in self.participants.values_mut() {
            for side in [Side::Subscriber, Side::Publisher] {
                let Some(transport) = participant.transport_mut(side) else {
                    continue;
                };
                if transport.deadline <= now {
                    transport.dirty = true;
                    self.counters.timeout_inputs.fetch_add(1, Ordering::Relaxed);
                    if transport.rtc.handle_input(Input::Timeout(now)).is_err() {
                        transport.rtc.disconnect();
                    }
                }
            }
        }
    }

    fn handle_command(&mut self, command: Command) {
        match command {
            Command::Join {
                request,
                events,
                reply,
            } => {
                let _ = reply.send(self.join(request, events));
            }
            Command::PublishOffer {
                participant,
                sdp,
                screen_mid,
            } => self.publish_offer(participant, &sdp, screen_mid.as_deref()),
            Command::SubscribeAnswer { participant, sdp } => {
                self.subscribe_answer(participant, &sdp);
            }
            Command::SetVideoLayer { participant, layer } => {
                self.set_video_layer(participant, layer);
            }
            Command::Leave { participant } => self.remove_participant(participant),
            Command::Moderate {
                participant,
                action,
            } => self.moderate(participant, action),
        }
    }

    /// Sends a control message to every other shard.
    fn broadcast(&self, message: impl Fn() -> ShardMessage) {
        for (index, peer) in self.peers.iter().enumerate() {
            if index != self.shard {
                // Only fails if that shard has stopped; nothing left to update there.
                let _ = peer.control.send(message());
            }
        }
    }

    fn handle_shard_message(&mut self, message: ShardMessage) {
        match message {
            ShardMessage::ParticipantJoined { room, participant } => {
                let Some(local) = self.rooms.get_mut(&room) else {
                    return;
                };
                local.add_remote(participant.participant_id);
                if !participant.role.is_hidden() {
                    for member in &local.members {
                        if let Some(other) = self.participants.get(member) {
                            other.send(ServerMessage::ParticipantJoined {
                                participant: participant.clone(),
                            });
                        }
                    }
                }
            }
            ShardMessage::ParticipantLeft {
                room,
                participant,
                tracks,
            } => {
                if let Some(local) = self.rooms.get_mut(&room) {
                    local.remove_remote(participant);
                }
                self.notify_departure(&room, participant, &tracks);
            }
            ShardMessage::TrackAdded { room, track } => self.subscribe_local_members(&room, &track),
            ShardMessage::TrackRemoved { room, track } => {
                self.unsubscribe_local_members(&room, &track);
            }
            ShardMessage::Media { room, origin, data } => {
                self.counters.relayed_in.fetch_add(1, Ordering::Relaxed);
                self.forward_local(&room, origin, &data);
            }
            ShardMessage::Announce { room, message } => self.announce_local(&room, &message),
            ShardMessage::Moderate {
                room,
                target,
                action,
            } => self.apply_moderation(&room, target, action),
            ShardMessage::Forwarding {
                room,
                speakers,
                paused,
                resumed,
            } => self.announce_forwarding(&room, speakers.as_deref(), &paused, &resumed),
            ShardMessage::KeyframeRequest {
                origin,
                mid,
                rid,
                kind,
            } => self.request_keyframe(origin, mid, rid, kind),
        }
    }

    fn join(
        &mut self,
        request: JoinRequest,
        events: mpsc::Sender<ServerMessage>,
    ) -> Result<Joined, JoinError> {
        let room_key: Arc<str> = request.room_key.as_str().into();
        let id = self.next_participant + 1;
        let info = ParticipantInfo {
            participant_id: id,
            user_id: request.user_id,
            display_name: request.display_name,
            role: request.role,
        };
        let Some(existing) = self.directory.join(
            &room_key,
            info.clone(),
            self.config.max_participants_per_room,
        ) else {
            return Err(JoinError::RoomFull);
        };
        self.next_participant = id;

        {
            let shards = self.peers.len();
            let room = self
                .rooms
                .entry(room_key.clone())
                .or_insert_with(|| Room::new(shards));
            for other in &existing.participants {
                if shard_of(other.participant_id) != self.shard {
                    room.add_remote(other.participant_id);
                }
            }
            if !info.role.is_hidden() {
                for member in &room.members {
                    if let Some(other) = self.participants.get(member) {
                        other.send(ServerMessage::ParticipantJoined {
                            participant: info.clone(),
                        });
                    }
                }
            }
            room.members.push(id);
        }
        if !info.role.is_hidden() {
            self.broadcast(|| ShardMessage::ParticipantJoined {
                room: room_key.clone(),
                participant: info.clone(),
            });
        }

        tracing::info!(shard = self.shard, participant = id, room = %room_key, role = ?info.role, "participant joined");
        let tracks = existing.tracks.iter().map(TrackRecord::info).collect();
        let subscriptions = existing.tracks.iter().map(Subscription::new).collect();
        self.participants.insert(
            id,
            Participant {
                info,
                room_key,
                events,
                subscriber: Transport::new(self.local_candidate, self.config.rtp_forwarding),
                publisher: None,
                channel_added: false,
                pending_offer: None,
                needs_negotiation: true,
                published: Vec::new(),
                subscriptions,
                layer: VideoLayer::default(),
                screen_mids: HashSet::new(),
                lagging: Cell::new(false),
            },
        );
        // Late joiners learn the room's current forwarding state.
        if let Some(joined) = self.participants.get(&id) {
            if !existing.speakers.is_empty() {
                joined.send(ServerMessage::ActiveSpeakers {
                    participant_ids: existing.speakers.clone(),
                });
            }
            for track_id in &existing.paused_tracks {
                joined.send(ServerMessage::VideoPaused {
                    track_id: track_id.clone(),
                });
            }
            for participant_id in &existing.raised_hands {
                joined.send(ServerMessage::HandRaised {
                    participant_id: *participant_id,
                    raised: true,
                });
            }
            for (participant_id, kind) in &existing.muted {
                joined.send(ServerMessage::MutedByHost {
                    participant_id: *participant_id,
                    kind: *kind,
                    muted: true,
                });
            }
        }
        self.update_membership_counters();

        let visible_participants = existing
            .participants
            .into_iter()
            .filter(|p| !p.role.is_hidden())
            .collect();

        Ok(Joined {
            participant_id: id,
            participants: visible_participants,
            tracks,
        })
    }

    fn moderate(&mut self, actor: ParticipantId, action: Moderation) {
        let Some(participant) = self.participants.get(&actor) else {
            return;
        };
        let room_key = participant.room_key.clone();
        let is_host = participant.info.role == LiveRole::Host;
        let (target, action) = match action {
            Moderation::RaiseHand(raised) => {
                self.directory.set_hand(&room_key, actor, raised);
                self.announce_room(
                    &room_key,
                    ServerMessage::HandRaised {
                        participant_id: actor,
                        raised,
                    },
                );
                return;
            }
            _ if !is_host => {
                participant.send_error(ErrorCode::Forbidden, "Only the host can moderate");
                return;
            }
            Moderation::SetRole {
                role: LiveRole::Host,
                ..
            } => {
                participant.send_error(ErrorCode::BadRequest, "The host role cannot be granted");
                return;
            }
            Moderation::SetRole { target, role } => (target, TargetAction::SetRole(role)),
            Moderation::Mute {
                target,
                kind,
                muted,
            } => (target, TargetAction::Mute { kind, muted }),
            Moderation::Remove { target } => (target, TargetAction::Remove),
        };
        if target == actor || !self.directory.is_member(&room_key, target) {
            participant.send_error(ErrorCode::BadRequest, "No such participant in this room");
            return;
        }

        tracing::info!(shard = self.shard, room = %room_key, host = actor, target, ?action, "moderation");
        let target_shard = shard_of(target);
        if target_shard == self.shard {
            self.apply_moderation(&room_key, target, action);
        } else if let Some(peer) = self.peers.get(target_shard) {
            let _ = peer.control.send(ShardMessage::Moderate {
                room: room_key,
                target,
                action,
            });
        }
    }

    /// Applies moderation to a participant on this shard and announces it.
    fn apply_moderation(
        &mut self,
        room_key: &Arc<str>,
        target: ParticipantId,
        action: TargetAction,
    ) {
        let Some(participant) = self.participants.get_mut(&target) else {
            return;
        };
        match action {
            TargetAction::SetRole(role) => {
                participant.info.role = role;
                let unpublish: Vec<Mid> = if role.can_publish() {
                    Vec::new()
                } else {
                    // Demoted: close the publisher transport; the client publishes
                    // again only after another promotion.
                    participant.publisher = None;
                    participant
                        .published
                        .iter()
                        .map(|published| published.track.mid)
                        .collect()
                };
                self.directory.set_role(room_key, target, role);
                for mid in unpublish {
                    self.remove_track(target, mid);
                }
                self.routes
                    .retain(|_, (owner, side)| !(*owner == target && *side == Side::Publisher));
                self.announce_room(
                    room_key,
                    ServerMessage::RoleChanged {
                        participant_id: target,
                        role,
                    },
                );
            }
            TargetAction::Mute { kind, muted } => {
                for published in participant
                    .published
                    .iter_mut()
                    .filter(|published| published.track.kind == kind)
                {
                    published.host_muted = muted;
                }
                self.directory.set_muted(room_key, target, kind, muted);
                self.announce_room(
                    room_key,
                    ServerMessage::MutedByHost {
                        participant_id: target,
                        kind,
                        muted,
                    },
                );
            }
            TargetAction::Remove => {
                participant.send(ServerMessage::RemovedByHost);
                self.remove_participant(target);
            }
        }
    }

    /// Sends a message to every member of a room, on all shards.
    fn announce_room(&self, room_key: &Arc<str>, message: ServerMessage) {
        self.announce_local(room_key, &message);
        self.broadcast(|| ShardMessage::Announce {
            room: room_key.clone(),
            message: message.clone(),
        });
    }

    fn announce_local(&self, room_key: &str, message: &ServerMessage) {
        let Some(room) = self.rooms.get(room_key) else {
            return;
        };
        for member in &room.members {
            if let Some(participant) = self.participants.get(member) {
                participant.send(message.clone());
            }
        }
    }

    fn update_selections(&mut self, now: Instant) {
        let rooms: Vec<Arc<str>> = self.rooms.keys().cloned().collect();
        for room_key in rooms {
            self.update_selection(&room_key, now);
        }
    }

    /// Re-evaluates top-N audio and last-N video for this shard's publishers in
    /// a room and announces what changed.
    fn update_selection(&mut self, room_key: &Arc<str>, now: Instant) {
        let Some(room) = self.rooms.get(room_key) else {
            return;
        };
        let mut slots = Vec::new();
        let mut candidates = Vec::new();
        for member in &room.members {
            let Some(participant) = self.participants.get(member) else {
                continue;
            };
            // Video ranks by its publisher's voice.
            let voice = participant
                .published
                .iter()
                .find(|published| published.track.kind == TrackKind::Audio)
                .map(|published| published.loudness)
                .unwrap_or_default();
            for (index, published) in participant.published.iter().enumerate() {
                if published.host_muted {
                    continue;
                }
                slots.push((*member, index));
                candidates.push(TrackCandidate {
                    participant: *member,
                    host: participant.info.role == LiveRole::Host,
                    kind: published.track.kind,
                    loudness: match published.track.kind {
                        TrackKind::Audio => published.loudness,
                        TrackKind::Video | TrackKind::ScreenShare => voice,
                    },
                });
            }
        }
        if candidates.is_empty() {
            return;
        }
        let forwarded = select(
            &candidates,
            self.config.top_n_audio,
            self.config.last_n_video,
        );
        let speakers = active_speakers(&candidates, &forwarded, now);

        let mut paused = Vec::new();
        let mut resumed = Vec::new();
        for ((member, index), forward) in slots.iter().zip(&forwarded) {
            let Some(published) = self
                .participants
                .get_mut(member)
                .and_then(|participant| participant.published.get_mut(*index))
            else {
                continue;
            };
            if published.forwarded == *forward {
                continue;
            }
            published.forwarded = *forward;
            if matches!(
                published.track.kind,
                TrackKind::Video | TrackKind::ScreenShare
            ) {
                if *forward {
                    resumed.push(published.track.clone());
                } else {
                    paused.push(published.track.clone());
                }
            }
        }

        let speakers_changed = self
            .rooms
            .get(room_key)
            .is_some_and(|room| room.speakers != speakers);
        if !speakers_changed && paused.is_empty() && resumed.is_empty() {
            return;
        }
        if let Some(room) = self.rooms.get_mut(room_key) {
            room.speakers.clone_from(&speakers);
        }
        // Resumed video needs a keyframe before subscribers can decode it.
        for track in &resumed {
            let rids: Vec<Option<&str>> = if track.simulcast {
                SIMULCAST_RIDS.into_iter().map(Some).collect()
            } else {
                vec![None]
            };
            for rid in rids {
                self.request_keyframe(
                    track.origin,
                    track.mid,
                    rid.map(Rid::from),
                    KeyframeRequestKind::Pli,
                );
            }
        }

        let paused: Vec<String> = paused.into_iter().map(|track| track.track_id).collect();
        let resumed: Vec<String> = resumed.into_iter().map(|track| track.track_id).collect();
        tracing::debug!(room = %room_key, ?speakers, ?paused, ?resumed, "forwarding changed");
        self.directory
            .update_forwarding(room_key, &speakers, &paused, &resumed);
        let announced = speakers_changed.then_some(speakers);
        self.announce_forwarding(room_key, announced.as_deref(), &paused, &resumed);
        self.broadcast(|| ShardMessage::Forwarding {
            room: room_key.clone(),
            speakers: announced.clone(),
            paused: paused.clone(),
            resumed: resumed.clone(),
        });
    }

    /// Tells this shard's members of `room_key` about forwarding changes.
    fn announce_forwarding(
        &self,
        room_key: &str,
        speakers: Option<&[ParticipantId]>,
        paused: &[String],
        resumed: &[String],
    ) {
        let Some(room) = self.rooms.get(room_key) else {
            return;
        };
        for member in &room.members {
            let Some(participant) = self.participants.get(member) else {
                continue;
            };
            if let Some(speakers) = speakers {
                participant.send(ServerMessage::ActiveSpeakers {
                    participant_ids: speakers.to_vec(),
                });
            }
            for track_id in paused {
                participant.send(ServerMessage::VideoPaused {
                    track_id: track_id.clone(),
                });
            }
            for track_id in resumed {
                participant.send(ServerMessage::VideoResumed {
                    track_id: track_id.clone(),
                });
            }
        }
    }

    fn publish_offer(&mut self, id: ParticipantId, sdp: &str, screen_mid: Option<&str>) {
        let local_candidate = self.local_candidate;
        let rtp_mode = self.config.rtp_forwarding;
        let Some(participant) = self.participants.get_mut(&id) else {
            return;
        };
        if !participant.info.role.can_publish() {
            participant.send_error(ErrorCode::Forbidden, "This role cannot publish media");
            return;
        }
        if let Some(screen_mid) = screen_mid {
            participant.screen_mids.insert(Mid::from(screen_mid));
        }
        let offer = match SdpOffer::from_sdp_string(sdp) {
            Ok(offer) => offer,
            Err(err) => {
                participant.send_error(ErrorCode::BadRequest, format!("Invalid offer: {err}"));
                return;
            }
        };

        let transport = participant
            .publisher
            .get_or_insert_with(|| Transport::new(local_candidate, rtp_mode));
        transport.dirty = true;
        match transport.rtc.sdp_api().accept_offer(offer) {
            Ok(answer) => participant.send(ServerMessage::PublishAnswer {
                sdp: answer.to_sdp_string(),
            }),
            Err(err) => {
                participant.send_error(ErrorCode::BadRequest, format!("Offer rejected: {err}"));
            }
        }
    }

    fn subscribe_answer(&mut self, id: ParticipantId, sdp: &str) {
        let Some(participant) = self.participants.get_mut(&id) else {
            return;
        };
        let Some(pending) = participant.pending_offer.take() else {
            participant.send_error(ErrorCode::BadRequest, "No subscribe offer is pending");
            return;
        };
        let answer = match SdpAnswer::from_sdp_string(sdp) {
            Ok(answer) => answer,
            Err(err) => {
                participant.pending_offer = Some(pending);
                participant.send_error(ErrorCode::BadRequest, format!("Invalid answer: {err}"));
                return;
            }
        };
        participant.subscriber.dirty = true;
        if let Err(err) = participant
            .subscriber
            .rtc
            .sdp_api()
            .accept_answer(pending, answer)
        {
            // The transport's negotiation state is now unknown; start over by rejoining.
            participant.send_error(ErrorCode::BadRequest, format!("Answer rejected: {err}"));
            self.remove_participant(id);
            return;
        }

        let mut opened = Vec::new();
        for subscription in &mut participant.subscriptions {
            if let SubscriptionState::Negotiating(mid) = subscription.state {
                subscription.state = SubscriptionState::Open(mid);
                if matches!(subscription.kind, TrackKind::Video | TrackKind::ScreenShare) {
                    opened.push((
                        subscription.origin,
                        subscription.origin_mid,
                        subscription.kind,
                    ));
                }
            }
        }
        participant
            .subscriptions
            .retain(|s| !matches!(s.state, SubscriptionState::NegotiatingStop(_)));
        participant.needs_negotiation = participant
            .subscriptions
            .iter()
            .any(|s| s.origin_gone || s.state == SubscriptionState::ToOpen);

        // New viewers need a keyframe to start decoding. No layer is chosen
        // yet, so ask every one (see `keyframe_layers`). Screen share has no
        // simulcast layers to request one of.
        for (origin, mid, kind) in opened {
            if kind == TrackKind::Video {
                for rid in keyframe_layers(None, &SIMULCAST_RIDS) {
                    self.request_keyframe(
                        origin,
                        mid,
                        Some(Rid::from(rid)),
                        KeyframeRequestKind::Fir,
                    );
                }
            } else {
                self.request_keyframe(origin, mid, None, KeyframeRequestKind::Fir);
            }
        }
    }

    fn set_video_layer(&mut self, id: ParticipantId, layer: VideoLayer) {
        let Some(participant) = self.participants.get_mut(&id) else {
            return;
        };
        participant.layer = layer;
        let targets: Vec<_> = participant
            .subscriptions
            .iter()
            .filter(|s| s.kind == TrackKind::Video && matches!(s.state, SubscriptionState::Open(_)))
            .map(|s| (s.origin, s.origin_mid))
            .collect();
        let rid = Rid::from(layer.rid());
        for (origin, mid) in targets {
            self.request_keyframe(origin, mid, Some(rid), KeyframeRequestKind::Fir);
        }
    }

    fn negotiate_subscribers(&mut self) {
        for participant in self.participants.values_mut() {
            if participant.needs_negotiation && participant.pending_offer.is_none() {
                participant.needs_negotiation = false;
                negotiate(participant);
            }
        }
    }

    fn apply(&mut self, action: Action) {
        match action {
            Action::TrackAdded {
                participant,
                mid,
                kind,
                simulcast,
            } => self.add_track(participant, mid, kind, simulcast),
            Action::TrackStopped { participant, mid } => self.remove_track(participant, mid),
            Action::Media { participant, data } => self.forward(participant, data),
            Action::KeyframeRequest {
                participant,
                mid,
                kind,
            } => {
                let all: Vec<Rid> = SIMULCAST_RIDS.into_iter().map(Rid::from).collect();
                let target = self.participants.get(&participant).and_then(|p| {
                    p.subscriptions
                        .iter()
                        .find(|s| s.state == SubscriptionState::Open(mid))
                        .map(|s| {
                            let rids = keyframe_layers(s.current_rid.as_ref(), &all);
                            (s.origin, s.origin_mid, rids)
                        })
                });
                if let Some((origin, origin_mid, rids)) = target {
                    for rid in rids {
                        self.request_keyframe(origin, origin_mid, Some(rid), kind);
                    }
                }
            }
            Action::Disconnect { participant } => self.remove_participant(participant),
        }
    }

    fn add_track(&mut self, id: ParticipantId, mid: Mid, kind: MediaKind, simulcast: bool) {
        let Some(participant) = self.participants.get_mut(&id) else {
            return;
        };
        let kind = match kind {
            MediaKind::Audio => TrackKind::Audio,
            MediaKind::Video if participant.screen_mids.contains(&mid) => TrackKind::ScreenShare,
            MediaKind::Video => TrackKind::Video,
        };
        let track = TrackRecord {
            origin: id,
            mid,
            kind,
            track_id: format!("{id}-{mid}"),
            simulcast,
        };
        let host_muted = self.directory.is_muted(&participant.room_key, id, kind);
        participant.published.push(Published {
            track: track.clone(),
            keyframe_requests: Vec::new(),
            loudness: Loudness::default(),
            forwarded: true,
            host_muted,
        });
        let room_key = participant.room_key.clone();
        tracing::info!(participant = id, track = %track.track_id, ?kind, simulcast, "track published");
        self.counters
            .published_tracks
            .fetch_add(1, Ordering::Relaxed);

        self.directory.add_track(&room_key, track.clone());
        self.subscribe_local_members(&room_key, &track);
        self.broadcast(|| ShardMessage::TrackAdded {
            room: room_key.clone(),
            track: track.clone(),
        });
    }

    fn remove_track(&mut self, id: ParticipantId, mid: Mid) {
        let Some(participant) = self.participants.get_mut(&id) else {
            return;
        };
        let Some(index) = participant
            .published
            .iter()
            .position(|published| published.track.mid == mid)
        else {
            return;
        };
        let track = participant.published.remove(index).track;
        let room_key = participant.room_key.clone();
        self.counters
            .published_tracks
            .fetch_sub(1, Ordering::Relaxed);

        self.directory.remove_track(&room_key, id, mid);
        self.unsubscribe_local_members(&room_key, &track);
        self.broadcast(|| ShardMessage::TrackRemoved {
            room: room_key.clone(),
            track: track.clone(),
        });
    }

    /// Subscribes this shard's members of `room_key` to `track` (idempotent).
    fn subscribe_local_members(&mut self, room_key: &str, track: &TrackRecord) {
        let Some(room) = self.rooms.get(room_key) else {
            return;
        };
        for member in room
            .members
            .iter()
            .filter(|member| **member != track.origin)
        {
            let Some(other) = self.participants.get_mut(member) else {
                continue;
            };
            let subscribed = other
                .subscriptions
                .iter()
                .any(|s| s.origin == track.origin && s.origin_mid == track.mid && !s.origin_gone);
            if subscribed {
                continue;
            }
            other.subscriptions.push(Subscription::new(track));
            other.needs_negotiation = true;
            other.send(ServerMessage::TrackPublished {
                track: track.info(),
            });
        }
    }

    fn unsubscribe_local_members(&mut self, room_key: &str, track: &TrackRecord) {
        let Some(room) = self.rooms.get(room_key) else {
            return;
        };
        for member in room
            .members
            .iter()
            .filter(|member| **member != track.origin)
        {
            let Some(other) = self.participants.get_mut(member) else {
                continue;
            };
            for subscription in &mut other.subscriptions {
                if subscription.origin == track.origin && subscription.origin_mid == track.mid {
                    subscription.origin_gone = true;
                    other.needs_negotiation = true;
                }
            }
            other.send(ServerMessage::TrackUnpublished {
                track_id: track.track_id.clone(),
            });
        }
    }

    /// Tells this shard's members of `room_key` that `departed` left.
    fn notify_departure(
        &mut self,
        room_key: &str,
        departed: ParticipantId,
        tracks: &[TrackRecord],
    ) {
        let Some(room) = self.rooms.get(room_key) else {
            return;
        };
        for member in &room.members {
            let Some(other) = self.participants.get_mut(member) else {
                continue;
            };
            for subscription in &mut other.subscriptions {
                if subscription.origin == departed {
                    subscription.origin_gone = true;
                    other.needs_negotiation = true;
                }
            }
            for track in tracks {
                other.send(ServerMessage::TrackUnpublished {
                    track_id: track.track_id.clone(),
                });
            }
            other.send(ServerMessage::ParticipantLeft {
                participant_id: departed,
            });
        }
    }

    /// Media from a publisher on this shard: forward locally, relay to shards
    /// hosting other members of the room.
    fn forward(&mut self, origin: ParticipantId, data: Box<MediaUnit>) {
        self.counters.media_in.fetch_add(1, Ordering::Relaxed);
        if !data.is_contiguous() {
            self.request_keyframe(origin, data.mid(), data.rid(), KeyframeRequestKind::Fir);
        }
        let Some(participant) = self.participants.get_mut(&origin) else {
            return;
        };
        let room_key = participant.room_key.clone();
        let mid = data.mid();
        let Some(published) = participant
            .published
            .iter_mut()
            .find(|published| published.track.mid == mid)
        else {
            return;
        };
        if let Some(dbov) = data.audio_level() {
            published
                .loudness
                .observe(dbov, data.voice_activity(), Instant::now());
        }
        if published.host_muted {
            self.counters.muted_drops.fetch_add(1, Ordering::Relaxed);
            return;
        }
        if !published.forwarded {
            self.counters
                .selection_drops
                .fetch_add(1, Ordering::Relaxed);
            return;
        }
        self.forward_local(&room_key, origin, &data);

        let Some(room) = self.rooms.get(&room_key) else {
            return;
        };
        if room.remote_per_shard.iter().all(|count| *count == 0) {
            return;
        }
        let shared = Arc::new(*data);
        for (index, count) in room.remote_per_shard.iter().enumerate() {
            if *count == 0 || index == self.shard {
                continue;
            }
            let Some(peer) = self.peers.get(index) else {
                continue;
            };
            let message = ShardMessage::Media {
                room: room_key.clone(),
                origin,
                data: shared.clone(),
            };
            let counter = match peer.media.try_send(message) {
                Ok(()) => &self.counters.relayed_out,
                Err(_) => &self.counters.relay_drops,
            };
            counter.fetch_add(1, Ordering::Relaxed);
        }
    }

    /// Writes a frame to this shard's members of `room_key`.
    fn forward_local(&mut self, room_key: &str, origin: ParticipantId, data: &MediaUnit) {
        let Some(room) = self.rooms.get(room_key) else {
            return;
        };
        let keyframe = data.is_keyframe_start();
        for member in room.members.iter().filter(|member| **member != origin) {
            if let Some(subscriber) = self.participants.get_mut(member) {
                forward_to(subscriber, origin, data, keyframe, &self.counters);
            }
        }
    }

    fn request_keyframe(
        &mut self,
        origin: ParticipantId,
        mid: Mid,
        rid: Option<Rid>,
        kind: KeyframeRequestKind,
    ) {
        let origin_shard = shard_of(origin);
        if origin_shard != self.shard {
            if let Some(peer) = self.peers.get(origin_shard) {
                let _ = peer.control.send(ShardMessage::KeyframeRequest {
                    origin,
                    mid,
                    rid,
                    kind,
                });
            }
            return;
        }

        let Some(participant) = self.participants.get_mut(&origin) else {
            return;
        };
        let Some(published) = participant
            .published
            .iter_mut()
            .find(|published| published.track.mid == mid)
        else {
            return;
        };
        let rid = if published.track.simulcast { rid } else { None };
        let now = Instant::now();
        published
            .keyframe_requests
            .retain(|(_, at)| now.duration_since(*at) < KEYFRAME_REQUEST_INTERVAL);
        if published.keyframe_requests.iter().any(|(r, _)| *r == rid) {
            return;
        }
        let Some(transport) = participant.publisher.as_mut() else {
            return;
        };
        let mut direct = transport.rtc.direct_api();
        let Some(stream) = direct.stream_rx_by_mid(mid, rid) else {
            tracing::debug!(participant = origin, %mid, ?rid, "no receive stream for keyframe request");
            return;
        };
        stream.request_keyframe(kind);
        published.keyframe_requests.push((rid, now));
        transport.dirty = true;
    }

    fn remove_participant(&mut self, id: ParticipantId) {
        let Some(participant) = self.participants.remove(&id) else {
            return;
        };
        self.routes.retain(|_, (owner, _)| *owner != id);
        self.counters
            .published_tracks
            .fetch_sub(participant.published.len(), Ordering::Relaxed);
        let tracks: Vec<TrackRecord> = participant
            .published
            .iter()
            .map(|published| published.track.clone())
            .collect();
        let room_key = participant.room_key;

        self.directory.leave(&room_key, id);
        if let Some(room) = self.rooms.get_mut(&room_key) {
            room.members.retain(|member| *member != id);
            if room.members.is_empty() {
                self.rooms.remove(&room_key);
            }
        }
        if !participant.info.role.is_hidden() {
            self.notify_departure(&room_key, id, &tracks);
            self.broadcast(|| ShardMessage::ParticipantLeft {
                room: room_key.clone(),
                participant: id,
                tracks: tracks.clone(),
            });
        }

        tracing::info!(shard = self.shard, participant = id, room = %room_key, "participant left");
        self.update_membership_counters();
    }

    fn update_membership_counters(&self) {
        self.counters
            .participants
            .store(self.participants.len(), Ordering::Relaxed);
        self.counters
            .rooms
            .store(self.rooms.len(), Ordering::Relaxed);
    }
}

fn poll_transport(
    participant: ParticipantId,
    side: Side,
    transport: &mut Transport,
    (outbox, socket): (&mut SendBatch, &UdpSocket),
    counters: &Counters,
    actions: &mut VecDeque<Action>,
) {
    loop {
        if !transport.rtc.is_alive() {
            actions.push_back(Action::Disconnect { participant });
            return;
        }
        match transport.rtc.poll_output() {
            Ok(Output::Timeout(at)) => {
                transport.deadline = at;
                return;
            }
            Ok(Output::Transmit(transmit)) => {
                outbox.push(transmit.destination, transmit.contents);
                if outbox.is_full() {
                    flush_outbox(outbox, socket, counters);
                }
            }
            Ok(Output::Event(Event::RtpPacket(packet))) => {
                if side == Side::Publisher
                    && let Some(unit) = packet_unit(&mut transport.rtc, packet)
                {
                    actions.push_back(Action::Media {
                        participant,
                        data: Box::new(MediaUnit::Packet(unit)),
                    });
                }
            }
            Ok(Output::Event(event)) => {
                if let Some(action) = map_event(participant, side, event) {
                    actions.push_back(action);
                }
            }
            Err(err) => {
                tracing::debug!(participant, ?side, error = %err, "transport failed");
                transport.rtc.disconnect();
                actions.push_back(Action::Disconnect { participant });
                return;
            }
        }
    }
}

fn flush_outbox(outbox: &mut SendBatch, socket: &UdpSocket, counters: &Counters) {
    let started = Instant::now();
    let flushed = outbox.flush(socket);
    if flushed.syscalls == 0 {
        return;
    }
    add_elapsed(&counters.nanos_send, started);
    counters
        .packets_sent
        .fetch_add(flushed.sent as u64, Ordering::Relaxed);
    counters
        .send_syscalls
        .fetch_add(flushed.syscalls as u64, Ordering::Relaxed);
    counters
        .udp_send_errors
        .fetch_add(flushed.dropped as u64, Ordering::Relaxed);
}

fn map_event(participant: ParticipantId, side: Side, event: Event) -> Option<Action> {
    match (side, event) {
        (_, Event::IceConnectionStateChange(IceConnectionState::Disconnected)) => {
            Some(Action::Disconnect { participant })
        }
        (Side::Publisher, Event::MediaAdded(added)) if receives(added.direction) => {
            Some(Action::TrackAdded {
                participant,
                mid: added.mid,
                kind: added.kind,
                simulcast: added.simulcast.is_some(),
            })
        }
        (Side::Publisher, Event::MediaChanged(changed)) if !receives(changed.direction) => {
            Some(Action::TrackStopped {
                participant,
                mid: changed.mid,
            })
        }
        (Side::Publisher, Event::MediaData(data)) => Some(Action::Media {
            participant,
            data: Box::new(MediaUnit::Frame(data)),
        }),
        (Side::Subscriber, Event::KeyframeRequest(request)) => Some(Action::KeyframeRequest {
            participant,
            mid: request.mid,
            kind: request.kind,
        }),
        _ => None,
    }
}

/// Looks up the stream and codec of a publisher's RTP packet.
fn packet_unit(rtc: &mut Rtc, packet: RtpPacket) -> Option<PacketUnit> {
    let (mid, rid) = {
        let mut direct = rtc.direct_api();
        let stream = direct.stream_rx(&packet.header.ssrc)?;
        (stream.mid(), stream.rid())
    };
    let params = *rtc
        .codec_config()
        .find(|params| params.pt() == packet.header.payload_type)?;
    let starts_keyframe = starts_keyframe(params.spec().codec, &packet.payload);
    Some(PacketUnit {
        mid,
        rid,
        params,
        packet,
        starts_keyframe,
    })
}

/// Direction as seen by the SFU: a client's `sendonly` is our `recvonly`.
fn receives(direction: Direction) -> bool {
    matches!(direction, Direction::RecvOnly | Direction::SendRecv)
}

/// Builds and sends a subscriber offer for queued track changes.
fn negotiate(participant: &mut Participant) {
    for subscription in &mut participant.subscriptions {
        if subscription.origin_gone
            && let SubscriptionState::Open(mid) = subscription.state
        {
            subscription.state = SubscriptionState::ToStop(mid);
        }
    }
    participant
        .subscriptions
        .retain(|s| !(s.origin_gone && s.state == SubscriptionState::ToOpen));

    let mut change = participant.subscriber.rtc.sdp_api();
    if !participant.channel_added {
        change.add_channel(SUBSCRIBER_CHANNEL.to_owned());
    }
    for subscription in &mut participant.subscriptions {
        match subscription.state {
            SubscriptionState::ToOpen => {
                let kind = match subscription.kind {
                    TrackKind::Audio => MediaKind::Audio,
                    TrackKind::Video | TrackKind::ScreenShare => MediaKind::Video,
                };
                // A screen share gets its own MSID stream id: str0m browsers
                // group a participant's audio + camera into one MediaStream
                // by stream id, and a screen track sharing that id would
                // just get merged into the camera's stream client-side
                // rather than arriving as a separately renderable track.
                let stream_id = match subscription.kind {
                    TrackKind::ScreenShare => format!("{}-screen", subscription.origin),
                    TrackKind::Audio | TrackKind::Video => subscription.origin.to_string(),
                };
                let mid = change.add_media(
                    kind,
                    Direction::SendOnly,
                    Some(stream_id),
                    Some(subscription.track_id.clone()),
                    None,
                );
                subscription.state = SubscriptionState::Negotiating(mid);
            }
            SubscriptionState::ToStop(mid) => {
                change.stop_media(mid);
                subscription.state = SubscriptionState::NegotiatingStop(mid);
            }
            _ => {}
        }
    }
    let Some((offer, pending)) = change.apply() else {
        return;
    };

    participant.channel_added = true;
    participant.pending_offer = Some(pending);
    participant.subscriber.dirty = true;
    let mids = participant
        .subscriptions
        .iter()
        .filter_map(|s| match s.state {
            SubscriptionState::Negotiating(mid) | SubscriptionState::Open(mid) => {
                Some(MidMapping {
                    mid: mid.to_string(),
                    track_id: s.track_id.clone(),
                })
            }
            _ => None,
        })
        .collect();
    participant.send(ServerMessage::SubscribeOffer {
        sdp: offer.to_sdp_string(),
        mids,
    });
}

fn forward_to(
    subscriber: &mut Participant,
    origin: ParticipantId,
    data: &MediaUnit,
    keyframe: bool,
    counters: &Counters,
) {
    let desired = Rid::from(subscriber.layer.rid());
    let origin_mid = data.mid();
    let Some(subscription) = subscriber
        .subscriptions
        .iter_mut()
        .find(|s| s.origin == origin && s.origin_mid == origin_mid)
    else {
        return;
    };
    let SubscriptionState::Open(mid) = subscription.state else {
        return;
    };

    let switched = match data.rid() {
        None => false,
        Some(rid) => {
            match choose_layer(subscription.current_rid.as_ref(), &desired, &rid, keyframe) {
                LayerDecision::Drop => return,
                LayerDecision::Forward => false,
                LayerDecision::Switch => {
                    subscription.current_rid = Some(rid);
                    true
                }
            }
        }
    };

    let rtc = &mut subscriber.subscriber.rtc;
    match data {
        MediaUnit::Frame(frame) => {
            let Some(writer) = rtc.writer(mid) else {
                return;
            };
            let Some(pt) = writer.match_params(frame.params) else {
                return;
            };
            let time = subscription
                .timestamps
                .rewrite(frame.time, frame.network_time, switched);
            if let Err(err) = writer.write(pt, frame.network_time, time, frame.data.clone()) {
                tracing::debug!(participant = subscriber.info.participant_id, error = %err, "write failed");
                return;
            }
        }
        MediaUnit::Packet(unit) => {
            let from = unit.params.pt();
            let pt = match subscription.payload_type {
                Some((mapped_from, to)) if mapped_from == from => to,
                _ => {
                    let Some(to) = rtc.codec_config().match_params(unit.params).map(|p| p.pt())
                    else {
                        return;
                    };
                    subscription.payload_type = Some((from, to));
                    to
                }
            };
            let packet = &unit.packet;
            let seq_no = subscription.sequence.rewrite(packet.seq_no, switched);
            let time = subscription
                .timestamps
                .rewrite(packet.time, packet.timestamp, switched);
            // RTP carries the low 32 bits of the extended media time.
            let rtp_time = u32::try_from(time.numer() % (1 << 32)).unwrap_or(0);
            let ext_vals = ExtensionValues {
                audio_level: packet.header.ext_vals.audio_level,
                voice_activity: packet.header.ext_vals.voice_activity,
                ..Default::default()
            };
            let vp8 = (unit.params.spec().codec == Codec::Vp8)
                .then(|| subscription.vp8.rewrite(&packet.payload, switched))
                .flatten();
            let mut direct = rtc.direct_api();
            let Some(stream) = direct.stream_tx_by_mid(mid, None) else {
                return;
            };
            let mut write = RtpWrite::new(
                pt,
                seq_no,
                rtp_time,
                packet.timestamp,
                packet.payload.clone(),
            )
            .marker(packet.header.marker)
            .ext_vals(ext_vals)
            .nackable(true);
            if let Some(vp8) = vp8 {
                write = write.vp8_patch(vp8.patch);
            }
            stream.write_rtp(write);
        }
    }
    counters.media_out.fetch_add(1, Ordering::Relaxed);
    counters
        .bytes_out
        .fetch_add(data.payload_len() as u64, Ordering::Relaxed);
    subscriber.subscriber.dirty = true;
}

/// Reads utime + stime from `/proc/self/stat` (clock ticks, USER_HZ = 100 on Linux).
fn process_cpu_seconds() -> Option<f64> {
    let stat = fs::read_to_string("/proc/self/stat").ok()?;
    // The command name (field 2) may contain spaces; fields after it are fixed.
    let after_name = stat.rsplit_once(')')?.1;
    let fields: Vec<&str> = after_name.split_whitespace().collect();
    let utime: f64 = fields.get(11)?.parse().ok()?;
    let stime: f64 = fields.get(12)?.parse().ok()?;
    Some((utime + stime) / 100.0)
}
