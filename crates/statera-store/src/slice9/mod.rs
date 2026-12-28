//! Slice S9 Persistence: Unified ERP + CRM Operational Engine.

pub(crate) mod banquet_reports;
pub(crate) mod banquet_v17;
pub use banquet_reports::{BanquetSearchFilter, KitchenPrepEntry, KitchenPrepReport};
pub use banquet_v17::{
    BanquetExtendedMeta, UpdateBanquetExtended, default_banquet_deadlines,
    evaluate_portal_clawback_warning, evaluate_seating_capacity_warning,
};
pub(crate) mod chatter_banquet;
pub use chatter_banquet::banquet_rooms_conflict;
mod contacts_bank;
mod esign;
mod hr_ledger;
pub(crate) mod pos_floor;
pub mod pos_partial_split;
pub use pos_floor::berlin_today_and_hhmm;
pub use pos_partial_split::{PartialCheckoutOutcome, compute_pos_item_vat_buckets, scale_vat_buckets_proportional};

/// Current wall-clock time in `Europe/Berlin` (`CET` UTC+1 / `CEST` UTC+2).
pub fn berlin_now() -> chrono::DateTime<chrono::Utc> { pos_floor::utc_to_berlin(chrono::Utc::now()) }
/// Current `(year, month, day)` in `Europe/Berlin` local time.
pub fn berlin_today_ymd() -> (i32, u32, u32) { use chrono::Datelike as _; let b = berlin_now(); (b.year(), b.month(), b.day()) }
/// `Europe/Berlin` local date `YYYY-MM-DD` offset by `days`.
pub fn berlin_today_plus_days(days: i64) -> String { (berlin_now().date_naive() + chrono::Duration::days(days)).format("%Y-%m-%d").to_string() }
/// Convert an RFC 3339 timestamp to its `Europe/Berlin` local `YYYY-MM-DD` date (falling back to leading 10 chars).
pub fn rfc3339_to_berlin_date(ts: &str) -> String {
    chrono::DateTime::parse_from_rfc3339(ts.trim()).map_or_else(|_| ts.trim().get(..10).unwrap_or("").to_owned(), |dt| pos_floor::utc_to_berlin(dt.with_timezone(&chrono::Utc)).format("%Y-%m-%d").to_string())
}
/// Convert an RFC 3339 timestamp to its `Europe/Berlin` local hour (`0..=23`).
pub fn rfc3339_to_berlin_hour(ts: &str) -> Option<u32> {
    use chrono::Timelike as _;
    chrono::DateTime::parse_from_rfc3339(ts.trim()).ok().map(|dt| pos_floor::utc_to_berlin(dt.with_timezone(&chrono::Utc)).hour()).or_else(|| ts.trim().get(11..13).and_then(|h| h.parse().ok()))
}
mod pos_reservations;
mod workflows;

use serde::{Deserialize, Serialize};
use statera_core::{CompanyId, MinorUnits};

use crate::db::{StateraDb, StoreError};

/// Fiscal runtime mode for German `KassenSichV` POS enforcement (`D3`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FiscalMode {
    /// Production German fiscal mode: refuses POS checkout without a real BSI-certified TSE stamp.
    DeProd,
    /// Explicit development/sandbox mode: stamps receipts honestly as `sandbox_unverified` (`certified_bsi = false`).
    DevSandbox,
}

impl FiscalMode {
    pub fn parse(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "dev_sandbox" | "dev-sandbox" | "sandbox" => Self::DevSandbox,
            _ => Self::DeProd,
        }
    }

    pub fn from_env() -> Self {
        Self::parse(&std::env::var("STATERA_FISCAL_MODE").unwrap_or_default())
    }

    /// True ONLY when `STATERA_FISCAL_MODE` is explicitly set in the process environment
    /// to a non-sandbox production value (so unset env does not clobber explicit `DevSandbox` mode).
    pub fn env_explicit_de_prod() -> bool {
        std::env::var("STATERA_FISCAL_MODE")
            .is_ok_and(|v| !v.trim().is_empty() && Self::parse(&v) == Self::DeProd)
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::DeProd => "de_prod",
            Self::DevSandbox => "dev_sandbox",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChatterRow {
    pub id: u64,
    pub company_id: CompanyId,
    pub record_type: String,
    pub record_id: u64,
    pub kind: String,
    pub author: String,
    pub body: String,
    pub due_date: String,
    pub done: bool,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BanquetBookingRow {
    pub id: u64,
    pub company_id: CompanyId,
    pub venue_name: String,
    pub room_name: String,
    pub title: String,
    pub contact_id: Option<u64>,
    pub opportunity_id: Option<u64>,
    pub contact_name: String,
    pub event_type: String,
    pub guests: u64,
    pub occ_from: String,
    pub occ_until: String,
    pub event_start: String,
    pub event_end: String,
    pub state: String,
    #[serde(default)]
    pub option_expires_at: String,
    pub notes: String,
    pub created_at: String,
    #[serde(flatten)]
    pub ext: BanquetExtendedMeta,
}

#[derive(Debug, Clone, Deserialize)]
pub struct NewBanquetBooking {
    pub venue_name: String,
    pub room_name: String,
    pub title: String,
    #[serde(default)] pub contact_id: Option<u64>,
    #[serde(default)] pub opportunity_id: Option<u64>,
    #[serde(default)] pub contact_name: String,
    #[serde(default)] pub event_type: String,
    #[serde(default)] pub guests: u64,
    pub occ_from: String,
    pub occ_until: String,
    #[serde(default)] pub event_start: String,
    #[serde(default)] pub event_end: String,
    #[serde(default = "default_anfrage")] pub state: String,
    #[serde(default)] pub option_expires_at: String,
    #[serde(default)] pub notes: String,
}

fn default_anfrage() -> String { "anfrage".to_owned() }

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ContactMetaRow {
    pub contact_id: u64,
    pub lead_score: u64,
    pub segment: String,
    pub company_name: String,
    pub preferred_venue: String,
    pub notes: String,
    pub custom_fields_json: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InboxSnippetRow {
    pub id: u64,
    pub title: String,
    pub channel: String,
    pub body: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PosCheckItem {
    pub menu_item_id: u64,
    pub name: String,
    pub qty: u64,
    pub unit_minor: MinorUnits,
    pub vat_bps: u32,
    #[serde(default)]
    pub course: String,
    #[serde(default)]
    pub seat_no: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PosTableReservationRow {
    pub id: u64,
    pub company_id: CompanyId,
    pub table_id: u64,
    pub venue_name: String,
    pub table_label: String,
    pub guest_name: String,
    pub guest_email: String,
    pub guest_phone: String,
    pub party_size: u64,
    pub res_date: String,
    pub start_time: String,
    pub end_time: String,
    pub status: String,
    pub notes: String,
    #[serde(default)]
    pub dietary_tags: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct NewTableReservation {
    pub table_id: u64,
    pub guest_name: String,
    #[serde(default)] pub guest_email: String,
    #[serde(default)] pub guest_phone: String,
    pub party_size: u64,
    pub res_date: String,
    pub start_time: String,
    pub end_time: String,
    #[serde(default)] pub notes: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PosTableRow {
    pub id: u64,
    pub company_id: CompanyId,
    pub venue_name: String,
    pub floor_name: String,
    pub table_number: u64,
    pub label: String,
    pub seats: u64,
    pub x_pct: u64,
    pub y_pct: u64,
    pub shape: String,
    pub status: String,
    pub guest_count: u64,
    pub check_note: String,
    pub items: Vec<PosCheckItem>,
    pub check_total_minor: MinorUnits,
    #[serde(default)]
    pub paid_minor: MinorUnits,
    #[serde(default)]
    pub active_reservation: Option<PosTableReservationRow>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SignTemplateRow {
    pub id: u64,
    pub company_id: CompanyId,
    pub title: String,
    pub category: String,
    pub body_markdown: String,
    pub fields_json: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SignRequestRow {
    pub id: u64,
    pub company_id: CompanyId,
    pub template_id: u64,
    pub title: String,
    pub signer_name: String,
    pub signer_email: String,
    pub opportunity_id: Option<u64>,
    pub token: String,
    pub status: String,
    pub signature_text: String,
    pub signed_at: Option<String>,
    pub audit_hash_hex: String,
    pub vault_doc_id: Option<u64>,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorkflowRuleRow {
    pub id: u64,
    pub company_id: CompanyId,
    pub name: String,
    pub description: String,
    pub trigger_event: String,
    pub condition_summary: String,
    pub steps_json: String,
    pub active: bool,
    pub run_count: u64,
    pub last_run_at: Option<String>,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorkflowRunRow {
    pub id: u64,
    pub rule_id: u64,
    pub contact_id: Option<u64>,
    pub outcome: String,
    pub trace: Vec<String>,
    pub ran_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StaffEmployeeRow {
    pub id: u64,
    pub company_id: CompanyId,
    pub name: String,
    pub role: String,
    pub venue_name: String,
    pub email: String,
    pub hourly_rate_minor: MinorUnits,
    pub active: bool,
    pub checked_in: bool,
    pub last_clock_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StaffShiftRow {
    pub id: u64,
    pub company_id: CompanyId,
    pub employee_id: Option<u64>,
    pub employee_name: String,
    pub venue_name: String,
    pub role: String,
    pub shift_date: String,
    pub start_time: String,
    pub end_time: String,
    pub notes: String,
    pub published: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LedgerLineDetail {
    pub account_code: u64,
    pub account_name: String,
    pub debit_minor: MinorUnits,
    pub credit_minor: MinorUnits,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LedgerMoveDetail {
    pub id: u64,
    pub reference: String,
    pub state: String,
    pub total_debit_minor: MinorUnits,
    pub total_credit_minor: MinorUnits,
    pub created_at: String,
    pub lines: Vec<LedgerLineDetail>,
}

pub use workflows::is_berlin_quiet_window;

impl StateraDb {
    /// Unified schema is applied once on `StateraDb::open`; retained as a compatibility no-op.
    pub const fn ensure_slice9_tables(&self) -> Result<(), StoreError> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use statera_core::hospitality::DiningMode;
    use statera_core::pos::PaymentMethod;
    use statera_core::security::ConsolidationMode;
    use crate::slice8::NewMenuItem;

    #[test]
    fn slice9_cross_entity_banquet_pos_fiscal_mode_esign_and_dnd_workflows_e2e() {
        let mut db = StateraDb::open_in_memory().expect("open");
        db.init_company("Example Gastro GmbH", "DE", "hospitality", "DE299112233")
            .expect("init");
        let co2 = db
            .upsert_company_entity(
                "Example Venue Events GmbH",
                "GmbH",
                "DE299112244",
                "DE89370400440532013001",
                "Berlin",
                ConsolidationMode::ControlledFull,
                10_000,
            )
            .expect("co2");

        // 1. Cross-entity shared-room overlap guard
        let b1 = db
            .create_banquet_booking(
                1,
                &NewBanquetBooking {
                    venue_name: "North Hall".to_owned(),
                    room_name: "Seesaal".to_owned(),
                    title: "Hochzeit Becker".to_owned(),
                    contact_id: None,
                    opportunity_id: None,
                    contact_name: "Anna Becker".to_owned(),
                    event_type: "Hochzeit".to_owned(),
                    guests: 120,
                    occ_from: "2026-12-12T14:00".to_owned(),
                    occ_until: "2026-12-12T18:00".to_owned(),
                    event_start: "2026-12-12T15:00".to_owned(),
                    event_end: "2026-12-12T17:30".to_owned(),
                    state: "option".to_owned(),
                    option_expires_at: "2026-12-10".to_owned(),
                    notes: String::new(),
                },
            )
            .expect("b1");
        assert_eq!(b1.state, "option");
        assert_eq!(b1.option_expires_at, "2026-12-10");
        // Adjacent slot succeeds
        db.create_banquet_booking(
            co2.id,
            &NewBanquetBooking {
                venue_name: "North Hall".to_owned(),
                room_name: "Seesaal".to_owned(),
                title: "Firmenfeier Abend".to_owned(),
                contact_id: None,
                opportunity_id: None,
                contact_name: "Nordstern GmbH".to_owned(),
                event_type: "Firmenfeier".to_owned(),
                guests: 80,
                occ_from: "2026-12-12T18:00".to_owned(),
                occ_until: "2026-12-12T22:00".to_owned(),
                event_start: String::new(),
                event_end: String::new(),
                state: "bestaetigt".to_owned(),
                option_expires_at: String::new(),
                notes: String::new(),
            },
        )
        .expect("adjacent cross-entity allowed");
        // Overlapping cross-entity booking MUST fail with Conflict
        let cross_err = db
            .create_banquet_booking(
                co2.id,
                &NewBanquetBooking {
                    venue_name: "North Hall".to_owned(), room_name: "Seesaal".to_owned(),
                    title: "Double Book Attempt".to_owned(), contact_id: None, opportunity_id: None,
                    contact_name: "X".to_owned(), event_type: "Event".to_owned(), guests: 40,
                    occ_from: "2026-12-12T16:00".to_owned(), occ_until: "2026-12-12T20:00".to_owned(),
                    event_start: String::new(), event_end: String::new(), state: "bestaetigt".to_owned(),
                    option_expires_at: String::new(), notes: String::new(),
                },
            )
            .expect_err("cross-entity overlap must conflict");
        assert!(matches!(cross_err, StoreError::Conflict(_)));
        // Combinable hall conflict guard: "Seesaal + Galerie" conflicts with "Seesaal"
        let combo = NewBanquetBooking {
            venue_name: "North Hall".to_owned(), room_name: "Seesaal + Galerie".to_owned(),
            title: "Combined Hall Clash".to_owned(), contact_id: None, opportunity_id: None,
            contact_name: "Y".to_owned(), event_type: "Event".to_owned(), guests: 180,
            occ_from: "2026-12-12T15:00".to_owned(), occ_until: "2026-12-12T17:00".to_owned(),
            event_start: String::new(), event_end: String::new(), state: "bestaetigt".to_owned(),
            option_expires_at: String::new(), notes: String::new(),
        };
        assert!(matches!(db.create_banquet_booking(co2.id, &combo), Err(StoreError::Conflict(_))));

        // 2. POS DeProd refuses uncertified checkout; DevSandbox stamps certified_bsi = false honestly
        let item = db
            .add_menu_item(
                1,
                &NewMenuItem {
                    venue_name: "Kaminhaus Bistro".to_owned(),
                    category: "Hauptgerichte".to_owned(),
                    name: "Wiener Schnitzel".to_owned(),
                    price_minor: 2850,
                    dining_mode: DiningMode::DineIn,
                    allergens: "A,C,G".to_owned(),
                },
            )
            .expect("menu");
        let tid = db
            .upsert_pos_table(1, "Kaminhaus Bistro", "Kaminzimmer", 1, "Tisch 1", 4, 20, 25, "rect")
            .expect("table");
        db.save_pos_table_check(
            1,
            tid,
            2,
            "Fensterplatz",
            &[PosCheckItem {
                menu_item_id: item.id,
                name: item.name,
                qty: 2,
                unit_minor: item.price_minor,
                vat_bps: item.vat_bps,
                course: "Main".to_owned(),
                seat_no: Some(1),
            }],
        )
        .expect("check");
        assert!(
            db.checkout_pos_table(1, tid, PaymentMethod::Card, 300, None, FiscalMode::DeProd, None)
                .is_err()
        );
        let receipt = db
            .checkout_pos_table(1, tid, PaymentMethod::Card, 300, None, FiscalMode::DevSandbox, None)
            .expect("sandbox checkout");
        assert_eq!(receipt.amount_minor, 6000);
        assert!(!receipt.certified_bsi);

        // 3. E-Sign across non-default company works + GoBD archive
        let tmpl = db.upsert_sign_template(co2.id, "Bankettvertrag Example Venue", "Banquet", "Vertrag über Raumnutzung & Bewirtung.", r#"[{"label":"Unterschrift Kunde","required":true}]"#).expect("tmpl");
        let req = db.create_sign_request(co2.id, tmpl.id, "Vertrag Hochzeit", "Anna Becker", "becker@example.de", None).expect("req");
        let signed = db.complete_sign_request(&req.token, "Anna Becker", "/s/ Anna Becker", None).expect("signed");
        assert!(signed.status == "signed" && signed.vault_doc_id.is_some());

        // 4. Workflow requires growth-automation module + DND / missing consent HALTS with 0 steps executed!
        let c = db.upsert_crm_contact(1, "No Consent Guest", "noconsent@example.de", "+49170111222", "web", None).expect("contact");
        let wf = db.upsert_workflow_rule(1, "Promo Blast", "Send promo", "deal.created", "promo", r#"[{"kind":"email","label":"Send promo email"}]"#, true).expect("wf");
        assert!(matches!(db.execute_workflow_rule_with_quiet(1, wf.id, Some(c.id), Some(false)), Err(StoreError::Forbidden(_))));
        db.set_company_module(1, "growth-automation", true, false).expect("enable growth");
        let run = db.execute_workflow_rule_with_quiet(1, wf.id, Some(c.id), Some(false)).expect("run");
        assert!(run.outcome.starts_with("blocked:") && !run.trace.iter().any(|l| l.contains("-> OK")), "got {}", run.outcome);

        let rep = db.verify_all().expect("verify");
        assert!(rep.ok, "verify issues: {:?}", rep.issues);
    }
}
