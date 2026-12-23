//! Zero-PII demo seed for Phase 18 (`v0.6.0`):
//! - Pro local CCTV alert toggle rules + 1 Art. 6(1)(f) legal hold
//! - Unified multi-venue & university campus Wi-Fi RF/QoS tuning profiles (4 nodes across presets)
//! - Scientific & Research Lab OS (`science-lab-ops`): ELN, `OpenIRIS` bookings, German `GefStoffV`
//!   chemicals, Cryo aliquots, auto-sorted `.czi`/`.nxs`/`_quarantine` runs, and 4 `x_sci.*` add-on hooks.

use crate::db::StateraDb;
use crate::edge_ops_store::UpsertWifiNodeInput;
use crate::edge_tuning_store::{
    ApplyWifiPresetInput, CreateLegalHoldInput, UpsertCameraAlertRuleInput,
};
use crate::science_lab_store::{
    AutoSortDatasetInput, CreateSciBookingInput, RegisterSciHookInput, UpsertChemicalInput,
    UpsertExperimentInput, UpsertSampleInput,
};

impl StateraDb {
    pub(super) fn seed_phase18_demo(&mut self, company_id: u64) {
        // 1. Add a University Research Lab Wi-Fi node so unified dashboard demonstrates all 4 place types
        let lab_wifi_id = self
            .upsert_edge_wifi_node(
                company_id,
                &UpsertWifiNodeInput {
                    venue_name: "Physics & Microscopy Wing (Lab)".to_owned(),
                    name: "MikroTik CRS328 + cAP ax (eduroam + AirGap VLAN 50)".to_owned(),
                    vendor: "mikrotik".to_owned(),
                    mgmt_ip: "10.60.1.1".to_owned(),
                    guest_ssid: "eduroam".to_owned(),
                    pos_vlan_id: 50,
                    pos_vlan_isolated: true,
                    camera_vlan_isolated: true,
                    ap_client_isolation: true,
                    guest_ipv6_disabled: false,
                    dns_piracy_shield: true,
                    captive_portal_kind: "wpa3_eap_radsec".to_owned(),
                    exit_shield: "none".to_owned(),
                    daily_quota_mb: 0,
                    fup_throttle_kbps: 0,
                    midnight_hmac_anon_rollup: true,
                    status: "online".to_owned(),
                    latency_ms: 4,
                    packet_loss_pct: 0,
                    active_clients: 46,
                    throttled_clients: 0,
                    new_mac_arrivals_1h: 12,
                    dns_piracy_blocks_24h: 0,
                    uplink_mbps: 10_000,
                    wan_saturation_mins: 0,
                },
            )
            .unwrap_or(4);

        // 2. Apply unified Wi-Fi tuning presets across existing nodes + lab node
        if let Ok(edge) = self.edge_ops_overview(company_id, None) {
            for node in &edge.wifi_nodes {
                let preset = if node.id == lab_wifi_id {
                    "research_lab_airgap"
                } else if node.venue_name.contains("Lindenhof") {
                    "banquet_high_density"
                } else if node.vendor == "fritzbox" {
                    "ngo_small_office_soho"
                } else {
                    "restaurant_pos_guest"
                };
                let _ = self.apply_wifi_tuning_preset(
                    company_id,
                    &ApplyWifiPresetInput {
                        node_id: node.id,
                        preset_slug: preset.to_owned(),
                        bw_2g_mhz_override: None,
                        tx_power_5g_dbm_override: None,
                        min_rssi_kick_dbm_override: None,
                        instrument_vlan_airgapped_override: None,
                        eduroam_enabled_override: None,
                        eduroam_radsec_host: if node.id == lab_wifi_id {
                            "radsec.uni-berlin.example.de".to_owned()
                        } else {
                            String::new()
                        },
                    },
                );
            }

            // 3. Seed pro Frigate 0.17 local CCTV alert toggle rules + 1 Art. 6(1)(f) legal hold
            if let Some(cam1) = edge.cameras.first() {
                let _ = self.upsert_camera_alert_rule(
                    company_id,
                    &UpsertCameraAlertRuleInput {
                        camera_id: cam1.id,
                        zone_name: "south_entrance_perimeter".to_owned(),
                        loitering_time_sec: 8,
                        zone_inertia_frames: 3,
                        tripwire_direction: "a_to_b".to_owned(),
                        min_score_pct: 55,
                        median_threshold_pct: 74,
                        min_area_px: 1200,
                        max_area_px: 160_000,
                        vlm_verify_enabled: true,
                        vlm_endpoint_local: "http://127.0.0.1:11434/api/generate".to_owned(),
                        vlm_fail_open_alert: true,
                        alert_cooldown_sec: 120,
                        burst_group_window_sec: 45,
                        stationary_suppress_sec: 180,
                        arm_schedule_mode: "pos_zbon_armed".to_owned(),
                        arm_grace_after_close_min: 30,
                        disarm_grace_before_open_min: 20,
                        fail_closed_arm_utc_hhmm: "01:30".to_owned(),
                        stream_loss_timeout_sec: 30,
                        tamper_detect_enabled: true,
                        storage_wear_warn_pct: 80,
                        dsgvo_purge_watchdog_enabled: true,
                        pre_capture_sec: 10,
                        post_capture_sec: 20,
                        severity: "suspicious".to_owned(),
                        notify_channels: vec!["telegram".to_owned(), "ntfy".to_owned()],
                        enabled: true,
                    },
                );
                let _ = self.create_camera_legal_hold(
                    company_id,
                    &CreateLegalHoldInput {
                        camera_id: cam1.id,
                        incident_ref: "POL-BER-2026-11402".to_owned(),
                        legal_basis: "art6_1f_beweissicherung".to_owned(),
                        clip_rel_path: "/srv/nvr/holds/cam1_20261209_0214.mp4".to_owned(),
                        clip_start_utc: "2026-12-09T02:13:50Z".to_owned(),
                        clip_end_utc: "2026-12-09T02:15:10Z".to_owned(),
                        locked_by_email: "owner@statera.demo".to_owned(),
                        max_hold_until: "2027-03-09".to_owned(),
                    },
                );
            }
            if let Some(cam2) = edge.cameras.get(1) {
                let _ = self.upsert_camera_alert_rule(
                    company_id,
                    &UpsertCameraAlertRuleInput {
                        camera_id: cam2.id,
                        zone_name: "delivery_dock_gate".to_owned(),
                        loitering_time_sec: 12,
                        zone_inertia_frames: 4,
                        tripwire_direction: "both".to_owned(),
                        min_score_pct: 50,
                        median_threshold_pct: 70,
                        min_area_px: 1500,
                        max_area_px: 200_000,
                        vlm_verify_enabled: false,
                        vlm_endpoint_local: "http://127.0.0.1:11434/api/generate".to_owned(),
                        vlm_fail_open_alert: true,
                        alert_cooldown_sec: 180,
                        burst_group_window_sec: 60,
                        stationary_suppress_sec: 300,
                        arm_schedule_mode: "closed_hours".to_owned(),
                        arm_grace_after_close_min: 20,
                        disarm_grace_before_open_min: 15,
                        fail_closed_arm_utc_hhmm: "01:30".to_owned(),
                        stream_loss_timeout_sec: 30,
                        tamper_detect_enabled: true,
                        storage_wear_warn_pct: 80,
                        dsgvo_purge_watchdog_enabled: true,
                        pre_capture_sec: 10,
                        post_capture_sec: 20,
                        severity: "warning".to_owned(),
                        notify_channels: vec!["ntfy".to_owned()],
                        enabled: true,
                    },
                );
            }
        }

        // 4. Science & University Lab OS Demo Data
        if let Ok(eln1) = self.upsert_sci_experiment(
            company_id,
            &UpsertExperimentInput {
                eln_code: "ELN-2026-041".to_owned(),
                title: "Airyscan Super-Resolution Actin Filament Dynamics (488nm / 561nm)".to_owned(),
                project_ref: "DFG-SFB1444".to_owned(),
                author_orcid: "0000-0002-1825-0097".to_owned(),
                author_email: "researcher@uni-berlin.example.de".to_owned(),
                body_markdown: "Objective: Plan-Apochromat 63x/1.4 Oil. Laser 488nm @ 1.8%, voxel 0.042um XY / 0.15um Z. Bleaching drift < 3% over 45 frames.".to_owned(),
                linked_sample_ids: vec!["SMP-ACTIN-C04".to_owned()],
                linked_run_ids: vec![],
            },
        ) {
            let _ = self.sign_sci_experiment(company_id, eln1, "pi.supervisor@uni-berlin.example.de");
        }
        let _ = self.upsert_sci_experiment(
            company_id,
            &UpsertExperimentInput {
                eln_code: "ELN-2026-042".to_owned(),
                title: "Cryo-FIB Milling Lamella Preparation & Diffraction Stability Test".to_owned(),
                project_ref: "BMBF-NANO-2026".to_owned(),
                author_orcid: "0000-0002-1825-0097".to_owned(),
                author_email: "researcher@uni-berlin.example.de".to_owned(),
                body_markdown: "Draft run awaiting post-milling tilt series verification before witness lock.".to_owned(),
                linked_sample_ids: vec!["SMP-CRYO-B12".to_owned()],
                linked_run_ids: vec![],
            },
        );

        let _ = self.book_sci_instrument(
            company_id,
            &CreateSciBookingInput {
                instrument_ref: "ZEISS-LSM980-Airyscan".to_owned(),
                place_name: "Optics Lab 101 (Laser Class 3B)".to_owned(),
                user_email: "researcher@uni-berlin.example.de".to_owned(),
                grant_ref: "DFG-SFB1444".to_owned(),
                safety_briefing_ok: true,
                booking_mode: "unassisted".to_owned(),
                slot_start_utc: "2026-12-14T09:00:00Z".to_owned(),
                slot_end_utc: "2026-12-14T12:00:00Z".to_owned(),
                billable_minutes: 180,
                rate_cents_per_hr: 4800,
            },
        );
        let _ = self.book_sci_instrument(
            company_id,
            &CreateSciBookingInput {
                instrument_ref: "JEOL-CRYO-EM-300kV".to_owned(),
                place_name: "EM Core Facility B02".to_owned(),
                user_email: "postdoc@uni-berlin.example.de".to_owned(),
                grant_ref: "BMBF-NANO-2026".to_owned(),
                safety_briefing_ok: true,
                booking_mode: "assisted".to_owned(),
                slot_start_utc: "2026-12-15T13:00:00Z".to_owned(),
                slot_end_utc: "2026-12-15T15:30:00Z".to_owned(),
                billable_minutes: 150,
                rate_cents_per_hr: 9600,
            },
        );

        let _ = self.upsert_sci_chemical_lot(
            company_id,
            &UpsertChemicalInput {
                substance_name: "Ethanol >= 99.8% p.a.".to_owned(),
                cas_number: "64-17-5".to_owned(),
                ghs_pictograms: vec!["GHS02".to_owned(), "GHS07".to_owned()],
                h_statements: vec!["H225".to_owned(), "H319".to_owned()],
                signal_word: "danger".to_owned(),
                cmr_category: "none".to_owned(),
                wgk_class: "1".to_owned(),
                trgs510_storage_class: "3".to_owned(),
                quantity_value: "2.5".to_owned(),
                quantity_unit: "L".to_owned(),
                quantity_band: "1-10kg".to_owned(),
                work_area: "Flammables Cabinet A1 (Optics Lab 101)".to_owned(),
                sds_document_ref: "SDS-ETHANOL-2025.pdf".to_owned(),
                expires_at: "2028-06-30".to_owned(),
            },
        );
        let _ = self.upsert_sci_chemical_lot(
            company_id,
            &UpsertChemicalInput {
                substance_name: "Paraformaldehyde 4% Solution".to_owned(),
                cas_number: "30525-89-4".to_owned(),
                ghs_pictograms: vec!["GHS06".to_owned(), "GHS08".to_owned()],
                h_statements: vec!["H302".to_owned(), "H317".to_owned(), "H350".to_owned()],
                signal_word: "danger".to_owned(),
                cmr_category: "1B".to_owned(),
                wgk_class: "2".to_owned(),
                trgs510_storage_class: "6.1C".to_owned(),
                quantity_value: "500".to_owned(),
                quantity_unit: "mL".to_owned(),
                quantity_band: "<1kg".to_owned(),
                work_area: "Toxic Vent Cabinet B2 (Wet Lab 104)".to_owned(),
                sds_document_ref: "SDS-PFA4-2026.pdf".to_owned(),
                expires_at: "2027-04-15".to_owned(),
            },
        );

        let _ = self.upsert_sci_sample_aliquot(
            company_id,
            &UpsertSampleInput {
                sample_uid: "SMP-ACTIN-C04".to_owned(),
                sample_kind: "tissue".to_owned(),
                project_ref: "DFG-SFB1444".to_owned(),
                biosafety_level: "S1".to_owned(),
                freezer_id: "ULT-80A".to_owned(),
                box_id: "BOX-04".to_owned(),
                grid_coord: "C04".to_owned(),
                storage_temp_c: -80,
                custodian_email: "researcher@uni-berlin.example.de".to_owned(),
            },
        );
        let _ = self.upsert_sci_sample_aliquot(
            company_id,
            &UpsertSampleInput {
                sample_uid: "SMP-CRYO-B12".to_owned(),
                sample_kind: "crystal".to_owned(),
                project_ref: "BMBF-NANO-2026".to_owned(),
                biosafety_level: "S1".to_owned(),
                freezer_id: "LN2-DEWAR-02".to_owned(),
                box_id: "PUCK-07".to_owned(),
                grid_coord: "B12".to_owned(),
                storage_temp_c: -196,
                custodian_email: "postdoc@uni-berlin.example.de".to_owned(),
            },
        );

        // Auto-sorted runs: 1 Zeiss .czi -> OME-Zarr, 1 NeXus .nxs physics run, 1 unmatched .lif -> _quarantine
        let _ = self.autosort_sci_dataset(
            company_id,
            &AutoSortDatasetInput {
                company_slug: "uni-berlin".to_owned(),
                instrument_ref: "ZEISS-LSM980".to_owned(),
                original_filename: "[G:DFG-SFB1444][S:SMP-ACTIN-C04][E:ELN-2026-041]_zstack.czi".to_owned(),
                active_booking_grant: None,
                active_booking_project: Some("actin-superres".to_owned()),
                active_booking_sample: None,
                operator_short: "lmueller".to_owned(),
                size_bytes: 1_840_220_160,
            },
        );
        let _ = self.autosort_sci_dataset(
            company_id,
            &AutoSortDatasetInput {
                company_slug: "uni-berlin".to_owned(),
                instrument_ref: "BESSY-BEAMLINE-04".to_owned(),
                original_filename: "sax_diffraction_run_019.nxs".to_owned(),
                active_booking_grant: Some("BMBF-NANO-2026".to_owned()),
                active_booking_project: Some("cryo-diffraction".to_owned()),
                active_booking_sample: Some("SMP-CRYO-B12".to_owned()),
                operator_short: "postdoc".to_owned(),
                size_bytes: 420_512_000,
            },
        );
        let _ = self.autosort_sci_dataset(
            company_id,
            &AutoSortDatasetInput {
                company_slug: "uni-berlin".to_owned(),
                instrument_ref: "LEICA-STELLARIS".to_owned(),
                original_filename: "untagged_overnight_timelapse.lif".to_owned(),
                active_booking_grant: None,
                active_booking_project: None,
                active_booking_sample: None,
                operator_short: "visiting".to_owned(),
                size_bytes: 912_000_000,
            },
        );

        // 4 pre-wired extension hook slots for future university/lab modules
        let hooks = [
            ("zeiss-czi-sniffer", "Zeiss .czi ZISRAW Header Auto-Sniffer", "microscopy", "on_file_staged", "sci-microscopy-omero-zarr"),
            ("ome-zarr-ngff-builder", "Async OME-Zarr NGFF 0.5 Pyramid Builder", "microscopy", "on_dataset_sorted", "sci-microscopy-omero-zarr"),
            ("openiris-drittmittel-bill", "OpenIRIS Safety-Gate & Drittmittel GL Biller", "all", "on_usage_close_bill", "sci-core-facility-billing"),
            ("trgs510-cabinet-guard", "German TRGS 510 + GefStoffV Cabinet Guard", "wet_lab", "on_hazard_intake_check", "sci-gefahrstoff-lims"),
        ];
        for (slug, name, scope, point, cart) in hooks {
            let _ = self.register_sci_extension_hook(
                company_id,
                &RegisterSciHookInput {
                    slug: slug.to_owned(),
                    display_name: name.to_owned(),
                    place_scope: scope.to_owned(),
                    hook_point: point.to_owned(),
                    cartridge_slug: cart.to_owned(),
                    enabled: true,
                    config_json: r#"{"mode":"native_hook_slot"}"#.to_owned(),
                },
            );
        }
    }
}
