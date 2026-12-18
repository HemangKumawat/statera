//! Meeting listing, detail reads, and two-way Promise Ledger (`i_owe` / `they_owe`).

use chrono::Utc;
use rusqlite::{OptionalExtension, params};
use statera_core::CompanyId;
use statera_core::meeting_crm::wake_snoozed_status;

use crate::db::{StateraDb, StoreError, to_i64, to_u64};

use super::types::{
    MeetingDetail, MeetingListItem, MeetingParticipantRow, MeetingPromiseRow, MeetingScorecardRow,
    NewPromiseInput, UpdatePromisePatch,
};

fn days_between(older_iso: &str, newer_iso: &str) -> i64 {
    let parse_d = |s: &str| chrono::NaiveDate::parse_from_str(s.get(0..10).unwrap_or(""), "%Y-%m-%d").ok();
    match (parse_d(older_iso), parse_d(newer_iso)) {
        (Some(a), Some(b)) => (b - a).num_days(),
        _ => 0,
    }
}

impl StateraDb {
    pub fn list_meetings(
        &self,
        company_id: CompanyId,
        search: Option<&str>,
        include_private: bool,
        include_archived: bool,
        limit: usize,
    ) -> Result<Vec<MeetingListItem>, StoreError> {
        let cid_i = to_i64(company_id)?;
        let q = search.map_or("", str::trim).to_ascii_lowercase();
        let lim = i64::try_from(limit.clamp(1, 200)).unwrap_or(50);
        let today = Utc::now().format("%Y-%m-%d").to_string();
        let mut stmt = self.conn_ref().prepare(
            "SELECT m.id, m.title, m.occurred_at, m.duration_mins, m.external_source, m.summary,
                    m.tags_json, m.is_private, m.archived, m.recap_sent_at, sc.overall,
                    (SELECT COUNT(*) FROM meeting_promises p WHERE p.meeting_id = m.id AND (p.status = 'open' OR (p.status = 'snoozed' AND (p.snooze_until = '' OR substr(p.snooze_until, 1, 10) <= ?6)))),
                    (SELECT COUNT(*) FROM meeting_participants mp WHERE mp.meeting_id = m.id),
                    (SELECT COUNT(*) FROM meeting_participants mp WHERE mp.meeting_id = m.id AND mp.contact_id IS NULL AND mp.role != 'self')
             FROM meetings m
             LEFT JOIN meeting_scorecards sc ON sc.meeting_id = m.id
             WHERE m.company_id = ?1
               AND (?2 = 1 OR m.is_private = 0)
               AND (?3 = 1 OR m.archived = 0)
               AND (?4 = '' OR LOWER(m.title) LIKE '%' || ?4 || '%' OR LOWER(m.summary) LIKE '%' || ?4 || '%')
             ORDER BY m.occurred_at DESC, m.id DESC
             LIMIT ?5",
        )?;
        let rows = stmt
            .query_map(
                params![cid_i, i64::from(include_private), i64::from(include_archived), q, lim, today],
                |r| {
                    let tags_raw: String = r.get(6)?;
                    Ok(MeetingListItem {
                        id: to_u64(r.get::<_, i64>(0)?).unwrap_or(0),
                        company_id,
                        title: r.get(1)?,
                        occurred_at: r.get(2)?,
                        duration_mins: u32::try_from(r.get::<_, i64>(3)?.max(0)).unwrap_or(30),
                        external_source: r.get(4)?,
                        summary: r.get(5)?,
                        tags: serde_json::from_str(&tags_raw).unwrap_or_default(),
                        is_private: r.get::<_, i64>(7)? != 0,
                        archived: r.get::<_, i64>(8)? != 0,
                        recap_sent_at: r.get(9)?,
                        overall_score: r.get::<_, Option<i64>>(10)?.and_then(|v| u8::try_from(v).ok()),
                        open_promises: u64::try_from(r.get::<_, i64>(11)?.max(0)).unwrap_or(0),
                        participant_count: u64::try_from(r.get::<_, i64>(12)?.max(0)).unwrap_or(0),
                        unmatched_speakers: u64::try_from(r.get::<_, i64>(13)?.max(0)).unwrap_or(0),
                    })
                },
            )?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    pub fn get_meeting_detail(
        &self,
        company_id: CompanyId,
        meeting_id: u64,
        allow_private: bool,
    ) -> Result<MeetingDetail, StoreError> {
        let cid_i = to_i64(company_id)?;
        let mid_i = to_i64(meeting_id)?;
        let base = self
            .conn_ref()
            .query_row(
                "SELECT id, title, occurred_at, duration_mins, external_source, external_id,
                        transcript, summary, decisions_json, topics_json, tags_json,
                        is_private, archived, recap_sent_at,
                        COALESCE(recording_consent_confirmed, 0), recording_consent_at
                 FROM meetings WHERE id = ?1 AND company_id = ?2",
                params![mid_i, cid_i],
                |r| {
                    Ok((
                        to_u64(r.get::<_, i64>(0)?).unwrap_or(0),
                        r.get::<_, String>(1)?,
                        r.get::<_, String>(2)?,
                        u32::try_from(r.get::<_, i64>(3)?.max(0)).unwrap_or(30),
                        r.get::<_, String>(4)?,
                        r.get::<_, String>(5)?,
                        r.get::<_, String>(6)?,
                        r.get::<_, String>(7)?,
                        r.get::<_, String>(8)?,
                        r.get::<_, String>(9)?,
                        r.get::<_, String>(10)?,
                        r.get::<_, i64>(11)? != 0,
                        r.get::<_, i64>(12)? != 0,
                        r.get::<_, Option<String>>(13)?,
                        r.get::<_, i64>(14)? != 0,
                        r.get::<_, Option<String>>(15)?.filter(|s| !s.is_empty()),
                    ))
                },
            )
            .optional()?;
        let Some((id, title, occurred_at, duration_mins, external_source, external_id, transcript, summary, dec_j, top_j, tag_j, is_private, archived, recap_sent_at, recording_consent_confirmed, recording_consent_at)) = base else {
            return Err(StoreError::NotFound(format!("meeting #{meeting_id} not found")));
        };
        if is_private && !allow_private {
            return Err(StoreError::Forbidden(
                "Meeting is marked private and excluded from this surface".to_owned(),
            ));
        }

        let mut p_stmt = self.conn_ref().prepare(
            "SELECT mp.id, mp.meeting_id, mp.contact_id, c.name, c.email_lower,
                    mp.display_name, mp.email_lower, mp.role, mp.talk_pct, mp.utterances
             FROM meeting_participants mp
             LEFT JOIN crm_contacts c ON c.id = mp.contact_id AND c.company_id = mp.company_id
             WHERE mp.company_id = ?1 AND mp.meeting_id = ?2
             ORDER BY mp.talk_pct DESC, mp.id ASC",
        )?;
        let participants = p_stmt
            .query_map(params![cid_i, mid_i], |r| {
                Ok(MeetingParticipantRow {
                    id: to_u64(r.get::<_, i64>(0)?).unwrap_or(0),
                    meeting_id: to_u64(r.get::<_, i64>(1)?).unwrap_or(0),
                    contact_id: r.get::<_, Option<i64>>(2)?.and_then(|v| to_u64(v).ok()),
                    contact_name: r.get(3)?,
                    contact_email: r.get(4)?,
                    display_name: r.get(5)?,
                    email_lower: r.get(6)?,
                    role: r.get(7)?,
                    talk_pct: u8::try_from(r.get::<_, i64>(8)?.clamp(0, 100)).unwrap_or(0),
                    utterances: u64::try_from(r.get::<_, i64>(9)?.max(0)).unwrap_or(0),
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;

        let promises = self.list_promises(company_id, None, None, Some(meeting_id), allow_private)?;
        let scorecard = self
            .conn_ref()
            .query_row(
                "SELECT overall, price_discussed, next_step_locked, next_step_date, talk_ratio_self_pct, hesitations_json, coaching
                 FROM meeting_scorecards WHERE meeting_id = ?1 AND company_id = ?2",
                params![mid_i, cid_i],
                |r| {
                    let hes_j: String = r.get(5)?;
                    Ok(MeetingScorecardRow {
                        meeting_id,
                        overall: u8::try_from(r.get::<_, i64>(0)?.clamp(1, 10)).unwrap_or(6),
                        price_discussed: r.get::<_, i64>(1)? != 0,
                        next_step_locked: r.get::<_, i64>(2)? != 0,
                        next_step_date: r.get(3)?,
                        talk_ratio_self_pct: u8::try_from(r.get::<_, i64>(4)?.clamp(0, 100)).unwrap_or(0),
                        hesitations: serde_json::from_str(&hes_j).unwrap_or_default(),
                        coaching: r.get(6)?,
                    })
                },
            )
            .optional()?;

        Ok(MeetingDetail {
            id,
            company_id,
            title,
            occurred_at,
            duration_mins,
            external_source,
            external_id,
            transcript,
            summary,
            decisions: serde_json::from_str(&dec_j).unwrap_or_default(),
            topics: serde_json::from_str(&top_j).unwrap_or_default(),
            tags: serde_json::from_str(&tag_j).unwrap_or_default(),
            is_private,
            archived,
            recap_sent_at,
            recording_consent_confirmed,
            recording_consent_at,
            participants,
            promises,
            scorecard,
        })
    }

    pub fn list_promises(
        &self,
        company_id: CompanyId,
        direction: Option<&str>,
        status: Option<&str>,
        meeting_id: Option<u64>,
        include_private: bool,
    ) -> Result<Vec<MeetingPromiseRow>, StoreError> {
        let cid_i = to_i64(company_id)?;
        let mid_opt = meeting_id.map(to_i64).transpose()?;
        let dir_f = direction.map_or("", str::trim);
        let st_f = status.map_or("", str::trim);
        let today = Utc::now().format("%Y-%m-%d").to_string();
        let mut stmt = self.conn_ref().prepare(
            "SELECT p.id, p.meeting_id, m.title, p.contact_id, c.name, p.direction,
                    p.owner_name, p.text, p.status, p.due_date, p.snooze_until, p.created_at, p.completed_at
             FROM meeting_promises p
             LEFT JOIN meetings m ON m.id = p.meeting_id AND m.company_id = p.company_id
             LEFT JOIN crm_contacts c ON c.id = p.contact_id AND c.company_id = p.company_id
             WHERE p.company_id = ?1
               AND (?2 = 1 OR m.id IS NULL OR m.is_private = 0)
               AND (?4 IS NOT NULL OR m.id IS NULL OR m.archived = 0)
               AND (?3 = '' OR p.direction = ?3)
               AND (?4 IS NULL OR p.meeting_id = ?4)
             ORDER BY CASE WHEN p.due_date = '' THEN '9999-12-31' ELSE p.due_date END ASC, p.created_at ASC",
        )?;
        let raw = stmt
            .query_map(params![cid_i, i64::from(include_private), dir_f, mid_opt], |r| {
                let raw_status: String = r.get(8)?;
                let due: String = r.get(9)?;
                let snooze: String = r.get(10)?;
                let created: String = r.get(11)?;
                let eff_status = wake_snoozed_status(&raw_status, &snooze, &today).to_owned();
                let overdue = if eff_status == "open" && !due.is_empty() {
                    days_between(&due, &today).max(0)
                } else {
                    0
                };
                let open_days = days_between(&created, &today).max(0);
                Ok(MeetingPromiseRow {
                    id: to_u64(r.get::<_, i64>(0)?).unwrap_or(0),
                    company_id,
                    meeting_id: r.get::<_, Option<i64>>(1)?.and_then(|v| to_u64(v).ok()),
                    meeting_title: r.get(2)?,
                    contact_id: r.get::<_, Option<i64>>(3)?.and_then(|v| to_u64(v).ok()),
                    contact_name: r.get(4)?,
                    direction: r.get(5)?,
                    owner_name: r.get(6)?,
                    text: r.get(7)?,
                    status: eff_status,
                    due_date: due,
                    snooze_until: snooze,
                    days_overdue: overdue,
                    days_open: open_days,
                    created_at: created,
                    completed_at: r.get(12)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(if st_f.is_empty() || st_f == "all" {
            raw
        } else {
            raw.into_iter().filter(|p| p.status == st_f).collect()
        })
    }

    pub fn add_promise(
        &mut self,
        company_id: CompanyId,
        inp: &NewPromiseInput<'_>,
        allow_private: bool,
    ) -> Result<MeetingPromiseRow, StoreError> {
        let dir = if inp.direction.trim().eq_ignore_ascii_case("they_owe") { "they_owe" } else { "i_owe" };
        let clean = inp.text.trim();
        if clean.is_empty() {
            return Err(StoreError::Conflict("promise text is required".to_owned()));
        }
        let cid_i = to_i64(company_id)?;
        if let Some(mid) = inp.meeting_id {
            let owned: Option<(i64, i64)> = self
                .conn_ref()
                .query_row(
                    "SELECT company_id, is_private FROM meetings WHERE id = ?1",
                    params![to_i64(mid)?],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()?;
            match owned {
                Some((m_co, is_priv)) if m_co == cid_i => {
                    if is_priv != 0 && !allow_private {
                        return Err(StoreError::Forbidden(
                            "Meeting is marked private and excluded from this surface".to_owned(),
                        ));
                    }
                }
                _ => return Err(StoreError::Forbidden("meeting belongs to another company".to_owned())),
            }
        }
        if let Some(ct) = inp.contact_id {
            let owned: Option<i64> = self
                .conn_ref()
                .query_row("SELECT company_id FROM crm_contacts WHERE id = ?1", params![to_i64(ct)?], |r| r.get(0))
                .optional()?;
            if owned != Some(cid_i) {
                return Err(StoreError::Forbidden("contact belongs to another company".to_owned()));
            }
        }
        let now = Utc::now().to_rfc3339();
        self.conn_ref().execute(
            "INSERT INTO meeting_promises
             (company_id, meeting_id, contact_id, direction, owner_name, text, status, due_date, snooze_until, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, 'open', ?7, '', ?8, ?8)",
            params![
                cid_i,
                inp.meeting_id.map(to_i64).transpose()?,
                inp.contact_id.map(to_i64).transpose()?,
                dir,
                inp.owner_name.trim(),
                clean,
                inp.due_date.trim(),
                now
            ],
        )?;
        let id = to_u64(self.conn_ref().last_insert_rowid())?;
        self.list_promises(company_id, None, None, inp.meeting_id, allow_private)?
            .into_iter()
            .find(|p| p.id == id)
            .ok_or_else(|| StoreError::NotFound("inserted promise missing".to_owned()))
    }

    pub fn update_promise(
        &mut self,
        company_id: CompanyId,
        promise_id: u64,
        patch: &UpdatePromisePatch<'_>,
        allow_private: bool,
    ) -> Result<MeetingPromiseRow, StoreError> {
        let cid_i = to_i64(company_id)?;
        let pid_i = to_i64(promise_id)?;
        let existing: Option<(String, String, String, String, i64, Option<i64>)> = self
            .conn_ref()
            .query_row(
                "SELECT p.status, p.snooze_until, p.due_date, p.text, COALESCE(m.is_private, 0), p.meeting_id
                 FROM meeting_promises p
                 LEFT JOIN meetings m ON m.id = p.meeting_id AND m.company_id = p.company_id
                 WHERE p.id = ?1 AND p.company_id = ?2",
                params![pid_i, cid_i],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?)),
            )
            .optional()?;
        let Some((cur_status, cur_snooze, cur_due, cur_txt, is_priv, linked_mid)) = existing else {
            return Err(StoreError::NotFound(format!("promise #{promise_id} not found")));
        };
        if is_priv != 0 && !allow_private {
            return Err(StoreError::Forbidden(
                "Promise belongs to a private meeting and is excluded from this surface".to_owned(),
            ));
        }
        let next_status = match patch.status.map(str::trim) {
            Some("open") => "open",
            Some("snoozed") => "snoozed",
            Some("done") => "done",
            Some("dropped") => "dropped",
            _ => cur_status.as_str(),
        };
        let next_snooze = patch.snooze_until.map_or(cur_snooze.as_str(), str::trim);
        let next_due = patch.due_date.map_or(cur_due.as_str(), str::trim);
        let next_txt = patch.text.map(str::trim).filter(|s| !s.is_empty()).unwrap_or(&cur_txt);
        let now = Utc::now().to_rfc3339();
        let completed_at = if next_status == "done" { Some(now.clone()) } else { None };
        self.conn_ref().execute(
            "UPDATE meeting_promises SET status = ?1, snooze_until = ?2, due_date = ?3, text = ?4, updated_at = ?5, completed_at = ?6
             WHERE id = ?7 AND company_id = ?8",
            params![next_status, next_snooze, next_due, next_txt, now, completed_at, pid_i, cid_i],
        )?;
        let mid_u = linked_mid.and_then(|v| to_u64(v).ok());
        self.list_promises(company_id, None, None, mid_u, allow_private)?
            .into_iter()
            .find(|p| p.id == promise_id)
            .ok_or_else(|| StoreError::NotFound("updated promise missing".to_owned()))
    }
}
