//! POS Partial / Equal-Split Table Checkout Handler (`÷2 / ÷3 / ÷4` or custom partial amount).
//!
//! Shared cleanly by `POST /api/v2/pos/tables/{id}/checkout` and
//! `POST /api/v2/pos/tables/{id}/checkout-items` whenever `partial_amount_minor` is supplied.

use axum::Json;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde_json::json;
use statera_core::pos::{PaymentMethod, TseStamp};
use statera_store::auth::AuthenticatedSession;
use statera_store::slice9::{
    FiscalMode, PosTableRow, compute_pos_item_vat_buckets, scale_vat_buckets_proportional,
};

use crate::v2_api::pos_sign::send_tse_abort_live;
use crate::web::AppState;
use crate::web::auth::{json_err, store_err_response};

async fn auto_sign_de_prod_tse_partial(
    st: &AppState,
    cid: u64,
    tbl: &PosTableRow,
    partial_amount_minor: u64,
    tip_minor: u64,
    method: PaymentMethod,
) -> Result<Option<(TseStamp, statera_store::tse::FiscalRegisterRow)>, Response> {
    if st.fiscal_mode != FiscalMode::DeProd {
        return Ok(None);
    }
    let reg = match st.pool.read(|db| {
        let regs = db.list_fiscal_registers(cid)?;
        let is_bsi = |r: &statera_store::tse::FiscalRegisterRow| {
            r.active
                && matches!(
                    r.adapter_kind,
                    statera_store::tse::TseAdapterKind::FiskalyCloudV2
                        | statera_store::tse::TseAdapterKind::SwissbitUsbLocal
                )
        };
        let v = tbl.venue_name.trim();
        let candidate = if v.is_empty() {
            regs.iter().find(|r| is_bsi(r))
        } else {
            regs.iter()
                .find(|r| is_bsi(r) && r.venue_name.eq_ignore_ascii_case(v))
                .or_else(|| regs.iter().find(|r| is_bsi(r) && r.venue_name.trim().is_empty()))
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
    let pre_pfand: u64 = tbl
        .items
        .iter()
        .filter(|i| statera_core::hospitality::is_pfand_deposit_text(&i.name))
        .map(|i| i.unit_minor.saturating_mul(i.qty))
        .sum();
    let is_ku = match st
        .pool
        .read(|db| db.check_kleinunternehmer_for_sale(cid, tbl.check_total_minor.saturating_sub(pre_pfand)))
    {
        Ok(v) => v,
        Err(e) => return Err(store_err_response(&e)),
    };
    let (raw_19, raw_7, raw_0, raw_pfand) =
        compute_pos_item_vat_buckets(&tbl.items, is_ku).map_err(|e| store_err_response(&e))?;
    let (p19, p7, p0, ppfand) =
        scale_vat_buckets_proportional(raw_19, raw_7, raw_0, raw_pfand, partial_amount_minor);
    let payable = partial_amount_minor.saturating_add(tip_minor);
    let pay_type = if method == PaymentMethod::Cash { "CASH" } else { "NON_CASH" };
    let req = crate::tse_live::TseSignRequest {
        process_type: "Kassenbeleg-V1".to_owned(),
        process_data: String::new(),
        gross_minor: payable,
        vat19_minor: p19,
        vat7_minor: p7,
        vat0_minor: p0.saturating_add(ppfand).saturating_add(tip_minor),
        payment_type: pay_type.to_owned(),
        payment_legs: vec![crate::tse_live::TsePaymentLeg {
            payment_type: pay_type.to_owned(),
            amount_minor: payable,
        }],
    };
    let signed = match crate::tse_live::sign_pos_transaction_live(
        &reg,
        st.fiscal_mode,
        st.mock_bank_loopback_port,
        &req,
    )
    .await
    {
        Ok(tx) => tx,
        Err((code, msg)) => return Err(json_err(code, msg)),
    };
    match st.pool.write(|db| db.record_tse_transaction_with_mode(cid, &signed, st.fiscal_mode)) {
        Ok(row) => Ok(Some((row.to_stamp(), reg))),
        Err(e) => Err(store_err_response(&e)),
    }
}

#[expect(clippy::too_many_arguments, reason = "explicit POS partial checkout inputs")]
pub(crate) async fn run_partial_table_checkout(
    st: &AppState,
    session: &AuthenticatedSession,
    table_id: u64,
    table_opt: Option<&PosTableRow>,
    partial_amount_minor: u64,
    split_label: Option<&str>,
    method: PaymentMethod,
    tip_minor: u64,
    certified_tse: Option<TseStamp>,
) -> Response {
    let cid = session.active_company_id;
    if partial_amount_minor == 0 {
        return json_err(StatusCode::BAD_REQUEST, "partial_amount_minor must be > 0");
    }
    let Some(tbl) = table_opt else {
        return json_err(StatusCode::NOT_FOUND, format!("POS table #{table_id} not found"));
    };
    let remaining_pre = tbl.check_total_minor.saturating_sub(tbl.paid_minor);
    if partial_amount_minor > remaining_pre {
        return json_err(
            StatusCode::CONFLICT,
            format!("partial_amount_minor ({partial_amount_minor}) exceeds remaining table balance ({remaining_pre})"),
        );
    }
    let expected_items_hash = serde_json::to_vec(&tbl.items)
        .ok()
        .map(|v| statera_pqc::sha3_256_hex(&v));
    let auto_signed = certified_tse.is_none();
    let (tse_stamp, signed_reg) = match certified_tse {
        Some(stamp) => (Some(stamp), None),
        None => match auto_sign_de_prod_tse_partial(st, cid, tbl, partial_amount_minor, tip_minor, method).await {
            Ok(Some((s, r))) => (Some(s), Some(r)),
            Ok(None) => (None, None),
            Err(resp) => return resp,
        },
    };
    let abort_ctx = if auto_signed { tse_stamp.clone().zip(signed_reg) } else { None };
    let split_lbl = split_label.map(str::to_owned);
    match st.pool.write(|db| {
        let cur_tbl = db.list_pos_tables(cid)?.into_iter().find(|x| x.id == table_id);
        if !session.allowed_venues.is_empty() {
            let t = cur_tbl
                .as_ref()
                .ok_or_else(|| statera_store::db::StoreError::NotFound(format!("POS table #{table_id}")))?;
            crate::web::auth::check_venue_store(session, &t.venue_name)?;
        }
        if let Some(ref exp_h) = expected_items_hash {
            let cur_h = cur_tbl
                .as_ref()
                .and_then(|t| serde_json::to_vec(&t.items).ok())
                .map(|v| statera_pqc::sha3_256_hex(&v));
            if cur_h.as_deref() != Some(exp_h.as_str()) {
                return Err(statera_store::db::StoreError::Conflict(
                    "POS table items changed concurrently while signing TSE; retry partial checkout".to_owned(),
                ));
            }
        }
        db.checkout_pos_table_partial(
            cid,
            table_id,
            partial_amount_minor,
            split_lbl.as_deref(),
            method,
            tip_minor,
            st.fiscal_mode,
            tse_stamp,
        )
    }) {
        Ok(out) => {
            let verb = if out.table_closed { "Closed" } else { "Partial split payment on" };
            st.emit_for_venue(cid, &tbl.venue_name, "pos", &format!("{verb} table #{table_id} ({})", out.split_label));
            (
                StatusCode::OK,
                Json(json!({
                    "ok": true,
                    "partial": true,
                    "receipt": out.receipt,
                    "paid_minor": out.paid_minor,
                    "remaining_minor": out.remaining_minor,
                    "check_total_minor": out.check_total_minor,
                    "table_closed": out.table_closed,
                    "check_closed": out.table_closed,
                    "split_label": out.split_label,
                })),
            )
                .into_response()
        }
        Err(e) => {
            if let Some((ref stmp, ref reg)) = abort_ctx {
                send_tse_abort_live(st, cid, &format!("partial table #{table_id}"), stmp, reg).await;
            }
            store_err_response(&e)
        }
    }
}
