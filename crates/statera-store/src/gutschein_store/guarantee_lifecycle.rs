//! Zenchef No-Show Card Guarantees (Lean-proved `eval_no_show_capture`) &
//! Automatic Reservation Lifecycle Messages (instant `.ics`, 24h reminder, 2h review, waitlist ping).

use chrono::{Duration, Utc};
use rusqlite::{OptionalExtension, params};
use statera_core::gutschein_revenue::{NoShowCaptureDecision, eval_no_show_capture};
use statera_core::ledger::{JournalLine, JournalMove, MoveState};
use statera_core::{CompanyId, MinorUnits};

use crate::db::{StateraDb, StoreError, to_i64};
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
    pub fn capture_no_show_guarantee(
        &mut self,
        company_id: CompanyId,
        reservation_id: u64,
        capture_minor: MinorUnits,
    ) -> Result<(NoShowCaptureDecision, Option<ReservationGuaranteeRow>), StoreError> {
        let res = self
            .list_zenchef_reservations(company_id, None, None)?
            .into_iter()
            .find(|r| r.id == reservation_id)
            .ok_or_else(|| StoreError::NotFound(format!("reservation #{reservation_id}")))?;
        let g_opt = self.get_reservation_guarantee(company_id, reservation_id)?;
        let Some(g) = g_opt else {
            return Ok((NoShowCaptureDecision::DenyNoGuarantee, None));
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
            return Ok((dec, Some(g)));
        }
        let ca = self.chart_accounts(company_id)?;
        let period_id = current_period_id();
        let draft = JournalMove {
            id: 0,
            company_id,
            period_id,
            state: MoveState::Draft,
            reference: format!("NOSHOW-RES-{reservation_id}"),
            lines: vec![
                JournalLine {
                    company_id,
                    account_id: ca.bank_clearing,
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
        let post = self.post_journal_move(&format!("noshow.capture:{company_id}:{reservation_id}"), &draft)?;
        self.conn_ref().execute(
            "UPDATE reservation_guarantees
             SET status = 'captured', captured_minor = ?1, gl_move_id = ?2, updated_at = ?3
             WHERE company_id = ?4 AND reservation_id = ?5",
            params![
                to_i64(capture_minor)?,
                post.move_id.map(to_i64).transpose()?,
                Utc::now().to_rfc3339(),
                to_i64(company_id)?,
                to_i64(reservation_id)?
            ],
        )?;
        Ok((dec, self.get_reservation_guarantee(company_id, reservation_id)?))
    }

    /// Idempotently enqueue the instant reservation confirmation email with `.ics` invite link.
    pub fn enqueue_reservation_confirm_message(
        &mut self,
        company_id: CompanyId,
        reservation_id: u64,
    ) -> Result<Option<u64>, StoreError> {
        let Some(res) = self
            .list_zenchef_reservations(company_id, None, None)?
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
        let tomorrow = (now + Duration::days(1)).format("%Y-%m-%d").to_string();
        let today = now.format("%Y-%m-%d").to_string();
        let comp = self.company_name(company_id).unwrap_or_else(|_| "Restaurant".to_owned());
        let reservations = self.list_zenchef_reservations(company_id, None, None)?;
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
                    let subj = format!("Wie hat es Ihnen bei {comp} gefallen?");
                    let body = serde_json::json!({
                        "body": format!(
                            "Vielen Dank für Ihren Besuch, {}! Teilen Sie gerne Ihr kurzes Feedback: /booking/{}",
                            r.guest_name, r.manage_token
                        )
                    })
                    .to_string();
                    let idem = format!("res-review:{company_id}:{}", r.id);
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
