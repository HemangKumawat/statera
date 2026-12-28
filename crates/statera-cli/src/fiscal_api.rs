//! Wave 1.3a German/EU Open-Standard Fiscal, E-Invoice (`XRechnung 3.0.2` & `ZUGFeRD 2.3 PDF/A-3b`),
//! `GoBD Z3 IDEA ZIP`, `ELSTER` XML (`UStVA` / `Organschaft`), Multi-Tx `SEPA` (`pain.001`/`pain.008`),
//! `SKR03`/`SKR04`, and `Personenkonto` HTTP API routes.

use axum::Json;
use axum::extract::{Path as AxumPath, Query, State};
use axum::http::{StatusCode, header};
use axum::response::IntoResponse;
use axum::routing::{get, post};
use axum::Router;
use serde::Deserialize;
use serde_json::json;
use statera_core::banking::{Action, SepaBatchOutcome};
use statera_core::idempotency::InvoiceLine;
use statera_pqc::sha3_256_hex;
use statera_store::db::{StateraDb, StoreError};
use statera_store::german::{
    DeInvoiceExtended, DeInvoiceSpec, QuoteDisplayMode, SepaDirectDebitItem, build_gobd_z3_zip_scoped,
    render_din5008_zugferd_pdfa3, render_sepa_pain008_batch_xml_checked, validate_xrechnung_br_de,
};
use statera_store::slice2::current_period_id;

use crate::web::AppState;
use crate::web::auth::{AuthCtx, deny_venue_scoped, enforce_cedar, json_err, store_err_response};

/// Build a `KoSIT` / EN 16931 [`DeInvoiceExtended`] for a company's sales order using real
/// company metadata from `SQLite` (`companies` table).
pub fn build_order_invoice_extended(
    db: &StateraDb,
    company_id: u64,
    order_id: u64,
) -> Result<Option<DeInvoiceExtended>, StoreError> {
    let comp = db.get_company(company_id)?;
    let orders = db.list_sales_orders(company_id)?;
    let all_lines = db.list_all_order_lines()?;
    let Some(ord) = orders.into_iter().find(|o| o.id == order_id) else {
        return Ok(None);
    };
    let stored_lines: Vec<_> = all_lines.into_iter().filter(|l| l.order_id == order_id).collect();
    let (invoice_lines, line_quantities) = if stored_lines.is_empty() {
        (
            vec![InvoiceLine {
                description: format!("Leistung ({})", ord.reference),
                net_minor: ord.unit_net_minor.saturating_mul(ord.qty),
                rate_bps: ord.vat_rate_bps,
            }],
            vec![ord.qty.max(1)],
        )
    } else {
        let qtys: Vec<u64> = stored_lines.iter().map(|l| l.qty.max(1)).collect();
        let lines = stored_lines.into_iter().map(|l| InvoiceLine {
            description: l.description,
            net_minor: l.line_net_minor, rate_bps: l.vat_rate_bps,
        }).collect();
        (lines, qtys)
    };
    let seller_name = comp.name.clone();
    let seller_vat = comp.vat_id.trim().to_owned();
    // Derive immutable issue_date from posted invoice move booking_date or order created_at (GoBD Belegidentität).
    let issue_date = ord.invoice_move_id
        .and_then(|mid| db.journal_move_booking_dates(company_id).ok().and_then(|m| m.get(&mid).cloned()))
        .filter(|d| d.len() >= 10)
        .or_else(|| db.order_created_date(company_id, ord.id))
        .unwrap_or_else(|| statera_store::slice9::berlin_today_and_hhmm().0);
    let due = chrono::NaiveDate::parse_from_str(&issue_date, "%Y-%m-%d")
        .map_or_else(|_| issue_date.clone(), |d| (d + chrono::Duration::days(14)).format("%Y-%m-%d").to_string());
    let orig_ref = ord.reference.clone();
    let has_ord_lw = !ord.leitweg_id.trim().is_empty();
    let is_credited = db.is_sales_order_credited(company_id, ord.id)?;
    let inv_num = if is_credited { format!("GS-{orig_ref}") } else { orig_ref.clone() };
    let prepaid = if is_credited { 0 } else { db.order_down_payments_minor(company_id, &orig_ref)? };
    let base = DeInvoiceSpec {
        invoice_number: inv_num, issue_date, seller_name, seller_vat_id: seller_vat,
        buyer_name: ord.buyer_name, buyer_vat_id: ord.buyer_vat,
        buyer_reference: if has_ord_lw { ord.leitweg_id.trim().to_owned() } else { orig_ref.clone() },
        lines: invoice_lines,
    };
    let (eff_base, is_ku) = if ord.invoiced {
        // GoBD Belegidentität: an already-posted invoice preserves its immutable VAT/§ 19 UStG state
        // and never double-counts its own revenue against the €100k Kleinunternehmer cliff on re-download.
        (base, ord.kleinunternehmer_exempt)
    } else {
        db.enforce_kleinunternehmer_invoice(company_id, &base)?
    };
    let gross_total = statera_core::idempotency::summarize_de_invoice(&eff_base.lines).gross_total;
    let mut ext = DeInvoiceExtended::from_base(eff_base);
    ext.prepaid_minor = prepaid.min(gross_total);
    if is_credited {
        ext.invoice_type_code = 381;
        ext.billing_reference_id = orig_ref;
    }
    if is_ku { ext.zero_vat_category = statera_store::german::ZeroVatCategory::KleinunternehmerE; }
    else if statera_core::hospitality::is_eu_non_de_vat_id(&ext.base.buyer_vat_id) && ext.base.lines.iter().all(|l| l.rate_bps == 0) {
        ext.zero_vat_category = statera_store::german::ZeroVatCategory::IntraEuK;
    }
    ext.seller_tax_number = comp.steuernummer.trim().to_owned();
    ext.line_quantities = line_quantities;
    crate::v3_api::banquet_quote_helper::apply_company_letterhead(&mut ext, &comp);
    ext.due_date = due;
    if let Ok(contacts) = db.list_crm_contacts(company_id)
        && let Some(c) = contacts.into_iter().find(|c| c.name.eq_ignore_ascii_case(&ext.base.buyer_name))
    {
        if !c.email_lower.trim().is_empty() { ext.buyer_email = c.email_lower; }
        if !has_ord_lw && !c.leitweg_id.trim().is_empty() { c.leitweg_id.trim().clone_into(&mut ext.base.buyer_reference); }
        if let Ok(metas) = db.list_contact_metas()
            && let Some(meta) = metas.into_iter().find(|m| m.contact_id == c.id)
            && let Ok(cf) = serde_json::from_str::<serde_json::Value>(&meta.custom_fields_json)
        {
            if let Some(s) = cf.get("street").and_then(serde_json::Value::as_str).filter(|s| !s.trim().is_empty()) { s.trim().clone_into(&mut ext.buyer_street); }
            if let Some(s) = cf.get("city").and_then(serde_json::Value::as_str).filter(|s| !s.trim().is_empty()) { s.trim().clone_into(&mut ext.buyer_city); }
            if let Some(s) = cf.get("postal_code").and_then(serde_json::Value::as_str).filter(|s| !s.trim().is_empty()) { s.trim().clone_into(&mut ext.buyer_postal_code); }
        }
    }
    if let Ok(em) = std::env::var("STATERA_COMPANY_EMAIL") && !em.trim().is_empty() {
        em.trim().clone_into(&mut ext.seller_contact_email);
    } else if ext.seller_contact_email.trim().is_empty()
        && let Ok(users) = db.list_app_users()
        && let Some(owner) = users.into_iter().find(|u| u.allowed_companies.contains(&company_id) && u.role.eq_ignore_ascii_case("owner"))
    {
        ext.seller_contact_email = owner.email;
    }
    if !comp.iban.trim().is_empty() { ext.seller_iban = comp.iban.trim().replace(' ', ""); }
    if !comp.city.trim().is_empty() { ext.seller_city = comp.city; }
    if !comp.country.trim().is_empty() { ext.seller_country = comp.country; }
    if let Ok(bic) = std::env::var("STATERA_COMPANY_BIC") && !bic.trim().is_empty() {
        bic.trim().clone_into(&mut ext.seller_bic);
    }
    Ok(Some(ext))
}

#[derive(Debug, Deserialize)]
pub struct ZugferdQuery { #[serde(default)] pub mode: Option<String> }

fn parse_quote_mode(raw: Option<&str>) -> QuoteDisplayMode {
    match raw.unwrap_or("itemized").trim().to_ascii_lowercase().as_str() {
        "grouped" => QuoteDisplayMode::Grouped,
        "lump_sum" | "lumpsum" | "pauschal" => QuoteDisplayMode::LumpSum,
        _ => QuoteDisplayMode::Itemized,
    }
}

pub async fn api_v3_order_zugferd_pdf(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(id): AxumPath<u64>,
    Query(q): Query<ZugferdQuery>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::ReadLedger, false) { return resp; }
    if session.role == statera_core::banking::Role::AiAgent {
        return json_err(StatusCode::FORBIDDEN, "AI agents cannot export ZUGFeRD invoices containing customer/owner PII");
    }
    if let Err(resp) = deny_venue_scoped(&session, "order ZUGFeRD invoice") { return resp; }
    let cid = session.active_company_id;
    let mode = parse_quote_mode(q.mode.as_deref());
    let pdf = match st.pool.read(|db| build_order_invoice_extended(db, cid, id)) {
        Ok(Some(ext)) => {
            if let Err(msg) = validate_xrechnung_br_de(&ext) { return json_err(StatusCode::BAD_REQUEST, msg); }
            render_din5008_zugferd_pdfa3(&ext, mode)
        }
        Ok(None) => return StatusCode::NOT_FOUND.into_response(),
        Err(e) => return store_err_response(&e),
    };
    (StatusCode::OK, [(header::CONTENT_TYPE, "application/pdf"), (header::CONTENT_DISPOSITION, "inline; filename=\"statera-zugferd-2.3.pdf\"")], pdf).into_response()
}

pub async fn api_v3_export_gobd_z3_zip(State(st): State<AppState>, AuthCtx(session): AuthCtx) -> impl IntoResponse {
    if let Err(resp) = crate::web::auth::enforce_fiscal_export(&session) { return resp; }
    let cid = session.active_company_id;
    let excl_sens = matches!(session.role, statera_core::banking::Role::Betriebspruefer | statera_core::banking::Role::TaxAdvisor);
    match st.pool.read(|db| build_gobd_z3_zip_scoped(db, cid, excl_sens)) {
        Ok(zip_bytes) => crate::v3_api::tax_audit_api::signed_export_response(&st, "application/zip", "attachment; filename=\"statera-gobd-z3-idea.zip\"", zip_bytes),
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub struct ElsterUstvaQuery {
    #[serde(default)] pub period: Option<u64>,
    #[serde(default)] pub organschaft: bool,
    #[serde(default)] pub test: Option<bool>,
    #[serde(default)] pub steuernummer: Option<String>,
}

pub async fn api_v3_export_elster_ustva(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Query(q): Query<ElsterUstvaQuery>,
) -> impl IntoResponse {
    if let Err(resp) = crate::web::auth::enforce_fiscal_export(&session) {
        return resp;
    }
    let is_sandbox = st.fiscal_mode != statera_store::slice9::FiscalMode::DeProd;
    let is_test = match q.test {
        Some(false) if is_sandbox => {
            return json_err(
                StatusCode::FORBIDDEN,
                "ELSTER UStVA live submission XML requires de_prod fiscal mode (dev_sandbox emits test-flagged XML only)",
            );
        }
        Some(v) => v,
        None => is_sandbox,
    };
    let cid = session.active_company_id;
    let period = q.period.unwrap_or_else(current_period_id);
    if !(200_001..=210_012).contains(&period) || !(1..=12).contains(&(period % 100)) {
        return json_err(StatusCode::BAD_REQUEST, "ELSTER UStVA period must be canonical YYYYMM (month 01..12)");
    }
    let allowed = session.allowed_companies;
    match st.pool.read(|db| {
        let comp = db.get_company(cid)?;
        let (ids, ustva) = db.compute_organschaft_ustva(cid, period, q.organschaft)?;
        if !ids.iter().all(|id| allowed.contains(id)) {
            return Err(StoreError::Forbidden(
                "Organschaft UStVA includes a subsidiary company outside your allowed scope".to_owned(),
            ));
        }
        Ok((comp, ids, ustva))
    }) {
        Ok((comp, _ids, ustva)) => {
            let stnr_opt = q
                .steuernummer
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .or_else(|| (!comp.steuernummer.trim().is_empty()).then_some(comp.steuernummer.trim()));
            let Some(stnr) = stnr_opt else {
                return json_err(StatusCode::BAD_REQUEST, "steuernummer is required for ELSTER UStVA XML (pass ?steuernummer=... or configure under Settings -> Letterhead & Tax IDs)");
            };
            let h_ovr = st.elster_hersteller_id.as_deref().map(String::as_str);
            let xml = match statera_store::german::render_elster_ustva_xml_checked_opt(stnr, &comp.name, &ustva, is_test, h_ovr) {
                Ok(x) => x,
                Err(e) => return store_err_response(&e),
            };
            crate::v3_api::tax_audit_api::signed_export_response(
                &st,
                "application/xml; charset=utf-8",
                "attachment; filename=\"elster-ustva.xml\"",
                xml,
            )
        }
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub struct Pain001BatchTransfer {
    #[serde(default)] pub msg_id: String, pub creditor_name: String, pub creditor_iban: String,
    pub amount_minor: u64, #[serde(default)] pub remittance_info: String,
    #[serde(default)] pub creditor_address: statera_store::german::SepaPostalAddress,
}

#[derive(Debug, Deserialize)]
pub struct Pain001BatchBody {
    pub msg_id: String, #[serde(default)] pub execution_date: String, pub transfers: Vec<Pain001BatchTransfer>,
    #[serde(default)] pub vop_status: statera_store::german::VopStatus,
    #[serde(default)] pub allow_close_match_override: bool, #[serde(default)] pub stepup_token: Option<String>,
}

pub async fn api_v3_sepa_pain001_batch(
    State(st): State<AppState>, AuthCtx(session): AuthCtx, Json(b): Json<Pain001BatchBody>,
) -> impl IntoResponse {
    if let Err(resp) = deny_venue_scoped(&session, "SEPA pain.001 batch export") { return resp; }
    if b.transfers.is_empty() { return json_err(StatusCode::BAD_REQUEST, "transfers must not be empty"); }
    let cid = session.active_company_id;
    let Some(total_minor) = b.transfers.iter().try_fold(0_u64, |acc, t| acc.checked_add(t.amount_minor)) else {
        return json_err(StatusCode::BAD_REQUEST, "SEPA pain.001 transfer total overflow");
    };
    let transfers_digest = b.transfers.iter()
        .map(|t| format!("{}:{}", t.creditor_iban.trim().to_ascii_uppercase(), t.amount_minor))
        .collect::<Vec<_>>().join(",");
    let payload_hash = sha3_256_hex(
        format!("sepa-batch|{cid}|{}|{total_minor}|{:?}|{}|{transfers_digest}", b.msg_id.trim(), b.vop_status, b.allow_close_match_override).as_bytes(),
    );
    let stepup_verified = match b.stepup_token.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        Some(tok) => match st.pool.write(|db| db.consume_stepup_token_strict(tok, &session.user_email, "approve_sepa", &payload_hash)) {
            Ok(v) => v, Err(e) => return store_err_response(&e),
        },
        None => false,
    };
    if let Err(resp) = enforce_cedar(&session, Action::ApproveSepaBatch, stepup_verified) { return resp; }
    if let Err(e) = statera_store::german::validate_vop_status(b.vop_status, b.allow_close_match_override, "SEPA pain.001 batch") {
        return store_err_response(&e);
    }
    let exec_date = if b.execution_date.trim().is_empty() { statera_store::slice9::berlin_today_and_hhmm().0 } else { b.execution_date.trim().to_owned() };
    let res = st.pool.write(|db| {
        let comp = db.get_company(cid)?;
        let debtor_iban = comp.iban.trim();
        if debtor_iban.is_empty() {
            return Err(StoreError::Integrity("company IBAN must be configured before SEPA pain.001 batch export".to_owned()));
        }
        let debtor_addr = statera_store::german::SepaPostalAddress {
            street_name: comp.street.clone(), building_no: String::new(), postal_code: comp.postal_code.clone(),
            town_name: comp.city.clone(), country: if comp.country.trim().is_empty() { "DE".to_owned() } else { comp.country.trim().to_ascii_uppercase() },
        };
        let structured: Vec<statera_store::german::SepaStructuredTransfer> = b.transfers.iter().map(|t| statera_store::german::SepaStructuredTransfer {
            msg_id: t.msg_id.clone(), creditor_name: t.creditor_name.clone(), creditor_iban: t.creditor_iban.clone(),
            creditor_address: t.creditor_address.clone(), amount_minor: t.amount_minor,
            remittance_info: t.remittance_info.clone(), vop_status: b.vop_status,
        }).collect();
        let xml = statera_store::german::render_sepa_pain001_v09_structured_xml_checked(
            b.msg_id.trim(), &exec_date, &comp.name, debtor_iban, &debtor_addr, &structured, b.allow_close_match_override,
        )?;
        let first_iban = b.transfers.first().map_or("", |t| t.creditor_iban.as_str());
        let first_name = b.transfers.first().map_or("Batch", |t| t.creditor_name.as_str());
        let batch = db.persist_sepa_batch_xml(
            cid, current_period_id(),
            &statera_store::slice8::SepaBatchRequest {
                msg_id: b.msg_id.trim().to_owned(), execution_date: exec_date.clone(), debtor_name: comp.name.clone(),
                debtor_iban: debtor_iban.to_owned(), creditor_name: first_name.to_owned(), creditor_iban: first_iban.to_owned(),
                amount_minor: total_minor, remittance_info: format!("SEPA pain.001 batch ({} transfers)", b.transfers.len()),
                threshold_minor: 500_000, passkey_cosigned: stepup_verified,
            },
            &xml, "bank.sepa.pain001",
        )?;
        Ok((batch.id, batch.outcome, xml))
    });
    match res {
        Ok((batch_id, SepaBatchOutcome::Admitted, xml)) => (StatusCode::OK, Json(json!({ "ok": true, "batch_id": batch_id, "msg_id": b.msg_id, "count": b.transfers.len(), "total_minor": total_minor, "xml": xml }))).into_response(),
        Ok((batch_id, outcome, _)) => (StatusCode::CONFLICT, Json(json!({ "ok": false, "batch_id": batch_id, "outcome": outcome, "error": format!("SEPA pain.001 batch not approved ({outcome:?})") }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub struct Pain008BatchBody {
    pub msg_id: String, #[serde(default)] pub collection_date: String, pub creditor_scheme_id: String,
    #[serde(default = "default_core")] pub scheme: String, #[serde(default = "default_rcur")] pub sequence_type: String,
    pub debits: Vec<SepaDirectDebitItem>, #[serde(default)] pub stepup_token: Option<String>,
}

fn default_core() -> String { "CORE".to_owned() }
fn default_rcur() -> String { "RCUR".to_owned() }

pub async fn api_v3_sepa_pain008_batch(State(st): State<AppState>, AuthCtx(session): AuthCtx, Json(b): Json<Pain008BatchBody>) -> impl IntoResponse {
    if let Err(resp) = deny_venue_scoped(&session, "SEPA pain.008 direct debit batch") { return resp; }
    if b.debits.is_empty() { return json_err(StatusCode::BAD_REQUEST, "debits must not be empty"); }
    let cid = session.active_company_id;
    let Some(total_minor) = b.debits.iter().try_fold(0_u64, |acc, d| acc.checked_add(d.amount_minor)) else {
        return json_err(StatusCode::BAD_REQUEST, "SEPA pain.008 debit total overflow");
    };
    let debits_digest = b.debits.iter()
        .map(|d| format!("{}:{}:{}", d.debtor_iban.trim().to_ascii_uppercase(), d.mandate_ref.trim(), d.amount_minor))
        .collect::<Vec<_>>().join(",");
    let payload_hash = sha3_256_hex(
        format!("sepa-pain008|{cid}|{}|{}|{total_minor}|{debits_digest}", b.msg_id.trim(), b.creditor_scheme_id.trim()).as_bytes(),
    );
    let stepup_verified = match b.stepup_token.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        Some(tok) => match st.pool.write(|db| db.consume_stepup_token_strict(tok, &session.user_email, "approve_sepa", &payload_hash)) {
            Ok(v) => v,
            Err(e) => return store_err_response(&e),
        },
        None => false,
    };
    if let Err(resp) = enforce_cedar(&session, Action::ApproveSepaBatch, stepup_verified) {
        return resp;
    }
    let col_date = if b.collection_date.trim().is_empty() { statera_store::slice9::berlin_today_and_hhmm().0 } else { b.collection_date.trim().to_owned() };
    let res = st.pool.write(|db| {
        let comp = db.get_company(cid)?;
        let cred_iban = comp.iban.trim();
        if cred_iban.is_empty() {
            return Err(StoreError::Integrity("company IBAN must be configured before SEPA pain.008 export".to_owned()));
        }
        let xml = render_sepa_pain008_batch_xml_checked(
            b.msg_id.trim(), &col_date, &comp.name, cred_iban, b.creditor_scheme_id.trim(), &b.scheme, &b.sequence_type, &b.debits,
        )?;
        // Persist and ML-DSA-65-sign the ACTUAL pain.008 Direct Debit XML (never an inverted pain.001!).
        let batch = db.persist_sepa_batch_xml(
            cid,
            current_period_id(),
            &statera_store::slice8::SepaBatchRequest {
                msg_id: b.msg_id.trim().to_owned(),
                execution_date: col_date.clone(),
                debtor_name: format!("{} debtors", b.debits.len()),
                debtor_iban: b.debits.first().map_or("", |d| d.debtor_iban.as_str()).to_owned(),
                creditor_name: comp.name.clone(),
                creditor_iban: cred_iban.to_owned(),
                amount_minor: total_minor,
                remittance_info: format!("SEPA pain.008 direct debit ({} items)", b.debits.len()),
                threshold_minor: 500_000,
                passkey_cosigned: stepup_verified,
            },
            &xml,
            "bank.sepa.pain008",
        )?;
        Ok((batch.id, batch.outcome, xml))
    });
    match res {
        Ok((batch_id, SepaBatchOutcome::Admitted, xml)) => (StatusCode::OK, Json(json!({ "ok": true, "batch_id": batch_id, "count": b.debits.len(), "xml": xml }))).into_response(),
        Ok((batch_id, outcome, _)) => (
            StatusCode::CONFLICT,
            Json(json!({ "ok": false, "batch_id": batch_id, "outcome": outcome, "error": format!("SEPA pain.008 batch not approved ({outcome:?})") })),
        ).into_response(),
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub struct MandateBody {
    pub mandate_ref: String, pub debtor_name: String, pub debtor_iban: String,
    #[serde(default = "default_core")] pub scheme: String,
    #[serde(default = "default_rcur")] pub sequence_type: String,
    pub signed_date: String,
}

pub async fn api_v3_upsert_sepa_mandate(
    State(st): State<AppState>, AuthCtx(session): AuthCtx, Json(b): Json<MandateBody>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::MutateLedger, false) { return resp; }
    if let Err(resp) = deny_venue_scoped(&session, "SEPA mandates") { return resp; }
    let cid = session.active_company_id;
    match st.pool.write(|db| {
        db.upsert_sepa_mandate(cid, &b.mandate_ref, &b.debtor_name, &b.debtor_iban, &b.scheme, &b.sequence_type, &b.signed_date)
    }) {
        Ok(m) => (StatusCode::OK, Json(json!({ "ok": true, "mandate": m }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

pub async fn api_v3_list_sepa_mandates(State(st): State<AppState>, AuthCtx(session): AuthCtx) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::ExportPii, false) { return resp; }
    if let Err(resp) = crate::web::auth::deny_external_fiscal(&session, "SEPA mandates") { return resp; }
    if let Err(resp) = deny_venue_scoped(&session, "SEPA mandates") { return resp; }
    let cid = session.active_company_id;
    match st.pool.read(|db| db.list_sepa_mandates(cid)) {
        Ok(rows) => (StatusCode::OK, Json(json!({ "ok": true, "mandates": rows }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub struct ChartPresetBody {
    pub preset: String,
}

pub async fn api_v3_seed_chart_preset(State(st): State<AppState>, AuthCtx(session): AuthCtx, Json(b): Json<ChartPresetBody>) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::MutateLedger, false) { return resp; }
    if let Err(resp) = deny_venue_scoped(&session, "chart of accounts presets") { return resp; }
    let cid = session.active_company_id;
    match st.pool.write(|db| db.seed_chart_preset(cid, b.preset.trim())) {
        Ok(count) => (StatusCode::OK, Json(json!({ "ok": true, "preset": b.preset, "accounts_seeded": count }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub struct PersonenkontoBody { pub partner_name: String, #[serde(default)] pub is_creditor: bool }

pub async fn api_v3_allocate_personenkonto(State(st): State<AppState>, AuthCtx(session): AuthCtx, Json(b): Json<PersonenkontoBody>) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::MutateLedger, false) { return resp; }
    if let Err(resp) = deny_venue_scoped(&session, "Personenkonto allocation") { return resp; }
    let cid = session.active_company_id;
    match st.pool.write(|db| db.allocate_personenkonto(cid, b.is_creditor, &b.partner_name)) {
        Ok(code) => (StatusCode::OK, Json(json!({ "ok": true, "account_code": code }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
pub struct TaxGroupBody { pub organtraeger_id: Option<u64> }

pub async fn api_v3_set_tax_group(
    State(st): State<AppState>, AuthCtx(session): AuthCtx, AxumPath(subsidiary_id): AxumPath<u64>, Json(b): Json<TaxGroupBody>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::MutateLedger, false) { return resp; }
    if let Err(resp) = deny_venue_scoped(&session, "Organschaft tax group configuration") { return resp; }
    if !session.allowed_companies.contains(&subsidiary_id) {
        return json_err(StatusCode::FORBIDDEN, "subsidiary company not in user scope");
    }
    if let Some(oid) = b.organtraeger_id
        && !session.allowed_companies.contains(&oid)
    {
        return json_err(StatusCode::FORBIDDEN, "Organträger company not in user scope");
    }
    match st.pool.write(|db| db.set_tax_group_parent(subsidiary_id, b.organtraeger_id)) {
        Ok(()) => (StatusCode::OK, Json(json!({ "ok": true, "subsidiary_id": subsidiary_id, "organtraeger_id": b.organtraeger_id }))).into_response(),
        Err(e) => store_err_response(&e),
    }
}

pub fn attach_fiscal_protected_routes(router: Router<AppState>) -> Router<AppState> {
    router
        .route("/api/v3/orders/{id}/zugferd.pdf", get(api_v3_order_zugferd_pdf))
        .route("/api/v3/export/gobd-z3.zip", get(api_v3_export_gobd_z3_zip))
        .route("/api/v3/export/elster/ustva.xml", get(api_v3_export_elster_ustva))
        .route("/api/v3/sepa/pain001-batch", post(api_v3_sepa_pain001_batch))
        .route("/api/v3/sepa/pain001-v09", post(crate::v2_api::commerce_bank::api_v3_sepa_pain001_v09))
        .route("/api/v3/sepa/pain008-batch", post(api_v3_sepa_pain008_batch))
        .route(
            "/api/v3/sepa/mandates",
            get(api_v3_list_sepa_mandates).post(api_v3_upsert_sepa_mandate),
        )
        .route("/api/v3/accounts/chart-preset", post(api_v3_seed_chart_preset))
        .route("/api/v3/accounts/personenkonto", post(api_v3_allocate_personenkonto))
        .route("/api/v3/companies/{id}/tax-group", post(api_v3_set_tax_group))
}
