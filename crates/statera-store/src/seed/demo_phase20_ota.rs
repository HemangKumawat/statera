//! Phase 20 (`v0.8.0`) demo seed: PQC-signed OTA policy, staged upstream CVE patch,
//! held feature release, multi-venue Ring 0/1/2 fleet nodes, and public legal profile URLs.

use crate::db::{StateraDb, StoreError, to_i64};
use crate::ota_store::{StageOtaReleaseInput, UpdateOtaPolicyInput, UpsertOtaFleetNodeInput};

pub(super) fn seed_phase20_ota(db: &mut StateraDb, company_id: u64) -> Result<(), StoreError> {
    let existing: i64 = db
        .conn
        .query_row(
            "SELECT COUNT(*) FROM ota_releases WHERE company_id = ?1",
            rusqlite::params![to_i64(company_id)?],
            |r| r.get(0),
        )
        .unwrap_or(0);
    if existing > 0 {
        return Ok(());
    }

    let _ = db.upsert_company_legal_profile(
        company_id,
        &crate::compliance_2027_store::UpsertLegalProfileInput {
            impressum_url: "https://lindenhof-hospitality.example/impressum".to_owned(),
            datenschutz_url: "https://lindenhof-hospitality.example/datenschutz".to_owned(),
            bfsg_statement_url: "https://lindenhof-hospitality.example/barrierefreiheit".to_owned(),
            legal_entity_line: "Lindenhof Hospitality GmbH · Musterstraße 12, 10115 Berlin · Amtsgericht Charlottenburg HRB 12345 B".to_owned(),
            prior_year_turnover_minor: 45_000_000,
            kleinunternehmer_active: false,
        },
    );

    let _ = db.upsert_ota_policy(
        company_id,
        &UpdateOtaPolicyInput {
            channel: "security_only".to_owned(),
            auto_apply_security: true,
            auto_apply_kev_immediately: false,
            maintenance_window_start: "03:00".to_owned(),
            maintenance_window_end: "05:00".to_owned(),
            update_hold: false,
            hold_reason: String::new(),
            rollout_ring: 1,
            health_watchdog_sec: 60,
            release_feed_url: statera_core::ota_update::default_ota_feed_url(),
        },
    )?;

    // Pin the demo instance's local ML-DSA-65 pubkey on sandbox policy so staged demo releases verify cleanly
    if let Ok(kp) = db.active_audit_keypair() {
        db.conn.execute(
            "UPDATE ota_policy SET pinned_pubkey_hex = ?1 WHERE company_id = ?2",
            rusqlite::params![kp.public_key_hex, to_i64(company_id)?],
        )?;
    }

    let base_ver = statera_core::ota_update::compiled_release_version();
    let base_core = base_ver.split('-').next().unwrap_or(base_ver);
    let base_seq = statera_core::ota_update::compiled_release_seq();
    let sec_ver = format!("{base_core}-sec1");
    let sec_seq = statera_core::ota_update::parse_release_seq(&sec_ver).filter(|&s| s > base_seq).unwrap_or(base_seq + 1_001);
    let mut ver_parts = base_core.split('.').filter_map(|p| p.parse::<u64>().ok());
    let (maj, min) = (ver_parts.next().unwrap_or(0), ver_parts.next().unwrap_or(13));
    let feat_ver = format!("{maj}.{}.0", min + 1);
    let feat_seq = statera_core::ota_update::parse_release_seq(&feat_ver).unwrap_or(base_seq + 10_000_000);

    let _ = db.stage_ota_release(
        company_id,
        &StageOtaReleaseInput {
            version: sec_ver.clone(),
            release_seq: sec_seq,
            channel: "security_only".to_owned(),
            severity: "security_patch".to_owned(),
            cves_fixed: vec!["CVE-2026-44102".to_owned(), "RUSTSEC-2026-0091".to_owned()],
            upstream_patches: vec![
                "rustls 0.23.48 -> 0.23.49 (upstream)".to_owned(),
                "libsqlite3-sys 0.40.0 -> 0.40.1 (upstream)".to_owned(),
                "undici 8.14.1 -> 8.14.2 (upstream)".to_owned(),
            ],
            amd64_sha3_256: statera_pqc::sha3_256_hex(format!("demo-amd64-{sec_ver}-seq{sec_seq}").as_bytes()),
            arm64_sha3_256: statera_pqc::sha3_256_hex(format!("demo-arm64-{sec_ver}-seq{sec_seq}").as_bytes()),
            container_digest: format!("{}@sha256:7d3a9f18c4b1e2058821d0c9a3f7e8124b6a1f02d93e7c44110b8a2f9e1c3d55", statera_core::ota_update::default_container_image_repo()),
            schema_reversible: true,
            expires_utc: String::new(),
            ml_dsa_65_sig_hex: String::new(),
            sign_with_local_key: true,
            notes: "Weekly upstream dependency security patch bundle — zero custom vuln hacks, Trivy 0 CVEs.".to_owned(),
        },
    )?;

    let _ = db.stage_ota_release(
        company_id,
        &StageOtaReleaseInput {
            version: feat_ver.clone(),
            release_seq: feat_seq,
            channel: "stable".to_owned(),
            severity: "feature_release".to_owned(),
            cves_fixed: vec![],
            upstream_patches: vec!["Feature minor release (blocked automatically on security_only channel)".to_owned()],
            amd64_sha3_256: statera_pqc::sha3_256_hex(format!("demo-amd64-{feat_ver}-seq{feat_seq}").as_bytes()),
            arm64_sha3_256: statera_pqc::sha3_256_hex(format!("demo-arm64-{feat_ver}-seq{feat_seq}").as_bytes()),
            container_digest: format!("{}@sha256:9f21b844e0c6a12d558b99c4e71a0322b58e4c11a8d2f6003c7e1a5b9d4c2e11", statera_core::ota_update::default_container_image_repo()),
            schema_reversible: true,
            expires_utc: String::new(),
            ml_dsa_65_sig_hex: String::new(),
            sign_with_local_key: true,
            notes: "Optional feature release; ignored by venues pinned to Security Patches Only.".to_owned(),
        },
    )?;

    for (name, kind, ring, ver, seq, slot, soak_h, soaked) in [
        ("Staging Test Box", "staging", 0, sec_ver.as_str(), sec_seq, "slot_b", 24, true),
        ("Main Bistro (Canary)", "restaurant", 1, sec_ver.as_str(), sec_seq, "slot_b", 24, true),
        ("Garden Hall (Fleet)", "banquet_hall", 2, base_ver, base_seq, "slot_a", 0, false),
        ("Physics & Microscopy Wing (Lab)", "research_lab", 2, base_ver, base_seq, "slot_a", 0, false),
    ] {
        let _ = db.upsert_ota_fleet_node(
            company_id,
            &UpsertOtaFleetNodeInput {
                node_name: name.to_owned(),
                place_kind: kind.to_owned(),
                rollout_ring: ring,
                current_version: ver.to_owned(),
                current_seq: seq,
                active_slot: slot.to_owned(),
                health_status: "healthy".to_owned(),
                canary_soak_hours: soak_h,
                canary_soak_passed: soaked,
            },
        )?;
    }
    Ok(())
}
