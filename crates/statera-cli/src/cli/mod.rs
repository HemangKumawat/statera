//! CLI command dispatcher including key-separated `age1pq1` backup + `--verify-restore` (`D8`).

pub mod agent_cli;
pub mod args;
pub mod commerce_ops;
pub mod container_cli;
pub mod dr_bundle;
pub mod dr_stage;
pub mod growth_ops;
pub mod intake_cli;
pub mod ledger_ops;
pub mod migrate_hospitality_cli;
pub mod oracle;
pub mod ota_cli;
pub mod plugin_store_url;
pub mod prompts_cli;
pub mod rules_cli;
pub mod upgrades_cli;
pub mod workflow_cli;

use std::fs;
use std::path::{Path, PathBuf};

use clap::Parser;
use serde_json::json;
use statera_core::banking::{Action as PolicyAction, Role as PolicyRole, eval_role_policy};
use statera_core::connectors::default_dhh_connector_suite;
use statera_core::pons_inspect::{PonsInspectError, inspect_addon_dir, render_inspect_markdown};
use statera_pqc::{
    compute_hmac_sha256_hex, encrypt_backup_pq, generate_age_pq_key,
};
use statera_store::db::StateraDb;
use statera_store::pons::{compile_erp_l10n_dir, verify_signed_pack};
use statera_store::slice9::FiscalMode;

use crate::cli::args::{Cli, Commands, PolicyCliAction, PonsAction};
use crate::{door, mcp, web};

fn normalized_parent(path: &Path) -> PathBuf {
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    fs::canonicalize(parent).unwrap_or_else(|_| parent.to_path_buf())
}

/// Run the full encrypted online backup with key-separation guard and optional `--verify-restore`.
pub fn execute_backup(
    db_path: &Path,
    out: &Path,
    recipient: Option<String>,
    key_out: Option<&Path>,
    verify_restore: bool,
    identity: Option<&Path>,
) -> Result<serde_json::Value, Box<dyn std::error::Error>> {
    let db = StateraDb::open(db_path)?;
    let pre = db.verify_all()?;
    if !pre.ok {
        return Err(format!("refusing backup of unverified database: {:?}", pre.issues).into());
    }
    db.verify_active_audit_key_matches_db()?;
    let vault_dir = db_path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .map_or_else(|| PathBuf::from("."), Path::to_path_buf)
        .join("vault");
    statera_store::vault_pq::verify_connector_vault_readable(&vault_dir)?;
    if let Some(parent) = out.parent().filter(|p| !p.as_os_str().is_empty()) {
        fs::create_dir_all(parent)?;
    }

    let (pq_recip, generated_key): (String, Option<PathBuf>) = match recipient {
        Some(r) if !r.trim().is_empty() => (r.trim().to_owned(), None),
        _ => {
            let kp = key_out.ok_or(
                "STATERA_BACKUP_RECIPIENT (--recipient <public-key>) or separate --key-out path is required",
            )?;
            if let Some(kp_parent) = kp.parent().filter(|p| !p.as_os_str().is_empty()) {
                fs::create_dir_all(kp_parent)?;
            }
            if normalized_parent(kp) == normalized_parent(out) {
                return Err(
                    "Refusing to write private .agekey into the same directory as encrypted backup; pass --recipient <public-key> or place --key-out in a separate secure directory"
                        .into(),
                );
            }
            let recip = generate_age_pq_key(kp)?;
            (recip, Some(kp.to_path_buf()))
        }
    };

    let stage_dir = dr_bundle::make_private_staging_dir_for_db(db_path, ".statera-backup-stage")
        .map_err(std::io::Error::other)?;
    let tmp_snap = stage_dir.join("snap.sqlite");
    let tmp_zip = stage_dir.join("bundle.dr.zip");
    let rand_suf = statera_pqc::random_token_hex(8).unwrap_or_else(|_| std::process::id().to_string());
    let tmp_out = out.with_file_name(format!(
        ".{}.tmp.{rand_suf}",
        out.file_name().map_or_else(|| "backup".to_owned(), |n| n.to_string_lossy().into_owned()),
    ));
    let pack_and_encrypt = (|| -> Result<usize, Box<dyn std::error::Error>> {
        db.snapshot_consistent(&tmp_snap)?;
        let (zip_bytes, files_packed) = dr_bundle::build_dr_zip_bytes(db_path, &tmp_snap, &vault_dir, true)
            .map_err(std::io::Error::other)?;
        statera_pqc::write_0600_atomic(&tmp_zip, &zip_bytes)?;
        encrypt_backup_pq(&pq_recip, &tmp_zip, &tmp_out)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let _ = fs::set_permissions(&tmp_out, fs::Permissions::from_mode(0o600));
        }
        fs::rename(&tmp_out, out)?;
        Ok(files_packed)
    })();
    if pack_and_encrypt.is_err() {
        let _ = fs::remove_file(&tmp_out);
    }
    let _ = fs::remove_dir_all(&stage_dir);
    let files_packed = pack_and_encrypt?;

    let mut restore_verified = false;
    if verify_restore {
        let id_path = identity.or(generated_key.as_deref()).ok_or(
            "--verify-restore requires --identity <path> when encrypting with --recipient",
        )?;
        let verify_dir = dr_bundle::make_private_staging_dir_for_db(db_path, ".statera-verify-restore")
            .map_err(std::io::Error::other)?;
        let verify_db = verify_dir.join("statera.db");
        let check_res = dr_bundle::unseal_backup_bytes(out, id_path)
            .and_then(|(raw, kind)| {
                let stpq_id = (kind == dr_bundle::BackupEnvelopeKind::Stpq1).then_some(id_path);
                dr_bundle::restore_dr_bytes(&raw, &verify_db, stpq_id, false)
            })
            .and_then(|restored| {
                if restored != files_packed {
                    return Err(format!("restored file count mismatch: {restored} != {files_packed}"));
                }
                dr_bundle::verify_restored_dr_integrity(&verify_db, false).map(|_| ())
            });
        let _ = fs::remove_dir_all(&verify_dir);
        check_res.map_err(std::io::Error::other)?;
        restore_verified = true;
    }

    Ok(json!({
        "ok": true,
        "backup": out,
        "recipient": pq_recip,
        "files_packed": files_packed,
        "cipher": "hybrid-age-v1",
        "verify_restore_passed": restore_verified,
    }))
}

pub async fn run() -> Result<(), Box<dyn std::error::Error>> {
    if let Some(hook_res) = container_cli::try_run_hook_argv0() {
        return hook_res;
    }
    let cli = Cli::parse();
    match cli.command {
        Commands::Init {
            name,
            country,
            preset,
            vat_id,
        } => {
            let mut db = StateraDb::open(&cli.db)?;
            let (cid, key_id) = db.init_company(&name, &country, &preset, &vat_id)?;
            println!(
                "{}",
                serde_json::to_string_pretty(&json!({
                    "ok": true,
                    "db": cli.db,
                    "company_id": cid,
                    "name": name,
                    "country": country,
                    "preset": preset,
                    "ml_dsa_65_key_id": key_id,
                    "audit_key_external": db.audit_private_key_is_external()?,
                }))?
            );
        }
        Commands::Ledger { action } => ledger_ops::handle_ledger(&cli.db, action)?,
        Commands::Stock { action } => ledger_ops::handle_stock(&cli.db, action)?,
        Commands::Locks { action } => ledger_ops::handle_locks(&cli.db, action)?,
        Commands::Asset { action } => ledger_ops::handle_asset(&cli.db, action)?,
        Commands::Fifo { action } => ledger_ops::handle_fifo(&cli.db, action)?,
        Commands::Approvals { action } => ledger_ops::handle_approvals(&cli.db, action)?,
        Commands::Product { action } => commerce_ops::handle_product(&cli.db, action)?,
        Commands::Order { action } => commerce_ops::handle_order(&cli.db, action)?,
        Commands::Pos { action } => commerce_ops::handle_pos(&cli.db, action)?,
        Commands::Auth { action } => commerce_ops::handle_auth(&cli.db, action)?,
        Commands::Sub { action } => commerce_ops::handle_sub(&cli.db, action)?,
        Commands::Reserve { action } => commerce_ops::handle_reserve(&cli.db, action)?,
        Commands::Import { action } => commerce_ops::handle_import(&cli.db, action)?,
        Commands::Crm { action } => growth_ops::handle_crm(&cli.db, action)?,
        Commands::Doc { action } => growth_ops::handle_doc(&cli.db, action)?,
        Commands::Intake { action } => intake_cli::handle_intake(&cli.db, action)?,
        Commands::Container { action } => container_cli::run_container_cli(&cli.db, action).await?,
        Commands::Rules { action } => rules_cli::run_rules_cli(&cli.db, action).await?,
        Commands::Bank { action } => growth_ops::handle_bank(&cli.db, action)?,
        Commands::Hospitality { action } => growth_ops::handle_hospitality(&cli.db, action)?,
        Commands::SignWebhook { file, secret } => {
            let raw = fs::read(&file)?;
            println!("{}", compute_hmac_sha256_hex(secret.as_bytes(), &raw));
        }
        Commands::Verify {
            json: as_json,
            lean_oracle,
        } => {
            let db = StateraDb::open(&cli.db)?;
            db.verify_audit_key_if_initialized()?;
            let rep = db.verify_all()?;
            let oracle_cases = match lean_oracle {
                Some(p) => Some(oracle::run_lean_differential_oracle(&p)?),
                None => None,
            };
            if as_json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "report": rep,
                        "oracle_cases_matched": oracle_cases
                    }))?
                );
            } else {
                println!(
                    "STATERA VERIFY: {} (moves={}, debit={} credit={}, signed_audit_links={}, security_profile_ok={}, ext_key={}, oracle_cases={:?})",
                    if rep.ok { "PASS" } else { "FAIL" },
                    rep.posted_moves_checked,
                    rep.total_debit_minor,
                    rep.total_credit_minor,
                    rep.audit_entries_verified,
                    rep.pqc_admitted,
                    rep.audit_private_key_external,
                    oracle_cases
                );
            }
            if !rep.ok {
                std::process::exit(1);
            }
        }
        Commands::Backup {
            out,
            recipient,
            key_out,
            verify_restore,
            identity,
        } => {
            let summary = execute_backup(
                &cli.db,
                &out,
                recipient,
                key_out.as_deref(),
                verify_restore,
                identity.as_deref(),
            )?;
            println!("{summary}");
        }
        Commands::Restore {
            input,
            identity,
            out_db,
        } => {
            let (raw, kind) = dr_bundle::unseal_backup_bytes(&input, &identity)
                .map_err(std::io::Error::other)?;
            let stpq_id = (kind == dr_bundle::BackupEnvelopeKind::Stpq1).then_some(identity.as_path());
            let files_restored = dr_bundle::restore_dr_bytes(&raw, &out_db, stpq_id, true)
                .map_err(std::io::Error::other)?;
            let (_, vault_secrets_verified) = dr_bundle::verify_restored_dr_integrity(&out_db, true)
                .map_err(std::io::Error::other)?;
            let db = StateraDb::open(&out_db)?;
            let rep = db.verify_all()?;
            println!(
                "{}",
                serde_json::to_string_pretty(&json!({
                    "ok": rep.ok,
                    "restored_db": out_db,
                    "files_restored": files_restored,
                    "vault_secrets_verified": vault_secrets_verified,
                    "report": rep
                }))?
            );
            if !rep.ok {
                std::process::exit(1);
            }
        }
        Commands::Describe { json: as_json } => {
            let db = StateraDb::open(&cli.db)?;
            let rep = db.verify_all()?;
            let out = json!({
                "product": "Statera",
                "version": statera_core::ota_update::compiled_release_version(),
                "company": db.company_name(1)?,
                "lean_theorems": statera_core::LEAN_THEOREMS,
                "lean_modules": statera_core::LEAN_PROOF_MODULES,
                "verification": rep,
                "trial_balance": db.trial_balance(1)?,
                "orders": db.list_sales_orders(1)?,
                "pos_sessions": db.list_pos_sessions(1)?,
                "approvals": db.list_proposals()?,
                "connectors": default_dhh_connector_suite(),
            });
            if as_json {
                println!("{}", serde_json::to_string_pretty(&out)?);
            } else {
                println!(
                    "Statera {} — company={} verified={}",
                    statera_core::ota_update::compiled_release_version(),
                    db.company_name(1)?,
                    rep.ok
                );
            }
        }
        Commands::Connectors { json: as_json } => {
            let list = default_dhh_connector_suite();
            if as_json {
                println!("{}", serde_json::to_string_pretty(&list)?);
            } else {
                for c in list {
                    println!(
                        "{:?} ({}) [{}] -> {}",
                        c.kind, c.upstream_repo, c.license, c.replaces_category
                    );
                }
            }
        }
        Commands::Pons { action } => match action {
            PonsAction::Pack { source_dir, out } => {
                let db = StateraDb::open(&cli.db)?;
                let kp = db.active_audit_keypair()?;
                let signed = compile_erp_l10n_dir(&source_dir, &kp)?;
                if !verify_signed_pack(&signed)? {
                    return Err("signed pack failed immediate self-verify".into());
                }
                let toml_text = toml::to_string_pretty(&signed)?;
                fs::write(&out, &toml_text)?;
                println!(
                    "{}",
                    json!({
                        "ok": true,
                        "pack": signed.payload.pack_name,
                        "accounts_compiled": signed.payload.accounts.len(),
                        "taxes_compiled": signed.payload.taxes.len(),
                        "ml_dsa_65_verified": true,
                        "out": out,
                    })
                );
            }
            PonsAction::Inspect {
                addon_dir,
                format,
                strict,
            } => match inspect_addon_dir(&addon_dir) {
                Ok(rep) => {
                    if format.eq_ignore_ascii_case("md") {
                        println!("{}", render_inspect_markdown(&rep));
                    } else {
                        println!("{}", serde_json::to_string_pretty(&rep)?);
                    }
                    if strict && rep.module_tier >= 3 {
                        std::process::exit(4);
                    }
                }
                Err(PonsInspectError::RefusedProprietaryLicense(lic)) => {
                    eprintln!("REFUSED: proprietary license '{lic}' cannot enter Pons clean-room factory");
                    std::process::exit(3);
                }
                Err(e) => {
                    eprintln!("ERROR: {e}");
                    std::process::exit(2);
                }
            },
        },
        Commands::Mcp {
            max_auto_commit_minor,
            allow_live_commit,
        } => {
            mcp::run_mcp_stdio(&cli.db, max_auto_commit_minor, allow_live_commit)?;
        }
        Commands::Serve {
            host,
            port,
            webhook_secret,
            fiscal_mode,
            tls_cert,
            tls_key,
        } => {
            let mode = FiscalMode::parse(&fiscal_mode);
            if mode == FiscalMode::DeProd
                && (webhook_secret.trim().is_empty()
                    || webhook_secret.trim() == "statera-dev-webhook-secret"
                    || webhook_secret.trim().len() < 16)
            {
                return Err(
                    "Refusing to start in de_prod with default or short STATERA_WEBHOOK_SECRET (generate >=32 random hex chars in statera.env)".into()
                );
            }
            web::run_server(
                cli.db,
                &host,
                port,
                webhook_secret,
                mode,
                tls_cert.as_deref(),
                tls_key.as_deref(),
            )
            .await?;
        }
        Commands::Door => {
            println!("{}", door::render_bbs_door(&cli.db)?);
        }
        Commands::SeedDemo => {
            let mut db = StateraDb::open(&cli.db)?;
            db.enforce_and_record_fiscal_mode(false)?;
            let vault_dir = cli.db.parent().map_or_else(|| PathBuf::from("."), Path::to_path_buf).join("vault");
            println!("{}", db.seed_hospitality_demo(&vault_dir)?);
        }
        Commands::Demo { host, port } => {
            let mut db = StateraDb::open(&cli.db)?;
            db.enforce_and_record_fiscal_mode(false)?;
            let vault_dir = cli.db.parent().map_or_else(|| PathBuf::from("."), Path::to_path_buf).join("vault");
            if db.list_companies().map_or(true, |c| c.is_empty()) {
                println!("{}", db.seed_hospitality_demo(&vault_dir)?);
            }
            let master_pks = db.count_any_master_passkeys().unwrap_or(0);
            drop(db);
            let display_host = if matches!(host.as_str(), "127.0.0.1" | "0.0.0.0" | "::1" | "::") { "localhost" } else { host.as_str() };
            println!(
                "Statera Interactive Demo -> http://{display_host}:{port}  [seal_mode: {}]",
                if master_pks > 0 { "sealed (passkey-only active)" } else { "open_demo (auto-seals on first Owner passkey registration)" }
            );
            let demo_webhook_secret = statera_pqc::random_token_hex(16).unwrap_or_default();
            web::run_server(
                cli.db,
                &host,
                port,
                demo_webhook_secret,
                FiscalMode::DevSandbox,
                None,
                None,
            )
            .await?;
        }
        Commands::Migrate { action } => workflow_cli::run_migrate_cli(&cli.db, action)?,
        Commands::DiffLedger {
            all_entities: _,
            expected,
        } => workflow_cli::run_diff_erp_cli(&cli.db, &expected)?,
        Commands::Cartridges { action } => workflow_cli::run_cartridges_cli(action).await?,
        Commands::Module { action } => workflow_cli::run_module_cli(&cli.db, action).await?,
        Commands::Workflow { action } => workflow_cli::run_workflow_cli(&cli.db, action).await?,
        Commands::Doctor { company } => {
            let db = StateraDb::open(&cli.db)?;
            let rep = db.run_statera_doctor(company)?;
            println!("{}", serde_json::to_string_pretty(&rep)?);
            if !rep.ok {
                return Err("statera doctor detected integrity failure".into());
            }
        }
        Commands::Commands { group, json } => agent_cli::run_commands_cli(&group, json)?,
        Commands::Agent { action } => agent_cli::run_agent_cli(&cli.db, action)?,
        Commands::Prompts { action } => {
            let out = prompts_cli::run_prompts_cli(&cli.db, action).await?;
            println!("{}", serde_json::to_string_pretty(&out)?);
        }
        Commands::Upgrades { action } => {
            let out = upgrades_cli::run_upgrades_cli(&cli.db, action).await?;
            println!("{}", serde_json::to_string_pretty(&out)?);
        }
        Commands::Ota { action } => ota_cli::run_ota_cli_with_mode(Some(&cli.db), statera_store::slice9::FiscalMode::from_env(), action)?,
        Commands::Policy { action } => match action {
            PolicyCliAction::Check {
                role,
                action,
                passkey_verified,
            } => {
                let r = PolicyRole::parse(&role).ok_or("unknown role")?;
                let a = PolicyAction::parse(&action).ok_or("unknown action")?;
                let dec = eval_role_policy(r, a, passkey_verified);
                println!(
                    "{}",
                    serde_json::to_string_pretty(&json!({
                        "role": r,
                        "action": a,
                        "passkey_verified": passkey_verified,
                        "decision": dec
                    }))?
                );
            }
        },
    }
    Ok(())
}
