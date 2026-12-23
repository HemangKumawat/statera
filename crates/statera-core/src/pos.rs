//! POS Cash-Drawer Conservation & German `KassenSichV` BSI TSE Gate
//! mirroring `proof/PosTse.lean` 1-to-1.
//!
//! Legal honesty note: Statera's own `ML-DSA-65` ledger audit signature provides
//! post-quantum tamper-evidence, NOT BSI hardware/cloud TSE certification.
//! In German fiscal mode (`DE`), POS receipts strictly require a certified BSI TSE
//! adapter (e.g. fiskaly Cloud TSE v2 or Swissbit local TSE) emitting `signature_counter`
//! and `tse_serial` for `DSFinV-K` export.

use serde::{Deserialize, Serialize};

use crate::MinorUnits;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SessionState {
    OpeningControl,
    Opened,
    Closed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PaymentMethod {
    Cash,
    Card,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TseProviderKind {
    /// Cloud BSI-certified TSE (`fiskaly.com` SIGN DE API v2).
    FiskalyCloudV2,
    /// Local USB/microSD BSI-certified TSE (`Swissbit`).
    SwissbitLocal,
    /// Explicitly non-certified local test fixture (rejected in strict production DE mode).
    SandboxUnverified,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TseStamp {
    pub provider: TseProviderKind,
    pub tse_serial: String,
    pub transaction_number: u64,
    pub signature_counter: u64,
    pub signature_value: String,
    pub certified_bsi: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PosReceiptInput {
    pub amount_minor: MinorUnits,
    pub method: PaymentMethod,
    pub is_german_fiscal: bool,
    pub tse: Option<TseStamp>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PosSession {
    pub id: u64,
    pub state: SessionState,
    pub opening_cash_minor: MinorUnits,
    pub cash_sales_minor: MinorUnits,
    pub card_sales_minor: MinorUnits,
    pub z_report_posted: bool,
    pub z_report_count: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PosOutcome {
    Recorded,
    ClosedAndBooked,
    AlreadyClosedNoop,
    RejectedSessionNotOpen,
    RejectedZeroAmount,
    RejectedMissingBsiTse,
}

pub fn has_valid_tse(r: &PosReceiptInput) -> bool {
    if !r.is_german_fiscal {
        return true;
    }
    match &r.tse {
        None => false,
        Some(t) => {
            t.provider != TseProviderKind::SandboxUnverified
                && !t.tse_serial.trim().is_empty()
                && t.signature_counter > 0
                && !t.signature_value.trim().is_empty()
                && t.certified_bsi
        }
    }
}

pub fn expected_drawer_cash(s: &PosSession) -> MinorUnits {
    s.opening_cash_minor.saturating_add(s.cash_sales_minor)
}

pub fn total_session_sales(s: &PosSession) -> MinorUnits {
    s.cash_sales_minor.saturating_add(s.card_sales_minor)
}

/// Mirrors `Statera.PosTse.recordSale`.
pub fn record_sale(s: &PosSession, r: &PosReceiptInput) -> (PosSession, PosOutcome) {
    if s.state != SessionState::Opened {
        return (s.clone(), PosOutcome::RejectedSessionNotOpen);
    }
    if r.amount_minor == 0 {
        return (s.clone(), PosOutcome::RejectedZeroAmount);
    }
    if !has_valid_tse(r) {
        return (s.clone(), PosOutcome::RejectedMissingBsiTse);
    }
    let mut next = s.clone();
    match r.method {
        PaymentMethod::Cash => next.cash_sales_minor = next.cash_sales_minor.saturating_add(r.amount_minor),
        PaymentMethod::Card => next.card_sales_minor = next.card_sales_minor.saturating_add(r.amount_minor),
    }
    (next, PosOutcome::Recorded)
}

/// Mirrors `Statera.PosTse.closeSession` (strictly idempotent).
pub fn close_session(s: &PosSession) -> (PosSession, PosOutcome) {
    match s.state {
        SessionState::Closed => (s.clone(), PosOutcome::AlreadyClosedNoop),
        SessionState::OpeningControl => (s.clone(), PosOutcome::RejectedSessionNotOpen),
        SessionState::Opened => {
            let mut next = s.clone();
            next.state = SessionState::Closed;
            next.z_report_posted = true;
            next.z_report_count = next.z_report_count.saturating_add(1);
            (next, PosOutcome::ClosedAndBooked)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enforces_bsi_tse_cash_drawer_conservation_and_idempotent_close() {
        let sess = PosSession {
            id: 1,
            state: SessionState::Opened,
            opening_cash_minor: 20_000,
            cash_sales_minor: 0,
            card_sales_minor: 0,
            z_report_posted: false,
            z_report_count: 0,
        };
        let no_tse = PosReceiptInput {
            amount_minor: 1_190,
            method: PaymentMethod::Cash,
            is_german_fiscal: true,
            tse: None,
        };
        assert_eq!(record_sale(&sess, &no_tse).1, PosOutcome::RejectedMissingBsiTse);

        let with_tse = PosReceiptInput {
            amount_minor: 1_190,
            method: PaymentMethod::Cash,
            is_german_fiscal: true,
            tse: Some(TseStamp {
                provider: TseProviderKind::FiskalyCloudV2,
                tse_serial: "BSI-K-TR-0404-2026-DEMO".to_owned(),
                transaction_number: 1,
                signature_counter: 1,
                signature_value: "MEUCIQDemoTseSig==".to_owned(),
                certified_bsi: true,
            }),
        };
        let (s1, o1) = record_sale(&sess, &with_tse);
        assert_eq!(o1, PosOutcome::Recorded);
        assert_eq!(expected_drawer_cash(&s1), 21_190);

        let (c1, oc1) = close_session(&s1);
        assert_eq!(oc1, PosOutcome::ClosedAndBooked);
        let (c2, oc2) = close_session(&c1);
        assert_eq!(oc2, PosOutcome::AlreadyClosedNoop);
        assert_eq!(c2, c1);
    }
}
