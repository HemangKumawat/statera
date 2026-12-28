//! Single source of truth for server-side Ring-1 HTTP module enforcement.
//!
//! Invoked directly by `web::auth::require_auth` before any protected handler executes,
//! so disabled Ring-1 modules (POS, Banquet, Reservations, Support Desk, Growth, Inventory,
//! Projects, HR, Compliance) cannot be accessed via direct HTTP requests.

/// Percent-decode and normalize an HTTP request path before Ring-1 module routing.
/// Fails closed on malformed percent-escapes, NUL bytes, encoded slashes (`%2f`/`%5c`), or dot segments.
pub fn normalize_http_path_for_gate(raw_path: &str) -> Result<String, &'static str> {
    let bytes = raw_path.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            if i + 2 >= bytes.len() {
                return Err("malformed percent-encoding in request path");
            }
            let h1 = char::from(bytes[i + 1]).to_digit(16);
            let h2 = char::from(bytes[i + 2]).to_digit(16);
            let (Some(a), Some(b)) = (h1, h2) else {
                return Err("invalid hex escape in request path");
            };
            let byte = u8::try_from((a << 4) | b).unwrap_or(0);
            if matches!(byte, 0 | b'/' | b'\\') {
                return Err("forbidden encoded separator or NUL in request path");
            }
            decoded.push(byte);
            i += 3;
        } else {
            if bytes[i] == 0 || bytes[i] == b'\\' {
                return Err("forbidden control or backslash byte in request path");
            }
            decoded.push(bytes[i]);
            i += 1;
        }
    }
    let s = std::str::from_utf8(&decoded).map_err(|_| "non-UTF-8 request path")?;
    let mut out = String::with_capacity(s.len());
    let mut prev_slash = false;
    for ch in s.chars() {
        if ch == '/' {
            if !prev_slash {
                out.push('/');
            }
            prev_slash = true;
        } else {
            out.push(ch);
            prev_slash = false;
        }
    }
    for seg in out.split('/') {
        if seg == "." || seg == ".." {
            return Err("dot-segment path traversal rejected");
        }
    }
    Ok(out)
}

/// Map a protected HTTP request path to the optional Ring-1 module(s) required to access it
/// (ANY listed module enabled permits access). Returns `None` for Ring-0 core routes or handlers
/// enforcing granular multi-module checks directly.
pub fn required_any_module_for_http_path(path: &str) -> Option<&'static [&'static str]> {
    if path.starts_with("/api/v2/reviews/") {
        return Some(&["growth-automation", "reputation-reach"]);
    }
    if path == "/api/v3/support/assist" {
        return Some(&["support-desk", "inbox-crm"]);
    }
    if path == "/api/v3/staff/leases" || path.starts_with("/api/v3/staff/leases/") {
        return Some(&["team-hr-de"]);
    }
    if path == "/api/v3/facility/tasks" || path.starts_with("/api/v3/facility/tasks/") {
        return Some(&["venue-edge-ops"]);
    }
    if path.starts_with("/api/v3/diagnostics/") {
        return Some(&["team-hr-de", "venue-edge-ops"]);
    }
    if path == "/api/v3/ops/live-pulse" {
        return Some(&["hospitality-pos", "team-hr-de"]);
    }
    if path == "/api/v3/cms/signage"
        || path.starts_with("/api/v3/cms/signage/")
        || path == "/api/v3/events"
        || path.starts_with("/api/v3/events/")
    {
        return Some(&["banquet-events", "projects-field", "hospitality-pos"]);
    }
    if path == "/api/v3/bridges/import/till-export" {
        return Some(&["hospitality-pos", "compliance-estate"]);
    }
    if path == "/api/v3/bridges/import/portal-payout" {
        return Some(&["delivery-aggregators", "hospitality-pos", "compliance-estate"]);
    }
    if path == "/api/v3/bridges/import/reservation-email" {
        return Some(&["reservations-host", "banquet-events", "inbox-crm"]);
    }
    if path == "/api/v3/menu/items/extended" || path.starts_with("/api/v3/menu/items/") {
        return Some(&["hospitality-pos", "delivery-aggregators", "banquet-events"]);
    }
    if path.starts_with("/api/v3/ink/")
        || path == "/api/v3/sops"
        || path == "/api/v3/media"
        || path.starts_with("/api/v3/media/")
    {
        return Some(&["projects-field", "banquet-events", "ngo-social-syndicator", "growth-automation"]);
    }
    required_module_for_http_path(path).map(|m| match m {
        "reservations-host" => &["reservations-host"][..],
        "hospitality-pos" => &["hospitality-pos"][..],
        "banquet-events" => &["banquet-events"][..],
        "support-desk" => &["support-desk"][..],
        "growth-automation" => &["growth-automation"][..],
        "agency-multitenant" => &["agency-multitenant"][..],
        "inventory-mrp" => &["inventory-mrp"][..],
        "projects-field" => &["projects-field"][..],
        "team-hr-de" => &["team-hr-de"][..],
        "compliance-estate" => &["compliance-estate"][..],
        "social-autopilot" => &["social-autopilot"][..],
        "decision-inbox" => &["decision-inbox"][..],
        "inbox-crm" => &["inbox-crm"][..],
        _ => &[][..],
    })
}

/// Map a protected HTTP request path to the optional Ring-1 module required to access it.
/// Returns `None` for Ring-0 core routes (Auth, Core Ledger, App Store, Backups, Settings)
/// or routes whose handlers enforce more granular multi-module checks (e.g. NGO).
pub fn required_module_for_http_path(path: &str) -> Option<&'static str> {
    // Reservations & Host Desk (check before generic /api/v2/pos/ prefix!)
    if path.starts_with("/api/v2/pos/reservations/") || path.starts_with("/api/v3/reservations/") {
        return Some("reservations-host");
    }
    // Hospitality POS, Menu, Vouchers, Gutschein, Loyalty, KDS, Z-Close, Edge POS
    // (Keep statutory 10-year GoBD Z1 retention exports dsfinvk.zip & kassennachschau.zip accessible under core-ledger.)
    if (path.starts_with("/api/v2/pos/")
        || (path.starts_with("/api/v3/pos/")
            && path != "/api/v3/pos/dsfinvk.zip"
            && path != "/api/v3/pos/kassennachschau.zip"))
        || path == "/api/v2/menu"
        || path.starts_with("/api/v2/menu/")
        || path.starts_with("/api/v2/vouchers/")
        || path.starts_with("/api/v2/loyalty/")
        || path.starts_with("/api/v3/gutschein/")
        || path.starts_with("/api/v3/edge-pos/")
        || path == "/json/1/pos.session"
        || path == "/api/v3/workspace/pos_tables"
    {
        return Some("hospitality-pos");
    }
    // Banquet & Events
    if path.starts_with("/api/v2/banquet/")
        || path.starts_with("/api/v3/banquet/")
        || path.starts_with("/api/v3/catering/")
        || path == "/api/v2/snapshots/hospitality"
        || path == "/api/v3/venues/spaces"
        || path.starts_with("/api/v3/venues/spaces/")
        || path == "/api/v3/workspace/banquet_bookings"
        || path == "/api/v3/export/banquet.xlsx"
        || path == "/api/v3/export/banquet.csv"
    {
        return Some("banquet-events");
    }
    // Support Desk (keep /api/v3/support/assist open to Inbox AI drafting)
    if path.starts_with("/api/v3/support/") && path != "/api/v3/support/assist" {
        return Some("support-desk");
    }
    // Agency Multi-Tenant Snapshots & Sub-Accounts
    if path.starts_with("/api/v3/agency/") {
        return Some("agency-multitenant");
    }
    // Growth Automation & AI KB
    if path == "/api/v2/workflows"
        || path.starts_with("/api/v2/workflows/")
        || path.starts_with("/api/v3/workflows/")
        || path == "/api/v2/campaigns"
        || path.starts_with("/api/v2/campaigns/")
        || path == "/api/v2/forms"
        || path.starts_with("/api/v2/forms/")
        || path == "/api/v2/links"
        || path == "/api/v2/ad-spend"
        || path.starts_with("/api/v2/capi/")
        || path == "/api/v1/roas"
        || path.starts_with("/api/v3/crm/smart-lists/")
        || path == "/api/v3/crm/import-contacts"
        || path.starts_with("/api/v3/ai/kb/")
    {
        return Some("growth-automation");
    }
    // Social Autopilot & Publishing
    if path.starts_with("/api/v3/social/") || path.starts_with("/api/v3/social-autopilot/") {
        return Some("social-autopilot");
    }
    // Decision Inbox
    if path == "/api/v3/decisions" || path.starts_with("/api/v3/decisions/") {
        return Some("decision-inbox");
    }
    // Inbox, Calm Mail, Contacts, CRM Pipeline, E-Sign & Mail Transports (Ring-1 inbox-crm)
    if path.starts_with("/api/v2/inbox/")
        || path.starts_with("/api/v3/inbox/")
        || path == "/api/v2/contacts"
        || path.starts_with("/api/v2/contacts/")
        || path.starts_with("/api/v3/crm/contacts/")
        || path == "/api/v3/export/contacts.xlsx"
        || path == "/api/v3/import/contacts.xlsx"
        || path == "/api/v2/opportunities"
        || path.starts_with("/api/v2/opportunities/")
        || path == "/api/v3/workspace/contacts"
        || path == "/api/v3/workspace/opportunities"
        || path == "/api/v3/workspace/inbox"
        || path.starts_with("/api/v3/calm-mail/")
        || path.starts_with("/api/v3/mail-triage")
        || path.starts_with("/api/v2/sign/")
        || path.starts_with("/api/v3/sign/")
        || path.starts_with("/api/v2/chatter/")
        || path.starts_with("/api/v3/transports/email/")
        || path == "/api/v3/transports/imap/sync"
        || path == "/api/v3/transports/config"
        || path == "/api/v3/transports/outbox"
        || path == "/api/v3/transports/outbox/dispatch"
        || path == "/api/v3/ai/assist"
    {
        return Some("inbox-crm");
    }
    // Inventory & FIFO/AVCO Purchasing
    if path.starts_with("/api/v2/inventory/")
        || path == "/json/1/stock.quant"
        || path == "/api/v3/workspace/stock_levels"
        || path == "/api/v3/export/inventory.xlsx"
    {
        return Some("inventory-mrp");
    }
    // Projects, Field Worksheets, Helpdesk & CMS
    if path.starts_with("/api/v2/projects/")
        || path.starts_with("/api/v3/helpdesk/")
        || path.starts_with("/api/v3/cms/")
        || path == "/api/v3/workspace/tasks"
    {
        return Some("projects-field");
    }
    // Team, Shifts & German Payroll/HR
    if path.starts_with("/api/v2/team/")
        || path.starts_with("/api/v3/hr/")
        || path == "/api/v3/expenses"
        || path.starts_with("/api/v3/expenses/")
        || path == "/api/v3/workspace/employees"
        || path == "/api/v3/workspace/shifts"
    {
        return Some("team-hr-de");
    }
    // Compliance Radar, Contracts, Leases, Industry Bridges & Subscriptions
    // (Keep core statutory DE e-invoicing / legal profile / rulepack routes accessible under core-ledger.)
    if path == "/api/v3/compliance/radar"
        || path.starts_with("/api/v3/compliance/contracts")
        || path.starts_with("/api/v3/compliance/leases")
        || path.starts_with("/api/v3/consolidation/")
        || path.starts_with("/api/v3/consolidated/")
        || path.starts_with("/api/v3/bridges/")
        || path == "/api/v2/subscriptions"
        || path.starts_with("/api/v2/subscriptions/")
    {
        return Some("compliance-estate");
    }
    None
}

/// Map a live SSE/events topic to the Ring-1 module(s) required to receive it.
/// Returns `None` ONLY for explicitly allowlisted Ring-0 core topics; unknown topics return `Some(&[])` (fail closed).
pub fn required_any_module_for_sse_topic(topic: &str) -> Option<&'static [&'static str]> {
    match topic {
        // Explicit Ring-0 core topics (always permitted by module gate; still subject to RBAC/venue scope).
        "accounting" | "approvals" | "auth" | "compliance" | "docs" | "intake" | "security" | "ui_surface" => None,
        // Ring-1 modular topics (canonical MODULE_CATALOG slugs only).
        "pos" | "kds" | "tse_alert" => Some(&["hospitality-pos", "reservations-host"]),
        "delivery" => Some(&["delivery-aggregators"]),
        "banquet" => Some(&["banquet-events"]),
        "inbox" | "calm_mail" | "crm" | "contacts" | "pipeline" | "mail_sync" | "transports" => Some(&["inbox-crm"]),
        "sign" => Some(&["banquet-events", "inbox-crm"]),
        "marketing" => Some(&["growth-automation", "reputation-reach", "social-autopilot"]),
        "social_autopilot" => Some(&["social-autopilot"]),
        "inventory" => Some(&["inventory-mrp"]),
        "team" => Some(&["team-hr-de"]),
        "projects" => Some(&["projects-field"]),
        "edge_ops" | "facility" => Some(&["venue-edge-ops"]),
        "diagnostics" => Some(&["team-hr-de", "venue-edge-ops"]),
        "science" | "science_lab" => Some(&["science-lab-ops"]),
        "meetings" => Some(&["meeting-crm"]),
        "workspace" => Some(&["workspace-studio"]),
        "forge" => Some(&["statera-forge"]),
        "blackbox" => Some(&["voice-blackbox"]),
        "support" => Some(&["support-desk"]),
        "ngo" => Some(&[
            "ngo-funds-grants",
            "ngo-courses-zpp",
            "ngo-outreach-chapters",
            "ngo-social-syndicator",
            "ngo-ads-studio",
            "ngo-watch-knowledge",
        ]),
        "decisions" => Some(&["decision-inbox"]),
        "prompts" => Some(&["prompt-commons"]),
        "upgrades" => Some(&["upgrade-consolidation"]),
        "workflow" | "workflows" => Some(&["omarchy-workflows", "growth-automation"]),
        _ => Some(&[]),
    }
}

#[cfg(test)]
mod tests {
    use super::{required_any_module_for_http_path, required_any_module_for_sse_topic};
    use statera_core::modules::MODULE_CATALOG;

    #[test]
    fn all_module_gate_slugs_exist_in_catalog_and_unknown_sse_fails_closed() {
        let topics = [
            "accounting", "approvals", "auth", "banquet", "blackbox", "calm_mail", "compliance",
            "contacts", "delivery", "docs", "edge_ops", "forge", "inbox", "intake", "inventory",
            "kds", "mail_sync", "marketing", "meetings", "ngo", "pipeline", "pos", "projects",
            "science", "science_lab", "security", "sign", "social_autopilot", "support", "team",
            "transports", "ui_surface", "workflow", "workflows", "workspace", "decisions", "prompts", "upgrades",
        ];
        for t in topics {
            if let Some(mods) = required_any_module_for_sse_topic(t) {
                assert!(!mods.is_empty(), "known topic {t} must map to >=1 module");
                for slug in mods {
                    assert!(MODULE_CATALOG.iter().any(|m| m.id == *slug), "invalid SSE slug {slug} for {t}");
                }
            }
        }
        assert_eq!(required_any_module_for_sse_topic("unknown_future_topic"), Some(&[][..]));
        for path in [
            "/api/v2/pos/tables", "/api/v2/banquet/bookings", "/api/v3/reservations/slots",
            "/api/v3/staff/leases", "/api/v3/facility/tasks", "/api/v3/diagnostics/overview",
            "/api/v3/social/posts", "/api/v2/reviews/summary", "/api/v3/decisions", "/api/v2/inbox/reply",
        ] {
            let mods = required_any_module_for_http_path(path).expect("path must map");
            assert!(!mods.is_empty(), "mapped path {path} must not be empty");
            for slug in mods {
                assert!(MODULE_CATALOG.iter().any(|m| m.id == *slug), "invalid path slug {slug} for {path}");
            }
        }
    }
}
