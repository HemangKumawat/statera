//! Native Delivery Platform Aggregator Kernel (`Lieferando`, `Wolt`, `Uber Eats`,
//! `Glovo`, `Bolt Food`, `Deliveroo`, `DoorDash`, `Direct €0`).
//!
//! 1-to-1 Rust mirror of `proof/DeliveryAggregators.lean` (12 kernel-checked theorems).

pub mod adapters;
pub mod drivers;
pub mod outbound;

use serde::{Deserialize, Serialize};

use crate::MinorUnits;

pub use adapters::{
    MenuSyncItemInput, NormalizedDeliveryItem, NormalizedDeliveryOrder, normalize_delivery_payload,
};
pub use drivers::{BUILTIN_DELIVERY_DRIVERS, DeliveryDriverSpec, sample_native_webhook_payload};
pub use outbound::{
    build_native_availability_payload, build_native_menu_push_payload,
    build_native_order_callback, build_native_pause_payload,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DeliveryPlatform {
    Lieferando,
    Wolt,
    UberEats,
    Glovo,
    BoltFood,
    Deliveroo,
    DoorDash,
    Foodora,
    DishOrder,
    DirectWebshop,
    CustomWebhook,
}

impl DeliveryPlatform {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Lieferando => "lieferando",
            Self::Wolt => "wolt",
            Self::UberEats => "ubereats",
            Self::Glovo => "glovo",
            Self::BoltFood => "boltfood",
            Self::Deliveroo => "deliveroo",
            Self::DoorDash => "doordash",
            Self::Foodora => "foodora",
            Self::DishOrder => "dish",
            Self::DirectWebshop => "direct",
            Self::CustomWebhook => "custom",
        }
    }

    #[must_use]
    pub fn parse_slug(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "lieferando" | "jet" | "justeat" | "takeaway" => Some(Self::Lieferando),
            "wolt" => Some(Self::Wolt),
            "ubereats" | "uber_eats" | "uber-eats" => Some(Self::UberEats),
            "glovo" => Some(Self::Glovo),
            "boltfood" | "bolt_food" | "bolt-food" => Some(Self::BoltFood),
            "deliveroo" => Some(Self::Deliveroo),
            "doordash" | "door_dash" => Some(Self::DoorDash),
            "foodora" | "deliveryhero" => Some(Self::Foodora),
            "dish" | "dish_order" | "metro_dish" => Some(Self::DishOrder),
            "direct" | "direct_webshop" | "webshop" => Some(Self::DirectWebshop),
            "custom" | "custom_webhook" => Some(Self::CustomWebhook),
            _ => None,
        }
    }

    #[must_use]
    pub const fn display_name(self) -> &'static str {
        match self {
            Self::Lieferando => "Lieferando (JET Connect)",
            Self::Wolt => "Wolt",
            Self::UberEats => "Uber Eats",
            Self::Glovo => "Glovo",
            Self::BoltFood => "Bolt Food",
            Self::Deliveroo => "Deliveroo",
            Self::DoorDash => "DoorDash",
            Self::Foodora => "Foodora",
            Self::DishOrder => "DISH Order (Metro)",
            Self::DirectWebshop => "Direct Webshop (€0 Fee)",
            Self::CustomWebhook => "Custom Delivery Webhook",
        }
    }

    #[must_use]
    pub const fn default_clearing_account(self) -> &'static str {
        match self {
            Self::DirectWebshop => "1360",
            Self::Lieferando => "1361",
            Self::Wolt => "1362",
            Self::UberEats => "1363",
            Self::Glovo => "1364",
            Self::BoltFood => "1365",
            Self::Deliveroo => "1366",
            Self::DoorDash => "1367",
            Self::Foodora | Self::DishOrder => "1368",
            Self::CustomWebhook => "1369",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CommissionTaxRegime {
    DeVat19,
    EuReverseCharge13b,
    DirectZero,
}

impl CommissionTaxRegime {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::DeVat19 => "de_vat_19",
            Self::EuReverseCharge13b => "eu_reverse_charge_13b",
            Self::DirectZero => "direct_zero",
        }
    }

    #[must_use]
    pub fn parse_str(s: &str) -> Self {
        Self::parse_str_strict(s).unwrap_or(Self::EuReverseCharge13b)
    }

    #[must_use]
    pub fn parse_str_strict(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "de_vat_19" | "de" => Some(Self::DeVat19),
            "eu_reverse_charge_13b" | "eu_13b" | "reverse_charge" => Some(Self::EuReverseCharge13b),
            "direct_zero" | "direct" | "zero" => Some(Self::DirectZero),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DeliveryFulfillment {
    PlatformCourier,
    OwnDriver,
    Pickup,
}

impl DeliveryFulfillment {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::PlatformCourier => "platform_courier",
            Self::OwnDriver => "own_driver",
            Self::Pickup => "pickup",
        }
    }

    #[must_use]
    pub fn parse_str(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "own_driver" | "delivery-by-merchant" | "delivery_by_restaurant" => Self::OwnDriver,
            "pickup" | "takeaway" | "collection-by-customer" | "pick_up" => Self::Pickup,
            _ => Self::PlatformCourier,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DeliveryStatus {
    Incoming,
    Accepted,
    Preparing,
    ReadyForPickup,
    PickedUp,
    Delivered,
    Rejected,
    Cancelled,
}

impl DeliveryStatus {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Incoming => "incoming",
            Self::Accepted => "accepted",
            Self::Preparing => "preparing",
            Self::ReadyForPickup => "ready_for_pickup",
            Self::PickedUp => "picked_up",
            Self::Delivered => "delivered",
            Self::Rejected => "rejected",
            Self::Cancelled => "cancelled",
        }
    }

    #[must_use]
    pub fn parse_str(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "incoming" => Some(Self::Incoming),
            "accepted" => Some(Self::Accepted),
            "preparing" => Some(Self::Preparing),
            "ready_for_pickup" | "ready" => Some(Self::ReadyForPickup),
            "picked_up" => Some(Self::PickedUp),
            "delivered" | "completed" => Some(Self::Delivered),
            "rejected" | "reject" => Some(Self::Rejected),
            "cancelled" | "canceled" | "cancel" => Some(Self::Cancelled),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WebhookOutcome {
    Accepted,
    RejectedBadSignature,
    RejectedChannelDisabled,
    DuplicateNoop,
}

/// 1-to-1 mirror of `Statera.DeliveryAggregators.evaluateDeliveryWebhook`.
#[must_use]
pub const fn evaluate_delivery_webhook(
    channel_enabled: bool,
    signature_valid: bool,
    already_seen: bool,
) -> WebhookOutcome {
    if !channel_enabled {
        WebhookOutcome::RejectedChannelDisabled
    } else if !signature_valid {
        WebhookOutcome::RejectedBadSignature
    } else if already_seen {
        WebhookOutcome::DuplicateNoop
    } else {
        WebhookOutcome::Accepted
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SettlementBreakdown {
    pub booked_gross_revenue: MinorUnits,
    pub commission_minor: MinorUnits,
    pub commission_vat_minor: MinorUnits,
    pub refund_minor: MinorUnits,
    pub net_payout_minor: MinorUnits,
    pub reverse_charge_13b: bool,
}

/// 1-to-1 mirror of `Statera.DeliveryAggregators.computeDeliverySettlement`.
#[must_use]
pub const fn compute_delivery_settlement(
    gross_minor: MinorUnits,
    commission_bps: u64,
    refund_minor: MinorUnits,
    regime: CommissionTaxRegime,
) -> SettlementBreakdown {
    let eff_bps = match regime {
        CommissionTaxRegime::DirectZero => 0,
        CommissionTaxRegime::DeVat19 | CommissionTaxRegime::EuReverseCharge13b => commission_bps,
    };
    let raw_comm = (gross_minor.saturating_mul(eff_bps).saturating_add(5000)) / 10_000;
    let comm = if raw_comm < gross_minor { raw_comm } else { gross_minor };
    let raw_vat = match regime {
        CommissionTaxRegime::DeVat19 => (comm.saturating_mul(1900).saturating_add(5000)) / 10_000,
        CommissionTaxRegime::EuReverseCharge13b | CommissionTaxRegime::DirectZero => 0,
    };
    let rem_after_comm = gross_minor.saturating_sub(comm);
    let comm_vat = if raw_vat < rem_after_comm { raw_vat } else { rem_after_comm };
    let rem_after_vat = rem_after_comm.saturating_sub(comm_vat);
    let eff_refund = if refund_minor < rem_after_vat {
        refund_minor
    } else {
        rem_after_vat
    };
    let net = rem_after_vat.saturating_sub(eff_refund);
    let rc = matches!(regime, CommissionTaxRegime::EuReverseCharge13b) && comm > 0;
    SettlementBreakdown {
        booked_gross_revenue: gross_minor,
        commission_minor: comm,
        commission_vat_minor: comm_vat,
        refund_minor: eff_refund,
        net_payout_minor: net,
        reverse_charge_13b: rc,
    }
}

/// 1-to-1 mirror of `Statera.DeliveryAggregators.deliveryLineVatBps`.
#[must_use]
pub const fn delivery_line_vat_bps(is_food: bool, is_deposit: bool) -> u32 {
    if is_deposit {
        0
    } else if is_food {
        700
    } else {
        1900
    }
}

/// 1-to-1 mirror of `Statera.DeliveryAggregators.applyChannelMarkup`.
#[must_use]
pub const fn apply_channel_markup(base_minor: MinorUnits, markup_bps: u64) -> MinorUnits {
    base_minor.saturating_add((base_minor.saturating_mul(markup_bps).saturating_add(5000)) / 10_000)
}

/// 1-to-1 mirror of `Statera.DeliveryAggregators.canAutoAcceptDelivery`.
#[must_use]
pub const fn can_auto_accept_delivery(
    channel_enabled: bool,
    auto_accept: bool,
    now_unix: u64,
    paused_until_unix: u64,
) -> bool {
    channel_enabled && auto_accept && paused_until_unix <= now_unix
}

/// 1-to-1 mirror of `Statera.DeliveryAggregators.canTransitionDelivery`.
#[must_use]
pub const fn can_transition_delivery(from: DeliveryStatus, to: DeliveryStatus) -> bool {
    matches!(
        (from, to),
        (
            DeliveryStatus::Incoming,
            DeliveryStatus::Accepted | DeliveryStatus::Rejected | DeliveryStatus::Cancelled
        ) | (
            DeliveryStatus::Accepted,
            DeliveryStatus::Preparing | DeliveryStatus::ReadyForPickup | DeliveryStatus::Cancelled
        ) | (
            DeliveryStatus::Preparing,
            DeliveryStatus::ReadyForPickup | DeliveryStatus::Cancelled
        ) | (
            DeliveryStatus::ReadyForPickup,
            DeliveryStatus::PickedUp | DeliveryStatus::Delivered
        ) | (DeliveryStatus::PickedUp, DeliveryStatus::Delivered)
    )
}

/// 1-to-1 mirror of `Statera.DeliveryAggregators.checkPayoutReconcile`.
#[must_use]
pub const fn check_payout_reconcile(
    expected_net_minor: MinorUnits,
    adjustments_minor: MinorUnits,
    bank_payout_minor: MinorUnits,
) -> bool {
    adjustments_minor <= expected_net_minor
        && expected_net_minor.saturating_sub(adjustments_minor) == bank_payout_minor
}

/// Validate a custom delivery webhook/API base URL (strict HTTPS, zero SSRF targets).
pub fn validate_custom_delivery_endpoint(raw: &str) -> Result<(), String> {
    let u = raw.trim();
    if u.is_empty() {
        return Ok(());
    }
    if u.contains('\\') {
        return Err("Delivery API base URL must not contain backslashes".to_owned());
    }
    if !u.get(..8).is_some_and(|p| p.eq_ignore_ascii_case("https://")) {
        return Err("Delivery API base URL must use strict https:// transport".to_owned());
    }
    let after = &u[8..];
    let authority = after.split(['/', '?', '#', '\\']).next().unwrap_or("");
    if authority.is_empty()
        || authority.contains('@')
        || authority.chars().any(|c| c.is_whitespace() || c.is_control())
    {
        return Err("Delivery API base URL has invalid authority or userinfo '@'".to_owned());
    }
    let (host_raw, port_opt) = if let Some(rest) = authority.strip_prefix('[') {
        let Some((v6, rem)) = rest.split_once(']') else {
            return Err("Malformed IPv6 bracket host in URL".to_owned());
        };
        let port = if rem.is_empty() {
            None
        } else if let Some(p) = rem.strip_prefix(':') {
            Some(p)
        } else {
            return Err("Malformed IPv6 host/port in URL".to_owned());
        };
        (v6, port)
    } else if let Some((h, p)) = authority.split_once(':') {
        (h, Some(p))
    } else {
        (authority, None)
    };
    if let Some(p) = port_opt
        && (p.is_empty() || !p.chars().all(|c| c.is_ascii_digit()) || p.parse::<u16>().map_or(true, |n| n == 0))
    {
        return Err(format!("Malformed port in URL '{p}'"));
    }
    if !host_raw.is_ascii() {
        return Err("Refusing non-ASCII host in URL".to_owned());
    }
    let host = host_raw.trim_end_matches('.').to_ascii_lowercase();
    if host.is_empty()
        || host == "localhost"
        || matches!(host.rsplit('.').next(), Some("localhost" | "local" | "internal"))
    {
        return Err(format!("Refusing private/loopback delivery API host '{host}'"));
    }
    if let Ok(ip) = host.parse::<std::net::IpAddr>() {
        let blocked = match ip {
            std::net::IpAddr::V4(v4) => {
                let o = v4.octets();
                o[0] == 0
                    || v4.is_loopback()
                    || v4.is_private()
                    || v4.is_link_local()
                    || v4.is_unspecified()
                    || v4.is_broadcast()
                    || v4.is_multicast()
                    || (o[0] == 100 && (o[1] & 0b1100_0000) == 64)
                    || (o[0] == 198 && (o[1] & 0xfe) == 18)
                    || o[0] >= 240
            }
            std::net::IpAddr::V6(v6) => {
                let s = v6.segments();
                v6.is_loopback() || v6.is_unspecified() || v6.is_multicast()
                    || (s[0] & 0xfe00) == 0xfc00 || (s[0] & 0xffc0) == 0xfe80
                    || (s[0] & 0xffc0) == 0xfec0 || (s[0] == 0x0064 && s[1] == 0xff9b)
                    || s[0] == 0x2002 || (s[0] == 0x2001 && s[1] == 0x0000)
                    || (s[0..4] == [0, 0, 0, 0] && s[4] == 0xffff && s[5] == 0)
                    || v6.to_ipv4_mapped().is_some() || s[0..6] == [0, 0, 0, 0, 0, 0]
            }
        };
        if blocked {
            return Err(format!("Refusing non-public IP delivery API host '{host}'"));
        }
    } else {
        let tld = host.rsplit('.').next().unwrap_or("");
        let is_numeric_label = |lbl: &str| {
            !lbl.is_empty()
                && (lbl.chars().all(|c| c.is_ascii_digit())
                    || lbl.strip_prefix("0x").is_some_and(|h| !h.is_empty() && h.chars().all(|c| c.is_ascii_hexdigit())))
        };
        if !host.contains('.')
            || host.split('.').all(is_numeric_label)
            || is_numeric_label(tld)
            || !tld.chars().any(|c| c.is_ascii_alphabetic())
        {
            return Err(format!("Refusing bare or numeric-encoded host '{host}'"));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn delivery_settlement_and_invariants_match_lean_proofs() {
        assert_eq!(evaluate_delivery_webhook(true, false, false), WebhookOutcome::RejectedBadSignature);
        assert_eq!(evaluate_delivery_webhook(false, true, false), WebhookOutcome::RejectedChannelDisabled);
        assert_eq!(evaluate_delivery_webhook(true, true, true), WebhookOutcome::DuplicateNoop);
        assert_eq!(evaluate_delivery_webhook(true, true, false), WebhookOutcome::Accepted);

        let lf = compute_delivery_settlement(3500, 1400, 0, CommissionTaxRegime::DeVat19);
        assert_eq!((lf.booked_gross_revenue, lf.commission_minor, lf.commission_vat_minor), (3500, 490, 93));
        assert!(!lf.reverse_charge_13b);
        assert_eq!(lf.net_payout_minor + lf.commission_minor + lf.commission_vat_minor, 3500);

        let ue = compute_delivery_settlement(4000, 3000, 0, CommissionTaxRegime::EuReverseCharge13b);
        assert_eq!((ue.booked_gross_revenue, ue.commission_minor, ue.commission_vat_minor, ue.net_payout_minor), (4000, 1200, 0, 2800));
        assert!(ue.reverse_charge_13b);

        let dir = compute_delivery_settlement(3500, 3000, 0, CommissionTaxRegime::DirectZero);
        assert_eq!((dir.commission_minor, dir.net_payout_minor), (0, 3500));
        assert_eq!(apply_channel_markup(2000, 1500), 2300);
        assert!(!can_auto_accept_delivery(true, true, 1000, 2000));
        assert!(can_auto_accept_delivery(true, true, 2000, 2000));
        assert!(!can_transition_delivery(DeliveryStatus::Delivered, DeliveryStatus::Accepted));
        assert!(can_transition_delivery(DeliveryStatus::Incoming, DeliveryStatus::Accepted));
        assert!(check_payout_reconcile(2800, 100, 2700));
        assert!(!check_payout_reconcile(2800, 100, 2699));
    }

    #[test]
    fn native_lieferando_wolt_ubereats_parsers_and_menu_builders_work() {
        for plat in [DeliveryPlatform::Lieferando, DeliveryPlatform::Wolt, DeliveryPlatform::UberEats] {
            let sample = sample_native_webhook_payload(plat, "ORD-991");
            let norm = normalize_delivery_payload(plat, &sample).expect("parse sample");
            assert_eq!(norm.platform, plat);
            assert!(!norm.items.is_empty() && norm.gross_total_minor > 0 && norm.food_7pct_minor > 0 && norm.drinks_19pct_minor > 0);
            let (path, menu_json) = build_native_menu_push_payload(plat, "store-42", "North Hall", 1500, &[MenuSyncItemInput {
                id: 1, sku: "SKU-ZANDER".to_owned(), category: "Hauptgang".to_owned(), name: "Zanderfilet".to_owned(),
                base_price_minor: 2000, vat_bps: 700, sold_out: false, portions_left: Some(8), allergens: "Fisch".to_owned(),
            }]);
            assert_ne!(path, "");
            assert!(menu_json.to_string().contains("2300"));
        }
    }
}
