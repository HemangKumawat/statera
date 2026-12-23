//! Zero-PII demo seed for Phase 17 opt-in modules:
//! - `social-autopilot`: 4 social channels (incl. external social bridge & token-expiring alert),
//!   3 posts (draft, scheduled, published), 2 guest complaints synced with sentiment radar.
//! - `venue-edge-ops`: 3 DSGVO-compliant local-only Frigate `OpenVINO` cameras (entrance, delivery,
//!   `cold_rooms` — zero dining/kitchen/audio/cloud) & 3 `MikroTik`/`FRITZ!Box`/`OpenWrt` Wi-Fi nodes.

use crate::db::StateraDb;
use crate::edge_ops_store::{
    IngestCameraEventInput, LogCameraViewingInput, UpsertCameraInput, UpsertWifiNodeInput,
};
use crate::social_autopilot_store::{
    UpsertChannelInput, UpsertComplaintInput, UpsertPostInput,
};

impl StateraDb {
    pub(super) fn seed_phase17_demo(&mut self, company_id: u64) {
        let ch_ig = self
            .upsert_social_channel(
                company_id,
                &UpsertChannelInput {
                    venue_name: "Lindenhof Gartenhaus".to_owned(),
                    platform: "instagram".to_owned(),
                    handle: "@lindenhof.gastro".to_owned(),
                    provider: "native".to_owned(),
                    external_integration_id: String::new(),
                    auto_publish_enabled: false,
                    status: "connected".to_owned(),
                    missing_reason: String::new(),
                    followers_count: Some(8_420),
                    last_posted_at: "2026-12-11T16:30:00Z".to_owned(),
                },
            )
            .unwrap_or(1);
        let ch_fb = self
            .upsert_social_channel(
                company_id,
                &UpsertChannelInput {
                    venue_name: "Lindenhof Gartenhaus".to_owned(),
                    platform: "facebook".to_owned(),
                    handle: "LindenhofGartenhausBerlin".to_owned(),
                    provider: "social_bridge".to_owned(),
                    external_integration_id: "social-int-fb-01".to_owned(),
                    auto_publish_enabled: false,
                    status: "connected".to_owned(),
                    missing_reason: String::new(),
                    followers_count: Some(3_910),
                    last_posted_at: "2026-12-08T11:00:00Z".to_owned(),
                },
            )
            .unwrap_or(2);
        let ch_gbp = self
            .upsert_social_channel(
                company_id,
                &UpsertChannelInput {
                    venue_name: "Kaminhaus Bistro".to_owned(),
                    platform: "gbp".to_owned(),
                    handle: "Kaminhaus Bistro Berlin".to_owned(),
                    provider: "gbp_api".to_owned(),
                    external_integration_id: "gbp-loc-kaminhaus".to_owned(),
                    auto_publish_enabled: false,
                    status: "token_expiring".to_owned(),
                    missing_reason: "oauth_refresh_due_in_6d".to_owned(),
                    followers_count: None,
                    last_posted_at: "2026-12-12T09:15:00Z".to_owned(),
                },
            )
            .unwrap_or(3);
        let _ = self.upsert_social_channel(
            company_id,
            &UpsertChannelInput {
                venue_name: "Ecklokal Nord".to_owned(),
                platform: "x".to_owned(),
                handle: "@ecklokal_nord".to_owned(),
                provider: "native".to_owned(),
                external_integration_id: String::new(),
                auto_publish_enabled: false,
                status: "not_connected".to_owned(),
                missing_reason: "no_token".to_owned(),
                followers_count: None,
                last_posted_at: String::new(),
            },
        );

        // Published post
        if let Ok((p1, fp1)) = self.upsert_social_post(
            company_id,
            &UpsertPostInput {
                id: None,
                channel_id: ch_ig,
                venue_name: "Lindenhof Gartenhaus".to_owned(),
                platform: "instagram".to_owned(),
                copy_text: "Winter-Menü am See: frische Kürbissuppe, hausgemachte Pasta & Kaminfeuer ab 17 Uhr.".to_owned(),
                media_ref: "/media/lindenhof-winter-menu.jpg".to_owned(),
                image_alt: "Gedeckter Tisch am Fenster mit Blick auf den See im Abendlicht".to_owned(),
                first_comment: "Direkt buchen ohne Provision: https://lindenhof.example.de/book".to_owned(),
                scheduled_at: "2026-12-11T16:30:00Z".to_owned(),
            },
        ) {
            let _ = self.approve_social_post(company_id, p1, &fp1, "owner@statera.local");
            let _ = self.publish_autopilot_post(
                company_id,
                p1,
                "https://instagram.com/p/lindenhof-winter-2026",
                Some(12_400),
                Some(640),
                Some(48),
            );
        }
        // Scheduled post (approved via external social bridge)
        if let Ok((p2, fp2)) = self.upsert_social_post(
            company_id,
            &UpsertPostInput {
                id: None,
                channel_id: ch_fb,
                venue_name: "Lindenhof Gartenhaus".to_owned(),
                platform: "facebook".to_owned(),
                copy_text: "Silvester Gala im Großen Saal: letzte 14 Plätze verfügbar — Live-Musik & 5-Gänge-Menü.".to_owned(),
                media_ref: "/media/lindenhof-silvester.jpg".to_owned(),
                image_alt: "Festlich beleuchteter Bankettsaal mit Kerzen".to_owned(),
                first_comment: String::new(),
                scheduled_at: "2026-12-18T17:00:00Z".to_owned(),
            },
        ) {
            let _ = self.approve_social_post(company_id, p2, &fp2, "owner@statera.local");
        }
        // Draft awaiting owner fingerprint approval
        let _ = self.upsert_social_post(
            company_id,
            &UpsertPostInput {
                id: None,
                channel_id: ch_gbp,
                venue_name: "Kaminhaus Bistro".to_owned(),
                platform: "gbp".to_owned(),
                copy_text: "Neue Weinkarte & Sonntagsbrunch im Wintergarten — reserviert direkt über unseren Tischkalender.".to_owned(),
                media_ref: "/media/kaminhaus-brunch.jpg".to_owned(),
                image_alt: "Wintergarten mit gedecktem Brunch-Buffet".to_owned(),
                first_comment: String::new(),
                scheduled_at: "2026-12-15T10:00:00Z".to_owned(),
            },
        );

        let _ = self.upsert_guest_complaint(
            company_id,
            &UpsertComplaintInput {
                id: None,
                venue_name: "Lindenhof Gartenhaus".to_owned(),
                channel: "google_maps".to_owned(),
                date_reported: "2026-12-09T21:15:00Z".to_owned(),
                subject: "Freitagabend lange Wartezeit auf Getränke im Gastraum".to_owned(),
                theme_tag: "service_speed".to_owned(),
                first_answer_date: "2026-12-10T09:00:00Z".to_owned(),
                action_taken: "Zusätzliche Bar-Kraft für Freitag 18–22 Uhr eingeplant".to_owned(),
                gesture_offered: "Persönliche Einladung auf Aperitif beim nächsten Besuch".to_owned(),
                follow_up: "Gast per E-Mail erreicht, Rückmeldung positiv".to_owned(),
                guest_satisfied: "yes".to_owned(),
                linked_review_id: None,
                sla_tier: "mixed_48h".to_owned(),
            },
        );
        let _ = self.upsert_guest_complaint(
            company_id,
            &UpsertComplaintInput {
                id: None,
                venue_name: "Ecklokal Nord".to_owned(),
                channel: "lieferando".to_owned(),
                date_reported: "2026-12-11T20:05:00Z".to_owned(),
                subject: "Suppe kam kalt an, Verpackung ausgelaufen".to_owned(),
                theme_tag: "delivery_packaging".to_owned(),
                first_answer_date: String::new(),
                action_taken: "Neue doppelwandige Schraubdeckel-Becher bestellt".to_owned(),
                gesture_offered: String::new(),
                follow_up: "Offen: <24h Rückmeldung & Gutschrift über Direktkanal".to_owned(),
                guest_satisfied: "open".to_owned(),
                linked_review_id: None,
                sla_tier: "negative_24h".to_owned(),
            },
        );

        // Edge Ops: 3 DSGVO-compliant local-only cameras (Reolink/Axis + Frigate OpenVINO)
        if let Ok(cam1) = self.upsert_edge_camera(
            company_id,
            &UpsertCameraInput {
                venue_name: "Lindenhof Gartenhaus".to_owned(),
                name: "Haupteingang Süd (Nacht)".to_owned(),
                zone_role: "entrance".to_owned(),
                stream_protocol: "http_flv".to_owned(),
                model_backend: "frigate_openvino_igpu".to_owned(),
                camera_model: "Reolink RLC-520A".to_owned(),
                vlan_ip: "10.50.1.11".to_owned(),
                has_hardware_mic: true,
                mic_disabled_verified: true,
                audio_enabled: false,
                p2p_uid_disabled: true,
                firmware_privacy_masks_verified: true,
                local_only_enforced: true,
                retention_hours: 48,
                schedule_mode: "closed_hours".to_owned(),
                incident_ref: String::new(),
                dsgvo_signage_l1_ok: true,
                dsgvo_vvt_ok: true,
            },
        ) {
            let _ = self.ingest_edge_camera_event(
                company_id,
                &IngestCameraEventInput {
                    camera_id: cam1,
                    event_type: "schedule_verified".to_owned(),
                    summary: "HA automatic safety schedule verified: recording OFF during opening hours (08:00–23:30)".to_owned(),
                    confidence_pct: 100,
                    local_model_name: "frigate-openvino-yolov9t".to_owned(),
                },
            );
            let _ = self.log_edge_camera_viewing(
                company_id,
                &LogCameraViewingInput {
                    camera_id: cam1,
                    viewer_email: "owner@statera.local".to_owned(),
                    purpose: "Quarterly DIN 33450 signage & privacy-mask boundary check".to_owned(),
                    incident_ref: "AUDIT-Q4-2026".to_owned(),
                    footage_window: "2026-12-10 02:00–02:05".to_owned(),
                },
            );
        }
        let _ = self.upsert_edge_camera(
            company_id,
            &UpsertCameraInput {
                venue_name: "Lindenhof Gartenhaus".to_owned(),
                name: "Lieferantenzugang Hof".to_owned(),
                zone_role: "delivery_door".to_owned(),
                stream_protocol: "http_flv".to_owned(),
                model_backend: "frigate_openvino_igpu".to_owned(),
                camera_model: "Reolink RLC-520A".to_owned(),
                vlan_ip: "10.50.1.12".to_owned(),
                has_hardware_mic: true,
                mic_disabled_verified: true,
                audio_enabled: false,
                p2p_uid_disabled: true,
                firmware_privacy_masks_verified: true,
                local_only_enforced: true,
                retention_hours: 48,
                schedule_mode: "closed_hours".to_owned(),
                incident_ref: String::new(),
                dsgvo_signage_l1_ok: true,
                dsgvo_vvt_ok: true,
            },
        );
        let _ = self.upsert_edge_camera(
            company_id,
            &UpsertCameraInput {
                venue_name: "Kaminhaus Bistro".to_owned(),
                name: "Kühlhaus & Lagerzugang".to_owned(),
                zone_role: "cold_rooms".to_owned(),
                stream_protocol: "onvif".to_owned(),
                model_backend: "frigate_openvino_igpu".to_owned(),
                camera_model: "Axis M3086-V (No Mic)".to_owned(),
                vlan_ip: "10.50.2.10".to_owned(),
                has_hardware_mic: false,
                mic_disabled_verified: true,
                audio_enabled: false,
                p2p_uid_disabled: true,
                firmware_privacy_masks_verified: true,
                local_only_enforced: true,
                retention_hours: 48,
                schedule_mode: "always".to_owned(),
                incident_ref: String::new(),
                dsgvo_signage_l1_ok: true,
                dsgvo_vvt_ok: true,
            },
        );

        // Edge Ops: 3 Multi-Venue Wi-Fi Nodes (MikroTik + OpenWrt + FRITZ!Box)
        let _ = self.upsert_edge_wifi_node(
            company_id,
            &UpsertWifiNodeInput {
                venue_name: "Lindenhof Gartenhaus".to_owned(),
                name: "MikroTik Core + Cudy openNDS Gateway".to_owned(),
                vendor: "mikrotik".to_owned(),
                mgmt_ip: "10.10.1.1".to_owned(),
                guest_ssid: "Lindenhof-Guest".to_owned(),
                pos_vlan_id: 20,
                pos_vlan_isolated: true,
                camera_vlan_isolated: true,
                ap_client_isolation: true,
                guest_ipv6_disabled: true,
                dns_piracy_shield: true,
                captive_portal_kind: "opennds_v11".to_owned(),
                exit_shield: "hotsplots".to_owned(),
                daily_quota_mb: 1024,
                fup_throttle_kbps: 1000,
                midnight_hmac_anon_rollup: true,
                status: "online".to_owned(),
                latency_ms: 6,
                packet_loss_pct: 0,
                active_clients: 84,
                throttled_clients: 2,
                new_mac_arrivals_1h: 19,
                dns_piracy_blocks_24h: 14,
                uplink_mbps: 1000,
                wan_saturation_mins: 0,
            },
        );
        let _ = self.upsert_edge_wifi_node(
            company_id,
            &UpsertWifiNodeInput {
                venue_name: "Kaminhaus Bistro".to_owned(),
                name: "FRITZ!Box 7590 + OpenWrt LAN4 Guest".to_owned(),
                vendor: "fritzbox".to_owned(),
                mgmt_ip: "192.168.178.1".to_owned(),
                guest_ssid: "Kaminhaus-Gast".to_owned(),
                pos_vlan_id: 20,
                pos_vlan_isolated: true,
                camera_vlan_isolated: true,
                ap_client_isolation: true,
                guest_ipv6_disabled: true,
                dns_piracy_shield: true,
                captive_portal_kind: "opennds_v11".to_owned(),
                exit_shield: "freifunk_berlin".to_owned(),
                daily_quota_mb: 1024,
                fup_throttle_kbps: 1000,
                midnight_hmac_anon_rollup: true,
                status: "online".to_owned(),
                latency_ms: 11,
                packet_loss_pct: 0,
                active_clients: 31,
                throttled_clients: 0,
                new_mac_arrivals_1h: 9,
                dns_piracy_blocks_24h: 5,
                uplink_mbps: 300,
                wan_saturation_mins: 0,
            },
        );
        let _ = self.upsert_edge_wifi_node(
            company_id,
            &UpsertWifiNodeInput {
                venue_name: "Ecklokal Nord".to_owned(),
                name: "MikroTik CSS610 + Cudy AP3000".to_owned(),
                vendor: "openwrt".to_owned(),
                mgmt_ip: "10.10.3.1".to_owned(),
                guest_ssid: "Ecklokal-Free".to_owned(),
                pos_vlan_id: 20,
                pos_vlan_isolated: true,
                camera_vlan_isolated: true,
                ap_client_isolation: true,
                guest_ipv6_disabled: true,
                dns_piracy_shield: true,
                captive_portal_kind: "opennds_v11".to_owned(),
                exit_shield: "none".to_owned(),
                daily_quota_mb: 1024,
                fup_throttle_kbps: 1000,
                midnight_hmac_anon_rollup: true,
                status: "online".to_owned(),
                latency_ms: 14,
                packet_loss_pct: 0,
                active_clients: 22,
                throttled_clients: 1,
                new_mac_arrivals_1h: 7,
                dns_piracy_blocks_24h: 3,
                uplink_mbps: 300,
                wan_saturation_mins: 0,
            },
        );
    }
}
