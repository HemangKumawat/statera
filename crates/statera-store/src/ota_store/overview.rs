//! Read-side overview & row types for Phase 20 (`v0.8.0`) PQC-signed OTA Engine.

use chrono::{DateTime, Timelike, Utc};
use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};
use statera_core::ota_update::{OtaChannel, ReleaseSeverity};

use crate::db::{StateraDb, StoreError, to_i64, to_u64};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OtaPolicyRow {
    pub company_id: u64,
    pub channel: OtaChannel,
    pub auto_apply_security: bool,
    pub auto_apply_kev_immediately: bool,
    pub maintenance_window_start: String,
    pub maintenance_window_end: String,
    pub update_hold: bool,
    pub hold_reason: String,
    pub rollout_ring: u64,
    pub health_watchdog_sec: i64,
    pub release_feed_url: String,
    pub pinned_pubkey_hex: String,
    pub current_version: String,
    pub current_seq: u64,
    pub active_slot: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OtaReleaseRow {
    pub id: i64,
    pub version: String,
    pub release_seq: u64,
    pub channel: OtaChannel,
    pub severity: ReleaseSeverity,
    pub cves_fixed: Vec<String>,
    pub upstream_patches: Vec<String>,
    pub amd64_sha3_256: String,
    pub arm64_sha3_256: String,
    pub container_digest: String,
    pub schema_reversible: bool,
    pub expires_utc: String,
    pub ml_dsa_65_sig_hex: String,
    pub sig_verified: bool,
    pub state: String,
    pub notes: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OtaFleetNodeRow {
    pub id: i64,
    pub node_name: String,
    pub place_kind: String,
    pub rollout_ring: u64,
    pub current_version: String,
    pub current_seq: u64,
    pub active_slot: String,
    pub health_status: String,
    pub canary_soak_hours: i64,
    pub canary_soak_passed: bool,
    pub last_heartbeat_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OtaHistoryRow {
    pub id: i64,
    pub release_id: i64,
    pub version: String,
    pub action: String,
    pub decision: String,
    pub from_slot: String,
    pub to_slot: String,
    pub backup_snapshot_path: String,
    pub actor_email: String,
    pub entry_sha3_256: String,
    pub notes: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OtaOverview {
    pub policy: OtaPolicyRow,
    pub releases: Vec<OtaReleaseRow>,
    pub fleet_nodes: Vec<OtaFleetNodeRow>,
    pub history: Vec<OtaHistoryRow>,
    pub open_pos_checks: i64,
    pub service_idle: bool,
    pub in_maintenance_window: bool,
    pub running_binary_version: String,
    pub canary_ring_soaked: bool,
}

pub(crate) fn parse_unix(raw: &str) -> u64 {
    DateTime::parse_from_rfc3339(raw)
        .ok()
        .and_then(|dt| u64::try_from(dt.timestamp().max(0)).ok())
        .unwrap_or(0)
}

pub(crate) fn now_unix() -> u64 {
    u64::try_from(Utc::now().timestamp().max(0)).unwrap_or(0)
}

fn parse_hhmm_minutes(hhmm: &str) -> Option<u32> {
    let (h, m) = hhmm.trim().split_once(':')?;
    let hh: u32 = h.parse().ok()?;
    let mm: u32 = m.parse().ok()?;
    if hh < 24 && mm < 60 { Some(hh * 60 + mm) } else { None }
}

pub(crate) fn is_in_maintenance_window(start_hhmm: &str, end_hhmm: &str) -> bool {
    let (Some(s), Some(e)) = (parse_hhmm_minutes(start_hhmm), parse_hhmm_minutes(end_hhmm)) else {
        return false;
    };
    let now = Utc::now();
    let cur = now.hour() * 60 + now.minute();
    if s <= e {
        cur >= s && cur <= e
    } else {
        cur >= s || cur <= e
    }
}

impl StateraDb {
    pub fn get_ota_policy(&self, company_id: u64) -> Result<OtaPolicyRow, StoreError> {
        let cid = to_i64(company_id)?;
        let maybe = self.conn.query_row(
            "SELECT company_id, channel, auto_apply_security, auto_apply_kev_immediately,
                    maintenance_window_start, maintenance_window_end, update_hold, hold_reason,
                    rollout_ring, health_watchdog_sec, release_feed_url, pinned_pubkey_hex,
                    current_version, current_seq, active_slot, updated_at
             FROM ota_policy WHERE company_id = ?1",
            params![cid],
            |r| {
                let ch_s: String = r.get(1)?;
                let raw_seq: i64 = r.get(13)?;
                let seq = u64::try_from(raw_seq).map_err(|_| {
                    rusqlite::Error::IntegralValueOutOfRange(13, raw_seq)
                })?;
                Ok(OtaPolicyRow {
                    company_id: to_u64(r.get::<_, i64>(0)?).unwrap_or(company_id),
                    channel: OtaChannel::parse(&ch_s).unwrap_or(OtaChannel::SecurityOnly),
                    auto_apply_security: r.get::<_, i32>(2)? != 0,
                    auto_apply_kev_immediately: r.get::<_, i32>(3)? != 0,
                    maintenance_window_start: r.get(4)?,
                    maintenance_window_end: r.get(5)?,
                    update_hold: r.get::<_, i32>(6)? != 0,
                    hold_reason: r.get(7)?,
                    rollout_ring: to_u64(r.get::<_, i64>(8)?).unwrap_or(1),
                    health_watchdog_sec: r.get(9)?,
                    release_feed_url: r.get(10)?,
                    pinned_pubkey_hex: r.get(11)?,
                    current_version: r.get(12)?,
                    current_seq: seq,
                    active_slot: r.get(14)?,
                    updated_at: r.get(15)?,
                })
            },
        );
        // Host-wide TUF anti-rollback floor & active slot across ALL companies sharing this host binary.
        let host_state: Option<(i64, String, String)> = self.conn.query_row(
            "SELECT current_seq, current_version, active_slot FROM ota_policy ORDER BY current_seq DESC, updated_at DESC LIMIT 1",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        ).optional()?;
        let compiled_seq = statera_core::ota_update::compiled_release_seq();
        let compiled_ver = statera_core::ota_update::compiled_release_version();
        let host_seq_u = host_state.as_ref().and_then(|(s, _, _)| u64::try_from(*s).ok());
        let host_max_seq = host_seq_u.unwrap_or(compiled_seq).max(compiled_seq);
        match maybe {
            Ok(mut row) => {
                if host_max_seq > row.current_seq {
                    row.current_seq = host_max_seq;
                    if let Some((hs, ver, slot)) = host_state {
                        row.active_slot = slot;
                        row.current_version = if u64::try_from(hs).is_ok_and(|s| s >= compiled_seq) { ver } else { compiled_ver.to_owned() };
                    } else {
                        compiled_ver.clone_into(&mut row.current_version);
                    }
                } else if row.current_seq == compiled_seq && row.current_version.starts_with("prev-before-") {
                    compiled_ver.clone_into(&mut row.current_version);
                }
                return Ok(row);
            }
            Err(rusqlite::Error::QueryReturnedNoRows) => {}
            Err(e) => return Err(StoreError::from(e)),
        }
        let pk = statera_pqc::PINNED_RELEASE_PUBKEY_HEX.trim().to_owned();
        let (cur_ver, cur_slot) = host_state.map_or_else(
            || (compiled_ver.to_owned(), "slot_a".to_owned()),
            |(hs, v, s)| (if u64::try_from(hs).is_ok_and(|x| x >= compiled_seq) { v } else { compiled_ver.to_owned() }, s),
        );
        Ok(OtaPolicyRow {
            company_id,
            channel: OtaChannel::SecurityOnly,
            auto_apply_security: true,
            auto_apply_kev_immediately: false,
            maintenance_window_start: "03:00".to_owned(),
            maintenance_window_end: "05:00".to_owned(),
            update_hold: false,
            hold_reason: String::new(),
            rollout_ring: 1,
            health_watchdog_sec: 60,
            release_feed_url: statera_core::ota_update::default_ota_feed_url(),
            pinned_pubkey_hex: pk,
            current_version: cur_ver,
            current_seq: host_max_seq,
            active_slot: cur_slot,
            updated_at: Utc::now().to_rfc3339(),
        })
    }

    pub fn ota_overview(&self, company_id: u64) -> Result<OtaOverview, StoreError> {
        let cid = to_i64(company_id)?;
        let policy = self.get_ota_policy(company_id)?;
        let releases: Vec<OtaReleaseRow> = self.conn.prepare(
            "SELECT id, version, release_seq, channel, severity, cves_fixed_json, upstream_patches_json,
                    amd64_sha3_256, arm64_sha3_256, container_digest, schema_reversible, expires_utc,
                    ml_dsa_65_sig_hex, sig_verified, state, notes, created_at
             FROM ota_releases WHERE company_id = ?1 ORDER BY release_seq DESC LIMIT 30",
        )?.query_map(params![cid], |r| {
            let ch_s: String = r.get(3)?;
            let sev_s: String = r.get(4)?;
            let cves_j: String = r.get(5)?;
            let up_j: String = r.get(6)?;
            let channel = OtaChannel::parse(&ch_s).ok_or_else(|| {
                let err = std::io::Error::new(std::io::ErrorKind::InvalidData, format!("corrupt ota channel '{ch_s}'"));
                rusqlite::Error::FromSqlConversionFailure(3, rusqlite::types::Type::Text, Box::new(err))
            })?;
            let severity = ReleaseSeverity::parse(&sev_s).ok_or_else(|| {
                let err = std::io::Error::new(std::io::ErrorKind::InvalidData, format!("corrupt ota severity '{sev_s}'"));
                rusqlite::Error::FromSqlConversionFailure(4, rusqlite::types::Type::Text, Box::new(err))
            })?;
            let cves_fixed: Vec<String> = serde_json::from_str(&cves_j).map_err(|e| {
                rusqlite::Error::FromSqlConversionFailure(5, rusqlite::types::Type::Text, Box::new(e))
            })?;
            let upstream_patches: Vec<String> = serde_json::from_str(&up_j).map_err(|e| {
                rusqlite::Error::FromSqlConversionFailure(6, rusqlite::types::Type::Text, Box::new(e))
            })?;
            Ok(OtaReleaseRow {
                id: r.get(0)?,
                version: r.get(1)?,
                release_seq: to_u64(r.get::<_, i64>(2)?).unwrap_or(0),
                channel,
                severity,
                cves_fixed,
                upstream_patches,
                amd64_sha3_256: r.get(7)?,
                arm64_sha3_256: r.get(8)?,
                container_digest: r.get(9)?,
                schema_reversible: r.get::<_, i32>(10)? != 0,
                expires_utc: r.get(11)?,
                ml_dsa_65_sig_hex: r.get(12)?,
                sig_verified: r.get::<_, i32>(13)? != 0,
                state: r.get(14)?,
                notes: r.get(15)?,
                created_at: r.get(16)?,
            })
        })?.collect::<Result<Vec<_>, _>>()?;

        let fleet_nodes: Vec<OtaFleetNodeRow> = self.conn.prepare(
            "SELECT id, node_name, place_kind, rollout_ring, current_version, current_seq,
                    active_slot, health_status, canary_soak_hours, canary_soak_passed, last_heartbeat_at
             FROM ota_fleet_nodes WHERE company_id = ?1 ORDER BY rollout_ring ASC, node_name ASC",
        )?.query_map(params![cid], |r| {
            Ok(OtaFleetNodeRow {
                id: r.get(0)?,
                node_name: r.get(1)?,
                place_kind: r.get(2)?,
                rollout_ring: to_u64(r.get::<_, i64>(3)?).unwrap_or(2),
                current_version: r.get(4)?,
                current_seq: to_u64(r.get::<_, i64>(5)?).unwrap_or_else(|_| statera_core::ota_update::compiled_release_seq()),
                active_slot: r.get(6)?,
                health_status: r.get(7)?,
                canary_soak_hours: r.get(8)?,
                canary_soak_passed: r.get::<_, i32>(9)? != 0,
                last_heartbeat_at: r.get(10)?,
            })
        })?.collect::<Result<Vec<_>, _>>()?;

        let history: Vec<OtaHistoryRow> = self.conn.prepare(
            "SELECT id, release_id, version, action, decision, from_slot, to_slot,
                    backup_snapshot_path, actor_email, entry_sha3_256, notes, created_at
             FROM ota_rollout_history WHERE company_id = ?1 ORDER BY id DESC LIMIT 40",
        )?.query_map(params![cid], |r| {
            Ok(OtaHistoryRow {
                id: r.get(0)?, release_id: r.get(1)?, version: r.get(2)?, action: r.get(3)?,
                decision: r.get(4)?, from_slot: r.get(5)?, to_slot: r.get(6)?,
                backup_snapshot_path: r.get(7)?, actor_email: r.get(8)?, entry_sha3_256: r.get(9)?,
                notes: r.get(10)?, created_at: r.get(11)?,
            })
        })?.collect::<Result<Vec<_>, _>>()?;

        // Host-global active-service guard across ALL legal entities running on this binary.
        let open_pos_checks: i64 = self.conn.query_row(
            "SELECT COUNT(*) FROM pos_tables WHERE status = 'occupied'",
            [],
            |r| r.get(0),
        )?;
        let canary_nodes: Vec<&OtaFleetNodeRow> = fleet_nodes.iter().filter(|n| n.rollout_ring == 1).collect();
        let canary_ring_soaked = !canary_nodes.is_empty()
            && canary_nodes.iter().all(|n| n.canary_soak_passed && n.health_status == "healthy");

        Ok(OtaOverview {
            in_maintenance_window: is_in_maintenance_window(&policy.maintenance_window_start, &policy.maintenance_window_end),
            policy,
            releases,
            fleet_nodes,
            history,
            open_pos_checks,
            service_idle: open_pos_checks == 0,
            canary_ring_soaked,
            running_binary_version: statera_core::ota_update::compiled_release_version().to_owned(),
        })
    }
}
