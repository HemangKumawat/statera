//! Grounded Generative UI API powered by `OpenUI` Lang (`thesysdev/openui`, MIT).
//!
//! - `POST /api/v3/ai/generative-ui`: Composes compact, streaming-friendly `OpenUI` Lang
//!   (`root = Surface(...)`) grounded in live, RBAC-scoped company records — using the user's
//!   own BYO-AI connector (`claude`/`gemini`/Ollama/API) when available, with an instant
//!   zero-latency deterministic `OpenUI` Lang composer as offline/zero-key fallback.
//! - `GET/POST/DELETE /api/v3/ai/generative-ui/saved`: Pin custom generated mini-apps per company.

use std::path::PathBuf;

use axum::Json;
use axum::extract::{Path as AxumPath, State};
use axum::http::StatusCode;
use axum::response::IntoResponse;
use serde::{Deserialize, Serialize};
use serde_json::json;
use statera_core::banking::{Action, Role};

use crate::v2_api::vault_dir_for_db;
use crate::v3_api::ai_runner::run_byo_ai_draft;
use crate::web::AppState;
use crate::web::auth::{AuthCtx, enforce_cedar, json_err, store_err_response};

const MAX_SAVED_SURFACES: usize = 24;

#[derive(Debug, Deserialize)]
pub struct GenerativeUiReq {
    pub prompt: String,
    #[serde(default)]
    pub openui_prompt_spec: String,
    #[serde(default)]
    pub prefer_instant: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SavedOpenUiSurface {
    pub id: String,
    pub title: String,
    pub prompt: String,
    pub openui_code: String,
    pub created_by: String,
    pub created_at: String,
}

#[derive(Debug, Deserialize)]
pub struct SaveSurfaceBody {
    pub title: String,
    #[serde(default)]
    pub prompt: String,
    pub openui_code: String,
}

struct LiveGroundFacts {
    company_name: String,
    docs_count: usize,
    inbox_count: usize,
    contacts_count: usize,
    bookings_count: usize,
    mail_connected: bool,
    tse_count: usize,
    enabled_modules: Vec<String>,
    recent_docs: Vec<(String, String, String)>,
    upcoming_bookings: Vec<(String, String, u64)>,
}

fn esc_lang(raw: &str) -> String {
    raw.replace('\\', "\\\\").replace('"', "\\\"").replace(['\r', '\n'], " ").chars().take(180).collect()
}

fn extract_openui_program(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    let candidate = if let Some(start) = trimmed.find("```") {
        let after = &trimmed[start + 3..];
        let body = after.split_once('\n').map_or(after, |(_, rest)| rest);
        body.split("```").next().unwrap_or(body).trim()
    } else {
        trimmed
    };
    if candidate.contains("root =") && candidate.contains("Surface(") && candidate.len() <= 24_000 {
        Some(candidate.to_owned())
    } else {
        None
    }
}

fn compose_grounded_openui(prompt: &str, f: &LiveGroundFacts, role: Role) -> (String, String) {
    let low = prompt.trim().to_ascii_lowercase();
    let co = esc_lang(&f.company_name);
    let tax_only = matches!(role, Role::TaxAdvisor | Role::Betriebspruefer);

    if !tax_only && (low.contains("calc") || low.contains("quote") || low.contains("event") || low.contains("pricing") || low.contains("banquet") || low.contains("kalkul") || low.contains("angebot")) {
        let code = format!(
            "root = Surface(\"Interactive Event & Menu Quote Calculator\", \"{co} · Live German 7%/19% USt split\", \"Interactive Tool\", [hero, calc, form, actions])\n\
             hero = HeroBanner(\"Price an event in seconds\", \"Slide guest count, food & drink rates to see exact German 7%/19% VAT, net, and gross totals live.\", \"calm\")\n\
             calc = EventCalculator(\"Banquet & Catering Pricing\", 60, 48, 26, 7, 19)\n\
             form = QuickActionForm(\"Save Follow-up Task for This Quote\", \"create_task\", [\"Title\", \"Notes\"], \"Save Quote Task\")\n\
             actions = ActionStrip([\"Open Banquet Calendar|navigate:banquet\", \"Open Documents Vault|navigate:documents\", \"Check Business Pulse|prompt:How is business today?\"])"
        );
        return ("Event & Menu Quote Calculator".to_owned(), code);
    }

    if !tax_only && (low.contains("setup") || low.contains("connect") || low.contains("gmail") || low.contains("microsoft") || low.contains("email") || low.contains("tse") || low.contains("start") || low.contains("onboard") || low.contains("einricht")) {
        let mail_state = if f.mail_connected { "done:Business mailbox connected (live sync active)" } else { "todo:Connect Gmail, Microsoft 365 (OAuth2), or IONOS mailbox" };
        let tse_state = if f.tse_count > 0 { "done:BSI TSE fiscal register linked" } else { "todo:Connect Fiskaly Cloud TSE v2 (just API Key + Secret)" };
        let docs_state = if f.docs_count > 0 { "done:GoBD Document Vault active with archived files" } else { "todo:Drop your first PDF invoice into Documents Vault" };
        let code = format!(
            "root = Surface(\"Guided Business Setup\", \"{co} · Zero-jargon 3-step launchpad\", \"Guided Setup\", [hero, list, actions])\n\
             hero = HeroBanner(\"Get {co} running in 3 simple steps\", \"Everything technical stays hidden under Advanced. Click any button below to connect.\", \"live\")\n\
             list = Checklist(\"Launch Readiness\", [\"{mail_state}\", \"{tse_state}\", \"{docs_state}\", \"todo:Enable extra modules in App Store (POS, Banquet, HR, Lab, Edge Ops)\"])\n\
             actions = ActionStrip([\"Connect Gmail / Microsoft 365|open_mailbox\", \"Auto-Provision Fiskaly TSE|navigate:pos\", \"Open App Store|navigate:apps\", \"Open Settings & Backups|navigate:trust\"])"
        );
        return ("Guided Business Setup".to_owned(), code);
    }

    if low.contains("tax") || low.contains("datev") || low.contains("gobd") || low.contains("invoice") || low.contains("steuer") || low.contains("rechnung") || low.contains("accounting") {
        let mut doc_rows = Vec::new();
        for (name, folder, date) in f.recent_docs.iter().take(6) {
            doc_rows.push(format!("[\"{}\", \"{}\", \"{}\"]", esc_lang(name), esc_lang(folder), esc_lang(date)));
        }
        if doc_rows.is_empty() {
            doc_rows.push("[\"No archived documents yet\", \"Upload a PDF in Documents\", \"-\"]".to_owned());
        }
        let rows_lit = doc_rows.join(", ");
        let code = format!(
            "root = Surface(\"Accounting, GoBD & Tax Advisor View\", \"{co} · Live compliance & archive snapshot\", \"GoBD Ready\", [hero, grid, tbl, actions])\n\
             hero = HeroBanner(\"Clean books, one-click Steuerberater packs\", \"All archived PDFs are cryptographically signed and auto-sorted into GoBD folders.\", \"calm\")\n\
             grid = SectionGrid([m1, m2, m3])\n\
             m1 = MetricTile(\"GoBD Documents\", \"{}\", \"Auto-sorted & hash-chained\", \"ok\")\n\
             m2 = MetricTile(\"Fiscal TSE Registers\", \"{}\", \"KassenSichV / DSFinV-K ready\", \"calm\")\n\
             m3 = MetricTile(\"Active Modules\", \"{}\", \"Strictly gated per workspace\", \"calm\")\n\
             tbl = DataTable(\"Recent GoBD Vault Documents\", [\"Document\", \"Folder\", \"Date\"], [{rows_lit}])\n\
             actions = ActionStrip([\"Open Accounting & DATEV|navigate:accounting\", \"Open Documents Vault|navigate:documents\", \"Open Settings & Audit Packs|navigate:trust\"])",
            f.docs_count, f.tse_count, f.enabled_modules.len(),
        );
        return ("Accounting & GoBD Tax View".to_owned(), code);
    }

    if !tax_only && (low.contains("build") || low.contains("tracker") || low.contains("checklist") || low.contains("mini-app") || low.contains("form") || low.contains("tool") || low.contains("erstell")) {
        let clean_title = esc_lang(prompt.trim());
        let code = format!(
            "root = Surface(\"{clean_title}\", \"{co} · Custom interactive mini-tool (pin to keep)\", \"Mini-App\", [hero, list, form, actions])\n\
             hero = HeroBanner(\"Your custom workspace tool is live\", \"Check off steps below, log new entries directly into Statera, or click Pin to keep this tool handy.\", \"calm\")\n\
             list = Checklist(\"Working Checklist\", [\"todo:Confirm owner & shift handoff\", \"todo:Verify key items before opening\", \"todo:Log follow-ups directly via the form below\"])\n\
             form = QuickActionForm(\"Log Entry into Statera\", \"create_note\", [\"Title\", \"Details\"], \"Save to Workspace\")\n\
             actions = ActionStrip([\"Open Tasks & Projects|navigate:projects\", \"Open Contacts|navigate:contacts\", \"Open Business Pulse|prompt:How is business today?\"])"
        );
        return (prompt.trim().chars().take(60).collect(), code);
    }

    compose_pulse_openui(f, role)
}

fn compose_pulse_openui(f: &LiveGroundFacts, role: Role) -> (String, String) {
    let co = esc_lang(&f.company_name);
    let tax_only = matches!(role, Role::TaxAdvisor | Role::Betriebspruefer);
    let mut rows = Vec::new();
    if !tax_only {
        for (title, venue, guests) in f.upcoming_bookings.iter().take(5) {
            rows.push(format!("[\"{}\", \"{}\", \"{guests} guests\"]", esc_lang(title), esc_lang(venue)));
        }
    }
    if rows.is_empty() {
        for (name, folder, date) in f.recent_docs.iter().take(5) {
            rows.push(format!("[\"{}\", \"{}\", \"{}\"]", esc_lang(name), esc_lang(folder), esc_lang(date)));
        }
    }
    if rows.is_empty() {
        rows.push("[\"Ready for your first record\", \"Connect email or add a booking\", \"Live\"]".to_owned());
    }
    let rows_lit = rows.join(", ");
    let table_title = if !tax_only && !f.upcoming_bookings.is_empty() { "Upcoming Events & Bookings" } else { "Latest Archived Documents" };
    let col3 = if !tax_only && !f.upcoming_bookings.is_empty() { "Party Size" } else { "Date" };
    let bar_items = format!(
        "[[\"Documents\", {}, \"{}\"], [\"Inbox\", {}, \"{}\"], [\"Contacts\", {}, \"{}\"], [\"Bookings\", {}, \"{}\"]]",
        f.docs_count.max(1), f.docs_count,
        if tax_only { 0 } else { f.inbox_count }, if tax_only { 0 } else { f.inbox_count },
        if tax_only { 0 } else { f.contacts_count }, if tax_only { 0 } else { f.contacts_count },
        if tax_only { 0 } else { f.bookings_count }, if tax_only { 0 } else { f.bookings_count },
    );
    let code = format!(
        "root = Surface(\"{co} — Live Business Pulse\", \"Real-time workspace snapshot powered by OpenUI Lang\", \"Live Data\", [hero, grid, chart, tbl, actions])\n\
         hero = HeroBanner(\"Welcome back to {co}\", \"Everything below is live from your local database. Ask me to build a calculator, checklist, or guided setup anytime.\", \"live\")\n\
         grid = SectionGrid([m1, m2, m3, m4])\n\
         m1 = MetricTile(\"Documents Vault\", \"{}\", \"GoBD signed archive\", \"ok\")\n\
         m2 = MetricTile(\"Inbox Messages\", \"{}\", \"{}\", \"{}\")\n\
         m3 = MetricTile(\"Contacts\", \"{}\", \"Active directory\", \"calm\")\n\
         m4 = MetricTile(\"Bookings\", \"{}\", \"Scheduled events\", \"calm\")\n\
         chart = BarChart(\"Workspace Activity Mix\", {bar_items})\n\
         tbl = DataTable(\"{table_title}\", [\"Item\", \"Area\", \"{col3}\"], [{rows_lit}])\n\
         actions = ActionStrip([\"Event Quote Calculator|prompt:Build an event pricing calculator\", \"Guided Setup|prompt:Help me set up Gmail, Microsoft 365 and TSE\", \"Open Inbox|navigate:inbox\", \"Open App Store|navigate:apps\"])",
        f.docs_count,
        if tax_only { 0 } else { f.inbox_count },
        if f.mail_connected { "Mailbox connected" } else { "Connect Gmail / M365" },
        if f.mail_connected { "ok" } else { "warn" },
        if tax_only { 0 } else { f.contacts_count },
        if tax_only { 0 } else { f.bookings_count },
    );
    (format!("{} — Business Pulse", f.company_name), code)
}

fn saved_surfaces_path(st: &AppState, company_id: u64) -> PathBuf {
    vault_dir_for_db(&st.db_path).join("openui-surfaces").join(format!("co_{company_id}.json"))
}

fn read_saved_surfaces(st: &AppState, company_id: u64) -> Vec<SavedOpenUiSurface> {
    let p = saved_surfaces_path(st, company_id);
    std::fs::read_to_string(&p).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

fn write_saved_surfaces(st: &AppState, company_id: u64, items: &[SavedOpenUiSurface]) -> Result<(), String> {
    let p = saved_surfaces_path(st, company_id);
    if let Some(parent) = p.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("create openui dir failed: {e}"))?;
    }
    let data = serde_json::to_string_pretty(items).map_err(|e| format!("serialize surfaces failed: {e}"))?;
    std::fs::write(&p, data).map_err(|e| format!("write surfaces failed: {e}"))
}

pub async fn api_v3_generative_ui(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(req): Json<GenerativeUiReq>,
) -> impl IntoResponse {
    if matches!(session.role, Role::Cleaner | Role::TempWorker) {
        return json_err(StatusCode::FORBIDDEN, "Generative UI Studio is not enabled for this role");
    }
    let prompt = req.prompt.trim();
    if prompt.is_empty() || prompt.len() > 2000 {
        return json_err(StatusCode::BAD_REQUEST, "Prompt must be between 1 and 2000 characters");
    }
    let cid = session.active_company_id;
    let role = session.role;
    let allowed_venues = session.allowed_venues.clone();
    let (facts, active_ai, profile_slug, pulse) = match st.pool.read(|db| {
        let co = db.get_company(cid)?;
        let mods = db.list_company_modules(cid)?.enabled_ids;
        let docs = db.list_doc_vault(cid).unwrap_or_default();
        let inbox = db.list_inbox_messages(cid, 200).unwrap_or_default();
        let contacts = db.list_crm_contacts(cid).unwrap_or_default();
        let mut bookings = db.list_banquet_bookings(cid).unwrap_or_default();
        if !allowed_venues.is_empty() {
            bookings.retain(|b| allowed_venues.iter().any(|v| v.trim().eq_ignore_ascii_case(b.venue_name.trim())));
        }
        let mail_connected = db.get_transport_config(cid, "imap").ok().flatten().is_some_and(|c| c.active && !c.endpoint.is_empty());
        let tse_count = db.list_fiscal_registers(cid).map_or(0, |r| r.len());
        let svcs = db.list_service_connectors_status(cid).unwrap_or_default();
        let active_ai = svcs.into_iter().find(|s| s.installed && s.is_active_default && s.manifest.category.starts_with("ai_"));
        let pulse = db.compute_ops_live_pulse(cid).unwrap_or_default();
        let recent_docs = docs.iter().take(6).map(|d| (if d.original_name.is_empty() { d.canonical_filename.clone() } else { d.original_name.clone() }, d.folder.clone(), d.doc_date.clone())).collect();
        let upcoming_bookings = bookings.iter().take(6).map(|b| (b.title.clone(), b.venue_name.clone(), b.guests)).collect();
        let profile_slug = co.preset.clone();
        Ok((LiveGroundFacts {
            company_name: co.name, docs_count: docs.len(), inbox_count: inbox.len(),
            contacts_count: contacts.len(), bookings_count: bookings.len(), mail_connected,
            tse_count, enabled_modules: mods, recent_docs, upcoming_bookings,
        }, active_ai, profile_slug, pulse))
    }) {
        Ok(v) => v,
        Err(e) => return store_err_response(&e),
    };

    let (title, fallback_code) = compose_grounded_openui(prompt, &facts, role);
    let mut engine = "statera_grounded_openui".to_owned();
    let mut provider = "Built-in Instant OpenUI".to_owned();
    let mut openui_code = fallback_code;

    if !req.prefer_instant && active_ai.is_some() && !req.openui_prompt_spec.trim().is_empty() {
        let vault_dir = vault_dir_for_db(&st.db_path);
        let spec_trim: String = req.openui_prompt_spec.chars().take(6000).collect();
        let llm_prompt = format!(
            "Return ONLY valid OpenUI Lang starting with `root = Surface(...)` matching this component library:\n{spec_trim}\n\
             Grounded facts for {}: docs={}, inbox={}, contacts={}, bookings={}, mail_connected={}, tse_registers={}.\n\
             User request: {prompt}",
            facts.company_name, facts.docs_count, facts.inbox_count, facts.contacts_count,
            facts.bookings_count, facts.mail_connected, facts.tse_count,
        );
        let outcome = run_byo_ai_draft(&vault_dir, cid, active_ai.as_ref(), Some(&profile_slug), "generative_ui", &llm_prompt, &pulse, &[]).await;
        if let Some(parsed) = extract_openui_program(&outcome.draft) {
            openui_code = parsed;
            engine = outcome.mode;
            provider = outcome.provider;
        }
    }

    (StatusCode::OK, Json(json!({
        "ok": true, "title": title, "openui_code": openui_code, "engine": engine, "provider": provider,
    }))).into_response()
}

pub async fn api_v3_list_saved_surfaces(State(st): State<AppState>, AuthCtx(session): AuthCtx) -> impl IntoResponse {
    if matches!(session.role, Role::Cleaner | Role::TempWorker) {
        return json_err(StatusCode::FORBIDDEN, "Saved Generative UI surfaces are not available for this role");
    }
    let items = read_saved_surfaces(&st, session.active_company_id);
    (StatusCode::OK, Json(json!({ "ok": true, "surfaces": items }))).into_response()
}

pub async fn api_v3_save_surface(
    State(st): State<AppState>, AuthCtx(session): AuthCtx, Json(b): Json<SaveSurfaceBody>,
) -> impl IntoResponse {
    if let Err(r) = enforce_cedar(&session, Action::EditCrm, false) { return r; }
    if !matches!(session.role, Role::Owner | Role::Manager) {
        return json_err(StatusCode::FORBIDDEN, "Pinning custom Generative UI mini-apps requires Owner or Manager role");
    }
    let title = b.title.trim();
    let code = b.openui_code.trim();
    if title.is_empty() || title.len() > 120 || code.is_empty() || code.len() > 24_000 || !code.contains("Surface(") {
        return json_err(StatusCode::BAD_REQUEST, "Valid title and OpenUI Lang Surface program are required");
    }
    let cid = session.active_company_id;
    let mut items = read_saved_surfaces(&st, cid);
    let Ok(id) = statera_pqc::random_token_hex(8) else {
        return json_err(StatusCode::INTERNAL_SERVER_ERROR, "CSPRNG unavailable");
    };
    let entry = SavedOpenUiSurface {
        id, title: title.to_owned(), prompt: b.prompt.trim().chars().take(400).collect(),
        openui_code: code.to_owned(), created_by: session.user_email, created_at: chrono::Utc::now().to_rfc3339(),
    };
    items.insert(0, entry.clone());
    items.truncate(MAX_SAVED_SURFACES);
    if let Err(e) = write_saved_surfaces(&st, cid, &items) {
        return json_err(StatusCode::INTERNAL_SERVER_ERROR, e);
    }
    st.emit_for(cid, "ui_surface", &format!("Pinned OpenUI mini-app '{title}'"));
    (StatusCode::OK, Json(json!({ "ok": true, "surface": entry }))).into_response()
}

pub async fn api_v3_delete_saved_surface(
    State(st): State<AppState>, AuthCtx(session): AuthCtx, AxumPath(id): AxumPath<String>,
) -> impl IntoResponse {
    if !matches!(session.role, Role::Owner | Role::Manager) {
        return json_err(StatusCode::FORBIDDEN, "Removing pinned Generative UI mini-apps requires Owner or Manager role");
    }
    let cid = session.active_company_id;
    let mut items = read_saved_surfaces(&st, cid);
    let before = items.len();
    items.retain(|s| s.id != id);
    if items.len() == before {
        return json_err(StatusCode::NOT_FOUND, "Saved surface not found");
    }
    if let Err(e) = write_saved_surfaces(&st, cid, &items) {
        return json_err(StatusCode::INTERNAL_SERVER_ERROR, e);
    }
    (StatusCode::OK, Json(json!({ "ok": true, "removed": id }))).into_response()
}
