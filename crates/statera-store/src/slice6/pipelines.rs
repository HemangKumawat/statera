//! CRM Deal Pipelines and 1-click company-verified conversion to `SalesOrder`.

use chrono::Utc;
use rusqlite::{OptionalExtension, params};
use statera_core::growth::OppStatus;
use statera_core::{CompanyId, ProductId, Qty};

use crate::db::{StateraDb, StoreError, to_i64, to_u64};
use crate::slice34::{NewSalesOrder, OrderRow};

use super::{CrmOpportunityRow, NewOpportunity};

impl StateraDb {
    pub fn create_crm_opportunity(
        &mut self,
        spec: &NewOpportunity<'_>,
    ) -> Result<CrmOpportunityRow, StoreError> {
        if let Some(vid) = spec.vendor_id {
            let existing: Option<i64> = self
                .conn_ref()
                .query_row(
                    "SELECT id FROM crm_opportunities WHERE company_id = ?1 AND vendor_id = ?2 LIMIT 1",
                    params![to_i64(spec.company_id)?, vid],
                    |r| r.get(0),
                )
                .optional()?;
            if let Some(eid) = existing {
                return self.get_crm_opportunity(to_u64(eid)?);
            }
        }
        let contact_co: Option<i64> = self
            .conn_ref()
            .query_row(
                "SELECT company_id FROM crm_contacts WHERE id = ?1",
                params![to_i64(spec.contact_id)?],
                |r| r.get(0),
            )
            .optional()?;
        if contact_co != Some(to_i64(spec.company_id)?) {
            return Err(StoreError::Forbidden(format!(
                "contact #{} does not belong to company #{}",
                spec.contact_id, spec.company_id
            )));
        }
        let signer = self.audit_signer()?;
        let now = Utc::now().to_rfc3339();
        let id = self.run_atomic_tx("create_crm_opportunity", |db| {
            db.conn_ref().execute(
                "INSERT INTO crm_opportunities
                 (company_id, contact_id, pipeline_name, stage_name, title, monetary_value_minor, status, vendor_id, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, 'open', ?7, ?8)",
                params![
                    to_i64(spec.company_id)?,
                    to_i64(spec.contact_id)?,
                    spec.pipeline_name,
                    spec.stage_name,
                    spec.title,
                    to_i64(spec.monetary_value_minor)?,
                    spec.vendor_id,
                    now
                ],
            )?;
            let id = to_u64(db.conn_ref().last_insert_rowid())?;
            let payload = format!("crm.opp.create|id={id}|val={}", spec.monetary_value_minor);
            signer.append_tx_company(db.conn_ref(), spec.company_id, "crm.opp.create", payload.as_bytes())?;
            Ok(id)
        })?;
        self.get_crm_opportunity(id)
    }

    pub fn get_crm_opportunity(&self, opp_id: u64) -> Result<CrmOpportunityRow, StoreError> {
        struct RawOpp {
            cid: i64,
            contact_id: i64,
            pipe: String,
            stage: String,
            title: String,
            val: i64,
            status: String,
            ord_id: Option<i64>,
            vid: Option<String>,
        }
        let row: Option<RawOpp> = self
            .conn_ref()
            .query_row(
                "SELECT company_id, contact_id, pipeline_name, stage_name, title, monetary_value_minor, status, converted_order_id, vendor_id
                 FROM crm_opportunities WHERE id = ?1",
                params![to_i64(opp_id)?],
                |r| {
                    Ok(RawOpp {
                        cid: r.get(0)?,
                        contact_id: r.get(1)?,
                        pipe: r.get(2)?,
                        stage: r.get(3)?,
                        title: r.get(4)?,
                        val: r.get(5)?,
                        status: r.get(6)?,
                        ord_id: r.get(7)?,
                        vid: r.get(8)?,
                    })
                },
            )
            .optional()?;
        let raw = row.ok_or_else(|| StoreError::NotFound(format!("crm opportunity #{opp_id}")))?;
        let status = match raw.status.as_str() {
            "won" => OppStatus::Won,
            "lost" => OppStatus::Lost,
            "abandoned" => OppStatus::Abandoned,
            _ => OppStatus::Open,
        };
        Ok(CrmOpportunityRow {
            id: opp_id,
            company_id: to_u64(raw.cid)?,
            contact_id: to_u64(raw.contact_id)?,
            pipeline_name: raw.pipe,
            stage_name: raw.stage,
            title: raw.title,
            monetary_value_minor: to_u64(raw.val)?,
            status,
            converted_order_id: raw.ord_id.map(to_u64).transpose()?,
            vendor_id: raw.vid,
        })
    }

    pub fn list_crm_opportunities(
        &self,
        company_id: CompanyId,
    ) -> Result<Vec<CrmOpportunityRow>, StoreError> {
        let mut stmt = self
            .conn_ref()
            .prepare("SELECT id FROM crm_opportunities WHERE company_id = ?1 ORDER BY id ASC")?;
        let ids: Vec<u64> = stmt
            .query_map(params![to_i64(company_id)?], |r| r.get::<_, i64>(0))?
            .collect::<Result<Vec<_>, _>>()?
            .into_iter()
            .map(to_u64)
            .collect::<Result<Vec<_>, _>>()?;
        ids.into_iter().map(|id| self.get_crm_opportunity(id)).collect()
    }

    /// 1-click deal-to-order conversion enforcing strict `company_id` ownership (`D7` IDOR fix).
    pub fn convert_opportunity_to_order_for_company(
        &mut self,
        company_id: CompanyId,
        opp_id: u64,
        product_id: ProductId,
        qty: Qty,
        vat_rate_bps: u64,
    ) -> Result<OrderRow, StoreError> {
        let opp = self.get_crm_opportunity(opp_id)?;
        if opp.company_id != company_id {
            return Err(StoreError::Forbidden(format!(
                "opportunity #{opp_id} does not belong to company #{company_id}"
            )));
        }
        self.convert_opportunity_to_order(opp_id, product_id, qty, vat_rate_bps)
    }

    /// Mark deal `Won` and emit a verified draft `SalesOrder` idempotently.
    pub fn convert_opportunity_to_order(
        &mut self,
        opp_id: u64,
        product_id: ProductId,
        qty: Qty,
        vat_rate_bps: u64,
    ) -> Result<OrderRow, StoreError> {
        let opp = self.get_crm_opportunity(opp_id)?;
        if let Some(existing_ord) = opp.converted_order_id {
            return self.get_sales_order(existing_ord);
        }
        let contact = self.get_crm_contact(opp.contact_id)?;
        if contact.company_id != opp.company_id {
            return Err(StoreError::Forbidden(format!(
                "contact #{} does not belong to company #{}",
                opp.contact_id, opp.company_id
            )));
        }
        let unit_net = opp
            .monetary_value_minor
            .checked_div(qty.max(1))
            .unwrap_or(opp.monetary_value_minor);
        let signer = self.audit_signer()?;
        self.run_atomic_tx("convert_opportunity_to_order", |db| {
            let order = db.create_sales_order(&NewSalesOrder {
                company_id: opp.company_id,
                reference: &format!("DEAL-{opp_id}"),
                buyer_name: &contact.name,
                buyer_vat: "",
                product_id,
                qty: qty.max(1),
                unit_net_minor: unit_net,
                vat_rate_bps,
            })?;
            if !contact.email_lower.is_empty() {
                db.set_sales_order_buyer_email(opp.company_id, order.id, &contact.email_lower)?;
            }
            db.conn_ref().execute(
                "UPDATE crm_opportunities SET status = 'won', stage_name = 'Won', converted_order_id = ?1 WHERE id = ?2",
                params![to_i64(order.id)?, to_i64(opp_id)?],
            )?;
            let payload = format!("crm.opp.convert|opp={opp_id}|order={}", order.id);
            signer.append_tx_company(db.conn_ref(), opp.company_id, "crm.opp.convert", payload.as_bytes())?;
            Ok(order)
        })
    }
}
