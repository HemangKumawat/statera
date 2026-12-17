//! Daily Brief, Weekly Digest, grounded FTS5 Ask-Your-Meetings, and Warmest Intro Path graph.
//!
//! Strictly upholds `proof/MeetingCrmSafety.lean`: private meetings (`is_private = 1`) NEVER
//! appear in Daily Brief, Weekly Digest, Ask FTS5, or Warmest Intro Graph.

use std::collections::{BTreeMap, HashMap};

use chrono::{Duration, Utc};
use rusqlite::params;
use statera_core::CompanyId;
use statera_core::meeting_crm::{IntroEdge, find_warmest_intro_path};

use crate::db::{StateraDb, StoreError, to_i64, to_u64};

use super::types::{
    DailyBriefPayload, IntroHopResolved, IntroPathResolved, MeetingAskHit, WeeklyDigestPayload,
};

fn build_safe_fts5_query(raw: &str) -> String {
    let terms: Vec<String> = raw
        .split(|c: char| !c.is_alphanumeric())
        .map(str::trim)
        .filter(|w| w.len() >= 2)
        .take(10)
        .map(|w| format!("\"{}\"", w.replace('"', "")))
        .collect();
    terms.join(" OR ")
}

impl StateraDb {
    pub fn build_daily_brief(&self, company_id: CompanyId) -> Result<DailyBriefPayload, StoreError> {
        let today = Utc::now().format("%Y-%m-%d").to_string();
        let open_promises = self.list_promises(company_id, None, Some("open"), None, false)?;
        let overdue_i_owe: Vec<_> = open_promises
            .iter()
            .filter(|p| p.direction == "i_owe" && p.days_overdue > 0)
            .cloned()
            .collect();
        let waiting_they_owe: Vec<_> = open_promises
            .iter()
            .filter(|p| p.direction == "they_owe" && (p.days_overdue > 0 || p.days_open >= 3))
            .cloned()
            .collect();
        let due_today_promises: Vec<_> = open_promises
            .iter()
            .filter(|p| p.due_date == today)
            .cloned()
            .collect();
        let todays_meetings: Vec<_> = self
            .list_meetings(company_id, None, false, false, 50)?
            .into_iter()
            .filter(|m| m.occurred_at.starts_with(&today))
            .collect();
        let cid_i = to_i64(company_id)?;
        let (open_deals_count, open_deals_value_minor): (u64, u64) = self.conn_ref().query_row(
            "SELECT COUNT(*), COALESCE(SUM(monetary_value_minor), 0) FROM crm_opportunities WHERE company_id = ?1 AND status = 'open' AND archived = 0",
            params![cid_i],
            |r| {
                Ok((
                    u64::try_from(r.get::<_, i64>(0)?.max(0)).unwrap_or(0),
                    u64::try_from(r.get::<_, i64>(1)?.max(0)).unwrap_or(0),
                ))
            },
        )?;
        let private_excluded_count: u64 = self.conn_ref().query_row(
            "SELECT COUNT(*) FROM meetings WHERE company_id = ?1 AND is_private = 1",
            params![cid_i],
            |r| Ok(u64::try_from(r.get::<_, i64>(0)?.max(0)).unwrap_or(0)),
        )?;
        Ok(DailyBriefPayload {
            today_iso: today,
            overdue_i_owe,
            waiting_they_owe,
            todays_meetings,
            due_today_promises,
            open_deals_count,
            open_deals_value_minor,
            private_excluded_count,
        })
    }

    pub fn build_weekly_digest(&self, company_id: CompanyId) -> Result<WeeklyDigestPayload, StoreError> {
        let cutoff = (Utc::now() - Duration::days(7)).to_rfc3339();
        let meetings = self.list_meetings(company_id, None, false, false, 100)?;
        let recent: Vec<_> = meetings.iter().filter(|m| m.occurred_at >= cutoff).collect();
        let scores: Vec<f64> = recent.iter().filter_map(|m| m.overall_score.map(f64::from)).collect();
        let score_cnt = u32::try_from(scores.len()).unwrap_or(0);
        let avg_scorecard = if score_cnt == 0 {
            0.0
        } else {
            ((scores.iter().sum::<f64>() / f64::from(score_cnt)) * 10.0).round() / 10.0
        };
        let unmatched_speakers_total: u64 = meetings.iter().map(|m| m.unmatched_speakers).sum();
        let all_promises = self.list_promises(company_id, None, None, None, false)?;
        let promises_completed_7d = u64::try_from(
            all_promises
                .iter()
                .filter(|p| p.status == "done" && p.completed_at.as_deref().is_some_and(|c| c >= cutoff.as_str()))
                .count(),
        )
        .unwrap_or(0);
        let open_i_owe = u64::try_from(
            all_promises.iter().filter(|p| p.status == "open" && p.direction == "i_owe").count(),
        )
        .unwrap_or(0);
        let open_they_owe = u64::try_from(
            all_promises.iter().filter(|p| p.status == "open" && p.direction == "they_owe").count(),
        )
        .unwrap_or(0);

        let cid_i = to_i64(company_id)?;
        let mut stmt = self.conn_ref().prepare(
            "SELECT topics_json, decisions_json FROM meetings WHERE company_id = ?1 AND is_private = 0 AND archived = 0 ORDER BY occurred_at DESC LIMIT 20",
        )?;
        let mut topic_counts: HashMap<String, usize> = HashMap::new();
        let mut recent_decisions = Vec::new();
        for row in stmt.query_map(params![cid_i], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))? {
            let (tj, dj) = row?;
            for t in serde_json::from_str::<Vec<String>>(&tj).unwrap_or_default() {
                *topic_counts.entry(t).or_insert(0) += 1;
            }
            for d in serde_json::from_str::<Vec<String>>(&dj).unwrap_or_default() {
                if recent_decisions.len() < 6 {
                    recent_decisions.push(d);
                }
            }
        }
        let mut ranked: Vec<_> = topic_counts.into_iter().collect();
        ranked.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        Ok(WeeklyDigestPayload {
            window_days: 7,
            meetings_held: u64::try_from(recent.len()).unwrap_or(0),
            avg_scorecard,
            promises_completed_7d,
            open_i_owe,
            open_they_owe,
            unmatched_speakers_total,
            top_topics: ranked.into_iter().take(6).map(|(t, _)| t).collect(),
            recent_decisions,
        })
    }

    /// Grounded FTS5 search strictly over NON-PRIVATE meetings (`proof/MeetingCrmSafety.lean`).
    pub fn ask_meetings_fts(
        &self,
        company_id: CompanyId,
        question: &str,
        limit: usize,
    ) -> Result<Vec<MeetingAskHit>, StoreError> {
        let cid_i = to_i64(company_id)?;
        let fts_q = build_safe_fts5_query(question);
        if fts_q.is_empty() {
            return Ok(Vec::new());
        }
        let lim = i64::try_from(limit.clamp(1, 20)).unwrap_or(8);
        let mut stmt = self.conn_ref().prepare(
            "SELECT m.id, m.title, m.occurred_at, c.chunk_index, c.chunk_text, bm25(meeting_chunks_fts)
             FROM meeting_chunks_fts f
             JOIN meeting_chunks c ON c.id = f.rowid
             JOIN meetings m ON m.id = c.meeting_id
             WHERE m.company_id = ?1 AND m.is_private = 0 AND meeting_chunks_fts MATCH ?2
             ORDER BY bm25(meeting_chunks_fts) ASC
             LIMIT ?3",
        )?;
        let hits = stmt
            .query_map(params![cid_i, fts_q, lim], |r| {
                Ok(MeetingAskHit {
                    meeting_id: to_u64(r.get::<_, i64>(0)?).unwrap_or(0),
                    meeting_title: r.get(1)?,
                    occurred_at: r.get(2)?,
                    chunk_index: u32::try_from(r.get::<_, i64>(3)?.max(0)).unwrap_or(0),
                    snippet: r.get(4)?,
                    score: r.get::<_, f64>(5).unwrap_or(0.0),
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(hits)
    }

    /// Compute the warmest introduction path between two contacts using ONLY non-private meetings.
    pub fn find_intro_path_for_company(
        &self,
        company_id: CompanyId,
        from_contact_id: u64,
        to_contact_id: u64,
    ) -> Result<Option<IntroPathResolved>, StoreError> {
        let cid_i = to_i64(company_id)?;
        let mut stmt = self.conn_ref().prepare(
            "SELECT m.id, m.title, mp.contact_id
             FROM meeting_participants mp
             JOIN meetings m ON m.id = mp.meeting_id
             WHERE m.company_id = ?1 AND m.is_private = 0 AND m.archived = 0 AND mp.contact_id IS NOT NULL",
        )?;
        let mut by_meeting: BTreeMap<u64, (String, Vec<u64>)> = BTreeMap::new();
        for row in stmt.query_map(params![cid_i], |r| {
            Ok((
                to_u64(r.get::<_, i64>(0)?).unwrap_or(0),
                r.get::<_, String>(1)?,
                to_u64(r.get::<_, i64>(2)?).unwrap_or(0),
            ))
        })? {
            let (mid, title, ct_id) = row?;
            let entry = by_meeting.entry(mid).or_insert_with(|| (title, Vec::new()));
            if !entry.1.contains(&ct_id) {
                entry.1.push(ct_id);
            }
        }
        let mut pair_acc: HashMap<(u64, u64), (u32, String)> = HashMap::new();
        for (title, ids) in by_meeting.values() {
            for i in 0..ids.len() {
                for j in (i + 1)..ids.len() {
                    let (a, b) = if ids[i] < ids[j] { (ids[i], ids[j]) } else { (ids[j], ids[i]) };
                    let e = pair_acc.entry((a, b)).or_insert_with(|| (0, title.clone()));
                    e.0 = e.0.saturating_add(1);
                }
            }
        }
        let edges: Vec<IntroEdge> = pair_acc
            .into_iter()
            .map(|((a, b), (cnt, sample))| IntroEdge {
                from_contact_id: a,
                to_contact_id: b,
                strength: (1.0 - (-0.65 * f64::from(cnt)).exp()).clamp(0.25, 0.98),
                shared_meetings: cnt,
                sample_meeting_title: sample,
                meeting_private: false,
            })
            .collect();
        let Some(path) = find_warmest_intro_path(&edges, from_contact_id, to_contact_id, 5) else {
            return Ok(None);
        };
        let names: HashMap<u64, String> = self
            .list_crm_contacts(company_id)?
            .into_iter()
            .map(|c| (c.id, c.name))
            .collect();
        let resolve = |id: u64| names.get(&id).cloned().unwrap_or_else(|| format!("Contact #{id}"));
        Ok(Some(IntroPathResolved {
            from_contact_id: path.from_contact_id,
            from_name: resolve(path.from_contact_id),
            to_contact_id: path.to_contact_id,
            to_name: resolve(path.to_contact_id),
            total_warmth: path.total_warmth,
            hops: path
                .hops
                .into_iter()
                .map(|h| IntroHopResolved {
                    from_name: resolve(h.from_contact_id),
                    to_name: resolve(h.to_contact_id),
                    from_contact_id: h.from_contact_id,
                    to_contact_id: h.to_contact_id,
                    strength: (h.strength * 1000.0).round() / 1000.0,
                    shared_meetings: h.shared_meetings,
                    sample_meeting_title: h.sample_meeting_title,
                })
                .collect(),
        }))
    }
}
