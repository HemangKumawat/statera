//! Phase 18 Integration Tests — Deep NGO Operating System:
//! - Strict vertical isolation (`hospitality-de` 403s NGO routes; `ngo-verein-de` enables 6 NGO modules & blocks hospitality modules)
//! - SKR42 donation receipts (`<= €300` simplified, `> €300` formal, `wirtschaftlich` refused)
//! - Restricted grant 4-sphere isolation & budget conservation (`§ 55 AO`)
//! - Volunteer stipend caps (`§ 3 Nr. 26a` €840 Ehrenamt & `§ 3 Nr. 26` €3,000 Übungsleiter)
//! - Fail-closed `§ 20 SGB V` ZPP reimbursement packets & Urban Sports Club check-ins
//! - Umlaut-aware German contact dedupe, chapters & outreach CRM
//! - Multi-channel bilingual event promo fan-out, owner pings, group anti-spam relay & banner freshness audit
//! - Google Ad Grants pacing, content-hash-locked media approval & budget cap
//! - Deterministic FTS5 quote verifier (`0/1/2`), clinical AEO helpline routing, anti-spam watch alerts,
//!   center field device watchdog & lineage-pinned board reports

mod common;

use std::path::PathBuf;

use axum::Router;
use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use statera_cli::web::{AppState, build_router};
use statera_core::cartridge_registry::parse_and_validate_cartridge_manifest;
use statera_core::omarchy_workflows::parse_omarchy_workflow_toml;
use statera_store::db::StateraDb;
use statera_store::slice9::FiscalMode;

use common::{TempWorkspace, passkey_login_cookie, send_req};

async fn assert_json_ok(
    app: &Router,
    method: Method,
    uri: &str,
    hdr: &[(&str, &str)],
    body: Option<Value>,
) -> Value {
    let (st, raw, _) = send_req(app, method, uri, hdr, body).await;
    assert_eq!(st, StatusCode::OK, "{uri} failed: {raw}");
    serde_json::from_str(&raw).expect("valid JSON response")
}

#[tokio::test]
async fn phase18_deep_ngo_operating_system_e2e() {
    let ws = TempWorkspace::new("p18-ngo-os");
    {
        let mut db = StateraDb::open(&ws.db_path).expect("open db");
        db.seed_hospitality_demo(&ws.vault_dir).expect("seed demo");
    }
    let state = AppState::open(
        ws.db_path.clone(),
        "sec-p18-ngo".to_owned(),
        FiscalMode::DevSandbox,
        false,
    )
    .expect("app state");
    let app = build_router(state);
    let owner_ck = passkey_login_cookie(&app, &ws.db_path, "owner@statera.demo", Some(1)).await;
    let hdr = [("cookie", owner_ck.as_str())];

    // 1. Hospitality profile MUST fail closed (403) on NGO endpoints — zero NGO bleed into restaurants
    assert_eq!(
        send_req(&app, Method::POST, "/api/v3/modules/profile/hospitality-de", &hdr, None).await.0,
        StatusCode::OK
    );
    for path in [
        "/api/v3/ngo/overview",
        "/api/v3/ngo/donations",
        "/api/v3/ngo/courses",
        "/api/v3/ngo/chapters",
        "/api/v3/ngo/social/channels",
        "/api/v3/ngo/ad-grants",
        "/api/v3/ngo/quotes",
    ] {
        assert_eq!(
            send_req(&app, Method::GET, path, &hdr, None).await.0,
            StatusCode::FORBIDDEN,
            "hospitality-de must block NGO route {path}"
        );
    }

    // 2. Applying `ngo-verein-de` enables all 6 NGO modules (200) & disables hospitality modules (403)
    let prof = assert_json_ok(&app, Method::POST, "/api/v3/modules/profile/ngo-verein-de", &hdr, None).await;
    let enabled_ids = prof["overview"]["enabled_ids"].as_array().expect("enabled_ids");
    let allowed_routes = prof["overview"]["allowed_routes"].as_array().expect("allowed_routes");
    for ngo_mod in [
        "ngo-funds-grants",
        "ngo-courses-zpp",
        "ngo-outreach-chapters",
        "ngo-social-syndicator",
        "ngo-ads-studio",
        "ngo-watch-knowledge",
    ] {
        assert!(
            enabled_ids.iter().any(|m| m == ngo_mod),
            "ngo-verein-de must enable {ngo_mod}"
        );
    }
    assert!(!enabled_ids.iter().any(|m| m == "hospitality-pos"), "ngo-verein-de must disable hospitality-pos");
    assert!(!allowed_routes.iter().any(|r| r == "pos"), "ngo-verein-de must hide pos route");
    assert_eq!(send_req(&app, Method::GET, "/api/v3/delivery/overview", &hdr, None).await.0, StatusCode::FORBIDDEN);
    assert_eq!(send_req(&app, Method::GET, "/api/v3/zenchef/overview", &hdr, None).await.0, StatusCode::FORBIDDEN);
    for path in [
        "/api/v3/ngo/overview",
        "/api/v3/ngo/donations",
        "/api/v3/ngo/courses",
        "/api/v3/ngo/chapters",
        "/api/v3/ngo/social/channels",
        "/api/v3/ngo/ad-grants",
        "/api/v3/ngo/quotes",
    ] {
        assert_eq!(send_req(&app, Method::GET, path, &hdr, None).await.0, StatusCode::OK, "expected 200 on {path}");
    }

    // 3. SKR42 donation receipts (<= €300 simplified, > €300 formal, wirtschaftlich refused 400)
    let d_simp = assert_json_ok(
        &app, Method::POST, "/api/v3/ngo/donations", &hdr,
        Some(json!({ "donor_name": "Klara Becker", "sphere": "ideell", "amount_cents": 30_000, "purpose": "Jugend" })),
    ).await;
    assert_eq!(d_simp["item"]["receipt_kind"], "simplified_proof");
    let d_form = assert_json_ok(
        &app, Method::POST, "/api/v3/ngo/donations", &hdr,
        Some(json!({ "donor_name": "Martin Weiss", "sphere": "ideell", "amount_cents": 45_000, "purpose": "Stiftung" })),
    ).await;
    assert_eq!(d_form["item"]["receipt_kind"], "formal_10b_receipt");
    assert_eq!(
        send_req(
            &app, Method::POST, "/api/v3/ngo/donations", &hdr,
            Some(json!({ "donor_name": "Gewerbe GmbH", "sphere": "wirtschaftlich", "amount_cents": 10_000 })),
        ).await.0,
        StatusCode::BAD_REQUEST
    );

    // 4. Restricted grant cross-sphere & overspend refused (400); valid same-sphere spend succeeds (200)
    let grant = assert_json_ok(
        &app, Method::POST, "/api/v3/ngo/grants", &hdr,
        Some(json!({
            "title": "BMFSFJ Jugendfonds",
            "funder": "BMFSFJ",
            "sphere": "zweckbetrieb",
            "restricted": true,
            "budget_cents": 100_000
        })),
    ).await;
    let grant_id = grant["item"]["id"].as_u64().expect("grant id");
    assert_eq!(
        send_req(
            &app, Method::POST, &format!("/api/v3/ngo/grants/{grant_id}/spend"), &hdr,
            Some(json!({ "spend_sphere": "wirtschaftlich", "amount_cents": 10_000 })),
        ).await.0,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        send_req(
            &app, Method::POST, &format!("/api/v3/ngo/grants/{grant_id}/spend"), &hdr,
            Some(json!({ "spend_sphere": "zweckbetrieb", "amount_cents": 120_000 })),
        ).await.0,
        StatusCode::BAD_REQUEST
    );
    let spend_ok = assert_json_ok(
        &app, Method::POST, &format!("/api/v3/ngo/grants/{grant_id}/spend"), &hdr,
        Some(json!({ "spend_sphere": "zweckbetrieb", "amount_cents": 40_000, "description": "Workshop hall" })),
    ).await;
    assert_eq!(spend_ok["item"]["amount_cents"], 40_000);

    // 5. Members + Ehrenamt § 3 Nr. 26a (€840) & Übungsleiter § 3 Nr. 26 (€3,000) stipend caps
    let _ = assert_json_ok(
        &app, Method::POST, "/api/v3/ngo/members", &hdr,
        Some(json!({ "full_name": "Andreas Förster", "email": "andreas@verein.de", "tier": "supporting", "annual_dues_cents": 12_000, "included_course_credits": 2 })),
    ).await;
    let _ = assert_json_ok(
        &app, Method::POST, "/api/v3/ngo/stipends", &hdr,
        Some(json!({ "volunteer_name": "Lena Hof", "kind": "ehrenamt_26a", "tax_year": 2026, "amount_cents": 80_000 })),
    ).await;
    assert_eq!(
        send_req(
            &app, Method::POST, "/api/v3/ngo/stipends", &hdr,
            Some(json!({ "volunteer_name": "Lena Hof", "kind": "ehrenamt_26a", "tax_year": 2026, "amount_cents": 4_001 })),
        ).await.0,
        StatusCode::BAD_REQUEST
    );
    let _ = assert_json_ok(
        &app, Method::POST, "/api/v3/ngo/stipends", &hdr,
        Some(json!({ "volunteer_name": "Svenja Trainer", "kind": "uebungsleiter_26", "tax_year": 2026, "amount_cents": 250_000 })),
    ).await;
    assert_eq!(
        send_req(
            &app, Method::POST, "/api/v3/ngo/stipends", &hdr,
            Some(json!({ "volunteer_name": "Svenja Trainer", "kind": "uebungsleiter_26", "tax_year": 2026, "amount_cents": 50_001 })),
        ).await.0,
        StatusCode::BAD_REQUEST
    );

    // 6. Fail-closed ZPP § 20 SGB V packet (7/10 refused, missing fields refused, 8/10 succeeds) + USC check-in
    let course = assert_json_ok(
        &app, Method::POST, "/api/v3/ngo/courses", &hdr,
        Some(json!({
            "title": "SKY Stresspraeventionskurs",
            "track_level": "core",
            "zpp_course_id": "KU-ST-998811",
            "zpp_certified": true,
            "primary_teacher": "Svenja Trainer",
            "fallback_teacher": "Tobias Neu",
            "total_units": 10,
            "fee_cents": 19_500
        })),
    ).await;
    let course_id = course["item"]["id"].as_u64().expect("course id");
    assert_eq!(
        send_req(
            &app, Method::POST, "/api/v3/ngo/zpp-packets", &hdr,
            Some(json!({
                "course_id": course_id, "participant_name": "Pauline Kurz",
                "participant_dob": "1991-04-12", "participant_address": "Torstr. 40, Berlin",
                "insurer_name": "TK", "paid_fee_cents": 19_500, "paid_receipt_ref": "INV-ZPP-1",
                "attended_units": 7, "total_units": 10
            })),
        ).await.0,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        send_req(
            &app, Method::POST, "/api/v3/ngo/zpp-packets", &hdr,
            Some(json!({
                "course_id": course_id, "participant_name": "Pauline Kurz",
                "participant_dob": "", "participant_address": "Torstr. 40, Berlin",
                "insurer_name": "TK", "paid_fee_cents": 19_500, "paid_receipt_ref": "",
                "attended_units": 9, "total_units": 10
            })),
        ).await.0,
        StatusCode::BAD_REQUEST
    );
    let zpp_ok = assert_json_ok(
        &app, Method::POST, "/api/v3/ngo/zpp-packets", &hdr,
        Some(json!({
            "course_id": course_id, "participant_name": "Pauline Kurz",
            "participant_dob": "1991-04-12", "participant_address": "Torstr. 40, Berlin",
            "insurer_name": "TK", "paid_fee_cents": 19_500, "paid_receipt_ref": "INV-ZPP-1",
            "attended_units": 8, "total_units": 10
        })),
    ).await;
    assert_eq!(zpp_ok["item"]["paid_fee_cents"], 19_500);
    let usc = assert_json_ok(
        &app, Method::POST, "/api/v3/ngo/partner-checkins", &hdr,
        Some(json!({
            "course_id": course_id, "partner_network": "urban_sports_club",
            "member_external_id": "USC-BER-4421", "member_name": "Jonas Urban", "payout_cents": 1_150
        })),
    ).await;
    assert_eq!(usc["item"]["partner_network"], "urban_sports_club");

    // 7. Umlaut-aware German contact dedupe + chapters & outreach CRM
    let _ = assert_json_ok(
        &app, Method::POST, "/api/v3/ngo/chapters", &hdr,
        Some(json!({ "name": "Berlin Mitte", "city": "Berlin", "chapter_kind": "city", "lead_name": "Andreas Förster", "lead_email": "andreas@verein.de", "active_volunteers": 14 })),
    ).await;
    let _ = assert_json_ok(
        &app, Method::POST, "/api/v3/ngo/outreach", &hdr,
        Some(json!({ "name": "Humboldt Gymnasium", "category": "school", "city": "Berlin", "contact_name": "Dr. Sabine Müller", "dsgvo_opt_in": true, "stage": "pilot" })),
    ).await;
    let dedupe = assert_json_ok(&app, Method::GET, "/api/v3/ngo/contacts/dedupe?name=Andreas%20Foerster", &hdr, None).await;
    assert_eq!(dedupe["result"]["normalized_key"], "andreas foerster");
    assert!(
        dedupe["result"]["existing_matches"].as_array().expect("matches").iter().any(|m| m.as_str().unwrap_or("").contains("Andreas Förster")),
        "umlaut dedupe must match Andreas Förster: {dedupe}"
    );

    // 8. Andreas's Social Event Broadcast, Bilingual Gate, Group Anti-Spam & Banner Watchdog
    for ch in [
        json!({ "platform": "instagram", "handle": "@aol_berlin", "owner_name": "Andreas", "owner_contact": "wa:+491701", "api_supported": true, "auto_approved": true, "require_bilingual_de_en": true, "active_banner_label": "Winter Retreat 2026", "banner_event_end_day": 20_261_231 }),
        json!({ "platform": "facebook_page", "handle": "AOLBerlinPage", "owner_name": "Petra", "owner_contact": "wa:+491702", "api_supported": true, "auto_approved": false, "require_bilingual_de_en": true, "active_banner_label": "Jan 2026 New Year Breathwork", "banner_event_end_day": 20_260_120 }),
        json!({ "platform": "facebook_groups", "handle": "BerlinMindfulnessGroups", "owner_name": "Andreas", "owner_contact": "wa:+491701", "api_supported": false, "auto_approved": true, "require_bilingual_de_en": true }),
        json!({ "platform": "tiktok", "handle": "@aol_berlin_tt", "owner_name": "Mira", "owner_contact": "tg:@mira_tt", "api_supported": false, "auto_approved": true, "require_bilingual_de_en": true }),
    ] {
        let _ = assert_json_ok(&app, Method::POST, "/api/v3/ngo/social/channels", &hdr, Some(ch)).await;
    }
    let drop_en_only = assert_json_ok(
        &app, Method::POST, "/api/v3/ngo/social/drops", &hdr,
        Some(json!({ "event_title": "Open Breathwork Night", "event_date": "2026-12-20", "visual_url": "https://cdn.verein.de/open.jpg", "registration_url": "https://verein.de/open", "copy_de": "", "copy_en": "Join our Berlin evening!" })),
    ).await;
    let drop1_id = drop_en_only["item"]["id"].as_u64().expect("drop1 id");
    let fan1 = assert_json_ok(&app, Method::POST, &format!("/api/v3/ngo/social/drops/{drop1_id}/fanout"), &hdr, None).await;
    assert!(
        fan1["result"]["dispatches"].as_array().expect("dispatches").iter().all(|d| d["outcome"] == "deny_missing_bilingual"),
        "missing German copy must block bilingual channels: {fan1}"
    );
    let drop_bi = assert_json_ok(
        &app, Method::POST, "/api/v3/ngo/social/drops", &hdr,
        Some(json!({ "event_title": "Winter Peace Meditation Berlin", "event_date": "2026-12-22", "visual_url": "https://cdn.verein.de/peace.jpg", "registration_url": "https://verein.de/peace", "copy_de": "Friedensmeditation in Berlin!", "copy_en": "Winter Peace Meditation in Berlin!" })),
    ).await;
    let drop2_id = drop_bi["item"]["id"].as_u64().expect("drop2 id");
    let fan2 = assert_json_ok(&app, Method::POST, &format!("/api/v3/ngo/social/drops/{drop2_id}/fanout"), &hdr, None).await;
    let d2 = fan2["result"]["dispatches"].as_array().expect("dispatches2");
    assert!(d2.iter().any(|d| d["platform"] == "instagram" && d["outcome"] == "auto_publish_api"));
    assert!(d2.iter().any(|d| d["platform"] == "facebook_page" && d["outcome"] == "ping_owner_for_manual_post"));
    assert!(d2.iter().any(|d| d["platform"] == "facebook_groups" && d["outcome"] == "ping_owner_with_ready_kit"));
    assert!(d2.iter().any(|d| d["platform"] == "tiktok" && d["outcome"] == "ping_owner_with_ready_kit"));

    let grp = assert_json_ok(
        &app, Method::POST, "/api/v3/ngo/social/groups", &hdr,
        Some(json!({ "name": "Berlin Events & Yoga", "platform": "facebook", "city": "Berlin", "language": "de", "min_cooldown_days": 7, "posting_permitted": true, "active": true })),
    ).await;
    let group_id = grp["item"]["id"].as_u64().expect("group id");
    let _ = assert_json_ok(
        &app, Method::POST, "/api/v3/ngo/social/groups/share", &hdr,
        Some(json!({ "drop_id": drop2_id, "group_id": group_id, "days_since_last_share": 14 })),
    ).await;
    assert_eq!(
        send_req(&app, Method::POST, "/api/v3/ngo/social/groups/share", &hdr, Some(json!({ "drop_id": drop2_id, "group_id": group_id, "days_since_last_share": 14 }))).await.0,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        send_req(&app, Method::POST, "/api/v3/ngo/social/groups/share", &hdr, Some(json!({ "drop_id": drop1_id, "group_id": group_id, "days_since_last_share": 2 }))).await.0,
        StatusCode::BAD_REQUEST
    );
    let banners = assert_json_ok(&app, Method::GET, "/api/v3/ngo/social/banners/audit?current_day=20261212", &hdr, None).await;
    let b_items = banners["items"].as_array().expect("banners");
    assert!(b_items.iter().any(|b| b["platform"] == "facebook_page" && b["freshness"] == "stale_needs_swap"));
    assert!(b_items.iter().any(|b| b["platform"] == "instagram" && b["freshness"] == "current"));

    // 9. Ad Grants pacing + content-hash media approval (tamper refused, match succeeds, over-budget rejected)
    let ag = assert_json_ok(
        &app, Method::POST, "/api/v3/ngo/ad-grants", &hdr,
        Some(json!({ "name": "Berlin Meditation Grant", "tier": "standard_10k", "monthly_budget_cents": 1_000_000, "spent_cents": 150_000, "day_of_month": 20, "days_in_month": 30, "campaign_age_days": 30 })),
    ).await;
    assert_eq!(ag["item"]["pacing"]["pacing_status"], "under_pacing");
    let payload_ok = "Winter Peace Meditation Berlin — Register now";
    let m1 = assert_json_ok(
        &app, Method::POST, "/api/v3/ngo/media-approvals", &hdr,
        Some(json!({ "channel": "meta_ads", "title": "Peace Ad", "payload_text": payload_ok, "quoted_cost_cents": 15_000, "budget_cap_cents": 50_000 })),
    ).await;
    let m1_id = m1["item"]["id"].as_u64().expect("m1 id");
    let m1_hash = m1["item"]["content_hash"].as_str().expect("m1 hash").to_owned();
    let _ = assert_json_ok(&app, Method::POST, &format!("/api/v3/ngo/media-approvals/{m1_id}/approve"), &hdr, Some(json!({ "approved_by": "board@verein.de", "expected_hash": m1_hash }))).await;
    assert_eq!(
        send_req(&app, Method::POST, &format!("/api/v3/ngo/media-approvals/{m1_id}/publish"), &hdr, Some(json!({ "current_payload": "TAMPERED COPY" }))).await.0,
        StatusCode::BAD_REQUEST
    );
    let pub_ok = assert_json_ok(&app, Method::POST, &format!("/api/v3/ngo/media-approvals/{m1_id}/publish"), &hdr, Some(json!({ "current_payload": payload_ok }))).await;
    assert_eq!(pub_ok["item"]["status"], "published");
    let m_over = assert_json_ok(
        &app, Method::POST, "/api/v3/ngo/media-approvals", &hdr,
        Some(json!({ "channel": "meta_ads", "title": "Over Budget Ad", "payload_text": "Big Campaign", "quoted_cost_cents": 60_000, "budget_cap_cents": 50_000 })),
    ).await;
    let over_cap_id = m_over["item"]["id"].as_u64().expect("over cap id");
    let over_cap_hash = m_over["item"]["content_hash"].as_str().expect("over cap hash").to_owned();
    let _ = assert_json_ok(&app, Method::POST, &format!("/api/v3/ngo/media-approvals/{over_cap_id}/approve"), &hdr, Some(json!({ "approved_by": "board@verein.de", "expected_hash": over_cap_hash }))).await;
    assert_eq!(
        send_req(&app, Method::POST, &format!("/api/v3/ngo/media-approvals/{over_cap_id}/publish"), &hdr, Some(json!({ "current_payload": "Big Campaign" }))).await.0,
        StatusCode::BAD_REQUEST
    );

    // 10. Deterministic FTS5 quote verifier (present=0, near_match_requote=1, unverified_remove=2)
    let verified_text = "Breathing deeply calms the nervous system and restores clarity every morning";
    let _ = assert_json_ok(
        &app, Method::POST, "/api/v3/ngo/quotes", &hdr,
        Some(json!({ "author": "Founder", "source_title": "Berlin Talk", "source_ref": "p.12", "quote_text": verified_text })),
    ).await;
    let q_exact = assert_json_ok(&app, Method::POST, "/api/v3/ngo/quotes/verify", &hdr, Some(json!({ "candidate": verified_text }))).await;
    assert_eq!(q_exact["result"]["status"], "present");
    assert_eq!(q_exact["result"]["exit_code"], 0);
    assert_eq!(q_exact["result"]["publish_allowed"].as_bool(), Some(true));
    let q_near = assert_json_ok(&app, Method::POST, "/api/v3/ngo/quotes/verify", &hdr, Some(json!({ "candidate": "Breathing deeply calms the nervous system and builds clarity every morning" }))).await;
    assert_eq!(q_near["result"]["status"], "near_match_requote");
    assert_eq!(q_near["result"]["exit_code"], 1);
    assert_eq!(q_near["result"]["publish_allowed"].as_bool(), Some(false));
    let q_fake = assert_json_ok(&app, Method::POST, "/api/v3/ngo/quotes/verify", &hdr, Some(json!({ "candidate": "Quantum elephants fly across purple oceans forever" }))).await;
    assert_eq!(q_fake["result"]["status"], "unverified_remove");
    assert_eq!(q_fake["result"]["exit_code"], 2);
    assert_eq!(q_fake["result"]["publish_allowed"].as_bool(), Some(false));

    // 11. AEO clinical/mental-health routing + anti-spam media watch + legal review + field device watchdog + lineage board report
    let aeo_hold = assert_json_ok(
        &app, Method::POST, "/api/v3/ngo/aeo-articles", &hdr,
        Some(json!({ "slug": "atem-depression", "title": "Atemuebungen bei Depression", "body_markdown": "Sanfte Atemuebungen bei Panikattacke.", "human_reviewed": true, "has_helpline_box": false })),
    ).await;
    assert_eq!(aeo_hold["item"]["publish_outcome"], "hold_missing_helpline");
    let aeo_pub = assert_json_ok(
        &app, Method::POST, "/api/v3/ngo/aeo-articles", &hdr,
        Some(json!({ "slug": "atem-depression", "title": "Atemuebungen bei Depression", "body_markdown": "Sanfte Atemuebungen mit TelefonSeelsorge.", "human_reviewed": true, "has_helpline_box": true })),
    ).await;
    assert_eq!(aeo_pub["item"]["publish_outcome"], "publish");

    let w_first = assert_json_ok(
        &app, Method::POST, "/api/v3/ngo/watch-items", &hdr,
        Some(json!({ "source": "PressWire", "title": "First verified urgent spike", "sentiment_side": "negative", "urgent_votes": 3, "alert_kind": "urgent_alert" })),
    ).await;
    assert_eq!(w_first["item"]["alert_outcome"], "send");
    // Second urgent alert immediately after MUST be suppressed by server-computed cooldown even when caller spoofs elapsed_urgent_min=9999!
    let w_cd = assert_json_ok(
        &app, Method::POST, "/api/v3/ngo/watch-items", &hdr,
        Some(json!({ "source": "PressWire", "title": "Urgent spike 2", "sentiment_side": "negative", "urgent_votes": 3, "elapsed_urgent_min": 9999, "alert_kind": "urgent_alert" })),
    ).await;
    assert_eq!(w_cd["item"]["alert_outcome"], "suppress_cooldown");
    // First daily brief after an urgent alert MUST send (urgent alerts do NOT consume the daily_brief cap),
    // and the second daily brief MUST enforce server-computed daily cap even when caller spoofs daily_briefs_sent_today=0!
    let w_daily_1 = assert_json_ok(
        &app, Method::POST, "/api/v3/ngo/watch-items", &hdr,
        Some(json!({ "source": "DailyDigest", "title": "First daily brief", "daily_briefs_sent_today": 0, "alert_kind": "daily_brief" })),
    ).await;
    assert_eq!(w_daily_1["item"]["alert_outcome"], "send");
    let w_cap = assert_json_ok(
        &app, Method::POST, "/api/v3/ngo/watch-items", &hdr,
        Some(json!({ "source": "DailyDigest", "title": "Second daily brief", "daily_briefs_sent_today": 0, "alert_kind": "daily_brief" })),
    ).await;
    assert_eq!(w_cap["item"]["alert_outcome"], "suppress_daily_cap");
    let _ = assert_json_ok(&app, Method::POST, "/api/v3/ngo/legal-reviews", &hdr, Some(json!({ "title": "ZPP Flyer Disclaimer", "jurisdiction": "DE", "compliance_status": "open" }))).await;

    let dev_out = assert_json_ok(
        &app, Method::POST, "/api/v3/ngo/field-devices", &hdr,
        Some(json!({ "device_name": "Arti-Hall-Air-1", "device_kind": "air_monitor", "location": "Berlin Center", "last_heartbeat_epoch_secs": 1_700_000_000, "now_epoch_secs": 1_700_002_500, "stale_threshold_secs": 900 })),
    ).await;
    assert_eq!(dev_out["item"]["health"], "outage_alert");

    let rep_ok = assert_json_ok(&app, Method::POST, "/api/v3/ngo/board-report", &hdr, Some(json!({ "period_label": "2026-Q4", "extra_ungrounded_metrics": 0 }))).await;
    assert_eq!(rep_ok["report"]["outcome"], "render");
    assert_ne!(rep_ok["report"]["metrics"].as_array().expect("metrics").len(), 0);
    let rep_bad = assert_json_ok(&app, Method::POST, "/api/v3/ngo/board-report", &hdr, Some(json!({ "period_label": "2026-Q4", "extra_ungrounded_metrics": 1 }))).await;
    assert_eq!(rep_bad["report"]["outcome"], "refuse_ungrounded");
    assert_eq!(rep_bad["report"]["metrics"].as_array().expect("bad metrics").len(), 0);

    // 12. Verify bundled NGO Omarchy workflows & ngo-verein-de manifest parse & validate cleanly
    let repo_cartridges = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../cartridges");
    let manifest_raw = std::fs::read_to_string(repo_cartridges.join("ngo-verein-de/manifest.toml")).expect("read ngo manifest");
    let parsed_manifest = parse_and_validate_cartridge_manifest(&manifest_raw).expect("valid ngo-verein-de manifest");
    assert_eq!(parsed_manifest.slug, "ngo-verein-de");
    assert!(parsed_manifest.custom_objects.iter().any(|o| o == "x_ngo.promo_drop"));
    for wf in [
        "ngo-zpp-reimbursement.toml",
        "ngo-ad-grants-pacing.toml",
        "ngo-media-watch-digest.toml",
        "ngo-chapter-staleness-nudge.toml",
        "ngo-field-device-watchdog.toml",
        "ngo-social-promo-fanout.toml",
    ] {
        let raw = std::fs::read_to_string(repo_cartridges.join("workflows").join(wf)).expect("read ngo workflow");
        let spec = parse_omarchy_workflow_toml(&raw).expect("valid ngo workflow toml");
        assert!(!spec.actions.is_empty(), "{wf} must declare safe actions");
    }
}
