//! DHH Majestic Monolith + Omarchy Modularity: Ring 0 / Ring 1 / Ring 2 Module Catalog.
//!
//! - **Ring 0 (Core Spine):** Immutable, Lean-proved trust & double-entry foundation. Always enabled.
//! - **Ring 1 (First-Party Toggleable Modules):** Shipped inside the single binary, toggled cleanly per
//!   company without database corruption, runtime monkey-patching, or microservices overhead.
//! - **Ring 2 (Installable Signed Cartridges):** `ML-DSA-65`-verified extension packs (custom objects,
//!   views, workflows, fuel-metered WASM) that can be installed or cleanly removed at any time.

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

#[derive(Debug, Clone, Serialize)]
pub struct VerticalProfileSpec {
    pub slug: &'static str,
    pub name: &'static str,
    pub summary: &'static str,
    pub default_chart_preset: &'static str,
    pub enabled_modules: &'static [&'static str],
    pub recommended_cartridges: &'static [&'static str],
}

#[derive(Debug, Clone, Serialize)]
pub struct BuiltinCartridgeSpec {
    pub slug: &'static str,
    pub name: &'static str,
    pub version: &'static str,
    pub summary: &'static str,
    pub provides_model: &'static str,
    pub required_module: &'static str,
}

pub const MODULE_CATALOG: &[ModuleSpec] = &[
    ModuleSpec {
        id: "core-ledger",
        name: "Core Ledger, Auth & GoBD Vault",
        ring: ModuleRing::Ring0Core,
        category: "Core Spine",
        summary: "Argon2id/WebAuthn, Cedar RBAC, SKR03/04 Double-Entry GL, Bank CAMT.053/SEPA, GoBD Vault, Contacts Spine, ML-DSA-65 Audit.",
        routes: &["overview", "accounting", "documents", "contacts", "trust"],
        depends_on: &[],
        default_enabled: true,
    },
    ModuleSpec {
        id: "inbox-crm",
        name: "Omnichannel Inbox, Deals & E-Sign",
        ring: ModuleRing::Ring1FirstParty,
        category: "Sales & Comms",
        summary: "Unified WhatsApp/Email/SMS/GBP inbox, Kanban sales pipeline, handwritten E-Sign with ML-DSA-65 PDF certificate.",
        routes: &["inbox", "pipeline", "sign"],
        depends_on: &["core-ledger"],
        default_enabled: true,
    },
    ModuleSpec {
        id: "support-desk",
        name: "AI Support Desk, Widget & Portal",
        ring: ModuleRing::Ring1FirstParty,
        category: "Sales & Comms",
        summary: "1-line iframe website widget (/w.js), SQLite FTS5 + live-data KB, 6-digit OTP booking/order gate, Agent Assist, custom-domain portal & $0/resolution metrics.",
        routes: &["support"],
        depends_on: &["inbox-crm"],
        default_enabled: true,
    },
    ModuleSpec {
        id: "growth-automation",
        name: "Growth Workflows, Campaigns & AI KB",
        ring: ModuleRing::Ring1FirstParty,
        category: "Marketing & Agency",
        summary: "58/77 GHL workflow engine, DSGVO campaigns, hosted forms, Trigger Links, True Cash ROAS/CAPI, 1.7 KB LiveChat, SIP/IVR, FTS5 AI KB.",
        routes: &["marketing"],
        depends_on: &["inbox-crm"],
        default_enabled: true,
    },
    ModuleSpec {
        id: "hospitality-pos",
        name: "Restaurant POS, Floor Plan & KDS",
        ring: ModuleRing::Ring1FirstParty,
        category: "Hospitality & Retail",
        summary: "Floor plan, live headcount, per-person dishes, KDS Hold/Fire, Auto-86 sold-out lock, GoBD Storno audit & BSI TSE.",
        routes: &["pos"],
        depends_on: &["core-ledger"],
        default_enabled: true,
    },
    ModuleSpec {
        id: "reservations-host",
        name: "Table Reservations & Host Desk (Zenchef)",
        ring: ModuleRing::Ring1FirstParty,
        category: "Hospitality & Retail",
        summary: "Zero-commission /book & /reserve.js widget, service pacing shifts, 2-table combinations, waitlist auto-fill & verified dining reviews.",
        routes: &["pos"],
        depends_on: &["core-ledger"],
        default_enabled: true,
    },
    ModuleSpec {
        id: "delivery-aggregators",
        name: "Delivery Apps (Lieferando · Wolt · Uber · Direct €0)",
        ring: ModuleRing::Ring1FirstParty,
        category: "Hospitality & Retail",
        summary: "Zero-middleware Lieferando, Wolt, Uber Eats, Foodora, DISH, Glovo, Bolt, Deliveroo, DoorDash webhooks, Auto-86 sync & Direct /order.",
        routes: &["pos"],
        depends_on: &["hospitality-pos"],
        default_enabled: true,
    },
    ModuleSpec {
        id: "omarchy-workflows",
        name: "Omarchy Custom Workflows & Overlays (*.toml)",
        ring: ModuleRing::Ring1FirstParty,
        category: "Extensibility & Automation",
        summary: "Declarative Omarchy-style TOML user workflows on top of Statera: forkable recipes, dry-run sandbox, GitHub import & Lean-proved safety guards.",
        routes: &[],
        depends_on: &["core-ledger"],
        default_enabled: true,
    },
    ModuleSpec {
        id: "voice-blackbox",
        name: "Floating Mic & RAM Blackbox Recorder (60s + ±1h)",
        ring: ModuleRing::Ring1FirstParty,
        category: "Extensibility & Automation",
        summary: "Opt-in always-floating voice mic with RAM-only 30s pre/post 480p@10fps app dashcam & ±1h diagnostic ring log (zero SSD wear while idling) for instant bug/feature capture.",
        routes: &[],
        depends_on: &["core-ledger"],
        default_enabled: true,
    },
    ModuleSpec {
        id: "reputation-reach",
        name: "Sentiment Radar & Consolidated Web Presence Reach",
        ring: ModuleRing::Ring1FirstParty,
        category: "Marketing & Agency",
        summary: "Adaptive aspect-level sentiment tracking across Google Maps, TripAdvisor, Zenchef & Delivery apps plus agent-scraped consolidated event pages, listings & 30d reach hub.",
        routes: &["marketing"],
        depends_on: &["core-ledger"],
        default_enabled: true,
    },
    ModuleSpec {
        id: "banquet-events",
        name: "Banquet Halls, Signage & 0%-Fee Tickets",
        ring: ModuleRing::Ring1FirstParty,
        category: "Hospitality & Events",
        summary: "Multi-venue hall Gantt, cross-entity overlap guard, BEO PDF, .ics, Digital Signage TV boards, 0%-fee QR event ticketing.",
        routes: &["banquet"],
        depends_on: &["inbox-crm"],
        default_enabled: true,
    },
    ModuleSpec {
        id: "inventory-mrp",
        name: "Inventory, FIFO/AVCO & Kitchen Recipes",
        ring: ModuleRing::Ring1FirstParty,
        category: "Supply & Production",
        summary: "GS1-128 warehouse stock, Lean-proved FIFO/AVCO == GL 3980, supplier POs, BoM / Kitchen Wareneinsatzquote, HACCP logs.",
        routes: &["inventory"],
        depends_on: &["core-ledger"],
        default_enabled: true,
    },
    ModuleSpec {
        id: "projects-field",
        name: "Projects, Field Service & Helpdesk SLA",
        ring: ModuleRing::Ring1FirstParty,
        category: "Delivery & Trades",
        summary: "Project checklists Kanban, BEO tasks, field service worksheets, helpdesk SLA tickets, recurring subscriptions.",
        routes: &["projects"],
        depends_on: &["core-ledger"],
        default_enabled: true,
    },
    ModuleSpec {
        id: "team-hr-de",
        name: "Team Shifts, ArbZG Timeclock & LODAS",
        ring: ModuleRing::Ring1FirstParty,
        category: "HR & German Payroll",
        summary: "Weekly shift roster, live labor cost %, ArbZG/MiLoG/Minijob compliance guards, leave/eAU block, DATEV LODAS CSV.",
        routes: &["team"],
        depends_on: &["core-ledger"],
        default_enabled: true,
    },
    ModuleSpec {
        id: "compliance-estate",
        name: "Compliance Radar (L1–L14) & Leases",
        ring: ModuleRing::Ring1FirstParty,
        category: "Governance & Legal",
        summary: "Live German L1–L14 compliance audit, Contract AGB trap scanner, Property & Lease register, HGB § 290/311 consolidation.",
        routes: &[],
        depends_on: &["core-ledger"],
        default_enabled: true,
    },
    ModuleSpec {
        id: "agency-multitenant",
        name: "Agency Sub-Accounts & Signed Snapshots",
        ring: ModuleRing::Ring1FirstParty,
        category: "Marketing & Agency",
        summary: "Multi-tenant sub-account orchestration and ML-DSA-65-signed vertical snapshot cloning with zero cross-tenant bleed.",
        routes: &[],
        depends_on: &["growth-automation"],
        default_enabled: true,
    },
];

pub const VERTICAL_PROFILES: &[VerticalProfileSpec] = &[
    VerticalProfileSpec {
        slug: "hospitality-de",
        name: "Hospitality & Multi-Venue Gastro (DE)",
        summary: "Full restaurant POS, KDS, Zenchef reservations, Lieferando/Wolt/Uber Eats delivery, banquet halls, recipes, shifts & GoBD books.",
        default_chart_preset: "de_skr03",
        enabled_modules: &[
            "core-ledger", "inbox-crm", "support-desk", "growth-automation", "hospitality-pos",
            "reservations-host", "delivery-aggregators", "omarchy-workflows", "voice-blackbox", "reputation-reach",
            "banquet-events", "inventory-mrp", "projects-field", "team-hr-de", "compliance-estate",
        ],
        recommended_cartridges: &["haccp-temp-log"],
    },
    VerticalProfileSpec {
        slug: "ghost-kitchen-de",
        name: "Ghost Kitchen & Delivery-Only Brand (DE)",
        summary: "Zero dining-room clutter: KDS + Auto-86, Lieferando/Wolt/Uber Eats/Foodora + Direct /order, recipes, shifts & Omarchy workflows.",
        default_chart_preset: "de_skr03",
        enabled_modules: &[
            "core-ledger", "hospitality-pos", "delivery-aggregators", "omarchy-workflows", "voice-blackbox",
            "inventory-mrp", "team-hr-de", "compliance-estate",
        ],
        recommended_cartridges: &["haccp-temp-log"],
    },
    VerticalProfileSpec {
        slug: "fine-dining-de",
        name: "Fine Dining & Wine Bistro (No Delivery Apps)",
        summary: "Floor POS, KDS, Zenchef reservations & waitlist, banquet halls, cellar cartridge & Omarchy workflows — zero delivery app clutter.",
        default_chart_preset: "de_skr03",
        enabled_modules: &[
            "core-ledger", "inbox-crm", "hospitality-pos", "reservations-host",
            "omarchy-workflows", "voice-blackbox", "banquet-events", "inventory-mrp", "team-hr-de", "compliance-estate",
        ],
        recommended_cartridges: &["sommelier-cellar", "haccp-temp-log"],
    },
    VerticalProfileSpec {
        slug: "ngo-verein-de",
        name: "NGO, Charity & Gemeinnuetziger Verein (e.V. / SKR42)",
        summary: "Zero gastro clutter: SKR42 4-sphere fund accounting, members & donors, 0%-fee course/retreat rooms & tickets, volunteer shifts & Omarchy workflows.",
        default_chart_preset: "de_skr42",
        enabled_modules: &[
            "core-ledger", "inbox-crm", "support-desk", "growth-automation",
            "banquet-events", "projects-field", "team-hr-de", "omarchy-workflows", "voice-blackbox", "compliance-estate",
        ],
        recommended_cartridges: &["ngo-donors-skr42", "ngo-members-dues"],
    },
    VerticalProfileSpec {
        slug: "university-lab-de",
        name: "University Chair, Research Lab & Institute (Drittmittel)",
        summary: "DFG/BMBF/EU Drittmittel budgets, conflict-free lab instrument & lecture-room booking, chemical/gear inventory, HiWi/WissZeitVG radar & theses.",
        default_chart_preset: "de_uni_drittmittel",
        enabled_modules: &[
            "core-ledger", "inbox-crm", "support-desk", "banquet-events",
            "inventory-mrp", "projects-field", "team-hr-de", "omarchy-workflows", "voice-blackbox", "compliance-estate",
        ],
        recommended_cartridges: &["uni-grants-drittmittel", "uni-lab-instruments", "uni-hiwi-contracts"],
    },
    VerticalProfileSpec {
        slug: "agency-crm",
        name: "Marketing Agency & HighLevel Replacement",
        summary: "Zero gastro/delivery clutter: Inbox, Deals, E-Sign, 58/77 Workflows, Omarchy Overlays, ROAS/CAPI, LiveChat, AI KB & German Books.",
        default_chart_preset: "de_skr03",
        enabled_modules: &[
            "core-ledger", "inbox-crm", "support-desk", "growth-automation", "omarchy-workflows", "voice-blackbox", "reputation-reach",
            "projects-field", "compliance-estate", "agency-multitenant",
        ],
        recommended_cartridges: &[],
    },
    VerticalProfileSpec {
        slug: "retail-pos",
        name: "Retail Shop & Offline Edge POS",
        summary: "Fast checkout POS, BSI TSE, barcode inventory/FIFO, staff shifts, Omarchy workflows & SKR03 accounting (no tables or delivery apps).",
        default_chart_preset: "de_skr03",
        enabled_modules: &[
            "core-ledger", "inbox-crm", "support-desk", "hospitality-pos", "omarchy-workflows", "voice-blackbox",
            "inventory-mrp", "team-hr-de", "compliance-estate",
        ],
        recommended_cartridges: &[],
    },
    VerticalProfileSpec {
        slug: "services-trades",
        name: "Services, Trades & Field Ops",
        summary: "CRM, E-Sign quotes, field worksheets, custom Omarchy workflows, recurring subscriptions, shifts & German accounting.",
        default_chart_preset: "de_skr03",
        enabled_modules: &[
            "core-ledger", "inbox-crm", "support-desk", "growth-automation", "omarchy-workflows", "voice-blackbox", "reputation-reach",
            "projects-field", "team-hr-de", "compliance-estate",
        ],
        recommended_cartridges: &["fleet-vehicles", "repairs-workshop"],
    },
    VerticalProfileSpec {
        slug: "manufacturing-mrp",
        name: "Manufacturing & Multi-Level BoM",
        summary: "Inventory FIFO/AVCO, multi-level BoM, work orders, Omarchy workflows, quality logs, projects, shifts & full German accounting.",
        default_chart_preset: "de_skr04",
        enabled_modules: &[
            "core-ledger", "inbox-crm", "omarchy-workflows", "inventory-mrp", "projects-field",
            "team-hr-de", "compliance-estate",
        ],
        recommended_cartridges: &["repairs-workshop"],
    },
    VerticalProfileSpec {
        slug: "property-estate",
        name: "Property, Leases & Holding GmbH",
        summary: "HGB multi-entity books, Compliance Radar L1–L14, lease registers, Omarchy workflows, E-Sign & GoBD vault.",
        default_chart_preset: "de_skr04",
        enabled_modules: &["core-ledger", "inbox-crm", "omarchy-workflows", "projects-field", "compliance-estate"],
        recommended_cartridges: &[],
    },
    VerticalProfileSpec {
        slug: "community-custom",
        name: "Custom Organization Base (Clubs, Clinics, Co-ops)",
        summary: "Clean domain-neutral starter: Books, Calm Mail, Room/Resource Booking, Projects, E-Sign & Omarchy Cartridges — zero industry assumptions.",
        default_chart_preset: "de_skr03",
        enabled_modules: &["core-ledger", "inbox-crm", "banquet-events", "projects-field", "omarchy-workflows"],
        recommended_cartridges: &[],
    },
    VerticalProfileSpec {
        slug: "minimal-books",
        name: "Minimal German Books & Omarchy Core (Solo/Freelance)",
        summary: "Ring-0 spine + Omarchy custom workflows: Invoices, Bank Reconciliation, GoBD Vault, DATEV/ELSTER & your own TOML recipes.",
        default_chart_preset: "de_skr03",
        enabled_modules: &["core-ledger", "omarchy-workflows"],
        recommended_cartridges: &[],
    },
];

pub const BUILTIN_CARTRIDGES: &[BuiltinCartridgeSpec] = &[
    BuiltinCartridgeSpec { slug: "fleet-vehicles", name: "Fleet & Delivery Vehicles", version: "0.4.0", summary: "Vehicle registry, odometer logs, driver assignment & maintenance alerts.", provides_model: "x_fleet.vehicle", required_module: "core-ledger" },
    BuiltinCartridgeSpec { slug: "repairs-workshop", name: "Repairs & Equipment Maintenance", version: "0.4.0", summary: "Asset repair orders, warranty flags, parts & labor cost tracking.", provides_model: "x_repairs.order", required_module: "core-ledger" },
    BuiltinCartridgeSpec { slug: "haccp-temp-log", name: "HACCP Kitchen Fridge & Cold-Chain Log", version: "0.4.0", summary: "Daily cold-room & pass temperature checklist stored as GoBD-auditable custom records.", provides_model: "x_haccp.temp_check", required_module: "hospitality-pos" },
    BuiltinCartridgeSpec { slug: "sommelier-cellar", name: "Wine Cellar & Vintage Allocation", version: "0.4.0", summary: "Bin tracking, vintage notes, provenance & banquet pairing allocations.", provides_model: "x_cellar.bottle", required_module: "hospitality-pos" },
    BuiltinCartridgeSpec { slug: "ngo-donors-skr42", name: "NGO Donations & § 10b EStG Receipts (SKR42)", version: "0.4.0", summary: "4-sphere SKR42 donation ledger (Ideell/Zweckbetrieb) & Zuwendungsbestaetigung archive.", provides_model: "x_ngo.donation", required_module: "core-ledger" },
    BuiltinCartridgeSpec { slug: "ngo-members-dues", name: "NGO Members, SEPA Dues & Volunteers", version: "0.4.0", summary: "Member registry, annual SEPA pain.008 dues & Ehrenamtspauschale (§ 3 Nr. 26a) cap tracker.", provides_model: "x_ngo.member", required_module: "inbox-crm" },
    BuiltinCartridgeSpec { slug: "uni-grants-drittmittel", name: "University Grants & Drittmittel Cost Centers", version: "0.4.0", summary: "DFG / BMBF / EU Horizon project budgets, burn-rate & overhead compliance tracker.", provides_model: "x_uni.grant", required_module: "core-ledger" },
    BuiltinCartridgeSpec { slug: "uni-lab-instruments", name: "Lab Instruments & Safety-Briefing Booking", version: "0.4.0", summary: "Microscope, SEM, MRI & cleanroom booking slots gated by safety induction records.", provides_model: "x_uni.instrument", required_module: "banquet-events" },
    BuiltinCartridgeSpec { slug: "uni-hiwi-contracts", name: "HiWi / PhD Contracts & WissZeitVG Radar", version: "0.4.0", summary: "Student assistant monthly hour caps & 60-day contract renewal alerts.", provides_model: "x_uni.hiwi_contract", required_module: "team-hr-de" },
];

/// Declarative domain vocabulary overlays per vertical profile so ONE binary adapts cleanly
/// to Restaurants, NGOs (`e.V.`), Universities, Clinics, and Custom Organizations.
#[must_use]
pub fn route_labels_for_profile(profile_slug: Option<&str>) -> std::collections::BTreeMap<String, String> {
    let pairs: &[(&str, &str)] = match profile_slug.unwrap_or("") {
        "ngo-verein-de" => &[
            ("banquet", "Courses & Rooms"),
            ("pipeline", "Grants & Donors"),
            ("contacts", "Members & Donors"),
            ("projects", "Programs & Initiatives"),
            ("team", "Volunteers & Team"),
            ("sign", "Agreements & Waivers"),
            ("accounting", "SKR42 Funds & Bank"),
            ("documents", "Receipts & Archive"),
            ("marketing", "Outreach & Campaigns"),
        ],
        "university-lab-de" => &[
            ("banquet", "Labs & Lecture Rooms"),
            ("pipeline", "Grants & Proposals"),
            ("contacts", "Students, PIs & Partners"),
            ("inventory", "Lab Inventory & POs"),
            ("projects", "Research & Theses"),
            ("team", "HiWis, PhDs & Shifts"),
            ("sign", "Lab Safety & Contracts"),
            ("accounting", "Drittmittel & Budgets"),
            ("documents", "Publications & Archive"),
        ],
        "community-custom" => &[
            ("banquet", "Rooms & Resources"),
            ("pipeline", "Requests & Deals"),
            ("contacts", "Directory & Members"),
            ("projects", "Projects & Tasks"),
            ("team", "People & Shifts"),
            ("accounting", "Books & Bank"),
        ],
        _ => &[],
    };
    pairs.iter().map(|(k, v)| ((*k).to_owned(), (*v).to_owned())).collect()
}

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
        return Err(format!("Cannot disable Ring-0 core spine module '{target_id}'"));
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
        assert!(validate_disable_module("agency-multitenant", &all).is_ok());

        let deps = required_dependencies("agency-multitenant").expect("deps");
        assert!(deps.contains(&"agency-multitenant"));
        assert!(deps.contains(&"growth-automation"));
        assert!(deps.contains(&"inbox-crm"));
        assert!(deps.contains(&"core-ledger"));
    }
}
