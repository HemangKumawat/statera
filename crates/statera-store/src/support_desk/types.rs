//! `SupportDesk` store row types & DTOs.

use serde::{Deserialize, Serialize};
use statera_core::CompanyId;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[expect(clippy::struct_excessive_bools, reason = "widget configuration feature flags DTO")]
pub struct SupportWidgetConfig {
    pub company_id: CompanyId,
    pub company_name: String,
    pub public_key: String,
    pub brand_title: String,
    pub welcome_message: String,
    pub accent_color: String,
    pub theme_mode: String,
    pub position: String,
    pub logo_url: String,
    pub include_paths: Vec<String>,
    pub exclude_paths: Vec<String>,
    pub ai_auto_reply: bool,
    pub booking_actions_enabled: bool,
    pub support_portal_slug: String,
    pub custom_domain: String,
    pub dns_challenge_record: String,
    pub dns_challenge_token: String,
    pub dns_verified: bool,
    pub portal_enabled: bool,
    pub updated_at: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct UpdateWidgetConfigInput {
    pub brand_title: String,
    pub welcome_message: String,
    pub accent_color: String,
    pub theme_mode: String,
    pub position: String,
    #[serde(default)]
    pub logo_url: String,
    #[serde(default)]
    pub include_paths: Vec<String>,
    #[serde(default)]
    pub exclude_paths: Vec<String>,
    #[serde(default = "default_true")]
    pub ai_auto_reply: bool,
    #[serde(default = "default_true")]
    pub booking_actions_enabled: bool,
    #[serde(default)]
    pub custom_domain: String,
    #[serde(default = "default_true")]
    pub portal_enabled: bool,
}

const fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SupportDeflectionMetrics {
    pub total_sessions: u64,
    pub ai_resolved_sessions: u64,
    pub escalated_sessions: u64,
    pub active_sessions: u64,
    pub deflection_rate_bps: u64,
    pub open_tickets: u64,
    pub resolved_tickets: u64,
    pub open_unanswered_questions: u64,
    pub kb_docs_count: u64,
    pub per_resolution_saved_cents: u64,
    pub per_seat_saved_cents: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SupportKbDocRow {
    pub id: u64,
    pub company_id: CompanyId,
    pub source_url: String,
    pub title: String,
    pub body_text: String,
    pub category: String,
    pub source_kind: String,
    pub has_embedding: bool,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SupportUnansweredRow {
    pub id: u64,
    pub company_id: CompanyId,
    pub question_text: String,
    pub session_id: Option<u64>,
    pub hit_count: u64,
    pub status: String,
    pub promoted_doc_id: Option<u64>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SupportSessionRow {
    pub id: u64,
    pub company_id: CompanyId,
    pub session_token: String,
    pub contact_id: Option<u64>,
    pub visitor_name: String,
    pub visitor_email: String,
    pub visitor_phone: String,
    pub page_url: String,
    pub page_title: String,
    pub status: String,
    pub escalated_to_human: bool,
    pub escalation_reason: String,
    pub ai_resolved: bool,
    pub otp_verified_email: String,
    pub otp_verified_until: i64,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SupportMessageRow {
    pub id: u64,
    pub session_id: u64,
    pub sender_role: String,
    pub body: String,
    pub citations_json: String,
    pub action_taken: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SupportTicketRow {
    pub id: u64,
    pub company_id: CompanyId,
    pub ticket_number: String,
    pub session_id: Option<u64>,
    pub contact_id: Option<u64>,
    pub requester_email: String,
    pub requester_name: String,
    pub subject: String,
    pub body: String,
    pub visibility: String,
    pub status: String,
    pub priority: String,
    pub assignee: String,
    pub resolved_by_ai: bool,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SupportTicketReplyRow {
    pub id: u64,
    pub ticket_id: u64,
    pub author_role: String,
    pub author_name: String,
    pub body: String,
    pub created_at: String,
}
