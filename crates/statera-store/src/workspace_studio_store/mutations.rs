//! Baseline reactions, steward enrollment, admin decisions, and snapshot sync.

use serde_json::{Value, json};
use statera_core::CompanyId;
use statera_core::google_sso::StudioAction;
use statera_core::workspace_studio::PendingStewardRequest;

use super::overview::pillar_value;
use super::persist::{
    NoteEntry, ToolPersist, apply_status_override, bounded, catalog_pillar, effective_status,
    enforce, load_baseline, mutate_tool, normalize_email, now_rfc, save_baseline, upsert_stamp,
};
use super::view::tool_json;
use crate::db::{StateraDb, StoreError, to_i64};

#[derive(Debug)]
pub struct WsBaselineReaction<'a> {
    pub pillar_id: &'a str,
    pub actor_email: &'a str,
    pub action: &'a str,
    pub custom_practice: &'a str,
    pub note: &'a str,
}

#[derive(Debug)]
pub struct WsEnrollSteward<'a> {
    pub tool_id: &'a str,
    pub applicant_name: &'a str,
    pub applicant_email: &'a str,
    pub role_title: &'a str,
    pub note: &'a str,
}

#[derive(Debug)]
pub struct WsDecideSteward<'a> {
    pub tool_id: &'a str,
    pub applicant_email: &'a str,
    pub decision: &'a str,
    pub admin_email: &'a str,
}

#[derive(Debug)]
pub struct WsAssignSteward<'a> {
    pub tool_id: &'a str,
    pub name: &'a str,
    pub email: &'a str,
    pub role_title: &'a str,
    pub status_override: &'a str,
    pub admin_email: &'a str,
}

#[derive(Clone, Copy)]
enum BaselineAct {
    Endorse,
    Agree,
    Refine,
}

impl StateraDb {
    pub fn ws_react_baseline(
        &mut self,
        company_id: CompanyId,
        is_admin: bool,
        reaction: &WsBaselineReaction<'_>,
    ) -> Result<Value, StoreError> {
        let act = match reaction.action {
            "endorse" => BaselineAct::Endorse,
            "agree" => BaselineAct::Agree,
            "refine" => BaselineAct::Refine,
            _ => {
                return Err(StoreError::Conflict(
                    "baseline action must be endorse, agree, or refine".to_owned(),
                ));
            }
        };
        let studio = match act {
            BaselineAct::Endorse => StudioAction::EndorseBaseline,
            BaselineAct::Agree => StudioAction::AgreeBaseline,
            BaselineAct::Refine => StudioAction::RefineBaseline,
        };
        enforce(is_admin, studio, reaction.action)?;
        let spec = catalog_pillar(reaction.pillar_id)?;
        let email = normalize_email(reaction.actor_email)?;
        let note = bounded(reaction.note, 4_000, "note")?;
        let custom = bounded(reaction.custom_practice, 8_000, "custom practice")?;
        if matches!(act, BaselineAct::Refine) && custom.is_empty() {
            return Err(StoreError::Conflict(
                "refine requires a non-empty custom practice".to_owned(),
            ));
        }
        let cid_i = to_i64(company_id)?;
        let now = now_rfc();
        let tx = self
            .conn_mut()
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let mut row = load_baseline(&tx, cid_i, spec.id)?;
        match act {
            BaselineAct::Endorse => {
                if !matches!(row.status.as_str(), "agreed" | "refined") {
                    "endorsed".clone_into(&mut row.status);
                }
                upsert_stamp(&mut row.endorsed_by, &email, &now);
            }
            BaselineAct::Agree => {
                "agreed".clone_into(&mut row.status);
                upsert_stamp(&mut row.agreed_by, &email, &now);
            }
            BaselineAct::Refine => {
                "refined".clone_into(&mut row.status);
                custom.clone_into(&mut row.custom_practice);
            }
        }
        row.notes.push(NoteEntry {
            email,
            action: reaction.action.to_owned(),
            note: note.to_owned(),
            at: now.clone(),
        });
        save_baseline(&tx, cid_i, spec.id, &row, &now)?;
        tx.commit()?;
        Ok(json!({ "pillar": pillar_value(spec, &row) }))
    }

    pub fn ws_enroll_steward(
        &mut self,
        company_id: CompanyId,
        is_admin: bool,
        input: &WsEnrollSteward<'_>,
    ) -> Result<Value, StoreError> {
        enforce(is_admin, StudioAction::EnrollSteward, "enroll")?;
        let name = bounded(input.applicant_name, 200, "applicant name")?;
        if name.is_empty() {
            return Err(StoreError::Conflict(
                "applicant name is required".to_owned(),
            ));
        }
        let email = normalize_email(input.applicant_email)?;
        let note = bounded(input.note, 4_000, "note")?;
        let role_in = bounded(input.role_title, 200, "role title")?;
        let (spec, state) = mutate_tool(self, company_id, input.tool_id, |spec, state, now| {
            if state
                .stewards
                .iter()
                .any(|s| s.email.eq_ignore_ascii_case(&email))
            {
                return Err(StoreError::Conflict(
                    "this email is already a steward for the tool".to_owned(),
                ));
            }
            let role = if role_in.is_empty() {
                spec.steward_scope_hint.to_owned()
            } else {
                role_in.to_owned()
            };
            if let Some(existing) = state
                .pending
                .iter_mut()
                .find(|p| p.email.eq_ignore_ascii_case(&email))
            {
                name.clone_into(&mut existing.name);
                existing.role_title = role;
                note.clone_into(&mut existing.note);
                now.clone_into(&mut existing.requested_at);
            } else {
                state.pending.push(PendingStewardRequest {
                    name: name.to_owned(),
                    email,
                    role_title: role,
                    note: note.to_owned(),
                    requested_at: now.to_owned(),
                });
            }
            Ok(())
        })?;
        tool_json(spec, &state).map(|tool| json!({ "tool": tool }))
    }

    pub fn ws_decide_steward(
        &mut self,
        company_id: CompanyId,
        is_admin: bool,
        input: &WsDecideSteward<'_>,
    ) -> Result<Value, StoreError> {
        enforce(is_admin, StudioAction::ApproveSteward, "decide")?;
        let email = normalize_email(input.applicant_email)?;
        let admin = normalize_email(input.admin_email)?;
        let decision = input.decision.trim().to_ascii_lowercase();
        if !matches!(decision.as_str(), "approve" | "decline") {
            return Err(StoreError::Conflict(
                "decision must be approve or decline".to_owned(),
            ));
        }
        let (spec, state) = mutate_tool(self, company_id, input.tool_id, |spec, state, now| {
            let Some(idx) = state
                .pending
                .iter()
                .position(|p| p.email.eq_ignore_ascii_case(&email))
            else {
                return Err(StoreError::NotFound(format!(
                    "no pending steward request for {email}"
                )));
            };
            if decision == "decline" {
                state.pending.remove(idx);
                return Ok(());
            }
            let req = state.pending.remove(idx);
            upsert_approved(state, &email, &req.name, &req.role_title, &admin, now);
            let promote = effective_status(spec, state) == "ready_to_apply";
            if promote {
                "active".clone_into(&mut state.status_override);
            }
            Ok(())
        })?;
        tool_json(spec, &state).map(|tool| json!({ "tool": tool }))
    }

    pub fn ws_assign_steward(
        &mut self,
        company_id: CompanyId,
        is_admin: bool,
        input: &WsAssignSteward<'_>,
    ) -> Result<Value, StoreError> {
        enforce(is_admin, StudioAction::AssignSteward, "assign")?;
        let name = bounded(input.name, 200, "steward name")?;
        if name.is_empty() {
            return Err(StoreError::Conflict("steward name is required".to_owned()));
        }
        let email = normalize_email(input.email)?;
        let admin = normalize_email(input.admin_email)?;
        let role_in = bounded(input.role_title, 200, "role title")?;
        let (spec, state) = mutate_tool(self, company_id, input.tool_id, |spec, state, now| {
            let role = if role_in.is_empty() {
                spec.steward_scope_hint.to_owned()
            } else {
                role_in.to_owned()
            };
            state
                .pending
                .retain(|p| !p.email.eq_ignore_ascii_case(&email));
            upsert_approved(state, &email, name, &role, &admin, now);
            apply_status_override(state, input.status_override)?;
            Ok(())
        })?;
        tool_json(spec, &state).map(|tool| json!({ "tool": tool }))
    }

    pub fn ws_sync_snapshot(
        &mut self,
        company_id: CompanyId,
        snapshot: &Value,
        admin_email: &str,
        is_admin: bool,
    ) -> Result<Value, StoreError> {
        enforce(is_admin, StudioAction::ViewQuietHygiene, "sync_snapshot")?;
        if snapshot.is_null() {
            return Err(StoreError::Conflict("snapshot JSON is required".to_owned()));
        }
        let raw = serde_json::to_string(snapshot)?;
        if raw.len() > 1_048_576 {
            return Err(StoreError::Conflict("snapshot exceeds 1 MB".to_owned()));
        }
        let admin = normalize_email(admin_email)?;
        let cid_i = to_i64(company_id)?;
        let now = now_rfc();
        self.conn_mut().execute(
            "INSERT INTO ws_snapshot_cache (company_id, snapshot_json, synced_at, synced_by)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(company_id) DO UPDATE SET
                snapshot_json = excluded.snapshot_json,
                synced_at = excluded.synced_at,
                synced_by = excluded.synced_by",
            rusqlite::params![cid_i, raw, now, admin],
        )?;
        Ok(json!({
            "snapshot": snapshot,
            "snapshot_synced_at": now,
            "snapshot_synced_by": admin,
        }))
    }
}

fn upsert_approved(
    state: &mut ToolPersist,
    email: &str,
    name: &str,
    role: &str,
    admin: &str,
    now: &str,
) {
    if let Some(slot) = state
        .stewards
        .iter_mut()
        .find(|s| s.email.eq_ignore_ascii_case(email))
    {
        name.clone_into(&mut slot.name);
        email.clone_into(&mut slot.email);
        role.clone_into(&mut slot.role_title);
        admin.clone_into(&mut slot.approved_by);
        now.clone_into(&mut slot.approved_at);
    } else {
        state
            .stewards
            .push(statera_core::workspace_studio::StewardEntry {
                name: name.to_owned(),
                email: email.to_owned(),
                role_title: role.to_owned(),
                approved_by: admin.to_owned(),
                approved_at: now.to_owned(),
            });
    }
}
