//! Load bot for the SFU spike (PLAN.md §7): one publisher and N
//! subscribers join a room over the real signalling protocol and media path,
//! then report what each subscriber received.
//!
//! ```sh
//! cargo run --release --bin sfu-bot -- --subscribers 30 --seconds 30
//! ```
//!
//! Tokens are signed with `live.room_token_secret` from the usual `MLMS_`
//! configuration and belong to the nil tenant, like `/dev/token`.

use std::net::IpAddr;
use std::time::Duration;

use anyhow::Context;
use media_sfu::bot::{self, BotMode, BotOptions, BotReport};
use mlms_config::Settings;
use mlms_core::TenantId;
use mlms_live::{LiveRole, RoomGrant, RoomTokenKeys};
use uuid::Uuid;

const USAGE: &str = "Publish synthetic media to an SFU room and measure fan-out

Options (each also accepts --flag=value):
  --url URL           Signalling WebSocket URL (default ws://127.0.0.1:8090/v1/signal)
  --room NAME         Room name (default load-test)
  --subscribers N     Subscriber count (default 30)
  --seconds N         How long subscribers stay in the room (default 30)
  --video-kbps N      Publisher video bitrate (default 1000)
  --bind-ip IP        Local address for bot media; must be reachable by the SFU
                      (default 127.0.0.1)";

struct Args {
    url: String,
    room: String,
    subscribers: usize,
    seconds: u64,
    video_kbps: u32,
    bind_ip: IpAddr,
}

/// `Ok(None)` means help was asked for.
fn parse_args(args: impl IntoIterator<Item = String>) -> anyhow::Result<Option<Args>> {
    fn parse<T: std::str::FromStr>(flag: &str, value: &str) -> anyhow::Result<T>
    where
        T::Err: std::fmt::Display,
    {
        value
            .parse()
            .map_err(|err| anyhow::anyhow!("invalid value `{value}` for `{flag}`: {err}"))
    }
    let mut parsed = Args {
        url: "ws://127.0.0.1:8090/v1/signal".to_owned(),
        room: "load-test".to_owned(),
        subscribers: 30,
        seconds: 30,
        video_kbps: 1_000,
        bind_ip: IpAddr::from([127, 0, 0, 1]),
    };
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        if matches!(arg.as_str(), "-h" | "--help") {
            return Ok(None);
        }
        let (flag, value) = match arg.split_once('=') {
            Some((flag, value)) => (flag.to_owned(), value.to_owned()),
            None => {
                let value = args.next().with_context(|| {
                    format!(
                        "`{arg}` needs a value

{USAGE}"
                    )
                })?;
                (arg, value)
            }
        };
        match flag.as_str() {
            "--url" => parsed.url = value,
            "--room" => parsed.room = value,
            "--subscribers" => parsed.subscribers = parse(&flag, &value)?,
            "--seconds" => parsed.seconds = parse(&flag, &value)?,
            "--video-kbps" => parsed.video_kbps = parse(&flag, &value)?,
            "--bind-ip" => parsed.bind_ip = parse(&flag, &value)?,
            _ => anyhow::bail!(
                "unexpected argument `{flag}`

{USAGE}"
            ),
        }
    }
    Ok(Some(parsed))
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let Some(args) = parse_args(std::env::args().skip(1))? else {
        println!("{USAGE}");
        return Ok(());
    };
    let settings = Settings::load(0).context("loading configuration")?;
    let tokens = RoomTokenKeys::new(
        settings.live.room_token_secret.as_bytes(),
        Duration::from_secs(600),
    );
    let token = |name: String, role: LiveRole| -> anyhow::Result<String> {
        let grant = RoomGrant {
            user_id: Uuid::now_v7(),
            tenant_id: TenantId::from_uuid(Uuid::nil()),
            room: args.room.clone(),
            display_name: name,
            role,
        };
        Ok(tokens.issue(grant)?.0)
    };

    let options = |token: String, mode: BotMode, seconds: u64| BotOptions {
        signalling_url: args.url.clone(),
        token,
        mode,
        duration: Duration::from_secs(seconds),
        bind_ip: args.bind_ip,
        audio_level: Some(-30),
        actions: Vec::new(),
    };

    let publisher = tokio::spawn(bot::run(options(
        token("bot publisher".into(), LiveRole::Host)?,
        BotMode::Publisher {
            video_kbps: args.video_kbps,
        },
        args.seconds + 3,
    )));
    tokio::time::sleep(Duration::from_millis(500)).await;

    let mut subscribers = Vec::with_capacity(args.subscribers);
    for index in 0..args.subscribers {
        subscribers.push(tokio::spawn(bot::run(options(
            token(format!("bot viewer {index}"), LiveRole::Viewer)?,
            BotMode::Subscriber,
            args.seconds,
        ))));
        tokio::time::sleep(Duration::from_millis(20)).await;
    }

    // Keep measuring when some subscribers fail; overload is what we are looking for.
    let mut reports = Vec::with_capacity(subscribers.len());
    let mut failed = 0;
    for handle in subscribers {
        match handle.await? {
            Ok(report) => reports.push(report),
            Err(err) => {
                failed += 1;
                eprintln!("subscriber failed: {err:#}");
            }
        }
    }
    let publisher = publisher.await?.context("publisher failed")?;

    print_summary(&args, &publisher, &reports);
    println!("subscribers that failed before finishing: {failed}");
    let starved = failed + reports.iter().filter(|r| r.video_frames == 0).count();
    if starved > 0 {
        anyhow::bail!("{starved} subscriber(s) received no video");
    }
    Ok(())
}

fn print_summary(args: &Args, publisher: &BotReport, reports: &[BotReport]) {
    let seconds = args.seconds as f64;
    println!(
        "publisher: connected after {} ms, keyframe requests {}, error {:?}",
        millis(publisher.connected_after),
        publisher.keyframe_requests,
        publisher.error
    );
    let errors = reports.iter().filter(|r| r.error.is_some()).count();
    let with_video = reports.iter().filter(|r| r.video_frames > 0).count();
    println!(
        "subscribers: {} joined, {with_video} received video, {errors} errors",
        reports.len()
    );
    if reports.is_empty() {
        return;
    }

    let video_fps: Vec<f64> = reports
        .iter()
        .map(|r| r.video_frames as f64 / seconds)
        .collect();
    let audio_fps: Vec<f64> = reports
        .iter()
        .map(|r| r.audio_frames as f64 / seconds)
        .collect();
    let mut first_media: Vec<u128> = reports
        .iter()
        .filter_map(|r| r.first_media_after.map(|d| d.as_millis()))
        .collect();
    first_media.sort_unstable();
    let bytes: u64 = reports.iter().map(|r| r.media_bytes).sum();

    println!("video fps  min/avg/max: {}", spread(&video_fps));
    println!("audio fps  min/avg/max: {}", spread(&audio_fps));
    println!(
        "first media after join (ms) p50/p95/max: {}/{}/{}",
        percentile(&first_media, 50),
        percentile(&first_media, 95),
        first_media.last().copied().unwrap_or(0)
    );
    println!(
        "forwarded media: {:.1} Mbit/s total, {:.0} kbit/s per subscriber",
        bytes as f64 * 8.0 / seconds / 1e6,
        bytes as f64 * 8.0 / seconds / 1e3 / reports.len() as f64
    );
}

fn millis(duration: Option<Duration>) -> String {
    duration.map_or_else(|| "-".into(), |d| d.as_millis().to_string())
}

fn spread(values: &[f64]) -> String {
    let min = values.iter().copied().fold(f64::INFINITY, f64::min);
    let max = values.iter().copied().fold(0.0, f64::max);
    let avg = values.iter().sum::<f64>() / values.len() as f64;
    format!("{min:.1}/{avg:.1}/{max:.1}")
}

fn percentile(sorted: &[u128], pct: usize) -> u128 {
    if sorted.is_empty() {
        return 0;
    }
    let index = (sorted.len() * pct).div_ceil(100).saturating_sub(1);
    sorted[index.min(sorted.len() - 1)]
}
