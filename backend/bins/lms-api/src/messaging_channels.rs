//! Organisation SMS (Twilio) and WhatsApp (Meta Cloud API) notification channel
//! configuration and test-send endpoints.

use std::time::Duration;

use axum::Json;
use axum::extract::State;
use mlms_http_common::{ApiError, ProblemDetails};
use mlms_rbac::{Resource, keys};
use serde::{Deserialize, Serialize};
use serde_json::json;
use utoipa::ToSchema;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use crate::AppState;
use crate::audit;
use crate::authz::Access;

pub fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(
            get_messaging_channels,
            update_messaging_channels
        ))
        .routes(routes!(test_messaging_channel))
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct MessagingChannelSettings {
    pub sms_enabled: bool,
    pub twilio_account_sid: Option<String>,
    pub has_twilio_auth_token: bool,
    pub twilio_from_number: Option<String>,
    pub whatsapp_enabled: bool,
    pub whatsapp_phone_number_id: Option<String>,
    pub has_whatsapp_access_token: bool,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct UpdateMessagingChannelsBody {
    pub sms_enabled: bool,
    pub twilio_account_sid: Option<String>,
    pub twilio_auth_token: Option<String>,
    pub twilio_from_number: Option<String>,
    pub whatsapp_enabled: bool,
    pub whatsapp_phone_number_id: Option<String>,
    pub whatsapp_access_token: Option<String>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct TestMessagingChannelBody {
    pub channel: String,
    pub to: String,
    pub message: Option<String>,
}

#[utoipa::path(
    get,
    path = "/v1/settings/messaging-channels",
    tag = "settings",
    security(("bearer" = [])),
    responses(
        (status = 200, description = "SMS and WhatsApp configuration", body = MessagingChannelSettings),
        (status = 403, description = "Missing org.manage", body = ProblemDetails)
    )
)]
async fn get_messaging_channels(
    access: Access,
) -> Result<Json<MessagingChannelSettings>, ApiError> {
    access.require(keys::ORG_SETTINGS_MANAGE, &Resource::ORGANIZATION)?;
    let row: MessagingChannelSettings = sqlx::query_as(
        "SELECT sms_enabled, twilio_account_sid, \
                twilio_auth_token_sealed IS NOT NULL AS has_twilio_auth_token, \
                twilio_from_number, whatsapp_enabled, whatsapp_phone_number_id, \
                whatsapp_access_token_sealed IS NOT NULL AS has_whatsapp_access_token \
         FROM messaging_channel_settings \
         WHERE singleton = true",
    )
    .fetch_one(access.db())
    .await?;
    Ok(Json(row))
}

#[utoipa::path(
    put,
    path = "/v1/settings/messaging-channels",
    tag = "settings",
    security(("bearer" = [])),
    request_body = UpdateMessagingChannelsBody,
    responses(
        (status = 200, description = "SMS and WhatsApp configuration updated", body = MessagingChannelSettings),
        (status = 403, description = "Missing org.manage", body = ProblemDetails)
    )
)]
async fn update_messaging_channels(
    State(state): State<AppState>,
    access: Access,
    Json(body): Json<UpdateMessagingChannelsBody>,
) -> Result<Json<MessagingChannelSettings>, ApiError> {
    access.require(keys::ORG_SETTINGS_MANAGE, &Resource::ORGANIZATION)?;

    let sealed_twilio = body
        .twilio_auth_token
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| state.secrets.seal(s.as_bytes()));
    let sealed_whatsapp = body
        .whatsapp_access_token
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| state.secrets.seal(s.as_bytes()));

    let mut tx = access.db().begin().await?;
    let row: MessagingChannelSettings = sqlx::query_as(
        "INSERT INTO messaging_channel_settings \
            (singleton, sms_enabled, twilio_account_sid, twilio_auth_token_sealed, twilio_from_number, \
             whatsapp_enabled, whatsapp_phone_number_id, whatsapp_access_token_sealed, updated_at) \
         VALUES (true, $1, $2, $3, $4, $5, $6, $7, now()) \
         ON CONFLICT (singleton) DO UPDATE SET \
            sms_enabled = EXCLUDED.sms_enabled, \
            twilio_account_sid = EXCLUDED.twilio_account_sid, \
            twilio_auth_token_sealed = COALESCE(EXCLUDED.twilio_auth_token_sealed, messaging_channel_settings.twilio_auth_token_sealed), \
            twilio_from_number = EXCLUDED.twilio_from_number, \
            whatsapp_enabled = EXCLUDED.whatsapp_enabled, \
            whatsapp_phone_number_id = EXCLUDED.whatsapp_phone_number_id, \
            whatsapp_access_token_sealed = COALESCE(EXCLUDED.whatsapp_access_token_sealed, messaging_channel_settings.whatsapp_access_token_sealed), \
            updated_at = now() \
         RETURNING sms_enabled, twilio_account_sid, \
                   twilio_auth_token_sealed IS NOT NULL AS has_twilio_auth_token, \
                   twilio_from_number, whatsapp_enabled, whatsapp_phone_number_id, \
                   whatsapp_access_token_sealed IS NOT NULL AS has_whatsapp_access_token",
    )
    .bind(body.sms_enabled)
    .bind(body.twilio_account_sid.as_deref().map(str::trim).filter(|s| !s.is_empty()))
    .bind(sealed_twilio)
    .bind(body.twilio_from_number.as_deref().map(str::trim).filter(|s| !s.is_empty()))
    .bind(body.whatsapp_enabled)
    .bind(body.whatsapp_phone_number_id.as_deref().map(str::trim).filter(|s| !s.is_empty()))
    .bind(sealed_whatsapp)
    .fetch_one(&mut *tx)
    .await?;

    audit::record(
        &mut tx,
        access.user_id(),
        "settings.messaging_channels.updated",
        "messaging_channel_settings",
        "singleton",
        json!({ "sms_enabled": row.sms_enabled, "whatsapp_enabled": row.whatsapp_enabled }),
    )
    .await?;
    tx.commit().await?;

    Ok(Json(row))
}

#[utoipa::path(
    post,
    path = "/v1/settings/messaging-channels/test",
    tag = "settings",
    security(("bearer" = [])),
    request_body = TestMessagingChannelBody,
    responses(
        (status = 200, description = "Test message dispatched"),
        (status = 403, description = "Missing org.manage", body = ProblemDetails),
        (status = 422, description = "Invalid channel or phone number", body = ProblemDetails)
    )
)]
async fn test_messaging_channel(
    State(state): State<AppState>,
    access: Access,
    Json(body): Json<TestMessagingChannelBody>,
) -> Result<Json<serde_json::Value>, ApiError> {
    access.require(keys::ORG_SETTINGS_MANAGE, &Resource::ORGANIZATION)?;
    let to = body.to.trim();
    if to.is_empty() || to.len() > 32 {
        return Err(ApiError::Unprocessable(
            "to must be a valid phone number in E.164 format".into(),
        ));
    }
    let message = body
        .message
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("Test notification from your Modern LMS instance.");

    let cfg = mlms_notify::messaging::load_config(access.db(), &state.secrets)
        .await
        .map_err(ApiError::from)?
        .ok_or_else(|| ApiError::Unprocessable("Messaging channels are not configured".into()))?;

    let http = reqwest::Client::builder()
        .timeout(Duration::from_secs(10))
        .build()
        .map_err(anyhow::Error::from)?;

    match body.channel.trim().to_ascii_lowercase().as_str() {
        "sms" => {
            mlms_notify::messaging::send_sms(&http, &cfg, to, message)
                .await
                .map_err(|err| ApiError::Unprocessable(err.to_string()))?;
        }
        "whatsapp" => {
            mlms_notify::messaging::send_whatsapp(&http, &cfg, to, message)
                .await
                .map_err(|err| ApiError::Unprocessable(err.to_string()))?;
        }
        _ => {
            return Err(ApiError::Unprocessable(
                "channel must be 'sms' or 'whatsapp'".into(),
            ));
        }
    }

    Ok(Json(json!({ "channel": body.channel, "to": to })))
}
