//! Media fan-out through the SFU with str0m bots over real UDP on localhost:
//! publisher → subscribers, role enforcement, tenant isolation and cleanup.

use std::collections::BTreeMap;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;

use media_sfu::AppState;
use media_sfu::bot::{self, BotAction, BotCommand, BotMode, BotOptions, BotReport};
use media_sfu::engine::EngineConfig;
use media_sfu::shards::{Shards, shard_index};
use mlms_core::TenantId;
use mlms_live::{ErrorCode, LiveRole, RoomGrant, RoomTokenKeys, TrackKind};
use tokio::net::TcpListener;
use uuid::Uuid;

const SECRET: &[u8] = b"fanout-test-room-token-secret-32-bytes-long";
const LOCALHOST: IpAddr = IpAddr::V4(Ipv4Addr::LOCALHOST);

struct TestSfu {
    url: String,
    http: SocketAddr,
    tokens: Arc<RoomTokenKeys>,
    engine: Shards,
}

impl TestSfu {
    async fn start() -> Self {
        Self::start_with(1_000).await
    }

    async fn start_with(room_spill_after: usize) -> Self {
        Self::start_configured(room_spill_after, true).await
    }

    async fn start_configured(room_spill_after: usize, rtp_forwarding: bool) -> Self {
        Self::start_tuned(room_spill_after, rtp_forwarding, 3, 9).await
    }

    async fn start_tuned(
        room_spill_after: usize,
        rtp_forwarding: bool,
        top_n_audio: usize,
        last_n_video: usize,
    ) -> Self {
        let engine = Shards::spawn(
            EngineConfig {
                udp_bind: SocketAddr::new(LOCALHOST, 0),
                announce_ip: LOCALHOST,
                max_participants_per_room: 20,
                udp_buffer_bytes: 1024 * 1024,
                send_batch: 64,
                room_spill_after,
                rtp_forwarding,
                top_n_audio,
                last_n_video,
            },
            2,
        )
        .await
        .expect("engine");
        let tokens = Arc::new(RoomTokenKeys::new(SECRET, Duration::from_secs(60)));
        let app = media_sfu::app(AppState {
            engine: engine.clone(),
            tokens: tokens.clone(),
            dev_tools: false,
        });
        let listener = TcpListener::bind((LOCALHOST, 0)).await.expect("bind");
        let addr = listener.local_addr().expect("addr");
        tokio::spawn(async move { axum::serve(listener, app).await });
        Self {
            url: format!("ws://{addr}/v1/signal"),
            http: addr,
            tokens,
            engine,
        }
    }

    fn token(&self, tenant: TenantId, room: &str, role: LiveRole) -> String {
        self.tokens
            .issue(RoomGrant {
                user_id: Uuid::now_v7(),
                tenant_id: tenant,
                room: room.into(),
                display_name: format!("{role:?}"),
                role,
            })
            .expect("token")
            .0
    }

    fn token_named(&self, tenant: TenantId, room: &str, role: LiveRole, name: &str) -> String {
        self.tokens
            .issue(RoomGrant {
                user_id: Uuid::now_v7(),
                tenant_id: tenant,
                room: room.into(),
                display_name: name.into(),
                role,
            })
            .expect("token")
            .0
    }

    fn bot(&self, token: String, mode: BotMode, seconds: u64) -> BotOptions {
        BotOptions {
            signalling_url: self.url.clone(),
            token,
            mode,
            duration: Duration::from_secs(seconds),
            bind_ip: LOCALHOST,
            audio_level: None,
            actions: Vec::new(),
        }
    }
}

async fn run(options: BotOptions) -> BotReport {
    bot::run(options).await.expect("bot run")
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn publisher_media_reaches_every_subscriber_in_the_room() {
    let sfu = TestSfu::start().await;
    let school = TenantId::new();
    let other_school = TenantId::new();

    let publisher = tokio::spawn(run(sfu.bot(
        sfu.token(school, "physics-9a", LiveRole::Host),
        BotMode::Publisher { video_kbps: 300 },
        7,
    )));
    tokio::time::sleep(Duration::from_millis(300)).await;

    let subscribers: Vec<_> = (0..5)
        .map(|_| {
            tokio::spawn(run(sfu.bot(
                sfu.token(school, "physics-9a", LiveRole::Viewer),
                BotMode::Subscriber,
                5,
            )))
        })
        .collect();
    // Same room name, different organisation: must never receive this media.
    let outsider = tokio::spawn(run(sfu.bot(
        sfu.token(other_school, "physics-9a", LiveRole::Viewer),
        BotMode::Subscriber,
        5,
    )));

    for handle in subscribers {
        let report = handle.await.expect("join");
        assert!(report.error.is_none(), "{report:?}");
        assert!(report.connected_after.is_some(), "{report:?}");
        // 5 s at 50 audio / 30 video frames per second, minus connection setup.
        assert!(report.audio_frames > 100, "{report:?}");
        assert!(report.video_frames > 60, "{report:?}");
        assert!(report.video_keyframes >= 1, "{report:?}");
    }

    let outsider = outsider.await.expect("join");
    assert!(outsider.error.is_none(), "{outsider:?}");
    assert_eq!(
        outsider.audio_frames + outsider.video_frames,
        0,
        "{outsider:?}"
    );

    let stats = sfu.engine.stats();
    assert_eq!(stats.published_tracks, 2, "{stats:?}");
    assert!(stats.media_frames_out > 0, "{stats:?}");

    let publisher = publisher.await.expect("join");
    assert!(publisher.error.is_none(), "{publisher:?}");
    assert!(publisher.connected_after.is_some(), "{publisher:?}");
    // New subscribers ask the publisher for a keyframe through the SFU.
    assert!(publisher.keyframe_requests >= 1, "{publisher:?}");

    // Everyone has left: rooms and tracks are cleaned up.
    let mut stats = sfu.engine.stats();
    for _ in 0..50 {
        if stats.participants == 0 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
        stats = sfu.engine.stats();
    }
    assert_eq!(
        (stats.participants, stats.rooms, stats.published_tracks),
        (0, 0, 0),
        "{stats:?}"
    );
}

#[tokio::test]
async fn viewers_cannot_publish() {
    let sfu = TestSfu::start().await;
    let report = run(sfu.bot(
        sfu.token(TenantId::new(), "maths", LiveRole::Viewer),
        BotMode::Publisher { video_kbps: 100 },
        3,
    ))
    .await;
    let (code, _) = report.error.expect("publishing must be refused");
    assert_eq!(code, ErrorCode::Forbidden);
}

#[tokio::test]
async fn rejects_invalid_room_tokens() {
    let sfu = TestSfu::start().await;
    let foreign = RoomTokenKeys::new(
        b"not-the-sfu-secret-but-still-32-bytes-long",
        Duration::from_secs(60),
    )
    .issue(RoomGrant {
        user_id: Uuid::now_v7(),
        tenant_id: TenantId::new(),
        room: "maths".into(),
        display_name: "Mallory".into(),
        role: LiveRole::Host,
    })
    .expect("token")
    .0;

    for token in ["not-a-token".to_owned(), foreign] {
        let report = run(sfu.bot(token, BotMode::Subscriber, 3)).await;
        let (code, _) = report.error.expect("join must be refused");
        assert_eq!(code, ErrorCode::InvalidToken);
    }
    assert_eq!(sfu.engine.stats().participants, 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn rooms_on_different_shards_run_side_by_side() {
    let sfu = TestSfu::start().await;
    assert_eq!(sfu.engine.len(), 2);
    let tenant = TenantId::new();
    let room_on_shard = |wanted: usize| {
        (0..)
            .map(|i| format!("room-{i}"))
            .find(|room| shard_index(&format!("{}/{room}", tenant.as_uuid()), 2) == wanted)
            .expect("a room name for every shard")
    };
    let rooms = [room_on_shard(0), room_on_shard(1)];

    let publishers: Vec<_> = rooms
        .iter()
        .map(|room| {
            tokio::spawn(run(sfu.bot(
                sfu.token(tenant, room, LiveRole::Host),
                BotMode::Publisher { video_kbps: 200 },
                5,
            )))
        })
        .collect();
    tokio::time::sleep(Duration::from_millis(300)).await;

    let subscribers: Vec<_> = rooms
        .iter()
        .map(|room| {
            tokio::spawn(run(sfu.bot(
                sfu.token(tenant, room, LiveRole::Viewer),
                BotMode::Subscriber,
                3,
            )))
        })
        .collect();
    for handle in subscribers {
        let report = handle.await.expect("join");
        assert!(report.error.is_none(), "{report:?}");
        assert!(report.video_frames > 30, "{report:?}");
    }
    assert_eq!(sfu.engine.stats().rooms, 2);
    for handle in publishers {
        let report = handle.await.expect("join");
        assert!(report.error.is_none(), "{report:?}");
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_large_room_spans_shards() {
    // Spill after two members, so a room of one host and six viewers covers both shards.
    let sfu = TestSfu::start_with(2).await;
    let school = TenantId::new();

    let publisher = tokio::spawn(run(sfu.bot(
        sfu.token(school, "assembly", LiveRole::Host),
        BotMode::Publisher { video_kbps: 300 },
        8,
    )));
    tokio::time::sleep(Duration::from_millis(300)).await;

    let mut subscribers = Vec::new();
    for _ in 0..6 {
        subscribers.push(tokio::spawn(run(sfu.bot(
            sfu.token(school, "assembly", LiveRole::Viewer),
            BotMode::Subscriber,
            5,
        ))));
        // Let each join land in the directory before the next placement.
        tokio::time::sleep(Duration::from_millis(100)).await;
    }

    tokio::time::sleep(Duration::from_secs(2)).await;
    let during = sfu.engine.stats();
    assert_eq!(during.shard_rooms, vec![1, 1], "{during:?}");
    assert_eq!(during.participants, 7, "{during:?}");
    assert!(during.relayed_frames_out > 0, "{during:?}");

    for handle in subscribers {
        let report = handle.await.expect("join");
        assert!(report.error.is_none(), "{report:?}");
        assert!(report.audio_frames > 100, "{report:?}");
        assert!(report.video_frames > 60, "{report:?}");
        assert!(report.video_keyframes >= 1, "{report:?}");
    }
    let publisher = publisher.await.expect("join");
    assert!(publisher.error.is_none(), "{publisher:?}");

    let mut stats = sfu.engine.stats();
    for _ in 0..50 {
        if stats.participants == 0 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
        stats = sfu.engine.stats();
    }
    assert_eq!(
        (
            stats.participants,
            stats.rooms,
            stats.published_tracks,
            stats.relay_drops
        ),
        (0, 0, 0, 0),
        "{stats:?}"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn frame_forwarding_mode_still_delivers_media() {
    let sfu = TestSfu::start_configured(1_000, false).await;
    let school = TenantId::new();

    let publisher = tokio::spawn(run(sfu.bot(
        sfu.token(school, "biology", LiveRole::Host),
        BotMode::Publisher { video_kbps: 300 },
        6,
    )));
    tokio::time::sleep(Duration::from_millis(300)).await;
    let subscribers: Vec<_> = (0..3)
        .map(|_| {
            tokio::spawn(run(sfu.bot(
                sfu.token(school, "biology", LiveRole::Viewer),
                BotMode::Subscriber,
                4,
            )))
        })
        .collect();

    for handle in subscribers {
        let report = handle.await.expect("join");
        assert!(report.error.is_none(), "{report:?}");
        assert!(report.audio_frames > 80, "{report:?}");
        assert!(report.video_frames > 50, "{report:?}");
        assert!(report.video_keyframes >= 1, "{report:?}");
    }
    assert!(publisher.await.expect("join").error.is_none());
}

/// Frames received from tracks published by `publisher`.
fn frames_from(by_track: &BTreeMap<String, u64>, publisher: &BotReport) -> u64 {
    let prefix = format!("{}-", publisher.participant_id.expect("publisher joined"));
    by_track
        .iter()
        .filter(|(track, _)| track.starts_with(&prefix))
        .map(|(_, frames)| frames)
        .sum()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn forwards_the_loudest_audio_and_the_active_speakers_video() {
    // One audio track and one participant's video at a time.
    let sfu = TestSfu::start_tuned(1_000, true, 1, 1).await;
    let school = TenantId::new();
    let speaker = |dbov: i8| {
        let mut options = sfu.bot(
            sfu.token(school, "debate", LiveRole::Speaker),
            BotMode::Publisher { video_kbps: 200 },
            8,
        );
        options.audio_level = Some(dbov);
        tokio::spawn(run(options))
    };
    let loud = speaker(-10);
    let quiet = speaker(-70);
    // Let levels arrive and the selection settle before the viewer joins.
    tokio::time::sleep(Duration::from_millis(1_500)).await;

    let viewer = run(sfu.bot(
        sfu.token(school, "debate", LiveRole::Viewer),
        BotMode::Subscriber,
        4,
    ))
    .await;
    let loud = loud.await.expect("join");
    let quiet = quiet.await.expect("join");
    assert!(loud.error.is_none() && quiet.error.is_none());

    assert!(
        frames_from(&viewer.audio_frames_by_track, &loud) > 100,
        "{viewer:?}"
    );
    assert_eq!(
        frames_from(&viewer.audio_frames_by_track, &quiet),
        0,
        "{viewer:?}"
    );
    assert!(
        frames_from(&viewer.video_frames_by_track, &loud) > 60,
        "{viewer:?}"
    );
    assert_eq!(
        frames_from(&viewer.video_frames_by_track, &quiet),
        0,
        "{viewer:?}"
    );

    let quiet_prefix = format!("{}-", quiet.participant_id.expect("joined"));
    assert!(
        viewer
            .paused_tracks
            .iter()
            .any(|track| track.starts_with(&quiet_prefix)),
        "{viewer:?}"
    );
    assert_eq!(
        viewer.active_speakers,
        vec![loud.participant_id.expect("joined")]
    );
    assert!(sfu.engine.stats().selection_drops > 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn hosts_moderate_hands_roles_mutes_and_removal() {
    let sfu = TestSfu::start().await;
    let school = TenantId::new();
    let room = "seminar";
    let at = Duration::from_millis;
    let named = |role, name| sfu.token_named(school, room, role, name);

    let mut host = sfu.bot(named(LiveRole::Host, "teacher"), BotMode::Subscriber, 7);
    host.actions = vec![
        BotAction {
            after: at(1_500),
            command: BotCommand::SetRole {
                name: "student".into(),
                role: LiveRole::Speaker,
            },
        },
        BotAction {
            after: at(3_500),
            command: BotCommand::Mute {
                name: "student".into(),
                kind: TrackKind::Audio,
                muted: true,
            },
        },
        BotAction {
            after: at(4_500),
            command: BotCommand::Remove {
                name: "bystander".into(),
            },
        },
    ];
    let host = tokio::spawn(run(host));
    tokio::time::sleep(at(200)).await;

    let mut student = sfu.bot(
        named(LiveRole::Viewer, "student"),
        BotMode::PublishWhenPromoted { video_kbps: 200 },
        6,
    );
    student.actions = vec![BotAction {
        after: at(300),
        command: BotCommand::RaiseHand(true),
    }];
    let student = tokio::spawn(run(student));
    let bystander = tokio::spawn(run(sfu.bot(
        named(LiveRole::Viewer, "bystander"),
        BotMode::Subscriber,
        6,
    )));
    let mut heckler = sfu.bot(named(LiveRole::Viewer, "heckler"), BotMode::Subscriber, 6);
    heckler.actions = vec![BotAction {
        after: at(800),
        command: BotCommand::Remove {
            name: "student".into(),
        },
    }];
    let heckler = tokio::spawn(run(heckler));

    let student = student.await.expect("join");
    let bystander = bystander.await.expect("join");
    let heckler = heckler.await.expect("join");
    let host = host.await.expect("join");
    let student_id = student.participant_id.expect("student joined");

    // Only hosts moderate.
    assert_eq!(
        heckler.error.as_ref().map(|(code, _)| code.clone()),
        Some(ErrorCode::Forbidden),
        "{heckler:?}"
    );
    assert!(student.error.is_none(), "{student:?}");

    // Hand raised, promoted to speaker, published, then muted.
    assert!(host.hands_raised.contains(&student_id), "{host:?}");
    assert!(
        host.role_changes.contains(&(student_id, LiveRole::Speaker)),
        "{host:?}"
    );
    assert_eq!(student.role, Some(LiveRole::Speaker), "{student:?}");
    assert!(
        frames_from(&host.video_frames_by_track, &student) > 30,
        "{host:?}"
    );
    assert!(
        host.mutes.contains(&(student_id, TrackKind::Audio, true)),
        "{host:?}"
    );
    assert!(sfu.engine.stats().muted_drops > 0);

    // Removed participants are told and disconnected.
    assert!(bystander.removed, "{bystander:?}");
    assert!(bystander.error.is_none(), "{bystander:?}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_publishers_screen_share_arrives_as_a_second_forwarded_track() {
    let sfu = TestSfu::start().await;
    let school = TenantId::new();

    let mut publisher = sfu.bot(
        sfu.token(school, "geometry", LiveRole::Host),
        BotMode::Publisher { video_kbps: 200 },
        8,
    );
    publisher.actions = vec![BotAction {
        after: Duration::from_millis(1_500),
        command: BotCommand::ShareScreen,
    }];
    let publisher = tokio::spawn(run(publisher));
    // Subscribe before the screen share starts, so the SFU has to add it to
    // an already-open subscriber transport, not just include it from the start.
    tokio::time::sleep(Duration::from_millis(300)).await;

    let viewer = run(sfu.bot(
        sfu.token(school, "geometry", LiveRole::Viewer),
        BotMode::Subscriber,
        6,
    ))
    .await;
    let publisher = publisher.await.expect("join");
    assert!(publisher.error.is_none(), "{publisher:?}");
    assert!(viewer.error.is_none(), "{viewer:?}");

    // The camera and the screen must arrive as two distinct forwarded video
    // tracks (different track ids, both receiving frames) — not merged into
    // one, which is what happens if the SFU gives them the same MSID stream
    // id and a browser folds the second track into the first's MediaStream.
    let prefix = format!("{}-", publisher.participant_id.expect("joined"));
    let publisher_video_frames: Vec<u64> = viewer
        .video_frames_by_track
        .iter()
        .filter(|(track, _)| track.starts_with(&prefix))
        .map(|(_, frames)| *frames)
        .collect();
    assert_eq!(
        publisher_video_frames.len(),
        2,
        "camera and screen should be two distinct tracks: {viewer:?}"
    );
    assert!(
        publisher_video_frames.iter().all(|&frames| frames > 60),
        "both tracks should have kept streaming: {viewer:?}"
    );
}

#[tokio::test]
async fn exposes_prometheus_metrics() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    let sfu = TestSfu::start().await;
    let mut stream = tokio::net::TcpStream::connect(sfu.http)
        .await
        .expect("connect");
    stream
        .write_all(b"GET /metrics HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n")
        .await
        .expect("request");
    let mut response = String::new();
    stream
        .read_to_string(&mut response)
        .await
        .expect("response");

    assert!(response.starts_with("HTTP/1.1 200"), "{response}");
    assert!(response.contains("text/plain; version=0.0.4"), "{response}");
    assert!(
        response.contains("# TYPE mlms_sfu_participants gauge"),
        "{response}"
    );
    assert!(
        response.contains("mlms_sfu_shard_rooms{shard=\"1\"} 0"),
        "{response}"
    );
}
