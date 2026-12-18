//! Shared persistence helpers for Workspace Studio baseline rows, tool stewards, and snapshots.

use std::collections::HashMap;

use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use statera_core::CompanyId;
use statera_core::banking::Role;
use statera_core::google_sso::{StudioAction, allow_studio_action};
use statera_core::workspace_studio::{NonprofitToolSpec, PendingStewardRequest, StewardEntry};

use crate::db::{StateraDb, StoreError, to_i64};

const EMAIL_ERR: &str = "a valid email containing '@' is required";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(super) struct ActorStamp {
    pub email: String,
    pub at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(super) struct NoteEntry {
    pub email: String,
    pub action: String,
    pub note: String,
    pub at: String,
}

#[derive(Debug, Clone, Default)]
pub(super) struct BaselinePersist {
    pub status: String,
    pub custom_practice: String,
    pub agreed_by: Vec<ActorStamp>,
    pub endorsed_by: Vec<ActorStamp>,
    pub notes: Vec<NoteEntry>,
}

#[derive(Debug, Clone, Default)]
pub(super) struct ToolPersist {
    pub status_override: String,
    pub stewards: Vec<StewardEntry>,
    pub pending: Vec<PendingStewardRequest>,
}

pub(super) fn now_rfc() -> String {
    chrono::Utc::now().to_rfc3339()
}

pub(super) fn normalize_email(email: &str) -> Result<String, StoreError> {
    let clean = email.trim().to_ascii_lowercase();
    let Some((local, domain)) = clean.split_once('@') else {
        return Err(StoreError::Conflict(EMAIL_ERR.to_owned()));
    };
    if local.is_empty()
        || domain.is_empty()
        || domain.contains('@')
        || local.contains(char::is_whitespace)
        || domain.contains(char::is_whitespace)
    {
        return Err(StoreError::Conflict(EMAIL_ERR.to_owned()));
    }
    Ok(clean)
}

pub(super) fn bounded<'a>(text: &'a str, max: usize, label: &str) -> Result<&'a str, StoreError> {
    let trimmed = text.trim();
    if trimmed.chars().count() > max {
        Err(StoreError::Conflict(format!(
            "{label} exceeds {max} characters"
        )))
    } else {
        Ok(trimmed)
    }
}

pub(super) fn enforce(is_admin: bool, action: StudioAction, label: &str) -> Result<(), StoreError> {
    let role = if is_admin { Role::Owner } else { Role::Manager };
    if allow_studio_action(role, action) {
        Ok(())
    } else {
        Err(StoreError::Forbidden(format!(
            "Workspace Studio action '{label}' is not allowed for this role"
        )))
    }
}

pub(super) fn catalog_tool(tool_id: &str) -> Result<&'static NonprofitToolSpec, StoreError> {
    statera_core::workspace_studio::NONPROFIT_TOOLS_CATALOG
        .iter()
        .find(|t| t.id == tool_id)
        .ok_or_else(|| StoreError::NotFound(format!("unknown workspace tool '{tool_id}'")))
}

pub(super) fn catalog_pillar(
    pillar_id: &str,
) -> Result<&'static statera_core::workspace_studio::BaselinePillarSpec, StoreError> {
    statera_core::workspace_studio::BEST_PRACTICE_BASELINE
        .iter()
        .find(|p| p.id == pillar_id)
        .ok_or_else(|| StoreError::NotFound(format!("unknown baseline pillar '{pillar_id}'")))
}

pub(super) fn upsert_stamp(list: &mut Vec<ActorStamp>, email: &str, at: &str) {
    if let Some(found) = list
        .iter_mut()
        .find(|s| s.email.eq_ignore_ascii_case(email))
    {
        email.clone_into(&mut found.email);
        at.clone_into(&mut found.at);
    } else {
        list.push(ActorStamp {
            email: email.to_owned(),
            at: at.to_owned(),
        });
    }
}

pub(super) fn effective_status<'a>(
    spec: &'a NonprofitToolSpec,
    state: &'a ToolPersist,
) -> &'a str {
    if state.status_override.trim().is_empty() {
        spec.default_status
    } else {
        state.status_override.as_str()
    }
}

pub(super) fn apply_status_override(state: &mut ToolPersist, raw: &str) -> Result<(), StoreError> {
    let status = raw.trim();
    if status.is_empty() {
        return Ok(());
    }
    if !matches!(
        status,
        "active" | "setting_up" | "ready_to_apply" | "paused"
    ) {
        return Err(StoreError::Conflict(
            "status override must be active, setting_up, ready_to_apply, or paused".to_owned(),
        ));
    }
    status.clone_into(&mut state.status_override);
    Ok(())
}

pub(super) fn load_all_baselines(
    conn: &Connection,
    cid: i64,
) -> Result<HashMap<String, BaselinePersist>, StoreError> {
    let mut stmt = conn.prepare(
        "SELECT pillar_id, status, custom_practice, agreed_by_json, endorsed_by_json, notes_json
         FROM ws_baseline_state WHERE company_id = ?1",
    )?;
    let rows = stmt.query_map(params![cid], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, String>(3)?,
            r.get::<_, String>(4)?,
            r.get::<_, String>(5)?,
        ))
    })?;
    let mut map = HashMap::new();
    for row in rows {
        let (id, status, custom, agreed, endorsed, notes) = row?;
        map.insert(
            id,
            BaselinePersist {
                status,
                custom_practice: custom,
                agreed_by: serde_json::from_str(&agreed)?,
                endorsed_by: serde_json::from_str(&endorsed)?,
                notes: serde_json::from_str(&notes)?,
            },
        );
    }
    Ok(map)
}

pub(super) fn load_baseline(
    conn: &Connection,
    cid: i64,
    pillar_id: &str,
) -> Result<BaselinePersist, StoreError> {
    let row = conn
        .query_row(
            "SELECT status, custom_practice, agreed_by_json, endorsed_by_json, notes_json
             FROM ws_baseline_state WHERE company_id = ?1 AND pillar_id = ?2",
            params![cid, pillar_id],
            |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, String>(4)?,
                ))
            },
        )
        .optional()?;
    let Some((status, custom, agreed, endorsed, notes)) = row else {
        return Ok(BaselinePersist::default());
    };
    Ok(BaselinePersist {
        status,
        custom_practice: custom,
        agreed_by: serde_json::from_str(&agreed)?,
        endorsed_by: serde_json::from_str(&endorsed)?,
        notes: serde_json::from_str(&notes)?,
    })
}

pub(super) fn save_baseline(
    conn: &Connection,
    cid: i64,
    pillar_id: &str,
    row: &BaselinePersist,
    now: &str,
) -> Result<(), StoreError> {
    let agreed = serde_json::to_string(&row.agreed_by)?;
    let endorsed = serde_json::to_string(&row.endorsed_by)?;
    let notes = serde_json::to_string(&row.notes)?;
    conn.execute(
        "INSERT INTO ws_baseline_state
         (company_id, pillar_id, status, custom_practice, agreed_by_json, endorsed_by_json, notes_json, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
         ON CONFLICT(company_id, pillar_id) DO UPDATE SET
            status = excluded.status,
            custom_practice = excluded.custom_practice,
            agreed_by_json = excluded.agreed_by_json,
            endorsed_by_json = excluded.endorsed_by_json,
            notes_json = excluded.notes_json,
            updated_at = excluded.updated_at",
        params![cid, pillar_id, row.status, row.custom_practice, agreed, endorsed, notes, now],
    )?;
    Ok(())
}

pub(super) fn load_all_tools(
    conn: &Connection,
    cid: i64,
) -> Result<HashMap<String, ToolPersist>, StoreError> {
    let mut stmt = conn.prepare(
        "SELECT tool_id, status_override, stewards_json, pending_json
         FROM ws_tool_stewards WHERE company_id = ?1",
    )?;
    let rows = stmt.query_map(params![cid], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, String>(3)?,
        ))
    })?;
    let mut map = HashMap::new();
    for row in rows {
        let (id, status_override, stewards_json, pending_json) = row?;
        map.insert(
            id,
            ToolPersist {
                status_override,
                stewards: serde_json::from_str(&stewards_json)?,
                pending: serde_json::from_str(&pending_json)?,
            },
        );
    }
    Ok(map)
}

pub(super) fn load_tool(
    conn: &Connection,
    cid: i64,
    tool_id: &str,
) -> Result<ToolPersist, StoreError> {
    let row = conn
        .query_row(
            "SELECT status_override, stewards_json, pending_json
             FROM ws_tool_stewards WHERE company_id = ?1 AND tool_id = ?2",
            params![cid, tool_id],
            |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                ))
            },
        )
        .optional()?;
    let Some((status_override, stewards_json, pending_json)) = row else {
        return Ok(ToolPersist::default());
    };
    Ok(ToolPersist {
        status_override,
        stewards: serde_json::from_str(&stewards_json)?,
        pending: serde_json::from_str(&pending_json)?,
    })
}

pub(super) fn save_tool(
    conn: &Connection,
    cid: i64,
    tool_id: &str,
    state: &ToolPersist,
    now: &str,
) -> Result<(), StoreError> {
    let stewards_json = serde_json::to_string(&state.stewards)?;
    let pending_json = serde_json::to_string(&state.pending)?;
    conn.execute(
        "INSERT INTO ws_tool_stewards
         (company_id, tool_id, status_override, stewards_json, pending_json, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)
         ON CONFLICT(company_id, tool_id) DO UPDATE SET
            status_override = excluded.status_override,
            stewards_json = excluded.stewards_json,
            pending_json = excluded.pending_json,
            updated_at = excluded.updated_at",
        params![
            cid,
            tool_id,
            state.status_override,
            stewards_json,
            pending_json,
            now
        ],
    )?;
    Ok(())
}

pub(super) fn mutate_tool<F>(
    db: &mut StateraDb,
    company_id: CompanyId,
    tool_id: &str,
    mutate: F,
) -> Result<(&'static NonprofitToolSpec, ToolPersist), StoreError>
where
    F: FnOnce(&'static NonprofitToolSpec, &mut ToolPersist, &str) -> Result<(), StoreError>,
{
    let spec = catalog_tool(tool_id)?;
    let cid_i = to_i64(company_id)?;
    let now = now_rfc();
    let tx = db
        .conn_mut()
        .transaction_with_behavior(TransactionBehavior::Immediate)?;
    let mut state = load_tool(&tx, cid_i, spec.id)?;
    mutate(spec, &mut state, &now)?;
    save_tool(&tx, cid_i, spec.id, &state, &now)?;
    tx.commit()?;
    Ok((spec, state))
}

pub(super) fn load_snapshot(
    conn: &Connection,
    cid: i64,
) -> Result<Option<(String, String, String)>, StoreError> {
    Ok(conn
        .query_row(
            "SELECT snapshot_json, synced_at, synced_by FROM ws_snapshot_cache WHERE company_id = ?1",
            params![cid],
            |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?)),
        )
        .optional()?)
}
