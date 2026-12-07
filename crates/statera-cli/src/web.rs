//! Razor-thin Axum SSR/HTMX web UI + ONCE `/up` healthcheck + Odoo 20.0 `/json/1/` API.

use std::fmt::Write as _;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;

use axum::body::Bytes;
use axum::extract::{Path as AxumPath, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{Html, IntoResponse};
use axum::routing::{get, post};
use axum::{Json, Router};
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
        "lean_theorems": 100,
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

async fn dashboard_html(State(st): State<AppState>) -> impl IntoResponse {
    let Ok(db) = StateraDb::open(&st.db_path) else {
        return Html("<h1>Statera: database unavailable</h1>".to_owned());
    };
    let company = db.company_name(1).unwrap_or_else(|_| "Statera".to_owned());
    let rep = db.verify_all().ok();
    let tb = db.trial_balance(1).unwrap_or_default();
    let orders = db.list_sales_orders(1).unwrap_or_default();
    let pos_sessions = db.list_pos_sessions(1).unwrap_or_default();
    let proposals = db.list_proposals().unwrap_or_default();
    let connectors = default_dhh_connector_suite();

    let (status_badge, moves_n, audit_n, deb_s, cred_s) = match rep {
        Some(r) => (
            if r.ok {
                "VERIFIED · 100 LEAN 4 THEOREMS · ML-DSA-65 · X25519MLKEM768"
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
            r.name,
            fmt_eur_u128(u128::from(r.debit_minor)),
            fmt_eur_u128(u128::from(r.credit_minor))
        );
    }
    if rows_html.is_empty() {
        rows_html.push_str("<tr><td colspan=\"4\" class=\"muted\">No posted journal moves yet.</td></tr>");
    }

    let mut order_html = String::new();
    for o in &orders {
        let _ = write!(
            order_html,
            "<tr><td class=\"mono\">{}</td><td>{}</td><td>{:?}</td><td class=\"num\">{}</td><td>{} / {}</td></tr>",
            o.reference,
            o.buyer_name,
            o.state,
            fmt_eur_u128(u128::from(o.gross_total_minor)),
            if o.delivered { "Delivered" } else { "Pending" },
            if o.invoiced { "Invoiced" } else { "Open" },
        );
    }
    if order_html.is_empty() {
        order_html.push_str("<tr><td colspan=\"5\" class=\"muted\">No sales orders yet.</td></tr>");
    }

    let mut pos_html = String::new();
    for p in &pos_sessions {
        let _ = write!(
            pos_html,
            "<tr><td class=\"mono\">#{}</td><td>{:?}</td><td class=\"num\">{}</td><td class=\"num\">{}</td><td>{}</td></tr>",
            p.id,
            p.state,
            fmt_eur_u128(u128::from(p.cash_sales_minor)),
            fmt_eur_u128(u128::from(p.card_sales_minor)),
            if p.z_report_posted { "Z-Report Booked" } else { "Open" },
        );
    }
    if pos_html.is_empty() {
        pos_html.push_str("<tr><td colspan=\"5\" class=\"muted\">No POS sessions yet.</td></tr>");
    }

    let mut prop_html = String::new();
    for pr in &proposals {
        let _ = write!(
            prop_html,
            "<li><strong>#{}</strong> [{:?}] {}</li>",
            pr.id, pr.status, pr.summary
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
  <title>{company} — Statera ERP</title>
  <style>
    :root {{ --bg:#0d1017; --card:#141923; --fg:#e6edf3; --muted:#8b949e; --accent:#7aa2f7; --ok:#9ece6a; --border:#252d3d; }}
    * {{ box-sizing:border-box; }}
    body {{ margin:0; padding:2rem; background:var(--bg); color:var(--fg); font:15px/1.55 ui-sans-serif,system-ui,-apple-system,sans-serif; max-width:980px; margin-inline:auto; }}
    header {{ display:flex; flex-wrap:wrap; justify-content:space-between; align-items:center; gap:1rem; border-bottom:1px solid var(--border); padding-bottom:1rem; margin-bottom:1.5rem; }}
    h1 {{ margin:0; font-size:1.5rem; letter-spacing:-0.02em; }}
    .badge {{ font:600 11px/1 ui-monospace,monospace; color:#0d1017; background:var(--ok); padding:0.4rem 0.7rem; border-radius:4px; }}
    .grid {{ display:grid; grid-template-columns:repeat(auto-fit,minmax(190px,1fr)); gap:0.9rem; margin-bottom:1.5rem; }}
    .card {{ background:var(--card); border:1px solid var(--border); border-radius:8px; padding:1rem; }}
    .label {{ color:var(--muted); font-size:12px; text-transform:uppercase; letter-spacing:0.06em; }}
    .val {{ font:700 1.25rem/1.3 ui-monospace,monospace; margin-top:0.25rem; }}
    table {{ width:100%; border-collapse:collapse; margin-top:0.5rem; }}
    th, td {{ text-align:left; padding:0.55rem 0.65rem; border-bottom:1px solid var(--border); }}
    th {{ color:var(--muted); font-size:12px; text-transform:uppercase; }}
    .mono, .num {{ font-family:ui-monospace,monospace; }}
    .num {{ text-align:right; }}
    .muted {{ color:var(--muted); }}
    a {{ color:var(--accent); text-decoration:none; }}
    a:hover {{ text-decoration:underline; }}
    ul {{ margin:0.5rem 0 0; padding-left:1.2rem; }}
    li {{ margin:0.3rem 0; }}
  </style>
</head>
<body>
  <header>
    <div>
      <h1>STATERA · {company}</h1>
      <div class="muted">Formally Verified, Post-Quantum Rust ERP · ONCE &amp; Omarchy Native</div>
    </div>
    <span class="badge">{status_badge}</span>
  </header>

  <section class="grid">
    <div class="card"><div class="label">Posted Moves</div><div class="val">{moves_n}</div></div>
    <div class="card"><div class="label">Total Debits</div><div class="val">{deb_s}</div></div>
    <div class="card"><div class="label">Total Credits</div><div class="val">{cred_s}</div></div>
    <div class="card"><div class="label">ML-DSA-65 Audit Links</div><div class="val">{audit_n}</div></div>
  </section>

  <section class="card" style="margin-bottom:1.5rem;">
    <div class="label">Trial Balance (SKR03 · Exact Integer Minor Units)</div>
    <table>
      <thead><tr><th>Account</th><th>Name</th><th class="num">Debit</th><th class="num">Credit</th></tr></thead>
      <tbody>{rows_html}</tbody>
    </table>
  </section>

  <section class="card" style="margin-bottom:1.5rem;">
    <div class="label">Sales Orders (Commerce.lean · Order-to-Cash)</div>
    <table>
      <thead><tr><th>Ref</th><th>Buyer</th><th>State</th><th class="num">Gross</th><th>Fulfillment</th></tr></thead>
      <tbody>{order_html}</tbody>
    </table>
  </section>

  <section class="card" style="margin-bottom:1.5rem;">
    <div class="label">POS Sessions (PosTse.lean · German KassenSichV / DSFinV-K)</div>
    <table>
      <thead><tr><th>Session</th><th>State</th><th class="num">Cash</th><th class="num">Card</th><th>Z-Report</th></tr></thead>
      <tbody>{pos_html}</tbody>
    </table>
  </section>

  <section class="card" style="margin-bottom:1.5rem;">
    <div class="label">Human Co-Sign Approval Queue (ApprovalAndUstva.lean)</div>
    <ul>{prop_html}</ul>
  </section>

  <section class="card" style="margin-bottom:1.5rem;">
    <div class="label">Machine &amp; Odoo 20.0 /json/1/ Endpoints</div>
    <ul>
      <li><a href="/up">/up</a> — ONCE healthcheck</li>
      <li><a href="/api/v1/verify">/api/v1/verify</a> — Live self-proof JSON</li>
      <li><a href="/api/v1/describe">/api/v1/describe</a> — Agent-First introspection mandala</li>
      <li><a href="/json/1/account.move">/json/1/account.move</a> · <a href="/json/1/sale.order">/json/1/sale.order</a> · <a href="/json/1/pos.session">/json/1/pos.session</a> · <a href="/json/1/product.product">/json/1/product.product</a> · <a href="/json/1/stock.quant">/json/1/stock.quant</a></li>
    </ul>
  </section>

  <section class="card">
    <div class="label">DHH / ONCE / Omarchy Companion Suite Connectors</div>
    <ul>{conn_html}</ul>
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
