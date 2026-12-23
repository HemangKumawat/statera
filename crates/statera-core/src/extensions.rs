//! Extension safety & `Pons` external-plugin containment mirroring
//! `proof/ExtensionSafety.lean` and `proof/BridgeSafety.lean` 1-to-1.

use serde::{Deserialize, Serialize};

use crate::CompanyId;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PluginCap {
    ReadModel,
    DraftModel,
    EmitWebhook,
    RenderView,
    RawSqlBypass,
    RawFilesystem,
    DisablePqc,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExtensionManifest {
    pub name: String,
    pub namespace_prefix: String,
    pub requested_caps: Vec<PluginCap>,
    pub added_fields: Vec<String>,
    pub dropped_non_empty_fields: Vec<String>,
    pub signed_ml_dsa_65: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExtensionVerdict {
    Admit,
    RejectUnsigned,
    RejectProtectedNamespace,
    RejectForbiddenCap,
    RejectDestructiveDrop,
}

pub fn is_protected_namespace(ns: &str) -> bool {
    matches!(ns, "core" | "ledger" | "stock" | "auth" | "pqc")
}

pub fn is_forbidden_cap(cap: PluginCap) -> bool {
    matches!(
        cap,
        PluginCap::RawSqlBypass | PluginCap::RawFilesystem | PluginCap::DisablePqc
    )
}

/// Mirrors `Statera.ExtensionSafety.checkExtension` 1-to-1.
pub fn check_extension(ext: &ExtensionManifest) -> ExtensionVerdict {
    if !ext.signed_ml_dsa_65 {
        return ExtensionVerdict::RejectUnsigned;
    }
    if is_protected_namespace(&ext.namespace_prefix) {
        return ExtensionVerdict::RejectProtectedNamespace;
    }
    if ext.requested_caps.iter().copied().any(is_forbidden_cap) {
        return ExtensionVerdict::RejectForbiddenCap;
    }
    if !ext.dropped_non_empty_fields.is_empty() {
        return ExtensionVerdict::RejectDestructiveDrop;
    }
    ExtensionVerdict::Admit
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BridgeOp {
    RpcRead,
    RpcDraft,
    RpcPostEntry,
    RpcMutatePosted,
    RawSql,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BridgeCall {
    pub plugin_name: String,
    pub plugin_company: CompanyId,
    pub target_company: CompanyId,
    pub op: BridgeOp,
    pub debit_total: u64,
    pub credit_total: u64,
    pub audit_signed_ml_dsa_65: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BridgeVerdict {
    Admit,
    DenyRawSql,
    DenyCrossCompany,
    DenyMutatePosted,
    DenyUnbalanced,
    DenyUnsignedAudit,
}

/// Mirrors `Statera.BridgeSafety.checkBridgeCall` 1-to-1.
pub fn check_bridge_call(c: &BridgeCall) -> BridgeVerdict {
    if c.op == BridgeOp::RawSql {
        return BridgeVerdict::DenyRawSql;
    }
    if c.plugin_company != c.target_company {
        return BridgeVerdict::DenyCrossCompany;
    }
    if c.op == BridgeOp::RpcMutatePosted {
        return BridgeVerdict::DenyMutatePosted;
    }
    if c.op == BridgeOp::RpcPostEntry && c.debit_total != c.credit_total {
        return BridgeVerdict::DenyUnbalanced;
    }
    if !c.audit_signed_ml_dsa_65 {
        return BridgeVerdict::DenyUnsignedAudit;
    }
    BridgeVerdict::Admit
}
