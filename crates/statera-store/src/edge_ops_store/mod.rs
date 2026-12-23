//! Opt-in `venue-edge-ops` persistence (writes & legal guardrails):
//! - Hard German DSGVO / DSK-OH § 5.3 / § 201 `StGB` camera enforcement (blocks dining/kitchen/bar/
//!   staff/toilet/occupancy/face/LPR zones, audio recording, cloud uploads, and `>72h` retention)
//! - Immutable camera viewing access log
//! - Multi-venue Wi-Fi & guest network telemetry (`MikroTik`, `FRITZ!Box`, `OpenWrt`, `LANCOM`, `UniFi`)

mod overview;

pub use overview::{
    EdgeCameraEventRow, EdgeCameraRow, EdgeCameraViewingRow, EdgeOpsOverview, EdgeWifiAlertRow,
    EdgeWifiNodeRow,
};

use rusqlite::{OptionalExtension, params};
use serde::Deserialize;
use statera_pqc::sha3_256_hex;

use chrono::Utc;
use crate::db::{StateraDb, StoreError, to_i64};

const FORBIDDEN_CAMERA_ZONES: &[&str] = &[
    "dining", "dining_room", "guest_hall", "kitchen", "bar", "staff_room", "changing_room",
    "toilet", "restroom", "people_counter", "occupancy", "face_recognition", "lpr",
    "office", "lab_bench", "lecture_seat", "classroom", "lounge",
];

const ALLOWED_CAMERA_ZONES: &[&str] = &[
    "entrance", "delivery_door", "staff_door", "storage", "cold_rooms", "safe", "till_terminal",
    "laser_interlock_door", "cryo_storage", "cleanroom_airlock", "server_rack", "hazmat_cabinet_door",
];

#[expect(
    clippy::struct_excessive_bools,
    reason = "JSON camera registration payload maps 1:1 to independent German DSGVO compliance columns"
)]
#[derive(Debug, Clone, Deserialize)]
pub struct UpsertCameraInput {
    pub venue_name: String,
    pub name: String,
    pub zone_role: String,
    #[serde(default)]
    pub stream_protocol: String,
    #[serde(default = "default_backend")]
    pub model_backend: String,
    #[serde(default = "default_model")]
    pub camera_model: String,
    #[serde(default)]
    pub vlan_ip: String,
    #[serde(default = "default_true")]
    pub has_hardware_mic: bool,
    #[serde(default)]
    pub mic_disabled_verified: bool,
    #[serde(default)]
    pub audio_enabled: bool,
    #[serde(default)]
    pub p2p_uid_disabled: bool,
    #[serde(default)]
    pub firmware_privacy_masks_verified: bool,
    #[serde(default)]
    pub local_only_enforced: bool,
    #[serde(default = "default_retention_48")]
    pub retention_hours: i64,
    #[serde(default = "default_closed_hours")]
    pub schedule_mode: String,
    #[serde(default)]
    pub incident_ref: String,
    #[serde(default)]
    pub dsgvo_signage_l1_ok: bool,
    #[serde(default)]
    pub dsgvo_vvt_ok: bool,
}

#[derive(Debug, Clone, Deserialize)]
pub struct IngestCameraEventInput {
    pub camera_id: i64,
    pub event_type: String,
    pub summary: String,
    #[serde(default)]
    pub confidence_pct: i64,
    #[serde(default = "default_local_model")]
    pub local_model_name: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct LogCameraViewingInput {
    pub camera_id: i64,
    #[serde(default)]
    pub viewer_email: String,
    pub purpose: String,
    #[serde(default)]
    pub incident_ref: String,
    #[serde(default)]
    pub footage_window: String,
}

#[expect(
    clippy::struct_excessive_bools,
    reason = "JSON Wi-Fi node payload maps 1:1 to independent VLAN, IPv6, DNS and privacy flags"
)]
#[derive(Debug, Clone, Deserialize)]
pub struct UpsertWifiNodeInput {
    pub venue_name: String,
    pub name: String,
    #[serde(default = "default_vendor")]
    pub vendor: String,
    #[serde(default)]
    pub mgmt_ip: String,
    #[serde(default)]
    pub guest_ssid: String,
    #[serde(default = "default_pos_vlan")]
    pub pos_vlan_id: i64,
    #[serde(default)]
    pub pos_vlan_isolated: bool,
    #[serde(default)]
    pub camera_vlan_isolated: bool,
    #[serde(default)]
    pub ap_client_isolation: bool,
    #[serde(default)]
    pub guest_ipv6_disabled: bool,
    #[serde(default)]
    pub dns_piracy_shield: bool,
    #[serde(default = "default_portal")]
    pub captive_portal_kind: String,
    #[serde(default = "default_none")]
    pub exit_shield: String,
    #[serde(default = "default_quota")]
    pub daily_quota_mb: i64,
    #[serde(default = "default_fup")]
    pub fup_throttle_kbps: i64,
    #[serde(default)]
    pub midnight_hmac_anon_rollup: bool,
    #[serde(default = "default_online")]
    pub status: String,
    #[serde(default = "default_latency")]
    pub latency_ms: i64,
    #[serde(default)]
    pub packet_loss_pct: i64,
    #[serde(default)]
    pub active_clients: i64,
    #[serde(default)]
    pub throttled_clients: i64,
    #[serde(default)]
    pub new_mac_arrivals_1h: i64,
    #[serde(default)]
    pub dns_piracy_blocks_24h: i64,
    #[serde(default = "default_uplink")]
    pub uplink_mbps: i64,
    #[serde(default)]
    pub wan_saturation_mins: i64,
}

fn default_backend() -> String { "frigate_openvino_igpu".to_owned() }
fn default_model() -> String { "Reolink RLC-520A".to_owned() }
fn default_true() -> bool { true }
fn default_retention_48() -> i64 { 48 }
fn default_closed_hours() -> String { "closed_hours".to_owned() }
fn default_local_model() -> String { "frigate-openvino-yolov9t".to_owned() }
fn default_vendor() -> String { "mikrotik".to_owned() }
fn default_pos_vlan() -> i64 { 20 }
fn default_portal() -> String { "opennds_v11".to_owned() }
fn default_none() -> String { "none".to_owned() }
fn default_quota() -> i64 { 1024 }
fn default_fup() -> i64 { 1000 }
fn default_online() -> String { "online".to_owned() }
fn default_latency() -> i64 { 8 }
fn default_uplink() -> i64 { 300 }

impl StateraDb {
    /// Register or update a local-only CCTV camera while enforcing German DSGVO / DSK-OH / § 201 `StGB` laws.
    pub fn upsert_edge_camera(
        &mut self,
        company_id: u64,
        inp: &UpsertCameraInput,
    ) -> Result<i64, StoreError> {
        let zone = inp.zone_role.trim().to_lowercase();
        if FORBIDDEN_CAMERA_ZONES.iter().any(|f| zone.contains(f)) || !ALLOWED_CAMERA_ZONES.contains(&zone.as_str()) {
            return Err(StoreError::Integrity(format!(
                "DSGVO DSK-OH § 5.3 block: zone_role '{zone}' is forbidden (dining/kitchen/bar/staff/toilet/occupancy/face/LPR banned; allowed: entrance, delivery_door, staff_door, storage, cold_rooms, safe, till_terminal)"
            )));
        }
        if inp.audio_enabled {
            return Err(StoreError::Integrity(
                "§ 201 StGB criminal block: CCTV audio recording is strictly forbidden (audio_enabled must be false)".to_owned(),
            ));
        }
        if !inp.local_only_enforced {
            return Err(StoreError::Integrity(
                "Data sovereignty block: local_only_enforced must remain true (zero cloud camera uploads)".to_owned(),
            ));
        }
        if inp.retention_hours <= 0 || inp.retention_hours > 72 {
            return Err(StoreError::Integrity(format!(
                "BlnBDI/DSK retention block: retention_hours={} exceeds German 48–72h ceiling",
                inp.retention_hours
            )));
        }
        if zone == "till_terminal" && inp.incident_ref.trim().is_empty() {
            return Err(StoreError::Integrity(
                "DSK-OH § 5.3 block: till_terminal camera requires a documented incident_ref / police report number".to_owned(),
            ));
        }
        let dsgvo_ready = inp.dsgvo_signage_l1_ok
            && inp.dsgvo_vvt_ok
            && inp.p2p_uid_disabled
            && inp.firmware_privacy_masks_verified
            && (!inp.has_hardware_mic || inp.mic_disabled_verified);
        let status = if !dsgvo_ready {
            "blocked_dsgvo"
        } else if inp.schedule_mode == "always" {
            "online"
        } else {
            "idle_open_hours"
        };
        let backend_lower = inp.model_backend.trim().to_ascii_lowercase();
        let norm_backend = match backend_lower.as_str() {
            "unifi" | "unifi_protect" | "unifi-protect" | "protect" => "unifi_protect",
            "frigate" | "frigate_openvino_igpu" => "frigate_openvino_igpu",
            other if !other.is_empty() => other,
            _ => "unifi_protect",
        };
        let norm_proto = if inp.stream_protocol.trim().is_empty() {
            if norm_backend == "unifi_protect" { "rtsps_local" } else { "http_flv" }
        } else {
            inp.stream_protocol.trim()
        };
        let now = Utc::now().to_rfc3339();
        self.conn.execute(
            "INSERT INTO edge_cameras
                (company_id, venue_name, name, zone_role, stream_protocol, model_backend, camera_model,
                 vlan_ip, has_hardware_mic, mic_disabled_verified, audio_enabled, p2p_uid_disabled,
                 firmware_privacy_masks_verified, local_only_enforced, retention_hours, schedule_mode,
                 incident_ref, dsgvo_signage_l1_ok, dsgvo_vvt_ok, status, last_heartbeat_at, created_at)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,0,?11,?12,1,?13,?14,?15,?16,?17,?18,?19,?19)
             ON CONFLICT(company_id, venue_name, name) DO UPDATE SET
                zone_role = excluded.zone_role, stream_protocol = excluded.stream_protocol,
                model_backend = excluded.model_backend, camera_model = excluded.camera_model,
                vlan_ip = excluded.vlan_ip, has_hardware_mic = excluded.has_hardware_mic,
                mic_disabled_verified = excluded.mic_disabled_verified, audio_enabled = 0,
                p2p_uid_disabled = excluded.p2p_uid_disabled,
                firmware_privacy_masks_verified = excluded.firmware_privacy_masks_verified,
                local_only_enforced = 1, retention_hours = excluded.retention_hours,
                schedule_mode = excluded.schedule_mode, incident_ref = excluded.incident_ref,
                dsgvo_signage_l1_ok = excluded.dsgvo_signage_l1_ok, dsgvo_vvt_ok = excluded.dsgvo_vvt_ok,
                status = excluded.status, last_heartbeat_at = excluded.last_heartbeat_at",
            params![
                to_i64(company_id)?, inp.venue_name.trim(), inp.name.trim(), zone, norm_proto,
                norm_backend, inp.camera_model.trim(), inp.vlan_ip.trim(),
                i32::from(inp.has_hardware_mic), i32::from(inp.mic_disabled_verified),
                i32::from(inp.p2p_uid_disabled), i32::from(inp.firmware_privacy_masks_verified),
                inp.retention_hours, inp.schedule_mode.trim(), inp.incident_ref.trim(),
                i32::from(inp.dsgvo_signage_l1_ok), i32::from(inp.dsgvo_vvt_ok), status, now,
            ],
        )?;
        let id: i64 = self.conn.query_row(
            "SELECT id FROM edge_cameras WHERE company_id = ?1 AND venue_name = ?2 AND name = ?3",
            params![to_i64(company_id)?, inp.venue_name.trim(), inp.name.trim()],
            |r| r.get(0),
        )?;
        Ok(id)
    }

    pub fn ingest_edge_camera_event(
        &mut self,
        company_id: u64,
        inp: &IngestCameraEventInput,
    ) -> Result<i64, StoreError> {
        let cid = to_i64(company_id)?;
        let owned: Option<i64> = self
            .conn
            .query_row(
                "SELECT id FROM edge_cameras WHERE id = ?1 AND company_id = ?2",
                params![inp.camera_id, cid],
                |r| r.get(0),
            )
            .optional()?;
        if owned.is_none() {
            return Err(StoreError::NotFound(format!("edge camera #{}", inp.camera_id)));
        }
        let now = Utc::now().to_rfc3339();
        self.conn.execute(
            "INSERT INTO edge_camera_events (company_id, camera_id, event_type, summary, confidence_pct, local_model_name, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                cid, inp.camera_id, inp.event_type.trim(), inp.summary.trim(),
                inp.confidence_pct.clamp(0, 100), inp.local_model_name.trim(), now,
            ],
        )?;
        self.conn.execute(
            "UPDATE edge_cameras SET last_heartbeat_at = ?1 WHERE id = ?2 AND company_id = ?3",
            params![now, inp.camera_id, cid],
        )?;
        let event_id = self.conn.last_insert_rowid();
        let _ = self.fire_omarchy_workflows_for_event(
            company_id,
            "edge.camera.alert",
            &serde_json::json!({
                "event_id": event_id, "camera_id": inp.camera_id,
                "event_type": inp.event_type.trim(), "summary": inp.summary.trim(),
                "confidence_pct": inp.confidence_pct.clamp(0, 100),
            }),
        );
        Ok(event_id)
    }

    pub fn log_edge_camera_viewing(
        &mut self,
        company_id: u64,
        inp: &LogCameraViewingInput,
    ) -> Result<i64, StoreError> {
        if inp.viewer_email.trim().is_empty() {
            return Err(StoreError::Integrity("DSGVO viewing log requires an authenticated viewer_email".to_owned()));
        }
        if inp.purpose.trim().is_empty() {
            return Err(StoreError::Integrity("DSGVO viewing log requires a documented purpose".to_owned()));
        }
        let cid = to_i64(company_id)?;
        let owned: Option<i64> = self
            .conn
            .query_row(
                "SELECT id FROM edge_cameras WHERE id = ?1 AND company_id = ?2",
                params![inp.camera_id, cid],
                |r| r.get(0),
            )
            .optional()?;
        if owned.is_none() {
            return Err(StoreError::NotFound(format!("edge camera #{}", inp.camera_id)));
        }
        let now = Utc::now().to_rfc3339();
        self.conn.execute(
            "INSERT INTO edge_camera_viewing_log (company_id, camera_id, viewer_email, purpose, incident_ref, footage_window, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                cid, inp.camera_id, inp.viewer_email.trim(), inp.purpose.trim(),
                inp.incident_ref.trim(), inp.footage_window.trim(), now,
            ],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    pub fn upsert_edge_wifi_node(
        &mut self,
        company_id: u64,
        inp: &UpsertWifiNodeInput,
    ) -> Result<i64, StoreError> {
        let vendor_lower = inp.vendor.trim().to_ascii_lowercase();
        let norm_vendor = match vendor_lower.as_str() {
            "lancom" | "lancom-systems" | "lcos" => "lancom",
            "fritz" | "fritzbox" | "fritz!box" | "avm" => "fritzbox",
            "unifi" | "ubiquiti" => "unifi",
            "mikrotik" | "routeros" => "mikrotik",
            "openwrt" => "openwrt",
            other if !other.is_empty() => other,
            _ => "lancom",
        };
        let now = Utc::now().to_rfc3339();
        let cfg_sig = sha3_256_hex(
            format!(
                "{}|{}|{}|v{}|q{}|fup{}|iso:{}:{}:{}|ipv6off:{}|dns:{}",
                inp.venue_name, inp.name, norm_vendor, inp.pos_vlan_id, inp.daily_quota_mb,
                inp.fup_throttle_kbps, inp.pos_vlan_isolated, inp.camera_vlan_isolated,
                inp.ap_client_isolation, inp.guest_ipv6_disabled, inp.dns_piracy_shield
            )
            .as_bytes(),
        );
        let nft_sig = sha3_256_hex(format!("nft.inet.venue|{}|{}", inp.mgmt_ip, inp.guest_ssid).as_bytes());
        self.conn.execute(
            "INSERT INTO edge_wifi_nodes
                (company_id, venue_name, name, vendor, mgmt_ip, guest_ssid, pos_vlan_id,
                 pos_vlan_isolated, camera_vlan_isolated, ap_client_isolation, guest_ipv6_disabled,
                 dns_piracy_shield, captive_portal_kind, exit_shield, daily_quota_mb, fup_throttle_kbps,
                 midnight_hmac_anon_rollup, status, latency_ms, packet_loss_pct, active_clients,
                 throttled_clients, new_mac_arrivals_1h, dns_piracy_blocks_24h, uplink_mbps,
                 wan_saturation_mins, config_hash, nft_ruleset_hash, last_checked_at, created_at)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18,?19,?20,?21,?22,?23,?24,?25,?26,?27,?28,?29,?29)
             ON CONFLICT(company_id, venue_name, name) DO UPDATE SET
                vendor = excluded.vendor, mgmt_ip = excluded.mgmt_ip, guest_ssid = excluded.guest_ssid,
                pos_vlan_id = excluded.pos_vlan_id, pos_vlan_isolated = excluded.pos_vlan_isolated,
                camera_vlan_isolated = excluded.camera_vlan_isolated, ap_client_isolation = excluded.ap_client_isolation,
                guest_ipv6_disabled = excluded.guest_ipv6_disabled, dns_piracy_shield = excluded.dns_piracy_shield,
                captive_portal_kind = excluded.captive_portal_kind, exit_shield = excluded.exit_shield,
                daily_quota_mb = excluded.daily_quota_mb, fup_throttle_kbps = excluded.fup_throttle_kbps,
                midnight_hmac_anon_rollup = excluded.midnight_hmac_anon_rollup, status = excluded.status,
                latency_ms = excluded.latency_ms, packet_loss_pct = excluded.packet_loss_pct,
                active_clients = excluded.active_clients, throttled_clients = excluded.throttled_clients,
                new_mac_arrivals_1h = excluded.new_mac_arrivals_1h, dns_piracy_blocks_24h = excluded.dns_piracy_blocks_24h,
                uplink_mbps = excluded.uplink_mbps, wan_saturation_mins = excluded.wan_saturation_mins,
                config_hash = excluded.config_hash, nft_ruleset_hash = excluded.nft_ruleset_hash,
                last_checked_at = excluded.last_checked_at",
            params![
                to_i64(company_id)?, inp.venue_name.trim(), inp.name.trim(), norm_vendor, inp.mgmt_ip.trim(),
                inp.guest_ssid.trim(), inp.pos_vlan_id, i32::from(inp.pos_vlan_isolated),
                i32::from(inp.camera_vlan_isolated), i32::from(inp.ap_client_isolation),
                i32::from(inp.guest_ipv6_disabled), i32::from(inp.dns_piracy_shield),
                inp.captive_portal_kind.trim(), inp.exit_shield.trim(), inp.daily_quota_mb,
                inp.fup_throttle_kbps, i32::from(inp.midnight_hmac_anon_rollup), inp.status.trim(),
                inp.latency_ms.max(0), inp.packet_loss_pct.max(0), inp.active_clients.max(0), inp.throttled_clients.max(0),
                inp.new_mac_arrivals_1h, inp.dns_piracy_blocks_24h, inp.uplink_mbps,
                inp.wan_saturation_mins, &cfg_sig[..16], &nft_sig[..16], now,
            ],
        )?;
        let node_id: i64 = self.conn.query_row(
            "SELECT id FROM edge_wifi_nodes WHERE company_id = ?1 AND venue_name = ?2 AND name = ?3",
            params![to_i64(company_id)?, inp.venue_name.trim(), inp.name.trim()],
            |r| r.get(0),
        )?;
        if !inp.pos_vlan_isolated || !inp.ap_client_isolation {
            self.record_wifi_alert(company_id, node_id, "isolation_drift", "critical", "Guest Wi-Fi isolation drift: POS VLAN or AP client isolation is OFF")?;
        }
        if inp.new_mac_arrivals_1h >= 50 {
            self.record_wifi_alert(company_id, node_id, "new_mac_flood", "warning", &format!("New-MAC flood detected ({} arrivals/h) — possible MAC cycling", inp.new_mac_arrivals_1h))?;
        }
        if inp.wan_saturation_mins >= 15 {
            self.record_wifi_alert(company_id, node_id, "wan_saturation", "warning", &format!("WAN saturation sustained for {} mins — cake FUP active", inp.wan_saturation_mins))?;
        }
        Ok(node_id)
    }

    pub fn record_wifi_alert(
        &mut self,
        company_id: u64,
        node_id: i64,
        alert_kind: &str,
        severity: &str,
        summary: &str,
    ) -> Result<i64, StoreError> {
        let cid = to_i64(company_id)?;
        let owned: Option<i64> = self
            .conn
            .query_row(
                "SELECT id FROM edge_wifi_nodes WHERE id = ?1 AND company_id = ?2",
                params![node_id, cid],
                |r| r.get(0),
            )
            .optional()?;
        if owned.is_none() {
            return Err(StoreError::NotFound(format!("edge Wi-Fi node #{node_id}")));
        }
        let now = Utc::now().to_rfc3339();
        self.conn.execute(
            "INSERT INTO edge_wifi_alerts (company_id, node_id, alert_kind, severity, summary, resolved, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, 0, ?6)",
            params![cid, node_id, alert_kind, severity, summary, now],
        )?;
        Ok(self.conn.last_insert_rowid())
    }
}
