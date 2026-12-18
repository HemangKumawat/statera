//! Catalog merge, steward hints, and privacy scrubbing for Workspace Studio JSON.

use serde_json::Value;
use statera_core::workspace_studio::{NonprofitToolSpec, ResolvedToolView, StewardEntry};

use super::persist::{ToolPersist, effective_status};
use crate::db::StoreError;

pub(super) fn strip_quiet_hygiene(value: &mut Value) {
    match value {
        Value::Object(map) => {
            map.remove("quiet_hygiene");
            for child in map.values_mut() {
                strip_quiet_hygiene(child);
            }
        }
        Value::Array(items) => {
            for child in items {
                strip_quiet_hygiene(child);
            }
        }
        _ => {}
    }
}

pub(super) fn privacy_scrub(value: &mut Value) {
    match value {
        Value::Object(map) => {
            for (key, child) in map.iter_mut() {
                if is_email_key(key) && child.as_str().is_some_and(|s| s.contains('@')) {
                    *child = Value::String(String::new());
                } else if !is_email_key(key) {
                    privacy_scrub(child);
                }
            }
        }
        Value::Array(items) => {
            for child in items {
                privacy_scrub(child);
            }
        }
        _ => {}
    }
}

fn is_email_key(key: &str) -> bool {
    matches!(
        key,
        "email"
            | "approved_by"
            | "synced_by"
            | "actor_email"
            | "applicant_email"
            | "snapshot_synced_by"
    )
}

pub(super) fn resolve_view(
    spec: &NonprofitToolSpec,
    state: &ToolPersist,
) -> (ResolvedToolView, bool) {
    let mut stewards = state.stewards.clone();
    let mut hint = false;
    if stewards.is_empty()
        && let Some(name) = spec.default_steward_name
    {
        stewards.push(StewardEntry {
            name: name.to_owned(),
            email: String::new(),
            role_title: spec.default_steward_role.unwrap_or("").to_owned(),
            approved_by: String::new(),
            approved_at: String::new(),
        });
        hint = true;
    }
    let view = ResolvedToolView {
        id: spec.id.to_owned(),
        name: spec.name.to_owned(),
        category: spec.category.to_owned(),
        pricing_tier: spec.pricing_tier.to_owned(),
        cost: spec.cost.to_owned(),
        status: effective_status(spec, state).to_owned(),
        multi_head_capable: spec.multi_head_capable,
        provider: spec.provider.to_owned(),
        offer: spec.offer.to_owned(),
        signal_match: spec.signal_match.to_owned(),
        apply_path: spec.apply_path.to_owned(),
        steward_scope_hint: spec.steward_scope_hint.to_owned(),
        stewards,
        pending: state.pending.clone(),
    };
    (view, hint)
}

pub(super) fn tool_json(
    spec: &NonprofitToolSpec,
    state: &ToolPersist,
) -> Result<Value, StoreError> {
    let (view, hint) = resolve_view(spec, state);
    let mut value = serde_json::to_value(view)?;
    if let Some(obj) = value.as_object_mut() {
        obj.insert("using_catalog_steward_hint".to_owned(), Value::Bool(hint));
    }
    Ok(value)
}
