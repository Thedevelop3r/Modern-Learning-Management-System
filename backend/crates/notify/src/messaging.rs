//! SMS (Twilio REST API) and WhatsApp (Meta WhatsApp Cloud API) notification
//! dispatch backed by per-organisation `messaging_channel_settings`.

use anyhow::{Context, bail};
use mlms_secrets::SecretBox;
use serde_json::json;
use sqlx::PgPool;
use uuid::Uuid;

#[derive(Debug, Clone)]
pub struct MessagingConfig {
    pub sms_enabled: bool,
    pub twilio_account_sid: Option<String>,
    pub twilio_auth_token: Option<String>,
    pub twilio_from_number: Option<String>,
    pub whatsapp_enabled: bool,
    pub whatsapp_phone_number_id: Option<String>,
    pub whatsapp_access_token: Option<String>,
}

#[derive(sqlx::FromRow)]
struct SettingsRow {
    sms_enabled: bool,
    twilio_account_sid: Option<String>,
    twilio_auth_token_sealed: Option<String>,
    twilio_from_number: Option<String>,
    whatsapp_enabled: bool,
    whatsapp_phone_number_id: Option<String>,
    whatsapp_access_token_sealed: Option<String>,
}

/// Loads and unseals the organisation's SMS/WhatsApp settings, if present.
pub async fn load_config(
    pool: &PgPool,
    secrets: &SecretBox,
) -> anyhow::Result<Option<MessagingConfig>> {
    let row: Option<SettingsRow> = sqlx::query_as(
        "SELECT sms_enabled, twilio_account_sid, twilio_auth_token_sealed, twilio_from_number, \
                whatsapp_enabled, whatsapp_phone_number_id, whatsapp_access_token_sealed \
         FROM messaging_channel_settings \
         WHERE singleton = true",
    )
    .fetch_optional(pool)
    .await?;

    let Some(row) = row else {
        return Ok(None);
    };

    let twilio_auth_token = match row.twilio_auth_token_sealed {
        Some(sealed) => {
            let plain = secrets.open(&sealed).context("unsealing twilio auth token")?;
            Some(String::from_utf8(plain).context("twilio auth token is not valid utf-8")?)
        }
        None => None,
    };
    let whatsapp_access_token = match row.whatsapp_access_token_sealed {
        Some(sealed) => {
            let plain = secrets
                .open(&sealed)
                .context("unsealing whatsapp access token")?;
            Some(String::from_utf8(plain).context("whatsapp access token is not valid utf-8")?)
        }
        None => None,
    };

    Ok(Some(MessagingConfig {
        sms_enabled: row.sms_enabled,
        twilio_account_sid: row.twilio_account_sid,
        twilio_auth_token,
        twilio_from_number: row.twilio_from_number,
        whatsapp_enabled: row.whatsapp_enabled,
        whatsapp_phone_number_id: row.whatsapp_phone_number_id,
        whatsapp_access_token,
    }))
}

/// Sends an SMS message via the Twilio REST API.
pub async fn send_sms(
    http: &reqwest::Client,
    cfg: &MessagingConfig,
    to: &str,
    body: &str,
) -> anyhow::Result<()> {
    let sid = cfg
        .twilio_account_sid
        .as_deref()
        .filter(|s| !s.is_empty())
        .context("Twilio Account SID is not configured")?;
    let token = cfg
        .twilio_auth_token
        .as_deref()
        .filter(|s| !s.is_empty())
        .context("Twilio Auth Token is not configured")?;
    let from = cfg
        .twilio_from_number
        .as_deref()
        .filter(|s| !s.is_empty())
        .context("Twilio From number is not configured")?;

    let url = format!("https://api.twilio.com/2010-04-01/Accounts/{sid}/Messages.json");
    let encoded_body = format!(
        "From={}&To={}&Body={}",
        percent_encode(from),
        percent_encode(to),
        percent_encode(body),
    );
    let resp = http
        .post(&url)
        .basic_auth(sid, Some(token))
        .header("content-type", "application/x-www-form-urlencoded")
        .body(encoded_body)
        .send()
        .await
        .context("sending Twilio SMS request")?;

    if !resp.status().is_success() {
        let status = resp.status();
        let text = resp.text().await.unwrap_or_default();
        bail!("Twilio SMS failed with HTTP {status}: {text}");
    }
    Ok(())
}

/// Sends a WhatsApp text message via the Meta WhatsApp Cloud API.
pub async fn send_whatsapp(
    http: &reqwest::Client,
    cfg: &MessagingConfig,
    to: &str,
    body: &str,
) -> anyhow::Result<()> {
    let phone_id = cfg
        .whatsapp_phone_number_id
        .as_deref()
        .filter(|s| !s.is_empty())
        .context("WhatsApp Phone Number ID is not configured")?;
    let token = cfg
        .whatsapp_access_token
        .as_deref()
        .filter(|s| !s.is_empty())
        .context("WhatsApp Access Token is not configured")?;

    let normalized_to = to.trim().trim_start_matches('+');
    let url = format!("https://graph.facebook.com/v20.0/{phone_id}/messages");
    let resp = http
        .post(&url)
        .bearer_auth(token)
        .json(&json!({
            "messaging_product": "whatsapp",
            "to": normalized_to,
            "type": "text",
            "text": { "body": body }
        }))
        .send()
        .await
        .context("sending WhatsApp Cloud API request")?;

    if !resp.status().is_success() {
        let status = resp.status();
        let text = resp.text().await.unwrap_or_default();
        bail!("WhatsApp Cloud API failed with HTTP {status}: {text}");
    }
    Ok(())
}

/// Best-effort dispatch of a short alert to any guardian phone linked to
/// `user_id` over enabled SMS and/or WhatsApp channels.
pub async fn dispatch_to_user_phone(
    http: &reqwest::Client,
    pool: &PgPool,
    secrets: &SecretBox,
    user_id: Uuid,
    message: &str,
) {
    let Ok(Some(cfg)) = load_config(pool, secrets).await else {
        return;
    };
    if !cfg.sms_enabled && !cfg.whatsapp_enabled {
        return;
    }

    let phone: Option<String> = sqlx::query_scalar(
        "SELECT phone FROM guardians WHERE user_id = $1 AND phone IS NOT NULL LIMIT 1",
    )
    .bind(user_id)
    .fetch_optional(pool)
    .await
    .ok()
    .flatten();

    let Some(phone) = phone.filter(|p| !p.trim().is_empty()) else {
        return;
    };

    if cfg.sms_enabled
        && let Err(err) = send_sms(http, &cfg, &phone, message).await
    {
        tracing::warn!(%user_id, error = %err, "SMS dispatch failed");
    }
    if cfg.whatsapp_enabled
        && let Err(err) = send_whatsapp(http, &cfg, &phone, message).await
    {
        tracing::warn!(%user_id, error = %err, "WhatsApp dispatch failed");
    }
}

fn percent_encode(input: &str) -> String {
    use std::fmt::Write as _;
    let mut out = String::with_capacity(input.len());
    for byte in input.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char);
            }
            b' ' => out.push('+'),
            b => {
                let _ = write!(&mut out, "%{b:02X}");
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn percent_encodes_phone_and_spaces() {
        assert_eq!(percent_encode("+92 300 1234567"), "%2B92+300+1234567");
    }
}

