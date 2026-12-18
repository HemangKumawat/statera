//! Lean-4-mirrored Hospitality VAT (`19%` dine-in / `7%` takeaway / `0%` exempt),
//! Digital Loyalty & Gift Voucher deferred-liability conservation (`SKR03 1718`).
//!
//! Mirrors `proof/HospitalityAndDocs.lean` 1-to-1. `#![forbid(unsafe_code)]`.

use serde::{Deserialize, Serialize};

use crate::MinorUnits;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DiningMode {
    DineIn,
    Takeaway,
    TaxExempt,
}

impl DiningMode {
    pub fn parse(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "takeaway" | "to_go" | "delivery" | "7" => Self::Takeaway,
            "tax_exempt" | "exempt" | "0" => Self::TaxExempt,
            _ => Self::DineIn,
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::DineIn => "dine_in",
            Self::Takeaway => "takeaway",
            Self::TaxExempt => "tax_exempt",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VoucherRedeemOutcome {
    Redeemed { new_balance: MinorUnits },
    RejectedZero,
    RejectedInsufficient,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MenuItemTaxKind {
    Food,
    Drink,
    ComboBuffet,
    TaxExempt,
}

impl MenuItemTaxKind {
    #[must_use]
    pub fn parse_from_category(category: &str) -> Self {
        let low = category.trim().to_ascii_lowercase();
        if low.contains("getränk")
            || low.contains("getraenk")
            || low.contains("drink")
            || low.contains("bar")
            || low.contains("wein")
            || low.contains("wine")
            || low.contains("bier")
            || low.contains("beer")
            || low.contains("cocktail")
            || low.contains("kaffee")
            || low.contains("coffee")
            || low.contains("beverage")
        {
            Self::Drink
        } else if low.contains("buffet") || low.contains("kombi") || low.contains("combo") || low.contains("pauschale") {
            Self::ComboBuffet
        } else if low.contains("exempt") || low.contains("steuerfrei") {
            Self::TaxExempt
        } else {
            Self::Food
        }
    }
}

/// Mirrors `Statera.HospitalityAndDocs.hospitalityVatBps` (legacy mode-only mapping).
pub const fn hospitality_vat_bps(mode: DiningMode) -> u32 {
    match mode {
        DiningMode::DineIn => 1900,
        DiningMode::Takeaway => 700,
        DiningMode::TaxExempt => 0,
    }
}

/// Effective-dated German gastronomy VAT rate in basis points (`§ 12 Abs. 2 Nr. 15 UStG`):
/// - `2026-01-01+`: ALL food (dine-in AND takeaway) = **7%** (`700` bps); drinks = **19%** (`1900` bps).
/// - `2024..=2025`: dine-in food = 19%, takeaway food = 7%.
#[must_use]
pub fn hospitality_vat_bps_effective(iso_date: &str, kind: MenuItemTaxKind, mode: DiningMode) -> u32 {
    if matches!(mode, DiningMode::TaxExempt) || matches!(kind, MenuItemTaxKind::TaxExempt) {
        return 0;
    }
    let rp = crate::statutory_rules::embedded_de_rulepack();
    match kind {
        MenuItemTaxKind::Drink => u32::try_from(rp.gastro_drink_vat_bps).unwrap_or(1900),
        MenuItemTaxKind::Food | MenuItemTaxKind::ComboBuffet => {
            let entry = crate::statutory_rules::resolve_gastro_food_vat(&rp, iso_date);
            let bps = match mode {
                DiningMode::DineIn => entry.dine_in_bps,
                DiningMode::Takeaway => entry.takeaway_bps,
                DiningMode::TaxExempt => 0,
            };
            u32::try_from(bps).unwrap_or(700)
        }
        MenuItemTaxKind::TaxExempt => 0,
    }
}

/// Calls Lanyon-synthesized `verified_kernels::voucher_liability::can_issue`.
pub const fn can_issue_voucher(amount_minor: MinorUnits) -> bool {
    crate::verified_kernels::voucher_liability::can_issue(
        &crate::verified_kernels::voucher_liability::Parameters { amount_minor },
        &crate::verified_kernels::voucher_liability::State { balance_minor: 0 },
    )
}

/// Calls Lanyon-synthesized `verified_kernels::voucher_liability::{can_redeem, redeem_balance}`.
pub const fn redeem_voucher(balance: MinorUnits, amount: MinorUnits) -> VoucherRedeemOutcome {
    let p = crate::verified_kernels::voucher_liability::Parameters { amount_minor: amount };
    let u = crate::verified_kernels::voucher_liability::State { balance_minor: balance };
    if amount == 0 {
        VoucherRedeemOutcome::RejectedZero
    } else if !crate::verified_kernels::voucher_liability::can_redeem(&p, &u) {
        VoucherRedeemOutcome::RejectedInsufficient
    } else {
        VoucherRedeemOutcome::Redeemed {
            new_balance: crate::verified_kernels::voucher_liability::redeem_balance(&p, &u),
        }
    }
}

/// Mirrors `Statera.HospitalityAndDocs.addLoyaltyPoints`.
pub const fn add_loyalty_points(current: u64, earned: u64) -> u64 {
    current.saturating_add(earned)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hospitality_vat_and_voucher_conservation() {
        assert_eq!(hospitality_vat_bps(DiningMode::DineIn), 1900);
        assert_eq!(hospitality_vat_bps(DiningMode::Takeaway), 700);
        assert_eq!(hospitality_vat_bps(DiningMode::TaxExempt), 0);
        assert!(!can_issue_voucher(0));
        assert!(can_issue_voucher(5000));
        assert_eq!(
            redeem_voucher(5000, 6000),
            VoucherRedeemOutcome::RejectedInsufficient
        );
        assert_eq!(
            redeem_voucher(5000, 2000),
            VoucherRedeemOutcome::Redeemed { new_balance: 3000 }
        );
        assert!(add_loyalty_points(10, 5) >= 10);
    }
}
