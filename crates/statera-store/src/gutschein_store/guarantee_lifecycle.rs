//! Hospitality No-Show Card Guarantees (Lean-proved `eval_no_show_capture`) &
//! Automatic Reservation Lifecycle Messages (instant `.ics`, 24h reminder, 2h review, waitlist ping).

use chrono::{Duration, Utc};
use rusqlite::{OptionalExtension, params};
use statera_core::gutschein_revenue::{NoShowCaptureDecision, eval_no_show_capture};
use statera_core::ledger::{JournalLine, JournalMove, MoveState};
use statera_core::{CompanyId, MinorUnits};

use crate::db::{StateraDb, StoreError, to_i64, to_u64};
use crate::slice2::current_period_id;
use crate::transports::NewOutboxJob;

use super::{LifecycleSweepSummary, ReservationGuaranteeRow};

impl StateraDb {
    #[expect(clippy::too_many_arguments, reason = "explicit guarantee upsert fields")]
    pub fn upsert_reservation_guarantee(
        &mut self,
        company_id: CompanyId,
        reservation_id: u64,
        provider: &str,
        setup_session_id: &str,
        checkout_url: &str,
        authorized_minor: MinorUnits,
        free_cancel_hours: u64,
    ) -> Result<ReservationGuaranteeRow, StoreError> {
        if let Some(existing) = self.get_reservation_guarantee(company_id, reservation_id)?
            && existing.status == "captured"
        {
            return Err(StoreError::Conflict(format!(
                "Reservation #{reservation_id} guarantee is already captured and immutable"
            )));
        }
        let now = Utc::now().to_rfc3339();
        let init_status = if provider == "sandbox" { "authorized" } else { "pending_card" };
        self.conn_ref().execute(
            "INSERT INTO reservation_guarantees
                (company_id, reservation_id, provider, setup_session_id, checkout_url,
                 authorized_minor, free_cancel_hours, status, created_at, updated_at)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?9)
             ON CONFLICT(reservation_id) DO UPDATE SET
                provider = excluded.provider,
                setup_session_id = excluded.setup_session_id,
                checkout_url = excluded.checkout_url,
                authorized_minor = excluded.authorized_minor,
                free_cancel_hours = excluded.free_cancel_hours,
                updated_at = excluded.updated_at",
            params![
                to_i64(company_id)?,
                to_i64(reservation_id)?,
                provider.trim(),
                setup_session_id.trim(),
                checkout_url.trim(),
                to_i64(authorized_minor)?,
                to_i64(free_cancel_hours.max(1))?,
                init_status,
                now
            ],
        )?;
        self.get_reservation_guarantee(company_id, reservation_id)?
            .ok_or_else(|| StoreError::NotFound("reservation guarantee".to_owned()))
    }

    pub fn get_reservation_guarantee(
        &self,
        company_id: CompanyId,
        reservation_id: u64,
    ) -> Result<Option<ReservationGuaranteeRow>, StoreError> {
        self.conn_ref()
            .query_row(
                "SELECT id, company_id, reservation_id, provider, setup_session_id, payment_method_ref,
                        checkout_url, authorized_minor, free_cancel_hours, status, captured_minor,
                        gl_move_id, created_at, updated_at
                 FROM reservation_guarantees WHERE company_id = ?1 AND reservation_id = ?2",
                params![to_i64(company_id)?, to_i64(reservation_id)?],
                |r| {
                    Ok(ReservationGuaranteeRow {
                        id: u64::try_from(r.get::<_, i64>(0)?).unwrap_or(0),
                        company_id: u64::try_from(r.get::<_, i64>(1)?).unwrap_or(1),
                        reservation_id: u64::try_from(r.get::<_, i64>(2)?).unwrap_or(0),
                        provider: r.get(3)?,
                        setup_session_id: r.get(4)?,
                        payment_method_ref: r.get(5)?,
                        checkout_url: r.get(6)?,
                        authorized_minor: u64::try_from(r.get::<_, i64>(7)?.max(0)).unwrap_or(0),
                        free_cancel_hours: u64::try_from(r.get::<_, i64>(8)?.max(0)).unwrap_or(2),
                        status: r.get(9)?,
                        captured_minor: u64::try_from(r.get::<_, i64>(10)?.max(0)).unwrap_or(0),
                        gl_move_id: r.get::<_, Option<i64>>(11)?.and_then(|v| u64::try_from(v).ok()),
                        created_at: r.get(12)?,
                        updated_at: r.get(13)?,
                    })
                },
            )
            .optional()
            .map_err(StoreError::from)
    }

    pub fn authorize_reservation_guarantee(
        &mut self,
        company_id: CompanyId,
        reservation_id: u64,
        payment_method_ref: &str,
    ) -> Result<ReservationGuaranteeRow, StoreError> {
        self.conn_ref().execute(
            "UPDATE reservation_guarantees SET status = 'authorized', payment_method_ref = ?1, updated_at = ?2
             WHERE company_id = ?3 AND reservation_id = ?4 AND status = 'pending_card'",
            params![
                payment_method_ref.trim(),
                Utc::now().to_rfc3339(),
                to_i64(company_id)?,
                to_i64(reservation_id)?
            ],
        )?;
        self.get_reservation_guarantee(company_id, reservation_id)?
            .ok_or_else(|| StoreError::NotFound("reservation guarantee".to_owned()))
    }

    /// Capture a no-show fee strictly bounded by Lean-proved `eval_no_show_capture` (`GutscheinAndGuarantee.lean`).
    pub fn capture_no_show_guarantee(&mut self, company_id: CompanyId, reservation_id: u64, capture_minor: MinorUnits) -> Result<(NoShowCaptureDecision, Option<ReservationGuaranteeRow>), StoreError> {
        let (dec, row, _, _) = self.capture_no_show_guarantee_atomic(company_id, reservation_id, capture_minor, None, false, false, None)?;
        Ok((dec, row))
    }

    /// Atomic single-transaction no-show guarantee capture (verifies PSP capture or `de_prod` cash BSI TSE inside tx).
    #[expect(clippy::too_many_arguments, reason = "atomic no-show capture combines PSP verification and certified cash TSE stamp")]
    pub fn capture_no_show_guarantee_atomic(
        &mut self, company_id: CompanyId, reservation_id: u64, capture_minor: MinorUnits,
        confirmed_psp_ref: Option<&str>, manual_cash_settled: bool, require_verified_in_prod: bool,
        certified_cash_tse: Option<&statera_core::pos::TseStamp>,
    ) -> Result<(NoShowCaptureDecision, Option<ReservationGuaranteeRow>, bool, bool), StoreError> {
        self.run_atomic_tx("capture_no_show_guarantee", |db| {
            let res = db.list_dining_reservations(company_id, None, None)?.into_iter()
                .find(|r| r.id == reservation_id).ok_or_else(|| StoreError::NotFound(format!("reservation #{reservation_id}")))?;
            let verified_psp = match confirmed_psp_ref.map(str::trim).filter(|s| !s.is_empty()) {
                Some(r) => db.verify_confirmed_psp_capture(company_id, r, capture_minor, Some(reservation_id))?,
                None => None,
            };
            let live_charged = verified_psp.is_some();
            let eff_prod = require_verified_in_prod || db.is_latched_de_prod()?;
            if eff_prod && !live_charged && !manual_cash_settled {
                return Err(StoreError::Conflict(
                    "Refusing to post uncollected no-show revenue in de_prod without an unused webhook-verified Stripe/Mollie capture covering capture_minor (confirmed_psp_charge_id) or explicit manual_cash_settled=true".to_owned(),
                ));
            }
            if eff_prod && manual_cash_settled && !live_charged {
                let Some(stmp) = certified_cash_tse else {
                    return Err(StoreError::Forbidden(
                        "German KassenSichV de_prod requires a certified BSI TSE cash receipt for manual_cash_settled no-show fees".to_owned(),
                    ));
                };
                db.verify_server_certified_tse_stamp_bound(
                    company_id, stmp, capture_minor, Some((0, 0, capture_minor)), Some(&res.venue_name),
                )?;
                db.mark_tse_stamp_consumed(company_id, stmp)?;
            }
            let g_opt = db.get_reservation_guarantee(company_id, reservation_id)?;
            let Some(g) = g_opt else {
                return Ok((NoShowCaptureDecision::DenyNoGuarantee, None, false, false));
            };
            let has_auth = g.status == "authorized" || g.status == "captured";
            let already_captured = g.status == "captured";
            let cancelled_before = res.status == "cancelled";
            let is_no_show = res.status == "no_show" || res.dining_stage == "no_show";
            let dec = eval_no_show_capture(
                has_auth,
                is_no_show,
                cancelled_before,
                already_captured,
                g.authorized_minor,
                capture_minor,
            );
            if dec != NoShowCaptureDecision::CaptureAllowed {
                return Ok((dec, Some(g), false, false));
            }
            let (ev_id_opt, existing_psp_gl_move_id) = match verified_psp {
                Some((ev, mid)) => (Some(ev), mid),
                None => (None, None),
            };
            let ca = db.chart_accounts(company_id)?;
            let period_id = current_period_id();
            let linked_existing = existing_psp_gl_move_id.is_some();
            let linked_move_id = if let Some(mid) = existing_psp_gl_move_id {
                // If the raw PSP webhook credited taxable 19% revenue + output VAT (`ca.rev19` + `ca.output_vat19`),
                // reclassify BOTH into 0% Schadensersatz (`ca.rev0`) so UStVA KZ81 & KZ83 are never overstated.
                let rev19_credit: i64 = db.conn_ref().query_row(
                    "SELECT COALESCE(SUM(credit_minor), 0) FROM journal_lines
                     WHERE company_id = ?1 AND move_id = ?2 AND account_id = ?3",
                    params![to_i64(company_id)?, to_i64(mid)?, to_i64(ca.rev19)?],
                    |r| r.get(0),
                )?;
                let vat19_credit: i64 = db.conn_ref().query_row(
                    "SELECT COALESCE(SUM(credit_minor), 0) FROM journal_lines
                     WHERE company_id = ?1 AND move_id = ?2 AND account_id = ?3",
                    params![to_i64(company_id)?, to_i64(mid)?, to_i64(ca.output_vat19)?],
                    |r| r.get(0),
                )?;
                let rev19_u = u64::try_from(rev19_credit.max(0)).unwrap_or(0);
                let vat19_u = u64::try_from(vat19_credit.max(0)).unwrap_or(0);
                let total_19 = rev19_u.saturating_add(vat19_u);
                if total_19 > 0 {
                    let reclass_gross = capture_minor.min(total_19);
                    let reclass_vat = if vat19_u > 0 {
                        u64::try_from((u128::from(reclass_gross) * u128::from(vat19_u) + (u128::from(total_19) / 2)) / u128::from(total_19))
                            .unwrap_or(0)
                            .min(vat19_u)
                    } else {
                        0
                    };
                    let reclass_net = reclass_gross.saturating_sub(reclass_vat);
                    if reclass_gross > 0 {
                        let mut rlines = Vec::new();
                        if reclass_net > 0 {
                            rlines.push(JournalLine { company_id, account_id: ca.rev19, debit: reclass_net, credit: 0, label: format!("Reclassify no-show net from 19% VAT rev (reservation #{reservation_id})") });
                        }
                        if reclass_vat > 0 {
                            rlines.push(JournalLine { company_id, account_id: ca.output_vat19, debit: reclass_vat, credit: 0, label: format!("Reclassify no-show USt 19% (reservation #{reservation_id})") });
                        }
                        rlines.push(JournalLine { company_id, account_id: ca.rev0, debit: 0, credit: reclass_gross, label: format!("No-show Schadensersatz 0% USt (reservation #{reservation_id})") });
                        let reclass = JournalMove {
                            id: 0, company_id, period_id, state: MoveState::Draft,
                            reference: format!("NOSHOW-RECLASS-RES-{reservation_id}"),
                            lines: rlines,
                        };
                        let _ = db.post_journal_move(&format!("noshow.reclass:{company_id}:{reservation_id}"), &reclass)?;
                    }
                }
                Some(mid)
            } else {
                let debit_acc = if manual_cash_settled { ca.cash } else { ca.bank_clearing };
                let draft = JournalMove {
                    id: 0,
                    company_id,
                    period_id,
                    state: MoveState::Draft,
                    reference: format!("NOSHOW-RES-{reservation_id}"),
                    lines: vec![
                        JournalLine {
                            company_id,
                            account_id: debit_acc,
                            debit: capture_minor,
                            credit: 0,
                            label: format!("No-show fee capture reservation #{reservation_id}"),
                        },
                        JournalLine {
                            company_id,
                            account_id: ca.rev0,
                            debit: 0,
                            credit: capture_minor,
                            label: format!("No-show Schadensersatz 0% USt reservation #{reservation_id}"),
                        },
                    ],
                };
                db.post_journal_move(&format!("noshow.capture:{company_id}:{reservation_id}"), &draft)?.move_id
            };
            let pm_ref = ev_id_opt.as_deref().unwrap_or(&g.payment_method_ref);
            db.conn_ref().execute(
                "UPDATE reservation_guarantees
                 SET status = 'captured', captured_minor = ?1, gl_move_id = ?2,
                     payment_method_ref = ?3, updated_at = ?4
                 WHERE company_id = ?5 AND reservation_id = ?6",
                params![
                    to_i64(capture_minor)?,
                    linked_move_id.map(to_i64).transpose()?,
                    pm_ref,
                    Utc::now().to_rfc3339(),
                    to_i64(company_id)?,
                    to_i64(reservation_id)?
                ],
            )?;
            Ok((dec, db.get_reservation_guarantee(company_id, reservation_id)?, live_charged, linked_existing))
        })
    }

    /// Idempotently enqueue the instant reservation confirmation email with `.ics` invite link.
    pub fn enqueue_reservation_confirm_message(
        &mut self,
        company_id: CompanyId,
        reservation_id: u64,
    ) -> Result<Option<u64>, StoreError> {
        let Some(res) = self
            .list_dining_reservations(company_id, None, None)?
            .into_iter()
            .find(|r| r.id == reservation_id)
        else {
            return Ok(None);
        };
        if !res.guest_email.contains('@') {
            return Ok(None);
        }
        let exists: Option<i64> = self
            .conn_ref()
            .query_row(
                "SELECT id FROM reservation_lifecycle_log WHERE company_id = ?1 AND reservation_id = ?2 AND step_kind = 'confirm_ics'",
                params![to_i64(company_id)?, to_i64(reservation_id)?],
                |r| r.get(0),
            )
            .optional()?;
        if exists.is_some() {
            return Ok(None);
        }
        let comp = self.company_name(company_id).unwrap_or_else(|_| "Restaurant".to_owned());
        let subj = format!("Reservierungsbestätigung: {comp} am {} um {}", res.res_date, res.start_time);
        let body = serde_json::json!({
            "body": format!(
                "Hallo {},\n\nIhre Tischreservierung bei {} ({}) ist bestätigt:\n\
                 Datum: {} · Uhrzeit: {}–{}\n\
                 Gäste: {} · Tisch: {}\n\
                 Kalender-Eintrag (.ics): /api/v3/public/reservations/{}/invite.ics\n\
                 Umbuchen / Stornieren: /booking/{}",
                res.guest_name, comp, res.venue_name, res.res_date, res.start_time, res.end_time,
                res.party_size, res.table_label, res.manage_token, res.manage_token
            )
        })
        .to_string();
        let idem = format!("res-confirm:{company_id}:{reservation_id}");
        let thread = format!("reservation:{reservation_id}");
        let job = self.enqueue_outbox_job(&NewOutboxJob {
            company_id,
            channel: "email",
            contact_id: None,
            thread_key: &thread,
            destination: &res.guest_email,
            subject: &subj,
            payload_json: &body,
            idempotency_key: &idem,
            max_attempts: 4,
        })?;
        self.conn_ref().execute(
            "INSERT OR IGNORE INTO reservation_lifecycle_log (company_id, reservation_id, step_kind, channel, outbox_id, created_at)
             VALUES (?1, ?2, 'confirm_ics', 'email', ?3, ?4)",
            params![to_i64(company_id)?, to_i64(reservation_id)?, to_i64(job.id)?, Utc::now().to_rfc3339()],
        )?;
        Ok(Some(job.id))
    }

    /// Run automated reservation lifecycle sweep: 24h reconfirm reminders, 2h post-meal review invites,
    /// and waitlist "Table ready!" notifications (strictly idempotent via `reservation_lifecycle_log`).
    pub fn run_reservation_lifecycle_sweep(
        &mut self,
        company_id: CompanyId,
    ) -> Result<LifecycleSweepSummary, StoreError> {
        let now = Utc::now();
        let today = crate::slice9::pos_floor::berlin_today_and_hhmm().0;
        let tomorrow = chrono::NaiveDate::parse_from_str(&today, "%Y-%m-%d")
            .ok()
            .and_then(|d| d.succ_opt())
            .map_or_else(|| (now + Duration::days(1)).format("%Y-%m-%d").to_string(), |d| d.format("%Y-%m-%d").to_string());
        let comp = self.company_name(company_id).unwrap_or_else(|_| "Restaurant".to_owned());
        let reservations = self.list_dining_reservations(company_id, None, None)?;
        let (mut rem24, mut rev2h, mut wl_pings) = (0_usize, 0_usize, 0_usize);

        for r in &reservations {
            if !r.guest_email.contains('@') {
                continue;
            }
            if r.status == "booked" && (r.res_date == tomorrow || r.res_date == today) {
                let seen: Option<i64> = self
                    .conn_ref()
                    .query_row(
                        "SELECT id FROM reservation_lifecycle_log WHERE company_id = ?1 AND reservation_id = ?2 AND step_kind = 'reminder_24h'",
                        params![to_i64(company_id)?, to_i64(r.id)?],
                        |row| row.get(0),
                    )
                    .optional()?;
                if seen.is_none() {
                    let subj = format!("Erinnerung: Ihr Tisch bei {comp} am {} um {}", r.res_date, r.start_time);
                    let body = serde_json::json!({
                        "body": format!(
                            "Hallo {}, wir freuen uns auf Sie am {} um {} ({} Personen). \
                             Bitte kurz bestätigen oder kostenfrei umbuchen: /booking/{}",
                            r.guest_name, r.res_date, r.start_time, r.party_size, r.manage_token
                        )
                    })
                    .to_string();
                    let idem = format!("res-rem24:{company_id}:{}", r.id);
                    let thread = format!("reservation:{}", r.id);
                    let job = self.enqueue_outbox_job(&NewOutboxJob {
                        company_id,
                        channel: "email",
                        contact_id: None,
                        thread_key: &thread,
                        destination: &r.guest_email,
                        subject: &subj,
                        payload_json: &body,
                        idempotency_key: &idem,
                        max_attempts: 3,
                    })?;
                    self.conn_ref().execute(
                        "INSERT OR IGNORE INTO reservation_lifecycle_log (company_id, reservation_id, step_kind, channel, outbox_id, created_at)
                         VALUES (?1, ?2, 'reminder_24h', 'email', ?3, ?4)",
                        params![to_i64(company_id)?, to_i64(r.id)?, to_i64(job.id)?, now.to_rfc3339()],
                    )?;
                    rem24 += 1;
                }
            }
            if r.status == "completed" {
                let seen: Option<i64> = self
                    .conn_ref()
                    .query_row(
                        "SELECT id FROM reservation_lifecycle_log WHERE company_id = ?1 AND reservation_id = ?2 AND step_kind = 'review_2h'",
                        params![to_i64(company_id)?, to_i64(r.id)?],
                        |row| row.get(0),
                    )
                    .optional()?;
                if seen.is_none() {
                    let contact_opt: Option<(i64, i64, String)> = self.conn_ref().query_row(
                        "SELECT id, global_dnd, email_dnd FROM crm_contacts WHERE company_id = ?1 AND LOWER(email_lower) = LOWER(?2) ORDER BY id ASC LIMIT 1",
                        params![to_i64(company_id)?, r.guest_email.trim()],
                        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
                    ).optional()?;
                    let Some((contact_i, gdnd, ednd)) = contact_opt else { continue; };
                    let contact_id = to_u64(contact_i)?;
                    let ch_dnd = statera_core::growth::DndStatus::parse(&ednd);
                    let has_consent = self.has_explicit_consent(contact_id, statera_core::growth::Channel::Email)?;
                    let dec = statera_core::growth::evaluate_send_intent(statera_core::growth::SendPolicyInput {
                        global_dnd: gdnd != 0, channel_dnd: ch_dnd, purpose: statera_core::growth::SendPurpose::Review,
                        has_explicit_consent: has_consent, in_quiet_window: false, has_known_carrier_price: true,
                    });
                    if dec != statera_core::growth::SendDecision::AllowSend { continue; }
                    let live_ok = self.is_channel_live_send_enabled(company_id, "email", "smtp", "STATERA_LIVE_SMTP")?;
                    let subj = format!("Wie hat es Ihnen bei {comp} gefallen?");
                    let body = serde_json::json!({ "body": format!("Vielen Dank für Ihren Besuch, {}! Teilen Sie gerne Ihr kurzes Feedback: /booking/{}", r.guest_name, r.manage_token) }).to_string();
                    let idem = format!("res-review:{company_id}:{}", r.id);
                    let thread = format!("review:{contact_id}:email");
                    let job = self.enqueue_outbox_job_with_status(&NewOutboxJob {
                        company_id, channel: "email", contact_id: Some(contact_id), thread_key: &thread,
                        destination: &r.guest_email, subject: &subj, payload_json: &body, idempotency_key: &idem, max_attempts: 3,
                    }, if live_ok { "pending" } else { "safe_draft" }, if live_ok { "" } else { "safe_draft (transport not live)" })?;
                    self.conn_ref().execute(
                        "INSERT OR IGNORE INTO reservation_lifecycle_log (company_id, reservation_id, step_kind, channel, outbox_id, created_at)
                         VALUES (?1, ?2, 'review_2h', 'email', ?3, ?4)",
                        params![to_i64(company_id)?, to_i64(r.id)?, to_i64(job.id)?, now.to_rfc3339()],
                    )?;
                    rev2h += 1;
                }
            }
        }
        // Ping waiting guests if a table is free right now
        let has_free_table = self
            .list_pos_tables(company_id)?
            .into_iter()
            .any(|t| t.status == "free");
        if has_free_table {
            for w in self.list_waitlist(company_id, None)? {
                if w.status == "waiting" && w.guest_email.contains('@') {
                    let key_id = 10_000_000_u64.saturating_add(w.id);
                    let seen: Option<i64> = self
                        .conn_ref()
                        .query_row(
                            "SELECT id FROM reservation_lifecycle_log WHERE company_id = ?1 AND reservation_id = ?2 AND step_kind = 'waitlist_ready'",
                            params![to_i64(company_id)?, to_i64(key_id)?],
                            |row| row.get(0),
                        )
                        .optional()?;
                    if seen.is_none() {
                        let subj = format!("Ihr Tisch bei {comp} ist frei!");
                        let body = serde_json::json!({
                            "body": format!(
                                "Gute Neuigkeiten, {}! Ein Tisch für {} Personen ({}) ist jetzt frei geworden.",
                                w.guest_name, w.party_size, w.venue_name
                            )
                        })
                        .to_string();
                        let idem = format!("wl-ready:{company_id}:{}", w.id);
                        let thread = format!("waitlist:{}", w.id);
                        let job = self.enqueue_outbox_job(&NewOutboxJob {
                            company_id,
                            channel: "email",
                            contact_id: None,
                            thread_key: &thread,
                            destination: &w.guest_email,
                            subject: &subj,
                            payload_json: &body,
                            idempotency_key: &idem,
                            max_attempts: 2,
                        })?;
                        self.conn_ref().execute(
                            "INSERT OR IGNORE INTO reservation_lifecycle_log (company_id, reservation_id, step_kind, channel, outbox_id, created_at)
                             VALUES (?1, ?2, 'waitlist_ready', 'email', ?3, ?4)",
                            params![to_i64(company_id)?, to_i64(key_id)?, to_i64(job.id)?, now.to_rfc3339()],
                        )?;
                        wl_pings += 1;
                    }
                }
            }
        }
        Ok(LifecycleSweepSummary {
            reminders_24h_queued: rem24,
            post_meal_reviews_queued: rev2h,
            waitlist_pings_queued: wl_pings,
        })
    }
}
