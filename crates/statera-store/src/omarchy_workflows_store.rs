//! Persistent SQLite store & live execution engine for **Omarchy-Style Custom Workflows**
//! (`*.toml` overlays that any business can author, fork, share on GitHub, toggle, dry-run,
//! or remove cleanly on top of Statera without touching the core binary or Ring-0 schema).

use std::path::Path;

use chrono::Utc;
use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use statera_core::CompanyId;
use statera_core::delivery::validate_custom_delivery_endpoint;
use statera_core::omarchy_workflows::{
    MAX_WORKFLOW_DEPTH, OmarchyWorkflowSpec, WorkflowAdmitOutcome,
    builtin_omarchy_workflow_templates, evaluate_conditions, evaluate_omarchy_workflow,
    is_safe_workflow_action, parse_omarchy_workflow_toml, render_omarchy_workflow_toml,
    render_workflow_template, validate_omarchy_workflow,
};
use statera_pqc::sha3_256_hex;

use crate::db::{StateraDb, StoreError, to_i64, to_u64};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OmarchyWorkflowRow {
    pub id: u64, pub company_id: CompanyId, pub slug: String, pub name: String, pub version: String,
    pub author: String, pub category: String, pub trigger_event: String, pub required_module: String,
    pub enabled: bool, pub description: String, pub source_origin: String, pub toml_source: String,
    pub spec: OmarchyWorkflowSpec, pub spec_sha3_hex: String, pub run_count: u64,
    pub last_run_at: String, pub created_at: String, pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExecutedActionLog {
    pub kind: String, pub target: String, pub rendered: String, pub status: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OmarchyWorkflowRunRow {
    pub id: u64, pub company_id: CompanyId, pub workflow_id: u64, pub workflow_slug: String,
    pub trigger_event: String, pub dry_run: bool, pub outcome: String, pub conditions_matched: bool,
    pub actions_executed: Vec<ExecutedActionLog>, pub event_payload_json: String, pub created_at: String,
}

fn workflow_from_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<OmarchyWorkflowRow> {
    let spec_json: String = r.get(13)?;
    let spec: OmarchyWorkflowSpec = serde_json::from_str(&spec_json).unwrap_or(OmarchyWorkflowSpec {
        slug: r.get(2)?,
        name: r.get(3)?,
        version: r.get(4)?,
        author: r.get(5)?,
        category: r.get(6)?,
        trigger: r.get(7)?,
        required_module: r.get(8)?,
        enabled: r.get::<_, i64>(9)? != 0,
        description: r.get(10)?,
        conditions: Vec::new(),
        actions: Vec::new(),
    });
    Ok(OmarchyWorkflowRow {
        id: u64::try_from(r.get::<_, i64>(0)?).unwrap_or(0),
        company_id: u64::try_from(r.get::<_, i64>(1)?).unwrap_or(0),
        slug: r.get(2)?,
        name: r.get(3)?,
        version: r.get(4)?,
        author: r.get(5)?,
        category: r.get(6)?,
        trigger_event: r.get(7)?,
        required_module: r.get(8)?,
        enabled: r.get::<_, i64>(9)? != 0,
        description: r.get(10)?,
        source_origin: r.get(11)?,
        toml_source: r.get(12)?,
        spec,
        spec_sha3_hex: r.get(14)?,
        run_count: u64::try_from(r.get::<_, i64>(15)?).unwrap_or(0),
        last_run_at: r.get(16)?,
        created_at: r.get(17)?,
        updated_at: r.get(18)?,
    })
}

const WF_SELECT: &str = "SELECT id, company_id, slug, name, version, author, category,
    trigger_event, required_module, enabled, description, source_origin, toml_source,
    spec_json, spec_sha3_hex, run_count, last_run_at, created_at, updated_at
    FROM omarchy_workflows";

impl StateraDb {
    pub fn list_omarchy_workflows(
        &self,
        company_id: CompanyId,
    ) -> Result<Vec<OmarchyWorkflowRow>, StoreError> {
        let mut stmt = self
            .conn_ref()
            .prepare(&format!("{WF_SELECT} WHERE company_id = ?1 ORDER BY id ASC"))?;
        let rows = stmt
            .query_map(params![to_i64(company_id)?], workflow_from_row)?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    pub fn get_omarchy_workflow(
        &self,
        company_id: CompanyId,
        slug: &str,
    ) -> Result<OmarchyWorkflowRow, StoreError> {
        self.conn_ref()
            .query_row(
                &format!("{WF_SELECT} WHERE company_id = ?1 AND slug = ?2"),
                params![to_i64(company_id)?, slug.trim()],
                workflow_from_row,
            )
            .optional()?
            .ok_or_else(|| StoreError::NotFound(format!("omarchy workflow '{slug}'")))
    }

    /// Install or update an Omarchy-style workflow from raw `.toml` or JSON text.
    pub fn upsert_omarchy_workflow_toml(
        &mut self,
        company_id: CompanyId,
        raw_toml: &str,
        source_origin: &str,
    ) -> Result<OmarchyWorkflowRow, StoreError> {
        let spec = parse_omarchy_workflow_toml(raw_toml).map_err(StoreError::Integrity)?;
        self.upsert_omarchy_workflow_spec(company_id, &spec, source_origin)
    }

    pub fn upsert_omarchy_workflow_spec(
        &mut self,
        company_id: CompanyId,
        spec: &OmarchyWorkflowSpec,
        source_origin: &str,
    ) -> Result<OmarchyWorkflowRow, StoreError> {
        validate_omarchy_workflow(spec).map_err(StoreError::Integrity)?;
        let toml_src = render_omarchy_workflow_toml(spec);
        let spec_json = serde_json::to_string(spec)?;
        let sha = sha3_256_hex(toml_src.as_bytes());
        let now = Utc::now().to_rfc3339();
        self.conn_ref().execute(
            "INSERT INTO omarchy_workflows
             (company_id, slug, name, version, author, category, trigger_event, required_module,
              enabled, description, source_origin, toml_source, spec_json, spec_sha3_hex,
              created_at, updated_at)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?15)
             ON CONFLICT(company_id, slug) DO UPDATE SET
              name = excluded.name,
              version = excluded.version,
              author = excluded.author,
              category = excluded.category,
              trigger_event = excluded.trigger_event,
              required_module = excluded.required_module,
              enabled = excluded.enabled,
              description = excluded.description,
              source_origin = excluded.source_origin,
              toml_source = excluded.toml_source,
              spec_json = excluded.spec_json,
              spec_sha3_hex = excluded.spec_sha3_hex,
              updated_at = excluded.updated_at",
            params![
                to_i64(company_id)?,
                spec.slug.trim(),
                spec.name.trim(),
                spec.version.trim(),
                spec.author.trim(),
                spec.category.trim(),
                spec.trigger.trim(),
                spec.required_module.trim(),
                i64::from(spec.enabled),
                spec.description.trim(),
                source_origin.trim(),
                toml_src,
                spec_json,
                sha,
                now
            ],
        )?;
        self.get_omarchy_workflow(company_id, &spec.slug)
    }

    pub fn toggle_omarchy_workflow(
        &mut self,
        company_id: CompanyId,
        slug: &str,
        enabled: bool,
    ) -> Result<OmarchyWorkflowRow, StoreError> {
        let mut wf = self.get_omarchy_workflow(company_id, slug)?;
        wf.spec.enabled = enabled;
        self.upsert_omarchy_workflow_spec(company_id, &wf.spec, &wf.source_origin)
    }

    pub fn delete_omarchy_workflow(
        &mut self,
        company_id: CompanyId,
        slug: &str,
    ) -> Result<(), StoreError> {
        let changed = self.conn_ref().execute(
            "DELETE FROM omarchy_workflows WHERE company_id = ?1 AND slug = ?2",
            params![to_i64(company_id)?, slug.trim()],
        )?;
        if changed == 0 {
            return Err(StoreError::NotFound(format!("omarchy workflow '{slug}'")));
        }
        Ok(())
    }

    /// Load every `*.toml` recipe from a local Omarchy overlay folder (e.g. `.statera/workflows/`).
    pub fn load_omarchy_workflows_dir(
        &mut self,
        company_id: CompanyId,
        dir: &Path,
    ) -> Result<Vec<OmarchyWorkflowRow>, StoreError> {
        if !dir.exists() {
            return Err(StoreError::NotFound(format!("workflow directory {}", dir.display())));
        }
        let mut loaded = Vec::new();
        let mut entries: Vec<_> = std::fs::read_dir(dir)
            .map_err(|e| StoreError::Integrity(format!("read_dir failed: {e}")))?
            .filter_map(Result::ok)
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|ext| ext == "toml" || ext == "json"))
            .collect();
        entries.sort();
        self.conn_ref().execute_batch("SAVEPOINT load_omarchy_workflows_dir")?;
        let res: Result<(), StoreError> = (|| {
            for path in entries {
                let raw = std::fs::read_to_string(&path)
                    .map_err(|e| StoreError::Integrity(format!("read {} failed: {e}", path.display())))?;
                let origin = format!("file:{}", path.file_name().and_then(|n| n.to_str()).unwrap_or("recipe.toml"));
                let row = self.upsert_omarchy_workflow_toml(company_id, &raw, &origin)?;
                loaded.push(row);
            }
            Ok(())
        })();
        if let Err(e) = res {
            let _ = self.conn_ref().execute_batch("ROLLBACK TO SAVEPOINT load_omarchy_workflows_dir; RELEASE SAVEPOINT load_omarchy_workflows_dir");
            return Err(e);
        }
        self.conn_ref().execute_batch("RELEASE SAVEPOINT load_omarchy_workflows_dir")?;
        Ok(loaded)
    }

    /// Execute (or dry-run) a single workflow against an event payload under Lean-proved safety guards.
    pub fn run_omarchy_workflow(
        &mut self,
        company_id: CompanyId,
        slug: &str,
        event: &Value,
        dry_run: bool,
        depth: u32,
    ) -> Result<OmarchyWorkflowRunRow, StoreError> {
        let wf = self.get_omarchy_workflow(company_id, slug)?;
        let omarchy_mod_en = self.is_module_enabled(company_id, "omarchy-workflows")?;
        let req_mod_en = omarchy_mod_en && self.is_module_enabled(company_id, &wf.required_module)?;
        let all_safe = wf.spec.actions.iter().all(|a| is_safe_workflow_action(&a.kind));
        let url_safe = wf.spec.actions.iter().all(|a| {
            !a.kind.trim().eq_ignore_ascii_case("emit_webhook")
                || (!a.target.trim().is_empty() && validate_custom_delivery_endpoint(&a.target).is_ok())
        });
        let admit = evaluate_omarchy_workflow(
            wf.enabled || dry_run,
            req_mod_en,
            all_safe,
            url_safe,
            dry_run,
            wf.spec.actions.len(),
            depth,
            MAX_WORKFLOW_DEPTH,
        );
        let cond_ok = evaluate_conditions(&wf.spec.conditions, event);
        let mut executed = Vec::new();
        let outcome_str = if !cond_ok && matches!(admit, WorkflowAdmitOutcome::Execute | WorkflowAdmitOutcome::DryRunOnly) {
            "skipped_conditions".to_owned()
        } else {
            match admit {
                WorkflowAdmitOutcome::Execute => {
                    let mut err_count = 0usize;
                    for act in &wf.spec.actions {
                        let rendered = render_workflow_template(&act.template, event);
                        let status = self.apply_safe_workflow_action(company_id, &wf.slug, &act.kind, &act.target, &rendered, event);
                        if status.contains("_err:") { err_count += 1; }
                        executed.push(ExecutedActionLog {
                            kind: act.kind.clone(),
                            target: act.target.clone(),
                            rendered,
                            status,
                        });
                    }
                    let now = Utc::now().to_rfc3339();
                    self.conn_ref().execute(
                        "UPDATE omarchy_workflows SET run_count = run_count + 1, last_run_at = ?1 WHERE id = ?2",
                        params![now, to_i64(wf.id)?],
                    )?;
                    if err_count > 0 && err_count == executed.len() {
                        "failed".to_owned()
                    } else if err_count > 0 {
                        "partial_error".to_owned()
                    } else {
                        "executed".to_owned()
                    }
                }
                WorkflowAdmitOutcome::DryRunOnly => {
                    for act in &wf.spec.actions {
                        executed.push(ExecutedActionLog {
                            kind: act.kind.clone(),
                            target: act.target.clone(),
                            rendered: render_workflow_template(&act.template, event),
                            status: "dry_run_preview".to_owned(),
                        });
                    }
                    "dry_run_ok".to_owned()
                }
                denied => denied.as_str().to_owned(),
            }
        };

        let now = Utc::now().to_rfc3339();
        let exec_json = serde_json::to_string(&executed)?;
        let ev_json = serde_json::to_string(event)?;
        self.conn_ref().execute(
            "INSERT INTO omarchy_workflow_runs
             (company_id, workflow_id, workflow_slug, trigger_event, dry_run, outcome,
              conditions_matched, actions_executed_json, event_payload_json, created_at)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10)",
            params![
                to_i64(company_id)?,
                to_i64(wf.id)?,
                wf.slug,
                wf.trigger_event,
                i64::from(dry_run),
                outcome_str,
                i64::from(cond_ok),
                exec_json,
                ev_json,
                now
            ],
        )?;
        let id = to_u64(self.conn_ref().last_insert_rowid())?;
        Ok(OmarchyWorkflowRunRow {
            id,
            company_id,
            workflow_id: wf.id,
            workflow_slug: wf.slug,
            trigger_event: wf.trigger_event,
            dry_run,
            outcome: outcome_str,
            conditions_matched: cond_ok,
            actions_executed: executed,
            event_payload_json: ev_json,
            created_at: now,
        })
    }

    fn apply_workflow_contact_tag(&mut self, company_id: CompanyId, tag: &str, event: &Value) -> String {
        let clean = tag.trim();
        let cid = if let Some(id) = event["contact_id"].as_u64() {
            id
        } else {
            let email = event["guest_email"].as_str().or_else(|| event["customer_email"].as_str()).or_else(|| event["email"].as_str()).unwrap_or("").trim();
            if email.is_empty() { return format!("tag_skipped_no_contact:{clean}"); }
            let raw_name = event["guest_name"].as_str().or_else(|| event["customer_name"].as_str()).unwrap_or("").trim();
            let name = if raw_name.is_empty() { "Workflow Contact" } else { raw_name };
            match self.find_or_create_public_crm_contact(company_id, name, email, "", "omarchy-workflow") {
                Ok((c, _)) => c.id,
                Err(e) => return format!("tag_err:{e}"),
            }
        };
        let Ok(co_i) = to_i64(company_id) else { return "tag_err:company_id_overflow".to_owned(); };
        let Ok(cid_i) = to_i64(cid) else { return "tag_err:contact_id_overflow".to_owned(); };
        let existing: String = match self.conn_ref().query_row("SELECT tags_json FROM crm_contacts WHERE company_id = ?1 AND id = ?2", params![co_i, cid_i], |r| r.get(0)) {
            Ok(s) => s,
            Err(e) => return format!("tag_err:{e}"),
        };
        let Ok(mut tags) = serde_json::from_str::<Vec<String>>(&existing) else { return "tag_err:corrupt_tags_json".to_owned(); };
        if !clean.is_empty() && !tags.iter().any(|t| t.eq_ignore_ascii_case(clean)) { tags.push(clean.to_owned()); }
        let Ok(serialized) = serde_json::to_string(&tags) else { return "tag_err:serialize".to_owned(); };
        match self.conn_ref().execute("UPDATE crm_contacts SET tags_json = ?1 WHERE company_id = ?2 AND id = ?3", params![serialized, co_i, cid_i]) {
            Ok(_) => format!("contact_tagged:#{cid}:{clean}"),
            Err(e) => format!("tag_err:{e}"),
        }
    }

    fn apply_safe_workflow_action(&mut self, company_id: CompanyId, slug: &str, kind: &str, target: &str, rendered: &str, event: &Value) -> String {
        match kind.trim().to_ascii_lowercase().as_str() {
            "pause_delivery" => {
                if !self.is_module_enabled(company_id, "delivery-aggregators").unwrap_or(false) { return "skipped:module_disabled:delivery-aggregators".to_owned(); }
                let mins = rendered.trim().parse::<u64>().unwrap_or(30).clamp(5, 180);
                self.pause_delivery_channels(company_id, None, mins, &format!("Workflow {slug}"))
                    .map_or_else(|e| format!("pause_delivery_err:{e}"), |_| format!("paused_delivery_{mins}m"))
            }
            "emit_webhook" => {
                let payload = json!({ "workflow": slug, "target": target, "body": rendered, "event": event });
                let idem = format!("omarchy:{slug}:{target}:{}", Utc::now().timestamp_nanos_opt().unwrap_or(0));
                self.enqueue_outbox_job(&crate::transports::NewOutboxJob {
                    company_id, channel: "webhook", contact_id: event["contact_id"].as_u64(),
                    thread_key: &format!("omarchy:{slug}"), destination: target, subject: slug,
                    payload_json: &payload.to_string(), idempotency_key: &idem, max_attempts: 4,
                }).map_or_else(|e| format!("webhook_err:{e}"), |job| format!("webhook_outbox:#{}", job.id))
            }
            "create_task" => {
                if !self.is_module_enabled(company_id, "projects-field").unwrap_or(false) { return "skipped:module_disabled:projects-field".to_owned(); }
                let venue = event["venue_name"].as_str().unwrap_or("All Venues");
                let title = if rendered.trim().is_empty() { slug } else { rendered.trim() };
                self.create_project_task(company_id, "Omarchy Workflows", venue, title, rendered, target, "normal", "", event["booking_id"].as_u64())
                    .map_or_else(|e| format!("task_err:{e}"), |t| format!("task_created:#{}", t.id))
            }
            "tag_contact" => {
                if !self.is_module_enabled(company_id, "inbox-crm").unwrap_or(false) { return "skipped:module_disabled:inbox-crm".to_owned(); }
                self.apply_workflow_contact_tag(company_id, target, event)
            }
            "append_chatter" => {
                if !self.is_module_enabled(company_id, "inbox-crm").unwrap_or(false) { return "skipped:module_disabled:inbox-crm".to_owned(); }
                let rec_id = event["booking_id"].as_u64().or_else(|| event["contact_id"].as_u64()).unwrap_or(0);
                let rec_type = if target.trim().is_empty() { "workflow" } else { target.trim() };
                self.add_chatter(company_id, rec_type, rec_id, "note", &format!("omarchy:{slug}"), rendered, "")
                    .map_or_else(|e| format!("chatter_err:{e}"), |c| format!("chatter_created:#{}", c.id))
            }
            "notify_staff" => {
                if !self.is_module_enabled(company_id, "inbox-crm").unwrap_or(false) { return "skipped:module_disabled:inbox-crm".to_owned(); }
                let body = format!("[{target}] {rendered}");
                self.add_chatter(company_id, "staff_alert", 0, "alert", &format!("omarchy:{slug}"), &body, "")
                    .map_or_else(|e| format!("notify_err:{e}"), |c| format!("staff_notified:#{}", c.id))
            }
            other => format!("rejected:unknown_action:{other}"),
        }
    }

    /// Fire all enabled Omarchy workflows subscribed to `trigger_event` for `company_id`.
    pub fn fire_omarchy_workflows_for_event(&mut self, company_id: CompanyId, trigger_event: &str, event: &Value) -> Result<Vec<OmarchyWorkflowRunRow>, StoreError> {
        if !self.is_module_enabled(company_id, "omarchy-workflows")? { return Ok(Vec::new()); }
        let slugs: Vec<String> = self.list_omarchy_workflows(company_id)?.into_iter()
            .filter(|w| w.enabled && w.trigger_event == trigger_event).map(|w| w.slug).collect();
        let mut runs = Vec::new();
        for slug in slugs {
            match self.run_omarchy_workflow(company_id, &slug, event, false, 0) {
                Ok(run) => runs.push(run),
                Err(e) => {
                    eprintln!("[statera][workflow] company={company_id} event={trigger_event} slug={slug} failed: {e}");
                    let now = Utc::now().to_rfc3339();
                    let ev_json = serde_json::to_string(event).unwrap_or_else(|_| "{}".to_owned());
                    let err_log = serde_json::to_string(&vec![ExecutedActionLog {
                        kind: "dispatch_error".to_owned(), target: slug.clone(), rendered: e.to_string(), status: format!("workflow_err:{e}"),
                    }]).unwrap_or_else(|_| "[]".to_owned());
                    let _ = self.conn_ref().execute(
                        "INSERT INTO omarchy_workflow_runs (company_id, workflow_id, workflow_slug, trigger_event, dry_run, outcome, conditions_matched, actions_executed_json, event_payload_json, created_at)
                         VALUES (?1, 0, ?2, ?3, 0, 'failed', 0, ?4, ?5, ?6)",
                        params![to_i64(company_id).unwrap_or(0), slug, trigger_event, err_log, ev_json, now],
                    );
                }
            }
        }
        Ok(runs)
    }

    /// Direct SQLite existence check for daily/recurring workflow deduplication (immune to row-limit rollover).
    pub fn has_omarchy_workflow_run_on_date(&self, company_id: CompanyId, trigger_event: &str, utc_date_prefix: &str) -> Result<bool, StoreError> {
        let like_pat = format!("{utc_date_prefix}%");
        let found: i64 = self.conn_ref().query_row(
            "SELECT EXISTS(SELECT 1 FROM omarchy_workflow_runs WHERE company_id = ?1 AND dry_run = 0 AND trigger_event = ?2 AND created_at LIKE ?3)",
            params![to_i64(company_id)?, trigger_event, like_pat], |r| r.get(0),
        )?;
        Ok(found != 0)
    }

    pub fn list_omarchy_workflow_runs(&self, company_id: CompanyId, limit: usize) -> Result<Vec<OmarchyWorkflowRunRow>, StoreError> {
        let lim = u64::try_from(limit).unwrap_or(30);
        let mut stmt = self.conn_ref().prepare(
            "SELECT id, company_id, workflow_id, workflow_slug, trigger_event, dry_run, outcome, conditions_matched, actions_executed_json, event_payload_json, created_at
             FROM omarchy_workflow_runs WHERE company_id = ?1 ORDER BY id DESC LIMIT ?2",
        )?;
        let rows = stmt.query_map(params![to_i64(company_id)?, to_i64(lim)?], |r| {
            let exec_j: String = r.get(8)?;
            Ok(OmarchyWorkflowRunRow {
                id: u64::try_from(r.get::<_, i64>(0)?).unwrap_or(0), company_id: u64::try_from(r.get::<_, i64>(1)?).unwrap_or(0),
                workflow_id: u64::try_from(r.get::<_, i64>(2)?).unwrap_or(0), workflow_slug: r.get(3)?, trigger_event: r.get(4)?,
                dry_run: r.get::<_, i64>(5)? != 0, outcome: r.get(6)?, conditions_matched: r.get::<_, i64>(7)? != 0,
                actions_executed: serde_json::from_str(&exec_j).unwrap_or_default(), event_payload_json: r.get(9)?, created_at: r.get(10)?,
            })
        })?.collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    /// Seed the cross-industry Omarchy starter recipes so businesses see live overlays immediately.
    pub fn seed_omarchy_workflows_demo(&mut self, company_id: CompanyId) -> Result<(), StoreError> {
        if !self.list_omarchy_workflows(company_id)?.is_empty() {
            return Ok(());
        }
        for tpl in builtin_omarchy_workflow_templates() {
            let _ = self.upsert_omarchy_workflow_spec(company_id, &tpl, "builtin-omarchy-starter")?;
        }
        Ok(())
    }
}
