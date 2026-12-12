//! Native Outbound Payload Builders for Master Menu Push, Auto-86 Availability Sync,
//! Order Accept/Ready/Reject Callbacks, and Kitchen Busy Pause across Lieferando, Wolt,
//! Uber Eats, Glovo, Bolt Food, Deliveroo, and `DoorDash`.

use serde_json::{Value, json};

use super::{DeliveryPlatform, MenuSyncItemInput, apply_channel_markup};

/// Build exact platform-native Master Menu Push JSON with per-channel delivery markup & 86 states.
#[must_use]
pub fn build_native_menu_push_payload(
    platform: DeliveryPlatform,
    store_id: &str,
    venue_name: &str,
    markup_bps: u64,
    items: &[MenuSyncItemInput],
) -> (String, Value) {
    match platform {
        DeliveryPlatform::UberEats => {
            let ue_items: Vec<Value> = items
                .iter()
                .map(|m| {
                    let price = apply_channel_markup(m.base_price_minor, markup_bps);
                    json!({
                        "id": m.sku,
                        "external_data": format!("statera_item_{}", m.id),
                        "title": { "translations": { "de_DE": m.name, "en_US": m.name } },
                        "price_info": { "price": price },
                        "tax_info": { "tax_rate": f64::from(m.vat_bps) / 100.0 },
                        "suspension_info": if m.sold_out { json!({ "suspension": { "suspend_until": 4_102_444_800_u64, "reason": "OUT_OF_STOCK" } }) } else { Value::Null },
                    })
                })
                .collect();
            (
                format!("/v2/eats/stores/{store_id}/menus"),
                json!({ "venue": venue_name, "items": ue_items }),
            )
        }
        DeliveryPlatform::Wolt => {
            let w_items: Vec<Value> = items
                .iter()
                .map(|m| {
                    let price = apply_channel_markup(m.base_price_minor, markup_bps);
                    json!({
                        "external_id": m.sku,
                        "name": [{ "lang": "de", "value": m.name }],
                        "category": m.category,
                        "price": price,
                        "vat_percentage": f64::from(m.vat_bps) / 100.0,
                        "enabled": !m.sold_out,
                    })
                })
                .collect();
            (
                format!("/venues/{store_id}/menu"),
                json!({ "currency": "EUR", "venue": venue_name, "items": w_items }),
            )
        }
        DeliveryPlatform::Lieferando => {
            let jet_items: Vec<Value> = items
                .iter()
                .map(|m| {
                    let price = apply_channel_markup(m.base_price_minor, markup_bps);
                    json!({
                        "plu": m.sku,
                        "name": m.name,
                        "category": m.category,
                        "priceMinor": price,
                        "vatBps": m.vat_bps,
                        "available": !m.sold_out,
                    })
                })
                .collect();
            (
                format!("/restaurants/{store_id}/menu"),
                json!({ "restaurantId": store_id, "venue": venue_name, "items": jet_items }),
            )
        }
        _ => {
            let generic: Vec<Value> = items
                .iter()
                .map(|m| {
                    json!({
                        "sku": m.sku,
                        "name": m.name,
                        "category": m.category,
                        "price_minor": apply_channel_markup(m.base_price_minor, markup_bps),
                        "vat_bps": m.vat_bps,
                        "available": !m.sold_out,
                    })
                })
                .collect();
            (
                format!("/stores/{store_id}/menu"),
                json!({ "platform": platform.as_str(), "venue": venue_name, "items": generic }),
            )
        }
    }
}

/// Build exact platform-native single-item Auto-86 availability sync payload.
#[must_use]
pub fn build_native_availability_payload(
    platform: DeliveryPlatform,
    store_id: &str,
    external_sku: &str,
    item_name: &str,
    sold_out: bool,
    resume_unix: u64,
) -> (String, Value) {
    match platform {
        DeliveryPlatform::UberEats => (
            format!("/v2/eats/stores/{store_id}/menus/items/{external_sku}"),
            json!({
                "item_name": item_name,
                "suspension_info": {
                    "suspension": {
                        "suspend_until": if sold_out { Some(resume_unix) } else { None::<u64> },
                        "reason": if sold_out { "OUT_OF_STOCK" } else { "RESTOCKED" }
                    }
                }
            }),
        ),
        DeliveryPlatform::Wolt => (
            format!("/venues/{store_id}/items"),
            json!({ "data": [{ "sku": external_sku, "name": item_name, "enabled": !sold_out }] }),
        ),
        DeliveryPlatform::Lieferando => (
            format!("/restaurants/{store_id}/item-availability"),
            json!({ "items": [{ "plu": external_sku, "name": item_name, "available": !sold_out }] }),
        ),
        _ => (
            format!("/stores/{store_id}/items/{external_sku}/availability"),
            json!({ "sku": external_sku, "name": item_name, "available": !sold_out }),
        ),
    }
}

/// Build native order status callback payload (`accept`, `ready`, `reject`, `cancel`).
#[must_use]
pub fn build_native_order_callback(
    platform: DeliveryPlatform,
    store_id: &str,
    external_order_id: &str,
    action: &str,
    prep_mins: u64,
    reason: &str,
) -> (String, Value) {
    match (platform, action) {
        (DeliveryPlatform::UberEats, "accept") => (
            format!("/v2/eats/stores/{store_id}/orders/{external_order_id}/accept_pos_order"),
            json!({ "reason": "Accepted by Statera POS", "prep_time_mins": prep_mins, "external_reference_id": external_order_id }),
        ),
        (DeliveryPlatform::UberEats, "reject" | "cancel") => (
            format!("/v2/eats/stores/{store_id}/orders/{external_order_id}/deny_pos_order"),
            json!({ "reason": { "explanation": reason, "code": "ITEM_AVAILABILITY" } }),
        ),
        (DeliveryPlatform::Wolt, "accept") => (
            format!("/orders/{external_order_id}/accept"),
            json!({ "adjusted_pickup_time_mins": prep_mins }),
        ),
        (DeliveryPlatform::Wolt, "ready") => (
            format!("/orders/{external_order_id}/ready"),
            json!({ "status": "READY" }),
        ),
        (DeliveryPlatform::Wolt, "reject" | "cancel") => (
            format!("/orders/{external_order_id}/reject"),
            json!({ "reason": reason }),
        ),
        (DeliveryPlatform::Lieferando, "reject" | "cancel") => (
            format!("/order/{external_order_id}/sent-to-pos-failed"),
            json!({ "errorCode": "IN_USE", "reason": reason }),
        ),
        (DeliveryPlatform::Lieferando, act) => (
            format!("/order/{external_order_id}/{act}"),
            json!({ "prepMinutes": prep_mins, "status": act }),
        ),
        (_, act) => (
            format!("/stores/{store_id}/orders/{external_order_id}/{act}"),
            json!({ "prep_mins": prep_mins, "reason": reason }),
        ),
    }
}

/// Build native Store Busy / Pause Snooze payload.
#[must_use]
pub fn build_native_pause_payload(
    platform: DeliveryPlatform,
    store_id: &str,
    paused: bool,
    resume_unix: u64,
    reason: &str,
) -> (String, Value) {
    match platform {
        DeliveryPlatform::UberEats => (
            format!("/v1/eats/store/{store_id}/status"),
            json!({ "status": if paused { "PAUSED" } else { "ONLINE" }, "reason": reason, "resume_unix": resume_unix }),
        ),
        DeliveryPlatform::Wolt => (
            format!("/venues/{store_id}/online"),
            json!({ "status": if paused { "OFFLINE" } else { "ONLINE" }, "until": resume_unix }),
        ),
        DeliveryPlatform::Lieferando => (
            format!("/restaurants/{store_id}/availability"),
            json!({ "available": !paused, "reason": reason, "resumeAtUnix": resume_unix }),
        ),
        _ => (
            format!("/stores/{store_id}/status"),
            json!({ "paused": paused, "resume_unix": resume_unix, "reason": reason }),
        ),
    }
}
