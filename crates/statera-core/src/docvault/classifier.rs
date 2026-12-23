//! Document category/venue/counterparty classifier and canonical `GoBD` path planner.

use super::extract::{
    extract_doc_ref, extract_document_date, extract_gross_amount_minor, extract_xml_tag_in_block,
    sanitize_extension,
};
use super::{
    ClassifierHint, DocCategory, DocumentSortPlan, gobd_retention_years, is_canonical_rel_path_safe,
    sanitize_slug,
};

fn extract_counterparty(text: &str, category: DocCategory, venue_hint: &str) -> String {
    if category == DocCategory::OutgoingInvoice
        && let Some(cust) =
            extract_xml_tag_in_block(text, "cac:AccountingCustomerParty", "cbc:RegistrationName")
    {
        let slug = sanitize_slug(&cust, 28);
        if !slug.is_empty() {
            return slug;
        }
    }
    if let Some(sup) =
        extract_xml_tag_in_block(text, "cac:AccountingSupplierParty", "cbc:RegistrationName")
    {
        let slug = sanitize_slug(&sup, 28);
        if !slug.is_empty() && !slug.eq_ignore_ascii_case(venue_hint) {
            return slug;
        }
    }
    for tag in ["cbc:RegistrationName", "Nm"] {
        let open = format!("<{tag}>");
        let close = format!("</{tag}>");
        if let Some(s) = text.find(&open) {
            let after = &text[s + open.len()..];
            if let Some(e) = after.find(&close) {
                let slug = sanitize_slug(&after[..e], 28);
                if !slug.is_empty() && slug != venue_hint {
                    return slug;
                }
            }
        }
    }

    let labels = [
        "lieferant:",
        "absender:",
        "vermieter:",
        "aussteller:",
        "kunde:",
        "auftraggeber:",
        "bank:",
        "institut:",
        "finanzamt",
        "mitarbeiter:",
        "brautpaar:",
        "veranstalter:",
    ];
    for line in text.lines().take(30) {
        let trimmed = line.trim();
        let low = trimmed.to_ascii_lowercase();
        for lbl in labels {
            if low.starts_with(lbl) {
                let rest = if lbl.ends_with(':') {
                    trimmed[lbl.len()..].trim()
                } else {
                    trimmed
                };
                let slug = sanitize_slug(rest, 28);
                if !slug.is_empty() {
                    return slug;
                }
            }
        }
    }

    for line in text.lines().take(20) {
        let trimmed = line.trim();
        let low = trimmed.to_ascii_lowercase();
        let has_org = low.contains("gmbh")
            || low.contains(" ag")
            || low.contains(" kg")
            || low.contains("sparkasse")
            || low.contains("finanzamt")
            || low.contains("metro")
            || low.contains("brauerei")
            || low.contains("getraenke")
            || low.contains("getränke")
            || low.contains("steuerberatung");
        if has_org && trimmed.len() <= 80 {
            let slug = sanitize_slug(trimmed, 28);
            if !slug.is_empty() && !slug.eq_ignore_ascii_case(venue_hint) {
                return slug;
            }
        }
    }

    match category {
        DocCategory::BankStatement => "Bank".to_owned(),
        DocCategory::TaxNotice => "Finanzamt".to_owned(),
        DocCategory::PosZReport => "Kasse-TSE".to_owned(),
        DocCategory::PayrollHr => "Personal".to_owned(),
        _ => "Unbekannt".to_owned(),
    }
}

fn detect_category(original_filename: &str, text: &str, default_venue: &str) -> DocCategory {
    let combined = format!("{original_filename}\n{text}");
    let low = combined.to_ascii_lowercase();

    if low.contains("<bktocstmrstmt")
        || low.contains("camt.053")
        || low.contains("kontoauszug")
        || low.contains("kontostand")
    {
        return DocCategory::BankStatement;
    }
    if low.contains("z-bon")
        || low.contains("z-bericht")
        || low.contains("kassenbericht")
        || low.contains("tagesabschluss")
        || low.contains("dsfinv-k")
        || low.contains("bsi-tse")
        || (low.contains("tse") && low.contains("kasse"))
    {
        return DocCategory::PosZReport;
    }
    let fn_low = original_filename.to_ascii_lowercase();
    let head_end = low.len().min(480);
    let mut head_bound = head_end;
    while head_bound > 0 && !low.is_char_boundary(head_bound) {
        head_bound -= 1;
    }
    let head_low = &low[..head_bound];

    if low.contains("finanzamt")
        || low.contains("ustva")
        || low.contains("umsatzsteuer-voranmeldung")
        || low.contains("steuerbescheid")
        || low.contains("steuerberater")
        || low.contains("datev")
        || low.contains("elster")
        || low.contains("betriebswirtschaftliche auswertung")
        || low.contains("summen- und saldenliste")
        || low.contains("gewinn- und verlust")
        || low.contains("jahresabschluss")
        || low.contains("bilanz")
        || fn_low.contains("bwa")
        || fn_low.contains("susa")
    {
        return DocCategory::TaxNotice;
    }
    let strong_invoice = low.contains("<invoice")
        || low.contains("xrechnung")
        || fn_low.contains("rechnung")
        || fn_low.contains("invoice")
        || fn_low.contains("quittung")
        || head_low.contains("rechnungsnummer")
        || head_low.contains("rechnung nr")
        || head_low.contains("invoice no");
    if strong_invoice {
        return classify_invoice_direction(text, &low, default_venue);
    }
    if low.contains("lohnabrechnung")
        || low.contains("gehaltsabrechnung")
        || low.contains("entgeltabrechnung")
        || low.contains("sozialversicherung")
        || low.contains("sv-meldung")
        || low.contains("minijob")
        || low.contains("personalbogen")
        || low.contains("krankenkasse")
        || low.contains("dienstplan")
        || low.contains("schichtplan")
        || low.contains("urlaubsantrag")
        || low.contains("arbeitszeitnachweis")
        || low.contains("kuendigung mitarbeiter")
    {
        return DocCategory::PayrollHr;
    }
    if low.contains("mietvertrag")
        || low.contains("pachtvertrag")
        || low.contains("arbeitsvertrag")
        || low.contains("rahmenvertrag")
        || low.contains("liefervertrag")
        || low.contains("bierlieferungsvertrag")
        || low.contains("kooperationsvertrag")
        || low.contains("nachtrag")
        || low.contains("vereinbarung")
        || low.contains("absichtserklaerung")
        || low.contains("absichtserklärung")
        || low.contains("letter of intent")
        || low.contains("handelsregister")
        || fn_low.contains("hrb")
        || low.contains("gesellschaftsvertrag")
        || low.contains("satzung")
        || low.contains("vollmacht")
        || low.contains("uebernahme")
        || low.contains("übernahme")
        || low.contains("kaufvertrag")
        || fn_low.contains("vertrag")
        || fn_low.contains("agb")
        || head_low.contains("allgemeine geschaeftsbedingungen")
        || head_low.contains("allgemeine geschäftsbedingungen")
        || low.contains("ihk-bescheinigung")
        || fn_low.contains("ihk")
        || low.contains("gewerbeanmeldung")
        || low.contains("gewerbeerlaubnis")
        || low.contains("gaststaettenerlaubnis")
        || low.contains("gaststättenerlaubnis")
        || low.contains("schankerlaubnis")
        || low.contains("konzession")
        || low.contains("versicherung")
        || low.contains("haftpflicht")
        || low.contains("police")
        || low.contains("berufsgenossenschaft")
        || low.contains("vertragslaufzeit")
        || low.contains("kuendigungsfrist")
        || low.contains("kündigungsfrist")
        || low.contains("kaution")
        || low.contains("betriebskosten")
        || low.contains("nebenkostenabrechnung")
        || low.contains("grundriss")
    {
        return DocCategory::ContractLease;
    }
    if low.contains("bankett")
        || low.contains("hochzeit")
        || low.contains("menuevorschlag")
        || low.contains("menüvorschlag")
        || low.contains("speisekarte")
        || low.contains("getraenkekarte")
        || low.contains("getränkekarte")
        || low.contains("veranstaltungsplan")
        || low.contains("veranstaltung")
        || low.contains("buffet")
        || low.contains("catering")
        || low.contains("tischplan")
        || low.contains("tischplaene")
        || low.contains("tischpläne")
        || low.contains("bestuhlungsplan")
        || low.contains("privatfeier")
        || low.contains("firmenfeier")
        || low.contains("weihnachtsfeier")
        || low.contains("angebot")
    {
        return DocCategory::EventBanquet;
    }
    let is_invoice = low.contains("rechnung")
        || low.contains("invoice")
        || low.contains("quittung")
        || low.contains("beleg");
    if is_invoice {
        return classify_invoice_direction(text, &low, default_venue);
    }
    DocCategory::General
}

fn classify_invoice_direction(text: &str, low: &str, default_venue: &str) -> DocCategory {
    if let Some(sup) =
        extract_xml_tag_in_block(text, "cac:AccountingSupplierParty", "cbc:RegistrationName")
        && !default_venue.trim().is_empty()
        && sup
            .to_ascii_lowercase()
            .contains(&default_venue.trim().to_ascii_lowercase())
    {
        return DocCategory::OutgoingInvoice;
    }
    if low.contains("ausgangsrechnung")
        || low.contains("rechnungsausgang")
        || low.contains("wir berechnen ihnen")
        || low.contains("vielen dank fuer ihren besuch")
        || low.contains("vielen dank für ihren besuch")
        || low.contains("bitte ueberweisen sie auf unser konto")
        || low.contains("bitte überweisen sie auf unser konto")
    {
        return DocCategory::OutgoingInvoice;
    }
    DocCategory::IncomingInvoice
}

fn detect_venue(text: &str, known_venues: &[String], default_venue: &str) -> String {
    let low = text.to_ascii_lowercase();
    for v in known_venues {
        let needle = v.trim().to_ascii_lowercase();
        if needle.len() >= 4 && low.contains(&needle) {
            let slug = sanitize_slug(v, 24);
            if !slug.is_empty() {
                return slug;
            }
        }
        for part in needle.split(|c: char| !c.is_ascii_alphanumeric()) {
            if part.len() >= 6
                && !matches!(part, "restaurant" | "gastro" | "berlin" | "holding" | "kitchen")
                && low.contains(part)
            {
                let slug = sanitize_slug(v, 24);
                if !slug.is_empty() {
                    return slug;
                }
            }
        }
    }
    let def = sanitize_slug(default_venue, 24);
    if def.is_empty() {
        "Statera".to_owned()
    } else {
        def
    }
}

/// Pure-Rust server-native document intelligence engine:
/// classifies content, extracts entities, plans an auto-renamed canonical `GoBD` path,
/// and validates it against the Lean-4-proved `doc_path_safe` invariant.
pub fn classify_and_plan_document(
    original_filename: &str,
    extracted_text: &str,
    sha3_hex: &str,
    known_venues: &[String],
    default_venue: &str,
    fallback_date: &str,
    hint: Option<&ClassifierHint>,
) -> DocumentSortPlan {
    let mut category = detect_category(original_filename, extracted_text, default_venue);
    if let Some(h) = hint
        && let Some(cat_str) = &h.category
    {
        let parsed = DocCategory::parse(cat_str);
        if parsed != DocCategory::General || category == DocCategory::General {
            category = parsed;
        }
    }

    let venue_slug = hint
        .and_then(|h| h.venue.as_deref())
        .map(|s| sanitize_slug(s, 24))
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| detect_venue(extracted_text, known_venues, default_venue));

    let doc_date = hint
        .and_then(|h| h.doc_date.as_deref())
        .filter(|d| d.len() == 10 && d.as_bytes()[4] == b'-' && d.as_bytes()[7] == b'-')
        .map_or_else(
            || extract_document_date(extracted_text, fallback_date),
            ToOwned::to_owned,
        );

    let counterparty_slug = hint
        .and_then(|h| h.counterparty.as_deref())
        .map(|s| sanitize_slug(s, 28))
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| extract_counterparty(extracted_text, category, &venue_slug));

    let doc_ref = hint
        .and_then(|h| h.doc_ref.as_deref())
        .map(|s| sanitize_slug(s, 24))
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| extract_doc_ref(extracted_text));

    let amount_minor = extract_gross_amount_minor(extracted_text);
    let retention_years = gobd_retention_years(category);
    let folder = category.folder_name().to_owned();
    let year = doc_date.get(..4).unwrap_or("2026");
    let ext = sanitize_extension(original_filename);
    let short_hash = sha3_hex.get(..8).unwrap_or("00000000");

    let amount_part = if amount_minor > 0 {
        format!("_{}-{:02}EUR", amount_minor / 100, amount_minor % 100)
    } else {
        String::new()
    };
    let ref_part = if doc_ref.is_empty() {
        String::new()
    } else {
        format!("_{doc_ref}")
    };

    let canonical_filename = format!(
        "{doc_date}_{venue_slug}_{counterparty_slug}_{}{ref_part}{amount_part}_{short_hash}.{ext}",
        category.short_type_tag()
    );
    let canonical_rel_path = format!("{year}/{folder}/{canonical_filename}");
    let path_safe = is_canonical_rel_path_safe(&canonical_rel_path);

    let summary = hint
        .and_then(|h| h.summary.as_deref())
        .filter(|s| !s.trim().is_empty())
        .map_or_else(
            || {
                let amt_str = if amount_minor > 0 {
                    format!(" | EUR {}.{:02}", amount_minor / 100, amount_minor % 100)
                } else {
                    String::new()
                };
                format!(
                    "{} ({}) — {} [{doc_date}{amt_str}]",
                    category.short_type_tag(),
                    venue_slug,
                    counterparty_slug
                )
            },
            |s| s.trim().chars().take(180).collect(),
        );

    DocumentSortPlan {
        category,
        folder,
        venue_slug,
        counterparty_slug,
        doc_date,
        doc_ref,
        amount_minor,
        retention_years,
        canonical_filename,
        canonical_rel_path,
        path_safe,
        summary,
    }
}

#[cfg(test)]
mod tests {
    use super::super::{DocMutation, DocMutationOutcome, evaluate_doc_mutation};
    use super::*;

    #[test]
    fn auto_classifies_and_renames_messy_hospitality_docs() {
        let venues = vec![
            "North Hall".to_owned(),
            "Kaminhaus Bistro".to_owned(),
            "Ecklokal Nord".to_owned(),
        ];

        let plan_inv = classify_and_plan_document(
            "IMG_4921.txt",
            "Metro Cash & Carry GmbH\nRechnung RE-2026-8812\nDatum: 14.11.2026\nLieferung an North Hall\nGesamtbetrag Brutto: 1.482,50 EUR",
            "abcdef1234567890",
            &venues,
            "Alpine Gastro Group",
            "2026-12-08",
            None,
        );
        assert_eq!(plan_inv.category, DocCategory::IncomingInvoice);
        assert_eq!(plan_inv.venue_slug, "North-Hall");
        assert_eq!(plan_inv.doc_date, "2026-11-14");
        assert_eq!(plan_inv.amount_minor, 148_250);
        assert_eq!(plan_inv.retention_years, 8);
        assert!(plan_inv.path_safe);
        assert!(
            plan_inv
                .canonical_rel_path
                .starts_with("2026/01_Eingangsrechnungen/2026-11-14_North-Hall_")
        );

        let plan_event = classify_and_plan_document(
            "scan009.txt",
            "Hochzeit & Bankett Menuevorschlag\nVeranstalter: Familie Becker\nOrt: Kaminhaus Bistro\nDatum: 2026-09-19\nPauschale Gesamt: 6.400,00 EUR",
            "1122334455667788",
            &venues,
            "Alpine Gastro Group",
            "2026-12-08",
            None,
        );
        assert_eq!(plan_event.category, DocCategory::EventBanquet);
        assert_eq!(plan_event.venue_slug, "Kaminhaus-Bistro");
        assert_eq!(plan_event.retention_years, 6);
        assert!(
            plan_event
                .canonical_rel_path
                .starts_with("2026/07_Events_Bankett/")
        );

        assert!(!is_canonical_rel_path_safe("../etc/passwd"));
        assert!(!is_canonical_rel_path_safe("/etc/passwd"));
        assert_eq!(
            evaluate_doc_mutation(true, true, DocMutation::Delete),
            DocMutationOutcome::DenyGobdImmutable
        );

        // Real-world German hospitality PDF filenames must NEVER dump into 09_Sonstiges
        for (fname, expected) in [
            ("FULL-MIETVERTRAG.pdf", DocCategory::ContractLease),
            ("Vertrag Brauerei - Gasthaus.pdf", DocCategory::ContractLease),
            ("Nachtrag 1.pdf", DocCategory::ContractLease),
            ("Absichtserklaerung.pdf", DocCategory::ContractLease),
            ("Handelsregisterauszug_HRB_12345.pdf", DocCategory::ContractLease),
            ("AGB_2026.pdf", DocCategory::ContractLease),
            ("Grundriss_Saal.pdf", DocCategory::ContractLease),
            ("IHK-Bescheinigung.pdf", DocCategory::ContractLease),
            ("Tischplaene_Sommer.pdf", DocCategory::EventBanquet),
            ("BWA_2026_11.pdf", DocCategory::TaxNotice),
        ] {
            let p = classify_and_plan_document(fname, "", "0123456789abcdef", &venues, "Venue", "2026-12-20", None);
            assert_eq!(p.category, expected, "filename {fname} misclassified as {:?}", p.category);
        }
        let inv = classify_and_plan_document("Rechnung_1001.pdf", "Rechnung Nr. RE-2026-1\nSteuernummer: 12/345/67890\nzzgl. 19% Umsatzsteuer\nHRB 12345 B\nEs gelten unsere AGB", "0123456789abcdef", &venues, "Venue", "2026-12-20", None);
        assert_eq!(inv.category, DocCategory::IncomingInvoice);
    }
}
