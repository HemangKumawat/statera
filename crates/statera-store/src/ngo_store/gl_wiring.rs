//! SKR42 / SKR04 / SKR03 GL journal-move wiring for NGO grant spends & volunteer stipends,
//! plus single-record lookups for DIN 5008 `§ 10b EStG` & `§ 20 SGB V` PDF generation.

#![forbid(unsafe_code)]

use rusqlite::{OptionalExtension as _, params};
use statera_core::CompanyId;
use statera_core::ledger::{JournalLine, JournalMove, MoveState};
use statera_core::ngo::{NgoSphere, StipendKind};

use crate::db::{StateraDb, StoreError, to_i64};
use super::{NgoDonationRow, NgoZppPacketRow, col_u64};

#[derive(Debug, Clone)]
pub struct NgoZppPacketDetail {
    pub packet: NgoZppPacketRow,
    pub participant_dob: String,
    pub participant_address: String,
    pub course_title: String,
    pub teacher_name: String,
}

impl StateraDb {
    fn current_ngo_yyyymm() -> u64 {
        let (by, bm, _) = crate::slice9::berlin_today_ymd();
        u64::try_from(by.max(2026)).unwrap_or(2026) * 100 + u64::from(bm)
    }

    pub(super) fn post_ngo_grant_spend_gl(
        &mut self,
        cid: CompanyId,
        spend_id: u64,
        grant_id: u64,
        sphere: NgoSphere,
        amount_cents: u64,
        description: &str,
    ) -> Result<(), StoreError> {
        if amount_cents == 0 {
            return Ok(());
        }
        let comp = self.get_company(cid)?;
        let preset_lc = comp.preset.to_ascii_lowercase();
        let is_skr42 = Self::is_skr42_preset(&preset_lc);
        let is_skr04 = !is_skr42 && Self::is_skr04_preset(&preset_lc);
        let is_skr03 = !is_skr42 && !is_skr04;
        let bank_acc = if is_skr03 { 1200_u64 } else { 1800_u64 };
        let (exp_acc, parent_acc, exp_label_de) = if is_skr03 {
            (4980_u64, 4900_i64, "Projekt- & Foerdermittelaufwand")
        } else if is_skr04 {
            (6300_u64, 6000_i64, "Projekt- & Foerdermittelaufwand")
        } else {
            match sphere {
                NgoSphere::Ideell => (5110_u64, 5000_i64, "Aufwand Ideeller Bereich (SKR42)"),
                NgoSphere::Vermoegensverwaltung => (5210_u64, 5000_i64, "Aufwand Vermoegensverwaltung (SKR42)"),
                NgoSphere::Zweckbetrieb => (5410_u64, 5000_i64, "Aufwand Zweckbetrieb (SKR42)"),
                NgoSphere::Wirtschaftlich => (5610_u64, 5000_i64, "Aufwand Wirtschaftlicher Geschaeftsbetrieb (SKR42)"),
            }
        };
        let cid_i = to_i64(cid)?;
        self.conn_mut().execute(
            "INSERT OR IGNORE INTO accounts (company_id, code, parent_code, name_en, name_de, kind)
             VALUES (?1, ?2, NULL, 'Bank', 'Bank', 'asset_cash')",
            params![cid_i, to_i64(bank_acc)?],
        )?;
        self.conn_mut().execute(
            "INSERT OR IGNORE INTO accounts (company_id, code, parent_code, name_en, name_de, kind)
             VALUES (?1, ?2, ?3, 'NGO Grant Expenditure', ?4, 'expense')",
            params![cid_i, to_i64(exp_acc)?, parent_acc, exp_label_de],
        )?;
        let lbl = if description.trim().is_empty() {
            format!("Foerdermittel Grant #{grant_id} ({})", sphere.as_str())
        } else {
            format!("Grant #{grant_id}: {}", description.trim())
        };
        let draft = JournalMove {
            id: 0,
            company_id: cid,
            period_id: Self::current_ngo_yyyymm(),
            state: MoveState::Draft,
            reference: format!("NGO-GRANT-{grant_id}-{spend_id}"),
            lines: vec![
                JournalLine { company_id: cid, account_id: exp_acc, debit: amount_cents, credit: 0, label: lbl.clone() },
                JournalLine { company_id: cid, account_id: bank_acc, debit: 0, credit: amount_cents, label: lbl },
            ],
        };
        let _ = self.post_journal_move(&format!("ngo-grant-spend:{cid}:{spend_id}"), &draft)?;
        Ok(())
    }

    pub(super) fn post_ngo_stipend_gl(
        &mut self,
        cid: CompanyId,
        stipend_id: u64,
        volunteer_name: &str,
        kind: StipendKind,
        tax_year: u32,
        amount_cents: u64,
    ) -> Result<(), StoreError> {
        if amount_cents == 0 {
            return Ok(());
        }
        let comp = self.get_company(cid)?;
        let preset_lc = comp.preset.to_ascii_lowercase();
        let is_skr03 = !Self::is_skr04_preset(&preset_lc);
        let bank_acc = if is_skr03 { 1200_u64 } else { 1800_u64 };
        let (exp_acc, parent_acc, exp_label_de) = match (is_skr03, kind) {
            (true, StipendKind::Uebungsleiter26) => (4120_u64, 4100_i64, "Uebungsleiterpauschale (§ 3 Nr. 26 EStG)"),
            (true, StipendKind::Ehrenamt26a) => (4195_u64, 4100_i64, "Ehrenamtspauschale (§ 3 Nr. 26a EStG)"),
            (false, StipendKind::Uebungsleiter26) => (6045_u64, 6000_i64, "Uebungsleiterpauschale (§ 3 Nr. 26 EStG)"),
            (false, StipendKind::Ehrenamt26a) => (6040_u64, 6000_i64, "Ehrenamtspauschale (§ 3 Nr. 26a EStG)"),
        };
        let cid_i = to_i64(cid)?;
        self.conn_mut().execute(
            "INSERT OR IGNORE INTO accounts (company_id, code, parent_code, name_en, name_de, kind)
             VALUES (?1, ?2, NULL, 'Bank', 'Bank', 'asset_cash')",
            params![cid_i, to_i64(bank_acc)?],
        )?;
        self.conn_mut().execute(
            "INSERT OR IGNORE INTO accounts (company_id, code, parent_code, name_en, name_de, kind)
             VALUES (?1, ?2, ?3, 'Volunteer Stipend Expense', ?4, 'expense')",
            params![cid_i, to_i64(exp_acc)?, parent_acc, exp_label_de],
        )?;
        let lbl = format!("{} {volunteer_name} ({tax_year})", kind.as_str());
        let draft = JournalMove {
            id: 0,
            company_id: cid,
            period_id: Self::current_ngo_yyyymm(),
            state: MoveState::Draft,
            reference: format!("NGO-STIPEND-{tax_year}-{stipend_id}"),
            lines: vec![
                JournalLine { company_id: cid, account_id: exp_acc, debit: amount_cents, credit: 0, label: lbl.clone() },
                JournalLine { company_id: cid, account_id: bank_acc, debit: 0, credit: amount_cents, label: lbl },
            ],
        };
        let _ = self.post_journal_move(&format!("ngo-stipend:{cid}:{stipend_id}"), &draft)?;
        Ok(())
    }

    pub fn ngo_get_donation_by_id(&self, cid: CompanyId, donation_id: u64) -> Result<Option<NgoDonationRow>, StoreError> {
        self.conn_ref()
            .query_row(
                "SELECT id, company_id, donor_name, donor_email, sphere, amount_cents, receipt_kind, receipt_number, purpose, paid_at, created_at
                 FROM ngo_donations WHERE company_id = ?1 AND id = ?2",
                params![to_i64(cid)?, to_i64(donation_id)?],
                |r| {
                    Ok(NgoDonationRow {
                        id: col_u64(r, 0)?, company_id: col_u64(r, 1)?, donor_name: r.get(2)?, donor_email: r.get(3)?,
                        sphere: r.get(4)?, amount_cents: col_u64(r, 5)?, receipt_kind: r.get(6)?,
                        receipt_number: r.get(7)?, purpose: r.get(8)?, paid_at: r.get(9)?, created_at: r.get(10)?,
                    })
                },
            )
            .optional()
            .map_err(StoreError::from)
    }

    pub fn ngo_get_zpp_packet_detail(&self, cid: CompanyId, packet_id: u64) -> Result<Option<NgoZppPacketDetail>, StoreError> {
        self.conn_ref()
            .query_row(
                "SELECT p.id, p.company_id, p.course_id, p.zpp_course_id, p.participant_name, p.participant_dob,
                        p.participant_address, p.insurer_name, p.paid_fee_cents, p.paid_receipt_ref,
                        p.attended_units, p.total_units, p.packet_number, p.issued_at,
                        COALESCE(c.title, 'Praeventionskurs'), COALESCE(c.primary_teacher, '')
                 FROM ngo_zpp_packets p
                 LEFT JOIN ngo_courses c ON c.id = p.course_id AND c.company_id = p.company_id
                 WHERE p.company_id = ?1 AND p.id = ?2",
                params![to_i64(cid)?, to_i64(packet_id)?],
                |r| {
                    Ok(NgoZppPacketDetail {
                        packet: NgoZppPacketRow {
                            id: col_u64(r, 0)?, company_id: col_u64(r, 1)?, course_id: col_u64(r, 2)?,
                            zpp_course_id: r.get(3)?, participant_name: r.get(4)?, insurer_name: r.get(7)?,
                            paid_fee_cents: col_u64(r, 8)?, paid_receipt_ref: r.get(9)?,
                            attended_units: col_u64(r, 10)?, total_units: col_u64(r, 11)?,
                            packet_number: r.get(12)?, issued_at: r.get(13)?,
                        },
                        participant_dob: r.get(5)?,
                        participant_address: r.get(6)?,
                        course_title: r.get(14)?,
                        teacher_name: r.get(15)?,
                    })
                },
            )
            .optional()
            .map_err(StoreError::from)
    }
}
