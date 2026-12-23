//! Lean-4-mirrored Hospitality VAT (`19%` dine-in / `7%` takeaway / `0%` exempt),
//! Digital Loyalty & Gift Voucher deferred-liability conservation (`SKR03 1718`).
//!
//! Mirrors `proof/HospitalityAndDocs.lean` 1-to-1. `#![forbid(unsafe_code)]`.

use serde::{Deserialize, Serialize};

use crate::MinorUnits;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DiningMode {
    DineIn,
    Takeaway,
    TaxExempt,
}

impl DiningMode {
    pub fn parse(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "takeaway" | "to_go" | "delivery" | "7" => Self::Takeaway,
            "tax_exempt" | "tax-exempt" | "exempt" | "steuerfrei" | "0" => Self::TaxExempt,
            _ => Self::DineIn,
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::DineIn => "dine_in",
            Self::Takeaway => "takeaway",
            Self::TaxExempt => "tax_exempt",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VoucherRedeemOutcome {
    Redeemed { new_balance: MinorUnits },
    RejectedZero,
    RejectedInsufficient,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MenuItemTaxKind {
    Food,
    Drink,
    ComboBuffet,
    TaxExempt,
}

/// Token-boundary + safe compound matcher for German/English beverages (full Unicode lowercase).
/// Prevents false-positive substring collisions (`Schweineschnitzel` != `wein`, `Rumpsteak` != `tea`,
/// `Grillplatte` != `latte`, `Salatbar` != `bar`, `Aubergine` != `gin`) while catching `"GETRÄNKE"`,
/// `"Sekt & Aperitif"`, `"Spirituosen"`, `"Säfte & Wasser"`, `"Rotwein"`, `"Apfelschorle"`, `"Tee"`, etc.
#[must_use]
pub fn is_german_beverage_text(raw: &str) -> bool {
    const EXACT_DRINK_TOKENS: &[&str] = &[
        "bar", "wein", "weine", "wine", "wines", "tee", "tees", "tea", "teas",
        "gin", "rum", "vodka", "wodka", "whisky", "whiskey", "spritz", "latte",
        "sekt", "prosecco", "champagner", "champagne", "aperitif", "apéritif",
        "digestif", "likör", "likoer", "schnaps", "pils", "pilsner", "weizen",
        "helles", "kölsch", "koelsch", "altbier", "radler", "cola", "fanta",
        "sprite", "spezi", "limo", "wasser", "water", "saft", "säfte", "saefte",
        "juice", "lassi", "chai", "matcha", "mate", "cider", "cidre", "sake",
    ];
    const SAFE_COMPOUND_STEMS: &[&str] = &[
        "getränk", "getraenk", "drink", "beverage", "bier", "beer", "cocktail",
        "kaffee", "coffee", "espresso", "cappuccino", "schorle", "limonad",
        "spirituos", "alkohol", "alcohol", "pellegrino", "riesling", "champagn",
        "prosecco", "aperitif", "apéritif", "rotwein", "weißwein", "weisswein",
        "roséwein", "rosewein", "glühwein", "gluehwein", "hauswein", "apfelwein",
        "fruchtwein", "weinbar", "cocktailbar", "eistee", "kräutertee", "kraeutertee",
        "schwarztee", "grüntee", "gruentee", "früchtetee", "fruechtetee",
        "mineralwasser", "tafelwasser", "leitungswasser", "orangensaft", "apfelsaft",
        "traubensaft", "fruchtsaft", "multivitaminsaft", "milchshake", "smoothie", "likör", "likoer",
    ];
    const CULINARY_FOOD_SUFFIXES: &[&str] = &[
        "teig", "braten", "haxe", "gulasch", "sauce", "soße", "sosse", "kuchen", "torte",
        "törtchen", "eis", "creme", "crème", "mousse", "pudding", "suppe", "salat", "gelee",
        "konfitüre", "marmelade", "praline", "pralinen", "schokolade", "trüffel", "käse",
        "kaese", "wurst", "schinken", "fisch", "fleisch", "filet", "steak", "schnitzel",
        "brot", "brötchen", "gebäck", "risotto", "pasta", "nudeln", "dressing", "marinade",
        "glasur", "reduktion", "fond", "ragout", "geschnetzeltes", "knödel", "spätzle",
        "pfanne", "gericht", "teller", "bowl", "sorbet", "brezel", "tomate", "tomaten",
    ];
    const BEVERAGE_PACKAGE_SUFFIXES: &[&str] = &[
        "pauschale", "begleitung", "empfang", "flatrate", "flat", "probe", "paket", "karte",
    ];
    const BEVERAGE_PACKAGE_PREFIXES: &[&str] = &[
        "wein", "sekt", "tee", "wasser", "saft", "säfte", "saefte", "bier", "kaffee",
        "cocktail", "getränk", "getraenk", "champagner", "prosecco", "aperitif", "apéritif",
        "spritz", "drink", "alkohol", "spirituos", "gin", "rum", "whisky", "whiskey",
    ];
    const PLACE_SECTION_NOUNS: &[&str] = &[
        "biergarten", "kaffeehaus", "weinstube", "bierhaus", "bierstube", "weinberg",
        "weinkeller", "brauhaus", "teehaus", "teesalon", "kaffeerösterei", "kaffeeroesterei",
    ];
    let is_food_compound = |t: &str| -> bool {
        PLACE_SECTION_NOUNS.contains(&t)
            || CULINARY_FOOD_SUFFIXES.iter().any(|suf| t.len() > suf.len() && t.ends_with(suf))
            || (t.ends_with("cocktail")
                && (t.starts_with("garnelen") || t.starts_with("krabben") || t.starts_with("shrimp")
                    || t.starts_with("scampi") || t.starts_with("meeresfr") || t.starts_with("obst")
                    || t.starts_with("frucht") || t.starts_with("tomaten")))
    };
    let is_beverage_package_compound = |t: &str| -> bool {
        BEVERAGE_PACKAGE_SUFFIXES.iter().any(|suf| {
            t.strip_suffix(suf).is_some_and(|pre| {
                let p = pre.trim_end_matches(['e', 'n', 's']);
                !pre.contains("schwein")
                    && BEVERAGE_PACKAGE_PREFIXES.iter().any(|bp| pre == *bp || p == *bp || pre.ends_with(bp))
            })
        })
    };
    let low = raw.trim().to_lowercase();
    let tokens: Vec<&str> = low
        .split(|c: char| !c.is_alphanumeric())
        .filter(|s| !s.is_empty())
        .collect();
    tokens.iter().any(|t| {
        if is_food_compound(t) {
            return false;
        }
        EXACT_DRINK_TOKENS.contains(t)
            || is_beverage_package_compound(t)
            || SAFE_COMPOUND_STEMS.iter().any(|stem| t.contains(stem))
            || t.ends_with("saft")
            || t.ends_with("schorle")
            || t.ends_with("wasser")
            || t.ends_with("bier")
            || t.ends_with("limonade")
            || t.ends_with("kaffee")
            || (t.ends_with("wein") && !t.contains("schwein"))
            || (t.ends_with("tee") && *t != "entree" && *t != "entrée" && !t.ends_with("pattee"))
    })
}

/// Shared German deposit/reusable-container classifier (`Pfand` / `Mehrweg` § 33 `VerpackG`, 0% VAT liability).
#[must_use]
pub fn is_pfand_deposit_text(raw: &str) -> bool {
    let low = raw.trim().to_ascii_lowercase();
    low.contains("pfand") || low.contains("deposit") || low.contains("mehrweg")
}

/// Returns `true` iff `raw` is a syntactically valid non-German EU-27 (plus `EL`/`XI`) VAT ID for `§ 4 Nr. 1b UStG` (`K`).
#[must_use]
pub fn is_eu_non_de_vat_id(raw: &str) -> bool {
    const EU_NON_DE: &[&str] = &[
        "AT", "BE", "BG", "CY", "CZ", "DK", "EE", "EL", "ES", "FI", "FR", "GR", "HR", "HU",
        "IE", "IT", "LT", "LU", "LV", "MT", "NL", "PL", "PT", "RO", "SE", "SI", "SK", "XI",
    ];
    let s = raw.trim();
    if s.len() < 4 || s.len() > 20 || !s.is_ascii() {
        return false;
    }
    let prefix = &s[..2];
    EU_NON_DE.iter().any(|&p| p.eq_ignore_ascii_case(prefix))
        && s.bytes().all(|b| b.is_ascii_alphanumeric())
}

impl MenuItemTaxKind {
    #[must_use]
    pub fn parse_from_category(category: &str) -> Self {
        let low = category.trim().to_lowercase();
        let has_mixed_combo_hint = low.contains("buffet") || low.contains("kombi") || low.contains("combo")
            || low.contains("speise") || low.contains("essen") || low.contains("menü") || low.contains("menu")
            || low.contains("tagung") || low.contains("catering") || low.contains("food");
        if is_pfand_deposit_text(&low) || low.contains("exempt") || low.contains("steuerfrei") {
            Self::TaxExempt
        } else if low.contains("pauschale") && is_german_beverage_text(&low) && !has_mixed_combo_hint {
            Self::Drink
        } else if low.contains("buffet") || low.contains("kombi") || low.contains("combo") || low.contains("pauschale") {
            Self::ComboBuffet
        } else if is_german_beverage_text(&low) {
            Self::Drink
        } else {
            Self::Food
        }
    }
}

/// Mirrors `Statera.HospitalityAndDocs.hospitalityVatBps` (legacy mode-only mapping).
pub const fn hospitality_vat_bps(mode: DiningMode) -> u32 {
    match mode {
        DiningMode::DineIn => 1900,
        DiningMode::Takeaway => 700,
        DiningMode::TaxExempt => 0,
    }
}

/// Effective-dated German gastronomy VAT rate in basis points (`§ 12 Abs. 2 Nr. 15 UStG`),
/// evaluated against a supplied live/OTA `StatutoryRulepack`.
#[must_use]
pub fn hospitality_vat_bps_with_rulepack(
    rp: &crate::statutory_rules::StatutoryRulepack,
    iso_date: &str,
    kind: MenuItemTaxKind,
    mode: DiningMode,
) -> u32 {
    if matches!(mode, DiningMode::TaxExempt) || matches!(kind, MenuItemTaxKind::TaxExempt) {
        return 0;
    }
    match kind {
        // Unsplit combos/buffets default conservatively to 19% unless explicitly split 70/30 via `split_combo_meal_minor`.
        MenuItemTaxKind::Drink | MenuItemTaxKind::ComboBuffet => {
            u32::try_from(rp.gastro_drink_vat_bps).unwrap_or(1900)
        }
        MenuItemTaxKind::Food => {
            let entry = crate::statutory_rules::resolve_gastro_food_vat(rp, iso_date);
            let bps = match mode {
                DiningMode::DineIn => entry.dine_in_bps,
                DiningMode::Takeaway => entry.takeaway_bps,
                DiningMode::TaxExempt => 0,
            };
            u32::try_from(bps).unwrap_or(700)
        }
        MenuItemTaxKind::TaxExempt => 0,
    }
}

/// Effective-dated German gastronomy VAT rate in basis points (`§ 12 Abs. 2 Nr. 15 UStG`):
/// - `2026-01-01+`: ALL food (dine-in AND takeaway) = **7%** (`700` bps); drinks = **19%** (`1900` bps).
/// - `2024..=2025`: dine-in food = 19%, takeaway food = 7%.
#[must_use]
pub fn hospitality_vat_bps_effective(iso_date: &str, kind: MenuItemTaxKind, mode: DiningMode) -> u32 {
    let rp = crate::statutory_rules::embedded_de_rulepack();
    hospitality_vat_bps_with_rulepack(&rp, iso_date, kind, mode)
}

/// Calls spec-synthesized `verified_kernels::voucher_liability::can_issue`.
pub const fn can_issue_voucher(amount_minor: MinorUnits) -> bool {
    crate::verified_kernels::voucher_liability::can_issue(
        &crate::verified_kernels::voucher_liability::Parameters { amount_minor },
        &crate::verified_kernels::voucher_liability::State { balance_minor: 0 },
    )
}

/// Calls spec-synthesized `verified_kernels::voucher_liability::{can_redeem, redeem_balance}`.
pub const fn redeem_voucher(balance: MinorUnits, amount: MinorUnits) -> VoucherRedeemOutcome {
    let p = crate::verified_kernels::voucher_liability::Parameters { amount_minor: amount };
    let u = crate::verified_kernels::voucher_liability::State { balance_minor: balance };
    if amount == 0 {
        VoucherRedeemOutcome::RejectedZero
    } else if !crate::verified_kernels::voucher_liability::can_redeem(&p, &u) {
        VoucherRedeemOutcome::RejectedInsufficient
    } else {
        VoucherRedeemOutcome::Redeemed {
            new_balance: crate::verified_kernels::voucher_liability::redeem_balance(&p, &u),
        }
    }
}

/// Mirrors `Statera.HospitalityAndDocs.addLoyaltyPoints`.
pub const fn add_loyalty_points(current: u64, earned: u64) -> u64 {
    current.saturating_add(earned)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hospitality_vat_and_voucher_conservation() {
        assert_eq!(hospitality_vat_bps(DiningMode::DineIn), 1900);
        assert_eq!(hospitality_vat_bps(DiningMode::Takeaway), 700);
        assert_eq!(hospitality_vat_bps(DiningMode::TaxExempt), 0);
        assert!(!can_issue_voucher(0));
        assert!(can_issue_voucher(5000));
        assert_eq!(
            redeem_voucher(5000, 6000),
            VoucherRedeemOutcome::RejectedInsufficient
        );
        assert_eq!(
            redeem_voucher(5000, 2000),
            VoucherRedeemOutcome::Redeemed { new_balance: 3000 }
        );
        assert!(add_loyalty_points(10, 5) >= 10);
    }

    #[test]
    fn drink_classification_packages_vs_culinary_foods() {
        for drink in [
            "Weinpauschale",
            "Sektpauschale",
            "Teepauschale",
            "Wasserpauschale",
            "Saftpauschale",
            "Weinbegleitung",
            "Sektempfang",
            "Getränkepaket",
        ] {
            assert_eq!(MenuItemTaxKind::parse_from_category(drink), MenuItemTaxKind::Drink, "{drink}");
        }
        for food in [
            "Bierteig",
            "Rotweinsauce",
            "Garnelencocktail",
            "Kaffeekuchen",
            "Schweinepaket",
            "Entree",
        ] {
            assert_eq!(MenuItemTaxKind::parse_from_category(food), MenuItemTaxKind::Food, "{food}");
        }
        assert_eq!(MenuItemTaxKind::parse_from_category("Schweinpauschale"), MenuItemTaxKind::ComboBuffet);
        assert_eq!(MenuItemTaxKind::parse_from_category("Biergarten Brezel"), MenuItemTaxKind::Food);
        assert_eq!(MenuItemTaxKind::parse_from_category("Kaffeehaus Apfelstrudel"), MenuItemTaxKind::Food);
        for pfand in ["Becher Pfand", "Flaschenpfand Bier", "Mehrwegbox", "Bottle Deposit"] {
            assert!(is_pfand_deposit_text(pfand), "{pfand}");
            assert_eq!(MenuItemTaxKind::parse_from_category(pfand), MenuItemTaxKind::TaxExempt, "{pfand}");
        }
        assert!(is_eu_non_de_vat_id("FR12345678901"));
        assert!(is_eu_non_de_vat_id("XI123456789"));
        assert!(!is_eu_non_de_vat_id("DE123456789"));
        assert!(!is_eu_non_de_vat_id("CH123456"));
        assert!(!is_eu_non_de_vat_id("GB123456789"));
    }
}
