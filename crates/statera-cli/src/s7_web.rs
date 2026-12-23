//! Slice S7 Web & Webhook Endpoints:
//! - Consent-gated `<2 KB` § 25 TDDDG tracking snippet (`GET /t.js`, `D19`)
//! - Signed / authenticated attribution collector (`POST /t/collect`, `D15`)
//! - Tracked Trigger Links (`GET /r/{slug}`)
//! - `HMAC-SHA256`-verified Meta Lead Ads & GBP review webhooks
//! - Posted-Cash ROAS (`GET /api/v1/roas`, protected & company-scoped)

use axum::Json;
use axum::body::Bytes;
use axum::extract::{Path as AxumPath, Query, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Redirect};
use serde::Deserialize;
use serde_json::json;
use statera_core::attribution::AttributionTouch;
use statera_core::banking::Action;
use statera_pqc::{sha3_256_hex, verify_hmac_sha256_hex};
use statera_store::slice7::MetaLeadFormPayload;

use crate::web::AppState;
use crate::web::auth::{
    AuthCtx, enforce_cedar, json_err, resolve_session_from_headers, store_err_response,
};

/// § 25 TDDDG-compliant `<1.6 KB` first-party tracking snippet (`D19`):
/// Zero `localStorage` writes and zero `_fbc`/`_fbp` cookie reads execute before explicit
/// `window.StateraGrantConsent()` opt-in.
const TRACKING_SNIPPET_JS: &str = r"(function(){
  try{
    var consent=false;
    var p=new URLSearchParams(location.search);
    var keys=['utm_source','utm_medium','utm_campaign','utm_content','gclid','wbraid','gbraid','fbclid','msclikid','dclid'];
    var d={url:location.href,referrer:document.referrer||'',user_agent:navigator.userAgent||''};
    keys.forEach(function(k){var v=p.get(k);if(v){d[k==='utm_campaign'?'campaign':k]=v;}});
    window.StateraGrantConsent=function(){
      consent=true;
      var ck=document.cookie||'';
      var m1=ck.match(/(?:^|;\s*)_fbc=([^;]+)/); if(m1) d.fbc=decodeURIComponent(m1[1]);
      var m2=ck.match(/(?:^|;\s*)_fbp=([^;]+)/); if(m2) d.fbp=decodeURIComponent(m2[1]);
      if(!localStorage.getItem('statera_ft')) localStorage.setItem('statera_ft',JSON.stringify(d));
      localStorage.setItem('statera_lt',JSON.stringify(d));
    };
    window.StateraTrack=function(contactId,trackSig,extra){
      if(!consent) return Promise.resolve({ok:false,skipped:'no_consent'});
      var payload=Object.assign({contact_id:contactId},d,extra||{});
      var hdr={'content-type':'application/json'};
      if(trackSig) hdr['x-statera-track-sig']=trackSig;
      return fetch('/t/collect',{method:'POST',headers:hdr,body:JSON.stringify(payload),keepalive:true});
    };
  }catch(_){}
})();
";

/// Serve `<2 KB` zero-dependency, consent-gated § 25 TDDDG tracking snippet (`GET /t.js`).
pub async fn tracking_js() -> impl IntoResponse {
    (
        StatusCode::OK,
        [(header::CONTENT_TYPE, "application/javascript; charset=utf-8")],
        TRACKING_SNIPPET_JS,
    )
}

#[derive(Debug, Deserialize)]
pub struct CollectTouchBody {
    pub contact_id: u64,
    #[serde(default)]
    pub company_id: Option<u64>,
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub campaign: String,
    #[serde(default)]
    pub utm_source: String,
    #[serde(default)]
    pub utm_medium: String,
    #[serde(default)]
    pub utm_content: String,
    #[serde(default)]
    pub referrer: String,
    #[serde(default)]
    pub campaign_id: String,
    #[serde(default)]
    pub fbclid: String,
    #[serde(default)]
    pub gclid: String,
    #[serde(default)]
    pub wbraid: String,
    #[serde(default)]
    pub gbraid: String,
    #[serde(default)]
    pub msclikid: String,
    #[serde(default)]
    pub dclid: String,
    #[serde(default)]
    pub fbc: String,
    #[serde(default)]
    pub fbp: String,
    #[serde(default)]
    pub fb_event_id: String,
    #[serde(default)]
    pub user_agent: String,
}

/// Signed / authenticated attribution touch collector (`POST /t/collect`, `D15`).
///
/// Requires either a valid `X-Statera-Track-Sig` `HMAC-SHA256` over the request body OR an
/// authenticated user session so anonymous callers cannot pollute arbitrary contacts.
pub async fn tracking_collect(
    State(st): State<AppState>,
    headers: HeaderMap,
    raw_body: Bytes,
) -> impl IntoResponse {
    let sig = headers
        .get("x-statera-track-sig")
        .or_else(|| headers.get("x-statera-signature"))
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    let sig_valid = !sig.is_empty() && verify_hmac_sha256_hex(st.webhook_secret.as_bytes(), &raw_body, sig);
    let session = resolve_session_from_headers(&st, &headers);
    if !sig_valid {
        let Some(ref sess) = session else {
            return json_err(
                StatusCode::UNAUTHORIZED,
                "signed X-Statera-Track-Sig or authenticated session required",
            );
        };
        if let Err(resp) = crate::web::auth::enforce_cedar(sess, statera_core::banking::Action::EditCrm, false) {
            return resp;
        }
        if let Err(resp) = crate::web::auth::deny_venue_scoped(sess, "CRM attribution") {
            return resp;
        }
    }

    let Ok(body) = serde_json::from_slice::<CollectTouchBody>(&raw_body) else {
        return json_err(StatusCode::BAD_REQUEST, "invalid attribution touch JSON");
    };
    let cid = session
        .map(|s| s.active_company_id)
        .or(body.company_id)
        .unwrap_or(1);
    if let Err(r) = crate::web::auth::enforce_module_enabled(&st, cid, "growth-automation") {
        return r;
    }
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
    match st
        .pool
        .write(|db| db.record_attribution_touch(cid, body.contact_id, &touch))
    {
        Ok(rec) => (StatusCode::OK, Json(json!({ "ok": true, "attribution": rec }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Default, Deserialize)]
pub struct TriggerClickQuery {
    #[serde(default)]
    pub cid: Option<u64>,
    #[serde(default)]
    pub utm_source: String,
    #[serde(default)]
    pub gclid: String,
    #[serde(default)]
    pub fbclid: String,
}

/// Tracked Trigger Link redirect (`GET /r/{slug}` -> `303 See Other`).
/// Never writes unauthenticated `?cid=` touches onto arbitrary CRM contacts (attribution belongs on HMAC/session `POST /t/collect`).
pub async fn trigger_link_redirect(
    State(st): State<AppState>,
    AxumPath(slug): AxumPath<String>,
    Query(q): Query<TriggerClickQuery>,
) -> impl IntoResponse {
    if let Err(r) = crate::web::auth::enforce_module_enabled(&st, 1, "growth-automation") {
        return r;
    }
    let _ = q.cid;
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
    match st
        .pool
        .write(|db| db.record_trigger_link_click(1, &slug, None, &touch))
    {
        Ok(link) => Redirect::to(&link.target_url).into_response(),
        Err(_) => (StatusCode::NOT_FOUND, "Trigger link not found").into_response(),
    }
}

/// `HMAC-SHA256`-authenticated Meta Lead Ads Instant Form webhook (`POST /webhooks/meta/lead`).
pub async fn webhook_meta_lead(
    State(st): State<AppState>,
    headers: HeaderMap,
    body: Bytes,
) -> impl IntoResponse {
    if let Err(r) = crate::web::auth::enforce_module_enabled(&st, 1, "growth-automation") {
        return r;
    }
    let sig = headers
        .get("x-statera-signature")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    if !verify_hmac_sha256_hex(st.webhook_secret.as_bytes(), &body, sig) {
        return json_err(StatusCode::UNAUTHORIZED, "invalid_hmac_signature");
    }
    let Ok(lead) = serde_json::from_slice::<MetaLeadFormPayload>(&body) else {
        return json_err(StatusCode::BAD_REQUEST, "invalid_meta_lead_json");
    };
    match st.pool.write(|db| db.ingest_meta_lead_form(1, &lead)) {
        Ok(res) => (StatusCode::OK, Json(json!({ "ok": true, "ingested": res }))).into_response(),
        Err(e) => store_err_response(&e),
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
pub async fn webhook_gbp_review(
    State(st): State<AppState>,
    headers: HeaderMap,
    body: Bytes,
) -> impl IntoResponse {
    if let Err(r) = crate::web::auth::enforce_module_enabled(&st, 1, "growth-automation") {
        return r;
    }
    let sig = headers
        .get("x-statera-signature")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    if !verify_hmac_sha256_hex(st.webhook_secret.as_bytes(), &body, sig) {
        return json_err(StatusCode::UNAUTHORIZED, "invalid_hmac_signature");
    }
    let Ok(rev) = serde_json::from_slice::<GbpReviewWebhook>(&body) else {
        return json_err(StatusCode::BAD_REQUEST, "invalid_gbp_review_json");
    };
    match st.pool.write(|db| {
        db.ingest_gbp_review(1, &rev.reviewer_name, rev.rating, &rev.text, &rev.external_ref)
    }) {
        Ok(msg) => (StatusCode::OK, Json(json!({ "ok": true, "message": msg }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

/// Protected, company-scoped Posted-Cash ROAS summary (`GET /api/v1/roas`).
pub async fn api_cash_roas(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::ExportPii, false) { return resp; }
    if let Err(resp) = crate::web::auth::deny_venue_scoped(&session, "company-wide ROAS") { return resp; }
    let cid = session.active_company_id;
    match st.pool.read(|db| db.compute_cash_roas_summary(cid)) {
        Ok(rep) => (StatusCode::OK, Json(json!(rep))).into_response(),
        Err(e) => store_err_response(&e),
    }
}
