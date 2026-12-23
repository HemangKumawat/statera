//! Lean-guarded Remote Desk & IP-KVM session launcher and audit end handler.

use chrono::Utc;
use rusqlite::params;
use statera_core::CompanyId;
use statera_core::banking::Role;
use statera_core::remote_desk_kvm::{
    RemoteAccessDecision, RemoteActionKind, StreamProfileSpec, build_remote_launch_uri,
    eval_remote_desk_access, eval_stream_capability_bounds,
};
use statera_pqc::{random_token_hex, sha3_256_hex};

use crate::db::{StateraDb, StoreError, to_i64, to_u64};

use super::{LaunchedRemoteSession, RemoteDeskSessionRow, map_session_row};

impl StateraDb {
    #[expect(clippy::too_many_arguments, reason = "explicit Lean-gated session launch parameters")]
    pub fn launch_remote_desk_session(
        &mut self,
        company_id: CompanyId,
        host_id: u64,
        actor_email: &str,
        actor_role: Role,
        passkey_verified: bool,
        action: RemoteActionKind,
        profile: Option<&StreamProfileSpec>,
        reason: &str,
    ) -> Result<LaunchedRemoteSession, StoreError> {
        let host = self.get_remote_desk_host(company_id, host_id)?;
        let is_admin = matches!(actor_role, Role::Owner | Role::Manager);
        let is_tech_role = matches!(actor_role, Role::Technician | Role::LabTechnician);
        let lease = if is_tech_role {
            let required_scope = if action.is_out_of_band() {
                "diag_ip_kvm_power"
            } else {
                "diag_remote_desk"
            };
            self.find_tech_break_glass_lease(company_id, actor_email, required_scope)?
        } else {
            None
        };
        let (has_lease, grant_id, lease_exp) = match lease {
            Some((gid, exp)) => (true, Some(gid), exp),
            None => (false, None, 0),
        };
        let now_unix = u64::try_from(Utc::now().timestamp()).unwrap_or(0);
        let decision = eval_remote_desk_access(
            passkey_verified,
            host.enabled,
            is_admin,
            has_lease,
            host.supports_out_of_band_kvm,
            action,
            lease_exp,
            now_unix,
        );
        if decision != RemoteAccessDecision::AllowSession {
            return Ok(LaunchedRemoteSession {
                decision,
                session: None,
                launch_uri: None,
                one_time_launch_token: None,
            });
        }

        if let Some(p) = profile
            && !action.is_out_of_band()
            && !eval_stream_capability_bounds(
                p.width,
                p.height,
                p.refresh_hz,
                p.bit_depth,
                p.hdr10_rec2020,
                p.yuv_444,
                host.supports_hdr10,
                host.supports_yuv444,
            )
        {
            return Err(StoreError::Integrity(
                "Requested stream profile violates host capability bounds (HDR10 requires 10-bit & host HDR10; YUV 4:4:4 requires host support; max 7680x4320@240Hz)"
                    .to_owned(),
            ));
        }

        let raw_tok = format!(
            "statera_rdk_{}",
            random_token_hex(16).map_err(|e| StoreError::Integrity(e.to_string()))?
        );
        let tok_hash = sha3_256_hex(raw_tok.as_bytes());
        let profile_json = profile
            .and_then(|p| serde_json::to_string(p).ok())
            .unwrap_or_else(|| "{}".to_owned());
        let now_str = Utc::now().to_rfc3339();
        // Never claim hardware OOB power/KVM execution when no hardware bridge executed; record audit authorization only.
        let init_status = if action.is_out_of_band() { "authorized_audit_only" } else { "session_authorized" };
        let ended_at = if action.is_out_of_band() { &now_str } else { "" };

        let sid = self.run_atomic_tx("remote_desk_launch", |db| {
            db.conn_ref().execute(
                "INSERT INTO remote_desk_sessions
                    (company_id, host_id, actor_email, actor_role, action_kind, passkey_verified,
                     break_glass_grant_id, requested_profile_json, launch_token_sha3, status,
                     reason, started_at, ended_at)
                 VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13)",
                params![
                    to_i64(company_id)?,
                    to_i64(host_id)?,
                    actor_email.trim(),
                    actor_role.as_str(),
                    action.as_str(),
                    i64::from(passkey_verified),
                    grant_id.map(to_i64).transpose()?,
                    profile_json,
                    tok_hash,
                    init_status,
                    reason.trim(),
                    now_str,
                    ended_at
                ],
            )?;
            let sid = to_u64(db.conn_ref().last_insert_rowid())?;
            db.seal_remote_audit(
                "edge.remote.session.launch",
                &format!(
                    "c={company_id}|sid={sid}|host={host_id}|adapter={}|action={}|actor={actor_email}",
                    host.adapter_kind,
                    action.as_str()
                ),
            )?;
            Ok(sid)
        })?;
        let row = self
            .conn_ref()
            .query_row(
                "SELECT id, company_id, host_id, actor_email, actor_role, action_kind, passkey_verified,
                        break_glass_grant_id, requested_profile_json, launch_token_sha3, status, reason,
                        started_at, ended_at
                 FROM remote_desk_sessions WHERE id = ?1",
                params![to_i64(sid)?],
                map_session_row,
            )?;
        let uri = build_remote_launch_uri(&host.adapter_kind, &host.endpoint_address);
        Ok(LaunchedRemoteSession {
            decision,
            session: Some(row),
            launch_uri: Some(uri),
            one_time_launch_token: Some(raw_tok),
        })
    }

    pub fn get_remote_desk_session(
        &self,
        company_id: CompanyId,
        session_id: u64,
    ) -> Result<RemoteDeskSessionRow, StoreError> {
        self.conn_ref()
            .query_row(
                "SELECT id, company_id, host_id, actor_email, actor_role, action_kind, passkey_verified,
                        break_glass_grant_id, requested_profile_json, launch_token_sha3, status, reason,
                        started_at, ended_at
                 FROM remote_desk_sessions WHERE company_id = ?1 AND id = ?2",
                params![to_i64(company_id)?, to_i64(session_id)?],
                map_session_row,
            )
            .map_err(|_| StoreError::NotFound(format!("remote session #{session_id}")))
    }

    pub fn has_any_remote_break_glass_lease(
        &self,
        company_id: CompanyId,
        actor_email: &str,
    ) -> Result<bool, StoreError> {
        let now_u = u64::try_from(Utc::now().timestamp().max(0)).unwrap_or(0);
        let desk_ok = self
            .find_tech_break_glass_lease(company_id, actor_email, "diag_remote_desk")?
            .is_some_and(|(_, exp)| exp > now_u);
        let kvm_ok = self
            .find_tech_break_glass_lease(company_id, actor_email, "diag_ip_kvm_power")?
            .is_some_and(|(_, exp)| exp > now_u);
        Ok(desk_ok || kvm_ok)
    }

    pub fn end_remote_desk_session(
        &mut self,
        company_id: CompanyId,
        session_id: u64,
        actor_email: &str,
    ) -> Result<RemoteDeskSessionRow, StoreError> {
        let now_str = Utc::now().to_rfc3339();
        self.run_atomic_tx("remote_desk_end", |db| {
            let n = db.conn_ref().execute(
                "UPDATE remote_desk_sessions SET status = 'ended', ended_at = ?1
                 WHERE company_id = ?2 AND id = ?3",
                params![now_str, to_i64(company_id)?, to_i64(session_id)?],
            )?;
            if n == 0 {
                return Err(StoreError::NotFound(format!("remote session #{session_id}")));
            }
            db.seal_remote_audit(
                "edge.remote.session.end",
                &format!("c={company_id}|sid={session_id}|actor={actor_email}"),
            )?;
            Ok(())
        })?;
        self.conn_ref()
            .query_row(
                "SELECT id, company_id, host_id, actor_email, actor_role, action_kind, passkey_verified,
                        break_glass_grant_id, requested_profile_json, launch_token_sha3, status, reason,
                        started_at, ended_at
                 FROM remote_desk_sessions WHERE company_id = ?1 AND id = ?2",
                params![to_i64(company_id)?, to_i64(session_id)?],
                map_session_row,
            )
            .map_err(StoreError::from)
    }
}
