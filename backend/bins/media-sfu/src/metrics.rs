//! Prometheus text exposition of engine statistics (`GET /metrics`).
//!
//! The endpoint shares the signalling port; restrict it at the ingress.

use std::fmt::Write;

use crate::engine::StatsSnapshot;

pub const CONTENT_TYPE: &str = "text/plain; version=0.0.4; charset=utf-8";

pub fn render(stats: &StatsSnapshot) -> String {
    let mut out = String::new();
    let mut metric = |name: &str, kind: &str, help: &str, value: String| {
        let _ = writeln!(out, "# HELP {name} {help}");
        let _ = writeln!(out, "# TYPE {name} {kind}");
        let _ = writeln!(out, "{name} {value}");
    };

    metric(
        "mlms_sfu_rooms",
        "gauge",
        "Rooms with members on this node, counted once per shard.",
        stats.rooms.to_string(),
    );
    metric(
        "mlms_sfu_participants",
        "gauge",
        "Participants connected to this node.",
        stats.participants.to_string(),
    );
    metric(
        "mlms_sfu_published_tracks",
        "gauge",
        "Tracks published on this node.",
        stats.published_tracks.to_string(),
    );
    metric(
        "mlms_sfu_media_frames_in_total",
        "counter",
        "Frames or packets received from publishers.",
        stats.media_frames_in.to_string(),
    );
    metric(
        "mlms_sfu_media_frames_out_total",
        "counter",
        "Frames or packets written to subscribers.",
        stats.media_frames_out.to_string(),
    );
    metric(
        "mlms_sfu_media_bytes_out_total",
        "counter",
        "Media payload bytes written to subscribers.",
        stats.media_bytes_out.to_string(),
    );
    metric(
        "mlms_sfu_udp_send_errors_total",
        "counter",
        "Datagrams the kernel would not take.",
        stats.udp_send_errors.to_string(),
    );
    metric(
        "mlms_sfu_relayed_frames_out_total",
        "counter",
        "Media relayed to other shards.",
        stats.relayed_frames_out.to_string(),
    );
    metric(
        "mlms_sfu_relayed_frames_in_total",
        "counter",
        "Media received from other shards.",
        stats.relayed_frames_in.to_string(),
    );
    metric(
        "mlms_sfu_relay_drops_total",
        "counter",
        "Relayed media dropped because a shard was behind.",
        stats.relay_drops.to_string(),
    );
    metric(
        "mlms_sfu_selection_drops_total",
        "counter",
        "Media outside top-N audio or last-N video.",
        stats.selection_drops.to_string(),
    );
    metric(
        "mlms_sfu_muted_drops_total",
        "counter",
        "Media from tracks muted by the host.",
        stats.muted_drops.to_string(),
    );
    metric(
        "mlms_sfu_lagging_disconnects_total",
        "counter",
        "Participants disconnected for not reading signalling.",
        stats.lagging_disconnects.to_string(),
    );
    metric(
        "mlms_sfu_packets_sent_total",
        "counter",
        "UDP packets handed to the kernel.",
        stats.packets_sent.to_string(),
    );
    metric(
        "mlms_sfu_send_syscalls_total",
        "counter",
        "sendmmsg calls.",
        stats.send_syscalls.to_string(),
    );
    metric(
        "mlms_sfu_engine_polling_seconds_total",
        "counter",
        "Engine time draining transport output.",
        stats.polling_seconds.to_string(),
    );
    metric(
        "mlms_sfu_engine_input_seconds_total",
        "counter",
        "Engine time feeding datagrams to transports.",
        stats.input_seconds.to_string(),
    );
    metric(
        "mlms_sfu_engine_timeout_seconds_total",
        "counter",
        "Engine time feeding timeouts to transports.",
        stats.timeout_seconds.to_string(),
    );
    metric(
        "mlms_sfu_engine_action_seconds_total",
        "counter",
        "Engine time applying actions such as forwarding.",
        stats.action_seconds.to_string(),
    );
    if let Some(cpu) = stats.process_cpu_seconds {
        metric(
            "mlms_sfu_process_cpu_seconds_total",
            "counter",
            "User and system CPU time of the process.",
            cpu.to_string(),
        );
    }

    if !stats.shard_rooms.is_empty() {
        let _ = writeln!(
            out,
            "# HELP mlms_sfu_shard_rooms Rooms with members on each engine shard."
        );
        let _ = writeln!(out, "# TYPE mlms_sfu_shard_rooms gauge");
        for (shard, rooms) in stats.shard_rooms.iter().enumerate() {
            let _ = writeln!(out, "mlms_sfu_shard_rooms{{shard=\"{shard}\"}} {rooms}");
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_gauges_counters_and_per_shard_rooms() {
        let stats = StatsSnapshot {
            rooms: 2,
            participants: 7,
            media_frames_out: 1_234,
            polling_seconds: 0.5,
            shard_rooms: vec![1, 1],
            ..StatsSnapshot::default()
        };
        let text = render(&stats);
        assert!(
            text.contains("# TYPE mlms_sfu_participants gauge\nmlms_sfu_participants 7\n"),
            "{text}"
        );
        assert!(
            text.contains("mlms_sfu_media_frames_out_total 1234\n"),
            "{text}"
        );
        assert!(
            text.contains("mlms_sfu_engine_polling_seconds_total 0.5\n"),
            "{text}"
        );
        assert!(
            text.contains("mlms_sfu_shard_rooms{shard=\"1\"} 1\n"),
            "{text}"
        );
        assert!(!text.contains("process_cpu"), "absent when unknown");
    }
}
