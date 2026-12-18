//! Data transfer types for the native `meeting-crm` plugin store.

use serde::{Deserialize, Serialize};
use statera_core::CompanyId;

#[derive(Debug, Clone, Deserialize)]
pub struct IngestMeetingInput {
    pub title: String,
    #[serde(default)]
    pub occurred_at: Option<String>,
    #[serde(default = "default_duration")]
    pub duration_mins: u32,
    #[serde(default = "default_source")]
    pub external_source: String,
    #[serde(default)]
    pub external_id: String,
    #[serde(default)]
    pub self_name: String,
    #[serde(default)]
    pub transcript: String,
    #[serde(default)]
    pub summary_override: Option<String>,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub is_private: Option<bool>,
    #[serde(default)]
    pub participant_emails: Vec<(String, String)>,
    #[serde(default)]
    pub has_audio_recording: bool,
    #[serde(default)]
    pub recording_consent_confirmed: bool,
}

const fn default_duration() -> u32 { 30 }
fn default_source() -> String { "manual".to_owned() }

#[derive(Debug, Clone)]
pub struct NewPromiseInput<'a> {
    pub meeting_id: Option<u64>,
    pub contact_id: Option<u64>,
    pub direction: &'a str,
    pub owner_name: &'a str,
    pub text: &'a str,
    pub due_date: &'a str,
}

#[derive(Debug, Clone, Default)]
pub struct UpdatePromisePatch<'a> {
    pub status: Option<&'a str>,
    pub snooze_until: Option<&'a str>,
    pub due_date: Option<&'a str>,
    pub text: Option<&'a str>,
}

#[derive(Debug, Clone, Serialize)]
pub struct MeetingIngestOutcome {
    pub created: bool,
    pub deduplicated: bool,
    pub detail: MeetingDetail,
}

#[derive(Debug, Clone, Serialize)]
pub struct MeetingListItem {
    pub id: u64,
    pub company_id: CompanyId,
    pub title: String,
    pub occurred_at: String,
    pub duration_mins: u32,
    pub external_source: String,
    pub summary: String,
    pub tags: Vec<String>,
    pub is_private: bool,
    pub archived: bool,
    pub recap_sent_at: Option<String>,
    pub overall_score: Option<u8>,
    pub open_promises: u64,
    pub participant_count: u64,
    pub unmatched_speakers: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct MeetingParticipantRow {
    pub id: u64,
    pub meeting_id: u64,
    pub contact_id: Option<u64>,
    pub contact_name: Option<String>,
    pub contact_email: Option<String>,
    pub display_name: String,
    pub email_lower: String,
    pub role: String,
    pub talk_pct: u8,
    pub utterances: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct MeetingPromiseRow {
    pub id: u64,
    pub company_id: CompanyId,
    pub meeting_id: Option<u64>,
    pub meeting_title: Option<String>,
    pub contact_id: Option<u64>,
    pub contact_name: Option<String>,
    pub direction: String,
    pub owner_name: String,
    pub text: String,
    pub status: String,
    pub due_date: String,
    pub snooze_until: String,
    pub days_overdue: i64,
    pub days_open: i64,
    pub created_at: String,
    pub completed_at: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct MeetingScorecardRow {
    pub meeting_id: u64,
    pub overall: u8,
    pub price_discussed: bool,
    pub next_step_locked: bool,
    pub next_step_date: String,
    pub talk_ratio_self_pct: u8,
    pub hesitations: Vec<String>,
    pub coaching: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct MeetingDetail {
    pub id: u64,
    pub company_id: CompanyId,
    pub title: String,
    pub occurred_at: String,
    pub duration_mins: u32,
    pub external_source: String,
    pub external_id: String,
    pub transcript: String,
    pub summary: String,
    pub decisions: Vec<String>,
    pub topics: Vec<String>,
    pub tags: Vec<String>,
    pub is_private: bool,
    pub archived: bool,
    pub recap_sent_at: Option<String>,
    pub recording_consent_confirmed: bool,
    pub recording_consent_at: Option<String>,
    pub participants: Vec<MeetingParticipantRow>,
    pub promises: Vec<MeetingPromiseRow>,
    pub scorecard: Option<MeetingScorecardRow>,
}

#[derive(Debug, Clone, Serialize)]
pub struct RecapSettingsRow {
    pub company_id: CompanyId,
    pub review_mode: bool,
    pub client_sending: bool,
    pub sender_name: String,
    pub template_text: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct DailyBriefPayload {
    pub today_iso: String,
    pub overdue_i_owe: Vec<MeetingPromiseRow>,
    pub waiting_they_owe: Vec<MeetingPromiseRow>,
    pub todays_meetings: Vec<MeetingListItem>,
    pub due_today_promises: Vec<MeetingPromiseRow>,
    pub open_deals_count: u64,
    pub open_deals_value_minor: u64,
    pub private_excluded_count: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct WeeklyDigestPayload {
    pub window_days: u32,
    pub meetings_held: u64,
    pub avg_scorecard: f64,
    pub promises_completed_7d: u64,
    pub open_i_owe: u64,
    pub open_they_owe: u64,
    pub unmatched_speakers_total: u64,
    pub top_topics: Vec<String>,
    pub recent_decisions: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct MeetingAskHit {
    pub meeting_id: u64,
    pub meeting_title: String,
    pub occurred_at: String,
    pub chunk_index: u32,
    pub snippet: String,
    pub score: f64,
}

#[derive(Debug, Clone, Serialize)]
pub struct IntroHopResolved {
    pub from_contact_id: u64,
    pub from_name: String,
    pub to_contact_id: u64,
    pub to_name: String,
    pub strength: f64,
    pub shared_meetings: u32,
    pub sample_meeting_title: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct IntroPathResolved {
    pub from_contact_id: u64,
    pub from_name: String,
    pub to_contact_id: u64,
    pub to_name: String,
    pub total_warmth: f64,
    pub hops: Vec<IntroHopResolved>,
}
