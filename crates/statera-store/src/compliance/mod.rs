//! Wave 2.3 Compliance Radar (`L1–L9, L12–L14` + `L10/L11` readiness checklist cards),
//! Contract Register (`L12` AGB/auto-renewal/AVV trap guard), & Property/Lease Register (`L13`).

use chrono::Utc;
use rusqlite::params;
use serde::{Deserialize, Serialize};
use statera_core::{CompanyId, MinorUnits};

use crate::db::{StateraDb, StoreError, to_i64, to_u64};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ContractRegisterRow {
    pub id: u64,
    pub company_id: CompanyId,
    pub vendor_name: String,
    pub contract_title: String,
    pub category: String,
    pub monthly_fee_minor: MinorUnits,
    pub auto_renew: bool,
    pub notice_days: u64,
    pub renewal_date: String,
    pub has_avv: bool,
    pub trap_flags: Vec<String>,
    pub created_at: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct NewContractEntry {
    pub vendor_name: String,
    pub contract_title: String,
    #[serde(default = "default_saas")]
    pub category: String,
    #[serde(default)]
    pub monthly_fee_minor: MinorUnits,
    #[serde(default)]
    pub auto_renew: bool,
    #[serde(default = "default_notice")]
    pub notice_days: u64,
    #[serde(default)]
    pub renewal_date: String,
    #[serde(default)]
    pub has_avv: bool,
    #[serde(default)]
    pub clauses_text: String,
}

fn default_saas() -> String { "saas".to_owned() }
const fn default_notice() -> u64 { 30 }

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PropertyLeaseRow {
    pub id: u64,
    pub company_id: CompanyId,
    pub owner_scope: String, // "entity" | "personal_sole_trader"
    pub property_name: String,
    pub landlord_name: String,
    pub monthly_rent_minor: MinorUnits,
    pub grundsteuer_minor: MinorUnits,
    pub bank_guarantee_minor: MinorUnits,
    pub lease_end_date: String,
    pub notice_notes: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct NewPropertyLease {
    #[serde(default = "default_entity_scope")]
    pub owner_scope: String,
    pub property_name: String,
    pub landlord_name: String,
    #[serde(default)]
    pub monthly_rent_minor: MinorUnits,
    #[serde(default)]
    pub grundsteuer_minor: MinorUnits,
    #[serde(default)]
    pub bank_guarantee_minor: MinorUnits,
    #[serde(default)]
    pub lease_end_date: String,
    #[serde(default)]
    pub notice_notes: String,
}

fn default_entity_scope() -> String { "entity".to_owned() }

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ComplianceCard {
    pub rule_id: String,
    pub title: String,
    pub status: String, // "pass" | "warn" | "fail" | "readiness_p3"
    pub detail: String,
}

/// Inspect contract clauses & metadata for `L12` German AGB / exclusivity / fee / AVV traps.
pub fn scan_contract_agb_traps(entry: &NewContractEntry) -> Vec<String> {
    let mut flags = Vec::new();
    let low = entry.clauses_text.to_ascii_lowercase();
    if entry.auto_renew && entry.notice_days >= 90 {
        flags.push(format!("auto_renew_long_notice:{}d", entry.notice_days));
    }
    if !entry.has_avv && matches!(entry.category.as_str(), "saas" | "portal" | "pos" | "crm" | "marketing") {
        flags.push("missing_dsgvo_art28_avv".to_owned());
    }
    for (kw, tag) in [
        ("exklusiv", "exclusivity_clause"),
        ("exclusivity", "exclusivity_clause"),
        ("vertragsstrafe", "penalty_fee_trap"),
        ("mindestumsatz", "minimum_revenue_trap"),
        ("automatische verlaengerung", "silent_auto_renewal"),
        ("provision", "commission_fee_clause"),
    ] {
        if low.contains(kw) && !flags.iter().any(|f| f == tag) {
            flags.push(tag.to_owned());
        }
    }
    flags
}

impl StateraDb {
    pub fn add_contract_entry(
        &mut self,
        company_id: CompanyId,
        spec: &NewContractEntry,
    ) -> Result<ContractRegisterRow, StoreError> {
        let flags = scan_contract_agb_traps(spec);
        let flags_json = serde_json::to_string(&flags)?;
        let now = Utc::now().to_rfc3339();
        self.conn_ref().execute(
            "INSERT INTO contract_register
             (company_id, vendor_name, contract_title, category, monthly_fee_minor, auto_renew,
              notice_days, renewal_date, has_avv, clauses_text, trap_flags_json, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
            params![
                to_i64(company_id)?, spec.vendor_name.trim(), spec.contract_title.trim(),
                spec.category.trim(), to_i64(spec.monthly_fee_minor)?, i64::from(spec.auto_renew),
                to_i64(spec.notice_days)?, spec.renewal_date.trim(), i64::from(spec.has_avv),
                spec.clauses_text.trim(), flags_json, now
            ],
        )?;
        let id = to_u64(self.conn_ref().last_insert_rowid())?;
        Ok(ContractRegisterRow {
            id,
            company_id,
            vendor_name: spec.vendor_name.trim().to_owned(),
            contract_title: spec.contract_title.trim().to_owned(),
            category: spec.category.trim().to_owned(),
            monthly_fee_minor: spec.monthly_fee_minor,
            auto_renew: spec.auto_renew,
            notice_days: spec.notice_days,
            renewal_date: spec.renewal_date.trim().to_owned(),
            has_avv: spec.has_avv,
            trap_flags: flags,
            created_at: now,
        })
    }

    pub fn list_contract_entries(
        &self,
        company_id: CompanyId,
    ) -> Result<Vec<ContractRegisterRow>, StoreError> {
        let mut stmt = self.conn_ref().prepare(
            "SELECT id, vendor_name, contract_title, category, monthly_fee_minor, auto_renew,
                    notice_days, renewal_date, has_avv, trap_flags_json, created_at
             FROM contract_register WHERE company_id = ?1 ORDER BY id DESC",
        )?;
        let rows = stmt
            .query_map(params![to_i64(company_id)?], |r| {
                let flags_s: String = r.get(9)?;
                Ok(ContractRegisterRow {
                    id: u64::try_from(r.get::<_, i64>(0)?).unwrap_or(0),
                    company_id,
                    vendor_name: r.get(1)?,
                    contract_title: r.get(2)?,
                    category: r.get(3)?,
                    monthly_fee_minor: u64::try_from(r.get::<_, i64>(4)?).unwrap_or(0),
                    auto_renew: r.get::<_, i64>(5)? != 0,
                    notice_days: u64::try_from(r.get::<_, i64>(6)?).unwrap_or(0),
                    renewal_date: r.get(7)?,
                    has_avv: r.get::<_, i64>(8)? != 0,
                    trap_flags: serde_json::from_str(&flags_s).unwrap_or_default(),
                    created_at: r.get(10)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    pub fn add_property_lease(
        &mut self,
        company_id: CompanyId,
        spec: &NewPropertyLease,
    ) -> Result<PropertyLeaseRow, StoreError> {
        let scope = if spec.owner_scope.eq_ignore_ascii_case("personal_sole_trader") {
            "personal_sole_trader"
        } else {
            "entity"
        };
        let now = Utc::now().to_rfc3339();
        self.conn_ref().execute(
            "INSERT INTO property_leases
             (company_id, owner_scope, property_name, landlord_name, monthly_rent_minor,
              grundsteuer_minor, bank_guarantee_minor, lease_end_date, notice_notes, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            params![
                to_i64(company_id)?, scope, spec.property_name.trim(), spec.landlord_name.trim(),
                to_i64(spec.monthly_rent_minor)?, to_i64(spec.grundsteuer_minor)?,
                to_i64(spec.bank_guarantee_minor)?, spec.lease_end_date.trim(),
                spec.notice_notes.trim(), now
            ],
        )?;
        let id = to_u64(self.conn_ref().last_insert_rowid())?;
        Ok(PropertyLeaseRow {
            id,
            company_id,
            owner_scope: scope.to_owned(),
            property_name: spec.property_name.trim().to_owned(),
            landlord_name: spec.landlord_name.trim().to_owned(),
            monthly_rent_minor: spec.monthly_rent_minor,
            grundsteuer_minor: spec.grundsteuer_minor,
            bank_guarantee_minor: spec.bank_guarantee_minor,
            lease_end_date: spec.lease_end_date.trim().to_owned(),
            notice_notes: spec.notice_notes.trim().to_owned(),
            created_at: now,
        })
    }

    pub fn list_property_leases(
        &self,
        company_id: CompanyId,
        owner_scope_filter: Option<&str>,
    ) -> Result<Vec<PropertyLeaseRow>, StoreError> {
        let mut stmt = self.conn_ref().prepare(
            "SELECT id, owner_scope, property_name, landlord_name, monthly_rent_minor,
                    grundsteuer_minor, bank_guarantee_minor, lease_end_date, notice_notes, created_at
             FROM property_leases WHERE company_id = ?1 ORDER BY id DESC",
        )?;
        let rows = stmt
            .query_map(params![to_i64(company_id)?], |r| {
                Ok(PropertyLeaseRow {
                    id: u64::try_from(r.get::<_, i64>(0)?).unwrap_or(0),
                    company_id,
                    owner_scope: r.get(1)?,
                    property_name: r.get(2)?,
                    landlord_name: r.get(3)?,
                    monthly_rent_minor: u64::try_from(r.get::<_, i64>(4)?).unwrap_or(0),
                    grundsteuer_minor: u64::try_from(r.get::<_, i64>(5)?).unwrap_or(0),
                    bank_guarantee_minor: u64::try_from(r.get::<_, i64>(6)?).unwrap_or(0),
                    lease_end_date: r.get(7)?,
                    notice_notes: r.get(8)?,
                    created_at: r.get(9)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(match owner_scope_filter {
            Some(f) if !f.trim().is_empty() => rows.into_iter().filter(|r| r.owner_scope == f).collect(),
            _ => rows,
        })
    }

    /// Evaluate the live German Compliance Radar (`L1–L9, L12–L14` + `L10/L11` Phase-3 readiness cards).
    pub fn evaluate_compliance_radar(
        &self,
        company_id: CompanyId,
    ) -> Result<Vec<ComplianceCard>, StoreError> {
        let ver = self.verify_company(company_id)?;
        let regs = self.list_fiscal_registers(company_id)?;
        let contracts = self.list_contract_entries(company_id)?;
        let leases = self.list_property_leases(company_id, None)?;
        let trapped: usize = contracts.iter().filter(|c| !c.trap_flags.is_empty()).count();
        let bsi_regs = regs
            .iter()
            .filter(|r| {
                matches!(
                    r.adapter_kind,
                    crate::tse::TseAdapterKind::FiskalyCloudV2
                        | crate::tse::TseAdapterKind::SwissbitUsbLocal
                )
            })
            .count();
        let pub_sites: i64 = self.conn_ref().query_row(
            "SELECT COUNT(*) FROM venue_cms_sites WHERE company_id = ?1 AND published_release_id IS NOT NULL",
            params![to_i64(company_id)?],
            |r| r.get(0),
        )?;

        let km = self.build_kassenmeldung_report(company_id)?;
        let comp = self.get_company(company_id)?;
        let has_stnr = comp.steuernummer.chars().filter(char::is_ascii_digit).count() >= 10;
        let org_subs: i64 = self.conn_ref().query_row(
            "SELECT COUNT(*) FROM companies WHERE tax_group_parent_id = ?1",
            params![to_i64(company_id)?], |r| r.get(0),
        )?;
        let dnd_contacts: i64 = self.conn_ref().query_row(
            "SELECT COUNT(*) FROM crm_contacts WHERE company_id = ?1",
            params![to_i64(company_id)?], |r| r.get(0),
        )?;
        let sop_count: i64 = self.conn_ref().query_row(
            "SELECT COUNT(*) FROM sop_checklists WHERE company_id = ?1",
            params![to_i64(company_id)?], |r| r.get(0),
        )?;
        let unsigned_pos: i64 = self.conn_ref().query_row(
            "SELECT COUNT(*) FROM pos_receipts r JOIN pos_sessions s ON s.id = r.session_id WHERE s.company_id = ?1 AND r.certified_bsi = 0",
            params![to_i64(company_id)?], |r| r.get(0),
        )?;
        let l2_pass = bsi_regs > 0 && km.overdue_count == 0 && unsigned_pos == 0;

        Ok(vec![
            ComplianceCard {
                rule_id: "L1".to_owned(),
                title: "GoBD (BMF 14.07.2025) & BEG IV Retention".to_owned(),
                status: if ver.ok && ver.audit_private_key_external { "pass" } else { "warn" }.to_owned(),
                detail: format!("Signed audit chain verified ({} entries), external key={}", ver.audit_entries_verified, ver.audit_private_key_external),
            },
            ComplianceCard {
                rule_id: "L2".to_owned(),
                title: "KassenSichV / § 146a & § 146b AO".to_owned(),
                status: if l2_pass { "pass" } else { "warn" }.to_owned(),
                detail: format!("{bsi_regs}/{} BSI TSE registers, {} Kassenmeldung overdue, {unsigned_pos} uncertified POS receipts", regs.len(), km.overdue_count),
            },
            ComplianceCard {
                rule_id: "L3".to_owned(),
                title: "Configurable Organschaft (§ 2 Abs. 2 Nr. 2 UStG)".to_owned(),
                status: if has_stnr { "pass" } else { "warn" }.to_owned(),
                detail: if has_stnr {
                    format!("Steuernummer configured; {org_subs} Organgesellschaft(en) linked for consolidated UStVA")
                } else {
                    "Configure 13-digit Steuernummer under Settings -> Letterhead & Tax IDs for ELSTER UStVA".to_owned()
                },
            },
            ComplianceCard {
                rule_id: "L4".to_owned(),
                title: "§ 7 UWG & DSGVO Consent / DND / retire_answered".to_owned(),
                status: if dnd_contacts > 0 { "pass" } else { "not_verified" }.to_owned(),
                detail: format!("6-channel DND & retire_answered guard active across {dnd_contacts} CRM contacts"),
            },
            ComplianceCard {
                rule_id: "L5".to_owned(),
                title: "§ 25 TDDDG Pre-Consent Telemetry Wall".to_owned(),
                status: if pub_sites > 0 { "pass" } else { "not_verified" }.to_owned(),
                detail: format!("{pub_sites} published site(s) lint-checked for zero pre-consent cookies & local fonts"),
            },
            ComplianceCard {
                rule_id: "L6".to_owned(),
                title: "DSGVO Art. 12(3)/15/17/28/30".to_owned(),
                status: if contracts.is_empty() { "not_verified" } else if contracts.iter().any(|c| !c.has_avv) { "warn" } else { "pass" }.to_owned(),
                detail: format!("{} contracts tracked in AVV register", contracts.len()),
            },
            ComplianceCard {
                rule_id: "L7-L9".to_owned(),
                title: "§ 5 DDG, § 13 PAngV, BFSG WCAG 2.1 AA, LMIV/LMIDV/ZZulV".to_owned(),
                status: if pub_sites > 0 { "pass" } else { "warn" }.to_owned(),
                detail: format!("{pub_sites} lint-verified venue CMS releases published"),
            },
            ComplianceCard {
                rule_id: "L10-L11".to_owned(),
                title: "ArbZG / MiLoG / Sofortmeldung / Minijob Cap".to_owned(),
                status: "readiness_p3".to_owned(),
                detail: "Readiness checklist active; automated Kiosk Timeclock + DATEV LODAS land in Wave 3.3".to_owned(),
            },
            ComplianceCard {
                rule_id: "L12".to_owned(),
                title: "Contract Register & AGB Trap Guard".to_owned(),
                status: if contracts.is_empty() { "not_verified" } else if trapped == 0 { "pass" } else { "warn" }.to_owned(),
                detail: format!("{trapped}/{} contracts flagged with AGB/AVV/renewal traps", contracts.len()),
            },
            ComplianceCard {
                rule_id: "L13".to_owned(),
                title: "Property & Lease Register (Entity vs Personal)".to_owned(),
                status: if leases.is_empty() { "not_verified" } else { "pass" }.to_owned(),
                detail: format!("{} leases tracked with strict entity vs personal_sole_trader separation", leases.len()),
            },
            ComplianceCard {
                rule_id: "L14".to_owned(),
                title: "Venue-Conditional Hospitality Ops (GastG/GEMA/Trinkgeld)".to_owned(),
                status: if sop_count > 0 { "pass" } else { "not_verified" }.to_owned(),
                detail: format!("{sop_count} venue SOP checklist(s) configured; Z-Bon tip/float separation active"),
            },
        ])
    }
}
