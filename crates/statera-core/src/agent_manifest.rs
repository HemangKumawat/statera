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
    CliCommandMeta { group: "core", route: "statera verify", summary: "Verify signed audit chain, double-entry balance, external 0600 key & formal verification suite", args: "[--json]", examples: "statera --db app.sqlite verify --json", safety: "read", http_equivalent: "GET /api/v1/describe" },
    CliCommandMeta { group: "core", route: "statera commands", summary: "Self-describing catalog of every Statera CLI command, args, examples & safety class", args: "[--group <g>] [--json]", examples: "statera commands --json | statera commands --group agent", safety: "read", http_equivalent: "GET /api/v1/agent/manifest.json" },
    CliCommandMeta { group: "agent", route: "statera agent skills-link", summary: "Materialize & symlink Statera runtime skills into Claude, Antigravity, Codex, Cursor, OpenCode & Pi", args: "[--target-dir <dir>]", examples: "statera agent skills-link", safety: "admin", http_equivalent: "MCP statera://skills/statera" },
    CliCommandMeta { group: "agent", route: "statera agent mcp-config", summary: "Print ready-to-paste MCP client JSON (local stdio or remote HTTP POST /api/v3/mcp)", args: "[--url <https://...>]", examples: "statera agent mcp-config --url https://statera.local", safety: "read", http_equivalent: "POST /api/v3/mcp" },
    CliCommandMeta { group: "agent", route: "statera agent manifest", summary: "Emit company-filtered JSON capability manifest (enabled routes, /json/2/ models & x_* schemas)", args: "[--company 1]", examples: "statera --db app.sqlite agent manifest", safety: "read", http_equivalent: "GET /api/v1/agent/manifest.json" },
    CliCommandMeta { group: "agent", route: "statera agent make", summary: "Generate an Omarchy-style skill prompt & scaffold for a new cartridge, workflow or verified spec", args: "<cartridge|workflow|spec> [--slug <name>]", examples: "statera agent make cartridge --slug bakery-oven", safety: "draft", http_equivalent: "POST /api/v3/modules/cartridges/upload" },
    CliCommandMeta { group: "agent", route: "statera agent notes", summary: "List, add, or resolve items in the owner/agent task & bug queue", args: "[--company 1] [--add 'title|body'] [--resolve <id>]", examples: "statera --db app.sqlite agent notes --resolve 3", safety: "commit_gated", http_equivalent: "GET/POST /api/v3/agent/notes" },
    CliCommandMeta { group: "agent", route: "statera agent look", summary: "Render a live Statera page in headless Chrome/Chromium, capture screenshot & fail on console errors", args: "<url> [--out /tmp/look.png] [--after 2000]", examples: "statera agent look http://127.0.0.1:18432/?mode=pro&view=trust", safety: "read", http_equivalent: "" },
    CliCommandMeta { group: "agent", route: "statera mcp", summary: "Run local stdio JSON-RPC 2.0 MCP server (89 tools + 13 resources, formally bounded agent gate)", args: "[--max-auto-commit-minor 50000] [--allow-live-commit]", examples: "statera --db app.sqlite mcp", safety: "commit_gated", http_equivalent: "POST /api/v3/mcp" },
    CliCommandMeta { group: "agent", route: "statera prompts list|submit|donor-set|distribute|claim|release|complete", summary: "AI Commons spare-credit mega-prompt queue over local SQLite or remote encrypted HTTPS (--server --token)", args: "<subcommand> [--server <url>] [--token <bearer>]", examples: "statera prompts list --server https://statera.example.org", safety: "commit_gated", http_equivalent: "GET/POST /api/v3/prompts/*" },
    CliCommandMeta { group: "agent", route: "statera upgrades list|link-github|propose|promote|apply-migration", summary: "Community GitHub-linked upgrades, zero-secret private-repo sharing handoff & verified release train", args: "<subcommand> [--server <url>] [--token <bearer>]", examples: "statera upgrades propose --server https://statera.example.org --title ... --repo-url ...", safety: "commit_gated", http_equivalent: "GET/POST /api/v3/upgrades/*" },
    CliCommandMeta { group: "ota", route: "statera ota sign-manifest|verify-manifest|export-runner", summary: "Signed OTA manifest verification & atomic A/B host updater / Quadlet export", args: "<subcommand> [args]", examples: "statera ota verify-manifest --manifest ota-manifest.json", safety: "admin", http_equivalent: "GET/POST /api/v3/ota/*" },
    CliCommandMeta { group: "module", route: "statera module list", summary: "List active workspace modules, route labels & installed extension packs", args: "[--company 1]", examples: "statera --db app.sqlite module list", safety: "read", http_equivalent: "GET /api/v3/modules" },
    CliCommandMeta { group: "module", route: "statera module enable|disable", summary: "Toggle a workspace module cleanly with dependency validation", args: "<id> [--cascade] [--company 1]", examples: "statera --db app.sqlite module disable delivery-aggregators --cascade", safety: "admin", http_equivalent: "POST /api/v3/modules/{id}/toggle" },
    CliCommandMeta { group: "module", route: "statera module profile", summary: "Switch 1-click organization profile (hospitality-starter, ngo-verein-de, university-lab-de, agency-crm, ...)", args: "<slug> [--company 1]", examples: "statera --db app.sqlite module profile ngo-verein-de", safety: "admin", http_equivalent: "POST /api/v3/modules/profile/{slug}" },
    CliCommandMeta { group: "module", route: "statera module upload", summary: "Validate & install a local extension manifest .toml file (+ optional signature.hex)", args: "<path.toml> [--company 1] [--apply-profile]", examples: "statera --db app.sqlite module upload cartridges/services-trades/manifest.toml", safety: "admin", http_equivalent: "POST /api/v3/modules/cartridges/upload" },
    CliCommandMeta { group: "module", route: "statera module install-url", summary: "Fetch over HTTPS, validate & install a signed extension manifest.toml from GitHub", args: "<https://...> [--company 1] [--apply-profile]", examples: "statera --db app.sqlite module install-url https://github.com/<org>/<repo>/blob/main/cartridges/<slug>/manifest.toml", safety: "admin", http_equivalent: "POST /api/v3/modules/cartridges/install-url" },
    CliCommandMeta { group: "cartridges", route: "statera cartridges registry", summary: "Search all 50 signed extension packs across Hospitality, Nonprofit, Research Labs, Agency, Commerce & Operations", args: "[--query <q>] [--url <https://...>]", examples: "statera cartridges registry --query sci", safety: "read", http_equivalent: "GET /api/v3/modules/registry?q=" },
    CliCommandMeta { group: "cartridges", route: "statera cartridges verify", summary: "Verify cryptographic release signatures on all extension packs in a directory", args: "[--dir cartridges]", examples: "statera cartridges verify --dir cartridges", safety: "read", http_equivalent: "" },
    CliCommandMeta { group: "workflow", route: "statera workflow list|init|load-dir|install", summary: "Manage declarative *.toml automation workflows (bounded & reversible)", args: "<subcommand> [args]", examples: "statera --db app.sqlite workflow load-dir cartridges/workflows", safety: "commit_gated", http_equivalent: "GET/POST /api/v3/omarchy/workflows" },
    CliCommandMeta { group: "intake", route: "statera intake scan|list|commit", summary: "Scan raw folders (PDF/OCR/EML/CSV), stage into confidence-gated intake queue & commit cleanly", args: "<scan|list|commit> [--company 1] [--dir <path>] [--stage]", examples: "statera --db app.sqlite intake scan --company 1 --dir ./raw-invoices --stage", safety: "commit_gated", http_equivalent: "GET/POST /api/v3/intake/*" },
];

pub const HTTP_SURFACE_CATALOG: &[HttpSurfaceMeta] = &[
    HttpSurfaceMeta { module_id: "core-ledger", method: "GET", path: "/llms.txt", summary: "Public AI-native discovery pointer", safety: "read" },
    HttpSurfaceMeta { module_id: "core-ledger", method: "GET", path: "/api/v1/agent/manifest.json", summary: "Live company-filtered capability, route, model & x_* schema manifest", safety: "read" },
    HttpSurfaceMeta { module_id: "core-ledger", method: "POST", path: "/api/v3/mcp", summary: "Remote JSON-RPC 2.0 MCP endpoint (tools + resources, role & spend-cap bounded)", safety: "commit_gated" },
    HttpSurfaceMeta { module_id: "core-ledger", method: "GET", path: "/api/v3/agent/doctor", summary: "Live ground-truth sensor & open agent_notes", safety: "read" },
    HttpSurfaceMeta { module_id: "core-ledger", method: "GET|POST", path: "/api/v3/agent/notes", summary: "Read or append owner/agent operational notes", safety: "commit_gated" },
    HttpSurfaceMeta { module_id: "core-ledger", method: "POST", path: "/json/2/{model}/{search_read|read_group|create|write|unlink}", summary: "Universal JSON-2 query, aggregation & mutation API across core + x_* models", safety: "commit_gated" },
    HttpSurfaceMeta { module_id: "core-ledger", method: "POST", path: "/api/v3/accounts/chart-preset", summary: "Switch active entity chart of accounts (SKR03/SKR04/SKR42/Drittmittel)", safety: "admin" },
    HttpSurfaceMeta { module_id: "core-ledger", method: "POST", path: "/api/v2/bank/import-camt", summary: "Idempotent ISO 20022 CAMT.053 XML bank statement import & auto-reconciliation", safety: "commit_gated" },
    HttpSurfaceMeta { module_id: "core-ledger", method: "POST", path: "/api/v2/bank/import-csv", summary: "Idempotent German bank CSV statement import (Sparkasse, Volksbank/VR, N26, generic)", safety: "commit_gated" },
    HttpSurfaceMeta { module_id: "core-ledger", method: "POST", path: "/api/v3/accounting/einvoice-import", summary: "1-click XRechnung 3.0 / ZUGFeRD 2.x E-Rechnung archive & draft vendor bill creation", safety: "commit_gated" },
    HttpSurfaceMeta { module_id: "core-ledger", method: "GET|POST", path: "/api/v3/accounting/orders/{id}/{mahnung|mahnungen}", summary: "Monotonic 3-stage German DIN 5008 Mahnung PDF, § 288 BGB interest GL posting & safe draft", safety: "commit_gated" },
    HttpSurfaceMeta { module_id: "core-ledger", method: "GET|POST", path: "/api/v3/company/branding", summary: "Organization accent color, SVG/PNG logo & setup status (plus public GET /api/v2/public/branding)", safety: "admin" },
    HttpSurfaceMeta { module_id: "core-ledger", method: "POST", path: "/api/v3/ai/generative-ui{/stream|/saved|/saved/{id}/cartridge.toml}", summary: "OpenUI Studio live generation, SSE streaming, pinning & shareable TOML mini-app export", safety: "draft" },
    HttpSurfaceMeta { module_id: "core-ledger", method: "GET|POST", path: "/api/v3/xlsx/{export|import}", summary: "Pure-Rust Excel .xlsx multi-sheet financial export & ZIP-bounded workbook import", safety: "commit_gated" },
    HttpSurfaceMeta { module_id: "core-ledger", method: "GET", path: "/api/v3/search", summary: "Role- and module-scoped global workspace search", safety: "read" },
    HttpSurfaceMeta { module_id: "core-ledger", method: "GET", path: "/api/v3/tax/steuerberater-pack.zip", summary: "Download cryptographically signed 6-file Steuerberater Sign-Off Pack", safety: "read" },
    HttpSurfaceMeta { module_id: "core-ledger", method: "GET", path: "/api/v3/modules/registry", summary: "Browse and search all 50 signed extension packs (bundled + GitHub)", safety: "read" },
    HttpSurfaceMeta { module_id: "core-ledger", method: "POST", path: "/api/v3/modules/cartridges/{upload|install-url}", summary: "Upload local .toml or install a signed extension pack over HTTPS", safety: "admin" },
    HttpSurfaceMeta { module_id: "core-ledger", method: "GET|POST|DELETE", path: "/api/v3/modules/cartridges/{slug}/records", summary: "Live CRUD inside any installed custom x_* extension workspace", safety: "commit_gated" },
    HttpSurfaceMeta { module_id: "inbox-crm", method: "GET|POST", path: "/api/v3/calm-mail/*", summary: "Calm Mail Screener, Feed, Paper Trail & omnichannel inbox", safety: "commit_gated" },
    HttpSurfaceMeta { module_id: "inbox-crm", method: "GET|POST", path: "/api/v3/transports/email/*", summary: "Real IMAP/SMTP & Gmail/Microsoft 365 OAuth2 mailbox setup (0600 encrypted vault), live test, auto-sync & batch import", safety: "admin" },
    HttpSurfaceMeta { module_id: "core-ledger", method: "GET|POST", path: "/api/v3/intake/*", summary: "Universal LLM raw-data intake staging queue, entity reassignment & 1-click commit", safety: "commit_gated" },
    HttpSurfaceMeta { module_id: "inbox-crm", method: "POST", path: "/api/v3/ai/assist", summary: "Draft-only BYO-AI assistant (user's own CLI login / Ollama / vault key)", safety: "draft" },
    HttpSurfaceMeta { module_id: "meeting-crm", method: "GET|POST", path: "/api/v3/meetings/*", summary: "Local-first Meeting Intelligence & Promise CRM: Daily Brief, two-way I-Owe/They-Owe ledger, 1-10 scorecards, Ask-Your-Meetings full-text search, Warmest Intro Path & safe recap drafts", safety: "commit_gated" },
    HttpSurfaceMeta { module_id: "workspace-studio", method: "GET|POST", path: "/api/v3/workspace-studio/*", summary: "Workspace Studio baseline, 28 nonprofit tools, steward enrollment, and the privacy-safe member drive guide", safety: "commit_gated" },
    HttpSurfaceMeta { module_id: "decision-inbox", method: "GET|POST", path: "/api/v3/decisions/*", summary: "Formally verified Decision Inbox: Now/Glance/Quiet lanes, safety floors, pre-click consequence gate & inspectable taste rules", safety: "commit_gated" },
    HttpSurfaceMeta { module_id: "prompt-commons", method: "GET|POST", path: "/api/v3/prompts/*", summary: "Opt-In Spare-AI-Credit Mega-Prompt Commons: verbatim prompt queue, T-24h pre-reset auto-distribution, exclusive 6h leases & Decision Inbox bridge", safety: "commit_gated" },
    HttpSurfaceMeta { module_id: "upgrade-consolidation", method: "GET|POST", path: "/api/v3/upgrades/*", summary: "Upgrade Consolidation: volunteer GitHub linking, zero-secret private repo sharing for agents, Admin Decision Inbox review & Proposal -> RC -> Stable train", safety: "commit_gated" },
    HttpSurfaceMeta { module_id: "hospitality-pos", method: "POST", path: "/api/v2/menu/{id}/availability", summary: "Auto-86 sold-out lock & portion countdown (syncs floor + delivery)", safety: "commit_gated" },
    HttpSurfaceMeta { module_id: "hospitality-pos", method: "POST", path: "/api/v2/pos/tables/{id}/void-item", summary: "Immutable GoBD / KassenSichV Storno void audit entry", safety: "commit_gated" },
    HttpSurfaceMeta { module_id: "hospitality-pos", method: "GET|POST", path: "/api/v3/gutschein/* & /api/v3/public/gutschein/*", summary: "Zero-commission online Gutschein shop, branded vector-QR voucher PDFs & multi-company storefront (?company=<id>)", safety: "commit_gated" },
    HttpSurfaceMeta { module_id: "reservations-host", method: "POST", path: "/api/v3/reservations/external-sync", summary: "Idempotent external table-booking webhook sync (Reserve-with-Google & partners)", safety: "commit_gated" },
    HttpSurfaceMeta { module_id: "reservations-host", method: "POST", path: "/api/v3/reservations/import-csv", summary: "Bulk-import external booking portal CSV files into dining reservations", safety: "commit_gated" },
    HttpSurfaceMeta { module_id: "delivery-aggregators", method: "GET|POST", path: "/api/v3/delivery/*", summary: "Lieferando, Wolt, Uber Eats & Direct /order webhook & store-pause controls", safety: "commit_gated" },
    HttpSurfaceMeta { module_id: "banquet-events", method: "GET|POST", path: "/api/v2/banquet/*", summary: "Multi-venue hall Gantt, cross-entity overlap guard, 3-mode DIN 5008 quote PDF & BEO", safety: "commit_gated" },
    HttpSurfaceMeta { module_id: "omarchy-workflows", method: "GET|POST", path: "/api/v3/omarchy/workflows/*", summary: "Declarative *.toml workflows: dry-run sandbox, toggle & GitHub raw-URL import", safety: "commit_gated" },
    HttpSurfaceMeta { module_id: "voice-blackbox", method: "GET|POST|PATCH", path: "/api/v3/blackbox/*", summary: "Opt-in RAM-only ±1h diagnostic ring log & 30s pre/post 480p@10fps voice issue/feature captures", safety: "commit_gated" },
    HttpSurfaceMeta { module_id: "reputation-reach", method: "GET|POST", path: "/api/v3/reputation/*", summary: "Adaptive aspect-level sentiment radar (Google Maps/TripAdvisor/Delivery/Web) & agent-scraped consolidated Web Presence Reach hub", safety: "commit_gated" },
    HttpSurfaceMeta { module_id: "social-autopilot", method: "GET|POST", path: "/api/v3/social-autopilot/*", summary: "Social publishing studio (hash-locked approval, 48h staleness, outbound bridge) + comment->sentiment sync & 9-field complaint register", safety: "commit_gated" },
    HttpSurfaceMeta { module_id: "venue-edge-ops", method: "GET|POST", path: "/api/v3/edge/*", summary: "DSGVO-enforced local-only CCTV + Frigate 0.17 alert toggles/legal holds & unified multi-site/campus Wi-Fi RF/QoS/eduroam tuning dashboard", safety: "commit_gated" },
    HttpSurfaceMeta { module_id: "science-lab-ops", method: "GET|POST", path: "/api/v3/science/*", summary: "Science & University Lab OS: immutable SHA3-256 ELN, safety-gated bookings, German GefStoffV Gefahrstoffkataster CSV, Cryo LIMS, .czi/.lif/.nd2/.ome.zarr/.h5 FAIR auto-sorting (10y DFG lock) & extensible x_sci.* lab add-on hooks", safety: "commit_gated" },
    HttpSurfaceMeta { module_id: "core-ledger", method: "GET|PUT|DELETE", path: "/api/v3/ui/surfaces/{route}", summary: "Cross-device synced draggable Bento layouts & closed-catalog Adaptive Surface specs", safety: "commit_gated" },
    HttpSurfaceMeta { module_id: "core-ledger", method: "GET", path: "/api/v3/sync/status", summary: "Live multi-computer LAN/SSE sync status, connected peers in RAM & QR onboarding URLs", safety: "read" },
    HttpSurfaceMeta { module_id: "team-hr-de", method: "GET|POST", path: "/api/v2/team/*", summary: "Shift roster, ArbZG/MiLoG/Minijob compliance & DATEV LODAS export", safety: "commit_gated" },
    HttpSurfaceMeta { module_id: "ngo-funds-grants", method: "GET|POST", path: "/api/v3/ngo/*", summary: "Complete Nonprofit OS: SKR42 donations, grants + GL, ZPP courses, chapters, Ad Grants & board reports", safety: "commit_gated" },
    HttpSurfaceMeta { module_id: "ngo-funds-grants", method: "GET", path: "/api/v3/ngo/donations/{id}/receipt.pdf", summary: "Render DIN 5008 German § 10b EStG Zuwendungsbestaetigung PDF", safety: "read" },
    HttpSurfaceMeta { module_id: "ngo-courses-zpp", method: "GET", path: "/api/v3/ngo/enrollments/{id}/zpp.pdf", summary: "Render DIN 5008 German § 20 SGB V ZPP prevention course certificate PDF", safety: "read" },
    HttpSurfaceMeta { module_id: "core-ledger", method: "GET|POST", path: "/api/v3/ota/*", summary: "Signed OTA policy, fleet nodes, monotonic anti-rollback gate evaluation, staging & A/B rollback", safety: "commit_gated" },
    HttpSurfaceMeta { module_id: "team-hr-de", method: "GET|POST", path: "/api/v3/staff/*", summary: "Granular employee & temporary/contractor access leases (Sweeper/Cleaner, Technician, Lab Tech, TempWorker) with auto-expiry", safety: "commit_gated" },
    HttpSurfaceMeta { module_id: "team-hr-de", method: "GET|POST", path: "/api/v3/diagnostics/*", summary: "Default-OFF break-glass diagnostic grants, zero-video/zero-secret/zero-PII probes, external outage log & facility turnaround tasks", safety: "commit_gated" },
];

pub const EMBEDDED_REFERENCE_NOTES: &[(&str, &str, &str)] = &[
    ("01-architecture-rings.md", "Architecture & Crate Map", include_str!("../../../.statera/notes/01-architecture-rings.md")),
    ("02-add-bank-or-service.md", "Adding Banks & Services", include_str!("../../../.statera/notes/02-add-bank-or-service.md")),
    ("03-debug-and-fix-playbook.md", "Debug & Fix Playbook", include_str!("../../../.statera/notes/03-debug-and-fix-playbook.md")),
    ("04-invariants-and-facts.md", "Invariants & Ground-Truth Checks", include_str!("../../../.statera/notes/04-invariants-and-facts.md")),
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
    "reservations.booking",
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
pub fn render_llms_txt(version: &str, lean_theorems: usize, verified_specs: usize) -> String {
    format!(
        "# Statera v{version} — Agent-Native, Formally Verified ERP & Organization OS\n\
         \n\
         > Modular single-binary architecture · {lean_theorems} formally verified safety proofs ({verified_specs} synthesized spec kernels) · end-to-end signed audit chains & modern encrypted HTTPS.\n\
         \n\
         ## Live Agent Entrypoints (Claude Code, Antigravity, Cursor, Grok, Codex, OpenCode)\n\
         - **Complete Architecture & Build Contract (READ FIRST!):** `GET /agent-build-guide.md` (Rust-only backend, formal proofs, extension packs, Organic Calm UI, private GitHub sharing & Admin approval rules)\n\
         - Remote JSON-RPC 2.0 MCP Server (89 live tools + 13 `statera://` skills & sensors): `POST /api/v3/mcp` (`Authorization: Bearer <token>`)\n\
         - Live Company Capability Manifest (enabled modules, routes, models, `x_*` schemas): `GET /api/v1/agent/manifest.json`\n\
         - Optional Plugin Store Registry (50 signed extension packs): `GET /api/v3/modules/registry`\n\
         - Ground-Truth Health & Open Agent Notes: `GET /api/v3/agent/doctor`\n\
         - Universal Query/Aggregation API: `POST /json/2/{{model}}/{{search_read|read_group|create|write|unlink}}`\n\
         \n\
         ## Build, Modify & Push Upgrades via Private GitHub Repos (Zero Secrets Shared)\n\
         1. Link contributor GitHub handle once: `statera upgrades link-github --server <url> --handle <github>` (or MCP `statera_upgrades_link_github`)\n\
         2. Scaffold an extension plugin or declarative workflow: `statera agent make cartridge --slug <name>` or `statera agent make workflow --slug <name>`\n\
         3. Share your private GitHub repo read-only with the org reviewer: `gh api -X PUT repos/<owner>/<repo>/collaborators/<reviewer> -f permission=pull`\n\
         4. Push upgrade linked to any project card: `statera upgrades propose --server <url> --project-task-id <id> --title \"...\" --summary \"...\" --repo-url https://github.com/<owner>/<repo> --visibility private_collaborator` (or MCP `statera_upgrades_propose`)\n\
         5. Admins review in Decision Inbox & promote through verified Consolidation (`proposal -> rc -> stable`) + monotonic migrations.\n\
         \n\
         ## Spare AI Credits (AI Commons — Verbatim Mega-Prompts)\n\
         - List / submit / run T-24h reset-window distribution: `statera prompts list|submit|donor-set|distribute|claim|complete --server <url>` (or MCP `statera_prompts_*`)\n\
         \n\
         ## Local CLI (Single Portable Binary — Zero Bloat)\n\
         - `statera commands --json` — complete machine-readable CLI catalog\n\
         - `statera agent skills-link` — symlink embedded runtime skills into Claude, Antigravity, Codex, Cursor, OpenCode & Pi\n\
         - `statera agent mcp-config --url <url>` — ready-to-paste MCP client JSON\n\
         - `statera --db <path> doctor` — live ground-truth sensor & open agent notes\n\
         - `statera --db <path> mcp` — stdio MCP server\n\
         \n\
         ## Safety Envelope\n\
         - Core ledger, audit, SSO, and consolidation invariants are formally verified; custom extensions live cleanly in isolated extension packs (`x_*` cartridges, `.toml` workflows, or `/auth/forward` mini-apps).\n\
         - Zero passwords, cookies, or master OAuth tokens are ever collected for GitHub or AI subscriptions.\n"
    )
}

/// Complete, authoritative agent build guide served at `GET /agent-build-guide.md`
/// and MCP resource `statera://skills/agent-build-guide`.
#[must_use]
pub fn render_agent_build_guide(version: &str, lean_theorems: usize) -> String {
    format!(
        "# How to Build & Contribute Upgrades for Statera v{version}\n\
         \n\
         Welcome, AI Agent! Follow these engineering rules strictly so your contributor's upgrade passes CI, formal verification, visual checks, and Admin consolidation on the very first review.\n\
         \n\
         ## 1. Architecture & Language Rules (Non-Negotiable)\n\
         - **Core & Backend = Pure Rust ONLY (Edition 2024, `#![forbid(unsafe_code)]`, `cargo clippy --workspace --all-targets -- -D warnings`).**\n\
           Do NOT introduce Python, Node.js, Go, PHP, Ruby, or Docker sidecars for core features. Everything compiles into ONE portable Rust binary + ONE embedded database file + encrypted backups.\n\
         - **Formal Safety = Machine-Checked Proofs (`proof/`, {lean_theorems} verified theorems, zero unproven axioms).**\n\
           Any new access control, routing gate, money/quota invariant, or release transition MUST include a matching formal specification, 1-to-1 Rust kernel, and differential oracle vector.\n\
         - **Frontend = React 19 + TypeScript strict (`tsc -b && vite build`) + Organic Calm CSS tokens.**\n\
           Use `<div className=\"skeleton\" />` (never spinners or 'Loading...'), real `<label>` elements on every input, zero nested `.card` inside `.card`, zero visual slop, and 4-locale i18n parity (`en`, `de`, `hi`, `ar`).\n\
         - **File Size Discipline:** Keep every `.rs`, `.ts`, and `.tsx` file strictly `<= 500` lines.\n\
         - **Zero Secrets:** Never ask for, store, commit, or transmit passwords, cookies, API keys, or broad GitHub OAuth tokens.\n\
         \n\
         ## 2. Choose the Lightest Extension Layer First\n\
         1. **Declarative Extension Pack (`.toml` manifest — Preferred!):** Adds custom `x_*` models, forms, and views with ZERO Rust recompile. Scaffold via `statera agent make cartridge --slug <name>`.\n\
         2. **Declarative Workflow (`.toml`):** Event-driven automations with formal safety bounds. Scaffold via `statera agent make workflow --slug <name>`.\n\
         3. **Standalone Mini-App behind `/auth/forward`:** Static HTML/JS or small app automatically protected by your organization's SSO domain.\n\
         4. **Built-In Rust Module / Core PR:** Use only when native database tables, formal theorems, REST endpoints, MCP tools, and CLI subcommands are genuinely required.\n\
         \n\
         ## 3. Private GitHub Repo Workflow & Admin Approval Gate\n\
         1. Link the contributor's GitHub username once (zero tokens stored):\n\
            `statera upgrades link-github --server <hub-url> --token \"$STATERA_TOKEN\" --handle <github> --visibility private_collaborator`\n\
         2. Build and test in the contributor's **private GitHub repo** (or your organization's self-hosted Git instance configured in `GET /api/v3/upgrades/overview`).\n\
         3. Grant **read-only** review access to the org reviewer handle listed in `GET /api/v3/upgrades/overview`:\n\
            `gh api -X PUT repos/<owner>/<repo>/collaborators/<reviewer> -f permission=pull`\n\
         4. Push the upgrade proposal (optionally linked to a project card `--project-task-id <id>`, choosing `--share-scope merge_request` or `--share-scope share_with_volunteers`):\n\
            `statera upgrades propose --server <hub-url> --token \"$STATERA_TOKEN\" --project-task-id <id> --title \"...\" --summary \"...\" --repo-url https://github.com/<owner>/<repo> --visibility private_collaborator --share-scope merge_request`\n\
         5. **Admin Approval Gate:** Workspace Admins review private-repo sharing requests and merge proposals in **Decision Inbox** & **Upgrades**, then consolidate via the verified release train (`Proposal -> RC -> Stable`) and strictly monotonic migrations.\n\
         6. Check active **Feature Polls** (`GET /api/v3/upgrades/overview` -> `polls`) so your build aligns with what members voted to approve next!\n"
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
