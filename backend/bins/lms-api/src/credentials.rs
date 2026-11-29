//! Emailing sign-in details (PLAN.md §8): the organisation's address, the
//! login and a temporary password that must be replaced at first sign-in.
//!
//! Emails go out after the change is saved. A failed send is logged and
//! reported to the caller, who still has the details on screen.

use mlms_http_common::ApiError;
use mlms_mail::Email;
use serde::Deserialize;
use utoipa::IntoParams;
use uuid::Uuid;

use crate::AppState;
use crate::tenant::Tenant;

#[derive(Debug, Default, Deserialize, IntoParams)]
pub struct SendCredentialsQuery {
    /// Email the sign-in details to the account's address, if it has one.
    #[serde(default)]
    pub send_credentials: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Occasion {
    NewAccount,
    PasswordReset,
}

/// Not `Debug`: contains a password.
pub struct SignInDetails<'a> {
    pub to: &'a str,
    pub display_name: &'a str,
    /// What to type to sign in: the username, or the email address.
    pub login: &'a str,
    pub temporary_password: &'a str,
    pub occasion: Occasion,
}

/// Where people sign in: the active primary custom domain, else the
/// organisation's platform address.
pub async fn sign_in_url(state: &AppState, tenant: &Tenant) -> String {
    let primary: Option<String> = sqlx::query_scalar(
        "SELECT hostname FROM domains WHERE tenant_id = $1 AND is_primary AND status = 'active'",
    )
    .bind(tenant.record.context.tenant_id.as_uuid())
    .fetch_optional(&state.control)
    .await
    .unwrap_or_else(|err| {
        tracing::warn!("looking up the primary domain failed: {err}");
        None
    });
    let host = primary
        .unwrap_or_else(|| format!("{}.{}", tenant.record.context.slug, state.platform_domain));
    let scheme = if host.ends_with("localhost") {
        "http"
    } else {
        "https"
    };
    format!("{scheme}://{host}")
}

/// Emails sign-in details to `user_id` when the account has an email address.
/// Returns whether they were sent.
pub async fn send_to_user(
    state: &AppState,
    tenant: &Tenant,
    user_id: Uuid,
    temporary_password: &str,
    occasion: Occasion,
) -> Result<bool, ApiError> {
    let account: Option<(Option<String>, Option<String>, String)> =
        sqlx::query_as("SELECT email, username, display_name FROM users WHERE id = $1")
            .bind(user_id)
            .fetch_optional(&tenant.db)
            .await?;
    let Some((Some(email), username, display_name)) = account else {
        return Ok(false);
    };
    let url = sign_in_url(state, tenant).await;
    let details = SignInDetails {
        to: &email,
        display_name: &display_name,
        login: username.as_deref().unwrap_or(&email),
        temporary_password,
        occasion,
    };
    Ok(send(state, tenant, &url, &details).await)
}

/// The organisation's own verified sending domain (PLAN.md §5), if it has
/// one and it's actually verified -- otherwise `None`, so outgoing mail
/// keeps using the platform's own shared address.
async fn sending_address(state: &AppState, tenant: &Tenant) -> Option<String> {
    let domain: Option<String> = sqlx::query_scalar(
        "SELECT domain FROM mail_domains WHERE organization_id = $1 AND status = 'verified'",
    )
    .bind(tenant.record.context.tenant_id.as_uuid())
    .fetch_optional(&state.control)
    .await
    .unwrap_or_else(|err| {
        tracing::warn!("looking up the sending domain failed: {err}");
        None
    });
    domain.map(|domain| format!("no-reply@{domain}"))
}

/// Emails sign-in details; returns whether the mail server accepted them.
pub async fn send(
    state: &AppState,
    tenant: &Tenant,
    url: &str,
    details: &SignInDetails<'_>,
) -> bool {
    let from = sending_address(state, tenant).await;
    match state
        .mailer
        .send_as(email(&tenant.record.name, url, details), from.as_deref())
        .await
    {
        Ok(()) => true,
        Err(err) => {
            tracing::error!("sending sign-in details failed: {err}");
            false
        }
    }
}

fn email(organization: &str, url: &str, details: &SignInDetails<'_>) -> Email {
    let (subject, opening) = match details.occasion {
        Occasion::NewAccount => (
            format!("Your {organization} account"),
            format!("An account has been created for you at {organization}."),
        ),
        Occasion::PasswordReset => (
            format!("Your {organization} password was reset"),
            format!("An administrator at {organization} reset your password."),
        ),
    };
    Email {
        to: details.to.to_owned(),
        subject,
        text: format!(
            "Hello {name},\n\n\
             {opening} Sign in at {url} with:\n\n\
             Username: {login}\n\
             Temporary password: {password}\n\n\
             You'll choose your own password when you sign in. If you weren't expecting \
             this email, contact your organisation.\n",
            name = details.display_name,
            login = details.login,
            password = details.temporary_password,
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn emails_carry_the_address_login_and_password() {
        let details = SignInDetails {
            to: "ali@hps.edu.pk",
            display_name: "Ali Raza",
            login: "ali.raza",
            temporary_password: "Tmp-1234-abcd",
            occasion: Occasion::NewAccount,
        };
        let message = email("High Physics School", "https://lms.hps.edu.pk", &details);
        assert_eq!(message.to, "ali@hps.edu.pk");
        assert_eq!(message.subject, "Your High Physics School account");
        assert!(message.text.starts_with("Hello Ali Raza,"));
        assert!(
            message
                .text
                .contains("Sign in at https://lms.hps.edu.pk with:")
        );
        assert!(message.text.contains("Username: ali.raza\n"));
        assert!(message.text.contains("Temporary password: Tmp-1234-abcd\n"));

        let reset = SignInDetails {
            occasion: Occasion::PasswordReset,
            ..details
        };
        assert!(
            email("HPS", "https://x", &reset)
                .subject
                .contains("password was reset")
        );
    }
}
