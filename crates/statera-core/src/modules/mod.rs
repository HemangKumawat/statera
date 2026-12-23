//! DHH Majestic Monolith + Omarchy Modularity: Ring 0 / Ring 1 / Ring 2 Module Catalog.
//!
//! - **Ring 0 (Core Spine):** Immutable, Lean-proved trust & double-entry foundation. Always enabled.
//! - **Ring 1 (First-Party Toggleable Modules):** Shipped inside the single binary, toggled cleanly per
//!   company without database corruption, runtime monkey-patching, or microservices overhead.
//! - **Ring 2 (Installable Signed Cartridges):** `ML-DSA-65`-verified extension packs (custom objects,
//!   views, workflows, fuel-metered WASM) that can be installed or cleanly removed at any time.

mod profiles;

pub use profiles::{
    BUILTIN_CARTRIDGES, BuiltinCartridgeSpec, VERTICAL_PROFILES, VerticalProfileSpec,
    route_labels_for_profile,
};

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ModuleRing {
    Ring0Core,
    Ring1FirstParty,
    Ring2Cartridge,
}

#[derive(Debug, Clone, Serialize)]
pub struct ModuleSpec {
    pub id: &'static str,
    pub name: &'static str,
    pub ring: ModuleRing,
    pub category: &'static str,
    pub summary: &'static str,
    pub routes: &'static [&'static str],
    pub depends_on: &'static [&'static str],
    pub default_enabled: bool,
}

pub const MODULE_CATALOG: &[ModuleSpec] = &[
    ModuleSpec {
        id: "core-ledger",
        name: "Core Ledger, Auth & GoBD Vault",
        ring: ModuleRing::Ring0Core,
        category: "Core Spine",
        summary: "Passkey authentication, role-based access, SKR03/04 double-entry accounting, Bank CAMT.053/SEPA, GoBD vault & tamper-evident audit trail.",
        routes: &["overview", "accounting", "documents", "apps", "trust"],
        depends_on: &[],
        default_enabled: true,
    },
    ModuleSpec {
        id: "inbox-crm",
        name: "Omnichannel Inbox, Deals & E-Sign",
        ring: ModuleRing::Ring1FirstParty,
        category: "Sales & Comms",
        summary: "Unified WhatsApp/Email/SMS/GBP inbox, Kanban pipeline, handwritten E-Sign with signed audit PDF certificate.",
        routes: &["inbox", "contacts", "pipeline", "sign"],
        depends_on: &["core-ledger"],
        default_enabled: true,
    },
    ModuleSpec {
        id: "support-desk",
        name: "AI Support Desk, Widget & Portal",
        ring: ModuleRing::Ring1FirstParty,
        category: "Sales & Comms",
        summary: "1-line iframe website widget (/w.js), local full-text + live-data KB, 6-digit email OTP gate, Agent Assist, custom-domain portal & resolution metrics.",
        routes: &["support"],
        depends_on: &["inbox-crm"],
        default_enabled: false,
    },
    ModuleSpec {
        id: "meeting-crm",
        name: "Meeting Intelligence & Promise CRM",
        ring: ModuleRing::Ring1FirstParty,
        category: "Sales & Comms",
        summary: "Local-first call transcripts (Wispr Flow/VTT/SRT/MCP), two-way I-Owe/They-Owe promise ledger, 1-10 call scorecards, Daily Brief, Ask-Your-Meetings search, Warmest Intro Path & safe recap drafts with private meeting isolation.",
        routes: &["meetings"],
        depends_on: &["inbox-crm"],
        default_enabled: false,
    },
    ModuleSpec {
        id: "growth-automation",
        name: "Growth Workflows, Campaigns & AI KB",
        ring: ModuleRing::Ring1FirstParty,
        category: "Marketing & Agency",
        summary: "Automated workflow engine, DSGVO campaigns, hosted forms, Trigger Links, True Cash ROAS/CAPI, lightweight LiveChat, SIP/IVR & local AI knowledge base.",
        routes: &["marketing"],
        depends_on: &["inbox-crm"],
        default_enabled: false,
    },
    ModuleSpec {
        id: "hospitality-pos",
        name: "Restaurant POS, Floor Plan & KDS",
        ring: ModuleRing::Ring1FirstParty,
        category: "Hospitality & Retail",
        summary: "Floor plan, live headcount, per-person dishes, KDS Hold/Fire, Auto-86 sold-out lock, GoBD Storno audit & BSI TSE.",
        routes: &["pos"],
        depends_on: &["core-ledger"],
        default_enabled: false,
    },
    ModuleSpec {
        id: "reservations-host",
        name: "Table Reservations & Host Desk",
        ring: ModuleRing::Ring1FirstParty,
        category: "Hospitality & Retail",
        summary: "Zero-commission /book & /reserve.js widget, service pacing shifts, 2-table combinations, waitlist auto-fill & verified dining reviews.",
        routes: &["pos"],
        depends_on: &["core-ledger"],
        default_enabled: false,
    },
    ModuleSpec {
        id: "delivery-aggregators",
        name: "Delivery Apps (Lieferando · Wolt · Uber · Direct €0)",
        ring: ModuleRing::Ring1FirstParty,
        category: "Hospitality & Retail",
        summary: "Direct Lieferando, Wolt, Uber Eats, Foodora, DISH, Glovo, Bolt, Deliveroo & DoorDash webhooks, Auto-86 sync & zero-commission Direct /order.",
        routes: &["pos"],
        depends_on: &["hospitality-pos"],
        default_enabled: false,
    },
    ModuleSpec {
        id: "omarchy-workflows",
        name: "Custom Workflows & Automation Recipes (*.toml)",
        ring: ModuleRing::Ring1FirstParty,
        category: "Extensibility & Automation",
        summary: "Declarative TOML user workflows on top of Statera: forkable recipes, dry-run sandbox, GitHub import & verified safety guards.",
        routes: &[],
        depends_on: &["core-ledger"],
        default_enabled: false,
    },
    ModuleSpec {
        id: "voice-blackbox",
        name: "Voice Feedback & RAM Diagnostic Recorder (60s + ±1h)",
        ring: ModuleRing::Ring1FirstParty,
        category: "Extensibility & Automation",
        summary: "Opt-in voice mic with RAM-only 30s pre/post 480p@10fps app capture & ±1h diagnostic ring log (zero SSD wear while idling) for instant bug/feature capture.",
        routes: &[],
        depends_on: &["core-ledger"],
        default_enabled: false,
    },
    ModuleSpec {
        id: "reputation-reach",
        name: "Sentiment Radar & Consolidated Web Presence Reach",
        ring: ModuleRing::Ring1FirstParty,
        category: "Marketing & Agency",
        summary: "Adaptive aspect-level sentiment tracking across Google Maps, TripAdvisor, Booking & Delivery platforms plus consolidated event pages, listings & 30d reach hub.",
        routes: &["marketing"],
        depends_on: &["core-ledger"],
        default_enabled: false,
    },
    ModuleSpec {
        id: "social-autopilot",
        name: "Social Autopilot & Comment Sentiment Sync",
        ring: ModuleRing::Ring1FirstParty,
        category: "Marketing & Agency",
        summary: "Multi-channel scheduler (IG/FB/GBP/X/TikTok/YT) + optional external bridge, content-hash approval lock, 48h staleness alert, 9-field complaint register & direct sentiment/reach sync.",
        routes: &["marketing"],
        depends_on: &["core-ledger"],
        default_enabled: false,
    },
    ModuleSpec {
        id: "venue-edge-ops",
        name: "Edge Ops: CCTV, Wi-Fi, Remote Desk (4K 240Hz HDR10) & IP-KVM",
        ring: ModuleRing::Ring1FirstParty,
        category: "Infrastructure & Edge Ops",
        summary: "DSGVO local CCTV, multi-site Wi-Fi tuning, plus vendor-neutral Remote Desk (Apollo/Sunshine/Wolf/Selkies 4K 240Hz HDR10 4:4:4 AV1, RustDesk) & hardware IP-KVM (JetKVM/PiKVM/NanoKVM/UniFi/Redfish).",
        routes: &["edge"],
        depends_on: &["core-ledger"],
        default_enabled: false,
    },
    ModuleSpec {
        id: "science-lab-ops",
        name: "Science & University Research Lab OS (ELN · LIMS · FAIR Auto-Sort)",
        ring: ModuleRing::Ring1FirstParty,
        category: "Science & Research Labs",
        summary: "Immutable SHA3-256 ELN, safety-gated instrument booking & Drittmittel billing, German GefStoffV § 6 Abs. 12 Gefahrstoffkataster + TRGS 510 guard, Cryo LIMS, .czi/.lif/.nd2/.ome.zarr/.h5 auto-sorting (10y DFG lock) & extensible lab add-on hooks.",
        routes: &["science"],
        depends_on: &["core-ledger"],
        default_enabled: false,
    },
    ModuleSpec {
        id: "banquet-events",
        name: "Banquet Halls, Signage & 0%-Fee Tickets",
        ring: ModuleRing::Ring1FirstParty,
        category: "Hospitality & Events",
        summary: "Multi-venue hall Gantt, cross-entity overlap guard, BEO PDF, .ics, Digital Signage TV boards & 0%-fee QR event ticketing.",
        routes: &["banquet"],
        depends_on: &["inbox-crm"],
        default_enabled: false,
    },
    ModuleSpec {
        id: "inventory-mrp",
        name: "Inventory, FIFO/AVCO & Recipes",
        ring: ModuleRing::Ring1FirstParty,
        category: "Supply & Production",
        summary: "GS1-128 warehouse stock, exact FIFO/AVCO valuation aligned to GL 3980, supplier POs, BoM / recipe costing & HACCP logs.",
        routes: &["inventory"],
        depends_on: &["core-ledger"],
        default_enabled: false,
    },
    ModuleSpec {
        id: "projects-field",
        name: "Projects, Field Service & Helpdesk SLA",
        ring: ModuleRing::Ring1FirstParty,
        category: "Delivery & Trades",
        summary: "Project checklists Kanban, event tasks, field service worksheets, helpdesk SLA tickets & recurring subscriptions.",
        routes: &["projects"],
        depends_on: &["core-ledger"],
        default_enabled: false,
    },
    ModuleSpec {
        id: "team-hr-de",
        name: "Team Shifts, ArbZG Timeclock & LODAS",
        ring: ModuleRing::Ring1FirstParty,
        category: "HR & German Payroll",
        summary: "Weekly shift roster, live labor cost %, ArbZG/MiLoG/Minijob compliance guards, leave/eAU block & DATEV LODAS CSV.",
        routes: &["team"],
        depends_on: &["core-ledger"],
        default_enabled: false,
    },
    ModuleSpec {
        id: "compliance-estate",
        name: "Compliance Radar (L1–L14) & Leases",
        ring: ModuleRing::Ring1FirstParty,
        category: "Governance & Legal",
        summary: "Live German L1–L14 compliance audit, Contract AGB trap scanner, Property & Lease register & HGB § 290/311 consolidation.",
        routes: &[],
        depends_on: &["core-ledger"],
        default_enabled: false,
    },
    ModuleSpec {
        id: "agency-multitenant",
        name: "Agency Sub-Accounts & Signed Snapshots",
        ring: ModuleRing::Ring1FirstParty,
        category: "Marketing & Agency",
        summary: "Multi-tenant sub-account orchestration and cryptographically signed vertical snapshot cloning with zero cross-tenant bleed.",
        routes: &[],
        depends_on: &["growth-automation"],
        default_enabled: false,
    },
    ModuleSpec {
        id: "ngo-funds-grants",
        name: "NGO Funds (SKR42), § 10b Receipts, Grants & Stipends",
        ring: ModuleRing::Ring1FirstParty,
        category: "NGO & Nonprofit",
        summary: "SKR42 4-sphere Mittelverwendung, § 10b EStG receipts, public grant pipeline, member course-credit subscriptions & § 3 Nr. 26/26a stipend caps.",
        routes: &["ngo"],
        depends_on: &["core-ledger"],
        default_enabled: false,
    },
    ModuleSpec {
        id: "ngo-courses-zpp",
        name: "NGO Courses, ZPP § 20 SGB V Packets & USC Check-Ins",
        ring: ModuleRing::Ring1FirstParty,
        category: "NGO & Nonprofit",
        summary: "Course progression ladder, primary/fallback teacher rosters, strict § 20 SGB V ZPP reimbursement packets (>=80% attendance + verbatim paid fee) & Urban Sports Club/Wellpass check-ins.",
        routes: &["ngo"],
        depends_on: &["core-ledger"],
        default_enabled: false,
    },
    ModuleSpec {
        id: "ngo-outreach-chapters",
        name: "NGO Chapters, Volunteers & Outreach CRM",
        ring: ModuleRing::Ring1FirstParty,
        category: "NGO & Nonprofit",
        summary: "City/campus chapters, umlaut-aware German contact dedupe, staleness nudges, school/hospital/prison/corporate/club outreach funnels & DSGVO opt-in gating.",
        routes: &["ngo"],
        depends_on: &["inbox-crm"],
        default_enabled: false,
    },
    ModuleSpec {
        id: "ngo-social-syndicator",
        name: "Event Broadcast, Channel Pings, Group Relay & Banner Guard",
        ring: ModuleRing::Ring1FirstParty,
        category: "Growth & Cross-Industry",
        summary: "One-upload bilingual DE/EN event promo fan-out to IG/FB/TikTok/WA channel owners (ready-kit ping), anti-spam local community group relay & stale cover banner watchdog.",
        routes: &["ngo"],
        depends_on: &["inbox-crm"],
        default_enabled: false,
    },
    ModuleSpec {
        id: "ngo-ads-studio",
        name: "Google/Meta Ads Pacing, 14d Learning Guard & Hash-Locked Media Gate",
        ring: ModuleRing::Ring1FirstParty,
        category: "Growth & Cross-Industry",
        summary: "Google Ad Grants ($10k/$40k) & campaign pacing with 14-day learning-phase protection, content-hash-locked human approval & cost-cap gate before export, plus native EN/DE copy banks.",
        routes: &["ngo"],
        depends_on: &["core-ledger"],
        default_enabled: false,
    },
    ModuleSpec {
        id: "ngo-watch-knowledge",
        name: "Verified Quote Gate, AEO Safety, Anti-Spam Watch & Field-Device Watchdog",
        ring: ModuleRing::Ring1FirstParty,
        category: "Growth & Cross-Industry",
        summary: "Deterministic verified quote/fact gate, AEO clinical/helpline routing, anti-spam press/sentiment digest (<=1 brief/day, >=6h urgent cooldown), 3-lens legal queue, field-device outage watchdog & lineage-pinned reports.",
        routes: &["ngo"],
        depends_on: &["core-ledger"],
        default_enabled: false,
    },
    ModuleSpec {
        id: "statera-forge",
        name: "Statera Forge (Maintainer Control Plane)",
        ring: ModuleRing::Ring1FirstParty,
        category: "Platform Engineering & Governance",
        summary: "Opt-in control plane for Statera maintainers: module & bank-driver version matrix, Regulatory & CVE security radar, feedback-to-roadmap intake & canary-gated rollouts.",
        routes: &["forge"],
        depends_on: &["core-ledger"],
        default_enabled: false,
    },
    ModuleSpec {
        id: "workspace-studio",
        name: "Workspace Studio & Org Tools",
        ring: ModuleRing::Ring1FirstParty,
        category: "Community & Governance",
        summary: "Organization 6-pillar best-practice baseline, 28 nonprofit and self-hosted org tools, steward enrollment, and the privacy-safe member drive guide.",
        routes: &["workspace"],
        depends_on: &["core-ledger"],
        default_enabled: false,
    },
    ModuleSpec {
        id: "decision-inbox",
        name: "Decision Inbox & Attention Filter",
        ring: ModuleRing::Ring1FirstParty,
        category: "Communications & CRM",
        summary: "Universal Decision Inbox for humans and AI assistants: Now/Glance/Quiet lanes, non-delegatable safety floors (SEPA, privilege, governance, GDPR Art. 9), pre-click consequence strip, and per-person inspectable rules.",
        routes: &["decisions"],
        depends_on: &["core-ledger"],
        default_enabled: false,
    },
    ModuleSpec {
        id: "prompt-commons",
        name: "AI Commons & Spare-Credit Prompt Queue",
        ring: ModuleRing::Ring1FirstParty,
        category: "Community & Governance",
        summary: "Zero-credential-sharing Mega-Prompt queue where opt-in members with spare AI allowance receive auto-distributed heavy requests 24h before their quota reset, with full CLI and MCP automation.",
        routes: &["prompts"],
        depends_on: &["core-ledger"],
        default_enabled: false,
    },
    ModuleSpec {
        id: "upgrade-consolidation",
        name: "Upgrades & Release Consolidation",
        ring: ModuleRing::Ring1FirstParty,
        category: "Community & Governance",
        summary: "Community GitHub-linked upgrade proposals with zero-secret private repo sharing, Admin Decision Inbox review, Proposal -> RC -> Stable release train, feature polls, and monotonic timestamped migrations.",
        routes: &["upgrades"],
        depends_on: &["core-ledger"],
        default_enabled: false,
    },
];

pub fn find_module(id: &str) -> Option<&'static ModuleSpec> {
    MODULE_CATALOG.iter().find(|m| m.id == id)
}

pub fn find_profile(slug: &str) -> Option<&'static VerticalProfileSpec> {
    VERTICAL_PROFILES.iter().find(|p| p.slug == slug)
}

pub fn find_builtin_cartridge(slug: &str) -> Option<&'static BuiltinCartridgeSpec> {
    BUILTIN_CARTRIDGES.iter().find(|c| c.slug == slug)
}

/// Validate whether disabling `target_id` is safe given `currently_enabled`.
/// Returns `Err(reason)` if `target_id` is Ring-0 Core or if another enabled module depends on it.
pub fn validate_disable_module(
    target_id: &str,
    currently_enabled: &[String],
) -> Result<(), String> {
    let Some(spec) = find_module(target_id) else {
        return Err(format!("Unknown module '{target_id}'"));
    };
    if spec.ring == ModuleRing::Ring0Core {
        return Err(format!("Cannot disable core spine module '{target_id}'"));
    }
    let dependents: Vec<&str> = MODULE_CATALOG
        .iter()
        .filter(|m| {
            m.id != target_id
                && currently_enabled.iter().any(|e| e == m.id)
                && m.depends_on.contains(&target_id)
        })
        .map(|m| m.id)
        .collect();
    if !dependents.is_empty() {
        return Err(format!(
            "Cannot disable '{target_id}' while dependent module(s) are enabled: {}",
            dependents.join(", ")
        ));
    }
    Ok(())
}

/// Compute transitive dependency closure needed to enable `target_id`.
pub fn required_dependencies(target_id: &str) -> Result<Vec<&'static str>, String> {
    let Some(spec) = find_module(target_id) else {
        return Err(format!("Unknown module '{target_id}'"));
    };
    let mut out = Vec::new();
    let mut stack = vec![spec];
    while let Some(cur) = stack.pop() {
        if !out.contains(&cur.id) {
            out.push(cur.id);
        }
        for dep in cur.depends_on {
            if let Some(dspec) = find_module(dep)
                && !out.contains(&dspec.id)
            {
                stack.push(dspec);
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ring0_cannot_be_disabled_and_dependency_dag_holds() {
        let all: Vec<String> = MODULE_CATALOG.iter().map(|m| m.id.to_owned()).collect();
        assert!(validate_disable_module("core-ledger", &all).is_err());
        assert!(validate_disable_module("inbox-crm", &all).is_err());
        assert!(validate_disable_module("reputation-reach", &all).is_ok());
        assert!(validate_disable_module("social-autopilot", &all).is_ok());
        assert!(validate_disable_module("venue-edge-ops", &all).is_ok());
        assert!(validate_disable_module("agency-multitenant", &all).is_ok());

        let deps = required_dependencies("social-autopilot").expect("deps");
        assert!(deps.contains(&"core-ledger"));
        assert!(find_profile("community-chapter-de").is_some());
        assert!(find_profile("hospitality-starter").is_some());
        let defaults: Vec<&str> = MODULE_CATALOG.iter().filter(|m| m.default_enabled).map(|m| m.id).collect();
        assert_eq!(defaults, vec!["core-ledger", "inbox-crm"]);
    }
}
