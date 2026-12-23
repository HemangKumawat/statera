//! Native Inbound Webhook Normalizers for **Lieferando (JET Connect / Flyt)**,
//! **Wolt (Order API)**, **Uber Eats (Marketplace v2)**, and **Glovo / Bolt Food / Deliveroo / `DoorDash` / Direct**.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::MinorUnits;

use super::{DeliveryFulfillment, DeliveryPlatform, delivery_line_vat_bps};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NormalizedDeliveryItem {
    pub external_sku: String,
    pub name: String,
    pub qty: u64,
    pub unit_minor: MinorUnits,
    pub vat_bps: u32,
    pub is_deposit: bool,
    pub modifiers: Vec<String>,
    pub kitchen_note: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NormalizedDeliveryOrder {
    pub platform: DeliveryPlatform,
    pub external_order_id: String,
    pub display_code: String,
    pub fulfillment: DeliveryFulfillment,
    pub customer_name: String,
    pub customer_phone: String,
    pub delivery_address: String,
    pub courier_pin: String,
    pub cutlery_requested: bool,
    pub allergy_note: String,
    pub items: Vec<NormalizedDeliveryItem>,
    pub food_7pct_minor: MinorUnits,
    pub drinks_19pct_minor: MinorUnits,
    pub delivery_fee_minor: MinorUnits,
    pub tip_minor: MinorUnits,
    pub deposit_pfand_minor: MinorUnits,
    pub gross_total_minor: MinorUnits,
    pub payment_status: String,
    pub promised_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MenuSyncItemInput {
    pub id: u64,
    pub sku: String,
    pub category: String,
    pub name: String,
    pub base_price_minor: MinorUnits,
    pub vat_bps: u32,
    pub sold_out: bool,
    pub portions_left: Option<u64>,
    pub allergens: String,
}

fn is_deposit_pfand(name: &str) -> bool {
    crate::hospitality::is_pfand_deposit_text(name)
}

fn infer_vat_bps(name: &str, category: &str, explicit_bps: Option<u32>) -> Result<(u32, bool), String> {
    if is_deposit_pfand(name) {
        if let Some(bps) = explicit_bps && bps != 0 {
            return Err(format!("Deposit/Pfand item '{name}' must have 0% VAT (got {bps} bps)"));
        }
        return Ok((0, true));
    }
    if let Some(bps) = explicit_bps {
        return match bps {
            0 | 700 | 1900 => Ok((bps, false)),
            other => Err(format!("Unsupported German VAT rate {other} bps on delivery item '{name}' (allowed: 0, 700, 1900)")),
        };
    }
    match crate::hospitality::MenuItemTaxKind::parse_from_category(&format!("{name} {category}")) {
        crate::hospitality::MenuItemTaxKind::TaxExempt => Ok((0, false)),
        crate::hospitality::MenuItemTaxKind::Drink | crate::hospitality::MenuItemTaxKind::ComboBuffet => {
            Ok((delivery_line_vat_bps(false, false), false))
        }
        crate::hospitality::MenuItemTaxKind::Food => Ok((delivery_line_vat_bps(true, false), false)),
    }
}

fn sum_buckets(
    items: &[NormalizedDeliveryItem],
    delivery_fee_minor: MinorUnits,
    tip_minor: MinorUnits,
) -> (MinorUnits, MinorUnits, MinorUnits, MinorUnits) {
    let (mut food_7, mut drinks_19, mut pfand_0, mut rev_0) = (0_u64, 0_u64, 0_u64, 0_u64);
    for it in items {
        let line = it.unit_minor.saturating_mul(it.qty);
        if it.is_deposit {
            pfand_0 = pfand_0.saturating_add(line);
        } else if it.vat_bps == 0 {
            rev_0 = rev_0.saturating_add(line);
        } else if it.vat_bps == 700 {
            food_7 = food_7.saturating_add(line);
        } else {
            drinks_19 = drinks_19.saturating_add(line);
        }
    }
    let gross = food_7
        .saturating_add(drinks_19)
        .saturating_add(pfand_0)
        .saturating_add(rev_0)
        .saturating_add(delivery_fee_minor)
        .saturating_add(tip_minor);
    (food_7, drinks_19, pfand_0, gross)
}

fn str_at<'a>(v: &'a Value, path: &[&str]) -> &'a str {
    let mut cur = v;
    for k in path {
        let Some(next) = cur.get(*k) else {
            return "";
        };
        cur = next;
    }
    cur.as_str().unwrap_or("")
}

fn u64_at(v: &Value, path: &[&str]) -> u64 {
    let mut cur = v;
    for k in path {
        let Some(next) = cur.get(*k) else {
            return 0;
        };
        cur = next;
    }
    cur.as_u64()
        .or_else(|| cur.as_i64().and_then(|i| u64::try_from(i).ok()))
        .or_else(|| cur.as_str().and_then(|s| s.parse::<u64>().ok()))
        .unwrap_or(0)
}

fn first_non_empty<'a>(vals: &[&'a str]) -> &'a str {
    vals.iter().copied().find(|s| !s.trim().is_empty()).unwrap_or("")
}

/// Normalize ANY native platform webhook payload into one unified canonical order.
pub fn normalize_delivery_payload(
    platform: DeliveryPlatform,
    raw: &Value,
) -> Result<NormalizedDeliveryOrder, String> {
    match platform {
        DeliveryPlatform::Lieferando => parse_lieferando(raw),
        DeliveryPlatform::Wolt => parse_wolt(raw),
        DeliveryPlatform::UberEats => parse_ubereats(raw),
        _ => parse_canonical(platform, raw),
    }
}

fn parse_lieferando(v: &Value) -> Result<NormalizedDeliveryOrder, String> {
    let ext_id = first_non_empty(&[str_at(v, &["id"]), str_at(v, &["orderId"]), str_at(v, &["external_order_id"])]);
    if ext_id.is_empty() {
        return Err("Lieferando/JET payload missing order id".to_owned());
    }
    let display = first_non_empty(&[str_at(v, &["orderNumber"]), str_at(v, &["display_code"]), ext_id]);
    let fulfillment = DeliveryFulfillment::parse_str(first_non_empty(&[
        str_at(v, &["type"]),
        str_at(v, &["fulfillment"]),
        "delivery-by-delivery-partner",
    ]));
    let mut items = Vec::new();
    if let Some(arr) = v.get("items").and_then(Value::as_array) {
        for it in arr {
            let name = first_non_empty(&[str_at(it, &["name"]), "Menu Item"]).to_owned();
            let sku = first_non_empty(&[str_at(it, &["plu"]), str_at(it, &["sku"]), &name]).to_owned();
            let qty = u64_at(it, &["quantity"]).max(u64_at(it, &["qty"])).max(1);
            let unit_minor = u64_at(it, &["price"]).max(u64_at(it, &["unit_minor"]));
            let explicit_vat = it.get("vatBps").or_else(|| it.get("vat_bps")).and_then(Value::as_u64).and_then(|x| u32::try_from(x).ok());
            let (vat_bps, is_deposit) = infer_vat_bps(&name, str_at(it, &["category"]), explicit_vat)?;
            let modifiers = it
                .get("children")
                .and_then(Value::as_array)
                .map_or_else(Vec::new, |c| {
                    c.iter()
                        .filter_map(|x| x.get("name").and_then(Value::as_str).map(str::to_owned))
                        .collect()
                });
            items.push(NormalizedDeliveryItem {
                external_sku: sku,
                name,
                qty,
                unit_minor,
                vat_bps,
                is_deposit,
                modifiers,
                kitchen_note: str_at(it, &["note"]).to_owned(),
            });
        }
    }
    if items.is_empty() {
        return Err("Lieferando/JET order has no items".to_owned());
    }
    let delivery_fee = u64_at(v, &["payment", "deliveryFee"]).max(u64_at(v, &["delivery_fee_minor"]));
    let tip = u64_at(v, &["payment", "tip"]).max(u64_at(v, &["tip_minor"]));
    let (food_7, drinks_19, pfand_0, gross) = sum_buckets(&items, delivery_fee, tip);
    let is_paid = v.pointer("/payment/isPaid").and_then(Value::as_bool).unwrap_or(true);
    Ok(NormalizedDeliveryOrder {
        platform: DeliveryPlatform::Lieferando,
        external_order_id: ext_id.to_owned(),
        display_code: format!("LF-{display}"),
        fulfillment,
        customer_name: first_non_empty(&[str_at(v, &["customer", "name"]), str_at(v, &["customer_name"]), "Lieferando Gast"]).to_owned(),
        customer_phone: first_non_empty(&[str_at(v, &["customer", "phoneNumber"]), str_at(v, &["customer_phone"])]).to_owned(),
        delivery_address: first_non_empty(&[str_at(v, &["delivery", "address"]), str_at(v, &["delivery_address"])]).to_owned(),
        courier_pin: first_non_empty(&[str_at(v, &["courierPin"]), str_at(v, &["orderNumber"])]).to_owned(),
        cutlery_requested: v.get("cutlery").and_then(Value::as_bool).unwrap_or(false),
        allergy_note: first_non_empty(&[str_at(v, &["notes"]), str_at(v, &["allergy_note"])]).to_owned(),
        items,
        food_7pct_minor: food_7,
        drinks_19pct_minor: drinks_19,
        delivery_fee_minor: delivery_fee,
        tip_minor: tip,
        deposit_pfand_minor: pfand_0,
        gross_total_minor: gross,
        payment_status: if is_paid { "prepaid_platform".to_owned() } else { "cash_on_delivery".to_owned() },
        promised_at: first_non_empty(&[str_at(v, &["collectAt"]), str_at(v, &["promised_at"])]).to_owned(),
    })
}

fn parse_wolt(raw: &Value) -> Result<NormalizedDeliveryOrder, String> {
    let v = raw.get("order").unwrap_or(raw);
    let ext_id = first_non_empty(&[str_at(v, &["id"]), str_at(raw, &["order_id"]), str_at(v, &["external_order_id"])]);
    if ext_id.is_empty() {
        return Err("Wolt payload missing order.id".to_owned());
    }
    let display = first_non_empty(&[str_at(v, &["order_number"]), ext_id]);
    let fulfillment = DeliveryFulfillment::parse_str(first_non_empty(&[
        str_at(v, &["delivery", "type"]),
        str_at(v, &["fulfillment"]),
        "homedelivery",
    ]));
    let mut items = Vec::new();
    if let Some(arr) = v.get("items").and_then(Value::as_array) {
        for it in arr {
            let name = first_non_empty(&[str_at(it, &["name"]), "Wolt Dish"]).to_owned();
            let sku = first_non_empty(&[str_at(it, &["sku"]), str_at(it, &["pos_id"]), str_at(it, &["id"]), &name]).to_owned();
            let qty = u64_at(it, &["count"]).max(u64_at(it, &["qty"])).max(1);
            let unit_minor = u64_at(it, &["unit_price", "amount"]).max(u64_at(it, &["unit_minor"]));
            let (vat_bps, is_deposit) = infer_vat_bps(&name, str_at(it, &["category", "name"]), None)?;
            let modifiers = it
                .get("options")
                .and_then(Value::as_array)
                .map_or_else(Vec::new, |opts| {
                    opts.iter()
                        .filter_map(|o| o.get("value").and_then(Value::as_str).map(str::to_owned))
                        .collect()
                });
            items.push(NormalizedDeliveryItem {
                external_sku: sku,
                name,
                qty,
                unit_minor,
                vat_bps,
                is_deposit,
                modifiers,
                kitchen_note: str_at(it, &["item_comment"]).to_owned(),
            });
        }
    }
    if items.is_empty() {
        return Err("Wolt order has no items".to_owned());
    }
    let delivery_fee = u64_at(v, &["delivery", "fee", "amount"]).max(u64_at(v, &["delivery_fee_minor"]));
    let tip = u64_at(v, &["tip", "amount"]).max(u64_at(v, &["tip_minor"]));
    let (food_7, drinks_19, pfand_0, gross) = sum_buckets(&items, delivery_fee, tip);
    Ok(NormalizedDeliveryOrder {
        platform: DeliveryPlatform::Wolt,
        external_order_id: ext_id.to_owned(),
        display_code: format!("WLT-{display}"),
        fulfillment,
        customer_name: first_non_empty(&[str_at(v, &["consumer_name"]), str_at(v, &["customer_name"]), "Wolt Customer"]).to_owned(),
        customer_phone: first_non_empty(&[str_at(v, &["consumer_phone_number"]), str_at(v, &["customer_phone"])]).to_owned(),
        delivery_address: first_non_empty(&[str_at(v, &["delivery", "location", "formatted_address"]), str_at(v, &["delivery_address"])]).to_owned(),
        courier_pin: display.to_owned(),
        cutlery_requested: v.pointer("/cutlery/requested").and_then(Value::as_bool).unwrap_or(false),
        allergy_note: first_non_empty(&[str_at(v, &["consumer_comment"]), str_at(v, &["allergy_note"])]).to_owned(),
        items,
        food_7pct_minor: food_7,
        drinks_19pct_minor: drinks_19,
        delivery_fee_minor: delivery_fee,
        tip_minor: tip,
        deposit_pfand_minor: pfand_0,
        gross_total_minor: gross,
        payment_status: "prepaid_platform".to_owned(),
        promised_at: first_non_empty(&[str_at(v, &["pickup_eta"]), str_at(v, &["promised_at"])]).to_owned(),
    })
}

fn parse_ubereats(raw: &Value) -> Result<NormalizedDeliveryOrder, String> {
    let v = raw.get("order").unwrap_or(raw);
    let ext_id = first_non_empty(&[str_at(v, &["id"]), str_at(raw, &["meta", "resource_id"]), str_at(v, &["external_order_id"])]);
    if ext_id.is_empty() {
        return Err("Uber Eats payload missing id / meta.resource_id".to_owned());
    }
    let display = first_non_empty(&[str_at(v, &["display_id"]), ext_id]);
    let fulfillment = DeliveryFulfillment::parse_str(first_non_empty(&[
        str_at(v, &["type"]),
        str_at(v, &["fulfillment"]),
        "DELIVERY_BY_UBER",
    ]));
    let items_arr = v
        .pointer("/cart/items")
        .or_else(|| v.get("items"))
        .and_then(Value::as_array)
        .ok_or_else(|| "Uber Eats order missing cart.items".to_owned())?;
    let mut items = Vec::new();
    for it in items_arr {
        let name = first_non_empty(&[str_at(it, &["title"]), str_at(it, &["name"]), "Uber Eats Item"]).to_owned();
        let sku = first_non_empty(&[str_at(it, &["external_data"]), str_at(it, &["id"]), &name]).to_owned();
        let qty = u64_at(it, &["quantity"]).max(u64_at(it, &["qty"])).max(1);
        let unit_minor = u64_at(it, &["price", "unit_price", "amount"]).max(u64_at(it, &["unit_minor"]));
        let (vat_bps, is_deposit) = infer_vat_bps(&name, str_at(it, &["category"]), None)?;
        let mut modifiers = Vec::new();
        if let Some(groups) = it.get("selected_modifier_groups").and_then(Value::as_array) {
            for g in groups {
                if let Some(sel) = g.get("selected_items").and_then(Value::as_array) {
                    for s in sel {
                        if let Some(t) = s.get("title").and_then(Value::as_str) {
                            modifiers.push(t.to_owned());
                        }
                    }
                }
            }
        }
        items.push(NormalizedDeliveryItem {
            external_sku: sku,
            name,
            qty,
            unit_minor,
            vat_bps,
            is_deposit,
            modifiers,
            kitchen_note: str_at(it, &["special_instructions"]).to_owned(),
        });
    }
    if items.is_empty() {
        return Err("Uber Eats order has empty cart.items".to_owned());
    }
    let delivery_fee = u64_at(v, &["payment", "charges", "delivery_fee", "amount"]).max(u64_at(v, &["delivery_fee_minor"]));
    let tip = u64_at(v, &["payment", "charges", "tip", "amount"]).max(u64_at(v, &["tip_minor"]));
    let (food_7, drinks_19, pfand_0, gross) = sum_buckets(&items, delivery_fee, tip);
    let eater_name = format!("{} {}", str_at(v, &["eater", "first_name"]), str_at(v, &["eater", "last_name"]))
        .trim()
        .to_owned();
    let customer_name = if eater_name.is_empty() {
        first_non_empty(&[str_at(v, &["customer_name"]), "Uber Eats Eater"]).to_owned()
    } else {
        eater_name
    };
    Ok(NormalizedDeliveryOrder {
        platform: DeliveryPlatform::UberEats,
        external_order_id: ext_id.to_owned(),
        display_code: format!("UE-{display}"),
        fulfillment,
        customer_name,
        customer_phone: first_non_empty(&[str_at(v, &["eater", "phone"]), str_at(v, &["customer_phone"])]).to_owned(),
        delivery_address: first_non_empty(&[
            str_at(v, &["eater", "delivery", "location", "address"]),
            str_at(v, &["delivery_address"]),
        ])
        .to_owned(),
        courier_pin: display.to_owned(),
        cutlery_requested: v
            .pointer("/cart/special_instructions")
            .and_then(Value::as_str)
            .is_some_and(|s| s.to_ascii_lowercase().contains("cutlery")),
        allergy_note: first_non_empty(&[str_at(v, &["cart", "special_instructions"]), str_at(v, &["allergy_note"])]).to_owned(),
        items,
        food_7pct_minor: food_7,
        drinks_19pct_minor: drinks_19,
        delivery_fee_minor: delivery_fee,
        tip_minor: tip,
        deposit_pfand_minor: pfand_0,
        gross_total_minor: gross,
        payment_status: "prepaid_platform".to_owned(),
        promised_at: first_non_empty(&[str_at(v, &["estimated_ready_for_pickup_at"]), str_at(v, &["promised_at"])]).to_owned(),
    })
}

fn parse_canonical(platform: DeliveryPlatform, v: &Value) -> Result<NormalizedDeliveryOrder, String> {
    let ext_id = first_non_empty(&[str_at(v, &["external_order_id"]), str_at(v, &["order_id"]), str_at(v, &["id"])]);
    if ext_id.is_empty() {
        return Err("Delivery payload missing external_order_id / id".to_owned());
    }
    let display = first_non_empty(&[str_at(v, &["display_code"]), str_at(v, &["order_code"]), ext_id]);
    let arr = v
        .get("items")
        .or_else(|| v.get("products"))
        .and_then(Value::as_array)
        .ok_or_else(|| "Delivery payload missing items array".to_owned())?;
    let mut items = Vec::new();
    for it in arr {
        let name = first_non_empty(&[str_at(it, &["name"]), str_at(it, &["title"]), "Dish"]).to_owned();
        let sku = first_non_empty(&[str_at(it, &["external_sku"]), str_at(it, &["sku"]), str_at(it, &["id"]), &name]).to_owned();
        let qty = u64_at(it, &["qty"]).max(u64_at(it, &["quantity"])).max(1);
        let unit_minor = u64_at(it, &["unit_minor"]).max(u64_at(it, &["price"]));
        let explicit = it.get("vat_bps").and_then(Value::as_u64).and_then(|x| u32::try_from(x).ok());
        let (vat_bps, is_deposit) = infer_vat_bps(&name, str_at(it, &["category"]), explicit)?;
        items.push(NormalizedDeliveryItem {
            external_sku: sku,
            name,
            qty,
            unit_minor,
            vat_bps,
            is_deposit,
            modifiers: Vec::new(),
            kitchen_note: str_at(it, &["kitchen_note"]).to_owned(),
        });
    }
    if items.is_empty() {
        return Err("Delivery order contains no items".to_owned());
    }
    let delivery_fee = u64_at(v, &["delivery_fee_minor"]);
    let tip = u64_at(v, &["tip_minor"]);
    let (food_7, drinks_19, pfand_0, gross) = sum_buckets(&items, delivery_fee, tip);
    let prefix = platform.as_str().chars().take(3).collect::<String>().to_ascii_uppercase();
    Ok(NormalizedDeliveryOrder {
        platform,
        external_order_id: ext_id.to_owned(),
        display_code: format!("{prefix}-{display}"),
        fulfillment: DeliveryFulfillment::parse_str(str_at(v, &["fulfillment"])),
        customer_name: first_non_empty(&[str_at(v, &["customer_name"]), "Online Guest"]).to_owned(),
        customer_phone: str_at(v, &["customer_phone"]).to_owned(),
        delivery_address: str_at(v, &["delivery_address"]).to_owned(),
        courier_pin: first_non_empty(&[str_at(v, &["courier_pin"]), display]).to_owned(),
        cutlery_requested: v.get("cutlery_requested").and_then(Value::as_bool).unwrap_or(false),
        allergy_note: str_at(v, &["allergy_note"]).to_owned(),
        items,
        food_7pct_minor: food_7,
        drinks_19pct_minor: drinks_19,
        delivery_fee_minor: delivery_fee,
        tip_minor: tip,
        deposit_pfand_minor: pfand_0,
        gross_total_minor: gross,
        payment_status: first_non_empty(&[str_at(v, &["payment_status"]), "prepaid_platform"]).to_owned(),
        promised_at: str_at(v, &["promised_at"]).to_owned(),
    })
}
