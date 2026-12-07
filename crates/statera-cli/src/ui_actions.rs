//! Interactive browser HTML-form handlers (zero-JS PRG `POST /ui/... -> 303 See Other`)
//! powering Statera's Omarchy / My Own Data Center web cockpit.

use axum::extract::{Form, Path as AxumPath, State};
use axum::response::{IntoResponse, Redirect};
use serde::Deserialize;
use statera_core::growth::{Channel, ConsentBasis, DndStatus, hospitality_snapshot_preset};
use statera_core::pos::{PaymentMethod, PosReceiptInput, TseProviderKind, TseStamp};
use statera_store::db::StateraDb;
use statera_store::slice34::NewSalesOrder;
use statera_store::slice6::NewOpportunity;

use crate::web::AppState;

fn redirect_msg(msg: &str) -> Redirect {
    let mut enc = String::with_capacity(msg.len() + 16);
    enc.push_str("/?msg=");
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

#[derive(Debug, Deserialize)]
pub(crate) struct ContactForm {
    name: String,
    #[serde(default)]
    email: String,
    #[serde(default)]
    phone: String,
    #[serde(default)]
    source_utm: String,
    #[serde(default)]
    global_dnd: Option<String>,
    #[serde(default)]
    promo_consent: Option<String>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct OppForm {
    contact_id: u64,
    #[serde(default = "default_pipeline")]
    pipeline_name: String,
    #[serde(default = "default_stage")]
    stage_name: String,
    title: String,
    value_eur: String,
}

fn default_pipeline() -> String {
    "Events & Banquets".to_owned()
}
fn default_stage() -> String {
    "Anfrage".to_owned()
}

#[derive(Debug, Deserialize)]
pub(crate) struct OrderForm {
    reference: String,
    buyer_name: String,
    qty: u64,
    unit_net_eur: String,
}

#[derive(Debug, Deserialize)]
pub(crate) struct PosOpenForm {
    opening_cash_eur: String,
}

#[derive(Debug, Deserialize)]
pub(crate) struct PosSellForm {
    amount_eur: String,
    #[serde(default = "default_cash")]
    method: String,
    #[serde(default)]
    bsi_tse: Option<String>,
}

fn default_cash() -> String {
    "cash".to_owned()
}

#[derive(Debug, Deserialize)]
pub(crate) struct ReserveForm {
    asset_id: u64,
    asset_name: String,
    customer: String,
    start_ms: u64,
    end_ms: u64,
}

fn parse_eur_to_minor(raw: &str) -> u64 {
    let clean = raw.trim().replace(',', ".");
    let mut parts = clean.split('.');
    let euros = parts.next().and_then(|s| s.parse::<u64>().ok()).unwrap_or(0);
    let cents = parts.next().map_or(0, |c| {
        let mut s = c.chars().take(2).collect::<String>();
        if s.len() == 1 {
            s.push('0');
        }
        s.parse::<u64>().unwrap_or(0)
    });
    euros.saturating_mul(100).saturating_add(cents)
}

pub(crate) async fn ui_apply_hospitality_snapshot(State(st): State<AppState>) -> impl IntoResponse {
    let res = StateraDb::open(&st.db_path).and_then(|mut db| {
        let spec = hospitality_snapshot_preset();
        db.apply_vertical_snapshot(1, &spec, 0, true)
    });
    match res {
        Ok(r) => redirect_msg(&format!(
            "Snapshot '{}' v{} {:?} (ML-DSA-65: {}...)",
            r.slug, r.version, r.outcome, r.signature_hex_prefix
        )),
        Err(e) => redirect_msg(&format!("Error: {e}")),
    }
}

pub(crate) async fn ui_create_contact(
    State(st): State<AppState>,
    Form(f): Form<ContactForm>,
) -> impl IntoResponse {
    let res = StateraDb::open(&st.db_path).and_then(|mut db| {
        let row = db.upsert_crm_contact(1, f.name.trim(), &f.email, &f.phone, &f.source_utm, None)?;
        if f.global_dnd.is_some() {
            db.set_contact_dnd(
                row.id,
                true,
                DndStatus::Permanent,
                DndStatus::Permanent,
                DndStatus::Permanent,
            )?;
        }
        if f.promo_consent.is_some() {
            db.record_crm_consent(row.id, Channel::Email, ConsentBasis::Consent, true, "web-ui-opt-in")?;
            db.record_crm_consent(row.id, Channel::Whatsapp, ConsentBasis::Consent, true, "web-ui-opt-in")?;
        }
        Ok(row)
    });
    match res {
        Ok(c) => redirect_msg(&format!("Contact #{} '{}' saved (ML-DSA-65 audited)", c.id, c.name)),
        Err(e) => redirect_msg(&format!("Error: {e}")),
    }
}

pub(crate) async fn ui_create_opportunity(
    State(st): State<AppState>,
    Form(f): Form<OppForm>,
) -> impl IntoResponse {
    let minor = parse_eur_to_minor(&f.value_eur);
    let res = StateraDb::open(&st.db_path).and_then(|mut db| {
        db.create_crm_opportunity(&NewOpportunity {
            company_id: 1,
            contact_id: f.contact_id,
            pipeline_name: &f.pipeline_name,
            stage_name: &f.stage_name,
            title: f.title.trim(),
            monetary_value_minor: minor,
            vendor_id: None,
        })
    });
    match res {
        Ok(o) => redirect_msg(&format!("Deal #{} '{}' added to {}", o.id, o.title, o.stage_name)),
        Err(e) => redirect_msg(&format!("Error: {e}")),
    }
}

pub(crate) async fn ui_convert_opportunity(
    State(st): State<AppState>,
    AxumPath(id): AxumPath<u64>,
) -> impl IntoResponse {
    let res = StateraDb::open(&st.db_path)
        .and_then(|mut db| db.convert_opportunity_to_order(id, 1, 1, 1900));
    match res {
        Ok(ord) => redirect_msg(&format!(
            "Deal #{id} marked Won -> Sales Order #{} ({}) created",
            ord.id, ord.reference
        )),
        Err(e) => redirect_msg(&format!("Error: {e}")),
    }
}

pub(crate) async fn ui_create_order(
    State(st): State<AppState>,
    Form(f): Form<OrderForm>,
) -> impl IntoResponse {
    let unit_minor = parse_eur_to_minor(&f.unit_net_eur);
    let res = StateraDb::open(&st.db_path).and_then(|mut db| {
        db.create_sales_order(&NewSalesOrder {
            company_id: 1,
            reference: f.reference.trim(),
            buyer_name: f.buyer_name.trim(),
            buyer_vat: "",
            product_id: 1,
            qty: f.qty.max(1),
            unit_net_minor: unit_minor,
            vat_rate_bps: 1900,
        })
    });
    match res {
        Ok(o) => redirect_msg(&format!("Draft Order #{} ({}) created", o.id, o.reference)),
        Err(e) => redirect_msg(&format!("Error: {e}")),
    }
}

pub(crate) async fn ui_confirm_order(
    State(st): State<AppState>,
    AxumPath(id): AxumPath<u64>,
) -> impl IntoResponse {
    let res = StateraDb::open(&st.db_path).and_then(|mut db| db.confirm_sales_order(id));
    match res {
        Ok(r) => redirect_msg(&format!("Order #{id} confirm: {:?}", r.outcome)),
        Err(e) => redirect_msg(&format!("Error: {e}")),
    }
}

pub(crate) async fn ui_invoice_order(
    State(st): State<AppState>,
    AxumPath(id): AxumPath<u64>,
) -> impl IntoResponse {
    let res = StateraDb::open(&st.db_path).and_then(|mut db| db.invoice_sales_order(id, 202_612));
    match res {
        Ok(r) => redirect_msg(&format!("Order #{id} EN 16931 invoice: {:?}", r.outcome)),
        Err(e) => redirect_msg(&format!("Error: {e}")),
    }
}

pub(crate) async fn ui_pos_open(
    State(st): State<AppState>,
    Form(f): Form<PosOpenForm>,
) -> impl IntoResponse {
    let open_minor = parse_eur_to_minor(&f.opening_cash_eur);
    let res = StateraDb::open(&st.db_path).and_then(|mut db| db.open_pos_session(1, open_minor));
    match res {
        Ok(s) => redirect_msg(&format!("POS Session #{} opened", s.id)),
        Err(e) => redirect_msg(&format!("Error: {e}")),
    }
}

pub(crate) async fn ui_pos_sell(
    State(st): State<AppState>,
    AxumPath(id): AxumPath<u64>,
    Form(f): Form<PosSellForm>,
) -> impl IntoResponse {
    let amt = parse_eur_to_minor(&f.amount_eur);
    let method = if f.method.eq_ignore_ascii_case("card") {
        PaymentMethod::Card
    } else {
        PaymentMethod::Cash
    };
    let tse = f.bsi_tse.map(|_| TseStamp {
        provider: TseProviderKind::FiskalyCloudV2,
        tse_serial: "BSI-K-TR-0404-2026-UI".to_owned(),
        transaction_number: 1,
        signature_counter: 1,
        signature_value: "UI-TSE-STAMP".to_owned(),
        certified_bsi: true,
    });
    let ts = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let key = format!("ui:pos:{id}:{ts}");
    let inp = PosReceiptInput {
        amount_minor: amt,
        method,
        is_german_fiscal: true,
        tse,
    };
    let res = StateraDb::open(&st.db_path).and_then(|mut db| db.record_pos_sale(id, &key, 1900, &inp));
    match res {
        Ok((_, out)) => redirect_msg(&format!("POS Session #{id} sale: {out:?}")),
        Err(e) => redirect_msg(&format!("Error: {e}")),
    }
}

pub(crate) async fn ui_pos_close(
    State(st): State<AppState>,
    AxumPath(id): AxumPath<u64>,
) -> impl IntoResponse {
    let res = StateraDb::open(&st.db_path).and_then(|mut db| db.close_pos_session(id, 202_612));
    match res {
        Ok(r) => redirect_msg(&format!("POS Session #{id} close: {:?}", r.outcome)),
        Err(e) => redirect_msg(&format!("Error: {e}")),
    }
}

pub(crate) async fn ui_reserve(
    State(st): State<AppState>,
    Form(f): Form<ReserveForm>,
) -> impl IntoResponse {
    let res = StateraDb::open(&st.db_path).and_then(|mut db| {
        db.book_reservation(
            1,
            f.asset_id,
            f.asset_name.trim(),
            f.customer.trim(),
            f.start_ms,
            f.end_ms,
        )
    });
    match res {
        Ok(r) => redirect_msg(&format!("Reservation '{}': {:?}", f.asset_name, r.outcome)),
        Err(e) => redirect_msg(&format!("Error: {e}")),
    }
}

pub(crate) async fn ui_approve_proposal(
    State(st): State<AppState>,
    AxumPath(id): AxumPath<u64>,
) -> impl IntoResponse {
    let res = StateraDb::open(&st.db_path).and_then(|mut db| db.approve_proposal(id));
    match res {
        Ok(r) => redirect_msg(&format!("Approval #{id}: {:?}", r.outcome)),
        Err(e) => redirect_msg(&format!("Error: {e}")),
    }
}
