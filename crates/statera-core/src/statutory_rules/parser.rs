//! Zero-dependency strict parser for `rules/de-statutory.toml`.

use super::{EstBracketEntry, GastroFoodVatEntry, MindestlohnEntry, StatutoryRulepack};

fn unquote_toml(raw: &str) -> String {
    let t = raw.trim();
    if t.starts_with('"') && t.ends_with('"') && t.len() >= 2 {
        t[1..t.len() - 1].replace("\\\"", "\"").replace("\\\\", "\\")
    } else {
        t.to_owned()
    }
}

fn parse_u64_toml(raw: &str) -> Result<u64, String> {
    raw.trim()
        .replace('_', "")
        .parse::<u64>()
        .map_err(|_| format!("invalid integer in statutory rulepack: {raw}"))
}

fn is_iso_date(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() == 10 && b[4] == b'-' && b[7] == b'-'
        && b[0..4].iter().all(u8::is_ascii_digit)
        && b[5..7].iter().all(u8::is_ascii_digit)
        && b[8..10].iter().all(u8::is_ascii_digit)
}

/// Parse a canonical `rules/de-statutory.toml` document without third-party TOML crates.
pub fn parse_statutory_rulepack_toml(raw: &str) -> Result<StatutoryRulepack, String> {
    let mut rp = StatutoryRulepack::default();
    let mut section = String::new();
    for line in raw.lines() {
        let stripped = line.split('#').next().unwrap_or("").trim();
        if stripped.is_empty() {
            continue;
        }
        if stripped.starts_with("[[") && stripped.ends_with("]]") {
            stripped[2..stripped.len() - 2].trim().clone_into(&mut section);
            match section.as_str() {
                "gastro_food_vat_schedule" => rp.gastro_food_vat_schedule.push(GastroFoodVatEntry {
                    effective_from: String::new(), dine_in_bps: 0, takeaway_bps: 0, source: String::new(),
                }),
                "mindestlohn_schedule" => rp.mindestlohn_schedule.push(MindestlohnEntry {
                    effective_from: String::new(), hourly_minor: 0, minijob_cap_minor: 0, midijob_upper_minor: 0, source: String::new(),
                }),
                "est_grundfreibetrag_schedule" => rp.est_grundfreibetrag_schedule.push(EstBracketEntry {
                    effective_from: String::new(), grundfreibetrag_eur: 0, zone2_end_eur: 0, zone3_end_eur: 0, zone4_end_eur: 0, source: String::new(),
                }),
                other => return Err(format!("unknown array section '[[{other}]]' in statutory rulepack")),
            }
            continue;
        }
        if stripped.starts_with('[') && stripped.ends_with(']') {
            stripped[1..stripped.len() - 1].trim().clone_into(&mut section);
            if !matches!(section.as_str(), "schemas" | "retention_beg4" | "deductions" | "kleinunternehmer" | "einvoice" | "cliffs" | "gastro_vat") {
                return Err(format!("unknown section '[{section}]' in statutory rulepack"));
            }
            continue;
        }
        let Some((k, v)) = stripped.split_once('=') else {
            return Err(format!("malformed line (missing '=') in statutory rulepack: {stripped}"));
        };
        let key = k.trim();
        let val = v.trim();
        match (section.as_str(), key) {
            ("", "schema_version") => rp.schema_version = parse_u64_toml(val)?,
            ("", "rulepack_id") => rp.rulepack_id = unquote_toml(val),
            ("", "rulepack_seq") => rp.rulepack_seq = parse_u64_toml(val)?,
            ("", "published_utc") => rp.published_utc = unquote_toml(val),
            ("", "expires_utc") => rp.expires_utc = unquote_toml(val),
            ("", "jurisdiction") => rp.jurisdiction = unquote_toml(val),
            ("schemas", "xrechnung_version") => rp.xrechnung_version = unquote_toml(val),
            ("schemas", "zugferd_version") => rp.zugferd_version = unquote_toml(val),
            ("schemas", "sepa_pain001") => rp.sepa_pain001 = unquote_toml(val),
            ("schemas", "sepa_camt053") => rp.sepa_camt053 = unquote_toml(val),
            ("schemas", "dsfinvk_version") => rp.dsfinvk_version = unquote_toml(val),
            ("retention_beg4", "buchungsbelege_years") => {
                rp.buchungsbelege_years = u32::try_from(parse_u64_toml(val)?).unwrap_or(8);
            }
            ("retention_beg4", "jahresabschluss_years") => {
                rp.jahresabschluss_years = u32::try_from(parse_u64_toml(val)?).unwrap_or(10);
            }
            ("retention_beg4", "geschaeftsbriefe_years") => {
                rp.geschaeftsbriefe_years = u32::try_from(parse_u64_toml(val)?).unwrap_or(6);
            }
            ("retention_beg4", "general_years") => {
                rp.general_years = u32::try_from(parse_u64_toml(val)?).unwrap_or(2);
            }
            ("deductions", "gwg_max_minor") => rp.gwg_max_minor = parse_u64_toml(val)?,
            ("deductions", "geschenk_freigrenze_minor") => {
                rp.geschenk_freigrenze_minor = parse_u64_toml(val)?;
            }
            ("deductions", "bewirtung_deductible_pct") => {
                rp.bewirtung_deductible_pct = parse_u64_toml(val)?;
            }
            ("deductions", "home_office_day_minor") => {
                rp.home_office_day_minor = parse_u64_toml(val)?;
            }
            ("deductions", "home_office_max_days") => {
                rp.home_office_max_days = parse_u64_toml(val)?;
            }
            ("deductions", "verpflegung_over_8h_minor") => {
                rp.verpflegung_over_8h_minor = parse_u64_toml(val)?;
            }
            ("deductions", "verpflegung_24h_minor") => {
                rp.verpflegung_24h_minor = parse_u64_toml(val)?;
            }
            ("kleinunternehmer", "prior_year_max_minor") => {
                rp.kleinunternehmer_prior_max_minor = parse_u64_toml(val)?;
            }
            ("kleinunternehmer", "current_year_hard_cliff_minor") => {
                rp.kleinunternehmer_current_cliff_minor = parse_u64_toml(val)?;
            }
            ("einvoice", "receive_mandatory_from") => rp.einvoice_receive_from = unquote_toml(val),
            ("einvoice", "issue_over_800k_from") => rp.einvoice_over_800k_from = unquote_toml(val),
            ("einvoice", "issue_over_800k_threshold_minor") => {
                rp.einvoice_over_800k_threshold_minor = parse_u64_toml(val)?;
            }
            ("einvoice", "issue_all_b2b_from") => rp.einvoice_all_b2b_from = unquote_toml(val),
            ("einvoice", "kleinbetrag_exempt_minor") => {
                rp.kleinbetrag_exempt_minor = parse_u64_toml(val)?;
            }
            ("cliffs", "kassenmeldung_active_from") => {
                rp.kassenmeldung_active_from = unquote_toml(val);
            }
            ("cliffs", "kassenmeldung_deadline_days") => {
                rp.kassenmeldung_deadline_days = parse_u64_toml(val)?;
            }
            ("cliffs", "bfsg_active_from") => rp.bfsg_active_from = unquote_toml(val),
            ("cliffs", "widerrufsbutton_active_from") => {
                rp.widerrufsbutton_active_from = unquote_toml(val);
            }
            ("cliffs", "eu_ai_act_art50_active_from") => {
                rp.eu_ai_act_art50_active_from = unquote_toml(val);
            }
            ("cliffs", "ppwr_own_container_active_from") => {
                rp.ppwr_own_container_active_from = unquote_toml(val);
            }
            ("gastro_vat", "drink_vat_bps") => rp.gastro_drink_vat_bps = parse_u64_toml(val)?,
            ("gastro_vat", "combo_drink_share_bps") => {
                rp.combo_drink_share_bps = parse_u64_toml(val)?;
            }
            ("gastro_food_vat_schedule", _) => {
                if let Some(last) = rp.gastro_food_vat_schedule.last_mut() {
                    match key {
                        "effective_from" => last.effective_from = unquote_toml(val),
                        "dine_in_bps" => last.dine_in_bps = parse_u64_toml(val)?,
                        "takeaway_bps" => last.takeaway_bps = parse_u64_toml(val)?,
                        "source" => last.source = unquote_toml(val),
                        other => return Err(format!("unknown key '{other}' in [[gastro_food_vat_schedule]]")),
                    }
                }
            }
            ("mindestlohn_schedule", _) => {
                if let Some(last) = rp.mindestlohn_schedule.last_mut() {
                    match key {
                        "effective_from" => last.effective_from = unquote_toml(val),
                        "hourly_minor" => last.hourly_minor = parse_u64_toml(val)?,
                        "minijob_cap_minor" => last.minijob_cap_minor = parse_u64_toml(val)?,
                        "midijob_upper_minor" => last.midijob_upper_minor = parse_u64_toml(val)?,
                        "source" => last.source = unquote_toml(val),
                        other => return Err(format!("unknown key '{other}' in [[mindestlohn_schedule]]")),
                    }
                }
            }
            ("est_grundfreibetrag_schedule", _) => {
                if let Some(last) = rp.est_grundfreibetrag_schedule.last_mut() {
                    match key {
                        "effective_from" => last.effective_from = unquote_toml(val),
                        "grundfreibetrag_eur" => last.grundfreibetrag_eur = parse_u64_toml(val)?,
                        "zone2_end_eur" => last.zone2_end_eur = parse_u64_toml(val)?,
                        "zone3_end_eur" => last.zone3_end_eur = parse_u64_toml(val)?,
                        "zone4_end_eur" => last.zone4_end_eur = parse_u64_toml(val)?,
                        "source" => last.source = unquote_toml(val),
                        other => return Err(format!("unknown key '{other}' in [[est_grundfreibetrag_schedule]]")),
                    }
                }
            }
            (sec, other) => return Err(format!("unknown key '{other}' in section '[{sec}]' of statutory rulepack")),
        }
    }
    if rp.mindestlohn_schedule.is_empty() || rp.gastro_food_vat_schedule.is_empty() || rp.est_grundfreibetrag_schedule.is_empty() {
        return Err("statutory rulepack missing mandatory schedules (mindestlohn, gastro_food_vat, est_grundfreibetrag)".to_owned());
    }
    if rp.mindestlohn_schedule.iter().any(|e| !is_iso_date(&e.effective_from) || e.hourly_minor == 0 || e.minijob_cap_minor == 0) {
        return Err("statutory rulepack mindestlohn_schedule entry has invalid effective_from or zero rate".to_owned());
    }
    if rp.gastro_food_vat_schedule.iter().any(|e| !is_iso_date(&e.effective_from) || e.dine_in_bps > 2_700 || e.takeaway_bps > 2_700) {
        return Err("statutory rulepack gastro_food_vat_schedule entry has invalid effective_from or VAT rate".to_owned());
    }
    if rp.est_grundfreibetrag_schedule.iter().any(|e| !is_iso_date(&e.effective_from) || e.grundfreibetrag_eur == 0 || e.zone2_end_eur <= e.grundfreibetrag_eur || e.zone3_end_eur <= e.zone2_end_eur || e.zone4_end_eur <= e.zone3_end_eur) {
        return Err("statutory rulepack est_grundfreibetrag_schedule entry has invalid effective_from or brackets".to_owned());
    }
    rp.gastro_food_vat_schedule
        .sort_by(|a, b| a.effective_from.cmp(&b.effective_from));
    rp.mindestlohn_schedule
        .sort_by(|a, b| a.effective_from.cmp(&b.effective_from));
    rp.est_grundfreibetrag_schedule
        .sort_by(|a, b| a.effective_from.cmp(&b.effective_from));
    Ok(rp)
}
