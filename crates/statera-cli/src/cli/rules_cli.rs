//! CLI commands for signed Statutory Rulepacks (`rules/de-statutory.toml`):
//! - `statera rules status [--as-of YYYY-MM-DD] [--company 1]`
//! - `statera rules verify [--file rules/de-statutory.toml] [--sig rules/signature.hex] [--pubkey <hex>]`
//! - `statera rules sign [--file rules/de-statutory.toml] --keyfile <path> [--out rules/signature.hex]`
//! - `statera rules sync [--url <https://...> | --file <path>] [--sig-url <url> | --sig-file <path>]`

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use chrono::Utc;
use clap::Subcommand;
use serde_json::json;
use statera_core::statutory_rules::{
    RulepackSyncDecision, embedded_de_rulepack, parse_statutory_rulepack_toml,
    resolve_est_brackets, resolve_gastro_food_vat, resolve_mindestlohn,
};
use statera_pqc::{
    PINNED_RELEASE_PUBKEY_HEX, SigDomain, load_audit_keypair_file, sha3_256_hex,
    sign_detached_in, verify_detached_in,
};
use statera_store::db::StateraDb;

use crate::egress::{EgressPolicy, pqc_client_for_url};

#[derive(Debug, Subcommand)]
pub enum RulesAction {
    /// Inspect the active Germany/EU statutory rulepack and effective rates for a date
    Status {
        #[arg(long, default_value_t = 1)]
        company: u64,
        #[arg(long)]
        as_of: Option<String>,
    },
    /// Verify cryptographic signature, TOML syntax, and expiry for a statutory rulepack
    Verify {
        #[arg(long, default_value = "rules/de-statutory.toml")]
        file: PathBuf,
        #[arg(long, default_value = "rules/signature.hex")]
        sig: PathBuf,
        #[arg(long)]
        pubkey: Option<String>,
    },
    /// Sign `rules/de-statutory.toml` with the release signing keyfile (zero secret printed)
    Sign {
        #[arg(long, default_value = "rules/de-statutory.toml")]
        file: PathBuf,
        #[arg(long)]
        keyfile: PathBuf,
        #[arg(long, default_value = "rules/signature.hex")]
        out: PathBuf,
    },
    /// Verify and apply a signed OTA statutory rulepack from HTTPS (TLS 1.3) or local file
    Sync {
        #[arg(long, default_value_t = 1)]
        company: u64,
        #[arg(long)]
        url: Option<String>,
        #[arg(long)]
        sig_url: Option<String>,
        #[arg(long)]
        file: Option<PathBuf>,
        #[arg(long)]
        sig_file: Option<PathBuf>,
        #[arg(long)]
        pubkey: Option<String>,
    },
}

pub async fn run_rules_cli(
    db_path: &Path,
    action: RulesAction,
) -> Result<(), Box<dyn std::error::Error>> {
    match action {
        RulesAction::Status { company, as_of } => {
            let today = as_of
                .as_deref()
                .map(str::trim)
                .and_then(|s| s.get(..10))
                .filter(|s| chrono::NaiveDate::parse_from_str(s, "%Y-%m-%d").is_ok())
                .map_or_else(|| statera_store::slice9::berlin_today_and_hhmm().0, str::to_owned);
            let (rp, source) = if db_path.exists() {
                let db = StateraDb::open(db_path)?;
                db.active_statutory_rulepack(company)?
            } else {
                (embedded_de_rulepack(), "embedded".to_owned())
            };
            let wage = resolve_mindestlohn(&rp, &today);
            let food = resolve_gastro_food_vat(&rp, &today);
            let gfb = resolve_est_brackets(&rp, &today).grundfreibetrag_eur;
            println!(
                "{}",
                serde_json::to_string_pretty(&json!({
                    "ok": true,
                    "source": source,
                    "as_of": today,
                    "rulepack_id": rp.rulepack_id,
                    "rulepack_seq": rp.rulepack_seq,
                    "expires_utc": rp.expires_utc,
                    "mindestlohn_eur_cents": wage.hourly_minor,
                    "minijob_cap_eur_cents": wage.minijob_cap_minor,
                    "midijob_cap_eur_cents": wage.midijob_upper_minor,
                    "gastro_food_dine_in_bps": food.dine_in_bps,
                    "gastro_food_takeaway_bps": food.takeaway_bps,
                    "gastro_drink_vat_bps": rp.gastro_drink_vat_bps,
                    "est_grundfreibetrag_eur": gfb,
                    "beg4_buchungsbelege_years": rp.buchungsbelege_years,
                    "einvoice_2027_turnover_eur_cents": rp.einvoice_over_800k_threshold_minor,
                    "kleinunternehmer_prior_cap_eur_cents": rp.kleinunternehmer_prior_max_minor,
                    "kleinunternehmer_hard_cliff_eur_cents": rp.kleinunternehmer_current_cliff_minor,
                }))?
            );
            Ok(())
        }
        RulesAction::Verify { file, sig, pubkey } => {
            let pinned_pk = PINNED_RELEASE_PUBKEY_HEX.trim();
            let req_pk = pubkey.as_deref().map(str::trim).filter(|s| !s.is_empty());
            let custom_pk = req_pk.is_some_and(|p| !p.eq_ignore_ascii_case(pinned_pk));
            let db_latched = db_path.is_file() && StateraDb::open(db_path)?.is_latched_de_prod()?;
            if custom_pk && (db_latched || statera_store::slice9::FiscalMode::from_env() == statera_store::slice9::FiscalMode::DeProd) {
                return Err("custom --pubkey override is forbidden in German de_prod".into());
            }
            let raw = fs::read_to_string(&file)?;
            let sig_hex = fs::read_to_string(&sig)?;
            let rp = parse_statutory_rulepack_toml(&raw)?;
            let pk = req_pk.unwrap_or(pinned_pk);
            let sig_ok = verify_detached_in(
                SigDomain::StatutoryRulepack,
                pk,
                raw.as_bytes(),
                sig_hex.trim(),
            )?;
            let not_expired = chrono::DateTime::parse_from_rfc3339(rp.expires_utc.trim())
                .is_ok_and(|dt| dt.timestamp() > Utc::now().timestamp());
            let ok = sig_ok && not_expired;
            println!(
                "{}",
                serde_json::to_string_pretty(&json!({
                    "ok": ok,
                    "rulepack_id": rp.rulepack_id,
                    "rulepack_seq": rp.rulepack_seq,
                    "expires_utc": rp.expires_utc,
                    "rulepack_sha3_256": sha3_256_hex(raw.as_bytes()),
                    "sig_verified_ml_dsa_65": sig_ok,
                    "not_expired_ok": not_expired,
                }))?
            );
            if !ok {
                return Err("Statutory rulepack verification failed (invalid release signature or expired)".into());
            }
            Ok(())
        }
        RulesAction::Sign { file, keyfile, out } => {
            let raw = fs::read_to_string(&file)?;
            let rp = parse_statutory_rulepack_toml(&raw)?;
            let (key_id, kp) = load_audit_keypair_file(&keyfile)?;
            let sig_hex = sign_detached_in(SigDomain::StatutoryRulepack, &kp, raw.as_bytes())?;
            if let Some(parent) = out.parent().filter(|p| !p.as_os_str().is_empty()) {
                fs::create_dir_all(parent)?;
            }
            fs::write(&out, format!("{sig_hex}\n"))?;
            println!(
                "{}",
                serde_json::to_string_pretty(&json!({
                    "ok": true,
                    "key_id": key_id,
                    "rulepack_id": rp.rulepack_id,
                    "rulepack_seq": rp.rulepack_seq,
                    "rulepack_sha3_256": sha3_256_hex(raw.as_bytes()),
                    "signature_out": out,
                }))?
            );
            Ok(())
        }
        RulesAction::Sync {
            company,
            url,
            sig_url,
            file,
            sig_file,
            pubkey,
        } => {
            let (raw, sig_hex) = if let Some(u) = url {
                let s_url = sig_url.unwrap_or_else(|| {
                    u.rsplit_once('/')
                        .map_or_else(|| format!("{u}.sig"), |(base, _)| format!("{base}/signature.hex"))
                });
                let (client, parsed_u) =
                    pqc_client_for_url(&u, EgressPolicy::PublicHttps, Duration::from_secs(20)).await?;
                let raw_resp = client.get(parsed_u).send().await?.error_for_status()?;
                let raw_text = crate::egress::read_response_text_capped(raw_resp, 256 * 1024, "rulepack").await?;
                let (sig_client, parsed_s) =
                    pqc_client_for_url(&s_url, EgressPolicy::PublicHttps, Duration::from_secs(20)).await?;
                let sig_resp = sig_client.get(parsed_s).send().await?.error_for_status()?;
                let sig_text = crate::egress::read_response_text_capped(sig_resp, 32 * 1024, "rulepack.sig").await?;
                (raw_text, sig_text)
            } else if let Some(f) = file {
                let sf = sig_file.unwrap_or_else(|| f.with_file_name("signature.hex"));
                (fs::read_to_string(&f)?, fs::read_to_string(&sf)?)
            } else {
                return Err("provide either --url <https://...> or --file <path>".into());
            };
            let mut db = StateraDb::open(db_path)?;
            if pubkey.as_deref().is_some_and(|p| !p.trim().is_empty() && p.trim() != PINNED_RELEASE_PUBKEY_HEX.trim())
                && (db.is_latched_de_prod()? || statera_store::slice9::FiscalMode::from_env() == statera_store::slice9::FiscalMode::DeProd)
            {
                return Err("custom --pubkey override is forbidden in German de_prod".into());
            }
            let dec = db.apply_signed_statutory_rulepack(
                company,
                &raw,
                sig_hex.trim(),
                pubkey.as_deref(),
            )?;
            println!(
                "{}",
                serde_json::to_string_pretty(&json!({
                    "ok": dec == RulepackSyncDecision::AcceptNewRulepack,
                    "decision": dec,
                }))?
            );
            if dec != RulepackSyncDecision::AcceptNewRulepack {
                return Err(format!("rulepack sync rejected: {dec:?}").into());
            }
            Ok(())
        }
    }
}
