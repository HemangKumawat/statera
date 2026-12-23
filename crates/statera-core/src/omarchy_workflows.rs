//! Omarchy-Style Custom Workflows & User Overlays (`workflow.toml` / JSON).
//!
//! 1-to-1 Rust mirror of `proof/OmarchyWorkflows.lean` (8 kernel-checked theorems):
//! - Any business can author, fork, share on GitHub, toggle, or drop plain-text `.toml`
//!   workflow recipes on top of Statera without touching the core binary or database schema.
//! - Every recipe is validated against the Lean-proved safety envelope: Ring-0 immutable actions
//!   are strictly forbidden, webhooks enforce strict HTTPS + non-private hosts, action counts
//!   are bounded (`<= 16`), recursion depth is capped (`< 2`), and disabled Ring-1 modules
//!   block their workflows cleanly.

use std::fmt::Write as _;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::delivery::validate_custom_delivery_endpoint;

pub const MAX_WORKFLOW_ACTIONS: usize = 16;
pub const MAX_WORKFLOW_DEPTH: u32 = 2;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WorkflowAdmitOutcome {
    Execute,
    DryRunOnly,
    DeniedModuleDisabled,
    DeniedWorkflowDisabled,
    DeniedUnsafeAction,
    DeniedWebhookUnsafeUrl,
    DeniedDepthExceeded,
    DeniedActionLimit,
}

impl WorkflowAdmitOutcome {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Execute => "execute",
            Self::DryRunOnly => "dry_run_only",
            Self::DeniedModuleDisabled => "denied_module_disabled",
            Self::DeniedWorkflowDisabled => "denied_workflow_disabled",
            Self::DeniedUnsafeAction => "denied_unsafe_action",
            Self::DeniedWebhookUnsafeUrl => "denied_webhook_unsafe_url",
            Self::DeniedDepthExceeded => "denied_depth_exceeded",
            Self::DeniedActionLimit => "denied_action_limit",
        }
    }
}

/// 1-to-1 mirror of `Statera.OmarchyWorkflows.isSafeWorkflowAction`.
#[must_use]
pub fn is_safe_workflow_action(kind: &str) -> bool {
    matches!(
        kind.trim().to_ascii_lowercase().as_str(),
        "notify_staff"
            | "tag_contact"
            | "create_task"
            | "append_chatter"
            | "pause_delivery"
            | "emit_webhook"
    )
}

/// 1-to-1 mirror of `Statera.OmarchyWorkflows.evaluateOmarchyWorkflow`.
#[expect(
    clippy::fn_params_excessive_bools,
    clippy::too_many_arguments,
    reason = "exact 1-to-1 Lean 4 oracle mirror"
)]
#[must_use]
pub const fn evaluate_omarchy_workflow(
    workflow_enabled: bool,
    required_module_enabled: bool,
    all_actions_safe: bool,
    webhook_url_safe: bool,
    dry_run: bool,
    action_count: usize,
    depth: u32,
    max_depth: u32,
) -> WorkflowAdmitOutcome {
    if !workflow_enabled {
        WorkflowAdmitOutcome::DeniedWorkflowDisabled
    } else if !required_module_enabled {
        WorkflowAdmitOutcome::DeniedModuleDisabled
    } else if !all_actions_safe {
        WorkflowAdmitOutcome::DeniedUnsafeAction
    } else if !webhook_url_safe {
        WorkflowAdmitOutcome::DeniedWebhookUnsafeUrl
    } else if action_count > MAX_WORKFLOW_ACTIONS {
        WorkflowAdmitOutcome::DeniedActionLimit
    } else if depth >= max_depth {
        WorkflowAdmitOutcome::DeniedDepthExceeded
    } else if dry_run {
        WorkflowAdmitOutcome::DryRunOnly
    } else {
        WorkflowAdmitOutcome::Execute
    }
}

/// 1-to-1 mirror of `Statera.OmarchyWorkflows.canAccessModuleEndpoint`.
#[must_use]
pub const fn can_access_module_endpoint(is_ring0: bool, module_enabled: bool) -> bool {
    is_ring0 || module_enabled
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct WorkflowCondition { pub field: String, pub op: String, pub value: String }

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct WorkflowActionSpec { pub kind: String, pub target: String, pub template: String }

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct OmarchyWorkflowSpec {
    pub slug: String, pub name: String,
    #[serde(default = "default_version")] pub version: String,
    #[serde(default = "default_author")] pub author: String,
    #[serde(default = "default_category")] pub category: String,
    pub trigger: String,
    #[serde(default = "default_core_module")] pub required_module: String,
    #[serde(default = "default_true")] pub enabled: bool,
    #[serde(default)] pub description: String,
    #[serde(default)] pub conditions: Vec<WorkflowCondition>,
    #[serde(default)] pub actions: Vec<WorkflowActionSpec>,
}

fn default_version() -> String { "1.0.0".to_owned() }
fn default_author() -> String { "Custom Business Overlay".to_owned() }
fn default_category() -> String { "custom".to_owned() }
fn default_core_module() -> String { "core-ledger".to_owned() }
const fn default_true() -> bool { true }

/// Validate an Omarchy workflow spec against the Lean-proved safety envelope.
pub fn validate_omarchy_workflow(spec: &OmarchyWorkflowSpec) -> Result<(), String> {
    if spec.slug.trim().is_empty()
        || !spec
            .slug
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_')
    {
        return Err("Workflow slug must use only [a-z0-9-_]".to_owned());
    }
    if spec.name.trim().is_empty() {
        return Err("Workflow name is required".to_owned());
    }
    if spec.trigger.trim().is_empty() {
        return Err("Workflow trigger event is required".to_owned());
    }
    if spec.actions.is_empty() {
        return Err("Workflow must define at least 1 action".to_owned());
    }
    if spec.actions.len() > MAX_WORKFLOW_ACTIONS {
        return Err(format!("Workflow exceeds maximum of {MAX_WORKFLOW_ACTIONS} actions"));
    }
    for cond in &spec.conditions {
        if cond.field.trim().is_empty() {
            return Err("Workflow condition field must not be empty".to_owned());
        }
        match cond.op.trim().to_ascii_lowercase().as_str() {
            "eq" | "==" | "neq" | "!=" | "contains" => {}
            "gte" | ">=" | "lte" | "<=" | "gt" | ">" | "lt" | "<" => {
                if parse_num(&cond.value).is_none() {
                    return Err(format!(
                        "Numeric workflow condition '{}' requires a finite number (got '{}')",
                        cond.op, cond.value
                    ));
                }
            }
            other => return Err(format!("Unsupported workflow condition operator '{other}'")),
        }
    }
    for act in &spec.actions {
        if !is_safe_workflow_action(&act.kind) {
            return Err(format!(
                "Forbidden core/unsafe workflow action '{}' — only allowlisted safe actions permitted",
                act.kind
            ));
        }
        if act.kind.trim().eq_ignore_ascii_case("emit_webhook") {
            if act.target.trim().is_empty() {
                return Err("emit_webhook action requires an https:// target URL".to_owned());
            }
            validate_custom_delivery_endpoint(&act.target)?;
        }
    }
    Ok(())
}

/// Evaluate all `conditions` against a JSON event payload (`eq`, `neq`, `gte`, `lte`, `gt`, `lt`, `contains`).
#[must_use]
pub fn evaluate_conditions(conditions: &[WorkflowCondition], event: &Value) -> bool {
    for cond in conditions {
        let actual_val = lookup_field(event, cond.field.trim());
        let actual_str = value_as_string(actual_val);
        let target = cond.value.trim();
        let matched = match cond.op.trim().to_ascii_lowercase().as_str() {
            "eq" | "==" => actual_str.eq_ignore_ascii_case(target),
            "neq" | "!=" => !actual_str.eq_ignore_ascii_case(target),
            "contains" => actual_str.to_ascii_lowercase().contains(&target.to_ascii_lowercase()),
            "gte" | ">=" => parse_num(&actual_str).zip(parse_num(target)).is_some_and(|(a, b)| a >= b),
            "lte" | "<=" => parse_num(&actual_str).zip(parse_num(target)).is_some_and(|(a, b)| a <= b),
            "gt" | ">" => parse_num(&actual_str).zip(parse_num(target)).is_some_and(|(a, b)| a > b),
            "lt" | "<" => parse_num(&actual_str).zip(parse_num(target)).is_some_and(|(a, b)| a < b),
            _ => false,
        };
        if !matched {
            return false;
        }
    }
    true
}

/// Render `{{field.path}}` placeholders in an action template against a JSON event payload.
#[must_use]
pub fn render_workflow_template(template: &str, event: &Value) -> String {
    let mut out = String::with_capacity(template.len() + 32);
    let mut rest = template;
    while let Some(start) = rest.find("{{") {
        out.push_str(&rest[..start]);
        let after = &rest[start + 2..];
        if let Some(end) = after.find("}}") {
            let key = after[..end].trim();
            out.push_str(&value_as_string(lookup_field(event, key)));
            rest = &after[end + 2..];
        } else {
            out.push_str("{{");
            rest = after;
        }
    }
    out.push_str(rest);
    out
}

fn lookup_field<'a>(event: &'a Value, path: &str) -> Option<&'a Value> {
    let mut cur = event;
    for part in path.split('.') {
        cur = cur.get(part)?;
    }
    Some(cur)
}

fn value_as_string(v: Option<&Value>) -> String {
    match v {
        None | Some(Value::Null) => String::new(),
        Some(Value::String(s)) => s.clone(),
        Some(Value::Bool(b)) => b.to_string(),
        Some(Value::Number(n)) => n.to_string(),
        Some(other) => other.to_string(),
    }
}

fn parse_num(s: &str) -> Option<f64> {
    s.trim().parse::<f64>().ok().filter(|n| n.is_finite())
}

/// Strict RFC-compliant Omarchy `workflow.toml` (or JSON) parser.
pub fn parse_omarchy_workflow_toml(raw: &str) -> Result<OmarchyWorkflowSpec, String> {
    let trimmed = raw.trim();
    if trimmed.starts_with('{') {
        let spec: OmarchyWorkflowSpec =
            serde_json::from_str(trimmed).map_err(|e| format!("Invalid workflow JSON: {e}"))?;
        validate_omarchy_workflow(&spec)?;
        return Ok(spec);
    }
    let doc = toml::from_str::<toml::Table>(trimmed).map_err(|e| format!("Invalid workflow TOML: {e}"))?;
    for (k, v) in &doc {
        if matches!(v, toml::Value::Table(_)) || (matches!(v, toml::Value::Array(_)) && !matches!(k.as_str(), "conditions" | "actions")) {
            return Err(format!("Unsupported TOML section '{k}' (only [[conditions]] and [[actions]] are permitted)"));
        }
    }
    let g_str = |t: &toml::Table, k: &str| t.get(k).and_then(toml::Value::as_str).unwrap_or("").to_owned();
    let mut conditions = Vec::new();
    if let Some(arr) = doc.get("conditions").and_then(toml::Value::as_array) {
        for item in arr {
            let Some(t) = item.as_table() else { return Err("[[conditions]] entries must be tables".to_owned()); };
            let op = t.get("op").and_then(toml::Value::as_str).unwrap_or("eq").to_owned();
            conditions.push(WorkflowCondition { field: g_str(t, "field"), op, value: g_str(t, "value") });
        }
    }
    let mut actions = Vec::new();
    if let Some(arr) = doc.get("actions").and_then(toml::Value::as_array) {
        for item in arr {
            let Some(t) = item.as_table() else { return Err("[[actions]] entries must be tables".to_owned()); };
            actions.push(WorkflowActionSpec { kind: g_str(t, "kind"), target: g_str(t, "target"), template: g_str(t, "template") });
        }
    }
    let spec = OmarchyWorkflowSpec {
        slug: g_str(&doc, "slug"),
        name: g_str(&doc, "name"),
        version: doc.get("version").and_then(toml::Value::as_str).map_or_else(default_version, ToOwned::to_owned),
        author: doc.get("author").and_then(toml::Value::as_str).map_or_else(default_author, ToOwned::to_owned),
        category: doc.get("category").and_then(toml::Value::as_str).map_or_else(default_category, ToOwned::to_owned),
        trigger: g_str(&doc, "trigger"),
        required_module: doc.get("required_module").and_then(toml::Value::as_str).map_or_else(default_core_module, ToOwned::to_owned),
        enabled: doc.get("enabled").and_then(toml::Value::as_bool).unwrap_or(true),
        description: g_str(&doc, "description"),
        conditions,
        actions,
    };
    validate_omarchy_workflow(&spec)?;
    Ok(spec)
}

fn quote_toml(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c.is_control() => {}
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// Export any workflow into clean, git-committable Omarchy `workflow.toml` format.
#[must_use]
pub fn render_omarchy_workflow_toml(spec: &OmarchyWorkflowSpec) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "# Statera Omarchy Custom Workflow Recipe");
    let _ = writeln!(out, "slug = {}", quote_toml(&spec.slug));
    let _ = writeln!(out, "name = {}", quote_toml(&spec.name));
    let _ = writeln!(out, "version = {}", quote_toml(&spec.version));
    let _ = writeln!(out, "author = {}", quote_toml(&spec.author));
    let _ = writeln!(out, "category = {}", quote_toml(&spec.category));
    let _ = writeln!(out, "trigger = {}", quote_toml(&spec.trigger));
    let _ = writeln!(out, "required_module = {}", quote_toml(&spec.required_module));
    let _ = writeln!(out, "enabled = {}", spec.enabled);
    if !spec.description.is_empty() {
        let _ = writeln!(out, "description = {}", quote_toml(&spec.description));
    }
    for c in &spec.conditions {
        let _ = writeln!(out, "\n[[conditions]]");
        let _ = writeln!(out, "field = {}", quote_toml(&c.field));
        let _ = writeln!(out, "op = {}", quote_toml(&c.op));
        let _ = writeln!(out, "value = {}", quote_toml(&c.value));
    }
    for a in &spec.actions {
        let _ = writeln!(out, "\n[[actions]]");
        let _ = writeln!(out, "kind = {}", quote_toml(&a.kind));
        let _ = writeln!(out, "target = {}", quote_toml(&a.target));
        let _ = writeln!(out, "template = {}", quote_toml(&a.template));
    }
    out
}

/// Cross-industry Omarchy starter recipes any business can install, fork, or customize.
#[must_use]
pub fn builtin_omarchy_workflow_templates() -> Vec<OmarchyWorkflowSpec> {
    vec![
        OmarchyWorkflowSpec {
            slug: "vip-delivery-direct-flyer".to_owned(), name: "VIP Delivery -> Direct €0 Bag Flyer & Kitchen Alert".to_owned(),
            version: "1.0.0".to_owned(), author: "Statera Hospitality".to_owned(), category: "hospitality".to_owned(),
            trigger: "delivery.order.received".to_owned(), required_module: "delivery-aggregators".to_owned(), enabled: true,
            description: "Flags high-value Lieferando/Wolt/Uber Eats orders (€40+) so staff include a €0 Direct /order QR flyer.".to_owned(),
            conditions: vec![
                WorkflowCondition { field: "gross_total_minor".to_owned(), op: "gte".to_owned(), value: "4000".to_owned() },
                WorkflowCondition { field: "platform".to_owned(), op: "neq".to_owned(), value: "direct".to_owned() },
            ],
            actions: vec![
                WorkflowActionSpec { kind: "notify_staff".to_owned(), target: "kitchen".to_owned(), template: "VIP {{platform}} order {{display_code}} for {{customer_name}} — include Direct /order €5 QR flyer!".to_owned() },
                WorkflowActionSpec { kind: "tag_contact".to_owned(), target: "vip-delivery-convert".to_owned(), template: "{{customer_name}}".to_owned() },
            ],
        },
        OmarchyWorkflowSpec {
            slug: "auto-86-floor-alert".to_owned(), name: "Auto-86 Dish -> Floor Staff Broadcast".to_owned(),
            version: "1.0.0".to_owned(), author: "Statera Hospitality".to_owned(), category: "hospitality".to_owned(),
            trigger: "menu.item.86d".to_owned(), required_module: "hospitality-pos".to_owned(), enabled: true,
            description: "Broadcasts instant floor alert whenever kitchen marks a dish sold out (86).".to_owned(),
            conditions: vec![WorkflowCondition { field: "sold_out".to_owned(), op: "eq".to_owned(), value: "true".to_owned() }],
            actions: vec![WorkflowActionSpec { kind: "notify_staff".to_owned(), target: "floor".to_owned(), template: "86 ALERT: {{item_name}} is SOLD OUT across POS, /order, Lieferando, Wolt & Uber Eats.".to_owned() }],
        },
        OmarchyWorkflowSpec {
            slug: "large-table-vip-prep".to_owned(), name: "Large Group Booking (8+) -> Chef & Host Alert".to_owned(),
            version: "1.0.0".to_owned(), author: "Statera Hospitality".to_owned(), category: "hospitality".to_owned(),
            trigger: "reservation.created".to_owned(), required_module: "reservations-host".to_owned(), enabled: true,
            description: "Notifies Chef & Host Desk whenever a group of 8+ guests books via /book.".to_owned(),
            conditions: vec![WorkflowCondition { field: "party_size".to_owned(), op: "gte".to_owned(), value: "8".to_owned() }],
            actions: vec![
                WorkflowActionSpec { kind: "notify_staff".to_owned(), target: "host_desk".to_owned(), template: "Large party ({{party_size}} guests) booked for {{guest_name}} on {{res_date}} {{start_time}}!".to_owned() },
                WorkflowActionSpec { kind: "create_task".to_owned(), target: "chef-prep".to_owned(), template: "Prep group menu & table combo for {{guest_name}} ({{party_size}}p on {{res_date}})".to_owned() },
            ],
        },
        OmarchyWorkflowSpec {
            slug: "trades-esign-auto-project".to_owned(), name: "Trades: E-Signed Quote -> Auto Field Dispatch Task".to_owned(),
            version: "1.0.0".to_owned(), author: "Statera Trades".to_owned(), category: "services-trades".to_owned(),
            trigger: "esign.completed".to_owned(), required_module: "projects-field".to_owned(), enabled: true,
            description: "Automatically logs a field-service dispatch checklist when a customer e-signs a quote.".to_owned(),
            conditions: vec![],
            actions: vec![WorkflowActionSpec { kind: "create_task".to_owned(), target: "field-dispatch".to_owned(), template: "Schedule installation for {{signer_name}} (request #{{request_id}})".to_owned() }],
        },
        OmarchyWorkflowSpec {
            slug: "agency-deal-won-onboarding".to_owned(), name: "Agency: High-Value Deal Won -> Onboarding & Webhook".to_owned(),
            version: "1.0.0".to_owned(), author: "Statera Agency".to_owned(), category: "agency-crm".to_owned(),
            trigger: "deal.stage.won".to_owned(), required_module: "inbox-crm".to_owned(), enabled: false,
            description: "Creates client onboarding task when a €2,500+ agency retainer closes.".to_owned(),
            conditions: vec![WorkflowCondition { field: "value_minor".to_owned(), op: "gte".to_owned(), value: "250000".to_owned() }],
            actions: vec![WorkflowActionSpec { kind: "create_task".to_owned(), target: "client-onboarding".to_owned(), template: "Kickoff onboarding for {{title}}".to_owned() }],
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn omarchy_toml_roundtrip_safety_and_evaluator_match_lean() {
        let tpl = &builtin_omarchy_workflow_templates()[0];
        let toml = render_omarchy_workflow_toml(tpl);
        let parsed = parse_omarchy_workflow_toml(&toml).expect("roundtrip toml");
        assert_eq!(parsed.slug, tpl.slug);
        assert_eq!(parsed.conditions.len(), 2);
        assert_eq!(parsed.actions.len(), 2);

        let ev = json!({ "gross_total_minor": 4500, "platform": "wolt", "display_code": "WLT-99", "customer_name": "Hannah" });
        assert!(evaluate_conditions(&parsed.conditions, &ev));
        assert_eq!(
            render_workflow_template(&parsed.actions[0].template, &ev),
            "VIP wolt order WLT-99 for Hannah — include Direct /order €5 QR flyer!"
        );

        let bad_toml = r#"
slug = "evil-hack"
name = "Bad"
trigger = "pos.checkout"
[[actions]]
kind = "mutate_posted_ledger"
target = "1200"
template = "oops"
"#;
        assert!(parse_omarchy_workflow_toml(bad_toml).is_err());

        assert_eq!(
            evaluate_omarchy_workflow(true, false, true, true, false, 1, 0, 2),
            WorkflowAdmitOutcome::DeniedModuleDisabled
        );
        assert_eq!(
            evaluate_omarchy_workflow(true, true, true, true, true, 1, 0, 2),
            WorkflowAdmitOutcome::DryRunOnly
        );
        assert_eq!(
            evaluate_omarchy_workflow(true, true, true, true, false, 1, 2, 2),
            WorkflowAdmitOutcome::DeniedDepthExceeded
        );
    }
}
