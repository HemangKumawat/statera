//! Phase 4 `GoHighLevel` Complete Growth & Agency Parity Kernel (`#1–#36` + `O8`):
//! - Mirrors `MultiTenantSnapshotIsolation.lean`, `BegIvDsgvoShredding.lean`, `FintsEbicsIdempotency.lean`
//! - Exact Closed Workflow Partition: `58` Typed Rust Triggers + `9` Ring-3 + `1` Refused (`68/68`),
//!   and `77` Typed Rust Actions + `6` Ring-3/WASM + `4` Refused (`87/87`)
//! - Adversarial GHL normalizers (E.164 German phone, strict integer money without binary float
//!   drift, mixed-case DND key resolution, `msclikid` preservation)
//! - Universal `Domain` AST evaluator powering Live Smart Lists and `/json/2/` queries.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::MinorUnits;

// ── 1. Mirrors of Phase 4 Lean 4 Modules ────────────────────────────────────

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgencySnapshotOutcome {
    Applied,
    RejectedUnsigned,
    RejectedContainsTenantData,
    RejectedStaleVersion,
}

impl AgencySnapshotOutcome {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Applied => "applied",
            Self::RejectedUnsigned => "rejected_unsigned",
            Self::RejectedContainsTenantData => "rejected_contains_tenant_data",
            Self::RejectedStaleVersion => "rejected_stale_version",
        }
    }
}

pub const fn evaluate_agency_snapshot(
    dest_version: u64,
    expected_base_version: u64,
    signature_valid_ml_dsa_65: bool,
    contains_only_templates: bool,
    explicit_override: bool,
) -> AgencySnapshotOutcome {
    if !signature_valid_ml_dsa_65 {
        AgencySnapshotOutcome::RejectedUnsigned
    } else if !contains_only_templates {
        AgencySnapshotOutcome::RejectedContainsTenantData
    } else if !explicit_override && dest_version > expected_base_version {
        AgencySnapshotOutcome::RejectedStaleVersion
    } else {
        AgencySnapshotOutcome::Applied
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RetentionClass {
    Books10y,
    Voucher8yBegIv,
    Letter6y,
    General2y,
}

pub const fn retention_years(c: RetentionClass) -> u64 {
    match c {
        RetentionClass::Books10y => 10,
        RetentionClass::Voucher8yBegIv => 8,
        RetentionClass::Letter6y => 6,
        RetentionClass::General2y => 2,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErasureOutcome {
    HardDeleted,
    CryptoShreddedPiiOnly,
    BlockedActiveRetention,
}

impl ErasureOutcome {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::HardDeleted => "hard_deleted",
            Self::CryptoShreddedPiiOnly => "crypto_shredded",
            Self::BlockedActiveRetention => "blocked_active_retention",
        }
    }
}

pub const fn evaluate_hard_delete(class: RetentionClass, age_years: u64) -> ErasureOutcome {
    if age_years >= retention_years(class) {
        ErasureOutcome::HardDeleted
    } else {
        ErasureOutcome::BlockedActiveRetention
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BankLineStatus {
    Booked,
    Pending,
    Info,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BankAdmitOutcome {
    Admitted,
    SkippedNotBooked,
    DuplicateNoop,
    RejectedZeroAmount,
}

impl BankAdmitOutcome {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Admitted => "admitted",
            Self::SkippedNotBooked => "skipped_not_booked",
            Self::DuplicateNoop => "duplicate_noop",
            Self::RejectedZeroAmount => "rejected_zero_amount",
        }
    }
}

pub const fn evaluate_bank_line_admit(
    status: BankLineStatus,
    already_seen: bool,
    amount_minor: MinorUnits,
) -> BankAdmitOutcome {
    if !matches!(status, BankLineStatus::Booked) {
        BankAdmitOutcome::SkippedNotBooked
    } else if amount_minor == 0 {
        BankAdmitOutcome::RejectedZeroAmount
    } else if already_seen {
        BankAdmitOutcome::DuplicateNoop
    } else {
        BankAdmitOutcome::Admitted
    }
}

// ── 2. Exact Closed Workflow Partition: 58 Triggers & 77 Actions ────────────

/// All `58` typed Rust workflow triggers named in Roadmap § 3.2 (zero overlap).
pub const ALL_58_TRIGGERS: [&str; 58] = [
    // Contact (10)
    "contact_created", "contact_changed", "contact_tag_added", "contact_tag_removed",
    "contact_dnd_updated", "contact_birthday", "contact_custom_date", "contact_note_added",
    "contact_task_added", "contact_score_changed",
    // Comms / Social (12)
    "customer_replied", "email_event", "call_status", "ivr_digit_pressed",
    "fb_lead_form", "ig_lead_form", "tiktok_lead_form", "linkedin_lead_form",
    "fb_comment", "ig_comment", "gbp_message", "chat_widget_message",
    // Forms / Tracking (6)
    "form_submitted", "survey_submitted", "quiz_submitted", "trigger_link_clicked",
    "video_tracking_pct", "phone_validation_result",
    // Calendars (4)
    "appointment_status_changed", "appointment_booked", "service_booking_created",
    "appointment_reminder_offset",
    // Pipelines (5)
    "opportunity_created", "opportunity_changed", "opportunity_status_changed",
    "opportunity_stage_changed", "opportunity_stale",
    // Payments / Docs / eComm (12)
    "invoice_event", "estimate_event", "document_sign_event", "order_form_submitted",
    "order_placed", "payment_received", "subscription_event", "shopify_order",
    "woocommerce_order", "coupon_redeemed", "text2pay_completed", "stripe_charge_event",
    // Reputation (2)
    "new_review_received", "review_rating_threshold",
    // Affiliates / Objects (5)
    "affiliate_enrolled", "affiliate_lead_created", "affiliate_sale_recorded",
    "custom_object_crud", "record_association_changed",
    // Dev (2)
    "inbound_webhook", "scheduled_cron",
];

/// `9` Ring-3 delegated triggers (`Writebook`/`Campfire`) + `1` refused = `68/68`.
pub const RING3_9_TRIGGERS: [&str; 9] = [
    "course_signup_access", "course_login", "course_lesson_completed",
    "course_product_completed", "course_quiz_submitted", "course_certificate_issued",
    "community_group_joined_left", "community_post_created", "community_comment_created",
];
pub const REFUSED_1_TRIGGER: [&str; 1] = ["marketplace_app_custom_trigger"];

/// All `77` typed Rust workflow actions named in Roadmap § 3.2 (zero overlap).
pub const ALL_77_ACTIONS: [&str; 77] = [
    // Messaging (12)
    "send_email", "send_sms", "send_whatsapp", "internal_notify",
    "send_review_request", "outbound_call", "send_fb_messenger", "send_ig_dm",
    "send_gbp_message", "send_livechat_reply", "reply_social_comment", "create_manual_action",
    // CRM (16)
    "create_contact", "update_contact", "find_contact", "delete_contact",
    "add_remove_tag", "add_remove_follower", "assign_unassign_user", "add_contact_note",
    "create_contact_task", "set_contact_dnd", "update_lead_score", "copy_to_subaccount",
    "upsert_custom_object", "manage_association", "upsert_business_record", "update_custom_value",
    // Pipelines (4)
    "upsert_opportunity", "remove_opportunity", "move_opportunity_stage", "update_opportunity_status_value",
    // Calendars (4)
    "update_appointment_status", "book_appointment", "reschedule_cancel_appointment", "send_calendar_reminder",
    // Flow / Transforms (13)
    "flow_wait", "flow_if_else", "flow_ab_split", "flow_drip",
    "flow_goto_bounded", "flow_goal_event", "add_remove_workflow", "transform_math",
    "transform_date", "transform_text", "transform_number", "transform_array",
    "set_event_start_date",
    // IVR / Telephony (6)
    "ivr_gather_input", "ivr_say_play", "ivr_connect_call", "ivr_record_voicemail",
    "ivr_end_call", "validate_phone_e164",
    // Ads (5)
    "ads_meta_capi", "ads_meta_custom_audience", "ads_google_offline_conversion",
    "ads_google_customer_match", "ads_tiktok_events",
    // Payments / Docs (8)
    "send_invoice", "send_estimate", "send_document_esign", "stripe_one_time_charge",
    "create_payment_link", "record_manual_payment", "apply_coupon_code", "manage_subscription",
    // Affiliates / Portal (4)
    "add_to_affiliate_manager", "update_affiliate_commission", "grant_client_portal_access", "generate_magic_link",
    // AI / Webhooks (5)
    "ai_workflow_gpt", "ai_conversation_bot", "ai_voice_receptionist", "ai_reviews_responder",
    "outbound_webhook_post",
];

/// `6` Ring-3/WASM delegated actions + `4` refused (`§ 7 UWG` / security) = `87/87`.
pub const RING3_6_ACTIONS: [&str; 6] = [
    "writebook_course_access", "writebook_certificate", "campfire_community_access",
    "campfire_slack_webhook", "wasm_google_sheets_sync", "wasm_airtable_notion_qb_sync",
];
pub const REFUSED_4_ACTIONS: [&str; 4] = [
    "voicemail_drop_ringless",
    "custom_code_js_python",
    "marketplace_app_custom_action",
    "eliza_agent_platform_action",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WorkflowActionVerdict {
    ExecutedTyped,
    DelegatedRing3Wasm,
    BlockedDndImmediateHalt,
    StoppedLoopBudget,
    RefusedIllegalOrBanned,
    UnknownAction,
}

pub fn evaluate_typed_workflow_action(
    action_id: &str,
    contact_dnd: bool,
    visits: u64,
    max_visits: u64,
) -> WorkflowActionVerdict {
    if REFUSED_4_ACTIONS.contains(&action_id) {
        return WorkflowActionVerdict::RefusedIllegalOrBanned;
    }
    if contact_dnd {
        return WorkflowActionVerdict::BlockedDndImmediateHalt;
    }
    if max_visits == 0 || visits >= max_visits {
        return WorkflowActionVerdict::StoppedLoopBudget;
    }
    if ALL_77_ACTIONS.contains(&action_id) {
        WorkflowActionVerdict::ExecutedTyped
    } else if RING3_6_ACTIONS.contains(&action_id) {
        WorkflowActionVerdict::DelegatedRing3Wasm
    } else {
        WorkflowActionVerdict::UnknownAction
    }
}

pub fn is_valid_typed_trigger(trigger_id: &str) -> bool {
    ALL_58_TRIGGERS.contains(&trigger_id)
}

// ── 3. Adversarial GHL Input Normalizers ────────────────────────────────────

/// Strictly normalize phone numbers to canonical `E.164` (`+49...` for German local `0...`).
pub fn normalize_phone_e164(raw: &str, default_cc: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let has_plus = trimmed.starts_with('+');
    let digits: String = trimmed.chars().filter(char::is_ascii_digit).collect();
    if digits.is_empty() {
        return String::new();
    }
    if has_plus {
        format!("+{digits}")
    } else if let Some(rest) = digits.strip_prefix("00") {
        format!("+{rest}")
    } else if let Some(local) = digits.strip_prefix('0') {
        let cc = default_cc.trim_start_matches('+');
        format!("+{cc}{local}")
    } else {
        format!("+{digits}")
    }
}

/// Parse an arbitrary JSON value (including GHL currency-less floats like `10.5`) into exact
/// integer minor units + mandatory currency code, guaranteeing zero floating-point GL drift.
pub fn parse_money_minor_strict(val: &Value, default_currency: &str) -> (MinorUnits, String) {
    let raw_str = match val {
        Value::Number(n) => n.to_string(),
        Value::String(s) => s.trim().replace(',', "."),
        _ => return (0, default_currency.to_owned()),
    };
    let clean = raw_str.trim().trim_start_matches('+');
    if clean.starts_with('-') || clean.is_empty() {
        return (0, default_currency.to_owned());
    }
    let minor = if let Some((whole_s, frac_s)) = clean.split_once('.') {
        let whole = whole_s.parse::<u64>().unwrap_or(0);
        let mut frac_digits: String = frac_s.chars().filter(char::is_ascii_digit).take(2).collect();
        while frac_digits.len() < 2 {
            frac_digits.push('0');
        }
        let cents = frac_digits.parse::<u64>().unwrap_or(0);
        whole.saturating_mul(100).saturating_add(cents)
    } else {
        clean.parse::<u64>().unwrap_or(0).saturating_mul(100)
    };
    (minor, default_currency.to_owned())
}

/// Map mixed-case GHL DND channel names (`Email`, `whatsApp`, `SMS`, `Call`) canonically.
pub fn normalize_ghl_dnd_channel(key: &str) -> Option<&'static str> {
    match key.trim().to_ascii_lowercase().as_str() {
        "email" => Some("email"),
        "sms" | "text" | "call" | "phone" => Some("sms"),
        "whatsapp" | "wa" => Some("whatsapp"),
        _ => None,
    }
}

// ── 4. Universal `Domain` AST Evaluator (Smart Lists & `/json/2/`) ──────────

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum DomainAst {
    Leaf { field: String, cmp: String, value: Value },
    And { items: Vec<DomainAst> },
    Or { items: Vec<DomainAst> },
    Not { item: Box<DomainAst> },
}

pub fn eval_domain_ast(ast: &DomainAst, record: &Value) -> bool {
    match ast {
        DomainAst::And { items } => items.iter().all(|c| eval_domain_ast(c, record)),
        DomainAst::Or { items } => items.iter().any(|c| eval_domain_ast(c, record)),
        DomainAst::Not { item } => !eval_domain_ast(item, record),
        DomainAst::Leaf { field, cmp, value } => {
            let actual = record.get(field).unwrap_or(&Value::Null);
            match cmp.as_str() {
                "=" | "==" | "eq" => actual == value,
                "!=" | "neq" => actual != value,
                ">" | "gt" => actual.as_i64().zip(value.as_i64()).is_some_and(|(a, b)| a > b),
                ">=" | "gte" => actual.as_i64().zip(value.as_i64()).is_some_and(|(a, b)| a >= b),
                "<" | "lt" => actual.as_i64().zip(value.as_i64()).is_some_and(|(a, b)| a < b),
                "<=" | "lte" => actual.as_i64().zip(value.as_i64()).is_some_and(|(a, b)| a <= b),
                "ilike" | "contains" => {
                    let needle = value.as_str().unwrap_or("").to_ascii_lowercase();
                    actual
                        .as_str()
                        .is_some_and(|s| s.to_ascii_lowercase().contains(&needle))
                }
                "in" => value.as_array().is_some_and(|arr| arr.contains(actual)),
                _ => false,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn phase4_partition_normalizers_and_domain_ast() {
        assert_eq!(ALL_58_TRIGGERS.len(), 58);
        assert_eq!(RING3_9_TRIGGERS.len(), 9);
        assert_eq!(REFUSED_1_TRIGGER.len(), 1);
        assert_eq!(ALL_77_ACTIONS.len(), 77);
        assert_eq!(RING3_6_ACTIONS.len(), 6);
        assert_eq!(REFUSED_4_ACTIONS.len(), 4);

        for t in ALL_58_TRIGGERS {
            assert!(is_valid_typed_trigger(t));
        }
        for a in ALL_77_ACTIONS {
            assert_eq!(evaluate_typed_workflow_action(a, false, 0, 5), WorkflowActionVerdict::ExecutedTyped);
            assert_eq!(evaluate_typed_workflow_action(a, true, 0, 5), WorkflowActionVerdict::BlockedDndImmediateHalt);
            assert_eq!(evaluate_typed_workflow_action(a, false, 5, 5), WorkflowActionVerdict::StoppedLoopBudget);
        }
        for banned in REFUSED_4_ACTIONS {
            assert_eq!(evaluate_typed_workflow_action(banned, false, 0, 5), WorkflowActionVerdict::RefusedIllegalOrBanned);
        }

        assert_eq!(normalize_phone_e164("0151 2345-6789", "49"), "+4915123456789");
        assert_eq!(normalize_phone_e164("0049 30 98765", "49"), "+493098765");
        assert_eq!(parse_money_minor_strict(&json!(10.5), "EUR"), (1_050, "EUR".to_owned()));
        assert_eq!(normalize_ghl_dnd_channel("whatsApp"), Some("whatsapp"));
        assert_eq!(normalize_ghl_dnd_channel("Email"), Some("email"));

        let dom = DomainAst::And {
            items: vec![
                DomainAst::Leaf { field: "lead_score".to_owned(), cmp: ">=".to_owned(), value: json!(70) },
                DomainAst::Leaf { field: "email".to_owned(), cmp: "ilike".to_owned(), value: json!("@seeblick") },
            ],
        };
        assert!(eval_domain_ast(&dom, &json!({ "lead_score": 85, "email": "anna@seeblick.de" })));
        assert!(!eval_domain_ast(&dom, &json!({ "lead_score": 40, "email": "anna@seeblick.de" })));
    }
}
