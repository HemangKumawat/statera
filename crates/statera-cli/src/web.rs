//! Razor-thin Axum SSR/HTMX web UI + ONCE `/up` healthcheck + Odoo 20.0 `/json/1/` API.

use std::collections::VecDeque;
use std::fmt::Write as _;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use axum::body::Bytes;
use axum::extract::{Path as AxumPath, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{Html, IntoResponse};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::json;
use statera_core::connectors::{ThreadWebhookEvent, WebhookOutcome, default_dhh_connector_suite};
use statera_store::db::StateraDb;

#[derive(Debug, Clone, serde::Serialize)]
pub(crate) struct LiveEvent {
    pub(crate) seq: u64,
    pub(crate) topic: String,
    pub(crate) summary: String,
    pub(crate) ts: String,
}

#[derive(Debug, Default)]
pub(crate) struct LiveEventLog {
    pub(crate) seq: u64,
    pub(crate) recent: VecDeque<LiveEvent>,
}

#[derive(Clone)]
pub(crate) struct AppState {
    pub(crate) db_path: Arc<PathBuf>,
    pub(crate) webhook_secret: Arc<String>,
    pub(crate) events: Arc<Mutex<LiveEventLog>>,
}

impl AppState {
    pub(crate) fn emit(&self, topic: &str, summary: &str) {
        if let Ok(mut guard) = self.events.lock() {
            guard.seq = guard.seq.saturating_add(1);
            let ts_secs = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_secs());
            let ev = LiveEvent {
                seq: guard.seq,
                topic: topic.to_owned(),
                summary: summary.to_owned(),
                ts: ts_secs.to_string(),
            };
            guard.recent.push_back(ev);
            while guard.recent.len() > 80 {
                let _ = guard.recent.pop_front();
            }
        }
    }

    pub(crate) fn current_seq(&self) -> u64 {
        self.events.lock().map_or(0, |g| g.seq)
    }

    pub(crate) fn events_since(&self, since: u64) -> (u64, Vec<LiveEvent>) {
        self.events.lock().map_or_else(
            |_| (0, Vec::new()),
            |g| {
                let items = g
                    .recent
                    .iter()
                    .filter(|e| e.seq > since)
                    .cloned()
                    .collect();
                (g.seq, items)
            },
        )
    }
}

async fn health_up(State(st): State<AppState>) -> impl IntoResponse {
    match StateraDb::open(&st.db_path).and_then(|db| db.verify_all()) {
        Ok(rep) if rep.ok => (StatusCode::OK, "ok"),
        _ => (StatusCode::SERVICE_UNAVAILABLE, "degraded"),
    }
}

async fn api_verify(State(st): State<AppState>) -> impl IntoResponse {
    match StateraDb::open(&st.db_path).and_then(|db| db.verify_all()) {
        Ok(rep) => (StatusCode::OK, Json(json!(rep))).into_response(),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "ok": false, "error": e.to_string() })),
        )
            .into_response(),
    }
}

async fn api_connectors() -> impl IntoResponse {
    Json(default_dhh_connector_suite())
}

async fn api_describe(State(st): State<AppState>) -> impl IntoResponse {
    let rep = StateraDb::open(&st.db_path).and_then(|db| db.verify_all()).ok();
    Json(json!({
        "product": "Statera",
        "version": env!("CARGO_PKG_VERSION"),
        "once_compatible": true,
        "omarchy_server_door": "statera door",
        "mcp_entrypoint": "statera mcp",
        "thread_hook_route": "POST /threads/hooks/{source}",
        "approval_routes": ["GET /api/v1/approvals", "POST /api/v1/approvals/{id}/approve"],
        "odoo_json_2_route": "POST /json/2/{model}/{method} (Authorization: bearer <token>)",
        "web_version_route": "GET /web/version",
        "tracking_routes": ["GET /t.js", "POST /t/collect", "GET /r/{slug}", "GET /api/v1/roas"],
        "growth_webhooks": ["POST /webhooks/meta/lead", "POST /webhooks/gbp/review"],
        "banking_routes": ["GET /ui/orders/{id}/girocode.svg", "GET /api/v1/export/datev.csv", "POST /ui/bank/import-camt", "POST /ui/bank/sepa-batch"],
        "doc_vault_routes": ["GET /api/v1/docs", "POST /api/v1/docs/ingest", "POST /ui/docs/ingest"],
        "ui_themes": ["obsidian", "chalk"],
        "ui_modes": ["simple", "pro"],
        "lean_theorems": 150,
        "odoo_json_1_routes": [
            "/json/1/account.move",
            "/json/1/account.trial_balance",
            "/json/1/stock.quant",
            "/json/1/product.product",
            "/json/1/sale.order",
            "/json/1/pos.session"
        ],
        "verification": rep,
    }))
}

async fn thread_webhook_ingest(
    State(st): State<AppState>,
    AxumPath(source): AxumPath<String>,
    headers: HeaderMap,
    body: Bytes,
) -> impl IntoResponse {
    let sig = headers
        .get("x-statera-signature")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    let Ok(mut event) = serde_json::from_slice::<ThreadWebhookEvent>(&body) else {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "invalid statera.thread/1 JSON payload" })),
        )
            .into_response();
    };
    if event.source.is_empty() {
        event.source = source;
    }
    let Ok(mut db) = StateraDb::open(&st.db_path) else {
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": "database unavailable" })),
        )
            .into_response();
    };
    match db.ingest_thread_webhook(&body, sig, st.webhook_secret.as_bytes(), &event) {
        Ok(res) if res.outcome == WebhookOutcome::RejectedBadHmac => {
            (StatusCode::UNAUTHORIZED, Json(json!(res))).into_response()
        }
        Ok(res) => (StatusCode::OK, Json(json!(res))).into_response(),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

async fn api_threads(State(st): State<AppState>) -> impl IntoResponse {
    match StateraDb::open(&st.db_path).and_then(|db| db.list_thread_events()) {
        Ok(rows) => (StatusCode::OK, Json(json!(rows))).into_response(),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

async fn api_approvals(State(st): State<AppState>) -> impl IntoResponse {
    match StateraDb::open(&st.db_path).and_then(|db| db.list_proposals()) {
        Ok(rows) => (StatusCode::OK, Json(json!(rows))).into_response(),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

async fn api_approve_proposal(
    State(st): State<AppState>,
    AxumPath(id): AxumPath<u64>,
) -> impl IntoResponse {
    match StateraDb::open(&st.db_path).and_then(|mut db| db.approve_proposal(id)) {
        Ok(res) => (StatusCode::OK, Json(json!(res))).into_response(),
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

async fn odoo_json1_moves(State(st): State<AppState>) -> impl IntoResponse {
    match StateraDb::open(&st.db_path).and_then(|db| db.list_journal_moves(1)) {
        Ok(moves) => (
            StatusCode::OK,
            Json(json!({ "model": "account.move", "count": moves.len(), "records": moves })),
        )
            .into_response(),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

async fn odoo_json1_trial_balance(State(st): State<AppState>) -> impl IntoResponse {
    match StateraDb::open(&st.db_path).and_then(|db| db.trial_balance(1)) {
        Ok(rows) => (
            StatusCode::OK,
            Json(json!({ "model": "account.trial_balance", "count": rows.len(), "records": rows })),
        )
            .into_response(),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

async fn odoo_json1_products(State(st): State<AppState>) -> impl IntoResponse {
    match StateraDb::open(&st.db_path).and_then(|db| db.list_products(1)) {
        Ok(rows) => (
            StatusCode::OK,
            Json(json!({ "model": "product.product", "count": rows.len(), "records": rows })),
        )
            .into_response(),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

async fn odoo_json1_orders(State(st): State<AppState>) -> impl IntoResponse {
    match StateraDb::open(&st.db_path).and_then(|db| db.list_sales_orders(1)) {
        Ok(rows) => (
            StatusCode::OK,
            Json(json!({ "model": "sale.order", "count": rows.len(), "records": rows })),
        )
            .into_response(),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

async fn odoo_json1_pos_sessions(State(st): State<AppState>) -> impl IntoResponse {
    match StateraDb::open(&st.db_path).and_then(|db| db.list_pos_sessions(1)) {
        Ok(rows) => (
            StatusCode::OK,
            Json(json!({ "model": "pos.session", "count": rows.len(), "records": rows })),
        )
            .into_response(),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

async fn odoo_json1_stock_quant(State(st): State<AppState>) -> impl IntoResponse {
    match StateraDb::open(&st.db_path).and_then(|db| db.list_stock_quants(1)) {
        Ok(rows) => {
            let records: Vec<_> = rows
                .into_iter()
                .map(|(product_id, location_id, qty)| {
                    json!({ "product_id": product_id, "location_id": location_id, "quantity": qty })
                })
                .collect();
            (
                StatusCode::OK,
                Json(json!({ "model": "stock.quant", "count": records.len(), "records": records })),
            )
                .into_response()
        }
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "error": e.to_string() })),
        )
            .into_response(),
    }
}

fn fmt_eur_u128(minor: u128) -> String {
    format!("{}.{:02} EUR", minor / 100, minor % 100)
}

fn html_escape(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#x27;"),
            _ => out.push(ch),
        }
    }
    out
}

#[derive(Debug, Default, Deserialize)]
struct DashboardQuery {
    #[serde(default)]
    msg: Option<String>,
    #[serde(default)]
    theme: Option<String>,
    #[serde(default)]
    mode: Option<String>,
    #[serde(default)]
    doc_q: Option<String>,
}

fn fmt_roas(bps: u64) -> String {
    let whole = bps / 10_000;
    let frac = (bps % 10_000) / 100;
    format!("{whole}.{frac:02}x")
}

async fn dashboard_html(
    State(st): State<AppState>,
    Query(q): Query<DashboardQuery>,
) -> impl IntoResponse {
    let Ok(db) = StateraDb::open(&st.db_path) else {
        return Html("<h1>Statera: database unavailable</h1>".to_owned());
    };
    let is_chalk = q
        .theme
        .as_deref()
        .is_some_and(|t| t.eq_ignore_ascii_case("chalk"));
    let is_pro = q
        .mode
        .as_deref()
        .is_some_and(|m| m.eq_ignore_ascii_case("pro"));
    let theme_key = if is_chalk { "chalk" } else { "obsidian" };
    let mode_key = if is_pro { "pro" } else { "simple" };

    let company = html_escape(&db.company_name(1).unwrap_or_else(|_| "Statera".to_owned()));
    let rep = db.verify_all().ok();
    let tb = db.trial_balance(1).unwrap_or_default();
    let contacts = db.list_crm_contacts(1).unwrap_or_default();
    let opps = db.list_crm_opportunities(1).unwrap_or_default();
    let workflows = db.list_crm_workflows(1).unwrap_or_default();
    let orders = db.list_sales_orders(1).unwrap_or_default();
    let pos_sessions = db.list_pos_sessions(1).unwrap_or_default();
    let reservations = db.list_reservations(1).unwrap_or_default();
    let proposals = db.list_proposals().unwrap_or_default();
    let inbox = db.list_inbox_messages(1, 15).unwrap_or_default();
    let capi_rows = db.list_capi_outbox(1, 12).unwrap_or_default();
    let links = db.list_trigger_links(1).unwrap_or_default();
    let roas = db.compute_cash_roas_summary(1).ok();
    let doc_q_str = q.doc_q.clone().unwrap_or_default();
    let docs = db.search_doc_vault(1, &doc_q_str).unwrap_or_default();
    let bank_txs = db.list_bank_transactions(1).unwrap_or_default();
    let sepa_batches = db.list_sepa_batches(1).unwrap_or_default();
    let venues = db.list_venue_spaces(1).unwrap_or_default();
    let menu_items = db.list_menu_items(1).unwrap_or_default();
    let vouchers = db.list_gift_vouchers(1).unwrap_or_default();
    let connectors = default_dhh_connector_suite();

    let flash_html = match q.msg {
        Some(m) if !m.is_empty() => format!(
            "<div class=\"flash\" role=\"status\">{}</div>",
            html_escape(&m)
        ),
        _ => String::new(),
    };

    let (status_ok, status_badge, moves_n, audit_n, deb_s, cred_s) = match rep {
        Some(r) => (
            r.ok,
            if r.ok {
                "VERIFIED · 150 LEAN 4 PROOFS · ML-DSA-65 · X25519MLKEM768"
            } else {
                "DEGRADED — CHECK /api/v1/verify"
            },
            r.posted_moves_checked,
            r.audit_entries_verified,
            fmt_eur_u128(r.total_debit_minor),
            fmt_eur_u128(r.total_credit_minor),
        ),
        None => (false, "UNKNOWN", 0, 0, "0.00 EUR".to_owned(), "0.00 EUR".to_owned()),
    };

    let (posted_rev_s, ad_spend_s, roas_s, capi_ok_n, capi_blk_n) = match roas {
        Some(r) => (
            fmt_eur_u128(u128::from(r.total_posted_revenue_minor)),
            fmt_eur_u128(u128::from(r.total_ad_spend_minor)),
            fmt_roas(r.cash_roas_bps),
            r.capi_admitted_count,
            r.capi_blocked_count,
        ),
        None => ("0.00 EUR".to_owned(), "0.00 EUR".to_owned(), "0.00x".to_owned(), 0, 0),
    };
    let open_deals_n = opps
        .iter()
        .filter(|o| o.converted_order_id.is_none())
        .count();

    let mut inbox_html = String::new();
    for m in &inbox {
        let dir_badge = if m.direction == "inbound" { "IN" } else { "OUT" };
        let _ = write!(
            inbox_html,
            "<tr><td class=\"mono\">#{}</td><td><span class=\"pill\">{}</span></td><td class=\"mono\">{}</td><td>{}</td><td class=\"mono\">#{}</td></tr>",
            m.id,
            html_escape(&m.channel.as_str().to_ascii_uppercase()),
            dir_badge,
            html_escape(&m.body),
            m.contact_id
        );
    }
    if inbox_html.is_empty() {
        inbox_html.push_str(
            "<tr><td colspan=\"5\" class=\"muted\">Inbox clear — Meta Lead Forms, WhatsApp, Email, and Google Reviews arrive here automatically.</td></tr>",
        );
    }

    let mut capi_html = String::new();
    for c in &capi_rows {
        let _ = write!(
            capi_html,
            "<tr><td class=\"mono\">{}</td><td>{}</td><td class=\"mono\">{}</td><td class=\"num\">{}</td><td><span class=\"pill\">{}</span></td><td class=\"mono\">{}…</td></tr>",
            html_escape(c.destination.as_str()),
            html_escape(&c.event_name),
            html_escape(&c.event_id),
            fmt_eur_u128(u128::from(c.revenue_minor)),
            html_escape(c.decision.as_str()),
            html_escape(&c.ml_dsa_sig_prefix)
        );
    }
    if capi_html.is_empty() {
        capi_html.push_str(
            "<tr><td colspan=\"6\" class=\"muted\">No server-side conversions queued yet. Every dispatch requires explicit DSGVO Consent + SHA-256 PII + ML-DSA-65 signature.</td></tr>",
        );
    }

    let mut links_html = String::new();
    for l in &links {
        let _ = write!(
            links_html,
            "<tr><td class=\"mono\"><a href=\"/r/{}\">/r/{}</a></td><td>{}</td><td class=\"mono\">{}</td><td class=\"num\">{}</td></tr>",
            html_escape(&l.slug),
            html_escape(&l.slug),
            html_escape(&l.name),
            html_escape(&l.target_url),
            l.click_count
        );
    }
    if links_html.is_empty() {
        links_html.push_str("<tr><td colspan=\"4\" class=\"muted\">No tracked trigger links yet.</td></tr>");
    }

    let mut rows_html = String::new();
    for r in &tb {
        let _ = write!(
            rows_html,
            "<tr><td class=\"mono\">{}</td><td>{}</td><td class=\"num\">{}</td><td class=\"num\">{}</td></tr>",
            r.code,
            html_escape(&r.name),
            fmt_eur_u128(u128::from(r.debit_minor)),
            fmt_eur_u128(u128::from(r.credit_minor))
        );
    }
    if rows_html.is_empty() {
        rows_html.push_str("<tr><td colspan=\"4\" class=\"muted\">No posted journal moves yet.</td></tr>");
    }

    let mut contact_html = String::new();
    let mut contact_opts = String::new();
    for c in &contacts {
        let dnd_tag = if c.global_dnd { "DND-LOCKED" } else { "Active" };
        let _ = write!(
            contact_html,
            "<tr><td class=\"mono\">#{}</td><td>{}</td><td class=\"mono\">{}</td><td class=\"mono\">{}</td><td>{}</td></tr>",
            c.id,
            html_escape(&c.name),
            html_escape(&c.email_lower),
            html_escape(&c.phone_e164),
            dnd_tag
        );
        let _ = write!(
            contact_opts,
            "<option value=\"{}\">#{} {}</option>",
            c.id,
            c.id,
            html_escape(&c.name)
        );
    }
    if contact_html.is_empty() {
        contact_html.push_str("<tr><td colspan=\"5\" class=\"muted\">No CRM contacts yet.</td></tr>");
    }

    let mut opp_html = String::new();
    for o in &opps {
        let action_btn = if o.converted_order_id.is_some() {
            "<span class=\"muted\">Converted</span>".to_owned()
        } else {
            format!(
                "<form method=\"post\" action=\"/ui/crm/opportunity/{}/convert\" style=\"display:inline\"><button type=\"submit\" class=\"btn-sm\">Won &rarr; Order</button></form>",
                o.id
            )
        };
        let _ = write!(
            opp_html,
            "<tr><td class=\"mono\">#{}</td><td>{}</td><td>{}</td><td class=\"num\">{}</td><td>{:?}</td><td>{}</td></tr>",
            o.id,
            html_escape(&o.title),
            html_escape(&o.stage_name),
            fmt_eur_u128(u128::from(o.monetary_value_minor)),
            o.status,
            action_btn
        );
    }
    if opp_html.is_empty() {
        opp_html.push_str("<tr><td colspan=\"6\" class=\"muted\">No pipeline deals yet.</td></tr>");
    }

    let mut wf_html = String::new();
    for w in &workflows {
        let _ = write!(
            wf_html,
            "<li><strong>{}</strong> <span class=\"muted\">(trigger={}, max_visits={})</span></li>",
            html_escape(&w.name),
            html_escape(&w.trigger_event),
            w.max_visits
        );
    }
    if wf_html.is_empty() {
        wf_html.push_str("<li class=\"muted\">No workflows yet — apply the German Hospitality Snapshot above.</li>");
    }

    let mut order_html = String::new();
    for o in &orders {
        let btns = format!(
            "<form method=\"post\" action=\"/ui/orders/{}/confirm\" style=\"display:inline\"><button type=\"submit\" class=\"btn-sm\">Confirm</button></form> \
             <form method=\"post\" action=\"/ui/orders/{}/invoice\" style=\"display:inline\"><button type=\"submit\" class=\"btn-sm\">Invoice</button></form> \
             <a class=\"btn-link btn-ghost btn-sm\" href=\"/ui/orders/{}/girocode.svg\" target=\"_blank\">GiroCode QR</a>",
            o.id, o.id, o.id
        );
        let _ = write!(
            order_html,
            "<tr><td class=\"mono\">{}</td><td>{}</td><td>{:?}</td><td class=\"num\">{}</td><td>{} / {}</td><td>{}</td></tr>",
            html_escape(&o.reference),
            html_escape(&o.buyer_name),
            o.state,
            fmt_eur_u128(u128::from(o.gross_total_minor)),
            if o.delivered { "Delivered" } else { "Pending" },
            if o.invoiced { "Invoiced" } else { "Open" },
            btns
        );
    }
    if order_html.is_empty() {
        order_html.push_str("<tr><td colspan=\"6\" class=\"muted\">No sales orders yet.</td></tr>");
    }

    let latest_girocode_html = orders.first().map_or_else(String::new, |o| {
        format!(
            "<div style=\"display:flex;align-items:center;gap:1rem;margin-top:0.9rem;padding:0.75rem;border:1px solid var(--border);background:var(--surface-2)\">\
               <img src=\"/ui/orders/{}/girocode.svg\" width=\"96\" height=\"96\" alt=\"SEPA GiroCode QR\" style=\"background:#fff;padding:4px;border:1px solid var(--border)\" />\
               <div><div class=\"label\" style=\"margin-bottom:0.2rem\">0%-Fee SEPA GiroCode QR · Instant German Bank Scan-to-Pay</div>\
               <div class=\"mono\" style=\"font-size:13px\">{} — {} ({})</div>\
               <div class=\"muted\" style=\"font-size:12px\">EPC069-12 v002 · Sparkasse · ING · DKB · Volksbank · N26</div></div>\
             </div>",
            o.id,
            html_escape(&o.reference),
            html_escape(&o.buyer_name),
            fmt_eur_u128(u128::from(o.gross_total_minor))
        )
    });

    let mut doc_html = String::new();
    for d in &docs {
        let amt_s = if d.amount_minor > 0 {
            fmt_eur_u128(u128::from(d.amount_minor))
        } else {
            "—".to_owned()
        };
        let _ = write!(
            doc_html,
            "<tr><td class=\"mono\">{}</td><td class=\"mono\" style=\"word-break:break-all\">{}</td><td><span class=\"pill\">{}</span></td><td>{}</td><td class=\"num\">{}</td><td class=\"mono\">{}Y GoBD</td></tr>",
            html_escape(&d.original_name),
            html_escape(&d.canonical_rel_path),
            html_escape(&d.venue),
            html_escape(&d.counterparty),
            amt_s,
            d.retention_years
        );
    }
    if doc_html.is_empty() {
        doc_html.push_str(
            "<tr><td colspan=\"6\" class=\"muted\">Drop or paste any messy invoice, bank statement, contract, or Z-Bon below — Statera auto-renames &amp; sorts it into GoBD folders.</td></tr>",
        );
    }

    let mut venue_html = String::new();
    for v in &venues {
        let _ = write!(
            venue_html,
            "<tr><td><strong>{}</strong></td><td>{}</td><td class=\"num\">{}</td><td class=\"num\">{}</td><td class=\"muted\">{}</td></tr>",
            html_escape(&v.venue_name),
            html_escape(&v.room_name),
            v.capacity_seated,
            v.capacity_standing,
            html_escape(&v.notes)
        );
    }
    if venue_html.is_empty() {
        venue_html.push_str("<tr><td colspan=\"5\" class=\"muted\">No hospitality venues/rooms configured yet.</td></tr>");
    }

    let mut menu_html = String::new();
    for m in &menu_items {
        let _ = write!(
            menu_html,
            "<tr><td>{}</td><td>{}</td><td><strong>{}</strong></td><td class=\"num\">{}</td><td><span class=\"pill\">{}% ({})</span></td></tr>",
            html_escape(&m.venue_name),
            html_escape(&m.category),
            html_escape(&m.name),
            fmt_eur_u128(u128::from(m.price_minor)),
            m.vat_bps / 100,
            html_escape(m.dining_mode.as_str())
        );
    }
    if menu_html.is_empty() {
        menu_html.push_str("<tr><td colspan=\"5\" class=\"muted\">No menu items yet.</td></tr>");
    }

    let mut voucher_html = String::new();
    for v in &vouchers {
        let _ = write!(
            voucher_html,
            "<tr><td class=\"mono\">{}</td><td>{}</td><td class=\"num\">{}</td><td class=\"num\"><strong>{}</strong></td><td class=\"mono\">SKR03 1718</td></tr>",
            html_escape(&v.code),
            html_escape(&v.recipient_name),
            fmt_eur_u128(u128::from(v.initial_minor)),
            fmt_eur_u128(u128::from(v.balance_minor))
        );
    }
    if voucher_html.is_empty() {
        voucher_html.push_str("<tr><td colspan=\"5\" class=\"muted\">No gift vouchers issued yet.</td></tr>");
    }

    let mut bank_html = String::new();
    for b in &bank_txs {
        let dir = if b.is_credit { "CRDT +" } else { "DBIT -" };
        let _ = write!(
            bank_html,
            "<tr><td class=\"mono\">{}</td><td class=\"mono\">{}</td><td><span class=\"pill\">{}</span></td><td class=\"num\">{}</td><td>{}</td><td class=\"mono\">{}</td></tr>",
            html_escape(&b.booking_date),
            html_escape(&b.bank_tx_id),
            dir,
            fmt_eur_u128(u128::from(b.amount_minor)),
            html_escape(&b.remittance_info),
            if b.matched_ref.is_empty() { "—" } else { &b.matched_ref }
        );
    }
    if bank_html.is_empty() {
        bank_html.push_str("<tr><td colspan=\"6\" class=\"muted\">No CAMT.053 bank statement lines imported yet.</td></tr>");
    }

    let mut sepa_html = String::new();
    for s in &sepa_batches {
        let _ = write!(
            sepa_html,
            "<tr><td class=\"mono\">{}</td><td>{}</td><td class=\"num\">{}</td><td><span class=\"pill\">{:?}</span></td><td class=\"mono\">{}…</td></tr>",
            html_escape(&s.msg_id),
            html_escape(&s.creditor_name),
            fmt_eur_u128(u128::from(s.amount_minor)),
            s.outcome,
            html_escape(&s.ml_dsa_sig_prefix)
        );
    }
    if sepa_html.is_empty() {
        sepa_html.push_str("<tr><td colspan=\"5\" class=\"muted\">No outbound SEPA pain.001 batches yet.</td></tr>");
    }

    let mut pos_html = String::new();
    for p in &pos_sessions {
        let controls = if p.z_report_posted {
            "<span class=\"muted\">Z-Report Booked</span>".to_owned()
        } else {
            format!(
                "<form method=\"post\" action=\"/ui/pos/{}/sell\" class=\"inline-f\">\
                   <input name=\"amount_eur\" value=\"19.90\" style=\"width:70px\" /> \
                   <select name=\"method\"><option value=\"cash\">Cash</option><option value=\"card\">Card</option></select> \
                   <label class=\"chk\"><input type=\"checkbox\" name=\"bsi_tse\" value=\"1\" checked /> BSI TSE</label> \
                   <button type=\"submit\" class=\"btn-sm\">Sell</button>\
                 </form> \
                 <form method=\"post\" action=\"/ui/pos/{}/close\" style=\"display:inline\"><button type=\"submit\" class=\"btn-sm\">Close Z</button></form>",
                p.id, p.id
            )
        };
        let _ = write!(
            pos_html,
            "<tr><td class=\"mono\">#{}</td><td>{:?}</td><td class=\"num\">{}</td><td class=\"num\">{}</td><td>{}</td></tr>",
            p.id,
            p.state,
            fmt_eur_u128(u128::from(p.cash_sales_minor)),
            fmt_eur_u128(u128::from(p.card_sales_minor)),
            controls,
        );
    }
    if pos_html.is_empty() {
        pos_html.push_str("<tr><td colspan=\"5\" class=\"muted\">No POS sessions yet.</td></tr>");
    }

    let mut res_html = String::new();
    for r in &reservations {
        let _ = write!(
            res_html,
            "<tr><td class=\"mono\">#{}</td><td>{}</td><td>{}</td><td class=\"mono\">[{}, {})</td></tr>",
            r.asset_id,
            html_escape(&r.asset_name),
            html_escape(&r.guest_or_customer),
            r.start_ms,
            r.end_ms
        );
    }
    if res_html.is_empty() {
        res_html.push_str("<tr><td colspan=\"4\" class=\"muted\">No confirmed reservations yet.</td></tr>");
    }

    let mut prop_html = String::new();
    for pr in &proposals {
        let _ = write!(
            prop_html,
            "<li><strong>#{}</strong> [{:?}] {} <form method=\"post\" action=\"/ui/approvals/{}/approve\" style=\"display:inline\"><button type=\"submit\" class=\"btn-sm\">Approve</button></form></li>",
            pr.id,
            pr.status,
            html_escape(&pr.summary),
            pr.id
        );
    }
    if prop_html.is_empty() {
        prop_html.push_str("<li class=\"muted\">No pending draft proposals.</li>");
    }

    let mut conn_html = String::new();
    for c in &connectors {
        let _ = write!(
            conn_html,
            "<li><strong>{:?}</strong> <span class=\"muted\">({})</span> — replaces {}</li>",
            c.kind, c.upstream_repo, c.replaces_odoo
        );
    }

    let theme_css = if is_chalk {
        ":root { color-scheme: light; --bg:#f7f7f5; --surface:#ffffff; --surface-2:#f0f0ec; --fg:#0a0a0c; --muted:#52525b; --accent:#d90429; --accent-fg:#ffffff; --ok:#047857; --ok-fg:#ffffff; --border:#d4d4d8; }"
    } else {
        ":root { color-scheme: dark; --bg:#09090b; --surface:#111114; --surface-2:#18181d; --fg:#f4f4f5; --muted:#a1a1aa; --accent:#e11d48; --accent-fg:#ffffff; --ok:#10b981; --ok-fg:#052e16; --border:#232329; }"
    };
    let badge_class = if status_ok { "badge badge-ok" } else { "badge badge-err" };
    let next_theme = if is_chalk { "obsidian" } else { "chalk" };
    let next_theme_label = if is_chalk { "STARK OBSIDIAN" } else { "STARK CHALK" };
    let next_mode = if is_pro { "simple" } else { "pro" };
    let next_mode_label = if is_pro { "SIMPLE OWNER MODE" } else { "PRO / ENGINEER MODE" };

    let pro_sections_html = if is_pro {
        format!(
            r#"
  <section class="card" id="hospitality">
    <div class="section-head">
      <div class="label" style="margin:0">06 · Hospitality Multi-Venue Spaces, 19%/7% Menus &amp; Gift Vouchers (HospitalityAndDocs.lean)</div>
      <span class="mono muted">Venues/Rooms: {venues_n} · Menu Items: {menu_n} · Active Vouchers: {vouchers_n}</span>
    </div>
    <table>
      <thead><tr><th>Venue</th><th>Room / Space</th><th class="num">Seated</th><th class="num">Standing</th><th>Notes</th></tr></thead>
      <tbody>{venue_html}</tbody>
    </table>
    <form method="post" action="/ui/hospitality/venue" class="bar-form">
      <input type="hidden" name="theme" value="{theme_key}" /><input type="hidden" name="mode" value="{mode_key}" />
      <input name="venue_name" placeholder="Venue (e.g. Seeblick Pavillon)" required />
      <input name="room_name" placeholder="Room (e.g. Seesaal)" required style="width:140px" />
      <input name="capacity_seated" type="number" value="120" style="width:82px" />
      <input name="capacity_standing" type="number" value="200" style="width:82px" />
      <input name="notes" placeholder="Notes" />
      <button type="submit" class="btn-ghost">Add Space</button>
    </form>

    <div class="label" style="margin-top:1.1rem">Menu Catalog (19% Dine-In · 7% Takeaway · Lean-Proved VAT)</div>
    <table>
      <thead><tr><th>Venue</th><th>Category</th><th>Item</th><th class="num">Price</th><th>German VAT</th></tr></thead>
      <tbody>{menu_html}</tbody>
    </table>
    <form method="post" action="/ui/hospitality/menu" class="bar-form">
      <input type="hidden" name="theme" value="{theme_key}" /><input type="hidden" name="mode" value="{mode_key}" />
      <input name="venue_name" placeholder="Venue" required style="width:155px" />
      <input name="category" placeholder="Category" value="Main" style="width:105px" />
      <input name="name" placeholder="Dish / Package" required />
      <input name="price_eur" value="24.50" style="width:90px" />
      <select name="dining_mode"><option value="dine_in">Dine-In (19%)</option><option value="takeaway">Takeaway (7%)</option></select>
      <button type="submit" class="btn-ghost">Add Menu Item</button>
    </form>

    <div class="label" style="margin-top:1.1rem">Digital Gift Vouchers (SKR03 1718 Deferred Liability · Non-Overdraw Proved)</div>
    <table>
      <thead><tr><th>Code</th><th>Recipient</th><th class="num">Issued</th><th class="num">Remaining</th><th>GL Account</th></tr></thead>
      <tbody>{voucher_html}</tbody>
    </table>
    <form method="post" action="/ui/hospitality/voucher/issue" class="bar-form">
      <input type="hidden" name="theme" value="{theme_key}" /><input type="hidden" name="mode" value="{mode_key}" />
      <input name="code" placeholder="GASTRO-GIFT-50" required style="width:145px" />
      <input name="recipient_name" placeholder="Recipient Name" required />
      <input name="amount_eur" value="100.00" style="width:95px" />
      <button type="submit">Issue Voucher</button>
    </form>
    <form method="post" action="/ui/hospitality/voucher/redeem" class="bar-form">
      <input type="hidden" name="theme" value="{theme_key}" /><input type="hidden" name="mode" value="{mode_key}" />
      <input name="code" placeholder="Voucher Code" required style="width:145px" />
      <input name="amount_eur" value="40.00" style="width:95px" />
      <input name="venue_name" placeholder="Venue" value="Main Restaurant" />
      <button type="submit" class="btn-ghost">Redeem Voucher</button>
    </form>
  </section>

  <section class="card" id="banking">
    <div class="section-head">
      <div class="label" style="margin:0">07 · Open Banking (ISO 20022 CAMT.053 · SEPA pain.001 Dual-Control · DATEV EXTF) &amp; Cedar Policy</div>
      <a class="btn-link btn-ghost btn-sm" href="/api/v1/export/datev.csv">Download DATEV EXTF CSV</a>
    </div>
    <table>
      <thead><tr><th>Date</th><th>Bank Ref</th><th>Dir</th><th class="num">Amount</th><th>Remittance</th><th>Matched Ref</th></tr></thead>
      <tbody>{bank_html}</tbody>
    </table>
    <form method="post" action="/ui/bank/import-camt" class="bar-form">
      <input type="hidden" name="theme" value="{theme_key}" /><input type="hidden" name="mode" value="{mode_key}" />
      <input name="bank_account" value="DE89370400440532013000" style="width:205px" />
      <input name="camt_xml" placeholder="Paste ISO 20022 <BkToCstmrStmt> XML..." required style="flex:1;min-width:240px" />
      <button type="submit">Import CAMT.053</button>
    </form>

    <div class="label" style="margin-top:1.1rem">Outbound SEPA pain.001 Batches (Passkey Dual-Control &gt; EUR 1,000 + ML-DSA-65)</div>
    <table>
      <thead><tr><th>Msg ID</th><th>Creditor</th><th class="num">Amount</th><th>Lean 4 Gate</th><th>ML-DSA-65 Sig</th></tr></thead>
      <tbody>{sepa_html}</tbody>
    </table>
    <form method="post" action="/ui/bank/sepa-batch" class="bar-form">
      <input type="hidden" name="theme" value="{theme_key}" /><input type="hidden" name="mode" value="{mode_key}" />
      <input name="msg_id" value="SEPA-2026-01" style="width:125px" />
      <input name="creditor_name" placeholder="Supplier GmbH" required />
      <input name="creditor_iban" value="DE12500105170648489890" style="width:195px" />
      <input name="amount_eur" value="1500.00" style="width:95px" />
      <input name="remittance" placeholder="Invoice Ref" style="width:115px" />
      <label class="chk"><input type="checkbox" name="passkey_cosigned" value="1" /> Passkey Co-Sign</label>
      <button type="submit" class="btn-ghost">Submit SEPA Batch</button>
    </form>

    <div class="label" style="margin-top:1.1rem">Cedar-Compatible RBAC/ABAC Policy Simulator (BankingAndSecurity.lean · Forbid Overrides Permit)</div>
    <form method="post" action="/ui/policy/check" class="bar-form">
      <input type="hidden" name="theme" value="{theme_key}" /><input type="hidden" name="mode" value="{mode_key}" />
      <select name="role"><option value="owner">Owner</option><option value="manager">Manager</option><option value="waiter_pos">Waiter / POS</option><option value="tax_advisor">Tax Advisor (Steuerberater)</option><option value="ai_agent">AI Agent</option></select>
      <select name="action"><option value="export_pii">Export PII</option><option value="approve_sepa_batch">Approve SEPA Batch</option><option value="ring_pos">Ring POS</option><option value="read_ledger">Read Ledger</option><option value="mutate_ledger">Mutate Ledger</option><option value="rotate_keys">Rotate PQC Keys</option></select>
      <label class="chk"><input type="checkbox" name="passkey_verified" value="1" /> Hardware Passkey Verified</label>
      <button type="submit" class="btn-ghost">Evaluate Policy</button>
    </form>
  </section>

  <section class="card" id="attribution">
    <div class="section-head">
      <div class="label">08 · Attribution Vault, Real-Cash ROAS &amp; DSGVO-Proved CAPI Outbox (AttributionAndCapi.lean)</div>
      <span class="mono muted">Ad Spend: {ad_spend_s} · Admitted: {capi_ok_n} · Blocked: {capi_blk_n}</span>
    </div>
    <p class="muted" style="margin:0 0 0.65rem">Drop-in 1st-party snippet: <code class="mono">&lt;script defer src="/t.js"&gt;&lt;/script&gt;</code> · Zero third-party cookies · First-touch immutable · SHA-256 PII + ML-DSA-65 signed.</p>
    <table>
      <thead><tr><th>Destination</th><th>Event</th><th>Event ID</th><th class="num">Revenue</th><th>Lean 4 Gate</th><th>ML-DSA-65 Sig</th></tr></thead>
      <tbody>{capi_html}</tbody>
    </table>
    <form method="post" action="/ui/capi/queue" class="bar-form">
      <input type="hidden" name="theme" value="{theme_key}" /><input type="hidden" name="mode" value="{mode_key}" />
      <select name="contact_id" required>{contact_opts}</select>
      <select name="destination"><option value="meta_capi">Meta CAPI</option><option value="google_offline">Google Offline Ads</option><option value="ga4_measurement">GA4 Measurement</option></select>
      <input name="event_name" value="Purchase" style="width:105px" />
      <input name="event_id" placeholder="evt-inv-001" required style="width:125px" />
      <input name="source_doc" value="INV-2026-001" style="width:125px" />
      <input name="revenue_eur" value="1500.00" style="width:100px" />
      <button type="submit">Queue PQC CAPI</button>
    </form>
    <form method="post" action="/ui/spend/add" class="bar-form">
      <input type="hidden" name="theme" value="{theme_key}" /><input type="hidden" name="mode" value="{mode_key}" />
      <select name="platform"><option value="meta">Meta Ads</option><option value="google">Google Ads</option><option value="openai">OpenAI Ads</option></select>
      <input name="campaign" placeholder="Campaign name" required />
      <input name="spend_eur" value="250.00" style="width:100px" />
      <button type="submit" class="btn-ghost">Log Ad Spend</button>
    </form>

    <div class="label" style="margin-top:1.15rem">Tracked Trigger Links (/r/&lt;slug&gt;)</div>
    <table>
      <thead><tr><th>Short Link</th><th>Label</th><th>Destination</th><th class="num">Clicks</th></tr></thead>
      <tbody>{links_html}</tbody>
    </table>
    <form method="post" action="/ui/links/create" class="bar-form">
      <input type="hidden" name="theme" value="{theme_key}" /><input type="hidden" name="mode" value="{mode_key}" />
      <input name="slug" placeholder="brochure" required style="width:110px" />
      <input name="name" placeholder="Wedding Brochure" required />
      <input name="target_url" placeholder="https://example.de/brochure" required style="min-width:210px" />
      <button type="submit" class="btn-ghost">Create Trigger Link</button>
    </form>
  </section>

  <section class="card" id="ledger">
    <div class="section-head">
      <div class="label">09 · Double-Entry Trial Balance (SKR03 · Exact Integer Minor Units)</div>
      <span class="mono muted">Moves: {moves_n} · Dr {deb_s} = Cr {cred_s}</span>
    </div>
    <table>
      <thead><tr><th>Account</th><th>Name</th><th class="num">Debit</th><th class="num">Credit</th></tr></thead>
      <tbody>{rows_html}</tbody>
    </table>
  </section>

  <section class="card" id="approvals">
    <div class="label">10 · Human Co-Sign Approval Queue (ApprovalAndUstva.lean)</div>
    <ul>{prop_html}</ul>
  </section>

  <section class="card" id="apis">
    <div class="label">11 · Machine APIs, Odoo 19/20 /json/2/, 21-Tool MCP &amp; Omarchy Companions</div>
    <ul>
      <li><a href="/up">/up</a> · <a href="/web/version">/web/version</a> · <a href="/api/v1/verify">/api/v1/verify</a> · <a href="/api/v1/roas">/api/v1/roas</a> · <a href="/api/v1/docs">/api/v1/docs</a> · <a href="/api/v1/export/datev.csv">/api/v1/export/datev.csv</a> · <a href="/t.js">/t.js</a></li>
      <li><span class="mono">POST /json/2/{{model}}/{{method}}</span> · <span class="mono">POST /webhooks/meta/lead</span> · <span class="mono">POST /webhooks/gbp/review</span> · <span class="mono">POST /api/v1/docs/ingest</span></li>
      {conn_html}
    </ul>
  </section>"#,
            venues_n = venues.len(),
            menu_n = menu_items.len(),
            vouchers_n = vouchers.len(),
        )
    } else {
        format!(
            r#"
  <section class="card simple-footer">
    <div class="section-head">
      <div>
        <div class="label">06 · Security, Banking, DATEV &amp; Backup Proof</div>
        <div style="font-size:15px;font-weight:600">All books balanced ({deb_s} = {cred_s}) · {audit_n} post-quantum ML-DSA-65 audit links · {docs_n} GoBD auto-sorted documents verified.</div>
      </div>
      <div style="display:flex;gap:0.5rem;flex-wrap:wrap">
        <a class="btn-link btn-ghost" href="/api/v1/export/datev.csv">DATEV Export</a>
        <a class="btn-link" href="/?theme={theme_key}&amp;mode=pro">Open Banking, Venues &amp; Engineer Mode &rarr;</a>
      </div>
    </div>
  </section>"#,
            docs_n = docs.len(),
        )
    };

    Html(format!(
        r##"<!doctype html>
<html lang="en" data-theme="{theme_key}" data-mode="{mode_key}">
<head>
  <meta charset="utf-8" />
  <meta name="viewport" content="width=device-width,initial-scale=1" />
  <title>{company} — STATERA</title>
  <style>
    {theme_css}
    * {{ box-sizing:border-box; }}
    body {{ margin:0; padding:1.5rem 1.25rem 3rem; background:var(--bg); color:var(--fg); font:15px/1.55 ui-sans-serif,system-ui,-apple-system,"Segoe UI",sans-serif; max-width:1140px; margin-inline:auto; transition:background 120ms cubic-bezier(.2,0,0,1),color 120ms cubic-bezier(.2,0,0,1); }}
    header {{ display:flex; flex-wrap:wrap; justify-content:space-between; align-items:flex-end; gap:1rem; border-bottom:2px solid var(--fg); padding-bottom:1rem; margin-bottom:1.25rem; }}
    .brand {{ display:flex; align-items:baseline; gap:0.75rem; flex-wrap:wrap; }}
    h1 {{ margin:0; font-size:1.65rem; font-weight:800; letter-spacing:0.06em; text-transform:uppercase; }}
    .sub {{ color:var(--muted); font-size:12px; letter-spacing:0.06em; text-transform:uppercase; margin-top:0.2rem; }}
    .controls {{ display:flex; flex-wrap:wrap; gap:0.5rem; align-items:center; }}
    .badge {{ font:700 11px/1 ui-monospace,SFMono-Regular,Menlo,monospace; letter-spacing:0.06em; padding:0.5rem 0.75rem; border-radius:2px; text-transform:uppercase; }}
    .badge-ok {{ background:var(--ok); color:var(--ok-fg); }}
    .badge-err {{ background:var(--accent); color:var(--accent-fg); }}
    .toggle {{ display:inline-flex; align-items:center; min-height:38px; padding:0 0.85rem; border:1px solid var(--border); background:var(--surface); color:var(--fg); font:700 11px/1 ui-monospace,monospace; letter-spacing:0.07em; text-transform:uppercase; text-decoration:none; border-radius:2px; }}
    .toggle:hover {{ border-color:var(--accent); color:var(--accent); }}
    .quick-nav {{ display:flex; flex-wrap:wrap; gap:0.5rem; margin-bottom:1.25rem; }}
    .quick-nav a {{ display:inline-flex; align-items:center; min-height:44px; padding:0 1rem; border:1px solid var(--border); background:var(--surface); color:var(--fg); font:700 12px/1 ui-sans-serif,system-ui,sans-serif; letter-spacing:0.06em; text-transform:uppercase; text-decoration:none; border-radius:2px; }}
    .quick-nav a:hover {{ border-color:var(--accent); }}
    .flash {{ background:var(--surface-2); border-left:4px solid var(--accent); border-top:1px solid var(--border); border-right:1px solid var(--border); border-bottom:1px solid var(--border); color:var(--fg); padding:0.75rem 1rem; margin-bottom:1.25rem; font:600 13px/1.4 ui-monospace,monospace; }}
    .grid {{ display:grid; grid-template-columns:repeat(auto-fit,minmax(195px,1fr)); gap:0.75rem; margin-bottom:1.35rem; }}
    .kpi {{ background:var(--surface); border:1px solid var(--border); padding:1rem 1.05rem; border-radius:2px; }}
    .card {{ background:var(--surface); border:1px solid var(--border); padding:1.15rem 1.2rem; margin-bottom:1.2rem; border-radius:2px; }}
    .section-head {{ display:flex; justify-content:space-between; align-items:center; flex-wrap:wrap; gap:0.65rem; margin-bottom:0.65rem; }}
    .label {{ color:var(--muted); font:700 11px/1.2 ui-monospace,monospace; text-transform:uppercase; letter-spacing:0.09em; margin-bottom:0.45rem; }}
    .val {{ font:800 1.45rem/1.2 ui-monospace,SFMono-Regular,Menlo,monospace; font-variant-numeric:tabular-nums; letter-spacing:-0.02em; }}
    .val-accent {{ color:var(--accent); }}
    table {{ width:100%; border-collapse:collapse; margin-top:0.35rem; }}
    th, td {{ text-align:left; padding:0.55rem 0.6rem; border-bottom:1px solid var(--border); vertical-align:middle; }}
    th {{ color:var(--muted); font:700 11px/1.2 ui-monospace,monospace; text-transform:uppercase; letter-spacing:0.07em; }}
    .mono, .num {{ font-family:ui-monospace,SFMono-Regular,Menlo,monospace; font-variant-numeric:tabular-nums; }}
    .num {{ text-align:right; }}
    .muted {{ color:var(--muted); }}
    .pill {{ display:inline-block; font:700 10px/1 ui-monospace,monospace; letter-spacing:0.06em; padding:0.25rem 0.45rem; border:1px solid var(--border); background:var(--surface-2); border-radius:2px; text-transform:uppercase; }}
    a {{ color:var(--accent); text-decoration:none; }}
    a:hover {{ text-decoration:underline; }}
    ul {{ margin:0.4rem 0 0; padding-left:1.2rem; }}
    li {{ margin:0.3rem 0; }}
    .bar-form {{ display:flex; flex-wrap:wrap; gap:0.5rem; margin-top:0.85rem; align-items:center; }}
    .inline-f {{ display:inline-flex; flex-wrap:wrap; gap:0.4rem; align-items:center; }}
    input, select {{ min-height:42px; background:var(--bg); color:var(--fg); border:1px solid var(--border); border-radius:2px; padding:0.4rem 0.65rem; font:inherit; }}
    input:focus-visible, select:focus-visible, button:focus-visible, a:focus-visible {{ outline:2px solid var(--accent); outline-offset:2px; }}
    button, .btn-link {{ display:inline-flex; align-items:center; justify-content:center; min-height:42px; background:var(--accent); color:var(--accent-fg); border:1px solid var(--accent); border-radius:2px; padding:0 1rem; font:700 12px/1 ui-monospace,monospace; letter-spacing:0.06em; text-transform:uppercase; cursor:pointer; text-decoration:none; }}
    button:hover, .btn-link:hover {{ filter:brightness(1.08); text-decoration:none; }}
    .btn-ghost {{ background:transparent; color:var(--fg); border:1px solid var(--border); }}
    .btn-ghost:hover {{ border-color:var(--accent); color:var(--accent); }}
    .btn-sm {{ min-height:34px; padding:0 0.65rem; font-size:11px; }}
    .chk {{ display:inline-flex; align-items:center; gap:0.35rem; font-size:13px; color:var(--muted); min-height:42px; }}
    .chk input {{ min-height:auto; width:18px; height:18px; }}
  </style>
</head>
<body>
  <header>
    <div>
      <div class="brand">
        <h1>STATERA</h1>
        <span class="mono muted">// {company}</span>
      </div>
      <div class="sub">Stark Varg Edition · Formally Verified Post-Quantum Rust ERP &amp; Growth CRM</div>
    </div>
    <div class="controls">
      <span class="{badge_class}">{status_badge}</span>
      <a class="toggle" href="/?theme={next_theme}&amp;mode={mode_key}">{next_theme_label}</a>
      <a class="toggle" href="/?theme={theme_key}&amp;mode={next_mode}">{next_mode_label}</a>
    </div>
  </header>

  {flash_html}

  <nav class="quick-nav" aria-label="Daily stations">
    <a href="#inbox">01 · Inbox &amp; Reviews</a>
    <a href="#bookings">02 · Bookings</a>
    <a href="#crm">03 · Deals &amp; Contacts</a>
    <a href="#money">04 · Money &amp; POS</a>
    <a href="#docs">05 · Auto-Sort Docs</a>
    <a href="/?theme={theme_key}&amp;mode={next_mode}">{next_mode_label}</a>
  </nav>

  <section class="grid" aria-label="Live telemetry">
    <div class="kpi"><div class="label">Posted Cash Revenue</div><div class="val">{posted_rev_s}</div></div>
    <div class="kpi"><div class="label">True Cash ROAS</div><div class="val val-accent">{roas_s}</div></div>
    <div class="kpi"><div class="label">Open Pipeline Deals</div><div class="val">{open_deals_n}</div></div>
    <div class="kpi"><div class="label">Inbox &amp; Reviews</div><div class="val">{inbox_count}</div></div>
    <div class="kpi"><div class="label">ML-DSA-65 Audit Links</div><div class="val">{audit_n}</div></div>
  </section>

  <section class="card" id="inbox">
    <div class="section-head">
      <div class="label" style="margin:0">01 · Unified 6-Channel Inbox &amp; Google Reviews (Email · SMS · Call · WhatsApp · FB/IG · GBP)</div>
    </div>
    <table>
      <thead><tr><th>ID</th><th>Channel</th><th>Dir</th><th>Message / Review</th><th>Contact</th></tr></thead>
      <tbody>{inbox_html}</tbody>
    </table>
    <form method="post" action="/ui/inbox/reply" class="bar-form">
      <input type="hidden" name="theme" value="{theme_key}" /><input type="hidden" name="mode" value="{mode_key}" />
      <select name="contact_id" required>{contact_opts}</select>
      <select name="channel"><option value="whatsapp">WhatsApp</option><option value="email">Email</option><option value="sms">SMS</option><option value="fb">FB / IG</option><option value="gmb">Google Review Reply</option></select>
      <input name="body" placeholder="Write reply (Lean 4 DND-protected)..." required style="flex:1;min-width:220px" />
      <button type="submit">Send Reply</button>
    </form>
  </section>

  <section class="card" id="bookings">
    <div class="label">02 · Venue, Table &amp; Asset Bookings (SubscriptionsAndRental.lean · Zero Double-Booking)</div>
    <table>
      <thead><tr><th>Asset</th><th>Room / Resource</th><th>Guest / Customer</th><th>Interval [start, end)</th></tr></thead>
      <tbody>{res_html}</tbody>
    </table>
    <form method="post" action="/ui/reserve" class="bar-form">
      <input name="asset_id" type="number" value="101" style="width:76px" />
      <input name="asset_name" value="Seeterrasse" style="width:135px" />
      <input name="customer" placeholder="Guest or Event Name" required />
      <input name="start_ms" type="number" value="1000" style="width:95px" />
      <input name="end_ms" type="number" value="2000" style="width:95px" />
      <button type="submit">Book Slot</button>
    </form>
  </section>

  <section class="card" id="crm">
    <div class="section-head">
      <div class="label" style="margin:0">03 · Deals, Contacts &amp; DSGVO Consent (GrowthAndWorkflows.lean)</div>
      <form method="post" action="/ui/snapshot/hospitality"><button type="submit" class="btn-ghost btn-sm">Apply Hospitality Snapshot</button></form>
    </div>
    <table>
      <thead><tr><th>ID</th><th>Contact</th><th>Email</th><th>Phone</th><th>DND</th></tr></thead>
      <tbody>{contact_html}</tbody>
    </table>
    <form method="post" action="/ui/crm/contact" class="bar-form">
      <input name="name" placeholder="Guest / Client Name" required />
      <input name="email" placeholder="email@example.de" />
      <input name="phone" placeholder="+49151..." />
      <input name="source_utm" placeholder="Source / UTM" style="width:120px" />
      <label class="chk"><input type="checkbox" name="promo_consent" value="1" checked /> DSGVO Opt-In</label>
      <label class="chk"><input type="checkbox" name="global_dnd" value="1" /> DND Lock</label>
      <button type="submit">Add Contact</button>
    </form>

    <div class="label" style="margin-top:1.15rem">Pipeline Deals (1-Click Won &rarr; Sales Order)</div>
    <table>
      <thead><tr><th>ID</th><th>Deal</th><th>Stage</th><th class="num">Value</th><th>Status</th><th>Action</th></tr></thead>
      <tbody>{opp_html}</tbody>
    </table>
    <form method="post" action="/ui/crm/opportunity" class="bar-form">
      <select name="contact_id" required>{contact_opts}</select>
      <input name="title" placeholder="Deal title (e.g. Wedding 80p)" required />
      <input name="stage_name" value="Angebot" style="width:120px" />
      <input name="value_eur" value="2500.00" style="width:105px" />
      <button type="submit">Add Deal</button>
    </form>
    <ul>{wf_html}</ul>
  </section>

  <section class="card" id="money">
    <div class="label">04 · Orders, XRechnung 3.0 Invoices &amp; German BSI TSE Cash Register (POS)</div>
    <table>
      <thead><tr><th>Ref</th><th>Buyer</th><th>State</th><th class="num">Gross</th><th>Fulfillment</th><th>Actions</th></tr></thead>
      <tbody>{order_html}</tbody>
    </table>
    <form method="post" action="/ui/orders/create" class="bar-form">
      <input name="reference" placeholder="SO-2026-002" required style="width:135px" />
      <input name="buyer_name" placeholder="Buyer GmbH" required />
      <input name="qty" type="number" min="1" value="1" style="width:76px" />
      <input name="unit_net_eur" value="100.00" style="width:95px" />
      <button type="submit">Create Order</button>
    </form>
    {latest_girocode_html}

    <div class="label" style="margin-top:1.15rem">Cash Register (PosTse.lean · KassenSichV BSI TSE)</div>
    <table>
      <thead><tr><th>Session</th><th>State</th><th class="num">Cash</th><th class="num">Card</th><th>Register Controls</th></tr></thead>
      <tbody>{pos_html}</tbody>
    </table>
    <form method="post" action="/ui/pos/open" class="bar-form">
      <input name="opening_cash_eur" value="200.00" style="width:110px" />
      <button type="submit" class="btn-ghost">Open Cash Register</button>
    </form>
  </section>

  <section class="card" id="docs">
    <div class="section-head">
      <div class="label" style="margin:0">05 · Auto-Sorting &amp; Auto-Renaming GoBD Document Vault (FTS5 · SHA3-256 · ML-DSA-65)</div>
      <form method="get" action="/#docs" class="inline-f">
        <input type="hidden" name="theme" value="{theme_key}" /><input type="hidden" name="mode" value="{mode_key}" />
        <input name="doc_q" value="{doc_q_esc}" placeholder="Instant FTS5 search..." style="width:185px" />
        <button type="submit" class="btn-ghost btn-sm">Search</button>
      </form>
    </div>
    <table>
      <thead><tr><th>Original Drop</th><th>Auto-Renamed Sorted GoBD Path</th><th>Venue</th><th>Counterparty</th><th class="num">Gross</th><th>Retention</th></tr></thead>
      <tbody>{doc_html}</tbody>
    </table>
    <form method="post" action="/ui/docs/ingest" class="bar-form">
      <input type="hidden" name="theme" value="{theme_key}" /><input type="hidden" name="mode" value="{mode_key}" />
      <input name="original_filename" placeholder="scan001.txt" required style="width:140px" />
      <input name="content_text" placeholder="Paste invoice / bank statement / contract text — Statera auto-renames &amp; sorts by content..." required style="flex:1;min-width:260px" />
      <button type="submit">Auto-Sort &amp; File</button>
    </form>
  </section>

  {pro_sections_html}
</body>
</html>"##,
        inbox_count = inbox.len(),
        doc_q_esc = html_escape(&doc_q_str),
    ))
}

pub(crate) async fn run_server(
    db_path: PathBuf,
    host: &str,
    port: u16,
    webhook_secret: String,
) -> Result<(), Box<dyn std::error::Error>> {
    let state = AppState {
        db_path: Arc::new(db_path),
        webhook_secret: Arc::new(webhook_secret),
        events: Arc::new(Mutex::new(LiveEventLog::default())),
    };
    let app = crate::v3_api::attach_v3_routes(crate::v2_api::attach_v2_routes(
        Router::new()
            .route("/", get(crate::v2_api::serve_spa_index))
            .route("/legacy", get(dashboard_html))
            .route("/t.js", get(crate::s7_web::tracking_js))
        .route("/t/collect", post(crate::s7_web::tracking_collect))
        .route("/r/{slug}", get(crate::s7_web::trigger_link_redirect))
        .route("/webhooks/meta/lead", post(crate::s7_web::webhook_meta_lead))
        .route("/webhooks/gbp/review", post(crate::s7_web::webhook_gbp_review))
        .route("/api/v1/roas", get(crate::s7_web::api_cash_roas))
        .route("/ui/inbox/reply", post(crate::s7_web::ui_inbox_reply))
        .route("/ui/capi/queue", post(crate::s7_web::ui_capi_queue))
        .route("/ui/links/create", post(crate::s7_web::ui_create_trigger_link))
        .route("/ui/spend/add", post(crate::s7_web::ui_record_ad_spend))
        .route("/api/v1/docs", get(crate::s8_web::api_docs_list))
        .route("/api/v1/docs/ingest", post(crate::s8_web::api_docs_ingest))
        .route("/ui/docs/ingest", post(crate::s8_web::ui_docs_ingest))
        .route("/ui/orders/{id}/girocode.svg", get(crate::s8_web::order_girocode_svg))
        .route("/api/v1/export/datev.csv", get(crate::s8_web::api_export_datev_csv))
        .route("/ui/bank/import-camt", post(crate::s8_web::ui_bank_import_camt))
        .route("/ui/bank/sepa-batch", post(crate::s8_web::ui_bank_sepa_batch))
        .route("/ui/policy/check", post(crate::s8_web::ui_policy_check))
        .route("/ui/hospitality/voucher/issue", post(crate::s8_web::ui_voucher_issue))
        .route("/ui/hospitality/voucher/redeem", post(crate::s8_web::ui_voucher_redeem))
        .route("/ui/hospitality/venue", post(crate::s8_web::ui_add_venue))
        .route("/ui/hospitality/menu", post(crate::s8_web::ui_add_menu))
        .route("/ui/snapshot/hospitality", post(crate::ui_actions::ui_apply_hospitality_snapshot))
        .route("/ui/crm/contact", post(crate::ui_actions::ui_create_contact))
        .route("/ui/crm/opportunity", post(crate::ui_actions::ui_create_opportunity))
        .route("/ui/crm/opportunity/{id}/convert", post(crate::ui_actions::ui_convert_opportunity))
        .route("/ui/orders/create", post(crate::ui_actions::ui_create_order))
        .route("/ui/orders/{id}/confirm", post(crate::ui_actions::ui_confirm_order))
        .route("/ui/orders/{id}/invoice", post(crate::ui_actions::ui_invoice_order))
        .route("/ui/pos/open", post(crate::ui_actions::ui_pos_open))
        .route("/ui/pos/{id}/sell", post(crate::ui_actions::ui_pos_sell))
        .route("/ui/pos/{id}/close", post(crate::ui_actions::ui_pos_close))
        .route("/ui/reserve", post(crate::ui_actions::ui_reserve))
        .route("/ui/approvals/{id}/approve", post(crate::ui_actions::ui_approve_proposal))
        .route("/up", get(health_up))
        .route("/api/v1/verify", get(api_verify))
        .route("/api/v1/connectors", get(api_connectors))
        .route("/api/v1/describe", get(api_describe))
        .route("/api/v1/threads", get(api_threads))
        .route("/api/v1/approvals", get(api_approvals))
        .route("/api/v1/approvals/{id}/approve", post(api_approve_proposal))
        .route("/threads/hooks/{source}", post(thread_webhook_ingest))
        .route("/web/version", get(crate::json2::web_version))
        .route("/json/2/{model}/{method}", post(crate::json2::json2_dispatch))
        .route("/xmlrpc", post(crate::json2::deprecated_legacy_rpc).get(crate::json2::deprecated_legacy_rpc))
        .route("/jsonrpc", post(crate::json2::deprecated_legacy_rpc).get(crate::json2::deprecated_legacy_rpc))
        .route("/json/1/account.move", get(odoo_json1_moves))
        .route("/json/1/account.trial_balance", get(odoo_json1_trial_balance))
        .route("/json/1/stock.quant", get(odoo_json1_stock_quant))
        .route("/json/1/product.product", get(odoo_json1_products))
        .route("/json/1/sale.order", get(odoo_json1_orders))
        .route("/json/1/pos.session", get(odoo_json1_pos_sessions)),
    ))
    .with_state(state);

    let addr: SocketAddr = format!("{host}:{port}").parse()?;
    let listener = tokio::net::TcpListener::bind(addr).await?;
    axum::serve(listener, app).await?;
    Ok(())
}
