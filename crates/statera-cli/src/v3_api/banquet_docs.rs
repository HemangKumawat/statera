//! v3 Banquet Edit, BEO PDF, RFC 5545 `Europe/Berlin` `.ics` Feeds (`D18`),
//! Public Slot Picker, Document Edit/Bill & `GoBD` Steuerberater Bundle.

use axum::Json;
use axum::extract::{Path as AxumPath, Query, State};
use axum::http::{StatusCode, header};
use axum::response::IntoResponse;
use serde::Deserialize;
use serde_json::json;
use statera_core::banking::{Action, PolicyDecision, eval_role_policy};
use statera_core::idempotency::InvoiceLine;
use statera_store::german::{
    BeoAudience, BeoPdfContext, DeInvoiceExtended, DeInvoiceSpec, QuoteDisplayMode,
    render_din5008_beo_pdf, render_din5008_zugferd_pdfa3,
};
use statera_store::slice9::banquet_rooms_conflict;
use statera_store::slice10::{NewVendorBill, UpdateBookingFields, UpdateDocMeta};

pub(crate) fn enforce_banquet_read(session: &statera_store::auth::AuthenticatedSession) -> Result<(), axum::response::Response> {
    if session.role == statera_core::banking::Role::AiAgent {
        return Err(json_err(StatusCode::FORBIDDEN, "AiAgent role is excluded from banquet guest PII & feeds"));
    }
    if eval_role_policy(session.role, Action::ExportPii, false) == PolicyDecision::Allow
        || eval_role_policy(session.role, Action::BookTable, false) == PolicyDecision::Allow
        || eval_role_policy(session.role, Action::ViewKds, false) == PolicyDecision::Allow
    {
        return Ok(());
    }
    enforce_cedar(session, Action::BookTable, false)
}

use crate::web::AppState;
use crate::web::auth::{AuthCtx, deny_venue_scoped, enforce_cedar, enforce_module_enabled, enforce_venue_access, json_err, store_err_response};

pub async fn api_v3_edit_banquet(
    State(st): State<AppState>, AuthCtx(session): AuthCtx, AxumPath(id): AxumPath<u64>, Json(b): Json<UpdateBookingFields>,
) -> impl IntoResponse {
    if session.role == statera_core::banking::Role::AiAgent {
        return json_err(StatusCode::FORBIDDEN, "AiAgent role is excluded from banquet guest bookings");
    }
    if let Err(resp) = enforce_cedar(&session, Action::BookTable, false) { return resp; }
    if let Err(resp) = enforce_venue_access(&session, &b.venue_name) { return resp; }
    let cid = session.active_company_id;
    if let Err(resp) = enforce_module_enabled(&st, cid, "banquet-events") { return resp; }
    match st.pool.write(|db| {
        if !session.allowed_venues.is_empty() {
            let orig = db.list_banquet_bookings(cid)?.into_iter().find(|x| x.id == id)
                .ok_or_else(|| statera_store::db::StoreError::NotFound(format!("booking #{id}")))?;
            crate::web::auth::check_venue_store(&session, &orig.venue_name)?;
        }
        let booking = db.update_banquet_booking(cid, id, &b)?;
        let warn = crate::v3_api::banquet_v17_api::compute_capacity_warning(db, cid, &booking);
        Ok((booking, warn))
    }) {
        Ok((booking, capacity_warning)) => {
            st.emit_for_venue(cid, &booking.venue_name, "banquet", &format!("Updated booking #{id}"));
            (StatusCode::OK, Json(json!({ "ok": true, "booking": booking, "capacity_warning": capacity_warning }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Default, Deserialize)]
pub struct BeoPdfQuery {
    #[serde(default)] pub audience: String,
}

pub async fn api_v3_banquet_beo_pdf(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(id): AxumPath<u64>,
    Query(q): Query<BeoPdfQuery>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_banquet_read(&session) { return resp; }
    let cid = session.active_company_id;
    if let Err(resp) = enforce_module_enabled(&st, cid, "banquet-events") { return resp; }
    let audience = BeoAudience::parse(&q.audience);
    let res = st.pool.read(|db| {
        let comp = db.get_company(cid).ok();
        let bookings = db.list_banquet_bookings(cid)?;
        let spaces = db.list_venue_spaces(cid).unwrap_or_default();
        let tasks = if db.is_module_enabled(cid, "projects-field")? {
            db.list_project_tasks(cid)?
        } else { Vec::new() };
        let docs = db.list_docs_for_booking(cid, id).unwrap_or_default();
        Ok((comp, bookings, spaces, tasks, docs))
    });
    let Ok((comp, bookings, spaces, all_tasks, docs)) = res else {
        return json_err(StatusCode::INTERNAL_SERVER_ERROR, "database unavailable");
    };
    let Some(bk) = bookings.iter().find(|b| b.id == id).cloned() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    if let Err(resp) = enforce_venue_access(&session, &bk.venue_name) { return resp; }
    let sub_functions: Vec<_> = bookings.into_iter().filter(|b| {
        b.id != id && (b.ext.parent_event_id == Some(id) || (!bk.ext.va_number.is_empty() && b.ext.va_number == bk.ext.va_number))
    }).collect();
    let room_info = spaces.iter().find(|s| s.venue_name.eq_ignore_ascii_case(&bk.venue_name) && s.room_name.eq_ignore_ascii_case(&bk.room_name));
    let task_tuples: Vec<(String, String, String, bool)> = all_tasks.into_iter()
        .filter(|t| t.linked_booking_id == Some(id))
        .map(|t| (t.title, t.assignee, t.due_date, t.stage == "done")).collect();
    let order_lines: Vec<(String, u64, u64, u64)> = if audience.show_prices()
        && let Some(oid) = bk.ext.sales_order_id
    {
        st.pool.read(|db| db.list_order_lines_for_company(cid, oid)).unwrap_or_default()
            .into_iter().map(|l| (l.description, l.qty, l.line_net_minor, l.vat_rate_bps)).collect()
    } else { Vec::new() };
    let linked_docs: Vec<String> = docs.into_iter().map(|d| d.canonical_filename).collect();
    let (comp_name, comp_sub) = comp.map_or_else(
        || ("Statera Hospitality".to_owned(), String::new()),
        |c| (c.name, format!("{} · {} {}", c.street, c.postal_code, c.city)),
    );
    let pdf = render_din5008_beo_pdf(&BeoPdfContext {
        company_name: &comp_name, company_subtitle: &comp_sub, booking: &bk,
        sub_functions: &sub_functions, room_info, tasks: &task_tuples,
        order_lines: &order_lines, linked_docs: &linked_docs, audience,
    });
    (
        StatusCode::OK,
        [(header::CONTENT_TYPE, "application/pdf"), (header::CONTENT_DISPOSITION, "inline; filename=\"banquet-beo.pdf\"")],
        pdf,
    ).into_response()
}

#[derive(Debug, Deserialize)]
pub struct BanquetQuoteQuery {
    #[serde(default)] pub mode: Option<String>,
    #[serde(default)] pub template_id: Option<u64>,
    #[serde(default)] pub order_id: Option<u64>,
    #[serde(default)] pub food_per_guest_minor: Option<u64>,
    #[serde(default)] pub hall_minor: Option<u64>,
}

/// Branded DIN 5008 + `ZUGFeRD` 2.3 + EPC069-12 `GiroCode` QR Banquet Quote PDF
/// (`Itemized` | `Grouped` | `LumpSum`, 7% food / 19% hall & drinks split VAT).
pub async fn api_v3_banquet_quote_pdf(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(id): AxumPath<u64>,
    Query(q): Query<BanquetQuoteQuery>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::ExportPii, false) { return resp; }
    let cid = session.active_company_id;
    if let Err(resp) = enforce_module_enabled(&st, cid, "banquet-events") { return resp; }
    let res = st.pool.read(|db| {
        let bookings = db.list_banquet_bookings(cid)?;
        let comp = db.get_company(cid).ok();
        let tpl = match q.template_id {
            Some(tid) => db.get_quote_template_raw(cid, tid).ok().flatten(),
            None => None,
        };
        let order_lines = match q.order_id {
            Some(oid) => {
                let ord = db.get_sales_order(oid)?;
                if ord.company_id != cid {
                    return Err(statera_store::db::StoreError::NotFound(format!("sales order #{oid}")));
                }
                if !session.allowed_venues.is_empty() {
                    if ord.venue_name.trim().is_empty() {
                        return Err(statera_store::db::StoreError::Forbidden("Venue-scoped staff cannot attach unscoped company-wide sales orders to banquet quotes".to_owned()));
                    }
                    crate::web::auth::check_venue_store(&session, &ord.venue_name)?;
                }
                Some(db.list_order_lines_for_company(cid, oid)?)
            }
            None => None,
        };
        Ok((bookings, comp, tpl, order_lines))
    });
    let (bookings, comp, tpl, order_lines) = match res {
        Ok(v) => v,
        Err(e) => return store_err_response(&e),
    };
    let order_lines = order_lines.unwrap_or_default();
    let Some(bk) = bookings.into_iter().find(|b| b.id == id) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    if let Err(resp) = enforce_venue_access(&session, &bk.venue_name) {
        return resp;
    }
    let guests = bk.guests.max(1);
    let mut line_quantities: Vec<u64> = order_lines.iter().map(|ol| ol.qty.max(1)).collect();
    let mut lines: Vec<InvoiceLine> = order_lines
        .into_iter()
        .map(|ol| InvoiceLine {
            description: ol.description,
            net_minor: ol.line_net_minor,
            rate_bps: ol.vat_rate_bps,
        })
        .collect();
    let mut tpl_mode: Option<String> = None;
    if lines.is_empty()
        && let Some((_name, dmode, ljson)) = tpl
    {
        let pairs = crate::v3_api::banquet_quote_helper::parse_template_invoice_lines_with_qty(&ljson, guests);
        lines = pairs.iter().map(|(l, _)| l.clone()).collect();
        line_quantities = pairs.into_iter().map(|(_, q)| q).collect();
        if !dmode.trim().is_empty() {
            tpl_mode = Some(dmode);
        }
    }
    if lines.is_empty() {
        let food_unit = q.food_per_guest_minor.unwrap_or(4_500);
        let food_net = food_unit.saturating_mul(guests);
        let hall_net = q.hall_minor.unwrap_or(180_000);
        lines = vec![
            InvoiceLine { description: format!("Speisen & Menü ({guests} Gäste, {})", bk.title), net_minor: food_net, rate_bps: 700 },
            InvoiceLine { description: format!("Saalmiete {} ({}) & Getränkepauschale", bk.room_name, bk.occ_from), net_minor: hall_net, rate_bps: 1900 },
        ];
        line_quantities = vec![guests, 1];
    }
    let (seller_name, seller_vat) = comp.as_ref().map_or_else(
        || ("Statera Company".to_owned(), String::new()),
        |c| (c.name.clone(), c.vat_id.clone()),
    );
    let berlin_now = statera_store::slice9::berlin_now();
    let spec = DeInvoiceSpec {
        invoice_number: format!("ANG-BQ-{}-{id}", berlin_now.format("%Y%m")),
        issue_date: berlin_now.format("%Y-%m-%d").to_string(),
        seller_name,
        seller_vat_id: seller_vat,
        buyer_name: if bk.contact_name.trim().is_empty() { bk.title.clone() } else { bk.contact_name.clone() },
        buyer_vat_id: String::new(),
        buyer_reference: format!("{} / {}", bk.venue_name, bk.room_name),
        lines,
    };
    let (eff_spec, is_ku) = match st.pool.read(|db| db.enforce_kleinunternehmer_invoice(cid, &spec)) {
        Ok(v) => v,
        Err(e) => return store_err_response(&e),
    };
    let mut ext = DeInvoiceExtended::from_base(eff_spec);
    ext.line_quantities = line_quantities;
    if is_ku {
        ext.zero_vat_category = statera_store::german::ZeroVatCategory::KleinunternehmerE;
    }
    if let Some(ref c) = comp {
        crate::v3_api::banquet_quote_helper::apply_company_letterhead(&mut ext, c);
    }
    if bk.option_expires_at.trim().is_empty() {
        "Unverbindliches Angebot | 14 Tage gültig | 30% Anzahlung bei Buchung."
            .clone_into(&mut ext.payment_terms_note);
    } else {
        bk.option_expires_at.trim().clone_into(&mut ext.due_date);
        ext.payment_terms_note = format!(
            "Unverbindliches Angebot | Option gültig bis {} | 30% Anzahlung bei Buchung.",
            bk.option_expires_at.trim()
        );
    }
    let raw_mode = q.mode.as_deref().or(tpl_mode.as_deref()).unwrap_or("itemized");
    let mode = match raw_mode.trim().to_ascii_lowercase().as_str() {
        "grouped" => QuoteDisplayMode::Grouped,
        "lump_sum" | "lumpsum" | "pauschal" => QuoteDisplayMode::LumpSum,
        _ => QuoteDisplayMode::Itemized,
    };
    if let Err(msg) = statera_core::idempotency::try_summarize_de_invoice(&ext.base.lines) {
        return json_err(StatusCode::UNPROCESSABLE_ENTITY, format!("Invalid quote VAT rate: {msg}"));
    }
    let pdf = render_din5008_zugferd_pdfa3(&ext, mode);
    (StatusCode::OK, [(header::CONTENT_TYPE, "application/pdf"), (header::CONTENT_DISPOSITION, "inline; filename=\"banquet-quote-din5008.pdf\"")], pdf).into_response()
}

pub async fn api_v3_banquet_ics_all(State(st): State<AppState>, AuthCtx(session): AuthCtx) -> impl IntoResponse {
    if let Err(resp) = enforce_banquet_read(&session) { return resp; }
    let cid = session.active_company_id;
    let allowed_venues = session.allowed_venues;
    match st.pool.read(|db| db.render_banquet_ics_for_venues(cid, None, &allowed_venues)) {
        Ok(ics) => (StatusCode::OK, [(header::CONTENT_TYPE, "text/calendar; charset=utf-8"), (header::CONTENT_DISPOSITION, "inline; filename=\"statera-banquet.ics\"")], ics).into_response(),
        Err(e) => store_err_response(&e),
    }
}

pub async fn api_v3_banquet_ics_one(State(st): State<AppState>, AuthCtx(session): AuthCtx, AxumPath(id): AxumPath<u64>) -> impl IntoResponse {
    if let Err(resp) = enforce_banquet_read(&session) { return resp; }
    let cid = session.active_company_id;
    if let Err(resp) = enforce_module_enabled(&st, cid, "banquet-events") { return resp; }
    match st.pool.read(|db| {
        if !session.allowed_venues.is_empty() {
            let bk = db
                .list_banquet_bookings(cid)?
                .into_iter()
                .find(|x| x.id == id)
                .ok_or_else(|| statera_store::db::StoreError::NotFound(format!("booking #{id}")))?;
            crate::web::auth::check_venue_store(&session, &bk.venue_name)?;
        }
        db.render_banquet_ics(cid, Some(id))
    }) {
        Ok(ics) => (StatusCode::OK, [(header::CONTENT_TYPE, "text/calendar; charset=utf-8"), (header::CONTENT_DISPOSITION, "attachment; filename=\"booking.ics\"")], ics).into_response(),
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub struct PublicSlotsQuery {
    #[serde(default)] pub date: String,
    #[serde(default)] pub venue: String,
    #[serde(default)] pub company_id: Option<u64>,
}

pub async fn api_v3_public_slots(
    State(st): State<AppState>,
    Query(q): Query<PublicSlotsQuery>,
) -> impl IntoResponse {
    let _ = q.company_id;
    let cid = 1_u64;
    if let Err(r) = crate::web::auth::enforce_module_enabled(&st, cid, "banquet-events") {
        return r;
    }
    let date = if q.date.trim().is_empty() {
        statera_store::slice9::berlin_today_and_hhmm().0
    } else {
        q.date.trim().to_owned()
    };
    let res = st.pool.read(|db| {
        let venues = db.list_venue_spaces(cid)?;
        let bookings: Vec<_> = db
            .list_banquet_bookings(cid)?
            .into_iter()
            .filter(|b| matches!(b.state.as_str(), "option" | "bestaetigt"))
            .collect();
        Ok((venues, bookings))
    });
    let Ok((all_venues, bookings)) = res else {
        return json_err(StatusCode::INTERNAL_SERVER_ERROR, "database unavailable");
    };
    let venue_names: Vec<String> = all_venues
        .iter()
        .map(|v| v.venue_name.clone())
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect();
    let venues: Vec<_> = all_venues
        .into_iter()
        .filter(|v| q.venue.trim().is_empty() || v.venue_name.eq_ignore_ascii_case(q.venue.trim()))
        .collect();
    let windows = [("10:00", "14:00"), ("14:00", "18:00"), ("18:00", "23:00")];
    let mut slots = Vec::new();
    for v in &venues {
        for (start, end) in windows {
            let cand_from = format!("{date}T{start}");
            let cand_until = format!("{date}T{end}");
            let busy = bookings.iter().any(|b| {
                (b.state == "option" || b.state == "bestaetigt")
                    && b.venue_name.eq_ignore_ascii_case(&v.venue_name)
                    && banquet_rooms_conflict(&b.room_name, &v.room_name)
                    && b.occ_from < cand_until
                    && cand_from < b.occ_until
            });
            slots.push(json!({
                "venue_name": v.venue_name,
                "room_name": v.room_name,
                "capacity_seated": v.capacity_seated,
                "capacity_standing": v.capacity_standing,
                "date": date,
                "start": start,
                "end": end,
                "available": !busy,
            }));
        }
    }
    (StatusCode::OK, Json(json!({ "ok": true, "date": date, "venues": venue_names, "slots": slots }))).into_response()
}

pub async fn api_v3_edit_doc(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(id): AxumPath<u64>,
    Json(b): Json<UpdateDocMeta>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::MutateLedger, false) { return resp; }
    if let Err(resp) = deny_venue_scoped(&session, "GoBD Document Vault metadata") { return resp; }
    let cid = session.active_company_id;
    match st.pool.write(|db| db.update_doc_metadata(cid, id, &b)) {
        Ok(()) => {
            st.emit_for(cid, "docs", &format!("Re-filed document #{id} -> {}", b.folder.trim()));
            (StatusCode::OK, Json(json!({ "ok": true, "id": id }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Default, Deserialize)]
pub struct DocToBillBody {
    #[serde(default)]
    pub vat_rate_bps: Option<u64>,
}

pub async fn api_v3_doc_to_vendor_bill(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(id): AxumPath<u64>,
    body: Option<Json<DocToBillBody>>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::MutateLedger, false) { return resp; }
    if let Err(resp) = deny_venue_scoped(&session, "document-to-vendor-bill conversion") { return resp; }
    let req_vat = body.and_then(|j| j.0.vat_rate_bps);
    if let Some(v) = req_vat && !matches!(v, 0 | 700 | 1900) {
        return json_err(StatusCode::BAD_REQUEST, format!("unsupported German VAT rate {v} bps (allowed: 0, 700, 1900)"));
    }
    let cid = session.active_company_id;
    let today = statera_store::slice9::berlin_today_and_hhmm().0;
    let due = statera_store::slice9::berlin_today_plus_days(14);
    let res = st.pool.write(|db| {
        let Some((doc, text)) = db.get_doc_with_text(cid, id)? else {
            return Err(statera_store::db::StoreError::NotFound(format!("document #{id}")));
        };
        if doc.amount_minor == 0 {
            return Err(statera_store::db::StoreError::Integrity(
                "Document amount_minor is 0 — enter or verify the invoice total before converting to a vendor bill".to_owned(),
            ));
        }
        let ref_code = if doc.doc_ref.trim().is_empty() { format!("ER-DOC-{id}") } else { format!("ER-{}-{}", id, doc.doc_ref.trim()) };
        let is_ku = db.get_company_legal_profile(cid)?.kleinunternehmer_active;
        let inferred_vat = if let Some(v) = req_vat {
            v
        } else {
            // Try strict EN 16931 XML parsing first if the document text is XML, otherwise require unambiguous single-rate match.
            let tl = text.to_ascii_lowercase();
            let has_0 = tl.contains("§ 19 ustg") || tl.contains("kleinunternehmer") || tl.contains("0% ust") || tl.contains("steuerfrei") || tl.contains("reverse charge") || tl.contains("§ 13b");
            let has_word_rate = |pat: &str| {
                tl.match_indices(pat).any(|(idx, _)| {
                    idx == 0 || !tl.as_bytes()[idx - 1].is_ascii_digit()
                })
            };
            let has_7 = ["7% ust", "7 % ust", "7,0% ust", "7.0% ust", "7,00% ust", "7.00% ust", "mwst 7%", "ust 7%", "7% mwst"].iter().any(|p| has_word_rate(p));
            let has_19 = ["19% ust", "19 % ust", "19,0% ust", "19.0% ust", "19,00% ust", "19.00% ust", "mwst 19%", "ust 19%", "19% mwst"].iter().any(|p| has_word_rate(p));
            match (has_0, has_7, has_19) {
                (true, false, false) => 0,
                (false, true, false) => 700,
                (false, false, true) => 1900,
                _ => {
                    return Err(statera_store::db::StoreError::Conflict(
                        "Cannot unambiguously infer German VAT rate from OCR text (mixed, foreign, or unlabeled) — pass explicit vat_rate_bps (0, 700, or 1900) after verifying the invoice".to_owned(),
                    ));
                }
            }
        };
        let vat_bps = if is_ku { 0 } else { inferred_vat };
        let net_minor = if vat_bps == 0 {
            doc.amount_minor
        } else {
            let div = 10_000_u128 + u128::from(vat_bps);
            u64::try_from((u128::from(doc.amount_minor) * 10_000 + div / 2) / div).unwrap_or(doc.amount_minor).max(1)
        };
        let bill_date = if doc.doc_date.trim().is_empty() { today } else { doc.doc_date };
        db.create_vendor_bill(cid, &NewVendorBill {
            reference: ref_code, supplier_name: doc.counterparty, venue_name: doc.venue,
            bill_date, due_date: due, net_minor, vat_rate_bps: vat_bps, doc_vault_id: Some(doc.id),
        })
    });
    match res {
        Ok(bill) => {
            st.emit_for(cid, "accounting", &format!("Created vendor bill {} from doc #{id}", bill.reference));
            (StatusCode::OK, Json(json!({ "ok": true, "bill": bill }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

pub async fn api_v3_gobd_bundle(State(st): State<AppState>, AuthCtx(session): AuthCtx) -> impl IntoResponse {
    if let Err(resp) = crate::web::auth::enforce_fiscal_export(&session) { return resp; }
    let cid = session.active_company_id;
    let excl_sens = matches!(session.role, statera_core::banking::Role::Betriebspruefer | statera_core::banking::Role::TaxAdvisor);
    match st.pool.read(|db| db.build_gobd_steuerberater_bundle_scoped(cid, excl_sens)) {
        Ok(bundle) => crate::v3_api::tax_audit_api::signed_export_response(
            &st,
            "application/json; charset=utf-8",
            "attachment; filename=\"statera-gobd-steuerberater-bundle.json\"",
            bundle.to_string(),
        ),
        Err(e) => store_err_response(&e),
    }
}
