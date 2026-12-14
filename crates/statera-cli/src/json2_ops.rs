//! Complete Odoo 19/20 `/json/2/{model}/{method}` Query & Mutation Engine (`Wave 5.1`):
//! Supports `Domain` filtering (Odoo Polish-notation `[field, op, value]` tuples AND `DomainAst`),
//! `fields` projection, `limit`/`offset`/`order`, `create`, `write`, `unlink`, and `read_group`
//! across core models, Ring-2 `fleet.vehicle`/`repair.order`, and custom `x_*` objects.

use std::collections::BTreeMap;

use serde_json::{Map, Value, json};
use statera_core::CompanyId;
use statera_core::ghl_parity::{DomainAst, eval_domain_ast};
use statera_store::db::{StateraDb, StoreError};

/// Match a single Odoo triple `[field, op, value]` against a JSON record.
fn match_odoo_triple(triple: &[Value], rec: &Value) -> bool {
    if triple.len() != 3 {
        return true;
    }
    let Some(field) = triple[0].as_str() else { return true };
    let Some(cmp) = triple[1].as_str() else { return true };
    let ast = DomainAst::Leaf {
        field: field.to_owned(),
        cmp: cmp.to_owned(),
        value: triple[2].clone(),
    };
    eval_domain_ast(&ast, rec)
}

/// Evaluate Odoo Polish-notation domain array (`"&"`, `"|"`, `"!"`, `[field, op, val]`).
fn eval_odoo_polish_domain(arr: &[Value], rec: &Value) -> bool {
    let mut stack: Vec<bool> = Vec::new();
    for item in arr.iter().rev() {
        if let Some(op) = item.as_str() {
            match op {
                "!" => {
                    let a = stack.pop().unwrap_or(true);
                    stack.push(!a);
                }
                "|" => {
                    let a = stack.pop().unwrap_or(false);
                    let b = stack.pop().unwrap_or(false);
                    stack.push(a || b);
                }
                "&" => {
                    let a = stack.pop().unwrap_or(true);
                    let b = stack.pop().unwrap_or(true);
                    stack.push(a && b);
                }
                _ => {}
            }
        } else if let Some(triple) = item.as_array() {
            stack.push(match_odoo_triple(triple, rec));
        }
    }
    stack.into_iter().all(|b| b)
}

/// Apply Odoo `domain`, `order`, `offset`, `limit`, and `fields` projection to JSON records.
pub fn filter_and_project_records(records: Vec<Value>, body: &Value) -> Vec<Value> {
    let mut out: Vec<Value> = records
        .into_iter()
        .filter(|rec| {
            if let Some(dom) = body.get("domain") {
                if let Ok(ast) = serde_json::from_value::<DomainAst>(dom.clone()) {
                    return eval_domain_ast(&ast, rec);
                }
                if let Some(arr) = dom.as_array() {
                    return eval_odoo_polish_domain(arr, rec);
                }
            }
            true
        })
        .collect();

    if let Some(order_str) = body.get("order").and_then(Value::as_str) {
        let mut parts = order_str.split_whitespace();
        if let Some(field) = parts.next() {
            let desc = parts.next().is_some_and(|d| d.eq_ignore_ascii_case("desc"));
            out.sort_by(|a, b| {
                let va = a.get(field);
                let vb = b.get(field);
                let ord = match (va.and_then(Value::as_i64), vb.and_then(Value::as_i64)) {
                    (Some(x), Some(y)) => x.cmp(&y),
                    _ => va
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .cmp(vb.and_then(Value::as_str).unwrap_or("")),
                };
                if desc { ord.reverse() } else { ord }
            });
        }
    }

    let offset = body
        .get("offset")
        .and_then(Value::as_u64)
        .and_then(|v| usize::try_from(v).ok())
        .unwrap_or(0);
    if offset > 0 {
        out = out.into_iter().skip(offset).collect();
    }
    if let Some(limit) = body
        .get("limit")
        .and_then(Value::as_u64)
        .and_then(|v| usize::try_from(v).ok())
    {
        out.truncate(limit);
    }

    if let Some(fields) = body.get("fields").and_then(Value::as_array) {
        let keep: Vec<&str> = fields.iter().filter_map(Value::as_str).collect();
        if !keep.is_empty() {
            out = out
                .into_iter()
                .map(|rec| {
                    let mut m = Map::new();
                    if let Some(id_v) = rec.get("id") {
                        m.insert("id".to_owned(), id_v.clone());
                    }
                    for &f in &keep {
                        if let Some(v) = rec.get(f) {
                            m.insert(f.to_owned(), v.clone());
                        }
                    }
                    Value::Object(m)
                })
                .collect();
        }
    }
    out
}

/// Odoo 19/20 `read_group` aggregation over filtered records: groups by `groupby[0]` and computes
/// `<groupby>_count` plus sums for all integer fields requested in `fields`.
pub fn execute_read_group(records: Vec<Value>, body: &Value) -> Vec<Value> {
    let filtered = filter_and_project_records(records, &json!({ "domain": body.get("domain") }));
    let group_field = body
        .get("groupby")
        .and_then(Value::as_array)
        .and_then(|a| a.first())
        .and_then(Value::as_str)
        .unwrap_or("id");
    let sum_fields: Vec<&str> = body
        .get("fields")
        .and_then(Value::as_array)
        .map_or_else(Vec::new, |a| a.iter().filter_map(Value::as_str).collect());

    let mut groups: BTreeMap<String, (u64, BTreeMap<String, i64>)> = BTreeMap::new();
    for rec in filtered {
        let key = rec
            .get(group_field)
            .map_or_else(|| "null".to_owned(), |v| {
                v.as_str().map_or_else(|| v.to_string(), str::to_owned)
            });
        let entry = groups.entry(key).or_insert_with(|| (0, BTreeMap::new()));
        entry.0 += 1;
        for &sf in &sum_fields {
            if let Some(num) = rec.get(sf).and_then(Value::as_i64) {
                let slot = entry.1.entry(sf.to_owned()).or_insert(0);
                *slot = slot.saturating_add(num);
            }
        }
    }

    groups
        .into_iter()
        .map(|(k, (cnt, sums))| {
            let mut m = Map::new();
            m.insert(group_field.to_owned(), json!(k));
            m.insert(format!("{group_field}_count"), json!(cnt));
            m.insert("__count".to_owned(), json!(cnt));
            for (sf, total) in sums {
                m.insert(sf, json!(total));
            }
            Value::Object(m)
        })
        .collect()
}

/// Load records for any `/json/2/` supported model strictly scoped to `company_id`.
pub fn load_model_records(
    db: &StateraDb,
    company_id: CompanyId,
    model: &str,
) -> Result<Option<Vec<Value>>, StoreError> {
    let vals = match model {
        "product.product" => db
            .list_products(company_id)?
            .into_iter()
            .map(|r| json!(r))
            .collect(),
        "sale.order" => db
            .list_sales_orders(company_id)?
            .into_iter()
            .map(|r| json!(r))
            .collect(),
        "account.move" => db
            .list_journal_moves(company_id)?
            .into_iter()
            .map(|r| json!(r))
            .collect(),
        "pos.session" => db
            .list_pos_sessions(company_id)?
            .into_iter()
            .map(|r| json!(r))
            .collect(),
        "pos.table" => db
            .list_pos_tables(company_id)?
            .into_iter()
            .map(|r| json!(r))
            .collect(),
        "pos.menu_item" => db
            .list_menu_items(company_id)?
            .into_iter()
            .map(|r| json!(r))
            .collect(),
        "zenchef.reservation" => db
            .list_zenchef_reservations(company_id, None, None)?
            .into_iter()
            .map(|r| json!(r))
            .collect(),
        "delivery.order" => db
            .list_delivery_orders(company_id, None, 200)?
            .into_iter()
            .map(|r| json!(r))
            .collect(),
        "banquet.booking" => db
            .list_banquet_bookings(company_id)?
            .into_iter()
            .map(|r| json!(r))
            .collect(),
        "team.shift" => db
            .list_staff_shifts(company_id)?
            .into_iter()
            .map(|r| json!(r))
            .collect(),
        "bank.transaction" => db
            .list_bank_transactions(company_id)?
            .into_iter()
            .map(|r| json!(r))
            .collect(),
        "doc.file" => db
            .list_doc_vault(company_id)?
            .into_iter()
            .map(|r| json!(r))
            .collect(),
        "omarchy.workflow" => db
            .list_omarchy_workflows(company_id)?
            .into_iter()
            .map(|r| json!(r))
            .collect(),
        "agent.note" => db
            .list_agent_notes(company_id)?
            .into_iter()
            .map(|r| json!(r))
            .collect(),
        "subscription.contract" => db
            .list_subscriptions(company_id)?
            .into_iter()
            .map(|r| json!(r))
            .collect(),
        "rental.reservation" => db
            .list_reservations(company_id)?
            .into_iter()
            .map(|r| json!(r))
            .collect(),
        "crm.contact" | "res.partner" => db
            .list_crm_contacts(company_id)?
            .into_iter()
            .map(|r| json!(r))
            .collect(),
        "crm.opportunity" | "crm.lead" => db
            .list_crm_opportunities(company_id)?
            .into_iter()
            .map(|r| json!(r))
            .collect(),
        "fleet.vehicle" => db
            .list_fleet_vehicles(company_id)?
            .into_iter()
            .map(|r| json!(r))
            .collect(),
        "repair.order" => db
            .list_repair_orders(company_id)?
            .into_iter()
            .map(|r| json!(r))
            .collect(),
        m if m.starts_with("x_") => db.list_custom_records(company_id, m)?,
        _ => return Ok(None),
    };
    Ok(Some(vals))
}

/// Execute `/json/2/{model}/{create|write|unlink}` mutations strictly scoped to `company_id`.
pub fn execute_json2_mutation(
    db: &mut StateraDb,
    company_id: CompanyId,
    model: &str,
    method: &str,
    body: &Value,
) -> Result<Option<Value>, StoreError> {
    let vals = body.get("vals").or_else(|| body.get("values")).unwrap_or(body);
    match (model, method) {
        ("crm.contact" | "res.partner", "create") => {
            let name = vals.get("name").and_then(Value::as_str).unwrap_or("Contact");
            let email = vals.get("email").and_then(Value::as_str).unwrap_or("");
            let phone = vals.get("phone").and_then(Value::as_str).unwrap_or("");
            let row = db.upsert_crm_contact(company_id, name, email, phone, "json2", None)?;
            Ok(Some(json!(row.id)))
        }
        ("fleet.vehicle", "create") => {
            let plate = vals.get("plate").and_then(Value::as_str).unwrap_or("B-ST-1");
            let mname = vals.get("model_name").and_then(Value::as_str).unwrap_or("Van");
            let odo = vals.get("odometer_km").and_then(Value::as_u64).unwrap_or(0);
            let drv = vals.get("driver_name").and_then(Value::as_str).unwrap_or("");
            let row = db.upsert_fleet_vehicle(company_id, plate, mname, odo, drv)?;
            Ok(Some(json!(row.id)))
        }
        ("repair.order", "create") => {
            let oref = vals.get("order_ref").and_then(Value::as_str).unwrap_or("REP-1");
            let asset = vals.get("asset_name").and_then(Value::as_str).unwrap_or("Oven");
            let issue = vals.get("issue_summary").and_then(Value::as_str).unwrap_or("Service");
            let parts = vals.get("parts_cost_minor").and_then(Value::as_u64).unwrap_or(0);
            let labor = vals.get("labor_cost_minor").and_then(Value::as_u64).unwrap_or(0);
            let warr = vals.get("under_warranty").and_then(Value::as_bool).unwrap_or(false);
            let row = db.upsert_repair_order(company_id, oref, asset, issue, parts, labor, warr)?;
            Ok(Some(json!(row.id)))
        }
        (m, "create") if m.starts_with("x_") => {
            let id = db.create_custom_record(company_id, m, vals)?;
            Ok(Some(json!(id)))
        }
        (m, "write") if m.starts_with("x_") => {
            let ids: Vec<u64> = body
                .get("ids")
                .and_then(Value::as_array)
                .map_or_else(Vec::new, |a| a.iter().filter_map(Value::as_u64).collect());
            let mut updated = 0_u64;
            for id in ids {
                if db.update_custom_record(company_id, m, id, vals)? {
                    updated += 1;
                }
            }
            Ok(Some(json!({ "ok": true, "updated": updated })))
        }
        (m, "unlink") if m.starts_with("x_") => {
            let ids: Vec<u64> = body
                .get("ids")
                .and_then(Value::as_array)
                .map_or_else(Vec::new, |a| a.iter().filter_map(Value::as_u64).collect());
            let mut deleted = 0_u64;
            for id in ids {
                if db.delete_custom_record(company_id, m, id)? {
                    deleted += 1;
                }
            }
            Ok(Some(json!({ "ok": true, "deleted": deleted })))
        }
        _ => Ok(None),
    }
}
