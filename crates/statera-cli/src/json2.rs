//! Native Odoo 19.0 / 20.0 `/json/2/<model>/<method>` Bearer-Authenticated API & `/web/version`
//! implementing `docs/re/04-pons-orm-views-transpiler.md` §6 and `proof/PonsStaticSafety.lean`.
//!
//! All mutations are strictly company-scoped (`D7`) via `DbPool` (`D16`).

use axum::Json;
use axum::extract::{Path as AxumPath, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::IntoResponse;
use serde_json::{Value, json};
use statera_core::pons_inspect::{Json2AuthDecision, check_json2_auth};
use statera_store::db::StoreError;

use crate::web::AppState;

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
    !matches!(method, "search" | "search_read" | "read" | "context_get")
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
            .read(|db| db.verify_bearer_token(tok))
            .ok()
            .flatten()
    });
    let token_valid = auth_info.is_some();
    let token_readonly = auth_info
        .as_ref()
        .is_some_and(|(_, role, _)| role.eq_ignore_ascii_case("readonly"));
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

    let (email, role, company_id) = auth_info.unwrap_or_else(|| (String::new(), String::new(), 1));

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
        ("product.product", "search_read" | "read") => {
            match st.pool.read(|db| db.list_products(company_id)) {
                Ok(rows) => (StatusCode::OK, Json(json!(rows))).into_response(),
                Err(e) => json2_error(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "statera.store.Error",
                    &e.to_string(),
                ),
            }
        }
        ("product.product", "search") => match st.pool.read(|db| db.list_products(company_id)) {
            Ok(rows) => {
                let ids: Vec<u64> = rows.into_iter().map(|r| r.id).collect();
                (StatusCode::OK, Json(json!(ids))).into_response()
            }
            Err(e) => json2_error(
                StatusCode::INTERNAL_SERVER_ERROR,
                "statera.store.Error",
                &e.to_string(),
            ),
        },
        ("sale.order", "search_read" | "read") => {
            match st.pool.read(|db| db.list_sales_orders(company_id)) {
                Ok(rows) => (StatusCode::OK, Json(json!(rows))).into_response(),
                Err(e) => json2_error(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "statera.store.Error",
                    &e.to_string(),
                ),
            }
        }
        ("sale.order", "search") => match st.pool.read(|db| db.list_sales_orders(company_id)) {
            Ok(rows) => {
                let ids: Vec<u64> = rows.into_iter().map(|r| r.id).collect();
                (StatusCode::OK, Json(json!(ids))).into_response()
            }
            Err(e) => json2_error(
                StatusCode::INTERNAL_SERVER_ERROR,
                "statera.store.Error",
                &e.to_string(),
            ),
        },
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
        ("account.move", "search_read" | "read") => {
            match st.pool.read(|db| db.list_journal_moves(company_id)) {
                Ok(rows) => (StatusCode::OK, Json(json!(rows))).into_response(),
                Err(e) => json2_error(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "statera.store.Error",
                    &e.to_string(),
                ),
            }
        }
        ("pos.session", "search_read" | "read") => {
            match st.pool.read(|db| db.list_pos_sessions(company_id)) {
                Ok(rows) => (StatusCode::OK, Json(json!(rows))).into_response(),
                Err(e) => json2_error(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "statera.store.Error",
                    &e.to_string(),
                ),
            }
        }
        ("subscription.contract", "search_read" | "read") => {
            match st.pool.read(|db| db.list_subscriptions(company_id)) {
                Ok(rows) => (StatusCode::OK, Json(json!(rows))).into_response(),
                Err(e) => json2_error(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "statera.store.Error",
                    &e.to_string(),
                ),
            }
        }
        ("rental.reservation", "search_read" | "read") => {
            match st.pool.read(|db| db.list_reservations(company_id)) {
                Ok(rows) => (StatusCode::OK, Json(json!(rows))).into_response(),
                Err(e) => json2_error(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "statera.store.Error",
                    &e.to_string(),
                ),
            }
        }
        ("crm.contact", "search_read" | "read") => {
            match st.pool.read(|db| db.list_crm_contacts(company_id)) {
                Ok(rows) => (StatusCode::OK, Json(json!(rows))).into_response(),
                Err(e) => json2_error(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "statera.store.Error",
                    &e.to_string(),
                ),
            }
        }
        ("crm.opportunity", "search_read" | "read") => {
            match st.pool.read(|db| db.list_crm_opportunities(company_id)) {
                Ok(rows) => (StatusCode::OK, Json(json!(rows))).into_response(),
                Err(e) => json2_error(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "statera.store.Error",
                    &e.to_string(),
                ),
            }
        }
        _ => json2_error(
            StatusCode::NOT_FOUND,
            "statera.api.MethodNotFound",
            &format!("unsupported /json/2/ route: {model}/{method}"),
        ),
    }
}
