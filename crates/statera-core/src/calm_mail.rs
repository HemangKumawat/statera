//! Non-destructive HEY-style Calm Mail domain kernel mirroring `proof/CalmMail.lean`.
//!
//! Binding invariants:
//! - Automatic heuristics NEVER block or silently delete mail; suspected cold
//!   pitches from unscreened senders route strictly to visible `ProbableSpam`.
//! - Only an explicit human block action moves a sender to `Spam`, retroactively
//!   moving existing threads and routing all future incoming messages to `Spam`
//!   (still searchable and 100% reversible).
//! - Invoices/receipts routed to `PaperTrail` preserve their `GoBD` archival flag.

use serde::{Deserialize, Serialize};

/// HEY-inspired Calm Mail triage bucket (zero destructive `deleted` state).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MailBucket {
    /// First-time senders awaiting a calm 1-click Yes/No screening decision.
    Screener,
    /// Important real humans (guests, staff, event clients, partners).
    Imbox,
    /// Newsletters, promos, updates to read casually.
    TheFeed,
    /// Invoices, receipts, confirmations, GoBD-archived paperwork.
    PaperTrail,
    /// Suspected unsolicited pitches — visible, searchable, NEVER auto-blocked.
    ProbableSpam,
    /// Explicitly human-blocked senders (existing + all future incoming, reversible).
    Spam,
}

impl MailBucket {
    /// Stable SQL/API string representation.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Screener => "screener",
            Self::Imbox => "imbox",
            Self::TheFeed => "the_feed",
            Self::PaperTrail => "paper_trail",
            Self::ProbableSpam => "probable_spam",
            Self::Spam => "spam",
        }
    }

    /// Parses a bucket name, defaulting unknown values safely to `Screener`.
    pub fn parse(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "imbox" => Self::Imbox,
            "the_feed" | "feed" => Self::TheFeed,
            "paper_trail" | "papertrail" => Self::PaperTrail,
            "probable_spam" | "probablespam" => Self::ProbableSpam,
            "spam" => Self::Spam,
            _ => Self::Screener,
        }
    }
}

/// Persistent per-sender decision controlled by human triage.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SenderRule {
    /// No explicit human screening decision yet.
    Unscreened,
    /// Screened in to Imbox.
    AllowImbox,
    /// Screened in to The Feed.
    AllowFeed,
    /// Screened in to Paper Trail (`GoBD` Vault).
    AllowPaperTrail,
    /// Explicitly blocked by a human -> existing + future mail routed to `Spam`.
    HumanBlockedSpam,
}

impl SenderRule {
    /// Stable SQL/API string representation.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Unscreened => "unscreened",
            Self::AllowImbox => "allow_imbox",
            Self::AllowFeed => "allow_feed",
            Self::AllowPaperTrail => "allow_paper_trail",
            Self::HumanBlockedSpam => "human_blocked_spam",
        }
    }

    /// Parses a stored rule string.
    pub fn parse(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "allow_imbox" => Self::AllowImbox,
            "allow_feed" => Self::AllowFeed,
            "allow_paper_trail" => Self::AllowPaperTrail,
            "human_blocked_spam" => Self::HumanBlockedSpam,
            _ => Self::Unscreened,
        }
    }

    /// Converts an approved screening destination bucket into its [`SenderRule`].
    pub const fn from_screen_bucket(bucket: MailBucket) -> Self {
        match bucket {
            MailBucket::TheFeed => Self::AllowFeed,
            MailBucket::PaperTrail => Self::AllowPaperTrail,
            MailBucket::Imbox | MailBucket::Screener | MailBucket::ProbableSpam => Self::AllowImbox,
            MailBucket::Spam => Self::HumanBlockedSpam,
        }
    }
}

/// HEY calm workflow stack flag on an individual thread/message.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CalmWorkflowFlag {
    /// No special stack.
    None,
    /// Queued for the batch "Focus & Reply" stack.
    ReplyLater,
    /// Parked temporarily in "Set Aside" for quick reference.
    SetAside,
    /// Scheduled to resurface automatically ("Bubble Up").
    BubbleUp,
}

impl CalmWorkflowFlag {
    /// Stable SQL/API string representation.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::ReplyLater => "reply_later",
            Self::SetAside => "set_aside",
            Self::BubbleUp => "bubble_up",
        }
    }

    /// Parses a workflow flag string.
    pub fn parse(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "reply_later" => Self::ReplyLater,
            "set_aside" => Self::SetAside,
            "bubble_up" => Self::BubbleUp,
            _ => Self::None,
        }
    }
}

/// Content heuristic signals extracted from an incoming message (advisory only;
/// can NEVER auto-block a sender to `Spam`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct HeuristicSignals {
    /// Message exhibits cold sales pitch / unsolicited mass outreach markers.
    pub looks_like_cold_pitch: bool,
    /// Message exhibits invoice, receipt, tax, or booking confirmation markers.
    pub looks_like_invoice_or_receipt: bool,
    /// Message exhibits newsletter / digest markers.
    pub looks_like_newsletter: bool,
}

/// Deterministic German + English keyword classifier for unscreened incoming mail.
pub fn detect_heuristic_signals(sender_email: &str, text: &str) -> HeuristicSignals {
    const COLD_PITCH_MARKERS: &[&str] = &[
        "seo audit",
        "backlink",
        "guest post",
        "kaltakquise",
        "lead generation",
        "rank #1 on google",
        "quick 15-min call",
        "boost your rankings",
        "crypto investment",
        "buy followers",
        "webdesign angebot",
        "kostenlose website-analyse",
        "marketing agency pitch",
        "cold outreach",
    ];
    const INVOICE_MARKERS: &[&str] = &[
        "rechnung",
        "invoice",
        "quittung",
        "receipt",
        "beleg",
        "lieferschein",
        "zahlungsbestätigung",
        "payment confirmation",
        "buchungsbestätigung",
        "datev",
        "ust-id",
    ];
    const NEWSLETTER_MARKERS: &[&str] = &[
        "unsubscribe",
        "abmelden",
        "newsletter",
        "weekly digest",
        "wochenrückblick",
        "mailing list",
    ];

    let lower_body = text.to_ascii_lowercase();
    let lower_sender = sender_email.to_ascii_lowercase();

    let looks_like_cold_pitch = COLD_PITCH_MARKERS
        .iter()
        .any(|m| lower_body.contains(m))
        || lower_sender.starts_with("sales-blast@")
        || lower_sender.contains("coldpitch");

    let looks_like_invoice_or_receipt = INVOICE_MARKERS
        .iter()
        .any(|m| lower_body.contains(m))
        || lower_sender.starts_with("billing@")
        || lower_sender.starts_with("rechnung@")
        || lower_sender.starts_with("invoices@");

    let looks_like_newsletter = NEWSLETTER_MARKERS
        .iter()
        .any(|m| lower_body.contains(m))
        || lower_sender.starts_with("newsletter@")
        || lower_sender.starts_with("news@");

    HeuristicSignals {
        looks_like_cold_pitch,
        looks_like_invoice_or_receipt,
        looks_like_newsletter,
    }
}

/// Routes an incoming message identically to `Statera.CalmMail.routeIncoming`.
///
/// Guarantees:
/// - `SenderRule::Unscreened` NEVER returns [`MailBucket::Spam`]; cold pitches
///   land in visible, searchable [`MailBucket::ProbableSpam`].
/// - `SenderRule::HumanBlockedSpam` ALWAYS returns [`MailBucket::Spam`].
pub const fn route_incoming(rule: SenderRule, signals: HeuristicSignals) -> MailBucket {
    match rule {
        SenderRule::HumanBlockedSpam => MailBucket::Spam,
        SenderRule::AllowImbox => MailBucket::Imbox,
        SenderRule::AllowFeed => MailBucket::TheFeed,
        SenderRule::AllowPaperTrail => MailBucket::PaperTrail,
        SenderRule::Unscreened => {
            if signals.looks_like_cold_pitch {
                MailBucket::ProbableSpam
            } else if signals.looks_like_invoice_or_receipt {
                MailBucket::PaperTrail
            } else if signals.looks_like_newsletter {
                MailBucket::TheFeed
            } else {
                MailBucket::Screener
            }
        }
    }
}

/// Normalizes a sender key (lowercased email, or fallback `contact#<id>`).
pub fn normalize_sender_key(email_lower: &str, contact_id: u64) -> String {
    let trimmed = email_lower.trim().to_ascii_lowercase();
    if trimmed.is_empty() {
        format!("contact#{contact_id}")
    } else {
        trimmed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unscreened_cold_pitch_routes_to_probable_spam_never_spam() {
        let sig = detect_heuristic_signals(
            "pitch@agency.example",
            "Hi! Free SEO audit and backlink package — book a quick 15-min call!",
        );
        assert!(sig.looks_like_cold_pitch);
        let bucket = route_incoming(SenderRule::Unscreened, sig);
        assert_eq!(bucket, MailBucket::ProbableSpam);
        assert_ne!(bucket, MailBucket::Spam);
    }

    #[test]
    fn human_blocked_sender_always_routes_future_incoming_to_spam() {
        let normal_sig = detect_heuristic_signals(
            "blocked@vendor.example",
            "Hello, checking in on your event booking",
        );
        assert_eq!(
            route_incoming(SenderRule::HumanBlockedSpam, normal_sig),
            MailBucket::Spam
        );
    }

    #[test]
    fn invoices_route_to_paper_trail_and_newsletters_to_feed() {
        let inv = detect_heuristic_signals(
            "rechnung@lieferant.de",
            "Anbei Ihre Rechnung #2026-441 inkl. USt-ID.",
        );
        assert_eq!(
            route_incoming(SenderRule::Unscreened, inv),
            MailBucket::PaperTrail
        );

        let news = detect_heuristic_signals(
            "newsletter@gastro-news.de",
            "Wochenrückblick Gastronomie — zum Abmelden hier klicken",
        );
        assert_eq!(
            route_incoming(SenderRule::Unscreened, news),
            MailBucket::TheFeed
        );

        let guest = detect_heuristic_signals(
            "anna.mueller@example.de",
            "Guten Tag, wir möchten eine Hochzeit für 80 Gäste anfragen.",
        );
        assert_eq!(
            route_incoming(SenderRule::Unscreened, guest),
            MailBucket::Screener
        );
    }
}
