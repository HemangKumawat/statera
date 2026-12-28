//! Slice S6 Persistence: CRM Contacts, Separate EU DSGVO Consent Ledger,
//! Per-Channel DND, Kanban Deal Pipelines -> 1-Click Sales Order Conversion, Budgeted
//! Workflow DAG Runs, Anti-Storm Review Requests, `ML-DSA-65`-Signed Vertical Snapshots,
//! and Lossless CRM v2 JSON Importer.

mod contacts;
mod crm_import;
mod pipelines;
mod workflows_snaps;

use serde::{Deserialize, Serialize};
use statera_core::growth::{
    Channel, DndStatus, EnrollStepOutcome, OppStatus, SendDecision, SendPurpose, SnapshotOutcome,
};
use statera_core::{CompanyId, MinorUnits};

use crate::db::{StateraDb, StoreError};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CrmContactRow {
    pub id: u64,
    pub company_id: CompanyId,
    pub name: String,
    pub email_lower: String,
    pub phone_e164: String,
    pub global_dnd: bool,
    pub email_dnd: DndStatus,
    pub sms_dnd: DndStatus,
    pub whatsapp_dnd: DndStatus,
    pub tags: Vec<String>,
    pub source_utm: String,
    pub vendor_id: Option<String>,
    #[serde(default)]
    pub leitweg_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CrmOpportunityRow {
    pub id: u64,
    pub company_id: CompanyId,
    pub contact_id: u64,
    pub pipeline_name: String,
    pub stage_name: String,
    pub title: String,
    pub monetary_value_minor: MinorUnits,
    pub status: OppStatus,
    pub converted_order_id: Option<u64>,
    pub vendor_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CrmWorkflowRow {
    pub id: u64,
    pub company_id: CompanyId,
    pub name: String,
    pub trigger_event: String,
    pub allow_reentry: bool,
    pub is_goto: bool,
    pub max_visits: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorkflowRunResult {
    pub workflow_id: u64,
    pub contact_id: u64,
    pub step_outcome: EnrollStepOutcome,
    pub send_decision: SendDecision,
    pub visits_after: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReviewRequestResult {
    pub created: bool,
    pub reason: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SnapshotApplyResult {
    pub slug: String,
    pub version: u64,
    pub outcome: SnapshotOutcome,
    pub signature_hex_prefix: String,
}

fn de_null_default<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    T: Default + Deserialize<'de>,
    D: serde::Deserializer<'de>,
{
    Ok(Option::<T>::deserialize(deserializer)?.unwrap_or_default())
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct CrmDndChannel {
    #[serde(default, deserialize_with = "de_null_default")]
    pub status: String,
    #[serde(default, deserialize_with = "de_null_default")]
    pub code: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct CrmExportPipelineStage {
    #[serde(default, deserialize_with = "de_null_default")]
    pub id: String,
    #[serde(default, deserialize_with = "de_null_default")]
    pub name: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct CrmExportPipeline {
    #[serde(default, deserialize_with = "de_null_default")]
    pub id: String,
    #[serde(default, deserialize_with = "de_null_default")]
    pub name: String,
    #[serde(default, deserialize_with = "de_null_default")]
    pub stages: Vec<CrmExportPipelineStage>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct CrmExportWorkflow {
    #[serde(default, deserialize_with = "de_null_default")]
    pub id: String,
    #[serde(default, deserialize_with = "de_null_default")]
    pub name: String,
    #[serde(default, deserialize_with = "de_null_default")]
    pub status: String,
    #[serde(default, deserialize_with = "de_null_default")]
    pub version: u64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct CrmExportContact {
    #[serde(default, deserialize_with = "de_null_default")]
    pub id: String,
    #[serde(default, alias = "contactName", deserialize_with = "de_null_default")]
    pub name: String,
    #[serde(default, rename = "firstName", deserialize_with = "de_null_default")]
    pub first_name: String,
    #[serde(default, rename = "lastName", deserialize_with = "de_null_default")]
    pub last_name: String,
    #[serde(default, rename = "companyName", deserialize_with = "de_null_default")]
    pub company_name: String,
    #[serde(default, deserialize_with = "de_null_default")]
    pub email: String,
    #[serde(default, deserialize_with = "de_null_default")]
    pub phone: String,
    #[serde(default, deserialize_with = "de_null_default")]
    pub dnd: bool,
    #[serde(default, rename = "dndSettings", deserialize_with = "de_null_default")]
    pub dnd_settings: std::collections::BTreeMap<String, CrmDndChannel>,
    #[serde(default, deserialize_with = "de_null_default")]
    pub tags: Vec<String>,
    #[serde(default, deserialize_with = "de_null_default")]
    pub source: String,
}

impl CrmExportContact {
    #[must_use]
    pub fn resolved_name(&self) -> String {
        let direct = self.name.trim();
        if !direct.is_empty() {
            return direct.to_owned();
        }
        let combined = format!("{} {}", self.first_name.trim(), self.last_name.trim())
            .trim()
            .to_owned();
        if !combined.is_empty() {
            return combined;
        }
        let company = self.company_name.trim();
        if !company.is_empty() {
            return company.to_owned();
        }
        let email = self.email.trim();
        if !email.is_empty() {
            return email.to_owned();
        }
        "Unnamed Contact".to_owned()
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct CrmExportOpportunity {
    #[serde(default, deserialize_with = "de_null_default")]
    pub id: String,
    #[serde(default, alias = "contactId", deserialize_with = "de_null_default")]
    pub contact_vendor_id: String,
    #[serde(default, alias = "pipelineId", deserialize_with = "de_null_default")]
    pub pipeline: String,
    #[serde(default, alias = "pipelineStageId", alias = "stageName", deserialize_with = "de_null_default")]
    pub stage: String,
    #[serde(default, alias = "name", deserialize_with = "de_null_default")]
    pub title: String,
    #[serde(default, deserialize_with = "de_null_default")]
    pub monetary_value_minor: u64,
    #[serde(default, rename = "monetaryValue")]
    pub monetary_value: Option<f64>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct CrmExportBundle {
    #[serde(default, deserialize_with = "de_null_default")]
    pub pipelines: Vec<CrmExportPipeline>,
    #[serde(default, deserialize_with = "de_null_default")]
    pub workflows: Vec<CrmExportWorkflow>,
    #[serde(default, deserialize_with = "de_null_default")]
    pub contacts: Vec<CrmExportContact>,
    #[serde(default, deserialize_with = "de_null_default")]
    pub opportunities: Vec<CrmExportOpportunity>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CrmImportReport {
    pub contacts_imported: u64,
    pub opportunities_imported: u64,
    pub workflows_imported: u64,
    pub duplicates_skipped: u64,
}

#[derive(Debug, Clone)]
pub struct NewOpportunity<'a> {
    pub company_id: CompanyId,
    pub contact_id: u64,
    pub pipeline_name: &'a str,
    pub stage_name: &'a str,
    pub title: &'a str,
    pub monetary_value_minor: MinorUnits,
    pub vendor_id: Option<&'a str>,
}

#[derive(Debug, Clone)]
pub struct WorkflowStepInput<'a> {
    pub workflow_id: u64,
    pub contact_id: u64,
    pub effect_key: &'a str,
    pub channel: Channel,
    pub purpose: SendPurpose,
    pub in_quiet_window: bool,
    pub carrier_cost_minor: Option<MinorUnits>,
}

impl StateraDb {
    pub fn ensure_slice6_tables(&self) -> Result<(), StoreError> {
        Ok(())
    }
}
