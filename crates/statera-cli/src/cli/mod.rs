//! CLI command dispatcher including key-separated `age1pq1` backup + `--verify-restore` (`D8`).

pub mod args;
pub mod commerce_ops;
pub mod growth_ops;
pub mod ledger_ops;
pub mod oracle;
pub mod workflow_cli;

use std::fs;
use std::path::{Path, PathBuf};

use clap::Parser;
use serde_json::json;
use statera_core::banking::{Action as PolicyAction, Role as PolicyRole, eval_role_policy};
use statera_core::connectors::default_dhh_connector_suite;
use statera_core::pons_inspect::{PonsInspectError, inspect_addon_dir, render_inspect_markdown};
use statera_pqc::{
    compute_hmac_sha256_hex, decrypt_backup_pq, encrypt_backup_pq, generate_age_pq_key,
};
use statera_store::db::StateraDb;
use statera_store::pons::{compile_odoo_l10n_dir, verify_signed_pack};
use statera_store::slice9::FiscalMode;

use crate::cli::args::{
    CartridgesAction, Cli, Commands, MigrateAction, ModuleAction, PolicyCliAction, PonsAction,
};
use crate::{door, mcp, web};

fn normalized_parent(path: &Path) -> PathBuf {
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    fs::canonicalize(parent).unwrap_or_else(|_| parent.to_path_buf())
}

/// Run the full `age1pq1` encrypted online backup with key-separation guard and optional `--verify-restore` (`D8`).
pub fn execute_backup(
    db_path: &Path,
    out: &Path,
    recipient: Option<String>,
    key_out: Option<&Path>,
    verify_restore: bool,
    identity: Option<&Path>,
) -> Result<serde_json::Value, Box<dyn std::error::Error>> {
    let db = StateraDb::open(db_path)?;
    if let Some(parent) = out.parent().filter(|p| !p.as_os_str().is_empty()) {
        fs::create_dir_all(parent)?;
    }

    let (pq_recip, generated_key): (String, Option<PathBuf>) = match recipient {
        Some(r) if !r.trim().is_empty() => (r.trim().to_owned(), None),
        _ => {
            let kp = key_out.ok_or(
                "STATERA_BACKUP_RECIPIENT (--recipient age1pq1...) or separate --key-out path is required",
            )?;
            if let Some(kp_parent) = kp.parent().filter(|p| !p.as_os_str().is_empty()) {
                fs::create_dir_all(kp_parent)?;
            }
            if normalized_parent(kp) == normalized_parent(out) {
                return Err(
                    "Refusing to write private .agekey into the same directory as encrypted backup; pass --recipient age1pq1... or place --key-out in a separate secure directory"
                        .into(),
                );
            }
            let recip = generate_age_pq_key(kp)?;
            (recip, Some(kp.to_path_buf()))
        }
    };

    let tmp_snap = out.with_extension("sqlite.tmp");
    db.snapshot_consistent(&tmp_snap)?;
    let enc_res = encrypt_backup_pq(&pq_recip, &tmp_snap, out);
    let _ = fs::remove_file(&tmp_snap);
    enc_res?;

    let mut restore_verified = false;
    if verify_restore {
        let id_path = identity.or(generated_key.as_deref()).ok_or(
            "--verify-restore requires --identity <path> when encrypting with --recipient",
        )?;
        let verify_tmp = std::env::temp_dir().join(format!(
            "statera-verify-restore-{}-{}.db",
            std::process::id(),
            chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        let dec_res = decrypt_backup_pq(id_path, out, &verify_tmp);
        let check_res = dec_res.and_then(|()| {
            let restored = StateraDb::open(&verify_tmp)
                .map_err(|e| statera_pqc::PqcError::BackupFailed(e.to_string()))?;
            let rep = restored
                .verify_all()
                .map_err(|e| statera_pqc::PqcError::BackupFailed(e.to_string()))?;
            if !rep.ok {
                return Err(statera_pqc::PqcError::BackupFailed(format!(
                    "restored backup failed verify_all: {:?}",
                    rep.issues
                )));
            }
            Ok(())
        });
        let _ = fs::remove_file(&verify_tmp);
        let _ = fs::remove_file(verify_tmp.with_extension("db-wal"));
        let _ = fs::remove_file(verify_tmp.with_extension("db-shm"));
        check_res?;
        restore_verified = true;
    }

    Ok(json!({
        "ok": true,
        "backup": out,
        "recipient": pq_recip,
        "cipher": "age1pq1 (ML-KEM-768+X25519)",
        "verify_restore_passed": restore_verified,
    }))
}

pub async fn run() -> Result<(), Box<dyn std::error::Error>> {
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
                        "lean_oracle_cases_matched": oracle_cases
                    }))?
                );
            } else {
                println!(
                    "STATERA VERIFY: {} (moves={}, debit={} credit={}, ml_dsa_65_links={}, pqc_admitted={}, ext_key={}, lean_oracle={:?})",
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
            decrypt_backup_pq(&identity, &input, &out_db)?;
            let db = StateraDb::open(&out_db)?;
            let rep = db.verify_all()?;
            println!(
                "{}",
                serde_json::to_string_pretty(&json!({
                    "ok": rep.ok,
                    "restored_db": out_db,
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
                "version": env!("CARGO_PKG_VERSION"),
                "company": db.company_name(1)?,
                "lean_theorems": 275,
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
                    env!("CARGO_PKG_VERSION"),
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
                        "{:?} ({}) [{}] -> replaces {}",
                        c.kind, c.upstream_repo, c.license, c.replaces_odoo
                    );
                }
            }
        }
        Commands::Pons { action } => match action {
            PonsAction::Pack { source_dir, out } => {
                let db = StateraDb::open(&cli.db)?;
                let kp = db.active_audit_keypair()?;
                let signed = compile_odoo_l10n_dir(&source_dir, &kp)?;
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
            web::run_server(
                cli.db,
                &host,
                port,
                webhook_secret,
                FiscalMode::parse(&fiscal_mode),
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
            let vault_dir = cli
                .db
                .parent()
                .map_or_else(|| PathBuf::from("."), Path::to_path_buf)
                .join("vault");
            let summary = db.seed_hospitality_demo(&vault_dir)?;
            println!("{summary}");
        }
        Commands::Migrate { action } => match action {
            MigrateAction::Odoo {
                scope,
                bundle,
                filestore,
            } => {
                let raw = fs::read_to_string(&bundle)?;
                if scope == "core-books" {
                    let parsed: statera_store::migrate_odoo::OdooCoreBooksBundle =
                        serde_json::from_str(&raw)?;
                    let mut db = StateraDb::open(&cli.db)?;
                    let vault_dir = cli
                        .db
                        .parent()
                        .map_or_else(|| PathBuf::from("."), Path::to_path_buf)
                        .join("vault");
                    let report = db.migrate_odoo_core_books(
                        &parsed,
                        filestore.as_deref(),
                        Some(&vault_dir),
                    )?;
                    println!("{}", serde_json::to_string_pretty(&report)?);
                    if !report.filestore_sha256_mismatches.is_empty()
                        || report.trial_balance_diff_minor != 0
                    {
                        return Err("Odoo migration parity check failed".into());
                    }
                } else if scope == "valuation" {
                    let layers: Vec<statera_store::wms_mrp::OdooValuationLayerImport> =
                        serde_json::from_str(&raw)?;
                    let mut db = StateraDb::open(&cli.db)?;
                    let report = db.migrate_odoo_valuation_layers(1, &layers)?;
                    println!("{}", serde_json::to_string_pretty(&report)?);
                    if report.diff_minor != 0 {
                        return Err("Odoo valuation migration diff != 0".into());
                    }
                } else {
                    return Err(format!(
                        "unsupported scope '{scope}' (supported: core-books, valuation)"
                    )
                    .into());
                }
            }
        },
        Commands::DiffOdoo {
            all_entities: _,
            expected,
        } => {
            let raw = fs::read_to_string(&expected)?;
            let snaps: Vec<statera_store::cutover::ExpectedEntitySnapshot> =
                serde_json::from_str(&raw)?;
            let db = StateraDb::open(&cli.db)?;
            let report = db.diff_odoo_all_entities(&snaps)?;
            println!("{}", serde_json::to_string_pretty(&report)?);
            if !report.all_passed {
                return Err("statera diff-odoo detected non-zero variance".into());
            }
        }
        Commands::Cartridges { action } => match action {
            CartridgesAction::Verify { dir } => {
                let rep = statera_store::cutover::verify_signed_cartridges_dir(&dir)?;
                println!("{}", serde_json::to_string_pretty(&rep)?);
                if !rep.all_valid {
                    return Err("cartridge ML-DSA-65 verification failed".into());
                }
            }
            CartridgesAction::SignPublic { dir } => {
                let rep = statera_store::cutover::sign_cartridges_dir_public_only(&dir)?;
                println!("{}", serde_json::to_string_pretty(&rep)?);
                if !rep.all_valid {
                    return Err("cartridge signing verification failed".into());
                }
            }
        },
        Commands::Module { action } => {
            let mut db = StateraDb::open(&cli.db)?;
            let out = match action {
                ModuleAction::List { company } => serde_json::to_value(db.list_company_modules(company)?)?,
                ModuleAction::Enable { id, company } => serde_json::to_value(db.set_company_module(company, &id, true, false)?)?,
                ModuleAction::Disable { id, company, cascade } => serde_json::to_value(db.set_company_module(company, &id, false, cascade)?)?,
                ModuleAction::Profile { slug, company } => serde_json::to_value(db.apply_vertical_profile(company, &slug)?)?,
                ModuleAction::Install { slug, company, name, model } => serde_json::to_value(db.install_cartridge(company, &slug, name.as_deref(), model.as_deref(), None)?)?,
                ModuleAction::Remove { slug, company } => { db.remove_cartridge(company, &slug)?; json!({ "ok": true, "removed": slug }) }
            };
            println!("{}", serde_json::to_string_pretty(&out)?);
        }
        Commands::Workflow { action } => workflow_cli::run_workflow_cli(&cli.db, action).await?,
        Commands::Doctor { company } => {
            let db = StateraDb::open(&cli.db)?;
            let rep = db.run_statera_doctor(company)?;
            println!("{}", serde_json::to_string_pretty(&rep)?);
            if !rep.ok {
                return Err("statera doctor detected integrity failure".into());
            }
        }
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
