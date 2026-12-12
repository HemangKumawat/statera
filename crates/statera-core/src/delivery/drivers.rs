//! Built-in Zero-Middleware Delivery Aggregator Driver Catalog & Sandbox Payloads.

use serde::Serialize;
use serde_json::{Value, json};

use super::{CommissionTaxRegime, DeliveryPlatform};

#[derive(Debug, Clone, Serialize)]
pub struct DeliveryDriverSpec {
    pub slug: &'static str,
    pub name: &'static str,
    pub protocol: &'static str,
    pub legal_entity: &'static str,
    pub signature_header: &'static str,
    pub default_api_base: &'static str,
    pub default_commission_bps: u64,
    pub default_markup_bps: u64,
    pub tax_regime: CommissionTaxRegime,
    pub clearing_account: &'static str,
    pub supports_menu_push: bool,
    pub supports_auto_86: bool,
    pub supports_pause_snooze: bool,
    pub notes: &'static str,
}

/// Official catalog of built-in zero-middleware delivery platform drivers.
pub const BUILTIN_DELIVERY_DRIVERS: &[DeliveryDriverSpec] = &[
    DeliveryDriverSpec {
        slug: "lieferando",
        name: "Lieferando (Just Eat Takeaway)",
        protocol: "JET Connect / Flyt POS API",
        legal_entity: "yd. yourdelivery GmbH (DE)",
        signature_header: "X-Lieferando-Signature / X-Flyt-Api-Key",
        default_api_base: "https://api.flyt.io",
        default_commission_bps: 1400,
        default_markup_bps: 1000,
        tax_regime: CommissionTaxRegime::DeVat19,
        clearing_account: "1361",
        supports_menu_push: true,
        supports_auto_86: true,
        supports_pause_snooze: true,
        notes: "14% own-driver or 30% Scoober courier. Supports aliveUrl keep-alive, async 202 injection & item-availability 86.",
    },
    DeliveryDriverSpec {
        slug: "wolt",
        name: "Wolt (Merchant Venue & Order API)",
        protocol: "Wolt POS Integration API v1",
        legal_entity: "Wolt Enterprises Oy (FI · § 13b UStG)",
        signature_header: "WOLT-SIGNATURE",
        default_api_base: "https://pos-integration-service.wolt.com",
        default_commission_bps: 2800,
        default_markup_bps: 1500,
        tax_regime: CommissionTaxRegime::EuReverseCharge13b,
        clearing_account: "1362",
        supports_menu_push: true,
        supports_auto_86: true,
        supports_pause_snooze: true,
        notes: "Raw-body HMAC-SHA256 via WOLT-SIGNATURE. PATCH /venues/{id}/items for instant 86; EU reverse-charge commission invoice.",
    },
    DeliveryDriverSpec {
        slug: "ubereats",
        name: "Uber Eats (Marketplace Orders & Menu)",
        protocol: "Uber Eats API v2",
        legal_entity: "Uber Portier B.V. (NL · § 13b UStG)",
        signature_header: "X-Uber-Signature",
        default_api_base: "https://api.uber.com",
        default_commission_bps: 3000,
        default_markup_bps: 1500,
        tax_regime: CommissionTaxRegime::EuReverseCharge13b,
        clearing_account: "1363",
        supports_menu_push: true,
        supports_auto_86: true,
        supports_pause_snooze: true,
        notes: "Raw-body HMAC-SHA256 via X-Uber-Signature. 11.5m accept_pos_order window, PUT /v2/eats/stores/{id}/menus & suspend_until 86.",
    },
    DeliveryDriverSpec {
        slug: "glovo",
        name: "Glovo (Partner Orders API)",
        protocol: "Glovo Partner Webhook v1",
        legal_entity: "Glovoapp23 S.L. (ES · § 13b UStG)",
        signature_header: "Authorization / X-Glovo-Signature",
        default_api_base: "https://api.glovoapp.com",
        default_commission_bps: 2800,
        default_markup_bps: 1500,
        tax_regime: CommissionTaxRegime::EuReverseCharge13b,
        clearing_account: "1364",
        supports_menu_push: true,
        supports_auto_86: true,
        supports_pause_snooze: true,
        notes: "Direct partner webhook intake with courier pickup code & catalog 86 sync.",
    },
    DeliveryDriverSpec {
        slug: "boltfood",
        name: "Bolt Food (Provider API)",
        protocol: "Bolt Food Partner API",
        legal_entity: "Bolt Operations OÜ (EE · § 13b UStG)",
        signature_header: "X-Bolt-Signature",
        default_api_base: "https://food-api.bolt.eu",
        default_commission_bps: 2500,
        default_markup_bps: 1200,
        tax_regime: CommissionTaxRegime::EuReverseCharge13b,
        clearing_account: "1365",
        supports_menu_push: true,
        supports_auto_86: true,
        supports_pause_snooze: true,
        notes: "HMAC-SHA256 order dispatch, menu push, and EU § 13b commission settlement.",
    },
    DeliveryDriverSpec {
        slug: "deliveroo",
        name: "Deliveroo (Order & Menu API)",
        protocol: "Deliveroo Sync API v2",
        legal_entity: "Roofoods Ltd / Deliveroo EU",
        signature_header: "X-Deliveroo-Hmac-Sha256",
        default_api_base: "https://api.developers.deliveroo.com",
        default_commission_bps: 2800,
        default_markup_bps: 1500,
        tax_regime: CommissionTaxRegime::EuReverseCharge13b,
        clearing_account: "1366",
        supports_menu_push: true,
        supports_auto_86: true,
        supports_pause_snooze: true,
        notes: "Order events, preparation stages, and instant item unavailability sync.",
    },
    DeliveryDriverSpec {
        slug: "doordash",
        name: "DoorDash (Marketplace / Drive)",
        protocol: "DoorDash Storefront & Drive API",
        legal_entity: "DoorDash / Wolt International",
        signature_header: "X-DoorDash-Signature",
        default_api_base: "https://openapi.doordash.com",
        default_commission_bps: 2500,
        default_markup_bps: 1200,
        tax_regime: CommissionTaxRegime::EuReverseCharge13b,
        clearing_account: "1367",
        supports_menu_push: true,
        supports_auto_86: true,
        supports_pause_snooze: true,
        notes: "Marketplace orders and white-label courier dispatch for Direct webshop orders.",
    },
    DeliveryDriverSpec {
        slug: "foodora",
        name: "Foodora (Delivery Hero Middleware API)",
        protocol: "Delivery Hero Plugin API v2",
        legal_entity: "Delivery Hero / Foodora GmbH (DE/AT)",
        signature_header: "X-Foodora-Signature / Authorization",
        default_api_base: "https://integration-middleware.eu.restaurant-partners.com",
        default_commission_bps: 2500,
        default_markup_bps: 1200,
        tax_regime: CommissionTaxRegime::DeVat19,
        clearing_account: "1368",
        supports_menu_push: true,
        supports_auto_86: true,
        supports_pause_snooze: true,
        notes: "Delivery Hero / Foodora DACH order webhooks, catalog sync, and Auto-86 availability.",
    },
    DeliveryDriverSpec {
        slug: "dish",
        name: "DISH Order (Metro Hospitality)",
        protocol: "DISH POS Order Webhook",
        legal_entity: "Hospitality Digital GmbH (DE)",
        signature_header: "X-Dish-Signature / Authorization",
        default_api_base: "https://api.dish.co",
        default_commission_bps: 0,
        default_markup_bps: 0,
        tax_regime: CommissionTaxRegime::DeVat19,
        clearing_account: "1368",
        supports_menu_push: true,
        supports_auto_86: true,
        supports_pause_snooze: true,
        notes: "Zero-commission flat-fee Metro DISH Order bridge into Statera KDS & TSE.",
    },
    DeliveryDriverSpec {
        slug: "direct",
        name: "Statera Direct Online Order (€0 Commission)",
        protocol: "Native /order + /order.js Embed",
        legal_entity: "Own Restaurant Storefront",
        signature_header: "Native First-Party",
        default_api_base: "",
        default_commission_bps: 0,
        default_markup_bps: 0,
        tax_regime: CommissionTaxRegime::DirectZero,
        clearing_account: "1360",
        supports_menu_push: true,
        supports_auto_86: true,
        supports_pause_snooze: true,
        notes: "€0 commission pickup & own-driver delivery on your own domain — convert repeat diners with bag flyers.",
    },
];

/// Generate a realistic native platform JSON webhook payload for sandbox testing / demo.
#[must_use]
pub fn sample_native_webhook_payload(platform: DeliveryPlatform, order_id: &str) -> Value {
    let suffix = &order_id[order_id.len().saturating_sub(4)..];
    match platform {
        DeliveryPlatform::Lieferando => json!({
            "id": order_id,
            "orderNumber": suffix,
            "type": "delivery-by-merchant",
            "customer": { "name": "Tobias Becker", "phoneNumber": "+49 176 44112233" },
            "delivery": { "address": "Alt-Tegel 14, 13507 Berlin" },
            "cutlery": false,
            "notes": "Bitte ohne Erdnüsse, Klingel Becker 3. OG",
            "payment": { "isPaid": true, "deliveryFee": 250, "tip": 200 },
            "items": [
                { "plu": "MENU-1", "name": "Zanderfilet vom Grill", "category": "Hauptgang", "quantity": 1, "price": 2690, "children": [{ "name": "Extra Kräuterbutter" }] },
                { "plu": "MENU-4", "name": "Apfelschorle 0,4l", "category": "Getränke", "quantity": 2, "price": 450 }
            ]
        }),
        DeliveryPlatform::Wolt => json!({
            "order": {
                "id": order_id,
                "order_number": suffix,
                "consumer_name": "Hannah Lindner",
                "consumer_phone_number": "+49 151 99887766",
                "consumer_comment": "Allergie: Laktosefrei bitte",
                "delivery": {
                    "type": "homedelivery",
                    "location": { "formatted_address": "Berliner Str. 88, 13507 Berlin" },
                    "fee": { "amount": 299 }
                },
                "tip": { "amount": 150 },
                "items": [
                    { "id": "W-101", "sku": "MENU-2", "name": "Masala Dosa & Sambar", "category": { "name": "Hauptgang" }, "count": 2, "unit_price": { "amount": 1590 }, "options": [{ "value": "Scharf" }] },
                    { "id": "W-205", "sku": "MENU-5", "name": "Mango Lassi 0,3l", "category": { "name": "Getränke" }, "count": 1, "unit_price": { "amount": 550 } }
                ]
            }
        }),
        DeliveryPlatform::UberEats => json!({
            "id": order_id,
            "display_id": suffix,
            "type": "DELIVERY_BY_UBER",
            "eater": {
                "first_name": "Maximilian",
                "last_name": "Krüger",
                "phone": "+49 172 55443322",
                "delivery": { "location": { "address": "Schloßstraße 21, 13507 Berlin" } }
            },
            "cart": {
                "special_instructions": "Kein Besteck nötig",
                "items": [
                    {
                        "id": "UE-1",
                        "external_data": "MENU-3",
                        "title": "Butter Chicken & Basmati",
                        "quantity": 2,
                        "price": { "unit_price": { "amount": 1890 } },
                        "selected_modifier_groups": [{ "selected_items": [{ "title": "Garlic Naan" }] }],
                        "special_instructions": "Mild gewürzt"
                    },
                    {
                        "id": "UE-2",
                        "external_data": "MENU-6",
                        "title": "Riesling Schorle 0,2l",
                        "quantity": 1,
                        "price": { "unit_price": { "amount": 620 } }
                    }
                ]
            },
            "payment": { "charges": { "delivery_fee": { "amount": 199 }, "tip": { "amount": 200 } } }
        }),
        _ => json!({
            "external_order_id": order_id,
            "display_code": suffix,
            "fulfillment": "platform_courier",
            "customer_name": "Elena Novak",
            "delivery_address": "Seepromenade 9, 13507 Berlin",
            "delivery_fee_minor": 200,
            "items": [
                { "sku": "MENU-1", "name": "Kürbisrisotto", "category": "Hauptgang", "qty": 1, "unit_minor": 1950 },
                { "sku": "MENU-4", "name": "San Pellegrino 0,5l", "category": "Getränke", "qty": 1, "unit_minor": 420 }
            ]
        }),
    }
}
