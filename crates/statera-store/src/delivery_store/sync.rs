//! Delivery Outbox, Master Menu Push, Auto-86 Multi-Channel Fan-Out, Store Pause & Demo Seed.

use chrono::Utc;
use rusqlite::{OptionalExtension, params};
use statera_core::CompanyId;
use statera_core::delivery::{
    DeliveryPlatform, MenuSyncItemInput, build_native_availability_payload,
    build_native_menu_push_payload, build_native_pause_payload, sample_native_webhook_payload,
};

use crate::db::{StateraDb, StoreError, to_i64, to_u64};
use crate::slice9::FiscalMode;

use super::{
    DeliveryChannelRow, DeliverySyncOutboxRow, DeliveryUpsertChannelReq, now_unix_u64,
};

impl StateraDb {
    pub(crate) fn enqueue_delivery_outbox(
        &self,
        company_id: CompanyId,
        channel: &DeliveryChannelRow,
        action: &str,
        rel_path: &str,
        payload: &serde_json::Value,
    ) -> Result<u64, StoreError> {
        let target = if channel.api_base_url.is_empty() {
            rel_path.to_owned()
        } else {
            format!("{}{rel_path}", channel.api_base_url.trim_end_matches('/'))
        };
        let now = Utc::now().to_rfc3339();
        self.conn_ref().execute(
            "INSERT INTO delivery_sync_outbox
             (company_id, channel_id, platform, action, target_url, payload_json, status, created_at)
             VALUES (?1,?2,?3,?4,?5,?6,'queued',?7)",
            params![
                to_i64(company_id)?,
                to_i64(channel.id)?,
                channel.platform,
                action,
                target,
                serde_json::to_string(payload)?,
                now
            ],
        )?;
        to_u64(self.conn_ref().last_insert_rowid())
    }

    /// Pause (Snooze) or Resume 1 channel (or ALL enabled channels when `channel_id` is `None`).
    pub fn pause_delivery_channels(
        &mut self,
        company_id: CompanyId,
        channel_id: Option<u64>,
        pause_mins: u64,
        reason: &str,
    ) -> Result<Vec<DeliveryChannelRow>, StoreError> {
        let now_u = now_unix_u64();
        let until_u = if pause_mins == 0 {
            0
        } else {
            now_u.saturating_add(pause_mins.saturating_mul(60))
        };
        let paused = pause_mins > 0;
        let now_iso = Utc::now().to_rfc3339();
        let channels: Vec<DeliveryChannelRow> = self
            .list_delivery_channels(company_id)?
            .into_iter()
            .filter(|c| c.enabled && channel_id.is_none_or(|id| c.id == id))
            .collect();
        for ch in &channels {
            self.conn_ref().execute(
                "UPDATE delivery_channels SET paused_until_unix = ?1, pause_reason = ?2, updated_at = ?3
                 WHERE company_id = ?4 AND id = ?5",
                params![to_i64(until_u)?, reason.trim(), now_iso, to_i64(company_id)?, to_i64(ch.id)?],
            )?;
            if let Some(plat) = DeliveryPlatform::parse_slug(&ch.platform)
                && plat != DeliveryPlatform::DirectWebshop
            {
                let (path, payload) =
                    build_native_pause_payload(plat, &ch.external_store_id, paused, until_u, reason);
                let act = if paused { "pause_store" } else { "resume_store" };
                let _ = self.enqueue_delivery_outbox(company_id, ch, act, &path, &payload)?;
            }
        }
        self.list_delivery_channels(company_id)
    }

    /// 1-click Master Menu Push: transforms Statera's menu with per-channel markup & 86 states
    /// into native Lieferando (JET) / Wolt / Uber Eats JSON and queues durable outbox sync.
    pub fn sync_master_menu_to_channel(
        &mut self,
        company_id: CompanyId,
        channel_id: u64,
    ) -> Result<(u64, usize), StoreError> {
        let ch = self.get_channel_secret_by_id(company_id, channel_id)?.row;
        let plat = DeliveryPlatform::parse_slug(&ch.platform)
            .ok_or_else(|| StoreError::Integrity("invalid platform".to_owned()))?;
        let menu = self.list_menu_items(company_id)?;
        let items: Vec<MenuSyncItemInput> = menu
            .into_iter()
            .filter(|m| m.venue_name.is_empty() || m.venue_name.eq_ignore_ascii_case("ALL") || m.venue_name.eq_ignore_ascii_case(&ch.venue_name))
            .map(|m| MenuSyncItemInput {
                id: m.id,
                sku: format!("MENU-{}", m.id),
                category: m.category,
                name: m.name,
                base_price_minor: m.price_minor,
                vat_bps: m.vat_bps,
                sold_out: m.sold_out,
                portions_left: m.portions_left,
                allergens: m.allergens,
            })
            .collect();
        let count = items.len();
        let (path, payload) = build_native_menu_push_payload(
            plat,
            &ch.external_store_id,
            &ch.venue_name,
            ch.menu_markup_bps,
            &items,
        );
        // Do NOT stamp `last_menu_sync_at` on enqueue — only stamp after real 2xx partner delivery in dispatcher!
        let outbox_id =
            self.enqueue_delivery_outbox(company_id, &ch, "push_full_menu", &path, &payload)?;
        Ok((outbox_id, count))
    }

    /// Automatically called by `set_menu_item_86`: fans out 1-click Auto-86 to ALL enabled
    /// third-party delivery channels (`Lieferando`, `Wolt`, `Uber Eats`, `Glovo`, etc.)!
    pub fn fanout_menu_item_86_to_delivery(&self, company_id: CompanyId, item_id: u64, sold_out: bool) -> Result<usize, StoreError> {
        if !self.is_module_enabled(company_id, "delivery-aggregators")? { return Ok(0); }
        let Some((venue_name, item_name)) = self.conn_ref().query_row(
            "SELECT venue_name, name FROM hospitality_menu_items WHERE company_id = ?1 AND id = ?2",
            params![to_i64(company_id)?, to_i64(item_id)?], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)),
        ).optional()? else { return Ok(0); };
        let resume_unix = now_unix_u64().saturating_add(43_200);
        let sku = format!("MENU-{item_id}");
        let mut pushed = 0_usize;
        for ch in self.list_delivery_channels(company_id)? {
            if !ch.enabled {
                continue;
            }
            if !venue_name.is_empty() && !venue_name.eq_ignore_ascii_case("ALL") && !ch.venue_name.eq_ignore_ascii_case(&venue_name) {
                continue;
            }
            let Some(plat) = DeliveryPlatform::parse_slug(&ch.platform) else {
                continue;
            };
            if plat == DeliveryPlatform::DirectWebshop {
                continue;
            }
            let (path, payload) = build_native_availability_payload(
                plat,
                &ch.external_store_id,
                &sku,
                &item_name,
                sold_out,
                resume_unix,
            );
            let _ = self.enqueue_delivery_outbox(company_id, &ch, "sync_item_86", &path, &payload)?;
            pushed += 1;
        }
        Ok(pushed)
    }

    pub fn list_delivery_outbox(&self, company_id: CompanyId, limit: usize) -> Result<Vec<DeliverySyncOutboxRow>, StoreError> {
        let mut stmt = self.conn_ref().prepare("SELECT id, company_id, channel_id, platform, action, target_url, payload_json, status, attempts, last_error, created_at FROM delivery_sync_outbox WHERE company_id = ?1 ORDER BY id DESC LIMIT ?2")?;
        let lim = u64::try_from(limit).unwrap_or(50);
        let rows = stmt.query_map(params![to_i64(company_id)?, to_i64(lim)?], Self::outbox_from_row)?.collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    pub fn list_pending_delivery_outbox(&self, limit: usize) -> Result<Vec<DeliverySyncOutboxRow>, StoreError> {
        let mut stmt = self.conn_ref().prepare(
            "SELECT o.id, o.company_id, o.channel_id, o.platform, o.action, o.target_url, o.payload_json, o.status, o.attempts, o.last_error, o.created_at
             FROM delivery_sync_outbox o
             WHERE o.status IN ('queued', 'retrying') AND o.attempts < 5
               AND EXISTS (SELECT 1 FROM company_modules cm WHERE cm.company_id = o.company_id AND cm.module_id = 'delivery-aggregators' AND cm.enabled = 1)
             ORDER BY o.id ASC LIMIT ?1",
        )?;
        let lim = u64::try_from(limit).unwrap_or(20);
        let rows = stmt.query_map(params![to_i64(lim)?], Self::outbox_from_row)?.collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    fn outbox_from_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<DeliverySyncOutboxRow> {
        Ok(DeliverySyncOutboxRow {
            id: u64::try_from(r.get::<_, i64>(0)?).unwrap_or(0), company_id: u64::try_from(r.get::<_, i64>(1)?).unwrap_or(0),
            channel_id: u64::try_from(r.get::<_, i64>(2)?).unwrap_or(0), platform: r.get(3)?, action: r.get(4)?,
            target_url: r.get(5)?, payload_json: r.get(6)?, status: r.get(7)?,
            attempts: u64::try_from(r.get::<_, i64>(8)?).unwrap_or(0), last_error: r.get(9)?, created_at: r.get(10)?,
        })
    }

    /// Record real HTTP partner dispatch outcome; ONLY stamps `last_menu_sync_at` after genuine `2xx` delivery.
    pub fn mark_delivery_outbox_status(&mut self, job_id: u64, channel_id: u64, action: &str, status: &str, last_error: &str) -> Result<(), StoreError> {
        self.conn_mut().execute("UPDATE delivery_sync_outbox SET status = ?1, attempts = attempts + 1, last_error = ?2 WHERE id = ?3", params![status, last_error, to_i64(job_id)?])?;
        if status == "sent" && action == "push_full_menu" {
            let now = Utc::now().to_rfc3339();
            self.conn_mut().execute(
                "UPDATE delivery_channels SET last_menu_sync_at = ?1, updated_at = ?1 WHERE id = ?2",
                params![now, to_i64(channel_id)?],
            )?;
        }
        Ok(())
    }

    /// Seed realistic Lieferando, Wolt, Uber Eats & Direct €0 channels + live sample orders.
    pub fn seed_delivery_aggregators_demo(&mut self, company_id: CompanyId) -> Result<(), StoreError> {
        if self.is_latched_de_prod()? {
            return Err(StoreError::Forbidden("Demo delivery aggregator seeding is forbidden in latched German KassenSichV de_prod".to_owned()));
        }
        if !self.list_delivery_channels(company_id)?.is_empty() {
            return Ok(());
        }
        let defaults = [
            ("lieferando", "Lieferando · Lindenhof", "lindenhof-jet-101", "whsec_demo_lieferando_2026", 1400, "de_vat_19", 1000, false),
            ("wolt", "Wolt · Lindenhof", "lindenhof-wolt-202", "whsec_demo_wolt_2026", 2800, "eu_reverse_charge_13b", 1500, false),
            ("ubereats", "Uber Eats · Lindenhof", "lindenhof-uber-303", "whsec_demo_ubereats_2026", 3000, "eu_reverse_charge_13b", 1500, false),
            ("direct", "Statera Direct €0 · Lindenhof", "lindenhof-direct", "whsec_direct_native", 0, "direct_zero", 0, true),
        ];
        for (plat, name, store_id, sec, comm, reg, markup, auto_acc) in defaults {
            let _ = self.upsert_delivery_channel(company_id, &DeliveryUpsertChannelReq {
                platform: plat.to_owned(), display_name: name.to_owned(), venue_name: "Lindenhof Gartenhaus".to_owned(),
                external_store_id: store_id.to_owned(), webhook_secret: sec.to_owned(), api_base_url: String::new(),
                enabled: true, auto_accept: auto_acc, default_prep_mins: 25,
                commission_bps: Some(comm), commission_tax_regime: Some(reg.to_owned()), menu_markup_bps: Some(markup),
            })?;
        }
        let lf_raw = serde_json::to_vec(&sample_native_webhook_payload(DeliveryPlatform::Lieferando, "JET-2026-8841"))?;
        let lf_sig = statera_pqc::compute_hmac_sha256_hex(b"whsec_demo_lieferando_2026", &lf_raw);
        let _ = self.ingest_delivery_webhook_inner(DeliveryPlatform::Lieferando, "lindenhof-jet-101", &lf_raw, (Some(&lf_sig), None), FiscalMode::DevSandbox, false)?;

        let wlt_raw = serde_json::to_vec(&sample_native_webhook_payload(DeliveryPlatform::Wolt, "WLT-2026-4412"))?;
        let wlt_sig = statera_pqc::compute_hmac_sha256_hex(b"whsec_demo_wolt_2026", &wlt_raw);
        let (wlt_ord, _) = self.ingest_delivery_webhook_inner(DeliveryPlatform::Wolt, "lindenhof-wolt-202", &wlt_raw, (Some(&wlt_sig), None), FiscalMode::DevSandbox, false)?;
        let _ = self.accept_delivery_order(company_id, wlt_ord.id, 20, FiscalMode::DevSandbox, None)?;

        let ue_raw = serde_json::to_vec(&sample_native_webhook_payload(DeliveryPlatform::UberEats, "UE-2026-7719"))?;
        let ue_sig = statera_pqc::compute_hmac_sha256_hex(b"whsec_demo_ubereats_2026", &ue_raw);
        let (ue_ord, _) = self.ingest_delivery_webhook_inner(DeliveryPlatform::UberEats, "lindenhof-uber-303", &ue_raw, (Some(&ue_sig), None), FiscalMode::DevSandbox, false)?;
        let _ = self.accept_delivery_order(company_id, ue_ord.id, 25, FiscalMode::DevSandbox, None)?;
        let _ = self.advance_delivery_order_status(company_id, ue_ord.id, "ready_for_pickup", "")?;
        let _ = self.advance_delivery_order_status(company_id, ue_ord.id, "delivered", "")?;
        Ok(())
    }

    /// Post an idempotent balanced GL move for a reconciled delivery payout batch:
    /// `Dr bank (payout) + Dr fees (commission + adjustments) + Dr input_vat19 (comm VAT + § 13b)
    /// / Cr ar (or bank_clearing for direct) + Cr output_vat19 (§ 13b)`.
    pub(crate) fn post_delivery_settlement_gl_tx(
        &mut self,
        s: &DeliverySettlementGl,
    ) -> Result<(), StoreError> {
        use statera_core::ledger::{JournalLine, JournalMove, MoveState};
        if s.gross_minor == 0 {
            return Ok(());
        }
        let ca = self.chart_accounts(s.company_id)?;
        let period_id = crate::slice2::current_period_id();
        let order_diff = s.gross_minor.saturating_sub(
            s.comm_minor.saturating_add(s.comm_vat_minor).saturating_add(s.expected_net_minor),
        );
        if s.platform != DeliveryPlatform::DirectWebshop && order_diff != 0 {
            return Err(StoreError::Conflict(format!(
                "Delivery settlement order_diff={order_diff} (gross={} != comm={} + comm_vat={} + expected_net={}) — reconcile itemized order discrepancies instead of plugging into fees",
                s.gross_minor, s.comm_minor, s.comm_vat_minor, s.expected_net_minor
            )));
        }
        let rc_vat19 = u64::try_from((u128::from(s.rc_comm_minor) * 1900 + 5_000) / 10_000)
            .map_err(|_| StoreError::IntConv)?;
        let credit_acct = if s.platform == DeliveryPlatform::DirectWebshop {
            ca.bank_clearing
        } else {
            ca.ar
        };
        let plat = s.platform.as_str();
        let mut lines = Vec::new();
        if s.platform == DeliveryPlatform::DirectWebshop {
            // Direct webshop orders already booked PSP fees onto `ca.fees` during capture; clear into `ca.transit`.
            if s.bank_payout_minor > 0 {
                lines.push(JournalLine { company_id: s.company_id, account_id: ca.transit, debit: s.bank_payout_minor, credit: 0, label: format!("Direct webshop payout transit {plat} batch #{}", s.batch_id) });
                lines.push(JournalLine { company_id: s.company_id, account_id: ca.bank_clearing, debit: 0, credit: s.bank_payout_minor, label: format!("Clear PSP bank clearing {plat} batch #{}", s.batch_id) });
            }
        } else {
            let is_ku = self.get_company_legal_profile(s.company_id)?.kleinunternehmer_active;
            if s.bank_payout_minor > 0 {
                lines.push(JournalLine { company_id: s.company_id, account_id: ca.transit, debit: s.bank_payout_minor, credit: 0, label: format!("Delivery payout transit {plat} batch #{}", s.batch_id) });
            }
            if s.comm_minor > 0 {
                lines.push(JournalLine { company_id: s.company_id, account_id: ca.fees, debit: s.comm_minor, credit: 0, label: format!("Delivery commission {plat} batch #{}", s.batch_id) });
            }
            if s.adjustments_minor > 0 {
                // § 17 UStG: delivery refund/missing-item adjustments reduce taxable takeaway revenue + 7% USt (or rev0 under § 19 UStG).
                if is_ku {
                    lines.push(JournalLine { company_id: s.company_id, account_id: ca.rev0, debit: s.adjustments_minor, credit: 0, label: format!("Delivery § 17 adjustment § 19 UStG {plat} batch #{}", s.batch_id) });
                } else {
                    let net_adj = u64::try_from((u128::from(s.adjustments_minor) * 10_000 + 5_350) / 10_700).map_err(|_| StoreError::IntConv)?;
                    let vat_adj = s.adjustments_minor.saturating_sub(net_adj);
                    if net_adj > 0 {
                        lines.push(JournalLine { company_id: s.company_id, account_id: ca.rev7, debit: net_adj, credit: 0, label: format!("Delivery § 17 UStG revenue adjustment 7% {plat} batch #{}", s.batch_id) });
                    }
                    if vat_adj > 0 {
                        lines.push(JournalLine { company_id: s.company_id, account_id: ca.output_vat7, debit: vat_adj, credit: 0, label: format!("Delivery § 17 UStG VAT 7% adjustment {plat} batch #{}", s.batch_id) });
                    }
                }
            }
            if s.comm_vat_minor > 0 {
                let vat_deb_acc = if is_ku { ca.fees } else { ca.input_vat19 };
                let vat_lbl = if is_ku { format!("Delivery commission VAT § 19 UStG non-deductible {plat} batch #{}", s.batch_id) } else { format!("Vorsteuer 19% {plat} commission batch #{}", s.batch_id) };
                lines.push(JournalLine { company_id: s.company_id, account_id: vat_deb_acc, debit: s.comm_vat_minor, credit: 0, label: vat_lbl });
            }
            if rc_vat19 > 0 {
                // § 13b UStG + § 19 Abs. 1 S. 4 UStG: Kleinunternehmer owes § 13b output VAT (KZ 47) without Vorsteuer deduction (KZ 67).
                let rc_deb_acc = if is_ku { ca.fees } else { ca.input_vat_13b };
                let rc_deb_lbl = if is_ku { format!("§ 13b UStG non-deductible VAT expense § 19 UStG {plat} batch #{}", s.batch_id) } else { format!("§ 13b UStG Vorsteuer 19% (KZ 67) {plat} batch #{}", s.batch_id) };
                lines.push(JournalLine { company_id: s.company_id, account_id: rc_deb_acc, debit: rc_vat19, credit: 0, label: rc_deb_lbl });
                lines.push(JournalLine { company_id: s.company_id, account_id: ca.output_vat_13b, debit: 0, credit: rc_vat19, label: format!("§ 13b UStG Umsatzsteuer 19% (KZ 47) {plat} batch #{}", s.batch_id) });
            }
            lines.push(JournalLine { company_id: s.company_id, account_id: credit_acct, debit: 0, credit: s.gross_minor, label: format!("Clear delivery receivable {plat} batch #{}", s.batch_id) });
        }
        if lines.is_empty() {
            return Ok(());
        }
        let draft = JournalMove {
            id: 0,
            company_id: s.company_id,
            period_id,
            state: MoveState::Draft,
            reference: format!("DELIVERY-SETTLE-{}-{}", plat.to_ascii_uppercase(), s.batch_id),
            lines,
        };
        let _ = self.post_journal_move(
            &format!("delivery:settle:{}:{}", s.company_id, s.batch_id),
            &draft,
        )?;
        Ok(())
    }

    /// Post an idempotent clearing move (`Dr ar / Cr bank`) linking a prepaid online order
    /// with POS Z-Report (`Dr bank / Cr rev+vat`).
    pub fn post_direct_order_prepaid_clearing_tx(
        &mut self,
        company_id: CompanyId,
        order_id: u64,
        display_code: &str,
        gross_minor: u64,
    ) -> Result<(), StoreError> {
        if gross_minor == 0 {
            return Ok(());
        }
        let ca = self.chart_accounts(company_id)?;
        let period_id = crate::slice2::current_period_id();
        let draft = statera_core::ledger::JournalMove {
            id: 0,
            company_id,
            period_id,
            state: statera_core::ledger::MoveState::Draft,
            reference: format!("DIRECT-PREPAID-CLEAR-{display_code}"),
            lines: vec![
                statera_core::ledger::JournalLine {
                    company_id,
                    account_id: ca.ar,
                    debit: gross_minor,
                    credit: 0,
                    label: format!("Clear prepaid online order {display_code} advance"),
                },
                statera_core::ledger::JournalLine {
                    company_id,
                    account_id: ca.bank,
                    debit: 0,
                    credit: gross_minor,
                    label: format!("Offset POS card leg for prepaid online order {display_code}"),
                },
            ],
        };
        let _ = self.post_journal_move(&format!("delivery:prepaid-clear:{company_id}:{order_id}"), &draft)?;
        Ok(())
    }

    /// Mark a direct `/order` checkout as `paid_online` on verified full-amount PSP capture, and
    /// post the idempotent prepaid-clearing leg if the kitchen already accepted the order.
    pub fn mark_direct_order_paid_online_tx(&mut self, company_id: CompanyId, display_code: &str, paid_minor: u64) -> Result<(), StoreError> {
        let code = display_code.trim();
        if code.is_empty() { return Ok(()); }
        let cid_i = to_i64(company_id)?;
        let row: Option<(i64, String, i64)> = self.conn_ref().query_row(
            "SELECT id, status, gross_total_minor FROM delivery_orders WHERE company_id = ?1 AND display_code = ?2 AND platform = 'direct' ORDER BY id DESC LIMIT 1",
            params![cid_i, code], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        ).optional()?;
        let Some((oid_i, status, gross_i)) = row else { return Ok(()); };
        let gross = u64::try_from(gross_i.max(0)).unwrap_or(0);
        if paid_minor < gross {
            return Err(StoreError::Conflict(format!("Direct order '{code}' underpaid: captured {paid_minor} < gross {gross}")));
        }
        self.conn_ref().execute(
            "UPDATE delivery_orders SET payment_status = 'paid_online', updated_at = ?1 WHERE company_id = ?2 AND id = ?3 AND payment_status = 'direct_online'",
            params![Utc::now().to_rfc3339(), cid_i, oid_i],
        )?;
        if matches!(status.as_str(), "accepted" | "preparing" | "ready" | "ready_for_pickup" | "picked_up" | "dispatched" | "completed" | "delivered") {
            self.post_direct_order_prepaid_clearing_tx(company_id, to_u64(oid_i)?, code, gross)?;
        }
        Ok(())
    }

    pub(crate) fn post_delivery_cancel_storno_tx(&mut self, company_id: CompanyId, ord: &super::DeliveryOrderRow, reason: &str) -> Result<(), StoreError> {
        use statera_core::ledger::{JournalLine, JournalMove, MoveState};
        let ca = self.chart_accounts(company_id)?;
        let credit_acc = if ord.payment_status == "cash_on_delivery" { ca.cash } else { ca.bank };
        let key_pat = format!("delivery-{}-{}-%", ord.platform, ord.id);
        let receipts: Vec<PosReceiptRow> = {
            let mut stmt = self.conn_ref().prepare(
                "SELECT r.id, r.session_id, s.state, r.method, r.vat_rate_bps, r.is_tip, COALESCE(r.is_pfand, 0), r.amount_minor
                 FROM pos_receipts r JOIN pos_sessions s ON s.id = r.session_id
                 WHERE s.company_id = ?1 AND r.idempotency_key LIKE ?2",
            )?;
            stmt.query_map(params![to_i64(company_id)?, key_pat], |r| {
                Ok((
                    r.get::<_, i64>(0)?, r.get::<_, i64>(1)?, r.get::<_, String>(2)?, r.get::<_, String>(3)?,
                    u64::try_from(r.get::<_, i64>(4)?.max(0)).unwrap_or(0),
                    r.get::<_, i64>(5)? != 0, r.get::<_, i64>(6)? != 0,
                    u64::try_from(r.get::<_, i64>(7)?.max(0)).unwrap_or(0),
                ))
            })?.collect::<Result<Vec<_>, _>>()?
        };
        let now = Utc::now().to_rfc3339();
        let (mut lines, mut total_cr) = (Vec::new(), 0_u64);
        for (rid, sid, sess_state, method, bps, is_tip, is_pfand, amt) in receipts {
            if amt == 0 { continue; }
            if sess_state == "opened" {
                let inserted = self.conn_ref().execute(
                    "INSERT OR IGNORE INTO pos_receipt_cancellations (company_id, session_id, orig_receipt_id, amount_minor, method, reason, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                    params![to_i64(company_id)?, sid, rid, to_i64(amt)?, method, reason, now],
                )?;
                if inserted > 0 {
                    let col = if method == "cash" { "cash_sales_minor" } else { "card_sales_minor" };
                    let sql = format!("UPDATE pos_sessions SET {col} = MAX(0, {col} - ?1) WHERE id = ?2 AND state = 'opened'");
                    self.conn_ref().execute(&sql, params![to_i64(amt)?, sid])?;
                }
                continue;
            }
            total_cr = total_cr.saturating_add(amt);
            if is_tip {
                lines.push(JournalLine { company_id, account_id: ca.tip_clearing, debit: amt, credit: 0, label: format!("Delivery cancel tip storno {} ({reason})", ord.display_code) });
            } else if is_pfand {
                lines.push(JournalLine { company_id, account_id: ca.pfand_liability, debit: amt, credit: 0, label: format!("Delivery cancel Pfand storno {} ({reason})", ord.display_code) });
            } else {
                let div = 10_000_u128 + u128::from(bps);
                let net = u64::try_from((u128::from(amt) * 10_000 + div / 2) / div).map_err(|_| StoreError::IntConv)?;
                let vat = amt.saturating_sub(net);
                let (r_acc, v_acc) = match bps {
                    700 => (ca.rev7, ca.output_vat7), 0 => (ca.rev0, ca.output_vat19), 1900 => (ca.rev19, ca.output_vat19),
                    other => return Err(StoreError::Integrity(format!("unsupported VAT rate {other} bps in delivery storno"))),
                };
                if net > 0 { lines.push(JournalLine { company_id, account_id: r_acc, debit: net, credit: 0, label: format!("Delivery cancel rev storno {} ({reason})", ord.display_code) }); }
                if vat > 0 { lines.push(JournalLine { company_id, account_id: v_acc, debit: vat, credit: 0, label: format!("Delivery cancel USt storno {}", ord.display_code) }); }
            }
        }
        if total_cr > 0 {
            lines.push(JournalLine { company_id, account_id: credit_acc, debit: 0, credit: total_cr, label: format!("Delivery cancel offset {}", ord.display_code) });
            let _ = self.post_journal_move(&format!("delivery:cancel-storno:{company_id}:{}", ord.id), &JournalMove { id: 0, company_id, period_id: crate::slice2::current_period_id(), state: MoveState::Draft, reference: format!("STORNO-DELIV-{}", ord.display_code), lines })?;
        }
        if ord.deposit_pfand_minor > 0 {
            let pfand_lines = vec![
                JournalLine { company_id, account_id: ca.pfand_liability, debit: ord.deposit_pfand_minor, credit: 0, label: format!("Reverse Pfand liability {}", ord.display_code) },
                JournalLine { company_id, account_id: credit_acc, debit: 0, credit: ord.deposit_pfand_minor, label: format!("Refund Pfand deposit {}", ord.display_code) },
            ];
            let _ = self.post_journal_move(&format!("delivery:cancel-pfand-storno:{company_id}:{}", ord.id), &JournalMove { id: 0, company_id, period_id: crate::slice2::current_period_id(), state: MoveState::Draft, reference: format!("STORNO-PFAND-{}", ord.display_code), lines: pfand_lines })?;
        }
        if matches!(ord.payment_status.as_str(), "paid_online" | "prepaid_platform") && ord.gross_total_minor > 0 {
            let pre_lines = vec![
                JournalLine { company_id, account_id: ca.bank, debit: ord.gross_total_minor, credit: 0, label: format!("Reverse prepaid clearing {}", ord.display_code) },
                JournalLine { company_id, account_id: ca.ar, debit: 0, credit: ord.gross_total_minor, label: format!("Restore prepaid AR advance {}", ord.display_code) },
            ];
            let _ = self.post_journal_move(&format!("delivery:cancel-prepaid-storno:{company_id}:{}", ord.id), &JournalMove { id: 0, company_id, period_id: crate::slice2::current_period_id(), state: MoveState::Draft, reference: format!("STORNO-PREPAID-{}", ord.display_code), lines: pre_lines })?;
        }
        let signer = self.audit_signer()?;
        signer.append_tx_company(self.conn_ref(), company_id, "delivery.cancel_storno", format!("company={company_id}|order={}|code={}|reason={reason}", ord.id, ord.display_code).as_bytes())?;
        Ok(())
    }
}

type PosReceiptRow = (i64, i64, String, String, u64, bool, bool, u64);

pub(crate) struct DeliverySettlementGl {
    pub company_id: CompanyId, pub batch_id: u64, pub platform: DeliveryPlatform,
    pub gross_minor: u64, pub comm_minor: u64, pub comm_vat_minor: u64, pub rc_comm_minor: u64,
    pub expected_net_minor: u64, pub adjustments_minor: u64, pub bank_payout_minor: u64,
}
