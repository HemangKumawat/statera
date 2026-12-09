//! Wave 2.2 Venue CMS, Atomic Static Releases, Digital Signage, Media/Photo Vault,
//! Native Social Planner, & 0%-Fee Event Ticketing HTTP handlers.

use axum::Json;
use axum::extract::{Path as AxumPath, State};
use axum::http::{StatusCode, header};
use axum::response::{Html, IntoResponse};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use serde::Deserialize;
use serde_json::json;
use statera_core::banking::{Action, render_qr_svg};
use statera_store::ops::{NewPublicEvent, SignageItem};

use crate::web::AppState;
use crate::web::auth::{AuthCtx, enforce_cedar, json_err, store_err_response};

#[derive(Debug, Deserialize)]
pub struct CmsSiteBody {
    pub slug: String,
    pub venue_name: String,
    #[serde(default = "default_de")]
    pub locale: String,
    pub html_body: String,
    #[serde(default)]
    pub impressum_html: String,
    #[serde(default = "default_arr")]
    pub menu_json: String,
    #[serde(default = "default_arr")]
    pub events_json: String,
}

fn default_de() -> String { "de".to_owned() }
fn default_arr() -> String { "[]".to_owned() }

pub async fn api_v3_upsert_cms_site(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(b): Json<CmsSiteBody>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::EditCrm, false) {
        return resp;
    }
    let cid = session.active_company_id;
    match st.pool.write(|db| {
        db.upsert_venue_cms_site(
            cid,
            &b.slug,
            &b.venue_name,
            &b.locale,
            &b.html_body,
            &b.impressum_html,
            &b.menu_json,
            &b.events_json,
        )
    }) {
        Ok(site) => (StatusCode::OK, Json(json!({ "ok": true, "site": site }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

pub async fn api_v3_publish_cms_site(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(slug): AxumPath<String>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::MutateLedger, false) {
        return resp;
    }
    let cid = session.active_company_id;
    match st.pool.write(|db| db.publish_venue_cms_release(cid, &slug)) {
        Ok((lint, Some(release))) => {
            (StatusCode::OK, Json(json!({ "ok": true, "lint": lint, "release": release }))).into_response()
        }
        Ok((lint, None)) => (
            StatusCode::UNPROCESSABLE_ENTITY,
            Json(json!({ "ok": false, "lint": lint })),
        )
            .into_response(),
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub struct SignageBody {
    pub venue_slug: String,
    pub screen_slug: String,
    pub title: String,
    #[serde(default = "default_arr")]
    pub items_json: String,
    #[serde(default)]
    pub allergen_legend: String,
}

pub async fn api_v3_upsert_signage(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(b): Json<SignageBody>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::EditCrm, false) {
        return resp;
    }
    let cid = session.active_company_id;
    match st.pool.write(|db| {
        db.upsert_signage_screen(cid, &b.venue_slug, &b.screen_slug, &b.title, &b.items_json, &b.allergen_legend)
    }) {
        Ok(sc) => (StatusCode::OK, Json(json!({ "ok": true, "screen": sc }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

pub async fn public_signage_html(
    State(st): State<AppState>,
    AxumPath((venue, screen)): AxumPath<(String, String)>,
) -> impl IntoResponse {
    match st.pool.read(|db| db.get_public_signage_screen(&venue, &screen)) {
        Ok(Some(sc)) => {
            let items: Vec<SignageItem> = serde_json::from_str(&sc.items_json).unwrap_or_default();
            let mut rows = String::new();
            for it in items {
                use std::fmt::Write as _;
                let _ = write!(
                    rows,
                    "<li><strong>{}</strong> — EUR {}.{:02} inkl. MwSt. <small>({})</small></li>",
                    it.name,
                    it.price_minor / 100,
                    it.price_minor % 100,
                    it.allergens.join(", ")
                );
            }
            let html = format!(
                "<!DOCTYPE html><html lang=\"de\"><head><meta charset=\"utf-8\"><title>{}</title></head>\
                 <body><main><h1>{}</h1><ul>{rows}</ul><footer><p>Allergene (LMIV/LMIDV): {}</p></footer></main></body></html>",
                sc.title, sc.title, sc.allergen_legend
            );
            (StatusCode::OK, Html(html)).into_response()
        }
        Ok(None) => StatusCode::NOT_FOUND.into_response(),
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub struct MediaIngestBody {
    pub filename: String,
    #[serde(default = "default_jpg")]
    pub mime_type: String,
    pub content_b64: String,
    #[serde(default)]
    pub venue_name: String,
    #[serde(default = "default_arr")]
    pub tags_json: String,
}

fn default_jpg() -> String { "image/jpeg".to_owned() }

pub async fn api_v3_ingest_media(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(b): Json<MediaIngestBody>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::EditCrm, false) {
        return resp;
    }
    let Ok(bytes) = STANDARD.decode(b.content_b64.trim()) else {
        return json_err(StatusCode::BAD_REQUEST, "invalid base64 content_b64");
    };
    let cid = session.active_company_id;
    match st.pool.write(|db| {
        db.ingest_media_asset(cid, &b.filename, &b.mime_type, &bytes, &b.venue_name, &b.tags_json)
    }) {
        Ok((asset, inserted)) => {
            (StatusCode::OK, Json(json!({ "ok": true, "inserted": inserted, "asset": asset }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

pub async fn api_v3_approve_media(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(id): AxumPath<u64>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::MutateLedger, false) {
        return resp;
    }
    let cid = session.active_company_id;
    let email = session.user_email;
    match st.pool.write(|db| db.approve_media_asset(cid, id, &email)) {
        Ok(()) => (StatusCode::OK, Json(json!({ "ok": true, "approved_id": id }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub struct SocialPostBody {
    pub channel: String,
    #[serde(default)]
    pub venue_name: String,
    pub caption: String,
    #[serde(default)]
    pub media_asset_id: Option<u64>,
    #[serde(default)]
    pub scheduled_at: String,
}

pub async fn api_v3_create_social_post(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(b): Json<SocialPostBody>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::EditCrm, false) {
        return resp;
    }
    let cid = session.active_company_id;
    match st.pool.write(|db| {
        db.create_social_post(cid, &b.channel, &b.venue_name, &b.caption, b.media_asset_id, &b.scheduled_at)
    }) {
        Ok(p) => (StatusCode::OK, Json(json!({ "ok": true, "post": p }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

pub async fn api_v3_publish_social_post(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(id): AxumPath<u64>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::MutateLedger, false) {
        return resp;
    }
    let cid = session.active_company_id;
    let email = session.user_email;
    match st.pool.write(|db| db.publish_social_post(cid, id, &email)) {
        Ok(p) => (StatusCode::OK, Json(json!({ "ok": true, "post": p }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

pub async fn api_v3_upsert_event(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(b): Json<NewPublicEvent>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::MutateLedger, false) {
        return resp;
    }
    let cid = session.active_company_id;
    match st.pool.write(|db| db.upsert_public_event(cid, &b)) {
        Ok(ev) => (StatusCode::OK, Json(json!({ "ok": true, "event": ev }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

pub async fn public_event_page(
    State(st): State<AppState>,
    AxumPath(slug): AxumPath<String>,
) -> impl IntoResponse {
    match st.pool.read(|db| db.get_event_by_slug(&slug)) {
        Ok(Some(ev)) => {
            let html = format!(
                "<!DOCTYPE html><html lang=\"de\"><head><meta charset=\"utf-8\"><title>{}</title></head>\
                 <body><main><h1>{}</h1><p>{}</p><p>Preis: EUR {}.{:02} inkl. MwSt. (0% Ticketgebuehr)</p></main></body></html>",
                ev.title,
                ev.title,
                ev.description,
                ev.price_minor / 100,
                ev.price_minor % 100
            );
            (StatusCode::OK, Html(html)).into_response()
        }
        Ok(None) => StatusCode::NOT_FOUND.into_response(),
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub struct TicketCheckoutBody {
    pub buyer_name: String,
    pub buyer_email: String,
    #[serde(default = "default_one_qty")]
    pub qty: u64,
    #[serde(default = "default_stripe")]
    pub payment_method: String,
    #[serde(default)]
    pub payment_ref: String,
}

const fn default_one_qty() -> u64 { 1 }
fn default_stripe() -> String { "stripe".to_owned() }

pub async fn api_v3_public_ticket_checkout(
    State(st): State<AppState>,
    AxumPath(slug): AxumPath<String>,
    Json(b): Json<TicketCheckoutBody>,
) -> impl IntoResponse {
    match st.pool.write(|db| {
        db.checkout_event_ticket(
            &slug,
            &b.buyer_name,
            &b.buyer_email,
            b.qty,
            &b.payment_method,
            &b.payment_ref,
        )
    }) {
        Ok(tkt) => (
            StatusCode::OK,
            Json(json!({
                "ok": true,
                "ticket": tkt,
                "qr_url": format!("/api/v3/public/tickets/{}/qr.svg", tkt.ticket_code),
            })),
        )
            .into_response(),
        Err(e) => store_err_response(&e),
    }
}

pub async fn api_v3_public_ticket_qr(AxumPath(code): AxumPath<String>) -> impl IntoResponse {
    let payload = format!("STATERA-TICKET:{code}");
    let Some(svg) = render_qr_svg(&payload, 220) else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    (StatusCode::OK, [(header::CONTENT_TYPE, "image/svg+xml; charset=utf-8")], svg).into_response()
}
