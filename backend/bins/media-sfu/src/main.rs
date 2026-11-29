use std::sync::Arc;
use std::time::Duration;

use anyhow::Context;
use media_sfu::AppState;
use media_sfu::engine::EngineConfig;
use media_sfu::shards::Shards;
use mlms_config::{Environment, Settings};
use mlms_live::RoomTokenKeys;

const SERVICE: &str = "media-sfu";
const DEFAULT_PORT: u16 = 8090;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let settings = Settings::load(DEFAULT_PORT).context("loading configuration")?;
    mlms_telemetry::init(SERVICE, settings.environment.json_logs());

    let live = &settings.live;
    let engine_threads = match live.sfu.engine_threads {
        0 => std::thread::available_parallelism().map_or(1, |n| n.get()),
        threads => threads,
    };
    let engine = Shards::spawn(
        EngineConfig {
            udp_bind: live.sfu.udp_bind,
            announce_ip: live
                .sfu
                .announce_ip
                .unwrap_or_else(media_sfu::detect_host_ip),
            max_participants_per_room: live.sfu.max_participants_per_room,
            udp_buffer_bytes: live.sfu.udp_buffer_bytes,
            send_batch: live.sfu.send_batch,
            room_spill_after: live.sfu.room_spill_after,
            rtp_forwarding: live.sfu.rtp_forwarding,
            top_n_audio: live.sfu.top_n_audio,
            last_n_video: live.sfu.last_n_video,
        },
        engine_threads,
    )
    .await?;

    let dev_tools = settings.environment == Environment::Local;
    if dev_tools {
        tracing::info!("dev room page: http://localhost:{}/dev", settings.http.port);
    }
    let state = AppState {
        engine,
        tokens: Arc::new(RoomTokenKeys::new(
            live.room_token_secret.as_bytes(),
            Duration::from_secs(live.room_token_ttl_secs),
        )),
        dev_tools,
    };
    mlms_http_common::serve(media_sfu::app(state), settings.http.socket_addr()).await
}
