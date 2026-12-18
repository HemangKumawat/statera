//! Hospitality multi-venue spaces, menu catalog, gift vouchers (`SKR03 1718`), and guest loyalty.

use chrono::Utc;
use rusqlite::{OptionalExtension, params};
use statera_core::hospitality::{
    DiningMode, MenuItemTaxKind, VoucherRedeemOutcome, add_loyalty_points, can_issue_voucher,
    hospitality_vat_bps_effective, redeem_voucher,
};
use statera_core::ledger::{JournalLine, JournalMove, MoveState};
use statera_core::{CompanyId, MinorUnits, PeriodId};

use crate::db::{StateraDb, StoreError, to_i64, to_u64};
use crate::slice8::{
    GiftVoucherRow, LoyaltyAccountRow, MenuItemRow, NewMenuItem, VenueSpaceRow, VoucherRedeemResult,
};

impl StateraDb {
    pub fn add_venue_space(
        &mut self,
        company_id: CompanyId,
        venue_name: &str,
        room_name: &str,
        capacity_seated: u64,
        capacity_standing: u64,
        notes: &str,
    ) -> Result<VenueSpaceRow, StoreError> {
        self.conn_ref().execute(
            "INSERT INTO hospitality_venues
             (company_id, venue_name, room_name, capacity_seated, capacity_standing, notes)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT(company_id, venue_name, room_name) DO UPDATE SET
               capacity_seated = excluded.capacity_seated,
               capacity_standing = excluded.capacity_standing,
               notes = excluded.notes",
            params![
                to_i64(company_id)?,
                venue_name.trim(),
                room_name.trim(),
                to_i64(capacity_seated)?,
                to_i64(capacity_standing)?,
                notes.trim()
            ],
        )?;
        let id: i64 = self.conn_ref().query_row(
            "SELECT id FROM hospitality_venues WHERE company_id = ?1 AND venue_name = ?2 AND room_name = ?3",
            params![to_i64(company_id)?, venue_name.trim(), room_name.trim()],
            |r| r.get(0),
        )?;
        Ok(VenueSpaceRow {
            id: to_u64(id)?,
            company_id,
            venue_name: venue_name.trim().to_owned(),
            room_name: room_name.trim().to_owned(),
            capacity_seated,
            capacity_standing,
            notes: notes.trim().to_owned(),
        })
    }

    pub fn list_venue_spaces(&self, company_id: CompanyId) -> Result<Vec<VenueSpaceRow>, StoreError> {
        let mut stmt = self.conn_ref().prepare(
            "SELECT id, venue_name, room_name, capacity_seated, capacity_standing, notes
             FROM hospitality_venues WHERE company_id = ?1 ORDER BY venue_name ASC, id ASC",
        )?;
        let rows = stmt.query_map(params![to_i64(company_id)?], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, i64>(3)?,
                r.get::<_, i64>(4)?,
                r.get::<_, String>(5)?,
            ))
        })?;
        let mut out = Vec::new();
        for item in rows {
            let (id, venue_name, room_name, seated, standing, notes) = item?;
            out.push(VenueSpaceRow {
                id: to_u64(id)?,
                company_id,
                venue_name,
                room_name,
                capacity_seated: to_u64(seated)?,
                capacity_standing: to_u64(standing)?,
                notes,
            });
        }
        Ok(out)
    }

    pub fn add_menu_item(
        &mut self,
        company_id: CompanyId,
        item: &NewMenuItem,
    ) -> Result<MenuItemRow, StoreError> {
        let today = Utc::now().format("%Y-%m-%d").to_string();
        let kind = MenuItemTaxKind::parse_from_category(&item.category);
        let vat_bps = hospitality_vat_bps_effective(&today, kind, item.dining_mode);
        self.conn_ref().execute(
            "INSERT INTO hospitality_menu_items
             (company_id, venue_name, category, name, price_minor, dining_mode, vat_bps, allergens)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                to_i64(company_id)?,
                item.venue_name.trim(),
                item.category.trim(),
                item.name.trim(),
                to_i64(item.price_minor)?,
                item.dining_mode.as_str(),
                i64::from(vat_bps),
                item.allergens.trim()
            ],
        )?;
        let id = to_u64(self.conn_ref().last_insert_rowid())?;
        Ok(MenuItemRow {
            id,
            company_id,
            venue_name: item.venue_name.trim().to_owned(),
            category: item.category.trim().to_owned(),
            name: item.name.trim().to_owned(),
            price_minor: item.price_minor,
            dining_mode: item.dining_mode,
            vat_bps,
            allergens: item.allergens.trim().to_owned(),
            sold_out: false,
            portions_left: None,
        })
    }

    pub fn list_menu_items(&self, company_id: CompanyId) -> Result<Vec<MenuItemRow>, StoreError> {
        let mut stmt = self.conn_ref().prepare(
            "SELECT id, venue_name, category, name, price_minor, dining_mode, vat_bps, allergens, sold_out, portions_left
             FROM hospitality_menu_items WHERE company_id = ?1 ORDER BY venue_name ASC, category ASC, id ASC",
        )?;
        let rows = stmt.query_map(params![to_i64(company_id)?], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, i64>(4)?,
                r.get::<_, String>(5)?,
                r.get::<_, i64>(6)?,
                r.get::<_, String>(7)?,
                r.get::<_, i64>(8)?,
                r.get::<_, Option<i64>>(9)?,
            ))
        })?;
        let mut out = Vec::new();
        for item in rows {
            let (id, venue_name, category, name, price_minor, mode_s, vat_i, allergens, so, pl) = item?;
            out.push(MenuItemRow {
                id: to_u64(id)?,
                company_id,
                venue_name,
                category,
                name,
                price_minor: to_u64(price_minor)?,
                dining_mode: DiningMode::parse(&mode_s),
                vat_bps: u32::try_from(vat_i).unwrap_or(1900),
                allergens,
                sold_out: so != 0,
                portions_left: pl.and_then(|v| u64::try_from(v).ok()),
            });
        }
        Ok(out)
    }

    /// Issue a hospitality Gift Voucher backed by balanced double-entry deferred liability
    /// (`Dr 1000 Cash / Cr 1718 Gift Vouchers & Deposits`).
    pub fn issue_gift_voucher(
        &mut self,
        company_id: CompanyId,
        period_id: PeriodId,
        code: &str,
        recipient_name: &str,
        amount_minor: MinorUnits,
    ) -> Result<GiftVoucherRow, StoreError> {
        if !can_issue_voucher(amount_minor) || amount_minor > 50_000_000 {
            return Err(StoreError::Integrity("voucher amount must be between €0.01 and €500,000".to_owned()));
        }
        let clean_code = code.trim().to_ascii_uppercase();
        let is_skr04 = self.company_is_skr04(company_id)?;
        let (a_cash, a_vliab) = if is_skr04 { (1600_u64, 3272_u64) } else { (1000_u64, 1718_u64) };
        let draft = JournalMove {
            id: 0,
            company_id,
            period_id,
            state: MoveState::Draft,
            reference: format!("VOUCHER-{clean_code}"),
            lines: vec![
                JournalLine {
                    company_id,
                    account_id: a_cash,
                    debit: amount_minor,
                    credit: 0,
                    label: format!("Gift Voucher Issued {clean_code} ({})", recipient_name.trim()),
                },
                JournalLine {
                    company_id,
                    account_id: a_vliab,
                    debit: 0,
                    credit: amount_minor,
                    label: format!("Deferred Voucher Liability {clean_code}"),
                },
            ],
        };
        self.run_atomic_tx("issue_gift_voucher", |db| {
            let post = db.post_journal_move(&format!("voucher.issue:{company_id}:{clean_code}"), &draft)?;
            let now = Utc::now().to_rfc3339();
            let signer = db.audit_signer()?;
            let tx = db.conn_mut().savepoint()?;
            tx.execute(
                "INSERT INTO gift_vouchers (company_id, code, recipient_name, initial_minor, balance_minor, issue_move_id, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?4, ?5, ?6)",
                params![
                    to_i64(company_id)?, clean_code, recipient_name.trim(),
                    to_i64(amount_minor)?, post.move_id.map(to_i64).transpose()?, now
                ],
            )?;
            let id = to_u64(tx.last_insert_rowid())?;
            let audit = format!("voucher.issue|id={id}|code={clean_code}|amt={amount_minor}");
            signer.append_tx(&tx, "voucher.issue", audit.as_bytes())?;
            tx.commit()?;
            Ok(GiftVoucherRow {
                id, company_id, code: clean_code, recipient_name: recipient_name.trim().to_owned(),
                initial_minor: amount_minor, balance_minor: amount_minor, issue_move_id: post.move_id, created_at: now,
            })
        })
    }

    /// Redeem a Gift Voucher against `SKR03 1718` with explicit 7% food vs 19% drink split
    /// (`§ 12 Abs. 2 Nr. 15 UStG` 2026+ permanent 7% food VAT + `§ 3 Abs. 15 UStG` Mehrzweckgutschein).
    pub fn redeem_gift_voucher_split(
        &mut self,
        company_id: CompanyId,
        period_id: PeriodId,
        code: &str,
        food_7_minor: MinorUnits,
        drink_19_minor: MinorUnits,
        venue_name: &str,
    ) -> Result<VoucherRedeemResult, StoreError> {
        let redeem_minor = food_7_minor
            .checked_add(drink_19_minor)
            .ok_or_else(|| StoreError::Integrity("voucher redemption overflow".to_owned()))?;
        let clean_code = code.trim().to_ascii_uppercase();
        self.run_atomic_tx("redeem_gift_voucher", |db| {
            let row: Option<(i64, i64)> = db
                .conn_ref()
                .query_row(
                    "SELECT id, balance_minor FROM gift_vouchers WHERE company_id = ?1 AND code = ?2",
                    params![to_i64(company_id)?, clean_code],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()?;
            let Some((voucher_id_i, bal_i)) = row else {
                return Err(StoreError::NotFound(format!("gift voucher {clean_code}")));
            };
            let bal = to_u64(bal_i)?;
            let outcome = redeem_voucher(bal, redeem_minor);
            let VoucherRedeemOutcome::Redeemed { new_balance } = outcome else {
                return Ok(VoucherRedeemResult {
                    code: clean_code, outcome, remaining_minor: bal, move_id: None,
                });
            };

            let ca = db.chart_accounts(company_id)?;
            let mut lines = vec![JournalLine {
                company_id,
                account_id: ca.voucher_liability,
                debit: redeem_minor,
                credit: 0,
                label: format!("Redeem Voucher {clean_code} ({})", venue_name.trim()),
            }];
            if food_7_minor > 0 {
                let net7 = u64::try_from((u128::from(food_7_minor) * 10_000) / 10_700)
                    .map_err(|_| StoreError::Integrity("voucher 7% VAT overflow".to_owned()))?;
                let vat7 = food_7_minor.saturating_sub(net7);
                lines.push(JournalLine {
                    company_id,
                    account_id: ca.rev7,
                    debit: 0,
                    credit: net7,
                    label: format!("Voucher Food Revenue 7% ({})", venue_name.trim()),
                });
                if vat7 > 0 {
                    lines.push(JournalLine {
                        company_id,
                        account_id: ca.output_vat7,
                        debit: 0,
                        credit: vat7,
                        label: format!("USt 7% Voucher {clean_code}"),
                    });
                }
            }
            if drink_19_minor > 0 {
                let net19 = u64::try_from((u128::from(drink_19_minor) * 10_000) / 11_900)
                    .map_err(|_| StoreError::Integrity("voucher 19% VAT overflow".to_owned()))?;
                let vat19 = drink_19_minor.saturating_sub(net19);
                lines.push(JournalLine {
                    company_id,
                    account_id: ca.rev19,
                    debit: 0,
                    credit: net19,
                    label: format!("Voucher Revenue 19% ({})", venue_name.trim()),
                });
                if vat19 > 0 {
                    lines.push(JournalLine {
                        company_id,
                        account_id: ca.output_vat19,
                        debit: 0,
                        credit: vat19,
                        label: format!("USt 19% Voucher {clean_code}"),
                    });
                }
            }
            let draft = JournalMove {
                id: 0, company_id, period_id, state: MoveState::Draft,
                reference: format!("REDEEM-{clean_code}-{new_balance}"), lines,
            };
            let post = db.post_journal_move(
                &format!("voucher.redeem:{company_id}:{clean_code}:{bal}->{new_balance}"), &draft,
            )?;
            let signer = db.audit_signer()?;
            let tx = db.conn_mut().savepoint()?;
            tx.execute(
                "UPDATE gift_vouchers SET balance_minor = ?1 WHERE id = ?2",
                params![to_i64(new_balance)?, voucher_id_i],
            )?;
            let audit = format!(
                "voucher.redeem|code={clean_code}|amt={redeem_minor}|food7={food_7_minor}|drink19={drink_19_minor}|rem={new_balance}|venue={}",
                venue_name.trim()
            );
            signer.append_tx(&tx, "voucher.redeem", audit.as_bytes())?;
            tx.commit()?;
            Ok(VoucherRedeemResult {
                code: clean_code, outcome, remaining_minor: new_balance, move_id: post.move_id,
            })
        })
    }

    /// Redeem a Gift Voucher against `SKR03 1718` (default 19% when no food/drink split is supplied).
    pub fn redeem_gift_voucher(
        &mut self,
        company_id: CompanyId,
        period_id: PeriodId,
        code: &str,
        redeem_minor: MinorUnits,
        venue_name: &str,
    ) -> Result<VoucherRedeemResult, StoreError> {
        self.redeem_gift_voucher_split(company_id, period_id, code, 0, redeem_minor, venue_name)
    }

    pub fn list_gift_vouchers(&self, company_id: CompanyId) -> Result<Vec<GiftVoucherRow>, StoreError> {
        let mut stmt = self.conn_ref().prepare(
            "SELECT id, code, recipient_name, initial_minor, balance_minor, issue_move_id, created_at
             FROM gift_vouchers WHERE company_id = ?1 ORDER BY id DESC",
        )?;
        let rows = stmt.query_map(params![to_i64(company_id)?], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, i64>(3)?,
                r.get::<_, i64>(4)?,
                r.get::<_, Option<i64>>(5)?,
                r.get::<_, String>(6)?,
            ))
        })?;
        let mut out = Vec::new();
        for item in rows {
            let (id, code, recipient_name, initial_minor, balance_minor, issue_move_id, created_at) = item?;
            out.push(GiftVoucherRow {
                id: to_u64(id)?,
                company_id,
                code,
                recipient_name,
                initial_minor: to_u64(initial_minor)?,
                balance_minor: to_u64(balance_minor)?,
                issue_move_id: issue_move_id.map(to_u64).transpose()?,
                created_at,
            });
        }
        Ok(out)
    }

    pub fn award_loyalty_points(
        &mut self,
        company_id: CompanyId,
        contact_id: u64,
        stamps_earned: u64,
        points_earned: u64,
    ) -> Result<LoyaltyAccountRow, StoreError> {
        let contact = self.get_crm_contact(contact_id)?;
        if contact.company_id != company_id {
            return Err(StoreError::Forbidden(format!(
                "contact #{contact_id} belongs to another tenant"
            )));
        }
        let cur: Option<(i64, i64)> = self
            .conn_ref()
            .query_row(
                "SELECT stamps, points FROM loyalty_accounts WHERE contact_id = ?1 AND company_id = ?2",
                params![to_i64(contact_id)?, to_i64(company_id)?],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        let (cur_stamps, cur_points) = match cur {
            Some((s, p)) => (to_u64(s)?, to_u64(p)?),
            None => (0, 0),
        };
        let next_stamps = add_loyalty_points(cur_stamps, stamps_earned);
        let next_points = add_loyalty_points(cur_points, points_earned);
        let now = Utc::now().to_rfc3339();
        self.conn_ref().execute(
            "INSERT INTO loyalty_accounts (contact_id, company_id, stamps, points, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(contact_id) DO UPDATE SET
               stamps = excluded.stamps,
               points = excluded.points,
               updated_at = excluded.updated_at",
            params![
                to_i64(contact_id)?,
                to_i64(company_id)?,
                to_i64(next_stamps)?,
                to_i64(next_points)?,
                now
            ],
        )?;
        Ok(LoyaltyAccountRow {
            contact_id,
            company_id,
            stamps: next_stamps,
            points: next_points,
            updated_at: now,
        })
    }
}
