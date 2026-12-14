//! Native Odoo 19.0 / 20.0 `/json/2/<model>/<method>` Bearer-Authenticated API & `/web/version`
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
                | "zenchef.reservation"
                | "delivery.order"
                | "banquet.booking"
                | "pos.table"
                | "rental.reservation"
                | "subscription.contract"
                | "fleet.vehicle"
                | "omarchy.workflow"
                | "agent.note"
        )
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

/// `GET /web/version` — Odoo 19/20 version discovery route returning Statera's version vector.
pub async fn web_version() -> impl IntoResponse {
    Json(json!({
        "version_info": [20, 0, 0, "final", 0, "statera"],
        "version": format!("statera-{}", env!("CARGO_PKG_VERSION")),
        "protocol": "odoo-json-2-compatible"
    }))
}

/// `410 Gone` for deprecated `/xmlrpc` and `/jsonrpc` routes per Odoo 19/20 deprecation notice.
pub async fn deprecated_legacy_rpc() -> impl IntoResponse {
    json2_error(
        StatusCode::GONE,
        "statera.api.LegacyRpcDeprecated",
        "XML-RPC and JSON-RPC are deprecated (removed in Odoo 22). Use POST /json/2/<model>/<method> with Authorization: bearer <token>.",
    )
}

/// `POST /json/2/{model}/{method}` — single-transaction, Bearer-scoped Odoo 19/20 API parity.
pub async fn json2_dispatch(
    State(st): State<AppState>,
    AxumPath((model, method)): AxumPath<(String, String)>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> impl IntoResponse {
    let bearer = extract_bearer(&headers);
    let auth_info = bearer.and_then(|tok| {
        st.pool
            .read(|db| db.verify_bearer_token_scoped(tok))
            .ok()
            .flatten()
    });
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
        "account.move" | "sale.order" | "pos.session" | "product.product" | "res.users" | "bank.transaction" | "doc.file"
    );
    let is_pii_or_ops_model = is_restricted_model(model.as_str());
    let mut strip_restricted_docs = token_readonly;
    if parsed_role == Some(Role::Betriebspruefer)
        && !matches!(model.as_str(), "account.move" | "sale.order" | "pos.session" | "product.product" | "res.users")
    {
        return json2_error(StatusCode::FORBIDDEN, "statera.auth.GoBdZ1ScopeDenied", "GoBD Z1 Betriebsprüfer scope is restricted to ledger and fiscal models");
    }
    if parsed_role == Some(Role::TaxAdvisor) && !is_fiscal_model {
        return json2_error(StatusCode::FORBIDDEN, "statera.auth.TaxAdvisorScopeDenied", "TaxAdvisor scope is restricted to fiscal and ledger models");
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
            return json2_error(StatusCode::FORBIDDEN, "statera.auth.CedarDenied", "API token role is not permitted for this /json/2/ operation");
        }
    }
    if !allowed_venues.is_empty() {
        let is_read = matches!(method.as_str(), "search" | "search_read" | "read" | "read_group" | "context_get");
        let venue_filterable = matches!(model.as_str(), "pos.table" | "pos.menu_item" | "zenchef.reservation" | "delivery.order" | "banquet.booking" | "team.shift" | "res.users");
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
                Err(e) => {
                    json2_error(StatusCode::BAD_REQUEST, "statera.commerce.Error", &e.to_string())
                }
            }
        }
        (m, "search" | "search_read" | "read" | "read_group") => {
            match st.pool.read(|db| crate::json2_ops::load_model_records(db, company_id, m)) {
                Ok(Some(mut raw_rows)) => {
                    if strip_restricted_docs && m == "doc.file" {
                        raw_rows.retain(|r| !matches!(r.get("category").and_then(Value::as_str), Some("payroll_hr" | "contract_lease")));
                    }
                    let rows: Vec<Value> = if allowed_venues.is_empty()
                        || !matches!(m, "pos.table" | "pos.menu_item" | "zenchef.reservation" | "delivery.order" | "banquet.booking" | "team.shift")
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
                Err(e) => json2_error(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "statera.store.Error",
                    &e.to_string(),
                ),
            }
        }
        (m, "create" | "write" | "unlink") => {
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
                Err(e) => {
                    json2_error(StatusCode::BAD_REQUEST, "statera.store.Error", &e.to_string())
                }
            }
        }
        _ => json2_error(
            StatusCode::NOT_FOUND,
            "statera.api.MethodNotFound",
            &format!("unsupported /json/2/ route: {model}/{method}"),
        ),
    }
}
