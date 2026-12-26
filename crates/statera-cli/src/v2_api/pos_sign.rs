//! v2 Restaurant POS (`FiscalMode` `D3`), Gift Vouchers, Menu & E-Sign portal handlers.

use axum::Json;
use axum::extract::{Path as AxumPath, State};
use axum::http::StatusCode;
use axum::response::IntoResponse;
use serde::Deserialize;
use serde_json::json;
use statera_core::banking::Action;
use statera_core::hospitality::DiningMode;
use statera_core::pos::{PaymentMethod, TseStamp};
use statera_store::slice2::current_period_id;
use statera_store::slice8::NewMenuItem;
use statera_store::slice9::PosCheckItem;

use crate::v2_api::vault_dir_for_db;
use crate::web::AppState;
use crate::web::auth::{AuthCtx, deny_venue_scoped, enforce_cedar, enforce_module_enabled, enforce_venue_access, json_err, store_err_response};

#[derive(Debug, Deserialize)]
pub struct TableCheckBody { #[serde(default = "default_two")] pub guest_count: u64, #[serde(default)] pub note: String, pub items: Vec<PosCheckItem> }

fn default_two() -> u64 { 2 }

pub async fn api_v2_save_table_check(
    State(st): State<AppState>, AuthCtx(session): AuthCtx, AxumPath(id): AxumPath<u64>, Json(b): Json<TableCheckBody>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::TakeOrder, false) { return resp; }
    let cid = session.active_company_id;
    if let Err(resp) = enforce_module_enabled(&st, cid, "hospitality-pos") { return resp; }
    match st.pool.write(|db| {
        let table_venue = db.list_pos_tables(cid)?.into_iter().find(|x| x.id == id).map(|x| x.venue_name);
        if !session.allowed_venues.is_empty() {
            let vn = table_venue.as_deref().ok_or_else(|| statera_store::db::StoreError::NotFound(format!("POS table #{id}")))?;
            crate::web::auth::check_venue_store(&session, vn)?;
        }
        db.save_pos_table_check(cid, id, b.guest_count, &b.note, &b.items)?;
        Ok(table_venue)
    }) {
        Ok(table_venue) => {
            let msg = format!("Updated table #{id} ({} guests)", b.guest_count);
            if let Some(vn) = table_venue.as_deref() { st.emit_for_venue(cid, vn, "pos", &msg); } else { st.emit_for(cid, "pos", &msg); }
            (StatusCode::OK, Json(json!({ "ok": true }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub struct TableCheckoutBody {
    #[serde(default = "default_card")] pub method: String, #[serde(default)] pub tip_minor: u64,
    #[serde(default)] pub voucher_code: Option<String>, #[serde(default)] pub certified_tse: Option<TseStamp>,
    #[serde(default)] pub partial_amount_minor: Option<u64>, #[serde(default)] pub split_label: Option<String>,
}

fn default_card() -> String { "card".to_owned() }

pub(crate) async fn auto_sign_de_prod_tse(
    st: &AppState,
    cid: u64,
    table_venue: Option<&str>,
    items: &[statera_store::slice9::PosCheckItem],
    tip_minor: u64,
    voucher_code: Option<&str>,
    method: PaymentMethod,
) -> Result<Option<(TseStamp, statera_store::tse::FiscalRegisterRow)>, axum::response::Response> {
    if st.fiscal_mode != statera_store::slice9::FiscalMode::DeProd {
        return Ok(None);
    }
    let reg = match st.pool.read(|db| {
        let regs = db.list_fiscal_registers(cid)?;
        let is_bsi = |r: &statera_store::tse::FiscalRegisterRow| {
            r.active && matches!(r.adapter_kind, statera_store::tse::TseAdapterKind::FiskalyCloudV2 | statera_store::tse::TseAdapterKind::SwissbitUsbLocal)
        };
        // § 146a AO per-register isolation: never fall back to a different venue's physical Kasse.
        let candidate = match table_venue.map(str::trim).filter(|v| !v.is_empty()) {
            Some(v) => regs.iter().find(|r| is_bsi(r) && r.venue_name.eq_ignore_ascii_case(v))
                .or_else(|| regs.iter().find(|r| is_bsi(r) && r.venue_name.trim().is_empty())),
            None => regs.iter().find(|r| is_bsi(r)),
        };
        match candidate {
            Some(c) => db.get_fiscal_register_raw(cid, c.id),
            None => Ok(None),
        }
    }) {
        Ok(Some(r)) => r,
        Ok(None) => return Ok(None),
        Err(e) => return Err(store_err_response(&e)),
    };
    let raw_pfand_total: u64 = items.iter()
        .filter(|it| statera_core::hospitality::is_pfand_deposit_text(&it.name))
        .fold(0_u64, |acc, it| acc.saturating_add(it.unit_minor.saturating_mul(it.qty)));
    let raw_food_total: u64 = items.iter()
        .fold(0_u64, |acc, it| acc.saturating_add(it.unit_minor.saturating_mul(it.qty)))
        .saturating_sub(raw_pfand_total);
    let is_ku = match st.pool.read(|db| db.check_kleinunternehmer_for_sale(cid, raw_food_total)) {
        Ok(v) => v,
        Err(e) => return Err(store_err_response(&e)),
    };
    let (mut v19, mut v7, mut v0_food) = (0_u64, 0_u64, 0_u64);
    for it in items {
        let g = it.unit_minor.saturating_mul(it.qty);
        if statera_core::hospitality::is_pfand_deposit_text(&it.name) || is_ku {
            v0_food = v0_food.saturating_add(g);
        } else {
            match it.vat_bps {
                700 => v7 = v7.saturating_add(g),
                0 => v0_food = v0_food.saturating_add(g),
                1900 => v19 = v19.saturating_add(g),
                other => return Err(json_err(StatusCode::UNPROCESSABLE_ENTITY, format!("Unsupported German VAT rate {other} bps on item '{}' (allowed: 0, 700, 1900)", it.name))),
            }
        }
    }
    let food_total = v19.saturating_add(v7).saturating_add(v0_food);
    let gross_before_voucher = food_total.saturating_add(tip_minor);
    if gross_before_voucher == 0 {
        return Ok(None);
    }
    // Validate voucher BEFORE signing live BSI TSE so invalid/exhausted codes never burn a TSE stamp.
    let mut voucher_redeem = 0_u64;
    let mut sp_voucher_vat_bps = 0_u64;
    if let Some(code) = voucher_code.map(str::trim).filter(|s| !s.is_empty()) {
        let vs = match st.pool.read(|db| db.list_gift_vouchers(cid)) {
            Ok(v) => v,
            Err(e) => return Err(store_err_response(&e)),
        };
        let Some(v) = vs.into_iter().find(|x| x.code.eq_ignore_ascii_case(code) && x.balance_minor > 0) else {
            return Err(json_err(StatusCode::UNPROCESSABLE_ENTITY, format!("gift voucher '{code}' not found or has zero balance")));
        };
        if v.voucher_kind == "single_purpose" && v.vat_rate_bps > 0 {
            let matching_bucket = match v.vat_rate_bps { 1900 => v19, 700 => v7, _ => 0 };
            if matching_bucket == 0 {
                return Err(json_err(StatusCode::UNPROCESSABLE_ENTITY, format!("Einzweckgutschein ({}% USt) requires matching {}% items on the check", v.vat_rate_bps / 100, v.vat_rate_bps / 100)));
            }
            voucher_redeem = matching_bucket.min(v.balance_minor);
            sp_voucher_vat_bps = v.vat_rate_bps;
        } else {
            voucher_redeem = gross_before_voucher.min(v.balance_minor);
        }
    }
    // § 3 Abs. 14 UStG: Einzweckgutschein VAT was already taxed at issuance — shift ONLY the matching SP VAT bucket to vat0 in TSE!
    if sp_voucher_vat_bps == 1900 && voucher_redeem > 0 {
        let shift = voucher_redeem.min(v19);
        v19 = v19.saturating_sub(shift);
        v0_food = v0_food.saturating_add(shift);
    } else if sp_voucher_vat_bps == 700 && voucher_redeem > 0 {
        let shift = voucher_redeem.min(v7);
        v7 = v7.saturating_sub(shift);
        v0_food = v0_food.saturating_add(shift);
    }
    let payable = gross_before_voucher.saturating_sub(voucher_redeem);
    let pay_type = if payable > 0 && method == PaymentMethod::Cash { "CASH" } else { "NON_CASH" };
    let mut payment_legs = Vec::new();
    if payable > 0 {
        payment_legs.push(crate::tse_live::TsePaymentLeg { payment_type: if method == PaymentMethod::Cash { "CASH" } else { "NON_CASH" }.to_owned(), amount_minor: payable });
    }
    if voucher_redeem > 0 {
        if let Some(nc) = payment_legs.iter_mut().find(|l| l.payment_type == "NON_CASH") {
            nc.amount_minor = nc.amount_minor.saturating_add(voucher_redeem);
        } else {
            payment_legs.push(crate::tse_live::TsePaymentLeg { payment_type: "NON_CASH".to_owned(), amount_minor: voucher_redeem });
        }
    }
    let req = crate::tse_live::TseSignRequest {
        process_type: "Kassenbeleg-V1".to_owned(), process_data: String::new(),
        gross_minor: gross_before_voucher, vat19_minor: v19, vat7_minor: v7, vat0_minor: v0_food.saturating_add(tip_minor),
        payment_type: pay_type.to_owned(), payment_legs,
    };
    let signed = match crate::tse_live::sign_pos_transaction_live(&reg, st.fiscal_mode, st.mock_bank_loopback_port, &req).await {
        Ok(tx) => tx,
        Err((code, msg)) => return Err(json_err(code, msg)),
    };
    match st.pool.write(|db| db.record_tse_transaction_with_mode(cid, &signed, st.fiscal_mode)) {
        Ok(row) => Ok(Some((row.to_stamp(), reg))),
        Err(e) => Err(store_err_response(&e)),
    }
}

fn parse_tse_payment_legs(process_data: &str) -> Vec<crate::tse_live::TsePaymentLeg> {
    let mut legs = Vec::new();
    let Some(pay_part) = process_data.rsplit('^').next() else { return legs; };
    for seg in pay_part.split('_') {
        let (pt, raw) = if let Some(v) = seg.strip_prefix("Bar:") { ("CASH", v) }
            else if let Some(v) = seg.strip_prefix("Unbar:") { ("NON_CASH", v) }
            else { continue; };
        if let Some(m) = statera_store::german::parse_decimal_minor(raw.trim().trim_start_matches('-')) && m > 0 {
            legs.push(crate::tse_live::TsePaymentLeg { payment_type: pt.to_owned(), amount_minor: m });
        }
    }
    legs
}

pub(crate) async fn send_tse_abort_live(
    st: &AppState, cid: u64, ctx_label: &str, stmp: &TseStamp, reg: &statera_store::tse::FiscalRegisterRow,
) {
    let orig_tx = match st.pool.write(|db| db.mark_tse_tx_aborted(cid, stmp)) {
        Ok(v) => v,
        Err(ae) => {
            eprintln!("[statera][TSE_ABORT_ALERT] failed to mark TSE tx aborted ({ctx_label}, cid={cid}, ctr={}): {ae}", stmp.signature_counter);
            None
        }
    };
    let (cancel_pt, cancel_req) = match orig_tx {
        Some((ref pt, gross, v19, v7, v0, ref pd)) if (pt == "Kassenbeleg-V1" || pt == "AVBelegstorno") && gross > 0 => {
            let legs = parse_tse_payment_legs(pd);
            let pay_type = if legs.len() == 1 { legs[0].payment_type.clone() } else if pd.contains("Bar:") && !pd.contains("Unbar:") { "CASH".to_owned() } else { "NON_CASH".to_owned() };
            // Counter-sign opposite sign so BSI TSE & DSFinV-K net turnover returns to 0.00 cleanly.
            let counter_pt = if pt == "AVBelegstorno" { "Kassenbeleg-V1" } else { "AVBelegstorno" };
            (counter_pt, crate::tse_live::TseSignRequest {
                process_type: counter_pt.to_owned(), process_data: String::new(),
                gross_minor: gross, vat19_minor: v19, vat7_minor: v7, vat0_minor: v0, payment_type: pay_type, payment_legs: legs,
            })
        }
        _ => ("AVBelegabbruch", crate::tse_live::TseSignRequest {
            process_type: "AVBelegabbruch".to_owned(), process_data: "AVBelegabbruch^0.00_0.00_0.00_0.00_0.00^Unbar:0.00".to_owned(),
            gross_minor: 0, vat19_minor: 0, vat7_minor: 0, vat0_minor: 0, payment_type: "NON_CASH".to_owned(), payment_legs: Vec::new(),
        }),
    };
    match crate::tse_live::sign_pos_transaction_live(reg, st.fiscal_mode, st.mock_bank_loopback_port, &cancel_req).await {
        Ok(mut cancel_tx) => {
            cancel_pt.clone_into(&mut cancel_tx.process_type);
            let res = st.pool.write(|db| {
                db.run_atomic_tx("tse_abort_compensate", |tx| {
                    let row = tx.record_tse_transaction_with_mode(cid, &cancel_tx, st.fiscal_mode)?;
                    if row.certified_bsi {
                        let c_stamp = TseStamp { provider: statera_core::pos::TseProviderKind::FiskalyCloudV2, tse_serial: row.serial_number, transaction_number: row.tx_number, signature_counter: row.signature_counter, signature_value: row.signature_b64, certified_bsi: true };
                        tx.mark_tse_stamp_consumed(cid, &c_stamp)?;
                    }
                    Ok(())
                })
            });
            if let Err(re) = res {
                eprintln!("[statera][TSE_ABORT_ALERT] failed to persist/consume {cancel_pt} ({ctx_label}, cid={cid}): {re}");
                st.emit_for_venue(cid, &reg.venue_name, "tse_alert", &format!("TSE {cancel_pt} persistence failed ({ctx_label}): {re}"));
            }
        }
        Err((_, se)) => {
            eprintln!("[statera][TSE_ABORT_ALERT] {cancel_pt} signing failed ({ctx_label}, cid={cid}): {se}");
            st.emit_for_venue(cid, &reg.venue_name, "tse_alert", &format!("TSE {cancel_pt} signing failed ({ctx_label}; manual Kassennachschau note required): {se}"));
        }
    }
}

pub async fn api_v2_checkout_table(
    State(st): State<AppState>, AuthCtx(session): AuthCtx, AxumPath(id): AxumPath<u64>, Json(b): Json<TableCheckoutBody>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::RingPos, false) { return resp; }
    let cid = session.active_company_id;
    if let Err(resp) = enforce_module_enabled(&st, cid, "hospitality-pos") { return resp; }
    let table_opt = match st.pool.read(|db| db.list_pos_tables(cid)) {
        Ok(tbls) => tbls.into_iter().find(|x| x.id == id),
        Err(e) => return store_err_response(&e),
    };
    let table_venue = table_opt.as_ref().map(|x| x.venue_name.clone());
    if !session.allowed_venues.is_empty() {
        let Some(ref vn) = table_venue else { return StatusCode::NOT_FOUND.into_response(); };
        if let Err(resp) = enforce_venue_access(&session, vn) { return resp; }
    }
    let method = if b.method.eq_ignore_ascii_case("cash") { PaymentMethod::Cash } else { PaymentMethod::Card };
    if let Some(partial_amt) = b.partial_amount_minor {
        if b.voucher_code.as_deref().is_some_and(|v| !v.trim().is_empty()) {
            return json_err(StatusCode::BAD_REQUEST, "Gift vouchers cannot be combined with equal-split partial checkout; clear voucher code or use full/item checkout");
        }
        return crate::v3_api::pos_partial_api::run_partial_table_checkout(&st, &session, id, table_opt.as_ref(), partial_amt, b.split_label.as_deref(), method, b.tip_minor, b.certified_tse).await;
    }
    let expected_items_hash = table_opt.as_ref().and_then(|t| serde_json::to_vec(&t.items).ok()).map(|v| statera_pqc::sha3_256_hex(&v));
    let auto_signed = b.certified_tse.is_none();
    let (tse_stamp, signed_reg) = match b.certified_tse {
        Some(stamp) => (Some(stamp), None),
        None => match table_opt.as_ref() {
            Some(tbl) => match auto_sign_de_prod_tse(
                &st, cid, Some(&tbl.venue_name), &tbl.items, b.tip_minor, b.voucher_code.as_deref(), method,
            ).await {
                Ok(Some((s, r))) => (Some(s), Some(r)),
                Ok(None) => (None, None),
                Err(resp) => return resp,
            },
            None => (None, None),
        },
    };
    let abort_ctx = if auto_signed { tse_stamp.clone().zip(signed_reg) } else { None };
    match st.pool.write(|db| {
        let cur_tbl = db.list_pos_tables(cid)?.into_iter().find(|x| x.id == id);
        if !session.allowed_venues.is_empty() {
            let t = cur_tbl.as_ref().ok_or_else(|| statera_store::db::StoreError::NotFound(format!("POS table #{id}")))?;
            crate::web::auth::check_venue_store(&session, &t.venue_name)?;
        }
        if let Some(ref exp_h) = expected_items_hash {
            let cur_h = cur_tbl.and_then(|t| serde_json::to_vec(&t.items).ok()).map(|v| statera_pqc::sha3_256_hex(&v));
            if cur_h.as_deref() != Some(exp_h.as_str()) {
                return Err(statera_store::db::StoreError::Conflict("POS table items changed concurrently while signing TSE; retry checkout".to_owned()));
            }
        }
        db.checkout_pos_table(cid, id, method, b.tip_minor, b.voucher_code.as_deref(), st.fiscal_mode, tse_stamp)
    }) {
        Ok(receipt) => {
            if let Some(vn) = table_venue.as_deref() {
                st.emit_for_venue(cid, vn, "pos", &format!("Checked out table #{id}"));
            } else {
                st.emit_for(cid, "pos", &format!("Checked out table #{id}"));
            }
            (StatusCode::OK, Json(json!({ "ok": true, "receipt": receipt }))).into_response()
        }
        Err(e) => {
            if let Some((ref stmp, ref reg)) = abort_ctx {
                send_tse_abort_live(&st, cid, &format!("table #{id}"), stmp, reg).await;
            }
            store_err_response(&e)
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct PosOpenBody { pub opening_cash_minor: u64 }

pub async fn api_v2_pos_open(State(st): State<AppState>, AuthCtx(session): AuthCtx, Json(b): Json<PosOpenBody>) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::MutateLedger, false) { return resp; }
    if let Err(resp) = deny_venue_scoped(&session, "company POS sessions") { return resp; }
    match st.pool.write(|db| db.open_pos_session(session.active_company_id, b.opening_cash_minor)) {
        Ok(s) => (StatusCode::OK, Json(json!({ "ok": true, "session": s }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

pub async fn api_v2_pos_close(State(st): State<AppState>, AuthCtx(session): AuthCtx, AxumPath(id): AxumPath<u64>) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::MutateLedger, false) { return resp; }
    if let Err(resp) = deny_venue_scoped(&session, "company POS Z-report close") { return resp; }
    let (cid, period) = (session.active_company_id, current_period_id());
    match st.pool.write(|db| {
        if !db.list_pos_sessions(cid)?.iter().any(|s| s.id == id) {
            return Err(statera_store::db::StoreError::NotFound(format!("POS session #{id}")));
        }
        db.close_pos_session(id, period)
    }) {
        Ok(r) => (StatusCode::OK, Json(json!({ "ok": true, "result": r }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub struct VoucherIssueBody { pub code: String, pub recipient_name: String, pub amount_minor: u64 }

pub async fn api_v2_issue_voucher(State(st): State<AppState>, AuthCtx(session): AuthCtx, Json(b): Json<VoucherIssueBody>) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::MutateLedger, false) { return resp; }
    if let Err(resp) = deny_venue_scoped(&session, "company gift voucher issuance") { return resp; }
    let (cid, period) = (session.active_company_id, current_period_id());
    if b.amount_minor == 0 || b.code.trim().is_empty() {
        return json_err(StatusCode::BAD_REQUEST, "code and positive amount_minor are required");
    }
    let mut voucher_abort: Option<(TseStamp, statera_store::tse::FiscalRegisterRow)> = None;
    if st.fiscal_mode == statera_store::slice9::FiscalMode::DeProd {
        use statera_store::tse::TseAdapterKind;
        let reg = match st.pool.read(|db| {
            let Some(cand) = db.list_fiscal_registers(cid)?.into_iter().find(|r| r.active && matches!(r.adapter_kind, TseAdapterKind::FiskalyCloudV2 | TseAdapterKind::SwissbitUsbLocal)) else {
                return Ok(None);
            };
            db.get_fiscal_register_raw(cid, cand.id)
        }) {
            Ok(Some(r)) => r,
            Ok(None) => return json_err(StatusCode::FORBIDDEN, "German KassenSichV de_prod requires an active certified BSI TSE register for cash POS voucher issuance"),
            Err(e) => return store_err_response(&e),
        };
        let req = crate::tse_live::TseSignRequest {
            process_type: "Kassenbeleg-V1".to_owned(),
            process_data: format!("Beleg^0.00_0.00_0.00_0.00_{}.{:02}^Bar:{}.{:02}", b.amount_minor / 100, b.amount_minor % 100, b.amount_minor / 100, b.amount_minor % 100),
            gross_minor: b.amount_minor, vat19_minor: 0, vat7_minor: 0, vat0_minor: b.amount_minor,
            payment_type: "CASH".to_owned(),
            payment_legs: vec![crate::tse_live::TsePaymentLeg { payment_type: "CASH".to_owned(), amount_minor: b.amount_minor }],
        };
        let tse_tx = match crate::tse_live::sign_pos_transaction_live(&reg, st.fiscal_mode, st.mock_bank_loopback_port, &req).await {
            Ok(tx) => tx,
            Err((code, msg)) => return json_err(code, msg),
        };
        let stamp = match st.pool.write(|db| db.record_tse_transaction_with_mode(cid, &tse_tx, st.fiscal_mode)) {
            Ok(row) => row.to_stamp(),
            Err(e) => return store_err_response(&e),
        };
        voucher_abort = Some((stamp, reg));
    }
    match st.pool.write(|db| {
        db.run_atomic_tx("issue_voucher_tse", |tx_db| {
            let v = tx_db.issue_gift_voucher(cid, period, b.code.trim(), b.recipient_name.trim(), b.amount_minor)?;
            if let Some((ref stmp, _)) = voucher_abort { tx_db.mark_tse_stamp_consumed(cid, stmp)?; }
            Ok(v)
        })
    }) {
        Ok(v) => (StatusCode::OK, Json(json!({ "ok": true, "voucher": v }))).into_response(),
        Err(e) => {
            if let Some((ref stmp, ref reg)) = voucher_abort {
                send_tse_abort_live(&st, cid, "voucher issue", stmp, reg).await;
            }
            store_err_response(&e)
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct MenuAddBody {
    pub venue_name: String, pub category: String, pub name: String, pub price_minor: u64,
    #[serde(default = "default_dine_in")] pub dining_mode: String,
    #[serde(default)] pub allergens: String,
}

fn default_dine_in() -> String { "dine_in".to_owned() }

pub async fn api_v2_add_menu_item(State(st): State<AppState>, AuthCtx(session): AuthCtx, Json(b): Json<MenuAddBody>) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::MutateLedger, false) { return resp; }
    if let Err(resp) = enforce_venue_access(&session, &b.venue_name) { return resp; }
    let cid = session.active_company_id;
    if let Err(resp) = enforce_module_enabled(&st, cid, "hospitality-pos") { return resp; }
    let mode = DiningMode::parse(&b.dining_mode);
    match st.pool.write(|db| db.add_menu_item(cid, &NewMenuItem { venue_name: b.venue_name, category: b.category, name: b.name, price_minor: b.price_minor, dining_mode: mode, allergens: b.allergens })) {
        Ok(m) => (StatusCode::OK, Json(json!({ "ok": true, "item": m }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub struct SignCreateBody {
    pub template_id: u64, pub title: String, pub signer_name: String, pub signer_email: String,
    #[serde(default)] pub opportunity_id: Option<u64>,
}

pub async fn api_v2_create_sign_request(State(st): State<AppState>, AuthCtx(session): AuthCtx, Json(b): Json<SignCreateBody>) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::EditCrm, false) { return resp; }
    if let Err(resp) = deny_venue_scoped(&session, "company e-signature requests") { return resp; }
    let cid = session.active_company_id;
    match st.pool.write(|db| db.create_sign_request(cid, b.template_id, b.title.trim(), b.signer_name.trim(), b.signer_email.trim(), b.opportunity_id)) {
        Ok(req) => (StatusCode::OK, Json(json!({ "ok": true, "request": req }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

pub async fn api_v2_public_sign_get(State(st): State<AppState>, AxumPath(token): AxumPath<String>) -> impl IntoResponse {
    match st.pool.read(|db| {
        let Some((req, tmpl)) = db.get_sign_request_by_token(&token)? else { return Ok(None); };
        if !db.is_module_enabled(req.company_id, "inbox-crm")? {
            return Err(statera_store::db::StoreError::Forbidden("E-Signature module ('inbox-crm') is disabled for this workspace".to_owned()));
        }
        let sig_img = db.get_sign_countersign_image(req.id)?;
        Ok(Some((req, tmpl, sig_img)))
    }) {
        Ok(Some((req, tmpl, sig_img))) => (StatusCode::OK, Json(json!({ "ok": true, "company_id": req.company_id, "request": req, "template": tmpl, "signature_image_b64": sig_img }))).into_response(),
        Ok(None) => json_err(StatusCode::NOT_FOUND, "Signing link not found"),
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub struct SignCompleteBody { pub signer_name: String, pub signature_text: String, #[serde(default)] pub signature_image_b64: String }

pub async fn api_v2_public_sign_complete(
    State(st): State<AppState>,
    AxumPath(token): AxumPath<String>,
    Json(b): Json<SignCompleteBody>,
) -> impl IntoResponse {
    let signer_clean = b.signer_name.trim();
    let sig_clean = b.signature_text.trim();
    if signer_clean.is_empty() || sig_clean.is_empty() { return json_err(StatusCode::BAD_REQUEST, "signer_name and signature_text are required"); }
    let img_clean = b.signature_image_b64.trim();
    if !img_clean.is_empty() {
        let Some(b64_part) = img_clean.strip_prefix("data:image/png;base64,") else {
            return json_err(StatusCode::BAD_REQUEST, "signature_image_b64 must be a data:image/png;base64,... image");
        };
        let decoded = if b64_part.len() > 350_000 { None } else { base64::Engine::decode(&base64::engine::general_purpose::STANDARD, b64_part).ok() };
        if !decoded.is_some_and(|d| d.len() >= 24 && d.len() <= 256 * 1024 && d.starts_with(b"\x89PNG\r\n\x1a\n")) {
            return json_err(StatusCode::BAD_REQUEST, "signature_image_b64 must be a valid PNG image <= 256 KiB");
        }
    }
    let vault_root = vault_dir_for_db(&st.db_path);
    match st.pool.write(|db| {
        let (req, newly_signed) = db.run_atomic_tx("public_sign_complete", |db| {
            if let Some((existing, _)) = db.get_sign_request_by_token(&token)? {
                if !db.is_module_enabled(existing.company_id, "inbox-crm")? {
                    return Err(statera_store::db::StoreError::Forbidden("E-Signature module ('inbox-crm') is disabled for this workspace".to_owned()));
                }
                if existing.status == "signed" { return Ok((existing, false)); }
            }
            let req = db.complete_sign_request(&token, signer_clean, sig_clean, Some(&vault_root))?;
            if !img_clean.is_empty() { db.store_sign_canvas_and_countersign(req.id, img_clean, None)?; }
            Ok((req, true))
        })?;
        let mut wf_warnings = Vec::new();
        let mut wf_runs = 0_usize;
        if newly_signed {
            wf_runs = db.fire_event_workflows(req.company_id, "contract_signed", None).len();
            if let Err(e) = db.fire_omarchy_workflows_for_event(req.company_id, "esign.completed", &json!({ "request_id": req.id, "title": req.title, "signer_name": req.signer_name, "signer_email": req.signer_email })) {
                eprintln!("[esign] esign.completed workflow failed for req #{}: {e}", req.id);
                wf_warnings.push("esign.completed: follow-up workflow deferred".to_owned());
            }
        }
        Ok((req, newly_signed, wf_runs, wf_warnings))
    }) {
        Ok((req, newly_signed, wf_runs, wf_warnings)) => {
            if newly_signed { st.emit_for(req.company_id, "sign", &format!("Contract #{} signed", req.id)); }
            (StatusCode::OK, Json(json!({ "ok": true, "already_signed": !newly_signed, "request": req, "workflow_runs_fired": wf_runs, "workflow_warnings": wf_warnings }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}
