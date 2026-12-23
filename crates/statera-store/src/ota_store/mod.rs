//! Phase 20 (`v0.8.0`) PQC-Signed OTA Update & Atomic A/B Rollback Store.
//!
//! Enforces every kernel-checked theorem from `proof/OtaUpdateSafety.lean` with real
//! NIST FIPS 204 `ML-DSA-65` (`SigDomain::OtaRelease`) manifest verification and real
//! pre-update `SQLite` WAL backup snapshots (`snapshot_consistent`).

mod overview;

pub use overview::{OtaFleetNodeRow, OtaHistoryRow, OtaOverview, OtaPolicyRow, OtaReleaseRow};

use chrono::{Duration, Utc};
use rusqlite::{OptionalExtension as _, params};
use serde::{Deserialize, Serialize};
use statera_core::ota_update::{
    OtaApplyDecision, OtaChannel, OtaGateInput, OtaHealthOutcome, ReleaseSeverity,
    canonical_ota_signing_payload, eval_health_watchdog, eval_ota_apply,
};
use statera_pqc::{
    PINNED_RELEASE_PUBKEY_HEX, SigDomain, sha3_256_hex, sign_detached_in, verify_detached_in,
};

use crate::db::{StateraDb, StoreError, to_i64};
use overview::{is_in_maintenance_window, now_unix, parse_unix};

#[derive(Debug, Clone, Deserialize)]
pub struct UpdateOtaPolicyInput {
    #[serde(default = "def_sec")] pub channel: String,
    #[serde(default = "def_true")] pub auto_apply_security: bool,
    #[serde(default)] pub auto_apply_kev_immediately: bool,
    #[serde(default = "def_win_start")] pub maintenance_window_start: String,
    #[serde(default = "def_win_end")] pub maintenance_window_end: String,
    #[serde(default)] pub update_hold: bool,
    #[serde(default)] pub hold_reason: String,
    #[serde(default = "def_ring1")] pub rollout_ring: u64,
    #[serde(default = "def_60")] pub health_watchdog_sec: i64,
    #[serde(default)] pub release_feed_url: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct StageOtaReleaseInput {
    pub version: String,
    pub release_seq: u64,
    #[serde(default = "def_sec")] pub channel: String,
    #[serde(default = "def_sec_patch")] pub severity: String,
    #[serde(default)] pub cves_fixed: Vec<String>,
    #[serde(default)] pub upstream_patches: Vec<String>,
    #[serde(default)] pub amd64_sha3_256: String,
    #[serde(default)] pub arm64_sha3_256: String,
    #[serde(default)] pub container_digest: String,
    #[serde(default)] pub schema_reversible: bool,
    #[serde(default)] pub expires_utc: String,
    #[serde(default)] pub ml_dsa_65_sig_hex: String,
    /// When true (local air-gapped self-hosting / sandbox test), sign using this node's own `ML-DSA-65` key.
    #[serde(default)] pub sign_with_local_key: bool,
    #[serde(default)] pub notes: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct UpsertOtaFleetNodeInput {
    pub node_name: String,
    #[serde(default = "def_rest")] pub place_kind: String,
    #[serde(default = "def_ring2")] pub rollout_ring: u64,
    #[serde(default = "def_ver")] pub current_version: String,
    #[serde(default = "def_seq8")] pub current_seq: u64,
    #[serde(default = "def_slot_a")] pub active_slot: String,
    #[serde(default = "def_healthy")] pub health_status: String,
    #[serde(default)] pub canary_soak_hours: i64,
    #[serde(default)] pub canary_soak_passed: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct OtaEvalResult { pub release_id: i64, pub version: String, pub decision: OtaApplyDecision, pub gate: OtaGateInput }

#[derive(Debug, Clone, Serialize)]
pub struct OtaApplyResult {
    pub release_id: i64, pub version: String, pub gate_decision: OtaApplyDecision,
    pub health_outcome: Option<OtaHealthOutcome>, pub active_slot: String, pub backup_snapshot_path: String,
}

fn def_sec() -> String { "security_only".to_owned() }
fn def_sec_patch() -> String { "security_patch".to_owned() }
fn def_win_start() -> String { "03:00".to_owned() }
fn def_win_end() -> String { "05:00".to_owned() }
fn def_rest() -> String { "restaurant".to_owned() }
fn def_ver() -> String { statera_core::ota_update::compiled_release_version().to_owned() }
fn def_slot_a() -> String { "slot_a".to_owned() }
fn def_healthy() -> String { "healthy".to_owned() }
const fn def_true() -> bool { true }
const fn def_ring1() -> u64 { 1 }
const fn def_ring2() -> u64 { 2 }
fn def_seq8() -> u64 { statera_core::ota_update::compiled_release_seq() }
const fn def_60() -> i64 { 60 }

fn flip_slot(slot: &str) -> &'static str {
    if slot == "slot_b" { "slot_a" } else { "slot_b" }
}

impl StateraDb {
    pub fn upsert_ota_policy(
        &mut self,
        company_id: u64,
        inp: &UpdateOtaPolicyInput,
    ) -> Result<OtaPolicyRow, StoreError> {
        let ch = OtaChannel::parse(&inp.channel)
            .ok_or_else(|| StoreError::Integrity(format!("unknown OTA channel '{}'", inp.channel)))?;
        let cur = self.get_ota_policy(company_id)?;
        let feed = if inp.release_feed_url.trim().is_empty() {
            cur.release_feed_url
        } else {
            inp.release_feed_url.trim().to_owned()
        };
        let pk = if cur.pinned_pubkey_hex.is_empty() {
            PINNED_RELEASE_PUBKEY_HEX.trim().to_owned()
        } else {
            cur.pinned_pubkey_hex
        };
        let now = Utc::now().to_rfc3339();
        self.conn.execute(
            "INSERT INTO ota_policy
                (company_id, channel, auto_apply_security, auto_apply_kev_immediately,
                 maintenance_window_start, maintenance_window_end, update_hold, hold_reason,
                 rollout_ring, health_watchdog_sec, release_feed_url, pinned_pubkey_hex,
                 current_version, current_seq, active_slot, updated_at)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16)
             ON CONFLICT(company_id) DO UPDATE SET
                channel = excluded.channel, auto_apply_security = excluded.auto_apply_security,
                auto_apply_kev_immediately = excluded.auto_apply_kev_immediately,
                maintenance_window_start = excluded.maintenance_window_start,
                maintenance_window_end = excluded.maintenance_window_end,
                update_hold = excluded.update_hold, hold_reason = excluded.hold_reason,
                rollout_ring = excluded.rollout_ring, health_watchdog_sec = excluded.health_watchdog_sec,
                release_feed_url = excluded.release_feed_url, updated_at = excluded.updated_at",
            params![
                to_i64(company_id)?, ch.as_str(), i32::from(inp.auto_apply_security),
                i32::from(inp.auto_apply_kev_immediately), inp.maintenance_window_start.trim(),
                inp.maintenance_window_end.trim(), i32::from(inp.update_hold), inp.hold_reason.trim(),
                to_i64(inp.rollout_ring.min(2))?, inp.health_watchdog_sec.clamp(15, 300),
                feed, pk, cur.current_version, to_i64(cur.current_seq)?, cur.active_slot, now,
            ],
        )?;
        self.get_ota_policy(company_id)
    }

    /// Stage an upstream patch/release manifest, cryptographically verifying `ML-DSA-65` (`SigDomain::OtaRelease`).
    pub fn stage_ota_release(&mut self, company_id: u64, inp: &StageOtaReleaseInput) -> Result<(i64, bool), StoreError> {
        self.stage_ota_release_for_mode(company_id, inp, false)
    }

    pub fn stage_ota_release_for_mode(&mut self, company_id: u64, inp: &StageOtaReleaseInput, strict_prod: bool) -> Result<(i64, bool), StoreError> {
        let eff_strict = strict_prod || self.is_latched_de_prod()? || crate::slice9::FiscalMode::env_explicit_de_prod();
        let ver = inp.version.trim();
        if ver.is_empty() { return Err(StoreError::Integrity("release version required".to_owned())); }
        let ch = OtaChannel::parse(&inp.channel).ok_or_else(|| StoreError::Integrity(format!("unknown OTA channel '{}'", inp.channel)))?;
        let sev = ReleaseSeverity::parse(&inp.severity).ok_or_else(|| StoreError::Integrity(format!("unknown severity '{}'", inp.severity)))?;
        let expires = if inp.expires_utc.trim().is_empty() { (Utc::now() + Duration::days(7)).to_rfc3339() } else { inp.expires_utc.trim().to_owned() };
        let (amd64, arm64) = (inp.amd64_sha3_256.trim().to_owned(), inp.arm64_sha3_256.trim().to_owned());
        let valid_hex64 = |h: &str| h.len() == 64 && h.bytes().all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'));
        if !valid_hex64(&amd64) || !valid_hex64(&arm64) {
            return Err(StoreError::Integrity("valid 64-hex SHA3-256 amd64 and arm64 artifact digests are required".to_owned()));
        }
        if !statera_core::ota_update::is_valid_container_digest(&inp.container_digest) {
            return Err(StoreError::Integrity("container_digest must be empty or a digest-pinned OCI ref (@sha256:<64hex>)".to_owned()));
        }
        let payload = canonical_ota_signing_payload(ver, inp.release_seq, sev, &amd64, &arm64, &inp.container_digest, inp.schema_reversible, &expires);
        let policy = self.get_ota_policy(company_id)?;
        let sig_hex = if !eff_strict && inp.sign_with_local_key && inp.ml_dsa_65_sig_hex.trim().is_empty() {
            sign_detached_in(SigDomain::OtaRelease, &self.audit_signer()?.keypair, payload.as_bytes())?
        } else {
            inp.ml_dsa_65_sig_hex.trim().to_owned()
        };
        let sig_ok = self.verify_ota_manifest_sig(&policy.pinned_pubkey_hex, payload.as_bytes(), &sig_hex, eff_strict);
        let existing_state: Option<String> = self.conn.query_row(
            "SELECT state FROM ota_releases WHERE company_id = ?1 AND version = ?2",
            params![to_i64(company_id)?, ver],
            |r| r.get(0),
        ).optional()?;
        if let Some(st) = existing_state && st != "staged" {
            return Err(StoreError::Conflict(format!("OTA release '{ver}' is immutable in state '{st}'")));
        }
        let cves_j = serde_json::to_string(&inp.cves_fixed)?;
        let up_j = serde_json::to_string(&inp.upstream_patches)?;
        let now = Utc::now().to_rfc3339();
        self.conn.execute(
            "INSERT INTO ota_releases
                (company_id, version, release_seq, channel, severity, cves_fixed_json, upstream_patches_json,
                 amd64_sha3_256, arm64_sha3_256, container_digest, schema_reversible, expires_utc,
                 ml_dsa_65_sig_hex, sig_verified, state, notes, created_at)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,'staged',?15,?16)
             ON CONFLICT(company_id, version) DO UPDATE SET
                release_seq = excluded.release_seq, channel = excluded.channel, severity = excluded.severity,
                cves_fixed_json = excluded.cves_fixed_json, upstream_patches_json = excluded.upstream_patches_json,
                amd64_sha3_256 = excluded.amd64_sha3_256, arm64_sha3_256 = excluded.arm64_sha3_256,
                container_digest = excluded.container_digest, schema_reversible = excluded.schema_reversible,
                expires_utc = excluded.expires_utc, ml_dsa_65_sig_hex = excluded.ml_dsa_65_sig_hex,
                sig_verified = excluded.sig_verified, notes = excluded.notes",
            params![
                to_i64(company_id)?, ver, to_i64(inp.release_seq)?, ch.as_str(), sev.as_str(),
                cves_j, up_j, amd64, arm64, inp.container_digest.trim(), i32::from(inp.schema_reversible),
                expires, sig_hex, i32::from(sig_ok), inp.notes.trim(), now,
            ],
        )?;
        let id: i64 = self.conn.query_row(
            "SELECT id FROM ota_releases WHERE company_id = ?1 AND version = ?2",
            params![to_i64(company_id)?, ver],
            |r| r.get(0),
        )?;
        Ok((id, sig_ok))
    }

    fn verify_ota_manifest_sig(&self, pinned_pubkey_hex: &str, payload: &[u8], sig_hex: &str, strict_prod: bool) -> bool {
        if sig_hex.trim().is_empty() { return false; }
        let release_ok = verify_detached_in(SigDomain::OtaRelease, PINNED_RELEASE_PUBKEY_HEX.trim(), payload, sig_hex.trim()).unwrap_or(false);
        if strict_prod || release_ok { return release_ok; }
        let pinned_ok = !pinned_pubkey_hex.is_empty()
            && verify_detached_in(SigDomain::OtaRelease, pinned_pubkey_hex, payload, sig_hex.trim()).unwrap_or(false);
        if pinned_ok { return true; }
        self.conn.query_row("SELECT public_key_hex FROM audit_keys ORDER BY rowid DESC LIMIT 1", [], |r| r.get::<_, String>(0))
            .is_ok_and(|pk| verify_detached_in(SigDomain::OtaRelease, &pk, payload, sig_hex.trim()).unwrap_or(false))
    }

    pub fn evaluate_ota_release(&self, company_id: u64, release_id: i64, pre_backup_verified: bool, owner_override: bool) -> Result<OtaEvalResult, StoreError> {
        self.evaluate_ota_release_for_mode(company_id, release_id, pre_backup_verified, owner_override, false)
    }

    pub fn evaluate_ota_release_for_mode(&self, company_id: u64, release_id: i64, pre_backup_verified: bool, owner_override: bool, strict_prod: bool) -> Result<OtaEvalResult, StoreError> {
        let eff_strict = strict_prod || self.is_latched_de_prod()? || crate::slice9::FiscalMode::env_explicit_de_prod();
        let ov = self.ota_overview(company_id)?;
        let rel = ov.releases.iter().find(|r| r.id == release_id).ok_or_else(|| StoreError::NotFound(format!("OTA release #{release_id}")))?;
        let valid_hex64 = |h: &str| h.len() == 64 && h.bytes().all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'));
        let digest_ok = valid_hex64(&rel.amd64_sha3_256)
            && valid_hex64(&rel.arm64_sha3_256)
            && statera_core::ota_update::is_valid_container_digest(&rel.container_digest);
        let payload = canonical_ota_signing_payload(&rel.version, rel.release_seq, rel.severity, &rel.amd64_sha3_256, &rel.arm64_sha3_256, &rel.container_digest, rel.schema_reversible, &rel.expires_utc);
        let live_sig_ok = self.verify_ota_manifest_sig(&ov.policy.pinned_pubkey_hex, payload.as_bytes(), &rel.ml_dsa_65_sig_hex, eff_strict);
        let canary_nodes: Vec<_> = ov.fleet_nodes.iter().filter(|n| n.rollout_ring == 1).collect();
        let canary_soaked_for_rel = !canary_nodes.is_empty() && canary_nodes.iter().all(|n| n.canary_soak_passed && n.health_status == "healthy" && n.current_seq >= rel.release_seq);
        let gate = OtaGateInput {
            pqc_sig_valid: live_sig_ok, digest_valid: digest_ok, current_seq: ov.policy.current_seq, manifest_seq: rel.release_seq,
            now_unix: now_unix(), expires_unix: parse_unix(&rel.expires_utc), channel: ov.policy.channel, severity: rel.severity,
            update_hold: ov.policy.update_hold, pre_backup_verified, schema_reversible: rel.schema_reversible,
            rollout_ring: ov.policy.rollout_ring, canary_soak_passed: if ov.policy.rollout_ring > 1 { canary_soaked_for_rel } else { ov.canary_ring_soaked },
            service_idle: ov.service_idle, in_maintenance_window: is_in_maintenance_window(&ov.policy.maintenance_window_start, &ov.policy.maintenance_window_end),
            auto_kev_immediate: ov.policy.auto_apply_kev_immediately, owner_override,
        };
        Ok(OtaEvalResult { release_id, version: rel.version.clone(), decision: eval_ota_apply(gate), gate })
    }

    pub fn apply_ota_release(&mut self, company_id: u64, release_id: i64, actor_email: &str, owner_override: bool, pre_backup_ack: bool, simulate_health_failure: bool) -> Result<OtaApplyResult, StoreError> {
        self.apply_ota_release_for_mode(company_id, release_id, actor_email, owner_override, pre_backup_ack, simulate_health_failure, false)
    }

    /// Execute pre-update `SQLite` WAL backup snapshot, enforce OTA gate, perform A/B slot swap,
    /// and run the health + ledger probation watchdog (auto-rolling back on any failure).
    #[expect(clippy::too_many_arguments, clippy::fn_params_excessive_bools, reason = "explicit OTA apply safety controls")]
    pub fn apply_ota_release_for_mode(
        &mut self,
        company_id: u64,
        release_id: i64,
        actor_email: &str,
        owner_override: bool,
        pre_backup_ack: bool,
        simulate_health_failure: bool,
        strict_prod: bool,
    ) -> Result<OtaApplyResult, StoreError> {
        let strict_prod = strict_prod || self.is_latched_de_prod()? || crate::slice9::FiscalMode::env_explicit_de_prod();
        let nonce = statera_pqc::random_token_hex(8)?;
        let backup_dir = self
            .conn
            .path()
            .and_then(|p| std::path::Path::new(p).parent())
            .filter(|p| !p.as_os_str().is_empty())
            .map_or_else(
                || std::env::temp_dir().join(format!("statera-ota-{}-{nonce}", std::process::id())),
                |p| p.join(".ota-backups"),
            );
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt as _;
            let mut db_b = std::fs::DirBuilder::new();
            db_b.recursive(true).mode(0o700);
            db_b.create(&backup_dir)
                .map_err(|e| StoreError::Integrity(format!("pre-ota backup dir failed: {e}")))?;
        }
        #[cfg(not(unix))]
        std::fs::create_dir_all(&backup_dir)
            .map_err(|e| StoreError::Integrity(format!("pre-ota backup dir failed: {e}")))?;
        let snap_path = backup_dir.join(format!(
            "pre-ota-c{company_id}-r{release_id}-{}-{nonce}.sqlite",
            Utc::now().timestamp()
        ));
        if strict_prod && simulate_health_failure {
            return Err(StoreError::Forbidden("simulate_health_failure is forbidden in de_prod".to_owned()));
        }
        let mut snap_guard = SnapCleanup { path: snap_path.clone(), keep: false };
        self.snapshot_consistent(&snap_path)
            .map_err(|e| StoreError::Integrity(format!("pre-ota snapshot failed: {e}")))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            std::fs::set_permissions(&snap_path, std::fs::Permissions::from_mode(0o600))
                .map_err(|e| StoreError::Integrity(format!("pre-ota snapshot chmod 0600 failed: {e}")))?;
        }
        let quick_res = rusqlite::Connection::open_with_flags(
            &snap_path,
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )
        .and_then(|c| c.query_row("PRAGMA quick_check", [], |r| r.get::<_, String>(0)))
        .map_err(|e| StoreError::Integrity(format!("pre-ota snapshot quick_check failed: {e}")))?;
        if !quick_res.eq_ignore_ascii_case("ok") {
            return Err(StoreError::Integrity(format!("pre-ota snapshot corrupt: {quick_res}")));
        }
        let snap_db = StateraDb::open_with_key_path(&snap_path, self.audit_key_path().map(std::path::Path::to_path_buf), None)?;
        let snap_ver = snap_db.verify_all()?;
        if !snap_ver.ok {
            return Err(StoreError::Integrity(format!("pre-ota snapshot verification failed: {}", snap_ver.issues.join("; "))));
        }
        snap_db.checkpoint_wal_truncate()?;
        drop(snap_db);
        let _ = std::fs::remove_file(format!("{}-wal", snap_path.display()));
        let _ = std::fs::remove_file(format!("{}-shm", snap_path.display()));
        let backup_ok = true;
        let snap_str = if backup_ok { snap_path.display().to_string() } else { String::new() };
        let eval = self.evaluate_ota_release_for_mode(company_id, release_id, backup_ok && pre_backup_ack, owner_override, strict_prod)?;
        let policy = self.get_ota_policy(company_id)?;
        let from_slot = policy.active_slot.clone();
        let next_slot = flip_slot(&from_slot).to_owned();
        let now = Utc::now().to_rfc3339();

        if eval.decision != OtaApplyDecision::ApplyAtomicSwap {
            let _ = std::fs::remove_file(&snap_path);
            let dec_s = format!("{:?}", eval.decision);
            let sha = sha3_256_hex(format!("ota.defer|{release_id}|{dec_s}|{now}").as_bytes());
            self.conn.execute(
                "INSERT INTO ota_rollout_history
                    (company_id, release_id, version, action, decision, from_slot, to_slot,
                     backup_snapshot_path, actor_email, entry_sha3_256, notes, created_at)
                 VALUES (?1,?2,?3,'evaluate_denied',?4,?5,?5,'',?6,?7,'Blocked by release safety gate',?8)",
                params![to_i64(company_id)?, release_id, eval.version, dec_s, from_slot, actor_email, sha, now],
            )?;
            return Ok(OtaApplyResult {
                release_id,
                version: eval.version,
                gate_decision: eval.decision,
                health_outcome: None,
                active_slot: from_slot,
                backup_snapshot_path: String::new(),
            });
        }

        let wd = eval_health_watchdog(!simulate_health_failure, self.verify_all().is_ok_and(|r| r.ok));
        let signer = self.audit_signer()?;
        let cid_i = to_i64(company_id)?;
        let tx = self.conn.savepoint()?;
        let (final_slot, rel_state, hist_action, notes) = match wd {
            OtaHealthOutcome::CommitNewSlot => {
                tx.execute(
                    "UPDATE ota_releases SET state = 'superseded' WHERE company_id = ?1 AND state IN ('applied', 'staged_for_host') AND id != ?2",
                    params![cid_i, release_id],
                )?;
                Self::persist_ota_slot_state_tx(&tx, company_id, &policy, &eval.version, eval.gate.manifest_seq, &next_slot, &now)?;
                (next_slot, "staged_for_host", "apply_staged_ledger", "Control-plane pre-backup + signature verification + ledger slot staged (host binary swap requires running the exported A/B host runner)")
            }
            OtaHealthOutcome::AutoRollbackPreviousSlot => (
                from_slot.clone(), "rolled_back", "auto_rollback",
                "Probation health/ledger watchdog FAILED -> automatically restored previous A/B slot",
            ),
        };
        tx.execute("UPDATE ota_releases SET state = ?1 WHERE id = ?2 AND company_id = ?3", params![rel_state, release_id, cid_i])?;
        let sha = sha3_256_hex(format!("ota.{hist_action}|{release_id}|{final_slot}|{now}").as_bytes());
        tx.execute(
            "INSERT INTO ota_rollout_history (company_id, release_id, version, action, decision, from_slot, to_slot, backup_snapshot_path, actor_email, entry_sha3_256, notes, created_at)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12)",
            params![cid_i, release_id, eval.version, hist_action, format!("{wd:?}"), from_slot, final_slot, snap_str, actor_email, sha, notes, now],
        )?;
        signer.append_tx(&tx, "ota.apply", format!("c={company_id}|rid={release_id}|ver={}|action={hist_action}|slot={final_slot}|actor={actor_email}", eval.version).as_bytes())?;
        tx.commit()?;
        if wd == OtaHealthOutcome::CommitNewSlot && backup_ok {
            snap_guard.keep = true;
        }
        let persisted_snap = if snap_guard.keep { snap_str } else { String::new() };
        Ok(OtaApplyResult { release_id, version: eval.version, gate_decision: eval.decision, health_outcome: Some(wd), active_slot: final_slot, backup_snapshot_path: persisted_snap })
    }

    pub fn manual_rollback_ota(&mut self, company_id: u64, release_id: i64, actor_email: &str, reason: &str) -> Result<String, StoreError> {
        let cid_i = to_i64(company_id)?;
        let (rel_ver, rel_state): (String, String) = self.conn
            .query_row("SELECT version, state FROM ota_releases WHERE id = ?1 AND company_id = ?2", params![release_id, cid_i], |r| Ok((r.get(0)?, r.get(1)?)))
            .map_err(|_| StoreError::NotFound(format!("OTA release #{release_id}")))?;
        if rel_state != "applied" && rel_state != "staged_for_host" {
            return Err(StoreError::Conflict(format!("OTA release #{release_id} is in state '{rel_state}' and cannot be rolled back (must be 'staged_for_host' or 'applied')")));
        }
        let prev_ver: String = self.conn
            .query_row(
                "SELECT version FROM ota_releases WHERE company_id = ?1 AND state = 'superseded' AND id != ?2 ORDER BY release_seq DESC, id DESC LIMIT 1",
                params![cid_i, release_id],
                |r| r.get(0),
            )
            .optional()?
            .unwrap_or_else(|| format!("prev-before-{rel_ver}"));
        let policy = self.get_ota_policy(company_id)?;
        let prev_slot = flip_slot(&policy.active_slot).to_owned();
        let now = Utc::now().to_rfc3339();
        let signer = self.audit_signer()?;
        let tx = self.conn.savepoint()?;
        Self::persist_ota_slot_state_tx(&tx, company_id, &policy, &prev_ver, policy.current_seq, &prev_slot, &now)?;
        tx.execute("UPDATE ota_releases SET state = 'rolled_back' WHERE id = ?1 AND company_id = ?2", params![release_id, cid_i])?;
        let sha = sha3_256_hex(format!("ota.manual_rollback|{release_id}|{prev_slot}|{now}").as_bytes());
        tx.execute(
            "INSERT INTO ota_rollout_history (company_id, release_id, version, action, decision, from_slot, to_slot, backup_snapshot_path, actor_email, entry_sha3_256, notes, created_at)
             VALUES (?1,?2,?3,'manual_rollback','AutoRollbackPreviousSlot',?4,?5,'',?6,?7,?8,?9)",
            params![cid_i, release_id, rel_ver, policy.active_slot, prev_slot, actor_email, sha, reason.trim(), now],
        )?;
        signer.append_tx(&tx, "ota.rollback", format!("c={company_id}|rid={release_id}|ver={rel_ver}|slot={prev_slot}|actor={actor_email}").as_bytes())?;
        tx.commit()?;
        Ok(prev_slot)
    }

    fn persist_ota_slot_state_tx(conn: &rusqlite::Connection, company_id: u64, policy: &OtaPolicyRow, version: &str, seq: u64, slot: &str, now: &str) -> Result<(), StoreError> {
        conn.execute(
            "INSERT INTO ota_policy (company_id, channel, auto_apply_security, auto_apply_kev_immediately, maintenance_window_start, maintenance_window_end, update_hold, hold_reason, rollout_ring, health_watchdog_sec, release_feed_url, pinned_pubkey_hex, current_version, current_seq, active_slot, updated_at)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16)
             ON CONFLICT(company_id) DO UPDATE SET current_version = excluded.current_version, current_seq = MAX(ota_policy.current_seq, excluded.current_seq), active_slot = excluded.active_slot, updated_at = excluded.updated_at",
            params![
                to_i64(company_id)?, policy.channel.as_str(), i32::from(policy.auto_apply_security),
                i32::from(policy.auto_apply_kev_immediately), policy.maintenance_window_start,
                policy.maintenance_window_end, i32::from(policy.update_hold), policy.hold_reason,
                to_i64(policy.rollout_ring)?, policy.health_watchdog_sec, policy.release_feed_url,
                policy.pinned_pubkey_hex, version, to_i64(seq)?, slot, now,
            ],
        )?;
        conn.execute(
            "UPDATE ota_policy SET current_version = ?1, current_seq = MAX(current_seq, ?2), active_slot = ?3, updated_at = ?4",
            params![version, to_i64(seq)?, slot, now],
        )?;
        Ok(())
    }

    pub fn upsert_ota_fleet_node(
        &mut self,
        company_id: u64,
        inp: &UpsertOtaFleetNodeInput,
    ) -> Result<i64, StoreError> {
        let now = Utc::now().to_rfc3339();
        self.conn.execute(
            "INSERT INTO ota_fleet_nodes
                (company_id, node_name, place_kind, rollout_ring, current_version, current_seq,
                 active_slot, health_status, canary_soak_hours, canary_soak_passed, last_heartbeat_at)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11)
             ON CONFLICT(company_id, node_name) DO UPDATE SET
                place_kind = excluded.place_kind, rollout_ring = excluded.rollout_ring,
                current_version = excluded.current_version, current_seq = excluded.current_seq,
                active_slot = excluded.active_slot, health_status = excluded.health_status,
                canary_soak_hours = excluded.canary_soak_hours, canary_soak_passed = excluded.canary_soak_passed,
                last_heartbeat_at = excluded.last_heartbeat_at",
            params![
                to_i64(company_id)?, inp.node_name.trim(), inp.place_kind.trim(),
                to_i64(inp.rollout_ring.min(2))?, inp.current_version.trim(), to_i64(inp.current_seq)?,
                inp.active_slot.trim(), inp.health_status.trim(), inp.canary_soak_hours,
                i32::from(inp.canary_soak_passed), now,
            ],
        )?;
        let id: i64 = self.conn.query_row(
            "SELECT id FROM ota_fleet_nodes WHERE company_id = ?1 AND node_name = ?2",
            params![to_i64(company_id)?, inp.node_name.trim()],
            |r| r.get(0),
        )?;
        Ok(id)
    }
}

struct SnapCleanup { path: std::path::PathBuf, keep: bool }
impl Drop for SnapCleanup {
    fn drop(&mut self) { if !self.keep { let _ = std::fs::remove_file(&self.path); } }
}
