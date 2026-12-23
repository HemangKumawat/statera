//! Vertical profiles, built-in cartridge descriptors, and domain vocabulary overlays.

use std::collections::BTreeMap;

use serde::Serialize;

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

pub const VERTICAL_PROFILES: &[VerticalProfileSpec] = &[
    VerticalProfileSpec {
        slug: "minimal-books",
        name: "Minimal German Books & Core Workspace (Solo/Freelance)",
        summary: "Core books + custom workflows: Invoices, Bank Reconciliation, GoBD Vault, DATEV/ELSTER & your own TOML recipes.",
        default_chart_preset: "de_skr03",
        enabled_modules: &["core-ledger", "omarchy-workflows"],
        recommended_cartridges: &[],
    },
    VerticalProfileSpec {
        slug: "community-custom",
        name: "Custom Organization Base (Clubs, Clinics, Co-ops)",
        summary: "Clean domain-neutral starter: Books, Calm Mail, Projects, E-Sign & Custom Workflows — zero industry assumptions. Add Rooms, POS or NGO modules from App Store anytime.",
        default_chart_preset: "de_skr03",
        enabled_modules: &["core-ledger", "inbox-crm", "projects-field", "omarchy-workflows"],
        recommended_cartridges: &[],
    },
    VerticalProfileSpec {
        slug: "hospitality-starter",
        name: "Restaurant & Venue Essentials (Clean Start)",
        summary: "Calm, clutter-free restaurant workspace: POS, Kitchen KDS, Table Reservations, Banquet Halls, Inbox & GoBD Books. Add Delivery, CCTV, Social or any plugin from App Store anytime.",
        default_chart_preset: "de_skr03",
        enabled_modules: &[
            "core-ledger", "inbox-crm", "hospitality-pos", "reservations-host", "banquet-events",
        ],
        recommended_cartridges: &[],
    },
    VerticalProfileSpec {
        slug: "hospitality-de",
        name: "Hospitality & Multi-Venue Gastro (DE)",
        summary: "Full restaurant operations: POS, Kitchen KDS, table reservations, Lieferando/Wolt/Uber Eats delivery, banquet halls, recipes, staff shifts & custom workflows.",
        default_chart_preset: "de_skr03",
        enabled_modules: &[
            "core-ledger", "inbox-crm", "decision-inbox", "hospitality-pos", "reservations-host",
            "delivery-aggregators", "banquet-events", "inventory-mrp", "team-hr-de",
            "omarchy-workflows",
        ],
        recommended_cartridges: &["haccp-temp-log"],
    },
    VerticalProfileSpec {
        slug: "ghost-kitchen-de",
        name: "Ghost Kitchen & Delivery-Only Brand (DE)",
        summary: "Zero dining-room clutter: KDS + Auto-86, Lieferando/Wolt/Uber Eats/Foodora + Direct /order, recipes, shifts & custom workflows.",
        default_chart_preset: "de_skr03",
        enabled_modules: &[
            "core-ledger", "hospitality-pos", "delivery-aggregators", "omarchy-workflows",
            "inventory-mrp", "team-hr-de",
        ],
        recommended_cartridges: &["haccp-temp-log"],
    },
    VerticalProfileSpec {
        slug: "fine-dining-de",
        name: "Fine Dining & Wine Bistro (No Delivery Apps)",
        summary: "Floor POS, KDS, table reservations & waitlist, banquet halls, cellar catalog & custom workflows — zero delivery app clutter.",
        default_chart_preset: "de_skr03",
        enabled_modules: &[
            "core-ledger", "inbox-crm", "hospitality-pos", "reservations-host",
            "omarchy-workflows", "reputation-reach", "banquet-events",
            "inventory-mrp", "team-hr-de",
        ],
        recommended_cartridges: &["sommelier-cellar", "haccp-temp-log"],
    },
    VerticalProfileSpec {
        slug: "ngo-verein-de",
        name: "NGO, Charity & Gemeinnuetziger Verein (e.V. / SKR42)",
        summary: "Focused nonprofit workspace: SKR42 4-sphere funds & § 10b donation receipts, grants, § 20 SGB V prevention courses, chapters, social syndicator, ad grants & media watch — zero restaurant or POS clutter.",
        default_chart_preset: "de_skr42",
        enabled_modules: &[
            "core-ledger", "inbox-crm", "projects-field", "team-hr-de", "omarchy-workflows",
            "ngo-funds-grants", "ngo-courses-zpp", "ngo-outreach-chapters",
            "ngo-social-syndicator", "ngo-ads-studio", "ngo-watch-knowledge",
        ],
        recommended_cartridges: &["ngo-donors-skr42", "ngo-members-dues", "ngo-zpp-packets"],
    },
    VerticalProfileSpec {
        slug: "ngo-international",
        name: "International Nonprofit, Foundation & Chapter Network",
        summary: "Clean multi-chapter nonprofit workspace: funds & grants, donor receipts, chapter outreach, projects & automated workflows. Add optional outreach plugins from App Store anytime.",
        default_chart_preset: "de_skr42",
        enabled_modules: &[
            "core-ledger", "inbox-crm", "projects-field", "omarchy-workflows",
            "ngo-funds-grants", "ngo-outreach-chapters",
        ],
        recommended_cartridges: &["ngo-donors-skr42", "ngo-members-dues"],
    },
    VerticalProfileSpec {
        slug: "community-chapter-de",
        name: "Community & Multi-City Chapter Hub (SKR42)",
        summary: "Federated NGO & chapter workspace: SKR42 e.V./gGmbH books, volunteer commitment mentoring, ZPP § 20 SGB V courses, volunteer tools, Decision Inbox, Meetings & AI Commons.",
        default_chart_preset: "de_skr42",
        enabled_modules: &[
            "core-ledger", "inbox-crm", "projects-field", "team-hr-de", "omarchy-workflows",
            "ngo-funds-grants", "ngo-courses-zpp", "ngo-outreach-chapters",
            "meeting-crm", "workspace-studio", "decision-inbox", "prompt-commons",
            "upgrade-consolidation",
        ],
        recommended_cartridges: &[
            "community-mentoring-commitments",
            "community-courses-zpp-de",
            "community-volunteers-reimbursements",
            "community-outreach-venues",
            "community-governance-commons",
            "community-meeting-voice-intake",
            "community-consent-shred-ledger",
        ],
    },
    VerticalProfileSpec {
        slug: "university-lab-de",
        name: "University Chair, Research Lab & Institute (Drittmittel + Science OS)",
        summary: "DFG/BMBF/EU Drittmittel budgets, electronic lab notebook (ELN), microscopy & dataset auto-sorting, chemical register (GefStoffV), instrument booking & HiWi/WissZeitVG tracking.",
        default_chart_preset: "de_uni_drittmittel",
        enabled_modules: &[
            "core-ledger", "inbox-crm", "decision-inbox",
            "science-lab-ops", "inventory-mrp", "projects-field",
            "team-hr-de", "omarchy-workflows",
        ],
        recommended_cartridges: &[
            "uni-grants-drittmittel", "uni-lab-instruments", "uni-hiwi-contracts",
        ],
    },
    VerticalProfileSpec {
        slug: "agency-crm",
        name: "Marketing Agency & Client Operations",
        summary: "Zero gastro/delivery clutter: Inbox, Deals, E-Sign, automated workflows, social scheduler, sentiment & reach radar, ROAS tracking, website chat & German books.",
        default_chart_preset: "de_skr03",
        enabled_modules: &[
            "core-ledger", "inbox-crm", "support-desk", "growth-automation", "omarchy-workflows",
            "reputation-reach", "social-autopilot",
            "projects-field", "compliance-estate", "agency-multitenant",
        ],
        recommended_cartridges: &["growth-whatsapp-campaigns", "growth-seo-aeo-ads"],
    },
    VerticalProfileSpec {
        slug: "retail-pos",
        name: "Retail Shop & Offline Edge POS",
        summary: "Fast checkout POS, BSI TSE, barcode inventory/FIFO, staff shifts, Omarchy workflows & SKR03 accounting (no tables or delivery apps).",
        default_chart_preset: "de_skr03",
        enabled_modules: &[
            "core-ledger", "inbox-crm", "hospitality-pos", "omarchy-workflows",
            "inventory-mrp", "team-hr-de",
        ],
        recommended_cartridges: &[],
    },
    VerticalProfileSpec {
        slug: "services-trades",
        name: "Services, Trades & Field Ops",
        summary: "CRM, E-Sign quotes, field worksheets, custom Omarchy workflows, recurring subscriptions, shifts & German accounting.",
        default_chart_preset: "de_skr03",
        enabled_modules: &[
            "core-ledger", "inbox-crm", "growth-automation", "omarchy-workflows",
            "reputation-reach", "projects-field", "team-hr-de",
        ],
        recommended_cartridges: &["fleet-vehicles", "repairs-workshop"],
    },
    VerticalProfileSpec {
        slug: "manufacturing-mrp",
        name: "Manufacturing & Multi-Level BoM",
        summary: "Inventory FIFO/AVCO, multi-level BoM, work orders, hardware RFQ eval, Omarchy workflows, quality logs, projects, shifts & full German accounting.",
        default_chart_preset: "de_skr04",
        enabled_modules: &[
            "core-ledger", "inbox-crm", "omarchy-workflows", "inventory-mrp", "projects-field",
            "team-hr-de", "compliance-estate",
        ],
        recommended_cartridges: &["repairs-workshop", "growth-hardware-rfq"],
    },
    VerticalProfileSpec {
        slug: "property-estate",
        name: "Property, Leases & Holding GmbH",
        summary: "HGB multi-entity books, Compliance Radar L1–L14, lease registers, Omarchy workflows, E-Sign & GoBD vault.",
        default_chart_preset: "de_skr04",
        enabled_modules: &["core-ledger", "inbox-crm", "omarchy-workflows", "projects-field", "compliance-estate"],
        recommended_cartridges: &[],
    },
];

pub const BUILTIN_CARTRIDGES: &[BuiltinCartridgeSpec] = &[
    BuiltinCartridgeSpec { slug: "fleet-vehicles", name: "Fleet & Delivery Vehicles", version: env!("CARGO_PKG_VERSION"), summary: "Vehicle registry, odometer logs, driver assignment & maintenance alerts.", provides_model: "x_fleet.vehicle", required_module: "core-ledger" },
    BuiltinCartridgeSpec { slug: "repairs-workshop", name: "Repairs & Equipment Maintenance", version: env!("CARGO_PKG_VERSION"), summary: "Asset repair orders, warranty flags, parts & labor cost tracking.", provides_model: "x_repairs.order", required_module: "core-ledger" },
    BuiltinCartridgeSpec { slug: "haccp-temp-log", name: "HACCP Kitchen Fridge & Cold-Chain Log", version: env!("CARGO_PKG_VERSION"), summary: "Daily cold-room & pass temperature checklist stored as GoBD-auditable custom records.", provides_model: "x_haccp.temp_check", required_module: "hospitality-pos" },
    BuiltinCartridgeSpec { slug: "sommelier-cellar", name: "Wine Cellar & Vintage Allocation", version: env!("CARGO_PKG_VERSION"), summary: "Bin tracking, vintage notes, provenance & banquet pairing allocations.", provides_model: "x_cellar.bottle", required_module: "hospitality-pos" },
    BuiltinCartridgeSpec { slug: "ngo-donors-skr42", name: "NGO Donations & § 10b EStG Receipts (SKR42)", version: env!("CARGO_PKG_VERSION"), summary: "4-sphere SKR42 donation ledger (Ideell/Zweckbetrieb) & Zuwendungsbestaetigung archive.", provides_model: "x_ngo.donation", required_module: "ngo-funds-grants" },
    BuiltinCartridgeSpec { slug: "ngo-members-dues", name: "NGO Members, SEPA Dues & Volunteers", version: env!("CARGO_PKG_VERSION"), summary: "Member registry, annual SEPA pain.008 dues & Ehrenamtspauschale (§ 3 Nr. 26a) cap tracker.", provides_model: "x_ngo.member", required_module: "ngo-funds-grants" },
    BuiltinCartridgeSpec { slug: "ngo-zpp-packets", name: "ZPP § 20 SGB V Prevention Course Packets", version: env!("CARGO_PKG_VERSION"), summary: "Strict Krankenkasse reimbursement packets (>=80% attendance + verbatim paid fee).", provides_model: "x_ngo.zpp_packet", required_module: "ngo-courses-zpp" },
    BuiltinCartridgeSpec { slug: "ngo-social-relay", name: "NGO Event Broadcast, Owner Pings & Community Groups", version: env!("CARGO_PKG_VERSION"), summary: "One-upload bilingual DE/EN event promo fan-out to IG/FB/TikTok/WA channel owners, anti-spam group relay & banner freshness.", provides_model: "x_ngo.promo_drop", required_module: "ngo-social-syndicator" },
    BuiltinCartridgeSpec { slug: "uni-grants-drittmittel", name: "University Grants & Drittmittel Cost Centers", version: env!("CARGO_PKG_VERSION"), summary: "DFG / BMBF / EU Horizon project budgets, burn-rate & overhead compliance tracker.", provides_model: "x_uni.grant", required_module: "core-ledger" },
    BuiltinCartridgeSpec { slug: "uni-lab-instruments", name: "Lab Instruments & Safety-Briefing Booking", version: env!("CARGO_PKG_VERSION"), summary: "Microscope, SEM, MRI & cleanroom booking slots gated by safety induction records.", provides_model: "x_uni.instrument", required_module: "science-lab-ops" },
    BuiltinCartridgeSpec { slug: "uni-hiwi-contracts", name: "HiWi / PhD Contracts & WissZeitVG Radar", version: env!("CARGO_PKG_VERSION"), summary: "Student assistant monthly hour caps & 60-day contract renewal alerts.", provides_model: "x_uni.hiwi_contract", required_module: "team-hr-de" },
    BuiltinCartridgeSpec { slug: "community-mentoring-commitments", name: "Volunteer Commitments & S1–S8 Mentoring", version: env!("CARGO_PKG_VERSION"), summary: "6-state commitment reducer (Draft->Active->Due->Meeting->Completed|Dropped), mentor!=owner separation & due pings.", provides_model: "x_community.commitment", required_module: "projects-field" },
    BuiltinCartridgeSpec { slug: "community-courses-zpp-de", name: "ZPP § 20 SGB V Prevention Courses", version: env!("CARGO_PKG_VERSION"), summary: "German Praeventionskurs cohorts, >=80% attendance certificates, alumni follow-ups & CiviCRM sync ref.", provides_model: "x_zpp.course_pack", required_module: "ngo-courses-zpp" },
    BuiltinCartridgeSpec { slug: "community-volunteers-reimbursements", name: "Volunteer Reimbursements & Expense Ledger", version: env!("CARGO_PKG_VERSION"), summary: "OCR invoice reimbursement into SKR42/DATEV (e.V./gGmbH) & 12-month auto-purge volunteer profiles.", provides_model: "x_community.reimbursement", required_module: "core-ledger" },
    BuiltinCartridgeSpec { slug: "community-outreach-venues", name: "Outreach Venues & Multi-City Chapters", version: env!("CARGO_PKG_VERSION"), summary: "OSM/niche venue scoring (1–100), hidden-gem outreach, air-gapped sponsor pipeline & city rosters.", provides_model: "x_community.outreach_venue", required_module: "ngo-outreach-chapters" },
    BuiltinCartridgeSpec { slug: "community-governance-commons", name: "Live Ideas, Focus Queue & Role Toolkits", version: env!("CARGO_PKG_VERSION"), summary: "Chapter focus queue, Live Ideas clustering/voting, min-3 demand loop & structured role onboarding.", provides_model: "x_community.live_idea", required_module: "projects-field" },
    BuiltinCartridgeSpec { slug: "community-meeting-voice-intake", name: "Meeting Bot & Voice-Note Intake", version: env!("CARGO_PKG_VERSION"), summary: "Org-domain meeting intake (ORG-M-NNNN), pre/post voice notes, consent capture & WhatsApp task parity.", provides_model: "x_community.meeting_request", required_module: "inbox-crm" },
    BuiltinCartridgeSpec { slug: "community-consent-shred-ledger", name: "Art. 9 Consent & Verified Deletion Ledger", version: env!("CARGO_PKG_VERSION"), summary: "Cryptographic consent scopes, store artifact map, deletion_proof (recheck=0), Tier-1 local-only & guardrails.", provides_model: "x_community.consent_record", required_module: "core-ledger" },
    BuiltinCartridgeSpec { slug: "growth-whatsapp-campaigns", name: "WhatsApp Campaign Engine (Rate-Limited)", version: env!("CARGO_PKG_VERSION"), summary: "250/day cap, 8–25s jitter, 23–07 quiet hours, bilingual divider, immutable STOP blacklist & Cloud API default.", provides_model: "x_wa.campaign", required_module: "growth-automation" },
    BuiltinCartridgeSpec { slug: "growth-media-dub-pipeline", name: "Multilingual Media & Dubbing Pipeline", version: env!("CARGO_PKG_VERSION"), summary: "Credit-gated dubbing/subs/clips ledger, MOS/WER QA gates, mandatory EU AI Act Art. 50 / C2PA voice labels.", provides_model: "x_media.dub_job", required_module: "projects-field" },
    BuiltinCartridgeSpec { slug: "growth-compute-gateway", name: "GPU/LLM Compute Capability Gateway", version: env!("CARGO_PKG_VERSION"), summary: "Zero-SSH partner compute keys with commercial vs CC BY-NC/AGPL license wall, VRAM floors & 1-way revoke.", provides_model: "x_compute.capability_key", required_module: "core-ledger" },
    BuiltinCartridgeSpec { slug: "growth-city-event-press", name: "City Event & Press Contact Portal", version: env!("CARGO_PKG_VERSION"), summary: "Cloneable multi-city event portals with strict role-isolated press contacts (zero public HTML PII leaks).", provides_model: "x_event.city_portal", required_module: "ngo-outreach-chapters" },
    BuiltinCartridgeSpec { slug: "growth-pledge-goals", name: "Festival Pledge & Team Challenges", version: env!("CARGO_PKG_VERSION"), summary: "Ledger-backed real-numbers pledge counters & zero-PII team challenges.", provides_model: "x_festival.pledge_goal", required_module: "growth-automation" },
    BuiltinCartridgeSpec { slug: "growth-seo-aeo-ads", name: "SEO/AEO llms.txt & Ads CPA Ops", version: env!("CARGO_PKG_VERSION"), summary: "Multi-locale SEO/AEO topic clusters, llms.txt generation & Google/Meta Ads CPA linked to True Cash ROAS.", provides_model: "x_seo.article", required_module: "growth-automation" },
    BuiltinCartridgeSpec { slug: "growth-hardware-rfq", name: "Hardware & Event RFQ Evaluator", version: env!("CARGO_PKG_VERSION"), summary: "Strict written-price ranking invariant, source-page citations & CE/RED/RoHS/DIN EN 13501-1 B1 gates.", provides_model: "x_rfq.supplier_quote", required_module: "inventory-mrp" },
];

/// Declarative domain vocabulary overlays per vertical profile so ONE binary adapts cleanly
/// to Restaurants, NGOs (`e.V.`), community chapters, Universities, Clinics, and Custom Organizations.
#[must_use]
pub fn route_labels_for_profile(profile_slug: Option<&str>) -> BTreeMap<String, String> {
    let pairs: &[(&str, &str)] = match profile_slug.unwrap_or("") {
        "ngo-verein-de" | "ngo-international" => &[
            ("ngo", "NGO Hub"),
            ("banquet", "Courses & Rooms"),
            ("pipeline", "Grants & Donors"),
            ("contacts", "Members & Donors"),
            ("projects", "Programs & Initiatives"),
            ("team", "Volunteers & Team"),
            ("sign", "Agreements & Waivers"),
            ("accounting", "SKR42 Funds & Bank"),
            ("documents", "Receipts & Archive"),
            ("marketing", "Outreach & Social"),
        ],
        "community-chapter-de" => &[
            ("ngo", "Community & NGO Hub"),
            ("banquet", "Courses, Retreats & Halls"),
            ("pipeline", "Sponsors & Outreach"),
            ("contacts", "Volunteers, Teachers & Donors"),
            ("projects", "Commitments & Live Ideas"),
            ("team", "Volunteers, Mentors & Shifts"),
            ("sign", "Consents & Agreements"),
            ("accounting", "SKR42 e.V./gGmbH & Bank"),
            ("documents", "Receipts & Archive"),
            ("marketing", "Outreach, Social & Reach"),
            ("workspace", "Workspace & Tools"),
            ("decisions", "Decision Inbox"),
            ("prompts", "AI Commons"),
            ("upgrades", "Upgrades"),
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
