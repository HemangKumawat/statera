//! Deep NGO funds, grants, memberships, volunteer stipends, courses, `ZPP` packets, and `USC` partner check-ins.

#![forbid(unsafe_code)]

use rusqlite::{OptionalExtension as _, Row, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use statera_core::CompanyId;
use statera_core::ngo::{
    DonationReceiptKind, FundSpendOutcome, NgoSphere, StipendKind, StipendOutcome,
    ZppPacketOutcome, check_sphere_spend, check_stipend_cap, eval_donation_receipt,
    eval_zpp_packet, normalize_german_name,
};

use super::{col_bool, col_u32, col_u64, default_true, list_rows, now_rfc3339, req_non_empty};
use crate::db::{StateraDb, StoreError, to_i64, to_u64};

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct RecordDonationInput {
    pub donor_name: String, pub donor_email: String,
    #[serde(default = "default_ideell")] pub sphere: String,
    pub amount_cents: u64, pub purpose: String, pub paid_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NgoDonationRow {
    pub id: u64, pub company_id: CompanyId, pub donor_name: String, pub donor_email: String,
    pub sphere: String, pub amount_cents: u64, pub receipt_kind: String, pub receipt_number: String,
    pub purpose: String, pub paid_at: String, pub created_at: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct CreateGrantInput {
    pub title: String, pub funder: String,
    #[serde(default = "default_ideell")] pub sphere: String,
    #[serde(default = "default_true")] pub restricted: bool,
    pub budget_cents: u64, pub cofunding_cents: u64, pub deadline_date: String, pub prerequisites: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NgoGrantRow {
    pub id: u64, pub company_id: CompanyId, pub title: String, pub funder: String, pub sphere: String,
    pub restricted: bool, pub budget_cents: u64, pub spent_cents: u64, pub cofunding_cents: u64,
    pub deadline_date: String, pub prerequisites: String, pub status: String, pub created_at: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct SpendGrantInput { pub spend_sphere: String, pub amount_cents: u64, pub description: String }

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NgoGrantSpendRow {
    pub id: u64, pub grant_id: u64, pub spend_sphere: String, pub amount_cents: u64,
    pub description: String, pub created_at: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct UpsertMemberInput {
    pub full_name: String, pub email: String,
    #[serde(default = "default_tier")] pub tier: String,
    pub annual_dues_cents: u64, pub included_course_credits: u64, pub sepa_mandate_ref: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NgoMemberRow {
    pub id: u64, pub company_id: CompanyId, pub full_name: String, pub normalized_name: String,
    pub email: String, pub tier: String, pub annual_dues_cents: u64, pub included_course_credits: u64,
    pub used_course_credits: u64, pub sepa_mandate_ref: String, pub active: bool, pub created_at: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct RecordStipendInput {
    pub volunteer_name: String, pub kind: String, pub tax_year: u32, pub amount_cents: u64, pub note: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NgoStipendRow {
    pub id: u64, pub company_id: CompanyId, pub volunteer_name: String, pub kind: String,
    pub tax_year: u32, pub amount_cents: u64, pub ytd_after_cents: u64, pub annual_cap_cents: u64,
    pub note: String, pub created_at: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct CreateCourseInput {
    pub title: String, pub track_level: String, pub zpp_course_id: String, pub zpp_certified: bool,
    pub primary_teacher: String, pub fallback_teacher: String, pub total_units: u64, pub fee_cents: u64,
    pub starts_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NgoCourseRow {
    pub id: u64, pub company_id: CompanyId, pub title: String, pub track_level: String,
    pub zpp_course_id: String, pub zpp_certified: bool, pub primary_teacher: String,
    pub fallback_teacher: String, pub total_units: u64, pub fee_cents: u64, pub starts_at: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct IssueZppPacketInput {
    pub course_id: u64, pub participant_name: String, pub participant_dob: String,
    pub participant_address: String, pub insurer_name: String, pub paid_fee_cents: u64,
    pub paid_receipt_ref: String, pub attended_units: u64, pub total_units: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NgoZppPacketRow {
    pub id: u64, pub company_id: CompanyId, pub course_id: u64, pub zpp_course_id: String,
    pub participant_name: String, pub insurer_name: String, pub paid_fee_cents: u64,
    pub paid_receipt_ref: String, pub attended_units: u64, pub total_units: u64,
    pub packet_number: String, pub issued_at: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct PartnerCheckinInput {
    pub course_id: u64,
    #[serde(default = "default_usc")] pub partner_network: String,
    pub member_external_id: String, pub member_name: String,
    #[serde(default = "default_checked_in")] pub status: String,
    pub payout_cents: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NgoPartnerCheckinRow {
    pub id: u64, pub company_id: CompanyId, pub course_id: u64, pub partner_network: String,
    pub member_external_id: String, pub member_name: String, pub status: String,
    pub payout_cents: u64, pub checked_in_at: String,
}

fn default_ideell() -> String { "ideell".to_owned() }
fn default_tier() -> String { "standard".to_owned() }
fn default_usc() -> String { "urban_sports_club".to_owned() }
fn default_checked_in() -> String { "checked_in".to_owned() }

fn map_member(r: &Row<'_>) -> rusqlite::Result<NgoMemberRow> {
    Ok(NgoMemberRow {
        id: col_u64(r, 0)?, company_id: col_u64(r, 1)?, full_name: r.get(2)?, normalized_name: r.get(3)?,
        email: r.get(4)?, tier: r.get(5)?, annual_dues_cents: col_u64(r, 6)?,
        included_course_credits: col_u64(r, 7)?, used_course_credits: col_u64(r, 8)?,
        sepa_mandate_ref: r.get(9)?, active: col_bool(r, 10)?, created_at: r.get(11)?,
    })
}

impl StateraDb {
    /// Record a donation after validating `§ 10b EStG` receipt eligibility.
    pub fn ngo_record_donation(&mut self, cid: CompanyId, input: &RecordDonationInput) -> Result<NgoDonationRow, StoreError> {
        let donor_name = req_non_empty(&input.donor_name, "donation donor_name must not be empty")?;
        let sphere = NgoSphere::parse_loose(&input.sphere)
            .ok_or_else(|| StoreError::Integrity(format!("unknown SKR42 sphere '{}'", input.sphere)))?;
        let receipt_kind = match eval_donation_receipt(sphere, input.amount_cents) {
            DonationReceiptKind::SimplifiedProof => "simplified_proof",
            DonationReceiptKind::Formal10bReceipt => "formal_10b_receipt",
            DonationReceiptKind::DenyZeroAmount => return Err(StoreError::Integrity("donation amount_cents must be > 0".to_owned())),
            DonationReceiptKind::DenyCommercialSphere => return Err(StoreError::Integrity("§ 10b EStG block: commercial (wirtschaftlich) sphere cannot issue tax-deductible receipts".to_owned())),
        };
        let now = now_rfc3339();
        let paid_at = if input.paid_at.trim().is_empty() { now.clone() } else { input.paid_at.trim().to_owned() };
        let (by, bm, _) = crate::slice9::berlin_today_ymd();
        let paid_bday = crate::slice9::rfc3339_to_berlin_date(&paid_at);
        let yyyymm: u64 = paid_bday.get(..7).and_then(|s| s.replace('-', "").parse::<u64>().ok())
            .filter(|&p| (199_001..=210_012).contains(&p))
            .unwrap_or_else(|| u64::try_from(by.max(2026)).unwrap_or(2026) * 100 + u64::from(bm));
        let (id, receipt_number) = self.run_atomic_tx("ngo_record_donation", |db| {
            let comp = db.get_company(cid)?;
            db.conn_mut().execute(
                "INSERT INTO ngo_donations (company_id, donor_name, donor_email, sphere, amount_cents, receipt_kind, receipt_number, purpose, paid_at, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, '', ?7, ?8, ?9)",
                params![to_i64(cid)?, donor_name, input.donor_email.trim(), sphere.as_str(), to_i64(input.amount_cents)?, receipt_kind, input.purpose.trim(), paid_at, now],
            )?;
            let row_id = db.conn_ref().last_insert_rowid();
            let id = to_u64(row_id)?;
            let prefix = if receipt_kind == "formal_10b_receipt" { "ZB10B" } else { "VN300" };
            let year_str = paid_bday.get(..4).filter(|s| s.chars().all(|c| c.is_ascii_digit())).map_or_else(|| format!("{by:04}"), ToOwned::to_owned);
            let receipt_number = format!("{prefix}-{year_str}-{id:06}");
            db.conn_mut().execute("UPDATE ngo_donations SET receipt_number = ?1 WHERE id = ?2", params![receipt_number, row_id])?;
            let preset_lc = comp.preset.to_ascii_lowercase();
            let is_skr42 = Self::is_skr42_preset(&preset_lc);
            let is_skr04 = !is_skr42 && Self::is_skr04_preset(&preset_lc);
            let is_skr03 = !is_skr42 && !is_skr04;
            let bank_acc = if is_skr03 { 1200_u64 } else { 1800_u64 };
            let (rev_acc, parent_acc, rev_label_de) = if is_skr03 {
                match sphere {
                    NgoSphere::Wirtschaftlich => (8400_u64, 8000_i64, "Wirtschaftlicher Geschaeftsbetrieb 19%"),
                    _ => (8100_u64, 8000_i64, "Spenden / Steuerfreie Ertraege"),
                }
            } else if is_skr04 {
                match sphere {
                    NgoSphere::Wirtschaftlich => (4400_u64, 4000_i64, "Wirtschaftlicher Geschaeftsbetrieb 19%"),
                    _ => (4100_u64, 4000_i64, "Spenden / Steuerfreie Ertraege"),
                }
            } else {
                match sphere {
                    NgoSphere::Ideell => (4120_u64, 4000_i64, "Spenden (Ideeller Bereich)"),
                    NgoSphere::Vermoegensverwaltung => (4210_u64, 4000_i64, "Ertraege Vermoegensverwaltung"),
                    NgoSphere::Zweckbetrieb => (4410_u64, 4000_i64, "Zweckbetrieb Kurs- & Seminargebuehren"),
                    NgoSphere::Wirtschaftlich => (4610_u64, 4000_i64, "Wirtschaftlicher Geschaeftsbetrieb 19%"),
                }
            };
            db.conn_mut().execute(
                "INSERT OR IGNORE INTO accounts (company_id, code, parent_code, name_en, name_de, kind) VALUES (?1, ?2, NULL, 'Bank', 'Bank', 'asset_cash')",
                params![to_i64(cid)?, to_i64(bank_acc)?],
            )?;
            db.conn_mut().execute(
                "INSERT INTO accounts (company_id, code, parent_code, name_en, name_de, kind) VALUES (?1, ?2, ?3, 'NGO Donation Revenue', ?4, 'income')
                 ON CONFLICT(company_id, code) WHERE code IS NOT NULL DO UPDATE SET parent_code = excluded.parent_code, name_de = excluded.name_de, kind = 'income'",
                params![to_i64(cid)?, to_i64(rev_acc)?, parent_acc, rev_label_de],
            )?;
            let draft = statera_core::ledger::JournalMove {
                id: 0, company_id: cid, period_id: yyyymm, state: statera_core::ledger::MoveState::Draft,
                reference: format!("NGO-{receipt_number}"),
                lines: vec![
                    statera_core::ledger::JournalLine { company_id: cid, account_id: bank_acc, debit: input.amount_cents, credit: 0, label: format!("Spende {donor_name}") },
                    statera_core::ledger::JournalLine { company_id: cid, account_id: rev_acc, debit: 0, credit: input.amount_cents, label: format!("{receipt_number} {}", input.purpose.trim()) },
                ],
            };
            db.post_journal_move(&format!("ngo-donation:{cid}:{id}"), &draft)?;
            Ok((id, receipt_number))
        })?;
        let _ = self.fire_omarchy_workflows_for_event(cid, "ngo.donation.recorded", &serde_json::json!({ "donation_id": id, "donor": donor_name, "amount_cents": input.amount_cents, "sphere": sphere.as_str(), "receipt_number": receipt_number }));
        Ok(NgoDonationRow {
            id, company_id: cid, donor_name: donor_name.to_owned(), donor_email: input.donor_email.trim().to_owned(),
            sphere: sphere.as_str().to_owned(), amount_cents: input.amount_cents,
            receipt_kind: receipt_kind.to_owned(), receipt_number, purpose: input.purpose.trim().to_owned(),
            paid_at, created_at: now,
        })
    }

    pub fn ngo_list_donations(&self, cid: CompanyId) -> Result<Vec<NgoDonationRow>, StoreError> {
        list_rows(self.conn_ref(), "SELECT id, company_id, donor_name, donor_email, sphere, amount_cents, receipt_kind, receipt_number, purpose, paid_at, created_at FROM ngo_donations WHERE company_id = ?1 ORDER BY id DESC", cid, |r| {
            Ok(NgoDonationRow {
                id: col_u64(r, 0)?, company_id: col_u64(r, 1)?, donor_name: r.get(2)?, donor_email: r.get(3)?,
                sphere: r.get(4)?, amount_cents: col_u64(r, 5)?, receipt_kind: r.get(6)?, receipt_number: r.get(7)?,
                purpose: r.get(8)?, paid_at: r.get(9)?, created_at: r.get(10)?,
            })
        })
    }

    pub fn ngo_create_grant(&mut self, cid: CompanyId, input: &CreateGrantInput) -> Result<NgoGrantRow, StoreError> {
        let title = req_non_empty(&input.title, "grant title is required")?;
        let funder = req_non_empty(&input.funder, "grant funder is required")?;
        if input.budget_cents == 0 { return Err(StoreError::Integrity("grant budget_cents must be > 0".to_owned())); }
        let sphere = NgoSphere::parse_loose(&input.sphere)
            .ok_or_else(|| StoreError::Integrity(format!("unknown SKR42 sphere '{}'", input.sphere)))?;
        let now = now_rfc3339();
        self.conn_mut().execute(
            "INSERT INTO ngo_grants (company_id, title, funder, sphere, restricted, budget_cents, spent_cents, cofunding_cents, deadline_date, prerequisites, status, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, 0, ?7, ?8, ?9, 'active', ?10)",
            params![to_i64(cid)?, title, funder, sphere.as_str(), i64::from(input.restricted), to_i64(input.budget_cents)?, to_i64(input.cofunding_cents)?, input.deadline_date.trim(), input.prerequisites.trim(), now],
        )?;
        Ok(NgoGrantRow {
            id: to_u64(self.conn_ref().last_insert_rowid())?, company_id: cid, title: title.to_owned(),
            funder: funder.to_owned(), sphere: sphere.as_str().to_owned(), restricted: input.restricted,
            budget_cents: input.budget_cents, spent_cents: 0, cofunding_cents: input.cofunding_cents,
            deadline_date: input.deadline_date.trim().to_owned(), prerequisites: input.prerequisites.trim().to_owned(),
            status: "active".to_owned(), created_at: now,
        })
    }

    pub fn ngo_list_grants(&self, cid: CompanyId) -> Result<Vec<NgoGrantRow>, StoreError> {
        list_rows(self.conn_ref(), "SELECT id, company_id, title, funder, sphere, restricted, budget_cents, spent_cents, cofunding_cents, deadline_date, prerequisites, status, created_at FROM ngo_grants WHERE company_id = ?1 ORDER BY id DESC", cid, |r| {
            Ok(NgoGrantRow {
                id: col_u64(r, 0)?, company_id: col_u64(r, 1)?, title: r.get(2)?, funder: r.get(3)?,
                sphere: r.get(4)?, restricted: col_bool(r, 5)?, budget_cents: col_u64(r, 6)?,
                spent_cents: col_u64(r, 7)?, cofunding_cents: col_u64(r, 8)?, deadline_date: r.get(9)?,
                prerequisites: r.get(10)?, status: r.get(11)?, created_at: r.get(12)?,
            })
        })
    }

    /// Spend from a grant enforcing `§ 55 AO` `SKR42` 4-sphere isolation, budget conservation, and balanced GL posting.
    pub fn ngo_spend_grant(&mut self, cid: CompanyId, grant_id: u64, input: &SpendGrantInput) -> Result<NgoGrantSpendRow, StoreError> {
        let spend_sphere = NgoSphere::parse_loose(&input.spend_sphere)
            .ok_or_else(|| StoreError::Integrity(format!("unknown spend_sphere '{}'", input.spend_sphere)))?;
        let (company_i64, grant_i64, now, desc) = (to_i64(cid)?, to_i64(grant_id)?, now_rfc3339(), input.description.trim().to_owned());
        let id = self.run_atomic_tx("ngo_spend_grant", |db| {
            let meta: Option<(String, bool, u64, u64)> = db.conn_ref().query_row(
                "SELECT sphere, restricted, budget_cents, spent_cents FROM ngo_grants WHERE id = ?1 AND company_id = ?2",
                params![grant_i64, company_i64], |r| Ok((r.get(0)?, col_bool(r, 1)?, col_u64(r, 2)?, col_u64(r, 3)?)),
            ).optional()?;
            let Some((grant_sphere_raw, restricted, budget_cents, spent_cents)) = meta else {
                return Err(StoreError::NotFound(format!("NGO grant #{grant_id}")));
            };
            let grant_sphere = NgoSphere::parse_loose(&grant_sphere_raw)
                .ok_or_else(|| StoreError::Integrity(format!("corrupt grant sphere '{grant_sphere_raw}'")))?;
            match check_sphere_spend(restricted, grant_sphere, spend_sphere, budget_cents, spent_cents, input.amount_cents) {
                FundSpendOutcome::Allow => {}
                FundSpendOutcome::DenyZeroAmount => return Err(StoreError::Integrity("grant spend amount_cents must be > 0".to_owned())),
                FundSpendOutcome::DenyWrongSphere => return Err(StoreError::Integrity(format!("§ 55 AO restricted-fund block: grant is restricted to '{}', cannot spend in '{}'", grant_sphere.as_str(), spend_sphere.as_str()))),
                FundSpendOutcome::DenyBudgetExceeded => return Err(StoreError::Integrity(format!("§ 55 AO budget block: spend {} exceeds remaining {}", input.amount_cents, budget_cents.saturating_sub(spent_cents)))),
            }
            db.conn_mut().execute("UPDATE ngo_grants SET spent_cents = ?1 WHERE id = ?2 AND company_id = ?3", params![to_i64(spent_cents.saturating_add(input.amount_cents))?, grant_i64, company_i64])?;
            db.conn_mut().execute("INSERT INTO ngo_grant_spends (company_id, grant_id, spend_sphere, amount_cents, description, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6)", params![company_i64, grant_i64, spend_sphere.as_str(), to_i64(input.amount_cents)?, desc, now])?;
            let sid = to_u64(db.conn_ref().last_insert_rowid())?;
            db.post_ngo_grant_spend_gl(cid, sid, grant_id, spend_sphere, input.amount_cents, &desc)?;
            Ok(sid)
        })?;
        Ok(NgoGrantSpendRow { id, grant_id, spend_sphere: spend_sphere.as_str().to_owned(), amount_cents: input.amount_cents, description: desc, created_at: now })
    }

    pub fn ngo_upsert_member(&mut self, cid: CompanyId, input: &UpsertMemberInput) -> Result<NgoMemberRow, StoreError> {
        let full_name = req_non_empty(&input.full_name, "member full_name must not be empty")?;
        let (normalized_name, email, company_i64) = (normalize_german_name(full_name), input.email.trim().to_ascii_lowercase(), to_i64(cid)?);
        let existing: Option<i64> = self.conn_ref().query_row(
            "SELECT id FROM ngo_members WHERE company_id = ?1 AND ((?2 != '' AND lower(email) = ?2) OR (?2 = '' AND normalized_name = ?3)) LIMIT 1",
            params![company_i64, email, normalized_name], |r| r.get(0),
        ).optional()?;
        let target_id = if let Some(eid) = existing {
            self.conn_mut().execute(
                "UPDATE ngo_members SET full_name = ?1, normalized_name = ?2, email = ?3, tier = ?4, annual_dues_cents = ?5, included_course_credits = ?6, sepa_mandate_ref = ?7, active = 1 WHERE id = ?8 AND company_id = ?9",
                params![full_name, normalized_name, email, input.tier.trim(), to_i64(input.annual_dues_cents)?, to_i64(input.included_course_credits)?, input.sepa_mandate_ref.trim(), eid, company_i64],
            )?;
            eid
        } else {
            self.conn_mut().execute(
                "INSERT INTO ngo_members (company_id, full_name, normalized_name, email, tier, annual_dues_cents, included_course_credits, used_course_credits, sepa_mandate_ref, active, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 0, ?8, 1, ?9)",
                params![company_i64, full_name, normalized_name, email, input.tier.trim(), to_i64(input.annual_dues_cents)?, to_i64(input.included_course_credits)?, input.sepa_mandate_ref.trim(), now_rfc3339()],
            )?;
            self.conn_ref().last_insert_rowid()
        };
        self.conn_ref().query_row("SELECT id, company_id, full_name, normalized_name, email, tier, annual_dues_cents, included_course_credits, used_course_credits, sepa_mandate_ref, active, created_at FROM ngo_members WHERE id = ?1", params![target_id], map_member).map_err(StoreError::from)
    }

    pub fn ngo_list_members(&self, cid: CompanyId) -> Result<Vec<NgoMemberRow>, StoreError> {
        list_rows(self.conn_ref(), "SELECT id, company_id, full_name, normalized_name, email, tier, annual_dues_cents, included_course_credits, used_course_credits, sepa_mandate_ref, active, created_at FROM ngo_members WHERE company_id = ?1 ORDER BY id DESC", cid, map_member)
    }

    /// Record a volunteer stipend enforcing `§ 3 Nr. 26a` (`€840`) and `§ 3 Nr. 26` (`€3,000`) annual caps + balanced GL move.
    pub fn ngo_record_stipend(&mut self, cid: CompanyId, input: &RecordStipendInput) -> Result<NgoStipendRow, StoreError> {
        let vol = req_non_empty(&input.volunteer_name, "stipend volunteer_name must not be empty")?.to_owned();
        let kind = StipendKind::parse_loose(&input.kind)
            .ok_or_else(|| StoreError::Integrity(format!("unknown stipend kind '{}'", input.kind)))?;
        let (norm_vol, company_i64, now, note) = (normalize_german_name(&vol), to_i64(cid)?, now_rfc3339(), input.note.trim().to_owned());
        let (id, ytd_after) = self.run_atomic_tx("ngo_record_stipend", |db| {
            let ytd_raw: i64 = db.conn_ref().query_row(
                "SELECT COALESCE(SUM(amount_cents), 0) FROM ngo_stipends WHERE company_id = ?1 AND normalized_volunteer = ?2 AND kind = ?3 AND tax_year = ?4",
                params![company_i64, norm_vol, kind.as_str(), i64::from(input.tax_year)], |r| r.get(0),
            )?;
            let ytd_cents = u64::try_from(ytd_raw).unwrap_or(0);
            match check_stipend_cap(kind, ytd_cents, input.amount_cents) {
                StipendOutcome::Allow => {}
                StipendOutcome::DenyZeroAmount => return Err(StoreError::Integrity("stipend amount_cents must be > 0".to_owned())),
                StipendOutcome::DenyCapExceeded => return Err(StoreError::Integrity(format!("§ 3 Nr. 26/26a cap exceeded for {}: YTD {} + {} > {}", kind.as_str(), ytd_cents, input.amount_cents, kind.annual_cap_cents()))),
            }
            let ytd_after = ytd_cents.saturating_add(input.amount_cents);
            db.conn_mut().execute(
                "INSERT INTO ngo_stipends (company_id, volunteer_name, normalized_volunteer, kind, tax_year, amount_cents, ytd_after_cents, annual_cap_cents, note, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
                params![company_i64, vol, norm_vol, kind.as_str(), i64::from(input.tax_year), to_i64(input.amount_cents)?, to_i64(ytd_after)?, to_i64(kind.annual_cap_cents())?, note, now],
            )?;
            let sid = to_u64(db.conn_ref().last_insert_rowid())?;
            db.post_ngo_stipend_gl(cid, sid, &vol, kind, input.tax_year, input.amount_cents)?;
            Ok((sid, ytd_after))
        })?;
        Ok(NgoStipendRow {
            id, company_id: cid, volunteer_name: vol, kind: kind.as_str().to_owned(),
            tax_year: input.tax_year, amount_cents: input.amount_cents, ytd_after_cents: ytd_after,
            annual_cap_cents: kind.annual_cap_cents(), note, created_at: now,
        })
    }

    pub fn ngo_list_stipends(&self, cid: CompanyId) -> Result<Vec<NgoStipendRow>, StoreError> {
        list_rows(self.conn_ref(), "SELECT id, company_id, volunteer_name, kind, tax_year, amount_cents, ytd_after_cents, annual_cap_cents, note, created_at FROM ngo_stipends WHERE company_id = ?1 ORDER BY id DESC", cid, |r| {
            Ok(NgoStipendRow {
                id: col_u64(r, 0)?, company_id: col_u64(r, 1)?, volunteer_name: r.get(2)?, kind: r.get(3)?,
                tax_year: col_u32(r, 4)?, amount_cents: col_u64(r, 5)?, ytd_after_cents: col_u64(r, 6)?,
                annual_cap_cents: col_u64(r, 7)?, note: r.get(8)?, created_at: r.get(9)?,
            })
        })
    }

    pub fn ngo_create_course(&mut self, cid: CompanyId, input: &CreateCourseInput) -> Result<NgoCourseRow, StoreError> {
        let title = req_non_empty(&input.title, "course title must not be empty")?;
        let now = now_rfc3339();
        self.conn_mut().execute(
            "INSERT INTO ngo_courses (company_id, title, track_level, zpp_course_id, zpp_certified, primary_teacher, fallback_teacher, total_units, fee_cents, starts_at, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
            params![to_i64(cid)?, title, input.track_level.trim(), input.zpp_course_id.trim(), i64::from(input.zpp_certified), input.primary_teacher.trim(), input.fallback_teacher.trim(), to_i64(input.total_units)?, to_i64(input.fee_cents)?, input.starts_at.trim(), now],
        )?;
        Ok(NgoCourseRow {
            id: to_u64(self.conn_ref().last_insert_rowid())?, company_id: cid, title: title.to_owned(),
            track_level: input.track_level.trim().to_owned(), zpp_course_id: input.zpp_course_id.trim().to_owned(),
            zpp_certified: input.zpp_certified, primary_teacher: input.primary_teacher.trim().to_owned(),
            fallback_teacher: input.fallback_teacher.trim().to_owned(), total_units: input.total_units,
            fee_cents: input.fee_cents, starts_at: input.starts_at.trim().to_owned(), created_at: now,
        })
    }

    pub fn ngo_list_courses(&self, cid: CompanyId) -> Result<Vec<NgoCourseRow>, StoreError> {
        list_rows(self.conn_ref(), "SELECT id, company_id, title, track_level, zpp_course_id, zpp_certified, primary_teacher, fallback_teacher, total_units, fee_cents, starts_at, created_at FROM ngo_courses WHERE company_id = ?1 ORDER BY id DESC", cid, |r| {
            Ok(NgoCourseRow {
                id: col_u64(r, 0)?, company_id: col_u64(r, 1)?, title: r.get(2)?, track_level: r.get(3)?,
                zpp_course_id: r.get(4)?, zpp_certified: col_bool(r, 5)?, primary_teacher: r.get(6)?,
                fallback_teacher: r.get(7)?, total_units: col_u64(r, 8)?, fee_cents: col_u64(r, 9)?,
                starts_at: r.get(10)?, created_at: r.get(11)?,
            })
        })
    }

    /// Issue a fail-closed `§ 20 SGB V` `ZPP` reimbursement packet (`attended * 5 >= total * 4`).
    pub fn ngo_issue_zpp_packet(&mut self, cid: CompanyId, input: &IssueZppPacketInput) -> Result<NgoZppPacketRow, StoreError> {
        let (company_i64, course_i64) = (to_i64(cid)?, to_i64(input.course_id)?);
        let meta: Option<(String, String, bool)> = self.conn_ref().query_row(
            "SELECT title, zpp_course_id, zpp_certified FROM ngo_courses WHERE id = ?1 AND company_id = ?2",
            params![course_i64, company_i64], |r| Ok((r.get(0)?, r.get(1)?, col_bool(r, 2)?)),
        ).optional()?;
        let Some((course_title, zpp_course_id, course_certified)) = meta else {
            return Err(StoreError::NotFound(format!("NGO course #{}", input.course_id)));
        };
        let all_fields = !zpp_course_id.trim().is_empty() && !input.participant_name.trim().is_empty()
            && !input.participant_dob.trim().is_empty() && !input.participant_address.trim().is_empty()
            && !input.insurer_name.trim().is_empty() && !input.paid_receipt_ref.trim().is_empty();
        if input.total_units == 0 || input.attended_units > input.total_units {
            return Err(StoreError::Integrity(format!(
                "§ 20 SGB V ZPP block: invalid attendance {}/{} (must satisfy 0 <= attended <= total and total > 0)",
                input.attended_units, input.total_units
            )));
        }
        match eval_zpp_packet(course_certified, all_fields, input.paid_fee_cents, input.attended_units, input.total_units) {
            ZppPacketOutcome::Issue => {}
            ZppPacketOutcome::DenyNotCertified => return Err(StoreError::Integrity("§ 20 SGB V ZPP block: course is not ZPP-certified".to_owned())),
            ZppPacketOutcome::DenyMissingFields => return Err(StoreError::Integrity("§ 20 SGB V ZPP block: missing required participant, insurer, receipt, or ZPP course ID".to_owned())),
            ZppPacketOutcome::DenyZeroFee => return Err(StoreError::Integrity("§ 20 SGB V ZPP block: paid_fee_cents must be > 0".to_owned())),
            ZppPacketOutcome::DenyInvalidUnits => return Err(StoreError::Integrity("§ 20 SGB V ZPP block: total_units must be > 0".to_owned())),
            ZppPacketOutcome::DenyUnder80PctAttendance => return Err(StoreError::Integrity(format!("§ 20 SGB V ZPP block: attendance {}/{} below statutory 80%", input.attended_units, input.total_units))),
        }
        let now = now_rfc3339();
        let tx = self.conn_mut().transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute(
            "INSERT INTO ngo_zpp_packets (company_id, course_id, zpp_course_id, participant_name, participant_dob, participant_address, insurer_name, paid_fee_cents, paid_receipt_ref, attended_units, total_units, packet_number, issued_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, '', ?12)",
            params![company_i64, course_i64, zpp_course_id, input.participant_name.trim(), input.participant_dob.trim(), input.participant_address.trim(), input.insurer_name.trim(), to_i64(input.paid_fee_cents)?, input.paid_receipt_ref.trim(), to_i64(input.attended_units)?, to_i64(input.total_units)?, now],
        )?;
        let row_id = tx.last_insert_rowid();
        let id = to_u64(row_id)?;
        let packet_number = format!("ZPP-{:04}-{id:06}", crate::slice9::berlin_today_ymd().0);
        tx.execute("UPDATE ngo_zpp_packets SET packet_number = ?1 WHERE id = ?2", params![packet_number, row_id])?;
        tx.commit()?;
        let _ = self.fire_omarchy_workflows_for_event(cid, "ngo.zpp.packet_issued", &serde_json::json!({ "packet_id": id, "course_id": input.course_id, "course_title": course_title, "zpp_course_id": zpp_course_id, "participant": input.participant_name.trim(), "participant_name": input.participant_name.trim(), "attended_units": input.attended_units, "total_units": input.total_units, "attendance_ok": "true", "packet_number": packet_number }));
        Ok(NgoZppPacketRow {
            id, company_id: cid, course_id: input.course_id, zpp_course_id,
            participant_name: input.participant_name.trim().to_owned(), insurer_name: input.insurer_name.trim().to_owned(),
            paid_fee_cents: input.paid_fee_cents, paid_receipt_ref: input.paid_receipt_ref.trim().to_owned(),
            attended_units: input.attended_units, total_units: input.total_units, packet_number, issued_at: now,
        })
    }

    pub fn ngo_list_zpp_packets(&self, cid: CompanyId) -> Result<Vec<NgoZppPacketRow>, StoreError> {
        list_rows(self.conn_ref(), "SELECT id, company_id, course_id, zpp_course_id, participant_name, insurer_name, paid_fee_cents, paid_receipt_ref, attended_units, total_units, packet_number, issued_at FROM ngo_zpp_packets WHERE company_id = ?1 ORDER BY id DESC", cid, |r| {
            Ok(NgoZppPacketRow {
                id: col_u64(r, 0)?, company_id: col_u64(r, 1)?, course_id: col_u64(r, 2)?, zpp_course_id: r.get(3)?,
                participant_name: r.get(4)?, insurer_name: r.get(5)?, paid_fee_cents: col_u64(r, 6)?,
                paid_receipt_ref: r.get(7)?, attended_units: col_u64(r, 8)?, total_units: col_u64(r, 9)?,
                packet_number: r.get(10)?, issued_at: r.get(11)?,
            })
        })
    }

    pub fn ngo_record_partner_checkin(&mut self, cid: CompanyId, input: &PartnerCheckinInput) -> Result<NgoPartnerCheckinRow, StoreError> {
        let network = req_non_empty(&input.partner_network, "partner_network is required")?;
        let ext_id = req_non_empty(&input.member_external_id, "member_external_id is required")?;
        let company_i64 = to_i64(cid)?;
        if input.course_id > 0 {
            let exists: Option<i64> = self.conn_ref().query_row("SELECT id FROM ngo_courses WHERE id = ?1 AND company_id = ?2", params![to_i64(input.course_id)?, company_i64], |r| r.get(0)).optional()?;
            if exists.is_none() { return Err(StoreError::NotFound(format!("NGO course #{}", input.course_id))); }
        }
        let now = now_rfc3339();
        self.conn_mut().execute(
            "INSERT INTO ngo_partner_checkins (company_id, course_id, partner_network, member_external_id, member_name, status, payout_cents, checked_in_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![company_i64, to_i64(input.course_id)?, network, ext_id, input.member_name.trim(), input.status.trim(), to_i64(input.payout_cents)?, now],
        )?;
        Ok(NgoPartnerCheckinRow {
            id: to_u64(self.conn_ref().last_insert_rowid())?, company_id: cid, course_id: input.course_id,
            partner_network: network.to_owned(), member_external_id: ext_id.to_owned(),
            member_name: input.member_name.trim().to_owned(), status: input.status.trim().to_owned(),
            payout_cents: input.payout_cents, checked_in_at: now,
        })
    }

    pub fn ngo_list_partner_checkins(&self, cid: CompanyId) -> Result<Vec<NgoPartnerCheckinRow>, StoreError> {
        list_rows(self.conn_ref(), "SELECT id, company_id, course_id, partner_network, member_external_id, member_name, status, payout_cents, checked_in_at FROM ngo_partner_checkins WHERE company_id = ?1 ORDER BY id DESC", cid, |r| {
            Ok(NgoPartnerCheckinRow {
                id: col_u64(r, 0)?, company_id: col_u64(r, 1)?, course_id: col_u64(r, 2)?, partner_network: r.get(3)?,
                member_external_id: r.get(4)?, member_name: r.get(5)?, status: r.get(6)?,
                payout_cents: col_u64(r, 7)?, checked_in_at: r.get(8)?,
            })
        })
    }
}
