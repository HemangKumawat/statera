//! CLI commands for `IWinter` PQC-signed (`ML-DSA-65`) OTA release manifests & atomic A/B runners:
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
    PINNED_RELEASE_PUBKEY_HEX, SigDomain, load_audit_keypair_file, sha3_256_hex, sign_detached_in,
    verify_detached_in,
};

#[derive(Debug, Subcommand)]
pub enum OtaCliAction {
    /// Sign a release binary + container digest with `ML-DSA-65` (`SigDomain::OtaRelease`)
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
        keyfile: PathBuf,
        #[arg(long, default_value = "")]
        container_digest: String,
        #[arg(long, default_value = "")]
        cves: String,
        #[arg(long)]
        out: Option<PathBuf>,
    },
    /// Verify `ML-DSA-65` OTA manifest, `SHA3-256` binary digest, and anti-rollback sequence
    VerifyManifest {
        #[arg(long)]
        manifest: PathBuf,
        #[arg(long)]
        binary: Option<PathBuf>,
        #[arg(long)]
        pubkey: Option<String>,
        #[arg(long, default_value_t = 0)]
        min_seq: u64,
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

pub fn run_ota_cli(action: OtaCliAction) -> Result<(), Box<dyn std::error::Error>> {
    match action {
        OtaCliAction::SignManifest {
            version,
            seq,
            severity,
            binary,
            keyfile,
            container_digest,
            cves,
            out,
        } => {
            let sev = ReleaseSeverity::parse(&severity).ok_or("invalid --severity")?;
            let bin_bytes = fs::read(&binary)?;
            let bin_sha = sha3_256_hex(&bin_bytes);
            let (_key_id, kp) = load_audit_keypair_file(&keyfile)?;
            let now = Utc::now();
            let expires = (now + Duration::days(14)).to_rfc3339();
            let payload = canonical_ota_signing_payload(
                &version,
                seq,
                sev,
                &bin_sha,
                &bin_sha,
                &container_digest,
                true,
                &expires,
            );
            let sig = sign_detached_in(SigDomain::OtaRelease, &kp, payload.as_bytes())?;
            let manifest = SignedOtaManifestFile {
                version,
                release_seq: seq,
                severity: sev.as_str().to_owned(),
                cves_fixed: cves.split(',').map(str::trim).filter(|s| !s.is_empty()).map(str::to_owned).collect(),
                upstream_patches: vec![],
                amd64_sha3_256: bin_sha.clone(),
                arm64_sha3_256: bin_sha,
                container_digest,
                schema_reversible: true,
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
            pubkey,
            min_seq,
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
            let pk = pubkey.unwrap_or_else(|| {
                if m.pubkey_ml_dsa_65_hex.is_empty() {
                    PINNED_RELEASE_PUBKEY_HEX.trim().to_owned()
                } else {
                    m.pubkey_ml_dsa_65_hex.clone()
                }
            });
            let sig_ok = verify_detached_in(
                SigDomain::OtaRelease,
                pk.trim(),
                payload.as_bytes(),
                m.ml_dsa_65_sig_hex.trim(),
            )?;
            let digest_ok = if let Some(bin_path) = binary {
                verify_binary_sha3(&bin_path, &m.amd64_sha3_256, &m.arm64_sha3_256)?
            } else {
                true
            };
            let anti_rollback_ok = m.release_seq > min_seq;
            let ok = sig_ok && digest_ok && anti_rollback_ok;
            println!(
                "{}",
                serde_json::to_string_pretty(&json!({
                    "ok": ok,
                    "version": m.version,
                    "release_seq": m.release_seq,
                    "sig_verified_ml_dsa_65": sig_ok,
                    "binary_sha3_256_ok": digest_ok,
                    "anti_rollback_ok": anti_rollback_ok,
                }))?
            );
            if !ok {
                return Err("OTA manifest verification failed (signature, digest, or rollback check)".into());
            }
            Ok(())
        }
        OtaCliAction::ExportRunner { channel } => {
            let ch = OtaChannel::parse(&channel).unwrap_or(OtaChannel::SecurityOnly);
            print!(
                "{}",
                render_ota_runner_bundle(
                    ch,
                    "03:00",
                    "05:00",
                    60,
                    "https://github.com/HemangKumawat/statera/releases/latest/download/ota-manifest.json",
                )
            );
            Ok(())
        }
    }
}

fn verify_binary_sha3(path: &Path, amd64_sha: &str, arm64_sha: &str) -> Result<bool, std::io::Error> {
    let bytes = fs::read(path)?;
    let actual = sha3_256_hex(&bytes);
    Ok(actual == amd64_sha.trim() || actual == arm64_sha.trim())
}
