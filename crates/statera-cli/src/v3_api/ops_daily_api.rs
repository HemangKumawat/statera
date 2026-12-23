//! Daily Operations HTTP Endpoints:
//! - Printable 80mm thermal `KassenSichV` guest receipts (`GET /api/v3/pos/receipts/{id}/print.html`)
//! - End-of-Day `Z-Abschluss` drawer cash count + variance + balanced `SKR03` Z-Report (`POST /api/v3/pos/sessions/z-close`)
//! - Printable `GoBD` `Z-Abschluss` summary (`GET /api/v3/pos/sessions/{id}/z-report.html`)

use std::fmt::Write as _;

use axum::Json;
use axum::extract::{Path as AxumPath, State};
use axum::http::StatusCode;
use axum::response::{Html, IntoResponse};
use chrono::Utc;
use serde::Deserialize;
use serde_json::json;
use statera_core::banking::{Action, render_qr_svg_with_label};
use statera_core::pos::SessionState;
use statera_store::slice2::current_period_id;

use crate::web::AppState;
use crate::web::auth::{AuthCtx, deny_venue_scoped, enforce_cedar, json_err, store_err_response};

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
    if session.role == statera_core::banking::Role::AiAgent {
        return json_err(StatusCode::FORBIDDEN, "AI agent scope excludes operational POS receipts");
    }
    if enforce_cedar(&session, Action::ReadLedger, false).is_err()
        && enforce_cedar(&session, Action::RingPos, false).is_err()
    {
        return json_err(StatusCode::FORBIDDEN, "POS receipts require ledger or cashier POS access");
    }
    if let Err(resp) = deny_venue_scoped(&session, "company-wide POS receipt log") { return resp; }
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
    if session.role == statera_core::banking::Role::AiAgent {
        return json_err(StatusCode::FORBIDDEN, "AI agent scope excludes operational POS receipt printing");
    }
    if enforce_cedar(&session, Action::ReadLedger, false).is_err()
        && enforce_cedar(&session, Action::RingPos, false).is_err()
    {
        return json_err(StatusCode::FORBIDDEN, "Receipt printing requires ledger or cashier POS access");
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
    let allowed_venues = session.allowed_venues;
    let fetched = st.pool.read(|db| {
        let comp = db.get_company(cid)?;
        let rec = db.get_pos_receipt_for_print_scoped(cid, target_id, &allowed_venues)?;
        Ok((comp, rec))
    });
    let Ok((comp, Some(rec))) = fetched else {
        return (
            StatusCode::NOT_FOUND,
            Html("<h1>Kein Kassenbeleg für diesen Mandanten gefunden.</h1>".to_owned()),
        )
            .into_response();
    };

    let denom = 10_000_u128 + u128::from(rec.vat_rate_bps);
    let net_u128 = (u128::from(rec.amount_minor) * 10_000 + (denom / 2)) / denom;
    let net_minor = u64::try_from(net_u128).unwrap_or(rec.amount_minor);
    let vat_minor = rec.amount_minor.saturating_sub(net_minor);
    let vat_pct = rec.vat_rate_bps / 100;
    let sig_qr: String = rec.tse_sig_value.chars().take(48).collect();
    let qr_payload = format!(
        "V0;{};Kassenbeleg-V1;Beleg^{}^{};{};{};{};{}",
        rec.tse_serial,
        rec.id,
        rec.amount_minor,
        rec.tse_tx_number,
        rec.tse_sig_counter,
        rec.created_at,
        sig_qr
    );
    let qr_svg = render_qr_svg_with_label(&qr_payload, 140, "KassenSichV TSE Beleg-QR").unwrap_or_default();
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
        method = esc(match rec.method.to_ascii_lowercase().as_str() {
            "cash" => "Bar",
            "card" => "EC / Karte",
            "voucher" => "Gutschein",
            "mixed" | "split" => "Gemischt",
            other => other,
        }),
        vat_pct = vat_pct,
        net = fmt_eur_minor(net_minor),
        vat = fmt_eur_minor(vat_minor),
        gross = fmt_eur_minor(rec.amount_minor),
        prov = esc(match rec.tse_provider.as_str() {
            "fiskaly_cloud_v2" => "Fiskaly Cloud TSE v2",
            "swissbit_local" => "Swissbit Hardware-TSE",
            "sandbox_unverified" => "Sandbox (Testbetrieb)",
            other => other,
        }),
        ser = esc(&rec.tse_serial),
        tx_no = rec.tse_tx_number,
        sc = rec.tse_sig_counter,
        sig = esc(&rec.tse_sig_value.chars().take(44).collect::<String>()),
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
    if let Err(resp) = enforce_cedar(&session, Action::MutateLedger, false) { return resp; }
    if let Err(resp) = deny_venue_scoped(&session, "POS Z-report close") { return resp; }
    let cid = session.active_company_id;
    let period = current_period_id();
    let outcome = st.pool.write(|db| {
        db.run_atomic_tx("pos_z_close", |db| {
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
            if open_s.state != SessionState::Opened {
                return Err(statera_store::db::StoreError::Conflict(format!(
                    "POS session #{} is already closed",
                    open_s.id
                )));
            }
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
        })
    });
    match outcome {
        Ok((res, expected_drawer, variance_minor, next_sid)) => {
            st.emit_for(
                cid,
                "accounting",
                &format!("Posted Z-Abschluss for session #{}", res.session_id),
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
    if session.role == statera_core::banking::Role::AiAgent {
        return json_err(StatusCode::FORBIDDEN, "AI agent scope excludes operational POS Z-reports");
    }
    if let Err(resp) = enforce_cedar(&session, Action::ReadLedger, false) { return resp; }
    if let Err(resp) = deny_venue_scoped(&session, "POS Z-report print") { return resp; }
    let cid = session.active_company_id;
    let data = st.pool.read(|db| {
        let comp = db.get_company(cid)?;
        let ca = db.chart_accounts(cid)?;
        let s = db
            .list_pos_sessions(cid)?
            .into_iter()
            .find(|x| x.id == session_id);
        Ok((comp, ca, s))
    });
    let Ok((comp, ca, Some(s))) = data else {
        return (StatusCode::NOT_FOUND, Html("<h1>Kassensitzung nicht gefunden.</h1>".to_owned()))
            .into_response();
    };
    let chart_label = match comp.preset.to_ascii_lowercase().as_str() {
        "skr04" | "gmbh_skr04" => "SKR04",
        "skr42" | "ngo_skr42" => "SKR42",
        "uni_drittmittel" => "Uni-Drittmittel",
        _ => "SKR03",
    };
    let posted_label = if s.z_report_posted {
        format!("Ja ({chart_label} gebucht)")
    } else {
        "Offen".to_owned()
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
           <div class=\"row\"><span>Status</span><strong>{state}</strong></div>\
           <div class=\"row\"><span>Anfangsbestand Kasse</span><span>{open}</span></div>\
           <div class=\"row\"><span>Bar-Umsatz ({chart} {cash_code})</span><span>{cash}</span></div>\
           <div class=\"row\"><span>EC/Karten-Umsatz ({chart} {bank_code})</span><span>{card}</span></div>\
           <div class=\"hr\"></div>\
           <div class=\"row\" style=\"font-weight:800;font-size:14px\"><span>GESAMTUMSATZ</span><span>{total}</span></div>\
           <div class=\"row\"><span>Soll-Kassenbestand</span><strong>{expected}</strong></div>\
           <div class=\"row\"><span>Z-Buchung verbucht</span><span>{posted}</span></div>\
           <div class=\"hr\"></div>\
           <div style=\"font-size:11px;color:#444\">Erzeugt: {now} · GoBD-Prüfkette kryptografisch signiert</div>\
         </div></body></html>",
        id = s.id,
        cname = esc(&comp.name),
        state = match s.state {
            statera_core::pos::SessionState::Opened => "Geöffnet",
            statera_core::pos::SessionState::Closed => "Abgeschlossen",
            statera_core::pos::SessionState::OpeningControl => "Kassenöffnung",
        },
        open = fmt_eur_minor(s.opening_cash_minor),
        chart = chart_label,
        cash_code = ca.cash,
        bank_code = ca.bank,
        cash = fmt_eur_minor(s.cash_sales_minor),
        card = fmt_eur_minor(s.card_sales_minor),
        total = fmt_eur_minor(total),
        expected = fmt_eur_minor(expected),
        posted = posted_label,
        now = Utc::now().to_rfc3339(),
    );
    (StatusCode::OK, Html(html)).into_response()
}
