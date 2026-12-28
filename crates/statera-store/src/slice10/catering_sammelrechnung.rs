//! Phase 33 (`v0.17.0`) Recurring Variable-Headcount Catering Series & Monthly Collective Invoice (`Sammelrechnung`).

use chrono::Utc;
use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};
use statera_core::{CompanyId, MinorUnits};

use crate::db::{StateraDb, StoreError, to_i64, to_u64};
use crate::german::csv_importers::normalize_de_or_iso_date;
use crate::slice2::current_period_id;
use crate::slice10::{NewOrderLine, OrderLineRow};
use crate::slice34::OrderRow;

fn default_monthly() -> String { "monthly".to_owned() }
const fn default_vat7() -> u64 { 700 }
const fn default_one() -> u64 { 1 }
fn default_scheduled() -> String { "scheduled".to_owned() }

fn normalize_cadence(raw: &str) -> Result<&'static str, StoreError> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "" | "monthly" | "monatlich" => Ok("monthly"),
        "daily" | "taeglich" | "täglich" => Ok("daily"),
        "weekly" | "woechentlich" | "wöchentlich" => Ok("weekly"),
        "biweekly" | "vierzehntaegig" | "14-taegig" => Ok("biweekly"),
        "quarterly" | "quartalsweise" => Ok("quarterly"),
        other => Err(StoreError::Integrity(format!("Unsupported catering cadence '{other}'"))),
    }
}

fn normalize_delivery_status(raw: &str) -> Result<&'static str, StoreError> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "" | "scheduled" | "geplant" => Ok("scheduled"),
        "completed" | "delivered" | "geliefert" | "abgeschlossen" => Ok("completed"),
        "cancelled" | "canceled" | "storniert" | "abgesagt" => Ok("cancelled"),
        other => Err(StoreError::Integrity(format!(
            "Invalid catering delivery status '{other}' (allowed: scheduled, completed, cancelled)"
        ))),
    }
}

fn period_id_from_iso(iso_date: &str) -> u64 {
    let t = iso_date.trim();
    if t.is_ascii()
        && t.len() >= 7
        && let (Ok(y), Ok(m)) = (t[..4].parse::<u64>(), t[5..7].parse::<u64>())
        && (2000..=2100).contains(&y)
        && (1..=12).contains(&m)
    {
        return y * 100 + m;
    }
    current_period_id()
}

/// Persisted recurring catering contract (`catering_series`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CateringSeriesRow {
    pub id: u64,
    pub company_id: CompanyId,
    pub contact_id: Option<u64>,
    pub buyer_name: String,
    pub buyer_vat: String,
    pub leitweg_id: String,
    pub venue_name: String,
    pub title: String,
    pub cadence: String,
    pub default_unit_net_minor: MinorUnits,
    pub vat_rate_bps: u64,
    pub active: bool,
    pub created_at: String,
}

/// Creation payload for a recurring catering contract (`catering_series`).
#[derive(Debug, Clone, Deserialize)]
pub struct NewCateringSeries {
    #[serde(default)] pub contact_id: Option<u64>,
    pub buyer_name: String,
    #[serde(default)] pub buyer_vat: String,
    #[serde(default)] pub leitweg_id: String,
    #[serde(default)] pub venue_name: String,
    pub title: String,
    #[serde(default = "default_monthly")] pub cadence: String,
    pub default_unit_net_minor: MinorUnits,
    #[serde(default = "default_vat7")] pub vat_rate_bps: u64,
}

/// Persisted individual variable-headcount delivery occurrence (`catering_deliveries`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CateringDeliveryRow {
    pub id: u64,
    pub company_id: CompanyId,
    pub series_id: u64,
    pub delivery_date: String,
    pub headcount: u64,
    pub unit_net_minor: MinorUnits,
    pub vat_rate_bps: u64,
    pub notes: String,
    pub status: String,
    pub sammelrechnung_order_id: Option<u64>,
    pub created_at: String,
}

/// Creation payload for a single catering delivery occurrence (`catering_deliveries`).
#[derive(Debug, Clone, Deserialize)]
pub struct NewCateringDelivery {
    pub delivery_date: String,
    #[serde(default = "default_one")] pub headcount: u64,
    #[serde(default)] pub unit_net_minor: Option<MinorUnits>,
    #[serde(default)] pub vat_rate_bps: Option<u64>,
    #[serde(default)] pub notes: String,
    #[serde(default = "default_scheduled")] pub status: String,
}

/// Outcome returned when issuing a period `Sammelrechnung` over completed deliveries.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SammelrechnungResult {
    pub order: OrderRow,
    pub lines: Vec<OrderLineRow>,
    pub deliveries_invoiced: u64,
    pub total_headcount: u64,
}

fn read_series_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<CateringSeriesRow> {
    Ok(CateringSeriesRow {
        id: u64::try_from(r.get::<_, i64>(0)?.max(0)).unwrap_or(0),
        company_id: u64::try_from(r.get::<_, i64>(1)?.max(0)).unwrap_or(0),
        contact_id: r.get::<_, Option<i64>>(2)?.and_then(|v| u64::try_from(v).ok()),
        buyer_name: r.get(3)?, buyer_vat: r.get(4)?, leitweg_id: r.get(5)?,
        venue_name: r.get(6)?, title: r.get(7)?, cadence: r.get(8)?,
        default_unit_net_minor: u64::try_from(r.get::<_, i64>(9)?.max(0)).unwrap_or(0),
        vat_rate_bps: u64::try_from(r.get::<_, i64>(10)?.max(0)).unwrap_or(700),
        active: r.get::<_, i64>(11)? != 0, created_at: r.get(12)?,
    })
}

fn read_delivery_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<CateringDeliveryRow> {
    Ok(CateringDeliveryRow {
        id: u64::try_from(r.get::<_, i64>(0)?.max(0)).unwrap_or(0),
        company_id: u64::try_from(r.get::<_, i64>(1)?.max(0)).unwrap_or(0),
        series_id: u64::try_from(r.get::<_, i64>(2)?.max(0)).unwrap_or(0),
        delivery_date: r.get(3)?,
        headcount: u64::try_from(r.get::<_, i64>(4)?.max(0)).unwrap_or(0),
        unit_net_minor: u64::try_from(r.get::<_, i64>(5)?.max(0)).unwrap_or(0),
        vat_rate_bps: u64::try_from(r.get::<_, i64>(6)?.max(0)).unwrap_or(700),
        notes: r.get(7)?, status: r.get(8)?,
        sammelrechnung_order_id: r.get::<_, Option<i64>>(9)?.and_then(|v| u64::try_from(v).ok()),
        created_at: r.get(10)?,
    })
}

const SERIES_COLS: &str = "id, company_id, contact_id, buyer_name, buyer_vat, leitweg_id, venue_name, title, cadence, default_unit_net_minor, vat_rate_bps, active, created_at";
const DELIVERY_COLS: &str = "id, company_id, series_id, delivery_date, headcount, unit_net_minor, vat_rate_bps, notes, status, sammelrechnung_order_id, created_at";

impl StateraDb {
    fn get_catering_series(&self, company_id: CompanyId, series_id: u64) -> Result<CateringSeriesRow, StoreError> {
        let sql = format!("SELECT {SERIES_COLS} FROM catering_series WHERE company_id = ?1 AND id = ?2");
        let row = self.conn_ref().query_row(&sql, params![to_i64(company_id)?, to_i64(series_id)?], read_series_row).optional()?;
        row.ok_or_else(|| StoreError::NotFound(format!("catering series #{series_id}")))
    }

    /// Create a recurring variable-headcount catering contract (`catering_series`).
    pub fn create_catering_series(&mut self, company_id: CompanyId, spec: &NewCateringSeries) -> Result<CateringSeriesRow, StoreError> {
        let (buyer_name, title) = (spec.buyer_name.trim(), spec.title.trim());
        if buyer_name.is_empty() || title.is_empty() {
            return Err(StoreError::Integrity("catering series requires non-empty buyer_name and title".to_owned()));
        }
        if !matches!(spec.vat_rate_bps, 0 | 700 | 1900) {
            return Err(StoreError::Integrity(format!("unsupported German VAT rate {} bps", spec.vat_rate_bps)));
        }
        let cadence = normalize_cadence(&spec.cadence)?;
        let mut leitweg = spec.leitweg_id.trim().to_owned();
        if let Some(cid) = spec.contact_id {
            let contact = self.get_crm_contact(cid)?;
            if contact.company_id != company_id {
                return Err(StoreError::Forbidden(format!("contact #{cid} does not belong to company #{company_id}")));
            }
            if leitweg.is_empty() && !contact.leitweg_id.trim().is_empty() {
                contact.leitweg_id.trim().clone_into(&mut leitweg);
            }
        }
        let now = Utc::now().to_rfc3339();
        self.conn_ref().execute(
            "INSERT INTO catering_series
             (company_id, contact_id, buyer_name, buyer_vat, leitweg_id, venue_name, title,
              cadence, default_unit_net_minor, vat_rate_bps, active, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, 1, ?11)",
            params![
                to_i64(company_id)?, spec.contact_id.map(to_i64).transpose()?, buyer_name,
                spec.buyer_vat.trim(), leitweg, spec.venue_name.trim(), title, cadence,
                to_i64(spec.default_unit_net_minor)?, to_i64(spec.vat_rate_bps)?, now
            ],
        )?;
        let id = to_u64(self.conn_ref().last_insert_rowid())?;
        self.get_catering_series(company_id, id)
    }

    /// List all recurring catering contracts for a company.
    pub fn list_catering_series(&self, company_id: CompanyId) -> Result<Vec<CateringSeriesRow>, StoreError> {
        let sql = format!("SELECT {SERIES_COLS} FROM catering_series WHERE company_id = ?1 ORDER BY id ASC");
        let mut stmt = self.conn_ref().prepare(&sql)?;
        let rows = stmt.query_map(params![to_i64(company_id)?], read_series_row)?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }

    /// Record a variable-headcount delivery occurrence under a catering series.
    pub fn record_catering_delivery(&mut self, company_id: CompanyId, series_id: u64, spec: &NewCateringDelivery) -> Result<CateringDeliveryRow, StoreError> {
        let series = self.get_catering_series(company_id, series_id)?;
        let status = normalize_delivery_status(&spec.status)?;
        let delivery_date = normalize_de_or_iso_date(&spec.delivery_date)
            .ok_or_else(|| StoreError::Integrity(format!("Invalid delivery_date '{}'", spec.delivery_date)))?;
        if status != "cancelled" && spec.headcount == 0 {
            return Err(StoreError::Integrity("headcount must be >= 1 for non-cancelled deliveries".to_owned()));
        }
        let unit_net = spec.unit_net_minor.unwrap_or(series.default_unit_net_minor);
        let vat_bps = spec.vat_rate_bps.unwrap_or(series.vat_rate_bps);
        if !matches!(vat_bps, 0 | 700 | 1900) {
            return Err(StoreError::Integrity(format!("unsupported German VAT rate {vat_bps} bps")));
        }
        let now = Utc::now().to_rfc3339();
        self.conn_ref().execute(
            "INSERT INTO catering_deliveries
             (company_id, series_id, delivery_date, headcount, unit_net_minor, vat_rate_bps, notes, status, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![
                to_i64(company_id)?, to_i64(series_id)?, delivery_date, to_i64(spec.headcount)?,
                to_i64(unit_net)?, to_i64(vat_bps)?, spec.notes.trim(), status, now
            ],
        )?;
        let id = to_u64(self.conn_ref().last_insert_rowid())?;
        Ok(CateringDeliveryRow {
            id, company_id, series_id, delivery_date, headcount: spec.headcount,
            unit_net_minor: unit_net, vat_rate_bps: vat_bps, notes: spec.notes.trim().to_owned(),
            status: status.to_owned(), sammelrechnung_order_id: None, created_at: now,
        })
    }

    /// Update status and optional final headcount on an uninvoiced catering delivery.
    pub fn update_catering_delivery_status(
        &mut self,
        company_id: CompanyId,
        delivery_id: u64,
        status: &str,
        headcount_opt: Option<u64>,
    ) -> Result<CateringDeliveryRow, StoreError> {
        let next_status = normalize_delivery_status(status)?;
        let sql = format!("SELECT {DELIVERY_COLS} FROM catering_deliveries WHERE company_id = ?1 AND id = ?2");
        let existing = self.conn_ref().query_row(&sql, params![to_i64(company_id)?, to_i64(delivery_id)?], read_delivery_row).optional()?;
        let mut row = existing.ok_or_else(|| StoreError::NotFound(format!("catering delivery #{delivery_id}")))?;
        if row.status == "invoiced" || row.sammelrechnung_order_id.is_some() {
            return Err(StoreError::Conflict(format!("catering delivery #{delivery_id} is already invoiced")));
        }
        let next_hc = headcount_opt.unwrap_or(row.headcount);
        if next_status != "cancelled" && next_hc == 0 {
            return Err(StoreError::Integrity("headcount must be >= 1 for non-cancelled deliveries".to_owned()));
        }
        self.conn_ref().execute(
            "UPDATE catering_deliveries SET status = ?1, headcount = ?2 WHERE company_id = ?3 AND id = ?4",
            params![next_status, to_i64(next_hc)?, to_i64(company_id)?, to_i64(delivery_id)?],
        )?;
        next_status.clone_into(&mut row.status);
        row.headcount = next_hc;
        Ok(row)
    }

    /// List all delivery occurrences for a catering series chronologically.
    pub fn list_catering_deliveries(&self, company_id: CompanyId, series_id: u64) -> Result<Vec<CateringDeliveryRow>, StoreError> {
        let sql = format!("SELECT {DELIVERY_COLS} FROM catering_deliveries WHERE company_id = ?1 AND series_id = ?2 ORDER BY delivery_date ASC, id ASC");
        let mut stmt = self.conn_ref().prepare(&sql)?;
        let rows = stmt.query_map(params![to_i64(company_id)?, to_i64(series_id)?], read_delivery_row)?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }

    /// Issue one itemized collective invoice (`Sammelrechnung`) over all uninvoiced `completed`
    /// deliveries in `[period_from, period_to]` (never billing `scheduled`, `cancelled`, or already-invoiced rows).
    pub fn issue_catering_sammelrechnung(
        &mut self,
        company_id: CompanyId,
        series_id: u64,
        period_from: &str,
        period_to: &str,
        reference_opt: Option<&str>,
    ) -> Result<SammelrechnungResult, StoreError> {
        let from_d = normalize_de_or_iso_date(period_from).ok_or_else(|| StoreError::Integrity(format!("Invalid period_from '{period_from}'")))?;
        let to_d = normalize_de_or_iso_date(period_to).ok_or_else(|| StoreError::Integrity(format!("Invalid period_to '{period_to}'")))?;
        if to_d < from_d {
            return Err(StoreError::Integrity("period_to must be on or after period_from".to_owned()));
        }
        let series = self.get_catering_series(company_id, series_id)?;
        let eligible: Vec<CateringDeliveryRow> = self
            .list_catering_deliveries(company_id, series_id)?
            .into_iter()
            .filter(|d| d.status == "completed" && d.sammelrechnung_order_id.is_none() && d.delivery_date >= from_d && d.delivery_date <= to_d)
            .collect();
        if eligible.is_empty() {
            return Err(StoreError::Integrity(format!("No uninvoiced completed deliveries for catering series #{series_id} in {from_d}..={to_d}")));
        }
        let eff_leitweg = if series.leitweg_id.trim().is_empty() {
            series.contact_id.and_then(|cid| self.get_crm_contact(cid).ok())
                .filter(|c| c.company_id == company_id)
                .map_or_else(String::new, |c| c.leitweg_id.trim().to_owned())
        } else {
            series.leitweg_id.trim().to_owned()
        };
        let reference = if let Some(r) = reference_opt.map(str::trim).filter(|s| !s.is_empty()) {
            r.to_owned()
        } else {
            let base = format!("SR-{series_id}-{}-{}", from_d.replace('-', ""), to_d.replace('-', ""));
            let mut candidate = base.clone();
            for seq in 2_u32..=999 {
                let exists: i64 = self.conn_ref().query_row(
                    "SELECT EXISTS(SELECT 1 FROM sales_orders WHERE company_id = ?1 AND reference = ?2)",
                    params![to_i64(company_id)?, candidate],
                    |r| r.get(0),
                )?;
                if exists == 0 { break; }
                candidate = format!("{base}-{seq}");
            }
            candidate
        };
        let mut total_headcount = 0_u64;
        let order_lines_in: Vec<NewOrderLine> = eligible.iter().map(|d| {
            total_headcount = total_headcount.saturating_add(d.headcount);
            let description = if d.notes.trim().is_empty() {
                format!("{} — {} ({} Pers.)", d.delivery_date, series.title, d.headcount)
            } else {
                format!("{} — {} ({} Pers.) {}", d.delivery_date, series.title, d.headcount, d.notes.trim())
            };
            NewOrderLine { description, qty: d.headcount.max(1), unit_net_minor: d.unit_net_minor, vat_rate_bps: d.vat_rate_bps, discount_bps: 0 }
        }).collect();

        let (ord, _) = self.create_multiline_order(company_id, &reference, &series.buyer_name, &series.buyer_vat, &order_lines_in)?;
        self.set_sales_order_scope(company_id, ord.id, Some(&series.venue_name), Some(&eff_leitweg), Some(series_id))?;
        let _ = self.confirm_sales_order_for_company(company_id, ord.id)?;
        let _ = self.invoice_sales_order_for_company(company_id, ord.id, period_id_from_iso(&to_d))?;

        let delivery_ids: Vec<u64> = eligible.iter().map(|d| d.id).collect();
        let signer = self.audit_signer()?;
        self.run_atomic_tx("catering_sammelrechnung_mark", |db| {
            for did in &delivery_ids {
                let n = db.conn_ref().execute(
                    "UPDATE catering_deliveries SET status = 'invoiced', sammelrechnung_order_id = ?1
                     WHERE company_id = ?2 AND series_id = ?3 AND id = ?4
                       AND status = 'completed' AND sammelrechnung_order_id IS NULL",
                    params![to_i64(ord.id)?, to_i64(company_id)?, to_i64(series_id)?, to_i64(*did)?],
                )?;
                if n == 0 {
                    return Err(StoreError::Conflict(format!("catering delivery #{did} was modified concurrently")));
                }
            }
            let audit = format!("catering.sammelrechnung|series={series_id}|order={}|count={}|hc={total_headcount}", ord.id, delivery_ids.len());
            signer.append_tx_company(db.conn_ref(), company_id, "catering.sammelrechnung", audit.as_bytes())?;
            Ok(())
        })?;
        Ok(SammelrechnungResult {
            order: self.get_sales_order(ord.id)?,
            lines: self.list_order_lines(ord.id)?,
            deliveries_invoiced: u64::try_from(delivery_ids.len()).unwrap_or(0),
            total_headcount,
        })
    }
}
