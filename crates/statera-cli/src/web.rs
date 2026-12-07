//! Razor-thin Axum SSR/HTMX web UI + ONCE `/up` healthcheck + Odoo 20.0 `/json/1/` API.

use std::fmt::Write as _;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;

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

#[derive(Clone)]
pub(crate) struct AppState {
    pub(crate) db_path: Arc<PathBuf>,
    webhook_secret: Arc<String>,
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
        "lean_theorems": 114,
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
}

async fn dashboard_html(
    State(st): State<AppState>,
    Query(q): Query<DashboardQuery>,
) -> impl IntoResponse {
    let Ok(db) = StateraDb::open(&st.db_path) else {
        return Html("<h1>Statera: database unavailable</h1>".to_owned());
    };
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
    let connectors = default_dhh_connector_suite();

    let flash_html = match q.msg {
        Some(m) if !m.is_empty() => format!(
            "<div class=\"flash\">{}</div>",
            html_escape(&m)
        ),
        _ => String::new(),
    };

    let (status_badge, moves_n, audit_n, deb_s, cred_s) = match rep {
        Some(r) => (
            if r.ok {
                "VERIFIED · 114 LEAN 4 THEOREMS · ML-DSA-65 · X25519MLKEM768"
            } else {
                "DEGRADED — CHECK /api/v1/verify"
            },
            r.posted_moves_checked,
            r.audit_entries_verified,
            fmt_eur_u128(r.total_debit_minor),
            fmt_eur_u128(r.total_credit_minor),
        ),
        None => ("UNKNOWN", 0, 0, "0.00 EUR".to_owned(), "0.00 EUR".to_owned()),
    };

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
             <form method=\"post\" action=\"/ui/orders/{}/invoice\" style=\"display:inline\"><button type=\"submit\" class=\"btn-sm\">Invoice</button></form>",
            o.id, o.id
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

    Html(format!(
        r#"<!doctype html>
<html lang="en">
<head>
  <meta charset="utf-8" />
  <meta name="viewport" content="width=device-width,initial-scale=1" />
  <title>{company} — Statera ERP &amp; CRM</title>
  <style>
    :root {{ --bg:#0d1017; --card:#141923; --fg:#e6edf3; --muted:#8b949e; --accent:#7aa2f7; --ok:#9ece6a; --warn:#e0af68; --border:#252d3d; }}
    * {{ box-sizing:border-box; }}
    body {{ margin:0; padding:1.5rem; background:var(--bg); color:var(--fg); font:14px/1.55 ui-sans-serif,system-ui,-apple-system,sans-serif; max-width:1080px; margin-inline:auto; }}
    header {{ display:flex; flex-wrap:wrap; justify-content:space-between; align-items:center; gap:1rem; border-bottom:1px solid var(--border); padding-bottom:1rem; margin-bottom:1.25rem; }}
    h1 {{ margin:0; font-size:1.45rem; letter-spacing:-0.02em; }}
    .badge {{ font:600 11px/1 ui-monospace,monospace; color:#0d1017; background:var(--ok); padding:0.4rem 0.7rem; border-radius:4px; }}
    .flash {{ background:#1b2638; border:1px solid var(--accent); color:var(--fg); padding:0.65rem 0.9rem; border-radius:6px; margin-bottom:1.1rem; font-family:ui-monospace,monospace; font-size:13px; }}
    .grid {{ display:grid; grid-template-columns:repeat(auto-fit,minmax(190px,1fr)); gap:0.85rem; margin-bottom:1.25rem; }}
    .card {{ background:var(--card); border:1px solid var(--border); border-radius:8px; padding:1rem; margin-bottom:1.25rem; }}
    .label {{ color:var(--muted); font-size:11px; text-transform:uppercase; letter-spacing:0.06em; margin-bottom:0.4rem; }}
    .val {{ font:700 1.2rem/1.3 ui-monospace,monospace; margin-top:0.2rem; }}
    table {{ width:100%; border-collapse:collapse; margin-top:0.4rem; }}
    th, td {{ text-align:left; padding:0.45rem 0.55rem; border-bottom:1px solid var(--border); vertical-align:middle; }}
    th {{ color:var(--muted); font-size:11px; text-transform:uppercase; }}
    .mono, .num {{ font-family:ui-monospace,monospace; }}
    .num {{ text-align:right; }}
    .muted {{ color:var(--muted); }}
    a {{ color:var(--accent); text-decoration:none; }}
    a:hover {{ text-decoration:underline; }}
    ul {{ margin:0.4rem 0 0; padding-left:1.2rem; }}
    li {{ margin:0.25rem 0; }}
    .bar-form {{ display:flex; flex-wrap:wrap; gap:0.45rem; margin-top:0.75rem; align-items:center; }}
    .inline-f {{ display:inline-flex; flex-wrap:wrap; gap:0.35rem; align-items:center; }}
    input, select {{ background:#0d1017; color:var(--fg); border:1px solid var(--border); border-radius:5px; padding:0.35rem 0.5rem; font:inherit; }}
    button {{ background:var(--accent); color:#0d1017; border:0; border-radius:5px; padding:0.4rem 0.75rem; font-weight:600; cursor:pointer; }}
    button:hover {{ filter:brightness(1.1); }}
    .btn-sm {{ padding:0.22rem 0.5rem; font-size:12px; }}
    .chk {{ display:inline-flex; align-items:center; gap:0.25rem; font-size:12px; color:var(--muted); }}
  </style>
</head>
<body>
  <header>
    <div>
      <h1>STATERA · {company}</h1>
      <div class="muted">Formally Verified, Post-Quantum Rust ERP + Growth CRM · Omarchy &amp; ONCE Native</div>
    </div>
    <span class="badge">{status_badge}</span>
  </header>

  {flash_html}

  <section class="grid">
    <div class="card" style="margin-bottom:0"><div class="label">Posted Moves</div><div class="val">{moves_n}</div></div>
    <div class="card" style="margin-bottom:0"><div class="label">Total Debits</div><div class="val">{deb_s}</div></div>
    <div class="card" style="margin-bottom:0"><div class="label">Total Credits</div><div class="val">{cred_s}</div></div>
    <div class="card" style="margin-bottom:0"><div class="label">ML-DSA-65 Audit Links</div><div class="val">{audit_n}</div></div>
  </section>

  <section class="card">
    <div style="display:flex;justify-content:space-between;align-items:center;flex-wrap:wrap;gap:0.5rem;">
      <div class="label" style="margin:0">Growth CRM, DSGVO Consent &amp; Pipelines (GrowthAndWorkflows.lean)</div>
      <form method="post" action="/ui/snapshot/hospitality"><button type="submit" class="btn-sm">Apply German Hospitality Snapshot</button></form>
    </div>
    <table>
      <thead><tr><th>ID</th><th>Contact</th><th>Email</th><th>Phone</th><th>DND</th></tr></thead>
      <tbody>{contact_html}</tbody>
    </table>
    <form method="post" action="/ui/crm/contact" class="bar-form">
      <input name="name" placeholder="Contact name" required />
      <input name="email" placeholder="email@example.de" />
      <input name="phone" placeholder="+49151..." />
      <input name="source_utm" placeholder="UTM source" style="width:110px" />
      <label class="chk"><input type="checkbox" name="promo_consent" value="1" checked /> DSGVO Opt-In</label>
      <label class="chk"><input type="checkbox" name="global_dnd" value="1" /> DND Lock</label>
      <button type="submit">Add Contact</button>
    </form>

    <div class="label" style="margin-top:1rem;">Deal Pipeline (1-Click Won &rarr; Verified Sales Order)</div>
    <table>
      <thead><tr><th>ID</th><th>Deal</th><th>Stage</th><th class="num">Value</th><th>Status</th><th>Action</th></tr></thead>
      <tbody>{opp_html}</tbody>
    </table>
    <form method="post" action="/ui/crm/opportunity" class="bar-form">
      <select name="contact_id" required>{contact_opts}</select>
      <input name="title" placeholder="Deal title (e.g. Banquet 80p)" required />
      <input name="stage_name" value="Angebot" style="width:110px" />
      <input name="value_eur" value="2500.00" style="width:95px" />
      <button type="submit">Add Deal</button>
    </form>
    <ul>{wf_html}</ul>
  </section>

  <section class="card">
    <div class="label">Sales Orders (Commerce.lean · Order-to-Cash &rarr; EN 16931 XRechnung)</div>
    <table>
      <thead><tr><th>Ref</th><th>Buyer</th><th>State</th><th class="num">Gross</th><th>Fulfillment</th><th>Actions</th></tr></thead>
      <tbody>{order_html}</tbody>
    </table>
    <form method="post" action="/ui/orders/create" class="bar-form">
      <input name="reference" placeholder="SO-2026-002" required style="width:130px" />
      <input name="buyer_name" placeholder="Buyer GmbH" required />
      <input name="qty" type="number" min="1" value="1" style="width:70px" />
      <input name="unit_net_eur" value="100.00" style="width:90px" />
      <button type="submit">Create Draft Order</button>
    </form>
  </section>

  <section class="card">
    <div class="label">POS Register (PosTse.lean · German KassenSichV BSI TSE &amp; Z-Report)</div>
    <table>
      <thead><tr><th>Session</th><th>State</th><th class="num">Cash</th><th class="num">Card</th><th>Register Controls</th></tr></thead>
      <tbody>{pos_html}</tbody>
    </table>
    <form method="post" action="/ui/pos/open" class="bar-form">
      <input name="opening_cash_eur" value="200.00" style="width:100px" />
      <button type="submit">Open POS Session</button>
    </form>
  </section>

  <section class="card">
    <div class="label">Venue &amp; Asset Reservations (SubscriptionsAndRental.lean · Half-Open Zero-Overlap)</div>
    <table>
      <thead><tr><th>Asset</th><th>Room / Resource</th><th>Guest / Customer</th><th>Interval [start, end)</th></tr></thead>
      <tbody>{res_html}</tbody>
    </table>
    <form method="post" action="/ui/reserve" class="bar-form">
      <input name="asset_id" type="number" value="101" style="width:70px" />
      <input name="asset_name" value="Ballroom A" style="width:120px" />
      <input name="customer" placeholder="Event / Guest" required />
      <input name="start_ms" type="number" value="1000" style="width:90px" />
      <input name="end_ms" type="number" value="2000" style="width:90px" />
      <button type="submit">Book Slot</button>
    </form>
  </section>

  <section class="card">
    <div class="label">Trial Balance (SKR03 · Exact Integer Minor Units)</div>
    <table>
      <thead><tr><th>Account</th><th>Name</th><th class="num">Debit</th><th class="num">Credit</th></tr></thead>
      <tbody>{rows_html}</tbody>
    </table>
  </section>

  <section class="card">
    <div class="label">Human Co-Sign Approval Queue (ApprovalAndUstva.lean)</div>
    <ul>{prop_html}</ul>
  </section>

  <section class="card">
    <div class="label">Machine APIs, Odoo 19/20 /json/2/ &amp; DHH / Omarchy Companions</div>
    <ul>
      <li><a href="/up">/up</a> · <a href="/web/version">/web/version</a> · <a href="/api/v1/verify">/api/v1/verify</a> · <a href="/api/v1/describe">/api/v1/describe</a></li>
      <li><span class="mono">POST /json/2/{{model}}/{{method}}</span> (Bearer-scoped) · <span class="mono">POST /threads/hooks/{{source}}</span> (HMAC-SHA256)</li>
      {conn_html}
    </ul>
  </section>
</body>
</html>"#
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
    };
    let app = Router::new()
        .route("/", get(dashboard_html))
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
        .route("/json/1/pos.session", get(odoo_json1_pos_sessions))
        .with_state(state);

    let addr: SocketAddr = format!("{host}:{port}").parse()?;
    let listener = tokio::net::TcpListener::bind(addr).await?;
    axum::serve(listener, app).await?;
    Ok(())
}
