//! Grounded `SupportDesk` AI turn pipeline over Statera's BYO-AI (`Claude`/`Gemini`/`Codex` CLI,
//! local `Ollama`, or BYO API key) with Lean-4-proved untrusted-context quarantine, 6-digit OTP
//! booking/order gates, contextual follow-up retrieval, and closed-loop unanswered logging.

use std::path::Path;

use serde::{Deserialize, Serialize};
use statera_core::support_desk::{
    KbEvidenceSnippet, OtpDecision, SensitiveAction, SupportToolCap, VisitorRuntimeContext,
    build_quarantined_prompt, can_ai_auto_reply, compose_compact_system_prompt,
};
use statera_store::slice9::PosTableReservationRow;
use statera_store::support_desk::{SupportSessionRow, SupportWidgetConfig, VisitorOrderSummary};

use crate::support_api::crawler_assist::try_ollama_embedding;
use crate::v3_api::ai_runner::run_byo_ai_draft;
use crate::web::AppState;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SupportReplyPlan {
    pub reply_text: String,
    pub citations: Vec<KbEvidenceSnippet>,
    pub provider: String,
    pub action_taken: String,
    pub needs_otp: bool,
    pub escalated: bool,
    pub unanswered_logged: bool,
    pub verified_bookings: Vec<PosTableReservationRow>,
    pub verified_orders: Vec<VisitorOrderSummary>,
}

fn detect_human_escalation_intent(lower: &str) -> bool {
    [
        "human", "person", "agent", "manager", "real person", "talk to someone",
        "mensch", "mitarbeiter", "geschäftsführer", "bankettleitung", "beschwerde", "anrufen",
    ]
    .iter()
    .any(|kw| lower.contains(kw))
}

fn detect_booking_intent(lower: &str) -> bool {
    [
        "booking", "reservation", "reschedule", "move my", "change my table", "cancel my table",
        "reservierung", "umbuch", "verschieb", "tisch ändern", "meine buchung",
    ]
    .iter()
    .any(|kw| lower.contains(kw))
}

fn detect_order_invoice_intent(lower: &str) -> bool {
    [
        "my order", "my invoice", "invoice status", "order status",
        "meine rechnung", "meine bestellung", "rechnungsstatus", "angebot status",
    ]
    .iter()
    .any(|kw| lower.contains(kw))
}

/// Extract a requested `HH:MM` time from visitor text (supports `"20:00"` or `"8pm"`).
fn extract_requested_time(lower: &str) -> Option<(String, String)> {
    for tok in lower.split_whitespace() {
        let clean = tok.trim_matches(|c: char| !c.is_alphanumeric() && c != ':');
        if let Some((h_s, m_s)) = clean.split_once(':')
            && let (Ok(h), Ok(m)) = (h_s.parse::<u32>(), m_s.parse::<u32>())
            && h < 24
            && m < 60
        {
            let end_h = (h + 2).min(23);
            return Some((format!("{h:02}:{m:02}"), format!("{end_h:02}:{m:02}")));
        }
        if let Some(num_s) = clean.strip_suffix("pm")
            && let Ok(mut h) = num_s.parse::<u32>()
            && (1..=12).contains(&h)
        {
            if h < 12 {
                h += 12;
            }
            let end_h = (h + 2).min(23);
            return Some((format!("{h:02}:00"), format!("{end_h:02}:00")));
        }
    }
    None
}

fn empty_plan(reply_text: String, provider: &str, action_taken: &str) -> SupportReplyPlan {
    SupportReplyPlan {
        reply_text,
        citations: Vec::new(),
        provider: provider.to_owned(),
        action_taken: action_taken.to_owned(),
        needs_otp: false,
        escalated: false,
        unanswered_logged: false,
        verified_bookings: Vec::new(),
        verified_orders: Vec::new(),
    }
}

/// Execute the grounded, Lean-proved `SupportDesk` response pipeline for an incoming visitor turn.
pub async fn process_support_visitor_turn(
    st: &AppState,
    vault_dir: &Path,
    cfg: &SupportWidgetConfig,
    session: &SupportSessionRow,
    visitor_msg: &str,
    prior_visitor_msg: Option<&str>,
    page_summary: &str,
) -> SupportReplyPlan {
    let cid = cfg.company_id;
    let is_closed = matches!(session.status.as_str(), "closed" | "resolved");
    if !can_ai_auto_reply(cfg.ai_auto_reply, session.escalated_to_human, is_closed) {
        let mut p = empty_plan(String::new(), "human_assigned", "ai_skipped_escalated_or_disabled");
        p.escalated = session.escalated_to_human;
        return p;
    }

    let lower = visitor_msg.to_ascii_lowercase();

    // 1. Immediate Human Escalation Intent
    if detect_human_escalation_intent(&lower) {
        let _ = st.pool.write(|db| {
            db.escalate_support_session(cid, session.id, "Visitor requested human team member")
        });
        st.emit_for(cid, "inbox", &format!("Support session #{} escalated to human team", session.id));
        let mut p = empty_plan(
            format!(
                "Ich verbinde Sie sofort mit unserem Team ({}). Ihre bisherige Unterhaltung wurde direkt in unseren Team-Posteingang übergeben — ein Mitarbeiter antwortet Ihnen gleich hier im Chat.",
                cfg.company_name
            ),
            "Statera SupportDesk Gate",
            "escalated_to_human",
        );
        p.escalated = true;
        return p;
    }

    // 2. OTP-Gated Booking Lookup / Live Reschedule Intent
    if cfg.booking_actions_enabled
        && detect_booking_intent(&lower)
        && crate::web::auth::enforce_module_enabled(st, cid, "reservations-host").is_ok()
    {
        let gate = st
            .pool
            .read(|db| db.check_session_otp_gate(cid, session.id, SensitiveAction::ModifyBooking))
            .unwrap_or((OtpDecision::DenyNeedsOtp, String::new()));
        if gate.0 != OtpDecision::Allow {
            let mut p = empty_plan(
                "Gern helfe ich direkt bei Ihrer Reservierung oder Umbuchung! Aus Datenschutzgründen (6-stellige OTP-Prüfung) geben Sie bitte unten kurz Ihre Buchungs-E-Mail ein — wir senden Ihnen sofort einen 6-stelligen Bestätigungscode.".to_owned(),
                "Statera OTP Verification",
                "otp_required_booking",
            );
            p.needs_otp = true;
            return p;
        }
        let bookings = st
            .pool
            .read(|db| db.list_verified_guest_reservations(cid, session.id))
            .unwrap_or_default();
        if let Some(first) = bookings.first()
            && let Some((new_s, new_e)) = extract_requested_time(&lower)
            && let Ok(updated) = st.pool.write(|db| {
                db.reschedule_pos_table_reservation_otp(
                    cid, session.id, first.id, &first.res_date, &new_s, &new_e, None,
                )
            })
        {
            st.emit_for_venue(
                cid,
                &updated.venue_name,
                "pos",
                &format!(
                    "SupportDesk OTP rescheduled reservation #{} -> {}-{}",
                    updated.id, updated.start_time, updated.end_time
                ),
            );
            let mut p = empty_plan(
                format!(
                    "Erledigt! Ihre Reservierung #{} ({}, {}, {} Personen) wurde erfolgreich auf {} ({}–{} Uhr) umgebucht und im Live-Tischplan aktualisiert.",
                    updated.id, updated.venue_name, updated.table_label, updated.party_size, updated.res_date, updated.start_time, updated.end_time
                ),
                "Statera Live POS Booking Engine",
                &format!("rescheduled_booking:{}", updated.id),
            );
            p.verified_bookings = vec![updated];
            return p;
        }
        let summary = if bookings.is_empty() {
            "Ihre E-Mail ist verifiziert, aktuell liegt jedoch keine offene Tischreservierung unter dieser Adresse vor. Möchten Sie direkt mit unserem Team sprechen?".to_owned()
        } else {
            let lines: Vec<String> = bookings
                .iter()
                .map(|b| {
                    format!(
                        "• #{} am {} ({}–{} Uhr), {} Personen, {} ({})",
                        b.id, b.res_date, b.start_time, b.end_time, b.party_size, b.table_label, b.venue_name
                    )
                })
                .collect();
            format!(
                "Ich habe Ihre verifizierte Reservierung gefunden:\n{}\n\nNutzen Sie das Umbuchungsfeld unten oder schreiben Sie z. B. „Bitte auf 20:00 Uhr verschieben“.",
                lines.join("\n")
            )
        };
        let mut p = empty_plan(summary, "Statera Live POS Booking Engine", "verified_booking_lookup");
        p.verified_bookings = bookings;
        return p;
    }

    // 3. OTP-Gated Order / Invoice Status Intent
    if detect_order_invoice_intent(&lower) {
        let gate = st
            .pool
            .read(|db| db.check_session_otp_gate(cid, session.id, SensitiveAction::LookupOrder))
            .unwrap_or((OtpDecision::DenyNeedsOtp, String::new()));
        if gate.0 != OtpDecision::Allow {
            let mut p = empty_plan(
                "Für Einblick in Ihre Bestellungen oder Rechnungen bestätigen Sie bitte kurz Ihre E-Mail-Adresse per 6-stelligem OTP-Code unten.".to_owned(),
                "Statera OTP Verification",
                "otp_required_order",
            );
            p.needs_otp = true;
            return p;
        }
        let orders = st
            .pool
            .read(|db| db.list_verified_visitor_orders(cid, session.id))
            .unwrap_or_default();
        let reply = if orders.is_empty() {
            "Unter Ihrer verifizierten E-Mail wurden keine offenen Aufträge oder Rechnungen gefunden. Soll ich unser Team hinzuziehen?".to_owned()
        } else {
            let lines: Vec<String> = orders
                .iter()
                .map(|o| {
                    format!(
                        "• {} — {},{:02} € ({}, {})",
                        o.reference,
                        o.gross_total_minor / 100,
                        o.gross_total_minor % 100,
                        o.state,
                        if o.invoiced { "berechnet" } else { "offen" }
                    )
                })
                .collect();
            format!("Aktuelle Vorgänge zu Ihrem verifizierten Konto:\n{}", lines.join("\n"))
        };
        let mut p = empty_plan(reply, "Statera Live Order Engine", "verified_order_lookup");
        p.verified_orders = orders;
        return p;
    }

    // 4. Contextual SQLite FTS5 (+ optional Ollama Embedding) Knowledge Retrieval
    let active_svc = st
        .pool
        .read(|db| db.list_service_connectors_status(cid))
        .unwrap_or_default();
    let ollama_svc = active_svc
        .iter()
        .find(|s| s.installed && s.manifest.category == "ai_local");
    // Unauthenticated public widget MUST NEVER invoke host `ai_cli` subprocesses (stateless local/API or KB only).
    let primary_ai = active_svc
        .iter()
        .find(|s| s.installed && matches!(s.manifest.category.as_str(), "ai_local" | "ai_api"));
    let q_vec = try_ollama_embedding(ollama_svc, visitor_msg).await.map(|(_, v)| v);
    let hits = st
        .pool
        .read(|db| db.search_support_kb_contextual(cid, visitor_msg, prior_visitor_msg, q_vec.as_deref(), 4))
        .unwrap_or_default();

    if hits.is_empty() {
        let _ = st
            .pool
            .write(|db| db.record_unanswered_question(cid, visitor_msg, Some(session.id)));
        st.emit_for(cid, "support", "New unanswered question queued for 1-click FAQ promotion");
        let mut p = empty_plan(
            format!(
                "Dazu habe ich noch keinen geprüften Eintrag in unserer Wissensdatenbank von {}. Ich habe Ihre Frage für unser Team vorgemerkt — klicken Sie gern auf „Mit Mensch sprechen“, dann übernimmt sofort ein Mitarbeiter.",
                cfg.company_name
            ),
            "Statera Grounded KB Gate",
            "logged_unanswered_question",
        );
        p.unanswered_logged = true;
        return p;
    }

    // 5. Lean-Proved Quarantined Prompt -> BYO-AI (or instant grounded FTS5 fallback)
    let active_tools = vec![
        SupportToolCap::KnowledgeSearch,
        SupportToolCap::EmailOtpVerify,
        SupportToolCap::EscalateToHuman,
    ];
    let sys_prefix = compose_compact_system_prompt(&cfg.company_name, "widget", &active_tools);
    let v_ctx = VisitorRuntimeContext {
        visitor_name: session.visitor_name.clone(),
        visitor_email: session.visitor_email.clone(),
        otp_verified: !session.otp_verified_email.is_empty(),
        page_url: session.page_url.clone(),
        page_title: session.page_title.clone(),
        page_summary: page_summary.chars().take(240).collect(),
    };
    let quarantined = build_quarantined_prompt(&sys_prefix, &hits, Some(&v_ctx), visitor_msg);
    let rendered_prompt = quarantined
        .iter()
        .map(|m| m.content.as_str())
        .collect::<Vec<_>>()
        .join("\n\n");

    let (reply_text, provider) = if let Some(svc) = primary_ai {
        let pulse = st.pool.read(|db| db.compute_ops_live_pulse(cid)).ok();
        let prof = st.pool.read(|db| db.list_company_modules(cid).map(|m| m.active_profile)).ok().flatten();
        let kb_pairs: Vec<(String, String)> =
            hits.iter().map(|h| (h.title.clone(), h.snippet.clone())).collect();
        if let Some(p) = pulse {
            let outcome = run_byo_ai_draft(
                vault_dir, cid, Some(svc), prof.as_deref(), "support_reply", &rendered_prompt, &p, &kb_pairs,
            )
            .await;
            if outcome.mode == "local_deterministic_fallback" {
                (synthesize_grounded_reply(&hits), "Statera Built-In Knowledge Base".to_owned())
            } else {
                (outcome.draft, outcome.provider)
            }
        } else {
            (synthesize_grounded_reply(&hits), "Statera Built-In Knowledge Base".to_owned())
        }
    } else {
        (synthesize_grounded_reply(&hits), "Statera Built-In Knowledge Base".to_owned())
    };

    let mut p = empty_plan(reply_text, &provider, "kb_grounded_answer");
    p.citations = hits;
    p
}

fn synthesize_grounded_reply(hits: &[KbEvidenceSnippet]) -> String {
    let mut parts = Vec::new();
    for h in hits.iter().take(2) {
        parts.push(format!("**{}**\n{}", h.title, h.snippet.trim()));
    }
    format!(
        "{}\n\nHilft das weiter? Sie können die Frage als gelöst markieren oder jederzeit direkt mit unserem Team sprechen.",
        parts.join("\n\n")
    )
}
