//! Tenant-isolated SQLite persistence for the optional Ring-1 `meeting-crm` plugin.
//!
//! Enforces `proof/MeetingCrmSafety.lean`:
//! - Private meetings (`is_private = 1`) are NEVER indexed into `meeting_chunks_fts`
//!   and are atomically purged from FTS5 the moment a meeting is marked private.

mod brief_ask;
mod promises_brief;
mod recap_demo;
pub mod types;

pub use types::*;

use chrono::Utc;
use rusqlite::{OptionalExtension, TransactionBehavior, params};
use statera_core::CompanyId;
use statera_core::meeting_crm::{clamp_scorecard, extract_meeting_intelligence};
use statera_pqc::sha3_256_hex;

use crate::db::{StateraDb, StoreError, to_i64, to_u64};

fn sha3_hex(text: &str) -> String {
    sha3_256_hex(text.as_bytes())
}

pub(super) fn resolve_due_hint_to_iso(hint: &str, occurred_date: &str) -> String {
    let h = hint.trim().to_ascii_lowercase();
    if h.len() == 10 && h.as_bytes().get(4) == Some(&b'-') && h.as_bytes().get(7) == Some(&b'-') {
        return h;
    }
    let base = chrono::NaiveDate::parse_from_str(occurred_date.get(0..10).unwrap_or(""), "%Y-%m-%d")
        .unwrap_or_else(|_| Utc::now().date_naive());
    let delta = match h.as_str() {
        "today" | "eod" | "heute" => Some(0),
        "tomorrow" | "morgen" => Some(1),
        "next week" => Some(7),
        "monday" | "montag" | "tuesday" | "wednesday" | "thursday" | "friday" | "freitag" => Some(3),
        _ => None,
    };
    delta.map_or_else(String::new, |d| (base + chrono::Duration::days(d)).format("%Y-%m-%d").to_string())
}

impl StateraDb {
    /// Idempotently ingest a meeting transcript, extract speakers/promises/decisions/scorecard,
    /// match speakers to `crm_contacts`, and index chunks into FTS5 strictly when `!is_private`.
    pub fn ingest_meeting(
        &mut self,
        company_id: CompanyId,
        input: &IngestMeetingInput,
    ) -> Result<MeetingIngestOutcome, StoreError> {
        let title = input.title.trim();
        if title.is_empty() {
            return Err(StoreError::Conflict("meeting title is required".to_owned()));
        }
        let cid_i = to_i64(company_id)?;
        let source = if input.external_source.trim().is_empty() {
            "manual"
        } else {
            input.external_source.trim()
        };
        let audio_source = input.has_audio_recording
            || matches!(
                source.to_ascii_lowercase().as_str(),
                "audio" | "recording" | "zoom" | "meet" | "teams" | "whisper" | "call_recording" | "voice"
            );
        if statera_core::statutory_rules::eval_recording_consent(
            audio_source,
            input.recording_consent_confirmed,
        ) == statera_core::statutory_rules::RecordingConsentDecision::DenyUnconsentedRecording
        {
            return Err(StoreError::Integrity(
                "§ 201 StGB: All-party recording consent (recording_consent_confirmed=true) is required for recorded audio/call transcripts".to_owned(),
            ));
        }
        let ext_id = input.external_id.trim();
        let sha = sha3_hex(&format!("{title}\n{}", input.transcript.trim()));

        let existing_id: Option<i64> = if !ext_id.is_empty() {
            self.conn_ref()
                .query_row(
                    "SELECT id FROM meetings WHERE company_id = ?1 AND external_source = ?2 AND external_id = ?3 LIMIT 1",
                    params![cid_i, source, ext_id],
                    |r| r.get(0),
                )
                .optional()?
        } else if !input.transcript.trim().is_empty() {
            self.conn_ref()
                .query_row(
                    "SELECT id FROM meetings WHERE company_id = ?1 AND content_sha3_256 = ?2 LIMIT 1",
                    params![cid_i, sha],
                    |r| r.get(0),
                )
                .optional()?
        } else {
            None
        };
        if let Some(eid) = existing_id {
            let detail = self.get_meeting_detail(company_id, to_u64(eid)?, true)?;
            return Ok(MeetingIngestOutcome { created: false, deduplicated: true, detail });
        }

        let now = Utc::now().to_rfc3339();
        let occurred_at = input
            .occurred_at
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map_or_else(|| now.clone(), ToOwned::to_owned);
        let intel = extract_meeting_intelligence(title, &input.transcript, &input.self_name, &input.tags);
        let is_private = input.is_private.unwrap_or(intel.auto_private);
        let summary = input
            .summary_override
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(&intel.summary)
            .to_owned();
        let decisions_json = serde_json::to_string(&intel.decisions).unwrap_or_else(|_| "[]".to_owned());
        let topics_json = serde_json::to_string(&intel.topics).unwrap_or_else(|_| "[]".to_owned());
        let tags_json = serde_json::to_string(&input.tags).unwrap_or_else(|_| "[]".to_owned());

        let consent_at = if input.recording_consent_confirmed {
            now.as_str()
        } else {
            ""
        };
        let contacts = self.list_crm_contacts(company_id)?;
        let tx = self.conn_mut().transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute(
            "INSERT INTO meetings
             (company_id, title, occurred_at, duration_mins, external_source, external_id,
              content_sha3_256, transcript, summary, decisions_json, topics_json, tags_json,
              is_private, archived, recording_consent_confirmed, recording_consent_at, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, 0, ?14, ?15, ?16, ?16)",
            params![
                cid_i,
                title,
                occurred_at,
                i64::from(input.duration_mins.clamp(1, 720)),
                source,
                ext_id,
                sha,
                input.transcript,
                summary,
                decisions_json,
                topics_json,
                tags_json,
                i64::from(is_private),
                i64::from(input.recording_consent_confirmed),
                consent_at,
                now,
            ],
        )?;
        let mid_i = tx.last_insert_rowid();

        let mut speaker_to_contact: std::collections::HashMap<String, i64> = std::collections::HashMap::new();
        for p in &intel.participants {
            let hint_email = input
                .participant_emails
                .iter()
                .find(|(n, _)| n.trim().eq_ignore_ascii_case(&p.display_name))
                .map_or("", |(_, e)| e.trim())
                .to_ascii_lowercase();
            let matched = contacts.iter().find(|c| {
                (!hint_email.is_empty() && c.email_lower == hint_email)
                    || c.name.trim().eq_ignore_ascii_case(&p.display_name)
                    || c.name
                        .split_whitespace()
                        .next()
                        .is_some_and(|first| first.len() >= 3 && first.eq_ignore_ascii_case(&p.display_name))
            });
            let contact_id_i = matched.and_then(|c| to_i64(c.id).ok());
            if let Some(cid_match) = contact_id_i {
                speaker_to_contact.insert(p.display_name.to_ascii_lowercase(), cid_match);
            }
            let email_val = if hint_email.is_empty() {
                matched.map_or_else(String::new, |c| c.email_lower.clone())
            } else {
                hint_email
            };
            tx.execute(
                "INSERT INTO meeting_participants
                 (company_id, meeting_id, contact_id, display_name, email_lower, role, talk_pct, utterances, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                params![
                    cid_i,
                    mid_i,
                    contact_id_i,
                    p.display_name,
                    email_val,
                    p.role,
                    i64::from(p.talk_pct),
                    i64::try_from(p.utterances).unwrap_or(0),
                    now,
                ],
            )?;
        }

        let primary_external_contact = speaker_to_contact.values().next().copied();
        for pr in &intel.promises {
            let cid_match = speaker_to_contact
                .get(&pr.owner_name.to_ascii_lowercase())
                .copied()
                .or(primary_external_contact);
            let due_iso = resolve_due_hint_to_iso(&pr.due_hint, &occurred_at);
            tx.execute(
                "INSERT INTO meeting_promises
                 (company_id, meeting_id, contact_id, direction, owner_name, text, status, due_date, snooze_until, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, 'open', ?7, '', ?8, ?8)",
                params![cid_i, mid_i, cid_match, pr.direction, pr.owner_name, pr.text, due_iso, now],
            )?;
        }

        let sc = &intel.scorecard;
        let hes_json = serde_json::to_string(&sc.hesitations).unwrap_or_else(|_| "[]".to_owned());
        tx.execute(
            "INSERT INTO meeting_scorecards
             (meeting_id, company_id, overall, price_discussed, next_step_locked, next_step_date,
              talk_ratio_self_pct, hesitations_json, coaching, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            params![
                mid_i,
                cid_i,
                i64::from(clamp_scorecard(i64::from(sc.overall))),
                i64::from(sc.price_discussed),
                i64::from(sc.next_step_locked),
                sc.next_step_date,
                i64::from(sc.talk_ratio_self_pct),
                hes_json,
                sc.coaching,
                now,
            ],
        )?;

        // Lean 4 Invariant (`MeetingCrmSafety.lean`): ONLY index non-private meetings into FTS5.
        if !is_private {
            index_chunks_tx(&tx, cid_i, mid_i, title, &summary, &intel.chunks)?;
        }
        tx.commit()?;

        let detail = self.get_meeting_detail(company_id, to_u64(mid_i)?, true)?;
        Ok(MeetingIngestOutcome { created: true, deduplicated: false, detail })
    }

    /// Toggle private lock on a meeting. Marking private IMMEDIATELY purges all FTS5 chunks;
    /// marking public rebuilds FTS5 chunks atomically (`proof/MeetingCrmSafety.lean::private_toggle_purges_fts_chunks`).
    pub fn set_meeting_privacy(
        &mut self,
        company_id: CompanyId,
        meeting_id: u64,
        is_private: bool,
    ) -> Result<MeetingDetail, StoreError> {
        let cid_i = to_i64(company_id)?;
        let mid_i = to_i64(meeting_id)?;
        let now = Utc::now().to_rfc3339();
        let tx = self.conn_mut().transaction_with_behavior(TransactionBehavior::Immediate)?;
        let row: Option<(String, String, String)> = tx
            .query_row(
                "SELECT title, summary, transcript FROM meetings WHERE id = ?1 AND company_id = ?2",
                params![mid_i, cid_i],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?;
        let Some((title, summary, transcript)) = row else {
            return Err(StoreError::NotFound(format!("meeting #{meeting_id} not found")));
        };
        tx.execute(
            "UPDATE meetings SET is_private = ?1, updated_at = ?2 WHERE id = ?3 AND company_id = ?4",
            params![i64::from(is_private), now, mid_i, cid_i],
        )?;
        purge_chunks_tx(&tx, cid_i, mid_i)?;
        if !is_private {
            let chunks = statera_core::meeting_crm::chunk_transcript(&transcript, 800);
            index_chunks_tx(&tx, cid_i, mid_i, &title, &summary, &chunks)?;
        }
        tx.commit()?;
        self.get_meeting_detail(company_id, meeting_id, true)
    }

    pub fn set_meeting_archived(
        &mut self,
        company_id: CompanyId,
        meeting_id: u64,
        archived: bool,
    ) -> Result<(), StoreError> {
        let changed = self.conn_ref().execute(
            "UPDATE meetings SET archived = ?1, updated_at = ?2 WHERE id = ?3 AND company_id = ?4",
            params![i64::from(archived), Utc::now().to_rfc3339(), to_i64(meeting_id)?, to_i64(company_id)?],
        )?;
        if changed == 0 {
            return Err(StoreError::NotFound(format!("meeting #{meeting_id} not found")));
        }
        Ok(())
    }

    pub fn update_meeting_summary_and_coaching(
        &mut self,
        company_id: CompanyId,
        meeting_id: u64,
        summary: &str,
        coaching: Option<&str>,
    ) -> Result<MeetingDetail, StoreError> {
        let cid_i = to_i64(company_id)?;
        let mid_i = to_i64(meeting_id)?;
        let now = Utc::now().to_rfc3339();
        let tx = self.conn_mut().transaction_with_behavior(TransactionBehavior::Immediate)?;
        let row: Option<(String, String, i64)> = tx
            .query_row(
                "SELECT title, transcript, is_private FROM meetings WHERE id = ?1 AND company_id = ?2",
                params![mid_i, cid_i],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?;
        let Some((title, transcript, is_priv)) = row else {
            return Err(StoreError::NotFound(format!("meeting #{meeting_id} not found")));
        };
        tx.execute(
            "UPDATE meetings SET summary = ?1, updated_at = ?2 WHERE id = ?3 AND company_id = ?4",
            params![summary.trim(), now, mid_i, cid_i],
        )?;
        if let Some(c) = coaching {
            tx.execute(
                "UPDATE meeting_scorecards SET coaching = ?1, updated_at = ?2 WHERE meeting_id = ?3 AND company_id = ?4",
                params![c.trim(), now, mid_i, cid_i],
            )?;
        }
        purge_chunks_tx(&tx, cid_i, mid_i)?;
        if is_priv == 0 {
            let chunks = statera_core::meeting_crm::chunk_transcript(&transcript, 800);
            index_chunks_tx(&tx, cid_i, mid_i, &title, summary.trim(), &chunks)?;
        }
        tx.commit()?;
        self.get_meeting_detail(company_id, meeting_id, true)
    }

    pub fn link_participant_to_contact(
        &mut self,
        company_id: CompanyId,
        meeting_id: u64,
        participant_id: u64,
        contact_id: Option<u64>,
        create_name: Option<&str>,
        create_email: Option<&str>,
    ) -> Result<MeetingDetail, StoreError> {
        let cid_i = to_i64(company_id)?;
        let mid_i = to_i64(meeting_id)?;
        let pid_i = to_i64(participant_id)?;
        let part_row: Option<(String, String, i64)> = self
            .conn_ref()
            .query_row(
                "SELECT mp.display_name, mp.email_lower, m.is_private
                 FROM meeting_participants mp
                 JOIN meetings m ON m.id = mp.meeting_id AND m.company_id = mp.company_id
                 WHERE mp.id = ?1 AND mp.meeting_id = ?2 AND mp.company_id = ?3",
                params![pid_i, mid_i, cid_i],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?;
        let Some((display_name, part_email, is_priv)) = part_row else {
            return Err(StoreError::NotFound(format!("participant #{participant_id} not found")));
        };
        if is_priv != 0 {
            return Err(StoreError::Forbidden(
                "Private meeting speakers cannot be linked to CRM contacts while locked".to_owned(),
            ));
        }
        let target_contact_id = if let Some(cid_link) = contact_id {
            let owned: Option<i64> = self
                .conn_ref()
                .query_row(
                    "SELECT company_id FROM crm_contacts WHERE id = ?1",
                    params![to_i64(cid_link)?],
                    |r| r.get(0),
                )
                .optional()?;
            if owned != Some(cid_i) {
                return Err(StoreError::Forbidden("contact belongs to another company".to_owned()));
            }
            cid_link
        } else {
            let nm = create_name.map(str::trim).filter(|s| !s.is_empty()).unwrap_or(&display_name);
            let em = create_email
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or(part_email.as_str());
            let created = self.upsert_crm_contact(company_id, nm, em, "", "meeting_crm", None)?;
            created.id
        };
        let c_row = self.get_crm_contact(target_contact_id)?;
        self.conn_ref().execute(
            "UPDATE meeting_participants SET contact_id = ?1, email_lower = CASE WHEN email_lower = '' THEN ?2 ELSE email_lower END
             WHERE id = ?3 AND meeting_id = ?4 AND company_id = ?5",
            params![to_i64(target_contact_id)?, c_row.email_lower, pid_i, mid_i, cid_i],
        )?;
        self.conn_ref().execute(
            "UPDATE meeting_promises SET contact_id = ?1 WHERE company_id = ?2 AND meeting_id = ?3 AND contact_id IS NULL AND LOWER(owner_name) = LOWER(?4)",
            params![to_i64(target_contact_id)?, cid_i, mid_i, display_name],
        )?;
        self.get_meeting_detail(company_id, meeting_id, true)
    }
}

fn purge_chunks_tx(tx: &rusqlite::Transaction<'_>, cid_i: i64, mid_i: i64) -> Result<(), StoreError> {
    tx.execute(
        "DELETE FROM meeting_chunks_fts WHERE rowid IN (SELECT id FROM meeting_chunks WHERE company_id = ?1 AND meeting_id = ?2)",
        params![cid_i, mid_i],
    )?;
    tx.execute(
        "DELETE FROM meeting_chunks WHERE company_id = ?1 AND meeting_id = ?2",
        params![cid_i, mid_i],
    )?;
    Ok(())
}

fn index_chunks_tx(
    tx: &rusqlite::Transaction<'_>,
    cid_i: i64,
    mid_i: i64,
    title: &str,
    summary: &str,
    chunks: &[String],
) -> Result<(), StoreError> {
    let mut all = Vec::with_capacity(chunks.len() + 1);
    if !summary.trim().is_empty() {
        all.push(summary.trim().to_owned());
    }
    all.extend(chunks.iter().cloned());
    for (idx, body) in all.iter().enumerate() {
        tx.execute(
            "INSERT INTO meeting_chunks (company_id, meeting_id, chunk_index, chunk_text) VALUES (?1, ?2, ?3, ?4)",
            params![cid_i, mid_i, i64::try_from(idx).unwrap_or(0), body],
        )?;
        let rowid = tx.last_insert_rowid();
        tx.execute(
            "INSERT INTO meeting_chunks_fts (rowid, title, chunk_text) VALUES (?1, ?2, ?3)",
            params![rowid, title, body],
        )?;
    }
    Ok(())
}
