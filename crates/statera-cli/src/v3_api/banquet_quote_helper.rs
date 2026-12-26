//! Banquet Quote PDF helper: parses `quote_templates.lines_json` & populates German § 35a `GmbHG`
//! statutory letterhead/footer metadata on `DeInvoiceExtended`.

use statera_core::idempotency::InvoiceLine;
use statera_store::db::CompanyRow;
use statera_store::german::DeInvoiceExtended;

pub(crate) fn parse_template_invoice_lines_with_qty(lines_json: &str, guests: u64) -> Vec<(InvoiceLine, u64)> {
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
            out.push((
                InvoiceLine {
                    description: if per_guest {
                        format!("{desc} ({qty} Gäste)")
                    } else {
                        desc.to_owned()
                    },
                    net_minor,
                    rate_bps,
                },
                qty,
            ));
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
    if !c.steuernummer.trim().is_empty() { c.steuernummer.clone_into(&mut ext.seller_tax_number); }
    if !c.hrb_ref.trim().is_empty() { c.hrb_ref.trim().clone_into(&mut ext.seller_legal_id); }
    if ext.base.seller_vat_id.trim().is_empty() && ext.seller_legal_id.trim().is_empty() && ext.seller_id.trim().is_empty() {
        ext.seller_id = format!("STATERA-CO-{}", c.id);
    }
    let mut legal_parts = Vec::new();
    // § 35a GmbHG / § 37a HGB mandatory business-letter disclosures: Rechtsform, Sitz, Registergericht, HRB, Geschäftsführer.
    if !c.legal_form.trim().is_empty() {
        legal_parts.push(format!("{} ({})", c.name.trim(), c.legal_form.trim()));
    }
    if !c.city.trim().is_empty() {
        legal_parts.push(format!("Sitz: {}", c.city.trim()));
    }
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
    } else if !c.steuernummer.trim().is_empty() {
        legal_parts.push(format!("St.-Nr.: {}", c.steuernummer.trim()));
    }
    ext.seller_legal_footer = legal_parts.join(" · ");
}
