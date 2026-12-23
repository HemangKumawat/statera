//! Deterministic pure-Rust engines for:
//! 1. Scientific instrument raw-file auto-sorting (`.czi`, `.lif`, `.nd2`, `.ome.zarr`, `.h5`, `.nxs`,
//!    `.ims`, `.dm4`, `.fif`, `.mzml`) into canonical FAIR / DFG 10-year archive paths or `_quarantine/`.
//! 2. German `TRGS 510` chemical storage compatibility checks (`GefStoffV § 6 Abs. 12`).
//! 3. Unified multi-venue & university campus Wi-Fi RF/QoS tuning presets and vendor capability degradation.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AutoSortRequest {
    pub company_slug: String,
    pub instrument_code: String,
    pub original_filename: String,
    pub active_booking_grant: Option<String>,
    pub active_booking_project: Option<String>,
    pub active_booking_sample: Option<String>,
    pub operator_short: String,
    pub acq_utc_iso: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AutoSortDecision {
    pub source_format: String,
    pub ecosystem: String,
    pub resolved_grant: String,
    pub resolved_project: String,
    pub resolved_sample: String,
    pub resolved_eln: String,
    pub canonical_rel_path: String,
    pub derived_zarr_path: String,
    pub ingest_state: String,
    pub quarantine_reason: String,
    pub recommended_pipeline: String,
}

#[expect(
    clippy::struct_excessive_bools,
    reason = "Static RF/QoS/VLAN/eduroam tuning preset exposes independent boolean toggles"
)]
#[derive(Debug, Clone, Serialize)]
pub struct WifiPresetSpec {
    pub slug: &'static str,
    pub name: &'static str,
    pub place_kind: &'static str,
    pub summary: &'static str,
    pub bw_2g_mhz: i64,
    pub tx_power_2g_dbm: i64,
    pub bw_5g_mhz: i64,
    pub dfs_enabled: bool,
    pub tx_power_5g_dbm: i64,
    pub band_6g_enabled: bool,
    pub bw_6g_mhz: i64,
    pub min_rssi_assoc_dbm: i64,
    pub min_rssi_kick_dbm: i64,
    pub dot11r_ft_enabled: bool,
    pub dot11k_rrm_enabled: bool,
    pub dot11v_btm_enabled: bool,
    pub band_steering_mode: &'static str,
    pub max_clients_per_radio: i64,
    pub sqm_qdisc: &'static str,
    pub sqm_diffserv: &'static str,
    pub pos_or_lab_dscp: &'static str,
    pub instrument_vlan_id: i64,
    pub instrument_vlan_airgapped: bool,
    pub mdns_reflector_enabled: bool,
    pub eduroam_enabled: bool,
    pub eduroam_wpa3_mode: &'static str,
}

pub const WIFI_TUNING_PRESETS: &[WifiPresetSpec] = &[
    WifiPresetSpec {
        slug: "office_campus_standard",
        name: "Office & General Venue Standard Wi-Fi",
        place_kind: "office",
        summary: "Balanced 20MHz 2.4G + 40MHz 5G DFS, isolated Guest VLAN, SQM cake bufferbloat control & zero-PII midnight HMAC roll-up.",
        bw_2g_mhz: 20, tx_power_2g_dbm: 12, bw_5g_mhz: 40, dfs_enabled: true, tx_power_5g_dbm: 17,
        band_6g_enabled: false, bw_6g_mhz: 80, min_rssi_assoc_dbm: -75, min_rssi_kick_dbm: -80,
        dot11r_ft_enabled: true, dot11k_rrm_enabled: true, dot11v_btm_enabled: true,
        band_steering_mode: "prefer_5g", max_clients_per_radio: 45, sqm_qdisc: "cake",
        sqm_diffserv: "diffserv4", pos_or_lab_dscp: "AF41", instrument_vlan_id: 20,
        instrument_vlan_airgapped: false, mdns_reflector_enabled: true, eduroam_enabled: false,
        eduroam_wpa3_mode: "off",
    },
    WifiPresetSpec {
        slug: "restaurant_pos_guest",
        name: "Restaurant POS + Guest Wi-Fi (DE Gastro)",
        place_kind: "restaurant",
        summary: "2.4 GHz 20MHz-only, 5 GHz 40MHz DFS, POS VLAN DSCP EF, isolated Guest LAN with 1 GB/day + 1 Mbit/s cake FUP.",
        bw_2g_mhz: 20, tx_power_2g_dbm: 11, bw_5g_mhz: 40, dfs_enabled: true, tx_power_5g_dbm: 17,
        band_6g_enabled: false, bw_6g_mhz: 80, min_rssi_assoc_dbm: -74, min_rssi_kick_dbm: -78,
        dot11r_ft_enabled: true, dot11k_rrm_enabled: true, dot11v_btm_enabled: true,
        band_steering_mode: "prefer_5g", max_clients_per_radio: 50, sqm_qdisc: "cake",
        sqm_diffserv: "diffserv4", pos_or_lab_dscp: "EF", instrument_vlan_id: 20,
        instrument_vlan_airgapped: false, mdns_reflector_enabled: true, eduroam_enabled: false,
        eduroam_wpa3_mode: "off",
    },
    WifiPresetSpec {
        slug: "banquet_high_density",
        name: "Banquet Hall & Retreat High-Density (150–400p)",
        place_kind: "banquet_hall",
        summary: "Small cells (8 dBm 2.4G / 14 dBm 5G), aggressive sticky-client kick (-70/-74 dBm), force 5G BTM & AV livestream AF41 priority.",
        bw_2g_mhz: 20, tx_power_2g_dbm: 8, bw_5g_mhz: 20, dfs_enabled: true, tx_power_5g_dbm: 14,
        band_6g_enabled: true, bw_6g_mhz: 80, min_rssi_assoc_dbm: -70, min_rssi_kick_dbm: -74,
        dot11r_ft_enabled: false, dot11k_rrm_enabled: true, dot11v_btm_enabled: true,
        band_steering_mode: "force_5g_btm", max_clients_per_radio: 65, sqm_qdisc: "cake",
        sqm_diffserv: "diffserv4", pos_or_lab_dscp: "AF41", instrument_vlan_id: 25,
        instrument_vlan_airgapped: false, mdns_reflector_enabled: true, eduroam_enabled: false,
        eduroam_wpa3_mode: "off",
    },
    WifiPresetSpec {
        slug: "campus_lecture_eduroam",
        name: "University Lecture Hall & Library (eduroam 802.1X)",
        place_kind: "university_lecture",
        summary: "WPA3-Enterprise eduroam (RadSec :2083 + dynamic VLAN), 802.11r/k/v fast roam, mDNS blocked, high-density 40MHz 5G + 80MHz 6G.",
        bw_2g_mhz: 20, tx_power_2g_dbm: 9, bw_5g_mhz: 40, dfs_enabled: true, tx_power_5g_dbm: 15,
        band_6g_enabled: true, bw_6g_mhz: 80, min_rssi_assoc_dbm: -72, min_rssi_kick_dbm: -76,
        dot11r_ft_enabled: true, dot11k_rrm_enabled: true, dot11v_btm_enabled: true,
        band_steering_mode: "force_5g_btm", max_clients_per_radio: 75, sqm_qdisc: "cake",
        sqm_diffserv: "diffserv4", pos_or_lab_dscp: "AF41", instrument_vlan_id: 50,
        instrument_vlan_airgapped: false, mdns_reflector_enabled: false, eduroam_enabled: true,
        eduroam_wpa3_mode: "wpa3_eap_only",
    },
    WifiPresetSpec {
        slug: "research_lab_airgap",
        name: "Research & Microscopy Lab (Air-Gapped Instrument VLAN)",
        place_kind: "research_lab",
        summary: "Air-gapped VLAN 50 (0 WAN — allows only Statera Ingest & NTP for microscopes/controllers), 80/160MHz 5/6GHz for TB dataset pulls.",
        bw_2g_mhz: 20, tx_power_2g_dbm: 11, bw_5g_mhz: 80, dfs_enabled: true, tx_power_5g_dbm: 17,
        band_6g_enabled: true, bw_6g_mhz: 160, min_rssi_assoc_dbm: -75, min_rssi_kick_dbm: -80,
        dot11r_ft_enabled: true, dot11k_rrm_enabled: true, dot11v_btm_enabled: true,
        band_steering_mode: "prefer_5g", max_clients_per_radio: 40, sqm_qdisc: "cake",
        sqm_diffserv: "diffserv4", pos_or_lab_dscp: "AF41", instrument_vlan_id: 50,
        instrument_vlan_airgapped: true, mdns_reflector_enabled: true, eduroam_enabled: true,
        eduroam_wpa3_mode: "transition",
    },
    WifiPresetSpec {
        slug: "ngo_small_office_soho",
        name: "NGO Chapter Center / Office (FRITZ!Box + OpenWrt)",
        place_kind: "ngo_center",
        summary: "Balanced 20MHz 2.4G + 40MHz 5G, livestream upload SQM protection, isolated Guest LAN4 & zero-PII midnight HMAC roll-up.",
        bw_2g_mhz: 20, tx_power_2g_dbm: 14, bw_5g_mhz: 40, dfs_enabled: true, tx_power_5g_dbm: 17,
        band_6g_enabled: false, bw_6g_mhz: 80, min_rssi_assoc_dbm: -76, min_rssi_kick_dbm: -80,
        dot11r_ft_enabled: false, dot11k_rrm_enabled: true, dot11v_btm_enabled: true,
        band_steering_mode: "prefer_5g", max_clients_per_radio: 35, sqm_qdisc: "cake",
        sqm_diffserv: "diffserv4", pos_or_lab_dscp: "AF41", instrument_vlan_id: 20,
        instrument_vlan_airgapped: false, mdns_reflector_enabled: true, eduroam_enabled: false,
        eduroam_wpa3_mode: "off",
    },
];

pub fn find_wifi_preset(slug: &str) -> Option<&'static WifiPresetSpec> {
    WIFI_TUNING_PRESETS.iter().find(|p| p.slug == slug)
}

/// Honestly report vendor-specific tuning knobs that are unsupported or degraded on target hardware.
#[must_use]
pub fn vendor_degraded_knobs(vendor: &str, eduroam_enabled: bool, airgap: bool) -> Vec<String> {
    let mut notes = Vec::new();
    match vendor.trim().to_lowercase().as_str() {
        "fritzbox" => {
            notes.push("min_rssi_kick: read-only on FRITZ!OS TR-064 (use OpenWrt LAN4 gateway for kick)".to_owned());
            notes.push("tx_power_dbm: coarse % steps only (100/50/25/12/6%)".to_owned());
            if eduroam_enabled {
                notes.push("eduroam_8021x: unsupported on FRITZ!Box (requires MikroTik/OpenWrt/UniFi/LANCOM)".to_owned());
            }
            if airgap {
                notes.push("instrument_vlan_airgap: FRITZ!Box has no 802.1Q VLANs (use managed switch/MikroTik)".to_owned());
            }
        }
        "mikrotik" => {
            if eduroam_enabled {
                notes.push("mikrotik_wifi_qcom_ac_check: verify AP bridge mirrors dynamic RADIUS VLAN table when ft-preserve-vlanid=yes".to_owned());
            }
        }
        "unifi" => {
            notes.push("sqm_cake: UniFi APs rely on Gateway Smart Queues (FQ-CoDel)".to_owned());
        }
        _ => {}
    }
    notes
}

fn sanitize_token(raw: &str) -> String {
    let cleaned: String = raw
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
        .collect();
    let trimmed = cleaned.trim_matches('_');
    if trimmed.is_empty() { "unknown".to_owned() } else { trimmed.to_owned() }
}

/// Strictly sanitize an incoming raw instrument filename into a single safe path segment
/// (forbids `/`, `\`, NUL, `..`, leading dots, and anything outside `[A-Za-z0-9._-]`).
fn sanitize_filename(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for c in raw.trim().chars() {
        if c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-') {
            out.push(c);
        } else {
            out.push('_');
        }
    }
    while out.contains("..") {
        out = out.replace("..", "_");
    }
    let trimmed = out.trim_matches(|c| c == '.' || c == '_');
    if trimmed.is_empty() { "unnamed_file".to_owned() } else { trimmed.to_owned() }
}

fn extract_bracket_tag(haystack: &str, prefix: &str) -> Option<String> {
    let needle = format!("[{prefix}:");
    let start = haystack.find(&needle)? + needle.len();
    let rest = &haystack[start..];
    let end = rest.find(']')?;
    let val = rest[..end].trim();
    if val.is_empty() { None } else { Some(sanitize_token(val)) }
}

/// Detect scientific instrument format and return `(format_code, ecosystem, pipeline)`.
#[must_use]
pub fn detect_scientific_format(filename: &str) -> (&'static str, &'static str, &'static str) {
    let trimmed = filename.trim();
    let lower = trimmed.to_ascii_lowercase();
    let ext = std::path::Path::new(trimmed)
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();
    if lower.ends_with(".ome.zarr") || ext == "zarr" {
        ("ome_zarr", "OME-NGFF v0.5", "index_zarr_pyramid_and_datalad")
    } else if ext == "czi" {
        ("czi", "Zeiss LSM/Elyra", "zisraw_xml_extract_and_ome_zarr_convert")
    } else if ext == "lif" {
        ("lif", "Leica LAS X", "split_lif_series_and_ome_zarr_convert")
    } else if ext == "nd2" {
        ("nd2", "Nikon NIS-Elements", "nd2_chunk_extract_and_ome_zarr_convert")
    } else if lower.ends_with(".ome.tif") || lower.ends_with(".ome.tiff") || ext == "tif" || ext == "tiff" {
        ("ome_tif", "OME-TIFF Bioimaging", "ome_xml_extract_and_pyramid")
    } else if matches!(ext.as_str(), "nxs" | "h5" | "hdf5") {
        ("nxs", "HDF5 / NeXus Physics", "native_nexus_nxentry_scrape")
    } else if matches!(ext.as_str(), "dm4" | "mrc") {
        ("dm4", "Electron Microscopy", "em_header_extract_and_quicklook")
    } else if ext == "fif" {
        ("fif", "MEG / EEG Neuromag", "mne_metadata_index")
    } else if matches!(ext.as_str(), "mzml" | "raw") {
        ("mzml", "Mass Spectrometry", "ms_spectrum_index")
    } else {
        ("generic", "Generic Lab Data", "checksum_and_manifest_only")
    }
}

/// Deterministic auto-sorter waterfall for raw scientific instrument datasets.
/// Never silently drops unmatched files: routes them to `_quarantine/{instrument}/` with a clear reason.
#[must_use]
pub fn classify_and_autosort_dataset(req: &AutoSortRequest) -> AutoSortDecision {
    let (fmt, eco, pipe) = detect_scientific_format(&req.original_filename);
    let comp = sanitize_token(&req.company_slug);
    let inst = sanitize_token(&req.instrument_code);
    let op = sanitize_token(&req.operator_short);
    let safe_filename = sanitize_filename(&req.original_filename);
    let ym_raw: String = req.acq_utc_iso.chars().take(7).collect();
    let ym = if ym_raw.len() == 7 { sanitize_token(&ym_raw) } else { "2026-12".to_owned() };
    let ts_compact: String = req
        .acq_utc_iso
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .take(15)
        .collect();

    let tag_grant = extract_bracket_tag(&req.original_filename, "G");
    let tag_sample = extract_bracket_tag(&req.original_filename, "S");
    let tag_eln = extract_bracket_tag(&req.original_filename, "E").unwrap_or_default();

    let grant = tag_grant
        .or_else(|| req.active_booking_grant.as_deref().map(sanitize_token))
        .unwrap_or_default();
    let project = req
        .active_booking_project
        .as_deref()
        .map_or_else(|| "default_project".to_owned(), sanitize_token);
    let sample = tag_sample
        .or_else(|| req.active_booking_sample.as_deref().map(sanitize_token))
        .unwrap_or_else(|| "UNASSIGNED".to_owned());

    if grant.is_empty() || grant == "unknown" {
        return AutoSortDecision {
            source_format: fmt.to_owned(),
            ecosystem: eco.to_owned(),
            resolved_grant: String::new(),
            resolved_project: project,
            resolved_sample: sample,
            resolved_eln: tag_eln,
            canonical_rel_path: format!("/{comp}/_quarantine/{inst}/{safe_filename}"),
            derived_zarr_path: String::new(),
            ingest_state: "quarantined".to_owned(),
            quarantine_reason: "No [G:<grant>] token or matching active booking window; operator 24h triage required".to_owned(),
            recommended_pipeline: pipe.to_owned(),
        };
    }

    let run_dir = format!("/{comp}/{grant}/{project}/{inst}/{ym}/{sample}/{op}_{ts_compact}");
    let derived = if matches!(fmt, "czi" | "lif" | "nd2" | "ome_tif" | "ome_zarr") {
        format!("{run_dir}/derived/image.ome.zarr")
    } else {
        String::new()
    };

    AutoSortDecision {
        source_format: fmt.to_owned(),
        ecosystem: eco.to_owned(),
        resolved_grant: grant,
        resolved_project: project,
        resolved_sample: sample,
        resolved_eln: tag_eln,
        canonical_rel_path: format!("{run_dir}/raw/{safe_filename}"),
        derived_zarr_path: derived,
        ingest_state: if fmt == "ome_zarr" { "zarr_converted" } else { "sorted" }.to_owned(),
        quarantine_reason: String::new(),
        recommended_pipeline: pipe.to_owned(),
    }
}

/// Check German `TRGS 510` chemical co-storage compatibility inside the same cabinet / `work_area`.
/// Returns human-readable incompatibility warnings (empty if safe to store together).
#[must_use]
pub fn check_trgs510_conflicts(new_class: &str, existing_classes: &[String]) -> Vec<String> {
    let nc = new_class.trim().to_uppercase();
    let mut warnings = Vec::new();
    let is_flammable = |c: &str| c == "3" || c == "2A" || c == "2B" || c.starts_with("4.");
    let is_oxidizer = |c: &str| c.starts_with("5.1");
    let is_toxic = |c: &str| c.starts_with("6.1");
    let is_acid_base = |c: &str| c.starts_with('8');

    for ex in existing_classes {
        let ec = ex.trim().to_uppercase();
        if ec == nc {
            continue;
        }
        if (is_flammable(&nc) && is_oxidizer(&ec)) || (is_oxidizer(&nc) && is_flammable(&ec)) {
            warnings.push(format!(
                "TRGS 510 Zusammenlagerungsverbot: class {nc} (flammable/oxidizer) cannot share cabinet with class {ec}"
            ));
        } else if (is_toxic(&nc) && is_acid_base(&ec)) || (is_acid_base(&nc) && is_toxic(&ec)) {
            warnings.push(format!(
                "TRGS 510 Separation Warning: toxic class {nc}/{ec} with corrosive class requires separate containment tray"
            ));
        } else if (nc == "8A" && ec == "8B") || (nc == "8B" && ec == "8A") {
            warnings.push(
                "TRGS 510 Acid/Base Warning: separate combustible/non-combustible corrosives (8A vs 8B)".to_owned(),
            );
        }
    }
    warnings
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn autosort_routes_tagged_czi_and_quarantines_unmatched() {
        let sorted = classify_and_autosort_dataset(&AutoSortRequest {
            company_slug: "uni-berlin".to_owned(),
            instrument_code: "ZEISS-LSM980".to_owned(),
            original_filename: "[G:DFG-SFB1444][S:MOUSE-C04][E:ELN-042]_stack.czi".to_owned(),
            active_booking_grant: None,
            active_booking_project: Some("actin-superres".to_owned()),
            active_booking_sample: None,
            operator_short: "lmueller".to_owned(),
            acq_utc_iso: "2026-12-12T21:00:00Z".to_owned(),
        });
        assert_eq!(sorted.ingest_state, "sorted");
        assert_eq!(sorted.source_format, "czi");
        assert!(sorted.canonical_rel_path.contains("/DFG-SFB1444/actin-superres/ZEISS-LSM980/2026-12/MOUSE-C04/"));
        assert!(sorted.derived_zarr_path.ends_with(".ome.zarr"));

        let quar = classify_and_autosort_dataset(&AutoSortRequest {
            company_slug: "uni-berlin".to_owned(),
            instrument_code: "LEICA-STELLARIS".to_owned(),
            original_filename: "untitled_scan_01.lif".to_owned(),
            active_booking_grant: None,
            active_booking_project: None,
            active_booking_sample: None,
            operator_short: "guest".to_owned(),
            acq_utc_iso: "2026-12-12T21:00:00Z".to_owned(),
        });
        assert_eq!(quar.ingest_state, "quarantined");
        assert!(quar.canonical_rel_path.contains("/_quarantine/LEICA-STELLARIS/"));

        let trgs = check_trgs510_conflicts("3", &["5.1A".to_owned()]);
        assert_eq!(trgs.len(), 1);
    }
}
