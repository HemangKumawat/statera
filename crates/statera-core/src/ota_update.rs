//! Pure `#![forbid(unsafe_code)]` PQC-signed OTA update & patch kernel.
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

/// Validate an optional OCI container digest (`""`, `sha256:<64hex>`, or `<oci-ref>@sha256:<64hex>`).
/// Rejects whitespace, control chars, canonical delimiter `|`, empty refs, and mutable tags.
#[must_use]
pub fn is_valid_container_digest(raw: &str) -> bool {
    let t = raw.trim();
    if t.is_empty() {
        return true;
    }
    if t.bytes().any(|b| b <= 0x20 || b == b'|' || b == 0x7f) {
        return false;
    }
    let hex64 = |h: &str| h.len() == 64 && h.bytes().all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'));
    if let Some(h) = t.strip_prefix("sha256:") {
        return hex64(h);
    }
    if let Some((repo, h)) = t.rsplit_once("@sha256:") {
        return !repo.is_empty()
            && repo.len() <= 255
            && !repo.starts_with('/')
            && !repo.ends_with('/')
            && repo.split('/').all(|seg| !seg.is_empty() && seg != "." && seg != ".." && !seg.bytes().any(|b| b.is_ascii_uppercase()))
            && repo.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'.' | b'_' | b'/' | b'-' | b':'))
            && hex64(h);
    }
    false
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
    let compiled_seq = compiled_release_seq();
    let ch = channel.as_str();
    format!(
        "#!/usr/bin/env bash\n\
         # Statera Atomic A/B OTA Updater (Signed · Channel: {ch})\n\
         # Maintenance window: {safe_start}..{safe_end} | Watchdog: {watchdog_sec}s\n\
         # Feed: {safe_feed}\n\
         set -euo pipefail\n\
         BASE=\"${{STATERA_BASE_DIR:-/opt/statera}}\"\n\
         DB=\"${{STATERA_DB:-$BASE/data/statera.db}}\"\n\
         PORT=\"${{STATERA_PORT:-8432}}\"\n\
         SERVICE=\"${{STATERA_SERVICE:-statera.service}}\"\n\
         SEQ_FILE=\"$BASE/data/current_ota_seq\"\n\
         MIN_SEQ=\"$(cat \"$SEQ_FILE\" 2>/dev/null || echo {compiled_seq})\"\n\
         if [[ ! \"$MIN_SEQ\" =~ ^[0-9]+$ ]] || [[ \"$MIN_SEQ\" -lt {compiled_seq} ]]; then MIN_SEQ={compiled_seq}; fi\n\
         PREV_TARGET=\"$(readlink -f \"$BASE/current\")\"\n\
         NEXT_SLOT=\"$BASE/slot_b\"\n\
         [[ \"$PREV_TARGET\" == *slot_b* ]] && NEXT_SLOT=\"$BASE/slot_a\"\n\
         echo \"[1/5] Pre-update SQLite WAL backup + read-only copy integrity verification...\"\n\
         umask 077\n\
         SNAP=\"$BASE/backups/pre-ota-$(date -u +%Y%m%dT%H%M%SZ).sqlite\"\n\
         mkdir -p \"$BASE/backups\" \"$NEXT_SLOT\" && chmod 0700 \"$BASE/backups\"\n\
         sqlite3 \"$DB\" \".backup '$SNAP'\"\n\
         chmod 0600 \"$SNAP\"\n\
         sqlite3 -readonly \"$SNAP\" \"PRAGMA quick_check;\" | grep -qi '^ok$'\n\
         SNAP_VERIFY=\"$BASE/backups/.verify-copy.$$.sqlite\"\n\
         trap 'rm -f \"$SNAP_VERIFY\" \"${{SNAP_VERIFY}}-wal\" \"${{SNAP_VERIFY}}-shm\"' EXIT\n\
         install -m 0600 \"$SNAP\" \"$SNAP_VERIFY\"\n\
         \"$BASE/current/statera\" --db \"$SNAP_VERIFY\" verify --json >/dev/null\n\
         rm -f \"$SNAP_VERIFY\" \"${{SNAP_VERIFY}}-wal\" \"${{SNAP_VERIFY}}-shm\"\n\
         echo \"[2/5] Verify pinned release signature + channel + expiry + SHA3-256 + anti-rollback (seq > $MIN_SEQ)...\"\n\
         VERIFY_OUT=\"$(\"$BASE/current/statera\" ota verify-manifest --manifest \"$BASE/staged/ota-manifest.json\" --binary \"$NEXT_SLOT/statera\" --min-seq \"$MIN_SEQ\" --channel \"{ch}\")\"\n\
         NEW_SEQ=\"$(printf '%s\\n' \"$VERIFY_OUT\" | sed -n 's/.*\"release_seq\": *\\([0-9][0-9]*\\).*/\\1/p' | sed -n '1p')\"\n\
         [[ -n \"$NEW_SEQ\" && \"$NEW_SEQ\" -gt \"$MIN_SEQ\" ]]\n\
         echo \"[3/5] Atomic symlink swap -> $NEXT_SLOT & restart $SERVICE...\"\n\
         ln -sfn \"$NEXT_SLOT\" \"$BASE/current.next\" && mv -Tf \"$BASE/current.next\" \"$BASE/current\"\n\
         [[ -f \"$BASE/data/statera.env\" ]] && {{ set -a; source \"$BASE/data/statera.env\"; set +a; }}\n\
         echo \"[4/5] Probation health watchdog ({watchdog_sec}s: restart + /up + GoBD ledger verify)...\"\n\
         if ! systemctl restart \"$SERVICE\" || ! timeout \"{watchdog_sec}\" bash -c 'until \"$1/current/statera\" container healthcheck --port \"$2\" >/dev/null 2>&1; do sleep 2; done' _ \"$BASE\" \"$PORT\" || ! \"$BASE/current/statera\" --db \"$DB\" verify --json >/dev/null; then\n\
           echo \"[ROLLBACK] Restart, health, or ledger verification failed — stopping $SERVICE & atomically restoring $PREV_TARGET + $SNAP immediately!\" >&2\n\
           if ! systemctl stop \"$SERVICE\"; then\n\
             echo \"[FATAL] Could not stop $SERVICE — refusing to overwrite live SQLite DB under active writer!\" >&2\n\
             exit 2\n\
           fi\n\
           ln -sfn \"$PREV_TARGET\" \"$BASE/current.next\" && mv -Tf \"$BASE/current.next\" \"$BASE/current\"\n\
           install -m 0600 \"$SNAP\" \"${{DB}}.rollback.tmp\" && rm -f \"${{DB}}-wal\" \"${{DB}}-shm\" && mv -f \"${{DB}}.rollback.tmp\" \"$DB\"\n\
           systemctl start \"$SERVICE\"\n\
           exit 1\n\
         fi\n\
         printf '%s\\n' \"$NEW_SEQ\" > \"${{SEQ_FILE}}.tmp\" && mv -f \"${{SEQ_FILE}}.tmp\" \"$SEQ_FILE\"\n\
         echo \"[5/5] Committed A/B slot $NEXT_SLOT cleanly (anti-rollback floor=$NEW_SEQ).\"\n\
         \n\
         # --- Podman Quadlet Digest-Pinned Unit (~/.config/containers/systemd/statera.container) ---\n\
         # [Container]\n\
         # Image={img_repo}@sha256:<PINNED_FROM_SIGNED_MANIFEST>\n\
         # AutoUpdate=local\n\
         # PublishPort=8432:8080\n\
         # Volume=statera-data:/storage:Z\n\
         # HealthCmd=[\"/usr/local/bin/statera\", \"container\", \"healthcheck\"]\n\
         # HealthOnFailure=stop\n",
        img_repo = default_container_image_repo(),
    )
}

/// Monotonic anti-rollback sequence number parser matching `.github/workflows/release-container.yml` 1-to-1:
/// `((major * 1000 + minor) * 1000 + patch) * 10_000 + offset`
/// where `alpha=1000, beta=2000, rc=3000, GA=5000, sec=6000, patch=7000` (+ `num` for tagged builds).
#[must_use]
pub fn parse_release_seq(version: &str) -> Option<u64> {
    let s = version.trim().strip_prefix('v').unwrap_or(version.trim());
    let (core, pre) = match s.split_once('-') {
        Some((c, p)) => (c, Some(p)),
        None => (s, None),
    };
    let mut parts = core.split('.');
    let maj: u64 = parts.next()?.parse().ok()?;
    let min: u64 = parts.next()?.parse().ok()?;
    let pat: u64 = parts.next()?.parse().ok()?;
    if parts.next().is_some() || min >= 1_000 || pat >= 1_000 {
        return None;
    }
    let offset: u64 = match pre {
        None => 5_000,
        Some(tag_str) => {
            let (base, rest) = if let Some(r) = tag_str.strip_prefix("alpha") {
                (1_000_u64, r)
            } else if let Some(r) = tag_str.strip_prefix("beta") {
                (2_000_u64, r)
            } else if let Some(r) = tag_str.strip_prefix("rc") {
                (3_000_u64, r)
            } else if let Some(r) = tag_str.strip_prefix("sec") {
                (6_000_u64, r)
            } else {
                (7_000_u64, tag_str.strip_prefix("patch")?)
            };
            let digits = rest.strip_prefix('.').unwrap_or(rest);
            if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            let num: u64 = digits.parse().ok()?;
            if num == 0 || num >= 1_000 {
                return None;
            }
            base + num
        }
    };
    maj.checked_mul(1_000)?
        .checked_add(min)?
        .checked_mul(1_000)?
        .checked_add(pat)?
        .checked_mul(10_000)?
        .checked_add(offset)
}

/// Canonical compiled version string (respecting `STATERA_VERSION` Docker/CI build override).
#[must_use]
pub fn compiled_release_version() -> &'static str {
    option_env!("STATERA_VERSION")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(env!("CARGO_PKG_VERSION"))
}

/// Monotonic anti-rollback sequence number for the compiled binary version, matching CI's
/// `((maj*1000+min)*1000+pat)*10_000 + offset` encoding (e.g. `0.12.0` -> `120_005_000`).
#[must_use]
pub fn compiled_release_seq() -> u64 {
    parse_release_seq(compiled_release_version())
        .or_else(|| parse_release_seq(env!("CARGO_PKG_VERSION")))
        .unwrap_or(1)
}

/// Canonical upstream GitHub `owner/repo` slug derived from `Cargo.toml` (`repository`), overrideable via `STATERA_RELEASE_REPO`.
pub fn default_github_repo_slug() -> String {
    option_env!("STATERA_RELEASE_REPO")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map_or_else(
            || {
                env!("CARGO_PKG_REPOSITORY")
                    .trim_end_matches('/')
                    .trim_start_matches("https://github.com/")
                    .to_owned()
            },
            ToOwned::to_owned,
        )
}

/// Canonical default signed OTA release feed URL matching `Cargo.toml` and `release-container.yml`.
pub fn default_ota_feed_url() -> String {
    format!(
        "https://github.com/{}/releases/latest/download/ota-manifest.json",
        default_github_repo_slug()
    )
}

/// Canonical OCI container registry repository matching `Cargo.toml` and `release-container.yml`.
pub fn default_container_image_repo() -> String {
    format!("ghcr.io/{}", default_github_repo_slug().to_ascii_lowercase())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn release_seq_parser_matches_ci_total_order() {
        assert_eq!(parse_release_seq("0.12.0"), Some(120_005_000));
        assert_eq!(parse_release_seq("v0.12.0-rc1"), Some(120_003_001));
        assert_eq!(parse_release_seq("0.12.0-sec1"), Some(120_006_001));
        assert_eq!(parse_release_seq("0.12.0-patch.2"), Some(120_007_002));
        assert_eq!(parse_release_seq("0.12.1"), Some(120_015_000));
        assert!(parse_release_seq("0.12.0-rc1") < parse_release_seq("0.12.0"));
        assert!(parse_release_seq("0.12.0") < parse_release_seq("0.12.0-sec1"));
        assert!(parse_release_seq("0.12.0-sec1") < parse_release_seq("0.12.0-patch1"));
        assert!(parse_release_seq("0.12.0-patch1") < parse_release_seq("0.12.1"));
        assert_eq!(parse_release_seq("0.12.0-rc0"), None);
        assert_eq!(parse_release_seq("0.1000.0"), None);
        assert_eq!(compiled_release_seq(), parse_release_seq(compiled_release_version()).expect("valid pkg version"));
        assert!(compiled_release_seq() >= 130_005_000);
    }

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
