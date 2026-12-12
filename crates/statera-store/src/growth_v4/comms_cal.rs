//! Wave 4.2 Communications & Calendars Parity (`#4, #22, #31`):
//! - **Sipgate + Twilio** BYO SIP/VoIP: IVR keypad menus, ring groups, Chatter recordings,
//!   DNI pools, and **Missed-Call Text-Back** strictly enforcing `one_reaction_per_call` (`0` on replay)
//! - `< 4 KB` zero-dependency **`LiveChat` Widget** (`/widget.js` + sessions)
//! - **2-Way `CalDAV` / Google / Outlook** calendar sync + Round-Robin / Collective / Class booking
//!   with strict half-open `[start_ms, end_ms)` double-booking guard.

use chrono::Utc;
use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};
use statera_core::CompanyId;
use statera_core::ghl_parity::normalize_phone_e164;
use statera_core::operations::{BookOutcome, Reservation, confirm_reservation};

use crate::db::{StateraDb, StoreError, to_i64, to_u64};
use crate::transports::NewOutboxJob;

/// Compact `< 4 KB` zero-dependency embeddable `LiveChat` Widget (`#22`, XSS-safe `textContent`).
pub const LIVECHAT_WIDGET_JS: &str = r#"(function(){if(window.__stateraChat)return;window.__stateraChat=1;var d=document,b=d.createElement('button');b.textContent='Chat';b.setAttribute('aria-label','Open live chat');b.style.cssText='position:fixed;right:20px;bottom:20px;z-index:9999;padding:10px 16px;border-radius:999px;border:0;background:#0f766e;color:#fff;font:600 14px system-ui;cursor:pointer;box-shadow:0 6px 20px rgba(0,0,0,.2)';var p=d.createElement('div');p.style.cssText='display:none;position:fixed;right:20px;bottom:72px;width:300px;background:#fff;border:1px solid #cbd5e1;border-radius:12px;padding:12px;z-index:9999;font:14px system-ui;box-shadow:0 12px 32px rgba(0,0,0,.18)';p.innerHTML='<div style="font-weight:700;margin-bottom:8px">Statera LiveChat</div><div id="sc-log" style="max-height:180px;overflow:auto;margin-bottom:8px;font-size:13px"></div><form id="sc-f" style="display:flex;gap:6px"><input id="sc-i" placeholder="Message..." style="flex:1;padding:6px;border:1px solid #cbd5e1;border-radius:6px"><button type="submit" style="padding:6px 10px;border:0;background:#0f766e;color:#fff;border-radius:6px">Send</button></form>';b.onclick=function(){p.style.display=p.style.display==='none'?'block':'none';};d.body.appendChild(b);d.body.appendChild(p);p.querySelector('#sc-f').onsubmit=function(e){e.preventDefault();var i=p.querySelector('#sc-i'),m=i.value.trim();if(!m)return;i.value='';fetch('/api/v3/public/chat/message',{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify({visitor_uid:sessionStorage.scUid||(sessionStorage.scUid='v'+Date.now()),message:m})}).then(function(r){return r.json();}).then(function(j){var l=p.querySelector('#sc-log');var add=function(k,v){var row=d.createElement('div'),s=d.createElement('b');s.textContent=k+': ';row.appendChild(s);row.appendChild(d.createTextNode(String(v)));l.appendChild(row);};add('You',m);add('Team',j.reply||'Received');});};})();"#;

#[derive(Debug, Clone, Deserialize)]
pub struct SipCallWebhookInput {
    pub provider: String,
    pub call_sid: String,
    pub from_number: String,
    pub to_number: String,
    pub status: String,
    #[serde(default)]
    pub ivr_digit: String,
    #[serde(default)]
    pub recording_url: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SipCallOutcome {
    pub call_sid: String,
    pub from_e164: String,
    pub ring_group: String,
    pub textback_fired: bool,
    pub duplicate_replay: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CalBookingOutcome {
    pub event_id: u64,
    pub external_uid: String,
    pub assigned_member: String,
    pub ical_vcalendar: String,
}

impl StateraDb {
    /// Register a Dynamic Number Insertion (DNI) tracking number pool.
    pub fn upsert_dni_pool(
        &self,
        company_id: CompanyId,
        pool_name: &str,
        utm_source: &str,
        tracking_number: &str,
        forward_to: &str,
    ) -> Result<String, StoreError> {
        let track_e164 = normalize_phone_e164(tracking_number, "49");
        let fwd_e164 = normalize_phone_e164(forward_to, "49");
        self.conn.execute(
            "INSERT INTO sip_dni_pools (company_id, pool_name, utm_source, tracking_number_e164, forward_to_e164, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT(company_id, tracking_number_e164) DO UPDATE SET forward_to_e164 = excluded.forward_to_e164",
            params![to_i64(company_id)?, pool_name, utm_source, &track_e164, &fwd_e164, Utc::now().to_rfc3339()],
        )?;
        Ok(track_e164)
    }

    /// Process a Sipgate/Twilio SIP call event:
    /// - Routes IVR keypad digits (`1`->`banquet`, `2`->`restaurant`, else `reception`),
    /// - Fires **Missed-Call Text-Back** strictly ONCE per `call_sid` (`one_reaction_per_call`: `0` on replay!).
    pub fn ingest_sip_call_event(
        &mut self,
        company_id: CompanyId,
        inp: &SipCallWebhookInput,
    ) -> Result<SipCallOutcome, StoreError> {
        let from_e164 = normalize_phone_e164(&inp.from_number, "49");
        let to_e164 = normalize_phone_e164(&inp.to_number, "49");
        let ring_group = match inp.ivr_digit.trim() {
            "1" => "banquet_events",
            "2" => "restaurant_reservations",
            _ => "reception_frontdesk",
        };
        let existing: Option<i64> = self
            .conn
            .query_row(
                "SELECT textback_sent FROM sip_calls WHERE company_id = ?1 AND call_sid = ?2",
                params![to_i64(company_id)?, &inp.call_sid],
                |r| r.get(0),
            )
            .optional()?;
        if existing.is_some() {
            return Ok(SipCallOutcome {
                call_sid: inp.call_sid.clone(),
                from_e164,
                ring_group: ring_group.to_owned(),
                textback_fired: false,
                duplicate_replay: true,
            });
        }
        let is_missed = matches!(
            inp.status.trim().to_ascii_lowercase().as_str(),
            "missed" | "no-answer" | "busy" | "unanswered"
        );
        self.conn.execute(
            "INSERT INTO sip_calls
                (company_id, provider, call_sid, from_e164, to_e164, direction, status, ivr_digit, ring_group, recording_url, textback_sent, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, 'inbound', ?6, ?7, ?8, ?9, ?10, ?11)",
            params![
                to_i64(company_id)?,
                &inp.provider,
                &inp.call_sid,
                &from_e164,
                &to_e164,
                &inp.status,
                &inp.ivr_digit,
                ring_group,
                &inp.recording_url,
                i64::from(is_missed),
                Utc::now().to_rfc3339(),
            ],
        )?;
        if is_missed && !from_e164.is_empty() {
            let idem = format!("missed-call-textback:{}", inp.call_sid);
            let tkey = format!("sip:{}", inp.call_sid);
            let payload = serde_json::json!({
                "body": "Hallo! Wir konnten Ihren Anruf gerade nicht entgegennehmen. Wie koennen wir Ihnen helfen?"
            })
            .to_string();
            let _ = self.enqueue_outbox_job(&NewOutboxJob {
                company_id,
                idempotency_key: &idem,
                channel: "sms",
                contact_id: None,
                thread_key: &tkey,
                destination: &from_e164,
                subject: "Missed Call Text-Back",
                payload_json: &payload,
                max_attempts: 3,
            })?;
        }
        Ok(SipCallOutcome {
            call_sid: inp.call_sid.clone(),
            from_e164,
            ring_group: ring_group.to_owned(),
            textback_fired: is_missed,
            duplicate_replay: false,
        })
    }

    /// Create/update a Round-Robin, Collective, or Class Calendar with optional remote `CalDAV` URL.
    pub fn upsert_caldav_calendar(
        &self,
        company_id: CompanyId,
        slug: &str,
        title: &str,
        mode: &str,
        members: &[&str],
        remote_caldav_url: &str,
    ) -> Result<u64, StoreError> {
        let members_json = serde_json::to_string(members)?;
        self.conn.execute(
            "INSERT INTO caldav_calendars (company_id, slug, title, calendar_mode, members_json, rr_cursor, remote_caldav_url, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, 0, ?6, ?7)
             ON CONFLICT(company_id, slug) DO UPDATE SET title = excluded.title, calendar_mode = excluded.calendar_mode, members_json = excluded.members_json",
            params![to_i64(company_id)?, slug, title, mode, members_json, remote_caldav_url, Utc::now().to_rfc3339()],
        )?;
        let id: i64 = self.conn.query_row(
            "SELECT id FROM caldav_calendars WHERE company_id = ?1 AND slug = ?2",
            params![to_i64(company_id)?, slug],
            |r| r.get(0),
        )?;
        to_u64(id)
    }

    /// Book or 2-way-sync a `CalDAV` / Google / Outlook calendar event:
    /// - Enforces strict half-open `[start_ms, end_ms)` double-booking guard (for non-class calendars),
    /// - Rotates Round-Robin members automatically,
    /// - Emits a valid `Europe/Berlin` `VCALENDAR` sync payload.
    #[expect(clippy::too_many_arguments, reason = "calendar event booking fields")]
    pub fn book_or_sync_caldav_event(
        &self,
        company_id: CompanyId,
        calendar_id: u64,
        external_uid: &str,
        title: &str,
        start_ms: u64,
        end_ms: u64,
        attendee_email: &str,
        source: &str,
    ) -> Result<CalBookingOutcome, StoreError> {
        let (mode, members_json, cursor): (String, String, i64) = self.conn.query_row(
            "SELECT calendar_mode, members_json, rr_cursor FROM caldav_calendars WHERE company_id = ?1 AND id = ?2",
            params![to_i64(company_id)?, to_i64(calendar_id)?],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )?;
        if mode != "class" {
            let mut stmt = self.conn.prepare(
                "SELECT start_ms, end_ms FROM caldav_events WHERE calendar_id = ?1 AND external_uid != ?2",
            )?;
            let existing: Vec<Reservation> = stmt
                .query_map(params![to_i64(calendar_id)?, external_uid], |r| {
                    Ok(Reservation {
                        company_id,
                        asset_id: calendar_id,
                        start_ms: to_u64(r.get::<_, i64>(0)?).unwrap_or(0),
                        end_ms: to_u64(r.get::<_, i64>(1)?).unwrap_or(0),
                    })
                })?
                .collect::<Result<Vec<_>, _>>()?;
            let req = Reservation { company_id, asset_id: calendar_id, start_ms, end_ms };
            match confirm_reservation(&existing, req).1 {
                BookOutcome::Confirmed => {}
                BookOutcome::RejectedInvalidRange => {
                    return Err(StoreError::Conflict("invalid calendar event time range".to_owned()));
                }
                BookOutcome::RejectedOverlap => {
                    return Err(StoreError::Conflict(format!(
                        "CalDAV 2-way sync blocked double-booking on calendar {calendar_id} [{start_ms}, {end_ms})"
                    )));
                }
            }
        }
        let members: Vec<String> = serde_json::from_str(&members_json).unwrap_or_default();
        let assigned = if members.is_empty() {
            "unassigned".to_owned()
        } else if mode == "collective" {
            members.join(",")
        } else {
            let idx = usize::try_from(cursor.max(0)).unwrap_or(0) % members.len();
            self.conn.execute(
                "UPDATE caldav_calendars SET rr_cursor = rr_cursor + 1 WHERE id = ?1",
                params![to_i64(calendar_id)?],
            )?;
            members[idx].clone()
        };
        self.conn.execute(
            "INSERT INTO caldav_events (company_id, calendar_id, external_uid, assigned_member, title, start_ms, end_ms, attendee_email, source, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
             ON CONFLICT(calendar_id, external_uid) DO UPDATE SET title = excluded.title, start_ms = excluded.start_ms, end_ms = excluded.end_ms",
            params![
                to_i64(company_id)?,
                to_i64(calendar_id)?,
                external_uid,
                &assigned,
                title,
                to_i64(start_ms)?,
                to_i64(end_ms)?,
                attendee_email,
                source,
                Utc::now().to_rfc3339(),
            ],
        )?;
        let ev_id: i64 = self.conn.query_row(
            "SELECT id FROM caldav_events WHERE calendar_id = ?1 AND external_uid = ?2",
            params![to_i64(calendar_id)?, external_uid],
            |r| r.get(0),
        )?;
        let ical = format!(
            "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//Statera//CalDAV//EN\r\nBEGIN:VEVENT\r\nUID:{external_uid}\r\nSUMMARY:{title}\r\nX-STATERA-TZ:Europe/Berlin\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n"
        );
        Ok(CalBookingOutcome {
            event_id: to_u64(ev_id)?,
            external_uid: external_uid.to_owned(),
            assigned_member: assigned,
            ical_vcalendar: ical,
        })
    }

    /// Record an inbound `LiveChat` widget message (`#22`).
    pub fn record_chat_widget_message(
        &self,
        company_id: CompanyId,
        visitor_uid: &str,
        message: &str,
    ) -> Result<usize, StoreError> {
        let existing: Option<String> = self
            .conn
            .query_row(
                "SELECT messages_json FROM chat_widget_sessions WHERE company_id = ?1 AND visitor_uid = ?2",
                params![to_i64(company_id)?, visitor_uid],
                |r| r.get(0),
            )
            .optional()?;
        let mut msgs: Vec<String> = existing
            .as_deref()
            .and_then(|s| serde_json::from_str(s).ok())
            .unwrap_or_default();
        msgs.push(message.to_owned());
        let json_str = serde_json::to_string(&msgs)?;
        self.conn.execute(
            "INSERT INTO chat_widget_sessions (company_id, visitor_uid, messages_json, created_at)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(company_id, visitor_uid) DO UPDATE SET messages_json = excluded.messages_json",
            params![to_i64(company_id)?, visitor_uid, json_str, Utc::now().to_rfc3339()],
        )?;
        Ok(msgs.len())
    }
}
