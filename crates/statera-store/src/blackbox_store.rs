//! Store persistence for opt-in `voice-blackbox` captures and cross-computer synced
//! adaptive Bento / LLM UI surfaces.
//!
//! Notice: `blackbox_reports` is ONLY written when a user explicitly submits a voice/issue
//! report (and at most once more when the 1-hour post-click RAM tail seals). Normal 24/7
//! operation performs **0 SQLite writes** for blackbox telemetry.

use chrono::Utc;
use rusqlite::{OptionalExtension as _, params};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use statera_core::CompanyId;

use crate::db::{StateraDb, StoreError, to_i64, to_u64};

const MAX_REPLAY_BYTES: usize = 6 * 1024 * 1024;
const MAX_AUDIO_BYTES: usize = 3 * 1024 * 1024;
const MAX_SURFACE_BYTES: usize = 256 * 1024;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BlackboxReportSummary {
    pub id: u64,
    pub company_id: CompanyId,
    pub user_email: String,
    pub user_role: String,
    pub category: String,
    pub title: String,
    pub transcript: String,
    pub route: String,
    pub viewport: Value,
    pub replay_mode: String,
    pub replay_bytes: usize,
    pub has_audio: bool,
    pub pre_client_log_count: usize,
    pub post_client_log_count: usize,
    pub pre_server_log_count: usize,
    pub post_server_log_count: usize,
    pub post_window_until_epoch: i64,
    pub status: String,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BlackboxReportDetail {
    pub id: u64,
    pub company_id: CompanyId,
    pub user_email: String,
    pub user_role: String,
    pub category: String,
    pub title: String,
    pub transcript: String,
    pub route: String,
    pub viewport: Value,
    pub replay_mode: String,
    pub replay_bytes: usize,
    pub replay_json: String,
    pub audio_data_url: String,
    pub pre_client_logs: Value,
    pub post_client_logs: Value,
    pub pre_server_logs: Value,
    pub post_server_logs: Value,
    pub post_window_until_epoch: i64,
    pub status: String,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone)]
pub struct NewBlackboxReport<'a> {
    pub company_id: CompanyId,
    pub user_email: &'a str,
    pub user_role: &'a str,
    pub category: &'a str,
    pub title: &'a str,
    pub transcript: &'a str,
    pub route: &'a str,
    pub viewport_json: &'a str,
    pub replay_mode: &'a str,
    pub replay_json: &'a str,
    pub audio_data_url: &'a str,
    pub pre_client_logs_json: &'a str,
    pub pre_server_logs_json: &'a str,
    pub post_window_until_epoch: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AdaptiveSurfaceRow {
    pub id: u64,
    pub company_id: CompanyId,
    pub owner_email: String,
    pub scope: String,
    pub route: String,
    pub surface: Value,
    pub updated_by: String,
    pub updated_at: String,
}

fn json_array_len(raw: &str) -> usize {
    serde_json::from_str::<Value>(raw)
        .ok()
        .and_then(|v| v.as_array().map(Vec::len))
        .unwrap_or(0)
}

fn parse_json_or_empty(raw: &str, default: Value) -> Value {
    serde_json::from_str(raw).unwrap_or(default)
}

fn sanitize_category(raw: &str) -> &'static str {
    match raw.trim().to_ascii_lowercase().as_str() {
        "feature" | "request" => "feature",
        "ux" | "layout" | "ui" => "ux",
        "question" | "idea" => "idea",
        _ => "bug",
    }
}

fn sanitize_status(raw: &str) -> Result<&'static str, StoreError> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "open" => Ok("open"),
        "triaged" => Ok("triaged"),
        "in_progress" => Ok("in_progress"),
        "resolved" => Ok("resolved"),
        other => Err(StoreError::Integrity(format!("unsupported blackbox status '{other}'"))),
    }
}

impl StateraDb {
    /// Save an explicitly user-submitted Voice Blackbox report (30s pre/post replay + ±1h logs).
    pub fn insert_blackbox_report(&self, input: &NewBlackboxReport<'_>) -> Result<u64, StoreError> {
        let title = input.title.trim();
        if title.is_empty() {
            return Err(StoreError::Integrity("blackbox report title must not be empty".to_owned()));
        }
        if input.replay_json.len() > MAX_REPLAY_BYTES {
            return Err(StoreError::Integrity("replay payload exceeds 6 MB budget".to_owned()));
        }
        if input.audio_data_url.len() > MAX_AUDIO_BYTES {
            return Err(StoreError::Integrity("audio clip exceeds 3 MB budget".to_owned()));
        }
        let now = Utc::now().to_rfc3339();
        let cat = sanitize_category(input.category);
        let mode = match input.replay_mode.trim() {
            "video_480p_10fps" => "video_480p_10fps",
            "none" => "none",
            _ => "rrweb",
        };
        self.conn.execute(
            "INSERT INTO blackbox_reports (
                company_id, user_email, user_role, category, title, transcript, route,
                viewport_json, replay_mode, replay_json, audio_data_url,
                pre_client_logs_json, post_client_logs_json,
                pre_server_logs_json, post_server_logs_json,
                post_window_until_epoch, status, created_at, updated_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, '[]', ?13, '[]', ?14, 'open', ?15, ?15)",
            params![
                to_i64(input.company_id)?,
                input.user_email,
                input.user_role,
                cat,
                title,
                input.transcript,
                input.route,
                input.viewport_json,
                mode,
                input.replay_json,
                input.audio_data_url,
                input.pre_client_logs_json,
                input.pre_server_logs_json,
                input.post_window_until_epoch,
                now,
            ],
        )?;
        to_u64(self.conn.last_insert_rowid())
    }

    /// List blackbox report summaries for a company (excludes bulky replay blobs for fast list views).
    pub fn list_blackbox_reports(
        &self,
        company_id: CompanyId,
        limit: usize,
    ) -> Result<Vec<BlackboxReportSummary>, StoreError> {
        self.list_blackbox_reports_for_user(company_id, None, limit)
    }

    /// List blackbox report summaries, optionally scoped to a single reporter's email inside SQL
    /// BEFORE `LIMIT` so non-admin staff never have their own reports truncated by newer rows.
    pub fn list_blackbox_reports_for_user(
        &self,
        company_id: CompanyId,
        user_email: Option<&str>,
        limit: usize,
    ) -> Result<Vec<BlackboxReportSummary>, StoreError> {
        let cap = limit.clamp(1, 200);
        let email_filter = user_email.map(|s| s.trim().to_ascii_lowercase());
        let mut stmt = self.conn.prepare(
            "SELECT id, company_id, user_email, user_role, category, title, transcript, route,
                    viewport_json, replay_mode, LENGTH(replay_json), LENGTH(audio_data_url),
                    pre_client_logs_json, post_client_logs_json,
                    pre_server_logs_json, post_server_logs_json,
                    post_window_until_epoch, status, created_at, updated_at
             FROM blackbox_reports
             WHERE company_id = ?1
               AND (?2 IS NULL OR LOWER(user_email) = ?2)
             ORDER BY id DESC
             LIMIT ?3",
        )?;
        let rows = stmt
            .query_map(params![to_i64(company_id)?, email_filter, to_i64(u64::try_from(cap).unwrap_or(50))?], |r| {
                let id_i: i64 = r.get(0)?;
                let cid_i: i64 = r.get(1)?;
                let viewport_raw: String = r.get(8)?;
                let replay_len: i64 = r.get(10)?;
                let audio_len: i64 = r.get(11)?;
                let pre_c: String = r.get(12)?;
                let post_c: String = r.get(13)?;
                let pre_s: String = r.get(14)?;
                let post_s: String = r.get(15)?;
                Ok(BlackboxReportSummary {
                    id: u64::try_from(id_i).unwrap_or(0),
                    company_id: u64::try_from(cid_i).unwrap_or(0),
                    user_email: r.get(2)?,
                    user_role: r.get(3)?,
                    category: r.get(4)?,
                    title: r.get(5)?,
                    transcript: r.get(6)?,
                    route: r.get(7)?,
                    viewport: parse_json_or_empty(&viewport_raw, Value::Object(serde_json::Map::new())),
                    replay_mode: r.get(9)?,
                    replay_bytes: usize::try_from(replay_len).unwrap_or(0),
                    has_audio: audio_len > 0,
                    pre_client_log_count: json_array_len(&pre_c),
                    post_client_log_count: json_array_len(&post_c),
                    pre_server_log_count: json_array_len(&pre_s),
                    post_server_log_count: json_array_len(&post_s),
                    post_window_until_epoch: r.get(16)?,
                    status: r.get(17)?,
                    created_at: r.get(18)?,
                    updated_at: r.get(19)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    /// Fetch a full blackbox report including replay payload and ±1h logs (tenant-isolated).
    pub fn get_blackbox_report(
        &self,
        company_id: CompanyId,
        report_id: u64,
    ) -> Result<Option<BlackboxReportDetail>, StoreError> {
        let row = self
            .conn
            .query_row(
                "SELECT id, company_id, user_email, user_role, category, title, transcript, route,
                        viewport_json, replay_mode, replay_json, audio_data_url,
                        pre_client_logs_json, post_client_logs_json,
                        pre_server_logs_json, post_server_logs_json,
                        post_window_until_epoch, status, created_at, updated_at
                 FROM blackbox_reports
                 WHERE company_id = ?1 AND id = ?2",
                params![to_i64(company_id)?, to_i64(report_id)?],
                |r| {
                    let id_i: i64 = r.get(0)?;
                    let cid_i: i64 = r.get(1)?;
                    let vp: String = r.get(8)?;
                    let pre_c: String = r.get(12)?;
                    let post_c: String = r.get(13)?;
                    let pre_s: String = r.get(14)?;
                    let post_s: String = r.get(15)?;
                    let replay_json: String = r.get(10)?;
                    let replay_bytes = replay_json.len();
                    Ok(BlackboxReportDetail {
                        id: u64::try_from(id_i).unwrap_or(0),
                        company_id: u64::try_from(cid_i).unwrap_or(0),
                        user_email: r.get(2)?,
                        user_role: r.get(3)?,
                        category: r.get(4)?,
                        title: r.get(5)?,
                        transcript: r.get(6)?,
                        route: r.get(7)?,
                        viewport: parse_json_or_empty(&vp, Value::Object(serde_json::Map::new())),
                        replay_mode: r.get(9)?,
                        replay_bytes,
                        replay_json,
                        audio_data_url: r.get(11)?,
                        pre_client_logs: parse_json_or_empty(&pre_c, Value::Array(Vec::new())),
                        post_client_logs: parse_json_or_empty(&post_c, Value::Array(Vec::new())),
                        pre_server_logs: parse_json_or_empty(&pre_s, Value::Array(Vec::new())),
                        post_server_logs: parse_json_or_empty(&post_s, Value::Array(Vec::new())),
                        post_window_until_epoch: r.get(16)?,
                        status: r.get(17)?,
                        created_at: r.get(18)?,
                        updated_at: r.get(19)?,
                    })
                },
            )
            .optional()?;
        Ok(row)
    }

    /// Attach or update the 1-hour post-click client/server RAM tail for a submitted report.
    pub fn update_blackbox_post_logs(
        &self,
        company_id: CompanyId,
        report_id: u64,
        post_client_logs_json: Option<&str>,
        post_server_logs_json: Option<&str>,
    ) -> Result<bool, StoreError> {
        let now = Utc::now().to_rfc3339();
        let changed = match (post_client_logs_json, post_server_logs_json) {
            (Some(c), Some(s)) => self.conn.execute(
                "UPDATE blackbox_reports SET post_client_logs_json = ?1, post_server_logs_json = ?2, updated_at = ?3
                 WHERE company_id = ?4 AND id = ?5",
                params![c, s, now, to_i64(company_id)?, to_i64(report_id)?],
            )?,
            (Some(c), None) => self.conn.execute(
                "UPDATE blackbox_reports SET post_client_logs_json = ?1, updated_at = ?2
                 WHERE company_id = ?3 AND id = ?4",
                params![c, now, to_i64(company_id)?, to_i64(report_id)?],
            )?,
            (None, Some(s)) => self.conn.execute(
                "UPDATE blackbox_reports SET post_server_logs_json = ?1, updated_at = ?2
                 WHERE company_id = ?3 AND id = ?4",
                params![s, now, to_i64(company_id)?, to_i64(report_id)?],
            )?,
            (None, None) => 0,
        };
        Ok(changed > 0)
    }

    /// Triage status transition (`open` | `triaged` | `in_progress` | `resolved`).
    pub fn update_blackbox_status(
        &self,
        company_id: CompanyId,
        report_id: u64,
        status: &str,
    ) -> Result<bool, StoreError> {
        let clean = sanitize_status(status)?;
        let now = Utc::now().to_rfc3339();
        let changed = self.conn.execute(
            "UPDATE blackbox_reports SET status = ?1, updated_at = ?2 WHERE company_id = ?3 AND id = ?4",
            params![clean, now, to_i64(company_id)?, to_i64(report_id)?],
        )?;
        Ok(changed > 0)
    }

    /// Resolve an adaptive UI surface for `(company_id, route)` checking user's cross-device personal
    /// layout first, then falling back to the shared company default (`owner_email = ''`).
    pub fn get_adaptive_surface(
        &self,
        company_id: CompanyId,
        user_email: &str,
        route: &str,
        scope_override: Option<&str>,
    ) -> Result<Option<AdaptiveSurfaceRow>, StoreError> {
        let clean_route = route.trim();
        let mut try_owners: Vec<&str> = Vec::new();
        match scope_override {
            Some("company") => try_owners.push(""),
            Some("user") => try_owners.push(user_email),
            _ => {
                if !user_email.is_empty() {
                    try_owners.push(user_email);
                }
                try_owners.push("");
            }
        }
        for owner in try_owners {
            let row = self
                .conn
                .query_row(
                    "SELECT id, company_id, owner_email, route, surface_json, updated_by, updated_at
                     FROM adaptive_surfaces
                     WHERE company_id = ?1 AND owner_email = ?2 AND route = ?3",
                    params![to_i64(company_id)?, owner, clean_route],
                    |r| {
                        let id_i: i64 = r.get(0)?;
                        let cid_i: i64 = r.get(1)?;
                        let oe: String = r.get(2)?;
                        let raw: String = r.get(4)?;
                        let scope = if oe.is_empty() { "company" } else { "user" }.to_owned();
                        Ok(AdaptiveSurfaceRow {
                            id: u64::try_from(id_i).unwrap_or(0),
                            company_id: u64::try_from(cid_i).unwrap_or(0),
                            owner_email: oe,
                            scope,
                            route: r.get(3)?,
                            surface: parse_json_or_empty(&raw, Value::Object(serde_json::Map::new())),
                            updated_by: r.get(5)?,
                            updated_at: r.get(6)?,
                        })
                    },
                )
                .optional()?;
            if row.is_some() {
                return Ok(row);
            }
        }
        Ok(None)
    }

    /// Save a draggable Bento layout or LLM-generated Adaptive Surface spec (auto-synced across
    /// all devices where this user or team signs in).
    pub fn upsert_adaptive_surface(
        &self,
        company_id: CompanyId,
        owner_email: &str,
        route: &str,
        surface: &Value,
        updated_by: &str,
    ) -> Result<AdaptiveSurfaceRow, StoreError> {
        let clean_route = route.trim();
        if clean_route.is_empty() || clean_route.len() > 64 {
            return Err(StoreError::Integrity("invalid surface route name".to_owned()));
        }
        let serialized = serde_json::to_string(surface)
            .map_err(|e| StoreError::Integrity(format!("invalid surface JSON: {e}")))?;
        if serialized.len() > MAX_SURFACE_BYTES {
            return Err(StoreError::Integrity("adaptive surface exceeds 256 KB budget".to_owned()));
        }
        let now = Utc::now().to_rfc3339();
        self.conn.execute(
            "INSERT INTO adaptive_surfaces (company_id, owner_email, route, surface_json, updated_by, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT(company_id, owner_email, route) DO UPDATE SET
               surface_json = excluded.surface_json,
               updated_by = excluded.updated_by,
               updated_at = excluded.updated_at",
            params![to_i64(company_id)?, owner_email, clean_route, serialized, updated_by, now],
        )?;
        self.get_adaptive_surface(
            company_id,
            owner_email,
            clean_route,
            Some(if owner_email.is_empty() { "company" } else { "user" }),
        )?
        .ok_or_else(|| StoreError::Integrity("failed to reload saved adaptive surface".to_owned()))
    }

    /// Reset a saved user or company adaptive surface back to Statera's built-in adaptive default.
    pub fn delete_adaptive_surface(
        &self,
        company_id: CompanyId,
        owner_email: &str,
        route: &str,
    ) -> Result<bool, StoreError> {
        let deleted = self.conn.execute(
            "DELETE FROM adaptive_surfaces WHERE company_id = ?1 AND owner_email = ?2 AND route = ?3",
            params![to_i64(company_id)?, owner_email, route.trim()],
        )?;
        Ok(deleted > 0)
    }
}
