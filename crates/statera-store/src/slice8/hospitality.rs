//! Hospitality multi-venue spaces, menu catalog, gift vouchers (`SKR03 1718`), and guest loyalty.

use chrono::Utc;
use rusqlite::{OptionalExtension, params};
use statera_core::hospitality::{
    DiningMode, MenuItemTaxKind, VoucherRedeemOutcome, add_loyalty_points, can_issue_voucher,
    hospitality_vat_bps_with_rulepack, redeem_voucher,
};
use statera_core::ledger::{JournalLine, JournalMove, MoveState};
use statera_core::{CompanyId, MinorUnits, PeriodId};

use crate::db::{StateraDb, StoreError, to_i64, to_u64};
use crate::slice8::{
    GiftVoucherRow, LoyaltyAccountRow, MenuItemRow, NewMenuItem, VenueSpaceRow, VoucherRedeemResult,
};

impl StateraDb {
    pub fn add_venue_space(&mut self, company_id: CompanyId, venue_name: &str, room_name: &str, capacity_seated: u64, capacity_standing: u64, notes: &str) -> Result<VenueSpaceRow, StoreError> {
        self.conn_ref().execute(
            "INSERT INTO hospitality_venues (company_id, venue_name, room_name, capacity_seated, capacity_standing, notes) VALUES (?1, ?2, ?3, ?4, ?5, ?6) ON CONFLICT(company_id, venue_name, room_name) DO UPDATE SET capacity_seated = excluded.capacity_seated, capacity_standing = excluded.capacity_standing, notes = excluded.notes",
            params![to_i64(company_id)?, venue_name.trim(), room_name.trim(), to_i64(capacity_seated)?, to_i64(capacity_standing)?, notes.trim()],
        )?;
        let id: i64 = self.conn_ref().query_row(
            "SELECT id FROM hospitality_venues WHERE company_id = ?1 AND venue_name = ?2 AND room_name = ?3",
            params![to_i64(company_id)?, venue_name.trim(), room_name.trim()],
            |r| r.get(0),
        )?;
        Ok(VenueSpaceRow {
            id: to_u64(id)?, company_id, venue_name: venue_name.trim().to_owned(), room_name: room_name.trim().to_owned(),
            capacity_seated, capacity_standing, notes: notes.trim().to_owned(),
            area_sqm: 0.0, capacity_by_seating: std::collections::BTreeMap::new(), blocks_rooms: Vec::new(),
        })
    }

    pub fn list_venue_spaces(&self, company_id: CompanyId) -> Result<Vec<VenueSpaceRow>, StoreError> {
        let mut stmt = self.conn_ref().prepare(
            "SELECT id, venue_name, room_name, capacity_seated, capacity_standing, notes,
                    COALESCE(area_sqm, 0.0), COALESCE(capacity_by_seating_json, '{}'), COALESCE(blocks_rooms_json, '[]')
             FROM hospitality_venues WHERE company_id = ?1 ORDER BY venue_name ASC, id ASC",
        )?;
        let rows = stmt.query_map(params![to_i64(company_id)?], |r| {
            Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, i64>(3)?, r.get::<_, i64>(4)?, r.get::<_, String>(5)?, r.get::<_, f64>(6)?, r.get::<_, String>(7)?, r.get::<_, String>(8)?))
        })?;
        let mut out = Vec::new();
        for item in rows {
            let (id, venue_name, room_name, seated, standing, notes, area_sqm, caps_j, blocks_j) = item?;
            out.push(VenueSpaceRow {
                id: to_u64(id)?, company_id, venue_name, room_name, capacity_seated: to_u64(seated)?,
                capacity_standing: to_u64(standing)?, notes, area_sqm,
                capacity_by_seating: serde_json::from_str(&caps_j).unwrap_or_default(),
                blocks_rooms: serde_json::from_str(&blocks_j).unwrap_or_default(),
            });
        }
        Ok(out)
    }

    pub fn add_menu_item(&mut self, company_id: CompanyId, item: &NewMenuItem) -> Result<MenuItemRow, StoreError> {
        let today = crate::slice9::pos_floor::berlin_today_and_hhmm().0;
        let (rp, _) = self.active_statutory_rulepack(company_id)?;
        let kind = MenuItemTaxKind::parse_from_category(&format!("{} {}", item.category, item.name));
        let vat_bps = hospitality_vat_bps_with_rulepack(&rp, &today, kind, item.dining_mode);
        let al_codes = crate::slice8::normalize_allergen_codes(std::slice::from_ref(&item.allergens));
        let al_json = serde_json::to_string(&al_codes)?;
        let nm = item.name.trim();
        self.conn_ref().execute(
            "INSERT INTO hospitality_menu_items (company_id, venue_name, category, name, price_minor, dining_mode, vat_bps, allergens, name_de, name_en, allergen_codes_json) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?9, ?10)",
            params![to_i64(company_id)?, item.venue_name.trim(), item.category.trim(), nm, to_i64(item.price_minor)?, item.dining_mode.as_str(), i64::from(vat_bps), item.allergens.trim(), nm, al_json],
        )?;
        let id = to_u64(self.conn_ref().last_insert_rowid())?;
        Ok(MenuItemRow {
            id, company_id, venue_name: item.venue_name.trim().to_owned(), category: item.category.trim().to_owned(),
            name: nm.to_owned(), price_minor: item.price_minor, dining_mode: item.dining_mode,
            vat_bps, allergens: item.allergens.trim().to_owned(), sold_out: false, portions_left: None,
            name_de: nm.to_owned(), name_en: nm.to_owned(), desc_de: String::new(), desc_en: String::new(),
            allergen_codes: al_codes, additive_codes: Vec::new(), dietary_tags: Vec::new(),
        })
    }

    pub fn list_menu_items(&self, company_id: CompanyId) -> Result<Vec<MenuItemRow>, StoreError> {
        let mut stmt = self.conn_ref().prepare(
            "SELECT id, venue_name, category, name, price_minor, dining_mode, vat_bps, allergens, sold_out, portions_left,
                    COALESCE(name_de,''), COALESCE(name_en,''), COALESCE(desc_de,''), COALESCE(desc_en,''),
                    COALESCE(allergen_codes_json,'[]'), COALESCE(additive_codes_json,'[]'), COALESCE(dietary_tags_json,'[]')
             FROM hospitality_menu_items WHERE company_id = ?1 ORDER BY venue_name ASC, category ASC, id ASC",
        )?;
        let rows = stmt.query_map(params![to_i64(company_id)?], |r| {
            Ok((
                r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, String>(3)?,
                r.get::<_, i64>(4)?, r.get::<_, String>(5)?, r.get::<_, i64>(6)?, r.get::<_, String>(7)?,
                r.get::<_, i64>(8)?, r.get::<_, Option<i64>>(9)?,
                (r.get::<_, String>(10)?, r.get::<_, String>(11)?, r.get::<_, String>(12)?, r.get::<_, String>(13)?, r.get::<_, String>(14)?, r.get::<_, String>(15)?, r.get::<_, String>(16)?),
            ))
        })?;
        let mut out = Vec::new();
        for item in rows {
            let (id, venue_name, category, name, price_minor, mode_s, vat_i, allergens, so, pl, (nde, nen, dde, den, allergens_j, additives_j, dietary_j)) = item?;
            let mut allergen_codes: Vec<String> = serde_json::from_str(&allergens_j).unwrap_or_default();
            if allergen_codes.is_empty() && !allergens.trim().is_empty() { allergen_codes = crate::slice8::normalize_allergen_codes(std::slice::from_ref(&allergens)); }
            out.push(MenuItemRow {
                id: to_u64(id)?, company_id, venue_name, category,
                name_de: if nde.is_empty() { name.clone() } else { nde },
                name_en: if nen.is_empty() { name.clone() } else { nen },
                name, price_minor: to_u64(price_minor)?,
                dining_mode: DiningMode::parse(&mode_s), vat_bps: u32::try_from(vat_i).unwrap_or(1900),
                allergens, sold_out: so != 0, portions_left: pl.and_then(|v| u64::try_from(v).ok()),
                desc_de: dde, desc_en: den, allergen_codes,
                additive_codes: serde_json::from_str(&additives_j).unwrap_or_default(),
                dietary_tags: serde_json::from_str(&dietary_j).unwrap_or_default(),
            });
        }
        Ok(out)
    }

    /// Issue a hospitality Gift Voucher backed by balanced double-entry deferred liability
    /// (`Dr 1000/1600 Cash` for POS cash sales or `Dr bank_clearing` for online PSP sales / `Cr 1718/3272`).
    pub fn issue_gift_voucher(
        &mut self,
        company_id: CompanyId,
        period_id: PeriodId,
        code: &str,
        recipient_name: &str,
        amount_minor: MinorUnits,
    ) -> Result<GiftVoucherRow, StoreError> {
        self.issue_gift_voucher_with_settlement(company_id, period_id, code, recipient_name, amount_minor, false)
    }

    pub fn issue_gift_voucher_with_settlement(
        &mut self, company_id: CompanyId, period_id: PeriodId, code: &str,
        recipient_name: &str, amount_minor: MinorUnits, via_bank_clearing: bool,
    ) -> Result<GiftVoucherRow, StoreError> {
        self.issue_gift_voucher_typed(company_id, period_id, code, recipient_name, amount_minor, via_bank_clearing, 0, "multi_purpose", 0)
    }

    /// Issue a German `Mehrzweckgutschein` (§ 3 Abs. 15 `UStG`, 0% VAT at issue) or `Einzweckgutschein`
    /// (§ 3 Abs. 14 `UStG`, VAT declared at issue, VAT-free redemption), booking optional PSP fees onto `ca.fees`.
    #[expect(clippy::too_many_arguments, reason = "explicit settlement, PSP fee, and § 3 Abs. 14/15 UStG voucher tax kind")]
    pub fn issue_gift_voucher_typed(
        &mut self, company_id: CompanyId, period_id: PeriodId, code: &str, recipient_name: &str,
        amount_minor: MinorUnits, via_bank_clearing: bool, fee_minor: MinorUnits, voucher_kind: &str, vat_rate_bps: u64,
    ) -> Result<GiftVoucherRow, StoreError> {
        if !can_issue_voucher(amount_minor) || amount_minor > 50_000_000 {
            return Err(StoreError::Integrity("voucher amount must be between €0.01 and €500,000".to_owned()));
        }
        let clean_code = code.trim().to_ascii_uppercase();
        let is_sp = voucher_kind.eq_ignore_ascii_case("single_purpose") || voucher_kind.eq_ignore_ascii_case("single_purpose_19") || voucher_kind.eq_ignore_ascii_case("single_purpose_7");
        let ca = self.chart_accounts(company_id)?;
        let a_debit = if via_bank_clearing { ca.bank_clearing } else { ca.cash };
        let eff_fee = if via_bank_clearing { fee_minor.min(amount_minor.saturating_sub(1)) } else { 0 };
        self.run_atomic_tx("issue_gift_voucher", |db| {
            if is_sp && vat_rate_bps > 0 { crate::db::ledger::validate_de_vat_rate_bps(vat_rate_bps)?; }
            // Under § 19 UStG Kleinunternehmer, downgrade Einzweckgutschein to Mehrzweckgutschein (0% deferred liability)
            // so future redemption after leaving KU never treats an untaxed voucher as tax-paid.
            let target_year = i32::try_from(if period_id >= 10_000_000 { period_id / 10_000 } else { period_id / 100 }).ok().filter(|&y| (1970..=2200).contains(&y));
            let is_ku = is_sp && db.check_kleinunternehmer_for_sale_in_year(company_id, target_year, amount_minor)?;
            let (kind_norm, eff_vat) = if is_sp && vat_rate_bps > 0 && !is_ku { ("single_purpose", vat_rate_bps) } else { ("multi_purpose", 0) };
            let mut lines = vec![JournalLine {
                company_id, account_id: a_debit, debit: amount_minor.saturating_sub(eff_fee), credit: 0,
                label: format!("Gift Voucher Issued {clean_code} ({})", recipient_name.trim()),
            }];
            if eff_fee > 0 { lines.push(JournalLine { company_id, account_id: ca.fees, debit: eff_fee, credit: 0, label: format!("PSP fee Voucher {clean_code}") }); }
            if eff_vat > 0 {
                let div = 10_000_u128 + u128::from(eff_vat);
                let net = u64::try_from((u128::from(amount_minor) * 10_000 + div / 2) / div).map_err(|_| StoreError::IntConv)?;
                let vat = amount_minor.saturating_sub(net);
                lines.push(JournalLine { company_id, account_id: ca.voucher_liability, debit: 0, credit: net, label: format!("Einzweckgutschein § 3 Abs. 14 UStG net {clean_code}") });
                if vat > 0 {
                    let v_acc = if eff_vat == 700 { ca.output_vat7 } else { ca.output_vat19 };
                    lines.push(JournalLine { company_id, account_id: v_acc, debit: 0, credit: vat, label: format!("USt Einzweckgutschein {clean_code}") });
                }
            } else {
                lines.push(JournalLine { company_id, account_id: ca.voucher_liability, debit: 0, credit: amount_minor, label: format!("Deferred Voucher Liability {clean_code}") });
            }
            let draft = JournalMove { id: 0, company_id, period_id, state: MoveState::Draft, reference: format!("VOUCHER-{clean_code}"), lines };
            let post = db.post_journal_move(&format!("voucher.issue:{company_id}:{clean_code}"), &draft)?;
            let now = Utc::now().to_rfc3339();
            let signer = db.audit_signer()?;
            let tx = db.conn_mut().savepoint()?;
            tx.execute(
                "INSERT INTO gift_vouchers (company_id, code, recipient_name, initial_minor, balance_minor, issue_move_id, voucher_kind, vat_rate_bps, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?4, ?5, ?6, ?7, ?8)",
                params![to_i64(company_id)?, clean_code, recipient_name.trim(), to_i64(amount_minor)?, post.move_id.map(to_i64).transpose()?, kind_norm, to_i64(eff_vat)?, now],
            )?;
            let id = to_u64(tx.last_insert_rowid())?;
            let audit = format!("voucher.issue|id={id}|code={clean_code}|amt={amount_minor}|kind={kind_norm}|vat={eff_vat}");
            signer.append_tx_company(&tx, company_id, "voucher.issue", audit.as_bytes())?;
            tx.commit()?;
            Ok(GiftVoucherRow {
                id, company_id, code: clean_code, recipient_name: recipient_name.trim().to_owned(),
                initial_minor: amount_minor, balance_minor: amount_minor, issue_move_id: post.move_id,
                voucher_kind: kind_norm.to_owned(), vat_rate_bps: eff_vat, created_at: now,
            })
        })
    }

    /// Redeem a Gift Voucher against `SKR03 1718` / `SKR04 3272` with explicit 7% food vs 19% drink split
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
        self.redeem_gift_voucher_detailed(company_id, period_id, code, food_7_minor, drink_19_minor, 0, 0, venue_name)
    }

    /// Redeem a Gift Voucher with exact 7% food, 19% drink, 0% exempt (e.g. Pfand), and tax-free
    /// employee tip (`§ 3 Nr. 51 EStG` -> `ca.tip_clearing`) allocation.
    #[expect(clippy::too_many_arguments, reason = "explicit German VAT + tip split buckets")]
    pub fn redeem_gift_voucher_detailed(
        &mut self,
        company_id: CompanyId,
        period_id: PeriodId,
        code: &str,
        food_7_minor: MinorUnits,
        drink_19_minor: MinorUnits,
        exempt_0_minor: MinorUnits,
        tip_minor: MinorUnits,
        venue_name: &str,
    ) -> Result<VoucherRedeemResult, StoreError> {
        let redeem_minor = food_7_minor
            .checked_add(drink_19_minor)
            .and_then(|v| v.checked_add(exempt_0_minor))
            .and_then(|v| v.checked_add(tip_minor))
            .ok_or_else(|| StoreError::Integrity("voucher redemption overflow".to_owned()))?;
        let clean_code = code.trim().to_ascii_uppercase();
        self.run_atomic_tx("redeem_gift_voucher", |db| {
            let row: Option<(i64, i64, String, i64)> = db
                .conn_ref()
                .query_row(
                    "SELECT id, balance_minor, COALESCE(voucher_kind, 'multi_purpose'), COALESCE(vat_rate_bps, 0)
                     FROM gift_vouchers WHERE company_id = ?1 AND code = ?2",
                    params![to_i64(company_id)?, clean_code],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
                )
                .optional()?;
            let Some((voucher_id_i, bal_i, v_kind, v_vat_i)) = row else {
                return Err(StoreError::NotFound(format!("gift voucher {clean_code}")));
            };
            let bal = to_u64(bal_i)?;
            let outcome = redeem_voucher(bal, redeem_minor);
            let VoucherRedeemOutcome::Redeemed { new_balance } = outcome else {
                return Ok(VoucherRedeemResult { code: clean_code, outcome, remaining_minor: bal, move_id: None });
            };

            let ca = db.chart_accounts(company_id)?;
            let mut lines = Vec::new();
            let is_sp_voucher = v_kind == "single_purpose";
            if is_sp_voucher {
                // § 3 Abs. 14 UStG: VAT was already declared at issuance; an Einzweckgutschein MUST match
                // its exact statutory VAT bucket and can never absorb mismatched VAT rates or tax-free tips.
                let v_bps = u64::try_from(v_vat_i.max(0)).unwrap_or(0);
                if v_bps > 0 && tip_minor > 0 {
                    return Err(StoreError::Conflict(
                        "Einzweckgutschein (§ 3 Abs. 14 UStG) cannot cover tax-free employee tips (§ 3 Nr. 51 EStG); settle tip via cash/card or Mehrzweckgutschein".to_owned(),
                    ));
                }
                if v_bps == 1900 && (food_7_minor > 0 || exempt_0_minor > 0) {
                    return Err(StoreError::Conflict(
                        "19% Einzweckgutschein (§ 3 Abs. 14 UStG) can only redeem 19% items".to_owned(),
                    ));
                }
                if v_bps == 700 && (drink_19_minor > 0 || exempt_0_minor > 0) {
                    return Err(StoreError::Conflict(
                        "7% Einzweckgutschein (§ 3 Abs. 14 UStG) can only redeem 7% items".to_owned(),
                    ));
                }
                let net_of = |gross: u64| -> Result<u64, StoreError> {
                    if v_bps == 0 { return Ok(gross); }
                    let div = 10_000_u128 + u128::from(v_bps);
                    u64::try_from((u128::from(gross) * 10_000 + div / 2) / div).map_err(|_| StoreError::IntConv)
                };
                let net_rel = net_of(bal)?.saturating_sub(net_of(new_balance)?);
                let rev_acc = match v_bps { 700 => ca.rev7, 1900 => ca.rev19, _ => ca.rev0 };
                let tip_alloc = if v_bps == 0 { tip_minor.min(net_rel) } else { 0 };
                let rev_alloc = net_rel.saturating_sub(tip_alloc);
                let vch_acc = db.voucher_issued_liability_account(company_id, &clean_code, ca.voucher_liability);
                if net_rel > 0 {
                    lines.push(JournalLine { company_id, account_id: vch_acc, debit: net_rel, credit: 0, label: format!("Redeem Einzweckgutschein {clean_code} ({})", venue_name.trim()) });
                }
                if rev_alloc > 0 {
                    lines.push(JournalLine { company_id, account_id: rev_acc, debit: 0, credit: rev_alloc, label: format!("Einzweckgutschein Release § 3 Abs. 14 UStG ({})", venue_name.trim()) });
                }
                if tip_alloc > 0 {
                    db.conn_ref().execute("INSERT OR IGNORE INTO accounts (company_id, code, name_en, name_de, kind) VALUES (?1, ?2, 'Employee Tips Clearing (§ 3 Nr. 51 EStG)', 'Trinkgeld durchlaufend § 3 Nr. 51 EStG', 'liability')", params![to_i64(company_id)?, to_i64(ca.tip_clearing)?])?;
                    lines.push(JournalLine { company_id, account_id: ca.tip_clearing, debit: 0, credit: tip_alloc, label: format!("Voucher Tip § 3 Nr. 51 EStG ({clean_code})") });
                }
            } else {
                let target_year = i32::try_from(if period_id >= 10_000_000 { period_id / 10_000 } else { period_id / 100 }).ok().filter(|&y| (1970..=2200).contains(&y));
                let is_ku = db.check_kleinunternehmer_for_sale_in_year(company_id, target_year, food_7_minor.saturating_add(drink_19_minor).saturating_add(exempt_0_minor))?;
                let vch_acc = db.voucher_issued_liability_account(company_id, &clean_code, ca.voucher_liability);
                lines.push(JournalLine { company_id, account_id: vch_acc, debit: redeem_minor, credit: 0, label: format!("Redeem Voucher {clean_code} ({})", venue_name.trim()) });
                if is_ku {
                    let tot_items = food_7_minor.saturating_add(drink_19_minor).saturating_add(exempt_0_minor);
                    if tot_items > 0 {
                        lines.push(JournalLine { company_id, account_id: ca.rev0, debit: 0, credit: tot_items, label: format!("Voucher Revenue § 19 UStG 0% ({})", venue_name.trim()) });
                    }
                } else {
                    if food_7_minor > 0 {
                        let net7 = u64::try_from((u128::from(food_7_minor) * 10_000 + 5_350) / 10_700).map_err(|_| StoreError::Integrity("voucher 7% VAT overflow".to_owned()))?;
                        let vat7 = food_7_minor.saturating_sub(net7);
                        lines.push(JournalLine { company_id, account_id: ca.rev7, debit: 0, credit: net7, label: format!("Voucher Food Revenue 7% ({})", venue_name.trim()) });
                        if vat7 > 0 { lines.push(JournalLine { company_id, account_id: ca.output_vat7, debit: 0, credit: vat7, label: format!("USt 7% Voucher {clean_code}") }); }
                    }
                    if drink_19_minor > 0 {
                        let net19 = u64::try_from((u128::from(drink_19_minor) * 10_000 + 5_950) / 11_900).map_err(|_| StoreError::Integrity("voucher 19% VAT overflow".to_owned()))?;
                        let vat19 = drink_19_minor.saturating_sub(net19);
                        lines.push(JournalLine { company_id, account_id: ca.rev19, debit: 0, credit: net19, label: format!("Voucher Revenue 19% ({})", venue_name.trim()) });
                        if vat19 > 0 { lines.push(JournalLine { company_id, account_id: ca.output_vat19, debit: 0, credit: vat19, label: format!("USt 19% Voucher {clean_code}") }); }
                    }
                    if exempt_0_minor > 0 {
                        lines.push(JournalLine { company_id, account_id: ca.rev0, debit: 0, credit: exempt_0_minor, label: format!("Voucher Tax-Exempt Revenue 0% ({})", venue_name.trim()) });
                    }
                }
                if tip_minor > 0 {
                    db.conn_ref().execute("INSERT OR IGNORE INTO accounts (company_id, code, name_en, name_de, kind) VALUES (?1, ?2, 'Employee Tips Clearing (§ 3 Nr. 51 EStG)', 'Trinkgeld durchlaufend § 3 Nr. 51 EStG', 'liability')", params![to_i64(company_id)?, to_i64(ca.tip_clearing)?])?;
                    lines.push(JournalLine { company_id, account_id: ca.tip_clearing, debit: 0, credit: tip_minor, label: format!("Voucher Tip § 3 Nr. 51 EStG ({clean_code})") });
                }
            }
            let move_id = if lines.is_empty() {
                None
            } else {
                let ref_prefix = if is_sp_voucher { "REDEEM-SP" } else { "REDEEM" };
                let draft = JournalMove {
                    id: 0, company_id, period_id, state: MoveState::Draft,
                    reference: format!("{ref_prefix}-{clean_code}-{new_balance}"), lines,
                };
                db.post_journal_move(
                    &format!("voucher.redeem:{company_id}:{clean_code}:{bal}->{new_balance}"), &draft,
                )?.move_id
            };
            let signer = db.audit_signer()?;
            let tx = db.conn_mut().savepoint()?;
            tx.execute(
                "UPDATE gift_vouchers SET balance_minor = ?1 WHERE id = ?2",
                params![to_i64(new_balance)?, voucher_id_i],
            )?;
            let audit = format!(
                "voucher.redeem|code={clean_code}|amt={redeem_minor}|food7={food_7_minor}|drink19={drink_19_minor}|ex0={exempt_0_minor}|tip={tip_minor}|rem={new_balance}|venue={}",
                venue_name.trim()
            );
            signer.append_tx_company(&tx, company_id, "voucher.redeem", audit.as_bytes())?;
            tx.commit()?;
            Ok(VoucherRedeemResult {
                code: clean_code, outcome, remaining_minor: new_balance, move_id,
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
            "SELECT id, code, recipient_name, initial_minor, balance_minor, issue_move_id,
                    COALESCE(voucher_kind, 'multi_purpose'), COALESCE(vat_rate_bps, 0), created_at
             FROM gift_vouchers WHERE company_id = ?1 ORDER BY id DESC",
        )?;
        let rows = stmt.query_map(params![to_i64(company_id)?], |r| {
            Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, i64>(3)?, r.get::<_, i64>(4)?, r.get::<_, Option<i64>>(5)?, r.get::<_, String>(6)?, r.get::<_, i64>(7)?, r.get::<_, String>(8)?))
        })?;
        let mut out = Vec::new();
        for item in rows {
            let (id, code, recipient_name, initial_minor, balance_minor, issue_move_id, voucher_kind, vat_i, created_at) = item?;
            out.push(GiftVoucherRow {
                id: to_u64(id)?, company_id, code, recipient_name,
                initial_minor: to_u64(initial_minor)?, balance_minor: to_u64(balance_minor)?,
                issue_move_id: issue_move_id.map(to_u64).transpose()?, voucher_kind,
                vat_rate_bps: u64::try_from(vat_i.max(0)).unwrap_or(0), created_at,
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
        Ok(LoyaltyAccountRow { contact_id, company_id, stamps: next_stamps, points: next_points, updated_at: now })
    }

    /// Post a refundable Pfand deposit directly into `ca.pfand_liability` (`1719` / `3273`), never `ca.rev0`.
    pub fn post_pos_pfand_deposit(
        &mut self, company_id: CompanyId, period_id: PeriodId, idem_key: &str,
        method: statera_core::pos::PaymentMethod, amount_minor: MinorUnits,
    ) -> Result<(), StoreError> {
        if amount_minor == 0 { return Ok(()); }
        let ca = self.chart_accounts(company_id)?;
        let debit_acc = if method == statera_core::pos::PaymentMethod::Cash { ca.cash } else { ca.bank };
        self.conn_ref().execute("INSERT OR IGNORE INTO accounts (company_id, code, name_en, name_de, kind) VALUES (?1, ?2, 'Refundable Deposit Liability (Pfand)', 'Pfandverbindlichkeiten', 'liability')", params![to_i64(company_id)?, to_i64(ca.pfand_liability)?])?;
        let _ = self.post_journal_move(idem_key, &JournalMove {
            id: 0, company_id, period_id, state: MoveState::Draft, reference: format!("PFAND-{idem_key}"),
            lines: vec![
                JournalLine { company_id, account_id: debit_acc, debit: amount_minor, credit: 0, label: "POS Pfand deposit".to_owned() },
                JournalLine { company_id, account_id: ca.pfand_liability, debit: 0, credit: amount_minor, label: "Refundable Pfand liability".to_owned() },
            ],
        })?;
        Ok(())
    }

    /// Redeem voucher balance toward refundable Pfand liability (`Dr ca.voucher_liability / Cr ca.pfand_liability`).
    pub fn redeem_voucher_for_pfand(
        &mut self, company_id: CompanyId, period_id: PeriodId, code: &str, amount_minor: MinorUnits, venue_name: &str,
    ) -> Result<(), StoreError> {
        let clean = code.trim().to_ascii_uppercase();
        self.run_atomic_tx("redeem_voucher_pfand", |db| {
            let (vid, bal_i, v_kind, v_vat_i): (i64, i64, String, i64) = db.conn_ref().query_row(
                "SELECT id, balance_minor, COALESCE(voucher_kind, 'multi_purpose'), COALESCE(vat_rate_bps, 0) FROM gift_vouchers WHERE company_id = ?1 AND code = ?2",
                params![to_i64(company_id)?, clean], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )?;
            if v_kind == "single_purpose" && v_vat_i > 0 {
                return Err(StoreError::Conflict(format!("Einzweckgutschein '{clean}' (§ 3 Abs. 14 UStG) cannot be redeemed against 0% refundable Pfand; settle Pfand via cash/card or Mehrzweckgutschein")));
            }
            let bal = to_u64(bal_i)?;
            let VoucherRedeemOutcome::Redeemed { new_balance } = redeem_voucher(bal, amount_minor) else {
                return Err(StoreError::Conflict(format!("Gift voucher '{clean}' insufficient for Pfand redemption")));
            };
            let ca = db.chart_accounts(company_id)?;
            db.conn_ref().execute("INSERT OR IGNORE INTO accounts (company_id, code, name_en, name_de, kind) VALUES (?1, ?2, 'Refundable Deposit Liability (Pfand)', 'Pfandverbindlichkeiten', 'liability')", params![to_i64(company_id)?, to_i64(ca.pfand_liability)?])?;
            let _ = db.post_journal_move(&format!("voucher.pfand:{company_id}:{clean}:{bal}->{new_balance}"), &JournalMove {
                id: 0, company_id, period_id, state: MoveState::Draft, reference: format!("REDEEM-PFAND-{clean}-{new_balance}"),
                lines: vec![
                    JournalLine { company_id, account_id: ca.voucher_liability, debit: amount_minor, credit: 0, label: format!("Redeem voucher {clean} for Pfand ({})", venue_name.trim()) },
                    JournalLine { company_id, account_id: ca.pfand_liability, debit: 0, credit: amount_minor, label: format!("Refundable Pfand liability ({clean})") },
                ],
            })?;
            db.conn_ref().execute("UPDATE gift_vouchers SET balance_minor = ?1 WHERE id = ?2", params![to_i64(new_balance)?, vid])?;
            Ok(())
        })
    }
}
