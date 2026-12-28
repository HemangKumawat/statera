//! Phase 33 (`v0.17.0`) Room Capacity Matrix, Combo-Room Seeding, and Single-Source
//! Bilingual Menu (`DE`/`EN`) with 14 EU Allergens (`A`–`N`) & German LMZDV Additives (`1`–`15`).

use std::collections::BTreeMap;

use rusqlite::params;
use serde::{Deserialize, Serialize};
use statera_core::CompanyId;
use statera_core::hospitality::{DiningMode, MenuItemTaxKind, hospitality_vat_bps_with_rulepack};

use crate::db::{StateraDb, StoreError, to_i64, to_u64};
use crate::slice8::{MenuItemRow, VenueSpaceRow};

/// Official 14 EU Regulation (EU) No 1169/2011 food allergen codes (`A`–`N`) in DE & EN.
pub const EU_ALLERGENS_LEGEND: [(&str, &str, &str); 14] = [
    ("A", "Glutenhaltiges Getreide", "Cereals containing gluten"),
    ("B", "Krebstiere", "Crustaceans"),
    ("C", "Eier", "Eggs"),
    ("D", "Fisch", "Fish"),
    ("E", "Erdnüsse", "Peanuts"),
    ("F", "Sojabohnen", "Soybeans"),
    ("G", "Milch / Laktose", "Milk / Lactose"),
    ("H", "Schalenfrüchte (Nüsse)", "Tree nuts"),
    ("I", "Sellerie", "Celery"),
    ("J", "Senf", "Mustard"),
    ("K", "Sesamsamen", "Sesame seeds"),
    ("L", "Schwefeldioxid / Sulfite", "Sulphur dioxide / Sulphites"),
    ("M", "Lupinen", "Lupin"),
    ("N", "Weichtiere", "Molluscs"),
];

/// Official German LMZDV (`Zusatzstoffe`) codes (`1`–`15`) in DE & EN.
pub const DE_ADDITIVES_LEGEND: [(&str, &str, &str); 15] = [
    ("1", "Mit Farbstoff", "With food colouring"),
    ("2", "Mit Konservierungsstoff", "With preservative"),
    ("3", "Mit Antioxidationsmittel", "With antioxidant"),
    ("4", "Mit Geschmacksverstärker", "With flavour enhancer"),
    ("5", "Geschwefelt", "Sulphured"),
    ("6", "Geschwärzt", "Blackened"),
    ("7", "Gewachst", "Waxed"),
    ("8", "Mit Phosphat", "With phosphate"),
    ("9", "Mit Süßungsmittel(n)", "With sweetener(s)"),
    ("10", "Enthält eine Phenylalaninquelle", "Contains a source of phenylalanine"),
    ("11", "Koffeinhaltig", "Contains caffeine"),
    ("12", "Chininhaltig", "Contains quinine"),
    ("13", "Mit Taurin", "With taurine"),
    ("14", "Mit Nitritpökelsalz", "With nitrite curing salt"),
    ("15", "Mit Milcheiweiß", "With milk protein"),
];

#[must_use]
pub fn normalize_allergen_codes(raw: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    for item in raw {
        for tok in item.split([',', ';', ' ']) {
            let c = tok.trim().to_ascii_uppercase();
            if EU_ALLERGENS_LEGEND.iter().any(|(code, _, _)| *code == c) && !out.contains(&c) {
                out.push(c);
            }
        }
    }
    out
}

#[must_use]
pub fn normalize_additive_codes(raw: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    for item in raw {
        for tok in item.split([',', ';', ' ']) {
            let c = tok.trim().to_owned();
            if DE_ADDITIVES_LEGEND.iter().any(|(code, _, _)| *code == c) && !out.contains(&c) {
                out.push(c);
            }
        }
    }
    out
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct BulkVenueSpaceSpec {
    pub venue_name: String,
    pub room_name: String,
    #[serde(default)] pub capacity_seated: u64,
    #[serde(default)] pub capacity_standing: u64,
    #[serde(default)] pub notes: String,
    #[serde(default)] pub area_sqm: f64,
    #[serde(default)] pub capacity_by_seating: BTreeMap<String, u64>,
    #[serde(default)] pub blocks_rooms: Vec<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct ExtendedMenuItemSpec {
    pub venue_name: String,
    pub category: String,
    pub name: String,
    pub price_minor: u64,
    #[serde(default)] pub dining_mode: String,
    #[serde(default)] pub allergens: String,
    #[serde(default)] pub name_de: String,
    #[serde(default)] pub name_en: String,
    #[serde(default)] pub desc_de: String,
    #[serde(default)] pub desc_en: String,
    #[serde(default)] pub allergen_codes: Vec<String>,
    #[serde(default)] pub additive_codes: Vec<String>,
    #[serde(default)] pub dietary_tags: Vec<String>,
}

impl StateraDb {
    /// Upsert a venue room/hall with full `m²` dimensions, per-seating capacity matrix,
    /// and explicit combo-room blocking list (`blocks_rooms`).
    pub fn upsert_venue_space_extended(
        &mut self,
        company_id: CompanyId,
        spec: &BulkVenueSpaceSpec,
    ) -> Result<VenueSpaceRow, StoreError> {
        let mut norm_caps: BTreeMap<String, u64> = BTreeMap::new();
        for (k, &v) in &spec.capacity_by_seating {
            let nk = k.trim().to_ascii_lowercase().replace(['-', ' '], "_");
            if !nk.is_empty() && v > 0 {
                norm_caps.insert(nk, v);
            }
        }
        let blocks: Vec<String> = spec.blocks_rooms.iter().map(|s| s.trim().to_owned()).filter(|s| !s.is_empty()).collect();
        let caps_json = serde_json::to_string(&norm_caps)?;
        let blocks_json = serde_json::to_string(&blocks)?;
        let area = if spec.area_sqm.is_finite() && spec.area_sqm >= 0.0 { spec.area_sqm } else { 0.0 };
        self.conn_ref().execute(
            "INSERT INTO hospitality_venues
             (company_id, venue_name, room_name, capacity_seated, capacity_standing, notes,
              area_sqm, capacity_by_seating_json, blocks_rooms_json)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
             ON CONFLICT(company_id, venue_name, room_name) DO UPDATE SET
               capacity_seated = excluded.capacity_seated,
               capacity_standing = excluded.capacity_standing,
               notes = excluded.notes,
               area_sqm = excluded.area_sqm,
               capacity_by_seating_json = excluded.capacity_by_seating_json,
               blocks_rooms_json = excluded.blocks_rooms_json",
            params![
                to_i64(company_id)?, spec.venue_name.trim(), spec.room_name.trim(),
                to_i64(spec.capacity_seated)?, to_i64(spec.capacity_standing)?,
                spec.notes.trim(), area, caps_json, blocks_json
            ],
        )?;
        let id: i64 = self.conn_ref().query_row(
            "SELECT id FROM hospitality_venues WHERE company_id = ?1 AND venue_name = ?2 AND room_name = ?3",
            params![to_i64(company_id)?, spec.venue_name.trim(), spec.room_name.trim()],
            |r| r.get(0),
        )?;
        Ok(VenueSpaceRow {
            id: to_u64(id)?,
            company_id,
            venue_name: spec.venue_name.trim().to_owned(),
            room_name: spec.room_name.trim().to_owned(),
            capacity_seated: spec.capacity_seated,
            capacity_standing: spec.capacity_standing,
            notes: spec.notes.trim().to_owned(),
            area_sqm: area,
            capacity_by_seating: norm_caps,
            blocks_rooms: blocks,
        })
    }

    pub fn upsert_venue_spaces_bulk(
        &mut self,
        company_id: CompanyId,
        specs: &[BulkVenueSpaceSpec],
    ) -> Result<Vec<VenueSpaceRow>, StoreError> {
        let mut out = Vec::with_capacity(specs.len());
        for s in specs {
            if !s.venue_name.trim().is_empty() && !s.room_name.trim().is_empty() {
                out.push(self.upsert_venue_space_extended(company_id, s)?);
            }
        }
        Ok(out)
    }

    /// Add a single-source-of-truth bilingual menu item (`DE`/`EN`) with validated 14 EU allergens
    /// (`A`–`N`), German LMZDV `Zusatzstoffe` (`1`–`15`), and dietary tags.
    pub fn add_menu_item_extended(
        &mut self,
        company_id: CompanyId,
        spec: &ExtendedMenuItemSpec,
    ) -> Result<MenuItemRow, StoreError> {
        let today = crate::slice9::pos_floor::berlin_today_and_hhmm().0;
        let (rp, _) = self.active_statutory_rulepack(company_id)?;
        let mode = DiningMode::parse(&spec.dining_mode);
        let base_name = if spec.name.trim().is_empty() {
            if spec.name_de.trim().is_empty() { spec.name_en.trim() } else { spec.name_de.trim() }
        } else {
            spec.name.trim()
        };
        let name_de = if spec.name_de.trim().is_empty() { base_name.to_owned() } else { spec.name_de.trim().to_owned() };
        let name_en = if spec.name_en.trim().is_empty() { base_name.to_owned() } else { spec.name_en.trim().to_owned() };
        let kind = MenuItemTaxKind::parse_from_category(&format!("{} {base_name}", spec.category));
        let vat_bps = hospitality_vat_bps_with_rulepack(&rp, &today, kind, mode);
        let mut raw_al = spec.allergen_codes.clone();
        if raw_al.is_empty() && !spec.allergens.trim().is_empty() {
            raw_al.push(spec.allergens.clone());
        }
        let allergen_codes = normalize_allergen_codes(&raw_al);
        let additive_codes = normalize_additive_codes(&spec.additive_codes);
        let dietary_tags: Vec<String> = spec.dietary_tags.iter().map(|s| s.trim().to_ascii_lowercase()).filter(|s| !s.is_empty()).collect();
        let legacy_allergens = if spec.allergens.trim().is_empty() {
            allergen_codes.join(",")
        } else {
            spec.allergens.trim().to_owned()
        };
        self.conn_ref().execute(
            "INSERT INTO hospitality_menu_items
             (company_id, venue_name, category, name, price_minor, dining_mode, vat_bps, allergens,
              name_de, name_en, desc_de, desc_en, allergen_codes_json, additive_codes_json, dietary_tags_json)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)",
            params![
                to_i64(company_id)?, spec.venue_name.trim(), spec.category.trim(), base_name,
                to_i64(spec.price_minor)?, mode.as_str(), i64::from(vat_bps), legacy_allergens,
                name_de, name_en, spec.desc_de.trim(), spec.desc_en.trim(),
                serde_json::to_string(&allergen_codes)?,
                serde_json::to_string(&additive_codes)?,
                serde_json::to_string(&dietary_tags)?,
            ],
        )?;
        let id = to_u64(self.conn_ref().last_insert_rowid())?;
        Ok(MenuItemRow {
            id, company_id,
            venue_name: spec.venue_name.trim().to_owned(),
            category: spec.category.trim().to_owned(),
            name: base_name.to_owned(),
            price_minor: spec.price_minor,
            dining_mode: mode,
            vat_bps,
            allergens: legacy_allergens,
            sold_out: false,
            portions_left: None,
            name_de,
            name_en,
            desc_de: spec.desc_de.trim().to_owned(),
            desc_en: spec.desc_en.trim().to_owned(),
            allergen_codes,
            additive_codes,
            dietary_tags,
        })
    }

    pub fn update_menu_item_extended(
        &mut self,
        company_id: CompanyId,
        item_id: u64,
        spec: &ExtendedMenuItemSpec,
    ) -> Result<MenuItemRow, StoreError> {
        let today = crate::slice9::pos_floor::berlin_today_and_hhmm().0;
        let (rp, _) = self.active_statutory_rulepack(company_id)?;
        let mode = DiningMode::parse(&spec.dining_mode);
        let base_name = if spec.name.trim().is_empty() { spec.name_de.trim() } else { spec.name.trim() };
        let name_de = if spec.name_de.trim().is_empty() { base_name.to_owned() } else { spec.name_de.trim().to_owned() };
        let name_en = if spec.name_en.trim().is_empty() { base_name.to_owned() } else { spec.name_en.trim().to_owned() };
        let kind = MenuItemTaxKind::parse_from_category(&format!("{} {base_name}", spec.category));
        let vat_bps = hospitality_vat_bps_with_rulepack(&rp, &today, kind, mode);
        let allergen_codes = if spec.allergen_codes.is_empty() {
            normalize_allergen_codes(std::slice::from_ref(&spec.allergens))
        } else {
            normalize_allergen_codes(&spec.allergen_codes)
        };
        let additive_codes = normalize_additive_codes(&spec.additive_codes);
        let dietary_tags: Vec<String> = spec.dietary_tags.iter().map(|s| s.trim().to_ascii_lowercase()).filter(|s| !s.is_empty()).collect();
        let legacy_allergens = if spec.allergens.trim().is_empty() { allergen_codes.join(",") } else { spec.allergens.trim().to_owned() };
        let n = self.conn_ref().execute(
            "UPDATE hospitality_menu_items
             SET venue_name=?1, category=?2, name=?3, price_minor=?4, dining_mode=?5, vat_bps=?6, allergens=?7,
                 name_de=?8, name_en=?9, desc_de=?10, desc_en=?11,
                 allergen_codes_json=?12, additive_codes_json=?13, dietary_tags_json=?14
             WHERE company_id=?15 AND id=?16",
            params![
                spec.venue_name.trim(), spec.category.trim(), base_name,
                to_i64(spec.price_minor)?, mode.as_str(), i64::from(vat_bps), legacy_allergens,
                name_de, name_en, spec.desc_de.trim(), spec.desc_en.trim(),
                serde_json::to_string(&allergen_codes)?, serde_json::to_string(&additive_codes)?,
                serde_json::to_string(&dietary_tags)?, to_i64(company_id)?, to_i64(item_id)?
            ],
        )?;
        if n == 0 {
            return Err(StoreError::NotFound(format!("menu item #{item_id}")));
        }
        self.list_menu_items(company_id)?
            .into_iter()
            .find(|m| m.id == item_id)
            .ok_or_else(|| StoreError::NotFound(format!("menu item #{item_id}")))
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub struct PosTenderSplit { pub v_0: u64, pub v_7: u64, pub v_19: u64, pub v_tip: u64, pub pay_0: u64, pub pay_7: u64, pub pay_19: u64, pub pay_tip: u64 }

/// Exact cent-conserving split of 0%/7%/19% VAT items + tax-free tip (`§ 3 Nr. 51 EStG`) between voucher and cash/card.
pub fn split_pos_voucher_and_tender(raw_0: u64, raw_7: u64, raw_19: u64, tip_minor: u64, voucher_redeem: u64) -> PosTenderSplit {
    let raw_items = raw_0.saturating_add(raw_7).saturating_add(raw_19);
    let (v_items, v_tip) = (voucher_redeem.min(raw_items), voucher_redeem.saturating_sub(voucher_redeem.min(raw_items)).min(tip_minor));
    let (v_0, v_7, v_19) = if v_items == 0 || raw_items == 0 { (0, 0, 0) } else if v_items == raw_items { (raw_0, raw_7, raw_19) } else {
        let (tot, vi) = (u128::from(raw_items), u128::from(v_items));
        let a0 = u64::try_from((u128::from(raw_0) * vi + tot / 2) / tot).unwrap_or(0).min(raw_0).min(v_items);
        let rem1 = v_items.saturating_sub(a0);
        let a7 = u64::try_from((u128::from(raw_7) * vi + tot / 2) / tot).unwrap_or(0).min(raw_7).min(rem1);
        let rem2 = rem1.saturating_sub(a7);
        let a19 = rem2.min(raw_19);
        let overflow = rem2.saturating_sub(a19);
        let add7 = overflow.min(raw_7.saturating_sub(a7));
        let add0 = overflow.saturating_sub(add7).min(raw_0.saturating_sub(a0));
        (a0 + add0, a7 + add7, a19)
    };
    PosTenderSplit { v_0, v_7, v_19, v_tip, pay_0: raw_0.saturating_sub(v_0), pay_7: raw_7.saturating_sub(v_7), pay_19: raw_19.saturating_sub(v_19), pay_tip: tip_minor.saturating_sub(v_tip) }
}
