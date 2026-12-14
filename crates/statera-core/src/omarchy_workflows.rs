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
                "Forbidden Ring-0/unsafe workflow action '{}' — only allowlisted safe actions permitted",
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

/// Zero-dependency Omarchy `workflow.toml` (or JSON) parser.
pub fn parse_omarchy_workflow_toml(raw: &str) -> Result<OmarchyWorkflowSpec, String> {
    enum TomlSection { Root, Cond, Act }
    let trimmed = raw.trim();
    if trimmed.starts_with('{') {
        let spec: OmarchyWorkflowSpec =
            serde_json::from_str(trimmed).map_err(|e| format!("Invalid workflow JSON: {e}"))?;
        validate_omarchy_workflow(&spec)?;
        return Ok(spec);
    }
    let mut spec = OmarchyWorkflowSpec {
        slug: String::new(), name: String::new(), version: default_version(),
        author: default_author(), category: default_category(), trigger: String::new(),
        required_module: default_core_module(), enabled: true, description: String::new(),
        conditions: Vec::new(), actions: Vec::new(),
    };
    let mut active_block = TomlSection::Root;
    for raw_line in trimmed.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') { continue; }
        if line == "[[conditions]]" {
            spec.conditions.push(WorkflowCondition { field: String::new(), op: "eq".to_owned(), value: String::new() });
            active_block = TomlSection::Cond;
            continue;
        }
        if line == "[[actions]]" {
            spec.actions.push(WorkflowActionSpec { kind: String::new(), target: String::new(), template: String::new() });
            active_block = TomlSection::Act;
            continue;
        }
        if line.starts_with('[') {
            return Err(format!("Unsupported TOML section header '{line}' (only [[conditions]] and [[actions]] are permitted)"));
        }
        let Some((k, v_raw)) = line.split_once('=') else { continue; };
        let key = k.trim();
        let val = unquote_toml_val(v_raw.trim());
        match active_block {
            TomlSection::Root => match key {
                "slug" => spec.slug = val,
                "name" => spec.name = val,
                "version" => spec.version = val,
                "author" => spec.author = val,
                "category" => spec.category = val,
                "trigger" => spec.trigger = val,
                "required_module" => spec.required_module = val,
                "enabled" => spec.enabled = val == "true",
                "description" => spec.description = val,
                _ => {}
            },
            TomlSection::Cond => if let Some(c) = spec.conditions.last_mut() {
                match key { "field" => c.field = val, "op" => c.op = val, "value" => c.value = val, _ => {} }
            },
            TomlSection::Act => if let Some(a) = spec.actions.last_mut() {
                match key { "kind" => a.kind = val, "target" => a.target = val, "template" => a.template = val, _ => {} }
            },
        }
    }
    validate_omarchy_workflow(&spec)?;
    Ok(spec)
}

fn unquote_toml_val(s: &str) -> String {
    let trimmed = s.trim();
    if trimmed.len() >= 2 && trimmed.starts_with('"') && trimmed.ends_with('"') {
        let inner = &trimmed[1..trimmed.len() - 1];
        let mut out = String::with_capacity(inner.len());
        let mut chars = inner.chars();
        while let Some(c) = chars.next() {
            if c == '\\' {
                match chars.next() {
                    Some('n') => out.push('\n'),
                    Some('r') => out.push('\r'),
                    Some('t') => out.push('\t'),
                    Some('"') => out.push('"'),
                    Some('\\') | None => out.push('\\'),
                    Some(other) => {
                        out.push('\\');
                        out.push(other);
                    }
                }
            } else {
                out.push(c);
            }
        }
        out
    } else if trimmed.len() >= 2 && trimmed.starts_with('\'') && trimmed.ends_with('\'') {
        trimmed[1..trimmed.len() - 1].to_owned()
    } else {
        trimmed.split('#').next().unwrap_or("").trim().to_owned()
    }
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
            description: "Flags high-value Lieferando/Wolt/Uber Eats orders (€40+) so staff slip a Direct /order €0 QR voucher into the bag.".to_owned(),
            conditions: vec![
                WorkflowCondition { field: "gross_total_minor".to_owned(), op: "gte".to_owned(), value: "4000".to_owned() },
                WorkflowCondition { field: "platform".to_owned(), op: "neq".to_owned(), value: "direct".to_owned() },
            ],
            actions: vec![
                WorkflowActionSpec { kind: "notify_staff".to_owned(), target: "kitchen".to_owned(), template: "VIP {{platform}} order {{display_code}} for {{customer_name}} — add Direct /order €5 QR flyer!".to_owned() },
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
            slug: "trades-esign-auto-project".to_owned(), name: "Trades: E-Signed Quote -> Auto Field Checklist".to_owned(),
            version: "1.0.0".to_owned(), author: "Statera Trades".to_owned(), category: "services-trades".to_owned(),
            trigger: "esign.completed".to_owned(), required_module: "projects-field".to_owned(), enabled: false,
            description: "Turns a countersigned customer quote straight into an actionable field-service dispatch task.".to_owned(),
            conditions: vec![],
            actions: vec![WorkflowActionSpec { kind: "create_task".to_owned(), target: "field-dispatch".to_owned(), template: "Schedule on-site installation for {{signer_name}} (doc #{{doc_id}})".to_owned() }],
        },
        OmarchyWorkflowSpec {
            slug: "agency-deal-won-onboarding".to_owned(), name: "Agency: High-Value Deal Won -> Onboarding & Webhook".to_owned(),
            version: "1.0.0".to_owned(), author: "Statera Agency".to_owned(), category: "agency-crm".to_owned(),
            trigger: "deal.stage.won".to_owned(), required_module: "inbox-crm".to_owned(), enabled: false,
            description: "Creates client onboarding task when a €2,500+ agency retainer closes.".to_owned(),
            conditions: vec![WorkflowCondition { field: "value_minor".to_owned(), op: "gte".to_owned(), value: "250000".to_owned() }],
            actions: vec![WorkflowActionSpec { kind: "create_task".to_owned(), target: "client-onboarding".to_owned(), template: "Kickoff onboarding for {{deal_title}}".to_owned() }],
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
            "VIP wolt order WLT-99 for Hannah — add Direct /order €5 QR flyer!"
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
