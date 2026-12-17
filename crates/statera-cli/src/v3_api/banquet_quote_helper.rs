//! Banquet Quote PDF helper: parses `quote_templates.lines_json` & populates German § 35a `GmbHG`
//! statutory letterhead/footer metadata on `DeInvoiceExtended`.

use statera_core::idempotency::InvoiceLine;
use statera_store::db::CompanyRow;
use statera_store::german::DeInvoiceExtended;

pub(crate) fn parse_template_invoice_lines(lines_json: &str, guests: u64) -> Vec<InvoiceLine> {
    let Ok(arr) = serde_json::from_str::<Vec<serde_json::Value>>(lines_json) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for item in arr {
        let desc = item
            .get("description")
            .or_else(|| item.get("name"))
            .and_then(serde_json::Value::as_str)
            .unwrap_or("")
            .trim();
        if desc.is_empty() {
            continue;
        }
        let unit = item
            .get("unit_net_minor")
            .or_else(|| item.get("price_minor"))
            .and_then(serde_json::Value::as_u64)
            .unwrap_or(0);
        let per_guest = item
            .get("per_guest")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(false);
        let qty = item
            .get("qty")
            .and_then(serde_json::Value::as_u64)
            .unwrap_or(if per_guest { guests } else { 1 })
            .max(1);
        let net_minor = item
            .get("net_minor")
            .and_then(serde_json::Value::as_u64)
            .unwrap_or_else(|| unit.saturating_mul(qty));
        let rate_bps = item
            .get("vat_rate_bps")
            .or_else(|| item.get("rate_bps"))
            .and_then(serde_json::Value::as_u64)
            .unwrap_or(1900);
        if net_minor > 0 {
            out.push(InvoiceLine {
                description: if per_guest {
                    format!("{desc} ({qty} Gäste)")
                } else {
                    desc.to_owned()
                },
                net_minor,
                rate_bps,
            });
        }
    }
    out
}

pub(crate) fn apply_company_letterhead(ext: &mut DeInvoiceExtended, c: &CompanyRow) {
    if !c.iban.trim().is_empty() { c.iban.clone_into(&mut ext.seller_iban); }
    if !c.street.trim().is_empty() { c.street.clone_into(&mut ext.seller_street); }
    if !c.postal_code.trim().is_empty() { c.postal_code.clone_into(&mut ext.seller_postal_code); }
    if !c.city.trim().is_empty() { c.city.clone_into(&mut ext.seller_city); }
    if !c.phone.trim().is_empty() { c.phone.clone_into(&mut ext.seller_contact_phone); }
    if !c.email.trim().is_empty() { c.email.clone_into(&mut ext.seller_contact_email); }
    let mut legal_parts = Vec::new();
    if !c.managing_director.trim().is_empty() {
        legal_parts.push(format!("Geschäftsführer: {}", c.managing_director.trim()));
    }
    if !c.registry_court.trim().is_empty() {
        legal_parts.push(c.registry_court.trim().to_owned());
    }
    if !c.hrb_ref.trim().is_empty() {
        legal_parts.push(c.hrb_ref.trim().to_owned());
    }
    if !c.vat_id.trim().is_empty() {
        legal_parts.push(format!("USt-IdNr.: {}", c.vat_id.trim()));
    }
    ext.seller_legal_footer = legal_parts.join(" · ");
}
