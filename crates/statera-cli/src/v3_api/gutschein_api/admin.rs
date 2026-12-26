//! Admin Gutschein overview/catalog/7%-19% split redemption, `.ics` invite, prepaid order checkout,
//! Hospitality no-show guarantee capture, and reservation lifecycle sweep.

use axum::Json;
use axum::extract::{Path as AxumPath, Query, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::IntoResponse;
use serde::Deserialize;
use serde_json::json;
use statera_core::banking::{Action, Role};
use statera_core::gutschein_revenue::{
    DiningIcsSpec, NoShowCaptureDecision, render_dining_reservation_ics,
};
use statera_store::gutschein_store::UpsertVoucherProductInput;
use statera_store::slice2::current_period_id;

use crate::transports::payment_checkout::{
    CheckoutMode, OutboundCheckoutRequest, create_outbound_checkout, select_psp_credentials,
};
use crate::web::AppState;
use crate::web::auth::{
    AuthCtx, deny_venue_scoped, enforce_cedar, json_err, store_err_response,
};

use super::origin_from_headers;

pub(super) async fn api_public_reservation_ics(
    State(st): State<AppState>,
    headers: HeaderMap,
    AxumPath(token): AxumPath<String>,
) -> impl IntoResponse {
    let origin = match origin_from_headers(&st, &headers) {
        Ok(o) => o,
        Err(r) => return r,
    };
    let res = st.pool.read(|db| {
        let Some(r) = db.get_reservation_by_manage_token(&token)? else {
            return Ok(None);
        };
        if !db.is_module_enabled(r.company_id, "reservations-host")?
            && !db.is_module_enabled(r.company_id, "banquet-events")?
        {
            return Err(statera_store::db::StoreError::Forbidden(
                "Module 'reservations-host' or 'banquet-events' is disabled for this workspace.".to_owned(),
            ));
        }
        let comp = db.company_name(r.company_id).unwrap_or_else(|_| "Statera".to_owned());
        Ok(Some((comp, r)))
    });
    match res {
        Ok(Some((comp, r))) => {
            let uid = format!("statera-res-{}@statera.local", r.id);
            let manage_url = format!("{origin}/booking/{}", r.manage_token);
            let ics = render_dining_reservation_ics(&DiningIcsSpec {
                uid: &uid,
                company_name: &comp,
                venue_name: &r.venue_name,
                guest_name: &r.guest_name,
                party_size: r.party_size,
                res_date: &r.res_date,
                start_hhmm: &r.start_time,
                end_hhmm: &r.end_time,
                manage_url: &manage_url,
            });
            (
                StatusCode::OK,
                [
                    (header::CONTENT_TYPE, "text/calendar; charset=utf-8"),
                    (
                        header::CONTENT_DISPOSITION,
                        "attachment; filename=\"reservation.ics\"",
                    ),
                ],
                ics,
            )
                .into_response()
        }
        Ok(None) => json_err(StatusCode::NOT_FOUND, "reservation link not found"),
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub(super) struct PrepaidOrderCheckoutBody {
    order_id: u64,
    #[serde(default, alias = "company")] company_id: Option<u64>,
    #[serde(default)] checkout_token: String,
    #[serde(default)] customer_email: String,
    #[serde(default)] preferred_provider: Option<String>,
}

fn ct_eq_str(a: &str, b: &str) -> bool {
    let (ab, bb) = (a.as_bytes(), b.as_bytes());
    if ab.len() != bb.len() || ab.is_empty() {
        return false;
    }
    let mut diff = 0_u8;
    for (&x, &y) in ab.iter().zip(bb.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

pub(super) async fn api_public_prepaid_order_checkout(
    State(st): State<AppState>,
    Query(cq): Query<crate::web::origin_security::PublicCompanyQuery>,
    headers: HeaderMap,
    Json(b): Json<PrepaidOrderCheckoutBody>,
) -> impl IntoResponse {
    let cid = match crate::web::origin_security::resolve_public_company_id(&st, cq.company.or(b.company_id)) { Ok(c) => c, Err(r) => return r };
    if let Err(r) = crate::web::auth::enforce_any_module_enabled(&st, cid, &["delivery-aggregators", "hospitality-pos"]) { return r; }
    let tok = b.checkout_token.trim();
    if tok.len() < 16 { return json_err(StatusCode::FORBIDDEN, "valid checkout_token is required for public order checkout"); }
    let origin = match origin_from_headers(&st, &headers) { Ok(o) => o, Err(r) => return r };
    let ord = match st.pool.read(|db| db.get_delivery_order(cid, b.order_id)) {
        Ok(o) => o,
        Err(statera_store::db::StoreError::NotFound(_)) => return json_err(StatusCode::FORBIDDEN, "order checkout_token mismatch or order not eligible for online payment"),
        Err(e) => return store_err_response(&e),
    };
    if ord.platform != "direct" || ord.payment_status != "direct_online"
        || matches!(ord.status.as_str(), "cancelled" | "completed" | "delivered")
        || !ct_eq_str(&ord.external_order_id, tok)
    {
        return json_err(StatusCode::FORBIDDEN, "order checkout_token mismatch or order not eligible for online payment");
    }
    let success_url = format!("{origin}/order?paid={}", ord.display_code);
    let cancel_url = format!("{origin}/order?cancelled={}", ord.display_code);
    let webhook_url = format!("{origin}/webhooks/mollie");
    let creds = match st.pool.read(|db| select_psp_credentials(db, cid, b.preferred_provider.as_deref())) {
        Ok(c) => c,
        Err(e) => return store_err_response(&e),
    };
    match create_outbound_checkout(
        creds.as_ref().map(|(p, k)| (p.as_str(), k.as_str())),
        st.fiscal_mode,
        &OutboundCheckoutRequest {
            company_id: cid,
            reference: &ord.display_code,
            metadata_kind: "direct_order",
            title: &format!("Direct Order {}", ord.display_code),
            amount_minor: ord.gross_total_minor,
            customer_email: &b.customer_email,
            success_url: &success_url,
            cancel_url: &cancel_url,
            webhook_url: &webhook_url,
            mode: CheckoutMode::OneOffPayment,
        },
    )
    .await
    {
        Ok(ck) => (StatusCode::OK, Json(json!({ "ok": true, "checkout": ck }))).into_response(),
        Err(msg) => json_err(StatusCode::SERVICE_UNAVAILABLE, msg),
    }
}

pub(super) async fn api_gutschein_overview(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
) -> impl IntoResponse {
    if !matches!(session.role, Role::Owner | Role::Manager) {
        return json_err(StatusCode::FORBIDDEN, "Gutschein customer/code overview requires Owner or Manager role");
    }
    if let Err(r) = enforce_cedar(&session, Action::ReadLedger, false) { return r; }
    if let Err(r) = deny_venue_scoped(&session, "company Gutschein overview") { return r; }
    let cid = session.active_company_id;
    match st.pool.read(|db| {
        Ok((db.list_voucher_products(cid, false)?, db.list_voucher_orders(cid)?, db.list_gift_vouchers(cid)?))
    }) {
        Ok((products, orders, vouchers)) => {
            let outstanding_minor: u64 = vouchers.iter().map(|v| v.balance_minor).sum();
            let online_paid_minor: u64 = orders.iter().filter(|o| o.payment_status == "paid").map(|o| o.amount_minor).sum();
            (StatusCode::OK, Json(json!({
                "ok": true, "embed_snippet": "<script src=\"/gutschein.js\" async></script>", "public_shop_path": "/gutschein",
                "outstanding_liability_minor": outstanding_minor, "online_paid_total_minor": online_paid_minor,
                "products": products, "orders": orders, "vouchers": vouchers,
            }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

pub(super) async fn api_gutschein_upsert_product(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(inp): Json<UpsertVoucherProductInput>,
) -> impl IntoResponse {
    if !matches!(session.role, Role::Owner | Role::Manager) {
        return json_err(StatusCode::FORBIDDEN, "Managing voucher catalog requires Owner or Manager role");
    }
    if let Err(r) = enforce_cedar(&session, Action::MutateLedger, false) {
        return r;
    }
    if let Err(r) = deny_venue_scoped(&session, "Gutschein catalog management") {
        return r;
    }
    let cid = session.active_company_id;
    match st.pool.write(|db| db.upsert_voucher_product(cid, &inp)) {
        Ok(p) => (StatusCode::OK, Json(json!({ "ok": true, "product": p }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub(super) struct RedeemSplitBody {
    code: String,
    #[serde(default)]
    food_7_minor: u64,
    #[serde(default)]
    drink_19_minor: u64,
    #[serde(default)]
    venue_name: String,
}

pub(super) async fn api_gutschein_redeem_split(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(b): Json<RedeemSplitBody>,
) -> impl IntoResponse {
    if let Err(r) = enforce_cedar(&session, Action::RingPos, false) { return r; }
    if let Err(r) = crate::web::auth::enforce_venue_access(&session, &b.venue_name) { return r; }
    let cid = session.active_company_id;
    let period = current_period_id();
    let total_minor = b.food_7_minor.saturating_add(b.drink_19_minor);
    if total_minor == 0 { return json_err(StatusCode::BAD_REQUEST, "food_7_minor + drink_19_minor must be > 0"); }
    // Coalesce voucher pre-check + Kleinunternehmer + DeProd BSI TSE register lookup into ONE atomic read lock.
    let (is_sp_voucher, is_ku, de_prod_reg) = match st.pool.read(|db| {
        let code_u = b.code.trim().to_ascii_uppercase();
        let Some(v) = db.list_gift_vouchers(cid)?.into_iter().find(|v| v.code == code_u) else {
            return Err(statera_store::db::StoreError::NotFound(format!("gift voucher {code_u}")));
        };
        if v.balance_minor < total_minor {
            return Err(statera_store::db::StoreError::Conflict(format!("Voucher {code_u} insufficient balance ({} < {total_minor} minor)", v.balance_minor)));
        }
        let sp = v.voucher_kind == "single_purpose";
        if sp && v.vat_rate_bps == 1900 && b.food_7_minor > 0 {
            return Err(statera_store::db::StoreError::Conflict("19% Einzweckgutschein (§ 3 Abs. 14 UStG) can only redeem 19% items".to_owned()));
        }
        if sp && v.vat_rate_bps == 700 && b.drink_19_minor > 0 {
            return Err(statera_store::db::StoreError::Conflict("7% Einzweckgutschein (§ 3 Abs. 14 UStG) can only redeem 7% items".to_owned()));
        }
        let ku = !sp && db.check_kleinunternehmer_for_sale(cid, total_minor)?;
        let raw_reg = if st.fiscal_mode == statera_store::slice9::FiscalMode::DeProd {
            use statera_store::tse::TseAdapterKind;
            let regs = db.list_fiscal_registers(cid)?;
            let is_bsi = |r: &statera_store::tse::FiscalRegisterRow| {
                r.active && matches!(r.adapter_kind, TseAdapterKind::FiskalyCloudV2 | TseAdapterKind::SwissbitUsbLocal)
            };
            let vn = b.venue_name.trim();
            let cand = if vn.is_empty() { regs.iter().find(|r| is_bsi(r)) } else {
                regs.iter().find(|r| is_bsi(r) && r.venue_name.eq_ignore_ascii_case(vn))
                    .or_else(|| regs.iter().find(|r| is_bsi(r) && r.venue_name.trim().is_empty()))
            };
            match cand { Some(c) => db.get_fiscal_register_raw(cid, c.id)?, None => None }
        } else { None };
        Ok((sp, ku, raw_reg))
    }) {
        Ok(v) => v,
        Err(e) => return store_err_response(&e),
    };
    let mut de_prod_stamp: Option<statera_core::pos::TseStamp> = None;
    let mut signed_reg: Option<statera_store::tse::FiscalRegisterRow> = None;
    if st.fiscal_mode == statera_store::slice9::FiscalMode::DeProd {
        use statera_store::tse::TseAdapterKind;
        let Some(raw_reg) = de_prod_reg else {
            return json_err(StatusCode::FORBIDDEN, "German KassenSichV de_prod requires an active certified BSI TSE register for POS voucher redemption");
        };
        let (v19, v7, v0) = if is_ku || is_sp_voucher { (0, 0, total_minor) } else { (b.drink_19_minor, b.food_7_minor, 0) };
        let sign_req = crate::tse_live::TseSignRequest {
            process_type: "Kassenbeleg-V1".to_owned(),
            process_data: format!("Beleg^{}.{:02}_{}.{:02}_0.00_0.00_{}.{:02}^Unbar:{}.{:02}", v19 / 100, v19 % 100, v7 / 100, v7 % 100, v0 / 100, v0 % 100, total_minor / 100, total_minor % 100),
            gross_minor: total_minor, vat19_minor: v19, vat7_minor: v7, vat0_minor: v0,
            payment_type: "NON_CASH".to_owned(), payment_legs: Vec::new(),
        };
        let tse_tx = match crate::tse_live::sign_pos_transaction_live(&raw_reg, st.fiscal_mode, st.mock_bank_loopback_port, &sign_req).await {
            Ok(tx) => tx,
            Err((code, msg)) => return json_err(code, msg),
        };
        let stamp = statera_core::pos::TseStamp {
            provider: if tse_tx.adapter_kind == TseAdapterKind::SwissbitUsbLocal { statera_core::pos::TseProviderKind::SwissbitLocal } else { statera_core::pos::TseProviderKind::FiskalyCloudV2 },
            tse_serial: tse_tx.serial_number.clone(), transaction_number: tse_tx.tx_number,
            signature_counter: tse_tx.signature_counter, signature_value: tse_tx.signature_b64.clone(), certified_bsi: tse_tx.certified_bsi,
        };
        if let Err(e) = st.pool.write(|db| db.record_tse_transaction_with_mode(cid, &tse_tx, st.fiscal_mode)) {
            crate::v2_api::pos_sign::send_tse_abort_live(&st, cid, "gutschein redeem", &stamp, &raw_reg).await;
            return store_err_response(&e);
        }
        de_prod_stamp = Some(stamp);
        signed_reg = Some(raw_reg);
    }
    let stamp_clone = de_prod_stamp.clone();
    match st.pool.write(|db| {
        db.run_atomic_tx("gutschein_redeem_split", |txdb| {
            let code_u = b.code.trim().to_ascii_uppercase();
            let sp_now = txdb.list_gift_vouchers(cid)?.into_iter().find(|v| v.code == code_u).is_some_and(|v| v.voucher_kind == "single_purpose");
            let ku_now = !sp_now && txdb.check_kleinunternehmer_for_sale(cid, total_minor)?;
            let res = txdb.redeem_gift_voucher_split(cid, period, &b.code, b.food_7_minor, b.drink_19_minor, &b.venue_name)?;
            if !matches!(res.outcome, statera_core::hospitality::VoucherRedeemOutcome::Redeemed { .. }) {
                return Err(statera_store::db::StoreError::Conflict(format!("Voucher {} redemption rejected: {:?}", res.code, res.outcome)));
            }
            if let Some(ref stmp) = stamp_clone {
                let exp_vat = if ku_now || sp_now { (0, 0, total_minor) } else { (b.drink_19_minor, b.food_7_minor, 0) };
                let tok = txdb.verify_and_consume_certified_tse_stamp(cid, stmp, total_minor, Some(exp_vat), Some(&b.venue_name))?;
                let open_sid = match txdb.list_pos_sessions(cid)?.into_iter().find(|s| s.state == statera_core::pos::SessionState::Opened) {
                    Some(s) => s.id,
                    None => txdb.open_pos_session(cid, 0)?.id,
                };
                let pv = if ku_now || sp_now { 0 } else if b.drink_19_minor >= b.food_7_minor { 1900 } else { 700 };
                let rkey = format!("gutschein-redeem-split-{cid}-{}-{}", b.code.trim(), stmp.signature_counter);
                txdb.record_pos_voucher_receipt_verified(open_sid, &rkey, pv, total_minor, stmp, Some(&tok))?;
            }
            Ok(res)
        })
    }) {
        Ok(res) => {
            st.emit_for_venue(cid, &b.venue_name, "pos", "Redeemed Gutschein voucher");
            (StatusCode::OK, Json(json!({ "ok": true, "result": res }))).into_response()
        }
        Err(e) => {
            if let (Some(stmp), Some(reg)) = (de_prod_stamp, signed_reg) {
                crate::v2_api::pos_sign::send_tse_abort_live(&st, cid, "gutschein redeem", &stmp, &reg).await;
            }
            store_err_response(&e)
        }
    }
}

#[derive(Debug, Deserialize)]
pub(super) struct CaptureNoShowBody {
    capture_minor: u64, #[serde(default)] confirmed_psp_charge_id: String, #[serde(default)] manual_cash_settled: bool,
}

pub(super) async fn api_capture_no_show_guarantee(
    State(st): State<AppState>, AuthCtx(session): AuthCtx, AxumPath(res_id): AxumPath<u64>, Json(b): Json<CaptureNoShowBody>,
) -> impl IntoResponse {
    if !matches!(session.role, Role::Owner | Role::Manager) {
        return json_err(StatusCode::FORBIDDEN, "Capturing no-show guarantee requires Owner or Manager role");
    }
    if let Err(r) = enforce_cedar(&session, Action::MutateLedger, false) { return r; }
    let cid = session.active_company_id;
    let res_venue = match st.pool.read(|db| Ok(db.list_dining_reservations(cid, None, None)?.into_iter().find(|r| r.id == res_id).map(|r| r.venue_name))) {
        Ok(Some(v)) => v, Ok(None) => return json_err(StatusCode::NOT_FOUND, format!("reservation #{res_id} not found")), Err(e) => return store_err_response(&e),
    };
    if let Err(r) = crate::web::auth::enforce_venue_access(&session, &res_venue) { return r; }
    let psp_ref = b.confirmed_psp_charge_id.trim();
    let psp_opt = (!psp_ref.is_empty()).then_some(psp_ref);
    let require_prod = st.fiscal_mode == statera_store::slice9::FiscalMode::DeProd;
    let mut cash_tse_ctx: Option<(statera_core::pos::TseStamp, statera_store::tse::FiscalRegisterRow)> = None;
    if require_prod && b.manual_cash_settled && psp_opt.is_none() && b.capture_minor > 0 {
        let req = crate::tse_live::TseSignRequest {
            process_type: "Kassenbeleg-V1".to_owned(), process_data: String::new(),
            gross_minor: b.capture_minor, vat19_minor: 0, vat7_minor: 0, vat0_minor: b.capture_minor,
            payment_type: "CASH".to_owned(), payment_legs: vec![crate::tse_live::TsePaymentLeg { payment_type: "CASH".to_owned(), amount_minor: b.capture_minor }],
        };
        match crate::v3_api::pos_sign::sign_venue_tse_or_err(&st, cid, &res_venue, &req, "German KassenSichV de_prod requires an active certified BSI TSE register for cash no-show fee capture").await {
            Ok(ctx) => cash_tse_ctx = Some(ctx),
            Err(resp) => return resp,
        }
    }
    let stmp_ref = cash_tse_ctx.as_ref().map(|(s, _)| s.clone());
    match st.pool.write(|db| {
        if !session.allowed_venues.is_empty() {
            let cur_v = db
                .list_dining_reservations(cid, None, None)?
                .into_iter()
                .find(|r| r.id == res_id)
                .map(|r| r.venue_name)
                .ok_or_else(|| statera_store::db::StoreError::NotFound(format!("reservation #{res_id}")))?;
            crate::web::auth::check_venue_store(&session, &cur_v)?;
        }
        db.capture_no_show_guarantee_atomic(cid, res_id, b.capture_minor, psp_opt, b.manual_cash_settled, require_prod, stmp_ref.as_ref())
    }) {
        Ok((NoShowCaptureDecision::CaptureAllowed, g, live_charged, linked_existing)) => {
            st.emit_for_venue(cid, &res_venue, "pos", &format!("Recorded no-show fee on reservation #{res_id} (psp_charged_live={live_charged})"));
            (StatusCode::OK, Json(json!({ "ok": true, "psp_charged_live": live_charged, "linked_existing_psp_move": linked_existing, "decision": NoShowCaptureDecision::CaptureAllowed, "guarantee": g }))).into_response()
        }
        other => {
            if let Some((ref stmp, ref reg)) = cash_tse_ctx {
                crate::v2_api::pos_sign::send_tse_abort_live(&st, cid, &format!("noshow #{res_id}"), stmp, reg).await;
            }
            match other {
                Ok((dec, g, _, _)) => (StatusCode::CONFLICT, Json(json!({ "ok": false, "decision": dec, "guarantee": g, "error": format!("No-show capture denied: {dec:?}") }))).into_response(),
                Err(statera_store::db::StoreError::Conflict(msg)) if msg.contains("de_prod") => json_err(StatusCode::FAILED_DEPENDENCY, msg),
                Err(e) => store_err_response(&e),
            }
        }
    }
}

#[derive(Debug, Deserialize)]
pub(super) struct GuaranteeCheckoutBody {
    #[serde(default)]
    preferred_provider: Option<String>,
    #[serde(default)]
    free_cancel_hours: Option<u64>,
}

/// Create a live Stripe `SetupIntent` (`CheckoutMode::CardGuaranteeSetup`) or Mollie mandate checkout
/// session for a reservation requiring a no-show card guarantee.
pub(super) async fn api_create_reservation_guarantee_checkout(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    headers: HeaderMap,
    AxumPath(res_id): AxumPath<u64>,
    Json(b): Json<GuaranteeCheckoutBody>,
) -> impl IntoResponse {
    if !matches!(session.role, Role::Owner | Role::Manager | Role::HostDesk) {
        return json_err(StatusCode::FORBIDDEN, "Creating card-guarantee checkout requires Owner, Manager, or HostDesk role");
    }
    let cid = session.active_company_id;
    let prep = st.pool.read(|db| {
        let res = db
            .list_dining_reservations(cid, None, None)?
            .into_iter()
            .find(|r| r.id == res_id)
            .ok_or_else(|| statera_store::db::StoreError::NotFound(format!("reservation #{res_id}")))?;
        let creds = select_psp_credentials(db, cid, b.preferred_provider.as_deref())?;
        Ok((res, creds))
    });
    let (res, creds) = match prep {
        Ok(v) => v,
        Err(e) => return store_err_response(&e),
    };
    if let Err(r) = crate::web::auth::enforce_venue_access(&session, &res.venue_name) {
        return r;
    }
    let amount_minor = res.deposit_minor.max(1);
    let origin = match origin_from_headers(&st, &headers) {
        Ok(o) => o,
        Err(r) => return r,
    };
    let ref_s = res.id.to_string();
    let title = format!("No-Show Card Guarantee — {} ({} {})", res.guest_name, res.res_date, res.start_time);
    let success_url = format!("{origin}/booking/{}?guarantee=ok", res.manage_token);
    let cancel_url = format!("{origin}/booking/{}?guarantee=cancel", res.manage_token);
    let webhook_url = format!("{origin}/webhooks/mollie");
    let creds_ref = creds.as_ref().map(|(p, k)| (p.as_str(), k.as_str()));
    let co = match create_outbound_checkout(
        creds_ref,
        st.fiscal_mode,
        &OutboundCheckoutRequest {
            company_id: cid,
            reference: &ref_s,
            metadata_kind: "reservation_guarantee",
            title: &title,
            amount_minor,
            customer_email: &res.guest_email,
            success_url: &success_url,
            cancel_url: &cancel_url,
            webhook_url: &webhook_url,
            mode: CheckoutMode::CardGuaranteeSetup,
        },
    )
    .await
    {
        Ok(v) => v,
        Err(msg) => return json_err(StatusCode::FAILED_DEPENDENCY, msg),
    };
    let hours = b.free_cancel_hours.unwrap_or(2).max(1);
    match st.pool.write(|db| {
        if !session.allowed_venues.is_empty() {
            let cur_v = db.list_dining_reservations(cid, None, None)?.into_iter().find(|r| r.id == res.id).map(|r| r.venue_name)
                .ok_or_else(|| statera_store::db::StoreError::NotFound(format!("reservation #{}", res.id)))?;
            crate::web::auth::check_venue_store(&session, &cur_v)?;
        }
        db.upsert_reservation_guarantee(cid, res.id, &co.provider, &co.session_id, &co.checkout_url, amount_minor, hours)
    }) {
        Ok(g) => (StatusCode::OK, Json(json!({ "ok": true, "checkout": co, "guarantee": g }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

pub(super) async fn api_run_reservation_lifecycle_sweep(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
) -> impl IntoResponse {
    if !matches!(session.role, Role::Owner | Role::Manager | Role::HostDesk) {
        return json_err(StatusCode::FORBIDDEN, "Reservation lifecycle sweep requires Owner, Manager, or HostDesk role");
    }
    if let Err(r) = deny_venue_scoped(&session, "company reservation lifecycle sweep") {
        return r;
    }
    let cid = session.active_company_id;
    match st.pool.write(|db| db.run_reservation_lifecycle_sweep(cid)) {
        Ok(summary) => (StatusCode::OK, Json(json!({ "ok": true, "summary": summary }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}
