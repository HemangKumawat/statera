//! Read-side overview and Abmahnung evidence pack builder for `venue-edge-ops`.

use rusqlite::params;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use statera_pqc::sha3_256_hex;

use chrono::Utc;
use crate::db::{StateraDb, StoreError, to_i64};

#[expect(
    clippy::struct_excessive_bools,
    reason = "SQLite/JSON wire row exposes independent German DSGVO camera compliance flags"
)]
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EdgeCameraRow {
    pub id: i64,
    pub company_id: u64,
    pub venue_name: String,
    pub name: String,
    pub zone_role: String,
    pub stream_protocol: String,
    pub model_backend: String,
    pub camera_model: String,
    pub vlan_ip: String,
    pub has_hardware_mic: bool,
    pub mic_disabled_verified: bool,
    pub audio_enabled: bool,
    pub p2p_uid_disabled: bool,
    pub firmware_privacy_masks_verified: bool,
    pub local_only_enforced: bool,
    pub retention_hours: i64,
    pub schedule_mode: String,
    pub incident_ref: String,
    pub dsgvo_signage_l1_ok: bool,
    pub dsgvo_vvt_ok: bool,
    pub status: String,
    pub last_heartbeat_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EdgeCameraEventRow {
    pub id: i64,
    pub camera_id: i64,
    pub event_type: String,
    pub summary: String,
    pub confidence_pct: i64,
    pub local_model_name: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EdgeCameraViewingRow {
    pub id: i64,
    pub camera_id: i64,
    pub viewer_email: String,
    pub purpose: String,
    pub incident_ref: String,
    pub footage_window: String,
    pub created_at: String,
}

#[expect(
    clippy::struct_excessive_bools,
    reason = "SQLite/JSON wire row exposes independent VLAN isolation, IPv6, DNS and HMAC flags"
)]
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EdgeWifiNodeRow {
    pub id: i64,
    pub company_id: u64,
    pub venue_name: String,
    pub name: String,
    pub vendor: String,
    pub mgmt_ip: String,
    pub guest_ssid: String,
    pub pos_vlan_id: i64,
    pub pos_vlan_isolated: bool,
    pub camera_vlan_isolated: bool,
    pub ap_client_isolation: bool,
    pub guest_ipv6_disabled: bool,
    pub dns_piracy_shield: bool,
    pub captive_portal_kind: String,
    pub exit_shield: String,
    pub daily_quota_mb: i64,
    pub fup_throttle_kbps: i64,
    pub midnight_hmac_anon_rollup: bool,
    pub status: String,
    pub latency_ms: i64,
    pub packet_loss_pct: i64,
    pub active_clients: i64,
    pub throttled_clients: i64,
    pub new_mac_arrivals_1h: i64,
    pub dns_piracy_blocks_24h: i64,
    pub uplink_mbps: i64,
    pub wan_saturation_mins: i64,
    pub config_hash: String,
    pub nft_ruleset_hash: String,
    pub last_checked_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EdgeWifiAlertRow {
    pub id: i64,
    pub node_id: i64,
    pub alert_kind: String,
    pub severity: String,
    pub summary: String,
    pub resolved: bool,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EdgeOpsOverview {
    pub cameras: Vec<EdgeCameraRow>,
    pub camera_events: Vec<EdgeCameraEventRow>,
    pub viewing_log: Vec<EdgeCameraViewingRow>,
    pub wifi_nodes: Vec<EdgeWifiNodeRow>,
    pub wifi_alerts: Vec<EdgeWifiAlertRow>,
    pub dsgvo_compliant_cameras: usize,
    pub dsgvo_blocked_cameras: usize,
    pub wifi_online_nodes: usize,
    pub wifi_total_active_clients: i64,
    pub open_wifi_alerts: usize,
}

impl StateraDb {
    /// Generate a signed German Störerhaftung / DDG § 7(3) Abmahnung Evidence Pack for a Wi-Fi node.
    pub fn build_wifi_abmahnung_evidence_pack(
        &self,
        company_id: u64,
        node_id: i64,
    ) -> Result<Value, StoreError> {
        let ov = self.edge_ops_overview(company_id, None)?;
        let node = ov
            .wifi_nodes
            .into_iter()
            .find(|n| n.id == node_id)
            .ok_or_else(|| StoreError::NotFound(format!("Wi-Fi node #{node_id} not found")))?;
        let now = Utc::now().to_rfc3339();
        let digest = sha3_256_hex(
            format!("abmahnung|{}|{}|{}|{}", node.venue_name, node.config_hash, node.nft_ruleset_hash, now)
                .as_bytes(),
        );
        Ok(json!({
            "pack_kind": "de_stoererhaftung_ddg_evidence_v1",
            "generated_at": now,
            "venue_name": node.venue_name,
            "node_name": node.name,
            "vendor": node.vendor,
            "guest_ssid": node.guest_ssid,
            "legal_controls": {
                "pos_vlan_isolated": node.pos_vlan_isolated,
                "camera_vlan_isolated": node.camera_vlan_isolated,
                "ap_client_isolation": node.ap_client_isolation,
                "guest_ipv6_disabled": node.guest_ipv6_disabled,
                "dns_piracy_shield": node.dns_piracy_shield,
                "captive_portal": node.captive_portal_kind,
                "exit_shield": node.exit_shield,
                "daily_quota_mb": node.daily_quota_mb,
                "fup_throttle_kbps": node.fup_throttle_kbps,
                "zero_pii_midnight_hmac_rollup": node.midnight_hmac_anon_rollup
            },
            "config_hash": node.config_hash,
            "nft_ruleset_hash": node.nft_ruleset_hash,
            "evidence_sha3_256": digest
        }))
    }

    pub fn edge_ops_overview(
        &self,
        company_id: u64,
        venue_filter: Option<&str>,
    ) -> Result<EdgeOpsOverview, StoreError> {
        let vf = venue_filter
            .map(str::trim)
            .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("ALL"));
        let mut cs = self.conn.prepare(
            "SELECT id, company_id, venue_name, name, zone_role, stream_protocol, model_backend,
                    camera_model, vlan_ip, has_hardware_mic, mic_disabled_verified, audio_enabled,
                    p2p_uid_disabled, firmware_privacy_masks_verified, local_only_enforced,
                    retention_hours, schedule_mode, incident_ref, dsgvo_signage_l1_ok,
                    dsgvo_vvt_ok, status, last_heartbeat_at
             FROM edge_cameras WHERE company_id = ?1 ORDER BY venue_name ASC, name ASC",
        )?;
        let cameras: Vec<EdgeCameraRow> = cs
            .query_map(params![to_i64(company_id)?], |r| {
                Ok(EdgeCameraRow {
                    id: r.get(0)?, company_id: u64::try_from(r.get::<_, i64>(1)?).unwrap_or(1), venue_name: r.get(2)?, name: r.get(3)?,
                    zone_role: r.get(4)?, stream_protocol: r.get(5)?, model_backend: r.get(6)?,
                    camera_model: r.get(7)?, vlan_ip: r.get(8)?,
                    has_hardware_mic: r.get::<_, i32>(9)? != 0,
                    mic_disabled_verified: r.get::<_, i32>(10)? != 0,
                    audio_enabled: r.get::<_, i32>(11)? != 0,
                    p2p_uid_disabled: r.get::<_, i32>(12)? != 0,
                    firmware_privacy_masks_verified: r.get::<_, i32>(13)? != 0,
                    local_only_enforced: r.get::<_, i32>(14)? != 0,
                    retention_hours: r.get(15)?, schedule_mode: r.get(16)?, incident_ref: r.get(17)?,
                    dsgvo_signage_l1_ok: r.get::<_, i32>(18)? != 0,
                    dsgvo_vvt_ok: r.get::<_, i32>(19)? != 0,
                    status: r.get(20)?, last_heartbeat_at: r.get(21)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?
            .into_iter()
            .filter(|c| vf.is_none_or(|v| c.venue_name == v))
            .collect();

        let cam_ids: std::collections::HashSet<i64> = cameras.iter().map(|c| c.id).collect();
        let mut es = self.conn.prepare(
            "SELECT id, camera_id, event_type, summary, confidence_pct, local_model_name, created_at
             FROM edge_camera_events WHERE company_id = ?1 ORDER BY id DESC LIMIT 40",
        )?;
        let camera_events: Vec<EdgeCameraEventRow> = es
            .query_map(params![to_i64(company_id)?], |r| {
                Ok(EdgeCameraEventRow {
                    id: r.get(0)?, camera_id: r.get(1)?, event_type: r.get(2)?,
                    summary: r.get(3)?, confidence_pct: r.get(4)?, local_model_name: r.get(5)?,
                    created_at: r.get(6)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?
            .into_iter()
            .filter(|e| vf.is_none() || cam_ids.contains(&e.camera_id))
            .collect();

        let mut vs = self.conn.prepare(
            "SELECT id, camera_id, viewer_email, purpose, incident_ref, footage_window, created_at
             FROM edge_camera_viewing_log WHERE company_id = ?1 ORDER BY id DESC LIMIT 30",
        )?;
        let viewing_log: Vec<EdgeCameraViewingRow> = vs
            .query_map(params![to_i64(company_id)?], |r| {
                Ok(EdgeCameraViewingRow {
                    id: r.get(0)?, camera_id: r.get(1)?, viewer_email: r.get(2)?,
                    purpose: r.get(3)?, incident_ref: r.get(4)?, footage_window: r.get(5)?,
                    created_at: r.get(6)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?
            .into_iter()
            .filter(|v| vf.is_none() || cam_ids.contains(&v.camera_id))
            .collect();

        let mut ws = self.conn.prepare(
            "SELECT id, company_id, venue_name, name, vendor, mgmt_ip, guest_ssid, pos_vlan_id,
                    pos_vlan_isolated, camera_vlan_isolated, ap_client_isolation, guest_ipv6_disabled,
                    dns_piracy_shield, captive_portal_kind, exit_shield, daily_quota_mb, fup_throttle_kbps,
                    midnight_hmac_anon_rollup, status, latency_ms, packet_loss_pct, active_clients,
                    throttled_clients, new_mac_arrivals_1h, dns_piracy_blocks_24h, uplink_mbps,
                    wan_saturation_mins, config_hash, nft_ruleset_hash, last_checked_at
             FROM edge_wifi_nodes WHERE company_id = ?1 ORDER BY venue_name ASC, name ASC",
        )?;
        let wifi_nodes: Vec<EdgeWifiNodeRow> = ws
            .query_map(params![to_i64(company_id)?], |r| {
                Ok(EdgeWifiNodeRow {
                    id: r.get(0)?, company_id: u64::try_from(r.get::<_, i64>(1)?).unwrap_or(1), venue_name: r.get(2)?, name: r.get(3)?,
                    vendor: r.get(4)?, mgmt_ip: r.get(5)?, guest_ssid: r.get(6)?, pos_vlan_id: r.get(7)?,
                    pos_vlan_isolated: r.get::<_, i32>(8)? != 0,
                    camera_vlan_isolated: r.get::<_, i32>(9)? != 0,
                    ap_client_isolation: r.get::<_, i32>(10)? != 0,
                    guest_ipv6_disabled: r.get::<_, i32>(11)? != 0,
                    dns_piracy_shield: r.get::<_, i32>(12)? != 0,
                    captive_portal_kind: r.get(13)?, exit_shield: r.get(14)?, daily_quota_mb: r.get(15)?,
                    fup_throttle_kbps: r.get(16)?,
                    midnight_hmac_anon_rollup: r.get::<_, i32>(17)? != 0,
                    status: r.get(18)?, latency_ms: r.get(19)?, packet_loss_pct: r.get(20)?,
                    active_clients: r.get(21)?, throttled_clients: r.get(22)?,
                    new_mac_arrivals_1h: r.get(23)?, dns_piracy_blocks_24h: r.get(24)?,
                    uplink_mbps: r.get(25)?, wan_saturation_mins: r.get(26)?,
                    config_hash: r.get(27)?, nft_ruleset_hash: r.get(28)?, last_checked_at: r.get(29)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?
            .into_iter()
            .filter(|w| vf.is_none_or(|v| w.venue_name == v))
            .collect();

        let node_ids: std::collections::HashSet<i64> = wifi_nodes.iter().map(|w| w.id).collect();
        let mut as_stmt = self.conn.prepare(
            "SELECT id, node_id, alert_kind, severity, summary, resolved, created_at
             FROM edge_wifi_alerts WHERE company_id = ?1 ORDER BY id DESC LIMIT 40",
        )?;
        let wifi_alerts: Vec<EdgeWifiAlertRow> = as_stmt
            .query_map(params![to_i64(company_id)?], |r| {
                Ok(EdgeWifiAlertRow {
                    id: r.get(0)?, node_id: r.get(1)?, alert_kind: r.get(2)?,
                    severity: r.get(3)?, summary: r.get(4)?, resolved: r.get::<_, i32>(5)? != 0,
                    created_at: r.get(6)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?
            .into_iter()
            .filter(|a| vf.is_none() || node_ids.contains(&a.node_id))
            .collect();

        let dsgvo_blocked_cameras = cameras.iter().filter(|c| c.status == "blocked_dsgvo").count();
        let dsgvo_compliant_cameras = cameras.len().saturating_sub(dsgvo_blocked_cameras);
        let wifi_online_nodes = wifi_nodes.iter().filter(|w| w.status == "online").count();
        let wifi_total_active_clients = wifi_nodes.iter().map(|w| w.active_clients).fold(0_i64, i64::saturating_add);
        let open_wifi_alerts = wifi_alerts.iter().filter(|a| !a.resolved).count();

        Ok(EdgeOpsOverview {
            cameras,
            camera_events,
            viewing_log,
            wifi_nodes,
            wifi_alerts,
            dsgvo_compliant_cameras,
            dsgvo_blocked_cameras,
            wifi_online_nodes,
            wifi_total_active_clients,
            open_wifi_alerts,
        })
    }

    pub fn get_edge_camera_venue(&self, company_id: u64, camera_id: i64) -> Result<String, StoreError> {
        use rusqlite::OptionalExtension as _;
        self.conn
            .query_row(
                "SELECT venue_name FROM edge_cameras WHERE id = ?1 AND company_id = ?2",
                params![camera_id, to_i64(company_id)?],
                |r| r.get::<_, String>(0),
            )
            .optional()?
            .ok_or_else(|| StoreError::NotFound(format!("edge camera #{camera_id}")))
    }

    pub fn get_edge_wifi_node_venue(&self, company_id: u64, node_id: i64) -> Result<String, StoreError> {
        use rusqlite::OptionalExtension as _;
        self.conn
            .query_row(
                "SELECT venue_name FROM edge_wifi_nodes WHERE id = ?1 AND company_id = ?2",
                params![node_id, to_i64(company_id)?],
                |r| r.get::<_, String>(0),
            )
            .optional()?
            .ok_or_else(|| StoreError::NotFound(format!("wifi node #{node_id}")))
    }
}
