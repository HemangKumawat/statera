//! Native `/json/2/<model>/<method>` Bearer-Authenticated API & `/web/version`
//! implementing `docs/re/04-pons-orm-views-transpiler.md` §6 and `proof/PonsStaticSafety.lean`.
//!
//! All mutations are strictly company-scoped (`D7`) via `DbPool` (`D16`).

use axum::Json;
use axum::extract::{Path as AxumPath, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::IntoResponse;
use serde_json::{Value, json};
use statera_core::banking::{Action, PolicyDecision, Role, eval_role_policy};
use statera_core::pons_inspect::{Json2AuthDecision, check_json2_auth};
use statera_store::db::StoreError;

use crate::web::AppState;

/// Canonical PII, HR, operational, workflow, and Ring-2 `x_*` model classifier shared across
/// `/json/2/` and HTTP MCP (`statera_query`) so external fiscal roles, `AiAgent`, and `readonly`
/// tokens cannot bypass PII walls.
pub(crate) fn is_restricted_model(model: &str) -> bool {
    model.starts_with("x_")
        || matches!(
            model,
            "crm.contact"
                | "res.partner"
                | "crm.lead"
                | "crm.opportunity"
                | "inbox.message"
                | "hr.employee"
                | "team.shift"
                | "staff.shift"
                | "reservations.booking"
                | "delivery.order"
                | "banquet.booking"
                | "pos.table"
                | "pos.menu_item"
                | "product.product"
                | "rental.reservation"
                | "subscription.contract"
                | "fleet.vehicle"
                | "repair.order"
                | "omarchy.workflow"
                | "agent.note"
        )
}

/// Redact PII fields for `Role::AiAgent` (Cedar `ExportPii = Deny`) across REST, `/json/2/`, bootstrap & MCP.
pub(crate) fn redact_ai_order(o: &mut statera_store::slice34::OrderRow) { "[redacted]".clone_into(&mut o.buyer_name); o.buyer_vat.clear(); }
pub(crate) fn redact_ai_vendor_bill(b: &mut statera_store::slice10::VendorBillRow) { "[redacted]".clone_into(&mut b.supplier_name); b.supplier_iban.clear(); }
pub(crate) fn redact_ai_journal_move(m: &mut statera_core::ledger::JournalMove) {
    m.reference = format!("MOVE-{}", m.id);
    for l in &mut m.lines { "[redacted]".clone_into(&mut l.label); }
}
pub(crate) fn redact_ai_bank_tx(t: &mut statera_store::slice8::BankTxRow) {
    "[redacted]".clone_into(&mut t.bank_account);
    "[redacted]".clone_into(&mut t.remittance_info);
    if !t.matched_ref.is_empty() { "[redacted]".clone_into(&mut t.matched_ref); }
}
pub(crate) fn redact_ai_doc(d: &mut statera_store::slice8::DocVaultRow) {
    "[redacted]".clone_into(&mut d.counterparty);
    "[redacted]".clone_into(&mut d.summary);
    "[redacted]".clone_into(&mut d.original_name);
    d.canonical_filename = format!("doc-{}.redacted", d.id);
    d.canonical_rel_path = format!("redacted/doc-{}", d.id);
}
pub(crate) fn redact_ai_company_json(obj: &mut serde_json::Map<String, Value>) {
    for f in ["managing_director", "email", "phone", "street", "postal_code", "iban", "bic", "steuernummer", "beraternummer", "mandantennummer"] {
        if obj.contains_key(f) { obj.insert(f.to_owned(), json!("")); }
    }
    if obj.contains_key("totp_enrolled") { obj.insert("totp_enrolled".to_owned(), json!(false)); }
}
pub(crate) fn redact_ai_json_rows(model: &str, rows: &mut [Value]) {
    for r in rows {
        let Some(obj) = r.as_object_mut() else { continue };
        match model {
            "sale.order" => { obj.insert("buyer_name".to_owned(), json!("[redacted]")); obj.insert("buyer_vat".to_owned(), json!("")); }
            "vendor.bill" => { obj.insert("supplier_name".to_owned(), json!("[redacted]")); obj.insert("supplier_iban".to_owned(), json!("")); }
            "account.move" => {
                let id = obj.get("id").and_then(Value::as_u64).unwrap_or(0);
                obj.insert("reference".to_owned(), json!(format!("MOVE-{id}")));
                if let Some(lines) = obj.get_mut("lines").and_then(Value::as_array_mut) {
                    for l in lines { if let Some(lo) = l.as_object_mut() { lo.insert("label".to_owned(), json!("[redacted]")); } }
                }
            }
            "bank.transaction" => {
                obj.insert("bank_account".to_owned(), json!("[redacted]"));
                obj.insert("remittance_info".to_owned(), json!("[redacted]"));
                if obj.get("matched_ref").and_then(Value::as_str).is_some_and(|s| !s.is_empty()) {
                    obj.insert("matched_ref".to_owned(), json!("[redacted]"));
                }
            }
            "doc.file" => {
                let id = obj.get("id").and_then(Value::as_u64).unwrap_or(0);
                obj.insert("counterparty".to_owned(), json!("[redacted]"));
                obj.insert("summary".to_owned(), json!("[redacted]"));
                obj.insert("original_name".to_owned(), json!("[redacted]"));
                obj.insert("canonical_filename".to_owned(), json!(format!("doc-{id}.redacted")));
                obj.insert("canonical_rel_path".to_owned(), json!(format!("redacted/doc-{id}")));
            }
            _ => {}
        }
    }
}

fn json2_error(status: StatusCode, name: &str, message: &str) -> axum::response::Response {
    (
        status,
        Json(json!({
            "name": name,
            "message": message,
            "arguments": [message, status.as_u16()],
            "context": {},
            "debug": ""
        })),
    )
        .into_response()
}

fn extract_bearer(headers: &HeaderMap) -> Option<&str> {
    let raw = headers.get("authorization")?.to_str().ok()?.trim();
    let (scheme, token) = raw.split_once(' ')?;
    if scheme.eq_ignore_ascii_case("bearer") && !token.trim().is_empty() {
        Some(token.trim())
    } else {
        None
    }
}

fn is_mutating_method(method: &str) -> bool {
    !matches!(
        method,
        "search" | "search_read" | "read" | "read_group" | "context_get"
    )
}

/// `GET /web/version` — Legacy ERP version discovery route returning Statera's version vector.
pub async fn web_version() -> impl IntoResponse {
    Json(json!({
        "version_info": [20, 0, 0, "final", 0, "statera"],
        "version": format!("statera-{}", statera_core::ota_update::compiled_release_version()),
        "protocol": "json-2-compatible"
    }))
}

/// `410 Gone` for deprecated `/xmlrpc` and `/jsonrpc` routes per Legacy ERP deprecation notice.
pub async fn deprecated_legacy_rpc() -> impl IntoResponse {
    json2_error(
        StatusCode::GONE,
        "statera.api.LegacyRpcDeprecated",
        "XML-RPC and legacy JSON-RPC are deprecated. Use POST /json/2/<model>/<method> with Authorization: bearer <token>.",
    )
}

/// `POST /json/2/{model}/{method}` — single-transaction, Bearer-scoped Legacy ERP API parity.
pub async fn json2_dispatch(
    State(st): State<AppState>,
    AxumPath((model, method)): AxumPath<(String, String)>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> impl IntoResponse {
    let bearer = extract_bearer(&headers);
    let auth_info = match bearer {
        Some(tok) => match st.pool.read(|db| db.verify_bearer_token_scoped(tok)) {
            Ok(v) => v,
            Err(e) => {
                eprintln!("[statera][json2] bearer auth DB error: {e}");
                return json2_error(
                    StatusCode::SERVICE_UNAVAILABLE,
                    "statera.auth.Unavailable",
                    "Authentication service temporarily unavailable",
                );
            }
        },
        None => None,
    };
    let token_valid = auth_info.is_some();
    let token_readonly = auth_info
        .as_ref()
        .is_some_and(|(_, role, _, _)| role.eq_ignore_ascii_case("readonly"));
    let mutates = is_mutating_method(&method);

    match check_json2_auth(token_valid, token_readonly, mutates) {
        Json2AuthDecision::DenyUnauthorized => {
            return json2_error(
                StatusCode::UNAUTHORIZED,
                "werkzeug.exceptions.Unauthorized",
                "Invalid apikey",
            );
        }
        Json2AuthDecision::DenyReadonlyScope => {
            return json2_error(
                StatusCode::FORBIDDEN,
                "statera.auth.ReadonlyScopeDenied",
                "Read-only bearer token cannot invoke mutating /json/2/ method",
            );
        }
        Json2AuthDecision::Allow => {}
    }

    let Some((email, role, company_id, allowed_venues)) = auth_info else {
        return json2_error(
            StatusCode::UNAUTHORIZED,
            "werkzeug.exceptions.Unauthorized",
            "Invalid apikey",
        );
    };
    let parsed_role = Role::parse(&role);
    let is_fiscal_model = matches!(
        model.as_str(),
        "account.move" | "sale.order" | "pos.session" | "res.users" | "bank.transaction" | "doc.file"
    );
    let is_pii_or_ops_model = is_restricted_model(model.as_str());
    let mut strip_restricted_docs = token_readonly;
    if parsed_role == Some(Role::Betriebspruefer)
        && !matches!(model.as_str(), "account.move" | "sale.order" | "pos.session" | "res.users")
    {
        return json2_error(StatusCode::FORBIDDEN, "statera.auth.GoBdZ1ScopeDenied", "GoBD Z1 Betriebsprüfer scope is restricted to ledger and fiscal models");
    }
    if parsed_role == Some(Role::TaxAdvisor) && !is_fiscal_model {
        return json2_error(StatusCode::FORBIDDEN, "statera.auth.TaxAdvisorScopeDenied", "TaxAdvisor scope is restricted to fiscal and ledger models");
    }
    if (parsed_role == Some(Role::AiAgent) || token_readonly) && model == "pos.session" {
        return json2_error(StatusCode::FORBIDDEN, "statera.auth.AiAgentScopeDenied", "AI agent and read-only scopes exclude operational POS sessions");
    }
    if token_readonly {
        if !matches!(method.as_str(), "search" | "search_read" | "read" | "read_group" | "context_get") {
            return json2_error(StatusCode::FORBIDDEN, "statera.auth.ReadonlyScopeDenied", "Read-only bearer token cannot invoke mutating /json/2/ method");
        }
        if is_pii_or_ops_model {
            return json2_error(StatusCode::FORBIDDEN, "statera.auth.ReadonlyPiiDenied", "Read-only bearer token cannot export CRM, HR, guest PII, or custom x_* records");
        }
    } else {
        let Some(pr) = parsed_role else {
            return json2_error(StatusCode::FORBIDDEN, "statera.auth.UnknownRole", "API token carries an unrecognised role");
        };
        if eval_role_policy(pr, Action::ExportPii, false) != PolicyDecision::Allow {
            strip_restricted_docs = true;
        }
        let req_action = match (model.as_str(), method.as_str()) {
            (_, "search" | "search_read" | "read" | "read_group" | "context_get") => {
                if is_pii_or_ops_model { Action::ExportPii } else { Action::ReadLedger }
            }
            ("res.partner" | "crm.lead" | "crm.contact" | "crm.opportunity", _) => Action::EditCrm,
            _ => Action::MutateLedger,
        };
        if eval_role_policy(pr, req_action, false) != PolicyDecision::Allow {
            return json2_error(StatusCode::FORBIDDEN, "statera.auth.AccessDenied", "API token role is not permitted for this /json/2/ operation");
        }
    }
    if !allowed_venues.is_empty() {
        let is_read = matches!(method.as_str(), "search" | "search_read" | "read" | "read_group" | "context_get");
        let venue_filterable = matches!(model.as_str(), "pos.table" | "pos.menu_item" | "reservations.booking" | "delivery.order" | "banquet.booking" | "team.shift" | "res.users");
        if !is_read || !venue_filterable {
            return json2_error(StatusCode::FORBIDDEN, "statera.auth.VenueScopeDenied", "Venue-scoped token cannot access company-wide /json/2/ models or mutations");
        }
    }

    match (model.as_str(), method.as_str()) {
        ("res.users", "context_get") => (
            StatusCode::OK,
            Json(json!({
                "email": email,
                "role": role,
                "company_id": company_id,
                "lang": "de_DE",
                "tz": "Europe/Berlin"
            })),
        )
            .into_response(),
        ("sale.order", "action_confirm") => {
            let Some(ids) = body.get("ids").and_then(Value::as_array) else {
                return json2_error(
                    StatusCode::UNPROCESSABLE_ENTITY,
                    "statera.api.MissingIds",
                    "action_confirm requires 'ids' array",
                );
            };
            let parsed_ids: Vec<u64> = ids.iter().filter_map(Value::as_u64).collect();
            let res = st.pool.write(|db| {
                let mut results = Vec::with_capacity(parsed_ids.len());
                for id in parsed_ids {
                    let r = db.confirm_sales_order_for_company(company_id, id)?;
                    results.push(json!(r));
                }
                Ok(results)
            });
            match res {
                Ok(results) => (StatusCode::OK, Json(json!(results))).into_response(),
                Err(StoreError::Forbidden(m)) => {
                    json2_error(StatusCode::FORBIDDEN, "statera.auth.CrossCompanyDenied", &m)
                }
                Err(e) => json2_store_error(&e, "statera.commerce.Error"),
            }
        }
        (m, "search" | "search_read" | "read" | "read_group") => {
            if let Some(req_mod) = crate::mcp::required_module_for_json2_model(m)
                && let Err(resp) = crate::web::auth::enforce_module_enabled(&st, company_id, req_mod)
            {
                return resp;
            }
            if m.starts_with("x_") {
                match st.pool.read(|db| db.check_x_model_access(company_id, m)) {
                    Ok(()) => {}
                    Err(StoreError::Forbidden(msg)) => {
                        return json2_error(StatusCode::FORBIDDEN, "statera.auth.Forbidden", &msg);
                    }
                    Err(e) => return json2_store_error(&e, "statera.store.Error"),
                }
            }
            match st.pool.read(|db| crate::json2_ops::load_model_records(db, company_id, m)) {
                Ok(Some(mut raw_rows)) => {
                    if strip_restricted_docs && m == "doc.file" {
                        raw_rows.retain(|r| !r.get("category").and_then(Value::as_str).is_some_and(statera_core::docvault::is_non_fiscal_restricted_doc_category));
                    }
                    if parsed_role == Some(Role::AiAgent) || token_readonly {
                        redact_ai_json_rows(m, &mut raw_rows);
                    }
                    let rows: Vec<Value> = if allowed_venues.is_empty()
                        || !matches!(m, "pos.table" | "pos.menu_item" | "reservations.booking" | "delivery.order" | "banquet.booking" | "team.shift")
                    {
                        raw_rows
                    } else {
                        raw_rows
                            .into_iter()
                            .filter(|r| {
                                r.get("venue_name")
                                    .and_then(Value::as_str)
                                    .is_some_and(|vn| {
                                        !vn.trim().is_empty()
                                            && allowed_venues.iter().any(|a| a.eq_ignore_ascii_case(vn.trim()))
                                    })
                            })
                            .collect()
                    };
                    match method.as_str() {
                    "read_group" => {
                        let grouped = crate::json2_ops::execute_read_group(rows, &body);
                        (StatusCode::OK, Json(json!(grouped))).into_response()
                    }
                    "search" => {
                        let filtered = crate::json2_ops::filter_and_project_records(rows, &body);
                        let ids: Vec<u64> = filtered
                            .iter()
                            .filter_map(|v| v.get("id").and_then(Value::as_u64))
                            .collect();
                        (StatusCode::OK, Json(json!(ids))).into_response()
                    }
                    "read" => {
                        let id_set: Option<Vec<u64>> = body.get("ids").and_then(Value::as_array).map(|a| {
                            a.iter().filter_map(Value::as_u64).collect()
                        });
                        let scoped = match id_set {
                            Some(ids) => rows
                                .into_iter()
                                .filter(|r| r.get("id").and_then(Value::as_u64).is_some_and(|i| ids.contains(&i)))
                                .collect(),
                            None => rows,
                        };
                        let filtered = crate::json2_ops::filter_and_project_records(scoped, &body);
                        (StatusCode::OK, Json(json!(filtered))).into_response()
                    }
                    _ => {
                        let filtered = crate::json2_ops::filter_and_project_records(rows, &body);
                        (StatusCode::OK, Json(json!(filtered))).into_response()
                    }
                }
                }
                Ok(None) => json2_error(
                    StatusCode::NOT_FOUND,
                    "statera.api.ModelNotFound",
                    &format!("unsupported /json/2/ model: {model}"),
                ),
                Err(e) => json2_store_error(&e, "statera.store.Error"),
            }
        }
        (m, "create" | "write" | "unlink") => {
            if let Some(req_mod) = crate::mcp::required_module_for_json2_model(m)
                && let Err(resp) = crate::web::auth::enforce_module_enabled(&st, company_id, req_mod)
            {
                return resp;
            }
            if m.starts_with("x_") {
                match st.pool.read(|db| db.check_x_model_access(company_id, m)) {
                    Ok(()) => {}
                    Err(StoreError::Forbidden(msg)) => {
                        return json2_error(StatusCode::FORBIDDEN, "statera.auth.Forbidden", &msg);
                    }
                    Err(e) => return json2_store_error(&e, "statera.store.Error"),
                }
            }
            match st
                .pool
                .write(|db| crate::json2_ops::execute_json2_mutation(db, company_id, m, &method, &body))
            {
                Ok(Some(val)) => (StatusCode::OK, Json(val)).into_response(),
                Ok(None) => json2_error(
                    StatusCode::NOT_FOUND,
                    "statera.api.MethodNotFound",
                    &format!("unsupported /json/2/ mutation: {model}/{method}"),
                ),
                Err(StoreError::Forbidden(msg)) => {
                    json2_error(StatusCode::FORBIDDEN, "statera.auth.Forbidden", &msg)
                }
                Err(e) => json2_store_error(&e, "statera.store.Error"),
            }
        }
        _ => json2_error(
            StatusCode::NOT_FOUND,
            "statera.api.MethodNotFound",
            &format!("unsupported /json/2/ route: {model}/{method}"),
        ),
    }
}

fn json2_store_error(err: &StoreError, name: &str) -> axum::response::Response {
    match err {
        StoreError::Forbidden(m) => json2_error(StatusCode::FORBIDDEN, "statera.auth.Forbidden", m),
        StoreError::Conflict(m) => json2_error(StatusCode::CONFLICT, name, m),
        StoreError::NotFound(m) => json2_error(StatusCode::NOT_FOUND, name, m),
        StoreError::Integrity(m) => json2_error(StatusCode::BAD_REQUEST, name, m),
        StoreError::Ledger(e) => json2_error(StatusCode::BAD_REQUEST, name, &e.to_string()),
        StoreError::Stock(e) => json2_error(StatusCode::BAD_REQUEST, name, &e.to_string()),
        StoreError::Sql(_) | StoreError::Json(_) | StoreError::Pqc(_) | StoreError::Io(_) | StoreError::IntConv => {
            eprintln!("[statera][json2] internal store error: {err}");
            json2_error(StatusCode::INTERNAL_SERVER_ERROR, "statera.store.InternalError", "internal storage error")
        }
    }
}
