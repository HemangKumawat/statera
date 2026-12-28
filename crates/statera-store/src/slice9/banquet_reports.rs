//! Phase 33 (`v0.17.0`) Banquet Archive Filtered Search (`Veranstaltungsbelegungsliste`),
//! Daily/Weekly Kitchen Prep Aggregation (`Küchen-Sammelliste`), and Idempotent Source Lookup.

use std::collections::BTreeMap;

use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};
use statera_core::CompanyId;

use crate::db::{StateraDb, StoreError, to_i64, to_u64};
use crate::slice9::BanquetBookingRow;

/// Filter parameters for Banquet archive search & Excel/CSV export (`Veranstaltungsbelegungsliste`).
#[derive(Debug, Clone, Default, Deserialize)]
pub struct BanquetSearchFilter {
    #[serde(default)] pub from: String,
    #[serde(default)] pub to: String,
    #[serde(default)] pub include_inactive: bool,
    #[serde(default)] pub state: String,
    #[serde(default)] pub venue: String,
    #[serde(default)] pub room: String,
    #[serde(default)] pub q: String,
}

/// Aggregated Kitchen Prep (`Küchen-Sammelliste`) entry across banquet events & restaurant reservations.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct KitchenPrepEntry {
    pub source_kind: String, // "banquet" | "reservation"
    pub id: u64,
    pub date: String,
    pub time_window: String,
    pub venue_name: String,
    pub room_or_table: String,
    pub title: String,
    pub guests: u64,
    pub vegan: u64,
    pub vegetarian: u64,
    pub halal: u64,
    pub gluten_free: u64,
    pub courses: Vec<String>,
    pub allergens_note: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct KitchenPrepReport {
    pub from: String,
    pub to: String,
    pub total_events: usize,
    pub total_guests: u64,
    pub total_vegan: u64,
    pub total_vegetarian: u64,
    pub total_halal: u64,
    pub total_gluten_free: u64,
    pub dish_totals: BTreeMap<String, u64>,
    pub entries: Vec<KitchenPrepEntry>,
}

impl StateraDb {
    /// Filter banquet bookings by arbitrary date range, past/cancelled visibility, state, venue, room & query.
    pub fn search_banquet_bookings(
        &self,
        company_id: CompanyId,
        f: &BanquetSearchFilter,
        allowed_venues: &[String],
    ) -> Result<Vec<BanquetBookingRow>, StoreError> {
        let today = crate::slice9::berlin_today_and_hhmm().0;
        let q_low = f.q.trim().to_ascii_lowercase();
        let st_low = f.state.trim().to_ascii_lowercase();
        let from_s = f.from.trim();
        let to_s = f.to.trim();
        let mut rows = self.list_banquet_bookings(company_id)?;
        rows.retain(|b| {
            if !allowed_venues.is_empty() && !allowed_venues.iter().any(|v| v.trim().eq_ignore_ascii_case(b.venue_name.trim())) {
                return false;
            }
            if !f.venue.trim().is_empty() && !f.venue.trim().eq_ignore_ascii_case("ALL")
                && !b.venue_name.trim().eq_ignore_ascii_case(f.venue.trim())
            {
                return false;
            }
            if !f.room.trim().is_empty() && !b.room_name.to_ascii_lowercase().contains(&f.room.trim().to_ascii_lowercase()) {
                return false;
            }
            let day_from = b.occ_from.get(..10).unwrap_or("");
            let day_until = b.occ_until.get(..10).unwrap_or(day_from);
            if !from_s.is_empty() && day_until < from_s { return false; }
            if !to_s.is_empty() && day_from > to_s { return false; }
            if !f.include_inactive {
                if matches!(b.state.as_str(), "storniert" | "abgeschlossen") { return false; }
                if from_s.is_empty() && !day_until.is_empty() && day_until < today.as_str() { return false; }
            }
            if !st_low.is_empty() && st_low != "all" && st_low != "alle" && b.state.to_ascii_lowercase() != st_low {
                return false;
            }
            if !q_low.is_empty() {
                let hay = format!(
                    "{} {} {} {} {} {} {}",
                    b.ext.va_number, b.title, b.contact_name, b.venue_name, b.room_name, b.event_type, b.notes
                ).to_ascii_lowercase();
                if !hay.contains(&q_low) { return false; }
            }
            true
        });
        Ok(rows)
    }

    /// Aggregate daily/weekly Kitchen Prep Sheet (`Küchen-Sammelliste`) across all active
    /// banquet events AND restaurant table reservations in `[from, to]`.
    pub fn build_kitchen_prep_report(
        &self,
        company_id: CompanyId,
        from: &str,
        to: &str,
        venue_filter: Option<&str>,
        allowed_venues: &[String],
    ) -> Result<KitchenPrepReport, StoreError> {
        let today = crate::slice9::berlin_today_and_hhmm().0;
        let from_d = if from.trim().is_empty() { today } else { from.trim().to_owned() };
        let to_d = if to.trim().is_empty() { from_d.clone() } else { to.trim().to_owned() };
        let mut entries = Vec::new();
        let mut dish_totals: BTreeMap<String, u64> = BTreeMap::new();
        let (mut total_guests, mut total_vegan, mut total_veg, mut total_halal, mut total_gf) = (0_u64, 0_u64, 0_u64, 0_u64, 0_u64);

        let bookings = self.search_banquet_bookings(
            company_id,
            &BanquetSearchFilter {
                from: from_d.clone(), to: to_d.clone(), include_inactive: false,
                venue: venue_filter.unwrap_or("").to_owned(), ..BanquetSearchFilter::default()
            },
            allowed_venues,
        )?;
        for b in bookings.into_iter().filter(|b| matches!(b.state.as_str(), "option" | "bestaetigt")) {
            let menu_v: serde_json::Value = serde_json::from_str(&b.ext.menu_spec_json).unwrap_or_default();
            let diet = menu_v.get("dietary").cloned().unwrap_or_default();
            let vegan = diet.get("vegan").and_then(serde_json::Value::as_u64).unwrap_or(0);
            let veg = diet.get("vegetarian").and_then(serde_json::Value::as_u64).unwrap_or(0);
            let halal = diet.get("halal").and_then(serde_json::Value::as_u64).unwrap_or(0);
            let gf = diet.get("gluten_free").and_then(serde_json::Value::as_u64).unwrap_or(0);
            let mut courses = Vec::new();
            if let Some(arr) = menu_v.get("courses").and_then(serde_json::Value::as_array) {
                for c in arr {
                    let cname = c.as_str().map(str::to_owned).or_else(|| c.get("name").and_then(serde_json::Value::as_str).map(str::to_owned));
                    if let Some(name) = cname && !name.trim().is_empty() {
                        let portions = c.get("portions").and_then(serde_json::Value::as_u64).unwrap_or(b.guests.max(1));
                        *dish_totals.entry(name.trim().to_owned()).or_insert(0) += portions;
                        courses.push(format!("{} ({portions}x)", name.trim()));
                    }
                }
            }
            let allergens_note = diet.get("allergens_note").and_then(serde_json::Value::as_str).unwrap_or("").to_owned();
            total_guests += b.guests; total_vegan += vegan; total_veg += veg; total_halal += halal; total_gf += gf;
            entries.push(KitchenPrepEntry {
                source_kind: "banquet".to_owned(), id: b.id,
                date: b.event_start.get(..10).unwrap_or("").to_owned(),
                time_window: format!("{}–{}", b.event_start.get(11..16).unwrap_or(""), b.event_end.get(11..16).unwrap_or("")),
                venue_name: b.venue_name, room_or_table: b.room_name,
                title: if b.ext.va_number.is_empty() { b.title } else { format!("[{}] {}", b.ext.va_number, b.title) },
                guests: b.guests, vegan, vegetarian: veg, halal, gluten_free: gf, courses, allergens_note,
            });
        }

        for r in self.list_pos_table_reservations(company_id, None)? {
            if matches!(r.status.as_str(), "cancelled" | "no_show") { continue; }
            if r.res_date < from_d || r.res_date > to_d { continue; }
            if !allowed_venues.is_empty() && !allowed_venues.iter().any(|v| v.trim().eq_ignore_ascii_case(r.venue_name.trim())) { continue; }
            if let Some(vf) = venue_filter && !vf.trim().is_empty() && !vf.trim().eq_ignore_ascii_case("ALL")
                && !r.venue_name.trim().eq_ignore_ascii_case(vf.trim()) { continue; }
            let dt_low = format!("{} {}", r.dietary_tags, r.notes).to_ascii_lowercase();
            let vegan = u64::from(dt_low.contains("vegan"));
            let veg = u64::from(dt_low.contains("vegetar"));
            let halal = u64::from(dt_low.contains("halal"));
            let gf = u64::from(dt_low.contains("gluten"));
            total_guests += r.party_size; total_vegan += vegan; total_veg += veg; total_halal += halal; total_gf += gf;
            entries.push(KitchenPrepEntry {
                source_kind: "reservation".to_owned(), id: r.id, date: r.res_date,
                time_window: format!("{}–{}", r.start_time, r.end_time),
                venue_name: r.venue_name, room_or_table: r.table_label,
                title: format!("Table: {}", r.guest_name), guests: r.party_size,
                vegan, vegetarian: veg, halal, gluten_free: gf, courses: Vec::new(),
                allergens_note: if r.dietary_tags.is_empty() { r.notes } else { r.dietary_tags },
            });
        }
        entries.sort_by(|a, b| a.date.cmp(&b.date).then_with(|| a.time_window.cmp(&b.time_window)));
        Ok(KitchenPrepReport {
            from: from_d, to: to_d, total_events: entries.len(), total_guests,
            total_vegan, total_vegetarian: total_veg, total_halal, total_gluten_free: total_gf,
            dish_totals, entries,
        })
    }

    /// Look up existing migrated booking ID by `(company_id, source_model, source_id)` for idempotent re-imports.
    pub fn find_banquet_by_source(
        &self,
        company_id: CompanyId,
        source_model: &str,
        source_id: &str,
    ) -> Result<Option<u64>, StoreError> {
        let row: Option<i64> = self
            .conn_ref()
            .query_row(
                "SELECT id FROM banquet_bookings WHERE company_id = ?1 AND source_model = ?2 AND source_id = ?3 LIMIT 1",
                params![to_i64(company_id)?, source_model.trim(), source_id.trim()],
                |r| r.get(0),
            )
            .optional()?;
        row.map(to_u64).transpose()
    }
}
