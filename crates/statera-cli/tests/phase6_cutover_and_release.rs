//! Phase 6 Track 6A (Shadow Cutover Diff, DATEV-Delta Ledger Rollback, Cold `age1pq1` Restore)
//! & Track 6B (6 `ML-DSA-65`-Signed Starter Cartridges + Public Distribution Manifests).

use std::path::PathBuf;
use std::time::Instant;

use statera_core::ledger::{JournalLine, JournalMove, MoveState};
use statera_core::security::ConsolidationMode;
use statera_store::cutover::{
    ExpectedEntitySnapshot, sign_cartridges_dir_public_only, verify_signed_cartridges_dir,
    verify_signed_cartridges_dir_with_pubkey,
};
use statera_store::db::StateraDb;

#[test]
fn phase6_track6a_parallel_diff_and_datev_delta_ledger_rollback_drill() {
    let mut db = StateraDb::open_in_memory().expect("open mem");
    let (c1, _) = db
        .init_company("OpCo-A GmbH", "DE", "de_skr03", "DE800000001")
        .expect("c1");
    let c2 = db
        .upsert_company_entity(
            "Banquet-B GmbH",
            "GmbH",
            "DE800000002",
            "DE890008",
            "Berlin",
            ConsolidationMode::ControlledFull,
            10_000,
        )
        .expect("c2")
        .id;

    // Pre-cutover baseline moves on both entities
    let _ = db
        .post_journal_move(
            "PRE-1",
            &JournalMove {
                id: 0,
                company_id: c1,
                period_id: 202_612,
                state: MoveState::Draft,
                reference: "PRE-1".to_owned(),
                lines: vec![
                    JournalLine { company_id: c1, account_id: 1400, debit: 11_900, credit: 0, label: "AR".to_owned() },
                    JournalLine { company_id: c1, account_id: 8400, debit: 0, credit: 10_000, label: "Rev".to_owned() },
                    JournalLine { company_id: c1, account_id: 1776, debit: 0, credit: 1_900, label: "VAT".to_owned() },
                ],
            },
        )
        .expect("pre1");
    let _ = db
        .post_journal_move(
            "PRE-2",
            &JournalMove {
                id: 0,
                company_id: c2,
                period_id: 202_612,
                state: MoveState::Draft,
                reference: "PRE-2".to_owned(),
                lines: vec![
                    JournalLine { company_id: c2, account_id: 1400, debit: 23_800, credit: 0, label: "AR".to_owned() },
                    JournalLine { company_id: c2, account_id: 8400, debit: 0, credit: 20_000, label: "Rev".to_owned() },
                    JournalLine { company_id: c2, account_id: 1776, debit: 0, credit: 3_800, label: "VAT".to_owned() },
                ],
            },
        )
        .expect("pre2");

    // 1. Parallel-period multi-entity diff: €0.00 variance passes, 1-cent drift fails!
    let expected_ok = vec![
        ExpectedEntitySnapshot {
            company_id: c1,
            entity_name: "OpCo-A GmbH".to_owned(),
            total_debit_minor: 11_900,
            total_credit_minor: 11_900,
            ustva_zahllast_minor: 1_900,
            move_count: 1,
        },
        ExpectedEntitySnapshot {
            company_id: c2,
            entity_name: "Banquet-B GmbH".to_owned(),
            total_debit_minor: 23_800,
            total_credit_minor: 23_800,
            ustva_zahllast_minor: 3_800,
            move_count: 1,
        },
    ];
    let diff_ok = db.diff_erp_all_entities(&expected_ok).expect("diff ok");
    assert!(diff_ok.all_passed);
    assert_eq!(diff_ok.entities_checked, 2);

    let mut expected_drift = expected_ok;
    expected_drift[0].total_debit_minor += 1;
    let diff_bad = db.diff_erp_all_entities(&expected_drift).expect("diff bad");
    assert!(!diff_bad.all_passed, "even 1 cent variance must fail diff-erp");

    // 2. Post a post-cutover move on c1, then execute DATEV-Delta + GoBD Z3 Ledger-Safe Rollback Drill
    let _ = db
        .post_journal_move(
            "POST-CUT-1",
            &JournalMove {
                id: 0,
                company_id: c1,
                period_id: 202_612,
                state: MoveState::Draft,
                reference: "POST-CUT-1".to_owned(),
                lines: vec![
                    JournalLine { company_id: c1, account_id: 1200, debit: 5_950, credit: 0, label: "Bank".to_owned() },
                    JournalLine { company_id: c1, account_id: 8400, debit: 0, credit: 5_000, label: "Rev".to_owned() },
                    JournalLine { company_id: c1, account_id: 1776, debit: 0, credit: 950, label: "VAT".to_owned() },
                ],
            },
        )
        .expect("post-cut");
    let drill = db
        .run_datev_delta_rollback_drill(c1, 11_900, 11_900)
        .expect("rollback drill");
    assert!(drill.passed);
    assert_eq!(drill.post_cutover_delta_debit_minor, 5_950);
    assert_eq!(drill.replayed_total_debit_minor, 17_850);
    assert_eq!(drill.drift_minor, 0);
    assert!(drill.datev_csv_bytes > 100);
    assert!(drill.gobd_z3_zip_bytes > 100);
}

#[test]
fn phase6_track6b_six_signed_starter_cartridges_and_tamper_rejection() {
    let tmp = std::env::temp_dir().join(format!(
        "statera-p6-cart-{}-{}",
        std::process::id(),
        chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
    ));
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).expect("mkdir");

    let repo_cartridges = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|p| p.parent())
        .expect("workspace root")
        .join("cartridges");

    // Copy the 6 starter cartridge manifests into temp dir, sign, verify, then flip 1 byte to prove tamper rejection
    for slug in [
        "hospitality-de",
        "agency-crm",
        "retail-pos",
        "services-trades",
        "manufacturing-mrp",
        "property-estate",
    ] {
        let src = repo_cartridges.join(slug).join("manifest.toml");
        assert!(src.is_file(), "missing starter cartridge {slug}");
        let dst_dir = tmp.join(slug);
        std::fs::create_dir_all(&dst_dir).expect("mkdir slug");
        std::fs::copy(&src, dst_dir.join("manifest.toml")).expect("copy");
    }

    let t0 = Instant::now();
    let rep = sign_cartridges_dir_public_only(&tmp).expect("sign 6");
    assert_eq!(rep.total_verified, 6);
    assert!(rep.all_valid);
    assert!(t0.elapsed().as_secs() < 10);

    // Ephemeral test key MUST be rejected by pinned-release verifier (anti-self-signing lock)
    let unpinned_rep = verify_signed_cartridges_dir(&tmp).expect("verify unpinned");
    assert!(!unpinned_rep.all_valid, "ephemeral self-signed dir must fail pinned release pubkey check");
    let ephemeral_pk = std::fs::read_to_string(tmp.join("release-pubkey.ml-dsa-65.hex")).expect("pk");
    assert!(verify_signed_cartridges_dir_with_pubkey(&tmp, ephemeral_pk.trim()).expect("ok").all_valid);

    // Tamper 1 byte in hospitality-de/manifest.toml -> ML-DSA-65 verification MUST fail!
    let hosp_m = tmp.join("hospitality-de/manifest.toml");
    let mut txt = std::fs::read_to_string(&hosp_m).expect("read");
    txt.push_str("\n# tampered\n");
    std::fs::write(&hosp_m, txt).expect("write tamper");
    let bad_rep = verify_signed_cartridges_dir_with_pubkey(&tmp, ephemeral_pk.trim()).expect("verify tampered");
    assert!(!bad_rep.all_valid, "tampered cartridge must fail ML-DSA-65 verification");

    let _ = std::fs::remove_dir_all(&tmp);
}
