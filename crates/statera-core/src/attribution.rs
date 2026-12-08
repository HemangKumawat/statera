//! Slice S7 First-Party Attribution Vault, DSGVO-Gated Server-Side Conversions (`CAPI` /
//! Google Offline / `GA4`), 6-Channel Omnichannel DND, and Cash ROAS kernel mirroring
//! `proof/AttributionAndCapi.lean` 1-to-1.

use serde::{Deserialize, Serialize};

use crate::growth::DndStatus;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AdDestination {
    MetaCapi,
    GoogleOffline,
    Ga4Measurement,
    CustomAudience,
}

impl AdDestination {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::MetaCapi => "meta_capi",
            Self::GoogleOffline => "google_offline",
            Self::Ga4Measurement => "ga4_measurement",
            Self::CustomAudience => "custom_audience",
        }
    }

    pub fn parse(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "google_offline" | "google" => Self::GoogleOffline,
            "ga4_measurement" | "ga4" => Self::Ga4Measurement,
            "custom_audience" | "audience" => Self::CustomAudience,
            _ => Self::MetaCapi,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CapiDecision {
    Admitted,
    DenyNoConsent,
    DenyGlobalDnd,
    DenyUnHashedPii,
    DenyUnverifiedRevenue,
    DenyUnsignedPqc,
    DuplicateNoop,
}

impl CapiDecision {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Admitted => "admitted",
            Self::DenyNoConsent => "deny_no_consent",
            Self::DenyGlobalDnd => "deny_global_dnd",
            Self::DenyUnHashedPii => "deny_unhashed_pii",
            Self::DenyUnverifiedRevenue => "deny_unverified_revenue",
            Self::DenyUnsignedPqc => "deny_unsigned_pqc",
            Self::DuplicateNoop => "duplicate_noop",
        }
    }
}

/// All 6 verified omnichannel DND surfaces observed across `GoHighLevel` (`Email`, `Sms`, `Call`,
/// `Whatsapp`, `Fb`, `Gmb`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SixChannel {
    Email,
    Sms,
    Call,
    Whatsapp,
    Fb,
    Gmb,
}

impl SixChannel {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Email => "email",
            Self::Sms => "sms",
            Self::Call => "call",
            Self::Whatsapp => "whatsapp",
            Self::Fb => "fb",
            Self::Gmb => "gmb",
        }
    }

    pub fn parse(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "sms" => Self::Sms,
            "call" | "phone" => Self::Call,
            "whatsapp" | "wa" => Self::Whatsapp,
            "fb" | "facebook" | "ig" | "instagram" | "meta" => Self::Fb,
            "gmb" | "gbp" | "google" | "review" => Self::Gmb,
            _ => Self::Email,
        }
    }
}

/// Exact 18-field privacy-safe first-party attribution payload (stores `ip_hash`, never raw IP).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AttributionTouch {
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub campaign: String,
    #[serde(default)]
    pub utm_source: String,
    #[serde(default)]
    pub utm_medium: String,
    #[serde(default)]
    pub utm_content: String,
    #[serde(default)]
    pub referrer: String,
    #[serde(default)]
    pub campaign_id: String,
    #[serde(default)]
    pub fbclid: String,
    #[serde(default)]
    pub gclid: String,
    #[serde(default)]
    pub wbraid: String,
    #[serde(default)]
    pub gbraid: String,
    #[serde(default)]
    pub msclikid: String,
    #[serde(default)]
    pub dclid: String,
    #[serde(default)]
    pub fbc: String,
    #[serde(default)]
    pub fbp: String,
    #[serde(default)]
    pub fb_event_id: String,
    #[serde(default)]
    pub user_agent: String,
    #[serde(default)]
    pub ip_hash: String,
}

impl AttributionTouch {
    /// Best available click identifier for server-side conversion matching.
    pub fn primary_click_id(&self) -> String {
        for candidate in [
            &self.gclid,
            &self.wbraid,
            &self.gbraid,
            &self.fbc,
            &self.fbclid,
            &self.msclikid,
            &self.dclid,
        ] {
            let trimmed = candidate.trim();
            if !trimmed.is_empty() {
                return trimmed.to_owned();
            }
        }
        String::new()
    }
}

/// Mirrors `Statera.AttributionAndCapi.applyTouch`: write-once `first_touch`, always-updating `last_touch`.
pub fn apply_touch<T: Clone>(existing_first: Option<T>, next_touch: T) -> (T, T) {
    match existing_first {
        Some(ft) => (ft, next_touch),
        None => (next_touch.clone(), next_touch),
    }
}

/// Parameters for `evaluate_capi_dispatch` mirroring `Statera.AttributionAndCapi.CapiInput`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "1-to-1 mirror of Statera.AttributionAndCapi.CapiInput in proof/AttributionAndCapi.lean"
)]
pub struct CapiInput {
    pub has_tracking_consent: bool,
    pub global_dnd: bool,
    pub pii_hashed: bool,
    pub event_id_seen: bool,
    pub requires_posted_revenue: bool,
    pub source_posted: bool,
    pub revenue_minor: u64,
    pub pqc_signed: bool,
}

/// Mirrors `Statera.AttributionAndCapi.evaluateCapiDispatch` 1-to-1.
pub fn evaluate_capi_dispatch(inp: CapiInput) -> CapiDecision {
    if inp.event_id_seen {
        CapiDecision::DuplicateNoop
    } else if inp.global_dnd {
        CapiDecision::DenyGlobalDnd
    } else if !inp.has_tracking_consent {
        CapiDecision::DenyNoConsent
    } else if !inp.pii_hashed {
        CapiDecision::DenyUnHashedPii
    } else if inp.requires_posted_revenue && (!inp.source_posted || inp.revenue_minor == 0) {
        CapiDecision::DenyUnverifiedRevenue
    } else if !inp.pqc_signed {
        CapiDecision::DenyUnsignedPqc
    } else {
        CapiDecision::Admitted
    }
}

/// Mirrors `Statera.AttributionAndCapi.canSendInboxReply` 1-to-1 across all 6 channels.
pub fn can_send_inbox_reply(global_dnd: bool, channel_dnd: DndStatus) -> bool {
    !global_dnd && channel_dnd == DndStatus::Inactive
}

/// Mirrors `Statera.AttributionAndCapi.computeRoasBps` (`10_000` = `1.00x`, zero-spend safe).
pub fn compute_roas_bps(posted_revenue_minor: u64, ad_spend_minor: u64) -> u64 {
    if ad_spend_minor == 0 {
        return 0;
    }
    let num = u128::from(posted_revenue_minor).saturating_mul(10_000);
    let den = u128::from(ad_spend_minor);
    u64::try_from(num / den).unwrap_or(u64::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_touch_stays_immutable_while_last_touch_updates() {
        let (f1, l1) = apply_touch(None, "google_ads");
        assert_eq!(f1, "google_ads");
        assert_eq!(l1, "google_ads");
        let (f2, l2) = apply_touch(Some(f1), "meta_retarget");
        assert_eq!(f2, "google_ads");
        assert_eq!(l2, "meta_retarget");
    }

    #[test]
    fn capi_enforces_all_six_proved_guards() {
        let base = CapiInput {
            has_tracking_consent: true,
            global_dnd: false,
            pii_hashed: true,
            event_id_seen: false,
            requires_posted_revenue: true,
            source_posted: true,
            revenue_minor: 150_000,
            pqc_signed: true,
        };
        assert_eq!(evaluate_capi_dispatch(base), CapiDecision::Admitted);
        assert_eq!(
            evaluate_capi_dispatch(CapiInput { event_id_seen: true, ..base }),
            CapiDecision::DuplicateNoop
        );
        assert_eq!(
            evaluate_capi_dispatch(CapiInput { global_dnd: true, ..base }),
            CapiDecision::DenyGlobalDnd
        );
        assert_eq!(
            evaluate_capi_dispatch(CapiInput { has_tracking_consent: false, ..base }),
            CapiDecision::DenyNoConsent
        );
        assert_eq!(
            evaluate_capi_dispatch(CapiInput { pii_hashed: false, ..base }),
            CapiDecision::DenyUnHashedPii
        );
        assert_eq!(
            evaluate_capi_dispatch(CapiInput { source_posted: false, ..base }),
            CapiDecision::DenyUnverifiedRevenue
        );
        assert_eq!(
            evaluate_capi_dispatch(CapiInput { pqc_signed: false, ..base }),
            CapiDecision::DenyUnsignedPqc
        );
    }

    #[test]
    fn roas_and_six_channel_dnd_match_lean_proofs() {
        assert_eq!(compute_roas_bps(500_000, 0), 0);
        assert_eq!(compute_roas_bps(500_000, 100_000), 50_000);
        assert!(can_send_inbox_reply(false, DndStatus::Inactive));
        assert!(!can_send_inbox_reply(true, DndStatus::Inactive));
        assert!(!can_send_inbox_reply(false, DndStatus::Active));
        assert!(!can_send_inbox_reply(false, DndStatus::Permanent));
    }
}
