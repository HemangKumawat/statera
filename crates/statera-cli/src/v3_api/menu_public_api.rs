//! Single-Source Bilingual Public Menu Feed (`DE`/`EN`, JSON + Responsive QR HTML with
//! 14 EU Allergens `A–N` & German LMZDV Additives `1–15`), Bulk Venue Room Master Upsert,
//! and Extended Bilingual Menu Item Management (`v0.17.0`).

use std::fmt::Write as _;

use axum::Json;
use axum::extract::{Path as AxumPath, Query, State};
use axum::http::{StatusCode, header};
use axum::response::IntoResponse;
use axum::routing::{get, post};
use axum::Router;
use serde::Deserialize;
use serde_json::{Value, json};
use statera_core::banking::{Action, Role};
use statera_store::db::StoreError;
use statera_store::slice8::{
    BulkVenueSpaceSpec, DE_ADDITIVES_LEGEND, EU_ALLERGENS_LEGEND, ExtendedMenuItemSpec, MenuItemRow,
};

use crate::web::AppState;
use crate::web::auth::{
    AuthCtx, check_venue_store, enforce_any_module_enabled, enforce_cedar, enforce_module_enabled,
    enforce_venue_access, json_err, store_err_response,
};
use crate::web::origin_security::resolve_public_company_id;

const MENU_MODULES: &[&str] = &["hospitality-pos", "delivery-aggregators", "banquet-events"];

pub fn attach_menu_public_routes(router: Router<AppState>) -> Router<AppState> {
    router.route("/api/public/menu/{venue}", get(api_public_menu))
}

pub(super) fn protected_router() -> Router<AppState> {
    Router::new()
        .route("/api/v3/venues/spaces/bulk", post(api_v3_upsert_venue_spaces_bulk))
        .route("/api/v3/menu/items/extended", post(api_v3_add_menu_item_extended))
        .route("/api/v3/menu/items/{id}/extended", post(api_v3_update_menu_item_extended))
}

#[derive(Debug, Default, Deserialize)]
pub struct PublicMenuQuery {
    #[serde(default, alias = "company_id")] pub company: Option<u64>,
    #[serde(default)] pub lang: String,
    #[serde(default)] pub format: String,
}

fn html_escape(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(ch),
        }
    }
    out
}

fn format_price(minor: u64, is_en: bool) -> String {
    if is_en { format!("€{}.{:02}", minor / 100, minor % 100) } else { format!("{},{:02} €", minor / 100, minor % 100) }
}

fn localized_name(it: &MenuItemRow, is_en: bool) -> &str {
    if is_en && !it.name_en.trim().is_empty() { it.name_en.trim() }
    else if !it.name_de.trim().is_empty() { it.name_de.trim() }
    else { it.name.trim() }
}

fn localized_desc(it: &MenuItemRow, is_en: bool) -> &str {
    let (primary, fallback) = if is_en {
        (it.desc_en.trim(), it.desc_de.trim())
    } else {
        (it.desc_de.trim(), it.desc_en.trim())
    };
    if primary.is_empty() { fallback } else { primary }
}

fn legend_json(rows: &[(&str, &str, &str)], is_en: bool) -> Vec<Value> {
    rows.iter()
        .map(|(code, de, en)| json!({ "code": code, "label": if is_en { *en } else { *de }, "label_de": de, "label_en": en }))
        .collect()
}

fn render_public_menu_html(
    company_name: &str,
    venue: &str,
    company_param: Option<u64>,
    is_en: bool,
    items: &[MenuItemRow],
) -> String {
    let lang = if is_en { "en" } else { "de" };
    let mut cats: Vec<(String, Vec<&MenuItemRow>)> = Vec::new();
    for it in items {
        let cat = if it.category.trim().is_empty() {
            if is_en { "Menu".to_owned() } else { "Speisekarte".to_owned() }
        } else {
            it.category.trim().to_owned()
        };
        if let Some((_, list)) = cats.iter_mut().find(|(c, _)| c.eq_ignore_ascii_case(&cat)) {
            list.push(it);
        } else {
            cats.push((cat, vec![it]));
        }
    }
    let co_qs = company_param.map_or_else(String::new, |c| format!("&amp;company={c}"));
    let title = format!("{} — {}", company_name.trim(), venue.trim());
    let mut html = String::with_capacity(4096);
    let _ = write!(
        html,
        "<!doctype html><html lang=\"{lang}\"><head><meta charset=\"utf-8\">\
         <meta name=\"viewport\" content=\"width=device-width,initial-scale=1\">\
         <title>{}</title><style>\
         :root{{--bg:#f8f7f4;--card:#fff;--ink:#1b1f23;--muted:#5a6570;--accent:#0f766e;--line:#e4e2dc;}}\
         body{{margin:0;background:var(--bg);color:var(--ink);font-family:system-ui,-apple-system,sans-serif;line-height:1.5;}}\
         .wrap{{max-width:760px;margin-inline:auto;padding:1.5rem 1rem 3rem;}}\
         header{{display:flex;flex-wrap:wrap;justify-content:space-between;align-items:baseline;gap:.75rem;border-bottom:1px solid var(--line);padding-bottom:1rem;margin-bottom:1.5rem;}}\
         h1{{margin:0;font-size:1.5rem;letter-spacing:-.01em;}} .venue{{color:var(--accent);font-weight:600;font-size:.95rem;}}\
         .lang a{{display:inline-block;padding:.25rem .65rem;border-radius:999px;border:1px solid var(--line);text-decoration:none;color:var(--ink);font-size:.82rem;margin-inline-start:.35rem;}}\
         .lang a.active{{background:var(--accent);border-color:var(--accent);color:#fff;}}\
         section{{margin-bottom:1.75rem;}} h2{{font-size:1.05rem;text-transform:uppercase;letter-spacing:.06em;color:var(--accent);margin:0 0 .75rem;}}\
         .item{{background:var(--card);border:1px solid var(--line);border-radius:10px;padding:.85rem 1rem;margin-bottom:.65rem;}}\
         .row{{display:flex;justify-content:space-between;gap:1rem;align-items:baseline;}}\
         .name{{font-weight:600;}} .codes{{font-size:.72rem;color:var(--muted);vertical-align:super;margin-inline-start:.25rem;}}\
         .price{{font-weight:600;white-space:nowrap;}} .desc{{margin:.3rem 0 0;color:var(--muted);font-size:.9rem;}}\
         .pills{{display:flex;flex-wrap:wrap;gap:.35rem;margin-top:.45rem;}}\
         .pill{{font-size:.75rem;padding:.12rem .5rem;border-radius:999px;background:#e6f4f1;color:#0f5132;}}\
         .sold{{background:#f8d7da;color:#842029;}}\
         footer{{margin-top:2rem;padding-top:1rem;border-top:1px solid var(--line);font-size:.8rem;color:var(--muted);}}\
         footer h3{{font-size:.82rem;color:var(--ink);margin:.75rem 0 .35rem;}} .grid{{display:flex;flex-wrap:wrap;gap:.3rem .9rem;}}\
         </style></head><body><main class=\"wrap\"><header><div><h1>{}</h1><div class=\"venue\">{}</div></div>\
         <nav class=\"lang\" aria-label=\"Language\"><a class=\"{}\" href=\"?lang=de&amp;format=html{co_qs}\">DE</a>\
         <a class=\"{}\" href=\"?lang=en&amp;format=html{co_qs}\">EN</a></nav></header>",
        html_escape(&title), html_escape(company_name.trim()), html_escape(venue.trim()),
        if is_en { "" } else { "active" }, if is_en { "active" } else { "" },
    );
    if cats.is_empty() {
        let empty = if is_en { "No menu items published for this venue yet." } else { "Für diesen Standort sind noch keine Menüeinträge veröffentlicht." };
        let _ = write!(html, "<p>{empty}</p>");
    }
    for (cat, list) in cats {
        let _ = write!(html, "<section><h2>{}</h2>", html_escape(&cat));
        for it in list {
            let mut markers: Vec<String> = it.allergen_codes.clone();
            markers.extend(it.additive_codes.iter().cloned());
            if markers.is_empty() && !it.allergens.trim().is_empty() { markers.push(it.allergens.trim().to_owned()); }
            let codes_html = if markers.is_empty() { String::new() } else { format!("<span class=\"codes\">{}</span>", html_escape(&markers.join(","))) };
            let _ = write!(
                html, "<article class=\"item\"><div class=\"row\"><span class=\"name\">{}{codes_html}</span><span class=\"price\">{}</span></div>",
                html_escape(localized_name(it, is_en)), format_price(it.price_minor, is_en),
            );
            let desc = localized_desc(it, is_en);
            if !desc.is_empty() { let _ = write!(html, "<p class=\"desc\">{}</p>", html_escape(desc)); }
            if !it.dietary_tags.is_empty() || it.sold_out {
                html.push_str("<div class=\"pills\">");
                if it.sold_out {
                    let lbl = if is_en { "Sold out" } else { "Ausverkauft" };
                    let _ = write!(html, "<span class=\"pill sold\">{lbl}</span>");
                }
                for tag in &it.dietary_tags { let _ = write!(html, "<span class=\"pill\">{}</span>", html_escape(tag)); }
                html.push_str("</div>");
            }
            html.push_str("</article>");
        }
        html.push_str("</section>");
    }
    let allergen_heading = if is_en { "Allergens (EU Regulation 1169/2011)" } else { "Allergene (EU-LMIV Nr. 1169/2011)" };
    let additive_heading = if is_en { "Additives (German LMZDV)" } else { "Zusatzstoffe (LMZDV)" };
    let _ = write!(html, "<footer><h3>{allergen_heading}</h3><div class=\"grid\">");
    for (code, de, en) in EU_ALLERGENS_LEGEND {
        let _ = write!(html, "<span><strong>{}</strong> {}</span>", html_escape(code), html_escape(if is_en { en } else { de }));
    }
    let _ = write!(html, "</div><h3>{additive_heading}</h3><div class=\"grid\">");
    for (code, de, en) in DE_ADDITIVES_LEGEND {
        let _ = write!(html, "<span><strong>{}</strong> {}</span>", html_escape(code), html_escape(if is_en { en } else { de }));
    }
    html.push_str("</div></footer></main></body></html>");
    html
}

/// `GET /api/public/menu/{venue}` — public bilingual (`DE`/`EN`) JSON & QR HTML menu feed.
pub async fn api_public_menu(
    State(st): State<AppState>,
    AxumPath(venue): AxumPath<String>,
    Query(q): Query<PublicMenuQuery>,
) -> impl IntoResponse {
    let cid = match resolve_public_company_id(&st, q.company) { Ok(c) => c, Err(r) => return r };
    if let Err(r) = enforce_any_module_enabled(&st, cid, MENU_MODULES) { return r; }
    let req_venue = venue.trim();
    if req_venue.is_empty() { return json_err(StatusCode::BAD_REQUEST, "venue path segment is required"); }
    let is_en = q.lang.trim().eq_ignore_ascii_case("en");
    let lang = if is_en { "en" } else { "de" };
    let (company_name, all_items) = match st.pool.read(|db| Ok((db.get_company(cid)?.name, db.list_menu_items(cid)?))) {
        Ok(v) => v,
        Err(e) => return store_err_response(&e),
    };
    let items: Vec<MenuItemRow> = all_items.into_iter().filter(|it| {
        req_venue.eq_ignore_ascii_case("all")
            || it.venue_name.trim().eq_ignore_ascii_case("all")
            || it.venue_name.trim().eq_ignore_ascii_case(req_venue)
    }).collect();
    if q.format.trim().eq_ignore_ascii_case("pdf") {
        let pdf = statera_store::german::render_public_menu_pdf(&company_name, req_venue, lang, &items);
        return (
            StatusCode::OK,
            [(header::CONTENT_TYPE, "application/pdf"), (header::CONTENT_DISPOSITION, "inline; filename=\"statera-menu.pdf\"")],
            pdf,
        ).into_response();
    }
    if q.format.trim().eq_ignore_ascii_case("html") {
        let html = render_public_menu_html(&company_name, req_venue, q.company, is_en, &items);
        return (StatusCode::OK, [(header::CONTENT_TYPE, "text/html; charset=utf-8")], html).into_response();
    }
    let json_items: Vec<Value> = items.iter().map(|it| json!({
        "id": it.id, "venue_name": it.venue_name, "category": it.category, "name": it.name,
        "display_name": localized_name(it, is_en), "display_desc": localized_desc(it, is_en),
        "name_de": it.name_de, "name_en": it.name_en, "desc_de": it.desc_de, "desc_en": it.desc_en,
        "price_minor": it.price_minor, "dining_mode": it.dining_mode, "vat_bps": it.vat_bps,
        "allergens": it.allergens, "allergen_codes": it.allergen_codes,
        "additive_codes": it.additive_codes, "dietary_tags": it.dietary_tags,
        "sold_out": it.sold_out, "portions_left": it.portions_left,
    })).collect();
    (StatusCode::OK, Json(json!({
        "ok": true, "company_id": cid, "company_name": company_name, "venue": req_venue, "lang": lang,
        "items": json_items,
        "allergen_legend": legend_json(&EU_ALLERGENS_LEGEND, is_en),
        "additive_legend": legend_json(&DE_ADDITIVES_LEGEND, is_en),
    }))).into_response()
}

#[derive(Debug, Deserialize)]
pub struct BulkVenueSpacesBody { pub spaces: Vec<BulkVenueSpaceSpec> }

/// `POST /api/v3/venues/spaces/bulk` — bulk upsert venue rooms with `m²`, seating matrix, and combo blocks.
pub async fn api_v3_upsert_venue_spaces_bulk(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(b): Json<BulkVenueSpacesBody>,
) -> impl IntoResponse {
    if !matches!(session.role, Role::Owner | Role::Manager) {
        return json_err(StatusCode::FORBIDDEN, "Managing rooms/spaces requires Owner or Manager role");
    }
    let cid = session.active_company_id;
    if let Err(r) = enforce_module_enabled(&st, cid, "banquet-events") { return r; }
    if b.spaces.is_empty() { return json_err(StatusCode::BAD_REQUEST, "spaces list must not be empty"); }
    for sp in &b.spaces {
        if sp.venue_name.trim().is_empty() || sp.room_name.trim().is_empty() {
            return json_err(StatusCode::BAD_REQUEST, "every space requires non-empty venue_name and room_name");
        }
        if let Err(r) = enforce_venue_access(&session, &sp.venue_name) { return r; }
    }
    match st.pool.write(|db| db.upsert_venue_spaces_bulk(cid, &b.spaces)) {
        Ok(spaces) => {
            if let Some(first) = spaces.first() && spaces.iter().all(|s| s.venue_name.eq_ignore_ascii_case(&first.venue_name)) {
                st.emit_for_venue(cid, &first.venue_name, "banquet", &format!("Bulk-upserted {} venue space(s)", spaces.len()));
            } else {
                st.emit_for(cid, "banquet", &format!("Bulk-upserted {} venue space(s)", spaces.len()));
            }
            (StatusCode::OK, Json(json!({ "ok": true, "count": spaces.len(), "spaces": spaces }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

fn validate_menu_write(
    st: &AppState,
    session: &statera_store::auth::AuthenticatedSession,
    spec: &ExtendedMenuItemSpec,
) -> Result<u64, axum::response::Response> {
    if !matches!(session.role, Role::Owner | Role::Manager) {
        return Err(json_err(StatusCode::FORBIDDEN, "Managing extended menu items requires Owner or Manager role"));
    }
    enforce_cedar(session, Action::MutateLedger, false)?;
    enforce_venue_access(session, &spec.venue_name)?;
    let cid = session.active_company_id;
    enforce_any_module_enabled(st, cid, MENU_MODULES)?;
    if spec.venue_name.trim().is_empty()
        || (spec.name.trim().is_empty() && spec.name_de.trim().is_empty() && spec.name_en.trim().is_empty())
    {
        return Err(json_err(StatusCode::BAD_REQUEST, "venue_name and at least one item name are required"));
    }
    Ok(cid)
}

/// `POST /api/v3/menu/items/extended` — create a single-source bilingual menu item (`DE`/`EN`, allergens, additives).
pub async fn api_v3_add_menu_item_extended(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(spec): Json<ExtendedMenuItemSpec>,
) -> impl IntoResponse {
    let cid = match validate_menu_write(&st, &session, &spec) { Ok(c) => c, Err(r) => return r };
    match st.pool.write(|db| db.add_menu_item_extended(cid, &spec)) {
        Ok(item) => {
            st.emit_for_venue(cid, &item.venue_name, "pos", &format!("Added bilingual menu item '{}'", item.name));
            (StatusCode::OK, Json(json!({ "ok": true, "item": item }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

/// `POST /api/v3/menu/items/{id}/extended` — update an existing bilingual menu item with strict venue isolation.
pub async fn api_v3_update_menu_item_extended(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(id): AxumPath<u64>,
    Json(spec): Json<ExtendedMenuItemSpec>,
) -> impl IntoResponse {
    let cid = match validate_menu_write(&st, &session, &spec) { Ok(c) => c, Err(r) => return r };
    match st.pool.write(|db| {
        if !session.allowed_venues.is_empty() {
            let orig = db.list_menu_items(cid)?.into_iter().find(|m| m.id == id)
                .ok_or_else(|| StoreError::NotFound(format!("menu item #{id}")))?;
            check_venue_store(&session, &orig.venue_name)?;
        }
        db.update_menu_item_extended(cid, id, &spec)
    }) {
        Ok(item) => {
            st.emit_for_venue(cid, &item.venue_name, "pos", &format!("Updated bilingual menu item #{id}"));
            (StatusCode::OK, Json(json!({ "ok": true, "item": item }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}
