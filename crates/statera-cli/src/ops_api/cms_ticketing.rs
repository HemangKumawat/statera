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
use statera_core::banking::{Action, render_qr_svg_with_label};
use statera_store::ops::{NewPublicEvent, SignageItem};

use crate::web::AppState;
use crate::web::auth::{AuthCtx, deny_venue_scoped, enforce_cedar, json_err, store_err_response};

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
    if let Err(resp) = enforce_cedar(&session, Action::EditCrm, false) { return resp; }
    if let Err(resp) = deny_venue_scoped(&session, "company CMS websites") { return resp; }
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
    if let Err(resp) = enforce_cedar(&session, Action::MutateLedger, false) { return resp; }
    if let Err(resp) = deny_venue_scoped(&session, "company CMS release publish") { return resp; }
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
    if let Err(resp) = enforce_cedar(&session, Action::EditCrm, false) { return resp; }
    if let Err(resp) = deny_venue_scoped(&session, "company digital signage") { return resp; }
    let cid = session.active_company_id;
    match st.pool.write(|db| {
        db.upsert_signage_screen(cid, &b.venue_slug, &b.screen_slug, &b.title, &b.items_json, &b.allergen_legend)
    }) {
        Ok(sc) => (StatusCode::OK, Json(json!({ "ok": true, "screen": sc }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

fn html_esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

pub async fn public_signage_html(
    State(st): State<AppState>,
    AxumPath((venue, screen)): AxumPath<(String, String)>,
) -> impl IntoResponse {
    let data = st.pool.read(|db| {
        let sc = db.get_public_signage_screen(&venue, &screen)?;
        if let Some(ref s) = sc
            && !db.is_module_enabled(s.company_id, "banquet-events")?
            && !db.is_module_enabled(s.company_id, "projects-field")?
            && !db.is_module_enabled(s.company_id, "hospitality-pos")?
        {
            return Err(statera_store::db::StoreError::Forbidden(
                "Module 'banquet-events', 'projects-field', or 'hospitality-pos' is disabled for this workspace.".to_owned(),
            ));
        }
        let sold_out_names: Vec<String> = sc.as_ref().map_or_else(Vec::new, |s| {
            db.list_menu_items(s.company_id)
                .unwrap_or_default()
                .into_iter()
                .filter(|m| m.sold_out)
                .map(|m| m.name.to_ascii_lowercase())
                .collect()
        });
        Ok((sc, sold_out_names))
    });
    match data {
        Ok((Some(sc), sold_out_names)) => {
            let items: Vec<SignageItem> = serde_json::from_str(&sc.items_json).unwrap_or_default();
            let mut rows = String::new();
            for it in items {
                use std::fmt::Write as _;
                let is_86 = sold_out_names
                    .iter()
                    .any(|n| it.name.to_ascii_lowercase().contains(n) || n.contains(&it.name.to_ascii_lowercase()));
                let sold_pill = if is_86 {
                    "<span class=\"alg\" style=\"background:#7f1d1d;color:#fecaca;margin-inline-start:6px\">AUSVERKAUFT</span>"
                } else {
                    ""
                };
                let tags = if it.allergens.is_empty() {
                    String::new()
                } else {
                    format!(
                        "<span class=\"alg\">{}</span>",
                        html_esc(&it.allergens.join(" · "))
                    )
                };
                let row_style = if is_86 { " style=\"opacity:0.45\"" } else { "" };
                let _ = write!(
                    rows,
                    "<li class=\"row\"{row_style}><div><span class=\"item\">{}</span>{tags}{sold_pill}</div>\
                     <div class=\"price\">€&nbsp;{}.{:02}<small>inkl. MwSt.</small></div></li>",
                    html_esc(&it.name),
                    it.price_minor / 100,
                    it.price_minor % 100,
                );
            }
            let title = html_esc(&sc.title);
            let venue_h = html_esc(&venue);
            let legend = html_esc(&sc.allergen_legend);
            let html = format!(
                "<!DOCTYPE html><html lang=\"de\"><head><meta charset=\"utf-8\">\
                 <meta name=\"viewport\" content=\"width=device-width,initial-scale=1\">\
                 <title>{title}</title>\
                 <style>\
                 *{{box-sizing:border-box}}body{{margin:0;min-height:100vh;background:#0e1116;color:#f5f2eb;\
                 font-family:system-ui,-apple-system,Segoe UI,sans-serif;display:flex;justify-content:center;align-items:flex-start;padding:40px 20px}}\
                 main{{width:100%;max-width:860px;background:#161b23;border:1px solid #2b3340;border-radius:16px;padding:32px 36px;\
                 box-shadow:0 24px 64px rgba(0,0,0,.45)}}\
                 .kicker{{font-size:12px;letter-spacing:.14em;text-transform:uppercase;color:#d9a441;font-weight:700}}\
                 h1{{margin:6px 0 24px;font-size:clamp(28px,4vw,40px);letter-spacing:-.02em}}\
                 ul{{list-style:none;margin:0;padding:0;display:flex;flex-direction:column;gap:14px}}\
                 .row{{display:flex;justify-content:space-between;align-items:baseline;gap:16px;padding:14px 0;\
                 border-bottom:1px solid #262e3b}}\
                 .item{{font-size:20px;font-weight:650;margin-inline-end:10px}}\
                 .alg{{display:inline-block;padding:2px 8px;border-radius:999px;background:#242c38;color:#cbd5e1;font-size:12px}}\
                 .price{{font-variant-numeric:tabular-nums;font-size:22px;font-weight:800;color:#f3c669;white-space:nowrap}}\
                 .price small{{display:block;font-size:11px;font-weight:500;color:#94a3b8;text-align:end}}\
                 footer{{margin-top:26px;padding-top:16px;border-top:1px solid #262e3b;font-size:13px;color:#94a3b8;display:flex;\
                 justify-content:space-between;flex-wrap:wrap;gap:8px}}\
                 </style></head>\
                 <body><main><div class=\"kicker\">Live Digital Signage · {venue_h}</div>\
                 <h1>{title}</h1><ul>{rows}</ul>\
                 <footer><span>Allergene (LMIV/LMIDV): {legend}</span><span>Powered by Statera</span></footer>\
                 </main></body></html>"
            );
            (StatusCode::OK, Html(html)).into_response()
        }
        Ok((None, _)) => StatusCode::NOT_FOUND.into_response(),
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
    if let Err(resp) = enforce_cedar(&session, Action::EditCrm, false) { return resp; }
    if let Err(resp) = deny_venue_scoped(&session, "company media vault") { return resp; }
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
    if let Err(resp) = enforce_cedar(&session, Action::MutateLedger, false) { return resp; }
    if let Err(resp) = deny_venue_scoped(&session, "company media approval") { return resp; }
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
    if let Err(resp) = enforce_cedar(&session, Action::EditCrm, false) { return resp; }
    if let Err(resp) = deny_venue_scoped(&session, "company social planner") { return resp; }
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
    if let Err(resp) = enforce_cedar(&session, Action::MutateLedger, false) { return resp; }
    if let Err(resp) = deny_venue_scoped(&session, "company social publish") { return resp; }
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
    if let Err(resp) = enforce_cedar(&session, Action::MutateLedger, false) { return resp; }
    if let Err(resp) = deny_venue_scoped(&session, "company public event ticketing") { return resp; }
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
    match st.pool.read(|db| {
        let ev = db.get_event_by_slug(&slug)?;
        if let Some(ref e) = ev
            && !db.is_module_enabled(e.company_id, "banquet-events")?
            && !db.is_module_enabled(e.company_id, "projects-field")?
            && !db.is_module_enabled(e.company_id, "hospitality-pos")?
        {
            return Err(statera_store::db::StoreError::Forbidden(
                "Module 'banquet-events', 'projects-field', or 'hospitality-pos' is disabled for this workspace.".to_owned(),
            ));
        }
        let legal = ev.as_ref().and_then(|e| db.get_company_legal_profile(e.company_id).ok());
        Ok(ev.map(|e| (e, legal)))
    }) {
        Ok(Some((ev, legal))) => {
            let title = html_esc(&ev.title);
            let desc = html_esc(&ev.description);
            let slug_js = serde_json::to_string(&ev.slug).unwrap_or_else(|_| "\"\"".to_owned());
            let eur = ev.price_minor / 100;
            let cents = ev.price_minor % 100;
            let safe_href = |raw: &str| -> Option<String> {
                let t = raw.trim();
                if t.is_empty() || t.starts_with("//") || t.contains('\\') || t.chars().any(char::is_control) { return None; }
                if t.starts_with('/') { return Some(html_esc(t)); }
                reqwest::Url::parse(t).ok().filter(|u| matches!(u.scheme(), "http" | "https") && u.host_str().is_some_and(|h| !h.is_empty()) && u.username().is_empty() && u.password().is_none()).map(|_| html_esc(t))
            };
            let link_or_span = |raw: Option<&str>, label: &str| -> String {
                raw.and_then(safe_href).map_or_else(|| format!("<span>{label}</span>"), |u| format!(r#"<a href="{u}" rel="noopener noreferrer">{label}</a>"#))
            };
            let legal_entity = legal.as_ref().map(|l| l.legal_entity_line.trim()).filter(|s| !s.is_empty()).unwrap_or(&ev.title);
            let legal_footer = format!(
                "<footer style=\"margin-top:24px;padding-top:16px;border-top:1px solid #ece8df;font-size:12px;color:#5b6472;display:flex;flex-wrap:wrap;justify-content:space-between;gap:8px\">\
                 <div>{}</div><nav aria-label=\"Rechtliche Hinweise\">{} · {} · {} · <a href=\"/widerruf?company_id={}\">Vertrag widerrufen (§ 356a BGB)</a></nav></footer>",
                html_esc(legal_entity),
                link_or_span(legal.as_ref().map(|l| l.impressum_url.as_str()), "Impressum (§ 5 DDG)"),
                link_or_span(legal.as_ref().map(|l| l.datenschutz_url.as_str()), "Datenschutz (DSGVO)"),
                link_or_span(legal.as_ref().map(|l| l.bfsg_statement_url.as_str()), "Barrierefreiheit (BFSG)"),
                ev.company_id,
            );
            let html = format!(
                "<!DOCTYPE html><html lang=\"de\"><head><meta charset=\"utf-8\">\
                 <meta name=\"viewport\" content=\"width=device-width,initial-scale=1\">\
                 <title>{title}</title>\
                 <style>\
                 *{{box-sizing:border-box}}body{{margin:0;min-height:100vh;background:#f7f5f0;color:#17191c;\
                 font-family:system-ui,-apple-system,Segoe UI,sans-serif;display:flex;justify-content:center;align-items:flex-start;padding:44px 18px}}\
                 main{{width:100%;max-width:640px;background:#fff;border:1px solid #e2ddd3;border-radius:16px;padding:32px;\
                 box-shadow:0 16px 40px rgba(23,25,28,.08)}}\
                 .pill{{display:inline-block;padding:4px 10px;border-radius:999px;background:#e8f5ee;color:#146c43;\
                 font-size:12px;font-weight:700}}\
                 h1{{margin:12px 0 8px;font-size:30px;letter-spacing:-.02em}}p{{color:#4b5563;line-height:1.55}}\
                 .price{{font-size:24px;font-weight:800;font-variant-numeric:tabular-nums;margin:16px 0 20px;color:#111827}}\
                 form{{display:grid;gap:12px;margin-top:16px;padding-top:18px;border-top:1px solid #ece8df}}\
                 label{{font-size:12.5px;font-weight:600;color:#374151;display:block;margin-bottom:4px}}\
                 input{{width:100%;padding:10px 12px;border:1px solid #d1d5db;border-radius:8px;font-size:14px}}\
                 button{{padding:12px 16px;border:0;border-radius:8px;background:#c81e3a;color:#fff;font-size:15px;\
                 font-weight:700;cursor:pointer}}button:hover{{background:#a61730}}\
                 footer a{{color:#146c43;text-decoration:underline}}\
                 #ticket-out{{margin-top:18px;padding:16px;border-radius:12px;background:#f8fafc;border:1px solid #cbd5e1;display:none}}\
                 #ticket-out img{{display:block;margin-top:12px;border-radius:8px;border:1px solid #e2e8f0}}\
                 </style></head>\
                 <body><main><span class=\"pill\">0% Platform Fee · Direct Venue Ticketing</span>\
                 <h1>{title}</h1><p>{desc}</p>\
                 <div class=\"price\">EUR {eur}.{cents:02} <span style=\"font-size:14px;font-weight:500;color:#6b7280\">inkl. MwSt. · 0% Ticketgebühr</span></div>\
                 <form id=\"f\">\
                 <div><label for=\"n\">Ihr Name</label><input id=\"n\" required placeholder=\"Clara Beispiel\"></div>\
                 <div><label for=\"e\">E-Mail</label><input id=\"e\" type=\"email\" required placeholder=\"guest@example.org\"></div>\
                 <div><label for=\"q\">Anzahl Tickets</label><input id=\"q\" type=\"number\" min=\"1\" max=\"10\" value=\"2\"></div>\
                 <div><label for=\"p\">Zahlungsreferenz (optional, SEPA-Überweisung)</label><input id=\"p\" placeholder=\"z. B. Überweisungsreferenz oder leer lassen für Reservierung\"></div>\
                 <button type=\"submit\">Instant QR-Ticket buchen (0% Gebühr)</button></form>\
                 <div id=\"ticket-out\" role=\"status\"></div>{legal_footer}\
                 <script>document.getElementById('f').addEventListener('submit',async function(ev){{\
                 ev.preventDefault();const out=document.getElementById('ticket-out');\
                 const refVal=document.getElementById('p').value.trim();\
                 try{{const r=await fetch('/api/v3/public/events/'+encodeURIComponent({slug_js})+'/checkout',{{method:'POST',\
                 headers:{{'Content-Type':'application/json'}},body:JSON.stringify({{\
                 buyer_name:document.getElementById('n').value,buyer_email:document.getElementById('e').value,\
                 qty:Number(document.getElementById('q').value)||1,payment_method:'sepa_instant',payment_ref:refVal}})\
                 }});const d=await r.json();out.style.display='block';\
                 if(d.ok){{out.textContent='';const st=document.createElement('strong');const lbl=d.ticket&&d.ticket.status==='paid'?'Ticket bestätigt: ':'Reservierung vorgemerkt (Zahlung ausstehend): ';st.textContent=lbl+String(d.ticket&&d.ticket.ticket_code||'');out.appendChild(st);out.appendChild(document.createElement('br'));const img=document.createElement('img');img.alt='Ticket QR';img.width=180;img.height=180;const q=String(d.qr_url||'');if(q.startsWith('/')||q.startsWith('https://'))img.src=q;out.appendChild(img);}}\
                 else{{out.textContent='Fehler: '+(d.error||r.status);}}}}catch(_e){{out.style.display='block';out.textContent='Verbindungsfehler — bitte erneut versuchen.';}}}});</script>\
                 </main></body></html>"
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
        if let Some(ev) = db.get_event_by_slug(&slug)?
            && !db.is_module_enabled(ev.company_id, "banquet-events")?
            && !db.is_module_enabled(ev.company_id, "projects-field")?
            && !db.is_module_enabled(ev.company_id, "hospitality-pos")?
        {
            return Err(statera_store::db::StoreError::Forbidden(
                "Module 'banquet-events', 'projects-field', or 'hospitality-pos' is disabled for this workspace.".to_owned(),
            ));
        }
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

pub async fn api_v3_public_ticket_qr(
    State(st): State<AppState>,
    AxumPath(code): AxumPath<String>,
) -> impl IntoResponse {
    let cid = match st.pool.read(|db| db.get_event_ticket_company(&code)) {
        Ok(Some(c)) => c,
        Ok(None) => return json_err(StatusCode::NOT_FOUND, "ticket not found"),
        Err(e) => return store_err_response(&e),
    };
    if let Err(r) = crate::web::auth::enforce_any_module_enabled(&st, cid, &["banquet-events", "projects-field", "hospitality-pos"]) {
        return r;
    }
    let payload = format!("STATERA-TICKET:{code}");
    let Some(svg) = render_qr_svg_with_label(&payload, 220, "Event Ticket QR") else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    (StatusCode::OK, [(header::CONTENT_TYPE, "image/svg+xml; charset=utf-8")], svg).into_response()
}
