//! Read models: baseline + catalog merge, steward hints, snapshot privacy, drive guide.

use serde_json::{Value, json};
use statera_core::CompanyId;
use statera_core::workspace_studio::{
    BEST_PRACTICE_BASELINE, NONPROFIT_TOOLS_CATALOG, render_volunteer_drive_guide_markdown,
};

use super::persist::{BaselinePersist, load_all_baselines, load_all_tools, load_snapshot};
use super::view::{privacy_scrub, resolve_view, strip_quiet_hygiene, tool_json};
use crate::db::{StateraDb, StoreError, to_i64};

pub(super) fn pillar_value(
    spec: &statera_core::workspace_studio::BaselinePillarSpec,
    row: &BaselinePersist,
) -> Value {
    let practice = if row.custom_practice.trim().is_empty() {
        spec.agreed_practice
    } else {
        row.custom_practice.as_str()
    };
    let status = if row.status.is_empty() {
        "open"
    } else {
        row.status.as_str()
    };
    json!({
        "id": spec.id,
        "order": spec.order,
        "title": spec.title,
        "tagline": spec.tagline,
        "agreed_practice": practice,
        "catalog_practice": spec.agreed_practice,
        "custom_practice": row.custom_practice,
        "why_people_love_it": spec.why_people_love_it,
        "tools": spec.tools,
        "status": status,
        "agreed_by": row.agreed_by,
        "endorsed_by": row.endorsed_by,
        "notes": row.notes,
    })
}

impl StateraDb {
    /// Six baseline pillars and all 28 catalog tools, merged with company state.
    ///
    /// `quiet_hygiene` is removed from the snapshot unless `is_admin`.
    /// `privacy` blanks personal email fields in the returned JSON.
    pub fn ws_get_overview(
        &self,
        company_id: CompanyId,
        is_admin: bool,
        privacy: bool,
    ) -> Result<Value, StoreError> {
        let cid_i = to_i64(company_id)?;
        let conn = self.conn_ref();
        let baselines = load_all_baselines(conn, cid_i)?;
        let tool_rows = load_all_tools(conn, cid_i)?;
        let mut pillars = Vec::with_capacity(BEST_PRACTICE_BASELINE.len());
        for spec in BEST_PRACTICE_BASELINE {
            let row = baselines.get(spec.id).cloned().unwrap_or_default();
            pillars.push(pillar_value(spec, &row));
        }
        let mut tools = Vec::with_capacity(NONPROFIT_TOOLS_CATALOG.len());
        let mut pending_steward_count = 0_usize;
        for spec in NONPROFIT_TOOLS_CATALOG {
            let state = tool_rows.get(spec.id).cloned().unwrap_or_default();
            pending_steward_count += state.pending.len();
            tools.push(tool_json(spec, &state)?);
        }
        let (snapshot, synced_at, synced_by) = match load_snapshot(conn, cid_i)? {
            None => (Value::Null, Value::Null, Value::Null),
            Some((raw, at, by)) => {
                let mut data: Value = serde_json::from_str(&raw)?;
                if !is_admin {
                    strip_quiet_hygiene(&mut data);
                }
                (data, Value::String(at), Value::String(by))
            }
        };
        let mut body = json!({
            "pillars": pillars,
            "tools": tools,
            "snapshot": snapshot,
            "snapshot_synced_at": synced_at,
            "snapshot_synced_by": synced_by,
            "pending_steward_count": pending_steward_count,
            "is_admin": is_admin,
        });
        if privacy {
            privacy_scrub(&mut body);
        }
        Ok(body)
    }

    /// Markdown volunteer drive guide. `privacy` hides steward email addresses.
    pub fn ws_render_drive_guide(
        &self,
        company_id: CompanyId,
        privacy: bool,
    ) -> Result<String, StoreError> {
        let cid_i = to_i64(company_id)?;
        let rows = load_all_tools(self.conn_ref(), cid_i)?;
        let mut tools = Vec::with_capacity(NONPROFIT_TOOLS_CATALOG.len());
        for spec in NONPROFIT_TOOLS_CATALOG {
            let state = rows.get(spec.id).cloned().unwrap_or_default();
            tools.push(resolve_view(spec, &state).0);
        }
        Ok(render_volunteer_drive_guide_markdown(&tools, privacy))
    }
}
