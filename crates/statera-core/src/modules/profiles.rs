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
        summary: "Full restaurant operations: POS, KDS, Zenchef reservations, Lieferando/Wolt/Uber Eats delivery, banquet halls, kitchen recipes, staff shifts & custom workflows.",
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
        summary: "Zero dining-room clutter: KDS + Auto-86, Lieferando/Wolt/Uber Eats/Foodora + Direct /order, recipes, shifts & Omarchy workflows.",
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
        summary: "Floor POS, KDS, Zenchef reservations & waitlist, banquet halls, cellar cartridge & Omarchy workflows — zero delivery app clutter.",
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
        summary: "Complete single-binary NGO OS: SKR42 4-sphere funds & § 10b receipts, public grants, § 20 SGB V ZPP courses & USC check-ins, chapters & outreach CRM, multi-channel event broadcast & group relay, Ad Grants/media gates, FTS5 quote/AEO/media watch & lineage-pinned board reports.",
        default_chart_preset: "de_skr42",
        enabled_modules: &[
            "core-ledger", "inbox-crm", "support-desk", "growth-automation", "reputation-reach",
            "postiz-social-autopilot", "banquet-events", "projects-field", "team-hr-de",
            "omarchy-workflows", "compliance-estate",
            "ngo-funds-grants", "ngo-courses-zpp", "ngo-outreach-chapters",
            "ngo-social-syndicator", "ngo-ads-studio", "ngo-watch-knowledge",
        ],
        recommended_cartridges: &["ngo-donors-skr42", "ngo-members-dues", "ngo-zpp-packets", "ngo-social-relay"],
    },
    VerticalProfileSpec {
        slug: "ngo-international",
        name: "International Nonprofit, Foundation & Chapter Network",
        summary: "Multi-chapter nonprofit OS (grants, donor campaigns, courses & retreats, chapter volunteer ops, bilingual event broadcast & group relay, FTS5 quote/AEO/media watch & lineage-pinned board reports).",
        default_chart_preset: "de_skr42",
        enabled_modules: &[
            "core-ledger", "inbox-crm", "support-desk", "growth-automation", "reputation-reach",
            "postiz-social-autopilot", "banquet-events", "projects-field", "omarchy-workflows",
            "ngo-funds-grants", "ngo-outreach-chapters", "ngo-social-syndicator",
            "ngo-ads-studio", "ngo-watch-knowledge",
        ],
        recommended_cartridges: &["ngo-donors-skr42", "ngo-members-dues", "ngo-social-relay"],
    },
    VerticalProfileSpec {
        slug: "seva-hub-aol-de",
        name: "SevaHub & Multi-City Chapter Hub (Art of Living / SKR42)",
        summary: "Full federated NGO & chapter OS: SKR42 e.V./gGmbH books, Sankalpa mentoring, ZPP § 20 SGB V courses, volunteer reimbursements, outreach venues, Live Ideas governance, Art. 9 consent ledger, multi-channel social event broadcast & media watch.",
        default_chart_preset: "de_skr42",
        enabled_modules: &[
            "core-ledger", "inbox-crm", "support-desk", "growth-automation", "reputation-reach",
            "postiz-social-autopilot", "banquet-events", "projects-field", "team-hr-de",
            "omarchy-workflows", "compliance-estate",
            "ngo-funds-grants", "ngo-courses-zpp", "ngo-outreach-chapters",
            "ngo-social-syndicator", "ngo-ads-studio", "ngo-watch-knowledge",
            "meeting-crm", "workspace-studio", "decision-inbox", "prompt-commons",
            "upgrade-consolidation",
        ],
        recommended_cartridges: &[
            "seva-sankalpa-mentoring",
            "seva-courses-zpp-de",
            "seva-volunteers-reimbursements",
            "seva-outreach-venues",
            "seva-governance-commons",
            "seva-meeting-voice-intake",
            "seva-consent-shred-ledger",
            "ngo-social-relay",
        ],
    },
    VerticalProfileSpec {
        slug: "university-lab-de",
        name: "University Chair, Research Lab & Institute (Drittmittel + Science OS)",
        summary: "DFG/BMBF/EU Drittmittel budgets, immutable ELN, .czi/.lif/.nd2/.ome.zarr/.h5 auto-sorting, GefStoffV § 6 Abs. 12 Gefahrstoffkataster, OpenIRIS lab booking, campus eduroam & air-gapped Instrument VLANs, HiWi/WissZeitVG radar & x_sci.* add-on hooks.",
        default_chart_preset: "de_uni_drittmittel",
        enabled_modules: &[
            "core-ledger", "inbox-crm", "decision-inbox", "prompt-commons",
            "upgrade-consolidation", "banquet-events",
            "venue-edge-ops", "science-lab-ops", "inventory-mrp", "projects-field",
            "team-hr-de", "omarchy-workflows", "compliance-estate",
        ],
        recommended_cartridges: &[
            "uni-grants-drittmittel", "uni-lab-instruments", "uni-hiwi-contracts",
            "sci-eln-experiments", "sci-microscopy-omero-zarr", "sci-core-facility-billing",
            "sci-gefahrstoff-lims", "sci-cryo-sample-biobank", "sci-fair-dfg-archive",
            "sci-hpc-beamline-runs", "edge-campus-wifi-cctv-presets",
        ],
    },
    VerticalProfileSpec {
        slug: "agency-crm",
        name: "Marketing Agency & HighLevel Replacement",
        summary: "Zero gastro/delivery clutter: Inbox, Deals, E-Sign, 58/77 Workflows, Postiz Social Autopilot, Sentiment/Reach Radar, Omarchy Overlays, ROAS/CAPI, LiveChat, AI KB & German Books.",
        default_chart_preset: "de_skr03",
        enabled_modules: &[
            "core-ledger", "inbox-crm", "support-desk", "growth-automation", "omarchy-workflows",
            "reputation-reach", "postiz-social-autopilot",
            "projects-field", "compliance-estate", "agency-multitenant",
        ],
        recommended_cartridges: &["krishi-whatsapp-campaigns", "krishi-seo-aeo-ads-ops", "krishi-media-dub-pipeline"],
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
        recommended_cartridges: &["repairs-workshop", "krishi-hardware-rfq-eval"],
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
    BuiltinCartridgeSpec { slug: "fleet-vehicles", name: "Fleet & Delivery Vehicles", version: "0.5.0", summary: "Vehicle registry, odometer logs, driver assignment & maintenance alerts.", provides_model: "x_fleet.vehicle", required_module: "core-ledger" },
    BuiltinCartridgeSpec { slug: "repairs-workshop", name: "Repairs & Equipment Maintenance", version: "0.5.0", summary: "Asset repair orders, warranty flags, parts & labor cost tracking.", provides_model: "x_repairs.order", required_module: "core-ledger" },
    BuiltinCartridgeSpec { slug: "haccp-temp-log", name: "HACCP Kitchen Fridge & Cold-Chain Log", version: "0.5.0", summary: "Daily cold-room & pass temperature checklist stored as GoBD-auditable custom records.", provides_model: "x_haccp.temp_check", required_module: "hospitality-pos" },
    BuiltinCartridgeSpec { slug: "sommelier-cellar", name: "Wine Cellar & Vintage Allocation", version: "0.5.0", summary: "Bin tracking, vintage notes, provenance & banquet pairing allocations.", provides_model: "x_cellar.bottle", required_module: "hospitality-pos" },
    BuiltinCartridgeSpec { slug: "ngo-donors-skr42", name: "NGO Donations & § 10b EStG Receipts (SKR42)", version: "0.5.0", summary: "4-sphere SKR42 donation ledger (Ideell/Zweckbetrieb) & Zuwendungsbestaetigung archive.", provides_model: "x_ngo.donation", required_module: "ngo-funds-grants" },
    BuiltinCartridgeSpec { slug: "ngo-members-dues", name: "NGO Members, SEPA Dues & Volunteers", version: "0.5.0", summary: "Member registry, annual SEPA pain.008 dues & Ehrenamtspauschale (§ 3 Nr. 26a) cap tracker.", provides_model: "x_ngo.member", required_module: "ngo-funds-grants" },
    BuiltinCartridgeSpec { slug: "ngo-zpp-packets", name: "ZPP § 20 SGB V Prevention Course Packets", version: "0.5.0", summary: "Fail-closed Krankenkasse reimbursement packets (>=80% attendance + verbatim paid fee).", provides_model: "x_ngo.zpp_packet", required_module: "ngo-courses-zpp" },
    BuiltinCartridgeSpec { slug: "ngo-social-relay", name: "NGO Event Broadcast, Owner Pings & Community Groups", version: "0.5.0", summary: "One-upload bilingual DE/EN event promo fan-out to IG/FB/TikTok/WA channel owners, anti-spam group relay & banner freshness.", provides_model: "x_ngo.promo_drop", required_module: "ngo-social-syndicator" },
    BuiltinCartridgeSpec { slug: "uni-grants-drittmittel", name: "University Grants & Drittmittel Cost Centers", version: "0.5.0", summary: "DFG / BMBF / EU Horizon project budgets, burn-rate & overhead compliance tracker.", provides_model: "x_uni.grant", required_module: "core-ledger" },
    BuiltinCartridgeSpec { slug: "uni-lab-instruments", name: "Lab Instruments & Safety-Briefing Booking", version: "0.5.0", summary: "Microscope, SEM, MRI & cleanroom booking slots gated by safety induction records.", provides_model: "x_uni.instrument", required_module: "banquet-events" },
    BuiltinCartridgeSpec { slug: "uni-hiwi-contracts", name: "HiWi / PhD Contracts & WissZeitVG Radar", version: "0.5.0", summary: "Student assistant monthly hour caps & 60-day contract renewal alerts.", provides_model: "x_uni.hiwi_contract", required_module: "team-hr-de" },
    BuiltinCartridgeSpec { slug: "seva-sankalpa-mentoring", name: "SevaHub Sankalpa Mentoring & S1–S8 Timers", version: "0.5.0", summary: "6-state Sankalpa reducer (Draft->Active->Due->Meeting->Completed|Dropped), mentor!=owner separation & due pings.", provides_model: "x_seva.sankalpa", required_module: "projects-field" },
    BuiltinCartridgeSpec { slug: "seva-courses-zpp-de", name: "SevaHub ZPP § 20 SGB V Prevention Courses", version: "0.5.0", summary: "German Praeventionskurs cohorts, >=80% attendance certificates, SKY follow-ups & CiviCRM sync ref.", provides_model: "x_zpp.course_pack", required_module: "banquet-events" },
    BuiltinCartridgeSpec { slug: "seva-volunteers-reimbursements", name: "SevaHub Volunteer Reimbursements & AI Sevaks", version: "0.5.0", summary: "OCR invoice reimbursement into SKR42/DATEV (e.V./gGmbH) & 12-month auto-purge AI Sevak profiles.", provides_model: "x_seva.reimbursement", required_module: "core-ledger" },
    BuiltinCartridgeSpec { slug: "seva-outreach-venues", name: "SevaHub Outreach Venues & Multi-City Chapters", version: "0.5.0", summary: "OSM/niche venue scoring (1–100), hidden-gem outreach, air-gapped sponsor pipeline & cities.json.", provides_model: "x_seva.outreach_venue", required_module: "growth-automation" },
    BuiltinCartridgeSpec { slug: "seva-governance-commons", name: "SevaHub Live Ideas, Overwatch & Role Toolkits", version: "0.5.0", summary: "Gurudev Overwatch focus queue, Live Ideas clustering/voting, min-3 demand loop & Grill-Me onboarding.", provides_model: "x_seva.live_idea", required_module: "projects-field" },
    BuiltinCartridgeSpec { slug: "seva-meeting-voice-intake", name: "SevaHub Meeting Bot & Voice-Note Intake", version: "0.5.0", summary: "Org-domain meeting intake (AOL-M-NNNN), pre/post voice notes, consent capture & WA task parity.", provides_model: "x_seva.meeting_request", required_module: "inbox-crm" },
    BuiltinCartridgeSpec { slug: "seva-consent-shred-ledger", name: "SevaHub Art. 9 Consent & Verified Deletion Ledger", version: "0.5.0", summary: "Cryptographic consent scopes, store artifact map, deletion_proof (recheck=0), T1 local-only & H6 guard.", provides_model: "x_seva.consent_record", required_module: "compliance-estate" },
    BuiltinCartridgeSpec { slug: "krishi-whatsapp-campaigns", name: "Krishi Deck WhatsApp Campaign Engine (WhaGrOU)", version: "0.5.0", summary: "250/day cap, 8–25s jitter, 23–07 quiet hours, bilingual divider, immutable STOP blacklist & Cloud API default.", provides_model: "x_wa.campaign", required_module: "growth-automation" },
    BuiltinCartridgeSpec { slug: "krishi-media-dub-pipeline", name: "Krishi Deck Multilingual Media & Dub Pipeline", version: "0.5.0", summary: "Credit-gated dubbing/subs/clips ledger, MOS/WER QA gates, mandatory EU AI Act Art. 50 / C2PA voice labels.", provides_model: "x_media.dub_job", required_module: "projects-field" },
    BuiltinCartridgeSpec { slug: "krishi-compute-capability-gateway", name: "Krishi Deck GPU/LLM Compute Capability Gateway", version: "0.5.0", summary: "Zero-SSH partner compute keys with commercial vs CC BY-NC/AGPL license wall, VRAM floors & 1-way revoke.", provides_model: "x_compute.capability_key", required_module: "core-ledger" },
    BuiltinCartridgeSpec { slug: "krishi-city-event-press-portal", name: "Krishi Deck City Event & RBAC Press Portal", version: "0.5.0", summary: "Cloneable multi-city event portals with hard Cedar-isolated press contacts (zero public HTML PII leaks).", provides_model: "x_event.city_portal", required_module: "banquet-events" },
    BuiltinCartridgeSpec { slug: "krishi-festival-pledge-goals", name: "Krishi Deck Festival Pledge & Team Challenges", version: "0.5.0", summary: "Ledger-backed real-numbers kindness/meditation pledge counters & zero-PII team challenges.", provides_model: "x_festival.pledge_goal", required_module: "growth-automation" },
    BuiltinCartridgeSpec { slug: "krishi-seo-aeo-ads-ops", name: "Krishi Deck SEO/AEO llms.txt & Ads CPA Ops", version: "0.5.0", summary: "Multi-locale SEO/AEO topic clusters, llms.txt generation & Google/Meta Ads CPA linked to True Cash ROAS.", provides_model: "x_seo.article", required_module: "growth-automation" },
    BuiltinCartridgeSpec { slug: "krishi-hardware-rfq-eval", name: "Krishi Deck Hardware & Event RFQ Evaluator", version: "0.5.0", summary: "Strict Group A written-price ranking invariant, source-page citations & CE/RED/RoHS/DIN EN 13501-1 B1 gates.", provides_model: "x_rfq.supplier_quote", required_module: "inventory-mrp" },
];

/// Declarative domain vocabulary overlays per vertical profile so ONE binary adapts cleanly
/// to Restaurants, NGOs (`e.V.`), `SevaHub` chapters, Universities, Clinics, and Custom Organizations.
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
        "seva-hub-aol-de" => &[
            ("ngo", "NGO & Seva Hub"),
            ("banquet", "Courses, Retreats & Halls"),
            ("pipeline", "Sponsors & Outreach"),
            ("contacts", "Sevaks, Teachers & Donors"),
            ("projects", "Sankalpas & Live Ideas"),
            ("team", "Sevaks, Mentors & Shifts"),
            ("sign", "Consents & Agreements"),
            ("accounting", "SKR42 e.V./gGmbH & Bank"),
            ("documents", "Receipts & GoBD Vault"),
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
