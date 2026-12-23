//! Persistence & Lean-guarded launcher for Frontier Edge Ops Remote Desk & Hardware IP-KVM.
//!
//! Enforces `proof/RemoteDeskKvmSafety.lean` (12 theorems, 0 `sorryAx`) at the `SQLite` WAL boundary:
//! - Passkey enrollment/verification required (never password-only)
//! - Non-admin technicians require an active, non-expired break-glass diagnostic grant
//! - Out-of-band ATX power / Virtual ISO / Serial console strictly restricted to hardware IP-KVM
//! - Capability negotiation bounds (`4K/5K2K 240Hz, 10-bit HDR10 Rec.2020, YUV 4:4:4, AV1/HEVC`)
//! - Launch tokens hashed with `SHA3-256`; every launch, power command & end seals `ML-DSA-65` audit.


mod sessions;

use chrono::{DateTime, Utc};
use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};
use statera_core::CompanyId;
use statera_core::remote_desk_kvm::{
    REMOTE_DESK_ADAPTERS, RemoteAccessDecision, RemoteAdapterSpec,
    find_remote_adapter, validate_remote_endpoint,
};

use crate::db::{StateraDb, StoreError, to_i64, to_u64};

#[expect(
    clippy::struct_excessive_bools,
    reason = "explicit SQLite host capability columns"
)]
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RemoteDeskHostRow {
    pub id: u64,
    pub company_id: CompanyId,
    pub venue_name: String,
    pub name: String,
    pub adapter_kind: String,
    pub transport_mode: String,
    pub endpoint_address: String,
    pub tailscale_dns: String,
    pub supports_hdr10: bool,
    pub supports_yuv444: bool,
    pub supports_av1: bool,
    pub supports_virtual_display: bool,
    pub supports_out_of_band_kvm: bool,
    pub max_width: u32,
    pub max_height: u32,
    pub max_refresh_hz: u32,
    pub audio_channels: String,
    pub enabled: bool,
    pub notes: String,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct UpsertRemoteDeskHostInput {
    #[serde(default)]
    pub venue_name: String,
    pub name: String,
    pub adapter_kind: String,
    #[serde(default)]
    pub transport_mode: String,
    pub endpoint_address: String,
    #[serde(default)]
    pub tailscale_dns: String,
    #[serde(default)]
    pub supports_hdr10: Option<bool>,
    #[serde(default)]
    pub supports_yuv444: Option<bool>,
    #[serde(default)]
    pub supports_av1: Option<bool>,
    #[serde(default)]
    pub supports_virtual_display: Option<bool>,
    #[serde(default)]
    pub max_width: Option<u32>,
    #[serde(default)]
    pub max_height: Option<u32>,
    #[serde(default)]
    pub max_refresh_hz: Option<u32>,
    #[serde(default)]
    pub audio_channels: Option<String>,
    #[serde(default)]
    pub enabled: Option<bool>,
    #[serde(default)]
    pub notes: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RemoteDeskSessionRow {
    pub id: u64,
    pub company_id: CompanyId,
    pub host_id: u64,
    pub actor_email: String,
    pub actor_role: String,
    pub action_kind: String,
    pub passkey_verified: bool,
    pub break_glass_grant_id: Option<u64>,
    pub requested_profile_json: String,
    pub launch_token_sha3: String,
    pub status: String,
    pub reason: String,
    pub started_at: String,
    pub ended_at: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct RemoteDeskOverview {
    pub hosts: Vec<RemoteDeskHostRow>,
    pub sessions: Vec<RemoteDeskSessionRow>,
    pub adapters: &'static [RemoteAdapterSpec],
    pub total_hosts: usize,
    pub hdr10_240hz_hosts: usize,
    pub ip_kvm_hosts: usize,
    pub active_sessions: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct LaunchedRemoteSession {
    pub decision: RemoteAccessDecision,
    pub session: Option<RemoteDeskSessionRow>,
    pub launch_uri: Option<String>,
    pub one_time_launch_token: Option<String>,
}

fn map_host_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<RemoteDeskHostRow> {
    Ok(RemoteDeskHostRow {
        id: u64::try_from(r.get::<_, i64>(0)?).unwrap_or(0),
        company_id: u64::try_from(r.get::<_, i64>(1)?).unwrap_or(0),
        venue_name: r.get(2)?,
        name: r.get(3)?,
        adapter_kind: r.get(4)?,
        transport_mode: r.get(5)?,
        endpoint_address: r.get(6)?,
        tailscale_dns: r.get(7)?,
        supports_hdr10: r.get::<_, i64>(8)? != 0,
        supports_yuv444: r.get::<_, i64>(9)? != 0,
        supports_av1: r.get::<_, i64>(10)? != 0,
        supports_virtual_display: r.get::<_, i64>(11)? != 0,
        supports_out_of_band_kvm: r.get::<_, i64>(12)? != 0,
        max_width: u32::try_from(r.get::<_, i64>(13)?).unwrap_or(3840),
        max_height: u32::try_from(r.get::<_, i64>(14)?).unwrap_or(2160),
        max_refresh_hz: u32::try_from(r.get::<_, i64>(15)?).unwrap_or(120),
        audio_channels: r.get(16)?,
        enabled: r.get::<_, i64>(17)? != 0,
        notes: r.get(18)?,
        created_at: r.get(19)?,
        updated_at: r.get(20)?,
    })
}

pub(super) fn map_session_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<RemoteDeskSessionRow> {
    Ok(RemoteDeskSessionRow {
        id: u64::try_from(r.get::<_, i64>(0)?).unwrap_or(0),
        company_id: u64::try_from(r.get::<_, i64>(1)?).unwrap_or(0),
        host_id: u64::try_from(r.get::<_, i64>(2)?).unwrap_or(0),
        actor_email: r.get(3)?,
        actor_role: r.get(4)?,
        action_kind: r.get(5)?,
        passkey_verified: r.get::<_, i64>(6)? != 0,
        break_glass_grant_id: r
            .get::<_, Option<i64>>(7)?
            .and_then(|v| u64::try_from(v).ok()),
        requested_profile_json: r.get(8)?,
        launch_token_sha3: r.get(9)?,
        status: r.get(10)?,
        reason: r.get(11)?,
        started_at: r.get(12)?,
        ended_at: r.get(13)?,
    })
}

impl StateraDb {
    pub(super) fn seal_remote_audit(&mut self, event: &str, payload: &str) -> Result<(), StoreError> {
        let signer = self.audit_signer()?;
        let tx = self.conn_mut().savepoint()?;
        signer.append_tx(&tx, event, payload.as_bytes())?;
        tx.commit()?;
        Ok(())
    }

    pub fn user_has_enrolled_passkey(&self, user_email: &str) -> Result<bool, StoreError> {
        let count: i64 = self.conn_ref().query_row(
            "SELECT COUNT(*) FROM passkey_credentials WHERE lower(user_email) = lower(?1) AND revoked = 0",
            params![user_email.trim()],
            |r| r.get(0),
        )?;
        Ok(count > 0)
    }

    pub(super) fn find_tech_break_glass_lease(
        &self,
        company_id: CompanyId,
        user_email: &str,
        required_scope: &str,
    ) -> Result<Option<(u64, u64)>, StoreError> {
        let mut stmt = self.conn_ref().prepare(
            "SELECT id, scopes_json, valid_from_utc, valid_until_utc
             FROM diagnostic_access_grants
             WHERE company_id = ?1 AND lower(grantee_email) = lower(?2) AND revoked = 0
             ORDER BY id DESC LIMIT 50",
        )?;
        let rows: Vec<(i64, String, String, String)> = stmt
            .query_map(params![to_i64(company_id)?, user_email.trim()], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
            })?
            .collect::<Result<Vec<_>, _>>()?;
        let now_unix = u64::try_from(Utc::now().timestamp().max(0)).unwrap_or(0);
        let mut fallback_scoped: Option<(u64, u64)> = None;
        for (gid, scopes_json, from_str, until_str) in rows {
            let scopes: Vec<String> = serde_json::from_str(&scopes_json).unwrap_or_default();
            if !scopes.iter().any(|s| s.eq_ignore_ascii_case(required_scope)) {
                continue;
            }
            let from_unix = DateTime::parse_from_rfc3339(&from_str)
                .map_or(0, |dt| u64::try_from(dt.timestamp().max(0)).unwrap_or(0));
            let exp_unix = DateTime::parse_from_rfc3339(&until_str)
                .map_or(0, |dt| u64::try_from(dt.timestamp().max(0)).unwrap_or(0));
            let pair = (u64::try_from(gid).unwrap_or(0), exp_unix);
            if from_unix <= now_unix && now_unix < exp_unix {
                return Ok(Some(pair));
            }
            if now_unix >= exp_unix && fallback_scoped.is_none() {
                fallback_scoped = Some(pair);
            }
        }
        Ok(fallback_scoped)
    }

    pub fn get_remote_desk_host_by_name(
        &self,
        company_id: CompanyId,
        name: &str,
    ) -> Result<Option<RemoteDeskHostRow>, StoreError> {
        self.conn_ref()
            .query_row(
                "SELECT id, company_id, venue_name, name, adapter_kind, transport_mode, endpoint_address,
                        tailscale_dns, supports_hdr10, supports_yuv444, supports_av1, supports_virtual_display,
                        supports_out_of_band_kvm, max_width, max_height, max_refresh_hz, audio_channels,
                        enabled, notes, created_at, updated_at
                 FROM remote_desk_hosts WHERE company_id = ?1 AND name = ?2",
                params![to_i64(company_id)?, name.trim()],
                map_host_row,
            )
            .optional()
            .map_err(StoreError::from)
    }

    pub fn remote_desk_overview(&self, company_id: CompanyId) -> Result<RemoteDeskOverview, StoreError> {
        let mut h_stmt = self.conn_ref().prepare(
            "SELECT id, company_id, venue_name, name, adapter_kind, transport_mode, endpoint_address,
                    tailscale_dns, supports_hdr10, supports_yuv444, supports_av1, supports_virtual_display,
                    supports_out_of_band_kvm, max_width, max_height, max_refresh_hz, audio_channels,
                    enabled, notes, created_at, updated_at
             FROM remote_desk_hosts WHERE company_id = ?1 ORDER BY id DESC LIMIT 200",
        )?;
        let hosts = h_stmt
            .query_map(params![to_i64(company_id)?], map_host_row)?
            .collect::<Result<Vec<_>, _>>()?;

        let mut s_stmt = self.conn_ref().prepare(
            "SELECT id, company_id, host_id, actor_email, actor_role, action_kind, passkey_verified,
                    break_glass_grant_id, requested_profile_json, launch_token_sha3, status, reason,
                    started_at, ended_at
             FROM remote_desk_sessions WHERE company_id = ?1 ORDER BY id DESC LIMIT 100",
        )?;
        let sessions = s_stmt
            .query_map(params![to_i64(company_id)?], map_session_row)?
            .collect::<Result<Vec<_>, _>>()?;

        let total_hosts = hosts.len();
        let hdr10_240hz_hosts = hosts
            .iter()
            .filter(|h| h.supports_hdr10 && h.max_refresh_hz >= 120)
            .count();
        let ip_kvm_hosts = hosts.iter().filter(|h| h.supports_out_of_band_kvm).count();
        let active_sessions = sessions
            .iter()
            .filter(|s| s.status == "active" || s.status == "session_authorized")
            .count();

        Ok(RemoteDeskOverview {
            hosts,
            sessions,
            adapters: REMOTE_DESK_ADAPTERS,
            total_hosts,
            hdr10_240hz_hosts,
            ip_kvm_hosts,
            active_sessions,
        })
    }

    pub fn get_remote_desk_host(
        &self,
        company_id: CompanyId,
        host_id: u64,
    ) -> Result<RemoteDeskHostRow, StoreError> {
        self.conn_ref()
            .query_row(
                "SELECT id, company_id, venue_name, name, adapter_kind, transport_mode, endpoint_address,
                        tailscale_dns, supports_hdr10, supports_yuv444, supports_av1, supports_virtual_display,
                        supports_out_of_band_kvm, max_width, max_height, max_refresh_hz, audio_channels,
                        enabled, notes, created_at, updated_at
                 FROM remote_desk_hosts WHERE company_id = ?1 AND id = ?2",
                params![to_i64(company_id)?, to_i64(host_id)?],
                map_host_row,
            )
            .optional()?
            .ok_or_else(|| StoreError::NotFound(format!("remote desk host #{host_id}")))
    }

    pub fn upsert_remote_desk_host(
        &mut self,
        company_id: CompanyId,
        actor_email: &str,
        inp: &UpsertRemoteDeskHostInput,
    ) -> Result<RemoteDeskHostRow, StoreError> {
        let name = inp.name.trim();
        if name.is_empty() || name.len() > 120 || name.chars().any(char::is_control) {
            return Err(StoreError::Integrity("Host name must be 1..120 single-line printable characters".to_owned()));
        }
        let spec = find_remote_adapter(&inp.adapter_kind).ok_or_else(|| {
            StoreError::Integrity(format!("Unsupported adapter_kind '{}'", inp.adapter_kind))
        })?;
        let endpoint = validate_remote_endpoint(&inp.endpoint_address)
            .map_err(StoreError::Integrity)?;
        let venue = if inp.venue_name.trim().is_empty() {
            "Main Site"
        } else {
            inp.venue_name.trim()
        };
        let transport = if inp.transport_mode.trim().is_empty() {
            "tailscale_p2p"
        } else {
            inp.transport_mode.trim()
        };
        let hdr = inp.supports_hdr10.unwrap_or(spec.supports_hdr10);
        let yuv = inp.supports_yuv444.unwrap_or(spec.supports_yuv444);
        let av1 = inp.supports_av1.unwrap_or(spec.supports_av1);
        let vdd = inp
            .supports_virtual_display
            .unwrap_or(spec.supports_virtual_display);
        let oob = spec.supports_out_of_band_kvm;
        let max_w = inp.max_width.unwrap_or(if oob { 1920 } else { 3840 }).clamp(640, 7680);
        let max_h = inp.max_height.unwrap_or(if oob { 1080 } else { 2160 }).clamp(480, 4320);
        let max_hz = inp.max_refresh_hz.unwrap_or(spec.max_refresh_hz).clamp(30, 240);
        let audio = inp
            .audio_channels
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(spec.audio_channels);
        let enabled = inp.enabled.unwrap_or(true);
        let now = Utc::now().to_rfc3339();

        let host_id = self.run_atomic_tx("remote_desk_upsert_host", |db| {
            db.conn_ref().execute(
                "INSERT INTO remote_desk_hosts
                    (company_id, venue_name, name, adapter_kind, transport_mode, endpoint_address,
                     tailscale_dns, supports_hdr10, supports_yuv444, supports_av1, supports_virtual_display,
                     supports_out_of_band_kvm, max_width, max_height, max_refresh_hz, audio_channels,
                     enabled, notes, created_at, updated_at)
                 VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18,?19,?19)
                 ON CONFLICT(company_id, name) DO UPDATE SET
                     venue_name = excluded.venue_name,
                     adapter_kind = excluded.adapter_kind,
                     transport_mode = excluded.transport_mode,
                     endpoint_address = excluded.endpoint_address,
                     tailscale_dns = excluded.tailscale_dns,
                     supports_hdr10 = excluded.supports_hdr10,
                     supports_yuv444 = excluded.supports_yuv444,
                     supports_av1 = excluded.supports_av1,
                     supports_virtual_display = excluded.supports_virtual_display,
                     supports_out_of_band_kvm = excluded.supports_out_of_band_kvm,
                     max_width = excluded.max_width,
                     max_height = excluded.max_height,
                     max_refresh_hz = excluded.max_refresh_hz,
                     audio_channels = excluded.audio_channels,
                     enabled = excluded.enabled,
                     notes = excluded.notes,
                     updated_at = excluded.updated_at",
                params![
                    to_i64(company_id)?,
                    venue,
                    name,
                    spec.slug,
                    transport,
                    endpoint,
                    inp.tailscale_dns.trim(),
                    i64::from(hdr),
                    i64::from(yuv),
                    i64::from(av1),
                    i64::from(vdd),
                    i64::from(oob),
                    i64::from(max_w),
                    i64::from(max_h),
                    i64::from(max_hz),
                    audio,
                    i64::from(enabled),
                    inp.notes.trim(),
                    now
                ],
            )?;
            let id: i64 = db.conn_ref().query_row(
                "SELECT id FROM remote_desk_hosts WHERE company_id = ?1 AND name = ?2",
                params![to_i64(company_id)?, name],
                |r| r.get(0),
            )?;
            let host_id = to_u64(id)?;
            db.seal_remote_audit(
                "edge.remote.host.upsert",
                &format!("c={company_id}|host={host_id}|adapter={}|oob={oob}|actor={actor_email}", spec.slug),
            )?;
            Ok(host_id)
        })?;
        self.get_remote_desk_host(company_id, host_id)
    }

}
