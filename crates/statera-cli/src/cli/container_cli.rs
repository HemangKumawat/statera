//! Zero-shell distroless container runtime helpers (`boot`, `healthcheck`, `pre-backup`, `post-restore`).
//!
//! Eliminates `/bin/sh`, `busybox`, and `wget` from the final `FROM scratch` OCI image so Statera
//! ships with zero OS packages and zero Alpine/BusyBox CVE exposure across `amd64` and `arm64`.

use std::ffi::OsString;
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::time::Duration;

use clap::Subcommand;
use serde_json::json;
use statera_core::banking::Role;
use statera_store::db::StateraDb;
use statera_store::slice9::FiscalMode;

use crate::web;

#[derive(Debug, Subcommand)]
pub enum ContainerAction {
    /// Auto-initialize DB + owner passkey invite on first boot, then serve on `0.0.0.0:${PORT:-8080}`
    Boot,
    /// Native TCP HTTP `/up` probe (`0` = healthy, non-zero = unhealthy) for OCI `HEALTHCHECK`
    Healthcheck {
        #[arg(long, env = "PORT", default_value_t = 8080)]
        port: u16,
    },
    /// `MyDataCenter` / ONCE `/hooks/pre-backup` hook (`age1pq1` encrypted verified snapshot)
    PreBackup,
    /// `MyDataCenter` / ONCE `/hooks/post-restore` hook (WAL cleanup + `GoBD` ledger verification)
    PostRestore,
}

pub async fn run_container_cli(
    db_path: &Path,
    action: ContainerAction,
) -> Result<(), Box<dyn std::error::Error>> {
    match action {
        ContainerAction::Boot => run_container_boot(db_path).await,
        ContainerAction::Healthcheck { port } => run_healthcheck(port),
        ContainerAction::PreBackup => run_pre_backup(db_path),
        ContainerAction::PostRestore => run_post_restore(db_path),
    }
}

/// Dispatch when invoked via multicall symlink `/hooks/pre-backup` or `/hooks/post-restore`.
pub fn try_run_hook_argv0() -> Option<Result<(), Box<dyn std::error::Error>>> {
    let exe_name = std::env::args_os()
        .next()
        .and_then(|s| PathBuf::from(s).file_name().map(|n| n.to_string_lossy().into_owned()))?;
    let db_path = PathBuf::from(
        std::env::var("STATERA_DB").unwrap_or_else(|_| "/storage/statera.db".to_owned()),
    );
    match exe_name.as_str() {
        "pre-backup" => Some(run_pre_backup(&db_path)),
        "post-restore" => Some(run_post_restore(&db_path)),
        _ => None,
    }
}

async fn run_container_boot(db_path: &Path) -> Result<(), Box<dyn std::error::Error>> {
    if !db_path.exists() {
        if let Some(parent) = db_path.parent().filter(|p| !p.as_os_str().is_empty()) {
            fs::create_dir_all(parent)?;
        }
        let company = std::env::var("STATERA_COMPANY")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| "Statera GmbH".to_owned());
        let country = std::env::var("STATERA_COUNTRY")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| "DE".to_owned());
        let owner_email = std::env::var("STATERA_OWNER_EMAIL")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| "owner@statera.local".to_owned());
        let mut db = StateraDb::open(db_path)?;
        let (cid, key_id) = db.init_company(&company, &country, "hospitality", "")?;
        let (raw_token, inv) = db.create_passkey_invite(
            cid,
            &owner_email,
            "Owner",
            Role::Owner,
            &[cid],
            &[],
            "cli",
            72,
        )?;
        println!(
            "{}",
            serde_json::to_string_pretty(&json!({
                "ok": true,
                "db": db_path,
                "company_id": cid,
                "name": company,
                "country": country,
                "ml_dsa_65_key_id": key_id,
                "enroll_path": format!("/enroll/{raw_token}"),
                "invite": inv,
            }))?
        );
    }
    let port: u16 = std::env::var("PORT")
        .ok()
        .and_then(|v| v.trim().parse().ok())
        .unwrap_or(8080);
    let webhook_secret = std::env::var("STATERA_WEBHOOK_SECRET")
        .unwrap_or_else(|_| "statera-dev-webhook-secret".to_owned());
    let fiscal_raw =
        std::env::var("STATERA_FISCAL_MODE").unwrap_or_else(|_| "de_prod".to_owned());
    let mode = FiscalMode::parse(&fiscal_raw);
    if mode == FiscalMode::DeProd
        && (webhook_secret.trim().is_empty()
            || webhook_secret.trim() == "statera-dev-webhook-secret"
            || webhook_secret.trim().len() < 16)
    {
        return Err(
            "Refusing to start in de_prod with default or short STATERA_WEBHOOK_SECRET (generate >=32 random hex chars in statera.env)"
                .into(),
        );
    }
    let tls_cert = std::env::var_os("STATERA_TLS_CERT")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from);
    let tls_key = std::env::var_os("STATERA_TLS_KEY")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from);
    web::run_server(
        db_path.to_path_buf(),
        "0.0.0.0",
        port,
        webhook_secret,
        mode,
        tls_cert.as_deref(),
        tls_key.as_deref(),
    )
    .await
}

pub fn run_healthcheck(port: u16) -> Result<(), Box<dyn std::error::Error>> {
    let addr = SocketAddr::from(([127, 0, 0, 1], port));
    let timeout = Duration::from_secs(2);
    let mut stream = TcpStream::connect_timeout(&addr, timeout)?;
    stream.set_read_timeout(Some(timeout))?;
    stream.set_write_timeout(Some(timeout))?;
    stream.write_all(b"GET /up HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n")?;
    let mut status_line = String::new();
    BufReader::new(stream).read_line(&mut status_line)?;
    if status_line.starts_with("HTTP/1.1 200") || status_line.starts_with("HTTP/1.0 200") {
        Ok(())
    } else {
        Err(format!("unhealthy /up status: {}", status_line.trim()).into())
    }
}

pub fn run_pre_backup(db_path: &Path) -> Result<(), Box<dyn std::error::Error>> {
    if !db_path.exists() {
        return Ok(());
    }
    let recipient = std::env::var("STATERA_BACKUP_RECIPIENT").unwrap_or_default();
    if recipient.trim().is_empty() {
        return Err(
            "STATERA_BACKUP_RECIPIENT (age1pq1...) is required; refusing to store private .agekey next to encrypted backup"
                .into(),
        );
    }
    let db = StateraDb::open(db_path)?;
    let rep = db.verify_all()?;
    if !rep.ok {
        return Err(format!("pre-backup verify_all failed: {:?}", rep.issues).into());
    }
    drop(db);
    let db_dir = db_path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let tmp_out = db_dir.join(format!("statera-latest.age.tmp.{}", std::process::id()));
    let res = super::execute_backup(db_path, &tmp_out, Some(recipient), None, false, None);
    if let Err(err) = res {
        let _ = fs::remove_file(&tmp_out);
        return Err(err);
    }
    fs::rename(&tmp_out, db_dir.join("statera-latest.age"))?;
    Ok(())
}

pub fn run_post_restore(db_path: &Path) -> Result<(), Box<dyn std::error::Error>> {
    if !db_path.exists() {
        return Err(format!("restored database not found at {}", db_path.display()).into());
    }
    for suffix in ["-wal", "-shm"] {
        let mut p = OsString::from(db_path.as_os_str());
        p.push(suffix);
        let _ = fs::remove_file(PathBuf::from(p));
    }
    let db = StateraDb::open(db_path)?;
    let rep = db.verify_all()?;
    if !rep.ok {
        return Err(format!("post-restore verify_all failed: {:?}", rep.issues).into());
    }
    Ok(())
}
