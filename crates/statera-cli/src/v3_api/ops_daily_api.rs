//! Daily Operations & Turnkey Self-Host HTTP Endpoints:
//! - Printable 80mm thermal `KassenSichV` guest receipts (`GET /api/v3/pos/receipts/{id}/print.html`)
//! - End-of-Day `Z-Abschluss` drawer cash count + variance + balanced `SKR03` Z-Report (`POST /api/v3/pos/sessions/z-close`)
//! - Printable `GoBD` `Z-Abschluss` summary (`GET /api/v3/pos/sessions/{id}/z-report.html`)
//! - 1-click hot consistent `SQLite` backup download (`GET /api/v3/backup/download`) with `SHA3-256` digest
//! - Guided in-browser Owner Setup Wizard (`POST /api/v3/onboarding/apply`)

use std::fmt::Write as _;

use axum::Json;
use axum::extract::{Path as AxumPath, State};
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{Html, IntoResponse, Response};
use chrono::Utc;
use serde::Deserialize;
use serde_json::json;
use statera_core::bank_drivers::{
    builtin_german_bank_drivers, detect_german_bank_from_iban,
};
use statera_core::banking::{Action, render_qr_svg};
use statera_core::pos::SessionState;
use statera_core::service_connectors::builtin_service_connectors;
use statera_pqc::sha3_256_hex;
use statera_store::slice2::current_period_id;

use crate::web::AppState;
use crate::web::auth::{AuthCtx, enforce_cedar, json_err, store_err_response};

fn esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn fmt_eur_minor(minor: u64) -> String {
    format!("{},{:02} €", minor / 100, minor % 100)
}

pub async fn api_v3_list_pos_receipts(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::ReadLedger, false) {
        return resp;
    }
    match st
        .pool
        .read(|db| db.list_recent_pos_receipts(session.active_company_id, 25))
    {
        Ok(receipts) => {
            (StatusCode::OK, Json(json!({ "ok": true, "receipts": receipts }))).into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

pub async fn api_v3_print_pos_receipt(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(id_str): AxumPath<String>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::ReadLedger, false) {
        return resp;
    }
    let cid = session.active_company_id;
    let target_id = if id_str == "latest" {
        None
    } else {
        match id_str.parse::<u64>() {
            Ok(v) => Some(v),
            Err(_) => return json_err(StatusCode::BAD_REQUEST, "invalid receipt id"),
        }
    };
    let fetched = st.pool.read(|db| {
        let comp = db.get_company(cid)?;
        let rec = db.get_pos_receipt_for_print(cid, target_id)?;
        Ok((comp, rec))
    });
    let Ok((comp, Some(rec))) = fetched else {
        return (
            StatusCode::NOT_FOUND,
            Html("<h1>No POS receipt found for this company yet.</h1>".to_owned()),
        )
            .into_response();
    };

    let denom = 10_000_u128 + u128::from(rec.vat_rate_bps);
    let net_u128 = (u128::from(rec.amount_minor) * 10_000 + (denom / 2)) / denom;
    let net_minor = u64::try_from(net_u128).unwrap_or(rec.amount_minor);
    let vat_minor = rec.amount_minor.saturating_sub(net_minor);
    let vat_pct = rec.vat_rate_bps / 100;
    let qr_payload = format!(
        "V0;{};Kassenbeleg-V1;Beleg^{}^{};{};{};{};{}",
        rec.tse_serial,
        rec.id,
        rec.amount_minor,
        rec.tse_tx_number,
        rec.tse_sig_counter,
        rec.created_at,
        &rec.tse_sig_value[..rec.tse_sig_value.len().min(48)]
    );
    let qr_svg = render_qr_svg(&qr_payload, 140).unwrap_or_default();
    let badge = if rec.certified_bsi {
        "<div class=\"ok\">✓ BSI-zertifizierte TSE-Signatur (KassenSichV)</div>"
    } else {
        "<div class=\"warn\">⚠ DEV-SANDBOX — Unzertifizierte Test-TSE</div>"
    };

    let mut html = String::with_capacity(2400);
    let _ = write!(
        html,
        "<!DOCTYPE html><html lang=\"de\"><head><meta charset=\"utf-8\">\
         <title>Beleg #{id} — {cname}</title>\
         <style>\
         @page{{size:80mm auto;margin:4mm}}\
         body{{font-family:'JetBrains Mono',ui-monospace,monospace;font-size:12px;color:#111;\
         background:#f4f3ef;margin:0;padding:18px;display:flex;flex-direction:column;align-items:center}}\
         .bon{{width:302px;background:#fff;padding:16px 14px;border:1px solid #ddd;border-radius:8px}}\
         .c{{text-align:center}}.b{{font-weight:800}}.hr{{border-top:1px dashed #444;margin:10px 0}}\
         .row{{display:flex;justify-content:space-between;margin:3px 0}}\
         .meta{{font-size:10.5px;color:#444;word-break:break-all;line-height:1.45}}\
         .ok{{color:#146c43;font-weight:700;margin-top:6px}}.warn{{color:#b45309;font-weight:700;margin-top:6px}}\
         .qr svg{{width:136px;height:136px;display:block;margin:8px auto}}\
         .noprint{{margin-bottom:12px;display:flex;gap:8px}}\
         button{{padding:8px 14px;border-radius:6px;border:1px solid #111;background:#111;color:#fff;cursor:pointer;font-weight:600}}\
         @media print{{body{{background:#fff;padding:0}}.bon{{border:0;width:100%;padding:0}}.noprint{{display:none}}}}\
         </style></head><body>\
         <div class=\"noprint\"><button onclick=\"window.print()\">80mm Bon drucken / PDF</button></div>\
         <div class=\"bon\">\
           <div class=\"c b\" style=\"font-size:15px\">{cname}</div>\
           <div class=\"c\" style=\"font-size:11px;color:#444\">{city} · USt-IdNr: {vat_id}</div>\
           <div class=\"hr\"></div>\
           <div class=\"row\"><span>Beleg-Nr.</span><strong>#{id}</strong></div>\
           <div class=\"row\"><span>Kassen-Sitzung</span><span>#{sid}</span></div>\
           <div class=\"row\"><span>Datum / Zeit</span><span>{ts}</span></div>\
           <div class=\"row\"><span>Zahlungsart</span><strong>{method}</strong></div>\
           <div class=\"hr\"></div>\
           <div class=\"row\"><span>Netto ({vat_pct}% MwSt)</span><span>{net}</span></div>\
           <div class=\"row\"><span>MwSt {vat_pct}%</span><span>{vat}</span></div>\
           <div class=\"row b\" style=\"font-size:15px;margin-top:6px\"><span>SUMME BRUTTO</span><span>{gross}</span></div>\
           <div class=\"hr\"></div>\
           <div class=\"meta\">\
             <div><strong>TSE-Anbieter:</strong> {prov}</div>\
             <div><strong>TSE-Seriennr.:</strong> {ser}</div>\
             <div><strong>TSE-Transaktion:</strong> #{tx_no} · Signaturzähler: {sc}</div>\
             <div><strong>Signatur:</strong> {sig}…</div>\
             {badge}\
           </div>\
           <div class=\"qr\">{qr_svg}</div>\
           <div class=\"c\" style=\"font-size:11px;margin-top:6px\">Vielen Dank für Ihren Besuch!</div>\
         </div></body></html>",
        id = rec.id,
        cname = esc(&comp.name),
        city = esc(&comp.city),
        vat_id = esc(if comp.vat_id.is_empty() { "—" } else { &comp.vat_id }),
        sid = rec.session_id,
        ts = esc(&rec.created_at),
        method = esc(&rec.method.to_ascii_uppercase()),
        vat_pct = vat_pct,
        net = fmt_eur_minor(net_minor),
        vat = fmt_eur_minor(vat_minor),
        gross = fmt_eur_minor(rec.amount_minor),
        prov = esc(&rec.tse_provider),
        ser = esc(&rec.tse_serial),
        tx_no = rec.tse_tx_number,
        sc = rec.tse_sig_counter,
        sig = esc(&rec.tse_sig_value[..rec.tse_sig_value.len().min(44)]),
        badge = badge,
        qr_svg = qr_svg,
    );
    (StatusCode::OK, Html(html)).into_response()
}

#[derive(Debug, Deserialize)]
pub struct ZCloseBody {
    #[serde(default)]
    pub session_id: Option<u64>,
    pub counted_cash_minor: u64,
    #[serde(default)]
    pub note: String,
    #[serde(default = "default_true")]
    pub reopen_next_shift: bool,
    #[serde(default)]
    pub next_opening_cash_minor: Option<u64>,
}
const fn default_true() -> bool {
    true
}

/// End-of-Day `Z-Abschluss`: computes drawer over/short variance, posts balanced `SKR03` Z-Report,
/// seals physical cash count into `ML-DSA-65` audit chain, and optionally opens the next shift.
pub async fn api_v3_pos_z_close(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(b): Json<ZCloseBody>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::MutateLedger, false) {
        return resp;
    }
    let cid = session.active_company_id;
    let period = current_period_id();
    let outcome = st.pool.write(|db| {
        let sessions = db.list_pos_sessions(cid)?;
        let target = if let Some(sid) = b.session_id {
            sessions.into_iter().find(|s| s.id == sid)
        } else {
            sessions
                .into_iter()
                .rev()
                .find(|s| s.state == SessionState::Opened)
        };
        let Some(open_s) = target else {
            return Err(statera_store::db::StoreError::NotFound(
                "no open POS session to close".to_owned(),
            ));
        };
        let expected_drawer = open_s.opening_cash_minor.saturating_add(open_s.cash_sales_minor);
        let variance_minor =
            db.record_z_drawer_count(cid, open_s.id, expected_drawer, b.counted_cash_minor, &b.note)?;
        let close_res = db.close_pos_session(open_s.id, period)?;
        let next_session_id = if b.reopen_next_shift {
            let next_float = b.next_opening_cash_minor.unwrap_or(open_s.opening_cash_minor);
            Some(db.open_pos_session(cid, next_float)?.id)
        } else {
            None
        };
        Ok((close_res, expected_drawer, variance_minor, next_session_id))
    });
    match outcome {
        Ok((res, expected_drawer, variance_minor, next_sid)) => {
            st.emit(
                "pos",
                &format!(
                    "Posted Z-Abschluss for session #{} (sales {}, variance {} ct)",
                    res.session_id,
                    fmt_eur_minor(res.total_sales_minor),
                    variance_minor
                ),
            );
            (
                StatusCode::OK,
                Json(json!({
                    "ok": true,
                    "session_id": res.session_id,
                    "outcome": format!("{:?}", res.outcome),
                    "total_sales_minor": res.total_sales_minor,
                    "expected_drawer_cash_minor": expected_drawer,
                    "counted_cash_minor": b.counted_cash_minor,
                    "variance_minor": variance_minor,
                    "z_report_move_id": res.z_report_move_id,
                    "next_session_id": next_sid,
                    "print_url": format!("/api/v3/pos/sessions/{}/z-report.html", res.session_id),
                })),
            )
                .into_response()
        }
        Err(e) => store_err_response(&e),
    }
}

pub async fn api_v3_print_z_report(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    AxumPath(session_id): AxumPath<u64>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::ReadLedger, false) {
        return resp;
    }
    let cid = session.active_company_id;
    let data = st.pool.read(|db| {
        let comp = db.get_company(cid)?;
        let s = db
            .list_pos_sessions(cid)?
            .into_iter()
            .find(|x| x.id == session_id);
        Ok((comp, s))
    });
    let Ok((comp, Some(s))) = data else {
        return (StatusCode::NOT_FOUND, Html("<h1>POS session not found.</h1>".to_owned()))
            .into_response();
    };
    let total = s.cash_sales_minor.saturating_add(s.card_sales_minor);
    let expected = s.opening_cash_minor.saturating_add(s.cash_sales_minor);
    let html = format!(
        "<!DOCTYPE html><html lang=\"de\"><head><meta charset=\"utf-8\">\
         <title>Z-Abschluss #{id} — {cname}</title>\
         <style>\
         body{{font-family:'JetBrains Mono',ui-monospace,monospace;font-size:12.5px;color:#111;background:#f4f3ef;padding:24px;display:flex;flex-direction:column;align-items:center}}\
         .sheet{{width:340px;background:#fff;padding:18px;border:1px solid #ddd;border-radius:8px}}\
         .row{{display:flex;justify-content:space-between;margin:5px 0}}.hr{{border-top:1px dashed #444;margin:10px 0}}\
         button{{margin-bottom:12px;padding:8px 14px;border-radius:6px;border:1px solid #111;background:#111;color:#fff;cursor:pointer}}\
         @media print{{body{{background:#fff;padding:0}}button{{display:none}}.sheet{{border:0;width:100%}}}}\
         </style></head><body>\
         <button onclick=\"window.print()\">Z-Abschluss drucken / PDF</button>\
         <div class=\"sheet\">\
           <div style=\"text-align:center;font-weight:800;font-size:15px\">{cname}</div>\
           <div style=\"text-align:center;font-size:11px;color:#444\">GoBD Kassen-Tagesabschluss (Z-Bon)</div>\
           <div class=\"hr\"></div>\
           <div class=\"row\"><span>Z-Sitzung</span><strong>#{id}</strong></div>\
           <div class=\"row\"><span>Status</span><strong>{state:?}</strong></div>\
           <div class=\"row\"><span>Anfangsbestand Kasse</span><span>{open}</span></div>\
           <div class=\"row\"><span>Bar-Umsatz (SKR03 1000)</span><span>{cash}</span></div>\
           <div class=\"row\"><span>EC/Karten-Umsatz (SKR03 1200)</span><span>{card}</span></div>\
           <div class=\"hr\"></div>\
           <div class=\"row\" style=\"font-weight:800;font-size:14px\"><span>GESAMTUMSATZ</span><span>{total}</span></div>\
           <div class=\"row\"><span>Soll-Kassenbestand</span><strong>{expected}</strong></div>\
           <div class=\"row\"><span>Z-Buchung verbucht</span><span>{posted}</span></div>\
           <div class=\"hr\"></div>\
           <div style=\"font-size:11px;color:#444\">Erzeugt: {now} · GoBD-Kette ML-DSA-65 gesichert</div>\
         </div></body></html>",
        id = s.id,
        cname = esc(&comp.name),
        state = s.state,
        open = fmt_eur_minor(s.opening_cash_minor),
        cash = fmt_eur_minor(s.cash_sales_minor),
        card = fmt_eur_minor(s.card_sales_minor),
        total = fmt_eur_minor(total),
        expected = fmt_eur_minor(expected),
        posted = if s.z_report_posted { "Ja (SKR03 gebucht)" } else { "Offen" },
        now = Utc::now().to_rfc3339(),
    );
    (StatusCode::OK, Html(html)).into_response()
}

/// 1-click hot consistent `SQLite` backup (`VACUUM INTO`) with `SHA3-256` integrity header.
pub async fn api_v3_backup_download(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
) -> Response {
    if let Err(resp) = enforce_cedar(&session, Action::MutateLedger, false) {
        return resp;
    }
    let stamp = Utc::now().format("%Y%m%d-%H%M%S");
    let tmp_path = std::env::temp_dir().join(format!(
        "statera-hot-backup-{}-{}.sqlite",
        std::process::id(),
        stamp
    ));
    let snap_res = st.pool.write(|db| {
        let ver = db.verify_all()?;
        db.snapshot_consistent(&tmp_path)?;
        Ok(ver.audit_entries_verified)
    });
    let audit_links = match snap_res {
        Ok(n) => n,
        Err(e) => {
            let _ = std::fs::remove_file(&tmp_path);
            return store_err_response(&e);
        }
    };
    let bytes = match std::fs::read(&tmp_path) {
        Ok(b) => {
            let _ = std::fs::remove_file(&tmp_path);
            b
        }
        Err(e) => {
            let _ = std::fs::remove_file(&tmp_path);
            return json_err(StatusCode::INTERNAL_SERVER_ERROR, format!("read snapshot: {e}"));
        }
    };
    let sha3_hex = sha3_256_hex(&bytes);
    let fname = format!("attachment; filename=\"statera-backup-{stamp}.sqlite\"");
    let mut resp = Response::new(axum::body::Body::from(bytes));
    *resp.status_mut() = StatusCode::OK;
    let h = resp.headers_mut();
    h.insert(header::CONTENT_TYPE, HeaderValue::from_static("application/x-sqlite3"));
    if let Ok(v) = HeaderValue::from_str(&fname) {
        h.insert(header::CONTENT_DISPOSITION, v);
    }
    if let Ok(v) = HeaderValue::from_str(&sha3_hex) {
        h.insert("x-statera-sha3-256", v);
    }
    if let Ok(v) = HeaderValue::from_str(&audit_links.to_string()) {
        h.insert("x-statera-audit-links", v);
    }
    resp
}

#[derive(Debug, Deserialize)]
pub struct OnboardingApplyBody {
    pub company_name: String,
    #[serde(default)]
    pub legal_form: String,
    #[serde(default)]
    pub vat_id: String,
    #[serde(default)]
    pub city: String,
    #[serde(default)]
    pub iban: String,
    #[serde(default)]
    pub profile_slug: String,
    #[serde(default)]
    pub ai_provider_slug: String,
}

/// Guided in-browser Owner Setup Wizard: sets company profile, vertical modules, auto-detected German bank, and BYO-AI in 1 click.
pub async fn api_v3_onboarding_apply(
    State(st): State<AppState>,
    AuthCtx(session): AuthCtx,
    Json(b): Json<OnboardingApplyBody>,
) -> impl IntoResponse {
    if let Err(resp) = enforce_cedar(&session, Action::MutateLedger, false) {
        return resp;
    }
    let cid = session.active_company_id;
    let res = st.pool.write(|db| {
        let comp = db.update_company_profile(
            cid,
            &b.company_name,
            if b.legal_form.trim().is_empty() { "GmbH" } else { &b.legal_form },
            &b.vat_id,
            &b.iban,
            &b.city,
        )?;
        let mut applied_profile = None;
        if !b.profile_slug.trim().is_empty() {
            db.apply_vertical_profile(cid, b.profile_slug.trim())?;
            applied_profile = Some(b.profile_slug.trim().to_owned());
        }
        let mut detected_bank = None;
        let clean_iban = b.iban.trim();
        if !clean_iban.is_empty() {
            let det = detect_german_bank_from_iban(clean_iban);
            if det.iban_valid_checksum
                && !det.matched_slug.is_empty()
                && let Some(manifest) = builtin_german_bank_drivers()
                    .into_iter()
                    .find(|d| d.slug == det.matched_slug)
            {
                let _ = db.install_bank_driver(cid, &manifest, "bundled", "", b"", true);
                detected_bank = Some(manifest.name);
            }
        }
        let mut active_ai = None;
        if !b.ai_provider_slug.trim().is_empty()
            && let Some(svc) = builtin_service_connectors()
                .into_iter()
                .find(|s| s.slug == b.ai_provider_slug.trim())
        {
            let _ = db.upsert_service_connector(
                cid,
                &svc,
                "bundled",
                "",
                "{}",
                false,
                true,
                true,
            );
            active_ai = Some(svc.name);
        }
        Ok((comp, applied_profile, detected_bank, active_ai))
    });
    match res {
        Ok((comp, profile, bank, ai)) => {
            st.emit("security", &format!("Owner Setup Wizard applied for '{}'", comp.name));
            (
                StatusCode::OK,
                Json(json!({
                    "ok": true,
                    "company": comp,
                    "applied_profile": profile,
                    "auto_installed_bank": bank,
                    "activated_ai": ai,
                })),
            )
                .into_response()
        }
        Err(e) => store_err_response(&e),
    }
}
