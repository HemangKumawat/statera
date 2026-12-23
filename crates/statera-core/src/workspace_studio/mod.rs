//! Workspace Studio & Nonprofit Tools Directory (`workspace-studio` Ring-1 plugin).
//!
//! Pure, `#![forbid(unsafe_code)]` catalog of an organization's 6-pillar Best-Practice
//! Baseline, 28 verified 2026 Nonprofit & Self-Hosted Org tools (zero overlap with free included
//! Google Workspace tools), and privacy-safe Master Volunteer Drive Guide renderer.

mod catalog;

pub use catalog::{NONPROFIT_TOOLS_CATALOG, NonprofitToolSpec};

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize)]
pub struct BaselinePillarSpec {
    pub id: &'static str,
    pub order: u8,
    pub title: &'static str,
    pub tagline: &'static str,
    pub agreed_practice: &'static str,
    pub why_people_love_it: &'static str,
    pub tools: &'static [&'static str],
}

pub const BEST_PRACTICE_BASELINE: &[BaselinePillarSpec] = &[
    BaselinePillarSpec {
        id: "bp-01-shared-drives",
        order: 1,
        title: "01 · One Team Home (Shared Drives, Never Lost Files)",
        tagline: "Every city and community team uses the same 4-folder rhythm with zero hunting through old emails or personal Drives.",
        agreed_practice: "Work inside 5 role-based Shared Drives (01-Course-Kits, 02-Brand-Media, 03-Teacher-Resources, 04-City-Centers, 05-Admin-Grants). Every city folder shares the exact same shape: 01-Courses, 02-Flyers-Media, 03-Venues-Ops, 04-Archive.",
        why_people_love_it: "Walk into Munich's folder from Berlin and instantly know where flyers, checklists, and venue contacts live. Nobody ever loses work when a volunteer takes a break.",
        tools: &["Shared Drives (100 TB included $0)", "Workspace Templates Gallery"],
    },
    BaselinePillarSpec {
        id: "bp-02-collab-inbox",
        order: 2,
        title: "02 · Calm Team Inboxes (Zero Shared Passwords)",
        tagline: "See who already answered a participant email at a glance right inside normal Gmail.",
        agreed_practice: "Use Google Groups Collaborative Inboxes for team/course addresses (team@, info@, chapter@). Members sign in with their own organization Google Workspace account and click Assign to me / Done.",
        why_people_love_it: "Zero double replies to participants, zero hunting for shared passwords, and zero annoying Google sign-in challenges when traveling.",
        tools: &["Google Groups Collaborative Inbox ($0)"],
    },
    BaselinePillarSpec {
        id: "bp-03-natural-meetings",
        order: 3,
        title: "03 · Effortless Scheduling & Recordings",
        tagline: "One calendar booking link and automatic meeting notes without paying for extra Zoom licenses.",
        agreed_practice: "Standardize on Google Meet + Calendar Appointment Schedules for teacher calls and course intros, with Statera Meeting Intelligence for transcripts and promise follow-ups.",
        why_people_love_it: "No 40-minute Zoom cutoffs, zero scheduling ping-pong, and clear meeting notes everyone can find.",
        tools: &["Google Meet ($0)", "Calendar Appointment Schedules ($0)", "Statera Meeting Intelligence"],
    },
    BaselinePillarSpec {
        id: "bp-04-private-ai-commons",
        order: 4,
        title: "04 · Private Everyday AI (Included Free First)",
        tagline: "Use Google's $0 Enterprise NotebookLM and Gemini before paying for or self-hosting weaker clones.",
        agreed_practice: "Give every teacher and city volunteer a 2-minute guide to private Enterprise NotebookLM + Gemini (zero training on org data) and Claude for Nonprofits (75% off) for deep writing and coding. Keep Tier-1 strict confidential documents strictly on self-hosted/local models.",
        why_people_love_it: "Members summarize handbooks, draft multilingual emails, and answer team questions in seconds with zero extra accounts.",
        tools: &["NotebookLM Enterprise ($0)", "Gemini App ($0)", "Claude for Nonprofits (75% off)"],
    },
    BaselinePillarSpec {
        id: "bp-05-brand-and-reach",
        order: 5,
        title: "05 · Instant Beautiful Flyers & Free Search Reach",
        tagline: "Create crisp, on-brand flyers in 3 minutes and let search grants send visitors straight to local programs.",
        agreed_practice: "Unlock Canva Pro for Nonprofits (50 free seats with shared logos, fonts, and templates across chapter design heads) and channel Google Ad Grants ($10,000/month free Search ads) + YouTube Nonprofit toward local programs.",
        why_people_love_it: "City volunteers stop starting flyers from blank pages and reach far more people without spending donation money on ads.",
        tools: &["Canva Pro Nonprofit (50 Free Seats)", "Google Ad Grants ($10k/mo)", "YouTube Nonprofit"],
    },
    BaselinePillarSpec {
        id: "bp-06-systemic-commons",
        order: 6,
        title: "06 · Build Once, Empower Every City (Systemic Commons)",
        tagline: "When one tech contributor builds an automation or self-hosts an org tool, every chapter benefits automatically.",
        agreed_practice: "Host zero-overlap open-source org tools once on free Nonprofit cloud credits (Listmonk, Social Autopilot Bridge, Shlink, Pretix, DocuSeal, Umami, Vaultwarden) and publish reusable AI skills so every city improves together.",
        why_people_love_it: "Tech contributors see their work multiply across every chapter and site instead of sitting forgotten on one laptop.",
        tools: &["Statera Agent Hub (MCP)", "GitHub Nonprofit Team", "Azure/AWS $2k Nonprofit Credits"],
    },
];

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct StewardEntry {
    pub name: String,
    pub email: String,
    pub role_title: String,
    pub approved_by: String,
    pub approved_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct PendingStewardRequest {
    pub name: String,
    pub email: String,
    pub role_title: String,
    pub note: String,
    pub requested_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ResolvedToolView {
    pub id: String,
    pub name: String,
    pub category: String,
    pub pricing_tier: String,
    pub cost: String,
    pub status: String,
    pub multi_head_capable: bool,
    pub provider: String,
    pub offer: String,
    pub signal_match: String,
    pub apply_path: String,
    pub steward_scope_hint: String,
    pub stewards: Vec<StewardEntry>,
    pub pending: Vec<PendingStewardRequest>,
}

type SectionFilter = (&'static str, fn(&ResolvedToolView) -> bool);

/// Render the live Master Volunteer Drive Guide Markdown, scrubbing personal emails in privacy mode.
/// Mirrors `Statera.GoogleWorkspaceSso.drive_guide_privacy_always_scrubs_emails`.
#[must_use]
pub fn render_volunteer_drive_guide_markdown(tools: &[ResolvedToolView], privacy: bool) -> String {
    let mut out = String::with_capacity(8192);
    out.push_str("# Organization Master AI, Design & Nonprofit Tools Guide (2026)\n\n");
    out.push_str("> **Always up to date:** Generated live from your Statera Workspace Studio.\n");
    out.push_str("> Want to step up and steward or host any tool for your organization or local chapter? Sign in with your organization account and click **Volunteer to Manage / Host**.\n\n");

    let sections: [SectionFilter; 4] = [
        ("1. Active & In-Progress Tools Today (Ready to Use or Request Access)", |t| {
            t.status == "active" || t.status == "setting_up"
        }),
        ("2. $0 Free Nonprofit Programs Ready to Claim", |t| {
            t.status != "active" && t.status != "setting_up" && t.pricing_tier == "free"
        }),
        ("3. Reduced-Price Nonprofit & Community Programs", |t| {
            t.status != "active" && t.status != "setting_up" && t.pricing_tier == "reduced"
        }),
        (
            "4. Self-Hostable Open-Source Org Tools ($0 Per Seat · Host Once on Free Nonprofit Cloud Credits)",
            |t| t.status != "active" && t.status != "setting_up" && t.pricing_tier == "self_host",
        ),
    ];

    for (heading, pred) in sections {
        out.push_str("## ");
        out.push_str(heading);
        out.push_str("\n\n");
        let matched: Vec<&ResolvedToolView> = tools.iter().filter(|t| pred(t)).collect();
        if matched.is_empty() {
            out.push_str("_None in this section right now._\n\n");
            continue;
        }
        for t in matched {
            out.push_str("### ");
            out.push_str(&t.name);
            out.push_str(" (`");
            out.push_str(&t.cost);
            out.push_str("`)\n");
            out.push_str("- **What it gives us:** ");
            out.push_str(&t.offer);
            out.push('\n');
            out.push_str("- **Why it fits:** ");
            out.push_str(&t.signal_match);
            out.push('\n');
            out.push_str("- **How to unlock / host:** ");
            out.push_str(&t.apply_path);
            out.push('\n');
            if t.stewards.is_empty() {
                out.push_str("- **Managing steward:** _Open — click Volunteer to Manage / Host in Workspace & Tools_\n\n");
            } else {
                let labels: Vec<String> = t
                    .stewards
                    .iter()
                    .map(|s| {
                        if privacy {
                            format!("{} ({} · contact visible when signed in)", s.name, s.role_title)
                        } else {
                            format!("{} — {} (`{}`)", s.name, s.role_title, s.email)
                        }
                    })
                    .collect();
                out.push_str("- **Managing steward(s):** ");
                out.push_str(&labels.join("; "));
                out.push_str("\n\n");
            }
        }
    }
    out
}
