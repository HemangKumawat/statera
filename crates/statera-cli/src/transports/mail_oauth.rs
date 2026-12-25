//! Native Gmail & Microsoft 365 OAuth 2.0 (`PKCE S256`) + `XOAUTH2` SASL (`RFC 7628`)
//! credential resolution and automatic access-token refresh engine.

use std::path::Path;
use std::time::Duration;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as B64;
use chrono::Utc;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use statera_store::connectors_store::{
    save_connector_secret_0600, try_read_connector_secret_0600,
};

use crate::transports::mail_sync_svc::{MAIL_VAULT_SLUG, try_resolve_mail_secret};

const REFRESH_SKEW_SECS: i64 = 120;

/// Resolved credential ready for IMAP/SMTP wire authentication.
#[derive(Clone, PartialEq, Eq)]
pub enum MailCredential {
    Password(String),
    XOAuth2(String),
}

impl std::fmt::Debug for MailCredential {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Password(_) => f.write_str("MailCredential::Password([REDACTED])"),
            Self::XOAuth2(_) => f.write_str("MailCredential::XOAuth2([REDACTED])"),
        }
    }
}

impl MailCredential {
    #[must_use]
    pub fn is_empty(&self) -> bool {
        match self {
            Self::Password(s) | Self::XOAuth2(s) => s.is_empty(),
        }
    }
}

/// Encode an `RFC 7628` `XOAUTH2` SASL initial client response for Google & Microsoft IMAP/SMTP.
pub fn encode_xoauth2_sasl(user: &str, access_token: &str) -> Result<String, String> {
    if user.chars().any(char::is_control) || access_token.chars().any(char::is_control) {
        return Err("invalid control characters in XOAUTH2 credentials".to_owned());
    }
    let raw = format!("user={user}\x01auth=Bearer {access_token}\x01\x01");
    Ok(B64.encode(raw.as_bytes()))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MailOAuthProvider {
    Gmail,
    M365,
}

impl MailOAuthProvider {
    #[must_use]
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "gmail" | "google" => Some(Self::Gmail),
            "m365" | "microsoft" | "microsoft365" | "outlook" => Some(Self::M365),
            _ => None,
        }
    }

    #[must_use]
    pub const fn slug(self) -> &'static str {
        match self {
            Self::Gmail => "gmail",
            Self::M365 => "m365",
        }
    }

    #[must_use]
    pub const fn vault_app_slot(self) -> &'static str {
        match self {
            Self::Gmail => "mail-oauth-app-gmail",
            Self::M365 => "mail-oauth-app-m365",
        }
    }

    #[must_use]
    pub const fn imap_endpoint(self) -> &'static str {
        match self {
            Self::Gmail => "imap.gmail.com:993",
            Self::M365 => "outlook.office365.com:993",
        }
    }

    #[must_use]
    pub const fn smtp_endpoint(self) -> &'static str {
        match self {
            Self::Gmail => "smtp.gmail.com:587",
            Self::M365 => "smtp.office365.com:587",
        }
    }

    #[must_use]
    pub const fn scopes(self) -> &'static str {
        match self {
            Self::Gmail => "https://mail.google.com/ openid email",
            Self::M365 => "offline_access openid email https://outlook.office.com/IMAP.AccessAsUser.All https://outlook.office.com/SMTP.Send",
        }
    }

    #[must_use]
    pub fn authorize_url(self, tenant: &str) -> String {
        match self {
            Self::Gmail => "https://accounts.google.com/o/oauth2/v2/auth".to_owned(),
            Self::M365 => format!("https://login.microsoftonline.com/{tenant}/oauth2/v2.0/authorize"),
        }
    }

    #[must_use]
    pub fn token_url(self, tenant: &str, allow_local: bool) -> String {
        if allow_local
            && let Ok(base) = std::env::var("STATERA_MAIL_OAUTH_TOKEN_BASE_URL")
            && !base.trim().is_empty()
        {
            return format!("{}/token/{}", base.trim().trim_end_matches('/'), self.slug());
        }
        match self {
            Self::Gmail => "https://oauth2.googleapis.com/token".to_owned(),
            Self::M365 => format!("https://login.microsoftonline.com/{tenant}/oauth2/v2.0/token"),
        }
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct StoredOAuthApp {
    pub(crate) client_id: String,
    #[serde(default)]
    pub(crate) client_secret: String,
    #[serde(default)]
    pub(crate) tenant: String,
}

#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct StoredXOAuth2Token {
    pub(crate) statera_auth: String,
    pub(crate) provider: MailOAuthProvider,
    pub(crate) email: String,
    pub(crate) access_token: String,
    #[serde(default)]
    pub(crate) refresh_token: String,
    #[serde(default)]
    pub(crate) expires_at: i64,
    #[serde(default)]
    pub(crate) tenant: String,
}

#[derive(Debug, Clone)]
pub struct ResolvedOAuthApp {
    pub client_id: String,
    pub client_secret: String,
    pub tenant: String,
    pub source: &'static str,
}

pub(crate) fn sanitize_tenant(raw: &str) -> Result<String, String> {
    let t = raw.trim();
    if t.is_empty() {
        return Ok("common".to_owned());
    }
    if t.len() > 64 || !t.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '.')) {
        return Err("Invalid Microsoft Entra tenant ID (use 'common', 'organizations', or tenant UUID/domain)".to_owned());
    }
    Ok(t.to_owned())
}

pub fn resolve_oauth_app(vault_dir: &Path, company_id: u64, provider: MailOAuthProvider) -> Option<ResolvedOAuthApp> {
    if let Ok(Some(raw)) = try_read_connector_secret_0600(vault_dir, company_id, provider.vault_app_slot())
        && let Ok(app) = serde_json::from_str::<StoredOAuthApp>(&raw)
        && !app.client_id.trim().is_empty()
    {
        return Some(ResolvedOAuthApp {
            client_id: app.client_id.trim().to_owned(),
            client_secret: app.client_secret.trim().to_owned(),
            tenant: sanitize_tenant(&app.tenant).unwrap_or_else(|_| "common".to_owned()),
            source: "vault",
        });
    }
    match provider {
        MailOAuthProvider::Gmail => {
            let cid = std::env::var("STATERA_GOOGLE_MAIL_CLIENT_ID")
                .ok().filter(|s| !s.trim().is_empty())
                .or_else(|| std::env::var("STATERA_GOOGLE_SSO_CLIENT_ID").ok().filter(|s| !s.trim().is_empty()))?;
            let sec = std::env::var("STATERA_GOOGLE_MAIL_CLIENT_SECRET")
                .ok().filter(|s| !s.trim().is_empty())
                .or_else(|| std::env::var("STATERA_GOOGLE_SSO_CLIENT_SECRET").ok().filter(|s| !s.trim().is_empty()))
                .unwrap_or_default();
            Some(ResolvedOAuthApp { client_id: cid.trim().to_owned(), client_secret: sec.trim().to_owned(), tenant: String::new(), source: "env" })
        }
        MailOAuthProvider::M365 => {
            let cid = std::env::var("STATERA_M365_MAIL_CLIENT_ID").ok().filter(|s| !s.trim().is_empty())?;
            let sec = std::env::var("STATERA_M365_MAIL_CLIENT_SECRET").ok().unwrap_or_default();
            let tenant = std::env::var("STATERA_M365_MAIL_TENANT").ok().unwrap_or_default();
            Some(ResolvedOAuthApp {
                client_id: cid.trim().to_owned(),
                client_secret: sec.trim().to_owned(),
                tenant: sanitize_tenant(&tenant).unwrap_or_else(|_| "common".to_owned()),
                source: "env",
            })
        }
    }
}

/// Detect whether the stored mail vault secret is an `XOAUTH2` bundle or plain password.
#[must_use]
pub fn detect_mail_auth_mode(vault_dir: &Path, company_id: u64, secret_ref: &str) -> &'static str {
    let Ok(raw) = try_resolve_mail_secret(vault_dir, company_id, secret_ref) else { return "password" };
    if serde_json::from_str::<StoredXOAuth2Token>(&raw).is_ok_and(|t| t.statera_auth == "xoauth2") {
        "xoauth2"
    } else {
        "password"
    }
}

/// Resolve a live mail credential, transparently refreshing expiring `XOAUTH2` access tokens.
pub async fn resolve_live_mail_credential(
    vault_dir: &Path,
    company_id: u64,
    secret_ref: &str,
    allow_local: bool,
) -> Result<MailCredential, String> {
    let raw = try_resolve_mail_secret(vault_dir, company_id, secret_ref)
        .map_err(|e| format!("failed decrypting mail vault secret: {e}"))?;
    let Ok(mut tok) = serde_json::from_str::<StoredXOAuth2Token>(&raw) else {
        return Ok(MailCredential::Password(raw));
    };
    if tok.statera_auth != "xoauth2" {
        return Ok(MailCredential::Password(raw));
    }
    let now = Utc::now().timestamp();
    if !tok.access_token.is_empty() && tok.expires_at > now + REFRESH_SKEW_SECS {
        return Ok(MailCredential::XOAuth2(tok.access_token));
    }
    if tok.refresh_token.trim().is_empty() {
        return Err(format!("{} OAuth2 token expired and no refresh_token is stored; reconnect mailbox via Sign in", tok.provider.slug()));
    }
    let app = resolve_oauth_app(vault_dir, company_id, tok.provider)
        .ok_or_else(|| format!("OAuth2 client for '{}' is no longer configured; reconnect mailbox", tok.provider.slug()))?;
    let tenant = if tok.tenant.trim().is_empty() { app.tenant.clone() } else { tok.tenant.clone() };
    let token_url = tok.provider.token_url(&tenant, allow_local);
    let policy = if allow_local { crate::egress::EgressPolicy::ConnectorOrLocal } else { crate::egress::EgressPolicy::PublicHttps };
    let (client, parsed_url) = crate::egress::pqc_client_for_url(&token_url, policy, Duration::from_secs(20)).await?;
    let mut form = vec![
        ("grant_type", "refresh_token".to_owned()),
        ("client_id", app.client_id),
        ("refresh_token", tok.refresh_token.clone()),
    ];
    if !app.client_secret.is_empty() { form.push(("client_secret", app.client_secret)); }
    if tok.provider == MailOAuthProvider::M365 { form.push(("scope", tok.provider.scopes().to_owned())); }
    let resp = client.post(parsed_url).form(&form).send().await
        .map_err(|e| format!("OAuth2 token refresh request failed: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("OAuth2 token refresh rejected (HTTP {}); please re-authorize mailbox", resp.status().as_u16()));
    }
    let j: Value = crate::egress::read_response_json_capped(resp, 128 * 1024, "mail oauth refresh").await?;
    let new_access = j.get("access_token").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty())
        .ok_or_else(|| "OAuth2 token refresh response missing access_token".to_owned())?;
    let expires_in = j.get("expires_in").and_then(Value::as_i64).unwrap_or(3500).clamp(60, 86_400);
    new_access.clone_into(&mut tok.access_token);
    tok.expires_at = Utc::now().timestamp() + expires_in;
    if let Some(rot) = j.get("refresh_token").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()) {
        rot.clone_into(&mut tok.refresh_token);
    }
    let serialized = serde_json::to_string(&tok).map_err(|e| format!("serialize refreshed token failed: {e}"))?;
    save_connector_secret_0600(vault_dir, company_id, MAIL_VAULT_SLUG, &serialized)
        .map_err(|e| format!("failed persisting refreshed OAuth2 token: {e}"))?;
    Ok(MailCredential::XOAuth2(tok.access_token))
}

pub use super::mail_oauth_http::{
    MailOAuthStateStore, api_email_oauth_callback, api_email_oauth_save_app,
    api_email_oauth_start, build_oauth_providers_status,
};
