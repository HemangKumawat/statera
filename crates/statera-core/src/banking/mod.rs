//! Lean-4-mirrored Open Banking (`ISO 20022` / `SEPA GiroCode` / `pain.001` dual-control),
//! Cedar-compatible RBAC/ABAC policy engine (`Forbid` overrides `Permit`, default deny),
//! `WebAuthn` Passkey monotonic sign-count anti-replay, and pure-Rust QR SVG rendering.
//!
//! Mirrors `proof/BankingAndSecurity.lean` 1-to-1. `#![forbid(unsafe_code)]`.

mod qr;

pub use qr::{encode_qr_matrix, render_qr_svg, render_qr_svg_with_label};

use serde::{Deserialize, Serialize};

use crate::MinorUnits;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BankImportOutcome {
    Imported,
    DuplicateNoop,
    RejectedZero,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SepaBatchOutcome {
    Admitted,
    RejectedZero,
    RejectedLockedPeriod,
    RejectedNeedsDualControl,
    RejectedUnsignedPqc,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PolicyDecision {
    Allow,
    Deny,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    Owner,
    Manager,
    WaiterPos,
    OrderTaker,
    KitchenKds,
    HostDesk,
    Cleaner,
    Technician,
    LabTechnician,
    TempWorker,
    TaxAdvisor,
    Betriebspruefer,
    AiAgent,
}

impl Role {
    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "owner" => Some(Self::Owner),
            "manager" => Some(Self::Manager),
            "waiter_pos" | "waiter" | "pos" | "kellner" => Some(Self::WaiterPos),
            "order_taker" | "ordertaker" | "runner" | "bestellservice" => Some(Self::OrderTaker),
            "kitchen_kds" | "kitchen" | "kds" | "kueche" | "bar_kds" => Some(Self::KitchenKds),
            "host_desk" | "host" | "empfang" | "reception" => Some(Self::HostDesk),
            "cleaner" | "sweeper" | "housekeeping" | "reinigung" | "reinigungskraft" => {
                Some(Self::Cleaner)
            }
            "technician" | "tech" | "hausmeister" | "electrician" | "it_tech"
            | "service_engineer" => Some(Self::Technician),
            "lab_technician" | "lab_tech" | "bta" | "cta" | "safety_officer" => {
                Some(Self::LabTechnician)
            }
            "temp_worker" | "temp" | "seasonal" | "zeitarbeit" | "contractor" | "helper" => {
                Some(Self::TempWorker)
            }
            "tax_advisor" | "accountant_readonly" | "accountant" | "steuerberater" => {
                Some(Self::TaxAdvisor)
            }
            "betriebspruefer" | "auditor" | "pruefer" | "z1_auditor" => Some(Self::Betriebspruefer),
            "ai_agent" | "bounded_ai_agent" | "agent" => Some(Self::AiAgent),
            _ => None,
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Owner => "owner",
            Self::Manager => "manager",
            Self::WaiterPos => "waiter_pos",
            Self::OrderTaker => "order_taker",
            Self::KitchenKds => "kitchen_kds",
            Self::HostDesk => "host_desk",
            Self::Cleaner => "cleaner",
            Self::Technician => "technician",
            Self::LabTechnician => "lab_technician",
            Self::TempWorker => "temp_worker",
            Self::TaxAdvisor => "tax_advisor",
            Self::Betriebspruefer => "betriebspruefer",
            Self::AiAgent => "ai_agent",
        }
    }

    /// True strictly for hospitality POS/KDS/Host floor roles (excluding facility/lab/temp staff).
    pub const fn is_pos_floor_role(self) -> bool {
        matches!(
            self,
            Self::WaiterPos | Self::OrderTaker | Self::KitchenKds | Self::HostDesk
        )
    }

    /// True for floor/service/facility/temp staff roles that a Manager is permitted to invite.
    pub const fn is_hospitality_floor_role(self) -> bool {
        matches!(
            self,
            Self::WaiterPos
                | Self::OrderTaker
                | Self::KitchenKds
                | Self::HostDesk
                | Self::Cleaner
                | Self::Technician
                | Self::LabTechnician
                | Self::TempWorker
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    ReadLedger,
    TakeOrder,
    RingPos,
    VoidPosItem,
    ViewKds,
    ManageMenu86,
    BookTable,
    FacilityTask,
    ManageMaintenance,
    OperateLabSafety,
    RunDiagnostics,
    EditCrm,
    ExportPii,
    MutateLedger,
    ChangeLockDate,
    ApproveSepaBatch,
    RotateKeys,
}

impl Action {
    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "read_ledger" => Some(Self::ReadLedger),
            "take_order" => Some(Self::TakeOrder),
            "ring_pos" => Some(Self::RingPos),
            "void_pos_item" => Some(Self::VoidPosItem),
            "view_kds" => Some(Self::ViewKds),
            "manage_menu_86" => Some(Self::ManageMenu86),
            "book_table" => Some(Self::BookTable),
            "facility_task" => Some(Self::FacilityTask),
            "manage_maintenance" => Some(Self::ManageMaintenance),
            "operate_lab_safety" => Some(Self::OperateLabSafety),
            "run_diagnostics" => Some(Self::RunDiagnostics),
            "edit_crm" => Some(Self::EditCrm),
            "export_pii" => Some(Self::ExportPii),
            "mutate_ledger" => Some(Self::MutateLedger),
            "change_lock_date" => Some(Self::ChangeLockDate),
            "approve_sepa_batch" => Some(Self::ApproveSepaBatch),
            "rotate_keys" => Some(Self::RotateKeys),
            _ => None,
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::ReadLedger => "read_ledger",
            Self::TakeOrder => "take_order",
            Self::RingPos => "ring_pos",
            Self::VoidPosItem => "void_pos_item",
            Self::ViewKds => "view_kds",
            Self::ManageMenu86 => "manage_menu_86",
            Self::BookTable => "book_table",
            Self::FacilityTask => "facility_task",
            Self::ManageMaintenance => "manage_maintenance",
            Self::OperateLabSafety => "operate_lab_safety",
            Self::RunDiagnostics => "run_diagnostics",
            Self::EditCrm => "edit_crm",
            Self::ExportPii => "export_pii",
            Self::MutateLedger => "mutate_ledger",
            Self::ChangeLockDate => "change_lock_date",
            Self::ApproveSepaBatch => "approve_sepa_batch",
            Self::RotateKeys => "rotate_keys",
        }
    }
}

/// Mirrors `Statera.BankingAndSecurity.importBankTx`.
pub const fn import_bank_tx(tx_hash_seen: bool, amount_abs_minor: MinorUnits) -> BankImportOutcome {
    if amount_abs_minor == 0 {
        BankImportOutcome::RejectedZero
    } else if tx_hash_seen {
        BankImportOutcome::DuplicateNoop
    } else {
        BankImportOutcome::Imported
    }
}

/// Mirrors `Statera.BankingAndSecurity.evaluateSepaBatch`.
pub const fn evaluate_sepa_batch(
    amount_minor: MinorUnits,
    threshold_minor: MinorUnits,
    period_locked: bool,
    passkey_cosigned: bool,
    pqc_signed: bool,
) -> SepaBatchOutcome {
    if amount_minor == 0 {
        SepaBatchOutcome::RejectedZero
    } else if period_locked {
        SepaBatchOutcome::RejectedLockedPeriod
    } else if amount_minor > threshold_minor && !passkey_cosigned {
        SepaBatchOutcome::RejectedNeedsDualControl
    } else if !pqc_signed {
        SepaBatchOutcome::RejectedUnsignedPqc
    } else {
        SepaBatchOutcome::Admitted
    }
}

/// Mirrors `Statera.BankingAndSecurity.validGiroCode`.
pub const fn valid_girocode(iban_len: usize, name_len: usize, amount_minor: MinorUnits) -> bool {
    iban_len >= 15 && name_len > 0 && amount_minor > 0
}

/// Mirrors `Statera.BankingAndSecurity.evalCedar` (default deny, Forbid overrides Permit).
pub const fn eval_cedar(has_permit: bool, has_forbid: bool) -> PolicyDecision {
    if has_forbid {
        PolicyDecision::Deny
    } else if has_permit {
        PolicyDecision::Allow
    } else {
        PolicyDecision::Deny
    }
}

/// Mirrors `Statera.BankingAndSecurity.requiresPasskey`.
pub const fn requires_passkey(act: Action) -> bool {
    matches!(
        act,
        Action::ApproveSepaBatch | Action::RotateKeys | Action::ChangeLockDate
    )
}

/// Mirrors `Statera.BankingAndSecurity.evalRolePolicy`.
pub const fn eval_role_policy(role: Role, act: Action, passkey_verified: bool) -> PolicyDecision {
    let has_forbid = (requires_passkey(act) && !passkey_verified)
        || (matches!(role, Role::WaiterPos)
            && matches!(
                act,
                Action::ReadLedger
                    | Action::EditCrm
                    | Action::ExportPii
                    | Action::ChangeLockDate
                    | Action::ApproveSepaBatch
                    | Action::RotateKeys
                    | Action::MutateLedger
            ))
        || (matches!(role, Role::OrderTaker)
            && !matches!(act, Action::TakeOrder | Action::BookTable | Action::ViewKds))
        || (matches!(role, Role::KitchenKds)
            && !matches!(act, Action::ViewKds | Action::ManageMenu86))
        || (matches!(role, Role::HostDesk) && !matches!(act, Action::BookTable))
        || (matches!(role, Role::Cleaner) && !matches!(act, Action::FacilityTask))
        || (matches!(role, Role::Technician)
            && !matches!(
                act,
                Action::FacilityTask | Action::ManageMaintenance | Action::RunDiagnostics
            ))
        || (matches!(role, Role::LabTechnician)
            && !matches!(
                act,
                Action::FacilityTask
                    | Action::ManageMaintenance
                    | Action::OperateLabSafety
                    | Action::RunDiagnostics
            ))
        || (matches!(role, Role::TempWorker)
            && !matches!(act, Action::FacilityTask | Action::RunDiagnostics))
        || (matches!(role, Role::TaxAdvisor | Role::Betriebspruefer)
            && !matches!(act, Action::ReadLedger))
        || (matches!(role, Role::AiAgent)
            && matches!(
                act,
                Action::EditCrm
                    | Action::RotateKeys
                    | Action::ChangeLockDate
                    | Action::ApproveSepaBatch
            ));

    let has_permit = match (role, act) {
        (Role::Manager, Action::RotateKeys) => false,
        (Role::Owner | Role::Manager, _)
        | (
            Role::WaiterPos,
            Action::TakeOrder
                | Action::RingPos
                | Action::VoidPosItem
                | Action::ViewKds
                | Action::ManageMenu86
                | Action::BookTable,
        )
        | (Role::OrderTaker, Action::TakeOrder | Action::BookTable | Action::ViewKds)
        | (Role::KitchenKds, Action::ViewKds | Action::ManageMenu86)
        | (Role::HostDesk, Action::BookTable)
        | (Role::Cleaner, Action::FacilityTask)
        | (
            Role::Technician,
            Action::FacilityTask | Action::ManageMaintenance | Action::RunDiagnostics,
        )
        | (
            Role::LabTechnician,
            Action::FacilityTask
                | Action::ManageMaintenance
                | Action::OperateLabSafety
                | Action::RunDiagnostics,
        )
        | (Role::TempWorker, Action::FacilityTask | Action::RunDiagnostics)
        | (Role::TaxAdvisor | Role::Betriebspruefer, Action::ReadLedger)
        | (Role::AiAgent, Action::ReadLedger | Action::BookTable) => true,
        _ => false,
    };

    eval_cedar(has_permit, has_forbid)
}

/// Mirrors `Statera.BankingAndSecurity.checkPasskeySignCount`.
pub const fn check_passkey_sign_count(stored_count: u64, new_count: u64) -> bool {
    new_count > stored_count
}

/// Render an EPC069-12 SEPA `GiroCode` (`BCD` Version 002) payload string for 0%-fee
/// instant German bank QR payments.
pub fn render_epc_girocode_payload(
    bic: &str,
    beneficiary_name: &str,
    iban: &str,
    amount_minor: MinorUnits,
    remittance: &str,
) -> Option<String> {
    let clean_iban: String = iban
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|c| c.to_ascii_uppercase())
        .collect();
    let clean_name: String = beneficiary_name
        .trim()
        .chars()
        .filter(|c| !matches!(c, '\r' | '\n'))
        .take(70)
        .collect();
    let clean_bic: String = bic
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|c| c.to_ascii_uppercase())
        .take(11)
        .collect();
    let clean_remit: String = remittance
        .trim()
        .chars()
        .filter(|c| !matches!(c, '\r' | '\n'))
        .take(140)
        .collect();

    if !valid_girocode(clean_iban.len(), clean_name.len(), amount_minor)
        || !crate::bank_drivers::validate_iban_checksum(&clean_iban)
        || (!clean_bic.is_empty() && !matches!(clean_bic.len(), 8 | 11))
    {
        return None;
    }

    let eur = format!("EUR{}.{:02}", amount_minor / 100, amount_minor % 100);
    Some(format!(
        "BCD\n002\n1\nSCT\n{clean_bic}\n{clean_name}\n{clean_iban}\n{eur}\n\n\n{clean_remit}"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cedar_policy_and_passkey_invariants() {
        assert_eq!(eval_cedar(false, false), PolicyDecision::Deny);
        assert_eq!(eval_cedar(true, true), PolicyDecision::Deny);
        assert_eq!(
            eval_role_policy(Role::WaiterPos, Action::ExportPii, true),
            PolicyDecision::Deny
        );
        assert_eq!(
            eval_role_policy(Role::WaiterPos, Action::EditCrm, true),
            PolicyDecision::Deny
        );
        assert_eq!(
            eval_role_policy(Role::AiAgent, Action::EditCrm, true),
            PolicyDecision::Deny
        );
        assert_eq!(
            eval_role_policy(Role::Manager, Action::EditCrm, false),
            PolicyDecision::Allow
        );
        assert_eq!(
            eval_role_policy(Role::WaiterPos, Action::RingPos, false),
            PolicyDecision::Allow
        );
        assert_eq!(
            eval_role_policy(Role::TaxAdvisor, Action::ReadLedger, false),
            PolicyDecision::Allow
        );
        assert_eq!(
            eval_role_policy(Role::TaxAdvisor, Action::MutateLedger, true),
            PolicyDecision::Deny
        );
        assert_eq!(
            eval_role_policy(Role::Betriebspruefer, Action::ReadLedger, false),
            PolicyDecision::Allow
        );
        assert_eq!(
            eval_role_policy(Role::Betriebspruefer, Action::ExportPii, true),
            PolicyDecision::Deny
        );
        assert_eq!(
            eval_role_policy(Role::Betriebspruefer, Action::MutateLedger, true),
            PolicyDecision::Deny
        );
        assert_eq!(
            eval_role_policy(Role::Owner, Action::ApproveSepaBatch, false),
            PolicyDecision::Deny
        );
        assert_eq!(
            eval_role_policy(Role::Owner, Action::ApproveSepaBatch, true),
            PolicyDecision::Allow
        );
        assert!(check_passkey_sign_count(5, 6));
        assert!(!check_passkey_sign_count(5, 5));
        assert!(!check_passkey_sign_count(5, 4));
    }

    #[test]
    fn sepa_batch_and_girocode_svg_work() {
        assert_eq!(
            evaluate_sepa_batch(500_000, 100_000, false, false, true),
            SepaBatchOutcome::RejectedNeedsDualControl
        );
        assert_eq!(
            evaluate_sepa_batch(500_000, 100_000, false, true, true),
            SepaBatchOutcome::Admitted
        );
        let payload = render_epc_girocode_payload(
            "BELADEBEXXX",
            "Alpine Gastro Group GmbH",
            "DE89 3704 0044 0532 0130 00",
            148_500,
            "RE-2026-0099 Bankett North Hall",
        )
        .expect("valid girocode");
        assert!(payload.starts_with("BCD\n002\n1\nSCT\nBELADEBEXXX\n"));
        assert!(payload.contains("EUR1485.00"));
        let svg = render_qr_svg(&payload, 220).expect("qr svg");
        assert!(svg.starts_with("<svg "));
        assert!(svg.contains("SEPA GiroCode QR"));
    }
}
