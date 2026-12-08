//! Slice S7 Web & Webhook Endpoints: First-Party `<2 KB` Tracking Snippet (`/t.js`),
//! Attribution Collector (`POST /t/collect`), Tracked Trigger Links (`GET /r/{slug}`),
//! `HMAC-SHA256`-Verified Meta Lead Ads & `GBP` Review Webhooks, and Interactive
//! Stark Varg Form Handlers (`/ui/inbox/reply`, `/ui/capi/queue`, `/ui/links/create`, `/ui/spend/add`).

use axum::body::Bytes;
use axum::extract::{Form, Path as AxumPath, Query, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Redirect};
use axum::Json;
use serde::Deserialize;
use serde_json::json;
use statera_core::attribution::{AdDestination, AttributionTouch, SixChannel};
use statera_pqc::{sha3_256_hex, verify_hmac_sha256_hex};
use statera_store::db::StateraDb;
use statera_store::slice7::{CapiDispatchRequest, MetaLeadFormPayload};

use crate::web::AppState;

const TRACKING_SNIPPET_JS: &str = r"(function(){
  try{
    var p=new URLSearchParams(location.search);
    var keys=['utm_source','utm_medium','utm_campaign','utm_content','gclid','wbraid','gbraid','fbclid','msclikid','dclid'];
    var d={url:location.href,referrer:document.referrer||'',user_agent:navigator.userAgent||''};
    keys.forEach(function(k){var v=p.get(k);if(v){d[k==='utm_campaign'?'campaign':k]=v;}});
    var ck=document.cookie||'';
    var m1=ck.match(/(?:^|;\s*)_fbc=([^;]+)/); if(m1) d.fbc=decodeURIComponent(m1[1]);
    var m2=ck.match(/(?:^|;\s*)_fbp=([^;]+)/); if(m2) d.fbp=decodeURIComponent(m2[1]);
    if(!localStorage.getItem('statera_ft')) localStorage.setItem('statera_ft',JSON.stringify(d));
    localStorage.setItem('statera_lt',JSON.stringify(d));
    window.StateraTrack=function(contactId,extra){
      var payload=Object.assign({contact_id:contactId},d,extra||{});
      return fetch('/t/collect',{method:'POST',headers:{'content-type':'application/json'},body:JSON.stringify(payload),keepalive:true});
    };
  }catch(_){}
})();
";

fn parse_eur_to_minor(raw: &str) -> u64 {
    let clean = raw.trim().replace(',', ".");
    let mut parts = clean.split('.');
    let euros: u64 = parts
        .next()
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or(0);
    let cents: u64 = match parts.next() {
        Some(c) if c.len() >= 2 => c[..2].parse::<u64>().unwrap_or(0),
        Some(c) if c.len() == 1 => c.parse::<u64>().unwrap_or(0).saturating_mul(10),
        _ => 0,
    };
    euros.saturating_mul(100).saturating_add(cents)
}

fn redirect_with_ctx(theme: &str, mode: &str, msg: &str) -> Redirect {
    let mut enc = String::with_capacity(msg.len() + 48);
    enc.push_str("/?theme=");
    enc.push_str(if theme == "chalk" { "chalk" } else { "obsidian" });
    enc.push_str("&mode=");
    enc.push_str(if mode == "pro" { "pro" } else { "simple" });
    enc.push_str("&msg=");
    for b in msg.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' => enc.push(char::from(b)),
            b' ' => enc.push('+'),
            _ => {
                use std::fmt::Write as _;
                let _ = write!(enc, "%{b:02X}");
            }
        }
    }
    Redirect::to(&enc)
}

/// Serve `<1 KB` zero-dependency first-party tracking snippet (`GET /t.js`).
pub(crate) async fn tracking_js() -> impl IntoResponse {
    (
        StatusCode::OK,
        [(header::CONTENT_TYPE, "application/javascript; charset=utf-8")],
        TRACKING_SNIPPET_JS,
    )
}

#[derive(Debug, Deserialize)]
pub(crate) struct CollectTouchBody {
    contact_id: u64,
    #[serde(default)]
    url: String,
    #[serde(default)]
    campaign: String,
    #[serde(default)]
    utm_source: String,
    #[serde(default)]
    utm_medium: String,
    #[serde(default)]
    utm_content: String,
    #[serde(default)]
    referrer: String,
    #[serde(default)]
    campaign_id: String,
    #[serde(default)]
    fbclid: String,
    #[serde(default)]
    gclid: String,
    #[serde(default)]
    wbraid: String,
    #[serde(default)]
    gbraid: String,
    #[serde(default)]
    msclikid: String,
    #[serde(default)]
    dclid: String,
    #[serde(default)]
    fbc: String,
    #[serde(default)]
    fbp: String,
    #[serde(default)]
    fb_event_id: String,
    #[serde(default)]
    user_agent: String,
}

/// Ingest first-party attribution touch (`POST /t/collect`); hashes client IP with `SHA3-256`.
pub(crate) async fn tracking_collect(
    State(st): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<CollectTouchBody>,
) -> impl IntoResponse {
    let raw_ip = headers
        .get("x-forwarded-for")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("127.0.0.1");
    let touch = AttributionTouch {
        url: body.url,
        campaign: body.campaign,
        utm_source: body.utm_source,
        utm_medium: body.utm_medium,
        utm_content: body.utm_content,
        referrer: body.referrer,
        campaign_id: body.campaign_id,
        fbclid: body.fbclid,
        gclid: body.gclid,
        wbraid: body.wbraid,
        gbraid: body.gbraid,
        msclikid: body.msclikid,
        dclid: body.dclid,
        fbc: body.fbc,
        fbp: body.fbp,
        fb_event_id: body.fb_event_id,
        user_agent: body.user_agent,
        ip_hash: sha3_256_hex(raw_ip.as_bytes()),
    };
    match StateraDb::open(&st.db_path)
        .and_then(|mut db| db.record_attribution_touch(1, body.contact_id, &touch))
    {
        Ok(rec) => (StatusCode::OK, Json(json!({ "ok": true, "attribution": rec }))).into_response(),
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Json(json!({ "ok": false, "error": e.to_string() })),
        )
            .into_response(),
    }
}

#[derive(Debug, Default, Deserialize)]
pub(crate) struct TriggerClickQuery {
    #[serde(default)]
    cid: Option<u64>,
    #[serde(default)]
    utm_source: String,
    #[serde(default)]
    gclid: String,
    #[serde(default)]
    fbclid: String,
}

/// Tracked Trigger Link redirect (`GET /r/{slug}` -> `303 See Other`).
pub(crate) async fn trigger_link_redirect(
    State(st): State<AppState>,
    AxumPath(slug): AxumPath<String>,
    Query(q): Query<TriggerClickQuery>,
) -> impl IntoResponse {
    let touch = AttributionTouch {
        utm_source: if q.utm_source.is_empty() {
            format!("trigger_link:{slug}")
        } else {
            q.utm_source
        },
        gclid: q.gclid,
        fbclid: q.fbclid,
        ..AttributionTouch::default()
    };
    match StateraDb::open(&st.db_path)
        .and_then(|mut db| db.record_trigger_link_click(1, &slug, q.cid, &touch))
    {
        Ok(link) => Redirect::to(&link.target_url).into_response(),
        Err(_) => (StatusCode::NOT_FOUND, "Trigger link not found").into_response(),
    }
}

/// `HMAC-SHA256`-authenticated Meta Lead Ads Instant Form webhook (`POST /webhooks/meta/lead`).
pub(crate) async fn webhook_meta_lead(
    State(st): State<AppState>,
    headers: HeaderMap,
    body: Bytes,
) -> impl IntoResponse {
    let sig = headers
        .get("x-statera-signature")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    if !verify_hmac_sha256_hex(st.webhook_secret.as_bytes(), &body, sig) {
        return (
            StatusCode::UNAUTHORIZED,
            Json(json!({ "ok": false, "error": "invalid_hmac_signature" })),
        )
            .into_response();
    }
    let Ok(lead) = serde_json::from_slice::<MetaLeadFormPayload>(&body) else {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "ok": false, "error": "invalid_meta_lead_json" })),
        )
            .into_response();
    };
    match StateraDb::open(&st.db_path).and_then(|mut db| db.ingest_meta_lead_form(1, &lead)) {
        Ok(res) => (StatusCode::OK, Json(json!({ "ok": true, "ingested": res }))).into_response(),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "ok": false, "error": e.to_string() })),
        )
            .into_response(),
    }
}

#[derive(Debug, Deserialize)]
struct GbpReviewWebhook {
    reviewer_name: String,
    rating: u8,
    text: String,
    #[serde(default)]
    external_ref: String,
}

/// `HMAC-SHA256`-authenticated Google Business Profile (`GBP`) review webhook (`POST /webhooks/gbp/review`).
pub(crate) async fn webhook_gbp_review(
    State(st): State<AppState>,
    headers: HeaderMap,
    body: Bytes,
) -> impl IntoResponse {
    let sig = headers
        .get("x-statera-signature")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    if !verify_hmac_sha256_hex(st.webhook_secret.as_bytes(), &body, sig) {
        return (
            StatusCode::UNAUTHORIZED,
            Json(json!({ "ok": false, "error": "invalid_hmac_signature" })),
        )
            .into_response();
    }
    let Ok(rev) = serde_json::from_slice::<GbpReviewWebhook>(&body) else {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "ok": false, "error": "invalid_gbp_review_json" })),
        )
            .into_response();
    };
    match StateraDb::open(&st.db_path).and_then(|mut db| {
        db.ingest_gbp_review(1, &rev.reviewer_name, rev.rating, &rev.text, &rev.external_ref)
    }) {
        Ok(msg) => (StatusCode::OK, Json(json!({ "ok": true, "message": msg }))).into_response(),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "ok": false, "error": e.to_string() })),
        )
            .into_response(),
    }
}

#[derive(Debug, Deserialize)]
pub(crate) struct InboxReplyForm {
    contact_id: u64,
    channel: String,
    body: String,
    #[serde(default)]
    theme: String,
    #[serde(default)]
    mode: String,
}

pub(crate) async fn ui_inbox_reply(
    State(st): State<AppState>,
    Form(f): Form<InboxReplyForm>,
) -> impl IntoResponse {
    let ch = SixChannel::parse(&f.channel);
    let mtype = if ch == SixChannel::Gmb {
        "review_reply"
    } else {
        "reply"
    };
    let res = StateraDb::open(&st.db_path)
        .and_then(|mut db| db.send_inbox_reply(1, f.contact_id, ch, mtype, &f.body));
    match res {
        Ok(r) if r.sent => redirect_with_ctx(
            &f.theme,
            &f.mode,
            &format!("Reply sent via {} to contact #{}", ch.as_str(), f.contact_id),
        ),
        Ok(r) => redirect_with_ctx(
            &f.theme,
            &f.mode,
            &format!("Blocked by Lean 4 DND guard: {}", r.reason),
        ),
        Err(e) => redirect_with_ctx(&f.theme, &f.mode, &format!("Error: {e}")),
    }
}

#[derive(Debug, Deserialize)]
pub(crate) struct CapiQueueForm {
    contact_id: u64,
    destination: String,
    event_name: String,
    event_id: String,
    source_doc: String,
    revenue_eur: String,
    #[serde(default)]
    theme: String,
    #[serde(default)]
    mode: String,
}

pub(crate) async fn ui_capi_queue(
    State(st): State<AppState>,
    Form(f): Form<CapiQueueForm>,
) -> impl IntoResponse {
    let rev = parse_eur_to_minor(&f.revenue_eur);
    let req = CapiDispatchRequest {
        company_id: 1,
        contact_id: f.contact_id,
        destination: AdDestination::parse(&f.destination),
        event_name: f.event_name,
        event_id: f.event_id,
        source_doc: f.source_doc,
        requires_posted_revenue: rev > 0,
        source_posted: rev > 0,
        revenue_minor: rev,
    };
    let res = StateraDb::open(&st.db_path).and_then(|mut db| db.queue_capi_conversion(&req));
    match res {
        Ok(row) => redirect_with_ctx(
            &f.theme,
            &f.mode,
            &format!(
                "CAPI [{}] {}: {} (ML-DSA-65 {}...)",
                row.destination.as_str(),
                row.event_id,
                row.decision.as_str(),
                row.ml_dsa_sig_prefix
            ),
        ),
        Err(e) => redirect_with_ctx(&f.theme, &f.mode, &format!("Error: {e}")),
    }
}

#[derive(Debug, Deserialize)]
pub(crate) struct TriggerLinkForm {
    slug: String,
    name: String,
    target_url: String,
    #[serde(default)]
    theme: String,
    #[serde(default)]
    mode: String,
}

pub(crate) async fn ui_create_trigger_link(
    State(st): State<AppState>,
    Form(f): Form<TriggerLinkForm>,
) -> impl IntoResponse {
    let res = StateraDb::open(&st.db_path)
        .and_then(|mut db| db.create_trigger_link(1, &f.slug, &f.name, &f.target_url));
    match res {
        Ok(l) => redirect_with_ctx(
            &f.theme,
            &f.mode,
            &format!("Trigger Link /r/{} ready -> {}", l.slug, l.target_url),
        ),
        Err(e) => redirect_with_ctx(&f.theme, &f.mode, &format!("Error: {e}")),
    }
}

#[derive(Debug, Deserialize)]
pub(crate) struct AdSpendForm {
    platform: String,
    campaign: String,
    spend_eur: String,
    #[serde(default)]
    theme: String,
    #[serde(default)]
    mode: String,
}

pub(crate) async fn ui_record_ad_spend(
    State(st): State<AppState>,
    Form(f): Form<AdSpendForm>,
) -> impl IntoResponse {
    let spend = parse_eur_to_minor(&f.spend_eur);
    let res = StateraDb::open(&st.db_path)
        .and_then(|mut db| db.record_ad_spend(1, &f.platform, &f.campaign, spend, "2026-12"));
    match res {
        Ok(id) => redirect_with_ctx(
            &f.theme,
            &f.mode,
            &format!("Recorded ad spend #{id} ({} EUR) for Cash ROAS", f.spend_eur),
        ),
        Err(e) => redirect_with_ctx(&f.theme, &f.mode, &format!("Error: {e}")),
    }
}

pub(crate) async fn api_cash_roas(State(st): State<AppState>) -> impl IntoResponse {
    match StateraDb::open(&st.db_path).and_then(|db| db.compute_cash_roas_summary(1)) {
        Ok(rep) => (StatusCode::OK, Json(json!(rep))).into_response(),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({ "ok": false, "error": e.to_string() })),
        )
            .into_response(),
    }
}
