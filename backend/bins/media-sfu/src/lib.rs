//! `media-sfu`: selective forwarding unit and WebSocket signalling for live
//! classes (PLAN.md §7, ADR 0006).
//!
//! Phase 0 spike scope: one node, one UDP socket, publisher and subscriber
//! transports per participant, frame-level forwarding with simulcast layer
//! selection and keyframe handling. Last-N, top-N audio, cascading and
//! recording come later (see `docs/spikes/0001-live-sfu.md`).

pub mod bot;
pub mod cluster;
pub mod engine;
mod layer;
pub mod media;
pub mod metrics;
mod net;
pub mod selection;
pub mod shards;
pub mod signalling;

use std::net::{IpAddr, Ipv4Addr, UdpSocket};
use std::sync::Arc;

use axum::extract::State;
use axum::http::{StatusCode, header};
use axum::response::{Html, IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use mlms_core::TenantId;
use mlms_live::{LiveRole, RoomGrant, RoomTokenKeys, is_valid_room_name};
use serde::{Deserialize, Serialize};
use tower_http::trace::TraceLayer;
use uuid::Uuid;

use crate::engine::StatsSnapshot;
use crate::shards::Shards;

#[derive(Clone)]
pub struct AppState {
    pub engine: Shards,
    pub tokens: Arc<RoomTokenKeys>,
    /// Serves the browser test page, a token endpoint and stats. Local only.
    pub dev_tools: bool,
}

pub fn app(state: AppState) -> Router {
    let mut router = Router::new()
        .route("/v1/signal", get(signalling::upgrade))
        .route("/health/live", get(live))
        .route("/health/ready", get(ready))
        .route("/metrics", get(metrics_text));
    if state.dev_tools {
        router = router
            .route("/dev", get(dev_page))
            .route("/dev/token", post(dev_token))
            .route("/dev/stats", get(dev_stats));
    }
    router.with_state(state).layer(TraceLayer::new_for_http())
}

/// Address of the interface used for outbound traffic, announced as the ICE
/// host candidate when none is configured. Connecting a UDP socket sends
/// nothing; it only selects a route.
pub fn detect_host_ip() -> IpAddr {
    UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0))
        .and_then(|socket| {
            socket.connect((Ipv4Addr::new(192, 0, 2, 1), 9))?;
            socket.local_addr()
        })
        .map(|addr| addr.ip())
        .unwrap_or(IpAddr::V4(Ipv4Addr::LOCALHOST))
}

#[derive(Serialize)]
struct HealthStatus {
    status: &'static str,
}

async fn live() -> Json<HealthStatus> {
    Json(HealthStatus { status: "ok" })
}

async fn ready(State(state): State<AppState>) -> Response {
    if state.engine.is_running() {
        Json(HealthStatus { status: "ok" }).into_response()
    } else {
        (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(HealthStatus {
                status: "engine stopped",
            }),
        )
            .into_response()
    }
}

async fn metrics_text(State(state): State<AppState>) -> Response {
    (
        [(header::CONTENT_TYPE, metrics::CONTENT_TYPE)],
        metrics::render(&state.engine.stats()),
    )
        .into_response()
}

async fn dev_page() -> Html<&'static str> {
    Html(include_str!("../static/dev.html"))
}

#[derive(Deserialize)]
struct DevTokenRequest {
    room: String,
    name: String,
    role: LiveRole,
}

#[derive(Serialize)]
struct DevTokenResponse {
    token: String,
}

/// Issues a room token without `lms-api`, for the test page and bots.
/// All dev tokens belong to the nil tenant.
async fn dev_token(
    State(state): State<AppState>,
    Json(request): Json<DevTokenRequest>,
) -> Response {
    if !is_valid_room_name(&request.room) {
        return (StatusCode::UNPROCESSABLE_ENTITY, "invalid room name").into_response();
    }
    let grant = RoomGrant {
        user_id: Uuid::now_v7(),
        tenant_id: TenantId::from_uuid(Uuid::nil()),
        room: request.room,
        display_name: request.name,
        role: request.role,
    };
    match state.tokens.issue(grant) {
        Ok((token, _)) => Json(DevTokenResponse { token }).into_response(),
        Err(err) => (StatusCode::INTERNAL_SERVER_ERROR, err.to_string()).into_response(),
    }
}

async fn dev_stats(State(state): State<AppState>) -> Json<StatsSnapshot> {
    Json(state.engine.stats())
}
