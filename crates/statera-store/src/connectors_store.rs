//! Persistent Swappable Service & BYO-AI Connectors (`0600` external secret vault),
//! Built-In **Agent Reference Notes / Fix Queue**, and **`statera doctor`** Ground-Truth Self-Diagnosis.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use chrono::Utc;
use rusqlite::params;
use serde::{Deserialize, Serialize};
use statera_core::CompanyId;
use statera_core::service_connectors::{
    ServiceConnectorManifest, builtin_service_connectors, validate_service_manifest,
};

use crate::db::{StateraDb, StoreError, to_i64, to_u64};
use crate::ops_pulse::OpsLivePulse;
use crate::vault_pq::{read_connector_secret_pq, save_connector_secret_pq};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "JSON status DTO mirroring explicit boolean capability badges in UI"
)]
pub struct ServiceConnectorStatusRow {
    pub manifest: ServiceConnectorManifest,
    pub installed: bool,
    pub source_kind: String,
    pub source_url: String,
    pub config_public_json: String,
    pub has_secret: bool,
    pub is_active_default: bool,
    pub cli_detected_on_host: bool,
    pub sig_verified: bool,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgentNoteRow {
    pub id: u64,
    pub company_id: CompanyId,
    pub kind: String, // "fix" | "idea" | "gripe" | "runbook" | "decision"
    pub area: String, // "pos" | "banking" | "accounting" | "crm" | "modules" | "general"
    pub title: String,
    pub body_md: String,
    pub severity: String, // "low" | "normal" | "high"
    pub status: String,   // "open" | "resolved"
    pub author: String,
    pub resolved_commit: String,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DoctorReport {
    pub ok: bool,
    pub generated_at: String,
    pub company_id: CompanyId,
    pub ledger_verified: bool,
    pub audit_links_verified: u64,
    pub active_modules: Vec<String>,
    pub installed_cartridges: Vec<String>,
    pub connected_banks: Vec<String>,
    pub active_ai_provider: Option<String>,
    pub detected_host_clis: Vec<String>,
    pub ops_pulse: OpsLivePulse,
    pub open_agent_notes: Vec<AgentNoteRow>,
}

/// Resolve a bare CLI executable (`claude`, `gemini`, `codex`, `ollama`) on host `$PATH` or `~/.local/bin`.
pub fn resolve_cli_path_on_host(bin: &str) -> Option<PathBuf> {
    let b = bin.trim();
    if b.is_empty() || !b.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
        return None;
    }
    let path_var = std::env::var_os("PATH").unwrap_or_default();
    for dir in std::env::split_paths(&path_var) {
        let cand = dir.join(b);
        if cand.is_file() {
            return Some(cand);
        }
    }
    if let Ok(home) = std::env::var("HOME") {
        let cand = Path::new(&home).join(".local/bin").join(b);
        if cand.is_file() {
            return Some(cand);
        }
    }
    None
}

/// Detect whether a bare CLI executable (`claude`, `gemini`, `codex`, `ollama`) exists on host `$PATH` or `~/.local/bin`.
pub fn detect_cli_on_host(bin: &str) -> bool {
    resolve_cli_path_on_host(bin).is_some()
}

/// Save a connector secret into the `0600` Hybrid `ML-KEM-1024 + X25519 + AES-256-GCM` sealed
/// external vault (`<vault_dir>/connector_secrets.pqvault`) — NEVER stored in SQLite.
pub fn save_connector_secret_0600(
    vault_dir: &Path,
    company_id: CompanyId,
    slug: &str,
    secret_value: &str,
) -> Result<(), StoreError> {
    let clean = slug.trim().to_ascii_lowercase();
    save_connector_secret_pq(vault_dir, company_id, &clean, secret_value)
}

/// Fail-closed read & decrypt of a connector secret from the sealed external vault (propagates decrypt errors).
pub fn try_read_connector_secret_0600(
    vault_dir: &Path,
    company_id: CompanyId,
    slug: &str,
) -> Result<Option<String>, StoreError> {
    let clean = slug.trim().to_ascii_lowercase();
    crate::vault_pq::try_read_connector_secret_pq(vault_dir, company_id, &clean)
}

/// Read and decrypt a connector secret from the `ML-KEM-1024 + X25519` sealed external vault.
pub fn read_connector_secret_0600(
    vault_dir: &Path,
    company_id: CompanyId,
    slug: &str,
) -> Option<String> {
    let clean = slug.trim().to_ascii_lowercase();
    read_connector_secret_pq(vault_dir, company_id, &clean)
}

struct InstalledSvcDbRow {
    source_kind: String,
    source_url: String,
    manifest: ServiceConnectorManifest,
    config_public_json: String,
    has_secret: bool,
    is_active_default: bool,
    sig_verified: bool,
    updated_at: String,
}

impl InstalledSvcDbRow {
    fn into_status(self, cli_detected_on_host: bool) -> ServiceConnectorStatusRow {
        ServiceConnectorStatusRow {
            manifest: self.manifest,
            installed: true,
            source_kind: self.source_kind,
            source_url: self.source_url,
            config_public_json: self.config_public_json,
            has_secret: self.has_secret,
            is_active_default: self.is_active_default,
            cli_detected_on_host,
            sig_verified: self.sig_verified,
            updated_at: self.updated_at,
        }
    }
}

impl StateraDb {
    pub fn list_service_connectors_status(
        &self,
        company_id: CompanyId,
    ) -> Result<Vec<ServiceConnectorStatusRow>, StoreError> {
        let mut stmt = self.conn_ref().prepare(
            "SELECT slug, source_kind, source_url, manifest_json, config_public_json,
                    has_secret, is_active_default, sig_verified, updated_at
             FROM installed_service_connectors WHERE company_id = ?1 ORDER BY slug ASC",
        )?;
        let rows = stmt.query_map(params![to_i64(company_id)?], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, i64>(5)? != 0,
                r.get::<_, i64>(6)? != 0,
                r.get::<_, i64>(7)? != 0,
                r.get::<_, String>(8)?,
            ))
        })?;
        let mut map: HashMap<String, InstalledSvcDbRow> = HashMap::new();
        for row in rows {
            let (slug, source_kind, source_url, mj, config_public_json, has_secret, is_active_default, sig_verified, updated_at) = row?;
            if let Ok(manifest) = serde_json::from_str::<ServiceConnectorManifest>(&mj) {
                let safe_cfg = crate::vault_pq::redact_config_json_secrets(&config_public_json);
                map.insert(slug, InstalledSvcDbRow {
                    source_kind, source_url, manifest, config_public_json: safe_cfg,
                    has_secret, is_active_default, sig_verified, updated_at,
                });
            }
        }
        let mut out = Vec::new();
        for m in builtin_service_connectors() {
            let cli_ok = detect_cli_on_host(&m.cli_binary);
            if let Some(inst) = map.remove(&m.slug) {
                out.push(inst.into_status(cli_ok));
            } else {
                out.push(ServiceConnectorStatusRow {
                    manifest: m,
                    installed: false,
                    source_kind: "catalog".to_owned(),
                    source_url: String::new(),
                    config_public_json: "{}".to_owned(),
                    has_secret: false,
                    is_active_default: false,
                    cli_detected_on_host: cli_ok,
                    sig_verified: false,
                    updated_at: String::new(),
                });
            }
        }
        for (_, inst) in map {
            let cli_ok = detect_cli_on_host(&inst.manifest.cli_binary);
            out.push(inst.into_status(cli_ok));
        }
        Ok(out)
    }

    #[expect(clippy::too_many_arguments, reason = "explicit service connector install params")]
    pub fn upsert_service_connector(
        &mut self,
        company_id: CompanyId,
        manifest: &ServiceConnectorManifest,
        source_kind: &str,
        source_url: &str,
        config_public_json: &str,
        has_secret: bool,
        set_as_ai_default: bool,
        sig_verified: bool,
    ) -> Result<ServiceConnectorStatusRow, StoreError> {
        validate_service_manifest(manifest).map_err(StoreError::Integrity)?;
        let now = Utc::now().to_rfc3339();
        let manifest_json = serde_json::to_string(manifest)?;
        let is_ai = manifest.category.starts_with("ai_");
        if set_as_ai_default && is_ai {
            self.conn_ref().execute(
                "UPDATE installed_service_connectors SET is_active_default = 0
                 WHERE company_id = ?1 AND category LIKE 'ai_%'",
                params![to_i64(company_id)?],
            )?;
        }
        self.conn_ref().execute(
            "INSERT INTO installed_service_connectors
             (company_id, slug, category, source_kind, source_url, manifest_json, config_public_json,
              has_secret, is_active_default, sig_verified, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
             ON CONFLICT(company_id, slug) DO UPDATE SET
               category = excluded.category, source_kind = excluded.source_kind, source_url = excluded.source_url,
               manifest_json = excluded.manifest_json, config_public_json = excluded.config_public_json,
               has_secret = CASE WHEN excluded.has_secret = 1 THEN 1 ELSE installed_service_connectors.has_secret END,
               is_active_default = CASE WHEN excluded.is_active_default = 1 THEN 1 ELSE installed_service_connectors.is_active_default END,
               sig_verified = excluded.sig_verified, updated_at = excluded.updated_at",
            params![
                to_i64(company_id)?,
                manifest.slug,
                manifest.category,
                source_kind,
                source_url,
                manifest_json,
                config_public_json,
                i64::from(has_secret),
                i64::from(set_as_ai_default && is_ai),
                i64::from(sig_verified),
                now
            ],
        )?;
        let (eff_has_secret, eff_active_default): (i64, i64) = self.conn_ref().query_row(
            "SELECT has_secret, is_active_default FROM installed_service_connectors WHERE company_id = ?1 AND slug = ?2",
            params![to_i64(company_id)?, manifest.slug], |r| Ok((r.get(0)?, r.get(1)?)),
        ).unwrap_or((i64::from(has_secret), i64::from(set_as_ai_default && is_ai)));
        Ok(ServiceConnectorStatusRow {
            cli_detected_on_host: detect_cli_on_host(&manifest.cli_binary), manifest: manifest.clone(),
            installed: true, source_kind: source_kind.to_owned(), source_url: source_url.to_owned(),
            config_public_json: config_public_json.to_owned(), has_secret: eff_has_secret != 0,
            is_active_default: eff_active_default != 0, sig_verified, updated_at: now,
        })
    }

    pub fn set_active_ai_default(&mut self, company_id: CompanyId, slug: &str) -> Result<(), StoreError> {
        let cid_i = to_i64(company_id)?;
        self.conn_ref().execute("UPDATE installed_service_connectors SET is_active_default = 0 WHERE company_id = ?1 AND category LIKE 'ai_%'", params![cid_i])?;
        self.conn_ref().execute("UPDATE installed_service_connectors SET is_active_default = 1 WHERE company_id = ?1 AND slug = ?2 AND category LIKE 'ai_%'", params![cid_i, slug.trim().to_ascii_lowercase()])?;
        Ok(())
    }

    pub fn clear_service_connector_secret_flag(&mut self, company_id: CompanyId, slug: &str) -> Result<(), StoreError> {
        self.conn_ref().execute(
            "UPDATE installed_service_connectors SET has_secret = 0 WHERE company_id = ?1 AND slug = ?2",
            params![to_i64(company_id)?, slug.trim().to_ascii_lowercase()],
        )?;
        Ok(())
    }

    pub fn remove_service_connector(&mut self, company_id: CompanyId, slug: &str) -> Result<(), StoreError> {
        let changed = self.conn_ref().execute(
            "DELETE FROM installed_service_connectors WHERE company_id = ?1 AND slug = ?2",
            params![to_i64(company_id)?, slug.trim().to_ascii_lowercase()],
        )?;
        if changed == 0 {
            return Err(StoreError::NotFound(format!("service connector '{slug}'")));
        }
        Ok(())
    }

    #[expect(clippy::too_many_arguments, reason = "explicit agent note creation fields")]
    pub fn create_agent_note(
        &mut self,
        company_id: CompanyId,
        kind: &str,
        area: &str,
        title: &str,
        body_md: &str,
        severity: &str,
        author: &str,
    ) -> Result<AgentNoteRow, StoreError> {
        if title.trim().is_empty() {
            return Err(StoreError::Integrity("Agent note title is required".to_owned()));
        }
        let now = Utc::now().to_rfc3339();
        self.conn_ref().execute(
            "INSERT INTO agent_notes (company_id, kind, area, title, body_md, severity, status, author, resolved_commit, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, 'open', ?7, '', ?8, ?8)",
            params![
                to_i64(company_id)?,
                kind.trim(),
                area.trim(),
                title.trim(),
                body_md.trim(),
                severity.trim(),
                author.trim(),
                now
            ],
        )?;
        let id = to_u64(self.conn_ref().last_insert_rowid())?;
        Ok(AgentNoteRow {
            id,
            company_id,
            kind: kind.trim().to_owned(),
            area: area.trim().to_owned(),
            title: title.trim().to_owned(),
            body_md: body_md.trim().to_owned(),
            severity: severity.trim().to_owned(),
            status: "open".to_owned(),
            author: author.trim().to_owned(),
            resolved_commit: String::new(),
            created_at: now.clone(),
            updated_at: now,
        })
    }

    pub fn resolve_agent_note(
        &mut self,
        company_id: CompanyId,
        note_id: u64,
        resolved_commit: &str,
    ) -> Result<(), StoreError> {
        let now = Utc::now().to_rfc3339();
        let changed = self.conn_ref().execute(
            "UPDATE agent_notes SET status = 'resolved', resolved_commit = ?1, updated_at = ?2
             WHERE company_id = ?3 AND id = ?4",
            params![resolved_commit.trim(), now, to_i64(company_id)?, to_i64(note_id)?],
        )?;
        if changed == 0 {
            return Err(StoreError::NotFound(format!("agent note #{note_id}")));
        }
        Ok(())
    }

    pub fn list_agent_notes(&self, company_id: CompanyId) -> Result<Vec<AgentNoteRow>, StoreError> {
        let mut stmt = self.conn_ref().prepare(
            "SELECT id, kind, area, title, body_md, severity, status, author, resolved_commit, created_at, updated_at
             FROM agent_notes WHERE company_id = ?1
             ORDER BY CASE WHEN status = 'open' THEN 0 ELSE 1 END, id DESC LIMIT 100",
        )?;
        let rows = stmt.query_map(params![to_i64(company_id)?], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, String>(5)?,
                r.get::<_, String>(6)?,
                r.get::<_, String>(7)?,
                r.get::<_, String>(8)?,
                r.get::<_, String>(9)?,
                r.get::<_, String>(10)?,
            ))
        })?;
        let mut out = Vec::new();
        for r in rows {
            let (id, kind, area, title, body_md, severity, status, author, rc, ca, ua) = r?;
            out.push(AgentNoteRow {
                id: to_u64(id)?,
                company_id,
                kind,
                area,
                title,
                body_md,
                severity,
                status,
                author,
                resolved_commit: rc,
                created_at: ca,
                updated_at: ua,
            });
        }
        Ok(out)
    }

    /// Ground-truth 1-command self-diagnosis (`statera doctor`) for owners and coding agents.
    pub fn run_statera_doctor(&self, company_id: CompanyId) -> Result<DoctorReport, StoreError> {
        let ver = self.verify_company(company_id)?;
        let mods = self.list_company_modules(company_id)?;
        let rails = self.list_bank_rail_configs(company_id).unwrap_or_default();
        let svcs = self.list_service_connectors_status(company_id)?;
        let pulse = self.compute_ops_live_pulse(company_id)?;
        let notes: Vec<AgentNoteRow> = self
            .list_agent_notes(company_id)?
            .into_iter()
            .filter(|n| n.status == "open")
            .collect();
        let active_ai = svcs
            .iter()
            .find(|s| s.installed && s.is_active_default && s.manifest.category.starts_with("ai_"))
            .or_else(|| svcs.iter().find(|s| s.installed && s.manifest.category.starts_with("ai_")))
            .map(|s| s.manifest.slug.clone());
        let detected_clis: Vec<String> = ["claude", "gemini", "codex", "ollama"]
            .into_iter()
            .filter(|b| detect_cli_on_host(b))
            .map(str::to_owned)
            .collect();
        let active_ai = active_ai.or_else(|| {
            detected_clis.first().map(|cli| {
                if cli == "ollama" {
                    "ai-ollama-local".to_owned()
                } else {
                    format!("ai-{cli}-cli")
                }
            })
        }).or_else(|| Some("builtin-deterministic".to_owned()));
        Ok(DoctorReport {
            ok: ver.ok,
            generated_at: Utc::now().to_rfc3339(),
            company_id,
            ledger_verified: ver.ok,
            audit_links_verified: ver.audit_entries_verified,
            active_modules: mods.enabled_ids.clone(),
            installed_cartridges: mods.cartridges.into_iter().filter(|c| c.installed && mods.enabled_ids.iter().any(|e| e == &c.required_module)).map(|c| c.slug).collect(),
            connected_banks: rails
                .into_iter()
                .map(|r| format!("{} ({})", r.account_label, r.rail_kind.as_str()))
                .collect(),
            active_ai_provider: active_ai,
            detected_host_clis: detected_clis,
            ops_pulse: pulse,
            open_agent_notes: notes,
        })
    }
}

#[cfg(test)]
mod tests {
    use statera_core::service_connectors::builtin_service_connectors;

    use crate::db::StateraDb;

    #[test]
    fn service_connectors_agent_notes_and_statera_doctor_work() {
        let mut db = StateraDb::open_in_memory().expect("db");
        db.init_company("Doctor GmbH", "DE", "skr03", "DE123456789").expect("init");
        let claude = builtin_service_connectors()
            .into_iter()
            .find(|s| s.slug == "ai-claude-cli")
            .expect("claude");
        db.upsert_service_connector(1, &claude, "bundled", "", r#"{"model":"sonnet"}"#, false, true, true)
            .expect("install claude");
        let note = db
            .create_agent_note(
                1,
                "fix",
                "pos",
                "Add 10% group discount preset",
                "Owner wants 1-tap 10% group discount for parties > 20.",
                "normal",
                "owner@statera.demo",
            )
            .expect("note");
        let doc = db.run_statera_doctor(1).expect("doctor");
        assert!(doc.ok);
        assert_eq!(doc.active_ai_provider.as_deref(), Some("ai-claude-cli"));
        assert_eq!(doc.open_agent_notes.len(), 1);

        db.resolve_agent_note(1, note.id, "abc1234").expect("resolve");
        assert!(db.run_statera_doctor(1).expect("doc2").open_agent_notes.is_empty());
    }
}
