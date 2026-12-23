//! CLI commands for signed OTA release manifests & atomic A/B runners:
//! - `statera ota sign-manifest ...`
//! - `statera ota verify-manifest --manifest <json> --binary <path> [--pubkey <hex>]`
//! - `statera ota export-runner [--channel security_only|stable|canary]`

use std::fs;
use std::path::{Path, PathBuf};

use chrono::{Duration, Utc};
use clap::Subcommand;
use serde::{Deserialize, Serialize};
use serde_json::json;
use statera_core::ota_update::{
    OtaChannel, ReleaseSeverity, canonical_ota_signing_payload, render_ota_runner_bundle,
};
use statera_pqc::{
    PINNED_RELEASE_PUBKEY_HEX, SigDomain, generate_ml_dsa_65_keypair, load_audit_keypair_file,
    save_audit_keypair_0600, sha3_256_hex, sign_detached_in, verify_detached_in,
};

#[derive(Debug, Subcommand)]
pub enum OtaCliAction {
    /// Generate a fresh signed OTA/module root release keypair (`0600` JSON, zero secret printed)
    Keygen {
        #[arg(long)]
        out: PathBuf,
        #[arg(long, default_value = "statera-ota-root-v1")]
        key_id: String,
    },
    /// Sign a release binary + container digest for OTA verification
    SignManifest {
        #[arg(long)]
        version: String,
        #[arg(long)]
        seq: u64,
        #[arg(long, default_value = "security_patch")]
        severity: String,
        #[arg(long)]
        binary: PathBuf,
        #[arg(long)]
        arm64_binary: Option<PathBuf>,
        #[arg(long)]
        keyfile: PathBuf,
        #[arg(long, default_value = "")]
        container_digest: String,
        #[arg(long, default_value = "")]
        cves: String,
        /// Explicitly attest that any DB schema changes in this release are backward-reversible
        #[arg(long, default_value_t = false)]
        schema_reversible: bool,
        #[arg(long)]
        out: Option<PathBuf>,
    },
    /// Verify signed OTA manifest, binary SHA3-256 digest (for host arch or `--arch`), channel policy, and anti-rollback sequence
    VerifyManifest {
        #[arg(long)]
        manifest: PathBuf,
        #[arg(long)]
        binary: Option<PathBuf>,
        #[arg(long)]
        arch: Option<String>,
        #[arg(long)]
        pubkey: Option<String>,
        #[arg(long)]
        min_seq: Option<u64>,
        #[arg(long)]
        channel: Option<String>,
        /// Allow verifying a manifest whose `release_seq` equals the compiled binary's own seq (for release CI self-verification)
        #[arg(long, default_value_t = false)]
        allow_same_seq: bool,
    },
    /// Export the atomic A/B binary updater & digest-pinned Podman Quadlet bundle
    ExportRunner {
        #[arg(long, default_value = "security_only")]
        channel: String,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SignedOtaManifestFile {
    pub version: String,
    pub release_seq: u64,
    pub severity: String,
    pub cves_fixed: Vec<String>,
    pub upstream_patches: Vec<String>,
    pub amd64_sha3_256: String,
    pub arm64_sha3_256: String,
    pub container_digest: String,
    pub schema_reversible: bool,
    pub published_utc: String,
    pub expires_utc: String,
    pub pubkey_ml_dsa_65_hex: String,
    pub ml_dsa_65_sig_hex: String,
}

/// Execute `statera ota <subcommand>` using the active `FiscalMode::from_env()`.
pub fn run_ota_cli(action: OtaCliAction) -> Result<(), Box<dyn std::error::Error>> {
    run_ota_cli_with_mode(None, statera_store::slice9::FiscalMode::from_env(), action)
}

/// Execute `statera ota <subcommand>` with explicit DB latch + `FiscalMode` checks.
pub fn run_ota_cli_with_mode(
    db_path: Option<&std::path::Path>,
    fiscal_mode: statera_store::slice9::FiscalMode,
    action: OtaCliAction,
) -> Result<(), Box<dyn std::error::Error>> {
    match action {
        OtaCliAction::Keygen { out, key_id } => {
            let trimmed_id = key_id.trim();
            if trimmed_id.is_empty() {
                return Err("--key-id must not be empty".into());
            }
            if out.exists() {
                return Err(format!("refusing to overwrite existing keyfile: {}", out.display()).into());
            }
            let kp = generate_ml_dsa_65_keypair()?;
            save_audit_keypair_0600(&out, trimmed_id, &kp)?;
            println!(
                "{}",
                serde_json::to_string_pretty(&json!({
                    "ok": true,
                    "key_id": trimmed_id,
                    "alg": "FIPS-204",
                    "out": out,
                    "public_key_sha3_256": sha3_256_hex(kp.public_key_hex.as_bytes()),
                }))?
            );
            Ok(())
        }
        OtaCliAction::SignManifest {
            version,
            seq,
            severity,
            binary,
            arm64_binary,
            keyfile,
            container_digest,
            cves,
            schema_reversible,
            out,
        } => {
            let sev = ReleaseSeverity::parse(&severity).ok_or("invalid --severity")?;
            let bin_bytes = fs::read(&binary)?;
            let amd64_sha = sha3_256_hex(&bin_bytes);
            let arm64_sha = match arm64_binary {
                Some(ref p) => sha3_256_hex(&fs::read(p)?),
                None => amd64_sha.clone(),
            };
            let (_key_id, kp) = load_audit_keypair_file(&keyfile)?;
            if !statera_core::ota_update::is_valid_container_digest(&container_digest) {
                return Err("container_digest must be empty or a valid digest-pinned OCI ref (<repo>@sha256:<64hex> or sha256:<64hex>)".into());
            }
            let now = Utc::now();
            let expires = (now + Duration::days(14)).to_rfc3339();
            let payload = canonical_ota_signing_payload(
                &version,
                seq,
                sev,
                &amd64_sha,
                &arm64_sha,
                &container_digest,
                schema_reversible,
                &expires,
            );
            let sig = sign_detached_in(SigDomain::OtaRelease, &kp, payload.as_bytes())?;
            let manifest = SignedOtaManifestFile {
                version,
                release_seq: seq,
                severity: sev.as_str().to_owned(),
                cves_fixed: cves.split(',').map(str::trim).filter(|s| !s.is_empty()).map(str::to_owned).collect(),
                upstream_patches: vec![],
                amd64_sha3_256: amd64_sha,
                arm64_sha3_256: arm64_sha,
                container_digest: container_digest.trim().to_owned(),
                schema_reversible,
                published_utc: now.to_rfc3339(),
                expires_utc: expires,
                pubkey_ml_dsa_65_hex: kp.public_key_hex.clone(),
                ml_dsa_65_sig_hex: sig,
            };
            let raw = serde_json::to_string_pretty(&manifest)?;
            if let Some(out_path) = out {
                fs::write(&out_path, &raw)?;
            }
            println!("{raw}");
            Ok(())
        }
        OtaCliAction::VerifyManifest {
            manifest,
            binary,
            arch,
            pubkey,
            min_seq,
            channel,
            allow_same_seq,
        } => {
            let raw = fs::read_to_string(&manifest)?;
            let m: SignedOtaManifestFile = serde_json::from_str(&raw)?;
            let sev = ReleaseSeverity::parse(&m.severity).ok_or("invalid severity in manifest")?;
            let payload = canonical_ota_signing_payload(
                &m.version,
                m.release_seq,
                sev,
                &m.amd64_sha3_256,
                &m.arm64_sha3_256,
                &m.container_digest,
                m.schema_reversible,
                &m.expires_utc,
            );
            // Never trust a self-supplied public key inside the untrusted manifest JSON;
            // default strictly to Statera's compile-time pinned release ML-DSA-65 pubkey.
            let pinned_pk = PINNED_RELEASE_PUBKEY_HEX.trim();
            let req_pk = pubkey.as_deref().map(str::trim).filter(|s| !s.is_empty());
            let custom_pubkey = req_pk.is_some_and(|p| !p.eq_ignore_ascii_case(pinned_pk));
            let db_latched_prod = match db_path {
                Some(p) if p.is_file() => statera_store::db::StateraDb::open(p)?.is_latched_de_prod()?,
                _ => false,
            };
            let is_de_prod = fiscal_mode == statera_store::slice9::FiscalMode::DeProd || db_latched_prod;
            if is_de_prod && custom_pubkey {
                return Err("custom --pubkey override is forbidden in German de_prod".into());
            }
            let pk = req_pk.unwrap_or(pinned_pk);
            let sig_ok = verify_detached_in(
                SigDomain::OtaRelease,
                pk,
                payload.as_bytes(),
                m.ml_dsa_65_sig_hex.trim(),
            )
            .unwrap_or(false);
            let not_expired_ok = chrono::DateTime::parse_from_rfc3339(m.expires_utc.trim())
                .is_ok_and(|dt| dt.timestamp() > Utc::now().timestamp());
            let valid_hex64 = |h: &str| {
                let t = h.trim();
                t.len() == 64 && t.bytes().all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
            };
            let target_arch = match arch.as_deref() {
                Some(s) => s.trim(),
                None => if cfg!(target_arch = "aarch64") { "arm64" } else { "amd64" },
            };
            let arch_ok = matches!(target_arch.to_ascii_lowercase().as_str(), "amd64" | "x86_64" | "arm64" | "aarch64");
            let digest_ok = arch_ok && if let Some(bin_path) = binary {
                valid_hex64(&m.amd64_sha3_256)
                    && valid_hex64(&m.arm64_sha3_256)
                    && verify_binary_sha3(&bin_path, target_arch, &m.amd64_sha3_256, &m.arm64_sha3_256)?
            } else {
                valid_hex64(&m.amd64_sha3_256) && valid_hex64(&m.arm64_sha3_256)
            };
            let container_digest_ok = statera_core::ota_update::is_valid_container_digest(&m.container_digest);
            let compiled_floor = if allow_same_seq {
                statera_core::ota_update::compiled_release_seq().saturating_sub(1)
            } else {
                statera_core::ota_update::compiled_release_seq()
            };
            let effective_min_seq = match min_seq {
                Some(explicit) if !is_de_prod && custom_pubkey => explicit,
                Some(explicit) => explicit.max(compiled_floor),
                None => compiled_floor,
            };
            let anti_rollback_ok = m.release_seq > effective_min_seq;
            let channel_ok = match channel.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                None => true,
                Some(raw_ch) => OtaChannel::parse(raw_ch).is_some_and(|ch| {
                    statera_core::ota_update::eval_channel_allows(ch, sev) && m.schema_reversible
                }),
            };
            let ok = sig_ok && not_expired_ok && digest_ok && container_digest_ok && anti_rollback_ok && channel_ok;
            println!(
                "{}",
                serde_json::to_string_pretty(&json!({
                    "ok": ok,
                    "version": m.version,
                    "release_seq": m.release_seq,
                    "sig_verified_ml_dsa_65": sig_ok,
                    "not_expired_ok": not_expired_ok,
                    "binary_sha3_256_ok": digest_ok,
                    "container_digest_ok": container_digest_ok,
                    "anti_rollback_ok": anti_rollback_ok,
                    "channel_ok": channel_ok,
                }))?
            );
            if !ok {
                return Err("OTA manifest verification failed (signature, digest, channel, or rollback check)".into());
            }
            Ok(())
        }
        OtaCliAction::ExportRunner { channel } => {
            let ch = OtaChannel::parse(&channel).unwrap_or(OtaChannel::SecurityOnly);
            let feed_url = std::env::var("STATERA_OTA_FEED_URL")
                .ok()
                .map(|s| s.trim().to_owned())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(statera_core::ota_update::default_ota_feed_url);
            print!(
                "{}",
                render_ota_runner_bundle(ch, "03:00", "05:00", 60, &feed_url)
            );
            Ok(())
        }
    }
}

fn verify_binary_sha3(path: &Path, target_arch: &str, amd64_sha: &str, arm64_sha: &str) -> Result<bool, std::io::Error> {
    let bytes = fs::read(path)?;
    let actual = sha3_256_hex(&bytes);
    let expected = match target_arch.to_ascii_lowercase().as_str() {
        "amd64" | "x86_64" => amd64_sha.trim(),
        "arm64" | "aarch64" => arm64_sha.trim(),
        _ => return Ok(false),
    };
    Ok(actual == expected)
}
