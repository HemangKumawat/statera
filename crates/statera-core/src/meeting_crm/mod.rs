//! Native Meeting CRM Core Engine (clean-room Rust kernel, inspired by MIT `kairothq/meeting-crm`).
//!
//! Mirrors `proof/MeetingCrmSafety.lean` 1-to-1:
//! - Hard private-meeting isolation across Ask, Daily Brief, Weekly Digest, Recaps, Intro Graph & MCP.
//! - Deterministic transcript parser & extractor (`extract.rs`).
//! - Two-way Promise Ledger (`i_owe` / `they_owe`) with snooze wake transitions.
//! - Safe Call Recap Email gate (Review Mode ON & Client Sending OFF by default + DND guard).
//! - Warmest Intro Path solver (Dijkstra over co-attendance strength).

#![forbid(unsafe_code)]

mod extract;

pub use extract::{
    ExtractedMeetingIntel, ExtractedParticipant, ExtractedPromise, ExtractedScorecard,
    TranscriptTurn, chunk_transcript, extract_meeting_intelligence, parse_transcript_turns,
};

use std::cmp::Ordering;
use std::collections::{BinaryHeap, HashMap};

use serde::{Deserialize, Serialize};

pub const DEFAULT_RECAP_TEMPLATE: &str = "Hi {name},\n\n\
Great speaking with you about {meeting_title}.\n\n\
Summary:\n{summary}\n\n\
What I will send next:\n{my_tasks}\n\n\
Next steps on your side:\n{their_tasks}\n\n\
Best regards,\n{sender_name}";

const PRIVATE_KEYWORDS: &[&str] = &[
    "private",
    "therapy",
    "therapist",
    "family",
    "personal",
    "medical",
    "doctor",
    "confidential",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RecapDecision {
    BlockedPrivate,
    BlockedDnd,
    BlockedNoRecipient,
    SafeDraft,
    QueueLiveSend,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "Mirrors proof/MeetingCrmSafety.lean::decideRecapDispatch 1-to-1"
)]
pub struct RecapGateInput {
    pub is_private: bool,
    pub global_dnd: bool,
    pub email_dnd: bool,
    pub has_recipient: bool,
    pub client_sending_enabled: bool,
    pub review_mode_on: bool,
    pub send_now_requested: bool,
    pub smtp_live: bool,
}

/// Lean-4-proved recap dispatch gate (`proof/MeetingCrmSafety.lean::decideRecapDispatch`).
#[must_use]
pub const fn decide_recap_dispatch(inp: RecapGateInput) -> RecapDecision {
    if inp.is_private {
        RecapDecision::BlockedPrivate
    } else if inp.global_dnd || inp.email_dnd {
        RecapDecision::BlockedDnd
    } else if !inp.has_recipient {
        RecapDecision::BlockedNoRecipient
    } else if inp.client_sending_enabled
        && !inp.review_mode_on
        && inp.send_now_requested
        && inp.smtp_live
    {
        RecapDecision::QueueLiveSend
    } else {
        RecapDecision::SafeDraft
    }
}

/// Clamp scorecard overall rating strictly to `[1, 10]` (`proof/MeetingCrmSafety.lean::clampScorecard`).
#[must_use]
pub fn clamp_scorecard(raw: i64) -> u8 {
    u8::try_from(raw.clamp(1, 10)).unwrap_or(5)
}

/// Snooze wake state transition (`proof/MeetingCrmSafety.lean::wakeSnoozed`).
#[must_use]
pub fn wake_snoozed_status(status: &str, snooze_until_iso: &str, today_iso: &str) -> &'static str {
    match status {
        "done" => "done",
        "dropped" => "dropped",
        "snoozed" => {
            let trimmed = snooze_until_iso.trim();
            let day_part = trimmed.get(0..10).unwrap_or("");
            let is_iso_day = day_part.len() == 10
                && day_part.as_bytes()[4] == b'-'
                && day_part.as_bytes()[7] == b'-'
                && day_part
                    .chars()
                    .enumerate()
                    .all(|(i, c)| i == 4 || i == 7 || c.is_ascii_digit());
            if !is_iso_day || day_part <= today_iso {
                "open"
            } else {
                "snoozed"
            }
        }
        _ => "open",
    }
}

/// Auto-detect private sessions from tags or title so sensitive calls default to private.
#[must_use]
pub fn detect_private_session(title: &str, tags: &[String]) -> bool {
    let tl = title.to_ascii_lowercase();
    if tl.starts_with("[private]") || tl.contains("therapy") || tl.contains("therapist") {
        return true;
    }
    tags.iter().any(|t| {
        let low = t.trim().to_ascii_lowercase();
        PRIVATE_KEYWORDS.iter().any(|kw| low == *kw)
    })
}

/// Normalize a promise line into a clean recap bullet (stripping leading `"Name will "` / `"I'll "` prefixes).
#[must_use]
pub fn task_bullet(raw: &str) -> String {
    let trimmed = raw.trim().trim_start_matches(['-', '*', '•', ' ']);
    let stripped = strip_leading_actor(trimmed);
    let mut chars = stripped.chars();
    match chars.next() {
        Some(first) => format!("- {}{}", first.to_uppercase(), chars.as_str()),
        None => String::new(),
    }
}

fn strip_leading_actor(s: &str) -> &str {
    for prefix in [
        "I'll ", "I will ", "We'll ", "We will ", "i'll ", "i will ", "we'll ", "we will ",
    ] {
        if let Some(rest) = s.strip_prefix(prefix) {
            return rest.trim();
        }
    }
    if let Some((lead, rest)) = s.split_once(" will ")
        && lead.split_whitespace().count() <= 2
        && lead.chars().next().is_some_and(char::is_uppercase)
    {
        return rest.trim();
    }
    s
}

/// Render a safe call recap email body from template placeholders.
#[must_use]
pub fn fill_recap_template(
    template: &str,
    recipient_name: &str,
    meeting_title: &str,
    summary: &str,
    their_tasks: &[String],
    my_tasks: &[String],
    sender_name: &str,
) -> String {
    let tpl = if template.trim().is_empty() {
        DEFAULT_RECAP_TEMPLATE
    } else {
        template
    };
    let format_bullets = |items: &[String]| -> String {
        let lines: Vec<String> = items
            .iter()
            .map(|t| task_bullet(t))
            .filter(|l| !l.is_empty())
            .collect();
        if lines.is_empty() {
            "- None".to_owned()
        } else {
            lines.join("\n")
        }
    };
    let first_name = recipient_name.split_whitespace().next().unwrap_or("there");
    tpl.replace("{name}", first_name)
        .replace("{meeting_title}", meeting_title.trim())
        .replace("{summary}", summary.trim())
        .replace("{my_tasks}", &format_bullets(my_tasks))
        .replace("{their_tasks}", &format_bullets(their_tasks))
        .replace(
            "{sender_name}",
            if sender_name.trim().is_empty() { "Team" } else { sender_name.trim() },
        )
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IntroEdge {
    pub from_contact_id: u64,
    pub to_contact_id: u64,
    pub strength: f64,
    pub shared_meetings: u32,
    pub sample_meeting_title: String,
    pub meeting_private: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IntroHop {
    pub from_contact_id: u64,
    pub to_contact_id: u64,
    pub strength: f64,
    pub shared_meetings: u32,
    pub sample_meeting_title: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IntroPath {
    pub from_contact_id: u64,
    pub to_contact_id: u64,
    pub total_warmth: f64,
    pub hops: Vec<IntroHop>,
}

#[derive(Debug, Clone)]
struct DijkState {
    cost: f64,
    node: u64,
    depth: usize,
}
impl PartialEq for DijkState {
    fn eq(&self, other: &Self) -> bool {
        self.cost.to_bits() == other.cost.to_bits() && self.node == other.node
    }
}
impl Eq for DijkState {}
impl Ord for DijkState {
    fn cmp(&self, other: &Self) -> Ordering {
        other.cost.total_cmp(&self.cost).then_with(|| self.node.cmp(&other.node))
    }
}
impl PartialOrd for DijkState {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// Find the warmest multi-hop introduction path between two contacts using Dijkstra over co-attendance edges.
/// Mirrors `proof/MeetingCrmSafety.lean::introEdgeEligible` (strictly excludes private meetings & self-loops).
#[must_use]
pub fn find_warmest_intro_path(
    edges: &[IntroEdge],
    from_id: u64,
    to_id: u64,
    max_hops: usize,
) -> Option<IntroPath> {
    if from_id == to_id || max_hops == 0 {
        return None;
    }
    let mut adj: HashMap<u64, Vec<IntroHop>> = HashMap::new();
    for e in edges {
        if e.meeting_private || e.from_contact_id == e.to_contact_id {
            continue;
        }
        let strength = e.strength.clamp(0.05, 1.0);
        adj.entry(e.from_contact_id).or_default().push(IntroHop {
            from_contact_id: e.from_contact_id,
            to_contact_id: e.to_contact_id,
            strength,
            shared_meetings: e.shared_meetings,
            sample_meeting_title: e.sample_meeting_title.clone(),
        });
        adj.entry(e.to_contact_id).or_default().push(IntroHop {
            from_contact_id: e.to_contact_id,
            to_contact_id: e.from_contact_id,
            strength,
            shared_meetings: e.shared_meetings,
            sample_meeting_title: e.sample_meeting_title.clone(),
        });
    }

    let mut dist: HashMap<(u64, usize), f64> = HashMap::new();
    let mut prev: HashMap<(u64, usize), (IntroHop, usize)> = HashMap::new();
    let mut heap = BinaryHeap::new();
    dist.insert((from_id, 0), 0.0);
    heap.push(DijkState { cost: 0.0, node: from_id, depth: 0 });

    let mut best_goal: Option<(f64, usize)> = None;
    while let Some(DijkState { cost, node, depth }) = heap.pop() {
        if node == to_id {
            best_goal = Some((cost, depth));
            break;
        }
        if depth >= max_hops || cost > *dist.get(&(node, depth)).unwrap_or(&f64::INFINITY) {
            continue;
        }
        if let Some(neighbors) = adj.get(&node) {
            for hop in neighbors {
                let next_depth = depth + 1;
                let step_cost = -hop.strength.ln() + 0.02;
                let next_cost = cost + step_cost;
                if next_cost < *dist.get(&(hop.to_contact_id, next_depth)).unwrap_or(&f64::INFINITY) {
                    dist.insert((hop.to_contact_id, next_depth), next_cost);
                    prev.insert((hop.to_contact_id, next_depth), (hop.clone(), depth));
                    heap.push(DijkState {
                        cost: next_cost,
                        node: hop.to_contact_id,
                        depth: next_depth,
                    });
                }
            }
        }
    }

    let (_, mut cur_depth) = best_goal?;
    let mut hops = Vec::new();
    let mut cur = to_id;
    let mut warmth = 1.0_f64;
    while cur != from_id || cur_depth > 0 {
        let (hop, prev_depth) = prev.get(&(cur, cur_depth))?.clone();
        warmth *= hop.strength;
        cur = hop.from_contact_id;
        cur_depth = prev_depth;
        hops.push(hop);
    }
    hops.reverse();
    Some(IntroPath {
        from_contact_id: from_id,
        to_contact_id: to_id,
        total_warmth: (warmth * 1000.0).round() / 1000.0,
        hops,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recap_gate_enforces_lean_invariants() {
        let base = RecapGateInput {
            is_private: false,
            global_dnd: false,
            email_dnd: false,
            has_recipient: true,
            client_sending_enabled: true,
            review_mode_on: false,
            send_now_requested: true,
            smtp_live: true,
        };
        assert_eq!(decide_recap_dispatch(RecapGateInput { is_private: true, ..base }), RecapDecision::BlockedPrivate);
        assert_eq!(decide_recap_dispatch(RecapGateInput { global_dnd: true, ..base }), RecapDecision::BlockedDnd);
        assert_eq!(decide_recap_dispatch(RecapGateInput { email_dnd: true, ..base }), RecapDecision::BlockedDnd);
        assert_eq!(decide_recap_dispatch(RecapGateInput { has_recipient: false, ..base }), RecapDecision::BlockedNoRecipient);
        assert_eq!(decide_recap_dispatch(RecapGateInput { client_sending_enabled: false, ..base }), RecapDecision::SafeDraft);
        assert_eq!(decide_recap_dispatch(RecapGateInput { review_mode_on: true, ..base }), RecapDecision::SafeDraft);
        assert_eq!(decide_recap_dispatch(RecapGateInput { smtp_live: false, ..base }), RecapDecision::SafeDraft);
        assert_eq!(decide_recap_dispatch(base), RecapDecision::QueueLiveSend);
    }

    #[test]
    fn extractor_parses_promises_scorecard_and_privacy() {
        let transcript = "[00:01] Hemang: Thanks for joining Anna. Our banquet package price is 4800 EUR.\n\
                          [00:02] Anna Weber: That works. We decided to book the garden hall. I'll send the guest list by Friday.\n\
                          [00:03] Hemang: Great, I'll send the DIN 5008 quote tomorrow. Next step is our tasting call on 2026-12-22.";
        let intel = extract_meeting_intelligence("Garden Hall Banquet Discovery", transcript, "Hemang", &[]);
        assert!(!intel.auto_private);
        assert!(intel.scorecard.price_discussed);
        assert!(intel.scorecard.next_step_locked);
        assert_eq!(intel.scorecard.next_step_date, "2026-12-22");
        assert!((1..=10).contains(&intel.scorecard.overall));
        assert!(intel.promises.iter().any(|p| p.direction == "i_owe"));
        assert!(intel.promises.iter().any(|p| p.direction == "they_owe"));
        assert_ne!(intel.decisions.len(), 0);

        let priv_intel = extract_meeting_intelligence("Weekly check-in", "Notes", "Hemang", &["therapy".to_owned()]);
        assert!(priv_intel.auto_private);
    }

    #[test]
    fn intro_path_skips_private_edges_and_picks_warmest_route() {
        let edges = vec![
            IntroEdge { from_contact_id: 1, to_contact_id: 3, strength: 0.99, shared_meetings: 5, sample_meeting_title: "Therapy".to_owned(), meeting_private: true },
            IntroEdge { from_contact_id: 1, to_contact_id: 2, strength: 0.8, shared_meetings: 3, sample_meeting_title: "Kickoff".to_owned(), meeting_private: false },
            IntroEdge { from_contact_id: 2, to_contact_id: 3, strength: 0.75, shared_meetings: 2, sample_meeting_title: "Partner sync".to_owned(), meeting_private: false },
        ];
        let path = find_warmest_intro_path(&edges, 1, 3, 4).expect("path via 2");
        assert_eq!(path.hops.len(), 2);
        assert_eq!(path.hops[0].to_contact_id, 2);
        assert_eq!(path.hops[1].to_contact_id, 3);
        assert!((path.total_warmth - 0.6).abs() < 0.01);
    }

    #[test]
    fn recap_bullets_strip_redundant_prefixes() {
        assert_eq!(task_bullet("I'll send the contract tomorrow"), "- Send the contract tomorrow");
        assert_eq!(task_bullet("Anna will share the guest list"), "- Share the guest list");
        let body = fill_recap_template(
            DEFAULT_RECAP_TEMPLATE,
            "Anna Weber",
            "Garden Hall",
            "Agreed on package.",
            &["Anna will share the guest list".to_owned()],
            &["I'll send the quote".to_owned()],
            "Hemang",
        );
        assert!(body.contains("Hi Anna,"));
        assert!(body.contains("- Send the quote"));
        assert!(body.contains("- Share the guest list"));
    }
}
