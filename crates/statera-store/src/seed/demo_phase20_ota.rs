//! Phase 20 (`v0.8.0`) demo seed: `IWinter` PQC-signed OTA policy, staged upstream CVE patch,
//! held feature release, and multi-venue Ring 0/1/2 fleet nodes.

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
            release_feed_url: "https://github.com/HemangKumawat/statera/releases/latest/download/ota-manifest.json".to_owned(),
        },
    )?;

    // Pin the demo instance's local ML-DSA-65 pubkey on sandbox policy so staged demo releases verify cleanly
    if let Ok(kp) = db.active_audit_keypair() {
        db.conn.execute(
            "UPDATE ota_policy SET pinned_pubkey_hex = ?1 WHERE company_id = ?2",
            rusqlite::params![kp.public_key_hex, to_i64(company_id)?],
        )?;
    }

    let _ = db.stage_ota_release(
        company_id,
        &StageOtaReleaseInput {
            version: "0.8.2-sec1".to_owned(),
            release_seq: 9,
            channel: "security_only".to_owned(),
            severity: "security_patch".to_owned(),
            cves_fixed: vec!["CVE-2026-44102".to_owned(), "RUSTSEC-2026-0091".to_owned()],
            upstream_patches: vec![
                "rustls 0.23.48 -> 0.23.49 (upstream)".to_owned(),
                "libsqlite3-sys 0.40.0 -> 0.40.1 (upstream)".to_owned(),
                "undici 8.14.1 -> 8.14.2 (upstream)".to_owned(),
            ],
            amd64_sha3_256: statera_pqc::sha3_256_hex(b"demo-amd64-0.8.2-sec1-seq9"),
            arm64_sha3_256: statera_pqc::sha3_256_hex(b"demo-arm64-0.8.2-sec1-seq9"),
            container_digest: "ghcr.io/hemangkumawat/statera@sha256:7d3a9f18c4b1e2058821d0c9a3f7e8124b6a1f02d93e7c44110b8a2f9e1c3d55".to_owned(),
            schema_reversible: true,
            expires_utc: String::new(),
            ml_dsa_65_sig_hex: String::new(),
            sign_with_local_key: true,
            notes: "Weekly IWinter upstream dependency patch bundle — zero custom vuln hacks, Trivy 0 CVEs.".to_owned(),
        },
    )?;

    let _ = db.stage_ota_release(
        company_id,
        &StageOtaReleaseInput {
            version: "0.9.0".to_owned(),
            release_seq: 10,
            channel: "stable".to_owned(),
            severity: "feature_release".to_owned(),
            cves_fixed: vec![],
            upstream_patches: vec!["Feature minor release (blocked automatically on security_only channel)".to_owned()],
            amd64_sha3_256: statera_pqc::sha3_256_hex(b"demo-amd64-0.9.0-seq10"),
            arm64_sha3_256: statera_pqc::sha3_256_hex(b"demo-arm64-0.9.0-seq10"),
            container_digest: "ghcr.io/hemangkumawat/statera@sha256:9f21b844e0c6a12d558b99c4e71a0322b58e4c11a8d2f6003c7e1a5b9d4c2e11".to_owned(),
            schema_reversible: true,
            expires_utc: String::new(),
            ml_dsa_65_sig_hex: String::new(),
            sign_with_local_key: true,
            notes: "Optional feature release; ignored by venues pinned to Security Patches Only.".to_owned(),
        },
    )?;

    for (name, kind, ring, ver, seq, slot, soak_h, soaked) in [
        ("Staging Test Box", "staging", 0, "0.8.2-sec1", 9, "slot_b", 24, true),
        ("Kaminhaus Bistro (Canary)", "restaurant", 1, "0.8.2-sec1", 9, "slot_b", 24, true),
        ("Seeblick Pavillon (Fleet)", "banquet_hall", 2, "0.8.2", 8, "slot_a", 0, false),
        ("Physics & Microscopy Wing (Lab)", "research_lab", 2, "0.8.2", 8, "slot_a", 0, false),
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
