//! DHH / ONCE / Self-Hosted Suite Connector Contract.
//!
//! Instead of reinventing chat, Kanban, wikis, e-signing, DMS, scheduling, and
//! newsletters inside one bloated monolith, Statera owns the Lean-verified
//! transactional core and connects natively to best-of-breed open-source apps
//! running alongside it on Omarchy Server / ONCE.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConnectorKind {
    /// `basecamp/once-campfire` (MIT) — team chat and live messaging.
    Campfire,
    /// `basecamp/fizzy` — project and task boards.
    Fizzy,
    /// `basecamp/writebook` (MIT) — internal knowledge base and courses.
    Writebook,
    /// `docusealco/docuseal` (AGPL-3.0) — electronic document signing.
    DocuSeal,
    /// `paperless-ngx/paperless-ngx` (GPL-3.0) — document OCR and archiving.
    PaperlessNgx,
    /// `calcom/cal.diy` (MIT) — appointment scheduling.
    CalCom,
    /// `knadh/listmonk` (AGPL-3.0) — newsletter and email campaigns.
    Listmonk,
    /// `dani-garcia/vaultwarden` (AGPL-3.0) — team secrets & passkeys.
    Vaultwarden,
    /// `umami-software/umami` (MIT) — privacy-first web analytics.
    Umami,
}

/// Universal `statera.thread/1` inbound webhook envelope (Grok verified spec).
/// Email is the universal join key across independent self-hosted apps; companions
/// authenticate with HMAC-SHA256 and Statera anchors the event in its `ML-DSA-65` audit chain.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThreadActor {
    #[serde(default)]
    pub email: String,
    #[serde(default)]
    pub external_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThreadTarget {
    pub model: String,
    #[serde(default)]
    pub id: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThreadWebhookEvent {
    pub spec: String,
    pub id: String,
    pub time: String,
    pub source: String,
    #[serde(rename = "type")]
    pub event_type: String,
    pub actor: ThreadActor,
    pub thread: ThreadTarget,
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub data: serde_json::Value,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WebhookOutcome {
    Ingested,
    DuplicateNoop,
    RejectedBadHmac,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProposalStatus {
    Pending,
    Approved,
    Rejected,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConnectorSpec {
    pub kind: ConnectorKind,
    pub replaces_category: String,
    pub upstream_repo: String,
    pub license: String,
    pub base_url: Option<String>,
    pub enabled: bool,
    pub events_subscribed: Vec<String>,
}

/// Default self-hosted companion suite catalog shipped with Statera.
pub fn default_dhh_connector_suite() -> Vec<ConnectorSpec> {
    vec![
        ConnectorSpec {
            kind: ConnectorKind::Campfire,
            replaces_category: "Team chat & live support".to_owned(),
            upstream_repo: "basecamp/once-campfire (Rust port: basecamp/once-campfire-rust)".to_owned(),
            license: "MIT".to_owned(),
            base_url: None,
            enabled: false,
            events_subscribed: vec![
                "ledger.move.posted".to_owned(),
                "agent.approval.requested".to_owned(),
            ],
        },
        ConnectorSpec {
            kind: ConnectorKind::Fizzy,
            replaces_category: "Project boards & tasks".to_owned(),
            upstream_repo: "basecamp/fizzy".to_owned(),
            license: "O'Saasy / source-available".to_owned(),
            base_url: None,
            enabled: false,
            events_subscribed: vec!["commerce.order.confirmed".to_owned()],
        },
        ConnectorSpec {
            kind: ConnectorKind::Writebook,
            replaces_category: "Knowledge base & learning handbooks".to_owned(),
            upstream_repo: "basecamp/writebook".to_owned(),
            license: "MIT".to_owned(),
            base_url: None,
            enabled: false,
            events_subscribed: vec!["company.policy.updated".to_owned()],
        },
        ConnectorSpec {
            kind: ConnectorKind::DocuSeal,
            replaces_category: "Document e-signatures".to_owned(),
            upstream_repo: "docusealco/docuseal".to_owned(),
            license: "AGPL-3.0".to_owned(),
            base_url: None,
            enabled: false,
            events_subscribed: vec![
                "commerce.quote.sent".to_owned(),
                "docuseal.submission.completed".to_owned(),
            ],
        },
        ConnectorSpec {
            kind: ConnectorKind::PaperlessNgx,
            replaces_category: "Document archive & OCR".to_owned(),
            upstream_repo: "paperless-ngx/paperless-ngx".to_owned(),
            license: "GPL-3.0".to_owned(),
            base_url: None,
            enabled: false,
            events_subscribed: vec!["paperless.invoice.ingested".to_owned()],
        },
        ConnectorSpec {
            kind: ConnectorKind::CalCom,
            replaces_category: "Appointment scheduling".to_owned(),
            upstream_repo: "calcom/cal.diy".to_owned(),
            license: "MIT".to_owned(),
            base_url: None,
            enabled: false,
            events_subscribed: vec!["calcom.booking.created".to_owned()],
        },
        ConnectorSpec {
            kind: ConnectorKind::Listmonk,
            replaces_category: "Newsletters & email campaigns".to_owned(),
            upstream_repo: "knadh/listmonk".to_owned(),
            license: "AGPL-3.0".to_owned(),
            base_url: None,
            enabled: false,
            events_subscribed: vec!["partner.contact.created".to_owned()],
        },
        ConnectorSpec {
            kind: ConnectorKind::Vaultwarden,
            replaces_category: "Secrets & webhook HMAC key store".to_owned(),
            upstream_repo: "dani-garcia/vaultwarden".to_owned(),
            license: "AGPL-3.0".to_owned(),
            base_url: None,
            enabled: false,
            events_subscribed: vec![],
        },
        ConnectorSpec {
            kind: ConnectorKind::Umami,
            replaces_category: "Privacy-first web analytics".to_owned(),
            upstream_repo: "umami-software/umami".to_owned(),
            license: "MIT".to_owned(),
            base_url: None,
            enabled: false,
            events_subscribed: vec![],
        },
    ]
}
