//! Pure-Rust German Tax Filing, Reserve Autopilot, Statutory Deductions & Deadlines Engine
//! mirroring `proof/GermanTaxFiling.lean` 1-to-1 (`#![forbid(unsafe_code)]`, integer cents).
//!
//! Legal honesty (`§ 2 / § 3 StBerG`): Statera computes, validates, and prepares a business's
//! own statutory returns (`UStVA`, `ZM`, `Anlage EÜR`, `E-Bilanz`, `GewSt`, `KSt`, `BWA`, `SuSa`)
//! from its balanced `SKR03`/`SKR04` books — it does not render third-party tax legal advice.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeductionCheckInput {
    pub category: String, // "bewirtung" | "gwg" | "geschenk" | "reverse_charge_13b" | "home_office" | "verpflegung"
    pub net_minor: u64,
    #[serde(default = "default_vat_19")]
    pub vat_rate_bps: u64,
    #[serde(default)]
    pub documented_anlass_guests: bool,
    #[serde(default)]
    pub vendor_or_note: String,
    #[serde(default)]
    pub days_or_hours: u64,
}
const fn default_vat_19() -> u64 {
    1900
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeductionCheckResult {
    pub category: String,
    pub statutory_ref: String,
    pub deductible_net_minor: u64,
    pub non_deductible_net_minor: u64,
    pub deductible_vorsteuer_minor: u64,
    pub skr03_debit_account: u64,
    pub skr03_nondeductible_account: Option<u64>,
    pub reverse_charge_13b: bool,
    pub compliant: bool,
    pub explanation: String,
}

const REVERSE_CHARGE_HINTS: &[&str] = &[
    "meta platforms ireland",
    "facebook ireland",
    "google ireland",
    "google cloud emea",
    "openai",
    "anthropic",
    "github inc",
    "cloudflare",
    "stripe payments europe",
    "digitalocean",
    "vercel inc",
    "figma inc",
    "notion labs",
    "slack technologies",
    "microsoft ireland",
];

/// Mirrors `Statera.GermanTaxFiling.ustvaZahllast` 1-to-1.
pub const fn ustva_zahllast(vat19: i64, vat7: i64, rc_out: i64, vorsteuer: i64, rc_in: i64) -> i64 {
    (vat19 + vat7 + rc_out) - (vorsteuer + rc_in)
}

/// Mirrors `Statera.GermanTaxFiling.elsterCanTransmit` 1-to-1.
pub const fn elster_can_transmit(validated: bool, explicit_confirm: bool, ledger_balanced: bool) -> bool {
    validated && explicit_confirm && ledger_balanced
}

/// Accurate German legal-form corporation check (`Kapitalgesellschaft`: `GmbH`, `UG`, `AG`, `SE`, `KGaA`).
/// Explicitly excludes partnerships (`GmbH & Co. KG`, `OHG`, `KG`, `GbR`) and non-corporate strings
/// like `"Werbeagentur"` or `"Eingetragener Kaufmann"` that falsely matched substring `"ag"`.
pub fn is_corporation_legal_form(legal_form: &str) -> bool {
    let lower = legal_form.trim().to_ascii_lowercase();
    if lower.contains("co. kg") || lower.contains("co.kg") || lower.contains("co kg") {
        return false;
    }
    lower
        .split(|c: char| !c.is_alphanumeric())
        .any(|tok| {
            matches!(
                tok,
                "gmbh" | "ggmbh" | "ug" | "ag" | "se" | "kgaa" | "eg" | "ltd" | "sarl" | "sas" | "bv"
            )
        })
}

/// Detect likely `§ 13b UStG` EU/non-EU B2B reverse-charge `SaaS` / ad vendors.
pub fn is_likely_reverse_charge_vendor(vendor_or_note: &str) -> bool {
    let lower = vendor_or_note.to_ascii_lowercase();
    REVERSE_CHARGE_HINTS.iter().any(|h| lower.contains(h))
}

/// Evaluate German statutory expense deductibility & `SKR03` split (mirrors `proof/GermanTaxFiling.lean`).
pub fn evaluate_de_deduction(inp: &DeductionCheckInput) -> DeductionCheckResult {
    let vat_minor = inp
        .net_minor
        .saturating_mul(inp.vat_rate_bps)
        .saturating_add(5_000)
        / 10_000;
    match inp.category.trim().to_ascii_lowercase().as_str() {
        "bewirtung" => {
            if inp.documented_anlass_guests {
                let ded = inp.net_minor.saturating_mul(70) / 100;
                let nonded = inp.net_minor.saturating_sub(ded);
                DeductionCheckResult {
                    category: "bewirtung".to_owned(),
                    statutory_ref: "§ 4 Abs. 5 Nr. 2 EStG".to_owned(),
                    deductible_net_minor: ded,
                    non_deductible_net_minor: nonded,
                    deductible_vorsteuer_minor: vat_minor,
                    skr03_debit_account: 4650,
                    skr03_nondeductible_account: Some(4654),
                    reverse_charge_13b: false,
                    compliant: true,
                    explanation: "70% net deductible (SKR03 4650), 30% non-deductible (SKR03 4654), 100% Vorsteuer deductible (Anlass & guests documented).".to_owned(),
                }
            } else {
                DeductionCheckResult {
                    category: "bewirtung".to_owned(),
                    statutory_ref: "§ 4 Abs. 5 Nr. 2 EStG".to_owned(),
                    deductible_net_minor: 0,
                    non_deductible_net_minor: inp.net_minor,
                    deductible_vorsteuer_minor: 0,
                    skr03_debit_account: 4654,
                    skr03_nondeductible_account: Some(4654),
                    reverse_charge_13b: false,
                    compliant: false,
                    explanation: "BLOCKED: German Finanzamt rejects Bewirtungsbelege missing business occasion (Anlass), participant names, date, and signature. Fill those in before posting!".to_owned(),
                }
            }
        }
        "gwg" => {
            let ok = inp.net_minor <= 80_000;
            DeductionCheckResult {
                category: "gwg".to_owned(),
                statutory_ref: "§ 6 Abs. 2 EStG".to_owned(),
                deductible_net_minor: if ok { inp.net_minor } else { 0 },
                non_deductible_net_minor: 0,
                deductible_vorsteuer_minor: vat_minor,
                skr03_debit_account: if ok { 4855 } else { 420 },
                skr03_nondeductible_account: None,
                reverse_charge_13b: false,
                compliant: ok,
                explanation: if ok {
                    "Net ≤ €800.00: qualifies for 100% immediate GWG write-off (SKR03 4855) in the year of purchase.".to_owned()
                } else {
                    "Net > €800.00: must be capitalized as a Fixed Asset (SKR03 0420/0490) and depreciated via AfA schedule.".to_owned()
                },
            }
        }
        "geschenk" => {
            let ok = inp.net_minor <= 5_000;
            DeductionCheckResult {
                category: "geschenk".to_owned(),
                statutory_ref: "§ 4 Abs. 5 Nr. 1 EStG (2024+ €50 Freigrenze)".to_owned(),
                deductible_net_minor: if ok { inp.net_minor } else { 0 },
                non_deductible_net_minor: if ok { 0 } else { inp.net_minor },
                deductible_vorsteuer_minor: if ok { vat_minor } else { 0 },
                skr03_debit_account: if ok { 4630 } else { 4635 },
                skr03_nondeductible_account: if ok { None } else { Some(4635) },
                reverse_charge_13b: false,
                compliant: ok,
                explanation: if ok {
                    "≤ €50.00 net per recipient/year (Freigrenze): 100% deductible (SKR03 4630). Keep recipient name documented.".to_owned()
                } else {
                    "CLIFF EXCEEDED (> €50.00 Freigrenze): 0% deductible AND 0% Vorsteuer! Book to SKR03 4635 (nicht abzugsfähige Geschenke).".to_owned()
                },
            }
        }
        "reverse_charge_13b" => {
            let rc_vat = inp.net_minor.saturating_mul(1900).saturating_add(5_000) / 10_000;
            let matched = is_likely_reverse_charge_vendor(&inp.vendor_or_note);
            DeductionCheckResult {
                category: "reverse_charge_13b".to_owned(),
                statutory_ref: "§ 13b UStG (UStVA KZ 46/47 + KZ 67)".to_owned(),
                deductible_net_minor: inp.net_minor,
                non_deductible_net_minor: 0,
                deductible_vorsteuer_minor: rc_vat,
                skr03_debit_account: 3123,
                skr03_nondeductible_account: None,
                reverse_charge_13b: true,
                compliant: true,
                explanation: format!(
                    "Reverse Charge (§ 13b UStG): declare 19% output VAT ({},{:02} € in KZ 47/85) AND claim equal 19% Vorsteuer (KZ 67) -> €0.00 net VAT cash impact.{}",
                    rc_vat / 100,
                    rc_vat % 100,
                    if matched { " Hint: vendor matches foreign SaaS/Ads list — confirm supplier VAT ID & country on invoice." } else { "" }
                ),
            }
        }
        "home_office" => {
            let days = inp.days_or_hours.min(210);
            let amt = days.saturating_mul(600);
            DeductionCheckResult {
                category: "home_office".to_owned(),
                statutory_ref: "§ 4 Abs. 5 Nr. 6c EStG (€6/Tag, max. €1.260/Jahr)".to_owned(),
                deductible_net_minor: amt,
                non_deductible_net_minor: 0,
                deductible_vorsteuer_minor: 0,
                skr03_debit_account: 4288,
                skr03_nondeductible_account: None,
                reverse_charge_13b: false,
                compliant: true,
                explanation: format!("{days} home-office day(s) × €6.00 = {},{:02} € deductible (capped at 210 days / €1,260).", amt / 100, amt % 100),
            }
        }
        "verpflegung" => {
            let amt = if inp.days_or_hours >= 24 {
                2_800
            } else if inp.days_or_hours > 8 {
                1_400
            } else {
                0
            };
            DeductionCheckResult {
                category: "verpflegung".to_owned(),
                statutory_ref: "§ 9 Abs. 4a EStG (Verpflegungsmehraufwand DE)".to_owned(),
                deductible_net_minor: amt,
                non_deductible_net_minor: 0,
                deductible_vorsteuer_minor: 0,
                skr03_debit_account: 4674,
                skr03_nondeductible_account: None,
                reverse_charge_13b: false,
                compliant: amt > 0,
                explanation: format!("Travel absence {}h -> {},{:02} € flat-rate per diem (€14 >8h, €28 24h full day).", inp.days_or_hours, amt / 100, amt % 100),
            }
        }
        _ => {
            let rc = is_likely_reverse_charge_vendor(&inp.vendor_or_note);
            DeductionCheckResult {
                category: "standard_expense".to_owned(),
                statutory_ref: if rc { "§ 13b UStG (Auto-Detected)".to_owned() } else { "§ 4 Abs. 4 EStG".to_owned() },
                deductible_net_minor: inp.net_minor,
                non_deductible_net_minor: 0,
                deductible_vorsteuer_minor: if rc {
                    inp.net_minor.saturating_mul(1900).saturating_add(5_000) / 10_000
                } else {
                    vat_minor
                },
                skr03_debit_account: if rc { 3123 } else { 4980 },
                skr03_nondeductible_account: None,
                reverse_charge_13b: rc,
                compliant: true,
                explanation: if rc {
                    "Auto-detected EU/non-EU SaaS/Ads vendor: treat under § 13b UStG Reverse Charge (SKR03 3123).".to_owned()
                } else {
                    "Standard 100% deductible business operating expense (SKR03 4980).".to_owned()
                },
            }
        }
    }
}

/// Municipal `Gewerbesteuer` (§ 11 `GewStG`) in integer cents.
/// `is_corporation = true` (`GmbH`/UG) -> €0 Freibetrag; `false` (Einzelunternehmen/`GbR`) -> €24,500 Freibetrag.
pub fn compute_gewst_minor(profit_minor: i64, is_corporation: bool, hebesatz_pct: u64) -> u64 {
    if profit_minor <= 0 {
        return 0;
    }
    let profit_u = u64::try_from(profit_minor).unwrap_or(0);
    let freibetrag = if is_corporation { 0 } else { 2_450_000 };
    let taxable = profit_u.saturating_sub(freibetrag);
    let rounded_100_eur = (taxable / 10_000) * 10_000;
    let messbetrag = rounded_100_eur.saturating_mul(35) / 1_000;
    messbetrag.saturating_mul(hebesatz_pct) / 100
}

/// Corporate tax (`15% KSt` + `5.5% SolZ` on `KSt`) for `GmbH`/UG in integer cents.
pub fn compute_kst_and_solz_minor(profit_minor: i64) -> (u64, u64) {
    if profit_minor <= 0 {
        return (0, 0);
    }
    let p = u64::try_from(profit_minor).unwrap_or(0);
    let kst = p.saturating_mul(15) / 100;
    let solz = kst.saturating_mul(55) / 1_000;
    (kst, solz)
}

/// Progressive German income tax estimate (`§ 32a EStG`) using the active effective-dated
/// statutory rulepack (`2026: €12,348`, `2027: €12,564`, `2028: €12,900`).
pub fn estimate_est_single_minor_for_date(profit_minor: i64, iso_date: &str) -> u64 {
    if profit_minor <= 0 {
        return 0;
    }
    let rp = crate::statutory_rules::embedded_de_rulepack();
    let b = crate::statutory_rules::resolve_est_brackets(&rp, iso_date);
    let eur = u64::try_from(profit_minor).unwrap_or(0) / 100;
    let tax_eur = if eur <= b.grundfreibetrag_eur {
        0
    } else if eur <= b.zone2_end_eur {
        (eur - b.grundfreibetrag_eur) * 19 / 100
    } else if eur <= b.zone3_end_eur {
        let base = b.zone2_end_eur.saturating_sub(b.grundfreibetrag_eur) * 19 / 100;
        base + (eur - b.zone2_end_eur) * 32 / 100
    } else if eur <= b.zone4_end_eur {
        let base = b.zone2_end_eur.saturating_sub(b.grundfreibetrag_eur) * 19 / 100
            + b.zone3_end_eur.saturating_sub(b.zone2_end_eur) * 32 / 100;
        base + (eur - b.zone3_end_eur) * 42 / 100
    } else {
        let base = b.zone2_end_eur.saturating_sub(b.grundfreibetrag_eur) * 19 / 100
            + b.zone3_end_eur.saturating_sub(b.zone2_end_eur) * 32 / 100
            + b.zone4_end_eur.saturating_sub(b.zone3_end_eur) * 42 / 100;
        base + (eur - b.zone4_end_eur) * 45 / 100
    };
    tax_eur.saturating_mul(100)
}

/// Progressive German income tax estimate (`§ 32a EStG` 2026 Grundtarif) for solo owners / freelancers.
pub fn estimate_est_single_minor(profit_minor: i64) -> u64 {
    estimate_est_single_minor_for_date(profit_minor, "2026-12-18")
}

/// Check `§ 19 UStG` (2025/2026 reform: €25,000 prior year / €100,000 current year).
pub const fn is_kleinunternehmer_2025(prior_gross_minor: u64, current_gross_minor: u64) -> bool {
    prior_gross_minor <= 2_500_000 && current_gross_minor <= 10_000_000
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TaxDeadlineItem {
    pub id: String,
    pub filing_kind: String,
    pub title: String,
    pub due_date: String,
    pub statutory_note: String,
    pub frequency: String,
}

/// Apply `§ 108 Abs. 3 AO` weekend shift (Saturday -> Monday +2d, Sunday -> Monday +1d).
fn shift_ao_108_weekend(year: u32, month: u32, day: u32) -> String {
    // Sakamoto's algorithm (0 = Sunday, 6 = Saturday)
    const T: [u32; 12] = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4];
    let y = if month < 3 { year.saturating_sub(1) } else { year };
    let m_idx = usize::try_from(month.clamp(1, 12) - 1).unwrap_or(0);
    let dow = (y + y / 4 - y / 100 + y / 400 + T[m_idx] + day) % 7;
    let add = match dow {
        6 => 2, // Saturday -> Monday
        0 => 1, // Sunday -> Monday
        _ => 0,
    };
    let max_day = match month {
        2 => {
            let leap = (year.is_multiple_of(4) && !year.is_multiple_of(100))
                || year.is_multiple_of(400);
            if leap { 29 } else { 28 }
        }
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    };
    let d2 = day + add;
    if d2 <= max_day {
        format!("{year:04}-{month:02}-{d2:02}")
    } else if month == 12 {
        format!("{:04}-01-{:02}", year + 1, d2 - max_day)
    } else {
        format!("{year:04}-{:02}-{:02}", month + 1, d2 - max_day)
    }
}

/// Generate German statutory tax deadlines (`Fristenwächter`) with individual quarterly dates
/// and `§ 108 Abs. 3 AO` weekend shifts (no dropped prepayment dates in `.ics`).
pub fn generate_de_tax_deadlines(year: u32, month: u32, dauerfrist: bool) -> Vec<TaxDeadlineItem> {
    let (next_y, next_m) = if month == 12 { (year + 1, 1) } else { (year, month + 1) };
    let (ust_y, ust_m) = if dauerfrist {
        if next_m == 12 { (next_y + 1, 1) } else { (next_y, next_m + 1) }
    } else {
        (next_y, next_m)
    };
    let mut items = vec![
        TaxDeadlineItem {
            id: format!("ustva-{year}-{month:02}"),
            filing_kind: "ustva".to_owned(),
            title: format!("UStVA {year}-{month:02} (Umsatzsteuer-Voranmeldung)"),
            due_date: shift_ao_108_weekend(ust_y, ust_m, 10),
            statutory_note: if dauerfrist {
                "§ 18 UStG + Dauerfristverlängerung (+1 Monat, 1/11 Sondervorauszahlung, § 108 Abs. 3 AO)".to_owned()
            } else {
                "§ 18 Abs. 1 UStG (10. des Folgemonats, § 108 Abs. 3 AO)".to_owned()
            },
            frequency: "monthly".to_owned(),
        },
        TaxDeadlineItem {
            id: format!("lsta-{year}-{month:02}"),
            filing_kind: "lsta".to_owned(),
            title: format!("Lohnsteuer-Anmeldung {year}-{month:02}"),
            due_date: shift_ao_108_weekend(next_y, next_m, 10),
            statutory_note: "§ 41a EStG (keine Dauerfristverlängerung möglich, § 108 Abs. 3 AO)".to_owned(),
            frequency: "monthly".to_owned(),
        },
        TaxDeadlineItem {
            id: format!("zm-{year}-{month:02}"),
            filing_kind: "zm".to_owned(),
            title: format!("Zusammenfassende Meldung (EU B2B ZM) {year}-{month:02}"),
            due_date: shift_ao_108_weekend(next_y, next_m, 25),
            statutory_note: "§ 18a UStG (25. des Folgemonats bei innergemeinschaftlichen Lieferungen)".to_owned(),
            frequency: "monthly".to_owned(),
        },
    ];
    for (q, m) in [(1, 2_u32), (2, 5), (3, 8), (4, 11)] {
        items.push(TaxDeadlineItem {
            id: format!("gewst-vz-{year}-q{q}"),
            filing_kind: "gewst".to_owned(),
            title: format!("Gewerbesteuer-Vorauszahlung Q{q}/{year}"),
            due_date: shift_ao_108_weekend(year, m, 15),
            statutory_note: "§ 19 GewStG (15.02. / 15.05. / 15.08. / 15.11., § 108 Abs. 3 AO)".to_owned(),
            frequency: "quarterly".to_owned(),
        });
    }
    for (q, m) in [(1, 3_u32), (2, 6), (3, 9), (4, 12)] {
        items.push(TaxDeadlineItem {
            id: format!("kst-est-vz-{year}-q{q}"),
            filing_kind: "kst".to_owned(),
            title: format!("KSt / ESt-Vorauszahlung Q{q}/{year}"),
            due_date: shift_ao_108_weekend(year, m, 10),
            statutory_note: "§ 31 KStG / § 37 EStG (10.03. / 10.06. / 10.09. / 10.12., § 108 Abs. 3 AO)".to_owned(),
            frequency: "quarterly".to_owned(),
        });
    }
    items.push(TaxDeadlineItem {
        id: format!("annual-{year}"),
        filing_kind: "ebilanz".to_owned(),
        title: format!("Jahresabschluss / E-Bilanz / Anlage EÜR ({})", year.saturating_sub(1)),
        due_date: shift_ao_108_weekend(year, 7, 31),
        statutory_note: "§ 149 AO (31.07. ohne Steuerberater; mit Steuerberater Fristverlängerung)".to_owned(),
        frequency: "annual".to_owned(),
    });
    items
}

fn escape_ics_text(s: &str) -> String {
    s.replace('\\', "\\\\")
        .replace(',', "\\,")
        .replace(';', "\\;")
        .replace('\n', "\\n")
        .replace('\r', "")
}

/// Render an RFC 5545 `.ics` calendar feed for German tax deadlines (`Fristenwächter`).
pub fn render_tax_deadlines_ics(company_name: &str, items: &[TaxDeadlineItem]) -> String {
    use std::fmt::Write as _;
    let mut out = String::from(
        "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//Statera//DE Tax Fristenwaechter//DE\r\nCALSCALE:GREGORIAN\r\n",
    );
    let cn = escape_ics_text(company_name);
    for it in items {
        let day: String = it.due_date.trim().replace('-', "");
        if day.len() == 8 {
            let _ = write!(
                out,
                "BEGIN:VEVENT\r\nUID:{}@statera.local\r\nDTSTAMP:{day}T080000Z\r\nDTSTART;VALUE=DATE:{day}\r\nSUMMARY:[Statera Tax] {} ({cn})\r\nDESCRIPTION:{}\r\nEND:VEVENT\r\n",
                it.id,
                escape_ics_text(&it.title),
                escape_ics_text(&it.statutory_note)
            );
        }
    }
    out.push_str("END:VCALENDAR\r\n");
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn german_tax_deductions_and_corporate_calculators_match_statutory_law() {
        let bew = evaluate_de_deduction(&DeductionCheckInput {
            category: "bewirtung".to_owned(),
            net_minor: 10_000,
            vat_rate_bps: 1900,
            documented_anlass_guests: true,
            vendor_or_note: "Client dinner".to_owned(),
            days_or_hours: 0,
        });
        assert_eq!(bew.deductible_net_minor, 7_000);
        assert_eq!(bew.non_deductible_net_minor, 3_000);
        assert_eq!(bew.deductible_vorsteuer_minor, 1_900);

        let gift_over = evaluate_de_deduction(&DeductionCheckInput {
            category: "geschenk".to_owned(),
            net_minor: 5_100,
            vat_rate_bps: 1900,
            documented_anlass_guests: true,
            vendor_or_note: "Wine".to_owned(),
            days_or_hours: 0,
        });
        assert_eq!(gift_over.deductible_net_minor, 0);
        assert!(!gift_over.compliant);

        // Berlin 410% Hebesatz on €100,000 GmbH profit: 100k * 3.5% * 410% = €14,350
        assert_eq!(compute_gewst_minor(10_000_000, true, 410), 1_435_000);
        // Same profit for Einzelunternehmen (€24,500 Freibetrag -> €75,500 * 3.5% * 410% = €10,834.25)
        assert_eq!(compute_gewst_minor(10_000_000, false, 410), 1_083_425);
        // KSt 15% + SolZ 5.5% on €100,000: €15,000 + €825
        assert_eq!(compute_kst_and_solz_minor(10_000_000), (1_500_000, 82_500));
        assert!(is_likely_reverse_charge_vendor("Meta Platforms Ireland Limited"));
        assert!(is_kleinunternehmer_2025(2_400_000, 9_500_000));
        assert!(!is_kleinunternehmer_2025(2_600_000, 5_000_000));
    }
}
