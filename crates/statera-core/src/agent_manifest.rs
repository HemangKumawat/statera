//! DHH × Omarchy AI-Native Self-Describing Command & Live Capability Manifest.
//!
//! Mirrors `omacom/omarchy`'s `bin/omarchy` metadata table + embedded runtime skills so any
//! AI agent (Claude Code, Antigravity, Codex, Cursor, `OpenCode`, Pi, Grok) can inspect every
//! tiny CLI command, HTTP route, `/json/2/` model, and installed `x_*` cartridge schema
//! deterministically without grepping source files.

use serde::Serialize;

#[derive(Debug, Clone, Copy, Serialize)]
pub struct CliCommandMeta {
    pub group: &'static str,
    pub route: &'static str,
    pub summary: &'static str,
    pub args: &'static str,
    pub examples: &'static str,
    pub safety: &'static str,
    pub http_equivalent: &'static str,
}

#[derive(Debug, Clone, Copy, Serialize)]
pub struct HttpSurfaceMeta {
    pub module_id: &'static str,
    pub method: &'static str,
    pub path: &'static str,
    pub summary: &'static str,
    pub safety: &'static str,
}

#[derive(Debug, Clone, Copy)]
pub struct EmbeddedSkillFile {
    pub rel_path: &'static str,
    pub content: &'static str,
}

/// Complete runtime skill bundle embedded inside the single Statera binary so
/// `statera agent skills-link` and MCP `statera://skills/statera` work with zero repo checkout.
pub const EMBEDDED_RUNTIME_SKILLS: &[EmbeddedSkillFile] = &[
    EmbeddedSkillFile {
        rel_path: "statera/SKILL.md",
        content: include_str!("../../../skills/statera/SKILL.md"),
    },
    EmbeddedSkillFile {
        rel_path: "statera/raw-data-intake.md",
        content: include_str!("../../../skills/statera/raw-data-intake.md"),
    },
    EmbeddedSkillFile {
        rel_path: "statera/meeting-crm.md",
        content: include_str!("../../../skills/statera/meeting-crm.md"),
    },
    EmbeddedSkillFile {
        rel_path: "statera/accounting-tax.md",
        content: include_str!("../../../skills/statera/accounting-tax.md"),
    },
    EmbeddedSkillFile {
        rel_path: "statera/hospitality-pos.md",
        content: include_str!("../../../skills/statera/hospitality-pos.md"),
    },
    EmbeddedSkillFile {
        rel_path: "statera/modules-cartridges.md",
        content: include_str!("../../../skills/statera/modules-cartridges.md"),
    },
    EmbeddedSkillFile {
        rel_path: "statera/workflows-automation.md",
        content: include_str!("../../../skills/statera/workflows-automation.md"),
    },
    EmbeddedSkillFile {
        rel_path: "statera/troubleshoot-and-verify.md",
        content: include_str!("../../../skills/statera/troubleshoot-and-verify.md"),
    },
    EmbeddedSkillFile {
        rel_path: "statera-make-cartridge/SKILL.md",
        content: include_str!("../../../skills/statera-make-cartridge/SKILL.md"),
    },
    EmbeddedSkillFile {
        rel_path: "statera-make-workflow/SKILL.md",
        content: include_str!("../../../skills/statera-make-workflow/SKILL.md"),
    },
];

pub const RUNTIME_SKILL_MAIN: &str = include_str!("../../../skills/statera/SKILL.md");
pub const RUNTIME_SKILL_RAW_INTAKE: &str = include_str!("../../../skills/statera/raw-data-intake.md");
pub const RUNTIME_SKILL_MEETING_CRM: &str = include_str!("../../../skills/statera/meeting-crm.md");

pub const CLI_COMMAND_CATALOG: &[CliCommandMeta] = &[
    CliCommandMeta { group: "core", route: "statera doctor", summary: "Ground-truth live sensor: ledger verify, active modules, banks, CLIs, ops pulse & open agent notes", args: "[--company 1]", examples: "statera --db app.sqlite doctor", safety: "read", http_equivalent: "GET /api/v3/agent/doctor" },
    CliCommandMeta { group: "core", route: "statera verify", summary: "Verify ML-DSA-65 audit chain, double-entry balance, external 0600 key & optional Lean 4 Oracle", args: "[--lean-oracle proof/Oracle.lean]", examples: "statera --db app.sqlite verify --lean-oracle proof/Oracle.lean", safety: "read", http_equivalent: "GET /api/v1/describe" },
    CliCommandMeta { group: "core", route: "statera commands", summary: "Self-describing catalog of every Statera CLI command, args, examples & safety class", args: "[--group <g>] [--json]", examples: "statera commands --json | statera commands --group agent", safety: "read", http_equivalent: "GET /api/v1/agent/manifest.json" },
    CliCommandMeta { group: "agent", route: "statera agent skills-link", summary: "Materialize & symlink Statera runtime skills into Claude, Antigravity, Codex, Cursor, OpenCode & Pi", args: "[--target-dir <dir>]", examples: "statera agent skills-link", safety: "admin", http_equivalent: "MCP statera://skills/statera" },
    CliCommandMeta { group: "agent", route: "statera agent mcp-config", summary: "Print ready-to-paste MCP client JSON (local stdio or remote HTTP POST /api/v3/mcp)", args: "[--url <https://...>]", examples: "statera agent mcp-config --url https://statera.local", safety: "read", http_equivalent: "POST /api/v3/mcp" },
    CliCommandMeta { group: "agent", route: "statera agent manifest", summary: "Emit company-filtered JSON capability manifest (enabled routes, /json/2/ models & x_* schemas)", args: "[--company 1]", examples: "statera --db app.sqlite agent manifest", safety: "read", http_equivalent: "GET /api/v1/agent/manifest.json" },
    CliCommandMeta { group: "agent", route: "statera agent make", summary: "Generate an Omarchy-style skill prompt & scaffold for a new cartridge, workflow or verified spec", args: "<cartridge|workflow|spec> [--slug <name>]", examples: "statera agent make cartridge --slug bakery-oven", safety: "draft", http_equivalent: "POST /api/v3/modules/cartridges/upload" },
    CliCommandMeta { group: "agent", route: "statera agent notes", summary: "List, add, or resolve items in the owner/agent task & bug queue", args: "[--company 1] [--add 'title|body'] [--resolve <id>]", examples: "statera --db app.sqlite agent notes --resolve 3", safety: "commit_gated", http_equivalent: "GET/POST /api/v3/agent/notes" },
    CliCommandMeta { group: "agent", route: "statera agent look", summary: "Render a live Statera page in headless Chrome/Chromium, capture screenshot & fail on console errors", args: "<url> [--out /tmp/look.png] [--after 2000]", examples: "statera agent look http://127.0.0.1:18432/?mode=pro&view=trust", safety: "read", http_equivalent: "" },
    CliCommandMeta { group: "agent", route: "statera mcp", summary: "Run local stdio JSON-RPC 2.0 MCP server (48 tools + 7 resources, AgentGate.lean bounded)", args: "[--max-auto-commit-minor 50000] [--allow-live-commit]", examples: "statera --db app.sqlite mcp", safety: "commit_gated", http_equivalent: "POST /api/v3/mcp" },
    CliCommandMeta { group: "ota", route: "statera ota sign-manifest|verify-manifest|export-runner", summary: "IWinter ML-DSA-65 OTA manifest signing/verification & atomic A/B updater/Quadlet export", args: "<subcommand> [args]", examples: "statera ota verify-manifest --manifest ota-manifest.json", safety: "admin", http_equivalent: "GET/POST /api/v3/ota/*" },
    CliCommandMeta { group: "module", route: "statera module list", summary: "List Ring-0/1 active modules, route labels & installed Ring-2 cartridges", args: "[--company 1]", examples: "statera --db app.sqlite module list", safety: "read", http_equivalent: "GET /api/v3/modules" },
    CliCommandMeta { group: "module", route: "statera module enable|disable", summary: "Toggle a Ring-1 module cleanly with DAG dependency validation", args: "<id> [--cascade] [--company 1]", examples: "statera --db app.sqlite module disable delivery-aggregators --cascade", safety: "admin", http_equivalent: "POST /api/v3/modules/{id}/toggle" },
    CliCommandMeta { group: "module", route: "statera module profile", summary: "Switch 1-click organization profile (hospitality-de, ngo-verein-de, university-lab-de, agency-crm, ...)", args: "<slug> [--company 1]", examples: "statera --db app.sqlite module profile ngo-verein-de", safety: "admin", http_equivalent: "POST /api/v3/modules/profile/{slug}" },
    CliCommandMeta { group: "module", route: "statera module upload", summary: "Validate & install a local Ring-2 cartridge .toml file (+ optional ML-DSA-65 signature.hex)", args: "<path.toml> [--company 1] [--apply-profile]", examples: "statera --db app.sqlite module upload cartridges/extra-starlight-hotel-pms/manifest.toml", safety: "admin", http_equivalent: "POST /api/v3/modules/cartridges/upload" },
    CliCommandMeta { group: "module", route: "statera module install-url", summary: "Fetch over PQC TLS 1.3, validate Ring-2 & install a cartridge manifest.toml from GitHub", args: "<https://...> [--company 1] [--apply-profile]", examples: "statera --db app.sqlite module install-url https://github.com/HemangKumawat/statera/blob/main/cartridges/extra-odoo-plm/manifest.toml", safety: "admin", http_equivalent: "POST /api/v3/modules/cartridges/install-url" },
    CliCommandMeta { group: "cartridges", route: "statera cartridges registry", summary: "Search all 50 signed cartridges (8 verticals + 20 Odoo/StarLight/GHL/Zenchef extras + 14 SevaHub/Krishi packs + 8 Science Lab/Campus packs)", args: "[--query <q>] [--url <https://...>]", examples: "statera cartridges registry --query sci", safety: "read", http_equivalent: "GET /api/v3/modules/registry?q=" },
    CliCommandMeta { group: "cartridges", route: "statera cartridges verify", summary: "Verify ML-DSA-65 release signatures on all cartridges in a directory", args: "[--dir cartridges]", examples: "statera cartridges verify --dir cartridges", safety: "read", http_equivalent: "" },
    CliCommandMeta { group: "workflow", route: "statera workflow list|init|load-dir|install", summary: "Manage Omarchy declarative *.toml automation workflows (Lean-bounded)", args: "<subcommand> [args]", examples: "statera --db app.sqlite workflow load-dir cartridges/workflows", safety: "commit_gated", http_equivalent: "GET/POST /api/v3/omarchy/workflows" },
    CliCommandMeta { group: "intake", route: "statera intake scan|list|commit", summary: "Scan raw folders (PDF/OCR/EML/CSV), stage into confidence-gated intake queue & commit cleanly", args: "<scan|list|commit> [--company 1] [--dir <path>] [--stage]", examples: "statera --db app.sqlite intake scan --company 1 --dir ./raw-invoices --stage", safety: "commit_gated", http_equivalent: "GET/POST /api/v3/intake/*" },
];

pub const HTTP_SURFACE_CATALOG: &[HttpSurfaceMeta] = &[
    HttpSurfaceMeta { module_id: "core-ledger", method: "GET", path: "/llms.txt", summary: "Public AI-native discovery pointer", safety: "read" },
    HttpSurfaceMeta { module_id: "core-ledger", method: "GET", path: "/api/v1/agent/manifest.json", summary: "Live company-filtered capability, route, model & x_* schema manifest", safety: "read" },
    HttpSurfaceMeta { module_id: "core-ledger", method: "POST", path: "/api/v3/mcp", summary: "Remote JSON-RPC 2.0 MCP endpoint (tools + resources, Cedar & AgentGate bounded)", safety: "commit_gated" },
    HttpSurfaceMeta { module_id: "core-ledger", method: "GET", path: "/api/v3/agent/doctor", summary: "Live ground-truth sensor & open agent_notes", safety: "read" },
    HttpSurfaceMeta { module_id: "core-ledger", method: "GET|POST", path: "/api/v3/agent/notes", summary: "Read or append owner/agent operational notes", safety: "commit_gated" },
    HttpSurfaceMeta { module_id: "core-ledger", method: "POST", path: "/json/2/{model}/{search_read|read_group|create|write|unlink}", summary: "Universal Odoo-compatible query/aggregation/mutation engine across core + x_* models", safety: "commit_gated" },
    HttpSurfaceMeta { module_id: "core-ledger", method: "POST", path: "/api/v3/accounts/chart-preset", summary: "Switch active entity chart of accounts (SKR03/SKR04/SKR42/Drittmittel)", safety: "admin" },
    HttpSurfaceMeta { module_id: "core-ledger", method: "GET", path: "/api/v3/tax/steuerberater-pack.zip", summary: "Download ML-DSA-65 + SHA3-256 signed 6-file Steuerberater Sign-Off Pack", safety: "read" },
    HttpSurfaceMeta { module_id: "core-ledger", method: "GET", path: "/api/v3/modules/registry", summary: "Browse and search all 50 signed Ring-2 cartridges (bundled + GitHub)", safety: "read" },
    HttpSurfaceMeta { module_id: "core-ledger", method: "POST", path: "/api/v3/modules/cartridges/{upload|install-url}", summary: "Upload local .toml or install a Ring-2 cartridge over PQC TLS 1.3", safety: "admin" },
    HttpSurfaceMeta { module_id: "core-ledger", method: "GET|POST|DELETE", path: "/api/v3/modules/cartridges/{slug}/records", summary: "Live CRUD inside any installed Ring-2 x_* extra cartridge workspace", safety: "commit_gated" },
    HttpSurfaceMeta { module_id: "inbox-crm", method: "GET|POST", path: "/api/v3/calm-mail/*", summary: "Calm Mail Screener, Feed, Paper Trail & omnichannel inbox", safety: "commit_gated" },
    HttpSurfaceMeta { module_id: "inbox-crm", method: "GET|POST", path: "/api/v3/transports/email/*", summary: "Real IMAP/SMTP mailbox setup (0600 PQ vault), live connection test, auto-sync & batch email import", safety: "admin" },
    HttpSurfaceMeta { module_id: "core-ledger", method: "GET|POST", path: "/api/v3/intake/*", summary: "Universal LLM raw-data intake staging queue, entity reassignment & 1-click commit", safety: "commit_gated" },
    HttpSurfaceMeta { module_id: "inbox-crm", method: "POST", path: "/api/v3/ai/assist", summary: "Draft-only BYO-AI assistant (user's own CLI login / Ollama / vault key)", safety: "draft" },
    HttpSurfaceMeta { module_id: "meeting-crm", method: "GET|POST", path: "/api/v3/meetings/*", summary: "Local-first Meeting Intelligence & Promise CRM: Daily Brief, two-way I-Owe/They-Owe ledger, 1-10 scorecards, FTS5 Ask-Your-Meetings, Warmest Intro Path & safe recap drafts", safety: "commit_gated" },
    HttpSurfaceMeta { module_id: "hospitality-pos", method: "POST", path: "/api/v2/menu/{id}/availability", summary: "Auto-86 sold-out lock & portion countdown (syncs floor + delivery)", safety: "commit_gated" },
    HttpSurfaceMeta { module_id: "hospitality-pos", method: "POST", path: "/api/v2/pos/tables/{id}/void-item", summary: "Immutable GoBD / KassenSichV Storno void audit entry", safety: "commit_gated" },
    HttpSurfaceMeta { module_id: "reservations-host", method: "POST", path: "/api/v3/zenchef/external-sync", summary: "Idempotent Zenchef / Reserve-with-Google table booking sync", safety: "commit_gated" },
    HttpSurfaceMeta { module_id: "delivery-aggregators", method: "GET|POST", path: "/api/v3/delivery/*", summary: "Lieferando, Wolt, Uber Eats & Direct /order webhook & store-pause controls", safety: "commit_gated" },
    HttpSurfaceMeta { module_id: "banquet-events", method: "GET|POST", path: "/api/v2/banquet/*", summary: "Multi-venue hall Gantt, cross-entity overlap guard, 3-mode DIN 5008 quote PDF & BEO", safety: "commit_gated" },
    HttpSurfaceMeta { module_id: "omarchy-workflows", method: "GET|POST", path: "/api/v3/omarchy/workflows/*", summary: "Declarative *.toml workflows: dry-run sandbox, toggle & GitHub raw-URL import", safety: "commit_gated" },
    HttpSurfaceMeta { module_id: "voice-blackbox", method: "GET|POST|PATCH", path: "/api/v3/blackbox/*", summary: "Opt-in RAM-only ±1h diagnostic ring log & 30s pre/post 480p@10fps voice issue/feature captures", safety: "commit_gated" },
    HttpSurfaceMeta { module_id: "reputation-reach", method: "GET|POST", path: "/api/v3/reputation/*", summary: "Adaptive aspect-level sentiment radar (Google Maps/TripAdvisor/Zenchef/Delivery) & agent-scraped consolidated Web Presence Reach hub", safety: "commit_gated" },
    HttpSurfaceMeta { module_id: "postiz-social-autopilot", method: "GET|POST", path: "/api/v3/social-autopilot/*", summary: "Postiz-style social publishing (SHA3-256 approval lock, 48h staleness, Postiz bridge) + comment->sentiment sync & 9-field complaint register", safety: "commit_gated" },
    HttpSurfaceMeta { module_id: "venue-edge-ops", method: "GET|POST", path: "/api/v3/edge/*", summary: "DSGVO-enforced local-only CCTV + Frigate 0.17 alert toggles/legal holds & unified multi-venue/university Wi-Fi RF/QoS/eduroam tuning dashboard", safety: "commit_gated" },
    HttpSurfaceMeta { module_id: "science-lab-ops", method: "GET|POST", path: "/api/v3/science/*", summary: "Science & University Lab OS: immutable SHA3-256 ELN, OpenIRIS safety-gated bookings, German GefStoffV Gefahrstoffkataster CSV, Cryo LIMS, .czi/.lif/.nd2/.ome.zarr/.h5 FAIR auto-sorting (10y DFG lock) & extensible x_sci.* lab add-on hooks", safety: "commit_gated" },
    HttpSurfaceMeta { module_id: "core-ledger", method: "GET|PUT|DELETE", path: "/api/v3/ui/surfaces/{route}", summary: "Cross-device synced draggable Bento layouts & LLM closed-catalog Adaptive Surface specs", safety: "commit_gated" },
    HttpSurfaceMeta { module_id: "core-ledger", method: "GET", path: "/api/v3/sync/status", summary: "Live multi-computer LAN/SSE sync status, connected peers in RAM & QR onboarding URLs", safety: "read" },
    HttpSurfaceMeta { module_id: "team-hr-de", method: "GET|POST", path: "/api/v2/team/*", summary: "Shift roster, ArbZG/MiLoG/Minijob compliance & DATEV LODAS export", safety: "commit_gated" },
    HttpSurfaceMeta { module_id: "ngo-funds-grants", method: "GET|POST", path: "/api/v3/ngo/*", summary: "Complete NGO/SevaHub OS: SKR42 donations & § 10b receipts, grants, ZPP § 20 SGB V courses, chapters, social syndication, Ad Grants, quote/AEO/media watch & board reports", safety: "commit_gated" },
    HttpSurfaceMeta { module_id: "core-ledger", method: "GET|POST", path: "/api/v3/ota/*", summary: "IWinter PQC-signed (ML-DSA-65) OTA policy, fleet nodes, Lean-4 anti-rollback gate evaluation, staging & A/B atomic rollback", safety: "commit_gated" },
    HttpSurfaceMeta { module_id: "core-ledger", method: "GET|POST", path: "/api/v3/staff/*", summary: "Granular employee & temporary/contractor access leases (Sweeper/Cleaner, Technician, Lab Tech, TempWorker) with auto-expiry", safety: "commit_gated" },
    HttpSurfaceMeta { module_id: "core-ledger", method: "GET|POST", path: "/api/v3/diagnostics/*", summary: "Default-OFF break-glass diagnostic grants, zero-video/zero-secret/zero-PII probes, external outage log & facility turnaround tasks", safety: "commit_gated" },
];

pub const EMBEDDED_MINI_NOTES: &[(&str, &str, &str)] = &[
    ("01-architecture-rings.md", "Architecture Rings (Ring 0/1/2/3)", include_str!("../../../.statera/notes/01-architecture-rings.md")),
    ("02-add-bank-or-service.md", "Adding Banks & Services", include_str!("../../../.statera/notes/02-add-bank-or-service.md")),
    ("03-debug-and-fix-playbook.md", "Debug & Fix Playbook", include_str!("../../../.statera/notes/03-debug-and-fix-playbook.md")),
    ("04-invariants-and-facts.md", "Invariants & FACTS", include_str!("../../../.statera/notes/04-invariants-and-facts.md")),
    ("05-agent-safety-envelope.md", "Agent Safety Envelope", include_str!("../../../.statera/notes/05-agent-safety-envelope.md")),
    ("06-problem-solution-ontology-and-reactive-assurance.md", "Problem-Solution Ontology & Reactive Assurance", include_str!("../../../.statera/notes/06-problem-solution-ontology-and-reactive-assurance.md")),
];

pub const JSON2_MODELS_CATALOG: &[&str] = &[
    "res.partner",
    "product.product",
    "sale.order",
    "account.move",
    "pos.session",
    "pos.table",
    "pos.menu_item",
    "zenchef.reservation",
    "delivery.order",
    "banquet.booking",
    "team.shift",
    "bank.transaction",
    "doc.file",
    "omarchy.workflow",
    "agent.note",
    "subscription.contract",
    "rental.reservation",
    "crm.lead",
    "crm.contact",
    "crm.opportunity",
    "fleet.vehicle",
    "repair.order",
];

#[must_use]
pub fn filter_cli_commands(group: &str) -> Vec<&'static CliCommandMeta> {
    let g = group.trim().to_ascii_lowercase();
    if g.is_empty() {
        CLI_COMMAND_CATALOG.iter().collect()
    } else {
        CLI_COMMAND_CATALOG
            .iter()
            .filter(|c| c.group == g || c.route.contains(&g))
            .collect()
    }
}

#[must_use]
pub fn filter_http_surfaces(enabled_modules: &[String]) -> Vec<&'static HttpSurfaceMeta> {
    HTTP_SURFACE_CATALOG
        .iter()
        .filter(|h| h.module_id == "core-ledger" || enabled_modules.iter().any(|m| m == h.module_id))
        .collect()
}

#[must_use]
pub fn render_llms_txt(version: &str, lean_theorems: usize, lanyon_specs: usize) -> String {
    format!(
        "# Statera v{version} — AI-Native, Formally Verified ERP / CRM / Hospitality OS\n\
         \n\
         > DHH Majestic Monolith x Omarchy Agent-Native Architecture · {lean_theorems} Lean 4 theorems ({lanyon_specs} Lanyon spec-synthesized kernels, 0 sorryAx) · ML-DSA-65 + X25519MLKEM768.\n\
         \n\
         ## Live Agent Entrypoints\n\
         - Live Company Capability Manifest (auth required): `GET /api/v1/agent/manifest.json`\n\
         - Remote JSON-RPC 2.0 MCP Server (auth required): `POST /api/v3/mcp` (tools + `statera://` resources)\n\
         - Ground-Truth Health & Open Agent Notes: `GET /api/v3/agent/doctor`\n\
         - Universal Query/Aggregation API: `POST /json/2/{{model}}/{{search_read|read_group|create|write|unlink}}`\n\
         - Public Passkey Policy: `GET /api/v3/auth/policy`\n\
         \n\
         ## Local CLI (Single Binary — Zero Bloat)\n\
         - `statera commands --json` — complete machine-readable CLI catalog\n\
         - `statera agent skills-link` — symlink embedded runtime skills into Claude, Antigravity, Codex, Cursor, OpenCode & Pi\n\
         - `statera agent mcp-config` — copy-paste MCP client JSON (stdio or remote HTTP)\n\
         - `statera --db <path> doctor` — live ground-truth sensor & open agent notes\n\
         - `statera --db <path> mcp` — stdio MCP server\n\
         \n\
         ## Safety Envelope\n\
         - Posted ledger moves and POS Storno voids are immutable (Ring 0).\n\
         - Simulate before commit (`simulate_only: true`); spends above `max_auto_commit_minor` require a server-minted `stepup_token` (`AgentGate.lean`).\n\
         - All custom features live in Ring 2 (`ring = 2`, `x_*` models) via `.toml` upload or PQC TLS 1.3 GitHub registry.\n"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_skills_and_catalogs_are_complete() {
        assert_eq!(EMBEDDED_RUNTIME_SKILLS.len(), 10);
        assert!(RUNTIME_SKILL_MAIN.contains("name: statera"));
        assert!(filter_cli_commands("agent").len() >= 6);
        let minimal = filter_http_surfaces(&["core-ledger".to_owned()]);
        assert!(!minimal.iter().any(|h| h.module_id == "delivery-aggregators"));
        let full = filter_http_surfaces(&["core-ledger".to_owned(), "delivery-aggregators".to_owned()]);
        assert!(full.iter().any(|h| h.module_id == "delivery-aggregators"));
        assert!(render_llms_txt("0.4.0", 311, 6).contains("/api/v3/mcp"));
    }
}
