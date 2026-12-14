//! Phase 18 persistence for pro local CCTV alert toggles, legal holds, and unified
//! multi-venue & university campus Wi-Fi RF/QoS tuning profiles.

use std::net::IpAddr;

use chrono::Utc;
use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};
use statera_core::science_autosort::{find_wifi_preset, vendor_degraded_knobs};
use statera_pqc::sha3_256_hex;

use crate::db::{StateraDb, StoreError, to_i64};

#[expect(
    clippy::struct_excessive_bools,
    reason = "SQLite/JSON wire row exposes independent toggleable local NVR alert controls"
)]
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CameraAlertRuleRow {
    pub id: i64, pub camera_id: i64, pub zone_name: String, pub loitering_time_sec: i64,
    pub zone_inertia_frames: i64, pub tripwire_direction: String, pub min_score_pct: i64,
    pub median_threshold_pct: i64, pub min_area_px: i64, pub max_area_px: i64,
    pub vlm_verify_enabled: bool, pub vlm_endpoint_local: String, pub vlm_fail_open_alert: bool,
    pub alert_cooldown_sec: i64, pub burst_group_window_sec: i64, pub stationary_suppress_sec: i64,
    pub arm_schedule_mode: String, pub arm_grace_after_close_min: i64, pub disarm_grace_before_open_min: i64,
    pub fail_closed_arm_utc_hhmm: String, pub stream_loss_timeout_sec: i64, pub tamper_detect_enabled: bool,
    pub storage_wear_warn_pct: i64, pub dsgvo_purge_watchdog_enabled: bool, pub pre_capture_sec: i64,
    pub post_capture_sec: i64, pub severity: String, pub notify_channels: Vec<String>,
    pub enabled: bool, pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CameraLegalHoldRow {
    pub id: i64, pub camera_id: i64, pub incident_ref: String, pub legal_basis: String,
    pub clip_rel_path: String, pub clip_start_utc: String, pub clip_end_utc: String,
    pub clip_sha3_256: String, pub locked_by_email: String, pub max_hold_until: String,
    pub released_at: String, pub created_at: String,
}

#[expect(
    clippy::struct_excessive_bools,
    reason = "SQLite/JSON wire row exposes independent multi-band RF, roaming, SQM, VLAN and eduroam tuning controls"
)]
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WifiTuningProfileRow {
    pub id: i64, pub node_id: i64, pub place_kind: String, pub preset_slug: String,
    pub country_code: String, pub band_2g_enabled: bool, pub bw_2g_mhz: i64, pub tx_power_2g_dbm: i64,
    pub band_5g_enabled: bool, pub bw_5g_mhz: i64, pub dfs_enabled: bool, pub dfs_avoid_weather_ch: bool,
    pub tx_power_5g_dbm: i64, pub band_6g_enabled: bool, pub bw_6g_mhz: i64,
    pub min_rssi_assoc_dbm: i64, pub min_rssi_kick_dbm: i64, pub dot11r_ft_enabled: bool,
    pub dot11k_rrm_enabled: bool, pub dot11v_btm_enabled: bool, pub band_steering_mode: String,
    pub max_clients_per_radio: i64, pub sqm_enabled: bool, pub sqm_qdisc: String,
    pub sqm_diffserv: String, pub pos_or_lab_dscp: String, pub instrument_vlan_id: i64,
    pub instrument_vlan_airgapped: bool, pub mdns_reflector_enabled: bool, pub eduroam_enabled: bool,
    pub eduroam_wpa3_mode: String, pub eduroam_radsec_host: String, pub desired_config_sha3: String,
    pub degraded_knobs: Vec<String>, pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EdgeTuningOverview {
    pub alert_rules: Vec<CameraAlertRuleRow>,
    pub legal_holds: Vec<CameraLegalHoldRow>,
    pub wifi_tuning_profiles: Vec<WifiTuningProfileRow>,
}

#[expect(
    clippy::struct_excessive_bools,
    reason = "JSON payload carries independent toggle switches for local Frigate/NVR alerting"
)]
#[derive(Debug, Clone, Deserialize)]
pub struct UpsertCameraAlertRuleInput {
    pub camera_id: i64,
    #[serde(default = "def_zone")] pub zone_name: String,
    #[serde(default = "def_6")] pub loitering_time_sec: i64,
    #[serde(default = "def_3")] pub zone_inertia_frames: i64,
    #[serde(default = "def_trip")] pub tripwire_direction: String,
    #[serde(default = "def_55")] pub min_score_pct: i64,
    #[serde(default = "def_72")] pub median_threshold_pct: i64,
    #[serde(default = "def_900")] pub min_area_px: i64,
    #[serde(default = "def_180k")] pub max_area_px: i64,
    #[serde(default)] pub vlm_verify_enabled: bool,
    #[serde(default = "def_vlm")] pub vlm_endpoint_local: String,
    #[serde(default = "def_true")] pub vlm_fail_open_alert: bool,
    #[serde(default = "def_120")] pub alert_cooldown_sec: i64,
    #[serde(default = "def_45")] pub burst_group_window_sec: i64,
    #[serde(default = "def_180")] pub stationary_suppress_sec: i64,
    #[serde(default = "def_closed")] pub arm_schedule_mode: String,
    #[serde(default = "def_30")] pub arm_grace_after_close_min: i64,
    #[serde(default = "def_20")] pub disarm_grace_before_open_min: i64,
    #[serde(default = "def_hhmm")] pub fail_closed_arm_utc_hhmm: String,
    #[serde(default = "def_30")] pub stream_loss_timeout_sec: i64,
    #[serde(default = "def_true")] pub tamper_detect_enabled: bool,
    #[serde(default = "def_80")] pub storage_wear_warn_pct: i64,
    #[serde(default = "def_true")] pub dsgvo_purge_watchdog_enabled: bool,
    #[serde(default = "def_10")] pub pre_capture_sec: i64,
    #[serde(default = "def_20")] pub post_capture_sec: i64,
    #[serde(default = "def_sev")] pub severity: String,
    #[serde(default)] pub notify_channels: Vec<String>,
    #[serde(default = "def_true")] pub enabled: bool,
}

#[derive(Debug, Clone, Deserialize)]
pub struct CreateLegalHoldInput {
    pub camera_id: i64,
    pub incident_ref: String,
    #[serde(default = "def_basis")] pub legal_basis: String,
    #[serde(default)] pub clip_rel_path: String,
    #[serde(default)] pub clip_start_utc: String,
    #[serde(default)] pub clip_end_utc: String,
    #[serde(default)] pub locked_by_email: String,
    #[serde(default = "def_hold_until")] pub max_hold_until: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct ApplyWifiPresetInput {
    pub node_id: i64,
    pub preset_slug: String,
    #[serde(default)] pub bw_2g_mhz_override: Option<i64>,
    #[serde(default)] pub tx_power_5g_dbm_override: Option<i64>,
    #[serde(default)] pub min_rssi_kick_dbm_override: Option<i64>,
    #[serde(default)] pub instrument_vlan_airgapped_override: Option<bool>,
    #[serde(default)] pub eduroam_enabled_override: Option<bool>,
    #[serde(default)] pub eduroam_radsec_host: String,
}

fn def_zone() -> String { "entry_perimeter".to_owned() }
fn def_trip() -> String { "a_to_b".to_owned() }
fn def_vlm() -> String { "http://127.0.0.1:11434/api/generate".to_owned() }
fn def_closed() -> String { "closed_hours".to_owned() }
fn def_hhmm() -> String { "01:30".to_owned() }
fn def_sev() -> String { "suspicious".to_owned() }
fn def_basis() -> String { "art6_1f_beweissicherung".to_owned() }
fn def_hold_until() -> String { "2027-03-15".to_owned() }
fn def_true() -> bool { true }
fn def_3() -> i64 { 3 }
fn def_6() -> i64 { 6 }
fn def_10() -> i64 { 10 }
fn def_20() -> i64 { 20 }
fn def_30() -> i64 { 30 }
fn def_45() -> i64 { 45 }
fn def_55() -> i64 { 55 }
fn def_72() -> i64 { 72 }
fn def_80() -> i64 { 80 }
fn def_120() -> i64 { 120 }
fn def_180() -> i64 { 180 }
fn def_900() -> i64 { 900 }
fn def_180k() -> i64 { 180_000 }

fn is_local_or_tailnet_url(url: &str) -> bool {
    let raw = url.trim();
    let rest = if let Some(r) = raw.strip_prefix("http://") {
        r
    } else if let Some(r) = raw.strip_prefix("https://") {
        r
    } else {
        return false;
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    if authority.is_empty()
        || authority.contains('@')
        || authority.chars().any(|c| c.is_whitespace() || c.is_control())
    {
        return false;
    }
    let host = if let Some(after_open) = authority.strip_prefix('[') {
        let Some((v6, rem)) = after_open.split_once(']') else { return false };
        if !rem.is_empty() && !rem.starts_with(':') {
            return false;
        }
        v6
    } else {
        authority.split(':').next().unwrap_or("")
    };
    if host.eq_ignore_ascii_case("localhost") {
        return true;
    }
    match host.parse::<IpAddr>() {
        Ok(IpAddr::V4(v4)) => {
            let o = v4.octets();
            v4.is_loopback() || v4.is_private() || (o[0] == 100 && (o[1] & 0b1100_0000) == 64)
        }
        Ok(IpAddr::V6(v6)) => v6.is_loopback() || (v6.segments()[0] & 0xfe00) == 0xfc00,
        Err(_) => false,
    }
}

impl StateraDb {
    fn assert_camera_owned(&self, company_id: u64, camera_id: i64) -> Result<(), StoreError> {
        let found: Option<i64> = self
            .conn
            .query_row(
                "SELECT id FROM edge_cameras WHERE id = ?1 AND company_id = ?2",
                params![camera_id, to_i64(company_id)?],
                |r| r.get(0),
            )
            .optional()?;
        if found.is_none() {
            return Err(StoreError::NotFound(format!("edge camera #{camera_id}")));
        }
        Ok(())
    }

    pub fn upsert_camera_alert_rule(
        &mut self,
        company_id: u64,
        inp: &UpsertCameraAlertRuleInput,
    ) -> Result<i64, StoreError> {
        self.assert_camera_owned(company_id, inp.camera_id)?;
        if inp.vlm_verify_enabled && !is_local_or_tailnet_url(&inp.vlm_endpoint_local) {
            return Err(StoreError::Integrity(
                "DSGVO local-only VLM block: vlm_endpoint_local MUST target localhost/RFC1918/Tailscale (zero cloud frame egress)".to_owned(),
            ));
        }
        if inp.alert_cooldown_sec < 5 {
            return Err(StoreError::Integrity("alert_cooldown_sec must be >= 5s to prevent alert storms".to_owned()));
        }
        let now = Utc::now().to_rfc3339();
        let chans = serde_json::to_string(&inp.notify_channels).unwrap_or_else(|_| "[]".to_owned());
        self.conn.execute(
            "INSERT INTO edge_camera_alert_rules
                (company_id, camera_id, zone_name, loitering_time_sec, zone_inertia_frames,
                 tripwire_direction, min_score_pct, median_threshold_pct, min_area_px, max_area_px,
                 vlm_verify_enabled, vlm_endpoint_local, vlm_fail_open_alert, alert_cooldown_sec,
                 burst_group_window_sec, stationary_suppress_sec, arm_schedule_mode,
                 arm_grace_after_close_min, disarm_grace_before_open_min, fail_closed_arm_utc_hhmm,
                 stream_loss_timeout_sec, tamper_detect_enabled, storage_wear_warn_pct,
                 dsgvo_purge_watchdog_enabled, pre_capture_sec, post_capture_sec, severity,
                 notify_channels_json, enabled, updated_at)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18,?19,?20,?21,?22,?23,?24,?25,?26,?27,?28,?29,?30)
             ON CONFLICT(company_id, camera_id, zone_name) DO UPDATE SET
                loitering_time_sec = excluded.loitering_time_sec, zone_inertia_frames = excluded.zone_inertia_frames,
                tripwire_direction = excluded.tripwire_direction, min_score_pct = excluded.min_score_pct,
                median_threshold_pct = excluded.median_threshold_pct, min_area_px = excluded.min_area_px,
                max_area_px = excluded.max_area_px, vlm_verify_enabled = excluded.vlm_verify_enabled,
                vlm_endpoint_local = excluded.vlm_endpoint_local, vlm_fail_open_alert = excluded.vlm_fail_open_alert,
                alert_cooldown_sec = excluded.alert_cooldown_sec, burst_group_window_sec = excluded.burst_group_window_sec,
                stationary_suppress_sec = excluded.stationary_suppress_sec, arm_schedule_mode = excluded.arm_schedule_mode,
                arm_grace_after_close_min = excluded.arm_grace_after_close_min,
                disarm_grace_before_open_min = excluded.disarm_grace_before_open_min,
                fail_closed_arm_utc_hhmm = excluded.fail_closed_arm_utc_hhmm,
                stream_loss_timeout_sec = excluded.stream_loss_timeout_sec,
                tamper_detect_enabled = excluded.tamper_detect_enabled,
                storage_wear_warn_pct = excluded.storage_wear_warn_pct,
                dsgvo_purge_watchdog_enabled = excluded.dsgvo_purge_watchdog_enabled,
                pre_capture_sec = excluded.pre_capture_sec, post_capture_sec = excluded.post_capture_sec,
                severity = excluded.severity, notify_channels_json = excluded.notify_channels_json,
                enabled = excluded.enabled, updated_at = excluded.updated_at",
            params![
                to_i64(company_id)?, inp.camera_id, inp.zone_name.trim(), inp.loitering_time_sec,
                inp.zone_inertia_frames, inp.tripwire_direction.trim(), inp.min_score_pct,
                inp.median_threshold_pct, inp.min_area_px, inp.max_area_px,
                i32::from(inp.vlm_verify_enabled), inp.vlm_endpoint_local.trim(),
                i32::from(inp.vlm_fail_open_alert), inp.alert_cooldown_sec, inp.burst_group_window_sec,
                inp.stationary_suppress_sec, inp.arm_schedule_mode.trim(), inp.arm_grace_after_close_min,
                inp.disarm_grace_before_open_min, inp.fail_closed_arm_utc_hhmm.trim(),
                inp.stream_loss_timeout_sec, i32::from(inp.tamper_detect_enabled),
                inp.storage_wear_warn_pct, i32::from(inp.dsgvo_purge_watchdog_enabled),
                inp.pre_capture_sec, inp.post_capture_sec, inp.severity.trim(), chans,
                i32::from(inp.enabled), now,
            ],
        )?;
        let id: i64 = self.conn.query_row(
            "SELECT id FROM edge_camera_alert_rules WHERE company_id = ?1 AND camera_id = ?2 AND zone_name = ?3",
            params![to_i64(company_id)?, inp.camera_id, inp.zone_name.trim()],
            |r| r.get(0),
        )?;
        Ok(id)
    }

    pub fn create_camera_legal_hold(
        &mut self,
        company_id: u64,
        inp: &CreateLegalHoldInput,
    ) -> Result<(i64, String), StoreError> {
        self.assert_camera_owned(company_id, inp.camera_id)?;
        if inp.incident_ref.trim().is_empty() {
            return Err(StoreError::Integrity(
                "DSGVO Art. 6(1)(f) Legal Hold requires a documented incident_ref / police report number".to_owned(),
            ));
        }
        let now = Utc::now().to_rfc3339();
        let clip_sha = sha3_256_hex(
            format!("legal_hold|{}|{}|{}|{}", inp.camera_id, inp.incident_ref.trim(), inp.clip_start_utc, now).as_bytes(),
        );
        self.conn.execute(
            "INSERT INTO edge_camera_legal_holds
                (company_id, camera_id, incident_ref, legal_basis, clip_rel_path, clip_start_utc,
                 clip_end_utc, clip_sha3_256, locked_by_email, max_hold_until, created_at)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11)",
            params![
                to_i64(company_id)?, inp.camera_id, inp.incident_ref.trim(), inp.legal_basis.trim(),
                inp.clip_rel_path.trim(), inp.clip_start_utc.trim(), inp.clip_end_utc.trim(),
                clip_sha, inp.locked_by_email.trim(), inp.max_hold_until.trim(), now,
            ],
        )?;
        Ok((self.conn.last_insert_rowid(), clip_sha))
    }

    /// Apply a canonical RF/QoS/VLAN/`eduroam` tuning preset (plus optional overrides) to any Wi-Fi node,
    /// enforcing 2.4 GHz `<= 20 MHz` discipline and computing honest vendor capability degradations.
    pub fn apply_wifi_tuning_preset(
        &mut self,
        company_id: u64,
        inp: &ApplyWifiPresetInput,
    ) -> Result<WifiTuningProfileRow, StoreError> {
        let preset = find_wifi_preset(inp.preset_slug.trim())
            .ok_or_else(|| StoreError::Integrity(format!("Unknown Wi-Fi preset '{}'", inp.preset_slug)))?;
        let bw_2g = inp.bw_2g_mhz_override.unwrap_or(preset.bw_2g_mhz);
        if bw_2g != 20 {
            return Err(StoreError::Integrity(
                "RF hygiene block: 2.4 GHz channel width must be 20 MHz (40 MHz causes severe adjacent-channel collapse)".to_owned(),
            ));
        }
        let vendor: String = self
            .conn
            .query_row(
                "SELECT vendor FROM edge_wifi_nodes WHERE id = ?1 AND company_id = ?2",
                params![inp.node_id, to_i64(company_id)?],
                |r| r.get(0),
            )
            .optional()?
            .ok_or_else(|| StoreError::NotFound(format!("edge Wi-Fi node #{}", inp.node_id)))?;
        let tx_5g = inp.tx_power_5g_dbm_override.unwrap_or(preset.tx_power_5g_dbm);
        if !(1..=30).contains(&tx_5g) {
            return Err(StoreError::Integrity("ETSI RF block: tx_power_5g_dbm must be within 1..=30 dBm".to_owned()));
        }
        let rssi_kick = inp.min_rssi_kick_dbm_override.unwrap_or(preset.min_rssi_kick_dbm);
        if !(-95..=-40).contains(&rssi_kick) || rssi_kick > preset.min_rssi_assoc_dbm {
            return Err(StoreError::Integrity(format!(
                "RF block: min_rssi_kick_dbm must be within -95..={} dBm (<= assoc threshold)",
                preset.min_rssi_assoc_dbm
            )));
        }
        let airgap = inp.instrument_vlan_airgapped_override.unwrap_or(preset.instrument_vlan_airgapped);
        let eduroam = inp.eduroam_enabled_override.unwrap_or(preset.eduroam_enabled);
        let degraded = vendor_degraded_knobs(&vendor, eduroam, airgap);
        let deg_json = serde_json::to_string(&degraded).unwrap_or_else(|_| "[]".to_owned());
        let now = Utc::now().to_rfc3339();
        let cfg_sha = sha3_256_hex(
            format!("wifi.tune|{}|{}|2g:{}|5g:{}|kick:{}|airgap:{}|eduroam:{}", inp.node_id, preset.slug, bw_2g, tx_5g, rssi_kick, airgap, eduroam).as_bytes(),
        );
        self.conn.execute(
            "INSERT INTO edge_wifi_tuning_profiles
                (company_id, node_id, place_kind, preset_slug, country_code, band_2g_enabled, bw_2g_mhz,
                 tx_power_2g_dbm, band_5g_enabled, bw_5g_mhz, dfs_enabled, dfs_avoid_weather_ch,
                 tx_power_5g_dbm, band_6g_enabled, bw_6g_mhz, min_rssi_assoc_dbm, min_rssi_kick_dbm,
                 dot11r_ft_enabled, dot11k_rrm_enabled, dot11v_btm_enabled, band_steering_mode,
                 max_clients_per_radio, sqm_enabled, sqm_qdisc, sqm_diffserv, pos_or_lab_dscp,
                 instrument_vlan_id, instrument_vlan_airgapped, mdns_reflector_enabled,
                 eduroam_enabled, eduroam_wpa3_mode, eduroam_radsec_host, desired_config_sha3,
                 degraded_knobs_json, updated_at)
             VALUES (?1,?2,?3,?4,'DE',1,?5,?6,1,?7,?8,1,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18,1,?19,?20,?21,?22,?23,?24,?25,?26,?27,?28,?29,?30)
             ON CONFLICT(company_id, node_id) DO UPDATE SET
                place_kind = excluded.place_kind, preset_slug = excluded.preset_slug, bw_2g_mhz = excluded.bw_2g_mhz,
                tx_power_2g_dbm = excluded.tx_power_2g_dbm, bw_5g_mhz = excluded.bw_5g_mhz, dfs_enabled = excluded.dfs_enabled,
                tx_power_5g_dbm = excluded.tx_power_5g_dbm, band_6g_enabled = excluded.band_6g_enabled,
                bw_6g_mhz = excluded.bw_6g_mhz, min_rssi_assoc_dbm = excluded.min_rssi_assoc_dbm,
                min_rssi_kick_dbm = excluded.min_rssi_kick_dbm, dot11r_ft_enabled = excluded.dot11r_ft_enabled,
                dot11k_rrm_enabled = excluded.dot11k_rrm_enabled, dot11v_btm_enabled = excluded.dot11v_btm_enabled,
                band_steering_mode = excluded.band_steering_mode, max_clients_per_radio = excluded.max_clients_per_radio,
                sqm_qdisc = excluded.sqm_qdisc, sqm_diffserv = excluded.sqm_diffserv,
                pos_or_lab_dscp = excluded.pos_or_lab_dscp, instrument_vlan_id = excluded.instrument_vlan_id,
                instrument_vlan_airgapped = excluded.instrument_vlan_airgapped,
                mdns_reflector_enabled = excluded.mdns_reflector_enabled, eduroam_enabled = excluded.eduroam_enabled,
                eduroam_wpa3_mode = excluded.eduroam_wpa3_mode, eduroam_radsec_host = excluded.eduroam_radsec_host,
                desired_config_sha3 = excluded.desired_config_sha3, degraded_knobs_json = excluded.degraded_knobs_json,
                updated_at = excluded.updated_at",
            params![
                to_i64(company_id)?, inp.node_id, preset.place_kind, preset.slug, bw_2g,
                preset.tx_power_2g_dbm, preset.bw_5g_mhz, i32::from(preset.dfs_enabled), tx_5g,
                i32::from(preset.band_6g_enabled), preset.bw_6g_mhz, preset.min_rssi_assoc_dbm, rssi_kick,
                i32::from(preset.dot11r_ft_enabled), i32::from(preset.dot11k_rrm_enabled),
                i32::from(preset.dot11v_btm_enabled), preset.band_steering_mode, preset.max_clients_per_radio,
                preset.sqm_qdisc, preset.sqm_diffserv, preset.pos_or_lab_dscp, preset.instrument_vlan_id,
                i32::from(airgap), i32::from(preset.mdns_reflector_enabled), i32::from(eduroam),
                preset.eduroam_wpa3_mode, inp.eduroam_radsec_host.trim(), &cfg_sha[..16], deg_json, now,
            ],
        )?;
        let ov = self.edge_tuning_overview(company_id)?;
        ov.wifi_tuning_profiles
            .into_iter()
            .find(|p| p.node_id == inp.node_id)
            .ok_or_else(|| StoreError::Integrity("Wi-Fi tuning profile not persisted".to_owned()))
    }

    pub fn edge_tuning_overview(&self, company_id: u64) -> Result<EdgeTuningOverview, StoreError> {
        let mut rs = self.conn.prepare(
            "SELECT id, camera_id, zone_name, loitering_time_sec, zone_inertia_frames, tripwire_direction,
                    min_score_pct, median_threshold_pct, min_area_px, max_area_px, vlm_verify_enabled,
                    vlm_endpoint_local, vlm_fail_open_alert, alert_cooldown_sec, burst_group_window_sec,
                    stationary_suppress_sec, arm_schedule_mode, arm_grace_after_close_min,
                    disarm_grace_before_open_min, fail_closed_arm_utc_hhmm, stream_loss_timeout_sec,
                    tamper_detect_enabled, storage_wear_warn_pct, dsgvo_purge_watchdog_enabled,
                    pre_capture_sec, post_capture_sec, severity, notify_channels_json, enabled, updated_at
             FROM edge_camera_alert_rules WHERE company_id = ?1 ORDER BY camera_id ASC, id ASC",
        )?;
        let alert_rules: Vec<CameraAlertRuleRow> = rs
            .query_map(params![to_i64(company_id)?], |r| {
                let raw_ch: String = r.get(27)?;
                Ok(CameraAlertRuleRow {
                    id: r.get(0)?, camera_id: r.get(1)?, zone_name: r.get(2)?,
                    loitering_time_sec: r.get(3)?, zone_inertia_frames: r.get(4)?,
                    tripwire_direction: r.get(5)?, min_score_pct: r.get(6)?,
                    median_threshold_pct: r.get(7)?, min_area_px: r.get(8)?, max_area_px: r.get(9)?,
                    vlm_verify_enabled: r.get::<_, i32>(10)? != 0, vlm_endpoint_local: r.get(11)?,
                    vlm_fail_open_alert: r.get::<_, i32>(12)? != 0, alert_cooldown_sec: r.get(13)?,
                    burst_group_window_sec: r.get(14)?, stationary_suppress_sec: r.get(15)?,
                    arm_schedule_mode: r.get(16)?, arm_grace_after_close_min: r.get(17)?,
                    disarm_grace_before_open_min: r.get(18)?, fail_closed_arm_utc_hhmm: r.get(19)?,
                    stream_loss_timeout_sec: r.get(20)?, tamper_detect_enabled: r.get::<_, i32>(21)? != 0,
                    storage_wear_warn_pct: r.get(22)?, dsgvo_purge_watchdog_enabled: r.get::<_, i32>(23)? != 0,
                    pre_capture_sec: r.get(24)?, post_capture_sec: r.get(25)?, severity: r.get(26)?,
                    notify_channels: serde_json::from_str(&raw_ch).unwrap_or_default(),
                    enabled: r.get::<_, i32>(28)? != 0, updated_at: r.get(29)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;

        let mut hs = self.conn.prepare(
            "SELECT id, camera_id, incident_ref, legal_basis, clip_rel_path, clip_start_utc,
                    clip_end_utc, clip_sha3_256, locked_by_email, max_hold_until, released_at, created_at
             FROM edge_camera_legal_holds WHERE company_id = ?1 ORDER BY id DESC LIMIT 40",
        )?;
        let legal_holds: Vec<CameraLegalHoldRow> = hs
            .query_map(params![to_i64(company_id)?], |r| {
                Ok(CameraLegalHoldRow {
                    id: r.get(0)?, camera_id: r.get(1)?, incident_ref: r.get(2)?, legal_basis: r.get(3)?,
                    clip_rel_path: r.get(4)?, clip_start_utc: r.get(5)?, clip_end_utc: r.get(6)?,
                    clip_sha3_256: r.get(7)?, locked_by_email: r.get(8)?, max_hold_until: r.get(9)?,
                    released_at: r.get(10)?, created_at: r.get(11)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;

        let mut ws = self.conn.prepare(
            "SELECT id, node_id, place_kind, preset_slug, country_code, band_2g_enabled, bw_2g_mhz,
                    tx_power_2g_dbm, band_5g_enabled, bw_5g_mhz, dfs_enabled, dfs_avoid_weather_ch,
                    tx_power_5g_dbm, band_6g_enabled, bw_6g_mhz, min_rssi_assoc_dbm, min_rssi_kick_dbm,
                    dot11r_ft_enabled, dot11k_rrm_enabled, dot11v_btm_enabled, band_steering_mode,
                    max_clients_per_radio, sqm_enabled, sqm_qdisc, sqm_diffserv, pos_or_lab_dscp,
                    instrument_vlan_id, instrument_vlan_airgapped, mdns_reflector_enabled,
                    eduroam_enabled, eduroam_wpa3_mode, eduroam_radsec_host, desired_config_sha3,
                    degraded_knobs_json, updated_at
             FROM edge_wifi_tuning_profiles WHERE company_id = ?1 ORDER BY node_id ASC",
        )?;
        let wifi_tuning_profiles: Vec<WifiTuningProfileRow> = ws
            .query_map(params![to_i64(company_id)?], |r| {
                let raw_deg: String = r.get(33)?;
                Ok(WifiTuningProfileRow {
                    id: r.get(0)?, node_id: r.get(1)?, place_kind: r.get(2)?, preset_slug: r.get(3)?,
                    country_code: r.get(4)?, band_2g_enabled: r.get::<_, i32>(5)? != 0, bw_2g_mhz: r.get(6)?,
                    tx_power_2g_dbm: r.get(7)?, band_5g_enabled: r.get::<_, i32>(8)? != 0, bw_5g_mhz: r.get(9)?,
                    dfs_enabled: r.get::<_, i32>(10)? != 0, dfs_avoid_weather_ch: r.get::<_, i32>(11)? != 0,
                    tx_power_5g_dbm: r.get(12)?, band_6g_enabled: r.get::<_, i32>(13)? != 0, bw_6g_mhz: r.get(14)?,
                    min_rssi_assoc_dbm: r.get(15)?, min_rssi_kick_dbm: r.get(16)?,
                    dot11r_ft_enabled: r.get::<_, i32>(17)? != 0, dot11k_rrm_enabled: r.get::<_, i32>(18)? != 0,
                    dot11v_btm_enabled: r.get::<_, i32>(19)? != 0, band_steering_mode: r.get(20)?,
                    max_clients_per_radio: r.get(21)?, sqm_enabled: r.get::<_, i32>(22)? != 0,
                    sqm_qdisc: r.get(23)?, sqm_diffserv: r.get(24)?, pos_or_lab_dscp: r.get(25)?,
                    instrument_vlan_id: r.get(26)?, instrument_vlan_airgapped: r.get::<_, i32>(27)? != 0,
                    mdns_reflector_enabled: r.get::<_, i32>(28)? != 0, eduroam_enabled: r.get::<_, i32>(29)? != 0,
                    eduroam_wpa3_mode: r.get(30)?, eduroam_radsec_host: r.get(31)?,
                    desired_config_sha3: r.get(32)?,
                    degraded_knobs: serde_json::from_str(&raw_deg).unwrap_or_default(),
                    updated_at: r.get(34)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;

        Ok(EdgeTuningOverview { alert_rules, legal_holds, wifi_tuning_profiles })
    }
}
