//! Pure `#![forbid(unsafe_code)]` Internet Winter (`IWinter`) PQC-signed OTA update & patch kernel.
//!
//! Mirrors `proof/OtaUpdateSafety.lean` 1-to-1 (12 kernel-checked Lean 4 theorems):
//! - Mandatory `ML-DSA-65` manifest signature & `SHA3-256` payload digest verification
//! - TUF anti-rollback (`manifest_seq > current_seq`) & anti-freeze (`now < expires`)
//! - Upstream-patch-first channel discipline (`security_only` blocks feature upgrades)
//! - Active-service & maintenance-window guard (defers during open POS checks / lab runs)
//! - Pre-update `SQLite` WAL snapshot guard + Canary Ring 1 soak gating Ring 2 fleet rollout
//! - 60-second post-swap probation watchdog with unconditional A/B slot auto-rollback.

#![forbid(unsafe_code)]

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OtaChannel {
    SecurityOnly,
    Stable,
    Canary,
}

impl OtaChannel {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::SecurityOnly => "security_only",
            Self::Stable => "stable",
            Self::Canary => "canary",
        }
    }

    #[must_use]
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "security_only" | "security" | "patches" => Some(Self::SecurityOnly),
            "stable" | "standard" => Some(Self::Stable),
            "canary" | "preview" => Some(Self::Canary),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReleaseSeverity {
    KevEmergency,
    SecurityPatch,
    FeatureRelease,
}

impl ReleaseSeverity {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::KevEmergency => "kev_emergency",
            Self::SecurityPatch => "security_patch",
            Self::FeatureRelease => "feature_release",
        }
    }

    #[must_use]
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "kev_emergency" | "kev" | "critical_kev" => Some(Self::KevEmergency),
            "security_patch" | "security" | "patch" => Some(Self::SecurityPatch),
            "feature_release" | "feature" | "minor" | "major" => Some(Self::FeatureRelease),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OtaApplyDecision {
    ApplyAtomicSwap,
    DenyInvalidPqcSig,
    DenyDigestMismatch,
    DenyRollback,
    DenyExpiredManifest,
    DenyChannelMismatch,
    DenyUpdateHold,
    DenyPreBackupMissing,
    DenyNonReversibleSchema,
    DenyCanaryNotSoaked,
    DeferActiveServiceOrWindow,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OtaHealthOutcome {
    CommitNewSlot,
    AutoRollbackPreviousSlot,
}

#[expect(
    clippy::struct_excessive_bools,
    reason = "1-to-1 mirror of Statera.OtaUpdateSafety.OtaGateInput in proof/OtaUpdateSafety.lean"
)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct OtaGateInput {
    pub pqc_sig_valid: bool,
    pub digest_valid: bool,
    pub current_seq: u64,
    pub manifest_seq: u64,
    pub now_unix: u64,
    pub expires_unix: u64,
    pub channel: OtaChannel,
    pub severity: ReleaseSeverity,
    pub update_hold: bool,
    pub pre_backup_verified: bool,
    pub schema_reversible: bool,
    pub rollout_ring: u64,
    pub canary_soak_passed: bool,
    pub service_idle: bool,
    pub in_maintenance_window: bool,
    pub auto_kev_immediate: bool,
    pub owner_override: bool,
}

/// Mirror of `Statera.OtaUpdateSafety.evalChannelAllows`.
#[must_use]
pub const fn eval_channel_allows(chan: OtaChannel, sev: ReleaseSeverity) -> bool {
    !matches!((chan, sev), (OtaChannel::SecurityOnly, ReleaseSeverity::FeatureRelease))
}

/// Mirror of `Statera.OtaUpdateSafety.evalOtaApply`.
#[must_use]
pub const fn eval_ota_apply(g: OtaGateInput) -> OtaApplyDecision {
    if !g.pqc_sig_valid {
        OtaApplyDecision::DenyInvalidPqcSig
    } else if !g.digest_valid {
        OtaApplyDecision::DenyDigestMismatch
    } else if g.manifest_seq <= g.current_seq {
        OtaApplyDecision::DenyRollback
    } else if g.now_unix >= g.expires_unix {
        OtaApplyDecision::DenyExpiredManifest
    } else if !eval_channel_allows(g.channel, g.severity) {
        OtaApplyDecision::DenyChannelMismatch
    } else if g.update_hold && !g.owner_override {
        OtaApplyDecision::DenyUpdateHold
    } else if !g.pre_backup_verified {
        OtaApplyDecision::DenyPreBackupMissing
    } else if !g.schema_reversible && !g.owner_override {
        OtaApplyDecision::DenyNonReversibleSchema
    } else if g.rollout_ring >= 2 && !g.canary_soak_passed && !g.owner_override {
        OtaApplyDecision::DenyCanaryNotSoaked
    } else if !(g.owner_override
        || (g.service_idle && g.in_maintenance_window)
        || (matches!(g.severity, ReleaseSeverity::KevEmergency) && g.auto_kev_immediate))
    {
        OtaApplyDecision::DeferActiveServiceOrWindow
    } else {
        OtaApplyDecision::ApplyAtomicSwap
    }
}

/// Mirror of `Statera.OtaUpdateSafety.evalHealthWatchdog`.
#[must_use]
pub const fn eval_health_watchdog(health_ok: bool, ledger_verified: bool) -> OtaHealthOutcome {
    if health_ok && ledger_verified {
        OtaHealthOutcome::CommitNewSlot
    } else {
        OtaHealthOutcome::AutoRollbackPreviousSlot
    }
}

/// Canonical deterministic signing payload for a PQC `ML-DSA-65` OTA release manifest.
#[must_use]
#[expect(clippy::too_many_arguments, reason = "explicit canonical OTA manifest fields")]
pub fn canonical_ota_signing_payload(
    version: &str,
    release_seq: u64,
    severity: ReleaseSeverity,
    amd64_sha3_256: &str,
    arm64_sha3_256: &str,
    container_digest: &str,
    schema_reversible: bool,
    expires_utc: &str,
) -> String {
    format!(
        "statera.ota.v1|ver={}|seq={release_seq}|sev={}|amd64={}|arm64={}|oci={}|rev={schema_reversible}|exp={}",
        version.trim(),
        severity.as_str(),
        amd64_sha3_256.trim(),
        arm64_sha3_256.trim(),
        container_digest.trim(),
        expires_utc.trim(),
    )
}

/// Render copy-pasteable Atomic A/B Binary Updater + Digest-Pinned Podman Quadlet runner.
#[must_use]
pub fn render_ota_runner_bundle(
    channel: OtaChannel,
    window_start: &str,
    window_end: &str,
    watchdog_sec: i64,
    feed_url: &str,
) -> String {
    let clean_line = |s: &str| -> String {
        s.chars()
            .filter(|c| !c.is_control() && !matches!(c, '`' | '$' | ';' | '"' | '\''))
            .collect()
    };
    let safe_start = clean_line(window_start);
    let safe_end = clean_line(window_end);
    let safe_feed = clean_line(feed_url);
    format!(
        "#!/usr/bin/env bash\n\
         # Statera Atomic A/B OTA Updater (IWinter PQC-Verified · Channel: {})\n\
         # Maintenance window: {safe_start}..{safe_end} | Watchdog: {watchdog_sec}s\n\
         # Feed: {safe_feed}\n\
         set -euo pipefail\n\
         BASE=\"${{STATERA_BASE_DIR:-/opt/statera}}\"\n\
         DB=\"${{STATERA_DB:-$BASE/data/statera.sqlite}}\"\n\
         PORT=\"${{STATERA_PORT:-8080}}\"\n\
         SERVICE=\"${{STATERA_SERVICE:-statera.service}}\"\n\
         SEQ_FILE=\"$BASE/data/current_ota_seq\"\n\
         MIN_SEQ=\"$(cat \"$SEQ_FILE\" 2>/dev/null || echo 0)\"\n\
         PREV_TARGET=\"$(readlink -f \"$BASE/current\")\"\n\
         NEXT_SLOT=\"$BASE/slot_b\"\n\
         [[ \"$PREV_TARGET\" == *slot_b* ]] && NEXT_SLOT=\"$BASE/slot_a\"\n\
         echo \"[1/5] Pre-update SQLite WAL backup + GoBD verification...\"\n\
         SNAP=\"$BASE/backups/pre-ota-$(date -u +%Y%m%dT%H%M%SZ).sqlite\"\n\
         mkdir -p \"$BASE/backups\" \"$NEXT_SLOT\" && chmod 0700 \"$BASE/backups\"\n\
         sqlite3 \"$DB\" \".backup '$SNAP'\" && chmod 0600 \"$SNAP\"\n\
         echo \"[2/5] Verify ML-DSA-65 pinned manifest + expiry + SHA3-256 + anti-rollback (seq > $MIN_SEQ)...\"\n\
         NEW_SEQ=\"$(\"$BASE/current/statera\" ota verify-manifest --manifest \"$BASE/staged/ota-manifest.json\" --binary \"$NEXT_SLOT/statera\" --min-seq \"$MIN_SEQ\" | sed -n 's/.*\"release_seq\": *\\([0-9][0-9]*\\).*/\\1/p' | head -n1)\"\n\
         [[ -n \"$NEW_SEQ\" && \"$NEW_SEQ\" -gt \"$MIN_SEQ\" ]]\n\
         echo \"[3/5] Atomic symlink swap -> $NEXT_SLOT & restart $SERVICE...\"\n\
         ln -sfn \"$NEXT_SLOT\" \"$BASE/current.next\" && mv -Tf \"$BASE/current.next\" \"$BASE/current\"\n\
         systemctl restart \"$SERVICE\"\n\
         echo \"[4/5] Probation health watchdog ({watchdog_sec}s: /up + GoBD ledger verify)...\"\n\
         if ! timeout \"{watchdog_sec}\" bash -c 'until curl -fsS \"http://127.0.0.1:'\"$PORT\"'/up\" >/dev/null; do sleep 2; done' || ! \"$BASE/current/statera\" --db \"$DB\" verify --json >/dev/null; then\n\
           echo \"[ROLLBACK] Health or ledger verification failed — stopping $SERVICE & restoring $PREV_TARGET + $SNAP immediately!\" >&2\n\
           systemctl stop \"$SERVICE\" || true\n\
           ln -sfn \"$PREV_TARGET\" \"$BASE/current.next\" && mv -Tf \"$BASE/current.next\" \"$BASE/current\"\n\
           cp -f \"$SNAP\" \"$DB\" && rm -f \"${{DB}}-wal\" \"${{DB}}-shm\"\n\
           systemctl start \"$SERVICE\"\n\
           exit 1\n\
         fi\n\
         printf '%s\\n' \"$NEW_SEQ\" > \"${{SEQ_FILE}}.tmp\" && mv -f \"${{SEQ_FILE}}.tmp\" \"$SEQ_FILE\"\n\
         echo \"[5/5] Committed A/B slot $NEXT_SLOT cleanly (anti-rollback floor=$NEW_SEQ).\"\n\
         \n\
         # --- Podman Quadlet Digest-Pinned Unit (~/.config/containers/systemd/statera.container) ---\n\
         # [Container]\n\
         # Image=ghcr.io/hemangkumawat/statera@sha256:<PINNED_FROM_ML_DSA_65_MANIFEST>\n\
         # AutoUpdate=local\n\
         # PublishPort=8432:8080\n\
         # Volume=statera-data:/storage:Z\n\
         # HealthCmd=/usr/local/bin/statera container healthcheck\n\
         # HealthOnFailure=stop\n",
        channel.as_str(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn valid_base() -> OtaGateInput {
        OtaGateInput {
            pqc_sig_valid: true,
            digest_valid: true,
            current_seq: 7,
            manifest_seq: 8,
            now_unix: 1_797_120_000,
            expires_unix: 1_797_724_800,
            channel: OtaChannel::SecurityOnly,
            severity: ReleaseSeverity::SecurityPatch,
            update_hold: false,
            pre_backup_verified: true,
            schema_reversible: true,
            rollout_ring: 1,
            canary_soak_passed: true,
            service_idle: true,
            in_maintenance_window: true,
            auto_kev_immediate: false,
            owner_override: false,
        }
    }

    #[test]
    fn lean_mirrored_ota_invariants_hold() {
        let mut g = valid_base();
        assert_eq!(eval_ota_apply(g), OtaApplyDecision::ApplyAtomicSwap);

        g.pqc_sig_valid = false;
        assert_eq!(eval_ota_apply(g), OtaApplyDecision::DenyInvalidPqcSig);

        g = valid_base();
        g.manifest_seq = 7;
        assert_eq!(eval_ota_apply(g), OtaApplyDecision::DenyRollback);

        g = valid_base();
        g.now_unix = g.expires_unix;
        assert_eq!(eval_ota_apply(g), OtaApplyDecision::DenyExpiredManifest);

        g = valid_base();
        g.severity = ReleaseSeverity::FeatureRelease;
        assert_eq!(eval_ota_apply(g), OtaApplyDecision::DenyChannelMismatch);

        g = valid_base();
        g.service_idle = false;
        assert_eq!(eval_ota_apply(g), OtaApplyDecision::DeferActiveServiceOrWindow);

        g.severity = ReleaseSeverity::KevEmergency;
        g.auto_kev_immediate = true;
        assert_eq!(eval_ota_apply(g), OtaApplyDecision::ApplyAtomicSwap);

        g = valid_base();
        g.rollout_ring = 2;
        g.canary_soak_passed = false;
        assert_eq!(eval_ota_apply(g), OtaApplyDecision::DenyCanaryNotSoaked);

        g = valid_base();
        g.pre_backup_verified = false;
        assert_eq!(eval_ota_apply(g), OtaApplyDecision::DenyPreBackupMissing);

        assert_eq!(
            eval_health_watchdog(true, false),
            OtaHealthOutcome::AutoRollbackPreviousSlot
        );
        assert_eq!(
            eval_health_watchdog(true, true),
            OtaHealthOutcome::CommitNewSlot
        );
    }
}
