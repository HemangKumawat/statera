//! Phase 33 (`v0.17.0`) Banquet Multi-Room Sub-Functions (`Unterveranstaltungen`),
//! Structured Function-Sheet (BEO) Schema, Contract Milestones, Clone, Filtered Search,
//! Kitchen Prep Aggregation (`Küchen-Sammelliste`), and Lossless PMS/Excel Migrator.

use std::collections::BTreeMap;

use chrono::{Datelike, NaiveDate, Utc};
use rusqlite::params;
use serde::{Deserialize, Serialize};
use statera_core::CompanyId;

use crate::db::{StateraDb, StoreError, to_i64, to_u64};
use crate::slice9::{BanquetBookingRow, NewBanquetBooking};

/// Flattened v0.17 structured Function-Sheet, multi-room grouping, contract lifecycle,
/// finance link, and portal clawback fields persisted on `banquet_bookings`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct BanquetExtendedMeta {
    #[serde(default)]
    pub va_number: String,
    #[serde(default)]
    pub parent_event_id: Option<u64>,
    #[serde(default)]
    pub source_model: String,
    #[serde(default)]
    pub source_id: String,
    #[serde(default)]
    pub seating_style: String,
    #[serde(default = "default_json_arr")]
    pub run_of_show_json: String,
    #[serde(default = "default_json_obj")]
    pub menu_spec_json: String,
    #[serde(default = "default_json_arr")]
    pub av_equipment_json: String,
    #[serde(default)]
    pub sales_order_id: Option<u64>,
    #[serde(default)]
    pub invoice_id: Option<u64>,
    #[serde(default = "default_deposit_pct_bps")]
    pub deposit_pct_bps: u64,
    #[serde(default)]
    pub deposit_minor: u64,
    #[serde(default)]
    pub deposit_due_date: String,
    #[serde(default)]
    pub deposit_paid_at: String,
    #[serde(default)]
    pub deposit_payment_method: String,
    #[serde(default)]
    pub cancel_free_until: String,
    #[serde(default)]
    pub headcount_deadline: String,
    #[serde(default = "default_json_obj")]
    pub logistics_json: String,
    #[serde(default)]
    pub lead_portal_source: String,
    #[serde(default)]
    pub portal_clawback_warning: String,
}

fn default_json_arr() -> String { "[]".to_owned() }
fn default_json_obj() -> String { "{}".to_owned() }
const fn default_deposit_pct_bps() -> u64 { 1500 }

/// Partial/full update payload for extended banquet Function-Sheet & contract fields.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct UpdateBanquetExtended {
    #[serde(default)] pub va_number: Option<String>,
    #[serde(default)] pub parent_event_id: Option<Option<u64>>,
    #[serde(default)] pub seating_style: Option<String>,
    #[serde(default)] pub run_of_show_json: Option<String>,
    #[serde(default)] pub menu_spec_json: Option<String>,
    #[serde(default)] pub av_equipment_json: Option<String>,
    #[serde(default)] pub sales_order_id: Option<Option<u64>>,
    #[serde(default)] pub invoice_id: Option<Option<u64>>,
    #[serde(default)] pub deposit_pct_bps: Option<u64>,
    #[serde(default)] pub deposit_minor: Option<u64>,
    #[serde(default)] pub deposit_due_date: Option<String>,
    #[serde(default)] pub deposit_paid_at: Option<String>,
    #[serde(default)] pub deposit_payment_method: Option<String>,
    #[serde(default)] pub cancel_free_until: Option<String>,
    #[serde(default)] pub headcount_deadline: Option<String>,
    #[serde(default)] pub logistics_json: Option<String>,
    #[serde(default)] pub lead_portal_source: Option<String>,
    #[serde(default)] pub portal_clawback_warning: Option<String>,
}

/// Compute default German banquet deadlines from an event start ISO timestamp (`YYYY-MM-DD...`):
/// - `cancel_free_until`: 1 calendar month before event date
/// - `headcount_deadline`: 14 days before event date
#[must_use]
pub fn default_banquet_deadlines(occ_from: &str) -> (String, String) {
    let date_part = occ_from.trim().get(..10).unwrap_or("");
    let Ok(d) = NaiveDate::parse_from_str(date_part, "%Y-%m-%d") else {
        return (String::new(), String::new());
    };
    let headcount = (d - chrono::Duration::days(14)).format("%Y-%m-%d").to_string();
    let (y, m) = if d.month() == 1 { (d.year() - 1, 12) } else { (d.year(), d.month() - 1) };
    let mut day = d.day();
    while day > 28 && NaiveDate::from_ymd_opt(y, m, day).is_none() {
        day -= 1;
    }
    let cancel = NaiveDate::from_ymd_opt(y, m, day)
        .map_or_else(|| (d - chrono::Duration::days(30)).format("%Y-%m-%d").to_string(), |c| c.format("%Y-%m-%d").to_string());
    (cancel, headcount)
}

/// Evaluate portal commission-clawback warning text when a booking originates from a commission portal.
#[must_use]
pub fn evaluate_portal_clawback_warning(portal_source: &str, notes: &str) -> String {
    let pl = portal_source.trim().to_ascii_lowercase();
    let traps = crate::compliance::scan_contract_agb_traps(&crate::compliance::NewContractEntry {
        vendor_name: portal_source.trim().to_owned(),
        contract_title: format!("Portal booking ({})", portal_source.trim()),
        category: "portal".to_owned(),
        monthly_fee_minor: 0,
        auto_renew: false,
        notice_days: 30,
        renewal_date: String::new(),
        has_avv: true,
        clauses_text: format!("{portal_source}\n{notes}"),
    });
    if !traps.is_empty() {
        return format!("Portal AGB/commission warning ({}): {}", portal_source.trim(), traps.join(", "));
    }
    if pl.contains("event_inc") || pl.contains("event-inc") || pl.contains("eventinc") {
        return "Lead-portal commission clawback / bypass clause active — verify portal fee & direct-rebooking terms before invoicing".to_owned();
    }
    if pl.contains("spacebase") || pl.contains("quandoo") || pl.contains("thefork") {
        return format!("Commission-bearing booking portal ({}) — track net payout & portal fee reconciliation", portal_source.trim());
    }
    String::new()
}

/// Evaluate non-blocking seating over-capacity warning for a venue room + chosen `seating_style`.
#[must_use]
pub fn evaluate_seating_capacity_warning(
    room: &crate::slice8::VenueSpaceRow,
    seating_style: &str,
    guests: u64,
) -> Option<String> {
    if guests == 0 {
        return None;
    }
    let norm = seating_style.trim().to_ascii_lowercase().replace(['-', ' '], "_");
    if !norm.is_empty() && let Some(&cap) = room.capacity_by_seating.get(&norm) && cap > 0 && guests > cap {
        return Some(format!(
            "Capacity warning: {guests} guests exceeds {} seating limit ({cap}) for {} ({})",
            seating_style.trim(), room.room_name, room.venue_name
        ));
    }
    let fallback_cap = if norm.contains("steh") || norm.contains("stand") {
        room.capacity_standing
    } else if room.capacity_seated > 0 {
        room.capacity_seated
    } else {
        room.capacity_standing
    };
    if fallback_cap > 0 && guests > fallback_cap {
        return Some(format!(
            "Capacity warning: {guests} guests exceeds room limit ({fallback_cap}) for {} ({})",
            room.room_name, room.venue_name
        ));
    }
    None
}

pub(crate) fn load_venue_blocks_map(
    tx: &rusqlite::Connection,
    venue_name: &str,
) -> Result<BTreeMap<String, Vec<String>>, StoreError> {
    let mut map: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut stmt = tx.prepare(
        "SELECT room_name, COALESCE(blocks_rooms_json, '[]')
         FROM hospitality_venues
         WHERE LOWER(TRIM(venue_name)) = LOWER(TRIM(?1))",
    )?;
    let rows = stmt.query_map(params![venue_name], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
    for item in rows {
        let (rn, bj) = item?;
        let blocked: Vec<String> = serde_json::from_str(&bj).unwrap_or_default();
        if !blocked.is_empty() {
            let key = rn.trim().to_ascii_lowercase();
            let norm: Vec<String> = blocked.into_iter().map(|s| s.trim().to_ascii_lowercase()).filter(|s| !s.is_empty()).collect();
            map.entry(key).or_default().extend(norm);
        }
    }
    Ok(map)
}

pub(crate) fn banquet_rooms_conflict_with_map(
    room_a: &str,
    room_b: &str,
    blocks_map: &BTreeMap<String, Vec<String>>,
) -> bool {
    if super::banquet_rooms_conflict(room_a, room_b) {
        return true;
    }
    let expand = |room: &str| -> std::collections::BTreeSet<String> {
        let mut set = std::collections::BTreeSet::new();
        let norm = room.trim().to_ascii_lowercase();
        if norm.is_empty() { return set; }
        set.insert(norm.clone());
        for part in norm.split(['+', '&', '/']).map(str::trim).filter(|p| !p.is_empty()) {
            set.insert(part.to_owned());
            if let Some(children) = blocks_map.get(part) { set.extend(children.iter().cloned()); }
        }
        if let Some(children) = blocks_map.get(&norm) { set.extend(children.iter().cloned()); }
        set
    };
    let aa = expand(room_a);
    let ab = expand(room_b);
    aa.iter().any(|x| ab.contains(x))
}

pub(crate) fn shift_banquet_ts(ts: &str, delta_days: i64) -> String {
    let trimmed = ts.trim();
    if trimmed.len() >= 10
        && let Ok(d) = NaiveDate::parse_from_str(&trimmed[..10], "%Y-%m-%d")
    {
        let shifted = (d + chrono::Duration::days(delta_days)).format("%Y-%m-%d").to_string();
        return format!("{shifted}{}", &trimmed[10..]);
    }
    trimmed.to_owned()
}

pub(crate) fn load_banquet_ext_map(
    conn: &rusqlite::Connection,
    company_id: Option<CompanyId>,
) -> Result<BTreeMap<u64, BanquetExtendedMeta>, StoreError> {
    let sql = if company_id.is_some() {
        "SELECT id, COALESCE(va_number,''), parent_event_id, COALESCE(source_model,''), COALESCE(source_id,''),
                COALESCE(seating_style,''), COALESCE(run_of_show_json,'[]'), COALESCE(menu_spec_json,'{}'),
                COALESCE(av_equipment_json,'[]'), sales_order_id, invoice_id,
                COALESCE(deposit_pct_bps,1500), COALESCE(deposit_minor,0),
                COALESCE(deposit_due_date,''), COALESCE(deposit_paid_at,''), COALESCE(deposit_payment_method,''),
                COALESCE(cancel_free_until,''), COALESCE(headcount_deadline,''),
                COALESCE(logistics_json,'{}'), COALESCE(lead_portal_source,''), COALESCE(portal_clawback_warning,'')
         FROM banquet_bookings WHERE company_id = ?1"
    } else {
        "SELECT id, COALESCE(va_number,''), parent_event_id, COALESCE(source_model,''), COALESCE(source_id,''),
                COALESCE(seating_style,''), COALESCE(run_of_show_json,'[]'), COALESCE(menu_spec_json,'{}'),
                COALESCE(av_equipment_json,'[]'), sales_order_id, invoice_id,
                COALESCE(deposit_pct_bps,1500), COALESCE(deposit_minor,0),
                COALESCE(deposit_due_date,''), COALESCE(deposit_paid_at,''), COALESCE(deposit_payment_method,''),
                COALESCE(cancel_free_until,''), COALESCE(headcount_deadline,''),
                COALESCE(logistics_json,'{}'), COALESCE(lead_portal_source,''), COALESCE(portal_clawback_warning,'')
         FROM banquet_bookings WHERE state IN ('option', 'bestaetigt')"
    };
    let mut stmt = conn.prepare(sql)?;
    let map_row = |r: &rusqlite::Row<'_>| -> rusqlite::Result<(i64, BanquetExtendedMeta)> {
        let id: i64 = r.get(0)?;
        Ok((id, BanquetExtendedMeta {
            va_number: r.get(1)?,
            parent_event_id: r.get::<_, Option<i64>>(2)?.and_then(|v| u64::try_from(v).ok()),
            source_model: r.get(3)?,
            source_id: r.get(4)?,
            seating_style: r.get(5)?,
            run_of_show_json: r.get(6)?,
            menu_spec_json: r.get(7)?,
            av_equipment_json: r.get(8)?,
            sales_order_id: r.get::<_, Option<i64>>(9)?.and_then(|v| u64::try_from(v).ok()),
            invoice_id: r.get::<_, Option<i64>>(10)?.and_then(|v| u64::try_from(v).ok()),
            deposit_pct_bps: u64::try_from(r.get::<_, i64>(11)?.max(0)).unwrap_or(1500),
            deposit_minor: u64::try_from(r.get::<_, i64>(12)?.max(0)).unwrap_or(0),
            deposit_due_date: r.get(13)?,
            deposit_paid_at: r.get(14)?,
            deposit_payment_method: r.get(15)?,
            cancel_free_until: r.get(16)?,
            headcount_deadline: r.get(17)?,
            logistics_json: r.get(18)?,
            lead_portal_source: r.get(19)?,
            portal_clawback_warning: r.get(20)?,
        }))
    };
    let mut out = BTreeMap::new();
    if let Some(cid) = company_id {
        for item in stmt.query_map(params![to_i64(cid)?], map_row)? {
            let (id, meta) = item?;
            out.insert(to_u64(id)?, meta);
        }
    } else {
        for item in stmt.query_map([], map_row)? {
            let (id, meta) = item?;
            out.insert(to_u64(id)?, meta);
        }
    }
    Ok(out)
}

impl StateraDb {
    /// Update structured Function-Sheet (BEO), contract lifecycle, deposit, finance FK,
    /// and portal-clawback metadata on a banquet booking (computing default deadlines if unset).
    pub fn update_banquet_extended(
        &mut self,
        company_id: CompanyId,
        booking_id: u64,
        upd: &UpdateBanquetExtended,
    ) -> Result<BanquetBookingRow, StoreError> {
        let cur = self
            .list_banquet_bookings(company_id)?
            .into_iter()
            .find(|b| b.id == booking_id)
            .ok_or_else(|| StoreError::NotFound(format!("booking {booking_id}")))?;
        let mut ext = cur.ext.clone();
        if let Some(ref v) = upd.va_number { v.trim().clone_into(&mut ext.va_number); }
        if let Some(v) = upd.parent_event_id {
            if v == Some(booking_id) {
                return Err(StoreError::Integrity("booking cannot be its own parent_event_id".to_owned()));
            }
            ext.parent_event_id = v;
        }
        if let Some(ref v) = upd.seating_style { v.trim().clone_into(&mut ext.seating_style); }
        if let Some(ref v) = upd.run_of_show_json { ext.run_of_show_json.clone_from(v); }
        if let Some(ref v) = upd.menu_spec_json { ext.menu_spec_json.clone_from(v); }
        if let Some(ref v) = upd.av_equipment_json { ext.av_equipment_json.clone_from(v); }
        if let Some(v) = upd.sales_order_id { ext.sales_order_id = v; }
        if let Some(v) = upd.invoice_id { ext.invoice_id = v; }
        if let Some(v) = upd.deposit_pct_bps { ext.deposit_pct_bps = v.min(10_000); }
        if let Some(v) = upd.deposit_minor { ext.deposit_minor = v; }
        if let Some(ref v) = upd.deposit_due_date { v.trim().clone_into(&mut ext.deposit_due_date); }
        if let Some(ref v) = upd.deposit_paid_at { v.trim().clone_into(&mut ext.deposit_paid_at); }
        if let Some(ref v) = upd.deposit_payment_method { v.trim().clone_into(&mut ext.deposit_payment_method); }
        if let Some(ref v) = upd.cancel_free_until { v.trim().clone_into(&mut ext.cancel_free_until); }
        if let Some(ref v) = upd.headcount_deadline { v.trim().clone_into(&mut ext.headcount_deadline); }
        if let Some(ref v) = upd.logistics_json { ext.logistics_json.clone_from(v); }
        if let Some(ref v) = upd.lead_portal_source { v.trim().clone_into(&mut ext.lead_portal_source); }
        if let Some(ref v) = upd.portal_clawback_warning {
            v.trim().clone_into(&mut ext.portal_clawback_warning);
        } else if !ext.lead_portal_source.is_empty() && ext.portal_clawback_warning.is_empty() {
            ext.portal_clawback_warning = evaluate_portal_clawback_warning(&ext.lead_portal_source, &cur.notes);
        }
        let (def_cancel, def_headcount) = default_banquet_deadlines(&cur.occ_from);
        if ext.cancel_free_until.is_empty() { ext.cancel_free_until = def_cancel; }
        if ext.headcount_deadline.is_empty() { ext.headcount_deadline = def_headcount; }

        self.conn_ref().execute(
            "UPDATE banquet_bookings
             SET va_number=?1, parent_event_id=?2, seating_style=?3, run_of_show_json=?4,
                 menu_spec_json=?5, av_equipment_json=?6, sales_order_id=?7, invoice_id=?8,
                 deposit_pct_bps=?9, deposit_minor=?10, deposit_due_date=?11, deposit_paid_at=?12,
                 deposit_payment_method=?13, cancel_free_until=?14, headcount_deadline=?15,
                 logistics_json=?16, lead_portal_source=?17, portal_clawback_warning=?18
             WHERE company_id=?19 AND id=?20",
            params![
                ext.va_number, ext.parent_event_id.map(to_i64).transpose()?, ext.seating_style,
                ext.run_of_show_json, ext.menu_spec_json, ext.av_equipment_json,
                ext.sales_order_id.map(to_i64).transpose()?, ext.invoice_id.map(to_i64).transpose()?,
                to_i64(ext.deposit_pct_bps)?, to_i64(ext.deposit_minor)?,
                ext.deposit_due_date, ext.deposit_paid_at, ext.deposit_payment_method,
                ext.cancel_free_until, ext.headcount_deadline, ext.logistics_json,
                ext.lead_portal_source, ext.portal_clawback_warning,
                to_i64(company_id)?, to_i64(booking_id)?
            ],
        )?;
        self.list_banquet_bookings(company_id)?
            .into_iter()
            .find(|b| b.id == booking_id)
            .ok_or_else(|| StoreError::NotFound(format!("booking {booking_id}")))
    }

    /// Create a multi-room / multi-day sub-function (`Unterveranstaltung`) grouped under a parent event
    /// (`parent_event_id` + shared `va_number`), strictly enforcing the cross-entity room overlap guard.
    pub fn create_banquet_sub_function(
        &mut self,
        company_id: CompanyId,
        parent_id: u64,
        spec: &NewBanquetBooking,
        seating_style: &str,
    ) -> Result<BanquetBookingRow, StoreError> {
        let parent = self
            .list_banquet_bookings(company_id)?
            .into_iter()
            .find(|b| b.id == parent_id)
            .ok_or_else(|| StoreError::NotFound(format!("parent banquet booking #{parent_id}")))?;
        let va = if parent.ext.va_number.trim().is_empty() {
            format!("VA-{parent_id}")
        } else {
            parent.ext.va_number.clone()
        };
        if parent.ext.va_number.trim().is_empty() {
            self.conn_ref().execute(
                "UPDATE banquet_bookings SET va_number = ?1 WHERE company_id = ?2 AND id = ?3",
                params![va, to_i64(company_id)?, to_i64(parent_id)?],
            )?;
        }
        let mut child_spec = spec.clone();
        if child_spec.venue_name.trim().is_empty() { child_spec.venue_name.clone_from(&parent.venue_name); }
        if child_spec.contact_name.trim().is_empty() { child_spec.contact_name.clone_from(&parent.contact_name); }
        if child_spec.contact_id.is_none() { child_spec.contact_id = parent.contact_id; }
        if child_spec.opportunity_id.is_none() { child_spec.opportunity_id = parent.opportunity_id; }
        if child_spec.guests == 0 { child_spec.guests = parent.guests; }
        if child_spec.event_type.trim().is_empty() { child_spec.event_type.clone_from(&parent.event_type); }
        let created = self.create_banquet_booking(company_id, &child_spec)?;
        self.update_banquet_extended(
            company_id,
            created.id,
            &UpdateBanquetExtended {
                va_number: Some(va),
                parent_event_id: Some(Some(parent_id)),
                seating_style: (!seating_style.trim().is_empty()).then(|| seating_style.trim().to_owned()),
                sales_order_id: Some(parent.ext.sales_order_id),
                invoice_id: Some(parent.ext.invoice_id),
                lead_portal_source: (!parent.ext.lead_portal_source.is_empty()).then_some(parent.ext.lead_portal_source),
                ..UpdateBanquetExtended::default()
            },
        )
    }

    /// 1-Click Clone an event (and optionally all its `Unterveranstaltungen` sub-functions) to a new target date,
    /// shifting all wall-clock timestamps by exact day delta and enforcing overlap checks on every slot.
    pub fn clone_banquet_event(
        &mut self,
        company_id: CompanyId,
        source_booking_id: u64,
        target_date: &str,
        title_override: Option<&str>,
        include_sub_functions: bool,
        new_state: &str,
    ) -> Result<Vec<BanquetBookingRow>, StoreError> {
        let tgt = NaiveDate::parse_from_str(target_date.trim(), "%Y-%m-%d")
            .map_err(|_| StoreError::Integrity(format!("target_date '{target_date}' must be YYYY-MM-DD")))?;
        let all = self.list_banquet_bookings(company_id)?;
        let src = all
            .iter()
            .find(|b| b.id == source_booking_id)
            .cloned()
            .ok_or_else(|| StoreError::NotFound(format!("booking #{source_booking_id}")))?;
        let src_date = NaiveDate::parse_from_str(src.occ_from.get(..10).unwrap_or(""), "%Y-%m-%d")
            .map_err(|_| StoreError::Integrity("source booking has invalid occ_from date".to_owned()))?;
        let delta_days = (tgt - src_date).num_days();
        let eff_state = if new_state.trim().is_empty() { "option" } else { new_state.trim() };

        let clone_one = |db: &mut Self, orig: &BanquetBookingRow, parent_id: Option<u64>, new_va: &str, custom_title: Option<&str>| -> Result<BanquetBookingRow, StoreError> {
            let occ_from = shift_banquet_ts(&orig.occ_from, delta_days);
            let occ_until = shift_banquet_ts(&orig.occ_until, delta_days);
            let event_start = shift_banquet_ts(&orig.event_start, delta_days);
            let event_end = shift_banquet_ts(&orig.event_end, delta_days);
            let created = db.create_banquet_booking(
                company_id,
                &NewBanquetBooking {
                    venue_name: orig.venue_name.clone(),
                    room_name: orig.room_name.clone(),
                    title: custom_title.map_or_else(|| orig.title.clone(), str::to_owned),
                    contact_id: orig.contact_id,
                    opportunity_id: orig.opportunity_id,
                    contact_name: orig.contact_name.clone(),
                    event_type: orig.event_type.clone(),
                    guests: orig.guests,
                    occ_from: occ_from.clone(),
                    occ_until,
                    event_start,
                    event_end,
                    state: eff_state.to_owned(),
                    option_expires_at: String::new(),
                    notes: orig.notes.clone(),
                },
            )?;
            let (cancel_until, headcount_dl) = default_banquet_deadlines(&occ_from);
            db.update_banquet_extended(
                company_id,
                created.id,
                &UpdateBanquetExtended {
                    va_number: Some(new_va.to_owned()),
                    parent_event_id: Some(parent_id),
                    seating_style: Some(orig.ext.seating_style.clone()),
                    run_of_show_json: Some(orig.ext.run_of_show_json.clone()),
                    menu_spec_json: Some(orig.ext.menu_spec_json.clone()),
                    av_equipment_json: Some(orig.ext.av_equipment_json.clone()),
                    deposit_pct_bps: Some(orig.ext.deposit_pct_bps),
                    cancel_free_until: Some(cancel_until),
                    headcount_deadline: Some(headcount_dl),
                    logistics_json: Some(orig.ext.logistics_json.clone()),
                    lead_portal_source: Some(orig.ext.lead_portal_source.clone()),
                    ..UpdateBanquetExtended::default()
                },
            )
        };

        let new_va = format!("VA-{}-{}", tgt.format("%Y%m%d"), Utc::now().timestamp() % 100_000);
        let parent_clone = clone_one(self, &src, None, &new_va, title_override)?;
        let mut cloned = vec![parent_clone.clone()];
        if include_sub_functions {
            let children: Vec<_> = all
                .into_iter()
                .filter(|b| b.ext.parent_event_id == Some(source_booking_id))
                .collect();
            for ch in children {
                cloned.push(clone_one(self, &ch, Some(parent_clone.id), &new_va, None)?);
            }
        }
        Ok(cloned)
    }
}
