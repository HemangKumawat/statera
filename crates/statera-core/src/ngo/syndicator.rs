//! Cross-industry Krishi-derived moats & Andreas's Social Syndicator (`#![forbid(unsafe_code)]`):
//! - Multi-channel event/venue promo broadcast, bilingual DE/EN gate, community group anti-spam relay
//!   & cover banner freshness (mirrors `proof/NgoOperations.lean` 1-to-1)
//! - Umlaut-aware German contact deduplication (`ä→ae, ö→oe, ü→ue, ß→ss`)
//! - Google/Meta Ad Grants & venue campaign pacing + 14-day learning-phase protection
//! - Outage-only field-device heartbeat watchdog (routers, sensors, POS, center/venue hardware)

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SocialDispatchOutcome {
    AutoPublishApi,
    PingOwnerWithReadyKit,
    PingOwnerForManualPost,
    DenyMissingAssetOrLink,
    DenyMissingBilingual,
}

/// Mirror of `Statera.NgoOperations.evalSocialChannelDispatch`.
#[must_use]
#[expect(
    clippy::fn_params_excessive_bools,
    reason = "1-to-1 mirror of Statera.NgoOperations.evalSocialChannelDispatch"
)]
pub const fn eval_social_channel_dispatch(
    channel_approved: bool,
    require_bilingual: bool,
    bilingual_ready: bool,
    has_visual_and_link: bool,
    api_supported: bool,
) -> SocialDispatchOutcome {
    if !has_visual_and_link {
        SocialDispatchOutcome::DenyMissingAssetOrLink
    } else if require_bilingual && !bilingual_ready {
        SocialDispatchOutcome::DenyMissingBilingual
    } else if !channel_approved {
        SocialDispatchOutcome::PingOwnerForManualPost
    } else if api_supported {
        SocialDispatchOutcome::AutoPublishApi
    } else {
        SocialDispatchOutcome::PingOwnerWithReadyKit
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GroupShareOutcome {
    AllowShare,
    DenyGroupInactive,
    DenyNotPermitted,
    DenyDuplicateEvent,
    DenyCooldownActive,
}

/// Mirror of `Statera.NgoOperations.evalGroupShareGuard`.
#[must_use]
pub const fn eval_group_share_guard(
    group_active: bool,
    permitted: bool,
    already_shared: bool,
    days_since_last_share: u64,
    min_cooldown_days: u64,
) -> GroupShareOutcome {
    if !group_active {
        GroupShareOutcome::DenyGroupInactive
    } else if !permitted {
        GroupShareOutcome::DenyNotPermitted
    } else if already_shared {
        GroupShareOutcome::DenyDuplicateEvent
    } else if days_since_last_share < min_cooldown_days {
        GroupShareOutcome::DenyCooldownActive
    } else {
        GroupShareOutcome::AllowShare
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BannerFreshnessOutcome {
    Current,
    StaleNeedsSwap,
}

/// Mirror of `Statera.NgoOperations.evalBannerFreshness`.
#[must_use]
pub const fn eval_banner_freshness(
    event_end_day: u64,
    current_day: u64,
) -> BannerFreshnessOutcome {
    if current_day > event_end_day {
        BannerFreshnessOutcome::StaleNeedsSwap
    } else {
        BannerFreshnessOutcome::Current
    }
}

/// Umlaut-aware German name normalizer (`ä→ae, ö→oe, ü→ue, ß→ss`) for chapter/donor/guest deduplication.
#[must_use]
pub fn normalize_german_name(input: &str) -> String {
    let mut out = String::with_capacity(input.len() + 8);
    let mut prev_space = true;
    for ch in input.trim().chars() {
        match ch {
            'ä' | 'Ä' => {
                out.push_str("ae");
                prev_space = false;
            }
            'ö' | 'Ö' => {
                out.push_str("oe");
                prev_space = false;
            }
            'ü' | 'Ü' => {
                out.push_str("ue");
                prev_space = false;
            }
            'ß' | 'ẞ' => {
                out.push_str("ss");
                prev_space = false;
            }
            c if c.is_alphanumeric() => {
                for lc in c.to_lowercase() {
                    out.push(lc);
                }
                prev_space = false;
            }
            _ => {
                if !prev_space {
                    out.push(' ');
                    prev_space = true;
                }
            }
        }
    }
    out.trim().to_owned()
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AdGrantsPacing {
    pub monthly_budget_cents: u64,
    pub spent_cents: u64,
    pub expected_spent_cents: u64,
    pub utilization_pct: u64,
    pub pacing_status: &'static str,
    pub learning_guard_active: bool,
}

/// Google Ad Grants (`$10k` / `$40k`) & commercial venue campaign monthly utilization + 14d learning guard.
#[must_use]
pub const fn compute_ad_grants_pacing(
    monthly_budget_cents: u64,
    spent_cents: u64,
    day_of_month: u64,
    days_in_month: u64,
    campaign_age_days: u64,
) -> AdGrantsPacing {
    let denom_days = if days_in_month == 0 { 30 } else { days_in_month };
    let clamped_day = if day_of_month == 0 {
        1
    } else if day_of_month > denom_days {
        denom_days
    } else {
        day_of_month
    };
    let expected = monthly_budget_cents.saturating_mul(clamped_day) / denom_days;
    let util_pct = match spent_cents.saturating_mul(100).checked_div(monthly_budget_cents) {
        Some(v) => v,
        None => 0,
    };
    let learning_guard = campaign_age_days < 14;
    let pacing_status = if learning_guard {
        "learning_hold"
    } else if spent_cents.saturating_mul(10) < expected.saturating_mul(7) {
        "under_pacing"
    } else if spent_cents.saturating_mul(10) > expected.saturating_mul(12) {
        "over_pacing"
    } else {
        "on_track"
    };
    AdGrantsPacing {
        monthly_budget_cents,
        spent_cents,
        expected_spent_cents: expected,
        utilization_pct: util_pct,
        pacing_status,
        learning_guard_active: learning_guard,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FieldDeviceHealth {
    Healthy,
    OutageAlert,
}

/// Outage-only heartbeat evaluator for venue/center devices (routers, TSE, Arti/Naada, dining air monitors).
#[must_use]
pub const fn eval_field_device_health(
    last_heartbeat_epoch_secs: u64,
    now_epoch_secs: u64,
    stale_threshold_secs: u64,
) -> FieldDeviceHealth {
    if now_epoch_secs.saturating_sub(last_heartbeat_epoch_secs) > stale_threshold_secs {
        FieldDeviceHealth::OutageAlert
    } else {
        FieldDeviceHealth::Healthy
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ngo::*;

    #[test]
    fn lean_mirrored_ngo_invariants_hold() {
        assert_eq!(
            check_sphere_spend(true, NgoSphere::Ideell, NgoSphere::Wirtschaftlich, 100_000, 0, 500),
            FundSpendOutcome::DenyWrongSphere
        );
        assert_eq!(
            check_sphere_spend(true, NgoSphere::Ideell, NgoSphere::Ideell, 10_000, 9_500, 600),
            FundSpendOutcome::DenyBudgetExceeded
        );
        assert_eq!(
            eval_donation_receipt(NgoSphere::Wirtschaftlich, 5_000),
            DonationReceiptKind::DenyCommercialSphere
        );
        assert_eq!(
            eval_donation_receipt(NgoSphere::Ideell, 30_000),
            DonationReceiptKind::SimplifiedProof
        );
        assert_eq!(
            eval_donation_receipt(NgoSphere::Ideell, 30_001),
            DonationReceiptKind::Formal10bReceipt
        );
        assert_eq!(
            check_stipend_cap(StipendKind::Ehrenamt26a, 80_000, 4_001),
            StipendOutcome::DenyCapExceeded
        );
        assert_eq!(
            check_stipend_cap(StipendKind::Uebungsleiter26, 290_000, 10_000),
            StipendOutcome::Allow
        );
        assert_eq!(
            eval_zpp_packet(true, true, 19_500, 7, 10),
            ZppPacketOutcome::DenyUnder80PctAttendance
        );
        assert_eq!(
            eval_zpp_packet(true, true, 19_500, 8, 10),
            ZppPacketOutcome::Issue
        );
        assert_eq!(
            eval_content_hash_approval(true, "abc", "def", 100, 500),
            ApprovalPublishOutcome::DenyHashMismatch
        );
        assert!(!allow_quote_publish(QuoteVerifyStatus::NearMatchRequote));
        assert!(allow_quote_publish(QuoteVerifyStatus::Present));
        assert_eq!(
            eval_aeo_publish(true, true, false),
            AeoPublishOutcome::HoldMissingHelpline
        );
        assert_eq!(
            eval_watch_alert(WatchAlertKind::UrgentAlert, 0, 359, true),
            WatchAlertOutcome::SuppressCooldown
        );
        assert_eq!(
            eval_lineage_report(5, 1),
            LineageReportOutcome::RefuseUngrounded
        );
        assert_eq!(
            eval_social_channel_dispatch(true, true, false, true, true),
            SocialDispatchOutcome::DenyMissingBilingual
        );
        assert_eq!(
            eval_social_channel_dispatch(true, true, true, true, false),
            SocialDispatchOutcome::PingOwnerWithReadyKit
        );
        assert_eq!(
            eval_social_channel_dispatch(true, true, true, true, true),
            SocialDispatchOutcome::AutoPublishApi
        );
        assert_eq!(
            eval_group_share_guard(true, true, false, 3, 7),
            GroupShareOutcome::DenyCooldownActive
        );
        assert_eq!(
            eval_group_share_guard(true, true, true, 30, 7),
            GroupShareOutcome::DenyDuplicateEvent
        );
        assert_eq!(
            eval_banner_freshness(20_260_115, 20_261_212),
            BannerFreshnessOutcome::StaleNeedsSwap
        );
        assert_eq!(
            normalize_german_name("Andreas Förster-Weiß"),
            "andreas foerster weiss"
        );
        assert!(detect_clinical_mental_health_trigger(
            "Hilfe bei Depression und Panikattacke"
        ));
    }
}
