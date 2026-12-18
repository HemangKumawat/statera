//! Recap settings, deal creation from meetings, and optional demo seeder for `meeting-crm`.

use chrono::{Duration, Utc};
use rusqlite::{OptionalExtension, params};
use statera_core::CompanyId;
use statera_core::meeting_crm::DEFAULT_RECAP_TEMPLATE;

use crate::db::{StateraDb, StoreError, to_i64};
use crate::slice6::NewOpportunity;

use super::types::{IngestMeetingInput, RecapSettingsRow};

impl StateraDb {
    pub fn create_deal_from_meeting(
        &mut self,
        company_id: CompanyId,
        meeting_id: u64,
        title: Option<&str>,
        monetary_value_minor: u64,
        stage_name: Option<&str>,
    ) -> Result<crate::slice6::CrmOpportunityRow, StoreError> {
        let detail = self.get_meeting_detail(company_id, meeting_id, false)?;
        let contact_id = detail
            .participants
            .iter()
            .find(|p| p.role != "self" && p.contact_id.is_some())
            .or_else(|| detail.participants.iter().find(|p| p.contact_id.is_some()))
            .and_then(|p| p.contact_id);
        let cid_resolved = if let Some(id) = contact_id {
            id
        } else {
            let first_guest = detail
                .participants
                .iter()
                .find(|p| p.role != "self")
                .map_or("Meeting Lead", |p| p.display_name.as_str());
            self.upsert_crm_contact(company_id, first_guest, "", "", "meeting_crm", None)?.id
        };
        let deal_title = title.map(str::trim).filter(|s| !s.is_empty()).unwrap_or(&detail.title);
        let stage = stage_name.map(str::trim).filter(|s| !s.is_empty()).unwrap_or("Proposal");
        let vid = format!("meeting:{meeting_id}");
        self.create_crm_opportunity(&NewOpportunity {
            company_id,
            contact_id: cid_resolved,
            pipeline_name: "Meetings",
            stage_name: stage,
            title: deal_title,
            monetary_value_minor,
            vendor_id: Some(vid.as_str()),
        })
    }

    pub fn get_recap_settings(&self, company_id: CompanyId) -> Result<RecapSettingsRow, StoreError> {
        let row = self
            .conn_ref()
            .query_row(
                "SELECT review_mode, client_sending, sender_name, template_text FROM meeting_recap_settings WHERE company_id = ?1",
                params![to_i64(company_id)?],
                |r| {
                    Ok(RecapSettingsRow {
                        company_id,
                        review_mode: r.get::<_, i64>(0)? != 0,
                        client_sending: r.get::<_, i64>(1)? != 0,
                        sender_name: r.get(2)?,
                        template_text: r.get(3)?,
                    })
                },
            )
            .optional()?;
        Ok(row.unwrap_or_else(|| RecapSettingsRow {
            company_id,
            review_mode: true,
            client_sending: false,
            sender_name: "Team".to_owned(),
            template_text: DEFAULT_RECAP_TEMPLATE.to_owned(),
        }))
    }

    pub fn save_recap_settings(
        &mut self,
        company_id: CompanyId,
        review_mode: bool,
        client_sending: bool,
        sender_name: &str,
        template_text: &str,
    ) -> Result<RecapSettingsRow, StoreError> {
        let tpl = if template_text.trim().is_empty() {
            DEFAULT_RECAP_TEMPLATE
        } else {
            template_text.trim()
        };
        self.conn_ref().execute(
            "INSERT INTO meeting_recap_settings (company_id, review_mode, client_sending, sender_name, template_text, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT(company_id) DO UPDATE SET
               review_mode = excluded.review_mode,
               client_sending = excluded.client_sending,
               sender_name = excluded.sender_name,
               template_text = excluded.template_text,
               updated_at = excluded.updated_at",
            params![
                to_i64(company_id)?,
                i64::from(review_mode),
                i64::from(client_sending),
                sender_name.trim(),
                tpl,
                Utc::now().to_rfc3339()
            ],
        )?;
        self.get_recap_settings(company_id)
    }

    pub fn mark_meeting_recap_sent(&mut self, company_id: CompanyId, meeting_id: u64) -> Result<(), StoreError> {
        self.conn_ref().execute(
            "UPDATE meetings SET recap_sent_at = ?1, updated_at = ?1 WHERE id = ?2 AND company_id = ?3",
            params![Utc::now().to_rfc3339(), to_i64(meeting_id)?, to_i64(company_id)?],
        )?;
        Ok(())
    }

    /// Atomically insert a non-dispatchable `safe_draft` recap directly into `outbox_jobs`
    /// in a single SQLite statement (zero window where `status = 'pending'`).
    pub fn enqueue_meeting_recap_safe_draft(
        &mut self,
        job: &crate::transports::NewOutboxJob<'_>,
        reason: &str,
    ) -> Result<u64, StoreError> {
        let now = Utc::now().to_rfc3339();
        let max_att = i64::from(job.max_attempts.max(1));
        let cid_opt = job.contact_id.map(to_i64).transpose()?;
        let scoped_idem = format!("c{}:{}", job.company_id, job.idempotency_key.trim());
        self.conn_ref().execute(
            "INSERT OR IGNORE INTO outbox_jobs
             (company_id, channel, contact_id, thread_key, destination, subject, payload_json,
              idempotency_key, status, attempts, max_attempts, next_attempt_at, last_error, external_id, sent_at, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 'safe_draft', 0, ?9, ?10, ?11, '', NULL, ?10)",
            params![
                to_i64(job.company_id)?,
                job.channel.trim().to_ascii_lowercase(),
                cid_opt,
                job.thread_key.trim(),
                job.destination.trim(),
                job.subject.trim(),
                job.payload_json,
                scoped_idem,
                max_att,
                now,
                reason.trim(),
            ],
        )?;
        let id: i64 = self.conn_ref().query_row(
            "SELECT id FROM outbox_jobs WHERE company_id = ?1 AND idempotency_key = ?2",
            params![to_i64(job.company_id)?, scoped_idem],
            |r| r.get(0),
        )?;
        crate::db::to_u64(id)
    }

    pub fn seed_demo_meetings(&mut self, company_id: CompanyId) -> Result<u64, StoreError> {
        let _ = self.upsert_crm_contact(company_id, "Anna Weber", "anna.weber@nordic-events.de", "+49301234501", "meeting_crm", None)?;
        let _ = self.upsert_crm_contact(company_id, "Lukas Berg", "lukas.berg@spandau-catering.de", "+49301234502", "meeting_crm", None)?;
        let _ = self.upsert_crm_contact(company_id, "Sofia Klein", "sofia@atelier-berlin.de", "+49301234503", "meeting_crm", None)?;
        let today = Utc::now();
        let samples = [
            IngestMeetingInput {
                title: "Garden Hall Summer Gala Discovery".to_owned(),
                occurred_at: Some((today - Duration::days(2)).to_rfc3339()),
                duration_mins: 35,
                external_source: "wispr_flow".to_owned(),
                external_id: "demo-gala-01".to_owned(),
                self_name: "Owner".to_owned(),
                transcript: "[00:01] Owner: Welcome Anna and Lukas! For 120 guests our Garden Hall package price is 6800 EUR including seasonal menu.\n\
                             [00:04] Anna Weber: The terrace looks great. We agreed on the vegetarian starter option. I'll send the final guest dietary sheet by Friday.\n\
                             [00:08] Lukas Berg: I will review the beverage pairing list and confirm audio setup tomorrow.\n\
                             [00:12] Owner: Perfect, I'll send the DIN 5008 banquet quote today. Next step is our tasting walk-through scheduled for tomorrow.".to_owned(),
                summary_override: None,
                tags: vec!["banquet".to_owned(), "discovery".to_owned()],
                is_private: Some(false),
                participant_emails: vec![
                    ("Anna Weber".to_owned(), "anna.weber@nordic-events.de".to_owned()),
                    ("Lukas Berg".to_owned(), "lukas.berg@spandau-catering.de".to_owned()),
                ],
                has_audio_recording: false,
                recording_consent_confirmed: true,
            },
            IngestMeetingInput {
                title: "Autumn Partner Press Dinner Sync".to_owned(),
                occurred_at: Some(today.to_rfc3339()),
                duration_mins: 25,
                external_source: "wispr_flow".to_owned(),
                external_id: "demo-press-02".to_owned(),
                self_name: "Owner".to_owned(),
                transcript: "[00:01] Lukas Berg: Introducing Sofia Klein from Atelier Berlin for the October press dinner.\n\
                             [00:05] Sofia Klein: Thanks Lukas! We have a slight concern about late-evening acoustics, otherwise the 4200 EUR budget fits.\n\
                             [00:09] Owner: Good catch on acoustics. I'll send the room layout PDF and sound limit notes tomorrow. Next step is confirming menu options next week.".to_owned(),
                summary_override: None,
                tags: vec!["partner".to_owned(), "press".to_owned()],
                is_private: Some(false),
                participant_emails: vec![
                    ("Lukas Berg".to_owned(), "lukas.berg@spandau-catering.de".to_owned()),
                    ("Sofia Klein".to_owned(), "sofia@atelier-berlin.de".to_owned()),
                ],
                has_audio_recording: false,
                recording_consent_confirmed: true,
            },
        ];
        let mut created = 0_u64;
        for s in &samples {
            if self.ingest_meeting(company_id, s)?.created {
                created += 1;
            }
        }
        Ok(created)
    }
}
