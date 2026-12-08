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

/// Mirrors `Statera.HospitalityAndDocs.hospitalityVatBps`.
pub const fn hospitality_vat_bps(mode: DiningMode) -> u32 {
    match mode {
        DiningMode::DineIn => 1900,
        DiningMode::Takeaway => 700,
        DiningMode::TaxExempt => 0,
    }
}

/// Mirrors `Statera.HospitalityAndDocs.canIssueVoucher`.
pub const fn can_issue_voucher(amount_minor: MinorUnits) -> bool {
    amount_minor > 0
}

/// Mirrors `Statera.HospitalityAndDocs.redeemVoucher`.
pub const fn redeem_voucher(balance: MinorUnits, amount: MinorUnits) -> VoucherRedeemOutcome {
    if amount == 0 {
        VoucherRedeemOutcome::RejectedZero
    } else if amount > balance {
        VoucherRedeemOutcome::RejectedInsufficient
    } else {
        VoucherRedeemOutcome::Redeemed {
            new_balance: balance - amount,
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
