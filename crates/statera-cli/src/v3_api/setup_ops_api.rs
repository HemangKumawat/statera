//! Zero-SSH Day-1 Setup HTTP endpoints for clean installs:
//! - `POST /api/v3/company/letterhead` (§ 35a `GmbHG` letterhead + Steuerberater `Beraternummer`/`Mandantennummer`/`Steuernummer`)
//! - `POST /api/v3/venues/spaces` (create/update rooms, halls, or bookable spaces in UI)
//! - `POST /api/v3/pos/tables` (create/update POS floorplan tables in UI)
//! - `POST /api/v3/auth/totp/enroll` (self-service RFC 6238 TOTP secret enrollment for SEPA step-up)

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::routing::{get, post};
use axum::Router;
use serde::Deserialize;
use serde_json::json;
use statera_core::banking::{Action, Role};

use crate::web::AppState;
use crate::web::auth::{
    AuthCtx, deny_venue_scoped, enforce_cedar, enforce_module_enabled, json_err, store_err_response,
};

pub(super) fn router() -> Router<AppState> {
    Router::new()
        .route("/api/v3/company/letterhead", post(api_v3_update_letterhead))
        .route("/api/v3/venues/spaces", post(api_v3_upsert_venue_space))
        .route("/api/v3/pos/tables", post(api_v3_upsert_pos_table))
        .route("/api/v3/auth/totp/enroll", post(api_v3_enroll_totp))
        .route("/api/v3/auth/totp/confirm", post(api_v3_confirm_totp))
        .route("/api/v3/search", get(super::global_search::api_v3_global_search))
        .route("/api/v3/export/contacts.xlsx", get(super::xlsx_api::api_v3_export_contacts_xlsx))
        .route("/api/v3/import/contacts.xlsx", post(super::xlsx_api::api_v3_import_contacts_xlsx).layer(axum::extract::DefaultBodyLimit::max(10 * 1024 * 1024)))
        .route("/api/v3/export/accounting.xlsx", get(super::xlsx_api::api_v3_export_accounting_xlsx))
        .route("/api/v3/export/banquet.xlsx", get(super::xlsx_api::api_v3_export_banquet_xlsx))
        .route("/api/v3/export/banquet.csv", get(super::xlsx_api::api_v3_export_banquet_csv))
        .route("/api/v3/export/inventory.xlsx", get(super::xlsx_api::api_v3_export_inventory_xlsx))
        .route("/api/v3/crm/contacts/{id}/leitweg", post(super::crm::api_v3_set_contact_leitweg))
        .route("/api/v3/ai/generative-ui", post(super::generative_ui_api::api_v3_generative_ui))
        .route("/api/v3/ai/generative-ui/saved", get(super::generative_ui_api::api_v3_list_saved_surfaces).post(super::generative_ui_api::api_v3_save_surface))
        .route("/api/v3/ai/generative-ui/saved/{id}", axum::routing::delete(super::generative_ui_api::api_v3_delete_saved_surface).patch(super::generative_ui_api::api_v3_patch_saved_surface))
        .merge(super::mahnung_einvoice_api::router())
        .merge(super::banquet_v17_api::router())
        .merge(super::hospitality_v17_ops::router())
        .merge(super::menu_public_api::protected_router())
}

#[derive(Debug, Deserialize)]
struct LetterheadBody {
    #[serde(default)] street: Option<String>,
    #[serde(default)] postal_code: Option<String>,
    #[serde(default)] city: Option<String>,
    #[serde(default)] phone: Option<String>,
    #[serde(default)] email: Option<String>,
    #[serde(default)] hrb_ref: Option<String>,
    #[serde(default)] legal_footer: Option<String>,
    #[serde(default)] managing_director: Option<String>,
    #[serde(default)] registry_court: Option<String>,
    #[serde(default)] beraternummer: Option<String>,
    #[serde(default)] mandantennummer: Option<String>,
    #[serde(default)] steuernummer: Option<String>,
    #[serde(default)] voucher_liability_account: Option<u64>,
}

async fn api_v3_update_letterhead(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(b): Json<LetterheadBody>,
) -> impl IntoResponse {
    if session.role != Role::Owner || !session.allowed_venues.is_empty() {
        return json_err(StatusCode::FORBIDDEN, "Only unscoped Owner may update statutory letterhead & tax IDs");
    }
    if let Err(r) = enforce_cedar(&session, Action::MutateLedger, false) { return r; }
    let cid = session.active_company_id;
    let actor = session.user_email;
    match st.pool.write(|db| {
        db.run_atomic_tx("update_letterhead", |db| {
            let cur = db.get_company(cid)?;
            let pick = |v: Option<&str>, prev: &str| v.map_or_else(|| prev.to_owned(), |s| s.trim().to_owned());
            let hrb = b.hrb_ref.as_deref().or(b.legal_footer.as_deref()).map_or_else(|| cur.hrb_ref.clone(), |s| s.trim().to_owned());
            if let Some(city_in) = b.city.as_deref()
                && city_in.trim() != cur.city
            {
                let _ = db.update_company_profile(cid, &cur.name, &cur.legal_form, &cur.vat_id, &cur.iban, city_in.trim())?;
            }
            let _ = db.update_company_letterhead(
                cid,
                &pick(b.street.as_deref(), &cur.street),
                &pick(b.postal_code.as_deref(), &cur.postal_code),
                &pick(b.phone.as_deref(), &cur.phone),
                &pick(b.email.as_deref(), &cur.email),
                &hrb,
                &pick(b.managing_director.as_deref(), &cur.managing_director),
                &pick(b.registry_court.as_deref(), &cur.registry_court),
            )?;
            if let Some(vch_acct) = b.voucher_liability_account {
                db.update_company_voucher_liability_account(cid, vch_acct)?;
            }
            let updated = db.update_company_tax_ids(
                cid,
                &pick(b.beraternummer.as_deref(), &cur.beraternummer),
                &pick(b.mandantennummer.as_deref(), &cur.mandantennummer),
                &pick(b.steuernummer.as_deref(), &cur.steuernummer),
            )?;
            let audit = format!(
                "company.letterhead_updated|cid={cid}|actor={actor}|hrb={}|stnr={}|bnr={}|mnr={}",
                updated.hrb_ref, updated.steuernummer, updated.beraternummer, updated.mandantennummer
            );
            let _ = db.record_audit_event("company.letterhead_updated", &audit)?;
            Ok(updated)
        })
    }) {
        Ok(company) => {
            st.emit_for(cid, "accounting", &format!("Updated letterhead & tax IDs for '{}'", company.name));
            (StatusCode::OK, Json(json!({ "ok": true, "company": company }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
struct UpsertVenueSpaceBody {
    venue_name: String,
    room_name: String,
    #[serde(alias = "capacity", default = "default_seated")] capacity_seated: u64,
    #[serde(default)] capacity_standing: u64,
    #[serde(default)] notes: String,
}

const fn default_seated() -> u64 { 20 }

async fn api_v3_upsert_venue_space(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(b): Json<UpsertVenueSpaceBody>,
) -> impl IntoResponse {
    if !matches!(session.role, Role::Owner | Role::Manager) {
        return json_err(StatusCode::FORBIDDEN, "Managing rooms/spaces requires Owner or Manager role");
    }
    if let Err(r) = deny_venue_scoped(&session, "venue space management") { return r; }
    let cid = session.active_company_id;
    if let Err(r) = enforce_module_enabled(&st, cid, "banquet-events") { return r; }
    if b.venue_name.trim().is_empty() || b.room_name.trim().is_empty() {
        return json_err(StatusCode::BAD_REQUEST, "venue_name and room_name are required");
    }
    match st.pool.write(|db| {
        db.add_venue_space(cid, b.venue_name.trim(), b.room_name.trim(), b.capacity_seated.max(1), b.capacity_standing, b.notes.trim())
    }) {
        Ok(space) => {
            st.emit_for_venue(cid, &space.venue_name, "banquet", &format!("Saved space '{}' ({})", space.room_name, space.venue_name));
            (StatusCode::CREATED, Json(json!({ "ok": true, "space": space }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

#[derive(Debug, Deserialize)]
struct UpsertPosTableBody {
    venue_name: String,
    #[serde(default = "default_floor")] floor_name: String,
    #[serde(default)] table_number: u64,
    #[serde(default, alias = "table_code")] label: String,
    #[serde(default = "default_seats")] seats: u64,
    #[serde(default = "default_pos")] x_pct: u64,
    #[serde(default = "default_pos")] y_pct: u64,
    #[serde(default = "default_shape")] shape: String,
}

fn default_floor() -> String { "Main Floor".to_owned() }
const fn default_seats() -> u64 { 4 }
const fn default_pos() -> u64 { 25 }
fn default_shape() -> String { "rect".to_owned() }

async fn api_v3_upsert_pos_table(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(b): Json<UpsertPosTableBody>,
) -> impl IntoResponse {
    if !matches!(session.role, Role::Owner | Role::Manager) {
        return json_err(StatusCode::FORBIDDEN, "Managing POS tables requires Owner or Manager role");
    }
    if let Err(r) = deny_venue_scoped(&session, "POS table setup") { return r; }
    let cid = session.active_company_id;
    if let Err(r) = enforce_module_enabled(&st, cid, "hospitality-pos") { return r; }
    if b.venue_name.trim().is_empty() || (b.table_number == 0 && b.label.trim().is_empty()) {
        return json_err(StatusCode::BAD_REQUEST, "venue_name and table_number or table_code are required");
    }
    let parsed_digits: u64 = b.label.chars().filter(char::is_ascii_digit).collect::<String>().parse().unwrap_or(0);
    let cid_copy = cid;
    match st.pool.write(|db| {
        let num = if b.table_number > 0 {
            b.table_number
        } else if parsed_digits > 0 {
            parsed_digits
        } else {
            db.list_pos_tables(cid_copy)?
                .into_iter()
                .map(|t| t.table_number)
                .max()
                .unwrap_or(0)
                .saturating_add(1)
        };
        let lbl = if b.label.trim().is_empty() { format!("T{num}") } else { b.label.trim().to_owned() };
        let id = db.upsert_pos_table(
            cid_copy, b.venue_name.trim(), b.floor_name.trim(), num, &lbl,
            b.seats.clamp(1, 60), b.x_pct.clamp(5, 95), b.y_pct.clamp(5, 95), b.shape.trim(),
        )?;
        Ok((id, lbl, num))
    }) {
        Ok((id, lbl, num)) => {
            st.emit_for_venue(cid, b.venue_name.trim(), "pos", &format!("Saved POS table {lbl} (#{id})"));
            (StatusCode::CREATED, Json(json!({ "ok": true, "table_id": id, "table_number": num, "label": lbl }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

fn encode_base32_rfc4648(bytes: &[u8]) -> String {
    const ALPHA: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";
    let mut out = String::new();
    let mut bits = 0_u32;
    let mut val = 0_u32;
    for &b in bytes {
        val = (val << 8) | u32::from(b);
        bits += 8;
        while bits >= 5 {
            bits -= 5;
            let idx = usize::try_from((val >> bits) & 0x1f).unwrap_or(0);
            out.push(char::from(ALPHA[idx]));
        }
    }
    if bits > 0 {
        let idx = usize::try_from((val << (5 - bits)) & 0x1f).unwrap_or(0);
        out.push(char::from(ALPHA[idx]));
    }
    out
}

#[derive(Debug, Default, Deserialize)]
struct TotpEnrollBody {
    #[serde(default)]
    stepup_token: Option<String>,
    #[serde(default)]
    current_totp_code: Option<String>,
}

#[derive(Debug, Deserialize)]
struct TotpConfirmBody {
    code: String,
}

async fn api_v3_enroll_totp(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    body: Option<Json<TotpEnrollBody>>,
) -> impl IntoResponse {
    if !matches!(session.role, Role::Owner | Role::Manager) {
        return json_err(StatusCode::FORBIDDEN, "TOTP enrollment requires Owner or Manager role");
    }
    let b = body.map(|j| j.0).unwrap_or_default();
    let Ok(secret_hex) = statera_pqc::random_token_hex(20) else {
        return json_err(StatusCode::INTERNAL_SERVER_ERROR, "CSPRNG failed");
    };
    let Ok(raw_bytes) = hex::decode(&secret_hex) else {
        return json_err(StatusCode::INTERNAL_SERVER_ERROR, "TOTP hex decode failed");
    };
    let b32 = encode_base32_rfc4648(&raw_bytes);
    let email = session.user_email;
    let cid = session.active_company_id;
    let ph = statera_pqc::sha3_256_hex(format!("enroll_totp|{}", email.to_ascii_lowercase()).as_bytes());
    let stage_res = st.pool.write(|db| {
        let has_passkey = db.user_has_enrolled_passkey(&email)?;
        let has_totp = db.has_totp_enrolled(&email);
        if has_passkey || has_totp {
            let stepup_ok = if let Some(tok) = b.stepup_token.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                db.consume_stepup_token_strict(tok, &email, "enroll_totp", &ph)?
            } else if !has_passkey
                && has_totp
                && let Some(code) = b.current_totp_code.as_deref().map(str::trim).filter(|s| !s.is_empty())
            {
                let minted = db.verify_totp_and_mint_stepup(&email, code, "enroll_totp", &ph)?;
                db.consume_stepup_token_strict(&minted, &email, "enroll_totp", &ph)?
            } else {
                false
            };
            if !stepup_ok {
                return Err(statera_store::db::StoreError::Forbidden(
                    "Step-up verification is required before enrolling or rotating TOTP when a passkey or authenticator is already active".to_owned(),
                ));
            }
        }
        db.stage_pending_totp_secret(&email, &secret_hex)
    });
    match stage_res {
        Ok(()) => {
            let encoded_email: String = email
                .bytes()
                .map(|c| match c {
                    b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' | b'@' => {
                        char::from(c).to_string()
                    }
                    _ => format!("%{c:02X}"),
                })
                .collect();
            let otpauth = format!("otpauth://totp/Statera:{encoded_email}?secret={b32}&issuer=Statera&digits=6&period=30");
            let qr_svg = statera_core::banking::render_qr_svg_with_label(&otpauth, 180, "Authenticator TOTP QR Code").unwrap_or_default();
            st.emit_for(cid, "security", "Staged pending TOTP authenticator enrollment (awaiting 6-digit code confirmation)");
            (StatusCode::OK, Json(json!({ "ok": true, "pending_confirmation": true, "secret_base32": b32, "otpauth_uri": otpauth, "qr_svg": qr_svg }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

async fn api_v3_confirm_totp(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(b): Json<TotpConfirmBody>,
) -> impl IntoResponse {
    if !matches!(session.role, Role::Owner | Role::Manager) {
        return json_err(StatusCode::FORBIDDEN, "TOTP confirmation requires Owner or Manager role");
    }
    let email = session.user_email;
    let cid = session.active_company_id;
    match st.pool.write(|db| db.confirm_pending_totp_secret(&email, &b.code)) {
        Ok(()) => {
            st.emit_for(cid, "security", "Confirmed and activated TOTP step-up key");
            (StatusCode::OK, Json(json!({ "ok": true, "totp_enrolled": true }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}
