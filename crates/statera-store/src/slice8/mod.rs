//! Slice S8 Persistence: Open Banking (`camt.053`, `pain.001` dual-control, `DATEV EXTF`,
//! `SEPA GiroCode`), Cedar-Compatible Role Policy + `WebAuthn` Passkeys, Hospitality
//! Multi-Venue Rooms/Menus/Gift Vouchers/Loyalty (`SKR03 1718`), and the Server-Native
//! Auto-Sorting / Auto-Renaming `GoBD` Document Vault (`SQLite FTS5` + `ML-DSA-65`).

mod banking;
mod docvault;
mod docvault_links;
mod hospitality;
mod hospitality_v17;
pub mod pdf_ocr;

use serde::{Deserialize, Serialize};
use statera_core::banking::{Action, PolicyDecision, Role, SepaBatchOutcome};
use statera_core::docvault::{ClassifierHint, DocCategory, DocIngestOutcome};
use statera_core::hospitality::{DiningMode, VoucherRedeemOutcome};
use statera_core::{CompanyId, MinorUnits};

use crate::db::{StateraDb, StoreError};

pub use docvault::extract_text_from_bytes;
pub use hospitality_v17::{
    BulkVenueSpaceSpec, DE_ADDITIVES_LEGEND, EU_ALLERGENS_LEGEND, ExtendedMenuItemSpec,
    PosTenderSplit, normalize_additive_codes, normalize_allergen_codes, split_pos_voucher_and_tender,
};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BankTxRow {
    pub id: u64,
    pub company_id: CompanyId,
    pub bank_account: String,
    pub bank_tx_id: String,
    pub tx_hash_sha3: String,
    pub booking_date: String,
    pub amount_minor: MinorUnits,
    pub is_credit: bool,
    pub remittance_info: String,
    pub matched_ref: String,
    pub move_id: Option<u64>,
    pub imported_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BankImportReport {
    pub imported: u64,
    pub duplicates: u64,
    pub matched_invoices: u64,
    pub entries: Vec<BankTxRow>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SepaBatchRequest {
    pub msg_id: String,
    pub execution_date: String,
    pub debtor_name: String,
    pub debtor_iban: String,
    pub creditor_name: String,
    pub creditor_iban: String,
    pub amount_minor: MinorUnits,
    pub threshold_minor: MinorUnits,
    pub remittance_info: String,
    pub passkey_cosigned: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SepaBatchRow {
    pub id: u64,
    pub company_id: CompanyId,
    pub msg_id: String,
    pub creditor_name: String,
    pub creditor_iban: String,
    pub amount_minor: MinorUnits,
    pub outcome: SepaBatchOutcome,
    pub passkey_cosigned: bool,
    pub pain001_xml: String,
    pub ml_dsa_sig_prefix: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PasskeyRow {
    pub id: u64,
    pub company_id: CompanyId,
    pub credential_id: String,
    pub label: String,
    pub role: Role,
    pub sign_count: u64,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PolicyCheckResult {
    pub role: Role,
    pub action: Action,
    pub passkey_verified: bool,
    pub decision: PolicyDecision,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VenueSpaceRow {
    pub id: u64,
    pub company_id: CompanyId,
    pub venue_name: String,
    pub room_name: String,
    pub capacity_seated: u64,
    pub capacity_standing: u64,
    pub notes: String,
    #[serde(default)]
    pub area_sqm: f64,
    #[serde(default)]
    pub capacity_by_seating: std::collections::BTreeMap<String, u64>,
    #[serde(default)]
    pub blocks_rooms: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NewMenuItem {
    pub venue_name: String,
    pub category: String,
    pub name: String,
    pub price_minor: MinorUnits,
    pub dining_mode: DiningMode,
    pub allergens: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MenuItemRow {
    pub id: u64,
    pub company_id: CompanyId,
    pub venue_name: String,
    pub category: String,
    pub name: String,
    pub price_minor: MinorUnits,
    pub dining_mode: DiningMode,
    pub vat_bps: u32,
    pub allergens: String,
    #[serde(default)]
    pub sold_out: bool,
    #[serde(default)]
    pub portions_left: Option<u64>,
    #[serde(default)]
    pub name_de: String,
    #[serde(default)]
    pub name_en: String,
    #[serde(default)]
    pub desc_de: String,
    #[serde(default)]
    pub desc_en: String,
    #[serde(default)]
    pub allergen_codes: Vec<String>,
    #[serde(default)]
    pub additive_codes: Vec<String>,
    #[serde(default)]
    pub dietary_tags: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GiftVoucherRow {
    pub id: u64,
    pub company_id: CompanyId,
    pub code: String,
    pub recipient_name: String,
    pub initial_minor: MinorUnits,
    pub balance_minor: MinorUnits,
    pub issue_move_id: Option<u64>,
    #[serde(default = "default_voucher_kind")]
    pub voucher_kind: String,
    #[serde(default)]
    pub vat_rate_bps: u64,
    pub created_at: String,
}

fn default_voucher_kind() -> String {
    "multi_purpose".to_owned()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VoucherRedeemResult {
    pub code: String,
    pub outcome: VoucherRedeemOutcome,
    pub remaining_minor: MinorUnits,
    pub move_id: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LoyaltyAccountRow {
    pub contact_id: u64,
    pub company_id: CompanyId,
    pub stamps: u64,
    pub points: u64,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DocIngestRequest {
    pub original_filename: String,
    pub raw_bytes: Vec<u8>,
    pub text_override: Option<String>,
    pub hint: Option<ClassifierHint>,
    pub classifier_source: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DocVaultRow {
    pub id: u64,
    pub company_id: CompanyId,
    pub sha3_256: String,
    pub original_name: String,
    pub canonical_filename: String,
    pub canonical_rel_path: String,
    pub category: DocCategory,
    pub folder: String,
    pub venue: String,
    pub counterparty: String,
    pub doc_date: String,
    pub doc_ref: String,
    pub amount_minor: MinorUnits,
    pub retention_years: u32,
    pub gobd_locked: bool,
    pub superseded_by_id: Option<u64>,
    pub summary: String,
    pub classifier_source: String,
    pub ml_dsa_sig_prefix: String,
    pub created_at: String,
    #[serde(default)]
    pub linked_booking_id: Option<u64>,
    #[serde(default)]
    pub linked_contact_id: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DocIngestResult {
    pub outcome: DocIngestOutcome,
    pub document: DocVaultRow,
    pub written_disk_path: Option<String>,
}

impl StateraDb {
    /// Unified schema is applied once on `StateraDb::open`; retained as a compatibility no-op.
    pub const fn ensure_slice8_tables(&self) -> Result<(), StoreError> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use statera_core::docvault::{DocMutation, DocMutationOutcome};

    #[test]
    fn slice8_open_banking_policy_hospitality_and_autosort_vault_end_to_end() {
        let mut db = StateraDb::open_in_memory().expect("open");
        db.init_company("Alpine Gastro Group GmbH", "DE", "hospitality", "DE299112233")
            .expect("init");

        db.add_venue_space(1, "North Hall", "Seesaal", 220, 350, "Lakeside ballroom")
            .expect("venue 1");
        db.add_venue_space(1, "Kaminhaus Bistro", "Kaminzimmer", 65, 90, "Fine dining")
            .expect("venue 2");
        db.add_venue_space(1, "Ecklokal Nord", "Hauptraum", 45, 70, "Neighborhood bistro")
            .expect("venue 3");
        let item_drink = db
            .add_menu_item(
                1,
                &NewMenuItem {
                    venue_name: "North Hall".to_owned(),
                    category: "Getränke & Bar".to_owned(),
                    name: "Riesling Hauswein 0.75l".to_owned(),
                    price_minor: 3200,
                    dining_mode: DiningMode::DineIn,
                    allergens: "O".to_owned(),
                },
            )
            .expect("menu 19 drink");
        assert_eq!(item_drink.vat_bps, 1900);
        let item_in_food = db
            .add_menu_item(
                1,
                &NewMenuItem {
                    venue_name: "North Hall".to_owned(),
                    category: "Hauptgerichte".to_owned(),
                    name: "Zanderfilet mit Kartoffeln".to_owned(),
                    price_minor: 8900,
                    dining_mode: DiningMode::DineIn,
                    allergens: "A,G".to_owned(),
                },
            )
            .expect("menu 7 dine-in food 2026+");
        assert_eq!(item_in_food.vat_bps, 700);
        let item_named_drink = db
            .add_menu_item(
                1,
                &NewMenuItem {
                    venue_name: "North Hall".to_owned(),
                    category: "Specials".to_owned(),
                    name: "Aperol Spritz".to_owned(),
                    price_minor: 850,
                    dining_mode: DiningMode::DineIn,
                    allergens: "O".to_owned(),
                },
            )
            .expect("named drink under generic category must be 19%");
        assert_eq!(item_named_drink.vat_bps, 1900);
        let item_to_go = db
            .add_menu_item(
                1,
                &NewMenuItem {
                    venue_name: "Ecklokal Nord".to_owned(),
                    category: "Takeaway".to_owned(),
                    name: "Currywurst To-Go".to_owned(),
                    price_minor: 950,
                    dining_mode: DiningMode::Takeaway,
                    allergens: "A,J".to_owned(),
                },
            )
            .expect("menu 7");
        assert_eq!(item_to_go.vat_bps, 700);

        let v = db
            .issue_gift_voucher(1, 202_612, "GASTRO-XMAS-100", "Familie Lindner", 10_000)
            .expect("issue voucher");
        assert_eq!(v.balance_minor, 10_000);
        let over = db
            .redeem_gift_voucher(1, 202_612, "GASTRO-XMAS-100", 15_000, "Kaminhaus Bistro")
            .expect("overdraw check");
        assert_eq!(over.outcome, VoucherRedeemOutcome::RejectedInsufficient);
        let ok_red = db
            .redeem_gift_voucher(1, 202_612, "GASTRO-XMAS-100", 4000, "Kaminhaus Bistro")
            .expect("redeem");
        assert_eq!(ok_red.remaining_minor, 6000);

        let camt = "<BkToCstmrStmt><Stmt><Ntry><Sts>BOOK</Sts><Amt Ccy=\"EUR\">1485.00</Amt><CdtDbtInd>CRDT</CdtDbtInd><BookgDt><Dt>2026-12-08</Dt></BookgDt><AcctSvcrRef>SPK-2026-991</AcctSvcrRef><NtryDtls><TxDtls><RmtInf><Ustrd>VOUCHER-GASTRO-XMAS-100</Ustrd></RmtInf></TxDtls></NtryDtls></Ntry></Stmt></BkToCstmrStmt>";
        let imp1 = db
            .import_camt053_bank_statement(1, 202_612, "DE89370400440532013000", camt)
            .expect("camt 1");
        assert_eq!(imp1.imported, 1);
        assert_eq!(imp1.matched_invoices, 1);
        let imp2 = db
            .import_camt053_bank_statement(1, 202_612, "DE89370400440532013000", camt)
            .expect("camt 2 replay");
        assert_eq!(imp2.imported, 0);
        assert_eq!(imp2.duplicates, 1);

        let sepa_blocked = db
            .create_sepa_pain001_batch(
                1,
                202_612,
                &SepaBatchRequest {
                    msg_id: "SEPA-2026-01".to_owned(),
                    execution_date: "2026-12-09".to_owned(),
                    debtor_name: "Alpine Gastro Group GmbH".to_owned(),
                    debtor_iban: "DE89370400440532013000".to_owned(),
                    creditor_name: "Metro Cash and Carry GmbH".to_owned(),
                    creditor_iban: "DE12500105170648489890".to_owned(),
                    amount_minor: 250_000,
                    threshold_minor: 100_000,
                    remittance_info: "RE-2026-8812".to_owned(),
                    passkey_cosigned: false,
                },
            )
            .expect("sepa blocked");
        assert_eq!(sepa_blocked.outcome, SepaBatchOutcome::RejectedNeedsDualControl);

        let datev = db.export_datev_extf_csv(1).expect("datev");
        assert!(datev.starts_with("\"EXTF\";700;21;\"Buchungsstapel\""));

        db.register_security_passkey(1, "yubikey-owner-1", "Owner Hardware Key", Role::Owner, "abcd1234")
            .expect("reg pk");
        assert!(db.verify_passkey_assertion(1, "yubikey-owner-1", 1).expect("pk 1"));
        assert!(!db.verify_passkey_assertion(1, "yubikey-owner-1", 1).expect("pk replay"));
        let pol_waiter = db
            .evaluate_and_log_policy(1, Role::WaiterPos, Action::ExportPii, true)
            .expect("pol");
        assert_eq!(pol_waiter.decision, PolicyDecision::Deny);

        let doc_res = db
            .ingest_and_autosort_document(
                1,
                None,
                &DocIngestRequest {
                    original_filename: "IMG_9912.txt".to_owned(),
                    raw_bytes: b"Metro Cash & Carry GmbH\nRechnung RE-2026-8812\nDatum: 14.11.2026\nObjekt: North Hall\nGesamtbetrag Brutto: 1.482,50 EUR".to_vec(),
                    text_override: None,
                    hint: None,
                    classifier_source: "builtin".to_owned(),
                },
            )
            .expect("doc ingest");
        assert_eq!(doc_res.outcome, DocIngestOutcome::Stored);
        assert!(doc_res.document.canonical_rel_path.starts_with("2026/01_Eingangsrechnungen/2026-11-14_North-Hall_"));
        assert_eq!(doc_res.document.retention_years, 8);

        let dup_res = db
            .ingest_and_autosort_document(
                1,
                None,
                &DocIngestRequest {
                    original_filename: "copy_again.txt".to_owned(),
                    raw_bytes: b"Metro Cash & Carry GmbH\nRechnung RE-2026-8812\nDatum: 14.11.2026\nObjekt: North Hall\nGesamtbetrag Brutto: 1.482,50 EUR".to_vec(),
                    text_override: None,
                    hint: None,
                    classifier_source: "builtin".to_owned(),
                },
            )
            .expect("doc dup");
        assert_eq!(dup_res.outcome, DocIngestOutcome::DuplicateExisting);

        let hits = db.search_doc_vault(1, "North Hall").expect("fts search");
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].doc_ref, "RE-2026-8812");

        let del = db
            .mutate_doc_vault(1, doc_res.document.id, DocMutation::Delete, None)
            .expect("gobd del");
        assert_eq!(del, DocMutationOutcome::DenyGobdImmutable);

        let rep = db.verify_all().expect("verify_all");
        assert!(rep.ok, "issues: {:?}", rep.issues);
        assert_eq!(rep.total_debit_minor, rep.total_credit_minor);
    }
}
